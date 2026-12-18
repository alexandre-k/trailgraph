//! OpenStreetMap two-way merge endpoints.
//!
//! - `POST /api/maps/{id}/osm-seed`   — fetch OSM inside the map's bounds from Overpass (or take
//!   `overpass_json` from the body), cache it as `:OsmSeed`, and compare
//! - `POST /api/maps/{id}/osm-diff`   — compare again (`tolerance_m`), keeping earlier decisions
//! - `GET  /api/maps/{id}/osm-review` — the stored comparison with the user's decisions
//! - `POST /api/maps/{id}/osm-review` — decide one item (approve / deprecate / delete / ignore /
//!   reset, tag edits, apply geometry, survey position)
//! - `GET  /api/maps/{id}/export-osc` — approved items as OsmChange 0.6
//! - `GET  /api/maps/{id}/export-osm` — `?format=josm` (`.osm` with actions) or `?format=geojson`
//! - `POST /api/maps/{id}/osm-upload` — one changeset to the OSM API v0.6 (sandbox by default)
//! - `POST /api/maps/{id}/osm-similarity` — how far the traced trails agree with OSM, and the
//!   trails to check on the ground (`osm_similarity.rs`); read-only, fetches OSM only when the
//!   map has none cached

use super::{error_response, AppState};
use crate::graph;
use crate::graph::GeoBounds;
use crate::osm::{
    build_overpass_query, fetch_overpass_json, parse_overpass_json, OsmHttpClient, OsmSeedElement, DEFAULT_OVERPASS_URL,
};
use crate::osm_import::{MapFootprint, OsmImportSummary, OsmPoiImport};
use crate::osm_diff::{
    carry_over_reviews, clamp_tolerance, conflate, validate_review, ConflationInput, ItemReview, MergeStatus, RemovalAction,
    ReviewDecision, ReviewedItem,
};
use crate::osm_similarity::{check_similarity, SimilarityInput};
use crate::osm_export::{build_change_set, to_geojson, to_josm_xml, to_osmchange_xml, upload_osm_change, OsmApiTarget, OsmChangeSet};
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use relate::Database;
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A changeset comment must say what was done; OSM reviewers read it.
const MIN_CHANGESET_COMMENT_CHARS: usize = 10;
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(180);

pub(super) fn add_osm_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/maps/{id}/osm-seed", post(fetch_osm_seed_handler))
        .route("/api/maps/{id}/osm-diff", post(compare_with_osm_handler))
        .route("/api/maps/{id}/osm-review", get(get_osm_review_handler).post(decide_osm_item_handler))
        .route("/api/maps/{id}/export-osc", get(export_osc_handler))
        .route("/api/maps/{id}/export-osm", get(export_osm_handler))
        .route("/api/maps/{id}/osm-upload", post(upload_to_osm_handler))
        .route("/api/maps/{id}/osm-similarity", post(check_similarity_handler))
}

/// Failures of the merge endpoints, each with its HTTP status.
enum OsmRouteError {
    NotFound(String),
    Invalid(String),
    Conflict(String),
    Upstream(String),
    Internal(String),
}

impl IntoResponse for OsmRouteError {
    fn into_response(self) -> Response {
        match self {
            OsmRouteError::NotFound(message) => error_response(StatusCode::NOT_FOUND, message),
            OsmRouteError::Invalid(message) => error_response(StatusCode::UNPROCESSABLE_ENTITY, message),
            OsmRouteError::Conflict(message) => error_response(StatusCode::CONFLICT, message),
            OsmRouteError::Upstream(message) => error_response(StatusCode::BAD_GATEWAY, message),
            OsmRouteError::Internal(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        }
    }
}

impl OsmRouteError {
    fn into_message(self) -> String {
        match self {
            OsmRouteError::NotFound(message)
            | OsmRouteError::Invalid(message)
            | OsmRouteError::Conflict(message)
            | OsmRouteError::Upstream(message)
            | OsmRouteError::Internal(message) => message,
        }
    }
}

impl From<String> for OsmRouteError {
    fn from(message: String) -> Self {
        OsmRouteError::Internal(message)
    }
}

type OsmRouteResult<T> = Result<T, OsmRouteError>;

async fn run_blocking<T: Send + 'static>(
    database: &Arc<Database>,
    work: impl FnOnce(&Database) -> OsmRouteResult<T> + Send + 'static,
) -> OsmRouteResult<T> {
    let database = database.clone();
    tokio::task::spawn_blocking(move || work(&database))
        .await
        .map_err(|join_error| OsmRouteError::Internal(format!("OSM task: {join_error}")))?
}

