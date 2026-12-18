//! Pre-upload duplicate check: each record against the OSM elements around it (OSM API v0.6
//! `map.json`, then the Overpass mirrors) and against the other records of the same upload,
//! and a track against the highways it overlaps. A match carries the tag diff (new tags,
//! differing values, tags only upstream) so the mapper can add tags to the existing element
//! instead of creating a duplicate. Also lists the mapped places around a position.
//!
//! Port of edge-mapper's `services/osm_duplicate_service.dart`.

use super::models::{haversine_meters, has_valid_gps, primary_category_of, HikeTrail, OsmRecord, TagMap, UNNAMED_FEATURE};
use super::tag_standards::{is_legacy_or_invalid_source, is_local_only_tag, modernize_tags, ModernizeOptions};
use crate::osm::{form_url_encode, OsmHttpClient};
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

pub const DEFAULT_OSM_API_URL: &str = "https://api.openstreetmap.org";
pub const OVERPASS_ENDPOINTS: [&str; 2] = ["https://overpass-api.de/api/interpreter", "https://overpass.kumi.systems/api/interpreter"];
pub const DEFAULT_POI_SEARCH_RADIUS_METERS: f64 = 45.0;

/// Keys never suggested on their own as new data for an existing element.
const IGNORED_SUGGESTION_KEYS: [&str; 4] = ["source", "fixme", "camera:direction", "created_by"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NearbyOsmElement {
    /// `node` or `way`.
    #[serde(rename = "type")]
    pub element_type: String,
    pub id: i64,
    pub version: Option<i64>,
    /// The node, or a way's centroid.
    pub latitude: f64,
    pub longitude: f64,
    pub tags: TagMap,
    pub node_ids: Vec<i64>,
    /// A way's points, `[latitude, longitude]`.
    pub geometry: Vec<[f64; 2]>,
}

impl NearbyOsmElement {
    pub fn display_name(&self) -> String {
        for key in ["name", "name:en", "brand", "ref"] {
            if let Some(name) = self.tags.get(key) {
                return name.clone();
            }
        }
        self.primary_category()
    }

    pub fn primary_category(&self) -> String {
        primary_category_of(&self.tags, &format!("osm:{}/{}", self.element_type, self.id))
    }

    pub fn is_building(&self) -> bool {
        self.tags.get("building").is_some_and(|building| !building.is_empty())
    }

    pub fn is_poi(&self) -> bool {
        is_mappable_poi(&self.tags)
    }

    pub fn is_selectable(&self) -> bool {
        self.is_poi() || self.is_building()
    }

    /// Useful keys the element lacks, for the mapper to survey on the ground.
    pub fn missing_recommended_keys(&self) -> Vec<&'static str> {
        let value_of = |key: &str| self.tags.get(key).map(String::as_str).unwrap_or("");
        let amenity = value_of("amenity");
        let candidates: &[&'static str] = if self.is_building() && !self.is_poi() {
            &["name", "building:levels", "addr:housenumber", "addr:street", "roof:shape", "wheelchair"]
        } else if amenity == "bench" {
            &["backrest", "material", "seats", "colour", "armrest"]
        } else if amenity == "toilets" {
            &["wheelchair", "fee", "changing_table", "opening_hours", "unisex"]
        } else if matches!(amenity, "cafe" | "restaurant" | "fast_food" | "bar") {
            &["name", "opening_hours", "cuisine", "wheelchair", "outdoor_seating", "payment:credit_cards", "website"]
        } else if !amenity.is_empty() || !value_of("shop").is_empty() || !value_of("tourism").is_empty() || !value_of("leisure").is_empty() {
            &["name", "opening_hours", "wheelchair", "addr:housenumber", "website", "phone"]
        } else {
            &["name", "description", "wheelchair"]
        };
        candidates.iter().copied().filter(|key| value_of(key).trim().is_empty()).collect()
    }
}

