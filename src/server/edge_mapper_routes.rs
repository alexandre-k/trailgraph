//! Edge Mapper endpoints (`/api/edge/...`), the backend of the Edge Mapper tab.
//!
//! - `GET  /api/edge/catalog`                 — presets, tag categories, way pickers, activity types
//! - `GET|PUT /api/edge/settings`             — the mapper's main and secondary languages
//! - `POST /api/edge/tags/rank`               — the tag catalog ranked for a record (stored or draft)
//! - `POST /api/edge/tags/check`              — deprecation / invention notices, modernized and publishable tags
//! - `POST /api/edge/gps-quality`             — grade one GPS fix
//! - `POST /api/edge/infer`                   — offline tagging of a capture (note, sign text, preset)
//! - `POST /api/edge/exif`                    — GPS telemetry of a JPEG (raw body)
//! - `GET|POST /api/edge/records`             — list / create (photos base64, offline tags unless given)
//! - `GET|PUT|DELETE /api/edge/records/{id}`  — one record; `PUT` edits fields, the pin, the main photo
//! - `POST /api/edge/records/{id}/photos`, `GET /api/edge/records/{id}/photos/{photo_id}`
//! - `POST /api/edge/records/{id}/ai-proposal` — VLM (offline fallback) proposal as a Before / After diff
//! - `POST /api/edge/records/{id}/ai-apply`   — save only the approved changes of a proposal
//! - `GET|POST /api/edge/trails`, `GET|PUT|DELETE /api/edge/trails/{id}`
//! - `POST /api/edge/trails/{id}/points`      — append recorded fixes
//! - `POST /api/edge/trails/{id}/finish`      — stop recording
//! - `POST /api/edge/trails/{id}/guess-location` — name and activity from Nominatim
//! - `POST /api/edge/import/preview`, `POST /api/edge/import` — GPS logs (NMEA, APRS, GPX, KML, CSV)
//! - `POST /api/edge/duplicates`              — check records / tracks against OSM before upload
//! - `GET  /api/edge/nearby`                  — mapped OSM places around a position
//! - `GET  /api/edge/export`                  — `format=osm|gpx|geojson`, `record_ids`, `trail_ids`
//! - `POST /api/edge/upload`                  — one changeset to the OSM API v0.6 (sandbox by default)
//! - `GET  /api/edge/profile`                 — explorer XP, level and badges

use super::{error_response, AppState};
use crate::edge_mapper::duplicates::{
    check_duplicates, fetch_nearby_elements, fetch_surrounding_places, DEFAULT_OSM_API_URL, DEFAULT_POI_SEARCH_RADIUS_METERS,
};
use crate::edge_mapper::enrichment::{
    build_approved_record, offline_result_for_record, parse_structured_osm_json, prompt_for_record, propose_update, AiUpdateMode,
    ApprovedChanges, EnrichmentDiff,
};
use crate::edge_mapper::exif_gps::extract_from_jpeg;
use crate::edge_mapper::export::{build_change_set, build_geojson, build_gpx, build_osm_xml};
use crate::edge_mapper::gamification::compute_profile;
use crate::edge_mapper::gps_import::parse_gps_log;
use crate::edge_mapper::gps_quality::{evaluate, GpsFix};
use crate::edge_mapper::heuristic_mapper::{infer_from_signals, quick_presets, CaptureSignals, LanguagePreferences};
use crate::edge_mapper::location_context::{guess_country_language_offline, guess_from_coordinates_online, guess_region_offline};
use crate::edge_mapper::models::{
    has_valid_gps, is_suspect_jump, ActivityType, HikeTrail, OsmRecord, RecordPhoto, RecordStatus, TagMap, TrailPoint,
};
use crate::edge_mapper::tag_catalog::{catalog, rank_for_record};
use crate::edge_mapper::tag_standards::{
    filter_publishable_tags, find_deprecated_tags, modernize_tags, split_tags_for_display, wiki_url_for_tag, ModernizeOptions,
};
use crate::osm::{OsmElementType, OsmHttpClient};
use crate::osm_export::{upload_osm_change, OsmApiTarget};
use crate::plan::{post_vlm_chat, PlanOptions};
use crate::{decode_base64_payload, decode_oriented_image, encode_image_for_vlm, graph};
use axum::body::{Body, Bytes};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use image::DynamicImage;
use relate::Database;
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A changeset comment must say what was done; OSM reviewers read it.
const MIN_CHANGESET_COMMENT_CHARS: usize = 10;
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// Stored photos are re-encoded upright with this longest side at most.
const STORED_PHOTO_MAX_SIDE: u32 = 2048;
/// Photos a VLM proposal looks at (a 2 × 2 grid).
const MAX_PHOTOS_PER_PROPOSAL: usize = 4;
const PHOTO_FOLDER: &str = "edge-photos";

static ID_SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub(super) fn add_edge_mapper_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/edge/catalog", get(catalog_handler))
        .route("/api/edge/settings", get(get_settings_handler).put(put_settings_handler))
        .route("/api/edge/tags/rank", post(rank_tags_handler))
        .route("/api/edge/tags/check", post(check_tags_handler))
        .route("/api/edge/gps-quality", post(gps_quality_handler))
        .route("/api/edge/infer", post(infer_handler))
        .route("/api/edge/exif", post(exif_handler))
        .route("/api/edge/records", get(list_records_handler).post(create_record_handler))
        .route(
            "/api/edge/records/{id}",
            get(get_record_handler).put(update_record_handler).delete(delete_record_handler),
        )
        .route("/api/edge/records/{id}/photos", post(add_photo_handler))
        .route("/api/edge/records/{id}/photos/{photo_id}", get(get_photo_handler))
        .route("/api/edge/records/{id}/ai-proposal", post(ai_proposal_handler))
        .route("/api/edge/records/{id}/ai-apply", post(ai_apply_handler))
        .route("/api/edge/trails", get(list_trails_handler).post(create_trail_handler))
        .route(
            "/api/edge/trails/{id}",
            get(get_trail_handler).put(update_trail_handler).delete(delete_trail_handler),
        )
        .route("/api/edge/trails/{id}/points", post(append_points_handler))
        .route("/api/edge/trails/{id}/finish", post(finish_trail_handler))
        .route("/api/edge/trails/{id}/guess-location", post(guess_location_handler))
        .route("/api/edge/import/preview", post(import_preview_handler))
        .route("/api/edge/import", post(import_handler))
        .route("/api/edge/duplicates", post(duplicates_handler))
        .route("/api/edge/nearby", get(nearby_handler))
        .route("/api/edge/export", get(export_handler))
        .route("/api/edge/upload", post(upload_handler))
        .route("/api/edge/profile", get(profile_handler))
}

