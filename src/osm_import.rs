//! One-way OpenStreetMap merge: fold OSM's paths and places into a map's freshly extracted
//! graph, so the drawn, routed map shows what the signboard drew and what OSM knows.
//!
//! - Paths: every OSM path, ski run or lift way (on a ski map) is split at the nodes it shares
//!   with other imported ways. The stretches of it that lie on the map image and that no
//!   extracted path already covers within `tolerance_m` become new edges (`source = 'osm'`).
//!   Their ends join the extracted network: an OSM node shared with another imported stretch
//!   becomes one junction; otherwise an end attaches to the nearest extracted junction within
//!   the tolerance, or splits the nearest extracted edge of the same family there, or stays a
//!   dead end as in OSM.
//! - POIs: an OSM place on the map image is matched to an extracted POI by name (or a
//!   compatible category) within the tolerance. A match keeps its extracted position; OSM only
//!   fills its English name, or its name when the extracted one is a generic label (`トイレ`).
//!   An unmatched place becomes a new POI (`source = 'osm'`), named as in OSM, or with a plain
//!   label for a few useful unnamed facilities (toilets, parking, viewpoints, …).
//!
//! Extracted features are never moved or removed: OSM only adds. Pure: no RelateDB, no network.

use crate::graph::{haversine, AffineTransform};
use crate::merge::{MergedEdge, MergedGraph, MergedJunction};
use crate::osm::{
    contains_cjk, imported_place_kind, is_generic_place_label, is_non_osm_poi_category, names_agree, osm_tags_for_poi,
    poi_tags_compatible, polyline_length_m, project_onto_polyline, LocalPlane, OsmElementType, OsmFeatureClass,
    OsmSeedElement,
};
use crate::osm_diff::{clamp_tolerance, is_point_in_ring, SegmentIndex, TrailGraphPoi};
use crate::rectify::Rectification;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// `source` of an edge or POI that came from OpenStreetMap.
pub const OSM_SOURCE: &str = "osm";
/// Shorter uncovered stretches of an OSM way are gaps in the tracing, not missing paths.
pub const MIN_IMPORTED_STRETCH_METERS: f64 = 20.0;
/// Spacing of the coverage samples along an OSM way.
const COVERAGE_STEP_METERS: f64 = 5.0;
/// A new junction this close to an earlier split of the same edge reuses it.
const SPLIT_MERGE_METERS: f64 = 3.0;
/// An end joins an existing junction unless an edge passes more than this much closer.
const JUNCTION_PREFERENCE_METERS: f64 = 5.0;
/// Most OSM places one map takes in; beyond this a town map would be buried in shop pins.
pub const MAX_IMPORTED_POIS: usize = 150;

/// What the merge added, for the scan and refresh replies.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OsmImportSummary {
    pub paths_added: usize,
    pub path_length_m: f64,
    pub edges_split: usize,
    pub pois_added: usize,
    pub pois_named: usize,
    /// OSM places left out by `MAX_IMPORTED_POIS`.
    pub pois_skipped: usize,
}

/// A new POI taken from an OSM place.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedOsmPoi {
    pub id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub category: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// Names OSM gives an extracted POI it matched.
#[derive(Clone, Debug, PartialEq)]
pub struct PoiNameFill {
    pub poi_id: String,
    pub name: Option<String>,
    pub name_en: Option<String>,
}

/// The POI half of the merge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OsmPoiImport {
    pub new_pois: Vec<ImportedOsmPoi>,
    pub name_fills: Vec<PoiNameFill>,
    pub skipped: usize,
}

/// The map image's footprint: what lies outside it is not part of the map.
pub struct MapFootprint<'a> {
    pub transform: &'a AffineTransform,
    pub width: f64,
    pub height: f64,
    /// For a map rectified from an oblique photo: its model. The north-up stored image is a
    /// rectangle around what the photo sees, transparent beyond its horizon and edges; only the
    /// ground the photo itself shows is part of the map.
    pub rectification: Option<&'a Rectification>,
}

impl MapFootprint<'_> {
    pub fn contains(&self, latitude: f64, longitude: f64) -> bool {
        let (pixel_x, pixel_y) = self.transform.inverse((latitude, longitude));
        pixel_x.is_finite()
            && pixel_y.is_finite()
            && (0.0..=self.width).contains(&pixel_x)
            && (0.0..=self.height).contains(&pixel_y)
            && self.rectification.is_none_or(|rectification| rectification.shows_gps([latitude, longitude]))
    }

    fn center(&self) -> (f64, f64) {
        self.transform.apply((self.width / 2.0, self.height / 2.0))
    }
}

/// Id of the POI made from an OSM place on `map_id` (stable, so a later merge finds it).
pub fn imported_poi_id(map_id: &str, element: &OsmSeedElement) -> String {
    format!("{map_id}-osm-{}-{}", element.osm_type.as_str(), element.osm_id)
}

// ---------------------------------------------------------------------------------------------
// POIs
// ---------------------------------------------------------------------------------------------

