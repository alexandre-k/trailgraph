//! The OpenStreetMap tag catalog behind Edge Mapper's tag selector: 150 real OSM tags with
//! search keywords (several languages), the complete `highway` / `surface` / `smoothness` /
//! `sac_scale` / `trail_visibility` pickers for tracks, and the probability ranker that orders
//! the catalog for one record.
//!
//! Port of edge-mapper's `data/osm_tag_catalog.dart`; the constant data is
//! `data/tag_catalog.json`, converted from the Dart literals unchanged.

use super::models::OsmRecord;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmTagEntry {
    pub key: String,
    pub value: String,
    pub label: String,
    pub category: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub typical_distance_meters: f64,
    #[serde(default)]
    pub description: String,
    /// The value is an example: the mapper types the real one (`opening_hours`, `cuisine`, …).
    #[serde(default)]
    pub requires_custom_value: bool,
    #[serde(default)]
    pub suggested_values: Vec<String>,
}

impl OsmTagEntry {
    pub fn tag_string(&self) -> String {
        format!("{}={}", self.key, self.value)
    }
}

#[derive(Debug, Deserialize)]
pub struct TagCatalog {
    pub categories: Vec<String>,
    pub highway_values: Vec<(String, String)>,
    pub surface_values: Vec<(String, String)>,
    pub smoothness_values: Vec<(String, String)>,
    pub sac_scale_values: Vec<(String, String)>,
    pub trail_visibility_values: Vec<(String, String)>,
    pub entries: Vec<OsmTagEntry>,
    /// A record that has `key=value` makes these tags likelier.
    pub co_occurrence_boosts: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    known_keys: HashSet<String>,
    #[serde(skip)]
    known_tag_pairs: HashSet<String>,
}

impl TagCatalog {
    /// Every key of the catalog plus the track keys.
    pub fn is_known_key(&self, key: &str) -> bool {
        self.known_keys.contains(key)
    }

    /// `key=value` pairs the catalog documents (example values of custom-value entries excluded).
    pub fn is_known_tag_pair(&self, pair: &str) -> bool {
        self.known_tag_pairs.contains(pair)
    }
}

pub fn catalog() -> &'static TagCatalog {
    static CATALOG: OnceLock<TagCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut catalog: TagCatalog =
            serde_json::from_str(include_str!("data/tag_catalog.json")).expect("edge_mapper/data/tag_catalog.json is valid");
        let mut known_keys: HashSet<String> = catalog.entries.iter().map(|entry| entry.key.clone()).collect();
        for key in ["highway", "surface", "smoothness", "sac_scale", "trail_visibility"] {
            known_keys.insert(key.to_string());
        }
        let mut known_tag_pairs: HashSet<String> = catalog
            .entries
            .iter()
            .filter(|entry| !entry.requires_custom_value && !entry.value.is_empty())
            .map(OsmTagEntry::tag_string)
            .collect();
        for (key, values) in [
            ("highway", &catalog.highway_values),
            ("surface", &catalog.surface_values),
            ("smoothness", &catalog.smoothness_values),
            ("sac_scale", &catalog.sac_scale_values),
            ("trail_visibility", &catalog.trail_visibility_values),
        ] {
            for (value, _) in values {
                known_tag_pairs.insert(format!("{key}={value}"));
            }
        }
        catalog.known_keys = known_keys;
        catalog.known_tag_pairs = known_tag_pairs;
        catalog
    })
}

/// One catalog tag with its probability of matching a record.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RankedOsmTag {
    pub entry: OsmTagEntry,
    /// 0.05–0.99.
    pub probability: f64,
    pub probability_percent: u32,
    pub match_reason: String,
}

const TRAIL_CONTEXT_VALUES: [&str; 6] = ["viewpoint", "bench", "drinking_water", "shelter", "steps", "trailhead"];