/// Failures of these endpoints, each with its HTTP status.
enum EdgeError {
    NotFound(String),
    Invalid(String),
    Conflict(String),
    Upstream(String),
    Internal(String),
}

impl From<String> for EdgeError {
    fn from(message: String) -> Self {
        EdgeError::Internal(message)
    }
}

impl IntoResponse for EdgeError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            EdgeError::NotFound(message) => (StatusCode::NOT_FOUND, message),
            EdgeError::Invalid(message) => (StatusCode::BAD_REQUEST, message),
            EdgeError::Conflict(message) => (StatusCode::CONFLICT, message),
            EdgeError::Upstream(message) => (StatusCode::BAD_GATEWAY, message),
            EdgeError::Internal(message) => (StatusCode::INTERNAL_SERVER_ERROR, message),
        };
        error_response(status, message)
    }
}

type EdgeResult<T> = Result<T, EdgeError>;

fn respond(result: EdgeResult<JsonValue>) -> Response {
    match result {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn run_blocking<T: Send + 'static>(
    database: &Arc<Database>,
    work: impl FnOnce(&Database) -> EdgeResult<T> + Send + 'static,
) -> EdgeResult<T> {
    let database = database.clone();
    tokio::task::spawn_blocking(move || work(&database))
        .await
        .map_err(|join_error| EdgeError::Internal(format!("Edge Mapper task: {join_error}")))?
}

fn now_milliseconds() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as i64).unwrap_or(0)
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}-{}-{}", now_milliseconds(), ID_SEQUENCE.fetch_add(1, Ordering::Relaxed))
}

/// Ids name photo folders and files: letters, digits, `-` and `_` only.
fn validate_id(id: &str) -> EdgeResult<()> {
    if !id.is_empty() && id.len() <= 80 && id.chars().all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_') {
        Ok(())
    } else {
        Err(EdgeError::Invalid(format!("invalid id '{id}'")))
    }
}

fn photo_directory(app_state: &AppState, record_id: &str) -> PathBuf {
    app_state.data_dir.join(PHOTO_FOLDER).join(record_id)
}

fn require_record(database: &Database, record_id: &str) -> EdgeResult<OsmRecord> {
    graph::load_edge_record(database, record_id)?.ok_or_else(|| EdgeError::NotFound(format!("record '{record_id}' not found")))
}

fn require_trail(database: &Database, trail_id: &str) -> EdgeResult<HikeTrail> {
    graph::load_edge_trail(database, trail_id)?.ok_or_else(|| EdgeError::NotFound(format!("track '{trail_id}' not found")))
}

/// A record with the figures the client shows beside it.
fn record_view(record: &OsmRecord) -> JsonValue {
    let (publishable, local_only) = split_tags_for_display(&record.tags);
    json!({
        "record": record,
        "display_name": record.display_name(),
        "primary_category": record.primary_category_tag(),
        "effective_latitude": record.effective_latitude(),
        "effective_longitude": record.effective_longitude(),
        "position_uncertainty": record.position_uncertainty(),
        "publishable_tags": publishable,
        "local_only_tags": local_only,
        "notices": find_deprecated_tags(&record.tags),
        "status_label": record.status.label(),
        "ai_source_label": record.ai_source.label(),
        "region": guess_region_offline(record.effective_latitude(), record.effective_longitude()),
    })
}

fn trail_view(trail: &HikeTrail) -> JsonValue {
    json!({
        "trail": trail,
        "statistics": trail.statistics(now_milliseconds()),
        "activity_label": trail.activity_type.label(),
        "suspect_point_indices": trail
            .points
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| is_suspect_jump(&pair[0], &pair[1]))
            .map(|(index, _)| index + 1)
            .collect::<Vec<_>>(),
    })
}

// ---- catalog, settings, tags, quality, inference ----

async fn catalog_handler() -> Response {
    let catalog = catalog();
    let pairs = |values: &[(String, String)]| values.iter().map(|(value, label)| json!({"value": value, "label": label})).collect::<Vec<_>>();
    Json(json!({
        "presets": quick_presets(),
        "categories": catalog.categories,
        "highway_values": pairs(&catalog.highway_values),
        "surface_values": pairs(&catalog.surface_values),
        "smoothness_values": pairs(&catalog.smoothness_values),
        "sac_scale_values": pairs(&catalog.sac_scale_values),
        "trail_visibility_values": pairs(&catalog.trail_visibility_values),
        "activity_types": ActivityType::ALL
            .iter()
            .map(|activity| json!({"value": activity.as_str(), "label": activity.label(), "default_tags": activity.default_tags()}))
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn get_settings_handler(State(app_state): State<AppState>) -> Response {
    respond(run_blocking(&app_state.database, |database| Ok(json!(graph::load_edge_languages(database)?))).await)
}

fn clean_language(code: &str) -> EdgeResult<String> {
    let code = code.trim().to_lowercase();
    let valid = (2..=8).contains(&code.len()) && code.chars().all(|character| character.is_ascii_lowercase() || character == '-');
    if valid {
        Ok(code)
    } else {
        Err(EdgeError::Invalid(format!("'{code}' is not a language code such as en, ja or zh-hant")))
    }
}

async fn put_settings_handler(State(app_state): State<AppState>, Json(languages): Json<LanguagePreferences>) -> Response {
    let result = async {
        let languages = LanguagePreferences {
            primary_language: clean_language(&languages.primary_language)?,
            secondary_language: clean_language(&languages.secondary_language)?,
        };
        run_blocking(&app_state.database, move |database| {
            graph::save_edge_languages(database, &languages)?;
            Ok(json!(languages))
        })
        .await
    }
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct RankTagsRequest {
    #[serde(default)]
    record_id: Option<String>,
    /// An unsaved draft (the capture form) when there is no `record_id`.
    #[serde(default)]
    record: Option<OsmRecord>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

async fn rank_tags_handler(State(app_state): State<AppState>, Json(request): Json<RankTagsRequest>) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let record = match (&request.record_id, request.record) {
            (Some(record_id), _) => require_record(database, record_id)?,
            (None, Some(record)) => record,
            (None, None) => return Err(EdgeError::Invalid("record_id or record is required".into())),
        };
        let mut ranked = rank_for_record(&record, request.query.as_deref(), request.category.as_deref().unwrap_or("All"));
        ranked.truncate(request.limit.unwrap_or(60).clamp(1, 200));
        Ok(json!({ "ranked": ranked }))
    })
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct TagsRequest {
    tags: TagMap,
}

async fn check_tags_handler(Json(request): Json<TagsRequest>) -> Response {
    let wiki_links: BTreeMap<&String, String> = request.tags.iter().map(|(key, value)| (key, wiki_url_for_tag(key, Some(value)))).collect();
    Json(json!({
        "notices": find_deprecated_tags(&request.tags),
        "modernized": modernize_tags(&request.tags, ModernizeOptions { strip_local_only: false, drop_unknown_keys: false }),
        "publishable": filter_publishable_tags(&request.tags),
        "wiki_links": wiki_links,
    }))
    .into_response()
}

async fn gps_quality_handler(Json(fix): Json<GpsFix>) -> Response {
    Json(json!(evaluate(&fix, now_milliseconds()))).into_response()
}

#[derive(Deserialize)]
struct InferRequest {
    #[serde(flatten)]
    signals: CaptureSignals,
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
}

async fn infer_handler(State(app_state): State<AppState>, Json(request): Json<InferRequest>) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let mut signals = request.signals;
        signals.languages = graph::load_edge_languages(database)?;
        if signals.country_language.is_none() {
            if let (Some(latitude), Some(longitude)) = (request.latitude, request.longitude) {
                if has_valid_gps(latitude, longitude) {
                    signals.country_language = Some(guess_country_language_offline(latitude, longitude).into());
                }
            }
        }
        Ok(json!(infer_from_signals(&signals)))
    })
    .await;
    respond(result)
}

async fn exif_handler(body: Bytes) -> Response {
    Json(json!({ "gps": extract_from_jpeg(&body) })).into_response()
}

// ---- records ----

#[derive(Deserialize)]
struct PhotoUpload {
    /// The photo, base64 or a `data:` URL.
    data_base64: String,
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default)]
    accuracy_meters: Option<f64>,
    #[serde(default)]
    altitude_meters: Option<f64>,
    #[serde(default)]
    heading_degrees: Option<f64>,
    #[serde(default)]
    captured_at: Option<i64>,
}