fn osm_display_names(element: &OsmSeedElement) -> (Option<String>, Option<String>) {
    let clean = |key: &str| {
        element
            .tags
            .get(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let name = clean("name").or_else(|| clean("name:ja")).or_else(|| clean("name:en"));
    let name_en = clean("name:en").filter(|english| name.as_deref() != Some(english.as_str()));
    (name, name_en)
}

/// Match OSM places to `existing` POIs and list the places to add and the names to fill.
pub fn plan_osm_poi_import(
    map_id: &str,
    existing: &[TrailGraphPoi],
    seed: &[OsmSeedElement],
    footprint: &MapFootprint,
    tolerance_m: f64,
) -> OsmPoiImport {
    let tolerance_m = clamp_tolerance(Some(tolerance_m));
    let (center_latitude, center_longitude) = footprint.center();
    let plane = LocalPlane::new(center_latitude, center_longitude);
    let existing_ids: HashSet<&str> = existing.iter().map(|poi| poi.id.as_str()).collect();

    let places: Vec<&OsmSeedElement> = seed
        .iter()
        .filter(|element| element.feature_class == OsmFeatureClass::Poi)
        .filter(|element| footprint.contains(element.latitude, element.longitude))
        .collect();

    let distance_to_place = |element: &OsmSeedElement, latitude: f64, longitude: f64| -> f64 {
        if element.is_area && element.node_refs.len() >= 3 {
            let ring = plane.polyline_to_plane(&element.geometry());
            let point = plane.to_plane(latitude, longitude);
            if is_point_in_ring(point, &ring) {
                return 0.0;
            }
            return project_onto_polyline(point, &ring).map_or(f64::INFINITY, |projection| projection.distance_m);
        }
        plane.distance_m((latitude, longitude), (element.latitude, element.longitude))
    };

    // Same name beats nearer, as in the two-way comparison.
    let mut candidates: Vec<(f64, usize, usize)> = Vec::new();
    for (place_index, element) in places.iter().enumerate() {
        let (osm_name, osm_name_en) = osm_display_names(element);
        let osm_names: Vec<&String> = osm_name.iter().chain(osm_name_en.iter()).collect();
        for (poi_index, poi) in existing.iter().enumerate() {
            if is_non_osm_poi_category(&poi.category) {
                continue;
            }
            let distance_m = distance_to_place(element, poi.latitude, poi.longitude);
            if distance_m > tolerance_m {
                continue;
            }
            let is_name_match = osm_names.iter().any(|osm_name| {
                names_agree(osm_name, &poi.name) || poi.name_en.as_deref().is_some_and(|english| names_agree(osm_name, english))
            });
            let proposed = osm_tags_for_poi(&poi.category, &poi.name, poi.name_en.as_deref());
            if !is_name_match && !poi_tags_compatible(&proposed, &element.tags) {
                continue;
            }
            let score = if is_name_match { distance_m - 10_000.0 } else { distance_m };
            candidates.push((score, place_index, poi_index));
        }
    }
    candidates.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)).then(left.2.cmp(&right.2)));

    let mut matched_places: HashSet<usize> = HashSet::new();
    let mut matched_pois: HashSet<usize> = HashSet::new();
    let mut import = OsmPoiImport::default();
    for (_, place_index, poi_index) in candidates {
        if matched_places.contains(&place_index) || matched_pois.contains(&poi_index) {
            continue;
        }
        matched_places.insert(place_index);
        matched_pois.insert(poi_index);
        let poi = &existing[poi_index];
        let (osm_name, osm_name_en) = osm_display_names(places[place_index]);
        let adopt_name = osm_name
            .clone()
            .filter(|name| is_generic_place_label(&poi.name) && !is_generic_place_label(name));
        let has_name_en = poi.name_en.as_deref().is_some_and(|english| !english.trim().is_empty());
        let current_name = adopt_name.as_deref().unwrap_or(&poi.name);
        let fill_name_en = (!has_name_en)
            .then_some(osm_name_en)
            .flatten()
            .filter(|english| !names_agree(english, current_name) && contains_cjk(current_name));
        if adopt_name.is_some() || fill_name_en.is_some() {
            import.name_fills.push(PoiNameFill {
                poi_id: poi.id.clone(),
                name: adopt_name,
                name_en: fill_name_en,
            });
        }
    }

    let mut additions: Vec<(u8, ImportedOsmPoi)> = Vec::new();
    for (place_index, element) in places.iter().enumerate() {
        if matched_places.contains(&place_index) {
            continue;
        }
        let id = imported_poi_id(map_id, element);
        if existing_ids.contains(id.as_str()) {
            continue;
        }
        let kind = imported_place_kind(&element.tags);
        if !kind.is_importable {
            continue;
        }
        let (osm_name, name_en) = osm_display_names(element);
        let Some(name) = osm_name.or_else(|| kind.unnamed_label.map(str::to_string)) else {
            continue;
        };
        additions.push((
            kind.priority,
            ImportedOsmPoi {
                id,
                name,
                name_en,
                category: kind.category.to_string(),
                latitude: element.latitude,
                longitude: element.longitude,
            },
        ));
    }
    additions.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.id.cmp(&right.1.id)));
    import.skipped = additions.len().saturating_sub(MAX_IMPORTED_POIS);
    import.new_pois = additions.into_iter().take(MAX_IMPORTED_POIS).map(|(_, poi)| poi).collect();
    import
}

// ---------------------------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------------------------

