//! OpenStreetMap tagging discipline for Edge Mapper records: the documented-key registry,
//! deprecated-tag notices and automatic modernization, repair of tags a VLM tends to invent
//! (`fitness_equipment=monkey_bars` → `fitness_station=horizontal_ladder`), closed
//! vocabularies (`access=public` → `yes`), `day_off` folded into `opening_hours` with the
//! days before the hours, `source=survey` (never `GPS` or an app name), local-only capture
//! metadata kept off OSM, and OSM Wiki links.
//!
//! Port of edge-mapper's `data/osm_tag_standards.dart`; its constant sets and maps are
//! `data/tag_standards.json`, converted from the Dart literals unchanged.

use super::models::TagMap;
use super::tag_catalog::catalog;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

pub const OSM_WIKI_BASE_URL: &str = "https://wiki.openstreetmap.org/wiki";
const OSM_WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

#[derive(Debug, Deserialize)]
struct StandardsData {
    primary_feature_keys: HashSet<String>,
    valid_fitness_station_values: HashSet<String>,
    fitness_station_value_aliases: HashMap<String, String>,
    valid_playground_values: HashSet<String>,
    playground_value_aliases: HashMap<String, String>,
    hallucinated_fitness_keys: HashSet<String>,
    hallucinated_playground_keys: HashSet<String>,
    documented_osm_keys: HashSet<String>,
    valid_addr_subkeys: HashSet<String>,
    documented_osm_key_prefixes: Vec<String>,
    language_namespaced_prefixes: Vec<String>,
    controlled_secondary_keys: HashSet<String>,
    strict_key_valid_values: HashMap<String, HashSet<String>>,
    strict_key_value_aliases: HashMap<String, HashMap<String, String>>,
    placeholder_hallucination_values: HashSet<String>,
    disallow_none_value_keys: HashSet<String>,
    day_off_keys: HashSet<String>,
    opening_hours_aliases: HashSet<String>,
    yes_no_keys: HashSet<String>,
    deprecated_pair_replacements: HashMap<String, BTreeMap<String, String>>,
}

fn standards() -> &'static StandardsData {
    static STANDARDS: OnceLock<StandardsData> = OnceLock::new();
    STANDARDS.get_or_init(|| {
        serde_json::from_str(include_str!("data/tag_standards.json")).expect("edge_mapper/data/tag_standards.json is valid")
    })
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid built-in pattern")
}

fn case_insensitive(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("valid built-in pattern")
}

macro_rules! cached_regex {
    ($builder:expr) => {{
        static PATTERN: OnceLock<Regex> = OnceLock::new();
        PATTERN.get_or_init(|| $builder)
    }};
}

/// A tag that should not reach OSM as it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeprecatedTagNotice {
    pub key: String,
    pub value: String,
    pub reason: String,
    pub replacement_summary: String,
    pub can_auto_fix: bool,
    pub wiki_url: String,
    pub is_invalid_tag: bool,
}

fn notice(key: &str, value: &str, reason: String, replacement_summary: String, can_auto_fix: bool, wiki_url: String) -> DeprecatedTagNotice {
    DeprecatedTagNotice {
        key: key.into(),
        value: value.into(),
        reason,
        replacement_summary,
        can_auto_fix,
        wiki_url,
        is_invalid_tag: false,
    }
}

fn invalid_notice(key: &str, value: &str, reason: String, replacement_summary: String, can_auto_fix: bool, wiki_url: String) -> DeprecatedTagNotice {
    DeprecatedTagNotice {
        is_invalid_tag: true,
        ..notice(key, value, reason, replacement_summary, can_auto_fix, wiki_url)
    }
}

/// True for a primary feature key (`amenity`, `shop`, …) with documented `Tag:key=value` pages.
pub fn is_primary_feature_key(key: &str) -> bool {
    standards().primary_feature_keys.contains(&key.trim().to_lowercase())
}

fn underscore_spaces(text: &str) -> String {
    cached_regex!(regex(r"\s+")).replace_all(text, "_").into_owned()
}

/// A documented `fitness_station=*` value for `raw` (aliases such as `monkey_bars` mapped), or `None`.
pub fn normalize_fitness_station_value(raw: &str) -> Option<String> {
    let normalized = underscore_spaces(&raw.trim().to_lowercase());
    if normalized.is_empty() {
        return None;
    }
    let data = standards();
    let aliased = data.fitness_station_value_aliases.get(&normalized).cloned().unwrap_or(normalized);
    data.valid_fitness_station_values.contains(&aliased).then_some(aliased)
}

/// A documented `playground=*` value for `raw`, or `None`.
pub fn normalize_playground_value(raw: &str) -> Option<String> {
    let normalized = underscore_spaces(&raw.trim().to_lowercase());
    if normalized.is_empty() {
        return None;
    }
    let data = standards();
    let aliased = data.playground_value_aliases.get(&normalized).cloned().unwrap_or(normalized);
    data.valid_playground_values.contains(&aliased).then_some(aliased)
}

/// True for a documented OSM key: the curated registry, the catalog, a language-suffixed name
/// key (`name:ja`), a valid `addr:*` key or a documented namespace (`payment:*`, `diet:*`, …).
pub fn is_known_osm_key(key: &str) -> bool {
    let clean = key.trim();
    if clean.is_empty() || !cached_regex!(regex(r"^[a-zA-Z][a-zA-Z0-9_:-]{0,127}$")).is_match(clean) {
        return false;
    }
    let lower = clean.to_lowercase();
    let data = standards();
    if data.documented_osm_keys.contains(&lower) || catalog().is_known_key(&lower) {
        return true;
    }
    let language_code = cached_regex!(regex(r"^[a-z]{2,3}(?:[-_][A-Za-z0-9]{2,8})*$"));
    for prefix in &data.language_namespaced_prefixes {
        if lower.starts_with(prefix.as_str()) && language_code.is_match(&clean[prefix.len()..]) {
            return true;
        }
    }
    if let Some(subkey) = lower.strip_prefix("addr:") {
        return data.valid_addr_subkeys.contains(subkey);
    }
    for prefix in &data.documented_osm_key_prefixes {
        if lower.starts_with(prefix.as_str()) {
            let subkey = &clean[prefix.len()..];
            if subkey.is_empty() {
                return false;
            }
            if prefix == "currency:" {
                return cached_regex!(regex(r"^(?:[A-Z]{3}|[a-z]{3})$")).is_match(subkey);
            }
            return cached_regex!(regex(r"^[a-z0-9][a-z0-9_:-]{0,60}$")).is_match(&subkey.to_lowercase());
        }
    }
    false
}

