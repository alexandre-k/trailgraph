//! `plan.rs` — Vision-Language Model (VLM) HTTP client and offline fixture planner.
//!
//! Queries an OpenAI-compatible `/v1/chat/completions` endpoint (`VLM_URL` or
//! `VLM_ENDPOINT`, defaulting to `http://127.0.0.1:9931/v1/chat/completions`; `VLM_URL=off`
//! switches it off)
//! to extract semantic POIs (`name`, `name_en`, `category`, normalized `[x, y]`
//! on a `0..=1000` scale mapped into `[0.0, 1.0]` UV space), map type,
//! bounding box, and legend entries. Supports offline JSON fixtures and graceful
//! CV-only fallback when no VLM server is reachable.

use crate::classical::ExtractionMode;
use crate::style::{ColorFamily, Difficulty, EdgeKind, Legend};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Set by `--demo`: without `VLM_URL` / `VLM_ENDPOINT` the endpoint is off instead of
/// `DEFAULT_VLM_URL`, so a demo never waits on a model server that is not there.
static BUILT_IN_VLM_URL_DISABLED: AtomicBool = AtomicBool::new(false);

/// A `llama-server` on this machine. Point `VLM_URL` at any other OpenAI-compatible server.
pub const DEFAULT_VLM_URL: &str = "http://127.0.0.1:9931/v1/chat/completions";
/// `VLM_URL` value meaning "no vision model": scans trace paths with computer vision only and
/// never wait on an endpoint (`none` and `disabled` are accepted too).
pub const VLM_URL_OFF: &str = "off";
/// Why a scan got no VLM reading when the endpoint is switched off.
pub const VLM_OFF_DETAIL: &str =
    "no vision model configured (VLM_URL=off): paths traced on this machine, no POI labels read; set VLM_URL to read labels";
pub const DEFAULT_VLM_MODEL: &str = "gemma-3-12b-it-Q4_K_M";
pub const DEFAULT_VLM_TEMPERATURE: f64 = 0.1;
pub const DEFAULT_VLM_MAX_TOKENS: u32 = 2048;
/// Reasoning switched off in every VLM request (`"reasoning": {"effort": "none"}`): the map
/// readings are short JSON answers, and thinking tokens only cost time and the token budget.
pub const VLM_REASONING_EFFORT: &str = "none";
pub const DEFAULT_VLM_TIMEOUT_SECONDS: u64 = 240;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VlmPoi {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub name_en: Option<String>,
    #[serde(default = "default_poi_category")]
    pub category: String,
    /// Normalized horizontal coordinate in `[0.0, 1.0]` UV space (or raw before normalization).
    pub x: f64,
    /// Normalized vertical coordinate in `[0.0, 1.0]` UV space (or raw before normalization).
    pub y: f64,
}

fn default_poi_category() -> String {
    "waypoint".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VlmLegendEntry {
    pub label: String,
    pub color_family: String,
    pub edge_kind: String,
    #[serde(default = "default_unknown_difficulty")]
    pub difficulty: String,
    #[serde(default)]
    pub is_dashed: bool,
    #[serde(default = "default_true")]
    pub is_routable: bool,
}

fn default_unknown_difficulty() -> String {
    "unknown".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VlmPlan {
    #[serde(default = "default_map_type")]
    pub map_type: String,
    #[serde(default)]
    pub map_bbox: Option<[f64; 4]>,
    #[serde(default)]
    pub you_are_here: Option<[f64; 2]>,
    #[serde(default)]
    pub pois: Vec<VlmPoi>,
    #[serde(default)]
    pub legend: Vec<VlmLegendEntry>,
}

fn default_map_type() -> String {
    "auto".to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanSource {
    Live,
    Fixture,
    OfflineCvOnly,
    /// The caller switched every VLM stage off: no VLM request was made.
    VlmDisabled,
}

impl PlanSource {
    /// Stable `vlm_status` string stored on `:MapRecord` and returned by the API.
    pub fn as_wire_str(self) -> &'static str {
        match self {
            PlanSource::Live => "live",
            PlanSource::Fixture => "fixture",
            PlanSource::OfflineCvOnly => "offline_cv_only",
            PlanSource::VlmDisabled => "vlm_disabled",
        }
    }
}

/// Which VLM stages a map scan may call (`use_vlm_pois` / `use_vlm_paths` on the wire).
///
/// - `pois`: read POI labels (park label strips or the whole-image POI prompt).
/// - `paths`: ask the VLM for the map type, the map frame and the line legend, which
///   steer path extraction and classification.
///
/// A disabled stage is never sent to the VLM; with both disabled no request is made and
/// the map is transposed from the calibration anchors with CV-only path extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VlmStages {
    pub pois: bool,
    pub paths: bool,
}

impl VlmStages {
    pub const ALL: VlmStages = VlmStages { pois: true, paths: true };
    pub const NONE: VlmStages = VlmStages { pois: false, paths: false };
    pub const POIS_ONLY: VlmStages = VlmStages { pois: true, paths: false };
    pub const PATHS_ONLY: VlmStages = VlmStages { pois: false, paths: true };

    pub fn from_flags(use_vlm_pois: Option<bool>, use_vlm_paths: Option<bool>) -> Self {
        VlmStages {
            pois: use_vlm_pois.unwrap_or(true),
            paths: use_vlm_paths.unwrap_or(true),
        }
    }

    pub fn any(self) -> bool {
        self.pois || self.paths
    }

    pub fn describe(self) -> &'static str {
        match (self.pois, self.paths) {
            (true, true) => "POIs + paths",
            (true, false) => "POIs only",
            (false, true) => "paths only",
            (false, false) => "none",
        }
    }
}

