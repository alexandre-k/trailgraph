//! Two-way conflation of a map's RelateDB features with its cached OpenStreetMap seed.
//!
//! Every comparable feature ends in one state:
//!
//! - `new`: a TrailGraph POI or path with no compatible OSM element within `tolerance_m`;
//! - `modified`: matched to an OSM element `(osm_type, osm_id)` with at least one verified
//!   difference: a tag (name, `name:en`, `piste:difficulty`, `wheelchair`, a category), or a
//!   position more than 10 m off when the TrailGraph feature was surveyed (`source = 'survey'`);
//! - `matched`: the same feature, nothing to change;
//! - `candidate_removed`: an OSM element of a kind this map draws, strictly inside its bounds
//!   (with an inward margin), that no TrailGraph feature accounts for;
//! - `confirmed_removed`: a removal the user reviewed and chose to deprecate or delete.
//!
//! Nothing here deletes or edits anything: the states are proposals. Only items the user
//! approves (`ItemReview`) reach an export (`osm_export.rs`), a missing feature never leaves
//! `candidate_removed` without a review, and an unsurveyed position (a signboard reading) never
//! moves an OSM element unless the user applies it explicitly. Pure: no RelateDB, no network.

use crate::graph::GeoBounds;
use crate::osm::{
    contains_cjk, difficulty_group, is_generic_place_label, feature_class_for_edge, highway_values_for_kind, is_non_osm_poi_category,
    lifecycle_tags, names_agree, osm_piste_difficulty, osm_tags_for_path, osm_tags_for_poi, poi_tags_compatible,
    polyline_length_m, primary_tag_of, project_onto_polyline, sample_polyline, LocalPlane, OsmElementType,
    OsmFeatureClass, OsmSeedElement,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Default match distance between a TrailGraph feature and an OSM element.
pub const DEFAULT_TOLERANCE_METERS: f64 = 25.0;
/// Smallest accepted `tolerance_m`.
pub const MIN_TOLERANCE_METERS: f64 = 3.0;
/// Largest accepted `tolerance_m`.
pub const MAX_TOLERANCE_METERS: f64 = 200.0;
/// A surveyed position this far from OSM is a geometry fix.
pub const GEOMETRY_FIX_THRESHOLD_METERS: f64 = 10.0;
/// Share of a TrailGraph path that must lie along an OSM way for the two to match.
pub const PATH_MATCH_COVERAGE: f64 = 0.6;
/// A path is `new` only when less than this share of it lies along any OSM way of its kind.
pub const PATH_NEW_MAX_COVERAGE: f64 = 0.2;
/// An OSM way is a removal candidate only when less than this share of it lies along the map's paths.
pub const REMOVAL_MAX_COVERAGE: f64 = 0.25;
/// Shorter new paths are traced noise more often than they are trails.
pub const MIN_NEW_PATH_LENGTH_METERS: f64 = 25.0;
/// Shorter OSM ways are not offered for removal.
pub const MIN_REMOVAL_WAY_LENGTH_METERS: f64 = 30.0;
/// Inward margin of the bounds for removal candidates: at least this, or 5 % of the shorter side.
pub const REMOVAL_MARGIN_MIN_METERS: f64 = 30.0;
/// Spacing of the points compared along paths.
pub const SAMPLE_STEP_METERS: f64 = 5.0;
/// `source` of a feature whose position was logged in the field.
pub const SURVEY_SOURCE: &str = "survey";
/// `source` of a feature the map took from OSM (`osm_import.rs`).
pub use crate::osm_import::OSM_SOURCE;

/// A `:POI` of the map.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailGraphPoi {
    pub id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub category: String,
    pub latitude: f64,
    pub longitude: f64,
    pub source: Option<String>,
}

/// One drawn path edge of the map (one direction of a bidirectional pair).
#[derive(Clone, Debug, PartialEq)]
pub struct TrailGraphPath {
    pub id: String,
    pub edge_type: String,
    pub kind: String,
    pub difficulty: String,
    pub is_step_free: Option<bool>,
    pub is_bridged: bool,
    pub from_id: String,
    pub to_id: String,
    /// `(lat, lon)` from the `from` node to the `to` node.
    pub polyline: Vec<(f64, f64)>,
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeStatus {
    New,
    Modified,
    Matched,
    CandidateRemoved,
    ConfirmedRemoved,
    Uploaded,
}

impl MergeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MergeStatus::New => "new",
            MergeStatus::Modified => "modified",
            MergeStatus::Matched => "matched",
            MergeStatus::CandidateRemoved => "candidate_removed",
            MergeStatus::ConfirmedRemoved => "confirmed_removed",
            MergeStatus::Uploaded => "uploaded",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    #[default]
    Pending,
    Approved,
    Ignored,
    Uploaded,
}

impl ReviewDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            ReviewDecision::Pending => "pending",
            ReviewDecision::Approved => "approved",
            ReviewDecision::Ignored => "ignored",
            ReviewDecision::Uploaded => "uploaded",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalAction {
    #[default]
    None,
    Deprecate,
    Delete,
}

impl RemovalAction {
    pub fn as_str(self) -> &'static str {
        match self {
            RemovalAction::None => "none",
            RemovalAction::Deprecate => "deprecate",
            RemovalAction::Delete => "delete",
        }
    }
}

/// One tag that differs: `proposed_value: None` removes the key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TagChange {
    pub key: String,
    pub osm_value: Option<String>,
    pub proposed_value: Option<String>,
}

/// How far the TrailGraph geometry lies from OSM's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeometryDifference {
    pub offset_m: f64,
    /// The TrailGraph position was surveyed in the field.
    pub is_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmReference {
    pub osm_type: OsmElementType,
    pub osm_id: i64,
    pub version: u32,
}

/// One proposal of the review.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeItem {
    /// `poi:<poi id>`, `path:<edge id>` (new path), `way:<osm id>` (matched path) or
    /// `osm:<type>/<id>` (removal candidate).
    pub item_id: String,
    pub feature_class: OsmFeatureClass,
    pub status: MergeStatus,
    pub name: Option<String>,
    /// The POI id, or the forward ids of the path edges the item covers.
    pub trailgraph_ids: Vec<String>,
    pub osm: Option<OsmReference>,
    /// Current OSM tags (empty for `new`).
    pub osm_tags: BTreeMap<String, String>,
    /// OSM tags after the proposal: the full tag set of a new feature, OSM's tags with the
    /// changes applied, or the lifecycle tags of a removal candidate.
    pub proposed_tags: BTreeMap<String, String>,
    pub tag_changes: Vec<TagChange>,
    pub geometry: Option<GeometryDifference>,
    /// Where to look: the TrailGraph position, or the OSM element's.
    pub latitude: f64,
    pub longitude: f64,
    /// TrailGraph geometry, `[lat, lon]` per vertex, one line per edge (a POI is one point).
    pub trailgraph_lines: Vec<Vec<[f64; 2]>>,
    /// The OSM element's geometry.
    pub osm_line: Vec<[f64; 2]>,
    /// TrailGraph junction ids at the ends of a new path, for joining new ways.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trailgraph_endpoints: Option<[String; 2]>,
    /// `survey`, `signboard` or `osm`.
    pub position_source: String,
    /// Why this element must not be deleted from OSM (deprecate instead).
    pub delete_blocker: Option<String>,
    /// The OSM element is an area: its outline is never moved.
    pub is_area: bool,
    pub summary: String,
}