/// Decode, keep the EXIF GPS of a photo with no live fix, store it upright as JPEG.
fn store_photo(app_state: &AppState, record_id: &str, upload: &PhotoUpload) -> EdgeResult<RecordPhoto> {
    let bytes = decode_base64_payload(&upload.data_base64).map_err(EdgeError::Invalid)?;
    let exif = extract_from_jpeg(&bytes);
    let image = decode_oriented_image(&bytes).map_err(|error| EdgeError::Invalid(format!("photo: {error}")))?;
    let upright = if image.width().max(image.height()) > STORED_PHOTO_MAX_SIDE {
        image.resize(STORED_PHOTO_MAX_SIDE, STORED_PHOTO_MAX_SIDE, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let mut jpeg = std::io::Cursor::new(Vec::new());
    upright
        .to_rgb8()
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .map_err(|error| EdgeError::Internal(format!("encode photo: {error}")))?;
    let photo_id = format!("{}.jpg", new_id("photo"));
    let directory = photo_directory(app_state, record_id);
    std::fs::create_dir_all(&directory).map_err(|error| EdgeError::Internal(format!("photo folder: {error}")))?;
    std::fs::write(directory.join(&photo_id), jpeg.into_inner()).map_err(|error| EdgeError::Internal(format!("save photo: {error}")))?;

    let live_fix = match (upload.latitude, upload.longitude) {
        (Some(latitude), Some(longitude)) if has_valid_gps(latitude, longitude) => Some((latitude, longitude)),
        _ => None,
    };
    Ok(match (live_fix, exif) {
        (Some((latitude, longitude)), _) => RecordPhoto {
            photo_id,
            latitude: Some(latitude),
            longitude: Some(longitude),
            accuracy_meters: upload.accuracy_meters,
            altitude_meters: upload.altitude_meters,
            heading_degrees: upload.heading_degrees,
            source_label: "Live GPS".into(),
            captured_at: upload.captured_at,
        },
        (None, Some(exif)) => RecordPhoto {
            photo_id,
            latitude: Some(exif.latitude),
            longitude: Some(exif.longitude),
            accuracy_meters: exif.accuracy_meters,
            altitude_meters: exif.altitude_meters,
            heading_degrees: exif.heading_degrees.or(upload.heading_degrees),
            source_label: "Photo EXIF".into(),
            captured_at: upload.captured_at,
        },
        (None, None) => RecordPhoto {
            photo_id,
            latitude: None,
            longitude: None,
            accuracy_meters: None,
            altitude_meters: None,
            heading_degrees: upload.heading_degrees,
            source_label: "No GPS".into(),
            captured_at: upload.captured_at,
        },
    })
}

async fn list_records_handler(State(app_state): State<AppState>) -> Response {
    let result = run_blocking(&app_state.database, |database| {
        let records = graph::list_edge_records(database)?;
        Ok(json!({ "records": records.iter().map(record_view).collect::<Vec<_>>() }))
    })
    .await;
    respond(result)
}

async fn get_record_handler(State(app_state): State<AppState>, AxumPath(record_id): AxumPath<String>) -> Response {
    let result = run_blocking(&app_state.database, move |database| Ok(record_view(&require_record(database, &record_id)?))).await;
    respond(result)
}

#[derive(Deserialize)]
struct CreateRecordRequest {
    /// Camera position (live GPS), or the tapped position with `is_manual_pin`.
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default)]
    accuracy_meters: Option<f64>,
    #[serde(default)]
    altitude_meters: Option<f64>,
    #[serde(default)]
    heading_degrees: Option<f64>,
    #[serde(default)]
    is_manual_pin: bool,
    #[serde(default)]
    photos: Vec<PhotoUpload>,
    /// The note, sign text and preset for the offline tagger.
    #[serde(default)]
    signals: CaptureSignals,
    /// Tags chosen by hand: used as they are (modernized) instead of the offline tagger's.
    #[serde(default)]
    tags: Option<TagMap>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    trail_id: Option<String>,
    /// Override of the estimated camera-to-feature distance.
    #[serde(default)]
    estimated_offset_meters: Option<f64>,
}

