//! The browser-storage site (`TRAILGRAPH_MODE=browser`): UI, runtime config and the VLM proxy,
//! against a fake upstream that records what it received.

use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value as JsonValue};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use trailgraph::server::browser_site::{build_browser_router, BrowserSiteConfig, VLM_PROXY_PATH};

#[derive(Clone, Default)]
struct UpstreamLog {
    requests: Arc<Mutex<Vec<(Option<String>, JsonValue)>>>,
}

async fn fake_upstream(State(log): State<UpstreamLog>, headers: HeaderMap, Json(body): Json<JsonValue>) -> Json<JsonValue> {
    let authorization = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    log.requests.lock().unwrap().push((authorization, body));
    Json(json!({ "choices": [{ "message": { "role": "assistant", "content": "{\"pois\":[]}" } }] }))
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{address}")
}

async fn spawn_site() -> (String, UpstreamLog) {
    let log = UpstreamLog::default();
    let upstream_url = serve(
        Router::new()
            .route("/v1/chat/completions", post(fake_upstream))
            .with_state(log.clone()),
    )
    .await;
    let site = build_browser_router(BrowserSiteConfig {
        static_dir: PathBuf::from("web"),
        vlm_upstream_url: Some(format!("{upstream_url}/v1/chat/completions")),
        vlm_model: "site-model".into(),
        billing_portal_url: Some("https://pay.example".into()),
    })
    .unwrap();
    (serve(site).await, log)
}