/// The user's decision on one item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemReview {
    pub decision: ReviewDecision,
    pub removal_action: RemovalAction,
    /// Tag edits on top of `proposed_tags`; an empty value removes the key.
    #[serde(default)]
    pub tag_overrides: BTreeMap<String, String>,
    /// Move OSM geometry to TrailGraph's although it was not surveyed.
    #[serde(default)]
    pub apply_geometry: bool,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewedItem {
    pub item: MergeItem,
    pub review: ItemReview,
}

impl ReviewedItem {
    /// The state after the user's decision.
    pub fn effective_status(&self) -> MergeStatus {
        effective_status(&self.item, &self.review)
    }

    pub fn is_exportable(&self) -> bool {
        is_exportable(&self.item, &self.review)
    }

    pub fn final_tags(&self) -> BTreeMap<String, String> {
        final_tags(&self.item, &self.review)
    }

    /// Whether OSM geometry is moved to TrailGraph's.
    pub fn applies_geometry(&self) -> bool {
        applies_geometry(&self.item, &self.review)
    }
}

pub fn applies_geometry(item: &MergeItem, review: &ItemReview) -> bool {
    !item.is_area
        && item.osm.is_some()
        && review.removal_action == RemovalAction::None
        && item
            .geometry
            .as_ref()
            .is_some_and(|geometry| geometry.is_verified || review.apply_geometry)
}

pub fn effective_status(item: &MergeItem, review: &ItemReview) -> MergeStatus {
    if review.decision == ReviewDecision::Uploaded {
        return MergeStatus::Uploaded;
    }
    if item.osm.is_some() && review.decision == ReviewDecision::Approved && review.removal_action != RemovalAction::None {
        return MergeStatus::ConfirmedRemoved;
    }
    if item.status == MergeStatus::Matched && (!review.tag_overrides.is_empty() || applies_geometry(item, review)) {
        return MergeStatus::Modified;
    }
    item.status
}

pub fn is_exportable(item: &MergeItem, review: &ItemReview) -> bool {
    review.decision == ReviewDecision::Approved
        && matches!(
            effective_status(item, review),
            MergeStatus::New | MergeStatus::Modified | MergeStatus::ConfirmedRemoved
        )
}

/// Tags the element carries after the decision.
pub fn final_tags(item: &MergeItem, review: &ItemReview) -> BTreeMap<String, String> {
    let mut tags = match review.removal_action {
        RemovalAction::Deprecate => lifecycle_tags(&item.osm_tags),
        RemovalAction::Delete => item.osm_tags.clone(),
        RemovalAction::None => item.proposed_tags.clone(),
    };
    for (key, value) in &review.tag_overrides {
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        if value.trim().is_empty() {
            tags.remove(key);
        } else {
            tags.insert(key.to_string(), value.trim().to_string());
        }
    }
    if review.removal_action == RemovalAction::Deprecate {
        if let Some(note) = review.note.as_deref().map(str::trim).filter(|note| !note.is_empty()) {
            tags.insert("note".into(), note.to_string());
        }
        tags.entry("source".into()).or_insert_with(|| SURVEY_SOURCE.into());
    }
    tags
}

/// Why `review` cannot be applied to `item`, if it cannot.
pub fn validate_review(item: &MergeItem, review: &ItemReview) -> Result<(), String> {
    if review.removal_action != RemovalAction::None && item.osm.is_none() {
        return Err("only features that exist in OSM can be deprecated or deleted".into());
    }
    if review.removal_action == RemovalAction::Delete
        && let Some(blocker) = &item.delete_blocker
    {
        return Err(format!("cannot delete {}: {blocker}; deprecate it instead", item.item_id));
    }
    if review.apply_geometry && (item.geometry.is_none() || item.is_area || item.osm.is_none()) {
        return Err("this item has no geometry difference to apply".into());
    }
    if review.decision == ReviewDecision::Approved
        && review.removal_action == RemovalAction::None
        && matches!(effective_status(item, review), MergeStatus::Matched | MergeStatus::CandidateRemoved)
    {
        return Err(match item.status {
            MergeStatus::CandidateRemoved => "choose deprecate or delete for a missing feature, or ignore it".into(),
            _ => "nothing to change: edit a tag or apply the geometry first".into(),
        });
    }
    for (key, value) in &review.tag_overrides {
        if key.trim().is_empty() || key.len() > 255 || value.chars().count() > 255 {
            return Err(format!("invalid tag `{key}`: keys need 1–255 characters, values at most 255"));
        }
    }
    Ok(())
}

/// Everything the comparison needs.
pub struct ConflationInput<'a> {
    pub bounds: GeoBounds,
    pub pois: &'a [TrailGraphPoi],
    pub paths: &'a [TrailGraphPath],
    pub seed: &'a [OsmSeedElement],
    pub tolerance_m: f64,
}

/// Clamp a requested tolerance into the accepted range.
pub fn clamp_tolerance(tolerance_m: Option<f64>) -> f64 {
    tolerance_m
        .filter(|value| value.is_finite())
        .unwrap_or(DEFAULT_TOLERANCE_METERS)
        .clamp(MIN_TOLERANCE_METERS, MAX_TOLERANCE_METERS)
}

/// Segments of plane polylines in a uniform grid, for "which lines pass within r of p".
pub(crate) struct SegmentIndex {
    cell_size_m: f64,
    cells: HashMap<(i64, i64), Vec<(usize, usize)>>,
    lines: Vec<Vec<(f64, f64)>>,
}

impl SegmentIndex {
    pub(crate) fn new(lines: Vec<Vec<(f64, f64)>>, cell_size_m: f64) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
        for (line_index, line) in lines.iter().enumerate() {
            if line.len() == 1 {
                let cell = Self::cell_of(line[0], cell_size_m);
                cells.entry(cell).or_default().push((line_index, 0));
            }
            for (segment_index, pair) in line.windows(2).enumerate() {
                let min_cell = Self::cell_of((pair[0].0.min(pair[1].0), pair[0].1.min(pair[1].1)), cell_size_m);
                let max_cell = Self::cell_of((pair[0].0.max(pair[1].0), pair[0].1.max(pair[1].1)), cell_size_m);
                for cell_x in min_cell.0..=max_cell.0 {
                    for cell_y in min_cell.1..=max_cell.1 {
                        cells.entry((cell_x, cell_y)).or_default().push((line_index, segment_index));
                    }
                }
            }
        }
        Self { cell_size_m, cells, lines }
    }

    fn cell_of(point: (f64, f64), cell_size_m: f64) -> (i64, i64) {
        ((point.0 / cell_size_m).floor() as i64, (point.1 / cell_size_m).floor() as i64)
    }

    /// Smallest distance from `point` to each line passing within `radius_m`.
    pub(crate) fn lines_within(&self, point: (f64, f64), radius_m: f64) -> HashMap<usize, f64> {
        let mut nearest: HashMap<usize, f64> = HashMap::new();
        let min_cell = Self::cell_of((point.0 - radius_m, point.1 - radius_m), self.cell_size_m);
        let max_cell = Self::cell_of((point.0 + radius_m, point.1 + radius_m), self.cell_size_m);
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        for cell_x in min_cell.0..=max_cell.0 {
            for cell_y in min_cell.1..=max_cell.1 {
                for &(line_index, segment_index) in self.cells.get(&(cell_x, cell_y)).into_iter().flatten() {
                    if !seen.insert((line_index, segment_index)) {
                        continue;
                    }
                    let line = &self.lines[line_index];
                    let segment = if line.len() == 1 {
                        &line[0..1]
                    } else {
                        &line[segment_index..segment_index + 2]
                    };
                    let Some(projection) = project_onto_polyline(point, segment) else {
                        continue;
                    };
                    if projection.distance_m <= radius_m {
                        let entry = nearest.entry(line_index).or_insert(f64::INFINITY);
                        if projection.distance_m < *entry {
                            *entry = projection.distance_m;
                        }
                    }
                }
            }
        }
        nearest
    }
}

