//! TrailGraph HTTP server (axum).
//!
//! Serves the static `web/` UI, exposes routing + map-scan APIs, and persists
//! the graph in RelateDB (`trailgraph.rl` under `DATA_DIR`).
//!
//! Environment:
//! - `PORT` (default 3000 locally, 8080 on Fly)
//! - `DATA_DIR` (default `.`, `/data` on Fly volume)
//! - `VLM_ENDPOINT`, `VLM_MODEL`, `VLM_API_KEY` for vision extraction
//! - `CORS_ORIGINS` optional extra comma-separated origins

mod graph;
mod vlm;

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Query, State},
    http::{header, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum::http::Request;
use relate::Database;
use serde::Deserialize;
use serde_json::{json, Value as J};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

// ---------------------------------------------------------------------------
// Paths & shared state
// ---------------------------------------------------------------------------

fn data_dir() -> std::path::PathBuf {
    std::env::var("DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
}

fn db_path() -> std::path::PathBuf {
    data_dir().join("trailgraph.rl")
}

fn credits_path() -> std::path::PathBuf {
    data_dir().join("credits.txt")
}

#[derive(Clone)]
struct App {
    db: Arc<Database>,
    credits: Arc<Mutex<i64>>,
}

fn save_credits(c: i64) {
    let _ = std::fs::write(credits_path(), c.to_string());
}

fn err(code: StatusCode, m: impl ToString) -> Response {
    (code, Json(json!({ "error": m.to_string() }))).into_response()
}

// ---------------------------------------------------------------------------
// CORS (browser / GitHub Pages / Capacitor)
// ---------------------------------------------------------------------------

async fn cors_middleware(req: Request<Body>, next: Next) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let allowed = cors_origin_allowed(&origin);
    if req.method() == Method::OPTIONS {
        let mut res = StatusCode::NO_CONTENT.into_response();
        apply_cors(res.headers_mut(), allowed.then_some(origin.as_str()));
        return res;
    }
    let mut res = next.run(req).await;
    apply_cors(res.headers_mut(), allowed.then_some(origin.as_str()));
    res
}

fn cors_origin_allowed(origin: &str) -> bool {
    if origin.is_empty() {
        return true;
    }
    let o = origin.to_lowercase();
    if o.starts_with("http://localhost")
        || o.starts_with("http://127.0.0.1")
        || o.starts_with("https://localhost")
        || o.starts_with("capacitor://")
        || o.starts_with("ionic://")
        || o.ends_with(".github.io")
        || o.contains(".fly.dev")
    {
        return true;
    }
    if let Ok(extra) = std::env::var("CORS_ORIGINS") {
        return extra.split(',').any(|x| x.trim() == origin);
    }
    false
}

fn apply_cors(headers: &mut axum::http::HeaderMap, origin: Option<&str>) {
    let allow = origin.unwrap_or("*");
    if let Ok(v) = HeaderValue::from_str(allow) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type, authorization"),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("86400"),
    );
}

// ---------------------------------------------------------------------------
// Startup
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);

    let db_file = db_path();
    let fresh = !db_file.exists();
    let db = graph::open(db_file.to_str().unwrap_or("trailgraph.rl")).expect("open trailgraph.rl");
    if fresh {
        let d = graph::seed_demo(&db).expect("seed_demo");
        println!("seeded {}: {} cypher statements", db_file.display(), d.len());
    }

    let credits = std::fs::read_to_string(credits_path())
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(50);

    let app = App {
        db,
        credits: Arc::new(Mutex::new(credits)),
    };

    let router = Router::new()
        .route("/api/route", get(route))
        .route("/api/scan-map", post(scan_map))
        .route("/api/billing/credits", get(credits_get))
        .route("/api/billing/topup", post(topup))
        .route("/health", get(|| async { "ok" }))
        .fallback(static_file)
        .layer(middleware::from_fn(cors_middleware))
        .layer(DefaultBodyLimit::max(40 * 1024 * 1024))
        .with_state(app);

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    println!("TrailGraph on http://{addr} (data_dir={})", dir.display());
    axum::serve(listener, router).await.unwrap();
}

