//! TrailGraph HTTP server router and handlers (Axum 0.8 + RelateDB).
//!
//! Endpoints:
//! - `POST /api/maps`              — upload map image + GPS anchors -> unified CV/VLM -> RelateDB
//! - `GET  /api/maps`              — list persisted maps in RelateDB
//! - `GET  /api/maps/{id}`         — load saved map metadata, bounds, GeoJSON & graph
//! - `GET  /api/maps/{id}/image`   — serve persisted JPEG image for map overlay
//! - `GET  /api/maps/{id}/export`  — `.trailgraph.json` share bundle (`?image=false` for a light copy)
//! - `POST /api/maps/import`       — merge share-bundle maps into RelateDB (never replaces local data)
//! - `GET  /api/database/export`   — consistent copy of the whole `trailgraph.rl` RelateDB bundle
//! - `POST /api/database/import`   — merge the maps of an uploaded `.rl` file (never replaces local data)
//! - `POST /api/maps/{id}/pois/refresh` — re-extract VLM POIs, project & snap onto RelateDB edges
//! - `POST /api/maps/{id}/cypher`  — execute parameterized OpenCypher queries against map
//! - `POST /api/scan-map`          — compatible map scan endpoint delegating to unified pipeline
//! - `GET  /api/route`             — distance-weighted Dijkstra routing over stored graph
//! - `GET  /api/billing/credits`, `POST /api/billing/topup`, `GET /health`
//! - With `TRAILGRAPH_MODE=browser` none of the above: see `server/browser_site.rs`
//! - OpenStreetMap merge (`osm-seed`, `osm-diff`, `osm-review`, `export-osc`, `export-osm`,
//!   `osm-upload` under `/api/maps/{id}/`): see `server/osm_routes.rs`
//! - Edge Mapper field mapping (records, photos, tracks, GPS-log import, AI review, duplicate
//!   check, export, OSM upload under `/api/edge/`): see `server/edge_mapper_routes.rs`

pub mod browser_site;
pub mod demo;
mod edge_mapper_routes;
mod osm_routes;

use crate::osm_diff::{clamp_tolerance, DEFAULT_TOLERANCE_METERS};
use crate::osm_import::{merge_osm_paths, OsmImportSummary};
use crate::plan::{normalize_plan_value, PlanSource, VlmPlan};
use crate::{
    decode_base64_payload, graph, process_map_image, reextract_map_network, ProcessMapRequest,
};
use axum::body::{Body, Bytes};
use base64::Engine;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use relate::Database;
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static MAP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Share bundles may carry several embedded map images.
const IMPORT_BODY_LIMIT_BYTES: usize = 160 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub database: Arc<Database>,
    pub credits: Arc<Mutex<i64>>,
    pub data_dir: PathBuf,
    pub static_dir: PathBuf,
    /// VLM replies kept for reuse (`$DATA_DIR/vlm-cache`, `VLM_CACHE_DIR`; `None` with `VLM_CACHE=off`).
    pub vlm_reply_cache_dir: Option<PathBuf>,
    /// Scans running in the background (`Prefer: respond-async`), by job id.
    map_jobs: Arc<Mutex<HashMap<String, MapJob>>>,
}

/// The RelateDB bundle inside the data dir, and where its exports are assembled.
const DATABASE_FILE_NAME: &str = "trailgraph.rl";
const DATABASE_EXPORT_SCRATCH_DIR: &str = "export-scratch";
const DATABASE_IMPORT_SCRATCH_DIR: &str = "import-scratch";

/// Largest upload (multipart or JSON with a base64 photo) a scan accepts.
const UPLOAD_BODY_LIMIT_BYTES: usize = 40 * 1024 * 1024;
/// How long a finished background scan waits for its client to collect the result.
const FINISHED_MAP_JOB_RETENTION: Duration = Duration::from_secs(60 * 60);

/// A scan started with `Prefer: respond-async`. A phone takes minutes for a ski board (CV plus a
/// VLM request per strip of labels, pictograms and run badges), longer than any HTTP client should
/// hold one request open, so the client polls `GET /api/maps/jobs/{job_id}` instead.
struct MapJob {
    started: Instant,
    finished: Option<FinishedMapJob>,
}

/// What the synchronous call would have answered: its HTTP status and JSON body.
struct FinishedMapJob {
    at: Instant,
    http_status: u16,
    body: JsonValue,
}

impl AppState {
    pub fn open_with_dirs(data_dir: PathBuf, static_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(|error| format!("create data dir: {error}"))?;
        std::fs::create_dir_all(data_dir.join("maps"))
            .map_err(|error| format!("create maps dir: {error}"))?;

        let database_file = data_dir.join(DATABASE_FILE_NAME);
        let database = graph::open(database_file.to_str().unwrap_or(DATABASE_FILE_NAME))?;

        let credits_file = data_dir.join("credits.txt");
        let credits = std::fs::read_to_string(credits_file)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(50);

        Ok(Self {
            database,
            credits: Arc::new(Mutex::new(credits)),
            vlm_reply_cache_dir: crate::vlm_cache::reply_cache_directory_from_env(&data_dir),
            data_dir,
            static_dir,
            map_jobs: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    fn save_credits(&self, credits: i64) {
        let _ = std::fs::write(self.data_dir.join("credits.txt"), credits.to_string());
    }

    fn refund_credit(&self) {
        let mut credits = self.credits.lock().unwrap();
        *credits += 1;
        self.save_credits(*credits);
    }
}

pub fn build_router(app_state: AppState) -> Router {
    edge_mapper_routes::add_edge_mapper_routes(osm_routes::add_osm_routes(Router::new()))
        .route("/api/route", get(route_handler))
        .route(
            "/api/maps",
            get(list_maps_handler)
                .post(create_map_handler)
                .delete(delete_all_maps_handler),
        )
        .route(
            "/api/maps/{id}",
            get(get_map_handler).delete(delete_map_handler),
        )
        .route("/api/maps/jobs/{job_id}", get(map_job_handler))
        .route(
            "/api/maps/import",
            post(import_maps_handler).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT_BYTES)),
        )
        .route("/api/maps/{id}/export", get(export_map_handler))
        .route("/api/database/export", get(export_database_handler))
        .route(
            "/api/database/import",
            post(import_database_handler).layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT_BYTES)),
        )
        .route("/api/maps/{id}/image", get(get_map_image_handler))
        .route("/api/maps/{id}/original-image", get(get_map_original_image_handler))
        .route("/api/maps/{id}/pois/refresh", post(refresh_map_pois_handler))
        .route("/api/maps/{id}/reextract", post(reextract_map_handler))
        .route("/api/maps/{id}/cypher", post(map_cypher_handler))
        .route("/api/scan-map", post(scan_map_handler))
        .route("/api/billing/credits", get(credits_get_handler))
        .route("/api/billing/topup", post(topup_handler))
        .route("/health", get(|| async { "ok" }))
        .fallback(static_file_handler)
        .layer(middleware::from_fn(cors_middleware))
        .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT_BYTES))
        .with_state(app_state)
}

fn error_response(status: StatusCode, message: impl ToString) -> Response {
    (status, Json(json!({ "error": message.to_string() }))).into_response()
}

pub(crate) async fn cors_middleware(request: Request<Body>, next: Next) -> Response {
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

fn apply_cors(headers: &mut HeaderMap, origin: Option<&str>) {
    let allow_origin = origin.unwrap_or("*");
    if let Ok(header_value) = HeaderValue::from_str(allow_origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header_value);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type, authorization, prefer"),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("86400"),
    );
}

async fn static_file_handler(State(app_state): State<AppState>, uri: Uri) -> Response {
    serve_static_file(&app_state.static_dir, &uri).await
}