/// True for an uncertainty placeholder (`unknown`, `N/A`, `not_visible`, or `none` on keys
/// where it is never a value) rather than real data.
pub fn is_placeholder_hallucination_value(value: &str, key: Option<&str>) -> bool {
    let lower = value.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    let data = standards();
    if data.placeholder_hallucination_values.contains(&lower) {
        return true;
    }
    if lower == "none" {
        if let Some(key) = key {
            let key_lower = key.trim().to_lowercase();
            if data.disallow_none_value_keys.contains(&key_lower) || key_lower.starts_with("name:") {
                return true;
            }
        }
    }
    false
}

/// True when `key` takes values from a documented vocabulary.
pub fn is_controlled_vocabulary_key(key: &str) -> bool {
    let lower = key.trim().to_lowercase();
    let data = standards();
    data.primary_feature_keys.contains(&lower) || data.controlled_secondary_keys.contains(&lower)
}

/// For a key with a closed vocabulary: the documented value (aliases mapped), or `None` when
/// `value` is made up. Other keys return `value` trimmed.
pub fn normalize_strict_vocabulary_value(key: &str, value: &str) -> Option<String> {
    let key_lower = key.trim().to_lowercase();
    let data = standards();
    let Some(valid_values) = data.strict_key_valid_values.get(&key_lower) else {
        return Some(value.trim().to_string());
    };
    let normalized = underscore_spaces(&value.trim().to_lowercase());
    if normalized.is_empty() {
        return None;
    }
    if key_lower == "source" {
        let clean_source = normalize_source_value(value);
        let tokens: Vec<String> = clean_source
            .split(';')
            .map(|token| token.trim().to_lowercase())
            .filter(|token| !token.is_empty())
            .collect();
        if tokens.is_empty() {
            return None;
        }
        return tokens.iter().all(|token| valid_values.contains(token)).then_some(clean_source);
    }
    let aliases = data.strict_key_value_aliases.get(&key_lower);
    let trimmed_lower = value.trim().to_lowercase();
    let aliased = aliases
        .and_then(|aliases| aliases.get(&normalized).or_else(|| aliases.get(&trimmed_lower)))
        .cloned()
        .unwrap_or(normalized);
    if valid_values.contains(&aliased) {
        return Some(aliased);
    }
    valid_values.contains(&trimmed_lower).then_some(trimmed_lower)
}

/// True when an `opening_hours` value reads as prose (`daily`, `except`, `weekdays`, …)
/// rather than OSM `opening_hours` syntax.
pub fn is_likely_prose_opening_hours(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_lowercase();
    if lower == "24/7" || lower == "unknown" {
        return lower == "unknown";
    }
    cached_regex!(case_insensitive(
        r"\b(daily|everyday|every\s+day|usually|normally|typically|approximately|around|varies|variable|seasonal|check\s+website|see\s+website|open\s+from|except|morning|afternoon|evening|weekdays|weekends)\b"
    ))
    .is_match(trimmed)
}

/// True when `key=value` is verified offline: the catalog, a documented vocabulary, or
/// `yes`/`no`/`limited`/`designated` on a known key.
pub fn is_known_verified_tag_pair(key: &str, value: &str) -> bool {
    let key_lower = key.trim().to_lowercase();
    let value_lower = value.trim().to_lowercase();
    if key_lower.is_empty() || value_lower.is_empty() {
        return false;
    }
    let data = standards();
    if key_lower == "source" {
        if is_legacy_or_invalid_source(value) {
            return false;
        }
        let valid_sources = &data.strict_key_valid_values["source"];
        let tokens: Vec<String> = value
            .split(';')
            .map(|token| token.trim().to_lowercase())
            .filter(|token| !token.is_empty())
            .collect();
        return !tokens.is_empty() && tokens.iter().all(|token| valid_sources.contains(token));
    }
    if catalog().is_known_tag_pair(&format!("{key_lower}={value_lower}")) {
        return true;
    }
    if key_lower == "fitness_station" {
        return data.valid_fitness_station_values.contains(&value_lower);
    }
    if key_lower == "playground" {
        return data.valid_playground_values.contains(&value_lower);
    }
    if let Some(valid_values) = data.strict_key_valid_values.get(&key_lower) {
        return valid_values.contains(&value_lower);
    }
    if matches!(value_lower.as_str(), "yes" | "no" | "limited" | "designated") {
        return is_known_osm_key(&key_lower);
    }
    false
}

/// The `source` of every field capture: `survey` (OSM Wiki `Tag:source=survey`).
pub fn recommended_source() -> &'static str {
    "survey"
}

/// True when `source` carries the app's own name (edge-mapper's old drafts did).
pub fn is_legacy_software_source(value: &str) -> bool {
    let lower = value.trim().to_lowercase();
    lower.starts_with("edge mapper") || lower.contains("edge_mapper") || lower.starts_with("trailgraph")
}

/// True when `source` has a `GPS` token, which is not an OSM source value.
pub fn has_invalid_source_gps(value: &str) -> bool {
    value.split(';').map(|token| token.trim().to_lowercase()).any(|token| token == "gps")
}

pub fn is_legacy_or_invalid_source(value: &str) -> bool {
    is_legacy_software_source(value) || has_invalid_source_gps(value)
}

/// `survey;GPS` → `survey`, `GPS` → `survey`, an app name → `survey`, duplicates removed.
pub fn normalize_source_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || is_legacy_software_source(trimmed) {
        return "survey".into();
    }
    let mut cleaned: Vec<&str> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for part in trimmed.split(';') {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        let lower = token.to_lowercase();
        if lower == "gps" || is_legacy_software_source(token) {
            continue;
        }
        if seen.insert(lower) {
            cleaned.push(token);
        }
    }
    if cleaned.is_empty() {
        "survey".into()
    } else {
        cleaned.join(";")
    }
}

/// True when the feature itself is a camera, where `camera:direction` is a real OSM tag.
pub fn is_camera_feature(tags: &TagMap) -> bool {
    tags.get("man_made").map(String::as_str) == Some("surveillance")
        || tags.get("highway").map(String::as_str) == Some("speed_camera")
        || tags.contains_key("surveillance:type")
}