fn now_seconds() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs() as i64).unwrap_or(0)
}

fn require_map(database: &Database, map_id: &str) -> OsmRouteResult<graph::MapRecord> {
    graph::load_map_record(database, map_id)?.ok_or_else(|| OsmRouteError::NotFound(format!("map '{map_id}' not found")))
}

/// Compare the map with its cached OSM data and store the result, keeping earlier decisions.
fn compare_and_save(database: &Database, map_id: &str, tolerance_m: Option<f64>) -> OsmRouteResult<()> {
    let record = require_map(database, map_id)?;
    if graph::osm_seed_summary(database, map_id)?.is_none() {
        return Err(OsmRouteError::Conflict("no OSM data for this map yet: fetch OSM first".into()));
    }
    let tolerance_m = clamp_tolerance(tolerance_m.or(graph::stored_osm_tolerance(database, map_id)?));
    let seed = graph::load_osm_seed(database, map_id)?;
    let (pois, paths) = graph::load_conflation_features(database, map_id)?;
    let items = conflate(&ConflationInput {
        bounds: record.bounds,
        pois: &pois,
        paths: &paths,
        seed: &seed,
        tolerance_m,
    });
    let previous = graph::load_merge_review(database, map_id)?;
    let reviewed = carry_over_reviews(items, &previous);
    graph::save_merge_review(database, map_id, &reviewed, tolerance_m)?;
    Ok(())
}

fn reviewed_item_json(reviewed: &ReviewedItem) -> JsonValue {
    let mut value = serde_json::to_value(&reviewed.item).unwrap_or(JsonValue::Null);
    value["review"] = serde_json::to_value(&reviewed.review).unwrap_or(JsonValue::Null);
    value["effective_status"] = json!(reviewed.effective_status().as_str());
    value["exportable"] = json!(reviewed.is_exportable());
    value["final_tags"] = json!(reviewed.final_tags());
    value["applies_geometry"] = json!(reviewed.applies_geometry());
    value
}

/// The stored comparison of `map_id` as the review sheet reads it.
fn review_payload(database: &Database, map_id: &str) -> OsmRouteResult<JsonValue> {
    require_map(database, map_id)?;
    let items = graph::load_merge_review(database, map_id)?;
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for status in [
        MergeStatus::New,
        MergeStatus::Modified,
        MergeStatus::Matched,
        MergeStatus::CandidateRemoved,
        MergeStatus::ConfirmedRemoved,
        MergeStatus::Uploaded,
    ] {
        counts.insert(status.as_str(), 0);
    }
    for reviewed in &items {
        *counts.entry(reviewed.effective_status().as_str()).or_default() += 1;
    }
    let approved = items.iter().filter(|reviewed| reviewed.is_exportable()).count();
    let ignored = items.iter().filter(|reviewed| reviewed.review.decision == ReviewDecision::Ignored).count();
    Ok(json!({
        "map_id": map_id,
        "seed": graph::osm_seed_summary(database, map_id)?,
        "tolerance_m": clamp_tolerance(graph::stored_osm_tolerance(database, map_id)?),
        "counts": counts,
        "approved": approved,
        "ignored": ignored,
        "items": items.iter().map(reviewed_item_json).collect::<Vec<_>>(),
        "changesets": graph::list_osm_changesets(database, map_id)?,
    }))
}