/// A file under `static_dir` for the request path (`/` is `index.html`), or a JSON 404.
pub(crate) async fn serve_static_file(static_dir: &std::path::Path, uri: &Uri) -> Response {
    let relative_path = uri.path().trim_start_matches('/');
    let relative_path = if relative_path.is_empty() {
        "index.html"
    } else {
        relative_path
    };
    if relative_path.contains("..") {
        return error_response(StatusCode::BAD_REQUEST, "bad path");
    }
    match tokio::fs::read(static_dir.join(relative_path)).await {
        Ok(bytes) => {
            let content_type = match relative_path.rsplit('.').next().unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" | "mjs" => "text/javascript",
                "css" => "text/css",
                "svg" => "image/svg+xml",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "json" => "application/json",
                "webmanifest" => "application/manifest+json",
                "woff2" => "font/woff2",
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
    let max_difficulty = query
        .get("max_difficulty")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let destination_id = query.get("to").cloned();
    let origin_id = query.get("from").cloned();
    // Smart Search: route only over the matching edges (JSON text, see graph::PathFilter).
    let path_filter = query
        .get("path_filter")
        .and_then(|text| graph::PathFilter::from_json_text(text));
    // A temporary destination (dropped pin): `to_lat` + `to_lon` instead of `to`. It is routed
    // to in this request only and never stored.
    let destination_point = match (query.get("to_lat"), query.get("to_lon")) {
        (None, None) => None,
        (Some(latitude_text), Some(longitude_text)) => {
            match (latitude_text.trim().parse::<f64>(), longitude_text.trim().parse::<f64>()) {
                (Ok(destination_latitude), Ok(destination_longitude)) => {
                    Some((destination_latitude, destination_longitude))
                }
                _ => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "to_lat and to_lon must be numbers".to_string(),
                    )
                }
            }
        }
        _ => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "a temporary destination needs both to_lat and to_lon".to_string(),
            )
        }
    };
    if destination_point.is_some() && destination_id.is_some() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "give either to (a graph node) or to_lat/to_lon (a temporary destination), not both"
                .to_string(),
        );
    }

    let database = app_state.database.clone();
    let result = tokio::task::spawn_blocking(move || match destination_point {
        Some((destination_latitude, destination_longitude)) => graph::route_to_point(
            &database,
            &scenario,
            latitude,
            longitude,
            require_step_free,
            max_difficulty.as_deref(),
            path_filter.as_ref(),
            destination_latitude,
            destination_longitude,
            origin_id.as_deref(),
        )
        .map_err(|message| (StatusCode::BAD_REQUEST, message)),
        None => graph::route_with_path_filter(
            &database,
            &scenario,
            latitude,
            longitude,
            require_step_free,
            max_difficulty.as_deref(),
            path_filter.as_ref(),
            destination_id.as_deref(),
            origin_id.as_deref(),
        )
        .map_err(|message| (StatusCode::NOT_FOUND, message)),
    })
    .await;

    match result {
        Ok(Ok(json_body)) => Json(json_body).into_response(),
        Ok(Err((status, message))) => error_response(status, message),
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
    app_state.save_credits(*credits);
    Json(json!({ "credits": *credits, "added": credits_to_add, "stub": true }))
}

async fn list_maps_handler(State(app_state): State<AppState>) -> Response {
    let database = app_state.database.clone();
    let result = tokio::task::spawn_blocking(move || graph::list_map_records(&database)).await;
    match result {
        Ok(Ok(maps)) => Json(json!({ "maps": maps })).into_response(),
        Ok(Err(message)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("list maps task: {join_error}"),
        ),
    }
}

async fn get_map_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
) -> Response {
    let database = app_state.database.clone();
    let result =
        tokio::task::spawn_blocking(move || graph::load_map_record_and_graph(&database, &map_id))
            .await;
    match result {
        Ok(Ok(Some(payload))) => Json(payload).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "map not found"),
        Ok(Err(message)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("get map task: {join_error}"),
        ),
    }
}

/// Remove a deleted map's stored images (the map image and, for a rectified map, its original
/// photo) from `$DATA_DIR`, ignoring files that are already gone.
async fn remove_deleted_map_image(data_dir: &std::path::Path, deleted: &graph::DeletedMapRecord) {
    for relative_path in [deleted.image_path.as_deref(), deleted.original_image_path.as_deref()].into_iter().flatten() {
        if relative_path.contains("..") {
            continue;
        }
        let disk_path = data_dir.join(relative_path);
        if let Err(error) = tokio::fs::remove_file(&disk_path).await {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "delete map {}: could not remove image {}: {error}",
                    deleted.map_id,
                    disk_path.display()
                );
            }
        }
    }
}

async fn delete_map_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
) -> Response {
    let database = app_state.database.clone();
    let id_for_query = map_id.clone();
    let result =
        tokio::task::spawn_blocking(move || graph::delete_map_record(&database, &id_for_query))
            .await;
    match result {
        Ok(Ok(Some(deleted))) => {
            remove_deleted_map_image(&app_state.data_dir, &deleted).await;
            Json(json!({ "deleted": [deleted.map_id] })).into_response()
        }
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "map not found"),
        Ok(Err(message)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("delete map task: {join_error}"),
        ),
    }
}

async fn delete_all_maps_handler(State(app_state): State<AppState>) -> Response {
    let database = app_state.database.clone();
    let result =
        tokio::task::spawn_blocking(move || graph::delete_all_map_records(&database)).await;
    match result {
        Ok(Ok(deleted_records)) => {
            for deleted in &deleted_records {
                remove_deleted_map_image(&app_state.data_dir, deleted).await;
            }
            let deleted_ids: Vec<&str> = deleted_records
                .iter()
                .map(|deleted| deleted.map_id.as_str())
                .collect();
            Json(json!({ "deleted": deleted_ids })).into_response()
        }
        Ok(Err(message)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("delete all maps task: {join_error}"),
        ),
    }
}

async fn get_map_image_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
) -> Response {
    let database = app_state.database.clone();
    let id_for_query = map_id.clone();
    let path_result =
        tokio::task::spawn_blocking(move || graph::get_map_image_path(&database, &id_for_query))
            .await;

    let relative_path = match path_result {
        Ok(Ok(Some(path))) => path,
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "map image not found"),
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("get image task: {join_error}"),
            );
        }
    };

    if relative_path.contains("..") {
        return error_response(StatusCode::BAD_REQUEST, "invalid stored image path");
    }

    let disk_path = app_state.data_dir.join(&relative_path);
    match tokio::fs::read(&disk_path).await {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, crate::stored_image_format(&bytes).1)
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => error_response(StatusCode::NOT_FOUND, "map image file missing on disk"),
    }
}

/// `GET /api/maps/{id}/original-image`: the original (unwarped) photo of a rectified map, which
/// the client's Map view draws in its own pixel space (404 for maps without one).
async fn get_map_original_image_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
) -> Response {
    let database = app_state.database.clone();
    let lookup = tokio::task::spawn_blocking(move || graph::load_original_image(&database, &map_id)).await;
    let original = match lookup {
        Ok(Ok(Some(original))) => original,
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "map has no original photo"),
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("original image task: {join_error}"));
        }
    };
    if original.image_path.contains("..") {
        return error_response(StatusCode::BAD_REQUEST, "invalid stored image path");
    }
    match tokio::fs::read(app_state.data_dir.join(&original.image_path)).await {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, crate::stored_image_format(&bytes).1)
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => error_response(StatusCode::NOT_FOUND, "original photo missing on disk"),
    }
}

#[derive(Deserialize, Default)]
struct ExportQuery {
    /// Embed the stored map image as base64 (default `true`).
    image: Option<bool>,
}

/// `GET /api/maps/{id}/export`: a one-map share bundle with the `:MapRecord`, every scoped
/// node and relationship, and (unless `?image=false`) the stored image (JPEG, or PNG for a rectified map) as base64.
/// `GET /api/database/export`: the whole RelateDB as a self-contained `.rl` bundle (every map,
/// path, node, edge and POI), with each map's photos from `maps/` added as `:MapImage` nodes.
async fn export_database_handler(State(app_state): State<AppState>) -> Response {
    let database = app_state.database.clone();
    let database_file = app_state.data_dir.join(DATABASE_FILE_NAME);
    let scratch_dir = app_state.data_dir.join(DATABASE_EXPORT_SCRATCH_DIR);
    let data_dir = app_state.data_dir.clone();
    let export_result = tokio::task::spawn_blocking(move || {
        let bundle_bytes = graph::export_database_bundle(&database, &database_file, &scratch_dir)?;
        let images = stored_map_images(&data_dir, &graph::map_image_paths(&database)?);
        graph::add_map_images_to_bundle(&bundle_bytes, &images, &scratch_dir)
    })
    .await;
    let bundle_bytes = match export_result {
        Ok(Ok(bundle_bytes)) => bundle_bytes,
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database export task: {join_error}"),
            )
        }
    };
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{DATABASE_FILE_NAME}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bundle_bytes,
    )
        .into_response()
}

