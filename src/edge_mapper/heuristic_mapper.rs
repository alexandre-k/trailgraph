//! Offline tagging: script-based language detection, dual-language `name` tags from sign
//! text, a visual-scale distance estimate, and keyword matching to an OSM category, with the
//! catalog ranked into tag candidates. Runs with no network and no model.
//!
//! Port of edge-mapper's `services/osm_heuristic_mapper.dart`. edge-mapper fed it ML Kit
//! labels and OCR lines; here the inputs are the mapper's note, sign text they typed, and
//! any labels the client or the VLM supplied.

use super::models::{AiSource, TagMap};
use super::tag_catalog::catalog;
use super::tag_standards::{modernize_tags, recommended_source, ModernizeOptions};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A one-tap category for the capture form.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OsmPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub summary: &'static str,
    pub tags: Vec<(&'static str, &'static str)>,
    pub default_offset_meters: f64,
    pub is_trail_preset: bool,
}

impl OsmPreset {
    pub fn tag_map(&self) -> TagMap {
        self.tags.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }
}

pub fn quick_presets() -> Vec<OsmPreset> {
    let preset = |id, label, summary, tags: &[(&'static str, &'static str)], default_offset_meters, is_trail_preset| OsmPreset {
        id,
        label,
        summary,
        tags: tags.to_vec(),
        default_offset_meters,
        is_trail_preset,
    };
    vec![
        preset("guidepost", "Trailhead / Sign", "Hiking guidepost / trail sign", &[("tourism", "information"), ("information", "guidepost"), ("hiking", "yes")], 3.0, true),
        preset("bench", "Bench", "Public bench", &[("amenity", "bench")], 3.0, true),
        preset("viewpoint", "Viewpoint", "Scenic viewpoint", &[("tourism", "viewpoint")], 5.0, true),
        preset("drinking_water", "Water", "Drinking water", &[("amenity", "drinking_water")], 3.0, true),
        preset("cafe", "Cafe", "Cafe / coffee shop", &[("amenity", "cafe")], 8.0, false),
        preset("bakery", "Bakery", "Local bakery", &[("shop", "bakery")], 8.0, false),
        preset("shop", "Shop", "Local shop", &[("shop", "yes")], 8.0, false),
        preset("convenience", "Convenience", "Convenience store", &[("shop", "convenience")], 9.0, false),
        preset("park", "Park", "Public park", &[("leisure", "park")], 10.0, true),
        preset("place_of_worship", "Shrine / Temple", "Place of worship", &[("amenity", "place_of_worship")], 12.0, false),
        preset("bus_stop", "Bus Stop", "Bus stop", &[("highway", "bus_stop"), ("public_transport", "platform")], 4.0, false),
        preset("vending_machine", "Vending", "Vending machine", &[("amenity", "vending_machine")], 3.0, false),
        preset("toilets", "Toilets", "Public toilets", &[("amenity", "toilets")], 6.0, true),
        preset("post_box", "Post Box", "Post box", &[("amenity", "post_box")], 3.0, false),
    ]
}

pub fn find_preset(id: &str) -> Option<OsmPreset> {
    quick_presets().into_iter().find(|preset| preset.id == id)
}

fn has_kana(text: &str) -> bool {
    text.chars().any(|character| ('\u{3040}'..='\u{30FF}').contains(&character))
}

fn has_hangul(text: &str) -> bool {
    text.chars()
        .any(|character| ('\u{AC00}'..='\u{D7AF}').contains(&character) || ('\u{1100}'..='\u{11FF}').contains(&character))
}

fn has_han(text: &str) -> bool {
    text.chars().any(|character| ('\u{4E00}'..='\u{9FFF}').contains(&character))
}

fn has_cyrillic(text: &str) -> bool {
    text.chars().any(|character| ('\u{0400}'..='\u{04FF}').contains(&character))
}

fn has_arabic(text: &str) -> bool {
    text.chars().any(|character| ('\u{0600}'..='\u{06FF}').contains(&character))
}

fn has_latin_letter(text: &str) -> bool {
    text.chars()
        .any(|character| character.is_ascii_alphabetic() || ('\u{00C0}'..='\u{00FF}').contains(&character))
}

fn has_non_latin_script(text: &str) -> bool {
    has_kana(text) || has_han(text) || has_hangul(text) || has_cyrillic(text) || has_arabic(text)
}

