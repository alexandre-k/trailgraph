//! Bring your own key: a scan names its own vision model (`vlm_url`, `vlm_model`, `api_key`), and
//! every VLM request of that scan goes to that URL with that model and key. Replies are kept in
//! the server's reply cache, so scanning the same photo with the same model asks nothing again.

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use base64::Engine;
use serde_json::{json, Value as JsonValue};
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use trailgraph::server::{build_router, AppState};

#[derive(Debug, Clone)]
struct SeenRequest {
    model: String,
    authorization: String,
}

type SeenRequests = Arc<Mutex<Vec<SeenRequest>>>;

async fn mock_chat_completions(State(seen): State<SeenRequests>, headers: HeaderMap, Json(body): Json<JsonValue>) -> Json<JsonValue> {
    seen.lock().unwrap().push(SeenRequest {
        model: body["model"].as_str().unwrap_or_default().to_string(),
        authorization: headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
    });
    let reply = json!({"map_type": "park", "pois": [{"id": "p1", "name": "Gate", "category": "landmark", "x": 500, "y": 500}]});
    Json(json!({"choices": [{"message": {"content": reply.to_string()}}]}))
}

/// A mock OpenAI-compatible server; returns its `/v1` base URL (not the full chat URL, so the
/// test also covers base URL normalization) and the requests it saw.
async fn spawn_mock_provider() -> (String, SeenRequests) {
    let seen: SeenRequests = Arc::new(Mutex::new(Vec::new()));
    let router = axum::Router::new()
        .route("/v1/chat/completions", axum::routing::post(mock_chat_completions))
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}/v1"), seen)
}

/// A small map: two crossing dark roads on a pale board.
fn sample_map_png() -> Vec<u8> {
    let mut image = image::RgbImage::from_pixel(320, 240, image::Rgb([236, 232, 214]));
    for x in 20..300 {
        for y in 116..124 {
            image.put_pixel(x, y, image::Rgb([60, 60, 60]));
        }
    }
    for y in 20..220 {
        for x in 156..164 {
            image.put_pixel(x, y, image::Rgb([60, 60, 60]));
        }
    }
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_uses_the_model_url_and_key_it_names() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let data_dir = std::env::temp_dir().join(format!("trailgraph_byok_test_{nanos}"));
    let app_state = AppState::open_with_dirs(data_dir.clone(), Path::new("web").to_path_buf()).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, build_router(app_state)).await.unwrap() });
    let (provider_base_url, seen) = spawn_mock_provider().await;

    let scan = json!({
        "image_base64": base64::engine::general_purpose::STANDARD.encode(sample_map_png()),
        "anchor1_px": [20.0, 20.0],
        "anchor1_gps": [35.66, 139.73],
        "anchor2_px": [300.0, 220.0],
        "anchor2_gps": [35.65, 139.75],
        "map_type": "town",
        "use_vlm_pois": true,
        "use_vlm_paths": false,
        "vlm_url": provider_base_url,
        "vlm_model": " my-org/vision-model ",
        "api_key": "byok-test-key",
    });
    let client = trailgraph::http_client::default_client().unwrap();
    let reply: JsonValue = client
        .post(format!("{server_url}/api/scan-map"))
        .json(&scan)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reply["vlm_status"], "live", "{reply}");
    assert!(reply["vlm_detail"].as_str().unwrap().contains(&provider_base_url), "{reply}");

    let first_scan_requests = seen.lock().unwrap().clone();
    assert!(!first_scan_requests.is_empty(), "the scan made no VLM request");
    for request in &first_scan_requests {
        assert_eq!(request.model, "my-org/vision-model");
        assert_eq!(request.authorization, "Bearer byok-test-key");
    }

    // The same photo again: every reply comes from the server's reply cache, no new request.
    let second_reply: JsonValue = client
        .post(format!("{server_url}/api/scan-map"))
        .json(&scan)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(second_reply["vlm_status"], "live", "{second_reply}");
    assert_eq!(second_reply["landmarks"], reply["landmarks"]);
    assert_eq!(seen.lock().unwrap().len(), first_scan_requests.len());
    assert!(data_dir.join("vlm-cache").read_dir().unwrap().count() >= 1);

    // Another model is another question: asked again.
    let mut other_model_scan = scan.clone();
    other_model_scan["vlm_model"] = json!("my-org/other-model");
    client.post(format!("{server_url}/api/scan-map")).json(&other_model_scan).send().await.unwrap();
    let all_requests = seen.lock().unwrap().clone();
    assert!(all_requests.len() > first_scan_requests.len());
    assert!(all_requests[first_scan_requests.len()..].iter().all(|request| request.model == "my-org/other-model"));
    let _ = std::fs::remove_dir_all(&data_dir);
}