async fn export_map_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    Query(export_query): Query<ExportQuery>,
) -> Response {
    let database = app_state.database.clone();
    let id_for_query = map_id.clone();
    let export_result =
        tokio::task::spawn_blocking(move || graph::export_map_bundle_entry(&database, &id_for_query)).await;
    let export = match export_result {
        Ok(Ok(Some(export))) => export,
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "map not found"),
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("export task: {join_error}"),
            )
        }
    };

    let mut entry = export.entry;
    let include_image = export_query.image.unwrap_or(true);
    let image_value = match export.image_path.filter(|path| include_image && !path.contains("..")) {
        Some(relative_path) => match tokio::fs::read(app_state.data_dir.join(&relative_path)).await {
            Ok(bytes) => json!({
                "mime": crate::stored_image_format(&bytes).1,
                "base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            }),
            Err(_) => JsonValue::Null,
        },
        None => JsonValue::Null,
    };
    entry["image"] = image_value;
    if include_image {
        if let Some(relative_path) = export.original_image_path.filter(|path| !path.contains("..")) {
            if let Ok(bytes) = tokio::fs::read(app_state.data_dir.join(&relative_path)).await {
                entry["original_image"] = json!({
                    "mime": crate::stored_image_format(&bytes).1,
                    "base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
                });
            }
        }
    }

    Json(json!({
        "format": graph::SHARE_BUNDLE_FORMAT,
        "version": graph::SHARE_BUNDLE_VERSION,
        "exported_at": current_epoch_seconds(),
        "maps": [entry],
    }))
    .into_response()
}

/// Image bytes of a bundle entry (`image.base64`, optionally a `data:` URL).
fn decode_bundle_image(entry: &JsonValue) -> Option<Vec<u8>> {
    let encoded = entry.get("image")?.get("base64")?.as_str()?;
    decode_base64_payload(encoded).ok().filter(|bytes| !bytes.is_empty())
}

/// `POST /api/maps/import`: merge the maps of a share bundle (or a single bundle entry)
/// into RelateDB. Existing maps, nodes, relationships and images are never replaced.
async fn import_maps_handler(State(app_state): State<AppState>, body: Bytes) -> Response {
    let bundle: JsonValue = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, format!("invalid JSON: {error}")),
    };
    if let Some(format) = bundle.get("format").and_then(JsonValue::as_str) {
        if format != graph::SHARE_BUNDLE_FORMAT {
            return error_response(
                StatusCode::BAD_REQUEST,
                format!("unsupported bundle format '{format}'"),
            );
        }
    }
    let entries: Vec<JsonValue> = match bundle.get("maps").and_then(JsonValue::as_array) {
        Some(maps) => maps.clone(),
        None if bundle.get("map").is_some() => vec![bundle.clone()],
        None => return error_response(StatusCode::BAD_REQUEST, "bundle has no `maps` array"),
    };
    if entries.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "bundle contains no maps");
    }

    let pending_imports = entries
        .into_iter()
        .map(|entry| {
            let image_bytes = decode_bundle_image(&entry);
            let original_image_bytes = entry
                .get("original_image")
                .and_then(|image| image.get("base64"))
                .and_then(JsonValue::as_str)
                .and_then(|encoded| decode_base64_payload(encoded).ok())
                .filter(|bytes| !bytes.is_empty());
            PendingMapImport { entry, image_bytes, original_image_bytes }
        })
        .collect();
    merge_map_imports(&app_state, pending_imports, Vec::new()).await
}

/// `POST /api/database/import`: merge every map of an uploaded `.rl` file (the raw bytes, as
/// `GET /api/database/export` produces them) into RelateDB, with the same merge-only rules as
/// `POST /api/maps/import`. Photos come from the file's `:MapImage` nodes; a map without one
/// gets the image still in `maps/` (e.g. an older backup of this server), if any.
async fn import_database_handler(State(app_state): State<AppState>, body: Bytes) -> Response {
    import_database_bytes(&app_state, body).await
}

/// Merge the maps of a `.rl` file's bytes into the store (`POST /api/database/import`, and the
/// demo maps at start-up). Answers as the endpoint does.
pub(crate) async fn import_database_bytes(app_state: &AppState, body: Bytes) -> Response {
    let app_state = app_state.clone();
    let scratch_dir = app_state.data_dir.join(DATABASE_IMPORT_SCRATCH_DIR);
    let read_result = tokio::task::spawn_blocking(move || {
        let uploaded_database = graph::open_uploaded_database(&body, &scratch_dir)?;
        graph::read_database_map_exports(&uploaded_database)
    })
    .await;
    let map_exports = match read_result {
        Ok(Ok(map_exports)) => map_exports,
        Ok(Err(message)) => return error_response(StatusCode::BAD_REQUEST, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("database import task: {join_error}"),
            )
        }
    };
    if map_exports.is_empty() {
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, "the file holds no maps");
    }

    let mut pending_imports = Vec::new();
    for graph::DatabaseMapExport { export, photo, original_photo } in map_exports {
        let image_bytes = match photo {
            Some(photo) => Some(photo.bytes),
            None => read_stored_image(&app_state, export.image_path.as_deref()).await,
        };
        let original_image_bytes = match original_photo {
            Some(original_photo) => Some(original_photo.bytes),
            None => read_stored_image(&app_state, export.original_image_path.as_deref()).await,
        };
        let mut entry = export.entry;
        if let Some(bytes) = &original_image_bytes {
            // `import_map_bundle_entry` keeps an original photo only when the entry carries one.
            entry["original_image"] = json!({
                "mime": graph::image_mime_from_bytes(bytes),
                "base64": base64::engine::general_purpose::STANDARD.encode(bytes),
            });
        }
        pending_imports.push(PendingMapImport { entry, image_bytes, original_image_bytes });
    }
    let maps_without_photo = pending_imports.iter().filter(|pending| pending.image_bytes.is_none()).count();
    let notes = if maps_without_photo > 0 {
        vec![format!(
            "{maps_without_photo} {} without a photo in the file: {} on the satellite view",
            if maps_without_photo == 1 { "map" } else { "maps" },
            if maps_without_photo == 1 { "it shows" } else { "they show" },
        )]
    } else {
        Vec::new()
    };
    merge_map_imports(&app_state, pending_imports, notes).await
}

/// The photos under `data_dir` of `(map id, image_path, original_image_path)` rows, for a `.rl` export.
/// Paths that leave `data_dir` and files that are gone are skipped.
fn stored_map_images(data_dir: &Path, image_paths: &[(String, Option<String>, Option<String>)]) -> Vec<graph::MapImage> {
    let mut images = Vec::new();
    for (map_id, image_path, original_image_path) in image_paths {
        let roles = [(graph::MAP_IMAGE_ROLE_PHOTO, image_path), (graph::MAP_IMAGE_ROLE_ORIGINAL, original_image_path)];
        for (role, relative_path) in roles {
            let Some(relative_path) = relative_path.as_deref().filter(|path| !path.contains("..") && !Path::new(path).is_absolute())
            else {
                continue;
            };
            let Ok(bytes) = std::fs::read(data_dir.join(relative_path)) else { continue };
            if bytes.is_empty() {
                continue;
            }
            images.push(graph::MapImage {
                map_id: map_id.clone(),
                role: role.to_string(),
                mime: graph::image_mime_from_bytes(&bytes).to_string(),
                bytes,
            });
        }
    }
    images
}