/// Wire attributes of an imported way: `(edge_type, kind, difficulty, color, step_free, bidirectional)`.
fn edge_attributes(element: &OsmSeedElement) -> (&'static str, &'static str, &'static str, Option<&'static str>, bool, bool) {
    let tag = |key: &str| element.tags.get(key).map(String::as_str);
    match element.feature_class {
        OsmFeatureClass::SkiRun => {
            let (difficulty, color) = match tag("piste:difficulty") {
                Some("novice") | Some("easy") => ("beginner", "#10B981"),
                Some("intermediate") => ("intermediate", "#EF4444"),
                _ => ("expert", "#1E293B"),
            };
            ("SKI_RUN", "ski_run", difficulty, Some(color), false, true)
        }
        OsmFeatureClass::Lift => ("LIFT_TO", "lift", "easy", Some("#F97316"), false, false),
        OsmFeatureClass::Path | OsmFeatureClass::Poi => {
            let highway = tag("highway").unwrap_or("path");
            let kind = match highway {
                "steps" => "steps",
                "path" | "track" | "bridleway" => "trail",
                "footway" | "pedestrian" | "cycleway" | "living_street" => "walkway",
                _ => "road",
            };
            let difficulty = match tag("sac_scale") {
                Some("mountain_hiking") => "moderate",
                Some(
                    "demanding_mountain_hiking" | "alpine_hiking" | "demanding_alpine_hiking" | "difficult_alpine_hiking",
                ) => "hard",
                _ => "easy",
            };
            let is_step_free = matches!(kind, "road" | "walkway") && difficulty == "easy" && tag("wheelchair") != Some("no");
            ("PATH_TO", kind, difficulty, None, is_step_free, true)
        }
    }
}

/// Edge types an imported way of `class` may join by splitting.
fn joins_edge_type(class: OsmFeatureClass, edge_type: &str) -> bool {
    match class {
        OsmFeatureClass::SkiRun => edge_type == "SKI_RUN",
        OsmFeatureClass::Path | OsmFeatureClass::Poi => matches!(edge_type, "PATH_TO" | "PATH"),
        OsmFeatureClass::Lift => false,
    }
}

fn is_drawn_path_edge(edge: &MergedEdge) -> bool {
    matches!(edge.edge_type.as_str(), "PATH_TO" | "PATH" | "SKI_RUN" | "LIFT_TO") && edge.kind != "poi_snap"
}

/// One stretch of an OSM way to add: plane vertices, and the OSM node ids at its two ends
/// when it ends on one.
struct ImportedStretch {
    way_index: usize,
    stretch_number: usize,
    points: Vec<(f64, f64)>,
    start_node: Option<i64>,
    end_node: Option<i64>,
}

/// Cut a plane polyline between two distances along it.
fn slice_polyline(points: &[(f64, f64)], cumulative_m: &[f64], start_m: f64, end_m: f64) -> Vec<(f64, f64)> {
    let point_at = |offset_m: f64| -> (f64, f64) {
        let segment = cumulative_m
            .windows(2)
            .position(|pair| offset_m <= pair[1])
            .unwrap_or(cumulative_m.len().saturating_sub(2));
        let span = cumulative_m[segment + 1] - cumulative_m[segment];
        let fraction = if span < 1e-9 { 0.0 } else { ((offset_m - cumulative_m[segment]) / span).clamp(0.0, 1.0) };
        let (start, end) = (points[segment], points[segment + 1]);
        (start.0 + fraction * (end.0 - start.0), start.1 + fraction * (end.1 - start.1))
    };
    let mut sliced = vec![point_at(start_m)];
    for (index, &offset_m) in cumulative_m.iter().enumerate() {
        if offset_m > start_m + 1e-6 && offset_m < end_m - 1e-6 {
            sliced.push(points[index]);
        }
    }
    sliced.push(point_at(end_m));
    sliced
}

/// Stretches of the OSM ways that the extracted network does not show.
fn find_missing_stretches(
    seed: &[OsmSeedElement],
    way_indices: &[usize],
    plane: &LocalPlane,
    footprint: &MapFootprint,
    covered_by_map: &SegmentIndex,
    tolerance_m: f64,
) -> Vec<ImportedStretch> {
    let mut node_use: HashMap<i64, usize> = HashMap::new();
    for &way_index in way_indices {
        let unique: HashSet<i64> = seed[way_index].node_refs.iter().map(|node| node.id).collect();
        for node_id in unique {
            *node_use.entry(node_id).or_default() += 1;
        }
    }
    let mut stretches = Vec::new();
    for &way_index in way_indices {
        let nodes = &seed[way_index].node_refs;
        // Pieces between shared nodes, so crossing ways meet at a junction.
        let mut cut_positions: Vec<usize> = vec![0];
        for (position, node) in nodes.iter().enumerate().take(nodes.len() - 1).skip(1) {
            if node_use.get(&node.id).copied().unwrap_or(0) >= 2 {
                cut_positions.push(position);
            }
        }
        cut_positions.push(nodes.len() - 1);
        let mut stretch_number = 0;
        for piece in cut_positions.windows(2) {
            let piece_nodes = &nodes[piece[0]..=piece[1]];
            let points: Vec<(f64, f64)> =
                piece_nodes.iter().map(|node| plane.to_plane(node.latitude, node.longitude)).collect();
            let mut cumulative_m = vec![0.0];
            for pair in points.windows(2) {
                let last = *cumulative_m.last().unwrap_or(&0.0);
                cumulative_m.push(last + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1));
            }
            let length_m = *cumulative_m.last().unwrap_or(&0.0);
            if length_m < 1e-3 {
                continue;
            }
            let sample_count = (length_m / COVERAGE_STEP_METERS).ceil().max(1.0) as usize;
            let offsets: Vec<f64> = (0..=sample_count).map(|step| length_m * step as f64 / sample_count as f64).collect();
            let is_on_map: Vec<bool> = offsets
                .iter()
                .map(|&offset_m| {
                    let point = slice_polyline(&points, &cumulative_m, offset_m, offset_m)[0];
                    let (latitude, longitude) = plane.to_geo(point);
                    footprint.contains(latitude, longitude)
                })
                .collect();
            let is_missing: Vec<bool> = offsets
                .iter()
                .zip(&is_on_map)
                .map(|(&offset_m, &on_map)| {
                    let point = slice_polyline(&points, &cumulative_m, offset_m, offset_m)[0];
                    on_map && covered_by_map.lines_within(point, tolerance_m).is_empty()
                })
                .collect();
            let mut run_start: Option<usize> = None;
            for sample in 0..=offsets.len() {
                let missing_here = is_missing.get(sample).copied().unwrap_or(false);
                match (run_start, missing_here) {
                    (None, true) => run_start = Some(sample),
                    (Some(first), false) => {
                        let last = sample - 1;
                        // Reach back to the covered samples around the gap: they lie within the
                        // tolerance of the extracted path the stretch joins.
                        let before = first.saturating_sub(1);
                        let after = (last + 1).min(offsets.len() - 1);
                        let start_m = if is_on_map[before] { offsets[before] } else { offsets[first] };
                        let end_m = if is_on_map[after] { offsets[after] } else { offsets[last] };
                        if offsets[last] - offsets[first] >= MIN_IMPORTED_STRETCH_METERS {
                            stretch_number += 1;
                            stretches.push(ImportedStretch {
                                way_index,
                                stretch_number,
                                points: slice_polyline(&points, &cumulative_m, start_m, end_m),
                                start_node: (first == 0).then(|| piece_nodes[0].id),
                                end_node: (last == offsets.len() - 1).then(|| piece_nodes[piece_nodes.len() - 1].id),
                            });
                        }
                        run_start = None;
                    }
                    _ => {}
                }
            }
        }
    }
    stretches
}