/// The Overpass instance to ask: `OVERPASS_API_URL`, else the public one.
fn overpass_url() -> String {
    std::env::var("OVERPASS_API_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OVERPASS_URL.to_string())
}

/// OSM elements for the merge step of a scan or a path refresh.
pub(super) struct OsmMergeElements {
    pub elements: Vec<OsmSeedElement>,
    /// The Overpass URL when they were fetched now (and still need caching); `None` = cache.
    pub fetched_from: Option<String>,
}

/// The OSM elements around `bounds`: the map's cached ones when `prefers_cache` and it has
/// some, else fresh from Overpass.
pub(super) async fn osm_elements_for_merge(
    app_state: &AppState,
    map_id: &str,
    bounds: &GeoBounds,
    prefers_cache: bool,
) -> Result<OsmMergeElements, String> {
    if prefers_cache {
        let id_for_seed = map_id.to_string();
        let cached = run_blocking(&app_state.database, move |database| Ok(graph::load_osm_seed(database, &id_for_seed)?))
            .await
            .map_err(OsmRouteError::into_message)?;
        if !cached.is_empty() {
            return Ok(OsmMergeElements {
                elements: cached,
                fetched_from: None,
            });
        }
    }
    let source_url = overpass_url();
    let text = fetch_overpass_json(&source_url, &build_overpass_query(bounds)).await?;
    let elements = parse_overpass_json(&text)?;
    Ok(OsmMergeElements {
        elements,
        fetched_from: Some(source_url),
    })
}

/// After the merged graph is saved: cache freshly fetched elements for the review, then fold
/// the OSM places into the map's POIs.
pub(super) fn finish_osm_merge(
    database: &Database,
    map_record: &graph::MapRecord,
    merge_elements: &OsmMergeElements,
    tolerance_m: f64,
) -> Result<OsmPoiImport, String> {
    if let Some(source_url) = &merge_elements.fetched_from {
        graph::store_osm_seed(database, &map_record.id, &merge_elements.elements, now_seconds(), source_url)?;
    }
    graph::merge_osm_pois_into_map(database, map_record, &merge_elements.elements, tolerance_m)
}

/// The `osm_merge` member of a scan or refresh reply.
pub(super) fn osm_merge_report(
    merge_elements: &OsmMergeElements,
    path_summary: &OsmImportSummary,
    poi_import: &OsmPoiImport,
) -> JsonValue {
    json!({
        "status": "merged",
        "source": if merge_elements.fetched_from.is_some() { "overpass" } else { "cache" },
        "element_count": merge_elements.elements.len(),
        "paths_added": path_summary.paths_added,
        "path_length_m": path_summary.path_length_m,
        "edges_split": path_summary.edges_split,
        "pois_added": poi_import.new_pois.len(),
        "pois_named": poi_import.name_fills.len(),
        "pois_skipped": poi_import.skipped,
    })
}

/// The `osm_merge` member when the merge could not run; the map itself is saved without it.
pub(super) fn osm_merge_failure_report(error: &str) -> JsonValue {
    json!({ "status": "failed", "error": error })
}

/// Whether ski runs and lifts belong on this map.
pub(super) fn merges_ski_ways(map_type: &str, merged: &crate::merge::MergedGraph) -> bool {
    map_type == "ski"
        || merged
            .edges
            .iter()
            .any(|edge| matches!(edge.edge_type.as_str(), "SKI_RUN" | "LIFT_TO"))
}

#[derive(Deserialize, Default)]
struct OsmSeedRequest {
    /// An Overpass reply fetched elsewhere (object or JSON text); otherwise the server fetches.
    overpass_json: Option<JsonValue>,
    tolerance_m: Option<f64>,
}

fn parse_optional_body<T: for<'de> Deserialize<'de> + Default>(body: &Bytes) -> OsmRouteResult<T> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|error| OsmRouteError::Invalid(format!("invalid JSON body: {error}")))
}

async fn fetch_osm_seed_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    match fetch_osm_seed(app_state, map_id, body).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn fetch_osm_seed(app_state: AppState, map_id: String, body: Bytes) -> OsmRouteResult<JsonValue> {
    let request: OsmSeedRequest = parse_optional_body(&body)?;
    let id_for_record = map_id.clone();
    let record = run_blocking(&app_state.database, move |database| require_map(database, &id_for_record)).await?;
    let (overpass_text, source_url) = match request.overpass_json {
        Some(JsonValue::String(text)) => (text, "client".to_string()),
        Some(value) => (value.to_string(), "client".to_string()),
        None => {
            let overpass_url = overpass_url();
            let text = fetch_overpass_json(&overpass_url, &build_overpass_query(&record.bounds))
                .await
                .map_err(OsmRouteError::Upstream)?;
            (text, overpass_url)
        }
    };
    let elements = parse_overpass_json(&overpass_text).map_err(OsmRouteError::Invalid)?;
    let tolerance_m = request.tolerance_m;
    run_blocking(&app_state.database, move |database| {
        graph::store_osm_seed(database, &map_id, &elements, now_seconds(), &source_url)?;
        compare_and_save(database, &map_id, tolerance_m)?;
        review_payload(database, &map_id)
    })
    .await
}

#[derive(Deserialize, Default)]
struct SimilarityRequest {
    /// The map's georeference error in metres; estimated from the data when absent.
    georeference_error_m: Option<f64>,
    /// A match distance to use as is (overrides `georeference_error_m`).
    tolerance_m: Option<f64>,
}