/// ISO 639-1 code of the main language of sign text, from its script and a few words.
pub fn detect_primary_language(text: &str) -> String {
    if text.trim().is_empty() {
        return "en".into();
    }
    if has_kana(text) {
        return "ja".into();
    }
    if has_hangul(text) {
        return "ko".into();
    }
    if has_han(text) {
        let japanese_words = ["丁目", "駅前", "神社", "登山口", "郵便"];
        return if japanese_words.iter().any(|word| text.contains(word)) { "ja" } else { "zh" }.into();
    }
    if has_cyrillic(text) {
        return "ru".into();
    }
    if has_arabic(text) {
        return "ar".into();
    }
    let lower = text.to_lowercase();
    let has_any = |characters: &str| lower.chars().any(|character| characters.contains(character));
    if has_any("éèêëàâçùûôœ") || lower.contains("boulangerie") || lower.contains("pharmacie") || lower.contains("rue ") {
        return "fr".into();
    }
    if has_any("äöüß") || lower.contains("straße") || lower.contains("apotheke") || lower.contains("bäckerei") {
        return "de".into();
    }
    if has_any("ñ¿¡") || lower.contains("calle ") || lower.contains("farmacia") {
        return "es".into();
    }
    "en".into()
}

/// Languages of the mapper, which decide the `name:<lang>` tags.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LanguagePreferences {
    /// The mapper's main language.
    #[serde(default = "default_language")]
    pub primary_language: String,
    /// Strictly secondary: only ever a `name:<lang>` companion.
    #[serde(default = "default_language")]
    pub secondary_language: String,
}

fn default_language() -> String {
    "en".into()
}

impl Default for LanguagePreferences {
    fn default() -> Self {
        LanguagePreferences { primary_language: default_language(), secondary_language: default_language() }
    }
}

/// `name`, `name:<local>` and companion `name:<lang>` tags from sign text lines: the first
/// native-script line is the local name, a distinct Latin line becomes the main-language,
/// secondary-language or English name. English-only signs keep `name` / `name:en`.
pub fn extract_multilingual_name_tags(
    lines: &[String],
    local_language: &str,
    country_language: Option<&str>,
    preferences: &LanguagePreferences,
) -> TagMap {
    let cleaned: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| {
            let length = line.chars().count();
            (2..=60).contains(&length)
        })
        .filter(|line| !line.chars().all(|character| character.is_ascii_digit() || " \t-:./".contains(character)))
        .collect();
    let mut tags = TagMap::new();
    let Some(first_line) = cleaned.first() else {
        return tags;
    };
    let local_language = local_language.trim().to_lowercase();
    let country_language = country_language
        .map(|language| language.trim().to_lowercase())
        .filter(|language| !language.is_empty())
        .unwrap_or_else(|| local_language.clone());
    let main_language = preferences.primary_language.trim().to_lowercase();
    let secondary_language = preferences.secondary_language.trim().to_lowercase();
    let primary_companion = (main_language != local_language).then(|| main_language.clone());
    let secondary_companion =
        (secondary_language != local_language && Some(&secondary_language) != primary_companion.as_ref()).then(|| secondary_language.clone());

    let mut native_name: Option<&str> = None;
    let mut latin_name: Option<&str> = None;
    for line in &cleaned {
        if has_non_latin_script(line) {
            if native_name.is_none() {
                native_name = Some(line);
            }
        } else if has_latin_letter(line) && latin_name.is_none() {
            latin_name = Some(line);
        }
    }
    let primary = native_name.unwrap_or(first_line).to_string();
    tags.insert("name".into(), primary.clone());
    tags.insert(format!("name:{local_language}"), primary.clone());
    if country_language != local_language {
        if let Some(native_name) = native_name {
            tags.insert(format!("name:{country_language}"), native_name.to_string());
        }
    }
    match latin_name {
        Some(latin_name) if latin_name != primary => {
            let latin_language = detect_primary_language(latin_name);
            if latin_language == main_language && main_language != local_language {
                tags.insert(format!("name:{main_language}"), latin_name.to_string());
            } else if latin_language == secondary_language && secondary_language != local_language {
                tags.insert(format!("name:{secondary_language}"), latin_name.to_string());
                if latin_language == "en" {
                    tags.insert("name:en".into(), latin_name.to_string());
                }
            } else if latin_language == "en" {
                tags.insert("name:en".into(), latin_name.to_string());
                if let Some(companion) = &primary_companion {
                    if *companion == secondary_language {
                        tags.insert(format!("name:{companion}"), latin_name.to_string());
                    }
                }
            } else {
                let target = primary_companion.or(secondary_companion).unwrap_or_else(|| "en".into());
                tags.insert(format!("name:{target}"), latin_name.to_string());
            }
        }
        _ => {
            if local_language == "en" {
                tags.insert("name:en".into(), primary);
            }
        }
    }
    tags
}

