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

use trailgraph::{graph, vlm};
use trailgraph::vlm::ScanRequest;

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, FromRequest, Multipart, Query, State},
    http::{header, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum::http::Request;
use relate::Database;
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

fn data_dir() -> std::path::PathBuf {
    std::env::var("DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
}

fn database_path() -> std::path::PathBuf {
    data_dir().join("trailgraph.rl")
}

fn credits_path() -> std::path::PathBuf {
    data_dir().join("credits.txt")
}

#[derive(Clone)]
struct AppState {
    database: Arc<Database>,
    credits: Arc<Mutex<i64>>,
}

fn save_credits(credits: i64) {
    let _ = std::fs::write(credits_path(), credits.to_string());
}

fn error_response(status: StatusCode, message: impl ToString) -> Response {
    (status, Json(json!({ "error": message.to_string() }))).into_response()
}

async fn cors_middleware(request: Request<Body>, next: Next) -> Response {
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let origin_allowed = cors_origin_allowed(&origin);
    if request.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        apply_cors(
            response.headers_mut(),
            origin_allowed.then_some(origin.as_str()),
        );
        return response;
    }
    let mut response = next.run(request).await;
    apply_cors(
        response.headers_mut(),
        origin_allowed.then_some(origin.as_str()),
    );
    response
}

fn cors_origin_allowed(origin: &str) -> bool {
    if origin.is_empty() {
        return true;
    }
    let origin_lower = origin.to_lowercase();
    if origin_lower.starts_with("http://localhost")
        || origin_lower.starts_with("http://127.0.0.1")
        || origin_lower.starts_with("https://localhost")
        || origin_lower.starts_with("capacitor://")
        || origin_lower.starts_with("ionic://")
        || origin_lower.ends_with(".github.io")
        || origin_lower.contains(".fly.dev")
    {
        return true;
    }
    if let Ok(extra_origins) = std::env::var("CORS_ORIGINS") {
        return extra_origins.split(',').any(|entry| entry.trim() == origin);
    }
    false
}

fn apply_cors(headers: &mut axum::http::HeaderMap, origin: Option<&str>) {
    let allow_origin = origin.unwrap_or("*");
    if let Ok(header_value) = HeaderValue::from_str(allow_origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header_value);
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

#[tokio::main]
async fn main() {
    let data_directory = data_dir();
    let _ = std::fs::create_dir_all(&data_directory);

    let database_file = database_path();
    let is_fresh_database = !database_file.exists();
    let database =
        graph::open(database_file.to_str().unwrap_or("trailgraph.rl")).expect("open trailgraph.rl");
    if is_fresh_database {
        let statements = graph::seed_demo(&database).expect("seed_demo");
        println!(
            "seeded {}: {} cypher statements",
            database_file.display(),
            statements.len()
        );
    }

    let credits = std::fs::read_to_string(credits_path())
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(50);

    let app_state = AppState {
        database,
        credits: Arc::new(Mutex::new(credits)),
    };

    let router = Router::new()
        .route("/api/route", get(route_handler))
        .route("/api/scan-map", post(scan_map_handler))
        .route("/api/maps", get(list_maps_handler))
        .route("/api/billing/credits", get(credits_get_handler))
        .route("/api/billing/topup", post(topup_handler))
        .route("/health", get(|| async { "ok" }))
        .fallback(static_file_handler)
        .layer(middleware::from_fn(cors_middleware))
        .layer(DefaultBodyLimit::max(40 * 1024 * 1024))
        .with_state(app_state);

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let listen_address = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&listen_address)
        .await
        .expect("bind");
    println!(
        "TrailGraph on http://{listen_address} (data_dir={})",
        data_directory.display()
    );
    axum::serve(listener, router).await.unwrap();
}

async fn static_file_handler(uri: Uri) -> Response {
    let relative_path = uri.path().trim_start_matches('/');
    let relative_path = if relative_path.is_empty() {
        "index.html"
    } else {
        relative_path
    };
    if relative_path.contains("..") {
        return error_response(StatusCode::BAD_REQUEST, "bad path");
    }
    match tokio::fs::read(Path::new("web").join(relative_path)).await {
        Ok(bytes) => {
            let content_type = match relative_path.rsplit('.').next().unwrap_or("") {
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
        Err(_) => error_response(StatusCode::NOT_FOUND, "not found"),
    }
}

async fn route_handler(
    State(app_state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let scenario = query
        .get("scenario")
        .cloned()
        .unwrap_or_else(|| "park".into());
    let default_coordinates = match scenario.as_str() {
        "ski" => (36.69800, 137.83300),
        "forest" => (35.78700, 139.02950),
        "subway" => (35.68925, 139.70010),
        "scan" => (35.71737, 139.97467),
        _ => (35.66905, 139.69850),
    };
    let latitude = query
        .get("lat")
        .and_then(|value| value.parse().ok())
        .unwrap_or(default_coordinates.0);
    let longitude = query
        .get("lon")
        .and_then(|value| value.parse().ok())
        .unwrap_or(default_coordinates.1);
    let require_step_free = query
        .get("step_free")
        .map(|value| value == "1" || value == "true");
    let destination_id = query.get("to").cloned();
    let origin_id = query.get("from").cloned();

    let database = app_state.database.clone();
    let result = tokio::task::spawn_blocking(move || {
        graph::route(
            &database,
            &scenario,
            latitude,
            longitude,
            require_step_free,
            destination_id.as_deref(),
            origin_id.as_deref(),
        )
    })
    .await;

    match result {
        Ok(Ok(json_body)) => Json(json_body).into_response(),
        Ok(Err(message)) => error_response(StatusCode::NOT_FOUND, message),
        Err(join_error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("route task: {join_error}"),
        ),
    }
}

async fn credits_get_handler(State(app_state): State<AppState>) -> Json<JsonValue> {
    Json(json!({ "credits": *app_state.credits.lock().unwrap() }))
}

#[derive(Deserialize)]
struct TopUpRequest {
    credits: Option<i64>,
}

async fn topup_handler(
    State(app_state): State<AppState>,
    body: Option<Json<TopUpRequest>>,
) -> Json<JsonValue> {
    let credits_to_add = body
        .and_then(|payload| payload.0.credits)
        .unwrap_or(10)
        .clamp(1, 1000);
    let mut credits = app_state.credits.lock().unwrap();
    *credits += credits_to_add;
    save_credits(*credits);
    Json(json!({ "credits": *credits, "added": credits_to_add, "stub": true }))
}

fn refund_credit(app_state: &AppState) {
    let mut credits = app_state.credits.lock().unwrap();
    *credits += 1;
    save_credits(*credits);
}

fn parse_lat_lon(s: &str) -> Result<[f64; 2], String> {
    let parts: Vec<&str> = s.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!("expected lat,lon got {s}"));
    }
    let lat: f64 = parts[0].parse().map_err(|e| format!("lat: {e}"))?;
    let lon: f64 = parts[1].parse().map_err(|e| format!("lon: {e}"))?;
    Ok([lat, lon])
}

fn parse_xy(s: &str) -> Result<[f64; 2], String> {
    let parts: Vec<&str> = s.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!("expected x,y got {s}"));
    }
    let x: f64 = parts[0].parse().map_err(|e| format!("x: {e}"))?;
    let y: f64 = parts[1].parse().map_err(|e| format!("y: {e}"))?;
    Ok([x, y])
}