fn to_lat_lon_list(polyline: &[(f64, f64)]) -> Vec<[f64; 2]> {
    polyline.iter().map(|&(latitude, longitude)| [latitude, longitude]).collect()
}

fn tag_map(pairs: &[(String, String)]) -> BTreeMap<String, String> {
    pairs.iter().cloned().collect()
}

fn apply_tag_changes(tags: &BTreeMap<String, String>, changes: &[TagChange]) -> BTreeMap<String, String> {
    let mut result = tags.clone();
    for change in changes {
        match &change.proposed_value {
            Some(value) => {
                result.insert(change.key.clone(), value.clone());
            }
            None => {
                result.remove(&change.key);
            }
        }
    }
    result
}

fn describe_change(change: &TagChange) -> String {
    match (&change.osm_value, &change.proposed_value) {
        (Some(osm_value), Some(proposed)) => format!("{}: OSM says {osm_value} • map says {proposed}", change.key),
        (None, Some(proposed)) => format!("{}: missing in OSM • map says {proposed}", change.key),
        (Some(osm_value), None) => format!("{}: OSM says {osm_value} • remove", change.key),
        (None, None) => change.key.clone(),
    }
}

fn feature_word(tags: &BTreeMap<String, String>, feature_class: OsmFeatureClass) -> String {
    match primary_tag_of(tags) {
        Some((_, "yes")) | None => feature_class.as_str().replace('_', " "),
        Some((_, value)) => value.replace('_', " "),
    }
}

pub(crate) fn is_point_in_ring(point: (f64, f64), ring: &[(f64, f64)]) -> bool {
    let mut is_inside = false;
    let mut previous = match ring.last() {
        Some(&last) => last,
        None => return false,
    };
    for &current in ring {
        if (current.1 > point.1) != (previous.1 > point.1) {
            let crossing_x = current.0 + (point.1 - current.1) * (previous.0 - current.0) / (previous.1 - current.1);
            if point.0 < crossing_x {
                is_inside = !is_inside;
            }
        }
        previous = current;
    }
    is_inside
}

/// Name tags the map's POI name should be compared with, and the key to propose.
fn name_changes(poi: &TrailGraphPoi, osm_tags: &BTreeMap<String, String>) -> Vec<TagChange> {
    let mut changes = Vec::new();
    let name = poi.name.trim();
    if !is_generic_place_label(name) {
        let is_japanese = contains_cjk(name);
        let compare_keys: [&str; 2] = if is_japanese { ["name", "name:ja"] } else { ["name", "name:en"] };
        let existing: Vec<&String> = compare_keys.iter().filter_map(|key| osm_tags.get(*key)).collect();
        let agrees = existing.iter().any(|value| names_agree(value, name));
        if !agrees {
            let osm_name_is_japanese = osm_tags.get("name").is_some_and(|value| contains_cjk(value));
            let target_key = if is_japanese || !osm_name_is_japanese { "name" } else { "name:en" };
            if osm_tags.get(target_key).is_none_or(|value| !names_agree(value, name)) {
                changes.push(TagChange {
                    key: target_key.into(),
                    osm_value: osm_tags.get(target_key).cloned(),
                    proposed_value: Some(name.to_string()),
                });
            }
        }
    }
    if let Some(name_en) = poi.name_en.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
        let already_proposed = changes.iter().any(|change| change.key == "name:en");
        let differs = osm_tags.get("name:en").is_none_or(|value| !names_agree(value, name_en));
        let duplicates_name = osm_tags.get("name").is_some_and(|value| names_agree(value, name_en)) && !contains_cjk(name);
        if !already_proposed && differs && !duplicates_name && name_en != name && !is_generic_place_label(name_en) {
            changes.push(TagChange {
                key: "name:en".into(),
                osm_value: osm_tags.get("name:en").cloned(),
                proposed_value: Some(name_en.to_string()),
            });
        }
    }
    changes
}

fn poi_category_change(proposed: &[(String, String)], osm_tags: &BTreeMap<String, String>) -> Option<TagChange> {
    let (key, value) = proposed.first()?;
    if value == "yes" || poi_tags_compatible(proposed, osm_tags) {
        return None;
    }
    let osm_value = osm_tags.get(key)?;
    Some(TagChange {
        key: key.clone(),
        osm_value: Some(osm_value.clone()),
        proposed_value: Some(value.clone()),
    })
}

struct PoiMatch {
    trailgraph_index: usize,
    seed_index: usize,
    distance_m: f64,
}