/// True for capture telemetry or changeset-only metadata that is never published on elements.
pub fn is_local_only_tag(key: &str, all_tags: &TagMap) -> bool {
    let key = key.trim();
    key == "created_by" || (key == "camera:direction" && !is_camera_feature(all_tags))
}

/// `(publishable, local_only)`.
pub fn split_tags_for_display(tags: &TagMap) -> (TagMap, TagMap) {
    let mut publishable = TagMap::new();
    let mut local_only = TagMap::new();
    for (key, value) in tags {
        if is_local_only_tag(key, tags) {
            local_only.insert(key.clone(), value.clone());
        } else {
            publishable.insert(key.clone(), value.clone());
        }
    }
    (publishable, local_only)
}

fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The OSM Wiki page documenting `key` (and `value` for a primary feature key).
pub fn wiki_url_for_tag(key: &str, value: Option<&str>) -> String {
    let clean_key = key.trim();
    let clean_value = value.map(str::trim).unwrap_or("");
    if clean_key.is_empty() {
        return format!("{OSM_WIKI_BASE_URL}/Map_features");
    }
    for (prefix, page) in [
        ("name:", "Key:name"),
        ("addr:", "Key:addr"),
        ("payment:", "Key:payment"),
        ("currency:", "Key:currency"),
        ("contact:", "Key:contact"),
    ] {
        if clean_key.starts_with(prefix) {
            return format!("{OSM_WIKI_BASE_URL}/{page}");
        }
    }
    if standards().primary_feature_keys.contains(clean_key)
        && !clean_value.is_empty()
        && clean_value != "yes"
        && !clean_value.contains('*')
        && !clean_value.contains('<')
    {
        return format!("{OSM_WIKI_BASE_URL}/Tag:{}", encode_uri_component(&format!("{clean_key}={clean_value}")));
    }
    format!("{OSM_WIKI_BASE_URL}/Key:{}", encode_uri_component(clean_key))
}

fn normalize_yes_no(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "true" => "yes".into(),
        "false" => "no".into(),
        _ => raw.trim().to_string(),
    }
}