#[tokio::test]
async fn serves_the_ui_and_a_browser_runtime_config_but_no_server_api() {
    let (site_url, _) = spawn_site().await;
    let client = trailgraph::http_client::default_client().unwrap();

    let index = client.get(format!("{site_url}/")).send().await.unwrap();
    assert_eq!(index.status(), 200);
    assert!(index.text().await.unwrap().contains("TrailGraph"));

    let runtime_config = client.get(format!("{site_url}/js/runtime-config.js")).send().await.unwrap();
    assert_eq!(runtime_config.status(), 200);
    let runtime_text = runtime_config.text().await.unwrap();
    assert!(runtime_text.contains("\"storage\":\"browser\""), "{runtime_text}");
    assert!(runtime_text.contains(VLM_PROXY_PATH));

    for (method, path) in [
        ("GET", "/api/maps"),
        ("GET", "/api/route?scenario=park"),
        ("POST", "/api/billing/topup"),
        ("POST", "/api/maps/demo/cypher"),
    ] {
        let reply = client
            .request(method.parse().unwrap(), format!("{site_url}{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), 404, "{method} {path} must not exist on the browser site");
    }
    assert_eq!(client.get(format!("{site_url}/health")).send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn the_vlm_proxy_needs_the_visitors_key_and_forwards_it_with_the_site_model() {
    let (site_url, log) = spawn_site().await;
    let client = trailgraph::http_client::default_client().unwrap();
    let request_body = json!({ "model": "something-else", "messages": [{ "role": "user", "content": "hi" }] });

    let without_key = client
        .post(format!("{site_url}{VLM_PROXY_PATH}"))
        .json(&request_body)
        .send()
        .await
        .unwrap();
    assert_eq!(without_key.status(), 401);
    let refusal: JsonValue = without_key.json().await.unwrap();
    assert!(refusal["error"]["message"].as_str().unwrap().contains("https://pay.example"));
    assert!(log.requests.lock().unwrap().is_empty(), "nothing reaches the upstream without a key");

    let with_key = client
        .post(format!("{site_url}{VLM_PROXY_PATH}"))
        .bearer_auth("bk_visitor")
        .json(&request_body)
        .send()
        .await
        .unwrap();
    assert_eq!(with_key.status(), 200);
    let reply: JsonValue = with_key.json().await.unwrap();
    assert_eq!(reply["choices"][0]["message"]["content"], "{\"pois\":[]}");

    let requests = log.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0.as_deref(), Some("Bearer bk_visitor"));
    assert_eq!(requests[0].1["model"], "site-model");
    assert_eq!(requests[0].1["messages"], request_body["messages"]);
}

#[tokio::test]
async fn builds_a_private_rl_file_from_the_visitors_maps() {
    let (site_url, _) = spawn_site().await;
    let client = trailgraph::http_client::default_client().unwrap();
    let browser_map = json!({
        "id": "local-test-1",
        "name": "Test park",
        "map_type": "park",
        "vlm_status": "on-device",
        "created_at_ms": 1_765_000_000_000i64,
        "image_width": 1000.0,
        "image_height": 800.0,
        "anchor1_px": [0.0, 400.0],
        "anchor1_gps": [35.72, 139.99],
        "anchor2_px": [1000.0, 400.0],
        "anchor2_gps": [35.72, 140.001],
        "graph": {
            "version": 1,
            "nodes": [
                {"id": "sa-j0", "label": "Junction", "lat": 35.72, "lon": 139.99},
                {"id": "sa-j1", "label": "Junction", "lat": 35.72, "lon": 140.0}
            ],
            "edges": [
                {"id": "sa-e0", "from": "sa-j0", "to": "sa-j1", "type": "PATH", "kind": "walkway", "grade": "easy", "stepFree": true, "polyline": [[35.72, 139.99], [35.72, 140.0]], "lengthM": 904.0}
            ]
        }
    });
    let reply = client
        .post(format!("{site_url}/api/rl-export"))
        .json(&json!({ "maps": [browser_map] }))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    let disposition = reply.headers().get("content-disposition").unwrap().to_str().unwrap().to_string();
    assert!(disposition.contains("trailgraph.rl"), "{disposition}");
    let database_bytes = reply.bytes().await.unwrap();
    assert!(database_bytes.len() > 100);

    let refused = client
        .post(format!("{site_url}/api/rl-export"))
        .json(&json!({ "maps": [] }))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 422);
}

/// `POST /api/rl-import` gives back the maps of a `.rl` file as browser maps: a file the site
/// built comes back with the same ids, graph and photo, a server's database gets `local-` ids, and a
/// file that is not a RelateDB is refused.
#[tokio::test]
async fn reads_the_maps_of_an_uploaded_rl_file_for_the_browser() {
    let (site_url, _) = spawn_site().await;
    let client = trailgraph::http_client::default_client().unwrap();
    let browser_map = json!({
        "id": "local-test-1",
        "name": "Test park",
        "map_type": "park",
        "vlm_status": "on-device",
        "created_at_ms": 1_765_000_000_000i64,
        "image_width": 1000.0,
        "image_height": 800.0,
        "anchor1_px": [0.0, 400.0],
        "anchor1_gps": [35.72, 139.99],
        "anchor2_px": [1000.0, 400.0],
        "anchor2_gps": [35.72, 140.001],
        "graph": {
            "version": 1,
            "nodes": [
                {"id": "sa-j0", "label": "Junction", "lat": 35.72, "lon": 139.99},
                {"id": "sa-j1", "label": "Junction", "lat": 35.72, "lon": 140.0}
            ],
            "edges": [
                {"id": "sa-e0", "from": "sa-j0", "to": "sa-j1", "type": "PATH", "kind": "walkway", "grade": "easy", "stepFree": true, "polyline": [[35.72, 139.99], [35.72, 140.0]], "lengthM": 904.0}
            ]
        }
    });
    let mut with_photo = browser_map.clone();
    with_photo["id"] = json!("local-test-2");
    // "/9j/4AAQ" is the start of a JPEG; the bytes come back exactly.
    with_photo["photo"] = json!({ "mime": "image/jpeg", "base64": "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAA==" });
    let exported = client
        .post(format!("{site_url}/api/rl-export"))
        .json(&json!({ "maps": [browser_map, with_photo] }))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let reply = client
        .post(format!("{site_url}/api/rl-import"))
        .header("Content-Type", "application/octet-stream")
        .body(exported.to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    let imported: JsonValue = reply.json().await.unwrap();
    let maps = imported["maps"].as_array().unwrap();
    assert_eq!(maps.len(), 2);
    assert_eq!(maps[0]["id"], "local-test-1");
    assert!(maps[0]["photo"].is_null(), "no photo was sent for the first map");
    assert_eq!(maps[1]["id"], "local-test-2");
    assert_eq!(maps[1]["photo"], json!({ "mime": "image/jpeg", "base64": "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAA==" }));
    assert_eq!(maps[0]["name"], "Test park");
    assert_eq!(maps[0]["graph"]["nodes"].as_array().unwrap().len(), 2);
    let edges = maps[0]["graph"]["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!((edges[0]["id"].as_str(), edges[0]["from"].as_str()), (Some("sa-e0"), Some("sa-j0")));

    // A server's database (the demo file): every map, under a browser id.
    let demo_bytes = std::fs::read("tests/fixtures/trailgraph-20261211-0902.rl").expect("demo database");
    let demo: JsonValue = client
        .post(format!("{site_url}/api/rl-import"))
        .body(demo_bytes)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let demo_ids: Vec<&str> = demo["maps"].as_array().unwrap().iter().filter_map(|map| map["id"].as_str()).collect();
    assert_eq!(demo_ids, ["local-map-1796904194-2", "local-map-1796945781-2"], "{}", demo["skipped"]);
    let ski_graph = &demo["maps"][1]["graph"];
    let ski_pois = ski_graph["nodes"].as_array().unwrap().iter().filter(|node| node["label"] == "POI").count();
    assert_eq!(ski_pois, 184);
    let lifts = ski_graph["edges"].as_array().unwrap().iter().filter(|edge| edge["kind"] == "lift").count();
    assert_eq!(lifts, 64, "one-way lifts are kept as they are");

    // The current demo file: three maps, each with its photo.
    let photo_demo: JsonValue = client
        .post(format!("{site_url}/api/rl-import"))
        .body(std::fs::read("demo/trailgraph-20261211-1333.rl").expect("demo database with photos"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let photo_demo_maps = photo_demo["maps"].as_array().unwrap();
    assert_eq!(photo_demo_maps.len(), 3, "{}", photo_demo["skipped"]);
    assert!(photo_demo_maps.iter().all(|map| map["photo"]["base64"].as_str().is_some_and(|encoded| encoded.len() > 1000)));

    let refused = client
        .post(format!("{site_url}/api/rl-import"))
        .body(b"not a database".to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 400);
}

/// `POST /api/rl-cypher` runs a reading query on the map the page sends, with the browser's own
/// ids in the rows, and refuses a query that would change the map.
#[tokio::test]
async fn queries_the_open_browser_map_with_cypher() {
    let (site_url, _) = spawn_site().await;
    let client = trailgraph::http_client::default_client().unwrap();
    let browser_map = json!({
        "id": "local-test-1",
        "name": "Test park",
        "created_at_ms": 1_765_000_000_000i64,
        "image_width": 1000.0,
        "image_height": 800.0,
        "anchor1_px": [0.0, 400.0],
        "anchor1_gps": [35.72, 139.99],
        "anchor2_px": [1000.0, 400.0],
        "anchor2_gps": [35.72, 140.001],
        "graph": {
            "version": 1,
            "nodes": [
                {"id": "sa-j0", "label": "Junction", "lat": 35.72, "lon": 139.99},
                {"id": "sa-j1", "label": "Junction", "lat": 35.72, "lon": 140.0},
                {"id": "sa-poi-0", "label": "POI", "name": "Gate", "category": "landmark", "lat": 35.7201, "lon": 140.0}
            ],
            "edges": [
                {"id": "sa-e0", "from": "sa-j0", "to": "sa-j1", "type": "PATH", "kind": "walkway", "grade": "easy", "stepFree": true, "polyline": [[35.72, 139.99], [35.72, 140.0]], "lengthM": 904.0}
            ]
        }
    });
    let reply = client
        .post(format!("{site_url}/api/rl-cypher"))
        .json(&json!({ "map": browser_map, "query": "MATCH (poi:POI {map_id: $map_id}) RETURN poi.id AS id, poi.name AS name" }))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    let reply: JsonValue = reply.json().await.unwrap();
    assert_eq!(reply["row_count"], 1, "{reply}");
    assert_eq!(reply["rows"][0]["id"], "sa-poi-0", "{reply}");
    assert_eq!(reply["rows"][0]["name"], "Gate", "{reply}");

    let refused = client
        .post(format!("{site_url}/api/rl-cypher"))
        .json(&json!({ "map": browser_map, "query": "MATCH (poi:POI) DETACH DELETE poi" }))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 400);
}