// ---------------------------------------------------------------------------
// Static files from ./web
// ---------------------------------------------------------------------------

async fn static_file(uri: Uri) -> Response {
    let p = uri.path().trim_start_matches('/');
    let p = if p.is_empty() { "index.html" } else { p };
    if p.contains("..") {
        return err(StatusCode::BAD_REQUEST, "bad path");
    }
    match tokio::fs::read(Path::new("web").join(p)).await {
        Ok(bytes) => {
            let content_type = match p.rsplit('.').next().unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" => "text/javascript",
                "css" => "text/css",
                "svg" => "image/svg+xml",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "json" => "application/json",
                _ => "application/octet-stream",
            };
            Response::builder()
                .header(header::CONTENT_TYPE, content_type)
                .body(Body::from(bytes))
                .unwrap()
        }
        Err(_) => err(StatusCode::NOT_FOUND, "not found"),
    }
}

// ---------------------------------------------------------------------------
// GET /api/route — shortest path + full network for the UI
// ---------------------------------------------------------------------------

async fn route(State(a): State<App>, Query(q): Query<HashMap<String, String>>) -> Response {
    let scn = q.get("scenario").cloned().unwrap_or_else(|| "park".into());
    let default = match scn.as_str() {
        "ski" => (36.69800, 137.83300),
        "forest" => (35.78700, 139.02950),
        "subway" => (35.68925, 139.70010),
        "scan" => (35.71737, 139.97467),
        _ => (35.66905, 139.69850),
    };
    let lat = q.get("lat").and_then(|v| v.parse().ok()).unwrap_or(default.0);
    let lon = q.get("lon").and_then(|v| v.parse().ok()).unwrap_or(default.1);
    let step_free = q.get("step_free").map(|v| v == "1" || v == "true");
    let to = q.get("to").cloned();
    let from = q.get("from").cloned();

    // RelateDB is sync; keep the async runtime free with spawn_blocking.
    let db = a.db.clone();
    let res = tokio::task::spawn_blocking(move || {
        graph::route(&db, &scn, lat, lon, step_free, to.as_deref(), from.as_deref())
    })
    .await;

    match res {
        Ok(Ok(j)) => Json(j).into_response(),
        Ok(Err(e)) => err(StatusCode::NOT_FOUND, e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("route task: {e}")),
    }
}

// ---------------------------------------------------------------------------
// Billing stubs (scan credit counter)
// ---------------------------------------------------------------------------

async fn credits_get(State(a): State<App>) -> Json<J> {
    Json(json!({ "credits": *a.credits.lock().unwrap() }))
}

#[derive(Deserialize)]
struct TopUp {
    credits: Option<i64>,
}

async fn topup(State(a): State<App>, body: Option<Json<TopUp>>) -> Json<J> {
    let add = body.and_then(|b| b.0.credits).unwrap_or(10).clamp(1, 1000);
    let mut c = a.credits.lock().unwrap();
    *c += add;
    save_credits(*c);
    Json(json!({ "credits": *c, "added": add, "stub": true }))
}

// ---------------------------------------------------------------------------
// POST /api/scan-map — VLM topology extract + graph insert
// ---------------------------------------------------------------------------

/// Request body from the Transpose Map modal / API clients.
#[derive(Deserialize)]
pub struct Scan {
    pub image_base64: String,
    pub anchor1_px: Option<[f64; 2]>,
    pub anchor1_gps: [f64; 2],
    pub anchor2_px: Option<[f64; 2]>,
    pub anchor2_gps: Option<[f64; 2]>,
    pub scale_m_per_px: Option<f64>,
    pub goal: Option<String>,
    #[allow(dead_code)]
    pub api_key: Option<String>,
    pub img_w: Option<f64>,
    pub img_h: Option<f64>,
    /// When set to "park" or "trail", a demo fallback graph is allowed.
    pub sample: Option<String>,
}

fn refund(a: &App) {
    let mut c = a.credits.lock().unwrap();
    *c += 1;
    save_credits(*c);
}