async fn create_record_handler(State(app_state): State<AppState>, Json(request): Json<CreateRecordRequest>) -> Response {
    let state = app_state.clone();
    let result = run_blocking(&app_state.database, move |database| {
        let record_id = new_id("rec");
        let photos = request
            .photos
            .iter()
            .map(|upload| store_photo(&state, &record_id, upload))
            .collect::<EdgeResult<Vec<RecordPhoto>>>();
        let photos = match photos {
            Ok(photos) => photos,
            Err(error) => {
                let _ = std::fs::remove_dir_all(photo_directory(&state, &record_id));
                return Err(error);
            }
        };
        let live = match (request.latitude, request.longitude) {
            (Some(latitude), Some(longitude)) if has_valid_gps(latitude, longitude) => Some((latitude, longitude)),
            _ => None,
        };
        let photo_fix = photos.iter().position(RecordPhoto::has_coordinates);
        let (latitude, longitude, accuracy, altitude, heading, primary_index) = match (live, photo_fix) {
            (Some((latitude, longitude)), _) => {
                (latitude, longitude, request.accuracy_meters, request.altitude_meters, request.heading_degrees, 0)
            }
            (None, Some(index)) => {
                let photo = &photos[index];
                (
                    photo.latitude.unwrap_or_default(),
                    photo.longitude.unwrap_or_default(),
                    photo.accuracy_meters,
                    photo.altitude_meters,
                    photo.heading_degrees.or(request.heading_degrees),
                    index,
                )
            }
            (None, None) => {
                let _ = std::fs::remove_dir_all(photo_directory(&state, &record_id));
                return Err(EdgeError::Invalid(
                    "no GPS position: allow location, pick a photo that has GPS, or tap the map to place the feature".into(),
                ));
            }
        };
        if let Some(trail_id) = &request.trail_id {
            validate_id(trail_id)?;
        }

        let languages = graph::load_edge_languages(database)?;
        let mut signals = request.signals;
        signals.languages = languages;
        signals.heading_degrees = heading;
        signals.is_on_trail = signals.is_on_trail || request.trail_id.is_some();
        if signals.country_language.is_none() {
            signals.country_language = Some(guess_country_language_offline(latitude, longitude).into());
        }
        let inference = infer_from_signals(&signals);
        let manual_tags = request.tags.filter(|tags| !tags.is_empty());
        let now = now_milliseconds();
        let mut record = OsmRecord {
            id: record_id.clone(),
            created_at: now,
            updated_at: now,
            photos,
            primary_location_photo_index: primary_index,
            is_manual_pin_override: false,
            latitude,
            longitude,
            accuracy_meters: accuracy,
            altitude_meters: altitude,
            heading_degrees: heading,
            extrapolated_latitude: None,
            extrapolated_longitude: None,
            estimated_offset_meters: request.estimated_offset_meters.unwrap_or(inference.estimated_offset_meters).clamp(0.0, 120.0),
            distance_reasoning: inference.distance_reasoning.clone(),
            osm_type: "node".into(),
            summary: request.summary.filter(|summary| !summary.trim().is_empty()).unwrap_or(inference.summary.clone()),
            detected_language: inference.detected_language.clone(),
            tags: match &manual_tags {
                Some(tags) => modernize_tags(tags, ModernizeOptions { strip_local_only: false, drop_unknown_keys: false }),
                None => inference.tags.clone(),
            },
            detected_labels: inference.detected_labels.clone(),
            tag_candidates: inference.tag_candidates.clone(),
            ai_source: if manual_tags.is_some() { crate::edge_mapper::models::AiSource::Manual } else { inference.ai_source },
            status: RecordStatus::DraftOffline,
            trail_id: request.trail_id,
            notes: request.notes.unwrap_or_else(|| signals.user_hint.clone().unwrap_or_default()),
            osm_element: None,
        };
        if request.is_manual_pin && live.is_some() {
            record.set_manual_pin(latitude, longitude);
        } else {
            record.recompute_extrapolation();
        }
        graph::save_edge_record(database, &record)?;
        Ok(record_view(&record))
    })
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct ManualPin {
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
struct UpdateRecordRequest {
    #[serde(default)]
    tags: Option<TagMap>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    status: Option<RecordStatus>,
    #[serde(default)]
    osm_type: Option<String>,
    #[serde(default)]
    estimated_offset_meters: Option<f64>,
    #[serde(default)]
    heading_degrees: Option<f64>,
    #[serde(default)]
    manual_pin: Option<ManualPin>,
    #[serde(default)]
    primary_location_photo_index: Option<usize>,
    /// Apply every auto-fix of the tag notices.
    #[serde(default)]
    modernize_tags: bool,
}

async fn update_record_handler(
    State(app_state): State<AppState>,
    AxumPath(record_id): AxumPath<String>,
    Json(request): Json<UpdateRecordRequest>,
) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let mut record = require_record(database, &record_id)?;
        if let Some(tags) = request.tags {
            record.tags = tags.into_iter().map(|(key, value)| (key.trim().to_string(), value.trim().to_string())).filter(|(key, value)| !key.is_empty() && !value.is_empty()).collect();
        }
        if request.modernize_tags {
            record.tags = modernize_tags(&record.tags, ModernizeOptions { strip_local_only: false, drop_unknown_keys: false });
        }
        if let Some(summary) = request.summary {
            record.summary = summary.trim().to_string();
        }
        if let Some(notes) = request.notes {
            record.notes = notes;
        }
        if let Some(status) = request.status {
            record.status = status;
        }
        if let Some(osm_type) = request.osm_type {
            if !matches!(osm_type.as_str(), "node" | "way" | "area") {
                return Err(EdgeError::Invalid("osm_type must be node, way or area".into()));
            }
            record.osm_type = osm_type;
        }
        if let Some(index) = request.primary_location_photo_index {
            if index >= record.photos.len() {
                return Err(EdgeError::Invalid(format!("the record has {} photo(s)", record.photos.len())));
            }
            record.select_main_location_photo(index);
        }
        if let Some(heading) = request.heading_degrees {
            record.heading_degrees = Some(heading.rem_euclid(360.0));
            if !record.is_manual_pin_override {
                record.recompute_extrapolation();
            }
        }
        if let Some(offset) = request.estimated_offset_meters {
            record.estimated_offset_meters = offset.clamp(0.0, 120.0);
            record.is_manual_pin_override = false;
            record.distance_reasoning = format!("Set by hand (~{:.1}m)", record.estimated_offset_meters);
            record.recompute_extrapolation();
        }
        if let Some(pin) = request.manual_pin {
            if !has_valid_gps(pin.latitude, pin.longitude) {
                return Err(EdgeError::Invalid("the pin needs a real position".into()));
            }
            record.set_manual_pin(pin.latitude, pin.longitude);
        }
        record.updated_at = now_milliseconds();
        graph::save_edge_record(database, &record)?;
        Ok(record_view(&record))
    })
    .await;
    respond(result)
}