/// Notices for every deprecated, invented, placeholder or undocumented tag of `tags`.
pub fn find_deprecated_tags(tags: &TagMap) -> Vec<DeprecatedTagNotice> {
    let data = standards();
    let opening_hours_wiki = format!("{OSM_WIKI_BASE_URL}/Key:opening_hours");
    let key_wiki = |key: &str| format!("{OSM_WIKI_BASE_URL}/Key:{key}");
    let mut notices = Vec::new();
    for (raw_key, raw_value) in tags {
        let key = raw_key.trim();
        let value = raw_value.trim();
        if key.is_empty() || value.is_empty() {
            continue;
        }
        let key_lower = key.to_lowercase();
        let value_lower = value.to_lowercase();

        if key_lower != "note" && key_lower != "fixme" && is_placeholder_hallucination_value(value, Some(key)) {
            notices.push(invalid_notice(
                key,
                value,
                format!("\"{key}={value}\" looks like an AI placeholder value rather than real OpenStreetMap data."),
                format!("Remove placeholder tag \"{key}\""),
                true,
                wiki_url_for_tag(key, None),
            ));
            continue;
        }
        if data.day_off_keys.contains(&key_lower) {
            notices.push(notice(
                key,
                value,
                format!("\"{key}\" is deprecated on OpenStreetMap. Closed days belong inside \"opening_hours\" (which supports days before hours, e.g. Tu-Su 09:00-18:00 or Mo-Fr 09:00-18:00; We off)."),
                "Merge into opening_hours".into(),
                true,
                opening_hours_wiki.clone(),
            ));
            continue;
        }
        if data.opening_hours_aliases.contains(&key_lower) {
            notices.push(notice(
                key,
                value,
                format!("\"{key}\" is non-standard on OpenStreetMap; use \"opening_hours\"."),
                format!("opening_hours={value}"),
                true,
                opening_hours_wiki.clone(),
            ));
            continue;
        }
        if key_lower == "opening_hours" && is_likely_prose_opening_hours(value) {
            notices.push(invalid_notice(
                key,
                value,
                format!("\"opening_hours={value}\" looks like free-form text rather than valid OSM opening_hours syntax (e.g. Mo-Fr 09:00-18:00)."),
                "Edit to valid OSM opening_hours or remove".into(),
                false,
                opening_hours_wiki.clone(),
            ));
            continue;
        }
        if key_lower == "source" && is_legacy_or_invalid_source(value) {
            let target = normalize_source_value(value);
            let reason = if has_invalid_source_gps(value) {
                format!("\"GPS\" is not a valid OSM \"source\" value; use \"{target}\" instead.")
            } else {
                format!("OSM \"source\" should reflect the survey method (\"{target}\"), not the app name.")
            };
            notices.push(invalid_notice(key, value, reason, format!("source={target}"), true, key_wiki("source")));
            continue;
        }

        let renamed_key: Option<(&str, String)> = match key_lower.as_str() {
            "wifi" => Some((
                "internet_access",
                "\"wifi\" is deprecated on OpenStreetMap in favor of \"internet_access\".".into(),
            )),
            "phone_number" | "telephone" | "tel" => Some(("phone", format!("\"{key}\" is non-standard; OpenStreetMap uses \"phone\"."))),
            "email_address" => Some(("email", "\"email_address\" is non-standard; OpenStreetMap uses \"email\".".into())),
            "url" => Some((
                "website",
                "For POI official web pages, OpenStreetMap recommends \"website\" instead of \"url\".".into(),
            )),
            "zip" | "addr:zip" | "postal_code" => Some((
                "addr:postcode",
                "Use standard \"addr:postcode\" for POI postal codes on OpenStreetMap.".into(),
            )),
            "handicap" | "disabled" => Some(("wheelchair", format!("\"{key}\" is deprecated on OpenStreetMap; use \"wheelchair\"."))),
            "wood" => Some(("leaf_type", "\"wood=*\" is deprecated on OpenStreetMap; use \"leaf_type=*\".".into())),
            _ => None,
        };
        if let Some((target_key, reason)) = renamed_key {
            let replacement = match target_key {
                "internet_access" if value_lower == "free" => "internet_access=wlan + internet_access:fee=no".to_string(),
                "internet_access" => "internet_access=wlan".to_string(),
                "wheelchair" => format!("wheelchair={}", normalize_yes_no(value)),
                _ => format!("{target_key}={value}"),
            };
            notices.push(notice(key, value, reason, replacement, true, key_wiki(target_key)));
            continue;
        }

        let pair = format!("{key_lower}={value_lower}");
        if let Some(replacement) = data.deprecated_pair_replacements.get(&pair) {
            let summary = replacement.iter().map(|(replacement_key, replacement_value)| format!("{replacement_key}={replacement_value}")).collect::<Vec<_>>().join(" + ");
            notices.push(notice(
                key,
                value,
                format!("\"{key}={value}\" is deprecated on OpenStreetMap."),
                summary,
                true,
                wiki_url_for_tag(key, Some(value)),
            ));
            continue;
        }
        if pair == "amenity=public_building" {
            notices.push(notice(
                key,
                value,
                "\"amenity=public_building\" is deprecated; use a specific tag such as \"office=government\" or \"building=public\".".into(),
                "office=government or building=public".into(),
                false,
                wiki_url_for_tag(key, Some(value)),
            ));
            continue;
        }
        if pair == "surface=cobblestone" {
            notices.push(notice(
                key,
                value,
                "\"surface=cobblestone\" is deprecated on OpenStreetMap; prefer \"surface=sett\" (flat) or \"surface=unhewn_cobblestone\".".into(),
                "surface=sett".into(),
                true,
                key_wiki("surface"),
            ));
            continue;
        }
        if pair == "natural=land" {
            notices.push(notice(
                key,
                value,
                "\"natural=land\" is deprecated on OpenStreetMap.".into(),
                "Remove or use a specific natural/landuse tag".into(),
                false,
                format!("{OSM_WIKI_BASE_URL}/Deprecated_features"),
            ));
            continue;
        }
        if data.hallucinated_fitness_keys.contains(&key_lower) {
            let replacement = normalize_fitness_station_value(value)
                .map(|mapped| format!("fitness_station={mapped}"))
                .unwrap_or_else(|| format!("Remove non-existent tag \"{key}\""));
            notices.push(notice(
                key,
                value,
                format!("\"{key}\" does not exist on OpenStreetMap. Outdoor fitness equipment uses \"fitness_station=*\" (or \"playground=*\" on children playgrounds)."),
                replacement,
                true,
                key_wiki("fitness_station"),
            ));
            continue;
        }
        if data.hallucinated_playground_keys.contains(&key_lower) {
            let replacement = normalize_playground_value(value)
                .map(|mapped| format!("playground={mapped}"))
                .unwrap_or_else(|| format!("Remove non-existent tag \"{key}\""));
            notices.push(notice(
                key,
                value,
                format!("\"{key}\" does not exist on OpenStreetMap. Playground equipment uses \"playground=*\"."),
                replacement,
                true,
                key_wiki("playground"),
            ));
            continue;
        }
        if key_lower == "equipment" {
            let is_playground = tags.get("leisure").map(|leisure| leisure.trim().to_lowercase()) == Some("playground".into());
            let replacement = if is_playground {
                normalize_playground_value(value).map(|mapped| format!("playground={mapped}"))
            } else {
                normalize_fitness_station_value(value).map(|mapped| format!("fitness_station={mapped}"))
            }
            .unwrap_or_else(|| "Remove non-existent tag \"equipment\"".into());
            notices.push(notice(
                key,
                value,
                "\"equipment\" is not a valid OpenStreetMap feature key. Use \"fitness_station=*\" or \"playground=*\".".into(),
                replacement,
                true,
                key_wiki(if is_playground { "playground" } else { "fitness_station" }),
            ));
            continue;
        }
        if key_lower == "color" {
            notices.push(notice(
                key,
                value,
                "OpenStreetMap uses British spelling \"colour\" instead of \"color\".".into(),
                format!("colour={value}"),
                true,
                key_wiki("colour"),
            ));
            continue;
        }
        if key_lower == "fitness_station" || key_lower == "playground" {
            let (normalized, label) = if key_lower == "fitness_station" {
                (normalize_fitness_station_value(value), "fitness_station")
            } else {
                (normalize_playground_value(value), "playground")
            };
            match normalized {
                None => {
                    notices.push(invalid_notice(
                        key,
                        value,
                        if label == "fitness_station" {
                            format!("\"fitness_station={value}\" is not a documented OpenStreetMap fitness_station value.")
                        } else {
                            format!("\"playground={value}\" is not a documented OpenStreetMap playground equipment value.")
                        },
                        format!("Use a documented Key:{label} value or remove"),
                        false,
                        key_wiki(label),
                    ));
                    continue;
                }
                Some(normalized) if normalized != value_lower => {
                    notices.push(notice(
                        key,
                        value,
                        format!("OpenStreetMap Wiki documents \"{normalized}\" for {label} instead of \"{value}\"."),
                        format!("{label}={normalized}"),
                        true,
                        key_wiki(label),
                    ));
                    continue;
                }
                Some(_) => {}
            }
        }
        if data.strict_key_valid_values.contains_key(&key_lower) && key_lower != "source" {
            match normalize_strict_vocabulary_value(&key_lower, value) {
                None => {
                    notices.push(invalid_notice(
                        key,
                        value,
                        format!("\"{key}={value}\" is not a documented OpenStreetMap value for \"{key}\"."),
                        format!("Use a documented OSM value for \"{key}\" or remove"),
                        false,
                        wiki_url_for_tag(key, None),
                    ));
                    continue;
                }
                Some(normalized) if normalized != value_lower => {
                    notices.push(notice(
                        key,
                        value,
                        format!("OpenStreetMap uses \"{key}={normalized}\" instead of \"{key}={value}\"."),
                        format!("{key_lower}={normalized}"),
                        true,
                        wiki_url_for_tag(key, None),
                    ));
                    continue;
                }
                Some(_) => {}
            }
        }
        if !is_local_only_tag(key, tags) && !is_known_osm_key(key) {
            notices.push(invalid_notice(
                key,
                value,
                format!("\"{key}\" is not a recognized OpenStreetMap Wiki key and may not exist on OpenStreetMap."),
                format!("Verify on OSM Wiki or remove \"{key}\""),
                false,
                wiki_url_for_tag(key, None),
            ));
        }
    }
    notices
}

