//! Photo tagging with TrailGraph's VLM and the Before / After review of every AI change.
//!
//! edge-mapper sent its prompt to Firebase AI, a personal Gemini key, an OpenAI-compatible
//! endpoint or Gemini Nano. Here the same prompt goes to TrailGraph's OpenAI-compatible VLM
//! (`VLM_URL`, `VLM_MODEL`, `VLM_API_KEY`), and the offline heuristics stand in when it cannot
//! answer. The reply is sanitized (`tag_standards::sanitize_ai_tags`) so the model cannot put
//! invented or deprecated keys on a record, and nothing is saved before the mapper approves
//! each change in the diff (`EnrichmentDiff::build_approved_record`).
//!
//! Port of the prompt, `parseStructuredOsmJson` and `proposeAiUpdate` of edge-mapper's
//! `services/hybrid_ai_service.dart`, and of `models/enrichment_diff.dart`.

use super::heuristic_mapper::{infer_from_signals, CaptureSignals, LanguagePreferences, OsmInferenceResult};
use super::location_context::guess_country_language_offline;
use super::models::{cardinal_direction, extrapolate_coordinate, AiSource, OsmRecord, RecordStatus, TagMap};
use super::tag_standards::{is_camera_feature, is_local_only_tag, modernize_tags, recommended_source, sanitize_ai_tags, ModernizeOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet};

/// Merge keeps the mapper's tags and fills only missing ones; overwrite rebuilds every tag
/// and the summary from the photo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiUpdateMode {
    #[default]
    EnrichMerge,
    OverwriteAll,
}

/// Field telemetry and context the prompt states.
pub struct PromptContext<'a> {
    pub latitude: f64,
    pub longitude: f64,
    pub heading_degrees: Option<f64>,
    pub altitude_meters: Option<f64>,
    pub user_hint: Option<&'a str>,
    pub is_on_trail: bool,
    pub country_language: &'a str,
    pub languages: &'a LanguagePreferences,
    pub is_full_overwrite: bool,
    pub photo_count: usize,
}