impl Default for VlmStages {
    fn default() -> Self {
        VlmStages::ALL
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanOutcome {
    pub plan: VlmPlan,
    pub status: PlanSource,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct PlanOptions {
    pub endpoint_override: Option<String>,
    pub model_override: Option<String>,
    pub api_key: Option<String>,
    pub fixture_plan: Option<VlmPlan>,
    pub requested_map_type: Option<String>,
    pub timeout_seconds: Option<u64>,
    pub vlm_stages: VlmStages,
    /// Where replies are kept and reused (`vlm_cache.rs`); `None` asks the model every time.
    pub reply_cache_dir: Option<std::path::PathBuf>,
    /// Ask the model even when a reply is kept, and keep the new one (**Refresh VLM**).
    pub skip_cached_replies: bool,
}

impl VlmPlan {
    /// Convert any VLM-extracted legend entries into a `style::Legend` override.
    pub fn to_style_legend(&self) -> Option<Legend> {
        if self.legend.is_empty() {
            return None;
        }
        let mut entries = Vec::new();
        for item in &self.legend {
            if !item.is_routable {
                continue;
            }
            let Some(family) = parse_color_family(&item.color_family) else {
                continue;
            };
            let edge_kind = parse_edge_kind(&item.edge_kind, item.is_dashed);
            let difficulty = parse_difficulty(&item.difficulty);
            entries.push((family, edge_kind, difficulty));
        }
        if entries.is_empty() {
            None
        } else {
            Some(Legend {
                entries,
                min_chroma: 26.0,
            })
        }
    }

    pub fn resolved_extraction_mode(&self, requested: Option<&str>) -> ExtractionMode {
        let candidate = requested
            .filter(|value| !value.trim().is_empty() && *value != "auto")
            .unwrap_or(self.map_type.as_str());
        match candidate.to_ascii_lowercase().as_str() {
            "ski" | "ski_map" | "resort" => ExtractionMode::Ski,
            "town" | "city" | "flyer" => ExtractionMode::Town,
            "station" | "subway" | "transit" => ExtractionMode::Station,
            "general" => ExtractionMode::General,
            _ => ExtractionMode::Auto,
        }
    }
}

fn parse_color_family(name: &str) -> Option<ColorFamily> {
    match name.trim().to_ascii_lowercase().as_str() {
        "black" | "dark" => Some(ColorFamily::Black),
        "white" => Some(ColorFamily::White),
        "grey" | "gray" => Some(ColorFamily::Grey),
        "red" | "crimson" => Some(ColorFamily::Red),
        "orange" | "amber" => Some(ColorFamily::Orange),
        "yellow" | "gold" => Some(ColorFamily::Yellow),
        "green" | "lime" => Some(ColorFamily::Green),
        "blue" | "cyan" => Some(ColorFamily::Blue),
        "purple" | "violet" => Some(ColorFamily::Purple),
        _ => None,
    }
}

fn parse_edge_kind(name: &str, is_dashed: bool) -> EdgeKind {
    match name.trim().to_ascii_lowercase().as_str() {
        "lift" | "gondola" | "chairlift" => EdgeKind::Lift,
        "course" | "ski_run" | "run" => EdgeKind::Course,
        _ if is_dashed => EdgeKind::Lift,
        _ => EdgeKind::Plain,
    }
}

fn parse_difficulty(name: &str) -> Difficulty {
    match name.trim().to_ascii_lowercase().as_str() {
        "beginner" | "easy" | "novice" | "green" => Difficulty::Beginner,
        "intermediate" | "moderate" | "medium" | "red" | "blue" => Difficulty::Intermediate,
        "expert" | "advanced" | "hard" | "black" => Difficulty::Expert,
        _ => Difficulty::Unknown,
    }
}

/// `VLM_PROVIDER` names and their chat completions URLs: pick a provider by name and only set
/// `VLM_MODEL` and `VLM_API_KEY` (bring your own key). `VLM_URL` / `VLM_ENDPOINT` win over it.
pub const VLM_PROVIDER_URLS: [(&str, &str); 5] = [
    ("openrouter", "https://openrouter.ai/api/v1/chat/completions"),
    ("openai", "https://api.openai.com/v1/chat/completions"),
    ("ollama", "http://localhost:11434/v1/chat/completions"),
    ("lmstudio", "http://localhost:1234/v1/chat/completions"),
    ("llamacpp", "http://localhost:8080/v1/chat/completions"),
];

/// The chat completions URL of a `VLM_PROVIDER` name (case and `-` / `_` / `.` ignored).
pub fn vlm_provider_url(provider: &str) -> Option<&'static str> {
    let wanted: String = provider
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|character| !matches!(character, '-' | '_' | '.' | ' '))
        .collect();
    VLM_PROVIDER_URLS
        .iter()
        .find(|(name, _)| *name == wanted)
        .map(|(_, url)| *url)
}

/// Resolve the configured VLM endpoint URL (per-request override -> `VLM_URL` ->
/// `VLM_ENDPOINT` -> `VLM_PROVIDER` -> default), as a full chat completions URL
/// ([`normalize_chat_completions_url`]). The result is [`VLM_URL_OFF`] when the endpoint is
/// switched off (see [`vlm_endpoint_is_off`]).
pub fn resolve_vlm_url(override_url: Option<&str>) -> String {
    let provider_url = std::env::var("VLM_PROVIDER").ok().and_then(|provider| vlm_provider_url(&provider));
    resolve_vlm_url_from(
        override_url,
        std::env::var("VLM_URL").ok().as_deref(),
        std::env::var("VLM_ENDPOINT").ok().as_deref().or(provider_url),
        BUILT_IN_VLM_URL_DISABLED.load(Ordering::Relaxed),
    )
}

/// [`resolve_vlm_url`] with its inputs given: the per-request override, `VLM_URL`,
/// `VLM_ENDPOINT` (or the `VLM_PROVIDER` URL), and whether the built-in default is disabled
/// (demo mode).
pub fn resolve_vlm_url_from(
    override_url: Option<&str>,
    env_vlm_url: Option<&str>,
    env_vlm_endpoint: Option<&str>,
    built_in_default_disabled: bool,
) -> String {
    let configured = [override_url, env_vlm_url, env_vlm_endpoint]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|value| !value.is_empty());
    match configured {
        Some(value) if vlm_endpoint_is_off(value) => VLM_URL_OFF.to_string(),
        Some(value) => normalize_chat_completions_url(value),
        None if built_in_default_disabled => VLM_URL_OFF.to_string(),
        None => DEFAULT_VLM_URL.to_string(),
    }
}

/// Accept a server root (`http://localhost:11434`), its `/v1` base (`https://api.openai.com/v1`)
/// or the full `/v1/chat/completions` URL, and return the full URL; a URL with another path (a
/// gateway's own route) and a value without a scheme are kept as they are.
pub fn normalize_chat_completions_url(url: &str) -> String {
    let trimmed = url.trim();
    let Some(scheme_end) = trimmed.find("://") else {
        return trimmed.to_string();
    };
    let without_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let path_start = without_query[scheme_end + 3..]
        .find('/')
        .map(|offset| scheme_end + 3 + offset)
        .unwrap_or(without_query.len());
    let (origin, path) = without_query.split_at(path_start);
    let path = path.trim_end_matches('/');
    if path.ends_with("/chat/completions") {
        trimmed.to_string()
    } else if path.is_empty() {
        format!("{origin}/v1/chat/completions")
    } else if path.ends_with("/v1") || path.ends_with("/api/v1") {
        format!("{origin}{path}/chat/completions")
    } else {
        trimmed.to_string()
    }
}

/// True for an endpoint value that switches the VLM off (`off`, `none`, `disabled`).
pub fn vlm_endpoint_is_off(endpoint: &str) -> bool {
    matches!(endpoint.trim().to_ascii_lowercase().as_str(), "off" | "none" | "disabled")
}

/// Demo mode: when neither `VLM_URL` nor `VLM_ENDPOINT` is set, use no VLM rather than
/// [`DEFAULT_VLM_URL`]. A configured endpoint still wins.
pub fn disable_built_in_vlm_url() {
    BUILT_IN_VLM_URL_DISABLED.store(true, Ordering::Relaxed);
}

/// True when VLM requests for `options` would go nowhere: the resolved endpoint is off.
pub fn vlm_is_off(options: &PlanOptions) -> bool {
    vlm_endpoint_is_off(&resolve_vlm_url(options.endpoint_override.as_deref()))
}

/// Load a `VlmPlan` JSON fixture from disk.
pub fn load_plan_fixture<P: AsRef<Path>>(path: P) -> Result<VlmPlan, String> {
    let raw_bytes =
        std::fs::read(path.as_ref()).map_err(|error| format!("read VLM fixture: {error}"))?;
    let parsed_json: JsonValue =
        serde_json::from_slice(&raw_bytes).map_err(|error| format!("parse VLM fixture: {error}"))?;
    normalize_plan_value(&parsed_json, 1.0, 1.0)
}

/// Coordinate scale detected in a VLM JSON payload or point pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CoordSpace {
    UnitFloat,
    NormalizedThousand,
    RawPixels { width: f64, height: f64 },
}

/// Normalize a single coordinate pair into `[0.0, 1.0]` UV space, accepting
/// `[0.0, 1.0]` unit floats, `[0, 1000]` normalized integers, or raw image pixel
/// coordinates when `image_width` and `image_height` exceed 1.
pub fn normalize_coord(
    raw_x: f64,
    raw_y: f64,
    image_width: f64,
    image_height: f64,
) -> Option<[f64; 2]> {
    if !raw_x.is_finite() || !raw_y.is_finite() {
        return None;
    }
    let (norm_x, norm_y) = if (0.0..=1.0).contains(&raw_x) && (0.0..=1.0).contains(&raw_y) {
        (raw_x, raw_y)
    } else if (0.0..=1000.0).contains(&raw_x) && (0.0..=1000.0).contains(&raw_y) {
        (raw_x / 1000.0, raw_y / 1000.0)
    } else if image_width > 1.0 && image_height > 1.0 {
        (raw_x / image_width, raw_y / image_height)
    } else {
        (raw_x / 1000.0, raw_y / 1000.0)
    };
    if (0.0..=1.0).contains(&norm_x) && (0.0..=1.0).contains(&norm_y) {
        Some([norm_x, norm_y])
    } else {
        None
    }
}

