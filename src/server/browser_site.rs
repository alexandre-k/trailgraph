//! Browser-storage site (`TRAILGRAPH_MODE=browser`): the public web version.
//!
//! Every map lives in the visitor's own browser (IndexedDB, `web/js/local-maps.js`); scans,
//! graphs and routing run on the device (`web/js/standalone-*.js`). The server opens no
//! RelateDB and keeps nothing per visitor. It serves only:
//!
//! - the web UI (`STATIC_DIR`) and `GET /health`;
//! - `GET /js/runtime-config.js`: tells the page to keep maps in the browser and where the
//!   VLM proxy is (the static `web/js/runtime-config.js` says "server" for every other build);
//! - `POST /api/vlm/v1/chat/completions`: a pass-through to the OpenAI-compatible VLM at
//!   `VLM_URL` (e.g. a metered gateway). The caller's own `Authorization: Bearer …` is
//!   forwarded and is required: the upstream decides who pays. The model is always the
//!   configured `VLM_MODEL`, so the proxy cannot be used to pick another model.
//!
//! - `POST /api/rl-export`: `{ "maps": [...] }` (the visitor's maps with their photos, sent by
//!   the page) → a fresh single-file RelateDB `trailgraph.rl` holding exactly those maps. It is built in
//!   a private temporary directory and deleted once its bytes are sent
//!   (`graph::build_database_file_from_browser_maps`): each visitor gets their own file and
//!   the server keeps nothing.
//! - `POST /api/rl-import`: the raw bytes of a `.rl` file → `{ "maps": [...], "skipped": [...] }`,
//!   every map in the request shape of `/api/rl-export` (graph, pins, size, photo), for the
//!   page to keep in IndexedDB. The upload is loaded into memory and its scratch file deleted at
//!   once (`graph::open_uploaded_database`, `graph::database_maps_to_browser_maps`).
//!
//! - `POST /api/rl-cypher`: `{ "map": {...}, "query": "...", "params": {...} }` → the reply of the
//!   server's `POST /api/maps/{id}/cypher`, from a database built in memory for the request
//!   from the visitor's open map and dropped after it (`graph::run_browser_map_cypher`). Only
//!   reading queries run: the map stays as the browser keeps it.
//!
//! Nothing else under `/api/` exists here: no shared map list, no credit top-up.

use super::{cors_middleware, serve_static_file};
use crate::http_client;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value as JsonValue};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Path the page posts its VLM requests to (same origin).
pub const VLM_PROXY_PATH: &str = "/api/vlm/v1/chat/completions";
/// A scan sends one photo (≤ 2048 px JPEG) or one label strip per request, as base64.
const VLM_PROXY_BODY_LIMIT_BYTES: usize = 24 * 1024 * 1024;
/// Same budget as the page's own VLM timeout (`DIRECT_VLM_TIMEOUT_MS`, 240 s), plus slack.
const VLM_PROXY_TIMEOUT: Duration = Duration::from_secs(300);
const VLM_PROXY_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Path the page posts its maps to for a `.rl` download.
pub const RL_EXPORT_PATH: &str = "/api/rl-export";
/// Graphs and photos (base64): a whole History with its photos. Kept under the 100 MB a
/// Cloudflare proxy lets through.
const RL_EXPORT_BODY_LIMIT_BYTES: usize = 96 * 1024 * 1024;
/// `.rl` files built, read or queried at the same time; more requests wait their turn. One at a
/// time: a RelateDB holds its whole graph in memory, about 20 times the `.rl` file's size, and
/// the public site runs in a small container.
const RL_EXPORT_CONCURRENCY: usize = 1;
/// Path the page posts the open map and a Cypher query to.
pub const RL_CYPHER_PATH: &str = "/api/rl-cypher";
/// One map's graph and pins (no photo), as JSON.
const RL_CYPHER_BODY_LIMIT_BYTES: usize = 16 * 1024 * 1024;
/// Path the page posts a `.rl` file to, to get its maps back as browser maps.
pub const RL_IMPORT_PATH: &str = "/api/rl-import";
/// A whole History as a `.rl` file with its photos, with room for a server's database.
const RL_IMPORT_BODY_LIMIT_BYTES: usize = 96 * 1024 * 1024;

/// Settings of the browser-storage site, from the environment (`BrowserSiteConfig::from_env`).
#[derive(Clone, Debug)]
pub struct BrowserSiteConfig {
    pub static_dir: PathBuf,
    /// Upstream OpenAI-compatible chat completions URL; `None` disables VLM stages.
    pub vlm_upstream_url: Option<String>,
    pub vlm_model: String,
    /// Where visitors get an API key or account number for the VLM (shown in the UI).
    pub billing_portal_url: Option<String>,
}