/// Share of the image's shorter side left out along its edges: OSM ways cut by the edge of the
/// photo are compared only where the photo clearly shows them.
const SIMILARITY_FOOTPRINT_MARGIN_FRACTION: f64 = 0.02;

async fn check_similarity_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    match check_map_similarity(app_state, map_id, body).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn check_map_similarity(app_state: AppState, map_id: String, body: Bytes) -> OsmRouteResult<JsonValue> {
    let request: SimilarityRequest = parse_optional_body(&body)?;
    let id_for_lookup = map_id.clone();
    let (record, has_seed) = run_blocking(&app_state.database, move |database| {
        let record = require_map(database, &id_for_lookup)?;
        let has_seed = graph::osm_seed_summary(database, &id_for_lookup)?.is_some();
        Ok((record, has_seed))
    })
    .await?;
    // Overpass is asked only when nothing is cached; the review then compares the same data.
    let fetched = if has_seed {
        None
    } else {
        let overpass_url = overpass_url();
        let text = fetch_overpass_json(&overpass_url, &build_overpass_query(&record.bounds))
            .await
            .map_err(OsmRouteError::Upstream)?;
        Some((parse_overpass_json(&text).map_err(OsmRouteError::Invalid)?, overpass_url))
    };
    run_blocking(&app_state.database, move |database| {
        let osm_source = if let Some((elements, overpass_url)) = fetched {
            graph::store_osm_seed(database, &map_id, &elements, now_seconds(), &overpass_url)?;
            compare_and_save(database, &map_id, None)?;
            "overpass"
        } else {
            "cache"
        };
        let seed = graph::load_osm_seed(database, &map_id)?;
        let (_, paths) = graph::load_conflation_features(database, &map_id)?;
        let rectification = graph::load_map_rectification(database, &map_id)?;
        let footprint = MapFootprint {
            transform: &record.transform,
            width: record.image_width.max(1) as f64,
            height: record.image_height.max(1) as f64,
            rectification: rectification.as_ref(),
        };
        let margin_px = SIMILARITY_FOOTPRINT_MARGIN_FRACTION * footprint.width.min(footprint.height);
        let is_on_map = |latitude: f64, longitude: f64| -> bool {
            let (pixel_x, pixel_y) = record.transform.inverse((latitude, longitude));
            footprint.contains(latitude, longitude)
                && pixel_x >= margin_px
                && pixel_x <= footprint.width - margin_px
                && pixel_y >= margin_px
                && pixel_y <= footprint.height - margin_px
        };
        let report = check_similarity(&SimilarityInput {
            bounds: record.bounds,
            paths: &paths,
            seed: &seed,
            georeference_error_m: request.georeference_error_m,
            tolerance_m: request.tolerance_m,
            is_on_map: &is_on_map,
        });
        let mut payload = serde_json::to_value(&report).map_err(|error| OsmRouteError::Internal(format!("similarity report: {error}")))?;
        payload["map_id"] = json!(map_id);
        payload["osm_source"] = json!(osm_source);
        payload["seed"] = graph::osm_seed_summary(database, &map_id)?.unwrap_or(JsonValue::Null);
        Ok(payload)
    })
    .await
}

#[derive(Deserialize, Default)]
struct CompareRequest {
    tolerance_m: Option<f64>,
}