/// Detect a consistent coordinate space across a batch of raw POI coordinates so
/// `[0, 1000]` integers and `[0.0, 1.0]` floats are never mixed within one payload.
pub fn detect_coord_space(
    raw_points: &[[f64; 2]],
    image_width: f64,
    image_height: f64,
) -> CoordSpace {
    let finite_points: Vec<[f64; 2]> = raw_points
        .iter()
        .copied()
        .filter(|point| point[0].is_finite() && point[1].is_finite())
        .collect();
    if finite_points.is_empty() {
        return CoordSpace::NormalizedThousand;
    }
    let all_unit = finite_points
        .iter()
        .all(|point| (0.0..=1.0).contains(&point[0]) && (0.0..=1.0).contains(&point[1]));
    if all_unit {
        return CoordSpace::UnitFloat;
    }
    let exceeds_thousand = finite_points
        .iter()
        .any(|point| point[0] > 1000.0 || point[1] > 1000.0);
    if exceeds_thousand && image_width > 1.0 && image_height > 1.0 {
        return CoordSpace::RawPixels {
            width: image_width,
            height: image_height,
        };
    }
    CoordSpace::NormalizedThousand
}

/// Apply a detected `CoordSpace` to convert a raw point into `[0.0, 1.0]` UV space.
pub fn apply_coord_space(raw_point: [f64; 2], coord_space: CoordSpace) -> Option<[f64; 2]> {
    let [raw_x, raw_y] = raw_point;
    if !raw_x.is_finite() || !raw_y.is_finite() {
        return None;
    }
    let [norm_x, norm_y] = match coord_space {
        CoordSpace::UnitFloat => [raw_x, raw_y],
        CoordSpace::NormalizedThousand => [raw_x / 1000.0, raw_y / 1000.0],
        CoordSpace::RawPixels { width, height } => {
            if width <= 1.0 || height <= 1.0 {
                return None;
            }
            [raw_x / width, raw_y / height]
        }
    };
    if (0.0..=1.0).contains(&norm_x) && (0.0..=1.0).contains(&norm_y) {
        Some([norm_x, norm_y])
    } else {
        None
    }
}

/// Normalize a slice of `VlmPoi` entries into `[0.0, 1.0]` UV coordinates consistently.
pub fn normalize_poi_coords_to_uv(
    pois: &[VlmPoi],
    image_width: f64,
    image_height: f64,
) -> Vec<VlmPoi> {
    let raw_points: Vec<[f64; 2]> = pois.iter().map(|poi| [poi.x, poi.y]).collect();
    let coord_space = detect_coord_space(&raw_points, image_width, image_height);
    pois.iter()
        .filter_map(|poi| {
            let [norm_x, norm_y] = apply_coord_space([poi.x, poi.y], coord_space)
                .or_else(|| normalize_coord(poi.x, poi.y, image_width, image_height))?;
            let mut normalized = poi.clone();
            normalized.x = norm_x;
            normalized.y = norm_y;
            Some(normalized)
        })
        .collect()
}

/// Strip markdown code fences (```json ... ``` or unclosed ```json) around a VLM reply.
pub fn strip_markdown_fences(raw_text: &str) -> &str {
    let trimmed = raw_text.trim();
    let without_open = if let Some(rest) = trimmed.strip_prefix("```") {
        if let Some(newline_offset) = rest.find('\n') {
            &rest[newline_offset + 1..]
        } else {
            rest.trim_start_matches("json").trim_start_matches("JSON")
        }
    } else {
        trimmed
    };
    let trimmed_body = without_open.trim();
    trimmed_body
        .strip_suffix("```")
        .map(str::trim)
        .unwrap_or(trimmed_body)
}

fn trim_dangling_json_tail(candidate: &str) -> String {
    let mut trimmed = candidate.trim_end().to_string();
    loop {
        while trimmed.ends_with(',')
            || trimmed.ends_with(|character: char| character.is_whitespace())
        {
            trimmed.pop();
        }
        // If truncation happened after `"key":` or a trailing key inside an object, strip that incomplete entry.
        if trimmed.ends_with(':') {
            if let Some(last_comma) = trimmed.rfind(',') {
                trimmed.truncate(last_comma);
                continue;
            }
            if let Some(last_brace) = trimmed.rfind('{') {
                trimmed.truncate(last_brace + 1);
                break;
            }
        }
        break;
    }
    trimmed
}

/// Repair truncated JSON returned by constrained or max-token-capped VLM responses
/// using an explicit LIFO delimiter stack.
pub fn repair_truncated_json(input: &str) -> String {
    let stripped = strip_markdown_fences(input);
    let start_offset = stripped.find('{').unwrap_or(0);
    let source = &stripped[start_offset..];

    let mut stack: Vec<char> = Vec::new();
    let mut inside_string = false;
    let mut escape_next = false;
    let mut safe_checkpoints: Vec<(usize, Vec<char>)> = Vec::new();
    let mut last_top_level_close: Option<usize> = None;

    for (byte_offset, character) in source.char_indices() {
        if inside_string {
            if escape_next {
                escape_next = false;
            } else if character == '\\' {
                escape_next = true;
            } else if character == '"' {
                inside_string = false;
            }
            continue;
        }
        match character {
            '"' => inside_string = true,
            '{' | '[' => stack.push(character),
            '}' => {
                if stack.last() == Some(&'{') {
                    stack.pop();
                    let end_offset = byte_offset + character.len_utf8();
                    if stack.is_empty() {
                        last_top_level_close = Some(end_offset);
                        break;
                    }
                    safe_checkpoints.push((end_offset, stack.clone()));
                }
            }
            ']' => {
                if stack.last() == Some(&'[') {
                    stack.pop();
                    let end_offset = byte_offset + character.len_utf8();
                    if stack.is_empty() {
                        last_top_level_close = Some(end_offset);
                        break;
                    }
                    safe_checkpoints.push((end_offset, stack.clone()));
                }
            }
            _ => {}
        }
    }

    if let Some(close_end) = last_top_level_close {
        return source[..close_end].to_string();
    }

    for (checkpoint_end, open_stack) in safe_checkpoints.into_iter().rev() {
        let candidate_prefix = trim_dangling_json_tail(&source[..checkpoint_end]);
        if candidate_prefix.is_empty() {
            continue;
        }
        let mut repaired = candidate_prefix;
        for opener in open_stack.iter().rev() {
            match opener {
                '{' => repaired.push('}'),
                '[' => repaired.push(']'),
                _ => {}
            }
        }
        if serde_json::from_str::<JsonValue>(&repaired).is_ok() {
            return repaired;
        }
    }

    let mut fallback = trim_dangling_json_tail(source);
    if inside_string {
        fallback.push('"');
    }
    for opener in stack.iter().rev() {
        match opener {
            '{' => fallback.push('}'),
            '[' => fallback.push(']'),
            _ => {}
        }
    }
    fallback
}

fn extract_first_json_object(input: &str) -> Option<&str> {
    let start_offset = input.find('{')?;
    let mut brace_depth = 0i32;
    let mut inside_string = false;
    let mut escape_next = false;
    for (relative_offset, character) in input[start_offset..].char_indices() {
        if inside_string {
            if escape_next {
                escape_next = false;
            } else if character == '\\' {
                escape_next = true;
            } else if character == '"' {
                inside_string = false;
            }
            continue;
        }
        match character {
            '"' => inside_string = true,
            '{' => brace_depth += 1,
            '}' => {
                brace_depth -= 1;
                if brace_depth == 0 {
                    return Some(
                        &input[start_offset..start_offset + relative_offset + character.len_utf8()],
                    );
                }
            }
            _ => {}
        }
    }
    None
}

fn entry_looks_like_poi(value: &JsonValue) -> bool {
    let has_coords = (value.get("x").is_some() && value.get("y").is_some())
        || value.get("coords").is_some()
        || value.get("xy").is_some()
        || value.get("position").is_some();
    has_coords && (value.get("name").is_some() || value.get("id").is_some())
}