/// Compare the map with its OSM seed. Items are ordered: modified, new, candidate removals,
/// matched; then by name and id.
pub fn conflate(input: &ConflationInput) -> Vec<MergeItem> {
    let tolerance_m = clamp_tolerance(Some(input.tolerance_m));
    let plane = LocalPlane::new(input.bounds.center_lat, input.bounds.center_lon);
    let mut items = Vec::new();

    // ---------------------------------------------------------------- POIs
    let seed_poi_indices: Vec<usize> = (0..input.seed.len())
        .filter(|&index| input.seed[index].feature_class == OsmFeatureClass::Poi)
        .collect();
    let seed_poi_rings: HashMap<usize, Vec<(f64, f64)>> = seed_poi_indices
        .iter()
        .filter(|&&index| input.seed[index].is_area)
        .map(|&index| (index, plane.polyline_to_plane(&input.seed[index].geometry())))
        .collect();
    let distance_to_seed_poi = |seed_index: usize, latitude: f64, longitude: f64| -> f64 {
        let point = plane.to_plane(latitude, longitude);
        match seed_poi_rings.get(&seed_index) {
            Some(ring) if is_point_in_ring(point, ring) => 0.0,
            Some(ring) => project_onto_polyline(point, ring).map_or(f64::INFINITY, |projection| projection.distance_m),
            None => {
                let element = &input.seed[seed_index];
                plane.distance_m((latitude, longitude), (element.latitude, element.longitude))
            }
        }
    };
    let osm_names = |element: &OsmSeedElement| -> Vec<String> {
        ["name", "name:ja", "name:en", "official_name", "alt_name"]
            .iter()
            .filter_map(|key| element.tags.get(*key).cloned())
            .collect()
    };
    let poi_names_agree = |poi: &TrailGraphPoi, element: &OsmSeedElement| -> bool {
        let names = osm_names(element);
        names.iter().any(|osm_name| {
            names_agree(osm_name, &poi.name) || poi.name_en.as_deref().is_some_and(|name_en| names_agree(osm_name, name_en))
        })
    };

    let comparable_pois: Vec<usize> = (0..input.pois.len())
        .filter(|&index| !is_non_osm_poi_category(&input.pois[index].category))
        .collect();
    let proposed_poi_tags: HashMap<usize, Vec<(String, String)>> = comparable_pois
        .iter()
        .map(|&index| {
            let poi = &input.pois[index];
            (index, osm_tags_for_poi(&poi.category, &poi.name, poi.name_en.as_deref()))
        })
        .collect();

    let mut poi_candidates: Vec<(f64, PoiMatch)> = Vec::new();
    for &poi_index in &comparable_pois {
        let poi = &input.pois[poi_index];
        let proposed = &proposed_poi_tags[&poi_index];
        for &seed_index in &seed_poi_indices {
            let element = &input.seed[seed_index];
            let distance_m = distance_to_seed_poi(seed_index, poi.latitude, poi.longitude);
            if distance_m > tolerance_m {
                continue;
            }
            let is_name_match = poi_names_agree(poi, element);
            if !is_name_match && !poi_tags_compatible(proposed, &element.tags) {
                continue;
            }
            // Same name beats nearer: two toilets 10 m apart are told apart by their names.
            let score = if is_name_match { distance_m - 10_000.0 } else { distance_m };
            poi_candidates.push((
                score,
                PoiMatch {
                    trailgraph_index: poi_index,
                    seed_index,
                    distance_m,
                },
            ));
        }
    }
    poi_candidates.sort_by(|left, right| left.0.total_cmp(&right.0));
    let mut matched_pois: HashSet<usize> = HashSet::new();
    let mut matched_seed: HashSet<usize> = HashSet::new();
    for (_, candidate) in poi_candidates {
        if matched_pois.contains(&candidate.trailgraph_index) || matched_seed.contains(&candidate.seed_index) {
            continue;
        }
        matched_pois.insert(candidate.trailgraph_index);
        matched_seed.insert(candidate.seed_index);

        let poi = &input.pois[candidate.trailgraph_index];
        let element = &input.seed[candidate.seed_index];
        let proposed = &proposed_poi_tags[&candidate.trailgraph_index];
        // A POI taken from OSM has nothing to tell OSM.
        let is_from_osm = poi.source.as_deref() == Some(OSM_SOURCE);
        let mut tag_changes = if is_from_osm { Vec::new() } else { name_changes(poi, &element.tags) };
        if !is_from_osm {
            tag_changes.extend(poi_category_change(proposed, &element.tags));
        }
        let is_surveyed = poi.source.as_deref() == Some(SURVEY_SOURCE);
        let geometry = (!element.is_area && !is_from_osm)
            .then(|| plane.distance_m((poi.latitude, poi.longitude), (element.latitude, element.longitude)))
            .filter(|offset_m| *offset_m > GEOMETRY_FIX_THRESHOLD_METERS)
            .map(|offset_m| GeometryDifference {
                offset_m,
                is_verified: is_surveyed,
            });
        let is_modified = !tag_changes.is_empty() || geometry.as_ref().is_some_and(|difference| difference.is_verified);
        let word = feature_word(&element.tags, OsmFeatureClass::Poi);
        let summary = if let Some(change) = tag_changes.first() {
            format!("{word} “{}”: {}", poi.name, describe_change(change))
        } else if let Some(difference) = &geometry {
            if difference.is_verified {
                format!("{word} “{}”: OSM position {:.0} m from the surveyed spot", poi.name, difference.offset_m)
            } else {
                format!(
                    "{word} “{}”: OSM position {:.0} m from the signboard's (survey it to propose a fix)",
                    poi.name, difference.offset_m
                )
            }
        } else {
            format!("{word} “{}”: same in OSM ({:.0} m)", poi.name, candidate.distance_m)
        };
        items.push(MergeItem {
            item_id: format!("poi:{}", poi.id),
            feature_class: OsmFeatureClass::Poi,
            status: if is_modified { MergeStatus::Modified } else { MergeStatus::Matched },
            name: Some(poi.name.clone()),
            trailgraph_ids: vec![poi.id.clone()],
            osm: Some(OsmReference {
                osm_type: element.osm_type,
                osm_id: element.osm_id,
                version: element.version,
            }),
            osm_tags: element.tags.clone(),
            proposed_tags: apply_tag_changes(&element.tags, &tag_changes),
            tag_changes,
            geometry,
            latitude: poi.latitude,
            longitude: poi.longitude,
            trailgraph_lines: vec![vec![[poi.latitude, poi.longitude]]],
            osm_line: to_lat_lon_list(&element.geometry()),
            trailgraph_endpoints: None,
            position_source: if is_surveyed { "survey" } else { "signboard" }.into(),
            delete_blocker: element.delete_blocker(),
            is_area: element.is_area,
            summary,
        });
    }

    for &poi_index in &comparable_pois {
        if matched_pois.contains(&poi_index) {
            continue;
        }
        let poi = &input.pois[poi_index];
        let proposed = &proposed_poi_tags[&poi_index];
        if proposed.is_empty() || poi.name.trim().is_empty() {
            continue;
        }
        let mut proposed_tags = tag_map(proposed);
        if !is_generic_place_label(&poi.name) {
            proposed_tags.insert("name".into(), poi.name.trim().to_string());
        }
        if let Some(name_en) = poi
            .name_en
            .as_deref()
            .map(str::trim)
            .filter(|text| !is_generic_place_label(text) && *text != poi.name.trim())
        {
            proposed_tags.insert("name:en".into(), name_en.to_string());
        }
        let is_surveyed = poi.source.as_deref() == Some(SURVEY_SOURCE);
        proposed_tags.insert(
            "source".into(),
            if is_surveyed { "survey".into() } else { "survey;signboard".into() },
        );
        let word = feature_word(&proposed_tags, OsmFeatureClass::Poi);
        items.push(MergeItem {
            item_id: format!("poi:{}", poi.id),
            feature_class: OsmFeatureClass::Poi,
            status: MergeStatus::New,
            name: Some(poi.name.clone()),
            trailgraph_ids: vec![poi.id.clone()],
            osm: None,
            osm_tags: BTreeMap::new(),
            proposed_tags,
            tag_changes: Vec::new(),
            geometry: None,
            latitude: poi.latitude,
            longitude: poi.longitude,
            trailgraph_lines: vec![vec![[poi.latitude, poi.longitude]]],
            osm_line: Vec::new(),
            trailgraph_endpoints: None,
            position_source: if is_surveyed { "survey" } else { "signboard" }.into(),
            delete_blocker: None,
            is_area: false,
            summary: format!(
                "New {word} “{}”: no OSM {word} within {tolerance_m:.0} m{}",
                poi.name,
                if is_surveyed { "" } else { " (position read from the signboard)" }
            ),
        });
    }

    // ---------------------------------------------------------------- paths
    let comparable_paths: Vec<(usize, OsmFeatureClass)> = input
        .paths
        .iter()
        .enumerate()
        .filter(|(_, path)| path.polyline.len() >= 2)
        .filter_map(|(index, path)| feature_class_for_edge(&path.edge_type, &path.kind).map(|class| (index, class)))
        .collect();
    let path_planes: HashMap<usize, Vec<(f64, f64)>> = comparable_paths
        .iter()
        .map(|&(index, _)| (index, plane.polyline_to_plane(&input.paths[index].polyline)))
        .collect();

    let linear_classes = [OsmFeatureClass::Path, OsmFeatureClass::SkiRun, OsmFeatureClass::Lift];
    let mut seed_way_indices: HashMap<OsmFeatureClass, Vec<usize>> = HashMap::new();
    for (index, element) in input.seed.iter().enumerate() {
        if element.osm_type == OsmElementType::Way && linear_classes.contains(&element.feature_class) {
            seed_way_indices.entry(element.feature_class).or_default().push(index);
        }
    }
    let seed_way_planes: HashMap<usize, Vec<(f64, f64)>> = seed_way_indices
        .values()
        .flatten()
        .map(|&index| (index, plane.polyline_to_plane(&input.seed[index].geometry())))
        .collect();
    let cell_size_m = tolerance_m.max(20.0);
    let way_indexes: HashMap<OsmFeatureClass, (Vec<usize>, SegmentIndex)> = linear_classes
        .iter()
        .map(|&class| {
            let indices = seed_way_indices.get(&class).cloned().unwrap_or_default();
            let lines = indices.iter().map(|index| seed_way_planes[index].clone()).collect();
            (class, (indices, SegmentIndex::new(lines, cell_size_m)))
        })
        .collect();

    // Edges matched to each OSM way, and the median offset of each edge.
    let mut edges_by_way: BTreeMap<usize, Vec<(usize, f64)>> = BTreeMap::new();
    for &(path_index, class) in &comparable_paths {
        let path = &input.paths[path_index];
        let samples = sample_polyline(&path_planes[&path_index], SAMPLE_STEP_METERS);
        let (seed_indices, index) = &way_indexes[&class];
        let mut covered_by_way: HashMap<usize, Vec<f64>> = HashMap::new();
        let mut covered_by_any = 0usize;
        for &sample in &samples {
            let nearby = index.lines_within(sample, tolerance_m);
            if !nearby.is_empty() {
                covered_by_any += 1;
            }
            for (line_index, distance_m) in nearby {
                covered_by_way.entry(seed_indices[line_index]).or_default().push(distance_m);
            }
        }
        let sample_count = samples.len().max(1) as f64;
        let best = covered_by_way
            .iter()
            .max_by(|left, right| left.1.len().cmp(&right.1.len()).then(right.0.cmp(left.0)));
        if let Some((&seed_index, distances)) = best
            && distances.len() as f64 / sample_count >= PATH_MATCH_COVERAGE
        {
            let mut sorted = distances.clone();
            sorted.sort_by(f64::total_cmp);
            let median_offset_m = sorted[sorted.len() / 2];
            edges_by_way.entry(seed_index).or_default().push((path_index, median_offset_m));
            continue;
        }
        if covered_by_any as f64 / sample_count >= PATH_NEW_MAX_COVERAGE {
            continue;
        }
        let length_m = polyline_length_m(&path_planes[&path_index]);
        let proposed = osm_tags_for_path(&path.edge_type, &path.kind, &path.difficulty);
        if path.is_bridged || length_m < MIN_NEW_PATH_LENGTH_METERS || proposed.is_empty() {
            continue;
        }
        let mut proposed_tags = tag_map(&proposed);
        if class == OsmFeatureClass::Path && path.is_step_free == Some(false) && path.kind != "steps" {
            proposed_tags.insert("wheelchair".into(), "no".into());
        }
        let is_surveyed = path.source.as_deref() == Some(SURVEY_SOURCE);
        proposed_tags.insert(
            "source".into(),
            if is_surveyed { "survey".into() } else { "survey;signboard".into() },
        );
        let middle = path.polyline[path.polyline.len() / 2];
        let word = feature_word(&proposed_tags, class);
        items.push(MergeItem {
            item_id: format!("path:{}", path.id),
            feature_class: class,
            status: MergeStatus::New,
            name: None,
            trailgraph_ids: vec![path.id.clone()],
            osm: None,
            osm_tags: BTreeMap::new(),
            proposed_tags,
            tag_changes: Vec::new(),
            geometry: None,
            latitude: middle.0,
            longitude: middle.1,
            trailgraph_lines: vec![to_lat_lon_list(&path.polyline)],
            osm_line: Vec::new(),
            trailgraph_endpoints: Some([path.from_id.clone(), path.to_id.clone()]),
            position_source: if is_surveyed { "survey" } else { "signboard" }.into(),
            delete_blocker: None,
            is_area: false,
            summary: format!(
                "New {word}, {length_m:.0} m: no OSM {} within {tolerance_m:.0} m{}",
                class.as_str().replace('_', " "),
                if is_surveyed { "" } else { " (traced from the signboard)" }
            ),
        });
    }

    let mut matched_way_seed: HashSet<usize> = HashSet::new();
    for (&seed_index, all_edges) in &edges_by_way {
        matched_way_seed.insert(seed_index);
        let element = &input.seed[seed_index];
        let class = element.feature_class;
        // Edges taken from OSM match their own way and have nothing to tell OSM.
        let edges: Vec<(usize, f64)> = all_edges
            .iter()
            .copied()
            .filter(|&(path_index, _)| input.paths[path_index].source.as_deref() != Some(OSM_SOURCE))
            .collect();
        let mut tag_changes = Vec::new();
        match class {
            _ if edges.is_empty() => {}
            OsmFeatureClass::SkiRun => {
                let mut length_by_group: BTreeMap<&'static str, f64> = BTreeMap::new();
                for &(path_index, _) in &edges {
                    let path = &input.paths[path_index];
                    *length_by_group.entry(difficulty_group(&path.difficulty)).or_default() +=
                        polyline_length_m(&path_planes[&path_index]);
                }
                let map_group = length_by_group
                    .iter()
                    .max_by(|left, right| left.1.total_cmp(right.1))
                    .map(|(group, _)| *group)
                    .unwrap_or("beginner");
                let proposed_value = osm_piste_difficulty(map_group).to_string();
                match element.tags.get("piste:difficulty") {
                    Some(osm_value) if difficulty_group(osm_value) == map_group => {}
                    osm_value => tag_changes.push(TagChange {
                        key: "piste:difficulty".into(),
                        osm_value: osm_value.cloned(),
                        proposed_value: Some(proposed_value),
                    }),
                }
            }
            OsmFeatureClass::Path => {
                let has_steps = edges
                    .iter()
                    .any(|&(path_index, _)| input.paths[path_index].is_step_free == Some(false));
                if has_steps && element.tags.get("wheelchair").map(String::as_str) == Some("yes") {
                    tag_changes.push(TagChange {
                        key: "wheelchair".into(),
                        osm_value: Some("yes".into()),
                        proposed_value: Some("no".into()),
                    });
                }
            }
            OsmFeatureClass::Lift | OsmFeatureClass::Poi => {}
        }
        let mut offsets: Vec<f64> = edges.iter().map(|&(_, offset_m)| offset_m).collect();
        offsets.sort_by(f64::total_cmp);
        let offset_m = offsets.get(offsets.len() / 2).copied().unwrap_or(0.0);
        let is_surveyed = !edges.is_empty()
            && edges
                .iter()
                .all(|&(path_index, _)| input.paths[path_index].source.as_deref() == Some(SURVEY_SOURCE));
        let geometry = (offset_m > GEOMETRY_FIX_THRESHOLD_METERS).then_some(GeometryDifference {
            offset_m,
            is_verified: is_surveyed,
        });
        let is_modified = !tag_changes.is_empty() || geometry.as_ref().is_some_and(|difference| difference.is_verified);
        let word = feature_word(&element.tags, class);
        let label = element.name().map(str::to_string);
        let display = label.clone().map(|name| format!(" “{name}”")).unwrap_or_default();
        let summary = if let Some(change) = tag_changes.first() {
            format!("{word}{display}: {}", describe_change(change))
        } else if let Some(difference) = &geometry {
            format!(
                "{word}{display}: map line {:.0} m from OSM's{}",
                difference.offset_m,
                if difference.is_verified { " (surveyed)" } else { "" }
            )
        } else {
            format!("{word}{display}: same in OSM")
        };
        let trailgraph_ids: Vec<String> = all_edges.iter().map(|&(path_index, _)| input.paths[path_index].id.clone()).collect();
        let trailgraph_lines = all_edges
            .iter()
            .map(|&(path_index, _)| to_lat_lon_list(&input.paths[path_index].polyline))
            .collect();
        items.push(MergeItem {
            item_id: format!("way:{}", element.osm_id),
            feature_class: class,
            status: if is_modified { MergeStatus::Modified } else { MergeStatus::Matched },
            name: label,
            trailgraph_ids,
            osm: Some(OsmReference {
                osm_type: element.osm_type,
                osm_id: element.osm_id,
                version: element.version,
            }),
            osm_tags: element.tags.clone(),
            proposed_tags: apply_tag_changes(&element.tags, &tag_changes),
            tag_changes,
            geometry,
            latitude: element.latitude,
            longitude: element.longitude,
            trailgraph_lines,
            osm_line: to_lat_lon_list(&element.geometry()),
            trailgraph_endpoints: None,
            position_source: if is_surveyed { "survey" } else { "signboard" }.into(),
            delete_blocker: element.delete_blocker(),
            is_area: false,
            summary,
        });
    }

    // ---------------------------------------------------------------- removal candidates
    items.extend(removal_candidates(input, &plane, tolerance_m, &matched_seed, &matched_way_seed, &path_planes, &comparable_paths, &proposed_poi_tags));

    items.sort_by(merge_item_order);
    items
}