/// An extracted edge cut where an imported stretch joins it.
struct PendingSplit {
    offset_m: f64,
    point: (f64, f64),
    junction_id: String,
}

/// Junctions for the ends of imported stretches, and the extracted edges they split.
struct EndpointJoiner {
    map_id: String,
    tolerance_m: f64,
    junction_points: Vec<(String, (f64, f64))>,
    edge_planes: Vec<Vec<(f64, f64)>>,
    edge_index: SegmentIndex,
    edge_types: Vec<String>,
    junction_by_osm_node: HashMap<i64, String>,
    splits_by_edge: BTreeMap<usize, Vec<PendingSplit>>,
    new_junctions: Vec<(String, (f64, f64))>,
}

impl EndpointJoiner {
    fn new_junction(&mut self, point: (f64, f64)) -> String {
        let id = format!("{}-osm-j{}", self.map_id, self.new_junctions.len() + 1);
        self.new_junctions.push((id.clone(), point));
        self.junction_points.push((id.clone(), point));
        id
    }

    /// The junction an imported stretch of `class` ends on at `point`.
    fn junction_for(&mut self, point: (f64, f64), osm_node: Option<i64>, class: OsmFeatureClass) -> (String, (f64, f64)) {
        if let Some(node_id) = osm_node
            && let Some(id) = self.junction_by_osm_node.get(&node_id)
        {
            let position = self.junction_points.iter().find(|(junction_id, _)| junction_id == id).map_or(point, |(_, at)| *at);
            return (id.clone(), position);
        }
        let joined = self.join_extracted(point, class);
        if let Some(node_id) = osm_node {
            self.junction_by_osm_node.insert(node_id, joined.0.clone());
        }
        joined
    }

    fn join_extracted(&mut self, point: (f64, f64), class: OsmFeatureClass) -> (String, (f64, f64)) {
        let nearest_junction = self
            .junction_points
            .iter()
            .map(|(id, at)| (id, *at, (at.0 - point.0).hypot(at.1 - point.1)))
            .filter(|(_, _, distance_m)| *distance_m <= self.tolerance_m)
            .min_by(|left, right| left.2.total_cmp(&right.2))
            .map(|(id, at, distance_m)| (id.clone(), at, distance_m));
        let nearest_edge = self
            .edge_index
            .lines_within(point, self.tolerance_m)
            .into_iter()
            .filter(|(edge_index, _)| joins_edge_type(class, &self.edge_types[*edge_index]))
            .min_by(|left, right| left.1.total_cmp(&right.1).then(left.0.cmp(&right.0)));
        // A junction is preferred unless an edge passes clearly closer: no slivers of edge.
        let edge_is_closer = |junction_distance_m: f64| {
            nearest_edge.is_some_and(|(_, edge_distance_m)| junction_distance_m > edge_distance_m + JUNCTION_PREFERENCE_METERS)
        };
        if let Some((id, at, distance_m)) = nearest_junction
            && !edge_is_closer(distance_m)
        {
            return (id, at);
        }
        let Some((edge_index, _)) = nearest_edge else {
            return (self.new_junction(point), point);
        };
        let line = &self.edge_planes[edge_index];
        let Some(projection) = project_onto_polyline(point, line) else {
            return (self.new_junction(point), point);
        };
        let foot = projection.foot;
        let offset_m = offset_along(line, foot);
        if let Some(existing) = self
            .splits_by_edge
            .get(&edge_index)
            .and_then(|splits| splits.iter().find(|split| (split.offset_m - offset_m).abs() <= SPLIT_MERGE_METERS))
        {
            return (existing.junction_id.clone(), existing.point);
        }
        let junction_id = self.new_junction(foot);
        self.splits_by_edge.entry(edge_index).or_default().push(PendingSplit {
            offset_m,
            point: foot,
            junction_id: junction_id.clone(),
        });
        (junction_id, foot)
    }
}

/// Distance along `line` to the point on it nearest `foot`.
fn offset_along(line: &[(f64, f64)], foot: (f64, f64)) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    let mut travelled = 0.0;
    for pair in line.windows(2) {
        let segment = [pair[0], pair[1]];
        if let Some(projection) = project_onto_polyline(foot, &segment)
            && projection.distance_m < best.0
        {
            let along = (projection.foot.0 - pair[0].0).hypot(projection.foot.1 - pair[0].1);
            best = (projection.distance_m, travelled + along);
        }
        travelled += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    }
    best.1
}