/// Last-resort recovery: scan for every complete `{...}` POI object in truncated output
/// and wrap them in a `{"pois": [...]}` JSON object.
fn recover_complete_poi_objects(raw_text: &str) -> Option<JsonValue> {
    let mut recovered = Vec::new();
    let mut cursor = 0usize;
    while cursor < raw_text.len() {
        let Some(rel_start) = raw_text[cursor..].find('{') else {
            break;
        };
        let obj_start = cursor + rel_start;
        if let Some(candidate) = extract_first_json_object(&raw_text[obj_start..]) {
            if let Ok(parsed) = serde_json::from_str::<JsonValue>(candidate) {
                if parsed.get("pois").and_then(JsonValue::as_array).is_some() {
                    return Some(parsed);
                }
                if entry_looks_like_poi(&parsed) {
                    recovered.push(parsed);
                    cursor = obj_start + candidate.len();
                    continue;
                }
            }
        }
        let next_char_len = raw_text[obj_start..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
        cursor = obj_start + next_char_len;
    }

    if recovered.is_empty() {
        None
    } else {
        Some(json!({ "pois": recovered }))
    }
}

pub fn parse_json_payload(raw_text: &str) -> Result<JsonValue, String> {
    let cleaned = strip_markdown_fences(raw_text);
    if let Some(exact_object) = extract_first_json_object(cleaned) {
        if let Ok(parsed) = serde_json::from_str::<JsonValue>(exact_object) {
            return Ok(parsed);
        }
    }
    let start_offset = cleaned
        .find('{')
        .ok_or_else(|| "no JSON object found in VLM response".to_string())?;
    let slice = &cleaned[start_offset..];
    match serde_json::from_str::<JsonValue>(slice) {
        Ok(parsed) => Ok(parsed),
        Err(first_error) => {
            let repaired = repair_truncated_json(slice);
            if let Ok(parsed) = serde_json::from_str::<JsonValue>(&repaired) {
                return Ok(parsed);
            }
            if let Some(recovered) = recover_complete_poi_objects(slice) {
                return Ok(recovered);
            }
            Err(format!("VLM JSON parse error ({first_error}); repair failed"))
        }
    }
}

fn extract_raw_xy_from_entry(entry: &JsonValue) -> Option<[f64; 2]> {
    if let (Some(x_val), Some(y_val)) = (
        entry.get("x").and_then(JsonValue::as_f64),
        entry.get("y").and_then(JsonValue::as_f64),
    ) {
        return Some([x_val, y_val]);
    }
    for array_key in ["coords", "xy", "position"] {
        if let Some(coords) = entry.get(array_key).and_then(JsonValue::as_array) {
            if coords.len() >= 2 {
                if let (Some(x_val), Some(y_val)) = (coords[0].as_f64(), coords[1].as_f64()) {
                    return Some([x_val, y_val]);
                }
            }
        }
    }
    if let Some(position_obj) = entry.get("position").and_then(JsonValue::as_object) {
        if let (Some(x_val), Some(y_val)) = (
            position_obj.get("x").and_then(JsonValue::as_f64),
            position_obj.get("y").and_then(JsonValue::as_f64),
        ) {
            return Some([x_val, y_val]);
        }
    }
    if let Some(arr) = entry.as_array() {
        if arr.len() >= 2 {
            if let (Some(x_val), Some(y_val)) = (arr[0].as_f64(), arr[1].as_f64()) {
                return Some([x_val, y_val]);
            }
        }
    }
    None
}

fn extract_xy_from_entry(
    entry: &JsonValue,
    image_width: f64,
    image_height: f64,
) -> Option<[f64; 2]> {
    let [raw_x, raw_y] = extract_raw_xy_from_entry(entry)?;
    normalize_coord(raw_x, raw_y, image_width, image_height)
}

/// Normalize flexible VLM JSON (either `{ pois, legend }` or legacy `{ landmarks }`)
/// into a canonical `VlmPlan` with `[0.0, 1.0]` UV coordinates.
pub fn normalize_plan_value(
    value: &JsonValue,
    image_width: f64,
    image_height: f64,
) -> Result<VlmPlan, String> {
    let map_type = value
        .get("map_type")
        .and_then(JsonValue::as_str)
        .unwrap_or("auto")
        .to_string();

    let poi_array = value
        .get("pois")
        .and_then(JsonValue::as_array)
        .or_else(|| value.get("landmarks").and_then(JsonValue::as_array));

    let mut raw_points: Vec<[f64; 2]> = Vec::new();
    if let Some(entries) = poi_array {
        for entry in entries {
            if let Some(raw_xy) = extract_raw_xy_from_entry(entry) {
                raw_points.push(raw_xy);
            }
        }
    }
    if let Some(yah_entry) = value.get("you_are_here") {
        if let Some(raw_xy) = extract_raw_xy_from_entry(yah_entry) {
            raw_points.push(raw_xy);
        }
    }
    if let Some(bbox_array) = value.get("map_bbox").and_then(JsonValue::as_array) {
        if bbox_array.len() == 4 {
            if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                bbox_array[0].as_f64(),
                bbox_array[1].as_f64(),
                bbox_array[2].as_f64(),
                bbox_array[3].as_f64(),
            ) {
                raw_points.push([x0, y0]);
                raw_points.push([x1, y1]);
            }
        }
    }
    let coord_space = detect_coord_space(&raw_points, image_width, image_height);

    let map_bbox = value.get("map_bbox").and_then(JsonValue::as_array).and_then(|arr| {
        if arr.len() == 4 {
            let raw0 = [arr[0].as_f64()?, arr[1].as_f64()?];
            let raw1 = [arr[2].as_f64()?, arr[3].as_f64()?];
            let p0 = apply_coord_space(raw0, coord_space)
                .or_else(|| normalize_coord(raw0[0], raw0[1], image_width, image_height))?;
            let p1 = apply_coord_space(raw1, coord_space)
                .or_else(|| normalize_coord(raw1[0], raw1[1], image_width, image_height))?;
            if p1[0] > p0[0] + 0.1 && p1[1] > p0[1] + 0.1 {
                Some([p0[0], p0[1], p1[0], p1[1]])
            } else {
                None
            }
        } else {
            None
        }
    });

    let you_are_here = value.get("you_are_here").and_then(|entry| {
        let raw_xy = extract_raw_xy_from_entry(entry)?;
        apply_coord_space(raw_xy, coord_space)
            .or_else(|| extract_xy_from_entry(entry, image_width, image_height))
    });

    let mut pois = Vec::new();
    if let Some(entries) = poi_array {
        for (entry_index, entry) in entries.iter().enumerate() {
            let Some(raw_xy) = extract_raw_xy_from_entry(entry) else {
                continue;
            };
            let Some([norm_x, norm_y]) = apply_coord_space(raw_xy, coord_space)
                .or_else(|| normalize_coord(raw_xy[0], raw_xy[1], image_width, image_height))
            else {
                continue;
            };
            let id = entry
                .get("id")
                .and_then(JsonValue::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .or_else(|| entry.get("id").and_then(JsonValue::as_i64).map(|num| format!("poi_{num}")))
                .unwrap_or_else(|| format!("poi_{}", entry_index + 1));
            let name = entry
                .get("name")
                .and_then(JsonValue::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| id.clone());
            let name_en = entry
                .get("name_en")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string);
            let category = entry
                .get("category")
                .and_then(JsonValue::as_str)
                .or_else(|| entry.get("type").and_then(JsonValue::as_str))
                .unwrap_or("waypoint")
                .to_string();
            pois.push(VlmPoi {
                id,
                name,
                name_en,
                category,
                x: norm_x,
                y: norm_y,
            });
        }
    }

    let mut legend = Vec::new();
    if let Some(legend_array) = value.get("legend").and_then(JsonValue::as_array) {
        for entry in legend_array {
            if let Ok(parsed_entry) = serde_json::from_value::<VlmLegendEntry>(entry.clone()) {
                legend.push(parsed_entry);
            }
        }
    }

    Ok(VlmPlan {
        map_type,
        map_bbox,
        you_are_here,
        pois,
        legend,
    })
}