impl BrowserSiteConfig {
    /// `STATIC_DIR` (default `web`), `VLM_URL` or `VLM_ENDPOINT` (or `VLM_PROVIDER`), `VLM_MODEL`
    /// (default `crate::plan::DEFAULT_VLM_MODEL`) and `BILLING_PORTAL_URL`.
    pub fn from_env() -> Self {
        let read = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        Self {
            static_dir: read("STATIC_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("web")),
            vlm_upstream_url: read("VLM_URL")
                .or_else(|| read("VLM_ENDPOINT"))
                .or_else(|| read("VLM_PROVIDER").and_then(|provider| crate::plan::vlm_provider_url(&provider).map(str::to_string)))
                .map(|url| crate::plan::normalize_chat_completions_url(&url)),
            vlm_model: read("VLM_MODEL").unwrap_or_else(|| crate::plan::DEFAULT_VLM_MODEL.to_string()),
            billing_portal_url: read("BILLING_PORTAL_URL"),
        }
    }

    /// The `RUNTIME_CONFIG` object the page reads from `/js/runtime-config.js`.
    pub fn runtime_config_json(&self) -> JsonValue {
        let vlm_enabled = self.vlm_upstream_url.is_some();
        json!({
            "storage": "browser",
            "vlmUrl": if vlm_enabled { VLM_PROXY_PATH } else { "" },
            "vlmModel": if vlm_enabled { self.vlm_model.as_str() } else { "" },
            "vlmKeyRequired": vlm_enabled,
            "billingPortalUrl": self.billing_portal_url.clone().unwrap_or_default(),
        })
    }
}

/// True when `TRAILGRAPH_MODE` asks for the browser-storage site.
pub fn browser_mode_requested() -> bool {
    std::env::var("TRAILGRAPH_MODE")
        .map(|mode| mode.trim().eq_ignore_ascii_case("browser"))
        .unwrap_or(false)
}

#[derive(Clone)]
struct BrowserSiteState {
    config: Arc<BrowserSiteConfig>,
    http_client: reqwest::Client,
    rl_export_slots: Arc<tokio::sync::Semaphore>,
}

#[derive(serde::Deserialize)]
struct RlExportRequest {
    maps: Vec<crate::graph::BrowserMap>,
}

/// Router of the browser-storage site. Fails only when the HTTP client cannot be built.
pub fn build_browser_router(config: BrowserSiteConfig) -> Result<Router, String> {
    let http_client = http_client::client_builder()?
        .connect_timeout(VLM_PROXY_CONNECT_TIMEOUT)
        .timeout(VLM_PROXY_TIMEOUT)
        .build()
        .map_err(|error| format!("build VLM proxy client: {error}"))?;
    let state = BrowserSiteState {
        config: Arc::new(config),
        http_client,
        rl_export_slots: Arc::new(tokio::sync::Semaphore::new(RL_EXPORT_CONCURRENCY)),
    };
    Ok(Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/js/runtime-config.js", get(runtime_config_handler))
        .route(
            VLM_PROXY_PATH,
            post(vlm_proxy_handler).layer(DefaultBodyLimit::max(VLM_PROXY_BODY_LIMIT_BYTES)),
        )
        .route(
            RL_EXPORT_PATH,
            post(rl_export_handler).layer(DefaultBodyLimit::max(RL_EXPORT_BODY_LIMIT_BYTES)),
        )
        .route(
            RL_CYPHER_PATH,
            post(rl_cypher_handler).layer(DefaultBodyLimit::max(RL_CYPHER_BODY_LIMIT_BYTES)),
        )
        .route(
            RL_IMPORT_PATH,
            post(rl_import_handler).layer(DefaultBodyLimit::max(RL_IMPORT_BODY_LIMIT_BYTES)),
        )
        .route("/api/{*rest}", axum::routing::any(api_not_available_handler))
        .fallback(static_handler)
        .layer(middleware::from_fn(cors_middleware))
        .with_state(state))
}

fn error_response(status: StatusCode, message: impl ToString) -> Response {
    (status, Json(json!({ "error": { "message": message.to_string() } }))).into_response()
}

async fn runtime_config_handler(State(state): State<BrowserSiteState>) -> Response {
    let body = format!(
        "// Served by the TrailGraph browser-storage site (TRAILGRAPH_MODE=browser).\nexport const RUNTIME_CONFIG = Object.freeze({});\n",
        state.config.runtime_config_json()
    );
    Response::builder()
        .header(header::CONTENT_TYPE, "text/javascript")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(body))
        .unwrap()
}