/// edge-mapper's cloud prompt: telemetry, the language rules for `name:<lang>`, the distance
/// estimate, and the anti-invention rules (real OSM Wiki tags only, no deprecated tags, days
/// before hours in `opening_hours`, no `source=GPS`, no placeholders).
pub fn build_osm_prompt(context: &PromptContext) -> String {
    let heading_text = match context.heading_degrees {
        Some(heading) => format!("{heading:.0}° ({})", cardinal_direction(Some(heading))),
        None => "unknown".into(),
    };
    let altitude_text = context.altitude_meters.map(|altitude| format!("{altitude:.1} m")).unwrap_or_else(|| "unknown".into());
    let main_language = &context.languages.primary_language;
    let secondary_language = &context.languages.secondary_language;
    let country_language = context.country_language;
    let multi_photo_note = if context.photo_count > 1 {
        format!(
            "\n- MULTI-PHOTO MERGE: the image is a grid of {count} photos (left to right, top to bottom), all of the SAME POI from different angles or details (e.g. storefront sign, opening hours sticker, wheelchair ramp, payment/menu info, entrance). Inspect EVERY photo and MERGE all observed features into ONE comprehensive, unified set of OSM tags and summary!",
            count = context.photo_count
        )
    } else {
        String::new()
    };
    let hint_line = context
        .user_hint
        .map(str::trim)
        .filter(|hint| !hint.is_empty())
        .map(|hint| format!("- Mapper note: {hint}\n"))
        .unwrap_or_default();
    let overwrite_line = if context.is_full_overwrite {
        "- Mode: FULL FRESH REWRITE — ignore any previous assumptions and infer everything freshly and accurately from the photo.\n"
    } else {
        ""
    };
    format!(
        r#"You are an expert OpenStreetMap (OSM) cartographer helping a field mapper tag a real-world place, shop, street object, park feature, or hiking landmark.

Field telemetry:
- Camera GPS: {latitude:.6}, {longitude:.6}
- Altitude: {altitude_text}
- Camera compass heading (looking toward): {heading_text}
- Context: {context_kind}
- Country local language (estimated from GPS): {country_language}
- User's MAIN language (primary): {main_language}
- User's SECONDARY language (secondary OSM tag): {secondary_language}{multi_photo_note}
{hint_line}{overwrite_line}
Instructions:
1. Identify the primary mappable OSM feature in the photo.
2. Estimate the distance in meters (`estimatedOffsetMeters`, between 1.0 and 120.0) from the camera to the object/shop using visual depth cues: standard doorway (~2.0m tall), storefront width (~4-6m), sidewalk (~2m), road lanes (~3.2m each), bench (~1.5m), street sign (~2.5m), perspective foreshortening. Explain briefly in `distanceReasoning` (e.g. "Storefront across a 2-lane street, ~14m").
3. Generate ONLY real, documented, non-deprecated OpenStreetMap Wiki tags (`wiki.openstreetmap.org/wiki/Map_features`: `amenity`, `shop`, `tourism`, `highway`, `leisure`, `fitness_station`, `playground`, `natural`, `surface`, `cuisine`, `opening_hours`, `wheelchair`, `outdoor_seating`, `material`, `colour`, etc.):
   - STRICT ANTI-HALLUCINATION RULE: NEVER invent, guess, or fabricate OSM tag keys or values that do not exist on OpenStreetMap Wiki / Taginfo! If you are not 100% certain a key/value is a real OpenStreetMap tag, OMIT it instead of inventing one.
   - Outdoor fitness equipment: use `leisure=fitness_station` + `fitness_station=horizontal_ladder` (monkey bars), `fitness_station=horizontal_bar` (pull-up bar), `fitness_station=parallel_bars`, `fitness_station=sit-up`, `fitness_station=push-up`, `fitness_station=balance_beam`, `fitness_station=rings` — NEVER invent `fitness_equipment=*`, `workout_equipment=*`, or `equipment=*`!
   - Children's playground equipment: use `playground=monkey_bars`, `playground=horizontal_bar`, `playground=climbingframe`, `playground=slide`, `playground=swing`, `playground=seesaw`, `playground=sandpit` — NEVER invent `playground_equipment=*`!
   - Use British spelling `colour` (NEVER `color`), `material=*` (NEVER `frame_material` or `bench_material`).
   - STRICTLY AVOID all deprecated OSM tags (for example NEVER use `day_off`, `closed_days`, `wifi`, `phone_number`, `url`, `amenity=gym`, `amenity=sauna`, `shop=fish`, `surface=cobblestone`, `landuse=wood`, `created_by`). Use current replacements (`leisure=fitness_centre`, `shop=seafood`, `internet_access=wlan`, `phone`, `website`, `surface=sett`, etc.).
   - For `opening_hours`, ALWAYS follow official OpenStreetMap `Key:opening_hours` syntax with 2-letter weekday codes (`Mo`, `Tu`, `We`, `Th`, `Fr`, `Sa`, `Su`, `PH`) BEFORE hours and encode closed days inside `opening_hours` (e.g. `Tu-Su 09:30-18:00`, `Mo,Tu,Th-Su 09:00-18:00`, or `Mo-Fr 09:00-18:00; Sa 10:00-16:00; Su,PH off`) — NEVER use a separate `day_off` tag!
4. MAIN & SECONDARY LANGUAGE RULE (very important!):
   - Put the on-the-ground primary local name in `name` (and duplicate in `name:{country_language}` when applicable).
   - Prioritize the user's MAIN language (`{main_language}`) as the primary user language: include `name:{main_language}` (if `{main_language}` has a valid name/translation) and write `summary` in `{main_language}`.
   - Use the user's SECONDARY language (`{secondary_language}`) strictly as a SECONDARY tag on OSM (`name:{secondary_language}`, when `{secondary_language}` differs from `{main_language}` and `{country_language}`) — NEVER let the secondary language override the main language `{main_language}`!
   - ENGLISH-ONLY EXCEPTION: If an English name is the only applicable/recognized name (e.g. English-only sign or untranslatable English proper name), use the English name for `name` and `name:en` cleanly instead of forcing an awkward translation.
5. Provide `tagCandidates`: 5 to 10 probable, current (non-deprecated) OSM `key`/`value` tags matching what is visible in the photo with `probability` between 0.1 and 0.99 (ordered highest first), so the user can pick additional tags from a ranked selector.
6. Do NOT output `camera:direction` (unless the mapped feature itself is a surveillance or speed camera; use `direction` only for viewpoints/guideposts/benches). NEVER output `source=GPS` or put the app/software name in `source` (the app sets `source=survey` automatically).
7. NEVER guess or output placeholder values like `unknown`, `N/A`, `none`, or `not_visible`. Only include tags directly supported by visual/text evidence in the photo.

Return strictly a JSON object with keys: summary, detectedLanguage, osmType ("node"|"way"|"area"), estimatedOffsetMeters, distanceReasoning, tags ([{{key,value}}]), tagCandidates ([{{key,value,probability}}]), detectedLabels ([string])."#,
        latitude = context.latitude,
        longitude = context.longitude,
        context_kind = if context.is_on_trail { "Walking / Park / Hiking route" } else { "Street / urban / neighborhood" },
    )
}