/// Shared POI instructions (places, categories, coordinates) of the POI prompts.
macro_rules! poi_prompt_body {
    () => {
        r##"Analyze this physical map image and return ONLY a single valid JSON object (no markdown fences or commentary).

Scan the drawn map artwork systematically from top-left to bottom-right and list every named place whose label you can actually read inside the map: landmarks, buildings, plazas, facilities, stations, stops, entrances, parking lots, toilets and numbered markers.

Only use text printed inside the map artwork:
- Skip the map's title or header banner (e.g., 県立行田公園 案内図, "Guide Map"), area/date notes, the compass rose and scale bar, the legend box, and any facility summary table or list printed beside the map (e.g., 施設概要: columns of facility names with areas or counts).
- Ignore outer brochure/flyer margin text outside the map frame (e.g., 営業時間, opening hours, phone numbers, vertical side disclaimers).
- Never invent POIs: output numbered pins only when numbered pin icons are printed on the map, and never fill a regular grid of guessed positions. Leave out labels you cannot read.
- When the same label is printed at several places on the map, output one entry per printed place.

Classify each POI using one of these exact categories:
- "park": Parks, plazas, lawns and gardens (e.g., 公園, 広場, 芝生広場, 日本庭園, 行田公園, 長津川ふれあい広場)
- "mall": Shopping malls (e.g., イオンモール, イオンモール船橋)
- "store": Supermarkets, drugstores, home centers, kiosks and shops often marked with a ● dot (e.g., DCM, ベルク, スギ薬局, マツモトキヨシ)
- "station": Train stations in rectangular boxes (e.g., 新船橋駅, 塚田駅)
- "hospital": Hospitals (e.g., 船橋総合病院)
- "school": Elementary and junior high schools (e.g., 塚田南小学校, 船橋中学校)
- "shrine": Shrines and temples (e.g., 諏訪稲荷神社, 夏見日枝神社)
- "bath": Public baths / onsen (e.g., 湯楽の里)
- "bus_stop": Bus stops marked with ⚲ (e.g., 夏見台団地, 七軒家)
- "landmark": Museums, historic sites and park facilities: parking (駐車場), toilets (便所, トイレ, WC), shelters (四阿), offices (管理事務所), observation decks (展望台), entrances (入口), bridges (歩道橋)
- "pin": Numbered stamp-rally checkpoint pins (e.g., 1, 2, 3) printed on the map, or the you-are-here marker (現在位置)

Coordinate rules:
- Output normalized integer [x, y] coordinates on a 0..=1000 scale where [0, 0] is the top-left corner of the image and [1000, 1000] is the bottom-right corner; x grows to the right, y grows downward.
- Place [x, y] at the CENTER of the building footprint, park polygon, station box, ● dot, ⚲ icon, or numbered pin icon; for a place that is only a printed label, at the center of the label."##
    };
}

/// Build the exhaustive VLM extraction prompt for Gemma 3 12B / OpenAI-compatible VLMs:
/// POIs plus the map frame and line legend that steer path extraction.
pub fn build_poi_extraction_prompt() -> &'static str {
    concat!(
        poi_prompt_body!(),
        r##"

Return JSON matching this exact structure:
{
  "map_type": "town|ski|station|park|general",
  "map_bbox": [xmin, ymin, xmax, ymax],
  "you_are_here": {"x": 500, "y": 500} or null,
  "pois": [
    {"id": "p1", "name": "行田公園", "name_en": "Gyoda Park", "category": "park", "x": 170, "y": 305}
  ],
  "legend": [
    {"label": "Beginner", "color_family": "green", "edge_kind": "course", "difficulty": "beginner", "is_dashed": false, "is_routable": true}
  ]
}"##
    )
}

/// POI-only prompt (`VlmStages::POIS_ONLY`): no map frame or legend is requested, so the
/// path stage gets no VLM guidance.
pub fn build_poi_only_prompt() -> &'static str {
    concat!(
        poi_prompt_body!(),
        r##"

Do not describe roads, trails, the legend or the map frame.

Return JSON matching this exact structure:
{
  "map_type": "town|ski|station|park|general",
  "you_are_here": {"x": 500, "y": 500} or null,
  "pois": [
    {"id": "p1", "name": "行田公園", "name_en": "Gyoda Park", "category": "park", "x": 170, "y": 305}
  ]
}"##
    )
}

/// Path-only prompt (`VlmStages::PATHS_ONLY`): the map type, the drawn map frame and
/// the legend of route line styles; no places are requested.
pub fn build_path_only_prompt() -> &'static str {
    r##"Analyze this physical map image and return ONLY a single valid JSON object (no markdown fences or commentary).

Do not list places, labels or POIs. Describe only how routes are drawn:
- "map_type": the kind of map.
- "map_bbox": the frame of the drawn map artwork as normalized integers on a 0..=1000 scale ([0, 0] is the top-left corner of the image, [1000, 1000] the bottom-right), excluding the title banner, legend box, facility tables, photos and brochure margins.
- "legend": one entry per route line style that is printed in the legend or clearly used for routes (roads, walkways, hiking trails, ski runs, lifts, gondolas). Use "color_family" from black|white|grey|red|orange|yellow|green|blue|purple, "edge_kind" from path|course|lift, "difficulty" from beginner|intermediate|expert|unknown, "is_dashed" for dashed or dotted lines, and "is_routable": false for lines people cannot walk or ride (rivers, boundaries, rail lines).

Return JSON matching this exact structure:
{
  "map_type": "town|ski|station|park|general",
  "map_bbox": [xmin, ymin, xmax, ymax],
  "legend": [
    {"label": "Beginner", "color_family": "green", "edge_kind": "course", "difficulty": "beginner", "is_dashed": false, "is_routable": true}
  ]
}"##
}

/// The whole-image VLM prompt for the enabled stages (`None` when no stage is enabled).
pub fn build_plan_prompt(stages: VlmStages) -> Option<&'static str> {
    match (stages.pois, stages.paths) {
        (true, true) => Some(build_poi_extraction_prompt()),
        (true, false) => Some(build_poi_only_prompt()),
        (false, true) => Some(build_path_only_prompt()),
        (false, false) => None,
    }
}

/// Drop what a disabled stage would have contributed, whatever produced the plan
/// (live reply, fixture): POIs and the you-are-here marker without `pois`; map type,
/// map frame and legend without `paths`.
pub fn apply_vlm_stages(plan: &mut VlmPlan, options: &PlanOptions) {
    if !options.vlm_stages.pois {
        plan.pois.clear();
        plan.you_are_here = None;
    }
    if !options.vlm_stages.paths {
        plan.legend.clear();
        plan.map_bbox = None;
        plan.map_type = offline_plan(options).map_type;
    }
}

/// Outcome of a scan with every VLM stage switched off: an empty plan, no request.
pub fn vlm_disabled_outcome(options: &PlanOptions) -> PlanOutcome {
    PlanOutcome {
        plan: offline_plan(options),
        status: PlanSource::VlmDisabled,
        detail: "VLM disabled for POIs and paths: transposed from the calibration anchors with CV-only path extraction".to_string(),
    }
}

/// Build the OpenAI-compatible `/v1/chat/completions` JSON payload for VLM POI extraction.
pub fn build_vlm_request_body(model: &str, image_data_url: &str) -> JsonValue {
    build_vlm_chat_body(model, image_data_url, build_poi_extraction_prompt())
}

/// OpenAI-compatible chat payload: one user turn with an image and a text prompt.
pub fn build_vlm_chat_body(model: &str, image_data_url: &str, prompt: &str) -> JsonValue {
    json!({
        "model": model,
        "temperature": DEFAULT_VLM_TEMPERATURE,
        "max_tokens": DEFAULT_VLM_MAX_TOKENS,
        "reasoning": { "effort": VLM_REASONING_EFFORT },
        "response_format": { "type": "json_object" },
        "messages": [{
            "role": "user",
            "content": [
                { "type": "image_url", "image_url": { "url": image_data_url } },
                { "type": "text", "text": prompt }
            ]
        }]
    })
}