async fn delete_record_handler(State(app_state): State<AppState>, AxumPath(record_id): AxumPath<String>) -> Response {
    let state = app_state.clone();
    let result = async {
        validate_id(&record_id)?;
        let id = record_id.clone();
        let deleted = run_blocking(&app_state.database, move |database| Ok(graph::delete_edge_record(database, &id)?)).await?;
        if !deleted {
            return Err(EdgeError::NotFound(format!("record '{record_id}' not found")));
        }
        let _ = std::fs::remove_dir_all(photo_directory(&state, &record_id));
        Ok(json!({ "deleted": record_id }))
    }
    .await;
    respond(result)
}

async fn add_photo_handler(
    State(app_state): State<AppState>,
    AxumPath(record_id): AxumPath<String>,
    Json(upload): Json<PhotoUpload>,
) -> Response {
    let state = app_state.clone();
    let result = run_blocking(&app_state.database, move |database| {
        validate_id(&record_id)?;
        let mut record = require_record(database, &record_id)?;
        let photo = store_photo(&state, &record_id, &upload)?;
        record.photos.push(photo);
        record.updated_at = now_milliseconds();
        graph::save_edge_record(database, &record)?;
        Ok(record_view(&record))
    })
    .await;
    respond(result)
}

async fn get_photo_handler(State(app_state): State<AppState>, AxumPath((record_id, photo_id)): AxumPath<(String, String)>) -> Response {
    if validate_id(&record_id).is_err() || validate_id(photo_id.trim_end_matches(".jpg")).is_err() || !photo_id.ends_with(".jpg") {
        return error_response(StatusCode::BAD_REQUEST, "invalid photo");
    }
    match tokio::fs::read(photo_directory(&app_state, &record_id).join(&photo_id)).await {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "private, max-age=86400")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "photo response")),
        Err(_) => error_response(StatusCode::NOT_FOUND, "photo not found"),
    }
}

// ---- AI proposal / apply ----

/// The record's photos (main one first, at most four) as one image for the VLM: a 2 × 2 grid
/// when there are several.
fn photos_for_vlm(app_state: &AppState, record: &OsmRecord) -> Option<(String, usize)> {
    let mut ordered: Vec<&RecordPhoto> = Vec::new();
    if let Some(primary) = record.photos.get(record.primary_location_photo_index) {
        ordered.push(primary);
    }
    ordered.extend(record.photos.iter().filter(|photo| Some(*photo) != record.photos.get(record.primary_location_photo_index)));
    let images: Vec<DynamicImage> = ordered
        .into_iter()
        .take(MAX_PHOTOS_PER_PROPOSAL)
        .filter_map(|photo| std::fs::read(photo_directory(app_state, &record.id).join(&photo.photo_id)).ok())
        .filter_map(|bytes| image::load_from_memory(&bytes).ok())
        .collect();
    let image = match images.len() {
        0 => return None,
        1 => images.into_iter().next()?,
        count => {
            const TILE: u32 = 768;
            let columns = if count > 1 { 2 } else { 1 };
            let rows = count.div_ceil(2) as u32;
            let mut sheet = image::RgbImage::from_pixel(TILE * columns, TILE * rows, image::Rgb([255, 255, 255]));
            for (index, photo) in images.iter().enumerate() {
                let tile = photo.resize(TILE, TILE, image::imageops::FilterType::Triangle).to_rgb8();
                let (column, row) = (index as u32 % 2, index as u32 / 2);
                let x = column * TILE + (TILE - tile.width()) / 2;
                let y = row * TILE + (TILE - tile.height()) / 2;
                image::imageops::overlay(&mut sheet, &tile, x as i64, y as i64);
            }
            DynamicImage::ImageRgb8(sheet)
        }
    };
    let photo_count = record.photos.len().min(MAX_PHOTOS_PER_PROPOSAL);
    encode_image_for_vlm(&image, 1536).ok().map(|(data_url, _, _)| (data_url, photo_count.max(1)))
}

#[derive(Deserialize)]
struct ProposalRequest {
    #[serde(default)]
    mode: AiUpdateMode,
    /// Skip the VLM and propose from the offline heuristics.
    #[serde(default)]
    offline: bool,
}

async fn ai_proposal_handler(
    State(app_state): State<AppState>,
    AxumPath(record_id): AxumPath<String>,
    Json(request): Json<ProposalRequest>,
) -> Response {
    let result = async {
        let id = record_id.clone();
        let (record, languages) = run_blocking(&app_state.database, move |database| {
            Ok((require_record(database, &id)?, graph::load_edge_languages(database)?))
        })
        .await?;
        let state = app_state.clone();
        let record_for_photos = record.clone();
        let photo_payload = tokio::task::spawn_blocking(move || photos_for_vlm(&state, &record_for_photos))
            .await
            .map_err(|error| EdgeError::Internal(format!("photos: {error}")))?;

        let mut engine = "offline_heuristics";
        let mut vlm_error: Option<String> = None;
        let mut result = None;
        if !request.offline {
            match &photo_payload {
                None => vlm_error = Some("the record has no photo for the VLM".into()),
                Some((data_url, photo_count)) => {
                    let mut prompt_record = record.clone();
                    prompt_record.photos.truncate(*photo_count);
                    let prompt = prompt_for_record(&prompt_record, request.mode, &languages, true);
                    let options = PlanOptions { timeout_seconds: Some(180), ..PlanOptions::default() };
                    match post_vlm_chat(data_url, &prompt, &options).await {
                        Ok(reply) => match parse_structured_osm_json(&reply, record.heading_degrees) {
                            Ok(parsed) => {
                                engine = "vlm";
                                result = Some(parsed);
                            }
                            Err(error) => vlm_error = Some(error),
                        },
                        Err(error) => vlm_error = Some(error),
                    }
                }
            }
        }
        let result = result.unwrap_or_else(|| offline_result_for_record(&record, &languages));
        let proposed = propose_update(&record, &result, request.mode);
        let diff = EnrichmentDiff::compute(record, proposed, request.mode);
        Ok(json!({ "diff": diff, "engine": engine, "vlm_error": vlm_error }))
    }
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct ApplyRequest {
    proposed: OsmRecord,
    #[serde(flatten)]
    approved: ApprovedChanges,
}

async fn ai_apply_handler(
    State(app_state): State<AppState>,
    AxumPath(record_id): AxumPath<String>,
    Json(request): Json<ApplyRequest>,
) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let before = require_record(database, &record_id)?;
        if request.proposed.id != before.id {
            return Err(EdgeError::Invalid("the proposal is for another record".into()));
        }
        let mut approved = build_approved_record(&before, &request.proposed, &request.approved);
        approved.updated_at = now_milliseconds();
        graph::save_edge_record(database, &approved)?;
        Ok(record_view(&approved))
    })
    .await;
    respond(result)
}