async fn compare_with_osm_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let request: CompareRequest = parse_optional_body(&body)?;
        run_blocking(&app_state.database, move |database| {
            compare_and_save(database, &map_id, request.tolerance_m)?;
            review_payload(database, &map_id)
        })
        .await
    }
    .await;
    match result {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn get_osm_review_handler(State(app_state): State<AppState>, AxumPath(map_id): AxumPath<String>) -> Response {
    match run_blocking(&app_state.database, move |database| review_payload(database, &map_id)).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct SurveyPosition {
    lat: f64,
    lon: f64,
    accuracy_m: Option<f64>,
}

#[derive(Deserialize)]
struct ReviewRequest {
    item_id: String,
    /// `approve`, `deprecate`, `delete`, `ignore`, `pending` or `reset`.
    decision: String,
    tag_overrides: Option<BTreeMap<String, String>>,
    apply_geometry: Option<bool>,
    note: Option<String>,
    /// Move the POI to a position logged in the field before deciding.
    survey_position: Option<SurveyPosition>,
}

async fn decide_osm_item_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    Json(request): Json<ReviewRequest>,
) -> Response {
    match run_blocking(&app_state.database, move |database| decide_osm_item(database, &map_id, request)).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

fn decide_osm_item(database: &Database, map_id: &str, request: ReviewRequest) -> OsmRouteResult<JsonValue> {
    require_map(database, map_id)?;
    if let Some(position) = &request.survey_position {
        let Some(poi_id) = request.item_id.strip_prefix("poi:") else {
            return Err(OsmRouteError::Invalid("only places (poi:…) take a survey position".into()));
        };
        if !position.lat.is_finite() || !position.lon.is_finite() {
            return Err(OsmRouteError::Invalid("survey position must be finite".into()));
        }
        graph::move_poi_to_survey_position(database, map_id, poi_id, position.lat, position.lon, position.accuracy_m)
            .map_err(OsmRouteError::Invalid)?;
        compare_and_save(database, map_id, None)?;
    }

    let items = graph::load_merge_review(database, map_id)?;
    let Some(current) = items.iter().find(|reviewed| reviewed.item.item_id == request.item_id) else {
        return Err(OsmRouteError::NotFound(format!("no OSM merge item '{}' on this map", request.item_id)));
    };
    if current.review.decision == ReviewDecision::Uploaded {
        return Err(OsmRouteError::Conflict(format!(
            "'{}' was already uploaded to OSM; fetch OSM again to review it anew",
            request.item_id
        )));
    }
    let previous = current.review.clone();
    let (decision, removal_action) = match request.decision.trim() {
        "approve" => (ReviewDecision::Approved, RemovalAction::None),
        "deprecate" => (ReviewDecision::Approved, RemovalAction::Deprecate),
        "delete" => (ReviewDecision::Approved, RemovalAction::Delete),
        "ignore" => (ReviewDecision::Ignored, RemovalAction::None),
        "pending" => (ReviewDecision::Pending, previous.removal_action),
        "reset" => (ReviewDecision::Pending, RemovalAction::None),
        other => {
            return Err(OsmRouteError::Invalid(format!(
                "unknown decision '{other}': use approve, deprecate, delete, ignore, pending or reset"
            )))
        }
    };
    let review = if request.decision.trim() == "reset" {
        ItemReview::default()
    } else {
        ItemReview {
            decision,
            removal_action,
            tag_overrides: request.tag_overrides.unwrap_or(previous.tag_overrides),
            apply_geometry: request.apply_geometry.unwrap_or(previous.apply_geometry),
            note: request.note.or(previous.note),
        }
    };
    validate_review(&current.item, &review).map_err(OsmRouteError::Invalid)?;
    let updated = ReviewedItem {
        item: current.item.clone(),
        review,
    };
    graph::save_reviewed_items(database, map_id, &[updated])?;
    review_payload(database, map_id)
}

fn load_change_set(database: &Database, map_id: &str) -> OsmRouteResult<(Vec<ReviewedItem>, OsmChangeSet)> {
    require_map(database, map_id)?;
    let items = graph::load_merge_review(database, map_id)?;
    let seed = graph::load_osm_seed(database, map_id)?;
    let change_set = build_change_set(&items, &seed);
    Ok((items, change_set))
}

fn safe_file_stem(map_id: &str) -> String {
    map_id
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() || character == '-' || character == '_' { character } else { '_' })
        .collect()
}

fn file_response(content_type: &'static str, file_name: String, body: String, change_set: &OsmChangeSet) -> Response {
    let mut response = (StatusCode::OK, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{file_name}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    if let Ok(value) = HeaderValue::from_str(&change_set.counts().to_string()) {
        headers.insert("x-trailgraph-osm-counts", value);
    }
    response
}

async fn export_osc_handler(State(app_state): State<AppState>, AxumPath(map_id): AxumPath<String>) -> Response {
    let id_for_load = map_id.clone();
    match run_blocking(&app_state.database, move |database| load_change_set(database, &id_for_load)).await {
        Ok((_, change_set)) => file_response(
            "application/xml; charset=utf-8",
            format!("{}.osc", safe_file_stem(&map_id)),
            to_osmchange_xml(&change_set, None),
            &change_set,
        ),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct ExportOsmQuery {
    format: Option<String>,
}

async fn export_osm_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    Query(query): Query<ExportOsmQuery>,
) -> Response {
    let format = query.format.unwrap_or_else(|| "josm".into()).trim().to_lowercase();
    if format != "josm" && format != "geojson" {
        return error_response(StatusCode::BAD_REQUEST, format!("unknown format '{format}': use josm or geojson"));
    }
    let id_for_load = map_id.clone();
    match run_blocking(&app_state.database, move |database| load_change_set(database, &id_for_load)).await {
        Ok((items, change_set)) if format == "geojson" => file_response(
            "application/geo+json",
            format!("{}.osm-review.geojson", safe_file_stem(&map_id)),
            to_geojson(&items).to_string(),
            &change_set,
        ),
        Ok((_, change_set)) => file_response(
            "application/xml; charset=utf-8",
            format!("{}.osm", safe_file_stem(&map_id)),
            to_josm_xml(&change_set),
            &change_set,
        ),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct UploadRequest {
    access_token: String,
    target: Option<String>,
    changeset_comment: String,
    confirm_production: Option<bool>,
}

/// Maps with an upload in flight: a second tap must not open a second changeset.
fn uploads_in_flight() -> &'static Mutex<HashSet<String>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

struct UploadGuard(String);

impl Drop for UploadGuard {
    fn drop(&mut self) {
        if let Ok(mut in_flight) = uploads_in_flight().lock() {
            in_flight.remove(&self.0);
        }
    }
}

async fn upload_to_osm_handler(
    State(app_state): State<AppState>,
    AxumPath(map_id): AxumPath<String>,
    Json(request): Json<UploadRequest>,
) -> Response {
    match upload_to_osm(app_state, map_id, request).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn upload_to_osm(app_state: AppState, map_id: String, request: UploadRequest) -> OsmRouteResult<JsonValue> {
    let access_token = request.access_token.trim().to_string();
    if access_token.is_empty() {
        return Err(OsmRouteError::Invalid("an OSM OAuth2 access token is required".into()));
    }
    let comment = request.changeset_comment.trim().to_string();
    if comment.chars().count() < MIN_CHANGESET_COMMENT_CHARS {
        return Err(OsmRouteError::Invalid(format!(
            "write a changeset comment of at least {MIN_CHANGESET_COMMENT_CHARS} characters saying what you changed and how you know"
        )));
    }
    let target = OsmApiTarget::parse(request.target.as_deref().unwrap_or("sandbox"))
        .ok_or_else(|| OsmRouteError::Invalid("target must be sandbox or production".into()))?;
    if target == OsmApiTarget::Production && request.confirm_production != Some(true) {
        return Err(OsmRouteError::Invalid(
            "uploading to the live OpenStreetMap needs confirm_production: true".into(),
        ));
    }

    {
        let mut in_flight = uploads_in_flight().lock().map_err(|_| OsmRouteError::Internal("upload lock poisoned".into()))?;
        if !in_flight.insert(map_id.clone()) {
            return Err(OsmRouteError::Conflict("an upload for this map is already running".into()));
        }
    }
    let _guard = UploadGuard(map_id.clone());

    let id_for_load = map_id.clone();
    let (items, change_set) = run_blocking(&app_state.database, move |database| load_change_set(database, &id_for_load)).await?;
    if change_set.is_empty() {
        return Err(OsmRouteError::Conflict(if change_set.skipped.is_empty() {
            "nothing approved to upload".into()
        } else {
            format!(
                "nothing left to upload: {}",
                change_set.skipped.iter().map(|skipped| format!("{} ({})", skipped.item_id, skipped.reason)).collect::<Vec<_>>().join("; ")
            )
        }));
    }
    let client = OsmHttpClient::new(UPLOAD_TIMEOUT).map_err(OsmRouteError::Internal)?;
    let outcome = upload_osm_change(&client, &target.api_base_url(), &access_token, &comment, &change_set)
        .await
        .map_err(OsmRouteError::Upstream)?;

    let counts = change_set.counts();
    let skipped = serde_json::to_value(&change_set.skipped).unwrap_or(JsonValue::Null);
    let diff_result = serde_json::to_value(&outcome.diff_result).unwrap_or(JsonValue::Null);
    let changeset_id = outcome.changeset_id;
    let target_name = target.as_str();
    run_blocking(&app_state.database, move |database| {
        graph::record_osm_upload(database, &map_id, &items, &change_set, &outcome, target_name, &comment, now_seconds())?;
        let review = review_payload(database, &map_id)?;
        Ok(json!({
            "changeset_id": changeset_id,
            "target": target_name,
            "url": review["changesets"][0]["url"],
            "counts": counts,
            "skipped": skipped,
            "diff_result": diff_result,
            "review": review,
        }))
    })
    .await
}