/// Send one image + prompt to the configured VLM and return the reply text.
pub(crate) async fn post_vlm_chat(
    image_data_url: &str,
    prompt: &str,
    options: &PlanOptions,
) -> Result<String, String> {
    let endpoint = resolve_vlm_url(options.endpoint_override.as_deref());
    if vlm_endpoint_is_off(&endpoint) {
        return Err(VLM_OFF_DETAIL.to_string());
    }
    let model = options
        .model_override
        .clone()
        .or_else(|| std::env::var("VLM_MODEL").ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| DEFAULT_VLM_MODEL.to_string());
    let api_key = options
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("VLM_API_KEY").ok())
        .unwrap_or_default();

    let total_timeout = Duration::from_secs(
        options
            .timeout_seconds
            .unwrap_or(DEFAULT_VLM_TIMEOUT_SECONDS),
    );
    let client = crate::http_client::client_builder()?
        .connect_timeout(Duration::from_secs(5))
        .timeout(total_timeout)
        .build()
        .map_err(|error| format!("build HTTP client: {error}"))?;

    let body = build_vlm_chat_body(&model, image_data_url, prompt);
    let body_bytes = serde_json::to_vec(&body).map_err(|error| format!("encode VLM request: {error}"))?;
    let cache_key = options
        .reply_cache_dir
        .as_ref()
        .map(|_| crate::vlm_cache::reply_cache_key(&endpoint, &body_bytes));
    if let (Some(directory), Some(key), false) =
        (options.reply_cache_dir.as_deref(), cache_key.as_deref(), options.skip_cached_replies)
    {
        if let Some(cached_reply) = crate::vlm_cache::read_cached_reply(directory, key) {
            eprintln!("[vlm] cached reply {} for {endpoint} model={model} (no request)", &key[..12]);
            return Ok(cached_reply);
        }
    }
    eprintln!(
        "[vlm] POST {endpoint} model={model} prompt_chars={} request_kb={}",
        prompt.chars().count(),
        body_bytes.len() / 1024
    );

    let mut http_request = client
        .post(&endpoint)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body_bytes);
    if !api_key.is_empty() {
        http_request = http_request.bearer_auth(api_key);
    }

    let http_response = http_request
        .send()
        .await
        .map_err(|error| format!("VLM HTTP request to {endpoint} failed: {error}"))?;
    let status = http_response.status();
    if !status.is_success() {
        let error_text = http_response.text().await.unwrap_or_default();
        return Err(format!("VLM endpoint {endpoint} returned HTTP {status}: {error_text}"));
    }
    let response_json: JsonValue = http_response
        .json()
        .await
        .map_err(|error| format!("decode VLM HTTP response: {error}"))?;
    let content = response_json["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("missing choices[0].message.content in {response_json}"))?;
    // Keep only answers that parse as the JSON every prompt asks for.
    if let (Some(directory), Some(key)) = (options.reply_cache_dir.as_deref(), cache_key.as_deref()) {
        if parse_json_payload(&content).is_ok() {
            crate::vlm_cache::store_cached_reply(directory, key, &content);
        }
    }
    Ok(content)
}

async fn query_openai_compatible_vlm(
    image_data_url: &str,
    image_width: f64,
    image_height: f64,
    options: &PlanOptions,
) -> Result<VlmPlan, String> {
    let prompt = build_plan_prompt(options.vlm_stages)
        .ok_or_else(|| "no VLM stage enabled".to_string())?;
    let content = post_vlm_chat(image_data_url, prompt, options).await?;
    let parsed_json = parse_json_payload(&content)?;
    normalize_plan_value(&parsed_json, image_width, image_height)
}

/// The fixture plan to use instead of a live VLM, if any: `PlanOptions::fixture_plan`,
/// then the `VLM_FIXTURE_PATH` file. A fixture path that fails to load yields an
/// offline CV-only outcome.
pub fn resolve_fixture_plan(options: &PlanOptions) -> Option<PlanOutcome> {
    if let Some(fixture) = &options.fixture_plan {
        return Some(PlanOutcome {
            plan: fixture.clone(),
            status: PlanSource::Fixture,
            detail: "used inline JSON fixture".to_string(),
        });
    }
    let fixture_path = std::env::var("VLM_FIXTURE_PATH").ok()?;
    let trimmed = fixture_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(match load_plan_fixture(trimmed) {
        Ok(plan) => PlanOutcome {
            plan,
            status: PlanSource::Fixture,
            detail: format!("loaded fixture from {trimmed}"),
        },
        Err(error) => PlanOutcome {
            plan: offline_plan(options),
            status: PlanSource::OfflineCvOnly,
            detail: format!("fixture load failed ({error}); proceeding CV-only"),
        },
    })
}

/// Empty plan used when no VLM answer is available.
pub fn offline_plan(options: &PlanOptions) -> VlmPlan {
    VlmPlan {
        map_type: options
            .requested_map_type
            .clone()
            .unwrap_or_else(|| "auto".to_string()),
        ..Default::default()
    }
}

/// What `sanitize_plan_pois` removed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PoiSanitizeReport {
    /// POIs on a regular lattice of guessed positions (a hallucination pattern).
    pub grid_pattern: usize,
    /// POIs outside the detected map artwork (title banner, tables, margins).
    pub outside_map: usize,
    /// Repeated or fragmentary labels at (almost) the same place.
    pub duplicates: usize,
}

/// Coordinates within this UV distance count as the same lattice line.
const GRID_COORDINATE_TOLERANCE: f64 = 0.002;
/// A lattice may skip up to this many steps between two occupied columns (or rows).
const LATTICE_MAX_STEP_MULTIPLE: f64 = 4.0;
/// Same-name POIs closer than this (UV) are one place.
const DUPLICATE_DISTANCE_UV: f64 = 0.03;

/// Remove POIs a VLM placed on a regular grid of guessed positions, POIs outside the map
/// artwork (`map_region`, when one was detected), and duplicate or fragmentary labels at
/// the same place. `plan.pois` must already be in `[0, 1]` UV space.
pub fn sanitize_plan_pois(
    plan: &mut VlmPlan,
    map_region: Option<&crate::map_region::MapRegion>,
) -> PoiSanitizeReport {
    let mut report = PoiSanitizeReport::default();

    let lattice_members = find_lattice_members(&plan.pois);
    report.grid_pattern = lattice_members.iter().filter(|&&member| member).count();
    let mut member_flags = lattice_members.into_iter();
    plan.pois.retain(|_| !member_flags.next().unwrap_or(false));

    if let Some(region) = map_region {
        let before = plan.pois.len();
        plan.pois.retain(|poi| region.contains_uv([poi.x, poi.y]));
        report.outside_map = before - plan.pois.len();
        if let Some(you_are_here) = plan.you_are_here {
            if !region.contains_uv(you_are_here) {
                plan.you_are_here = None;
            }
        }
    }

    let mut kept: Vec<VlmPoi> = Vec::with_capacity(plan.pois.len());
    for poi in plan.pois.drain(..) {
        let name = poi.name.trim();
        let duplicate_index = kept.iter().position(|existing| {
            let existing_name = existing.name.trim();
            let distance = (existing.x - poi.x).hypot(existing.y - poi.y);
            distance < DUPLICATE_DISTANCE_UV
                && (existing_name == name || existing_name.contains(name) || name.contains(existing_name))
        });
        match duplicate_index {
            Some(index) => {
                report.duplicates += 1;
                if name.chars().count() > kept[index].name.trim().chars().count() {
                    kept[index] = poi;
                }
            }
            None => kept.push(poi),
        }
    }
    plan.pois = kept;
    report
}