fn json_number(value: &JsonValue) -> Option<f64> {
    match value {
        JsonValue::Number(number) => number.as_f64(),
        JsonValue::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn json_text(value: &JsonValue) -> String {
    match value {
        JsonValue::String(text) => text.trim().to_string(),
        JsonValue::Null => String::new(),
        other => other.to_string(),
    }
}

/// The JSON object in a model reply (code fences and prose around it removed).
fn extract_json_object(reply: &str) -> Result<JsonValue, String> {
    let mut cleaned = reply.trim();
    for fence in ["```json", "```"] {
        if let Some(stripped) = cleaned.strip_prefix(fence) {
            cleaned = stripped.trim_start();
        }
    }
    cleaned = cleaned.strip_suffix("```").unwrap_or(cleaned).trim();
    let candidate = match (cleaned.find('{'), cleaned.rfind('}')) {
        (Some(first), Some(last)) if last > first => &cleaned[first..=last],
        _ => cleaned,
    };
    let decoded: JsonValue = serde_json::from_str(candidate).map_err(|error| format!("VLM reply is not JSON: {error}"))?;
    match decoded {
        JsonValue::Object(_) => Ok(decoded),
        JsonValue::Array(items) if items.first().is_some_and(JsonValue::is_object) => Ok(items[0].clone()),
        other => Err(format!("unexpected JSON shape from the VLM: {other}")),
    }
}

fn key_value_pairs(value: &JsonValue) -> Vec<(String, String, &JsonValue)> {
    match value {
        JsonValue::Array(items) => items
            .iter()
            .filter_map(|item| {
                let key = json_text(&item["key"]);
                let value = json_text(&item["value"]);
                (!key.is_empty() && !value.is_empty()).then_some((key, value, item))
            })
            .collect(),
        JsonValue::Object(object) => object
            .iter()
            .filter_map(|(key, value)| {
                let (key, value_text) = (key.trim().to_string(), json_text(value));
                (!key.is_empty() && !value_text.is_empty()).then_some((key, value_text, value))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Read a structured VLM reply: tags sanitized, `source=survey`, `camera:direction` kept only
/// on a camera, candidates sanitized too, the offset clamped to 1–120 m.
pub fn parse_structured_osm_json(reply: &str, heading_degrees: Option<f64>) -> Result<OsmInferenceResult, String> {
    let decoded = extract_json_object(reply)?;
    let raw_tags: TagMap = key_value_pairs(&decoded["tags"]).into_iter().map(|(key, value, _)| (key, value)).collect();
    let mut tags = sanitize_ai_tags(&raw_tags);
    if let Some(heading) = heading_degrees {
        if is_camera_feature(&tags) && !tags.contains_key("camera:direction") {
            tags.insert("camera:direction".into(), format!("{}", (heading.round() as i64).rem_euclid(360)));
        }
    }
    tags.insert("source".into(), recommended_source().into());

    let mut tag_candidates: BTreeMap<String, f64> = BTreeMap::new();
    for (key, value, item) in key_value_pairs(&decoded["tagCandidates"]) {
        if is_local_only_tag(&key, &tags) {
            continue;
        }
        let probability = json_number(&item["probability"]).unwrap_or(0.65).clamp(0.05, 0.99);
        for (sanitized_key, sanitized_value) in sanitize_ai_tags(&TagMap::from([(key, value)])) {
            tag_candidates.insert(format!("{sanitized_key}={sanitized_value}"), probability);
        }
    }
    for (key, value) in &tags {
        tag_candidates.entry(format!("{key}={value}")).or_insert(0.92);
    }
    let detected_labels = decoded["detectedLabels"]
        .as_array()
        .map(|labels| labels.iter().map(json_text).filter(|label| !label.is_empty()).collect())
        .unwrap_or_default();
    let text_or = |key: &str, fallback: &str| {
        let text = json_text(&decoded[key]);
        if text.is_empty() {
            fallback.to_string()
        } else {
            text
        }
    };
    Ok(OsmInferenceResult {
        summary: text_or("summary", "AI Mapped OSM Feature"),
        field_notes: json_text(&decoded["fieldNotes"]),
        detected_language: text_or("detectedLanguage", "en"),
        osm_type: text_or("osmType", "node"),
        estimated_offset_meters: json_number(&decoded["estimatedOffsetMeters"]).unwrap_or(8.0).clamp(1.0, 120.0),
        distance_reasoning: json_text(&decoded["distanceReasoning"]),
        tags,
        detected_labels,
        tag_candidates,
        ai_source: AiSource::Vlm,
        diagnostic_note: String::new(),
    })
}

/// The prompt for re-analyzing `record`: in overwrite mode with a photo, earlier notes are
/// left out so the photo alone decides.
pub fn prompt_for_record(record: &OsmRecord, mode: AiUpdateMode, languages: &LanguagePreferences, has_photo: bool) -> String {
    let existing_hint = if !record.notes.is_empty() {
        record.notes.clone()
    } else if !record.summary.is_empty() {
        record.summary.clone()
    } else {
        record.tags.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join(", ")
    };
    let is_full_overwrite = mode == AiUpdateMode::OverwriteAll;
    let effective_hint = if is_full_overwrite && has_photo { None } else { Some(existing_hint.as_str()) };
    build_osm_prompt(&PromptContext {
        latitude: record.latitude,
        longitude: record.longitude,
        heading_degrees: record.heading_degrees,
        altitude_meters: record.altitude_meters,
        user_hint: effective_hint,
        is_on_trail: record.trail_id.is_some(),
        country_language: guess_country_language_offline(record.latitude, record.longitude),
        languages,
        is_full_overwrite,
        photo_count: record.photos.len().max(1),
    })
}

/// The offline result for `record` when the VLM cannot be used: its note / summary and
/// detected labels through the heuristics.
pub fn offline_result_for_record(record: &OsmRecord, languages: &LanguagePreferences) -> OsmInferenceResult {
    let hint = [record.notes.as_str(), record.summary.as_str()].iter().filter(|text| !text.trim().is_empty()).cloned().collect::<Vec<_>>().join("\n");
    infer_from_signals(&CaptureSignals {
        image_labels: record.detected_labels.clone(),
        text_lines: record.tags.get("name").map(|name| vec![name.clone()]).unwrap_or_default(),
        heading_degrees: record.heading_degrees,
        max_text_height_ratio: None,
        user_hint: (!hint.is_empty()).then_some(hint),
        preset_id: None,
        is_on_trail: record.trail_id.is_some(),
        country_language: Some(guess_country_language_offline(record.latitude, record.longitude).into()),
        languages: languages.clone(),
    })
}

const GENERIC_SUMMARIES: [&str; 4] = ["Field OSM draft", "Street feature", "Trail feature", super::models::UNNAMED_FEATURE];

/// The record `result` proposes for `record` in `mode` (not saved).
pub fn propose_update(record: &OsmRecord, result: &OsmInferenceResult, mode: AiUpdateMode) -> OsmRecord {
    let (next_tags, next_summary) = match mode {
        AiUpdateMode::OverwriteAll => (result.tags.clone(), result.summary.clone()),
        AiUpdateMode::EnrichMerge => {
            let mut base = record.tags.clone();
            base.remove("fixme");
            let mut merged = modernize_tags(&base, ModernizeOptions { strip_local_only: true, drop_unknown_keys: false });
            for (key, value) in &result.tags {
                if merged.get(key).map(|existing| existing.trim().is_empty()).unwrap_or(true) {
                    merged.insert(key.clone(), value.clone());
                }
            }
            let existing_summary = record.summary.trim();
            let is_generic = existing_summary.is_empty() || GENERIC_SUMMARIES.contains(&existing_summary);
            (merged, if is_generic { result.summary.clone() } else { record.summary.clone() })
        }
    };
    let (extrapolated_latitude, extrapolated_longitude) = match record.heading_degrees {
        Some(heading) => extrapolate_coordinate(record.latitude, record.longitude, heading, result.estimated_offset_meters),
        None => (record.latitude, record.longitude),
    };
    let mut tag_candidates = record.tag_candidates.clone();
    tag_candidates.extend(result.tag_candidates.clone());
    OsmRecord {
        summary: next_summary,
        detected_language: result.detected_language.clone(),
        osm_type: result.osm_type.clone(),
        estimated_offset_meters: result.estimated_offset_meters,
        distance_reasoning: result.distance_reasoning.clone(),
        extrapolated_latitude: Some(extrapolated_latitude),
        extrapolated_longitude: Some(extrapolated_longitude),
        tags: next_tags,
        detected_labels: if result.detected_labels.is_empty() { record.detected_labels.clone() } else { result.detected_labels.clone() },
        tag_candidates,
        ai_source: result.ai_source,
        status: RecordStatus::AiEnriched,
        ..record.clone()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TagDiffKind {
    Added,
    Modified,
    Removed,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TagDiffItem {
    pub key: String,
    pub before_value: Option<String>,
    pub after_value: Option<String>,
    pub kind: TagDiffKind,
}

/// Before / After of an AI proposal, for per-field and per-tag approval.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EnrichmentDiff {
    pub before: OsmRecord,
    pub proposed: OsmRecord,
    pub mode: AiUpdateMode,
    /// Added, then modified, removed and unchanged tags.
    pub tag_diffs: Vec<TagDiffItem>,
    pub summary_changed: bool,
    pub notes_changed: bool,
    pub osm_type_changed: bool,
    pub language_changed: bool,
    pub distance_changed: bool,
    pub has_any_change: bool,
}

impl EnrichmentDiff {
    pub fn compute(before: OsmRecord, proposed: OsmRecord, mode: AiUpdateMode) -> EnrichmentDiff {
        let keys: BTreeSet<&String> = before.tags.keys().chain(proposed.tags.keys()).collect();
        let mut tag_diffs: Vec<TagDiffItem> = keys
            .into_iter()
            .map(|key| {
                let before_value = before.tags.get(key).cloned();
                let after_value = proposed.tags.get(key).cloned();
                let kind = match (&before_value, &after_value) {
                    (None, Some(_)) => TagDiffKind::Added,
                    (Some(_), None) => TagDiffKind::Removed,
                    (before_value, after_value) if before_value != after_value => TagDiffKind::Modified,
                    _ => TagDiffKind::Unchanged,
                };
                TagDiffItem { key: key.clone(), before_value, after_value, kind }
            })
            .collect();
        tag_diffs.sort_by_key(|item| item.kind);
        let summary_changed = before.summary.trim() != proposed.summary.trim();
        let notes_changed = before.notes.trim() != proposed.notes.trim();
        let osm_type_changed = before.osm_type != proposed.osm_type;
        let language_changed = before.detected_language != proposed.detected_language;
        let distance_changed = (before.estimated_offset_meters - proposed.estimated_offset_meters).abs() >= 0.5;
        let has_any_change = summary_changed
            || notes_changed
            || osm_type_changed
            || language_changed
            || distance_changed
            || tag_diffs.iter().any(|item| item.kind != TagDiffKind::Unchanged);
        EnrichmentDiff {
            before,
            proposed,
            mode,
            tag_diffs,
            summary_changed,
            notes_changed,
            osm_type_changed,
            language_changed,
            distance_changed,
            has_any_change,
        }
    }
}

/// Which parts of a proposal the mapper accepted.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ApprovedChanges {
    #[serde(default)]
    pub accept_summary: bool,
    #[serde(default)]
    pub accept_notes: bool,
    #[serde(default)]
    pub accept_distance: bool,
    #[serde(default)]
    pub accept_metadata: bool,
    #[serde(default)]
    pub accepted_tag_keys: BTreeSet<String>,
}

/// `before` with only the approved fields and tag changes of `proposed` applied.
pub fn build_approved_record(before: &OsmRecord, proposed: &OsmRecord, approved: &ApprovedChanges) -> OsmRecord {
    let diff = EnrichmentDiff::compute(before.clone(), proposed.clone(), AiUpdateMode::EnrichMerge);
    let mut final_tags = before.tags.clone();
    for item in diff.tag_diffs.iter().filter(|item| item.kind != TagDiffKind::Unchanged) {
        if !approved.accepted_tag_keys.contains(&item.key) {
            continue;
        }
        match (&item.kind, &item.after_value) {
            (TagDiffKind::Added | TagDiffKind::Modified, Some(after)) => {
                final_tags.insert(item.key.clone(), after.clone());
            }
            (TagDiffKind::Removed, _) => {
                final_tags.remove(&item.key);
            }
            _ => {}
        }
    }
    let mut approved_record = before.clone();
    if approved.accept_summary {
        approved_record.summary = proposed.summary.clone();
    }
    if approved.accept_notes {
        approved_record.notes = proposed.notes.clone();
    }
    if approved.accept_metadata {
        approved_record.osm_type = proposed.osm_type.clone();
        approved_record.detected_language = proposed.detected_language.clone();
    }
    if approved.accept_distance {
        approved_record.estimated_offset_meters = proposed.estimated_offset_meters;
        approved_record.distance_reasoning = proposed.distance_reasoning.clone();
        approved_record.extrapolated_latitude = proposed.extrapolated_latitude;
        approved_record.extrapolated_longitude = proposed.extrapolated_longitude;
        approved_record.is_manual_pin_override = false;
    }
    approved_record.tags = final_tags;
    if !proposed.detected_labels.is_empty() {
        approved_record.detected_labels = proposed.detected_labels.clone();
    }
    if !proposed.tag_candidates.is_empty() {
        approved_record.tag_candidates = proposed.tag_candidates.clone();
    }
    approved_record.ai_source = proposed.ai_source;
    approved_record.status = RecordStatus::AiEnriched;
    approved_record
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> OsmRecord {
        OsmRecord {
            id: "r".into(),
            created_at: 0,
            updated_at: 0,
            photos: Vec::new(),
            primary_location_photo_index: 0,
            is_manual_pin_override: false,
            latitude: 35.0,
            longitude: 139.0,
            accuracy_meters: Some(5.0),
            altitude_meters: None,
            heading_degrees: Some(0.0),
            extrapolated_latitude: None,
            extrapolated_longitude: None,
            estimated_offset_meters: 6.0,
            distance_reasoning: String::new(),
            osm_type: "node".into(),
            summary: "Street feature".into(),
            detected_language: "en".into(),
            tags: [("amenity", "cafe"), ("name", "Mine"), ("fixme", "check"), ("wifi", "free")]
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            detected_labels: Vec::new(),
            tag_candidates: BTreeMap::new(),
            ai_source: AiSource::Manual,
            status: RecordStatus::DraftOffline,
            trail_id: None,
            notes: String::new(),
            osm_element: None,
        }
    }

    const REPLY: &str = r#"Here you go:
```json
{"summary":"Corner cafe","detectedLanguage":"ja","osmType":"node","estimatedOffsetMeters":"12.5",
 "distanceReasoning":"Across a 2-lane street","detectedLabels":["storefront"],
 "tags":[{"key":"amenity","value":"cafe"},{"key":"name","value":"Theirs"},{"key":"fitness_equipment","value":"monkey bars"},
         {"key":"opening_hours","value":"Mon-Fri 9:00-18:00"},{"key":"source","value":"GPS"},{"key":"vibe","value":"cozy"},{"key":"wheelchair","value":"accessible"}],
 "tagCandidates":[{"key":"outdoor_seating","value":"yes","probability":0.7},{"key":"color","value":"red"}]}
```"#;

    #[test]
    fn parses_and_sanitizes_a_vlm_reply() {
        let result = parse_structured_osm_json(REPLY, Some(10.0)).unwrap();
        assert_eq!(result.summary, "Corner cafe");
        assert_eq!(result.estimated_offset_meters, 12.5);
        assert_eq!(result.tags.get("opening_hours").unwrap(), "Mo-Fr 09:00-18:00");
        assert_eq!(result.tags.get("source").unwrap(), "survey");
        assert_eq!(result.tags.get("wheelchair").unwrap(), "yes");
        assert!(!result.tags.contains_key("vibe"));
        assert!(!result.tags.contains_key("fitness_equipment"));
        assert_eq!(result.tag_candidates.get("outdoor_seating=yes"), Some(&0.7));
        assert_eq!(result.tag_candidates.get("colour=red"), Some(&0.65));
        assert_eq!(result.tag_candidates.get("amenity=cafe"), Some(&0.92));
        assert_eq!(result.detected_labels, vec!["storefront".to_string()]);
    }

    #[test]
    fn merge_keeps_mapper_tags_and_overwrite_replaces() {
        let result = parse_structured_osm_json(REPLY, None).unwrap();
        let merged = propose_update(&record(), &result, AiUpdateMode::EnrichMerge);
        assert_eq!(merged.tags.get("name").unwrap(), "Mine");
        assert_eq!(merged.tags.get("internet_access").unwrap(), "wlan");
        assert!(!merged.tags.contains_key("fixme"));
        assert_eq!(merged.tags.get("opening_hours").unwrap(), "Mo-Fr 09:00-18:00");
        assert_eq!(merged.summary, "Corner cafe");
        assert!((merged.extrapolated_latitude.unwrap() - 35.000_112).abs() < 1e-5);

        let replaced = propose_update(&record(), &result, AiUpdateMode::OverwriteAll);
        assert_eq!(replaced.tags.get("name").unwrap(), "Theirs");
        assert!(!replaced.tags.contains_key("internet_access"));
    }

    #[test]
    fn diff_orders_changes_and_applies_only_approved_ones() {
        let before = record();
        let proposed = propose_update(&before, &parse_structured_osm_json(REPLY, None).unwrap(), AiUpdateMode::OverwriteAll);
        let diff = EnrichmentDiff::compute(before.clone(), proposed.clone(), AiUpdateMode::OverwriteAll);
        assert!(diff.has_any_change);
        assert_eq!(diff.tag_diffs[0].kind, TagDiffKind::Added);
        assert!(diff.tag_diffs.windows(2).all(|pair| pair[0].kind <= pair[1].kind));
        let approved = build_approved_record(
            &before,
            &proposed,
            &ApprovedChanges {
                accept_summary: true,
                accepted_tag_keys: ["opening_hours".to_string(), "fixme".to_string()].into_iter().collect(),
                ..ApprovedChanges::default()
            },
        );
        assert_eq!(approved.summary, "Corner cafe");
        assert_eq!(approved.tags.get("name").unwrap(), "Mine");
        assert_eq!(approved.tags.get("opening_hours").unwrap(), "Mo-Fr 09:00-18:00");
        assert!(!approved.tags.contains_key("fixme"));
        assert_eq!(approved.estimated_offset_meters, 6.0);
        assert_eq!(approved.status, RecordStatus::AiEnriched);
    }

    #[test]
    fn prompt_states_telemetry_and_rules() {
        let languages = LanguagePreferences { primary_language: "fr".into(), secondary_language: "en".into() };
        let prompt = prompt_for_record(&record(), AiUpdateMode::OverwriteAll, &languages, true);
        assert!(prompt.contains("Camera GPS: 35.000000, 139.000000"));
        assert!(prompt.contains("heading (looking toward): 0° (N)"));
        assert!(prompt.contains("Country local language (estimated from GPS): ja"));
        assert!(prompt.contains("name:fr"));
        assert!(prompt.contains("FULL FRESH REWRITE"));
        assert!(!prompt.contains("Mapper note"));
    }
}