fn new_map_id() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("scan-{secs}")
}

fn record_map_metadata(
    database: &Database,
    map_id: &str,
    name: &str,
    center_lat: f64,
    center_lon: f64,
) -> Result<(), String> {
    let mut conn = database.connect().map_err(|e| e.to_string())?;
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let q = format!(
        "CREATE (m:MapRecord {{id: '{}', name: '{}', created_at: {}, center_lat: {:.8}, center_lon: {:.8}, scn: '{}'}}) ",
        map_id.replace('\'', "\\'"),
        name.replace('\'', "\\'"),
        created,
        center_lat,
        center_lon,
        map_id.replace('\'', "\\'"),
    );
    conn.query(&q).map_err(|e| e.to_string())?;
    database.checkpoint().map_err(|e| e.to_string())?;
    Ok(())
}

async fn list_maps_handler(State(app_state): State<AppState>) -> Response {
    let database = app_state.database.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut conn = database.connect().map_err(|e| e.to_string())?;
        let qr = conn
            .query(
                "MATCH (m:MapRecord) RETURN m.id AS id, m.name AS name, m.created_at AS created_at, m.center_lat AS center_lat, m.center_lon AS center_lon ORDER BY m.created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let columns = qr.header.columns;
        let mut maps = Vec::new();
        for row in qr.rows {
            let map: HashMap<String, relate::Value> = columns.iter().cloned().zip(row).collect();
            let as_str = |key: &str| -> String {
                map.get(key)
                    .map(|v| match v {
                        relate::Value::String(s) => s.to_string(),
                        other => format!("{other}").trim_matches('"').to_string(),
                    })
                    .unwrap_or_default()
            };
            let as_i64 = |key: &str| -> i64 {
                map.get(key)
                    .and_then(|v| match v {
                        relate::Value::Int(i) => Some(*i),
                        relate::Value::Float(f) => Some(*f as i64),
                        _ => None,
                    })
                    .unwrap_or(0)
            };
            let as_f64 = |key: &str| -> f64 {
                map.get(key)
                    .and_then(|v| match v {
                        relate::Value::Float(f) => Some(*f),
                        relate::Value::Int(i) => Some(*i as f64),
                        _ => None,
                    })
                    .unwrap_or(0.0)
            };
            maps.push(json!({
                "id": as_str("id"),
                "name": as_str("name"),
                "created_at": as_i64("created_at"),
                "center_lat": as_f64("center_lat"),
                "center_lon": as_f64("center_lon"),
            }));
        }
        Ok::<_, String>(maps)
    })
    .await;

    match result {
        Ok(Ok(maps)) => Json(json!({ "maps": maps })).into_response(),
        Ok(Err(msg)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, msg),
        Err(e) => error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("list maps: {e}")),
    }
}