/// Bytes of an image under `$DATA_DIR` (a `maps/…` path from a `:MapRecord`), if it is there.
async fn read_stored_image(app_state: &AppState, relative_path: Option<&str>) -> Option<Vec<u8>> {
    let relative_path = relative_path.filter(|path| !path.contains("..") && !Path::new(path).is_absolute())?;
    tokio::fs::read(app_state.data_dir.join(relative_path))
        .await
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

/// One map to merge: its share-bundle entry and the images that go with it.
struct PendingMapImport {
    entry: JsonValue,
    image_bytes: Option<Vec<u8>>,
    original_image_bytes: Option<Vec<u8>>,
}

/// Merge `pending_imports` into RelateDB one by one, write their images where none exist, and
/// answer `{imported, totals, errors, notes}` (`422` when nothing could be imported).
async fn merge_map_imports(
    app_state: &AppState,
    pending_imports: Vec<PendingMapImport>,
    notes: Vec<String>,
) -> Response {
    let mut imported = Vec::new();
    let mut failures = Vec::new();
    for PendingMapImport { entry, image_bytes, original_image_bytes } in pending_imports {
        let image_extension = image_bytes.as_deref().map(|bytes| crate::stored_image_format(bytes).0);
        let database = app_state.database.clone();
        let import_result =
            tokio::task::spawn_blocking(move || graph::import_map_bundle_entry(&database, &entry, image_extension))
                .await;
        let summary = match import_result {
            Ok(Ok(summary)) => summary,
            Ok(Err(message)) => {
                failures.push(message);
                continue;
            }
            Err(join_error) => {
                failures.push(format!("import task: {join_error}"));
                continue;
            }
        };
        let images_to_write = [
            (summary.image_path_to_write.as_ref(), image_bytes),
            (summary.original_image_path_to_write.as_ref(), original_image_bytes),
        ];
        for (relative_path, bytes) in images_to_write {
            let (Some(relative_path), Some(bytes)) = (relative_path, bytes) else {
                continue;
            };
            let disk_path = app_state.data_dir.join(relative_path);
            // Never overwrite an image already on disk.
            if tokio::fs::metadata(&disk_path).await.is_err() {
                if let Some(parent) = disk_path.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                if let Err(error) = tokio::fs::write(&disk_path, &bytes).await {
                    failures.push(format!("save image for {}: {error}", summary.map_id));
                }
            }
        }
        imported.push(summary);
    }

    if imported.is_empty() {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("nothing imported: {}", failures.join("; ")),
        );
    }
    let totals = json!({
        "maps": imported.len(),
        "maps_added": imported.iter().filter(|summary| !summary.merged_into_existing).count(),
        "maps_merged": imported.iter().filter(|summary| summary.merged_into_existing).count(),
        "pois_added": imported.iter().map(|summary| summary.pois_added).sum::<usize>(),
        "junctions_added": imported.iter().map(|summary| summary.junctions_added).sum::<usize>(),
        "relationships_added": imported.iter().map(|summary| summary.relationships_added).sum::<usize>(),
        "nodes_kept": imported.iter().map(|summary| summary.nodes_kept).sum::<usize>(),
    });
    Json(json!({
        "imported": imported,
        "totals": totals,
        "errors": failures,
        "notes": notes,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct RefreshPoisRequest {
    vlm_url: Option<String>,
    #[serde(alias = "vlm_model")]
    model: Option<String>,
    api_key: Option<String>,
    vlm_fixture: Option<JsonValue>,
    snap_threshold_px: Option<f64>,
}

struct RefreshPoisOutcome {
    map_id: String,
    vlm_status: &'static str,
    vlm_detail: String,
    refresh: graph::PoiRefreshResult,
    elapsed_ms: f64,
}

async fn run_vlm_poi_refresh(
    app_state: &AppState,
    map_id: &str,
    options: RefreshPoisRequest,
) -> Result<RefreshPoisOutcome, Response> {
    let started = Instant::now();
    let database = app_state.database.clone();
    let map_id_lookup = map_id.to_string();
    let mut map_record = tokio::task::spawn_blocking(move || graph::load_map_record(&database, &map_id_lookup))
        .await
        .map_err(|join_error| {
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("load map record task: {join_error}"),
            )
        })?
        .map_err(|message| error_response(StatusCode::INTERNAL_SERVER_ERROR, message))?
        .ok_or_else(|| {
            error_response(
                StatusCode::NOT_FOUND,
                "map record not found (upload/transpose a map image first before refreshing VLM POIs)",
            )
        })?;

    if map_record.image_path.trim().is_empty() {
        return Err(error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "map record has no stored image path",
        ));
    }
    if map_record.image_path.contains("..") {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid stored image path",
        ));
    }

    let disk_path = app_state.data_dir.join(&map_record.image_path);
    let image_bytes = tokio::fs::read(&disk_path).await.map_err(|_| {
        error_response(StatusCode::NOT_FOUND, "map image file missing on disk")
    })?;

    // A rectified map is read on its original photo, like the scan: the stored image is the
    // stretched, partly transparent rectification, on which VLMs invent places.
    let database = app_state.database.clone();
    let map_id_for_original = map_record.id.clone();
    let stored_original = tokio::task::spawn_blocking(move || graph::load_original_image(&database, &map_id_for_original))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
    let mut original_source = None;
    if let Some(original) = stored_original.filter(|original| !original.image_path.contains("..")) {
        let rectification = serde_json::from_str::<crate::rectify::RectificationModel>(&original.model_json)
            .map_err(|error| error.to_string())
            .and_then(|model| crate::rectify::Rectification::from_model(&model));
        match (rectification, tokio::fs::read(app_state.data_dir.join(&original.image_path)).await) {
            (Ok(rectification), Ok(original_bytes)) => original_source = Some((rectification, original_bytes, original.width, original.height)),
            (Err(error), _) => eprintln!("[refresh] {}: stored rectification unusable ({error}), reading the stored image", map_record.id),
            (_, Err(error)) => eprintln!("[refresh] {}: original photo unreadable ({error}), reading the stored image", map_record.id),
        }
    }

    // The stored work image is already upright; decoding with orientation keeps that true
    // for images stored by older versions or copied in by hand.
    let read_bytes = original_source.as_ref().map(|(_, bytes, _, _)| bytes.clone()).unwrap_or_else(|| image_bytes.clone());
    let stored_image = tokio::task::spawn_blocking(move || crate::decode_oriented_image(&read_bytes))
        .await
        .map_err(|join_error| {
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("image decode task: {join_error}"),
            )
        })?
        .map_err(|message| error_response(StatusCode::UNPROCESSABLE_ENTITY, message))?;
    if map_record.image_width == 0 || map_record.image_height == 0 {
        if original_source.is_none() {
            map_record.image_width = stored_image.width() as usize;
            map_record.image_height = stored_image.height() as usize;
        } else if let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || crate::decode_oriented_image(&image_bytes)).await {
            map_record.image_width = stored.width() as usize;
            map_record.image_height = stored.height() as usize;
        }
    }
    // Pixels the rectified image leaves transparent (outside the photo): POIs there are dropped.
    let transparent_mask = (original_source.is_none() && stored_image.color().has_alpha()).then(|| stored_image.to_rgba8());
    let stored_rgb = match original_source.as_ref() {
        Some((_, _, work_width, work_height)) => image::imageops::resize(
            &stored_image.to_rgb8(),
            (*work_width).max(1) as u32,
            (*work_height).max(1) as u32,
            image::imageops::FilterType::Triangle,
        ),
        None => stored_image.to_rgb8(),
    };

    let fixture_plan = match options.vlm_fixture.as_ref() {
        Some(value) if !value.is_null() => Some(
            normalize_plan_value(
                value,
                stored_rgb.width().max(1) as f64,
                stored_rgb.height().max(1) as f64,
            )
            .map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?,
        ),
        _ => None,
    };

    let plan_options = crate::plan::PlanOptions {
        endpoint_override: options.vlm_url,
        model_override: options.model,
        api_key: options.api_key,
        fixture_plan,
        requested_map_type: Some(map_record.map_type.clone()),
        timeout_seconds: Some(crate::plan::DEFAULT_VLM_TIMEOUT_SECONDS),
        // A POI refresh never needs the frame/legend answer.
        vlm_stages: crate::VlmStages::POIS_ONLY,
        reply_cache_dir: app_state.vlm_reply_cache_dir.clone(),
        // Refresh means "read again": a kept reply is replaced, not reused.
        skip_cached_replies: true,
    };
    let mut plan_outcome = crate::plan_map_pois(&stored_rgb, &stored_image, &plan_options)
        .await
        .outcome;
    if let Some((rectification, _, work_width, work_height)) = original_source.as_ref() {
        let dropped = crate::rectify::rectify_plan_pois(&mut plan_outcome.plan, *work_width, *work_height, rectification);
        plan_outcome.detail.push_str(&format!(
            "; read on the original photo{}",
            if dropped > 0 { format!(", {dropped} POIs outside the rectified map left out") } else { String::new() }
        ));
    } else if let Some(rgba) = transparent_mask.as_ref() {
        let dropped = drop_pois_on_transparent_pixels(&mut plan_outcome.plan.pois, rgba);
        if dropped > 0 {
            plan_outcome.detail.push_str(&format!("; {dropped} POIs outside the photo left out"));
        }
    }

    if matches!(plan_outcome.status, PlanSource::OfflineCvOnly | PlanSource::VlmDisabled) {
        return Err(error_response(
            StatusCode::BAD_GATEWAY,
            format!(
                "VLM POI refresh failed (existing POIs preserved): {}",
                plan_outcome.detail
            ),
        ));
    }

    let vlm_status = plan_outcome.status.as_wire_str();

    let database = app_state.database.clone();
    let map_record_for_db = map_record.clone();
    let vlm_pois = plan_outcome.plan.pois;
    let snap_threshold_px = options.snap_threshold_px;
    let refresh = tokio::task::spawn_blocking(move || {
        graph::replace_and_snap_map_pois(
            &database,
            &map_record_for_db,
            &vlm_pois,
            vlm_status,
            snap_threshold_px,
        )
    })
    .await
    .map_err(|join_error| {
        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("refresh pois task: {join_error}"),
        )
    })?
    .map_err(|message| error_response(StatusCode::INTERNAL_SERVER_ERROR, message))?;

    Ok(RefreshPoisOutcome {
        map_id: map_record.id,
        vlm_status,
        vlm_detail: plan_outcome.detail,
        refresh,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Drop POIs (UV coordinates) that sit on a fully transparent pixel of `rgba`, i.e. outside the
/// photo of a rectified map. Returns how many were dropped.
fn drop_pois_on_transparent_pixels(pois: &mut Vec<crate::plan::VlmPoi>, rgba: &image::RgbaImage) -> usize {
    let (width, height) = (rgba.width().max(1), rgba.height().max(1));
    let before = pois.len();
    pois.retain(|poi| {
        let column = ((poi.x * width as f64).floor().max(0.0) as u32).min(width - 1);
        let row = ((poi.y * height as f64).floor().max(0.0) as u32).min(height - 1);
        rgba.get_pixel(column, row).0[3] > 0
    });
    before - pois.len()
}

async fn refresh_map_pois_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let options = if body.iter().all(|byte| byte.is_ascii_whitespace()) {
        RefreshPoisRequest::default()
    } else {
        match serde_json::from_slice::<RefreshPoisRequest>(&body) {
            Ok(parsed) => parsed,
            Err(error) => return error_response(StatusCode::BAD_REQUEST, format!("invalid JSON: {error}")),
        }
    };

    match run_vlm_poi_refresh(&app_state, &map_id, options).await {
        Ok(outcome) => Json(json!({
            "map_id": outcome.map_id,
            "vlm_status": outcome.vlm_status,
            "vlm_detail": outcome.vlm_detail,
            "poi_count": outcome.refresh.pois.len(),
            "snapped_poi_count": outcome.refresh.snapped_poi_count,
            "splits_created": outcome.refresh.splits_created,
            "elapsed_ms": (outcome.elapsed_ms * 100.0).round() / 100.0,
            "pois": outcome.refresh.pois,
        }))
        .into_response(),
        Err(response) => response,
    }
}

#[derive(Deserialize, Default)]
struct ReextractRequest {
    /// Merge OpenStreetMap's paths and places into the rebuilt network (cached OSM data when
    /// the map has some, else fetched).
    #[serde(default)]
    osm_merge: bool,
}

/// `POST /api/maps/{id}/reextract`: rebuild a saved map's path network from its stored
/// image and calibration with the current CV pipeline (no VLM call, no credit), then
/// re-create its existing POIs unchanged and snap them onto the new network. With
/// `{"osm_merge": true}` OpenStreetMap's missing paths and places are merged in as well.
async fn reextract_map_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let started = Instant::now();
    let request: ReextractRequest = if body.iter().all(u8::is_ascii_whitespace) {
        ReextractRequest::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(parsed) => parsed,
            Err(error) => return error_response(StatusCode::BAD_REQUEST, format!("invalid JSON body: {error}")),
        }
    };
    let database = app_state.database.clone();
    let map_id_lookup = map_id.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        let map_record = graph::load_map_record(&database, &map_id_lookup)?;
        let retained_pois = graph::load_map_pois(&database, &map_id_lookup)?;
        let osm_tolerance_m = clamp_tolerance(graph::stored_osm_tolerance(&database, &map_id_lookup)?);
        let rectification = graph::load_map_rectification(&database, &map_id_lookup)?;
        Ok::<_, String>(map_record.map(|record| (record, retained_pois, osm_tolerance_m, rectification)))
    })
    .await;
    let (map_record, retained_pois, osm_tolerance_m, rectification) = match loaded {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "map record not found"),
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("load map record task: {join_error}"),
            )
        }
    };
    if map_record.image_path.trim().is_empty() || map_record.image_path.contains("..") {
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, "map record has no usable stored image path");
    }
    let image_bytes = match tokio::fs::read(app_state.data_dir.join(&map_record.image_path)).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(StatusCode::NOT_FOUND, "map image file missing on disk"),
    };

    let mut processed = match reextract_map_network(&map_record, image_bytes).await {
        Ok(processed) => processed,
        Err(message) => return error_response(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    let mut osm_merge_failure: Option<String> = None;
    let mut osm_path_summary = OsmImportSummary::default();
    let osm_merge_elements = if request.osm_merge {
        match osm_routes::osm_elements_for_merge(&app_state, &map_record.id, &map_record.bounds, true).await {
            Ok(elements) => Some(elements),
            Err(error) => {
                eprintln!("[reextract] {}: OSM merge skipped: {error}", map_record.id);
                osm_merge_failure = Some(error);
                None
            }
        }
    } else {
        None
    };
    if let Some(merge_elements) = &osm_merge_elements {
        let includes_ski = osm_routes::merges_ski_ways(&map_record.map_type, &processed.merged);
        osm_path_summary = merge_osm_paths(
            &mut processed.merged,
            &processed.transform,
            rectification.as_ref(),
            &merge_elements.elements,
            osm_tolerance_m,
            includes_ski,
        );
    }

    let database = app_state.database.clone();
    let merged = processed.merged.clone();
    let record_for_persist = map_record.clone();
    let persisted = tokio::task::spawn_blocking(move || {
        graph::persist_merged_graph(&database, &record_for_persist, &merged)?;
        let restore_summary = graph::restore_and_snap_map_pois(&database, &record_for_persist, &retained_pois)?;
        let osm_poi_result = osm_merge_elements.map(|merge_elements| {
            osm_routes::finish_osm_merge(&database, &record_for_persist, &merge_elements, osm_tolerance_m)
                .map(|poi_import| (merge_elements, poi_import))
        });
        Ok::<_, String>((restore_summary, osm_poi_result))
    })
    .await;
    let (restore_summary, osm_poi_result) = match persisted {
        Ok(Ok(summary)) => summary,
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("persist re-extracted map task: {join_error}"),
            )
        }
    };

    Json(json!({
        "map_id": map_record.id,
        "junction_count": processed.merged.junctions.len(),
        "edge_count": processed.merged.edges.len(),
        "component_count": processed.component_count,
        "bridges_added": processed.bridges_added,
        "bridged_length_px": (processed.bridged_length_px as f64 * 10.0).round() / 10.0,
        "pois_restored": restore_summary.restored,
        "pois_snapped": restore_summary.snapped.len(),
        "unsnapped": restore_summary.unsnapped,
        "osm_merge": match (osm_poi_result, osm_merge_failure) {
            (Some(Ok((merge_elements, poi_import))), _) => {
                Some(osm_routes::osm_merge_report(&merge_elements, &osm_path_summary, &poi_import))
            }
            (Some(Err(error)), _) => Some(osm_routes::osm_merge_failure_report(&error)),
            (None, Some(error)) => Some(osm_routes::osm_merge_failure_report(&error)),
            (None, None) => None,
        },
        "elapsed_ms": (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct CypherRequest {
    query: String,
    #[serde(default)]
    params: Option<JsonValue>,
}

async fn map_cypher_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    Json(payload): Json<CypherRequest>,
) -> Response {
    if payload.query.trim().is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "query cannot be empty");
    }

    if graph::is_refresh_pois_procedure_call(&payload.query) {
        let options = match payload.params {
            Some(value) if !value.is_null() => match serde_json::from_value::<RefreshPoisRequest>(value) {
                Ok(parsed) => parsed,
                Err(error) => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        format!("invalid refresh params: {error}"),
                    );
                }
            },
            _ => RefreshPoisRequest::default(),
        };

        let outcome = match run_vlm_poi_refresh(&app_state, &map_id, options).await {
            Ok(outcome) => outcome,
            Err(response) => return response,
        };

        let rows: Vec<JsonValue> = outcome
            .refresh
            .pois
            .iter()
            .map(|poi| {
                json!({
                    "id": poi.id,
                    "poi": poi.name,
                    "name_en": poi.name_en,
                    "category": poi.category,
                    "lat": poi.lat,
                    "lon": poi.lon,
                    "junction": poi.snapped_junction_id,
                    "snap_dist_m": poi.snap_dist_m.map(|distance| (distance * 100.0).round() / 100.0),
                })
            })
            .collect();
        let row_count = rows.len();

        return Json(json!({
            "map_id": outcome.map_id,
            "query": payload.query,
            "columns": ["id", "poi", "name_en", "category", "lat", "lon", "junction", "snap_dist_m"],
            "column_types": ["STRING", "STRING", "STRING", "STRING", "FLOAT", "FLOAT", "STRING", "FLOAT"],
            "rows": rows,
            "row_count": row_count,
            "stats": {
                "nodes_created": row_count + outcome.refresh.splits_created,
                "relationships_created": outcome.refresh.snapped_poi_count,
            },
            "elapsed_ms": (outcome.elapsed_ms * 100.0).round() / 100.0,
            "refreshed_pois": true,
            "mutated": true,
            "vlm_status": outcome.vlm_status,
            "vlm_detail": outcome.vlm_detail,
            "pois": outcome.refresh.pois,
        }))
        .into_response();
    }

    let database = app_state.database.clone();
    let map_id_check = map_id.clone();
    let exists_check = tokio::task::spawn_blocking(move || {
        graph::load_map_record_and_graph(&database, &map_id_check)
    })
    .await;
    match exists_check {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "map not found"),
        Ok(Err(message)) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(join_error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("cypher check task: {join_error}"),
            );
        }
    }

    let database = app_state.database.clone();
    let cypher_query = payload.query;
    let params = payload.params;
    let query_result = tokio::task::spawn_blocking(move || {
        graph::execute_map_cypher(&database, &map_id, &cypher_query, params)
    })
    .await;

    match query_result {
        Ok(Ok(response_json)) => Json(response_json).into_response(),
        Ok(Err(message)) => error_response(StatusCode::BAD_REQUEST, message),
        Err(join_error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("cypher task: {join_error}"),
        ),
    }
}