/// Review order: modified, new, removals, matched, uploaded; then by name and id.
pub fn merge_item_order(left: &MergeItem, right: &MergeItem) -> std::cmp::Ordering {
    let rank = |status: MergeStatus| match status {
        MergeStatus::Modified => 0,
        MergeStatus::New => 1,
        MergeStatus::CandidateRemoved | MergeStatus::ConfirmedRemoved => 2,
        MergeStatus::Matched => 3,
        MergeStatus::Uploaded => 4,
    };
    rank(left.status)
        .cmp(&rank(right.status))
        .then_with(|| left.name.cmp(&right.name))
        .then_with(|| left.item_id.cmp(&right.item_id))
}

#[allow(clippy::too_many_arguments)]
fn removal_candidates(
    input: &ConflationInput,
    plane: &LocalPlane,
    tolerance_m: f64,
    matched_poi_seed: &HashSet<usize>,
    matched_way_seed: &HashSet<usize>,
    path_planes: &HashMap<usize, Vec<(f64, f64)>>,
    comparable_paths: &[(usize, OsmFeatureClass)],
    proposed_poi_tags: &HashMap<usize, Vec<(String, String)>>,
) -> Vec<MergeItem> {
    let bounds = &input.bounds;
    let width_m = plane.distance_m((bounds.center_lat, bounds.min_lon), (bounds.center_lat, bounds.max_lon));
    let height_m = plane.distance_m((bounds.min_lat, bounds.center_lon), (bounds.max_lat, bounds.center_lon));
    let margin_m = REMOVAL_MARGIN_MIN_METERS.max(0.05 * width_m.min(height_m));
    let inner_min = plane.to_plane(bounds.min_lat, bounds.min_lon);
    let inner_max = plane.to_plane(bounds.max_lat, bounds.max_lon);
    let is_inside_inner = |latitude: f64, longitude: f64| -> bool {
        let point = plane.to_plane(latitude, longitude);
        point.0 > inner_min.0 + margin_m
            && point.0 < inner_max.0 - margin_m
            && point.1 > inner_min.1 + margin_m
            && point.1 < inner_max.1 - margin_m
    };

    // Kinds of place and path this map draws: only those can be "missing" from it.
    let mut drawn_place_tags: BTreeSet<(String, String)> = BTreeSet::new();
    for proposed in proposed_poi_tags.values() {
        if let Some((key, value)) = proposed.first() {
            drawn_place_tags.insert((key.clone(), value.clone()));
        }
    }
    for &seed_index in matched_poi_seed {
        if let Some((key, value)) = input.seed[seed_index].primary_tag() {
            drawn_place_tags.insert((key.to_string(), value.to_string()));
        }
    }
    let is_drawn_place = |tags: &BTreeMap<String, String>| -> bool {
        drawn_place_tags.iter().any(|(key, value)| {
            let proposed = [(key.clone(), value.clone())];
            poi_tags_compatible(&proposed, tags)
        })
    };
    let mut drawn_highways: BTreeSet<&'static str> = BTreeSet::new();
    let mut drawn_classes: BTreeSet<&'static str> = BTreeSet::new();
    for &(path_index, class) in comparable_paths {
        drawn_classes.insert(class.as_str());
        if class == OsmFeatureClass::Path {
            drawn_highways.extend(highway_values_for_kind(&input.paths[path_index].kind).iter().copied());
        }
    }

    let path_lines_by_class: HashMap<OsmFeatureClass, SegmentIndex> = [OsmFeatureClass::Path, OsmFeatureClass::SkiRun, OsmFeatureClass::Lift]
        .iter()
        .map(|&class| {
            let lines = comparable_paths
                .iter()
                .filter(|(_, path_class)| *path_class == class)
                .map(|(path_index, _)| path_planes[path_index].clone())
                .collect();
            (class, SegmentIndex::new(lines, tolerance_m.max(20.0)))
        })
        .collect();

    let mut candidates = Vec::new();
    for (seed_index, element) in input.seed.iter().enumerate() {
        if matched_poi_seed.contains(&seed_index) || matched_way_seed.contains(&seed_index) {
            continue;
        }
        let geometry = element.geometry();
        if !geometry.iter().all(|&(latitude, longitude)| is_inside_inner(latitude, longitude)) {
            continue;
        }
        let word = feature_word(&element.tags, element.feature_class);
        let display = element.name().map(|name| format!(" “{name}”")).unwrap_or_default();
        let reason = match element.feature_class {
            OsmFeatureClass::Poi => {
                if !is_drawn_place(&element.tags) {
                    continue;
                }
                let has_nearby_place = input.pois.iter().enumerate().any(|(poi_index, poi)| {
                    let distance_m = plane.distance_m((poi.latitude, poi.longitude), (element.latitude, element.longitude));
                    distance_m <= tolerance_m
                        && (proposed_poi_tags
                            .get(&poi_index)
                            .is_some_and(|proposed| poi_tags_compatible(proposed, &element.tags))
                            || element.name().is_some_and(|name| names_agree(name, &poi.name)))
                });
                if has_nearby_place {
                    continue;
                }
                format!("OSM {word}{display} missing from the current map")
            }
            class => {
                if !drawn_classes.contains(class.as_str()) {
                    continue;
                }
                if class == OsmFeatureClass::Path
                    && !element
                        .tags
                        .get("highway")
                        .is_some_and(|highway| drawn_highways.contains(highway.as_str()))
                {
                    continue;
                }
                let way_plane = plane.polyline_to_plane(&geometry);
                if polyline_length_m(&way_plane) < MIN_REMOVAL_WAY_LENGTH_METERS {
                    continue;
                }
                let samples = sample_polyline(&way_plane, SAMPLE_STEP_METERS);
                let index = &path_lines_by_class[&class];
                let covered = samples
                    .iter()
                    .filter(|&&sample| !index.lines_within(sample, tolerance_m).is_empty())
                    .count();
                let coverage = covered as f64 / samples.len().max(1) as f64;
                if coverage >= REMOVAL_MAX_COVERAGE {
                    continue;
                }
                format!(
                    "OSM {word}{display} missing from the current map ({:.0} % of it near a drawn {})",
                    coverage * 100.0,
                    class.as_str().replace('_', " ")
                )
            }
        };
        candidates.push(MergeItem {
            item_id: format!("osm:{}", element.key()),
            feature_class: element.feature_class,
            status: MergeStatus::CandidateRemoved,
            name: element.name().map(str::to_string),
            trailgraph_ids: Vec::new(),
            osm: Some(OsmReference {
                osm_type: element.osm_type,
                osm_id: element.osm_id,
                version: element.version,
            }),
            osm_tags: element.tags.clone(),
            proposed_tags: lifecycle_tags(&element.tags),
            tag_changes: Vec::new(),
            geometry: None,
            latitude: element.latitude,
            longitude: element.longitude,
            trailgraph_lines: Vec::new(),
            osm_line: to_lat_lon_list(&geometry),
            trailgraph_endpoints: None,
            position_source: "osm".into(),
            delete_blocker: element.delete_blocker(),
            is_area: element.is_area,
            summary: reason,
        });
    }
    candidates
}