// ---- trails ----

async fn list_trails_handler(State(app_state): State<AppState>) -> Response {
    let result = run_blocking(&app_state.database, |database| {
        let trails = graph::list_edge_trails(database)?;
        Ok(json!({ "trails": trails.iter().map(trail_view).collect::<Vec<_>>() }))
    })
    .await;
    respond(result)
}

async fn get_trail_handler(State(app_state): State<AppState>, AxumPath(trail_id): AxumPath<String>) -> Response {
    respond(run_blocking(&app_state.database, move |database| Ok(trail_view(&require_trail(database, &trail_id)?))).await)
}

#[derive(Deserialize)]
struct CreateTrailRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    activity_type: Option<String>,
    /// True when recording starts offline: the name is guessed later.
    #[serde(default)]
    needs_location_guess: bool,
}

async fn create_trail_handler(State(app_state): State<AppState>, Json(request): Json<CreateTrailRequest>) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let activity_type = request.activity_type.as_deref().map(ActivityType::parse).unwrap_or_default();
        let now = now_milliseconds();
        let trail = HikeTrail {
            id: new_id("trail"),
            name: request.name.map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).unwrap_or_else(|| activity_type.label().into()),
            started_at: now,
            ended_at: None,
            is_active: true,
            activity_type,
            tags: activity_type.default_tags(),
            points: Vec::new(),
            needs_location_guess: request.needs_location_guess,
            location_context: String::new(),
            osm_element: None,
        };
        graph::save_edge_trail(database, &trail)?;
        Ok(trail_view(&trail))
    })
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct UpdateTrailRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    activity_type: Option<String>,
    /// Replaces the tags (the way's `highway`, `surface`, `sac_scale`, …).
    #[serde(default)]
    tags: Option<TagMap>,
    /// Indices of points to remove (GPS glitches the mapper cleans up).
    #[serde(default)]
    remove_point_indices: Vec<usize>,
}

async fn update_trail_handler(
    State(app_state): State<AppState>,
    AxumPath(trail_id): AxumPath<String>,
    Json(request): Json<UpdateTrailRequest>,
) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let mut trail = require_trail(database, &trail_id)?;
        if let Some(name) = request.name.map(|name| name.trim().to_string()).filter(|name| !name.is_empty()) {
            trail.name = name;
        }
        if let Some(activity) = request.activity_type {
            let activity_type = ActivityType::parse(&activity);
            if activity_type != trail.activity_type && request.tags.is_none() {
                trail.tags = activity_type.default_tags();
            }
            trail.activity_type = activity_type;
        }
        if let Some(tags) = request.tags {
            trail.tags = tags.into_iter().filter(|(key, value)| !key.trim().is_empty() && !value.trim().is_empty()).collect();
        }
        if !request.remove_point_indices.is_empty() {
            let removed: HashSet<usize> = request.remove_point_indices.into_iter().collect();
            trail.points = trail.points.into_iter().enumerate().filter(|(index, _)| !removed.contains(index)).map(|(_, point)| point).collect();
        }
        graph::save_edge_trail(database, &trail)?;
        Ok(trail_view(&trail))
    })
    .await;
    respond(result)
}

async fn delete_trail_handler(State(app_state): State<AppState>, AxumPath(trail_id): AxumPath<String>) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        if !graph::delete_edge_trail(database, &trail_id)? {
            return Err(EdgeError::NotFound(format!("track '{trail_id}' not found")));
        }
        Ok(json!({ "deleted": trail_id }))
    })
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct AppendPointsRequest {
    points: Vec<TrailPoint>,
}

async fn append_points_handler(
    State(app_state): State<AppState>,
    AxumPath(trail_id): AxumPath<String>,
    Json(request): Json<AppendPointsRequest>,
) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let mut trail = require_trail(database, &trail_id)?;
        if !trail.is_active {
            return Err(EdgeError::Conflict("this track is no longer recording".into()));
        }
        let before = trail.points.len();
        trail.points.extend(request.points.into_iter().filter(|point| has_valid_gps(point.latitude, point.longitude)));
        trail.points.sort_by_key(|point| point.recorded_at);
        graph::save_edge_trail(database, &trail)?;
        Ok(json!({ "added": trail.points.len() - before, "statistics": trail.statistics(now_milliseconds()) }))
    })
    .await;
    respond(result)
}

async fn finish_trail_handler(State(app_state): State<AppState>, AxumPath(trail_id): AxumPath<String>) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let mut trail = require_trail(database, &trail_id)?;
        trail.is_active = false;
        trail.ended_at = Some(trail.points.last().map(|point| point.recorded_at).unwrap_or_else(now_milliseconds).max(trail.started_at));
        graph::save_edge_trail(database, &trail)?;
        Ok(trail_view(&trail))
    })
    .await;
    respond(result)
}

#[derive(Deserialize, Default)]
struct GuessLocationRequest {
    /// Also rename the track and set its activity and way tags from the guess.
    #[serde(default)]
    apply: bool,
}