async fn api_not_available_handler() -> Response {
    error_response(
        StatusCode::NOT_FOUND,
        "not available on this site: maps are stored in your browser",
    )
}

async fn static_handler(State(state): State<BrowserSiteState>, uri: Uri) -> Response {
    serve_static_file(&state.config.static_dir, &uri).await
}

/// Build a `.rl` file from the visitor's maps; nothing is kept once it is sent.
async fn rl_export_handler(State(state): State<BrowserSiteState>, body: Bytes) -> Response {
    let request: RlExportRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, format!("maps are not valid: {error}")),
    };
    let Ok(_slot) = state.rl_export_slots.acquire().await else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "export is shutting down");
    };
    let scratch_root = std::env::temp_dir();
    let built = tokio::task::spawn_blocking(move || {
        crate::graph::build_database_file_from_browser_maps(&request.maps, &scratch_root)
    })
    .await;
    match built {
        Ok(Ok(database_bytes)) => Response::builder()
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", crate::graph::BROWSER_DATABASE_FILE_NAME),
            )
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(database_bytes))
            .unwrap(),
        Ok(Err(message)) => error_response(StatusCode::UNPROCESSABLE_ENTITY, message),
        Err(join_error) => {
            eprintln!("[rl-export] task failed: {join_error}");
            error_response(StatusCode::INTERNAL_SERVER_ERROR, "building the database failed")
        }
    }
}

/// Request of `POST /api/rl-cypher`: the open map (`buildBrowserDatabaseExport`'s shape) and the query.
#[derive(serde::Deserialize)]
struct RlCypherRequest {
    map: crate::graph::BrowserMap,
    query: String,
    #[serde(default)]
    params: Option<JsonValue>,
}

/// Run a read-only Cypher query on the visitor's open map, in a database that lives only for
/// this request (`graph::run_browser_map_cypher`). The reply is the one of the server's
/// `POST /api/maps/{id}/cypher`.
async fn rl_cypher_handler(State(state): State<BrowserSiteState>, body: Bytes) -> Response {
    let request: RlCypherRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, format!("query request is not valid: {error}")),
    };
    let Ok(_slot) = state.rl_export_slots.acquire().await else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "queries are shutting down");
    };
    let query_result = tokio::task::spawn_blocking(move || {
        crate::graph::run_browser_map_cypher(&request.map, &request.query, request.params)
    })
    .await;
    match query_result {
        Ok(Ok(reply)) => Response::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(reply.to_string()))
            .unwrap(),
        Ok(Err(message)) => error_response(StatusCode::BAD_REQUEST, message),
        Err(join_error) => {
            eprintln!("[rl-cypher] task failed: {join_error}");
            error_response(StatusCode::INTERNAL_SERVER_ERROR, "running the query failed")
        }
    }
}

/// Read the maps of an uploaded `.rl` file for the page; nothing is kept once they are sent.
async fn rl_import_handler(State(state): State<BrowserSiteState>, body: Bytes) -> Response {
    let Ok(_slot) = state.rl_export_slots.acquire().await else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "import is shutting down");
    };
    let scratch_root = std::env::temp_dir().join("trailgraph-browser-import");
    let read_result = tokio::task::spawn_blocking(move || {
        let uploaded_database = crate::graph::open_uploaded_database(&body, &scratch_root)?;
        // The database now holds everything: let the upload go before reading it.
        drop(body);
        let import = crate::graph::database_maps_to_browser_maps(&uploaded_database)?;
        drop(uploaded_database);
        Ok::<_, String>((import.reply_json(), import))
    })
    .await;
    let (reply_json, import) = match read_result {
        Ok(Ok(read)) => read,
        Ok(Err(message)) => return error_response(StatusCode::BAD_REQUEST, message),
        Err(join_error) => {
            eprintln!("[rl-import] task failed: {join_error}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "reading the database failed");
        }
    };
    if import.maps_json.is_empty() {
        let reason = import.skipped.first().map(|reason| format!(" ({reason})")).unwrap_or_default();
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, format!("the file holds no maps to import{reason}"));
    }
    if import.maps_json.len() > crate::graph::MAX_BROWSER_MAPS || import.element_count > crate::graph::MAX_BROWSER_GRAPH_ELEMENTS {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "the file is too large for a browser (at most {} maps and {} nodes and edges)",
                crate::graph::MAX_BROWSER_MAPS,
                crate::graph::MAX_BROWSER_GRAPH_ELEMENTS
            ),
        );
    }
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(reply_json))
        .unwrap()
}