/// Flags POIs that sit on a regular lattice: at least 3 distinct, evenly spaced columns
/// and 2 rows on whole multiples of one step, each column and row shared by several POIs, and
/// at least half of the occupied rows × columns filled.
/// Real map labels essentially never line up like that; weak VLMs do when they guess.
fn find_lattice_members(pois: &[VlmPoi]) -> Vec<bool> {
    let mut flags = vec![false; pois.len()];
    if pois.len() < 6 {
        return flags;
    }
    let shared = |value: f64, axis: fn(&VlmPoi) -> f64| {
        pois.iter()
            .filter(|other| (axis(other) - value).abs() <= GRID_COORDINATE_TOLERANCE)
            .count()
    };
    let candidates: Vec<usize> = (0..pois.len())
        .filter(|&index| {
            shared(pois[index].x, |poi| poi.x) >= 2 && shared(pois[index].y, |poi| poi.y) >= 3
                || shared(pois[index].x, |poi| poi.x) >= 3 && shared(pois[index].y, |poi| poi.y) >= 2
        })
        .collect();
    let distinct = |axis: fn(&VlmPoi) -> f64| {
        let mut values: Vec<f64> = candidates.iter().map(|&index| axis(&pois[index])).collect();
        values.sort_by(f64::total_cmp);
        values.dedup_by(|right, left| (*right - *left).abs() <= GRID_COORDINATE_TOLERANCE);
        values
    };
    let (columns, rows) = (distinct(|poi| poi.x), distinct(|poi| poi.y));
    // Gaps are whole multiples (1–4) of the smallest gap: a weak VLM's guesses sit on a grid
    // like 150, 250, 350, 450, 850, with whole columns or rows left out.
    let on_regular_steps = |values: &[f64]| {
        if values.len() < 2 {
            return false;
        }
        let gaps: Vec<f64> = values.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let step = gaps.iter().copied().fold(f64::INFINITY, f64::min);
        step > 2.0 * GRID_COORDINATE_TOLERANCE
            && gaps.iter().all(|gap| {
                let multiple = (gap / step).round();
                (1.0..=LATTICE_MAX_STEP_MULTIPLE).contains(&multiple)
                    && (gap - multiple * step).abs() <= 0.15 * step + GRID_COORDINATE_TOLERANCE
            })
    };
    let (long_axis, short_axis) = if columns.len() >= rows.len() { (&columns, &rows) } else { (&rows, &columns) };
    let lattice_size = columns.len() * rows.len();
    if long_axis.len() >= 3
        && short_axis.len() >= 2
        && candidates.len() >= 6
        && candidates.len() * 2 >= lattice_size
        && on_regular_steps(&columns)
        && on_regular_steps(&rows)
    {
        for index in candidates {
            flags[index] = true;
        }
        // Lone guesses on the same grid (a column or row with a single POI) go too.
        let step_of = |values: &[f64]| values.windows(2).map(|pair| pair[1] - pair[0]).fold(f64::INFINITY, f64::min);
        let on_grid_line = |value: f64, values: &[f64]| {
            let (first, last, step) = (values[0], values[values.len() - 1], step_of(values));
            let multiple = ((value - first) / step).round();
            value >= first - step - GRID_COORDINATE_TOLERANCE
                && value <= last + step + GRID_COORDINATE_TOLERANCE
                && (value - (first + multiple * step)).abs() <= GRID_COORDINATE_TOLERANCE
        };
        for (index, poi) in pois.iter().enumerate() {
            if !flags[index] && on_grid_line(poi.x, &columns) && on_grid_line(poi.y, &rows) {
                flags[index] = true;
            }
        }
    }
    flags
}