async fn guess_location_handler(
    State(app_state): State<AppState>,
    AxumPath(trail_id): AxumPath<String>,
    Json(request): Json<GuessLocationRequest>,
) -> Response {
    let result = async {
        let id = trail_id.clone();
        let trail = run_blocking(&app_state.database, move |database| require_trail(database, &id)).await?;
        let Some(first) = trail.points.first() else {
            return Err(EdgeError::Conflict("the track has no point yet".into()));
        };
        let guess = guess_from_coordinates_online(first.latitude, first.longitude).await.map_err(EdgeError::Upstream)?;
        let mut trail = trail;
        trail.location_context = guess.location_context.clone();
        trail.needs_location_guess = false;
        if request.apply {
            trail.name = guess.suggested_route_name.clone();
            trail.activity_type = guess.activity_type;
            trail.tags = guess.activity_type.default_tags();
            trail.tags.insert("highway".into(), guess.highway.clone());
            trail.tags.insert("surface".into(), guess.surface.clone());
        }
        let saved = trail.clone();
        run_blocking(&app_state.database, move |database| Ok(graph::save_edge_trail(database, &saved)?)).await?;
        Ok(json!({ "guess": guess, "trail": trail_view(&trail) }))
    }
    .await;
    respond(result)
}

// ---- GPS log import ----

#[derive(Deserialize)]
struct ImportRequest {
    content: String,
    #[serde(default)]
    file_name: Option<String>,
    #[serde(default)]
    callsign_filter: Option<String>,
    #[serde(default = "default_true")]
    deduplicate_close_points: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    activity_type: Option<String>,
}

fn default_true() -> bool {
    true
}

async fn import_preview_handler(Json(request): Json<ImportRequest>) -> Response {
    let track = parse_gps_log(
        &request.content,
        request.file_name.as_deref(),
        request.callsign_filter.as_deref(),
        request.deduplicate_close_points,
        now_milliseconds(),
    );
    let distance = track.total_distance_meters();
    let preview_points: Vec<[f64; 2]> = {
        let step = track.points.len().div_ceil(500).max(1);
        track.points.iter().step_by(step).map(|point| [point.latitude, point.longitude]).collect()
    };
    Json(json!({
        "format": track.format,
        "format_label": track.format_label,
        "suggested_name": track.suggested_name,
        "point_count": track.points.len(),
        "callsigns": track.callsigns,
        "skipped_entries": track.skipped_entries,
        "removed_duplicates": track.removed_duplicates,
        "warnings": track.warnings,
        "total_distance_meters": distance,
        "started_at": track.points.first().map(|point| point.recorded_at),
        "ended_at": track.points.last().map(|point| point.recorded_at),
        "preview_points": preview_points,
    }))
    .into_response()
}

async fn import_handler(State(app_state): State<AppState>, Json(request): Json<ImportRequest>) -> Response {
    let result = run_blocking(&app_state.database, move |database| {
        let now = now_milliseconds();
        let track = parse_gps_log(
            &request.content,
            request.file_name.as_deref(),
            request.callsign_filter.as_deref(),
            request.deduplicate_close_points,
            now,
        );
        if track.points.len() < 2 {
            return Err(EdgeError::Invalid(format!(
                "the log gave {} usable point(s); a track needs 2 or more{}",
                track.points.len(),
                track.warnings.first().map(|warning| format!(" ({warning})")).unwrap_or_default()
            )));
        }
        let activity_type = request.activity_type.as_deref().map(ActivityType::parse).unwrap_or_default();
        let trail = track.to_trail(&new_id("trail"), request.name.as_deref(), activity_type, now);
        graph::save_edge_trail(database, &trail)?;
        Ok(json!({ "trail": trail_view(&trail), "warnings": track.warnings }))
    })
    .await;
    respond(result)
}

// ---- duplicates, nearby places ----

#[derive(Deserialize)]
struct DuplicatesRequest {
    #[serde(default)]
    record_ids: Vec<String>,
    #[serde(default)]
    trail_ids: Vec<String>,
    #[serde(default)]
    radius_meters: Option<f64>,
    /// Compare within the selection only, without asking OSM.
    #[serde(default)]
    offline: bool,
}

fn load_selection(database: &Database, record_ids: &[String], trail_ids: &[String]) -> EdgeResult<(Vec<OsmRecord>, Vec<HikeTrail>)> {
    let records = record_ids.iter().map(|id| require_record(database, id)).collect::<EdgeResult<Vec<_>>>()?;
    let trails = trail_ids.iter().map(|id| require_trail(database, id)).collect::<EdgeResult<Vec<_>>>()?;
    Ok((records, trails))
}

async fn duplicates_handler(State(app_state): State<AppState>, Json(request): Json<DuplicatesRequest>) -> Response {
    let result = async {
        let (record_ids, trail_ids) = (request.record_ids.clone(), request.trail_ids.clone());
        let (records, trails) = run_blocking(&app_state.database, move |database| load_selection(database, &record_ids, &trail_ids)).await?;
        let radius = request.radius_meters.unwrap_or(DEFAULT_POI_SEARCH_RADIUS_METERS).clamp(10.0, 150.0);
        let report = if request.offline {
            check_duplicates(&records, &trails, None, "", Some("Offline: compared the selection only, not OpenStreetMap.".into()), radius)
        } else {
            match fetch_nearby_elements(&records, &trails, radius, DEFAULT_OSM_API_URL).await {
                Ok(fetched) => check_duplicates(&records, &trails, Some(&fetched.elements), &fetched.source_label, None, radius),
                Err(error) => check_duplicates(&records, &trails, None, "", Some(error), radius),
            }
        };
        Ok(json!(report))
    }
    .await;
    respond(result)
}

#[derive(Deserialize)]
struct NearbyQuery {
    lat: f64,
    lon: f64,
    #[serde(default)]
    radius: Option<f64>,
}

async fn nearby_handler(Query(query): Query<NearbyQuery>) -> Response {
    let result = fetch_surrounding_places(query.lat, query.lon, query.radius.unwrap_or(160.0), DEFAULT_OSM_API_URL)
        .await
        .map(|fetched| {
            let places: Vec<JsonValue> = fetched
                .elements
                .iter()
                .map(|element| {
                    json!({
                        "element": element,
                        "display_name": element.display_name(),
                        "primary_category": element.primary_category(),
                        "is_poi": element.is_poi(),
                        "missing_recommended_keys": element.missing_recommended_keys(),
                    })
                })
                .collect();
            json!({ "places": places, "source": fetched.source_label })
        })
        .map_err(EdgeError::Upstream);
    respond(result)
}

// ---- export, upload, profile ----

#[derive(Deserialize)]
struct ExportQuery {
    format: String,
    /// Comma-separated; none of either = everything.
    #[serde(default)]
    record_ids: Option<String>,
    #[serde(default)]
    trail_ids: Option<String>,
}

fn split_ids(text: Option<&str>) -> Vec<String> {
    text.unwrap_or("").split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_string).collect()
}