/// Camera-to-feature distance from the sign text's height in the frame (largest text line
/// height / image height) and scene labels, starting from the category's typical distance.
/// Returns meters (rounded to 0.5 m, 1.5–80) and the reasoning.
pub fn estimate_distance_meters(
    base_distance_meters: f64,
    max_text_height_ratio: Option<f64>,
    image_labels: &[String],
    is_on_trail: bool,
) -> (f64, String) {
    let lower_labels: Vec<String> = image_labels.iter().map(|label| label.to_lowercase()).collect();
    let any_label = |words: &[&str]| lower_labels.iter().any(|label| words.iter().any(|word| label.contains(word)));
    let mut distance = base_distance_meters;
    let mut cues: Vec<&str> = Vec::new();
    if let Some(ratio) = max_text_height_ratio.filter(|ratio| *ratio > 0.004) {
        if ratio >= 0.12 {
            distance = (distance * 0.45).clamp(1.5, 5.0);
            cues.push("large close-up sign text");
        } else if ratio >= 0.06 {
            distance = (distance * 0.72).clamp(2.5, 9.0);
            cues.push("medium-close signage scale");
        } else if ratio >= 0.025 {
            distance = (distance * 1.15).clamp(5.0, 18.0);
            cues.push("mid-distance storefront/sign scale");
        } else {
            distance = (distance * 1.85).clamp(10.0, 35.0);
            cues.push("small distant signage across street");
        }
    }
    if any_label(&["road", "street", "asphalt", "car", "vehicle"]) {
        distance += 4.5;
        cues.push("street/road foreground detected");
    }
    if any_label(&["sky", "mountain", "horizon", "landscape"]) {
        distance += if is_on_trail { 6.0 } else { 5.0 };
        cues.push("wide open/distant view");
    }
    if any_label(&["building", "facade", "architecture", "house"]) {
        distance = if distance < 7.0 { 8.5 } else { distance + 2.0 };
        cues.push("building facade scale");
    }
    let rounded = (distance.clamp(1.5, 80.0) * 2.0).round() / 2.0;
    let reasoning = if cues.is_empty() {
        format!("Category baseline estimate (~{rounded:.1}m)")
    } else {
        format!("Visual estimate (~{rounded:.1}m): {}", cues.join(", "))
    };
    (rounded, reasoning)
}

/// What the offline mapper (or the VLM) proposes for a capture.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OsmInferenceResult {
    pub summary: String,
    pub field_notes: String,
    pub detected_language: String,
    pub osm_type: String,
    pub estimated_offset_meters: f64,
    pub distance_reasoning: String,
    pub tags: TagMap,
    pub detected_labels: Vec<String>,
    pub tag_candidates: BTreeMap<String, f64>,
    pub ai_source: AiSource,
    pub diagnostic_note: String,
}

/// Everything the offline mapper looks at.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CaptureSignals {
    #[serde(default)]
    pub image_labels: Vec<String>,
    /// Sign text, one line per line of the sign.
    #[serde(default)]
    pub text_lines: Vec<String>,
    #[serde(default)]
    pub heading_degrees: Option<f64>,
    #[serde(default)]
    pub max_text_height_ratio: Option<f64>,
    /// The mapper's note.
    #[serde(default)]
    pub user_hint: Option<String>,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub is_on_trail: bool,
    #[serde(default)]
    pub country_language: Option<String>,
    #[serde(default)]
    pub languages: LanguagePreferences,
}