#[derive(Deserialize, Default)]
struct CreateMapJsonBody {
    #[serde(default)]
    image_base64: String,
    #[serde(alias = "pin1_px")]
    anchor1_px: Option<[f64; 2]>,
    #[serde(alias = "pin1_gps")]
    anchor1_gps: Option<[f64; 2]>,
    #[serde(alias = "pin2_px")]
    anchor2_px: Option<[f64; 2]>,
    #[serde(alias = "pin2_gps")]
    anchor2_gps: Option<[f64; 2]>,
    scale_m_per_px: Option<f64>,
    name: Option<String>,
    map_type: Option<String>,
    goal: Option<String>,
    sample: Option<String>,
    api_key: Option<String>,
    vlm_url: Option<String>,
    vlm_model: Option<String>,
    vlm_fixture: Option<JsonValue>,
    snap_threshold_px: Option<f64>,
    img_w: Option<f64>,
    img_h: Option<f64>,
    use_vlm_pois: Option<bool>,
    use_vlm_paths: Option<bool>,
    /// Merge OpenStreetMap's paths and places into the extracted map (off unless asked).
    use_osm_merge: Option<bool>,
    /// Pins 3, 4, …: `[{"px": [x, y], "gps": [lat, lon]}, …]` in the same pixel space as the
    /// anchors. Three or more pins in all rectify an oblique map.
    #[serde(default)]
    extra_anchors: Vec<ExtraAnchorBody>,
}

