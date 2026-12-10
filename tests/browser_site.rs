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