async fn export_handler(State(app_state): State<AppState>, Query(query): Query<ExportQuery>) -> Response {
    let format = query.format.to_lowercase();
    let record_ids = split_ids(query.record_ids.as_deref());
    let trail_ids = split_ids(query.trail_ids.as_deref());
    let loaded = run_blocking(&app_state.database, move |database| {
        if record_ids.is_empty() && trail_ids.is_empty() {
            Ok((graph::list_edge_records(database)?, graph::list_edge_trails(database)?))
        } else {
            load_selection(database, &record_ids, &trail_ids)
        }
    })
    .await;
    let (records, trails) = match loaded {
        Ok(selection) => selection,
        Err(error) => return error.into_response(),
    };
    let (body, content_type, extension) = match format.as_str() {
        "osm" | "josm" => (build_osm_xml(&records, &trails), "application/xml; charset=utf-8", "osm"),
        "gpx" => (build_gpx(&records, &trails), "application/gpx+xml; charset=utf-8", "gpx"),
        "geojson" => (
            serde_json::to_string_pretty(&build_geojson(&records, &trails)).unwrap_or_default(),
            "application/geo+json; charset=utf-8",
            "geojson",
        ),
        _ => return error_response(StatusCode::BAD_REQUEST, "format must be osm, gpx or geojson"),
    };
    Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"edge-mapper-{}.{extension}\"", now_milliseconds() / 1000))
        .body(Body::from(body))
        .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "export response"))
}

#[derive(Deserialize)]
struct UploadRequest {
    #[serde(default)]
    record_ids: Vec<String>,
    #[serde(default)]
    trail_ids: Vec<String>,
    access_token: String,
    changeset_comment: String,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    confirm_production: Option<bool>,
}

fn upload_in_flight() -> &'static Mutex<bool> {
    static IN_FLIGHT: OnceLock<Mutex<bool>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(false))
}

struct UploadGuard;

impl Drop for UploadGuard {
    fn drop(&mut self) {
        if let Ok(mut in_flight) = upload_in_flight().lock() {
            *in_flight = false;
        }
    }
}

async fn upload_handler(State(app_state): State<AppState>, Json(request): Json<UploadRequest>) -> Response {
    let result = async {
        let access_token = request.access_token.trim().to_string();
        if access_token.is_empty() {
            return Err(EdgeError::Invalid("an OSM OAuth2 access token is required".into()));
        }
        let comment = request.changeset_comment.trim().to_string();
        if comment.chars().count() < MIN_CHANGESET_COMMENT_CHARS {
            return Err(EdgeError::Invalid(format!(
                "write a changeset comment of at least {MIN_CHANGESET_COMMENT_CHARS} characters saying what you mapped and how you know"
            )));
        }
        let target = OsmApiTarget::parse(request.target.as_deref().unwrap_or("sandbox"))
            .ok_or_else(|| EdgeError::Invalid("target must be sandbox or production".into()))?;
        if target == OsmApiTarget::Production && request.confirm_production != Some(true) {
            return Err(EdgeError::Invalid("uploading to the live OpenStreetMap needs confirm_production: true".into()));
        }
        {
            let mut in_flight = upload_in_flight().lock().map_err(|_| EdgeError::Internal("upload lock poisoned".into()))?;
            if *in_flight {
                return Err(EdgeError::Conflict("an Edge Mapper upload is already running".into()));
            }
            *in_flight = true;
        }
        let _guard = UploadGuard;
        let (record_ids, trail_ids) = (request.record_ids.clone(), request.trail_ids.clone());
        let (records, trails) = run_blocking(&app_state.database, move |database| load_selection(database, &record_ids, &trail_ids)).await?;
        let change_set = build_change_set(&records, &trails);
        if change_set.is_empty() {
            return Err(EdgeError::Conflict(format!(
                "nothing to upload{}",
                if change_set.skipped.is_empty() {
                    String::new()
                } else {
                    format!(
                        ": {}",
                        change_set.skipped.iter().map(|skipped| format!("{} ({})", skipped.item_id, skipped.reason)).collect::<Vec<_>>().join("; ")
                    )
                }
            )));
        }
        let client = OsmHttpClient::new(UPLOAD_TIMEOUT).map_err(EdgeError::Internal)?;
        let outcome = upload_osm_change(&client, &target.api_base_url(), &access_token, &comment, &change_set)
            .await
            .map_err(EdgeError::Upstream)?;

        let new_ids: BTreeMap<(OsmElementType, i64), i64> = outcome
            .diff_result
            .iter()
            .filter_map(|entry| entry.new_id.map(|new_id| ((entry.osm_type, entry.old_id), new_id)))
            .collect();
        let element_for = |item_id: &str| {
            change_set.created_elements.get(item_id).and_then(|(osm_type, placeholder)| {
                new_ids.get(&(*osm_type, *placeholder)).map(|new_id| format!("{}/{new_id}", osm_type.as_str()))
            })
        };
        let mut uploaded_records = Vec::new();
        for mut record in records {
            if let Some(element) = element_for(&format!("record:{}", record.id)) {
                record.osm_element = Some(element);
                record.status = RecordStatus::Uploaded;
                record.updated_at = now_milliseconds();
                uploaded_records.push(record);
            }
        }
        let mut uploaded_trails = Vec::new();
        for mut trail in trails {
            if let Some(element) = element_for(&format!("trail:{}", trail.id)) {
                trail.osm_element = Some(element);
                uploaded_trails.push(trail);
            }
        }
        let (saved_records, saved_trails) = (uploaded_records.len(), uploaded_trails.len());
        run_blocking(&app_state.database, move |database| {
            for record in &uploaded_records {
                graph::save_edge_record(database, record)?;
            }
            for trail in &uploaded_trails {
                graph::save_edge_trail(database, trail)?;
            }
            Ok(())
        })
        .await?;
        Ok(json!({
            "changeset_id": outcome.changeset_id,
            "api_base_url": outcome.api_base_url,
            "target": target.as_str(),
            "uploaded_records": saved_records,
            "uploaded_trails": saved_trails,
            "skipped": change_set.skipped,
            "counts": change_set.counts(),
        }))
    }
    .await;
    respond(result)
}

async fn profile_handler(State(app_state): State<AppState>) -> Response {
    let result = run_blocking(&app_state.database, |database| {
        let records = graph::list_edge_records(database)?;
        let trails = graph::list_edge_trails(database)?;
        Ok(json!(compute_profile(&records, &trails, now_milliseconds())))
    })
    .await;
    respond(result)
}