#[derive(Deserialize, Clone, Copy)]
struct ExtraAnchorBody {
    px: [f64; 2],
    gps: [f64; 2],
}

impl From<ExtraAnchorBody> for crate::rectify::ControlPoint {
    fn from(pin: ExtraAnchorBody) -> Self {
        crate::rectify::ControlPoint { pixel: pin.px, gps: pin.gps }
    }
}

fn parse_extra_anchors(text: &str) -> Result<Vec<crate::rectify::ControlPoint>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let pins: Vec<ExtraAnchorBody> =
        serde_json::from_str(text).map_err(|error| format!("extra_anchors must be a JSON list of {{px, gps}}: {error}"))?;
    Ok(pins.into_iter().map(Into::into).collect())
}

fn parse_pair_f64(text: &str) -> Result<[f64; 2], String> {
    let trimmed = text.trim();
    if trimmed.starts_with('[') {
        let pair: [f64; 2] =
            serde_json::from_str(trimmed).map_err(|error| format!("parse pair JSON: {error}"))?;
        return Ok(pair);
    }
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!("expected two comma-separated numbers, got '{text}'"));
    }
    let first: f64 = parts[0]
        .parse()
        .map_err(|error| format!("parse first coordinate: {error}"))?;
    let second: f64 = parts[1]
        .parse()
        .map_err(|error| format!("parse second coordinate: {error}"))?;
    Ok([first, second])
}

fn next_map_id() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let sequence = MAP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("map-{seconds}-{sequence}")
}

fn current_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn parse_fixture_value(raw: &JsonValue) -> Result<VlmPlan, String> {
    normalize_plan_value(raw, 1.0, 1.0)
}

struct ParsedUploadPayload {
    image_bytes: Vec<u8>,
    anchor1_px: Option<[f64; 2]>,
    anchor1_gps: [f64; 2],
    anchor2_px: Option<[f64; 2]>,
    anchor2_gps: Option<[f64; 2]>,
    scale_m_per_px: Option<f64>,
    name: Option<String>,
    map_type: Option<String>,
    goal: Option<String>,
    api_key: Option<String>,
    vlm_url: Option<String>,
    vlm_model: Option<String>,
    fixture_plan: Option<VlmPlan>,
    snap_threshold_px: Option<f64>,
    client_image_width: Option<f64>,
    client_image_height: Option<f64>,
    vlm_stages: crate::VlmStages,
    extra_anchors: Vec<crate::rectify::ControlPoint>,
    use_osm_merge: bool,
}

/// Parse a multipart boolean flag (`true`/`false`, `1`/`0`, `on`/`off`, `yes`/`no`).
fn parse_flag(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => Some(true),
        "false" | "0" | "off" | "no" => Some(false),
        _ => None,
    }
}

async fn parse_upload_request(
    app_state: &AppState,
    request: Request<Body>,
) -> Result<ParsedUploadPayload, Response> {
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();

    if content_type.starts_with("multipart/form-data") {
        let mut multipart = Multipart::from_request(request, app_state)
            .await
            .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("multipart: {error}")))?;

        let mut image_bytes: Option<Vec<u8>> = None;
        let mut anchor1_gps: Option<[f64; 2]> = None;
        let mut anchor2_gps: Option<[f64; 2]> = None;
        let mut anchor1_px: Option<[f64; 2]> = None;
        let mut anchor2_px: Option<[f64; 2]> = None;
        let mut scale_m_per_px: Option<f64> = None;
        let mut name: Option<String> = None;
        let mut map_type: Option<String> = None;
        let mut goal: Option<String> = None;
        let mut api_key: Option<String> = None;
        let mut vlm_url: Option<String> = None;
        let mut vlm_model: Option<String> = None;
        let mut fixture_plan: Option<VlmPlan> = None;
        let mut snap_threshold_px: Option<f64> = None;
        let mut client_image_width: Option<f64> = None;
        let mut client_image_height: Option<f64> = None;
        let mut use_vlm_pois: Option<bool> = None;
        let mut use_vlm_paths: Option<bool> = None;
        let mut use_osm_merge: Option<bool> = None;
        let mut extra_anchors = Vec::new();

        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("multipart field: {error}")))?
        {
            let field_name = field.name().unwrap_or("").to_string();
            match field_name.as_str() {
                "image" => {
                    let bytes = field
                        .bytes()
                        .await
                        .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("image field: {error}")))?;
                    image_bytes = Some(bytes.to_vec());
                }
                "pin1_gps" | "anchor1_gps" => {
                    let text = field.text().await.unwrap_or_default();
                    anchor1_gps = Some(parse_pair_f64(&text).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?);
                }
                "pin2_gps" | "anchor2_gps" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        anchor2_gps = Some(parse_pair_f64(&text).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?);
                    }
                }
                "pin1_px" | "anchor1_px" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        anchor1_px = Some(parse_pair_f64(&text).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?);
                    }
                }
                "pin2_px" | "anchor2_px" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        anchor2_px = Some(parse_pair_f64(&text).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?);
                    }
                }
                "scale_m_per_px" => {
                    scale_m_per_px = field.text().await.unwrap_or_default().trim().parse().ok();
                }
                "snap_threshold_px" => {
                    snap_threshold_px = field.text().await.unwrap_or_default().trim().parse().ok();
                }
                "img_w" => {
                    client_image_width = field.text().await.unwrap_or_default().trim().parse().ok();
                }
                "img_h" => {
                    client_image_height = field.text().await.unwrap_or_default().trim().parse().ok();
                }
                "use_vlm_pois" => {
                    use_vlm_pois = parse_flag(&field.text().await.unwrap_or_default());
                }
                "use_vlm_paths" => {
                    use_vlm_paths = parse_flag(&field.text().await.unwrap_or_default());
                }
                "use_osm_merge" => {
                    use_osm_merge = parse_flag(&field.text().await.unwrap_or_default());
                }
                "extra_anchors" => {
                    let text = field.text().await.unwrap_or_default();
                    extra_anchors = parse_extra_anchors(&text).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?;
                }
                "name" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        name = Some(text);
                    }
                }
                "map_type" | "sample" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        map_type = Some(text);
                    }
                }
                "goal" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        goal = Some(text);
                    }
                }
                "api_key" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        api_key = Some(text);
                    }
                }
                "vlm_url" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        vlm_url = Some(text);
                    }
                }
                "vlm_model" => {
                    let text = field.text().await.unwrap_or_default();
                    if !text.trim().is_empty() {
                        vlm_model = Some(text.trim().to_string());
                    }
                }
                "vlm_fixture" => {
                    let bytes = field
                        .bytes()
                        .await
                        .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("vlm_fixture: {error}")))?;
                    if !bytes.is_empty() {
                        let value: JsonValue = serde_json::from_slice(&bytes)
                            .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("vlm_fixture JSON: {error}")))?;
                        fixture_plan = Some(parse_fixture_value(&value).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?);
                    }
                }
                _ => {}
            }
        }

        let image_bytes = image_bytes.ok_or_else(|| {
            error_response(StatusCode::BAD_REQUEST, "multipart field 'image' is required")
        })?;
        let anchor1_gps = anchor1_gps.ok_or_else(|| {
            error_response(
                StatusCode::BAD_REQUEST,
                "multipart field 'pin1_gps' or 'anchor1_gps' is required",
            )
        })?;

        return Ok(ParsedUploadPayload {
            image_bytes,
            anchor1_px,
            anchor1_gps,
            anchor2_px,
            anchor2_gps,
            scale_m_per_px,
            name,
            map_type,
            goal,
            api_key,
            vlm_url,
            vlm_model,
            fixture_plan,
            snap_threshold_px,
            client_image_width,
            client_image_height,
            vlm_stages: crate::VlmStages::from_flags(use_vlm_pois, use_vlm_paths),
            extra_anchors,
            use_osm_merge: use_osm_merge.unwrap_or(false),
        });
    }

    let body_bytes = axum::body::to_bytes(request.into_body(), 40 * 1024 * 1024)
        .await
        .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("read body: {error}")))?;
    let json_body: CreateMapJsonBody = serde_json::from_slice(&body_bytes)
        .map_err(|error| error_response(StatusCode::BAD_REQUEST, format!("invalid JSON: {error}")))?;

    let image_bytes = decode_base64_payload(&json_body.image_base64)
        .map_err(|error| error_response(StatusCode::BAD_REQUEST, error))?;
    if image_bytes.is_empty() {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "image_base64 must decode to a non-empty image",
        ));
    }
    let anchor1_gps = json_body.anchor1_gps.ok_or_else(|| {
        error_response(StatusCode::BAD_REQUEST, "anchor1_gps (or pin1_gps) is required")
    })?;
    let fixture_plan = match json_body.vlm_fixture.as_ref() {
        Some(value) if !value.is_null() => {
            Some(parse_fixture_value(value).map_err(|err| error_response(StatusCode::BAD_REQUEST, err))?)
        }
        _ => None,
    };

    Ok(ParsedUploadPayload {
        image_bytes,
        anchor1_px: json_body.anchor1_px,
        anchor1_gps,
        anchor2_px: json_body.anchor2_px,
        anchor2_gps: json_body.anchor2_gps,
        scale_m_per_px: json_body.scale_m_per_px,
        name: json_body.name,
        map_type: json_body.map_type.or(json_body.sample),
        goal: json_body.goal,
        api_key: json_body.api_key,
        vlm_url: json_body.vlm_url,
        vlm_model: json_body.vlm_model.map(|model| model.trim().to_string()).filter(|model| !model.is_empty()),
        fixture_plan,
        snap_threshold_px: json_body.snap_threshold_px,
        client_image_width: json_body.img_w,
        client_image_height: json_body.img_h,
        vlm_stages: crate::VlmStages::from_flags(json_body.use_vlm_pois, json_body.use_vlm_paths),
        extra_anchors: json_body.extra_anchors.into_iter().map(Into::into).collect(),
        use_osm_merge: json_body.use_osm_merge.unwrap_or(false),
    })
}