/// How strictly `modernize_tags` cleans.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModernizeOptions {
    /// Drop `camera:direction` on non-camera features and `created_by`.
    pub strip_local_only: bool,
    /// Drop every key that is not documented (for VLM output).
    pub drop_unknown_keys: bool,
}

/// Rewrite `raw_tags` to current OSM conventions: placeholders dropped, deprecated keys and
/// pairs replaced, invented fitness / playground keys repaired, closed vocabularies normalized,
/// `true`/`false` → `yes`/`no`, `source` → `survey`, and `day_off` folded into `opening_hours`.
pub fn modernize_tags(raw_tags: &TagMap, options: ModernizeOptions) -> TagMap {
    let data = standards();
    let mut result = TagMap::new();
    let mut collected_day_off_values: Vec<String> = Vec::new();
    let mut raw_opening_hours: Option<String> = None;
    let leisure_hint = raw_tags.get("leisure").map(|leisure| leisure.trim().to_lowercase()).unwrap_or_default();

    fn put_if_absent(result: &mut TagMap, key: &str, value: impl Into<String>) {
        result.entry(key.to_string()).or_insert_with(|| value.into());
    }

    for (raw_key, raw_value) in raw_tags {
        let key = raw_key.trim();
        let value = raw_value.trim();
        if key.is_empty() || value.is_empty() {
            continue;
        }
        let key_lower = key.to_lowercase();
        if options.strip_local_only && is_local_only_tag(key, raw_tags) {
            continue;
        }
        if key_lower == "created_by" {
            continue;
        }
        if key_lower != "note" && key_lower != "fixme" && is_placeholder_hallucination_value(value, Some(key)) {
            continue;
        }
        if data.day_off_keys.contains(&key_lower) {
            collected_day_off_values.push(value.to_string());
            continue;
        }
        if key_lower == "opening_hours" {
            raw_opening_hours = Some(value.to_string());
            continue;
        }
        if data.opening_hours_aliases.contains(&key_lower) {
            if raw_opening_hours.is_none() {
                raw_opening_hours = Some(value.to_string());
            }
            continue;
        }
        if key_lower == "source" {
            result.insert("source".into(), normalize_source_value(value));
            continue;
        }
        match key_lower.as_str() {
            "wifi" => {
                let value_lower = value.to_lowercase();
                if value_lower == "no" || value_lower == "false" {
                    put_if_absent(&mut result, "internet_access", "no");
                } else {
                    put_if_absent(&mut result, "internet_access", "wlan");
                    if value_lower == "free" {
                        put_if_absent(&mut result, "internet_access:fee", "no");
                    }
                }
                continue;
            }
            "phone_number" | "telephone" | "tel" => {
                put_if_absent(&mut result, "phone", value);
                continue;
            }
            "email_address" => {
                put_if_absent(&mut result, "email", value);
                continue;
            }
            "url" => {
                put_if_absent(&mut result, "website", value);
                continue;
            }
            "zip" | "addr:zip" | "postal_code" => {
                put_if_absent(&mut result, "addr:postcode", value);
                continue;
            }
            "handicap" | "disabled" => {
                put_if_absent(&mut result, "wheelchair", normalize_yes_no(value));
                continue;
            }
            "wood" => {
                put_if_absent(&mut result, "leaf_type", value);
                continue;
            }
            "color" => {
                put_if_absent(&mut result, "colour", value);
                continue;
            }
            "bench_material" | "structure_material" | "frame_material" => {
                put_if_absent(&mut result, "material", value);
                continue;
            }
            "building_type" => {
                put_if_absent(&mut result, "building", value);
                continue;
            }
            "parking_type" => {
                put_if_absent(&mut result, "parking", value);
                continue;
            }
            "shop_type" | "store_type" => {
                put_if_absent(&mut result, "shop", value);
                continue;
            }
            "food_type" | "cuisine_type" => {
                put_if_absent(&mut result, "cuisine", value);
                continue;
            }
            "lighting" => {
                let normalized = normalize_yes_no(value);
                if normalized == "yes" || normalized == "no" {
                    put_if_absent(&mut result, "lit", normalized);
                }
                continue;
            }
            "accessibility" => {
                let normalized = normalize_yes_no(value).to_lowercase();
                if matches!(normalized.as_str(), "yes" | "no" | "limited") {
                    put_if_absent(&mut result, "wheelchair", normalized);
                }
                continue;
            }
            _ => {}
        }
        if data.hallucinated_fitness_keys.contains(&key_lower) {
            if let Some(mapped) = normalize_fitness_station_value(value) {
                put_if_absent(&mut result, "fitness_station", mapped);
            }
            continue;
        }
        if data.hallucinated_playground_keys.contains(&key_lower) {
            if let Some(mapped) = normalize_playground_value(value) {
                put_if_absent(&mut result, "playground", mapped);
            }
            continue;
        }
        if key_lower == "equipment" {
            if leisure_hint == "playground" {
                if let Some(mapped) = normalize_playground_value(value) {
                    put_if_absent(&mut result, "playground", mapped);
                }
            } else if leisure_hint == "fitness_station" {
                if let Some(mapped) = normalize_fitness_station_value(value) {
                    put_if_absent(&mut result, "fitness_station", mapped);
                }
            }
            continue;
        }
        if key_lower == "fitness_station" || key_lower == "playground" {
            let mapped = if key_lower == "fitness_station" {
                normalize_fitness_station_value(value)
            } else {
                normalize_playground_value(value)
            };
            match mapped {
                Some(mapped) => {
                    result.insert(key_lower.clone(), mapped);
                }
                None if !options.drop_unknown_keys => {
                    result.insert(key.to_string(), value.to_string());
                }
                None => {}
            }
            continue;
        }
        let pair = format!("{key_lower}={}", value.to_lowercase());
        if pair == "surface=cobblestone" {
            result.insert("surface".into(), "sett".into());
            continue;
        }
        if let Some(replacement) = data.deprecated_pair_replacements.get(&pair) {
            for (replacement_key, replacement_value) in replacement {
                put_if_absent(&mut result, replacement_key, replacement_value.clone());
            }
            continue;
        }
        if data.strict_key_valid_values.contains_key(&key_lower) && key_lower != "source" {
            if key_lower == "internet_access" {
                let normalized = underscore_spaces(&value.to_lowercase());
                if normalized == "free" || normalized == "free_wifi" {
                    result.insert("internet_access".into(), "wlan".into());
                    put_if_absent(&mut result, "internet_access:fee", "no");
                    continue;
                }
            }
            match normalize_strict_vocabulary_value(&key_lower, value) {
                Some(mapped) => {
                    result.insert(key_lower.clone(), mapped);
                }
                None if !options.drop_unknown_keys => {
                    result.insert(key.to_string(), value.to_string());
                }
                None => {}
            }
            continue;
        }
        if options.drop_unknown_keys && !is_known_osm_key(key) {
            continue;
        }
        if data.yes_no_keys.contains(&key_lower)
            || key_lower.starts_with("payment:")
            || key_lower.starts_with("diet:")
            || key_lower.starts_with("recycling:")
        {
            result.insert(key.to_string(), normalize_yes_no(value));
            continue;
        }
        result.insert(key.to_string(), value.to_string());
    }

    if raw_opening_hours.is_some() || !collected_day_off_values.is_empty() {
        if let Some(merged) = merge_day_off_into_opening_hours(raw_opening_hours.as_deref(), &collected_day_off_values) {
            if !merged.trim().is_empty() && (!options.drop_unknown_keys || !is_likely_prose_opening_hours(&merged)) {
                result.insert("opening_hours".into(), merged);
            }
        }
    }
    result
}