/// The bearer credential of a request, if it has a non-empty one.
fn bearer_credential(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, credential) = value.split_once(' ')?;
    let credential = credential.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !credential.is_empty()).then_some(credential)
}

/// The request body with `model` set to the configured model; `Err` when it is not a JSON object.
fn with_configured_model(body: &[u8], model: &str) -> Result<Vec<u8>, String> {
    let mut request_json: JsonValue =
        serde_json::from_slice(body).map_err(|error| format!("request body is not JSON: {error}"))?;
    let request_object = request_json
        .as_object_mut()
        .ok_or_else(|| "request body must be a JSON object".to_string())?;
    request_object.insert("model".into(), JsonValue::String(model.to_string()));
    serde_json::to_vec(&request_json).map_err(|error| format!("encode request: {error}"))
}

async fn vlm_proxy_handler(State(state): State<BrowserSiteState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(upstream_url) = state.config.vlm_upstream_url.as_deref() else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "this site has no VLM configured");
    };
    let Some(credential) = bearer_credential(&headers) else {
        let portal_hint = state
            .config
            .billing_portal_url
            .as_deref()
            .map(|portal_url| format!(" (get one at {portal_url})"))
            .unwrap_or_default();
        return error_response(
            StatusCode::UNAUTHORIZED,
            format!("VLM scans need an API key or account number{portal_hint}"),
        );
    };
    let upstream_body = match with_configured_model(&body, &state.config.vlm_model) {
        Ok(upstream_body) => upstream_body,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let upstream_reply = state
        .http_client
        .post(upstream_url)
        .header(header::AUTHORIZATION, format!("Bearer {credential}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(upstream_body)
        .send()
        .await;
    let upstream_reply = match upstream_reply {
        Ok(upstream_reply) => upstream_reply,
        Err(error) => {
            let status = if error.is_timeout() { StatusCode::GATEWAY_TIMEOUT } else { StatusCode::BAD_GATEWAY };
            eprintln!("[vlm-proxy] upstream request failed: {error}");
            return error_response(status, "the VLM service did not answer");
        }
    };
    let status = StatusCode::from_u16(upstream_reply.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = upstream_reply
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    match upstream_reply.bytes().await {
        Ok(reply_bytes) => Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(reply_bytes))
            .unwrap(),
        Err(error) => {
            eprintln!("[vlm-proxy] reading the upstream reply failed: {error}");
            error_response(StatusCode::BAD_GATEWAY, "the VLM reply was cut off")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn bearer_credential_needs_the_bearer_scheme_and_a_value() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer_credential(&headers), None);
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer bk_123"));
        assert_eq!(bearer_credential(&headers), Some("bk_123"));
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("bearer  4821 0937 5512 7730 "));
        assert_eq!(bearer_credential(&headers), Some("4821 0937 5512 7730"));
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer   "));
        assert_eq!(bearer_credential(&headers), None);
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic dXNlcjpwYXNz"));
        assert_eq!(bearer_credential(&headers), None);
    }

    #[test]
    fn the_configured_model_replaces_the_requested_one() {
        let rewritten = with_configured_model(br#"{"model":"other","messages":[]}"#, "gemma").unwrap();
        let rewritten_json: JsonValue = serde_json::from_slice(&rewritten).unwrap();
        assert_eq!(rewritten_json["model"], "gemma");
        assert_eq!(rewritten_json["messages"], json!([]));
        assert!(with_configured_model(b"[1,2]", "gemma").is_err());
        assert!(with_configured_model(b"not json", "gemma").is_err());
    }

    #[test]
    fn runtime_config_points_the_page_at_the_proxy_only_when_a_vlm_is_set() {
        let mut config = BrowserSiteConfig {
            static_dir: PathBuf::from("web"),
            vlm_upstream_url: Some("http://gateway/v1/chat/completions".into()),
            vlm_model: "gemma".into(),
            billing_portal_url: Some("https://pay.example".into()),
        };
        let runtime_config = config.runtime_config_json();
        assert_eq!(runtime_config["storage"], "browser");
        assert_eq!(runtime_config["vlmUrl"], VLM_PROXY_PATH);
        assert_eq!(runtime_config["vlmModel"], "gemma");
        assert_eq!(runtime_config["vlmKeyRequired"], true);
        assert_eq!(runtime_config["billingPortalUrl"], "https://pay.example");
        config.vlm_upstream_url = None;
        let without_vlm = config.runtime_config_json();
        assert_eq!(without_vlm["vlmUrl"], "");
        assert_eq!(without_vlm["vlmKeyRequired"], false);
    }
}