/// Infer tags, distance and ranked tag candidates from `signals`.
pub fn infer_from_signals(signals: &CaptureSignals) -> OsmInferenceResult {
    let mut text_parts: Vec<&str> = Vec::new();
    if let Some(hint) = &signals.user_hint {
        text_parts.push(hint);
    }
    text_parts.extend(signals.text_lines.iter().map(String::as_str));
    let combined_text = text_parts.join("\n");
    let detected_script_language = detect_primary_language(&combined_text);
    let primary_language = match signals.country_language.as_deref().filter(|language| !language.is_empty()) {
        Some(country_language) if combined_text.trim().is_empty() => country_language.to_string(),
        _ => detected_script_language,
    };
    let preset = signals.preset_id.as_deref().and_then(find_preset);

    let mut tags = TagMap::new();
    let mut summary = preset.as_ref().map(|preset| preset.summary.to_string()).unwrap_or_else(|| "Field OSM draft".into());
    let mut base_offset = preset.as_ref().map(|preset| preset.default_offset_meters).unwrap_or(6.0);
    if let Some(preset) = &preset {
        tags.extend(preset.tag_map());
    }
    tags.extend(extract_multilingual_name_tags(
        &signals.text_lines,
        &primary_language,
        signals.country_language.as_deref(),
        &signals.languages,
    ));

    let mut haystack_parts = vec![combined_text.to_lowercase()];
    haystack_parts.extend(signals.image_labels.iter().map(|label| label.to_lowercase()));
    let haystack = haystack_parts.join(" ");

    if preset.is_none() {
        let matched = match_category(&haystack, signals.is_on_trail);
        tags.extend(matched.tags);
        summary = matched.summary;
        base_offset = matched.offset_meters;
    }

    let (estimated_distance, distance_reasoning) =
        estimate_distance_meters(base_offset, signals.max_text_height_ratio, &signals.image_labels, signals.is_on_trail);

    if let Some(heading) = signals.heading_degrees {
        let is_directional = tags.get("tourism").map(String::as_str) == Some("viewpoint")
            || tags.get("information").map(String::as_str) == Some("guidepost")
            || tags.get("amenity").map(String::as_str) == Some("bench");
        if is_directional {
            tags.insert("direction".into(), format!("{}", (heading.round() as i64).rem_euclid(360)));
        }
    }
    tags.insert("source".into(), recommended_source().into());
    if !signals.image_labels.is_empty() {
        let labels: Vec<&str> = signals.image_labels.iter().take(4).map(String::as_str).collect();
        tags.insert("fixme".into(), format!("Verify offline draft (labels: {})", labels.join(", ")));
    }
    let clean_tags = modernize_tags(&tags, ModernizeOptions { strip_local_only: true, drop_unknown_keys: false });

    let mut tag_candidates = BTreeMap::new();
    for entry in &catalog().entries {
        let mut score = 0.0_f64;
        for keyword in &entry.keywords {
            if keyword.chars().count() >= 2 && haystack.contains(&keyword.to_lowercase()) {
                score += 0.34;
            }
        }
        if !entry.value.is_empty() && clean_tags.get(&entry.key) == Some(&entry.value) {
            score = score.max(0.85);
        }
        if score >= 0.30 {
            tag_candidates.insert(entry.tag_string(), score.clamp(0.30, 0.96));
        }
    }

    let mut diagnostic_parts = Vec::new();
    if !signals.image_labels.is_empty() {
        diagnostic_parts.push(format!("Labels: {}", signals.image_labels.iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
    }
    if !signals.text_lines.is_empty() {
        diagnostic_parts.push(format!("Text: {}", signals.text_lines.iter().take(3).cloned().collect::<Vec<_>>().join(" / ")));
    }
    let no_signals = signals.image_labels.is_empty() && signals.text_lines.is_empty();
    OsmInferenceResult {
        summary: match clean_tags.get("name") {
            Some(name) => format!("{summary} — {name}"),
            None => summary,
        },
        field_notes: String::new(),
        detected_language: primary_language,
        osm_type: "node".into(),
        estimated_offset_meters: estimated_distance,
        distance_reasoning,
        tags: clean_tags,
        detected_labels: signals.image_labels.clone(),
        tag_candidates,
        ai_source: if preset.is_some() && no_signals && signals.user_hint.as_deref().unwrap_or("").trim().is_empty() {
            AiSource::Manual
        } else {
            AiSource::OfflineHeuristics
        },
        diagnostic_note: diagnostic_parts.join(" | "),
    }
}

struct CategoryMatch {
    summary: String,
    tags: TagMap,
    offset_meters: f64,
}

fn category(summary: &str, tags: &[(&str, &str)], offset_meters: f64) -> CategoryMatch {
    CategoryMatch {
        summary: summary.into(),
        tags: tags.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
        offset_meters,
    }
}

fn match_category(haystack: &str, is_on_trail: bool) -> CategoryMatch {
    let has_any = |terms: &[&str]| terms.iter().any(|term| haystack.contains(term));
    if has_any(&["神社", "shrine", "torii", "鳥居"]) {
        return category("Shinto shrine", &[("amenity", "place_of_worship"), ("religion", "shinto")], 12.0);
    }
    if has_any(&["寺", "temple", "buddhist"]) {
        return category("Buddhist temple", &[("amenity", "place_of_worship"), ("religion", "buddhist")], 12.0);
    }
    if has_any(&["church", "cathedral", "église", "kirche"]) {
        return category("Church", &[("amenity", "place_of_worship"), ("religion", "christian")], 14.0);
    }
    if has_any(&["bakery", "boulangerie", "パン", "bäckerei", "patisserie"]) {
        return category("Bakery", &[("shop", "bakery")], 8.0);
    }
    if has_any(&["cafe", "coffee", "カフェ", "珈琲", "喫茶"]) {
        return category("Cafe / Coffee shop", &[("amenity", "cafe")], 8.0);
    }
    if has_any(&["restaurant", "ramen", "ラーメン", "食堂", "居酒屋", "izakaya", "bistro", "sushi", "food"]) {
        return category("Restaurant", &[("amenity", "restaurant")], 9.0);
    }
    if has_any(&["7-eleven", "lawson", "familymart", "コンビニ", "convenience", "mart"]) {
        return category("Convenience store", &[("shop", "convenience")], 9.0);
    }
    if has_any(&["pharmacy", "drug", "薬局", "pharmacie", "apotheke"]) {
        return category("Pharmacy", &[("amenity", "pharmacy")], 8.0);
    }
    if has_any(&["bus", "バス", "stop", "station", "駅"]) {
        return category("Transit / Bus stop", &[("highway", "bus_stop"), ("public_transport", "platform")], 4.5);
    }
    if has_any(&["post", "郵便", "mail"]) {
        return category("Post box / Post office", &[("amenity", "post_box")], 3.0);
    }
    if has_any(&["vending", "自販機", "drink"]) {
        return category("Vending machine", &[("amenity", "vending_machine")], 3.0);
    }
    if has_any(&["toilet", "wc", "restroom", "トイレ"]) {
        return category("Public toilets", &[("amenity", "toilets")], 6.0);
    }
    if has_any(&["bench", "ベンチ", "seat"]) {
        return category("Bench", &[("amenity", "bench")], 3.0);
    }
    if has_any(&["登山", "trail", "guidepost", "hiking", "sign", "signage", "看板", "案内"]) {
        return category("Trail / Street guidepost", &[("tourism", "information"), ("information", "guidepost")], 4.0);
    }
    if has_any(&["mountain", "peak", "forest", "valley", "cliff", "waterfall", "panorama", "展望"]) {
        return category("Scenic viewpoint / natural feature", &[("tourism", "viewpoint")], 6.0);
    }
    if has_any(&["park", "garden", "公園", "tree", "plant"]) {
        return if is_on_trail {
            category("Trail waypoint", &[("highway", "path"), ("tourism", "information")], 8.0)
        } else {
            category("Park / green area", &[("leisure", "park")], 8.0)
        };
    }
    if has_any(&["bridge", "橋"]) {
        return category("Bridge", &[("man_made", "bridge")], 8.0);
    }
    if has_any(&["store", "shop", "retail", "boutique", "building", "facade", "house"]) {
        return category("Street shop / building", &[("building", "yes")], 10.0);
    }
    if is_on_trail {
        category("Trail feature", &[("tourism", "information"), ("hiking", "yes")], 6.0)
    } else {
        category("Street feature", &[("note", "Needs OSM category tag")], 6.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_languages_by_script_and_words() {
        assert_eq!(detect_primary_language("カフェ・ド・パリ"), "ja");
        assert_eq!(detect_primary_language("駅前神社"), "ja");
        assert_eq!(detect_primary_language("北京饭店"), "zh");
        assert_eq!(detect_primary_language("서울역"), "ko");
        assert_eq!(detect_primary_language("Москва"), "ru");
        assert_eq!(detect_primary_language("Boulangerie du coin"), "fr");
        assert_eq!(detect_primary_language("Bäckerei Schmidt"), "de");
        assert_eq!(detect_primary_language("Farmacia central"), "es");
        assert_eq!(detect_primary_language("Corner Cafe"), "en");
        assert_eq!(detect_primary_language("  "), "en");
    }

    #[test]
    fn bilingual_sign_gives_local_and_english_names() {
        let lines = vec!["高尾山口駅".to_string(), "Takaosanguchi Station".to_string(), "12:30".to_string()];
        let preferences = LanguagePreferences { primary_language: "en".into(), secondary_language: "fr".into() };
        let tags = extract_multilingual_name_tags(&lines, "ja", Some("ja"), &preferences);
        assert_eq!(tags.get("name").unwrap(), "高尾山口駅");
        assert_eq!(tags.get("name:ja").unwrap(), "高尾山口駅");
        assert_eq!(tags.get("name:en").unwrap(), "Takaosanguchi Station");
        assert!(!tags.contains_key("name:fr"));
    }

    #[test]
    fn english_only_sign_keeps_english() {
        let tags = extract_multilingual_name_tags(&["Corner Cafe".into()], "en", None, &LanguagePreferences::default());
        assert_eq!(tags.get("name").unwrap(), "Corner Cafe");
        assert_eq!(tags.get("name:en").unwrap(), "Corner Cafe");
    }

    #[test]
    fn distance_scales_with_text_size_and_scene() {
        assert_eq!(estimate_distance_meters(8.0, Some(0.15), &[], false).0, 3.5);
        assert_eq!(estimate_distance_meters(8.0, Some(0.01), &[], false).0, 15.0);
        let (with_street, reasoning) = estimate_distance_meters(8.0, None, &["Street".into()], false);
        assert_eq!(with_street, 12.5);
        assert!(reasoning.contains("street/road foreground"));
        assert_eq!(estimate_distance_meters(6.0, None, &[], false).1, "Category baseline estimate (~6.0m)");
    }

    #[test]
    fn infers_a_cafe_from_the_sign_and_note() {
        let signals = CaptureSignals {
            text_lines: vec!["Blue Bottle Coffee".into()],
            user_hint: Some("coffee shop with espresso".into()),
            heading_degrees: Some(90.0),
            ..CaptureSignals::default()
        };
        let result = infer_from_signals(&signals);
        assert_eq!(result.tags.get("amenity").unwrap(), "cafe");
        assert_eq!(result.tags.get("name").unwrap(), "Blue Bottle Coffee");
        assert_eq!(result.tags.get("source").unwrap(), "survey");
        assert!(!result.tags.contains_key("direction"));
        assert_eq!(result.summary, "Cafe / Coffee shop — Blue Bottle Coffee");
        assert!(result.tag_candidates.get("amenity=cafe").copied().unwrap() >= 0.85);
        assert_eq!(result.ai_source, AiSource::OfflineHeuristics);
    }

    #[test]
    fn preset_bench_records_its_direction() {
        let signals = CaptureSignals {
            preset_id: Some("bench".into()),
            heading_degrees: Some(271.6),
            is_on_trail: true,
            ..CaptureSignals::default()
        };
        let result = infer_from_signals(&signals);
        assert_eq!(result.tags.get("amenity").unwrap(), "bench");
        assert_eq!(result.tags.get("direction").unwrap(), "272");
        assert_eq!(result.ai_source, AiSource::Manual);
        assert_eq!(result.estimated_offset_meters, 3.0);
    }

    #[test]
    fn shrine_in_japanese() {
        let signals = CaptureSignals { text_lines: vec!["八坂神社".into()], ..CaptureSignals::default() };
        let result = infer_from_signals(&signals);
        assert_eq!(result.tags.get("religion").unwrap(), "shinto");
        assert_eq!(result.detected_language, "ja");
        assert_eq!(result.tags.get("name:ja").unwrap(), "八坂神社");
    }
}