/// `modernize_tags` for VLM output: local-only tags stripped and undocumented keys dropped,
/// so a model cannot put invented keys on a record.
pub fn sanitize_ai_tags(raw_tags: &TagMap) -> TagMap {
    modernize_tags(raw_tags, ModernizeOptions { strip_local_only: true, drop_unknown_keys: true })
}

/// The tags to publish: modernized, local-only tags stripped, keys and values cut to the OSM
/// API's 255 characters.
pub fn filter_publishable_tags(raw_tags: &TagMap) -> TagMap {
    modernize_tags(raw_tags, ModernizeOptions { strip_local_only: true, drop_unknown_keys: false })
        .into_iter()
        .filter_map(|(key, value)| {
            let key = key.trim().chars().take(255).collect::<String>();
            let value = value.trim().chars().take(255).collect::<String>();
            (!key.is_empty() && !value.is_empty()).then_some((key, value))
        })
        .collect()
}

/// Normalize `opening_hours` (2-letter weekdays, zero-padded 24 h times, clean dashes and
/// semicolons) and fold `day_off` values into it, the open days before the hours.
pub fn merge_day_off_into_opening_hours(opening_hours: Option<&str>, day_off_values: &[String]) -> Option<String> {
    let normalized_hours = opening_hours.filter(|hours| !hours.trim().is_empty()).map(normalize_opening_hours);
    if day_off_values.is_empty() {
        return normalized_hours;
    }
    let combined_off = day_off_values.join(", ").trim().to_string();
    if combined_off.is_empty() || is_no_day_off(&combined_off) {
        return normalized_hours;
    }
    let (off_days, off_public_holidays) = parse_off_days(&combined_off);
    if off_days.is_empty() && !off_public_holidays {
        return normalized_hours;
    }
    let off_clause = || {
        let mut parts = Vec::new();
        if !off_days.is_empty() {
            parts.push(format_weekday_set(&off_days));
        }
        if off_public_holidays {
            parts.push("PH".into());
        }
        format!("{} off", parts.join(","))
    };
    let Some(normalized_hours) = normalized_hours else {
        return Some(off_clause());
    };
    let all_days: BTreeSet<usize> = (0..7).collect();
    let open_days: BTreeSet<usize> = all_days.difference(&off_days).copied().collect();
    let with_open_days = |time_part: &str| {
        let base = if open_days.is_empty() {
            format!("{} off", format_weekday_set(&off_days))
        } else {
            format!("{} {time_part}", format_weekday_set(&open_days))
        };
        if off_public_holidays {
            format!("{base}; PH off")
        } else {
            base
        }
    };
    let bare_times = cached_regex!(regex(r"^\d{2}:\d{2}-\d{2}:\d{2}(?:\s*,\s*\d{2}:\d{2}-\d{2}:\d{2})*$"));
    if bare_times.is_match(&normalized_hours) {
        return Some(with_open_days(&normalized_hours));
    }
    let all_week = cached_regex!(regex(r"^Mo-Su\s+(\d{2}:\d{2}-\d{2}:\d{2}(?:\s*,\s*\d{2}:\d{2}-\d{2}:\d{2})*)$"));
    if let Some(captures) = all_week.captures(&normalized_hours) {
        return Some(with_open_days(&captures[1]));
    }
    let clause = off_clause();
    if normalized_hours.to_lowercase().contains(&clause.to_lowercase()) {
        return Some(normalized_hours);
    }
    Some(format!("{normalized_hours}; {clause}"))
}

/// `Mon-Fri 9:00–18:00` → `Mo-Fr 09:00-18:00`, and the like.
pub fn normalize_opening_hours(raw: &str) -> String {
    let mut text = raw.trim().to_string();
    if text.is_empty() {
        return text;
    }
    text = cached_regex!(regex(r"[–—−～〜]")).replace_all(&text, "-").into_owned();
    static DAY_REPLACEMENTS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let day_replacements = DAY_REPLACEMENTS.get_or_init(|| {
        [
            (r"\bmonday\b|\bmon\.?\b", "Mo"),
            (r"\btuesday\b|\btues?\.?\b", "Tu"),
            (r"\bwednesday\b|\bwed\.?\b", "We"),
            (r"\bthursday\b|\bthurs?\.?\b", "Th"),
            (r"\bfriday\b|\bfri\.?\b", "Fr"),
            (r"\bsaturday\b|\bsat\.?\b", "Sa"),
            (r"\bsunday\b|\bsun\.?\b", "Su"),
            (r"\bpublic\s+holidays?\b", "PH"),
            (r"\bclosed\b", "off"),
        ]
        .into_iter()
        .map(|(pattern, replacement)| (case_insensitive(pattern), replacement))
        .collect()
    });
    for (pattern, replacement) in day_replacements {
        text = pattern.replace_all(&text, *replacement).into_owned();
    }
    text = cached_regex!(case_insensitive(r"(\d{1,2}:\d{2})\s+to\s+(\d{1,2}:\d{2})"))
        .replace_all(&text, "$1-$2")
        .into_owned();
    text = zero_pad_single_digit_hours(&text);
    text = cached_regex!(regex(r"(\d{2}:\d{2})\s*-\s*(\d{2}:\d{2})")).replace_all(&text, "$1-$2").into_owned();
    text = cached_regex!(regex(r"\b(Mo|Tu|We|Th|Fr|Sa|Su)\s*-\s*(Mo|Tu|We|Th|Fr|Sa|Su)\b"))
        .replace_all(&text, "$1-$2")
        .into_owned();
    text = cached_regex!(regex(r"\s*;\s*")).replace_all(&text, "; ").into_owned();
    text = cached_regex!(regex(r"\s{2,}")).replace_all(&text, " ").into_owned();
    text.trim().to_string()
}