/// True for a meaningful mapped place (shop, cafe, bench, viewpoint, bus stop, named
/// feature…) rather than a bare road, boundary or unnamed footprint.
pub fn is_mappable_poi(tags: &TagMap) -> bool {
    if tags.is_empty() {
        return false;
    }
    const PRIMARY_POI_KEYS: [&str; 16] = [
        "amenity", "shop", "tourism", "leisure", "historic", "healthcare", "office", "craft", "information", "emergency", "man_made",
        "sport", "club", "government", "diplomatic", "attraction",
    ];
    if PRIMARY_POI_KEYS.iter().any(|key| tags.get(*key).is_some_and(|value| !value.is_empty())) {
        return true;
    }
    let value_in = |key: &str, values: &[&str]| tags.get(key).is_some_and(|value| values.contains(&value.as_str()));
    if value_in("highway", &["bus_stop", "trailhead", "rest_area", "services", "milestone", "elevator"])
        || value_in("railway", &["station", "halt", "tram_stop", "subway_entrance"])
        || value_in("natural", &["peak", "volcano", "saddle", "spring", "waterfall", "cave_entrance", "hot_spring", "rock", "arch"])
    {
        return true;
    }
    let has_name = ["name", "name:en", "brand"].iter().any(|key| tags.get(*key).is_some_and(|value| !value.is_empty()));
    has_name && !["highway", "boundary", "landuse", "waterway", "power", "route"].iter().any(|key| tags.contains_key(*key))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TagDifference {
    pub key: String,
    pub existing_value: String,
    pub proposed_value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DuplicateMatch {
    /// `node`, `way` or `local` (another record of the same upload).
    pub existing_osm_type: String,
    pub existing_osm_id: i64,
    pub existing_name: String,
    pub existing_category: String,
    pub distance_meters: f64,
    /// 0–1.
    pub confidence: f64,
    pub reason: String,
    pub existing_element: Option<NearbyOsmElement>,
    /// The record's tags whose key the element lacks.
    pub new_tags_available: TagMap,
    /// Keys on both with different values.
    pub differing_tags_available: Vec<TagDifference>,
    /// Tags only the element has.
    pub upstream_only_tags: TagMap,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecordDuplicateStatus {
    pub record_id: String,
    pub is_duplicate: bool,
    pub matches: Vec<DuplicateMatch>,
    /// Selectable OSM places and buildings within the search radius, closest first (≤ 25),
    /// to merge tags into one by hand.
    pub nearby_candidates: Vec<NearbyOsmElement>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrailDuplicateStatus {
    pub trail_id: String,
    pub is_duplicate: bool,
    pub matches: Vec<DuplicateMatch>,
    pub overlap_fraction: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateCheckOutcome {
    /// OSM was reached and nothing matched.
    Passed,
    DuplicatesFound,
    /// OSM could not be reached: only the upload batch was compared. Never reported as passed.
    ServerWarning,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DuplicateCheckReport {
    pub record_statuses: Vec<RecordDuplicateStatus>,
    pub trail_statuses: Vec<TrailDuplicateStatus>,
    pub used_remote_osm_check: bool,
    pub remote_source_label: String,
    pub warning_message: Option<String>,
    pub outcome: DuplicateCheckOutcome,
}

/// Tags of `record` new to `existing_tags`, differing from it, and only in it. The record's
/// tags are modernized and local-only tags dropped first; a `source` with the app name or
/// `GPS` upstream may be upgraded to `survey`.
pub fn compute_suggested_tag_additions(record: &OsmRecord, existing_tags: &TagMap) -> (TagMap, Vec<TagDifference>, TagMap) {
    let candidate_tags = modernize_tags(&record.tags, ModernizeOptions { strip_local_only: true, drop_unknown_keys: false });
    let mut new_tags = TagMap::new();
    let mut differing = Vec::new();
    for (raw_key, raw_value) in &candidate_tags {
        let (key, value) = (raw_key.trim(), raw_value.trim());
        if key.is_empty() || value.is_empty() || is_local_only_tag(key, &candidate_tags) {
            continue;
        }
        let is_ignored = IGNORED_SUGGESTION_KEYS.contains(&key);
        match existing_tags.get(key) {
            None => {
                if !is_ignored {
                    new_tags.insert(key.into(), value.into());
                }
            }
            Some(existing_value) => {
                let existing_value = existing_value.trim();
                let allow_source_upgrade =
                    key == "source" && is_legacy_or_invalid_source(existing_value) && !is_legacy_or_invalid_source(value);
                if (!is_ignored || allow_source_upgrade) && existing_value != value {
                    differing.push(TagDifference { key: key.into(), existing_value: existing_value.into(), proposed_value: value.into() });
                }
            }
        }
    }
    let upstream_only = existing_tags
        .iter()
        .filter(|(key, value)| !key.trim().is_empty() && !value.trim().is_empty() && !candidate_tags.contains_key(key.trim()))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .collect();
    (new_tags, differing, upstream_only)
}

fn record_names(tags: &TagMap, fallback: Option<&str>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (key, value) in tags {
        if key == "name" || key.starts_with("name:") || key == "brand" || key == "alt_name" || key == "official_name" {
            let cleaned = value.trim().to_string();
            if !cleaned.is_empty() && !names.contains(&cleaned) {
                names.push(cleaned);
            }
        }
    }
    if names.is_empty() {
        if let Some(fallback) = fallback.map(str::trim).filter(|fallback| !fallback.is_empty() && *fallback != UNNAMED_FEATURE) {
            names.push(fallback.into());
        }
    }
    names
}

fn primary_category_key_value(tags: &TagMap) -> Option<String> {
    for key in ["amenity", "shop", "tourism", "leisure", "historic", "information", "natural", "highway", "man_made"] {
        if let Some(value) = tags.get(key).map(|value| value.trim().to_lowercase()).filter(|value| !value.is_empty()) {
            return Some(format!("{key}={value}"));
        }
    }
    None
}

/// The comparison of `record` with an element the mapper picked to merge tags into.
pub fn build_match_for_element(record: &OsmRecord, element: &NearbyOsmElement) -> DuplicateMatch {
    let distance = haversine_meters(record.effective_latitude(), record.effective_longitude(), element.latitude, element.longitude);
    let (new_tags, differing, upstream_only) = compute_suggested_tag_additions(record, &element.tags);
    let kind = if element.is_building() && !element.is_poi() {
        "building"
    } else if element.element_type == "way" {
        "area/way"
    } else {
        "point"
    };
    DuplicateMatch {
        existing_osm_type: element.element_type.clone(),
        existing_osm_id: element.id,
        existing_name: element.display_name(),
        existing_category: element.primary_category(),
        distance_meters: distance,
        confidence: 1.0,
        reason: format!("Selected OSM {kind} \"{}\" ({}m away) for tag merge.", element.display_name(), distance.round()),
        existing_element: Some(element.clone()),
        new_tags_available: new_tags,
        differing_tags_available: differing,
        upstream_only_tags: upstream_only,
    }
}

/// Whether `record` duplicates `element`: a similar name, or the same category very close,
/// or the same kind of feature with a partly similar name.
pub fn evaluate_poi_match(record: &OsmRecord, element: &NearbyOsmElement, max_radius_meters: f64) -> Option<DuplicateMatch> {
    let distance = haversine_meters(record.effective_latitude(), record.effective_longitude(), element.latitude, element.longitude);
    if distance > max_radius_meters {
        return None;
    }
    let display_name = record.display_name();
    let record_name_list = record_names(&record.tags, Some(&display_name));
    let element_name_list = record_names(&element.tags, None);
    let best_name_similarity = record_name_list
        .iter()
        .flat_map(|record_name| element_name_list.iter().map(move |element_name| name_similarity(record_name, element_name)))
        .fold(0.0_f64, f64::max);
    let record_category = primary_category_key_value(&record.tags);
    let element_category = primary_category_key_value(&element.tags);
    let exact_category_match = record_category.is_some() && record_category == element_category;
    let same_domain_key = match (&record_category, &element_category) {
        (Some(record_category), Some(element_category)) => record_category.split('=').next() == element_category.split('=').next(),
        _ => false,
    };
    let (score, reason) = if best_name_similarity >= 0.72 {
        (
            0.72 + best_name_similarity * 0.23 + if exact_category_match { 0.05 } else { 0.0 },
            format!(
                "Already registered as \"{}\" ({}% name match) {}m away on OSM.",
                element.display_name(),
                (best_name_similarity * 100.0).round(),
                distance.round()
            ),
        )
    } else if exact_category_match && distance <= 18.0 {
        (
            0.88 - distance / 100.0,
            format!("Existing {} already registered {}m away on OSM.", element_category.clone().unwrap_or_default(), distance.round()),
        )
    } else if same_domain_key && best_name_similarity >= 0.50 && distance <= 35.0 {
        (
            0.70 + best_name_similarity * 0.2,
            format!(
                "Similar nearby {} \"{}\" {}m away on OSM.",
                element.primary_category(),
                element.display_name(),
                distance.round()
            ),
        )
    } else {
        return None;
    };
    let (new_tags, differing, upstream_only) = compute_suggested_tag_additions(record, &element.tags);
    Some(DuplicateMatch {
        existing_osm_type: element.element_type.clone(),
        existing_osm_id: element.id,
        existing_name: element.display_name(),
        existing_category: element.primary_category(),
        distance_meters: distance,
        confidence: score.clamp(0.5, 0.99),
        reason,
        existing_element: Some(element.clone()),
        new_tags_available: new_tags,
        differing_tags_available: differing,
        upstream_only_tags: upstream_only,
    })
}

/// How much of `trail` (sampled to ~30 points) lies within 18 m of existing highways; 65 %
/// or more is a duplicate (better uploaded as a GPX trace than a new way).
pub fn evaluate_trail_duplicates(trail: &HikeTrail, nearby_elements: &[NearbyOsmElement]) -> TrailDuplicateStatus {
    let highway_ways: Vec<&NearbyOsmElement> = nearby_elements
        .iter()
        .filter(|element| element.element_type == "way" && element.tags.contains_key("highway") && element.geometry.len() >= 2)
        .collect();
    let mut status = TrailDuplicateStatus { trail_id: trail.id.clone(), is_duplicate: false, matches: Vec::new(), overlap_fraction: 0.0 };
    if highway_ways.is_empty() || trail.points.len() < 2 {
        return status;
    }
    let step = trail.points.len().div_ceil(30).max(1);
    let mut sampled: Vec<&_> = trail.points.iter().step_by(step).collect();
    if sampled.last().map(|point| *point != trail.points.last().expect("two points or more")) == Some(true) {
        sampled.push(trail.points.last().expect("two points or more"));
    }
    let mut overlapping_count = 0usize;
    let mut way_hits: HashMap<i64, usize> = HashMap::new();
    for point in &sampled {
        let mut closest: Option<&NearbyOsmElement> = None;
        let mut best_distance = f64::INFINITY;
        for way in &highway_ways {
            for [latitude, longitude] in &way.geometry {
                let distance = haversine_meters(point.latitude, point.longitude, *latitude, *longitude);
                if distance < best_distance {
                    best_distance = distance;
                    closest = Some(way);
                }
            }
        }
        if let Some(way) = closest.filter(|_| best_distance <= 18.0) {
            overlapping_count += 1;
            *way_hits.entry(way.id).or_insert(0) += 1;
        }
    }
    let overlap = overlapping_count as f64 / sampled.len() as f64;
    status.overlap_fraction = overlap;
    if overlap >= 0.65 {
        let mut ranked: Vec<(i64, usize)> = way_hits.into_iter().collect();
        ranked.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
        for (way_id, hits) in ranked.into_iter().take(3) {
            let way = highway_ways.iter().find(|way| way.id == way_id).expect("hit ways come from the list");
            let direct_percent = (hits as f64 / sampled.len() as f64 * 100.0).round();
            status.matches.push(DuplicateMatch {
                existing_osm_type: "way".into(),
                existing_osm_id: way.id,
                existing_name: way.display_name(),
                existing_category: way.primary_category(),
                distance_meters: 0.0,
                confidence: overlap.clamp(0.65, 0.99),
                reason: format!(
                    "{}% of this route overlaps existing OSM {} \"{}\" ({direct_percent}% direct match). Consider uploading as a GPX Trace instead of creating a duplicate way.",
                    (overlap * 100.0).round(),
                    way.primary_category(),
                    way.display_name()
                ),
                existing_element: Some((*way).clone()),
                new_tags_available: TagMap::new(),
                differing_tags_available: Vec::new(),
                upstream_only_tags: TagMap::new(),
            });
        }
    }
    status.is_duplicate = !status.matches.is_empty();
    status
}

/// Compare `records` and `trails` with `nearby_elements` (fetched from OSM, or `None` when OSM
/// could not be reached: then only the batch is compared and `warning` says why).
pub fn check_duplicates(
    records: &[OsmRecord],
    trails: &[HikeTrail],
    nearby_elements: Option<&[NearbyOsmElement]>,
    remote_source_label: &str,
    warning: Option<String>,
    search_radius_meters: f64,
) -> DuplicateCheckReport {
    let elements = nearby_elements.unwrap_or(&[]);
    let mut record_statuses = Vec::new();
    let mut seen_in_batch: Vec<&OsmRecord> = Vec::new();
    for record in records {
        let mut matches: Vec<DuplicateMatch> = Vec::new();
        let mut candidates: Vec<(f64, &NearbyOsmElement)> = Vec::new();
        for element in elements {
            if let Some(duplicate) = evaluate_poi_match(record, element, search_radius_meters) {
                matches.push(duplicate);
            }
            if element.is_selectable() {
                let distance = haversine_meters(record.effective_latitude(), record.effective_longitude(), element.latitude, element.longitude);
                if distance <= search_radius_meters {
                    candidates.push((distance, element));
                }
            }
        }
        candidates.sort_by(|left, right| left.0.partial_cmp(&right.0).unwrap_or(std::cmp::Ordering::Equal));
        for other in &seen_in_batch {
            let distance = haversine_meters(
                record.effective_latitude(),
                record.effective_longitude(),
                other.effective_latitude(),
                other.effective_longitude(),
            );
            if distance > 20.0 {
                continue;
            }
            let similarity = name_similarity(&record.display_name(), &other.display_name());
            let record_category = primary_category_key_value(&record.tags);
            let same_category = record_category.is_some() && record_category == primary_category_key_value(&other.tags);
            if similarity >= 0.72 || (same_category && distance <= 12.0) {
                matches.push(DuplicateMatch {
                    existing_osm_type: "local".into(),
                    existing_osm_id: 0,
                    existing_name: other.display_name(),
                    existing_category: other.primary_category_tag(),
                    distance_meters: distance,
                    confidence: similarity.max(if same_category { 0.85 } else { 0.75 }),
                    reason: format!("Duplicate of another selected draft \"{}\" ({}m apart).", other.display_name(), distance.round()),
                    existing_element: None,
                    new_tags_available: TagMap::new(),
                    differing_tags_available: Vec::new(),
                    upstream_only_tags: TagMap::new(),
                });
            }
        }
        matches.sort_by(|left, right| right.confidence.partial_cmp(&left.confidence).unwrap_or(std::cmp::Ordering::Equal));
        if matches.is_empty() {
            seen_in_batch.push(record);
        }
        record_statuses.push(RecordDuplicateStatus {
            record_id: record.id.clone(),
            is_duplicate: !matches.is_empty(),
            matches,
            nearby_candidates: candidates.into_iter().take(25).map(|(_, element)| element.clone()).collect(),
        });
    }
    let trail_statuses: Vec<TrailDuplicateStatus> = trails
        .iter()
        .filter(|trail| trail.points.len() >= 2)
        .map(|trail| evaluate_trail_duplicates(trail, elements))
        .collect();
    let used_remote = nearby_elements.is_some();
    let has_duplicates = record_statuses.iter().any(|status| status.is_duplicate) || trail_statuses.iter().any(|status| status.is_duplicate);
    let outcome = if has_duplicates {
        DuplicateCheckOutcome::DuplicatesFound
    } else if !used_remote || warning.is_some() {
        DuplicateCheckOutcome::ServerWarning
    } else {
        DuplicateCheckOutcome::Passed
    };
    DuplicateCheckReport {
        record_statuses,
        trail_statuses,
        used_remote_osm_check: used_remote,
        remote_source_label: if used_remote { remote_source_label.into() } else { String::new() },
        warning_message: warning,
        outcome,
    }
}

/// Place-name similarity 0–1: equality, containment, Levenshtein ratio and word overlap of
/// lower-cased names without punctuation.
pub fn name_similarity(first: &str, second: &str) -> f64 {
    let normalized_first = normalize_name(first);
    let normalized_second = normalize_name(second);
    if normalized_first.is_empty() || normalized_second.is_empty() {
        return 0.0;
    }
    if normalized_first == normalized_second {
        return 1.0;
    }
    let first_units: Vec<u16> = normalized_first.encode_utf16().collect();
    let second_units: Vec<u16> = normalized_second.encode_utf16().collect();
    if normalized_first.contains(&normalized_second) || normalized_second.contains(&normalized_first) {
        let shorter = first_units.len().min(second_units.len());
        let longer = first_units.len().max(second_units.len());
        if shorter >= 3 {
            return (0.75 + 0.25 * (shorter as f64 / longer as f64)).clamp(0.0, 1.0);
        }
    }
    let edit_distance = levenshtein(&first_units, &second_units);
    let longer = first_units.len().max(second_units.len());
    let levenshtein_similarity = 1.0 - edit_distance as f64 / longer as f64;
    let first_words: std::collections::HashSet<&str> = normalized_first.split(' ').filter(|word| word.chars().count() >= 2).collect();
    let second_words: std::collections::HashSet<&str> = normalized_second.split(' ').filter(|word| word.chars().count() >= 2).collect();
    let mut jaccard = 0.0;
    if !first_words.is_empty() && !second_words.is_empty() {
        let intersection = first_words.intersection(&second_words).count();
        let union = first_words.union(&second_words).count();
        if union > 0 {
            jaccard = intersection as f64 / union as f64;
        }
    }
    levenshtein_similarity.max(jaccard).clamp(0.0, 1.0)
}

fn normalize_name(input: &str) -> String {
    let lowered = input.to_lowercase();
    let replaced: String = lowered
        .chars()
        .map(|character| if character.is_alphanumeric() || character.is_whitespace() { character } else { ' ' })
        .collect();
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Edit distance over UTF-16 code units, as edge-mapper's Dart did.
fn levenshtein(source: &[u16], target: &[u16]) -> usize {
    if source == target {
        return 0;
    }
    if source.is_empty() {
        return target.len();
    }
    if target.is_empty() {
        return source.len();
    }
    let mut previous: Vec<usize> = (0..=target.len()).collect();
    let mut current = vec![0; target.len() + 1];
    for (source_index, source_unit) in source.iter().enumerate() {
        current[0] = source_index + 1;
        for (target_index, target_unit) in target.iter().enumerate() {
            let cost = usize::from(source_unit != target_unit);
            current[target_index + 1] = (current[target_index] + 1).min(previous[target_index + 1] + 1).min(previous[target_index] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[target.len()]
}

fn json_tags(value: &JsonValue) -> TagMap {
    value
        .as_object()
        .map(|object| {
            object
                .iter()
                .filter_map(|(key, value)| {
                    let key = key.trim().to_string();
                    let value = match value {
                        JsonValue::String(text) => text.trim().to_string(),
                        JsonValue::Null => String::new(),
                        other => other.to_string(),
                    };
                    (!key.is_empty() && !value.is_empty()).then_some((key, value))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// OSM API v0.6 `map.json` elements: tagged nodes, and tagged ways with geometry and centroid
/// from the response's nodes.
pub fn parse_osm_api_map_json(text: &str) -> Result<Vec<NearbyOsmElement>, String> {
    let decoded: JsonValue = serde_json::from_str(text).map_err(|error| format!("OSM API reply: {error}"))?;
    let raw_elements = decoded["elements"].as_array().cloned().unwrap_or_default();
    let mut node_coordinates: HashMap<i64, [f64; 2]> = HashMap::new();
    for item in &raw_elements {
        if item["type"] == "node" {
            if let (Some(id), Some(latitude), Some(longitude)) = (item["id"].as_i64(), item["lat"].as_f64(), item["lon"].as_f64()) {
                node_coordinates.insert(id, [latitude, longitude]);
            }
        }
    }
    let mut results = Vec::new();
    for item in &raw_elements {
        let element_type = item["type"].as_str().unwrap_or("");
        if element_type != "node" && element_type != "way" {
            continue;
        }
        let tags = json_tags(&item["tags"]);
        if tags.is_empty() {
            continue;
        }
        let id = item["id"].as_i64().unwrap_or(0);
        let version = item["version"].as_i64();
        if element_type == "node" {
            let (Some(latitude), Some(longitude)) = (item["lat"].as_f64(), item["lon"].as_f64()) else {
                continue;
            };
            results.push(NearbyOsmElement {
                element_type: "node".into(),
                id,
                version,
                latitude,
                longitude,
                tags,
                node_ids: Vec::new(),
                geometry: Vec::new(),
            });
        } else {
            let node_ids: Vec<i64> = item["nodes"].as_array().map(|nodes| nodes.iter().filter_map(JsonValue::as_i64).collect()).unwrap_or_default();
            let geometry: Vec<[f64; 2]> = node_ids.iter().filter_map(|node_id| node_coordinates.get(node_id).copied()).collect();
            if geometry.is_empty() {
                continue;
            }
            let count = geometry.len() as f64;
            results.push(NearbyOsmElement {
                element_type: "way".into(),
                id,
                version,
                latitude: geometry.iter().map(|point| point[0]).sum::<f64>() / count,
                longitude: geometry.iter().map(|point| point[1]).sum::<f64>() / count,
                tags,
                node_ids,
                geometry,
            });
        }
    }
    Ok(results)
}

/// Overpass JSON (`out center geom` / `out meta center geom`).
pub fn parse_overpass_elements(text: &str) -> Result<Vec<NearbyOsmElement>, String> {
    let decoded: JsonValue = serde_json::from_str(text).map_err(|error| format!("Overpass reply: {error}"))?;
    let mut results = Vec::new();
    for item in decoded["elements"].as_array().cloned().unwrap_or_default() {
        let tags = json_tags(&item["tags"]);
        if tags.is_empty() {
            continue;
        }
        let geometry: Vec<[f64; 2]> = item["geometry"]
            .as_array()
            .map(|points| {
                points
                    .iter()
                    .filter_map(|point| Some([point["lat"].as_f64()?, point["lon"].as_f64()?]))
                    .collect()
            })
            .unwrap_or_default();
        let position = match (item["lat"].as_f64(), item["lon"].as_f64()) {
            (Some(latitude), Some(longitude)) => Some([latitude, longitude]),
            _ => match (item["center"]["lat"].as_f64(), item["center"]["lon"].as_f64()) {
                (Some(latitude), Some(longitude)) => Some([latitude, longitude]),
                _ => geometry.first().copied(),
            },
        };
        let Some([latitude, longitude]) = position else {
            continue;
        };
        results.push(NearbyOsmElement {
            element_type: item["type"].as_str().unwrap_or("node").to_string(),
            id: item["id"].as_i64().unwrap_or(0),
            version: item["version"].as_i64(),
            latitude,
            longitude,
            tags,
            node_ids: item["nodes"].as_array().map(|nodes| nodes.iter().filter_map(JsonValue::as_i64).collect()).unwrap_or_default(),
            geometry,
        });
    }
    Ok(results)
}

/// `[min_lon, min_lat, max_lon, max_lat]` around a point, `radius_meters` wide each way.
fn bounding_box_around(latitude: f64, longitude: f64, radius_meters: f64) -> [f64; 4] {
    let latitude_padding = radius_meters / 111_320.0;
    let cos_latitude = latitude.to_radians().cos().abs().max(0.2);
    let longitude_padding = radius_meters / (111_320.0 * cos_latitude);
    [longitude - longitude_padding, latitude - latitude_padding, longitude + longitude_padding, latitude + latitude_padding]
}

fn trail_bounding_box(trail: &HikeTrail, padding_degrees: f64) -> [f64; 4] {
    let mut bounds = [180.0_f64, 90.0_f64, -180.0_f64, -90.0_f64];
    for point in &trail.points {
        bounds[0] = bounds[0].min(point.longitude);
        bounds[1] = bounds[1].min(point.latitude);
        bounds[2] = bounds[2].max(point.longitude);
        bounds[3] = bounds[3].max(point.latitude);
    }
    [bounds[0] - padding_degrees, bounds[1] - padding_degrees, bounds[2] + padding_degrees, bounds[3] + padding_degrees]
}

fn trail_span_degrees(trail: &HikeTrail) -> f64 {
    if trail.points.is_empty() {
        return 0.0;
    }
    let bounds = trail_bounding_box(trail, 0.0);
    (bounds[3] - bounds[1]).max(bounds[2] - bounds[0])
}

/// OSM elements fetched for a check, and from where.
pub struct FetchedElements {
    pub elements: Vec<NearbyOsmElement>,
    pub source_label: String,
}

async fn fetch_map_json(client: &OsmHttpClient, api_base_url: &str, bounds: &[f64; 4]) -> Result<Vec<NearbyOsmElement>, String> {
    let url = format!(
        "{}/api/0.6/map.json?bbox={:.6},{:.6},{:.6},{:.6}",
        api_base_url.trim_end_matches('/'),
        bounds[0],
        bounds[1],
        bounds[2],
        bounds[3]
    );
    let reply = client.send("GET", &url, None, None, String::new()).await?;
    if !reply.is_success() {
        return Err(format!("HTTP {}", reply.status));
    }
    parse_osm_api_map_json(&reply.body)
}

async fn fetch_overpass(client: &OsmHttpClient, endpoint: &str, query: &str) -> Result<Vec<NearbyOsmElement>, String> {
    let reply = client
        .send("POST", endpoint, None, Some("application/x-www-form-urlencoded"), format!("data={}", form_url_encode(query)))
        .await?;
    if !reply.is_success() {
        return Err(format!("HTTP {}", reply.status));
    }
    parse_overpass_elements(&reply.body)
}

fn host_of(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url)
}

/// The OSM elements around `records` and `trails`: OSM API v0.6 `map.json` for small areas
/// (authoritative, with versions), else / then the Overpass mirrors.
pub async fn fetch_nearby_elements(
    records: &[OsmRecord],
    trails: &[HikeTrail],
    radius_meters: f64,
    osm_api_base_url: &str,
) -> Result<FetchedElements, String> {
    let mut errors: Vec<String> = Vec::new();
    let positioned: Vec<&OsmRecord> = records
        .iter()
        .filter(|record| !(record.effective_latitude().abs() < 0.001 && record.effective_longitude().abs() < 0.001))
        .collect();
    let can_use_map_api = trails.iter().all(|trail| trail_span_degrees(trail) <= 0.015) && records.len() <= 8;
    if can_use_map_api {
        let client = OsmHttpClient::new(Duration::from_secs(12))?;
        let mut boxes: Vec<[f64; 4]> = positioned
            .iter()
            .map(|record| bounding_box_around(record.effective_latitude(), record.effective_longitude(), radius_meters + 15.0))
            .collect();
        boxes.extend(trails.iter().filter(|trail| trail.points.len() >= 2).map(|trail| trail_bounding_box(trail, 0.0003)));
        let mut by_key: BTreeMap<String, NearbyOsmElement> = BTreeMap::new();
        let mut failure = None;
        for bounds in &boxes {
            match fetch_map_json(&client, osm_api_base_url, bounds).await {
                Ok(elements) => {
                    for element in elements {
                        by_key.insert(format!("{}/{}", element.element_type, element.id), element);
                    }
                }
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        match failure {
            None => return Ok(FetchedElements { elements: by_key.into_values().collect(), source_label: "OSM API v0.6".into() }),
            Some(error) => errors.push(format!("OSM API v0.6: {error}")),
        }
    }

    let radius = (radius_meters.round() as i64).clamp(15, 100);
    let mut clauses: Vec<String> = Vec::new();
    for record in positioned.iter().take(25) {
        let (latitude, longitude) = (format!("{:.6}", record.effective_latitude()), format!("{:.6}", record.effective_longitude()));
        for key in ["name", "amenity", "shop", "tourism", "leisure", "historic"] {
            clauses.push(format!("nwr(around:{radius},{latitude},{longitude})[\"{key}\"];"));
        }
        clauses.push(format!("way(around:{radius},{latitude},{longitude})[\"building\"];"));
    }
    for trail in trails.iter().filter(|trail| trail.points.len() >= 2) {
        let bounds = trail_bounding_box(trail, 0.0004);
        clauses.push(format!("way[\"highway\"]({:.6},{:.6},{:.6},{:.6});", bounds[1], bounds[0], bounds[3], bounds[2]));
    }
    if clauses.is_empty() {
        return Ok(FetchedElements { elements: Vec::new(), source_label: "Overpass API".into() });
    }
    let query = format!("[out:json][timeout:12];({});out meta center geom;", clauses.join("\n"));
    let client = OsmHttpClient::new(Duration::from_secs(14))?;
    for endpoint in OVERPASS_ENDPOINTS {
        match fetch_overpass(&client, endpoint, &query).await {
            Ok(elements) => return Ok(FetchedElements { elements, source_label: "Overpass API".into() }),
            Err(error) => errors.push(format!("{}: {error}", host_of(endpoint))),
        }
    }
    Err(format!("Could not verify against OpenStreetMap ({}).", errors.join(" · ")))
}

/// Mapped places and buildings around a position (radius clamped to 50–260 m), closest first,
/// at most 260: the coverage layer of the capture map.
pub async fn fetch_surrounding_places(latitude: f64, longitude: f64, radius_meters: f64, osm_api_base_url: &str) -> Result<FetchedElements, String> {
    if !has_valid_gps(latitude, longitude) {
        return Err("Waiting for GPS location.".into());
    }
    let radius = radius_meters.clamp(50.0, 260.0);
    let filter_and_sort = |elements: Vec<NearbyOsmElement>| {
        let mut selectable: Vec<NearbyOsmElement> = elements.into_iter().filter(NearbyOsmElement::is_selectable).collect();
        selectable.sort_by(|left, right| {
            let left_distance = haversine_meters(latitude, longitude, left.latitude, left.longitude);
            let right_distance = haversine_meters(latitude, longitude, right.latitude, right.longitude);
            left_distance.partial_cmp(&right_distance).unwrap_or(std::cmp::Ordering::Equal)
        });
        selectable.truncate(260);
        selectable
    };
    let mut errors = Vec::new();
    let client = OsmHttpClient::new(Duration::from_secs(10))?;
    match fetch_map_json(&client, osm_api_base_url, &bounding_box_around(latitude, longitude, radius)).await {
        Ok(elements) => return Ok(FetchedElements { elements: filter_and_sort(elements), source_label: "OSM API v0.6".into() }),
        Err(error) => errors.push(format!("OSM API: {error}")),
    }
    let (latitude_text, longitude_text) = (format!("{latitude:.6}"), format!("{longitude:.6}"));
    let radius_whole = radius.round() as i64;
    let mut clauses: Vec<String> = ["amenity", "shop", "tourism", "leisure", "historic", "healthcare", "information"]
        .iter()
        .map(|key| format!("nwr(around:{radius_whole},{latitude_text},{longitude_text})[\"{key}\"];"))
        .collect();
    clauses.push(format!("way(around:{radius_whole},{latitude_text},{longitude_text})[\"building\"];"));
    let query = format!("[out:json][timeout:10];({});out center geom;", clauses.join(""));
    let overpass_client = OsmHttpClient::new(Duration::from_secs(12))?;
    for endpoint in OVERPASS_ENDPOINTS {
        match fetch_overpass(&overpass_client, endpoint, &query).await {
            Ok(elements) => return Ok(FetchedElements { elements: filter_and_sort(elements), source_label: "Overpass API".into() }),
            Err(error) => errors.push(format!("{}: {error}", host_of(endpoint))),
        }
    }
    Err(format!("Could not load nearby OSM places ({})", errors.join(" · ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edge_mapper::models::{ActivityType, AiSource, RecordStatus, TrailPoint};

    fn tags(pairs: &[(&str, &str)]) -> TagMap {
        pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }

    fn record(id: &str, latitude: f64, longitude: f64, record_tags: TagMap) -> OsmRecord {
        OsmRecord {
            id: id.into(),
            created_at: 0,
            updated_at: 0,
            photos: Vec::new(),
            primary_location_photo_index: 0,
            is_manual_pin_override: false,
            latitude,
            longitude,
            accuracy_meters: Some(5.0),
            altitude_meters: None,
            heading_degrees: None,
            extrapolated_latitude: None,
            extrapolated_longitude: None,
            estimated_offset_meters: 6.0,
            distance_reasoning: String::new(),
            osm_type: "node".into(),
            summary: String::new(),
            detected_language: "en".into(),
            tags: record_tags,
            detected_labels: Vec::new(),
            tag_candidates: BTreeMap::new(),
            ai_source: AiSource::Manual,
            status: RecordStatus::DraftOffline,
            trail_id: None,
            notes: String::new(),
            osm_element: None,
        }
    }

    fn node(id: i64, latitude: f64, longitude: f64, element_tags: TagMap) -> NearbyOsmElement {
        NearbyOsmElement {
            element_type: "node".into(),
            id,
            version: Some(3),
            latitude,
            longitude,
            tags: element_tags,
            node_ids: Vec::new(),
            geometry: Vec::new(),
        }
    }

    #[test]
    fn similar_names() {
        assert_eq!(name_similarity("Blue Bottle Coffee", "blue bottle coffee!"), 1.0);
        assert!(name_similarity("Blue Bottle", "Blue Bottle Coffee Kiyosumi") >= 0.75);
        assert!(name_similarity("Lawson", "FamilyMart") < 0.5);
        assert!(name_similarity("Café Ginza", "Cafe Ginza") > 0.85);
        assert_eq!(name_similarity("", "x"), 0.0);
    }

    #[test]
    fn finds_existing_cafe_with_tag_diff() {
        let cafe = record("r1", 35.0, 139.0, tags(&[("amenity", "cafe"), ("name", "Blue Bottle"), ("wifi", "free"), ("outdoor_seating", "yes")]));
        let existing = node(77, 35.0001, 139.0, tags(&[("amenity", "cafe"), ("name", "Blue Bottle Coffee"), ("opening_hours", "Mo-Su 08:00-19:00"), ("outdoor_seating", "no")]));
        let report = check_duplicates(&[cafe], &[], Some(&[existing]), "OSM API v0.6", None, DEFAULT_POI_SEARCH_RADIUS_METERS);
        assert_eq!(report.outcome, DuplicateCheckOutcome::DuplicatesFound);
        let status = &report.record_statuses[0];
        assert!(status.is_duplicate);
        let found = &status.matches[0];
        assert_eq!(found.existing_osm_id, 77);
        assert!(found.reason.starts_with("Already registered as \"Blue Bottle Coffee\""));
        assert_eq!(found.new_tags_available.get("internet_access").unwrap(), "wlan");
        let differing: Vec<&str> = found.differing_tags_available.iter().map(|difference| difference.key.as_str()).collect();
        assert_eq!(differing, vec!["name", "outdoor_seating"]);
        assert!(found.upstream_only_tags.contains_key("opening_hours"));
        assert_eq!(status.nearby_candidates.len(), 1);
    }

    #[test]
    fn batch_duplicates_and_offline_warning() {
        let first = record("r1", 35.0, 139.0, tags(&[("amenity", "bench")]));
        let second = record("r2", 35.00005, 139.0, tags(&[("amenity", "bench")]));
        let offline = check_duplicates(&[first.clone(), second], &[], None, "", Some("offline".into()), 45.0);
        assert!(!offline.record_statuses[0].is_duplicate);
        assert_eq!(offline.record_statuses[1].matches[0].existing_osm_type, "local");
        assert_eq!(offline.outcome, DuplicateCheckOutcome::DuplicatesFound);
        let lone = check_duplicates(&[first], &[], None, "", Some("offline".into()), 45.0);
        assert_eq!(lone.outcome, DuplicateCheckOutcome::ServerWarning);
        let reached = check_duplicates(&[record("r9", 10.0, 10.0, tags(&[("amenity", "bench")]))], &[], Some(&[]), "Overpass API", None, 45.0);
        assert_eq!(reached.outcome, DuplicateCheckOutcome::Passed);
    }

    #[test]
    fn trail_on_existing_path_is_a_duplicate() {
        let points: Vec<TrailPoint> = (0..20)
            .map(|index| TrailPoint { latitude: 35.0 + index as f64 * 0.0001, longitude: 139.0, altitude_meters: None, accuracy_meters: None, recorded_at: index * 1000 })
            .collect();
        let trail = HikeTrail {
            id: "t1".into(),
            name: "Path".into(),
            started_at: 0,
            ended_at: Some(20_000),
            is_active: false,
            activity_type: ActivityType::Hiking,
            tags: TagMap::new(),
            points,
            needs_location_guess: false,
            location_context: String::new(),
            osm_element: None,
        };
        let path = NearbyOsmElement {
            element_type: "way".into(),
            id: 5,
            version: Some(1),
            latitude: 35.001,
            longitude: 139.0,
            tags: tags(&[("highway", "path"), ("name", "Ridge Path")]),
            node_ids: vec![1, 2],
            geometry: (0..20).map(|index| [35.0 + index as f64 * 0.0001, 139.00005]).collect(),
        };
        let status = evaluate_trail_duplicates(&trail, &[path]);
        assert!(status.is_duplicate);
        assert_eq!(status.overlap_fraction, 1.0);
        assert!(status.matches[0].reason.starts_with("100% of this route overlaps existing OSM highway=path \"Ridge Path\""));
    }

    #[test]
    fn parses_map_json_and_overpass() {
        let map_json = r#"{"elements":[
            {"type":"node","id":1,"lat":35.0,"lon":139.0},
            {"type":"node","id":2,"lat":35.0002,"lon":139.0},
            {"type":"node","id":3,"lat":35.0001,"lon":139.0001,"version":4,"tags":{"amenity":"bench"}},
            {"type":"way","id":10,"version":2,"nodes":[1,2],"tags":{"highway":"footway"}},
            {"type":"way","id":11,"nodes":[1,2]}]}"#;
        let elements = parse_osm_api_map_json(map_json).unwrap();
        assert_eq!(elements.len(), 2);
        let way = elements.iter().find(|element| element.id == 10).unwrap();
        assert!((way.latitude - 35.0001).abs() < 1e-9);
        assert_eq!(way.geometry.len(), 2);

        let overpass = r#"{"elements":[{"type":"way","id":20,"center":{"lat":35.1,"lon":139.1},"tags":{"building":"yes"}},
            {"type":"node","id":21,"lat":35.2,"lon":139.2,"tags":{"shop":"bakery","name":"Pain"}}]}"#;
        let parsed = parse_overpass_elements(overpass).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].is_building() && parsed[0].is_selectable());
        assert!(parsed[1].is_poi());
        assert_eq!(parsed[0].missing_recommended_keys()[0], "name");
    }

    #[test]
    fn mappable_poi_rules() {
        assert!(is_mappable_poi(&tags(&[("natural", "peak")])));
        assert!(is_mappable_poi(&tags(&[("name", "Old Oak")])));
        assert!(!is_mappable_poi(&tags(&[("highway", "residential"), ("name", "Main St")])));
        assert!(!is_mappable_poi(&tags(&[("building", "yes")])));
    }
}