/// Carry earlier decisions over to a fresh comparison: an item keeps its review while it still
/// refers to the same OSM element (or to none). An uploaded creation or removal stays uploaded
/// while OSM (Overpass lags the API by minutes) does not show it yet, so it is never sent twice.
pub fn carry_over_reviews(items: Vec<MergeItem>, previous: &[ReviewedItem]) -> Vec<ReviewedItem> {
    let previous_by_id: HashMap<&str, &ReviewedItem> =
        previous.iter().map(|reviewed| (reviewed.item.item_id.as_str(), reviewed)).collect();
    items
        .into_iter()
        .map(|item| {
            let review = match previous_by_id.get(item.item_id.as_str()) {
                Some(earlier) if earlier.review.decision == ReviewDecision::Uploaded => {
                    if matches!(item.status, MergeStatus::New | MergeStatus::CandidateRemoved) {
                        earlier.review.clone()
                    } else {
                        ItemReview::default()
                    }
                }
                Some(earlier)
                    if earlier.item.osm.as_ref().map(|reference| (reference.osm_type, reference.osm_id))
                        == item.osm.as_ref().map(|reference| (reference.osm_type, reference.osm_id)) =>
                {
                    let review = earlier.review.clone();
                    if validate_review(&item, &review).is_ok() {
                        review
                    } else {
                        ItemReview::default()
                    }
                }
                _ => ItemReview::default(),
            };
            ReviewedItem { item, review }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::OsmNodeRef;

    pub(crate) fn test_bounds() -> GeoBounds {
        GeoBounds {
            min_lat: 36.740,
            max_lat: 36.760,
            min_lon: 138.090,
            max_lon: 138.120,
            center_lat: 36.750,
            center_lon: 138.105,
        }
    }

    pub(crate) fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }

    pub(crate) fn seed_node(osm_id: i64, latitude: f64, longitude: f64, tag_pairs: &[(&str, &str)]) -> OsmSeedElement {
        OsmSeedElement {
            osm_type: OsmElementType::Node,
            osm_id,
            version: 4,
            changeset: 77,
            tags: tags(tag_pairs),
            feature_class: OsmFeatureClass::Poi,
            latitude,
            longitude,
            node_refs: Vec::new(),
            protected_node_ids: Vec::new(),
            relation_ids: Vec::new(),
            is_area: false,
        }
    }

    pub(crate) fn seed_way(
        osm_id: i64,
        feature_class: OsmFeatureClass,
        vertices: &[(i64, f64, f64)],
        tag_pairs: &[(&str, &str)],
    ) -> OsmSeedElement {
        let node_refs: Vec<OsmNodeRef> = vertices
            .iter()
            .map(|&(id, latitude, longitude)| OsmNodeRef {
                id,
                latitude,
                longitude,
                version: 2,
                tags: BTreeMap::new(),
            })
            .collect();
        let middle = &node_refs[node_refs.len() / 2];
        OsmSeedElement {
            osm_type: OsmElementType::Way,
            osm_id,
            version: 9,
            changeset: 88,
            tags: tags(tag_pairs),
            feature_class,
            latitude: middle.latitude,
            longitude: middle.longitude,
            node_refs,
            protected_node_ids: Vec::new(),
            relation_ids: Vec::new(),
            is_area: false,
        }
    }

    pub(crate) fn map_path(id: &str, edge_type: &str, kind: &str, difficulty: &str, polyline: &[(f64, f64)]) -> TrailGraphPath {
        TrailGraphPath {
            id: id.into(),
            edge_type: edge_type.into(),
            kind: kind.into(),
            difficulty: difficulty.into(),
            is_step_free: Some(true),
            is_bridged: false,
            from_id: format!("{id}-from"),
            to_id: format!("{id}-to"),
            polyline: polyline.to_vec(),
            source: Some("scan".into()),
        }
    }

    pub(crate) fn map_poi(id: &str, name: &str, category: &str, latitude: f64, longitude: f64) -> TrailGraphPoi {
        TrailGraphPoi {
            id: id.into(),
            name: name.into(),
            name_en: None,
            category: category.into(),
            latitude,
            longitude,
            source: Some("vlm".into()),
        }
    }

    fn find<'a>(items: &'a [MergeItem], item_id: &str) -> &'a MergeItem {
        items
            .iter()
            .find(|item| item.item_id == item_id)
            .unwrap_or_else(|| panic!("no item {item_id} in {:?}", items.iter().map(|item| &item.item_id).collect::<Vec<_>>()))
    }

    #[test]
    fn a_missing_osm_toilet_is_only_a_candidate_and_a_new_one_is_proposed() {
        let pois = [
            map_poi("p1", "トイレ", "landmark", 36.7500, 138.1050),
            map_poi("p2", "第2トイレ", "landmark", 36.7480, 138.1000),
        ];
        let seed = [
            // Within 25 m of p1: matched.
            seed_node(1, 36.75005, 138.10505, &[("amenity", "toilets")]),
            // A toilet nowhere near any map POI, well inside the bounds.
            seed_node(2, 36.7530, 138.1100, &[("amenity", "toilets"), ("name", "北トイレ")]),
            // A restaurant: the map draws no restaurants, so it is never "missing".
            seed_node(3, 36.7520, 138.1080, &[("amenity", "restaurant")]),
            // A toilet in the edge margin: not offered.
            seed_node(4, 36.7401, 138.0902, &[("amenity", "toilets")]),
        ];
        let items = conflate(&ConflationInput {
            bounds: test_bounds(),
            pois: &pois,
            paths: &[],
            seed: &seed,
            tolerance_m: DEFAULT_TOLERANCE_METERS,
        });
        // "トイレ" is what the place is, not its name: nothing to add to OSM's unnamed toilet.
        assert_eq!(find(&items, "poi:p1").status, MergeStatus::Matched);
        assert_eq!(find(&items, "poi:p2").status, MergeStatus::New);
        assert_eq!(find(&items, "poi:p2").proposed_tags.get("name").map(String::as_str), Some("第2トイレ"));
        assert_eq!(find(&items, "poi:p2").proposed_tags.get("amenity").map(String::as_str), Some("toilets"));
        let candidate = find(&items, "osm:node/2");
        assert_eq!(candidate.status, MergeStatus::CandidateRemoved);
        assert!(candidate.summary.contains("missing"));
        assert!(!items.iter().any(|item| item.item_id == "osm:node/3" || item.item_id == "osm:node/4"));
    }

    #[test]
    fn piste_difficulty_disagreement_is_a_modification_and_lifts_match() {
        let run_line = [(36.7450, 138.1000), (36.7460, 138.1010), (36.7470, 138.1020)];
        let lift_line = [(36.7500, 138.1000), (36.7550, 138.1000)];
        let paths = [
            map_path("run-1", "SKI_RUN", "ski_run", "expert", &run_line),
            map_path("lift-1", "LIFT_TO", "lift", "beginner", &lift_line),
        ];
        let seed = [
            seed_way(
                50,
                OsmFeatureClass::SkiRun,
                &[(1, 36.74501, 138.10001), (2, 36.74701, 138.10201)],
                &[("piste:type", "downhill"), ("piste:difficulty", "intermediate"), ("name", "中級コース")],
            ),
            seed_way(
                60,
                OsmFeatureClass::Lift,
                &[(3, 36.75002, 138.10002), (4, 36.75502, 138.10002)],
                &[("aerialway", "chair_lift")],
            ),
        ];
        let items = conflate(&ConflationInput {
            bounds: test_bounds(),
            pois: &[],
            paths: &paths,
            seed: &seed,
            tolerance_m: DEFAULT_TOLERANCE_METERS,
        });
        let run = find(&items, "way:50");
        assert_eq!(run.status, MergeStatus::Modified);
        assert_eq!(
            run.tag_changes,
            [TagChange {
                key: "piste:difficulty".into(),
                osm_value: Some("intermediate".into()),
                proposed_value: Some("advanced".into()),
            }]
        );
        assert_eq!(run.proposed_tags.get("name").map(String::as_str), Some("中級コース"));
        assert_eq!(find(&items, "way:60").status, MergeStatus::Matched);
        assert_eq!(find(&items, "way:60").trailgraph_ids, ["lift-1"]);
    }

    #[test]
    fn unsurveyed_positions_never_propose_geometry_but_surveyed_ones_do() {
        let mut poi = map_poi("p1", "展望台", "landmark", 36.7500, 138.1050);
        let seed = [seed_node(7, 36.75015, 138.10505, &[("tourism", "viewpoint"), ("name", "展望台")])];
        let run = |pois: &[TrailGraphPoi]| {
            conflate(&ConflationInput {
                bounds: test_bounds(),
                pois,
                paths: &[],
                seed: &seed,
                tolerance_m: DEFAULT_TOLERANCE_METERS,
            })
        };
        let signboard = run(std::slice::from_ref(&poi));
        let item = find(&signboard, "poi:p1");
        assert_eq!(item.status, MergeStatus::Matched);
        assert!(!item.geometry.as_ref().unwrap().is_verified);
        assert!(!applies_geometry(item, &ItemReview::default()));

        poi.source = Some(SURVEY_SOURCE.into());
        let surveyed = run(&[poi]);
        let item = find(&surveyed, "poi:p1");
        assert_eq!(item.status, MergeStatus::Modified);
        assert!(item.geometry.as_ref().unwrap().offset_m > GEOMETRY_FIX_THRESHOLD_METERS);
    }

    #[test]
    fn a_missing_way_is_a_candidate_and_reviews_carry_over() {
        let drawn = [(36.7480, 138.1000), (36.7480, 138.1040)];
        let paths = [map_path("e1", "PATH_TO", "walkway", "easy", &drawn)];
        let seed = [
            seed_way(70, OsmFeatureClass::Path, &[(1, 36.74801, 138.1000), (2, 36.74801, 138.1040)], &[("highway", "footway")]),
            seed_way(71, OsmFeatureClass::Path, &[(3, 36.7520, 138.1000), (4, 36.7520, 138.1040)], &[("highway", "footway")]),
            // A residential road: the map draws walkways only, so it is never "missing".
            seed_way(72, OsmFeatureClass::Path, &[(5, 36.7530, 138.1000), (6, 36.7530, 138.1040)], &[("highway", "residential")]),
        ];
        let input = ConflationInput {
            bounds: test_bounds(),
            pois: &[],
            paths: &paths,
            seed: &seed,
            tolerance_m: DEFAULT_TOLERANCE_METERS,
        };
        let items = conflate(&input);
        assert_eq!(find(&items, "way:70").status, MergeStatus::Matched);
        assert_eq!(find(&items, "osm:way/71").status, MergeStatus::CandidateRemoved);
        assert!(!items.iter().any(|item| item.item_id == "osm:way/72"));

        let mut reviewed = carry_over_reviews(items.clone(), &[]);
        let candidate = reviewed.iter_mut().find(|entry| entry.item.item_id == "osm:way/71").unwrap();
        assert!(!candidate.is_exportable());
        candidate.review = ItemReview {
            decision: ReviewDecision::Approved,
            removal_action: RemovalAction::Deprecate,
            ..ItemReview::default()
        };
        assert_eq!(candidate.effective_status(), MergeStatus::ConfirmedRemoved);
        assert_eq!(candidate.final_tags().get("abandoned:highway").map(String::as_str), Some("footway"));
        let again = carry_over_reviews(conflate(&input), &reviewed);
        let carried = again.iter().find(|entry| entry.item.item_id == "osm:way/71").unwrap();
        assert_eq!(carried.review.removal_action, RemovalAction::Deprecate);
    }

    #[test]
    fn reviews_that_would_damage_osm_are_refused() {
        let mut element = seed_node(9, 36.75, 138.105, &[("amenity", "toilets")]);
        element.protected_node_ids = vec![9];
        let item = MergeItem {
            item_id: "osm:node/9".into(),
            feature_class: OsmFeatureClass::Poi,
            status: MergeStatus::CandidateRemoved,
            name: None,
            trailgraph_ids: Vec::new(),
            osm: Some(OsmReference {
                osm_type: OsmElementType::Node,
                osm_id: 9,
                version: 4,
            }),
            osm_tags: element.tags.clone(),
            proposed_tags: lifecycle_tags(&element.tags),
            tag_changes: Vec::new(),
            geometry: None,
            latitude: 36.75,
            longitude: 138.105,
            trailgraph_lines: Vec::new(),
            osm_line: vec![[36.75, 138.105]],
            trailgraph_endpoints: None,
            position_source: "osm".into(),
            delete_blocker: element.delete_blocker(),
            is_area: false,
            summary: String::new(),
        };
        let delete = ItemReview {
            decision: ReviewDecision::Approved,
            removal_action: RemovalAction::Delete,
            ..ItemReview::default()
        };
        assert!(validate_review(&item, &delete).unwrap_err().contains("vertex of a way"));
        let approve_without_action = ItemReview {
            decision: ReviewDecision::Approved,
            ..ItemReview::default()
        };
        assert!(validate_review(&item, &approve_without_action).is_err());
        let deprecate = ItemReview {
            decision: ReviewDecision::Approved,
            removal_action: RemovalAction::Deprecate,
            note: Some("closed since 2025".into()),
            ..ItemReview::default()
        };
        assert!(validate_review(&item, &deprecate).is_ok());
        let tags = final_tags(&item, &deprecate);
        assert_eq!(tags.get("disused:amenity").map(String::as_str), Some("toilets"));
        assert_eq!(tags.get("note").map(String::as_str), Some("closed since 2025"));
    }
}