async fn run_scan(
    app_state: AppState,
    scan_request: ScanRequest,
    map_name: Option<String>,
) -> Response {
    {
        let mut credits = app_state.credits.lock().unwrap();
        if *credits <= 0 {
            return error_response(
                StatusCode::PAYMENT_REQUIRED,
                "no scan credits left; POST /api/billing/topup",
            );
        }
        *credits -= 1;
        save_credits(*credits);
    }

    let (image_width, image_height) = (
        scan_request.img_w.unwrap_or(1024.0),
        scan_request.img_h.unwrap_or(768.0),
    );

    let (extraction, engine) = match vlm::call_vlm(&scan_request, image_width, image_height).await {
        Ok(extraction) => (extraction, "llama-server"),
        Err(reason) => {
            eprintln!("[VLM error] {reason:#}");
            let is_sample = scan_request
                .sample
                .as_deref()
                .map(|name| name == "park" || name == "trail")
                .unwrap_or(false);
            if is_sample {
                (
                    vlm::fallback(scan_request.sample.as_deref(), image_width, image_height),
                    "fallback",
                )
            } else {
                refund_credit(&app_state);
                return error_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("VLM extraction failed: {reason}. Tap Retry Scan."),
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
    let anchor1_pixel = scan_request
        .anchor1_px
        .or(you_are_here)
        .unwrap_or([0.25 * image_width, 0.5 * image_height]);
    let anchor1_gps = (scan_request.anchor1_gps[0], scan_request.anchor1_gps[1]);

    let (anchor2_pixel, anchor2_gps) = match (
        scan_request.anchor2_px,
        scan_request.anchor2_gps,
        scan_request
            .scale_m_per_px
            .filter(|meters| meters.is_finite() && *meters > 0.0),
    ) {
        (Some(pixel), Some(gps), _) => ((pixel[0], pixel[1]), (gps[0], gps[1])),
        (None, Some(gps), _) => ((0.75 * image_width, 0.5 * image_height), (gps[0], gps[1])),
        (_, _, Some(meters_per_pixel)) => {
            let delta_x = 100.0;
            (
                (anchor1_pixel[0] + delta_x, anchor1_pixel[1]),
                (
                    anchor1_gps.0,
                    anchor1_gps.1
                        + delta_x * meters_per_pixel
                            / (111_320.0 * anchor1_gps.0.to_radians().cos()),
                ),
            )
        }
        _ => {
            refund_credit(&app_state);
            return Json(json!({
                "engine": engine,
                "needs_pin2": true,
                "you_are_here_px": you_are_here,
                "anchor1_px": anchor1_pixel,
                "credits_left": *app_state.credits.lock().unwrap(),
            }))
            .into_response();
        }
    };

    let map_id = new_map_id();
    let display_name = map_name.unwrap_or_else(|| map_id.clone());
    let database = app_state.database.clone();
    let goal = scan_request.goal.clone();
    let landmark_count = extraction.landmarks.len();
    let junction_count = extraction.junctions.len();
    let path_count = extraction.paths.len();
    let map_id_for_task = map_id.clone();
    let display_name_for_task = display_name.clone();

    let result = tokio::task::spawn_blocking(move || {
        let transform = graph::pixel_to_gps(
            (anchor1_pixel[0], anchor1_pixel[1]),
            anchor1_gps,
            anchor2_pixel,
            anchor2_gps,
        )?;
        let cypher_diff = graph::insert_scanned_graph(
            &database,
            &extraction,
            &transform,
            anchor1_gps,
            source,
            goal.as_deref(),
            &map_id_for_task,
        )?;
        let center_lat = (anchor1_gps.0 + anchor2_gps.0) / 2.0;
        let center_lon = (anchor1_gps.1 + anchor2_gps.1) / 2.0;
        record_map_metadata(
            &database,
            &map_id_for_task,
            &display_name_for_task,
            center_lat,
            center_lon,
        )?;
        let mut geo_nodes = Vec::new();
        for lm in &extraction.landmarks {
            let (lat, lon) = transform.apply((lm.x, lm.y));
            geo_nodes.push(json!({
                "id": lm.id, "name": lm.name, "kind": lm.kind, "lat": lat, "lon": lon,
            }));
        }
        for j in &extraction.junctions {
            let (lat, lon) = transform.apply((j.x, j.y));
            geo_nodes.push(json!({
                "id": j.id, "name": j.id, "kind": "junction", "lat": lat, "lon": lon,
            }));
        }
        Ok::<_, String>((cypher_diff, geo_nodes))
    })
    .await;

    match result {
        Ok(Ok((cypher_diff, geo_nodes))) => {
            eprintln!(
                "[scan] insert OK: map_id={map_id} engine={engine} landmarks={landmark_count} junctions={junction_count} paths={path_count}"
            );
            Json(json!({
                "engine": engine,
                "map_id": map_id,
                "scenario": map_id,
                "name": display_name,
                "credits_left": *app_state.credits.lock().unwrap(),
                "landmarks": landmark_count,
                "junctions": junction_count,
                "paths": path_count,
                "cypher_diff": cypher_diff,
                "network": { "nodes": geo_nodes },
                "you_are_here_px": you_are_here,
                "anchor1_px": anchor1_pixel,
                "needs_pin2": false,
            }))
            .into_response()
        }
        Ok(Err(message)) => {
            eprintln!("[scan] insert FAILED: {message}");
            refund_credit(&app_state);
            error_response(StatusCode::UNPROCESSABLE_ENTITY, message)
        }
        Err(join_error) => {
            eprintln!("[scan] insert task FAILED: {join_error}");
            refund_credit(&app_state);
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("insert task: {join_error}"),
            )
        }
    }
}

async fn scan_map_handler(
    State(app_state): State<AppState>,
    request: Request<Body>,
) -> Response {
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    if content_type.starts_with("multipart/form-data") {
        return scan_map_multipart(app_state, request).await;
    }

    let body_bytes = match axum::body::to_bytes(request.into_body(), 40 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return error_response(StatusCode::BAD_REQUEST, format!("read body: {e}"));
        }
    };
    let scan_request: ScanRequest = match serde_json::from_slice(&body_bytes) {
        Ok(r) => r,
        Err(e) => {
            return error_response(StatusCode::BAD_REQUEST, format!("json: {e}"));
        }
    };
    run_scan(app_state, scan_request, None).await
}

async fn scan_map_multipart(app_state: AppState, request: Request<Body>) -> Response {
    let mut multipart = match Multipart::from_request(request, &app_state).await {
        Ok(m) => m,
        Err(e) => {
            return error_response(StatusCode::BAD_REQUEST, format!("multipart parse: {e}"));
        }
    };

    let mut image_bytes: Option<Vec<u8>> = None;
    let mut pin1_gps: Option<[f64; 2]> = None;
    let mut pin2_gps: Option<[f64; 2]> = None;
    let mut pin1_px: Option<[f64; 2]> = None;
    let mut pin2_px: Option<[f64; 2]> = None;
    let mut name: Option<String> = None;
    let mut goal: Option<String> = None;
    let mut sample: Option<String> = None;

    loop {
        match multipart.next_field().await {
            Ok(Some(field)) => {
                let field_name = field.name().unwrap_or("").to_string();
                match field_name.as_str() {
                    "image" => match field.bytes().await {
                        Ok(b) => image_bytes = Some(b.to_vec()),
                        Err(e) => {
                            return error_response(
                                StatusCode::BAD_REQUEST,
                                format!("image field: {e}"),
                            );
                        }
                    },
                    "pin1_gps" | "anchor1_gps" => {
                        let text = field.text().await.unwrap_or_default();
                        match parse_lat_lon(&text) {
                            Ok(v) => pin1_gps = Some(v),
                            Err(e) => return error_response(StatusCode::BAD_REQUEST, e),
                        }
                    }
                    "pin2_gps" | "anchor2_gps" => {
                        let text = field.text().await.unwrap_or_default();
                        match parse_lat_lon(&text) {
                            Ok(v) => pin2_gps = Some(v),
                            Err(e) => return error_response(StatusCode::BAD_REQUEST, e),
                        }
                    }
                    "pin1_px" | "anchor1_px" => {
                        let text = field.text().await.unwrap_or_default();
                        match parse_xy(&text) {
                            Ok(v) => pin1_px = Some(v),
                            Err(e) => return error_response(StatusCode::BAD_REQUEST, e),
                        }
                    }
                    "pin2_px" | "anchor2_px" => {
                        let text = field.text().await.unwrap_or_default();
                        match parse_xy(&text) {
                            Ok(v) => pin2_px = Some(v),
                            Err(e) => return error_response(StatusCode::BAD_REQUEST, e),
                        }
                    }
                    "name" => name = Some(field.text().await.unwrap_or_default()),
                    "goal" => goal = Some(field.text().await.unwrap_or_default()),
                    "sample" => sample = Some(field.text().await.unwrap_or_default()),
                    _ => {}
                }
            }
            Ok(None) => break,
            Err(e) => {
                return error_response(StatusCode::BAD_REQUEST, format!("multipart field: {e}"));
            }
        }
    }

    let Some(bytes) = image_bytes else {
        return error_response(StatusCode::BAD_REQUEST, "multipart field 'image' is required");
    };
    let Some(a1_gps) = pin1_gps else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "multipart field 'pin1_gps' is required (lat,lon)",
        );
    };

    use base64::Engine as _;
    let image_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);

    let scan_request = ScanRequest {
        image_base64,
        anchor1_px: pin1_px,
        anchor1_gps: a1_gps,
        anchor2_px: pin2_px,
        anchor2_gps: pin2_gps,
        scale_m_per_px: None,
        goal,
        api_key: None,
        img_w: None,
        img_h: None,
        sample,
    };
    run_scan(app_state, scan_request, name).await
}