/// Return the scan credit taken at the start of `handle_map_ingest`, unless it was
/// already returned because no VLM stage was requested.
fn refund_if_charged(app_state: &AppState, charged_credit: bool) {
    if charged_credit {
        app_state.refund_credit();
    }
}

async fn handle_map_ingest(
    app_state: AppState,
    request: Request<Body>,
    legacy_scan_response: bool,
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
        app_state.save_credits(*credits);
    }

    let payload = match parse_upload_request(&app_state, request).await {
        Ok(parsed) => parsed,
        Err(response) => {
            app_state.refund_credit();
            return response;
        }
    };
    let vlm_stages = payload.vlm_stages;
    let use_osm_merge = payload.use_osm_merge;
    // Scan credits pay for VLM work: an anchors-only transposition (no VLM stage) is free.
    if !vlm_stages.any() {
        app_state.refund_credit();
    }
    let charged_credit = vlm_stages.any();

    if payload.anchor2_gps.is_none()
        && payload
            .scale_m_per_px
            .filter(|val| val.is_finite() && *val > 0.0)
            .is_none()
    {
        refund_if_charged(&app_state, charged_credit);
        if legacy_scan_response {
            return Json(json!({
                "engine": "classical+vlm",
                "needs_pin2": true,
                "anchor1_px": payload.anchor1_px,
                "credits_left": *app_state.credits.lock().unwrap(),
            }))
            .into_response();
        }
        return error_response(
            StatusCode::BAD_REQUEST,
            "provide anchor2_gps/pin2_gps or scale_m_per_px",
        );
    }

    let map_id = next_map_id();
    let display_name = payload
        .name
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| map_id.clone());

    let mut processed = match process_map_image(ProcessMapRequest {
        map_id: map_id.clone(),
        name: display_name.clone(),
        image_bytes: payload.image_bytes,
        anchor1_px: payload.anchor1_px,
        anchor1_gps: payload.anchor1_gps,
        anchor2_px: payload.anchor2_px,
        anchor2_gps: payload.anchor2_gps,
        scale_m_per_px: payload.scale_m_per_px,
        requested_map_type: payload.map_type,
        goal: payload.goal,
        api_key: payload.api_key,
        vlm_url_override: payload.vlm_url,
        vlm_model_override: payload.vlm_model,
        vlm_reply_cache_dir: app_state.vlm_reply_cache_dir.clone(),
        fixture_plan: payload.fixture_plan,
        snap_threshold_px: payload.snap_threshold_px,
        client_image_width: payload.client_image_width,
        client_image_height: payload.client_image_height,
        max_processing_side: 1280,
        vlm_stages,
        extra_anchors: payload.extra_anchors,
    })
    .await
    {
        Ok(result) => result,
        Err(error_message) => {
            refund_if_charged(&app_state, charged_credit);
            return error_response(StatusCode::UNPROCESSABLE_ENTITY, error_message);
        }
    };

    // OpenStreetMap's paths join the extracted network before it is saved; its places are
    // added once the map exists. A failed fetch leaves the map as extracted.
    let mut osm_merge_failure: Option<String> = None;
    let mut osm_path_summary = OsmImportSummary::default();
    let osm_merge_elements = if use_osm_merge {
        match osm_routes::osm_elements_for_merge(&app_state, &processed.map_id, &processed.bounds, false).await {
            Ok(elements) => Some(elements),
            Err(error) => {
                eprintln!("[scan] {}: OSM merge skipped: {error}", processed.map_id);
                osm_merge_failure = Some(error);
                None
            }
        }
    } else {
        None
    };
    if let Some(merge_elements) = &osm_merge_elements {
        let includes_ski = osm_routes::merges_ski_ways(&processed.map_type, &processed.merged);
        // A rectified map takes only the ground its original photo shows.
        let rectification = processed
            .original_image
            .as_ref()
            .and_then(|original| crate::rectify::Rectification::from_model(&original.model).ok());
        osm_path_summary = merge_osm_paths(
            &mut processed.merged,
            &processed.transform,
            rectification.as_ref(),
            &merge_elements.elements,
            DEFAULT_TOLERANCE_METERS,
            includes_ski,
        );
    }

    let image_rel_path = format!("maps/{}.{}", processed.map_id, processed.work_image_extension);
    let image_disk_path = app_state.data_dir.join(&image_rel_path);
    if let Err(error) = tokio::fs::write(&image_disk_path, &processed.work_image_bytes).await {
        refund_if_charged(&app_state, charged_credit);
        return error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("save map image: {error}"),
        );
    }

    let created_at = current_epoch_seconds();
    let vlm_status_str = processed.plan_outcome.status.as_wire_str();

    let map_record = graph::MapRecord {
        id: processed.map_id.clone(),
        name: processed.name.clone(),
        map_type: processed.map_type.clone(),
        created_at,
        image_width: processed.work_width,
        image_height: processed.work_height,
        bounds: processed.bounds,
        transform: processed.transform.clone(),
        image_path: image_rel_path,
        vlm_status: vlm_status_str.to_string(),
        source: "unified-cv-vlm".to_string(),
    };

    // A rectified map keeps its original photo for the Map view and later POI refreshes.
    let mut stored_original = None;
    if let Some(original) = processed.original_image.as_ref() {
        let original_rel_path = format!("maps/{}-original.jpg", processed.map_id);
        match serde_json::to_string(&original.model) {
            Ok(model_json) => match tokio::fs::write(app_state.data_dir.join(&original_rel_path), &original.jpeg_bytes).await {
                Ok(()) => {
                    stored_original = Some(graph::StoredOriginalImage {
                        image_path: original_rel_path,
                        width: original.width,
                        height: original.height,
                        model_json,
                    });
                }
                Err(error) => eprintln!("[scan] {}: original photo not saved: {error}", processed.map_id),
            },
            Err(error) => eprintln!("[scan] {}: rectification model not serialized: {error}", processed.map_id),
        }
    }

    let database = app_state.database.clone();
    let merged_clone = processed.merged.clone();
    let original_for_db = stored_original.clone();
    let persist_result = tokio::task::spawn_blocking(move || {
        let statements = graph::persist_merged_graph(&database, &map_record, &merged_clone)?;
        if let Some(original) = original_for_db.as_ref() {
            graph::store_original_image(&database, &map_record.id, original)?;
        }
        let osm_poi_result = osm_merge_elements.map(|merge_elements| {
            osm_routes::finish_osm_merge(&database, &map_record, &merge_elements, DEFAULT_TOLERANCE_METERS)
                .map(|poi_import| (merge_elements, poi_import))
        });
        Ok::<_, String>((statements, osm_poi_result))
    })
    .await;

    let (cypher_diff, osm_poi_result) = match persist_result {
        Ok(Ok(saved)) => saved,
        Ok(Err(error_message)) => {
            refund_if_charged(&app_state, charged_credit);
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, error_message);
        }
        Err(join_error) => {
            refund_if_charged(&app_state, charged_credit);
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("persist map task: {join_error}"),
            );
        }
    };

    let geojson = processed.merged.to_geojson();
    let snapped_poi_count = processed
        .merged
        .pois
        .iter()
        .filter(|poi| poi.snapped_junction_id.is_some())
        .count();
    let osm_merge = match (osm_poi_result, osm_merge_failure) {
        (Some(Ok((merge_elements, poi_import))), _) => {
            Some((osm_routes::osm_merge_report(&merge_elements, &osm_path_summary, &poi_import), poi_import.new_pois.len()))
        }
        (Some(Err(error)), _) => {
            eprintln!("[scan] {map_id}: OSM places not merged: {error}");
            Some((osm_routes::osm_merge_failure_report(&error), 0))
        }
        (None, Some(error)) => Some((osm_routes::osm_merge_failure_report(&error), 0)),
        (None, None) => None,
    };
    let osm_pois_added = osm_merge.as_ref().map_or(0, |(_, added)| *added);
    let poi_count = processed.merged.pois.len() + osm_pois_added;
    let junction_count = processed.merged.junctions.len();
    let edge_count = processed.merged.edges.len();

    let mut all_nodes = Vec::with_capacity(poi_count + junction_count);
    for poi in &processed.merged.pois {
        all_nodes.push(json!({
            "id": poi.id,
            "name": poi.name,
            "name_en": poi.name_en,
            "kind": poi.category,
            "category": poi.category,
            "lat": poi.latitude,
            "lon": poi.longitude,
            "goal": poi.is_goal,
            "hidden": false,
            "label": "POI",
            "snapped_junction_id": poi.snapped_junction_id,
        }));
    }
    for junction in &processed.merged.junctions {
        all_nodes.push(json!({
            "id": junction.id,
            "name": junction.id,
            "kind": "junction",
            "lat": junction.latitude,
            "lon": junction.longitude,
            "goal": false,
            "hidden": true,
            "label": "Junction",
            "split": junction.is_split_node,
        }));
    }

    let network_edges: Vec<JsonValue> = processed
        .merged
        .edges
        .iter()
        .map(|edge| {
            json!({
                "id": edge.id,
                "type": edge.edge_type,
                "from": edge.from_id,
                "to": edge.to_id,
                "polyline": edge.polyline_gps,
                "dist_m": edge.distance_meters.round() as i64,
                "kind": edge.kind,
                "difficulty": edge.difficulty,
                "step_free": edge.is_step_free,
                "color": edge.color,
                "bridged": edge.is_bridged,
                "confidence": edge.confidence,
            })
        })
        .collect();

    let credits_left = *app_state.credits.lock().unwrap();
    let image_url = format!("/api/maps/{}/image", processed.map_id);
    let response_status = if legacy_scan_response {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };

    let body = json!({
        "id": processed.map_id,
        "map_id": processed.map_id,
        "scenario": processed.map_id,
        "name": processed.name,
        "map_type": processed.map_type,
        "engine": format!("unified-cv+{}", vlm_status_str),
        "vlm_status": vlm_status_str,
        "vlm_detail": processed.plan_outcome.detail,
        "vlm_stages": {
            "pois": vlm_stages.pois,
            "paths": vlm_stages.paths,
        },
        "osm_merge": osm_merge.map(|(report, _)| report),
        "created_at": created_at,
        "image_width": processed.work_width,
        "image_height": processed.work_height,
        "image_url": image_url,
        "bounds": processed.bounds,
        "transform": processed.transform,
        "rectification": processed.rectification,
        "original_image": stored_original.as_ref().zip(processed.original_image.as_ref()).map(|(_, original)| json!({
            "image_url": format!("/api/maps/{}/original-image", processed.map_id),
            "width": original.width,
            "height": original.height,
            "rectification": original.model,
        })),
        "credits_left": credits_left,
        "landmarks": poi_count,
        "junctions": junction_count,
        "paths": edge_count,
        "needs_pin2": false,
        "stats": {
            "junction_count": junction_count,
            "poi_count": poi_count,
            "snapped_poi_count": snapped_poi_count,
            "unsnapped_poi_count": processed.merged.unsnapped_poi_ids.len(),
            "edge_count": edge_count,
            "bridges_added": processed.bridges_added,
            "bridged_length_px": processed.bridged_length_px,
            "component_count": processed.component_count,
        },
        "geojson": geojson,
        "graph": {
            "all_nodes": all_nodes,
            "network": network_edges,
        },
        "network": {
            "nodes": all_nodes,
            "edges": network_edges,
        },
        "cypher_diff": cypher_diff,
    });

    (response_status, Json(body)).into_response()
}