/// Execute semantic VLM planning using:
/// 1) explicit `PlanOptions::fixture_plan`, or
/// 2) `VLM_FIXTURE_PATH` env fixture, or
/// 3) live OpenAI-compatible HTTP endpoint (`VLM_URL` / `VLM_ENDPOINT`),
/// falling back gracefully to `PlanSource::OfflineCvOnly` if no VLM server responds.
pub async fn plan_map_with_fallback(
    image_data_url: &str,
    image_width: f64,
    image_height: f64,
    options: &PlanOptions,
) -> PlanOutcome {
    if let Some(mut fixture_outcome) = resolve_fixture_plan(options) {
        apply_vlm_stages(&mut fixture_outcome.plan, options);
        return fixture_outcome;
    }
    if !options.vlm_stages.any() {
        return vlm_disabled_outcome(options);
    }
    match query_openai_compatible_vlm(image_data_url, image_width, image_height, options).await {
        Ok(mut plan) => {
            apply_vlm_stages(&mut plan, options);
            PlanOutcome {
                plan,
                status: PlanSource::Live,
                detail: format!(
                    "VLM live response ({}) from {}",
                    options.vlm_stages.describe(),
                    resolve_vlm_url(options.endpoint_override.as_deref())
                ),
            }
        }
        Err(reason) => PlanOutcome {
            plan: offline_plan(options),
            status: PlanSource::OfflineCvOnly,
            detail: reason,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlm_url_resolution_order_and_off_switch() {
        let custom = "http://localhost:11434/v1/chat/completions";
        assert_eq!(resolve_vlm_url_from(None, None, None, false), DEFAULT_VLM_URL);
        assert_eq!(resolve_vlm_url_from(None, None, None, true), VLM_URL_OFF);
        assert_eq!(resolve_vlm_url_from(None, Some(" "), Some(custom), true), custom);
        assert_eq!(resolve_vlm_url_from(Some(custom), Some("off"), None, false), custom);
        assert_eq!(resolve_vlm_url_from(None, Some(" Disabled "), Some(custom), false), VLM_URL_OFF);
        assert_eq!(resolve_vlm_url_from(Some("none"), None, None, false), VLM_URL_OFF);
        assert!(vlm_endpoint_is_off("OFF"));
        assert!(!vlm_endpoint_is_off(DEFAULT_VLM_URL));
    }

    #[test]
    fn base_urls_and_provider_names_become_chat_completions_urls() {
        let full = "https://api.openai.com/v1/chat/completions";
        assert_eq!(normalize_chat_completions_url(full), full);
        assert_eq!(normalize_chat_completions_url("https://api.openai.com/v1/"), full);
        assert_eq!(normalize_chat_completions_url(" http://localhost:11434 "), "http://localhost:11434/v1/chat/completions");
        assert_eq!(
            normalize_chat_completions_url("https://openrouter.ai/api/v1"),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(normalize_chat_completions_url("https://gateway.example/llm/route"), "https://gateway.example/llm/route");
        assert_eq!(normalize_chat_completions_url("not a url"), "not a url");
        assert_eq!(
            resolve_vlm_url_from(Some("http://10.0.0.5:8080/v1"), None, None, false),
            "http://10.0.0.5:8080/v1/chat/completions"
        );

        assert_eq!(vlm_provider_url("OpenRouter"), Some("https://openrouter.ai/api/v1/chat/completions"));
        assert_eq!(vlm_provider_url("lm-studio"), Some("http://localhost:1234/v1/chat/completions"));
        assert_eq!(vlm_provider_url("llama.cpp"), Some("http://localhost:8080/v1/chat/completions"));
        assert_eq!(vlm_provider_url("unknown"), None);
        // A provider fills the `VLM_ENDPOINT` slot: `VLM_URL` still wins over it.
        let provider = vlm_provider_url("ollama");
        assert_eq!(resolve_vlm_url_from(None, None, provider, true), "http://localhost:11434/v1/chat/completions");
        assert_eq!(resolve_vlm_url_from(None, Some(full), provider, false), full);
    }

    #[tokio::test]
    async fn switched_off_endpoint_fails_at_once_without_a_request() {
        let options = PlanOptions {
            endpoint_override: Some("off".into()),
            ..Default::default()
        };
        assert!(vlm_is_off(&options));
        let started = std::time::Instant::now();
        let error = post_vlm_chat("data:image/jpeg;base64,AA", "read the map", &options).await.unwrap_err();
        assert_eq!(error, VLM_OFF_DETAIL);
        let outcome = plan_map_with_fallback("data:image/jpeg;base64,AA", 10.0, 10.0, &options).await;
        assert_eq!(outcome.status, PlanSource::OfflineCvOnly);
        assert_eq!(outcome.detail, VLM_OFF_DETAIL);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn every_vlm_request_switches_reasoning_off() {
        let body = build_vlm_chat_body("gemma", "data:image/jpeg;base64,AA", "read the map");
        assert_eq!(body["reasoning"], json!({ "effort": "none" }));
        assert_eq!(build_vlm_request_body("gemma", "data:image/jpeg;base64,AA")["reasoning"]["effort"], json!("none"));
    }

    #[test]
    fn lattice_with_skipped_columns_is_dropped_but_scattered_labels_stay() {
        // The 22 POIs a VLM placed on the Niseko rectification (rectified UV): columns
        // 0.15–0.45 and 0.85 (0.55–0.75 skipped), rows 0.25–0.85, park words included.
        let invented = [
            (0.85, 0.25, "Family"), (0.85, 0.35, "Family"), (0.85, 0.45, "Family"), (0.85, 0.55, "Family"),
            (0.85, 0.65, "Family"), (0.85, 0.75, "Family"), (0.85, 0.85, "Family"), (0.35, 0.25, "Next Stage"),
            (0.45, 0.35, "トイレ"), (0.45, 0.45, "WC"), (0.45, 0.55, "便所"), (0.45, 0.65, "トイレ"),
            (0.45, 0.75, "トイレ"), (0.45, 0.85, "トイレ"), (0.25, 0.25, "駐車場"), (0.25, 0.45, "四阿"),
            (0.25, 0.65, "管理事務所"), (0.25, 0.85, "展望台"), (0.15, 0.25, "入口"), (0.15, 0.45, "歩道橋"),
            (0.15, 0.65, "1"), (0.15, 0.85, "2"),
        ];
        let scattered = [(0.123, 0.611, "Lodge"), (0.702, 0.198, "Summit"), (0.553, 0.871, "Gondola"), (0.318, 0.402, "Hut")];
        let mut plan = VlmPlan {
            pois: invented
                .iter()
                .chain(&scattered)
                .enumerate()
                .map(|(index, (x, y, name))| VlmPoi {
                    id: format!("poi_{index}"),
                    name: name.to_string(),
                    name_en: None,
                    category: "landmark".into(),
                    x: *x,
                    y: *y,
                })
                .collect(),
            ..Default::default()
        };
        let report = sanitize_plan_pois(&mut plan, None);
        assert_eq!(report.grid_pattern, invented.len());
        let kept: Vec<&str> = plan.pois.iter().map(|poi| poi.name.as_str()).collect();
        assert_eq!(kept, vec!["Lodge", "Summit", "Gondola", "Hut"]);
    }

    #[test]
    fn normalizes_unit_thousand_and_pixel_coordinates() {
        assert_eq!(normalize_coord(0.25, 0.75, 800.0, 600.0), Some([0.25, 0.75]));
        assert_eq!(normalize_coord(500.0, 250.0, 800.0, 600.0), Some([0.5, 0.25]));
        assert_eq!(normalize_coord(500.0, 250.0, 1000.0, 652.0), Some([0.5, 0.25]));
        let pixel_norm = normalize_coord(1200.0, 600.0, 1600.0, 1200.0).unwrap();
        assert!((pixel_norm[0] - 0.75).abs() < 1e-6);
        assert!((pixel_norm[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn repairs_fenced_and_truncated_vlm_json_and_converts_legend() {
        let raw = r#"```json
{"map_type":"town","pois":[{"id":"p1","name":"行田公園","name_en":"Gyoda Park","category":"park","x":170,"y":305},{"id":"p2","name":"イオンモール船橋","category":"mall","coords":[305,845]},{"id":"p3","name":"CutOff"#;
        let parsed = parse_json_payload(raw).expect("repair fenced truncated JSON");
        let plan = normalize_plan_value(&parsed, 1000.0, 652.0).expect("normalize");
        assert_eq!(plan.map_type, "town");
        assert_eq!(plan.pois.len(), 2);
        assert_eq!(plan.pois[0].name, "行田公園");
        assert_eq!(plan.pois[0].name_en.as_deref(), Some("Gyoda Park"));
        assert!((plan.pois[0].x - 0.170).abs() < 1e-6);
        assert!((plan.pois[0].y - 0.305).abs() < 1e-6);
        assert!((plan.pois[1].x - 0.305).abs() < 1e-6);
        assert!((plan.pois[1].y - 0.845).abs() < 1e-6);

        let nested_truncated = r#"{"map_type":"town","pois":[{"id":"p1","name":"塚田駅","category":"station","xy":[492,152]},{"id":"p2","name":"CutOff","xy":[12"#;
        let parsed_nested = parse_json_payload(nested_truncated).expect("repair nested array truncation");
        let plan_nested = normalize_plan_value(&parsed_nested, 1580.0, 1030.0).expect("normalize");
        assert_eq!(plan_nested.pois.len(), 1);
        assert_eq!(plan_nested.pois[0].name, "塚田駅");

        let plan_with_legend: VlmPlan = serde_json::from_value(json!({
            "map_type": "ski",
            "pois": [],
            "legend": [
                {"label": "Green", "color_family": "green", "edge_kind": "course", "difficulty": "beginner", "is_dashed": false, "is_routable": true},
                {"label": "Lift", "color_family": "orange", "edge_kind": "lift", "difficulty": "unknown", "is_dashed": true, "is_routable": true}
            ]
        }))
        .unwrap();
        let legend = plan_with_legend.to_style_legend().expect("convert legend");
        assert_eq!(legend.entries.len(), 2);
        assert_eq!(legend.entries[1].1, EdgeKind::Lift);
    }

    #[test]
    fn vlm_stages_choose_prompts_and_drop_disabled_output() {
        assert_eq!(VlmStages::from_flags(None, None), VlmStages::ALL);
        assert_eq!(VlmStages::from_flags(Some(false), Some(false)), VlmStages::NONE);
        assert_eq!(build_plan_prompt(VlmStages::NONE), None);
        assert!(build_plan_prompt(VlmStages::ALL).unwrap().contains("\"legend\""));
        let poi_prompt = build_plan_prompt(VlmStages::POIS_ONLY).unwrap();
        assert!(poi_prompt.contains("\"pois\"") && !poi_prompt.contains("\"legend\""));
        for prompt in [build_poi_extraction_prompt(), build_poi_only_prompt()] {
            for required_token in [
                "top-left to bottom-right", "\"park\"", "\"mall\"", "\"store\"", "\"station\"",
                "\"hospital\"", "\"school\"", "\"shrine\"", "\"bath\"", "\"bus_stop\"",
                "\"landmark\"", "\"pin\"", "0..=1000", "営業時間", "行田公園", "イオンモール",
            ] {
                assert!(prompt.contains(required_token), "POI prompt lost {required_token}");
            }
        }
        let path_prompt = build_plan_prompt(VlmStages::PATHS_ONLY).unwrap();
        assert!(path_prompt.contains("\"legend\"") && !path_prompt.contains("\"pois\""));

        let full_plan: VlmPlan = serde_json::from_value(json!({
            "map_type": "ski",
            "map_bbox": [0.1, 0.1, 0.9, 0.9],
            "you_are_here": [0.5, 0.5],
            "pois": [{"id": "p1", "name": "Gate", "category": "landmark", "x": 0.2, "y": 0.3}],
            "legend": [{"label": "Lift", "color_family": "orange", "edge_kind": "lift", "is_dashed": true}]
        }))
        .unwrap();
        let options_for = |vlm_stages| PlanOptions { vlm_stages, ..Default::default() };

        let mut pois_only = full_plan.clone();
        apply_vlm_stages(&mut pois_only, &options_for(VlmStages::POIS_ONLY));
        assert_eq!(pois_only.pois.len(), 1);
        assert!(pois_only.legend.is_empty() && pois_only.map_bbox.is_none());
        assert_eq!(pois_only.map_type, "auto");

        let mut paths_only = full_plan.clone();
        apply_vlm_stages(&mut paths_only, &options_for(VlmStages::PATHS_ONLY));
        assert!(paths_only.pois.is_empty() && paths_only.you_are_here.is_none());
        assert_eq!(paths_only.legend.len(), 1);
        assert_eq!(paths_only.map_type, "ski");
    }

    #[tokio::test]
    async fn disabled_vlm_makes_no_request() {
        let options = PlanOptions {
            // Unroutable endpoint: any request would fail and report offline_cv_only.
            endpoint_override: Some("http://127.0.0.1:9/v1/chat/completions".to_string()),
            vlm_stages: VlmStages::NONE,
            ..Default::default()
        };
        let outcome = plan_map_with_fallback("data:image/jpeg;base64,", 10.0, 10.0, &options).await;
        assert_eq!(outcome.status, PlanSource::VlmDisabled);
        assert_eq!(outcome.status.as_wire_str(), "vlm_disabled");
        assert!(outcome.plan.pois.is_empty());
    }
}