async fn scan_map(State(a): State<App>, Json(r): Json<Scan>) -> Response {
    // Consume one credit up front; refund on recoverable failure.
    {
        let mut c = a.credits.lock().unwrap();
        if *c <= 0 {
            return err(
                StatusCode::PAYMENT_REQUIRED,
                "no scan credits left; POST /api/billing/topup",
            );
        }
        *c -= 1;
        save_credits(*c);
    }

    let (w, h) = (r.img_w.unwrap_or(1024.0), r.img_h.unwrap_or(768.0));

    let (extraction, engine) = match vlm::call_vlm(&r, w, h).await {
        Ok(e) => (e, "llama-server"),
        Err(why) => {
            eprintln!("[VLM error] {why:#}");
            let is_sample = r
                .sample
                .as_deref()
                .map(|s| s == "park" || s == "trail")
                .unwrap_or(false);
            if is_sample {
                (vlm::fallback(r.sample.as_deref(), w, h), "fallback")
            } else {
                refund(&a);
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("VLM extraction failed: {why}. Tap Retry Scan."),
                );
            }
        }
    };

    let source = if engine == "fallback" {
        "fallback-scan"
    } else {
        "vlm-scan"
    };

    let you_are_here = extraction.you_are_here_px;
    let Some(pin1_px) = r.anchor1_px.or(you_are_here) else {
        refund(&a);
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "no 現在地 marker found; set Pin 1 manually",
        );
    };
    let pin1_gps = (r.anchor1_gps[0], r.anchor1_gps[1]);

    // Need a second anchor (pixel + GPS) or a scale to finish geo-referencing.
    let (pin2_px, pin2_gps) = match (
        r.anchor2_px,
        r.anchor2_gps,
        r.scale_m_per_px.filter(|m| m.is_finite() && *m > 0.0),
    ) {
        (Some(p), Some(g), _) => ((p[0], p[1]), (g[0], g[1])),
        (_, _, Some(meters_per_px)) => {
            let dx = 100.0;
            (
                (pin1_px[0] + dx, pin1_px[1]),
                (
                    pin1_gps.0,
                    pin1_gps.1 + dx * meters_per_px / (111_320.0 * pin1_gps.0.to_radians().cos()),
                ),
            )
        }
        _ => {
            refund(&a);
            return Json(json!({
                "engine": engine,
                "needs_pin2": true,
                "you_are_here_px": you_are_here,
                "anchor1_px": pin1_px,
                "credits_left": *a.credits.lock().unwrap(),
            }))
            .into_response();
        }
    };

    let db = a.db.clone();
    let goal = r.goal.clone();
    let landmark_count = extraction.landmarks.len();
    let junction_count = extraction.junctions.len();
    let path_count = extraction.paths.len();

    let res = tokio::task::spawn_blocking(move || {
        let aff = graph::pixel_to_gps(
            (pin1_px[0], pin1_px[1]),
            pin1_gps,
            pin2_px,
            pin2_gps,
        )?;
        graph::insert_scanned_graph(&db, &extraction, &aff, pin1_gps, source, goal.as_deref())
    })
    .await;

    match res {
        Ok(Ok(diff)) => {
            eprintln!(
                "[scan] insert OK: engine={engine} lm={landmark_count} jn={junction_count} paths={path_count}"
            );
            Json(json!({
                "engine": engine,
                "scenario": "scan",
                "credits_left": *a.credits.lock().unwrap(),
                "landmarks": landmark_count,
                "junctions": junction_count,
                "paths": path_count,
                "cypher_diff": diff,
                "you_are_here_px": you_are_here,
                "anchor1_px": pin1_px,
                "needs_pin2": false,
            }))
            .into_response()
        }
        Ok(Err(e)) => {
            eprintln!("[scan] insert FAILED: {e}");
            refund(&a);
            err(StatusCode::UNPROCESSABLE_ENTITY, e)
        }
        Err(e) => {
            eprintln!("[scan] insert task FAILED: {e}");
            refund(&a);
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("insert task: {e}"),
            )
        }
    }
}