/// Rank every catalog tag (optionally one `category`, or `All`, and those matching every word
/// of `query`) by how likely it fits `record`: its AI candidates, tags already on it, tags
/// that usually go with its tags, keywords in its summary / notes / labels, and the trail or
/// street context.
pub fn rank_for_record(record: &OsmRecord, query: Option<&str>, category: &str) -> Vec<RankedOsmTag> {
    let catalog = catalog();
    let normalized_query = query.map(|text| text.trim().to_lowercase()).unwrap_or_default();
    let query_tokens: Vec<&str> = normalized_query.split_whitespace().collect();
    let haystack = record_haystack(record);
    let is_on_trail = record.trail_id.is_some();
    let primary_category = record.primary_category_tag();

    let mut co_boosted: HashSet<&str> = HashSet::new();
    for (key, value) in &record.tags {
        if let Some(boosts) = catalog.co_occurrence_boosts.get(&format!("{key}={value}")) {
            co_boosted.extend(boosts.iter().map(String::as_str));
        }
    }

    let mut ranked = Vec::new();
    for entry in &catalog.entries {
        if category != "All" && entry.category != category {
            continue;
        }
        if !query_tokens.is_empty() {
            let searchable = format!(
                "{} {} {} {} {} {}",
                entry.key,
                entry.value,
                entry.label,
                entry.category,
                entry.description,
                entry.keywords.join(" ")
            )
            .to_lowercase();
            if !query_tokens.iter().all(|token| searchable.contains(token)) {
                continue;
            }
        }

        let tag_string = entry.tag_string();
        let mut score = 0.08_f64;
        let mut reasons: Vec<String> = Vec::new();

        let direct_candidate = record
            .tag_candidates
            .get(&tag_string)
            .or_else(|| record.tag_candidates.get(&format!("{}=*", entry.key)));
        if let Some(candidate) = direct_candidate {
            score = score.max(*candidate);
            reasons.push("Visual AI match".into());
        }
        if !entry.value.is_empty() && record.tags.get(&entry.key) == Some(&entry.value) {
            score = score.max(0.72);
            reasons.push("Already on record".into());
        }
        if co_boosted.contains(tag_string.as_str()) {
            score += 0.42;
            reasons.push(format!("Pairs with {primary_category}"));
        }
        let keyword_hits = entry
            .keywords
            .iter()
            .filter(|keyword| keyword.chars().count() >= 2 && haystack.contains(&keyword.to_lowercase()))
            .count();
        if keyword_hits > 0 {
            score += (0.28 + (keyword_hits - 1) as f64 * 0.14).clamp(0.0, 0.62);
            reasons.push("Matches picture cues".into());
        }
        if entry.value.chars().count() >= 3 && haystack.contains(&entry.value.replace('_', " ")) {
            score += 0.25;
            if !reasons.iter().any(|reason| reason == "Matches picture cues") {
                reasons.push("Matches description".into());
            }
        }
        if is_on_trail {
            if entry.category == "Nature"
                || entry.category == "Surface"
                || entry.key == "information"
                || entry.key == "hiking"
                || TRAIL_CONTEXT_VALUES.contains(&entry.value.as_str())
            {
                score += 0.12;
                if reasons.is_empty() {
                    reasons.push("Common along trails".into());
                }
            }
        } else if matches!(entry.category.as_str(), "Shop" | "Amenity" | "Accessibility") {
            score += 0.05;
        }
        if !normalized_query.is_empty()
            && (entry.value.to_lowercase() == normalized_query
                || entry.key.to_lowercase() == normalized_query
                || entry.label.to_lowercase().starts_with(&normalized_query))
        {
            score += 0.18;
        }

        let probability = score.clamp(0.05, 0.99);
        ranked.push(RankedOsmTag {
            entry: entry.clone(),
            probability,
            probability_percent: ((probability * 100.0).round() as u32).clamp(1, 99),
            match_reason: reasons.into_iter().next().unwrap_or_else(|| entry.category.clone()),
        });
    }
    ranked.sort_by(|left, right| {
        right
            .probability
            .partial_cmp(&left.probability)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.entry.label.cmp(&right.entry.label))
    });
    ranked
}

fn record_haystack(record: &OsmRecord) -> String {
    let mut parts: Vec<&str> = vec![record.summary.as_str(), record.notes.as_str()];
    parts.extend(record.detected_labels.iter().map(String::as_str));
    parts.extend(record.tags.keys().map(String::as_str));
    parts.extend(record.tags.values().map(String::as_str));
    parts.join(" ").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edge_mapper::models::{AiSource, RecordStatus};

    fn record(tags: &[(&str, &str)], summary: &str, trail_id: Option<&str>) -> OsmRecord {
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
            heading_degrees: None,
            extrapolated_latitude: None,
            extrapolated_longitude: None,
            estimated_offset_meters: 6.0,
            distance_reasoning: String::new(),
            osm_type: "node".into(),
            summary: summary.into(),
            detected_language: "en".into(),
            tags: tags.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
            detected_labels: Vec::new(),
            tag_candidates: BTreeMap::new(),
            ai_source: AiSource::Manual,
            status: RecordStatus::DraftOffline,
            trail_id: trail_id.map(str::to_string),
            notes: String::new(),
            osm_element: None,
        }
    }

    #[test]
    fn catalog_loads_every_entry() {
        let catalog = catalog();
        assert_eq!(catalog.entries.len(), 150);
        assert!(catalog.is_known_key("amenity"));
        assert!(catalog.is_known_key("sac_scale"));
        assert!(catalog.is_known_tag_pair("amenity=cafe"));
        assert!(catalog.is_known_tag_pair("surface=compacted"));
        assert!(!catalog.is_known_tag_pair("opening_hours=Mo-Su 09:00-18:00"));
    }

    #[test]
    fn cafe_cues_rank_cafe_first_and_pairs_follow() {
        let ranked = rank_for_record(&record(&[], "Small coffee place with espresso", None), None, "All");
        assert_eq!(ranked[0].entry.tag_string(), "amenity=cafe");
        assert_eq!(ranked[0].match_reason, "Matches picture cues");

        let with_cafe = rank_for_record(&record(&[("amenity", "cafe")], "", None), None, "All");
        let outdoor_seating = with_cafe.iter().find(|tag| tag.entry.tag_string() == "outdoor_seating=yes").unwrap();
        assert!(outdoor_seating.match_reason.starts_with("Pairs with amenity=cafe"));
    }

    #[test]
    fn query_filters_and_category_filters() {
        let ranked = rank_for_record(&record(&[], "", None), Some("bench"), "All");
        assert!(!ranked.is_empty());
        assert!(ranked.iter().all(|tag| {
            let text = format!("{} {} {} {}", tag.entry.key, tag.entry.value, tag.entry.label, tag.entry.keywords.join(" ")).to_lowercase();
            text.contains("bench") || tag.entry.description.to_lowercase().contains("bench") || tag.entry.category.to_lowercase().contains("bench")
        }));
        let shops = rank_for_record(&record(&[], "", None), None, "Shop");
        assert!(shops.iter().all(|tag| tag.entry.category == "Shop"));
    }

    #[test]
    fn trail_context_raises_nature_tags() {
        let street = rank_for_record(&record(&[], "", None), None, "All");
        let trail = rank_for_record(&record(&[], "", Some("trail-1")), None, "All");
        let viewpoint = |ranked: &[RankedOsmTag]| {
            ranked.iter().find(|tag| tag.entry.tag_string() == "tourism=viewpoint").unwrap().probability
        };
        assert!(viewpoint(&trail) > viewpoint(&street));
    }
}