/// `9:00` → `09:00` where the hour is one digit not preceded by another digit.
fn zero_pad_single_digit_hours(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut output = String::with_capacity(text.len() + 4);
    for (index, character) in characters.iter().enumerate() {
        let starts_single_digit_hour = character.is_ascii_digit()
            && (index == 0 || !characters[index - 1].is_ascii_digit())
            && characters.get(index + 1) == Some(&':')
            && characters.get(index + 2).is_some_and(char::is_ascii_digit)
            && characters.get(index + 3).is_some_and(char::is_ascii_digit)
            && !characters.get(index + 4).is_some_and(char::is_ascii_digit);
        if starts_single_digit_hour {
            output.push('0');
        }
        output.push(*character);
    }
    output
}

fn is_no_day_off(raw: &str) -> bool {
    matches!(raw.trim().to_lowercase().as_str(), "none" | "no" | "n/a" | "なし" | "無休" | "年中無休")
}

fn parse_off_days(raw: &str) -> (BTreeSet<usize>, bool) {
    let mut days = BTreeSet::new();
    let normalized = normalize_opening_hours(raw);
    let public_holiday = cached_regex!(case_insensitive(r"\bPH\b|holiday|férié|feiertag|祝")).is_match(&normalized);
    let weekday_index = |code: &str| OSM_WEEKDAYS.iter().position(|day| *day == code);
    for captures in cached_regex!(regex(r"\b(Mo|Tu|We|Th|Fr|Sa|Su)-(Mo|Tu|We|Th|Fr|Sa|Su)\b")).captures_iter(&normalized) {
        if let (Some(start), Some(end)) = (weekday_index(&captures[1]), weekday_index(&captures[2])) {
            let mut current = start;
            for _ in 0..7 {
                days.insert(current);
                if current == end {
                    break;
                }
                current = (current + 1) % 7;
            }
        }
    }
    for captures in cached_regex!(regex(r"\b(Mo|Tu|We|Th|Fr|Sa|Su)\b")).captures_iter(&normalized) {
        if let Some(index) = weekday_index(&captures[1]) {
            days.insert(index);
        }
    }
    static OTHER_LANGUAGES: OnceLock<Vec<(Regex, usize)>> = OnceLock::new();
    let other_languages = OTHER_LANGUAGES.get_or_init(|| {
        [
            (r"\blundi\b|\bmontag\b|月", 0),
            (r"\bmardi\b|\bdienstag\b|火", 1),
            (r"\bmercredi\b|\bmittwoch\b|水", 2),
            (r"\bjeudi\b|\bdonnerstag\b|木", 3),
            (r"\bvendredi\b|\bfreitag\b|金", 4),
            (r"\bsamedi\b|\bsamstag\b|土", 5),
            (r"\bdimanche\b|\bsonntag\b|日", 6),
        ]
        .into_iter()
        .map(|(pattern, index)| (case_insensitive(pattern), index))
        .collect()
    });
    for (pattern, index) in other_languages {
        if pattern.is_match(raw) {
            days.insert(*index);
        }
    }
    (days, public_holiday)
}