fn to_gps_and_pixels(points: &[(f64, f64)], plane: &LocalPlane, transform: &AffineTransform) -> (Vec<[f64; 2]>, Vec<[f64; 2]>, f64) {
    let gps: Vec<[f64; 2]> = points
        .iter()
        .map(|&point| {
            let (latitude, longitude) = plane.to_geo(point);
            [latitude, longitude]
        })
        .collect();
    let pixels = gps
        .iter()
        .map(|&[latitude, longitude]| {
            let (pixel_x, pixel_y) = transform.inverse((latitude, longitude));
            [pixel_x, pixel_y]
        })
        .collect();
    let distance_m = gps
        .windows(2)
        .map(|pair| haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1])))
        .sum();
    (gps, pixels, distance_m)
}

fn push_distinct(points: &mut Vec<(f64, f64)>, point: (f64, f64)) {
    if points.last().is_none_or(|last| (last.0 - point.0).hypot(last.1 - point.1) > 0.05) {
        points.push(point);
    }
}

/// Add the OSM ways `merged` does not show to it (see the module notes). `includes_ski`
/// admits ski runs and lifts; a map that is not a ski map takes only paths and roads. Only the
/// stretches inside the map's footprint are taken: the stored image's geographic rectangle and,
/// for a map rectified from an oblique photo (`rectification`), the ground that photo shows.
pub fn merge_osm_paths(
    merged: &mut MergedGraph,
    transform: &AffineTransform,
    rectification: Option<&Rectification>,
    seed: &[OsmSeedElement],
    tolerance_m: f64,
    includes_ski: bool,
) -> OsmImportSummary {
    let tolerance_m = clamp_tolerance(Some(tolerance_m));
    let footprint = MapFootprint {
        transform,
        width: merged.width as f64,
        height: merged.height as f64,
        rectification,
    };
    let (center_latitude, center_longitude) = footprint.center();
    let plane = LocalPlane::new(center_latitude, center_longitude);

    let way_indices: Vec<usize> = seed
        .iter()
        .enumerate()
        .filter(|(_, element)| element.osm_type == OsmElementType::Way && !element.is_area && element.node_refs.len() >= 2)
        .filter(|(_, element)| match element.feature_class {
            OsmFeatureClass::Path => true,
            OsmFeatureClass::SkiRun | OsmFeatureClass::Lift => includes_ski,
            OsmFeatureClass::Poi => false,
        })
        .map(|(index, _)| index)
        .collect();

    let drawn_edge_indices: Vec<usize> = (0..merged.edges.len()).filter(|&index| is_drawn_path_edge(&merged.edges[index])).collect();
    let edge_planes: Vec<Vec<(f64, f64)>> = drawn_edge_indices
        .iter()
        .map(|&index| {
            merged.edges[index]
                .polyline_gps
                .iter()
                .map(|&[latitude, longitude]| plane.to_plane(latitude, longitude))
                .collect()
        })
        .collect();
    let cell_size_m = tolerance_m.max(20.0);
    let covered_by_map = SegmentIndex::new(edge_planes.clone(), cell_size_m);
    let stretches = find_missing_stretches(seed, &way_indices, &plane, &footprint, &covered_by_map, tolerance_m);
    let mut summary = OsmImportSummary::default();
    if stretches.is_empty() {
        return summary;
    }

    let mut joiner = EndpointJoiner {
        map_id: merged.map_id.clone(),
        tolerance_m,
        junction_points: merged
            .junctions
            .iter()
            .map(|junction| (junction.id.clone(), plane.to_plane(junction.latitude, junction.longitude)))
            .collect(),
        edge_types: drawn_edge_indices.iter().map(|&index| merged.edges[index].edge_type.clone()).collect(),
        edge_index: SegmentIndex::new(edge_planes.clone(), cell_size_m),
        edge_planes,
        junction_by_osm_node: HashMap::new(),
        splits_by_edge: BTreeMap::new(),
        new_junctions: Vec::new(),
    };

    let mut new_edges: Vec<MergedEdge> = Vec::new();
    for stretch in &stretches {
        let element = &seed[stretch.way_index];
        let class = element.feature_class;
        let (Some(&first), Some(&last)) = (stretch.points.first(), stretch.points.last()) else {
            continue;
        };
        let (from_id, from_point) = joiner.junction_for(first, stretch.start_node, class);
        let (to_id, to_point) = joiner.junction_for(last, stretch.end_node, class);
        if from_id == to_id && polyline_length_m(&stretch.points) < MIN_IMPORTED_STRETCH_METERS * 2.0 {
            continue;
        }
        let mut points = vec![from_point];
        for &point in &stretch.points {
            push_distinct(&mut points, point);
        }
        push_distinct(&mut points, to_point);
        if points.len() < 2 {
            continue;
        }
        let (polyline_gps, polyline_px, distance_meters) = to_gps_and_pixels(&points, &plane, transform);
        let (edge_type, kind, difficulty, color, is_step_free, is_bidirectional) = edge_attributes(element);
        summary.paths_added += 1;
        summary.path_length_m += distance_meters;
        new_edges.push(MergedEdge {
            id: format!("{}-osm-w{}-{}", merged.map_id, element.osm_id, stretch.stretch_number),
            from_id,
            to_id,
            edge_type: edge_type.to_string(),
            kind: kind.to_string(),
            difficulty: difficulty.to_string(),
            color: color.map(str::to_string),
            is_step_free,
            is_bridged: false,
            confidence: 1.0,
            is_bidirectional,
            polyline_px,
            polyline_gps,
            distance_meters,
            source: Some(OSM_SOURCE.to_string()),
        });
    }

    for (junction_id, point) in &joiner.new_junctions {
        let (latitude, longitude) = plane.to_geo(*point);
        let (pixel_x, pixel_y) = transform.inverse((latitude, longitude));
        merged.junctions.push(MergedJunction {
            id: junction_id.clone(),
            pixel_coord: [pixel_x, pixel_y],
            latitude,
            longitude,
            is_split_node: true,
        });
    }

    // Cut each joined extracted edge at its joins, in order along it.
    let mut replaced: HashSet<usize> = HashSet::new();
    let mut split_edges: Vec<MergedEdge> = Vec::new();
    for (drawn_index, mut splits) in std::mem::take(&mut joiner.splits_by_edge) {
        let edge_position = drawn_edge_indices[drawn_index];
        let edge = &merged.edges[edge_position];
        let line = &joiner.edge_planes[drawn_index];
        let line_length_m = polyline_length_m(line);
        splits.retain(|split| split.offset_m > 0.5 && split.offset_m < line_length_m - 0.5);
        if splits.is_empty() {
            continue;
        }
        splits.sort_by(|left, right| left.offset_m.total_cmp(&right.offset_m));
        let mut cumulative_m = vec![0.0];
        for pair in line.windows(2) {
            let last = *cumulative_m.last().unwrap_or(&0.0);
            cumulative_m.push(last + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1));
        }
        let mut boundaries: Vec<(f64, String)> = vec![(0.0, edge.from_id.clone())];
        boundaries.extend(splits.iter().map(|split| (split.offset_m, split.junction_id.clone())));
        boundaries.push((line_length_m, edge.to_id.clone()));
        for (part_number, pair) in boundaries.windows(2).enumerate() {
            let points = slice_polyline(line, &cumulative_m, pair[0].0, pair[1].0);
            let (polyline_gps, polyline_px, distance_meters) = to_gps_and_pixels(&points, &plane, transform);
            split_edges.push(MergedEdge {
                id: if part_number == 0 { edge.id.clone() } else { format!("{}-osm-s{part_number}", edge.id) },
                from_id: pair[0].1.clone(),
                to_id: pair[1].1.clone(),
                polyline_gps,
                polyline_px,
                distance_meters,
                ..edge.clone()
            });
        }
        // The cut ends keep the extracted edge's exact vertices.
        replaced.insert(edge_position);
        summary.edges_split += 1;
    }
    if !replaced.is_empty() {
        let mut kept: Vec<MergedEdge> = Vec::with_capacity(merged.edges.len() + split_edges.len());
        for (position, edge) in std::mem::take(&mut merged.edges).into_iter().enumerate() {
            if !replaced.contains(&position) {
                kept.push(edge);
            }
        }
        kept.extend(split_edges);
        merged.edges = kept;
    }
    merged.edges.extend(new_edges);
    summary.path_length_m = (summary.path_length_m * 10.0).round() / 10.0;
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::pixel_to_gps;
    use crate::osm::OsmNodeRef;

    /// 1000 × 1000 px at 1 m/px around (35.0, 139.0), north up.
    fn transform() -> AffineTransform {
        let meters_per_degree_longitude = 111_320.0 * 35.0f64.to_radians().cos();
        pixel_to_gps(
            (0.0, 0.0),
            (35.0 + 500.0 / 111_320.0, 139.0 - 500.0 / meters_per_degree_longitude),
            (1000.0, 1000.0),
            (35.0 - 500.0 / 111_320.0, 139.0 + 500.0 / meters_per_degree_longitude),
        )
        .expect("distinct anchors")
    }

    fn gps_at(pixel_x: f64, pixel_y: f64) -> [f64; 2] {
        let (latitude, longitude) = transform().apply((pixel_x, pixel_y));
        [latitude, longitude]
    }

    fn junction(id: &str, pixel_x: f64, pixel_y: f64) -> MergedJunction {
        let [latitude, longitude] = gps_at(pixel_x, pixel_y);
        MergedJunction {
            id: id.into(),
            pixel_coord: [pixel_x, pixel_y],
            latitude,
            longitude,
            is_split_node: false,
        }
    }

    fn edge(id: &str, from_id: &str, to_id: &str, pixels: &[[f64; 2]]) -> MergedEdge {
        MergedEdge {
            id: id.into(),
            from_id: from_id.into(),
            to_id: to_id.into(),
            edge_type: "PATH_TO".into(),
            kind: "road".into(),
            difficulty: "easy".into(),
            color: None,
            is_step_free: true,
            is_bridged: false,
            confidence: 0.9,
            is_bidirectional: true,
            polyline_px: pixels.to_vec(),
            polyline_gps: pixels.iter().map(|pixel| gps_at(pixel[0], pixel[1])).collect(),
            distance_meters: 0.0,
            source: None,
        }
    }

    fn way(osm_id: i64, nodes: &[(i64, f64, f64)], tags: &[(&str, &str)], feature_class: OsmFeatureClass) -> OsmSeedElement {
        let node_refs: Vec<OsmNodeRef> = nodes
            .iter()
            .map(|&(id, pixel_x, pixel_y)| {
                let [latitude, longitude] = gps_at(pixel_x, pixel_y);
                OsmNodeRef {
                    id,
                    latitude,
                    longitude,
                    version: 1,
                    tags: BTreeMap::new(),
                }
            })
            .collect();
        let middle = node_refs[node_refs.len() / 2].clone();
        OsmSeedElement {
            osm_type: OsmElementType::Way,
            osm_id,
            version: 1,
            changeset: 1,
            tags: tags.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
            feature_class,
            latitude: middle.latitude,
            longitude: middle.longitude,
            node_refs,
            protected_node_ids: Vec::new(),
            relation_ids: Vec::new(),
            is_area: false,
        }
    }

    fn place(osm_id: i64, pixel_x: f64, pixel_y: f64, tags: &[(&str, &str)]) -> OsmSeedElement {
        let [latitude, longitude] = gps_at(pixel_x, pixel_y);
        OsmSeedElement {
            osm_type: OsmElementType::Node,
            osm_id,
            version: 1,
            changeset: 1,
            tags: tags.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
            feature_class: OsmFeatureClass::Poi,
            latitude,
            longitude,
            node_refs: Vec::new(),
            protected_node_ids: Vec::new(),
            relation_ids: Vec::new(),
            is_area: false,
        }
    }

    /// One extracted east–west road along y = 500 from x = 100 to x = 900.
    fn extracted_graph() -> MergedGraph {
        MergedGraph {
            map_id: "map-test".into(),
            width: 1000,
            height: 1000,
            junctions: vec![junction("j-west", 100.0, 500.0), junction("j-east", 900.0, 500.0)],
            pois: Vec::new(),
            edges: vec![edge("e-1", "j-west", "j-east", &[[100.0, 500.0], [500.0, 500.0], [900.0, 500.0]])],
            unsnapped_poi_ids: Vec::new(),
        }
    }

    #[test]
    fn a_way_the_map_already_shows_adds_nothing() {
        let mut merged = extracted_graph();
        let seed = [way(1, &[(11, 100.0, 505.0), (12, 900.0, 505.0)], &[("highway", "residential")], OsmFeatureClass::Path)];
        let summary = merge_osm_paths(&mut merged, &transform(), None, &seed, 25.0, false);
        assert_eq!(summary.paths_added, 0);
        assert_eq!(merged.edges.len(), 1);
    }

    #[test]
    fn a_missing_branch_joins_the_extracted_road_by_splitting_it() {
        let mut merged = extracted_graph();
        // A footway leaving the road at x = 400 and going north to y = 200.
        let seed = [way(2, &[(21, 400.0, 500.0), (22, 400.0, 200.0)], &[("highway", "footway")], OsmFeatureClass::Path)];
        let summary = merge_osm_paths(&mut merged, &transform(), None, &seed, 25.0, false);
        assert_eq!(summary.paths_added, 1);
        assert_eq!(summary.edges_split, 1);
        let imported = merged.edges.iter().find(|edge| edge.source.as_deref() == Some(OSM_SOURCE)).expect("imported edge");
        assert_eq!(imported.kind, "walkway");
        let split_halves: Vec<&MergedEdge> = merged.edges.iter().filter(|edge| edge.id.starts_with("e-1")).collect();
        assert_eq!(split_halves.len(), 2, "the road is cut where the footway joins");
        let join_id = &imported.from_id;
        assert!(split_halves.iter().any(|half| &half.to_id == join_id));
        assert!(split_halves.iter().any(|half| &half.from_id == join_id));
        // The road keeps its ends and its full length.
        let total_m: f64 = split_halves.iter().map(|half| half.distance_meters).sum();
        assert!((total_m - 800.0).abs() < 2.0, "split length {total_m}");
        assert!(imported.distance_meters > 270.0 && imported.distance_meters < 310.0);
    }

    #[test]
    fn crossing_imported_ways_share_one_junction_and_off_map_parts_stay_out() {
        let mut merged = extracted_graph();
        let seed = [
            way(3, &[(31, 200.0, 100.0), (30, 600.0, 100.0), (32, 1400.0, 100.0)], &[("highway", "path")], OsmFeatureClass::Path),
            way(4, &[(30, 600.0, 100.0), (41, 600.0, 300.0)], &[("highway", "steps")], OsmFeatureClass::Path),
        ];
        let summary = merge_osm_paths(&mut merged, &transform(), None, &seed, 25.0, false);
        let imported: Vec<&MergedEdge> = merged.edges.iter().filter(|edge| edge.source.as_deref() == Some(OSM_SOURCE)).collect();
        assert_eq!(summary.paths_added, imported.len());
        let shared: HashSet<&String> = imported
            .iter()
            .filter(|edge| edge.id.contains("-osm-w4-"))
            .flat_map(|edge| [&edge.from_id, &edge.to_id])
            .collect();
        let path_ends: HashSet<&String> = imported
            .iter()
            .filter(|edge| edge.id.contains("-osm-w3-"))
            .flat_map(|edge| [&edge.from_id, &edge.to_id])
            .collect();
        assert!(shared.intersection(&path_ends).count() == 1, "the steps meet the path at node 30");
        // Nothing past the image's east edge (x = 1000).
        for edge in &imported {
            for pixel in &edge.polyline_px {
                assert!(pixel[0] <= 1000.5, "vertex off the map: {pixel:?}");
            }
        }
        assert!(imported.iter().any(|edge| edge.kind == "steps" && !edge.is_step_free));
    }

    #[test]
    fn ski_ways_only_join_ski_maps() {
        let lift = way(5, &[(51, 300.0, 900.0), (52, 300.0, 600.0)], &[("aerialway", "chair_lift")], OsmFeatureClass::Lift);
        let mut town = extracted_graph();
        assert_eq!(merge_osm_paths(&mut town, &transform(), None, std::slice::from_ref(&lift), 25.0, false).paths_added, 0);
        let mut ski = extracted_graph();
        assert_eq!(merge_osm_paths(&mut ski, &transform(), None, &[lift], 25.0, true).paths_added, 1);
        let imported = ski.edges.last().expect("lift edge");
        assert_eq!(imported.edge_type, "LIFT_TO");
        assert!(!imported.is_bidirectional);
    }

    fn existing_poi(id: &str, name: &str, category: &str, pixel_x: f64, pixel_y: f64) -> TrailGraphPoi {
        let [latitude, longitude] = gps_at(pixel_x, pixel_y);
        TrailGraphPoi {
            id: id.into(),
            name: name.into(),
            name_en: None,
            category: category.into(),
            latitude,
            longitude,
            source: None,
        }
    }

    #[test]
    fn places_match_by_name_fill_names_and_the_rest_are_added() {
        let transform = transform();
        let footprint = MapFootprint {
            transform: &transform,
            width: 1000.0,
            height: 1000.0,
            rectification: None,
        };
        let existing = [
            existing_poi("p-park", "行田公園", "park", 300.0, 300.0),
            existing_poi("p-wc", "トイレ", "landmark", 600.0, 600.0),
        ];
        let seed = [
            place(1, 310.0, 305.0, &[("leisure", "park"), ("name", "県立行田公園"), ("name:en", "Gyoda Park")]),
            place(2, 605.0, 600.0, &[("amenity", "toilets")]),
            place(3, 800.0, 200.0, &[("amenity", "cafe"), ("name", "森のカフェ")]),
            place(4, 820.0, 220.0, &[("amenity", "bench")]),
            place(5, 830.0, 230.0, &[("amenity", "toilets")]),
            place(6, 1500.0, 200.0, &[("amenity", "cafe"), ("name", "Off the map")]),
            place(7, 840.0, 240.0, &[("amenity", "drinking_water")]),
        ];
        let import = plan_osm_poi_import("map-test", &existing, &seed, &footprint, 25.0);
        assert_eq!(
            import.name_fills,
            vec![PoiNameFill {
                poi_id: "p-park".into(),
                name: None,
                name_en: Some("Gyoda Park".into()),
            }]
        );
        let added: Vec<(&str, &str)> = import.new_pois.iter().map(|poi| (poi.name.as_str(), poi.category.as_str())).collect();
        assert_eq!(added, vec![("Toilet", "toilet"), ("森のカフェ", "cafe")]);
        assert_eq!(import.new_pois[0].id, "map-test-osm-node-5");

        // A second merge finds its own POIs and adds nothing again.
        let mut after: Vec<TrailGraphPoi> = existing.to_vec();
        after.extend(import.new_pois.iter().map(|poi| TrailGraphPoi {
            id: poi.id.clone(),
            name: poi.name.clone(),
            name_en: poi.name_en.clone(),
            category: poi.category.clone(),
            latitude: poi.latitude,
            longitude: poi.longitude,
            source: Some(OSM_SOURCE.into()),
        }));
        assert!(plan_osm_poi_import("map-test", &after, &seed, &footprint, 25.0).new_pois.is_empty());
    }

    #[test]
    fn a_rectified_map_takes_only_the_ground_its_photo_shows() {
        // Togakushi ski panorama rectified from 13 pins (the client's Map view fixture).
        let model: crate::rectify::RectificationModel =
            serde_json::from_str(include_str!("../web/js/test/fixtures/togakushi-rectification.json")).expect("model");
        let rectification = Rectification::from_model(&model).expect("rectification");
        let transform = rectification.transform();
        let rectangle_only = MapFootprint {
            transform: &transform,
            width: rectification.width as f64,
            height: rectification.height as f64,
            rectification: None,
        };
        let photo_footprint = MapFootprint {
            rectification: Some(&rectification),
            ..rectangle_only
        };
        for pin in &model.control_points {
            assert!(photo_footprint.contains(pin.gps[0], pin.gps[1]), "pin {:?} is on the photo", pin.gps);
        }
        // The north-up rectangle holds ground the oblique photo does not show (beyond its
        // horizon or its edges): OSM ways there are not part of the map.
        let grid_side = 40;
        let mut unseen_inside_rectangle = 0;
        for row in 0..=grid_side {
            for column in 0..=grid_side {
                let pixel = (
                    rectification.width as f64 * column as f64 / grid_side as f64,
                    rectification.height as f64 * row as f64 / grid_side as f64,
                );
                let (latitude, longitude) = transform.apply(pixel);
                if !rectangle_only.contains(latitude, longitude) {
                    continue;
                }
                if !photo_footprint.contains(latitude, longitude) {
                    unseen_inside_rectangle += 1;
                    assert!(!rectification.shows_gps([latitude, longitude]));
                }
            }
        }
        assert!(unseen_inside_rectangle > 0, "the rectangle should hold ground the photo does not show");
        let far_away = transform.apply((-5.0 * rectification.width as f64, -5.0 * rectification.height as f64));
        assert!(!photo_footprint.contains(far_away.0, far_away.1));
    }

    #[test]
    fn a_generic_label_takes_the_osm_name() {
        let transform = transform();
        let footprint = MapFootprint {
            transform: &transform,
            width: 1000.0,
            height: 1000.0,
            rectification: None,
        };
        let existing = [existing_poi("p-wc", "トイレ", "landmark", 600.0, 600.0)];
        let seed = [place(2, 605.0, 600.0, &[("amenity", "toilets"), ("name", "中央公衆トイレ")])];
        let import = plan_osm_poi_import("map-test", &existing, &seed, &footprint, 25.0);
        assert_eq!(import.name_fills.len(), 1);
        assert_eq!(import.name_fills[0].name.as_deref(), Some("中央公衆トイレ"));
        assert!(import.new_pois.is_empty());
    }
}