async fn create_map_handler(State(app_state): State<AppState>, request: Request<Body>) -> Response {
    if prefers_async_response(request.headers()) {
        return start_map_job(app_state, request, false).await;
    }
    handle_map_ingest(app_state, request, false).await
}

async fn scan_map_handler(State(app_state): State<AppState>, request: Request<Body>) -> Response {
    if prefers_async_response(request.headers()) {
        return start_map_job(app_state, request, true).await;
    }
    handle_map_ingest(app_state, request, true).await
}

/// `Prefer: respond-async` (RFC 7240): the client wants `202 Accepted` and a job to poll.
fn prefers_async_response(headers: &HeaderMap) -> bool {
    headers
        .get_all("prefer")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|preference| preference.trim().eq_ignore_ascii_case("respond-async"))
}

fn next_map_job_id() -> String {
    format!("job-{}", next_map_id().trim_start_matches("map-"))
}

/// Read the whole upload, answer `202 Accepted` with the job's status URL, and run the scan
/// (`handle_map_ingest`, unchanged) in the background.
async fn start_map_job(app_state: AppState, request: Request<Body>, legacy_scan_response: bool) -> Response {
    let (parts, body) = request.into_parts();
    let body_bytes = match axum::body::to_bytes(body, UPLOAD_BODY_LIMIT_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("read upload (at most {} MiB): {error}", UPLOAD_BODY_LIMIT_BYTES / (1024 * 1024)),
            );
        }
    };
    let job_id = next_map_job_id();
    {
        let mut map_jobs = app_state.map_jobs.lock().unwrap();
        map_jobs.retain(|_, job| {
            job.finished
                .as_ref()
                .is_none_or(|finished| finished.at.elapsed() < FINISHED_MAP_JOB_RETENTION)
        });
        map_jobs.insert(job_id.clone(), MapJob { started: Instant::now(), finished: None });
    }
    eprintln!("[scan] {job_id}: started in the background");
    let job_state = app_state.clone();
    let finished_job_id = job_id.clone();
    tokio::spawn(async move {
        let scan_state = job_state.clone();
        let scan_request = Request::from_parts(parts, Body::from(body_bytes));
        // A panic in the scan still finishes the job, so its client stops polling.
        let (http_status, body) =
            match tokio::spawn(handle_map_ingest(scan_state, scan_request, legacy_scan_response)).await {
                Ok(response) => {
                    let http_status = response.status().as_u16();
                    let body = match axum::body::to_bytes(response.into_body(), usize::MAX).await {
                        Ok(bytes) => serde_json::from_slice(&bytes)
                            .unwrap_or_else(|_| json!({ "error": String::from_utf8_lossy(&bytes).to_string() })),
                        Err(error) => json!({ "error": format!("read scan result: {error}") }),
                    };
                    (http_status, body)
                }
                Err(join_error) => (500, json!({ "error": format!("scan task failed: {join_error}") })),
            };
        let mut map_jobs = job_state.map_jobs.lock().unwrap();
        if let Some(job) = map_jobs.get_mut(&finished_job_id) {
            eprintln!(
                "[scan] {finished_job_id}: finished with HTTP {http_status} after {:.1} s",
                job.started.elapsed().as_secs_f64()
            );
            job.finished = Some(FinishedMapJob { at: Instant::now(), http_status, body });
        }
    });
    let status_url = format!("/api/maps/jobs/{job_id}");
    let mut response = (
        StatusCode::ACCEPTED,
        Json(json!({ "job_id": job_id, "status": "running", "status_url": status_url })),
    )
        .into_response();
    if let Ok(location) = HeaderValue::from_str(&status_url) {
        response.headers_mut().insert(header::LOCATION, location);
    }
    response
}

/// `GET /api/maps/jobs/{job_id}`: `running` with the time spent so far, or `done` with the HTTP
/// status and JSON body the synchronous call would have answered (`http_status`, `result`).
async fn map_job_handler(State(app_state): State<AppState>, AxumPath(job_id): AxumPath<String>) -> Response {
    let map_jobs = app_state.map_jobs.lock().unwrap();
    let Some(job) = map_jobs.get(&job_id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            "no such scan job: the server restarted since it began, or it finished over an hour ago",
        );
    };
    let elapsed_ms = (job.started.elapsed().as_secs_f64() * 1000.0).round();
    match job.finished.as_ref() {
        None => Json(json!({ "job_id": job_id, "status": "running", "elapsed_ms": elapsed_ms })).into_response(),
        Some(finished) => Json(json!({
            "job_id": job_id,
            "status": "done",
            "elapsed_ms": ((finished.at - job.started).as_secs_f64() * 1000.0).round(),
            "http_status": finished.http_status,
            "result": finished.body,
        }))
        .into_response(),
    }
}