/// Weekday indices (0 = Mo) in compact OSM syntax: `Mo`, `Mo,Tu`, `Tu-Su`, `Mo-We,Fr`.
pub fn format_weekday_set(indices: &BTreeSet<usize>) -> String {
    let sorted: Vec<usize> = indices.iter().copied().filter(|index| *index <= 6).collect();
    let Some(&first) = sorted.first() else {
        return String::new();
    };
    let mut segments = Vec::new();
    let flush = |start: usize, end: usize, segments: &mut Vec<String>| {
        if start == end {
            segments.push(OSM_WEEKDAYS[start].to_string());
        } else if end == start + 1 {
            segments.push(format!("{},{}", OSM_WEEKDAYS[start], OSM_WEEKDAYS[end]));
        } else {
            segments.push(format!("{}-{}", OSM_WEEKDAYS[start], OSM_WEEKDAYS[end]));
        }
    };
    let (mut start, mut previous) = (first, first);
    for &current in &sorted[1..] {
        if current == previous + 1 {
            previous = current;
        } else {
            flush(start, previous, &mut segments);
            start = current;
            previous = current;
        }
    }
    flush(start, previous, &mut segments);
    segments.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> TagMap {
        pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }

    #[test]
    fn opening_hours_normalization() {
        assert_eq!(normalize_opening_hours("Mon-Fri 9:00–18:00"), "Mo-Fr 09:00-18:00");
        assert_eq!(normalize_opening_hours("Monday - Friday 9:00 to 17:30 ;Sunday closed"), "Mo-Fr 09:00-17:30; Su off");
        assert_eq!(normalize_opening_hours("11:00-14:00, 17:00-21:00"), "11:00-14:00, 17:00-21:00");
    }

    #[test]
    fn day_off_folds_into_opening_hours() {
        let merged = modernize_tags(&tags(&[("opening_hours", "9:00-18:00"), ("day_off", "Monday")]), ModernizeOptions::default());
        assert_eq!(merged.get("opening_hours").unwrap(), "Tu-Su 09:00-18:00");
        assert!(!merged.contains_key("day_off"));

        let all_week = merge_day_off_into_opening_hours(Some("Mo-Su 10:00-20:00"), &["We, PH".into()]);
        assert_eq!(all_week.unwrap(), "Mo,Tu,Th-Su 10:00-20:00; PH off");

        let alone = merge_day_off_into_opening_hours(None, &["土日".into()]);
        assert_eq!(alone.unwrap(), "Sa,Su off");

        let complex = merge_day_off_into_opening_hours(Some("Mo-Fr 09:00-18:00; Sa 10:00-16:00"), &["Sunday".into()]);
        assert_eq!(complex.unwrap(), "Mo-Fr 09:00-18:00; Sa 10:00-16:00; Su off");

        assert_eq!(merge_day_off_into_opening_hours(Some("Mo-Fr 09:00-18:00"), &["年中無休".into()]).unwrap(), "Mo-Fr 09:00-18:00");
    }

    #[test]
    fn weekday_sets() {
        let set = |days: &[usize]| days.iter().copied().collect::<BTreeSet<usize>>();
        assert_eq!(format_weekday_set(&set(&[0])), "Mo");
        assert_eq!(format_weekday_set(&set(&[0, 1])), "Mo,Tu");
        assert_eq!(format_weekday_set(&set(&[1, 2, 3, 4, 5, 6])), "Tu-Su");
        assert_eq!(format_weekday_set(&set(&[0, 1, 2, 4])), "Mo-We,Fr");
    }

    #[test]
    fn invented_fitness_and_playground_keys_are_repaired() {
        let repaired = modernize_tags(
            &tags(&[("leisure", "fitness_station"), ("fitness_equipment", "monkey bars"), ("color", "green")]),
            ModernizeOptions::default(),
        );
        assert_eq!(repaired.get("fitness_station").unwrap(), "horizontal_ladder");
        assert_eq!(repaired.get("colour").unwrap(), "green");
        assert!(!repaired.contains_key("fitness_equipment"));
    }

    #[test]
    fn deprecated_pairs_and_keys_are_replaced() {
        let modern = modernize_tags(
            &tags(&[("amenity", "gym"), ("wifi", "free"), ("phone_number", "+81 3 1234"), ("surface", "cobblestone"), ("lit", "true")]),
            ModernizeOptions::default(),
        );
        assert_eq!(modern.get("leisure").unwrap(), "fitness_centre");
        assert!(!modern.contains_key("amenity"));
        assert_eq!(modern.get("internet_access").unwrap(), "wlan");
        assert_eq!(modern.get("internet_access:fee").unwrap(), "no");
        assert_eq!(modern.get("phone").unwrap(), "+81 3 1234");
        assert_eq!(modern.get("surface").unwrap(), "sett");
        assert_eq!(modern.get("lit").unwrap(), "yes");
    }

    #[test]
    fn closed_vocabularies_and_source() {
        assert_eq!(normalize_strict_vocabulary_value("access", "public").unwrap(), "yes");
        assert_eq!(normalize_strict_vocabulary_value("wheelchair", "accessible").unwrap(), "yes");
        assert!(normalize_strict_vocabulary_value("wheelchair", "sometimes on tuesdays").is_none());
        assert_eq!(normalize_source_value("survey;GPS"), "survey");
        assert_eq!(normalize_source_value("GPS"), "survey");
        assert_eq!(normalize_source_value("Edge Mapper 1.2"), "survey");
        let modern = modernize_tags(&tags(&[("source", "GPS"), ("access", "public")]), ModernizeOptions::default());
        assert_eq!(modern.get("source").unwrap(), "survey");
        assert_eq!(modern.get("access").unwrap(), "yes");
    }

    #[test]
    fn ai_sanitizing_drops_invented_keys_and_placeholders() {
        let sanitized = sanitize_ai_tags(&tags(&[
            ("amenity", "bench"),
            ("bench_vibe", "cozy"),
            ("name", "unknown"),
            ("camera:direction", "120"),
            ("backrest", "yes"),
        ]));
        assert_eq!(sanitized, tags(&[("amenity", "bench"), ("backrest", "yes")]));
    }

    #[test]
    fn local_only_tags_stay_off_osm() {
        let bench = tags(&[("amenity", "bench"), ("camera:direction", "90"), ("created_by", "x")]);
        let publishable = filter_publishable_tags(&bench);
        assert_eq!(publishable, tags(&[("amenity", "bench")]));
        let camera = tags(&[("man_made", "surveillance"), ("camera:direction", "90")]);
        assert_eq!(filter_publishable_tags(&camera).get("camera:direction").unwrap(), "90");
    }

    #[test]
    fn known_keys() {
        assert!(is_known_osm_key("amenity"));
        assert!(is_known_osm_key("name:ja"));
        assert!(is_known_osm_key("name:zh-Hant"));
        assert!(is_known_osm_key("addr:postcode"));
        assert!(is_known_osm_key("payment:credit_cards"));
        assert!(!is_known_osm_key("fitness_equipment"));
        assert!(!is_known_osm_key("addr:galaxy"));
        assert!(!is_known_osm_key("9lives"));
    }

    #[test]
    fn notices_explain_problems() {
        let notices = find_deprecated_tags(&tags(&[
            ("day_off", "Mo"),
            ("source", "GPS"),
            ("shop", "fish"),
            ("opening_hours", "daily except holidays"),
            ("fitness_equipment", "monkey_bars"),
            ("name", "N/A"),
        ]));
        let by_key = |key: &str| notices.iter().find(|notice| notice.key == key).unwrap();
        assert_eq!(by_key("day_off").replacement_summary, "Merge into opening_hours");
        assert_eq!(by_key("source").replacement_summary, "source=survey");
        assert_eq!(by_key("shop").replacement_summary, "shop=seafood");
        assert!(by_key("opening_hours").is_invalid_tag);
        assert_eq!(by_key("fitness_equipment").replacement_summary, "fitness_station=horizontal_ladder");
        assert!(by_key("name").is_invalid_tag);
    }

    #[test]
    fn wiki_links() {
        assert_eq!(wiki_url_for_tag("amenity", Some("cafe")), "https://wiki.openstreetmap.org/wiki/Tag:amenity%3Dcafe");
        assert_eq!(wiki_url_for_tag("name:ja", None), "https://wiki.openstreetmap.org/wiki/Key:name");
        assert_eq!(wiki_url_for_tag("wheelchair", Some("yes")), "https://wiki.openstreetmap.org/wiki/Key:wheelchair");
    }

    #[test]
    fn verified_pairs() {
        assert!(is_known_verified_tag_pair("amenity", "cafe"));
        assert!(is_known_verified_tag_pair("source", "survey"));
        assert!(!is_known_verified_tag_pair("source", "GPS"));
        assert!(is_known_verified_tag_pair("fitness_station", "horizontal_ladder"));
        assert!(is_known_verified_tag_pair("backrest", "yes"));
    }
}
