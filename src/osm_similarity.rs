//! Similarity check: how far the trails traced from a map's photo agree with OpenStreetMap.
//!
//! The check is read-only and never proposes an edit to OSM. OpenStreetMap does not accept
//! lines traced from copyrighted maps, so a trail the photo shows and OSM lacks is only a
//! *trail to check on the ground*: someone has to walk it before it can be mapped.
//!
//! How it works:
//!
//! - **Tolerance**: twice the map's georeference error. The error is given by the caller or
//!   estimated from the data: the median distance from the traced trails to the nearest OSM way
//!   of their kind, re-measured within a shrinking radius so unrelated ways nearby drop out.
//! - **Map → OSM**: every traced edge (paths, ski runs, lifts; never the edges the OSM merge
//!   added) is sampled every `SAMPLE_STEP_METERS`. At least `CONFIRMED_MIN_COVERAGE` of its
//!   samples within the tolerance of an OSM way of its kind makes it `confirmed`, less than
//!   `MISSING_MAX_COVERAGE` makes it `not_in_osm`, anything between is `partial`.
//! - **Trails to check**: the stretches of samples with no OSM way near them, joined across
//!   the nodes where they meet, that reach OSM at two ends or more (a stretch ending beside a
//!   sample along OSM, or at a node of an OSM-merged edge or of an edge that ends on OSM).
//!   Traced edges rarely start and end where OSM ways do, so the check works on stretches, not
//!   whole edges. A stretch with a loose end is more often a tracing artefact than a trail, so
//!   it is only counted as `unconfirmed`. Stretches shorter than `MIN_CHECK_TRAIL_LENGTH_METERS`
//!   are ignored.
//! - **OSM → map**: OSM ways of the kinds the map draws, inside the photo's footprint, sampled
//!   the same way against the traced trails. Ways the photo does not show are listed.
//! - **Scores**: `precision` (share of the traced length OSM has), `recall` (share of OSM's
//!   length inside the footprint the photo shows) and their harmonic mean, `agreement`.
//! - **Detection check**: up to `MAX_HIDDEN_WAYS` OSM ways that the map does show, that join
//!   other OSM ways at both ends, that no other way runs alongside and that are long enough to
//!   leave a stretch of `MIN_CHECK_TRAIL_LENGTH_METERS` beyond the tolerance at each end, are
//!   hidden one at a time. The check runs again each time and counts how many come back as
//!   trails to check: the recall of the "missing from OSM" detector on this very map.
//!
//! Pure: no RelateDB, no network.

use crate::graph::GeoBounds;
use crate::osm::{
    feature_class_for_edge, highway_values_for_kind, polyline_length_m, sample_polyline, LocalPlane, OsmElementType,
    OsmFeatureClass, OsmSeedElement,
};
use crate::osm_diff::{SegmentIndex, TrailGraphPath, OSM_SOURCE};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Spacing of the points compared along trails and ways.
pub const SAMPLE_STEP_METERS: f64 = 10.0;
/// Share of a trail within the tolerance of OSM that confirms it.
pub const CONFIRMED_MIN_COVERAGE: f64 = 0.8;
/// A trail with less than this share near OSM is missing from OSM.
pub const MISSING_MAX_COVERAGE: f64 = 0.2;
/// The tolerance is this many times the georeference error.
pub const TOLERANCE_PER_GEOREFERENCE_ERROR: f64 = 2.0;
/// Georeference error used when the map has too little overlap with OSM to estimate it.
pub const DEFAULT_GEOREFERENCE_ERROR_METERS: f64 = 10.0;
/// Bounds of an estimated georeference error.
pub const MIN_GEOREFERENCE_ERROR_METERS: f64 = 4.0;
pub const MAX_GEOREFERENCE_ERROR_METERS: f64 = 40.0;
/// Bounds of a georeference error or tolerance the caller gives.
pub const MIN_GIVEN_TOLERANCE_METERS: f64 = 3.0;
pub const MAX_GIVEN_TOLERANCE_METERS: f64 = 200.0;
/// First search radius of the estimate.
pub const ESTIMATE_SEARCH_RADIUS_METERS: f64 = 60.0;
/// Fewer samples near OSM than this and the error is not estimated.
pub const MIN_ESTIMATE_SAMPLES: usize = 20;
/// Shorter runs are not offered as trails to check.
pub const MIN_CHECK_TRAIL_LENGTH_METERS: f64 = 40.0;
/// Shorter OSM ways (inside the footprint) are not listed as missing from the map.
pub const MIN_LISTED_OSM_WAY_LENGTH_METERS: f64 = 30.0;
/// Longest lists in a report; the counts still cover everything.
pub const MAX_LISTED_ITEMS: usize = 100;
/// Most OSM ways the detection check hides.
pub const MAX_HIDDEN_WAYS: usize = 30;
/// A hidden way counts as found when this share of the trail along it comes back to check.
pub const HIDDEN_WAY_FOUND_SHARE: f64 = 0.5;
/// A way can be hidden only when this share of its length has map samples along it alone.
pub const HIDDEN_WAY_MIN_EXCLUSIVE_SHARE: f64 = 0.5;

/// What the check compares.
pub struct SimilarityInput<'a> {
    /// The map's bounds; their centre is the origin of the local plane.
    pub bounds: GeoBounds,
    pub paths: &'a [TrailGraphPath],
    pub seed: &'a [OsmSeedElement],
    /// The map's georeference error, when the caller knows it.
    pub georeference_error_m: Option<f64>,
    /// A match distance to use as is (overrides `georeference_error_m`).
    pub tolerance_m: Option<f64>,
    /// Whether `(latitude, longitude)` is ground the map's photo shows.
    pub is_on_map: &'a dyn Fn(f64, f64) -> bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrailAgreement {
    Confirmed,
    Partial,
    NotInOsm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeoreferenceErrorSource {
    /// From the request.
    Given,
    /// Measured on this map's overlap with OSM.
    Estimated,
    /// Too little overlap to measure: `DEFAULT_GEOREFERENCE_ERROR_METERS`.
    Default,
}

/// Number of traced edges in each state.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TrailCounts {
    pub confirmed: usize,
    pub partial: usize,
    pub not_in_osm: usize,
}

/// Stretches of traced trails OSM lacks, joined into one trail that meets OSM at two ends or more.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrailToCheck {
    /// `check:{first edge id}:{first sample}`.
    pub id: String,
    pub feature_class: OsmFeatureClass,
    /// The edges' kind (`trail`, `walkway`, a ski difficulty's run…), the most common one.
    pub kind: String,
    pub path_ids: Vec<String>,
    pub length_m: f64,
    /// Where it joins the OSM network.
    pub joins: usize,
    /// `[[lat, lon], …]` per stretch.
    pub lines: Vec<Vec<[f64; 2]>>,
    pub latitude: f64,
    pub longitude: f64,
    pub summary: String,
}

/// An OSM way inside the photo's footprint that the traced trails do not follow.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OsmWayNotOnMap {
    /// `osm:way/{id}`.
    pub id: String,
    pub osm_id: i64,
    pub feature_class: OsmFeatureClass,
    pub name: Option<String>,
    /// `highway`, `piste:type` or `aerialway` value.
    pub kind: Option<String>,
    /// Length inside the footprint.
    pub length_m: f64,
    /// Share of it (inside the footprint) along a traced trail.
    pub coverage: f64,
    /// The map already has it from the OSM merge (not from the photo).
    pub added_from_osm: bool,
    pub line: Vec<[f64; 2]>,
    pub latitude: f64,
    pub longitude: f64,
    pub summary: String,
}

/// A hidden OSM way the check did not find again.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MissedWay {
    pub osm_id: i64,
    pub name: Option<String>,
    pub length_m: f64,
}

/// Recall of the "missing from OSM" detector, measured by hiding OSM ways the map shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DetectionCheck {
    pub hidden: usize,
    pub found: usize,
    pub recall: f64,
    pub missed: Vec<MissedWay>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SimilarityReport {
    pub georeference_error_m: f64,
    pub georeference_error_source: GeoreferenceErrorSource,
    pub tolerance_m: f64,
    pub sample_step_m: f64,
    /// Traced length compared, and the part of it within the tolerance of OSM.
    pub map_length_m: f64,
    pub map_length_on_osm_m: f64,
    /// OSM length of the kinds the map draws inside its footprint, and the part the photo shows.
    pub osm_length_m: f64,
    pub osm_length_on_map_m: f64,
    /// Share of the traced trails OSM has.
    pub precision: Option<f64>,
    /// Share of OSM's trails (inside the footprint) the traced map shows.
    pub recall: Option<f64>,
    /// Harmonic mean of precision and recall.
    pub agreement: Option<f64>,
    pub trail_counts: TrailCounts,
    pub trails_to_check_count: usize,
    pub trails_to_check_length_m: f64,
    /// Longest first, at most `MAX_LISTED_ITEMS`.
    pub trails_to_check: Vec<TrailToCheck>,
    /// Stretches OSM lacks that do not join OSM at two ends (often tracing artefacts).
    pub unconfirmed_count: usize,
    pub unconfirmed_length_m: f64,
    pub osm_ways_compared: usize,
    pub osm_ways_not_on_map_count: usize,
    /// Longest first, at most `MAX_LISTED_ITEMS`.
    pub osm_ways_not_on_map: Vec<OsmWayNotOnMap>,
    pub detection_check: Option<DetectionCheck>,
}

/// A traced edge with its samples.
struct TracedTrail {
    path_index: usize,
    class: OsmFeatureClass,
    length_m: f64,
    /// Sample positions in plane metres, from the `from` node to the `to` node.
    samples: Vec<(f64, f64)>,
    /// Per sample: the OSM ways (indices into the compared ways) within the tolerance.
    sample_hits: Vec<Vec<usize>>,
}

/// A linear OSM way.
struct ComparedWay {
    seed_index: usize,
    class: OsmFeatureClass,
    plane_line: Vec<(f64, f64)>,
    length_m: f64,
}

/// A stretch of one traced edge with no OSM way near it: samples `first..=last`.
struct Gap {
    traced_index: usize,
    first: usize,
    last: usize,
}

/// The state of every traced trail for one set of hidden ways.
struct Classification {
    coverage: Vec<f64>,
    agreement: Vec<TrailAgreement>,
    checks: Vec<CheckRun>,
    /// Per traced edge and sample: part of a trail to check.
    is_in_check: Vec<Vec<bool>>,
    unconfirmed_count: usize,
    unconfirmed_length_m: f64,
}

/// Gaps joined into one trail to check.
struct CheckRun {
    gaps: Vec<Gap>,
    joins: usize,
    length_m: f64,
}

/// A polyline in plane metres.
type PlaneLine = Vec<(f64, f64)>;

const LINEAR_CLASSES: [OsmFeatureClass; 3] = [OsmFeatureClass::Path, OsmFeatureClass::SkiRun, OsmFeatureClass::Lift];

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

fn to_lat_lon_list(polyline: &[(f64, f64)]) -> Vec<[f64; 2]> {
    polyline.iter().map(|&(latitude, longitude)| [latitude, longitude]).collect()
}

fn way_kind(element: &OsmSeedElement) -> Option<String> {
    ["highway", "piste:type", "aerialway"]
        .iter()
        .find_map(|key| element.tags.get(*key).cloned())
}

fn class_word(class: OsmFeatureClass) -> &'static str {
    match class {
        OsmFeatureClass::Path => "path",
        OsmFeatureClass::SkiRun => "ski run",
        OsmFeatureClass::Lift => "lift",
        OsmFeatureClass::Poi => "place",
    }
}

/// Typical distance between the traced trails and OSM: the median nearest distance, measured
/// again within three times the last estimate so far-off ways stop weighing on it.
fn estimate_georeference_error(nearest_distances: &[f64]) -> Option<f64> {
    if nearest_distances.len() < MIN_ESTIMATE_SAMPLES {
        return None;
    }
    let mut radius_m = ESTIMATE_SEARCH_RADIUS_METERS;
    let mut estimate_m = None;
    for _ in 0..4 {
        let mut within: Vec<f64> = nearest_distances.iter().copied().filter(|distance| *distance <= radius_m).collect();
        if within.len() < MIN_ESTIMATE_SAMPLES {
            break;
        }
        let current = median(&mut within)?;
        estimate_m = Some(current);
        radius_m = (3.0 * current).max(3.0 * MIN_GEOREFERENCE_ERROR_METERS);
    }
    estimate_m.map(|value| value.clamp(MIN_GEOREFERENCE_ERROR_METERS, MAX_GEOREFERENCE_ERROR_METERS))
}

/// Simple union-find over traced-trail indices.
struct DisjointSets {
    parents: Vec<usize>,
}

impl DisjointSets {
    fn new(size: usize) -> Self {
        Self { parents: (0..size).collect() }
    }

    fn root(&mut self, item: usize) -> usize {
        let mut current = item;
        while self.parents[current] != current {
            self.parents[current] = self.parents[self.parents[current]];
            current = self.parents[current];
        }
        current
    }

    fn join(&mut self, left: usize, right: usize) {
        let (left_root, right_root) = (self.root(left), self.root(right));
        if left_root != right_root {
            self.parents[left_root.max(right_root)] = left_root.min(right_root);
        }
    }
}

struct Checker<'a> {
    input: &'a SimilarityInput<'a>,
    traced: Vec<TracedTrail>,
    ways: Vec<ComparedWay>,
    /// Node ids of the edges the OSM merge added: they are on OSM by construction.
    merged_nodes: HashSet<&'a str>,
}

impl Checker<'_> {
    fn path(&self, traced_index: usize) -> &TrailGraphPath {
        &self.input.paths[self.traced[traced_index].path_index]
    }

    /// Length of samples `first..=last` of a traced edge, with half the step to each covered
    /// neighbour (the gap starts and ends halfway between a far and a near sample).
    fn gap_length_m(&self, gap: &Gap) -> f64 {
        let samples = &self.traced[gap.traced_index].samples;
        let distance = |from: usize, to: usize| (samples[to].0 - samples[from].0).hypot(samples[to].1 - samples[from].1);
        let mut length_m: f64 = (gap.first..gap.last).map(|index| distance(index, index + 1)).sum();
        if gap.first > 0 {
            length_m += distance(gap.first - 1, gap.first) / 2.0;
        }
        if gap.last + 1 < samples.len() {
            length_m += distance(gap.last, gap.last + 1) / 2.0;
        }
        length_m
    }

    fn classify(&self, hidden: &HashSet<usize>) -> Classification {
        let covered: Vec<Vec<bool>> = self
            .traced
            .iter()
            .map(|trail| {
                trail
                    .sample_hits
                    .iter()
                    .map(|hits| hits.iter().any(|way| !hidden.contains(way)))
                    .collect()
            })
            .collect();
        let mut coverage = Vec::with_capacity(self.traced.len());
        let mut agreement = Vec::with_capacity(self.traced.len());
        for flags in &covered {
            let share = flags.iter().filter(|flag| **flag).count() as f64 / flags.len().max(1) as f64;
            coverage.push(share);
            agreement.push(if share >= CONFIRMED_MIN_COVERAGE {
                TrailAgreement::Confirmed
            } else if share < MISSING_MAX_COVERAGE {
                TrailAgreement::NotInOsm
            } else {
                TrailAgreement::Partial
            });
        }

        // Nodes on OSM's network: ends of edges the OSM merge added, and ends of traced edges
        // (of any class) that lie along OSM.
        let mut network_nodes: HashSet<&str> = self.merged_nodes.clone();
        for (traced_index, flags) in covered.iter().enumerate() {
            let path = self.path(traced_index);
            if flags.first() == Some(&true) {
                network_nodes.insert(path.from_id.as_str());
            }
            if flags.last() == Some(&true) {
                network_nodes.insert(path.to_id.as_str());
            }
        }

        // Every stretch of a traced edge with no OSM way near it.
        let mut gaps: Vec<Gap> = Vec::new();
        for (traced_index, flags) in covered.iter().enumerate() {
            let mut start: Option<usize> = None;
            for (sample_index, &is_covered) in flags.iter().enumerate() {
                match (is_covered, start) {
                    (false, None) => start = Some(sample_index),
                    (true, Some(first)) => {
                        gaps.push(Gap {
                            traced_index,
                            first,
                            last: sample_index - 1,
                        });
                        start = None;
                    }
                    _ => {}
                }
            }
            if let Some(first) = start {
                gaps.push(Gap {
                    traced_index,
                    first,
                    last: flags.len() - 1,
                });
            }
        }

        // Gaps that reach a node continue into the gaps of the other edges there.
        let mut sets = DisjointSets::new(gaps.len());
        let mut first_gap_at_node: HashMap<&str, usize> = HashMap::new();
        for (gap_index, gap) in gaps.iter().enumerate() {
            let path = self.path(gap.traced_index);
            let sample_count = self.traced[gap.traced_index].samples.len();
            let mut touched_nodes = Vec::new();
            if gap.first == 0 {
                touched_nodes.push(path.from_id.as_str());
            }
            if gap.last + 1 == sample_count {
                touched_nodes.push(path.to_id.as_str());
            }
            for node in touched_nodes {
                match first_gap_at_node.get(node) {
                    Some(&other) => sets.join(other, gap_index),
                    None => {
                        first_gap_at_node.insert(node, gap_index);
                    }
                }
            }
        }
        let mut members_by_root: HashMap<usize, Vec<usize>> = HashMap::new();
        for gap_index in 0..gaps.len() {
            members_by_root.entry(sets.root(gap_index)).or_default().push(gap_index);
        }
        let mut groups: Vec<Vec<usize>> = members_by_root.into_values().collect();
        groups.sort();

        let mut gap_slots: Vec<Option<Gap>> = gaps.into_iter().map(Some).collect();
        let mut checks = Vec::new();
        let mut is_in_check: Vec<Vec<bool>> = covered.iter().map(|flags| vec![false; flags.len()]).collect();
        let mut unconfirmed_count = 0;
        let mut unconfirmed_length_m = 0.0;
        for members in groups {
            let group: Vec<Gap> = members.into_iter().filter_map(|gap_index| gap_slots[gap_index].take()).collect();
            // A join is a gap end beside a sample along OSM, or a node on OSM's network.
            let mut joins = 0;
            let mut joined_nodes: BTreeSet<&str> = BTreeSet::new();
            let mut length_m = 0.0;
            let mut is_all_bridged = true;
            for gap in &group {
                let path = self.path(gap.traced_index);
                let sample_count = self.traced[gap.traced_index].samples.len();
                length_m += self.gap_length_m(gap);
                is_all_bridged &= path.is_bridged;
                if gap.first > 0 {
                    joins += 1;
                } else if network_nodes.contains(path.from_id.as_str()) {
                    joined_nodes.insert(path.from_id.as_str());
                }
                if gap.last + 1 < sample_count {
                    joins += 1;
                } else if network_nodes.contains(path.to_id.as_str()) {
                    joined_nodes.insert(path.to_id.as_str());
                }
            }
            joins += joined_nodes.len();
            if length_m < MIN_CHECK_TRAIL_LENGTH_METERS || is_all_bridged {
                continue;
            }
            if joins >= 2 {
                for gap in &group {
                    for flag in &mut is_in_check[gap.traced_index][gap.first..=gap.last] {
                        *flag = true;
                    }
                }
                checks.push(CheckRun {
                    gaps: group,
                    joins,
                    length_m,
                });
            } else {
                unconfirmed_count += 1;
                unconfirmed_length_m += length_m;
            }
        }
        Classification {
            coverage,
            agreement,
            checks,
            is_in_check,
            unconfirmed_count,
            unconfirmed_length_m,
        }
    }

    fn trail_to_check(&self, plane: &LocalPlane, run: &CheckRun) -> TrailToCheck {
        let mut kind_lengths: HashMap<&str, f64> = HashMap::new();
        let mut path_ids: Vec<String> = Vec::new();
        let mut lines: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut longest: Option<(f64, (f64, f64))> = None;
        for gap in &run.gaps {
            let trail = &self.traced[gap.traced_index];
            let path = self.path(gap.traced_index);
            let length_m = self.gap_length_m(gap);
            *kind_lengths.entry(path.kind.as_str()).or_default() += length_m;
            if !path_ids.contains(&path.id) {
                path_ids.push(path.id.clone());
            }
            // The drawn line runs halfway to the covered neighbours, like the gap's length.
            let mut points: Vec<(f64, f64)> = Vec::new();
            if gap.first > 0 {
                let (before, at) = (trail.samples[gap.first - 1], trail.samples[gap.first]);
                points.push(((before.0 + at.0) / 2.0, (before.1 + at.1) / 2.0));
            }
            points.extend_from_slice(&trail.samples[gap.first..=gap.last]);
            if gap.last + 1 < trail.samples.len() {
                let (at, after) = (trail.samples[gap.last], trail.samples[gap.last + 1]);
                points.push(((at.0 + after.0) / 2.0, (at.1 + after.1) / 2.0));
            }
            let middle = points[points.len() / 2];
            if longest.is_none_or(|(best_length_m, _)| length_m > best_length_m) {
                longest = Some((length_m, middle));
            }
            lines.push(
                points
                    .iter()
                    .map(|&point| {
                        let (latitude, longitude) = plane.to_geo(point);
                        [latitude, longitude]
                    })
                    .collect(),
            );
        }
        let kind = kind_lengths
            .into_iter()
            .max_by(|left, right| left.1.total_cmp(&right.1).then(right.0.cmp(left.0)))
            .map(|(kind, _)| kind.to_string())
            .unwrap_or_default();
        let class = self.traced[run.gaps[0].traced_index].class;
        let (latitude, longitude) = plane.to_geo(longest.map_or((0.0, 0.0), |(_, middle)| middle));
        let word = if kind.is_empty() { class_word(class).to_string() } else { kind.replace('_', " ") };
        let first = &run.gaps[0];
        TrailToCheck {
            id: format!("check:{}:{}", self.path(first.traced_index).id, first.first),
            feature_class: class,
            kind,
            path_ids,
            length_m: run.length_m,
            joins: run.joins,
            lines,
            latitude,
            longitude,
            summary: format!(
                "{word}, {:.0} m: joins OSM at {} points but OSM has no {} along it",
                run.length_m,
                run.joins,
                class_word(class)
            ),
        }
    }
}

/// Run the similarity check (see the module docs).
pub fn check_similarity(input: &SimilarityInput) -> SimilarityReport {
    let plane = LocalPlane::new(input.bounds.center_lat, input.bounds.center_lon);

    // ------------------------------------------------------------ the two sides
    let mut traced_lines: Vec<(usize, OsmFeatureClass, PlaneLine)> = Vec::new();
    let mut merged_lines: Vec<(OsmFeatureClass, PlaneLine)> = Vec::new();
    let mut merged_nodes: HashSet<&str> = HashSet::new();
    for (path_index, path) in input.paths.iter().enumerate() {
        if path.polyline.len() < 2 {
            continue;
        }
        let Some(class) = feature_class_for_edge(&path.edge_type, &path.kind) else {
            continue;
        };
        let plane_line = plane.polyline_to_plane(&path.polyline);
        if path.source.as_deref() == Some(OSM_SOURCE) {
            merged_nodes.insert(path.from_id.as_str());
            merged_nodes.insert(path.to_id.as_str());
            merged_lines.push((class, plane_line));
        } else {
            traced_lines.push((path_index, class, plane_line));
        }
    }
    let ways: Vec<ComparedWay> = input
        .seed
        .iter()
        .enumerate()
        .filter(|(_, element)| {
            element.osm_type == OsmElementType::Way
                && !element.is_area
                && element.node_refs.len() >= 2
                && LINEAR_CLASSES.contains(&element.feature_class)
        })
        .map(|(seed_index, element)| {
            let plane_line = plane.polyline_to_plane(&element.geometry());
            ComparedWay {
                seed_index,
                class: element.feature_class,
                length_m: polyline_length_m(&plane_line),
                plane_line,
            }
        })
        .collect();

    // One segment index of OSM ways per class; `way_of_line[class][line]` is the way's index.
    let build_way_index = |cell_size_m: f64| -> HashMap<OsmFeatureClass, (Vec<usize>, SegmentIndex)> {
        LINEAR_CLASSES
            .iter()
            .map(|&class| {
                let members: Vec<usize> = (0..ways.len()).filter(|&index| ways[index].class == class).collect();
                let lines = members.iter().map(|&index| ways[index].plane_line.clone()).collect();
                (class, (members, SegmentIndex::new(lines, cell_size_m)))
            })
            .collect()
    };

    let traced_samples: Vec<Vec<(f64, f64)>> = traced_lines
        .iter()
        .map(|(_, _, plane_line)| sample_polyline(plane_line, SAMPLE_STEP_METERS))
        .collect();

    // ------------------------------------------------------------ tolerance
    let given_tolerance = input.tolerance_m.filter(|value| value.is_finite() && *value > 0.0);
    let given_error = input.georeference_error_m.filter(|value| value.is_finite() && *value > 0.0);
    let (georeference_error_m, georeference_error_source, tolerance_m) = if let Some(tolerance) = given_tolerance {
        let tolerance = tolerance.clamp(MIN_GIVEN_TOLERANCE_METERS, MAX_GIVEN_TOLERANCE_METERS);
        (tolerance / TOLERANCE_PER_GEOREFERENCE_ERROR, GeoreferenceErrorSource::Given, tolerance)
    } else if let Some(error) = given_error {
        let tolerance = (error * TOLERANCE_PER_GEOREFERENCE_ERROR).clamp(MIN_GIVEN_TOLERANCE_METERS, MAX_GIVEN_TOLERANCE_METERS);
        (tolerance / TOLERANCE_PER_GEOREFERENCE_ERROR, GeoreferenceErrorSource::Given, tolerance)
    } else {
        let search_index = build_way_index(ESTIMATE_SEARCH_RADIUS_METERS);
        let mut nearest_distances = Vec::new();
        for ((_, class, _), samples) in traced_lines.iter().zip(&traced_samples) {
            let (_, index) = &search_index[class];
            for &sample in samples {
                let nearest = index
                    .lines_within(sample, ESTIMATE_SEARCH_RADIUS_METERS)
                    .into_values()
                    .fold(f64::INFINITY, f64::min);
                if nearest.is_finite() {
                    nearest_distances.push(nearest);
                }
            }
        }
        match estimate_georeference_error(&nearest_distances) {
            Some(error) => (error, GeoreferenceErrorSource::Estimated, error * TOLERANCE_PER_GEOREFERENCE_ERROR),
            None => (
                DEFAULT_GEOREFERENCE_ERROR_METERS,
                GeoreferenceErrorSource::Default,
                DEFAULT_GEOREFERENCE_ERROR_METERS * TOLERANCE_PER_GEOREFERENCE_ERROR,
            ),
        }
    };

    // ------------------------------------------------------------ map → OSM
    let way_index = build_way_index(tolerance_m.max(20.0));
    let hits_near = |class: OsmFeatureClass, point: (f64, f64)| -> Vec<usize> {
        let (members, index) = &way_index[&class];
        let mut hits: Vec<usize> = index.lines_within(point, tolerance_m).into_keys().map(|line| members[line]).collect();
        hits.sort_unstable();
        hits
    };
    let traced: Vec<TracedTrail> = traced_lines
        .iter()
        .zip(&traced_samples)
        .map(|((path_index, class, plane_line), samples)| TracedTrail {
            path_index: *path_index,
            class: *class,
            length_m: polyline_length_m(plane_line),
            sample_hits: samples.iter().map(|&sample| hits_near(*class, sample)).collect(),
            samples: samples.clone(),
        })
        .collect();
    let checker = Checker {
        input,
        traced,
        ways,
        merged_nodes,
    };
    let baseline = checker.classify(&HashSet::new());

    let map_length_m: f64 = checker.traced.iter().map(|trail| trail.length_m).sum();
    let map_length_on_osm_m: f64 = checker
        .traced
        .iter()
        .zip(&baseline.coverage)
        .map(|(trail, share)| trail.length_m * share)
        .sum();
    let mut trail_counts = TrailCounts::default();
    for state in &baseline.agreement {
        match state {
            TrailAgreement::Confirmed => trail_counts.confirmed += 1,
            TrailAgreement::Partial => trail_counts.partial += 1,
            TrailAgreement::NotInOsm => trail_counts.not_in_osm += 1,
        }
    }
    let mut trails_to_check: Vec<TrailToCheck> = baseline.checks.iter().map(|run| checker.trail_to_check(&plane, run)).collect();
    trails_to_check.sort_by(|left, right| right.length_m.total_cmp(&left.length_m).then_with(|| left.id.cmp(&right.id)));
    let trails_to_check_count = trails_to_check.len();
    let trails_to_check_length_m = trails_to_check.iter().map(|trail| trail.length_m).sum();
    trails_to_check.truncate(MAX_LISTED_ITEMS);

    // ------------------------------------------------------------ OSM → map
    let mut drawn_classes: HashSet<OsmFeatureClass> = HashSet::new();
    let mut drawn_highways: BTreeSet<&'static str> = BTreeSet::new();
    for trail in &checker.traced {
        drawn_classes.insert(trail.class);
        if trail.class == OsmFeatureClass::Path {
            drawn_highways.extend(highway_values_for_kind(&input.paths[trail.path_index].kind).iter().copied());
        }
    }
    let line_index_of = |lines: Vec<Vec<(f64, f64)>>| SegmentIndex::new(lines, tolerance_m.max(20.0));
    let traced_index_by_class: HashMap<OsmFeatureClass, SegmentIndex> = LINEAR_CLASSES
        .iter()
        .map(|&class| {
            let lines = traced_lines
                .iter()
                .filter(|(_, line_class, _)| *line_class == class)
                .map(|(_, _, line)| line.clone())
                .collect();
            (class, line_index_of(lines))
        })
        .collect();
    let merged_index_by_class: HashMap<OsmFeatureClass, SegmentIndex> = LINEAR_CLASSES
        .iter()
        .map(|&class| {
            let lines = merged_lines
                .iter()
                .filter(|(line_class, _)| *line_class == class)
                .map(|(_, line)| line.clone())
                .collect();
            (class, line_index_of(lines))
        })
        .collect();

    let mut osm_length_m = 0.0;
    let mut osm_length_on_map_m = 0.0;
    let mut osm_ways_compared = 0;
    let mut osm_ways_not_on_map: Vec<OsmWayNotOnMap> = Vec::new();
    // Per compared way: (share of it inside the footprint, coverage by the traced trails).
    let mut way_shown: HashMap<usize, (f64, f64)> = HashMap::new();
    for (way_index_in_list, way) in checker.ways.iter().enumerate() {
        if !drawn_classes.contains(&way.class) {
            continue;
        }
        let element = &input.seed[way.seed_index];
        if way.class == OsmFeatureClass::Path
            && !element.tags.get("highway").is_some_and(|highway| drawn_highways.contains(highway.as_str()))
        {
            continue;
        }
        let samples = sample_polyline(&way.plane_line, SAMPLE_STEP_METERS);
        let inside: Vec<(f64, f64)> = samples
            .iter()
            .copied()
            .filter(|&sample| {
                let (latitude, longitude) = plane.to_geo(sample);
                (input.is_on_map)(latitude, longitude)
            })
            .collect();
        if inside.is_empty() {
            continue;
        }
        osm_ways_compared += 1;
        let inside_share = inside.len() as f64 / samples.len().max(1) as f64;
        let inside_length_m = way.length_m * inside_share;
        let traced_index = &traced_index_by_class[&way.class];
        let covered = inside.iter().filter(|&&sample| !traced_index.lines_within(sample, tolerance_m).is_empty()).count();
        let coverage = covered as f64 / inside.len() as f64;
        way_shown.insert(way_index_in_list, (inside_share, coverage));
        osm_length_m += inside_length_m;
        osm_length_on_map_m += inside_length_m * coverage;
        if coverage < MISSING_MAX_COVERAGE && inside_length_m >= MIN_LISTED_OSM_WAY_LENGTH_METERS {
            let merged_index = &merged_index_by_class[&way.class];
            let merged_covered = inside
                .iter()
                .filter(|&&sample| !merged_index.lines_within(sample, tolerance_m).is_empty())
                .count();
            let added_from_osm = merged_covered as f64 / inside.len() as f64 >= 0.5;
            let name = element.name().map(str::to_string);
            let kind = way_kind(element);
            let word = kind.clone().map(|value| value.replace('_', " ")).unwrap_or_else(|| class_word(way.class).to_string());
            let display = name.as_deref().map(|value| format!(" “{value}”")).unwrap_or_default();
            osm_ways_not_on_map.push(OsmWayNotOnMap {
                id: format!("osm:way/{}", element.osm_id),
                osm_id: element.osm_id,
                feature_class: way.class,
                name,
                kind,
                length_m: inside_length_m,
                coverage,
                added_from_osm,
                line: to_lat_lon_list(&element.geometry()),
                latitude: element.latitude,
                longitude: element.longitude,
                summary: format!(
                    "OSM {word}{display}, {inside_length_m:.0} m: not traced from the photo{}",
                    if added_from_osm { " (the map has it from the OSM merge)" } else { "" }
                ),
            });
        }
    }
    osm_ways_not_on_map.sort_by(|left, right| right.length_m.total_cmp(&left.length_m).then(left.osm_id.cmp(&right.osm_id)));
    let osm_ways_not_on_map_count = osm_ways_not_on_map.len();
    osm_ways_not_on_map.truncate(MAX_LISTED_ITEMS);

    // ------------------------------------------------------------ scores
    let precision = (map_length_m > 0.0).then(|| map_length_on_osm_m / map_length_m);
    let recall = (osm_length_m > 0.0).then(|| osm_length_on_map_m / osm_length_m);
    let agreement = match (precision, recall) {
        (Some(precision), Some(recall)) if precision + recall > 0.0 => Some(2.0 * precision * recall / (precision + recall)),
        (Some(_), Some(_)) => Some(0.0),
        _ => None,
    };

    let detection_check = run_detection_check(&checker, &way_shown, tolerance_m);

    SimilarityReport {
        georeference_error_m,
        georeference_error_source,
        tolerance_m,
        sample_step_m: SAMPLE_STEP_METERS,
        map_length_m,
        map_length_on_osm_m,
        osm_length_m,
        osm_length_on_map_m,
        precision,
        recall,
        agreement,
        trail_counts,
        trails_to_check_count,
        trails_to_check_length_m,
        trails_to_check,
        unconfirmed_count: baseline.unconfirmed_count,
        unconfirmed_length_m: baseline.unconfirmed_length_m,
        osm_ways_compared,
        osm_ways_not_on_map_count,
        osm_ways_not_on_map,
        detection_check,
    }
}

/// Hide OSM ways the map shows, one at a time, and count how many come back as trails to check.
fn run_detection_check(checker: &Checker, way_shown: &HashMap<usize, (f64, f64)>, tolerance_m: f64) -> Option<DetectionCheck> {
    // Near its ends a hidden way's trail still lies within the tolerance of the ways it joins,
    // so only ways long enough to leave a stretch the check reports can be found.
    let min_hidden_length_m = MIN_CHECK_TRAIL_LENGTH_METERS + 2.0 * tolerance_m;
    let seed = checker.input.seed;
    // Ways meeting at each OSM node: a hidden way must join other ways at both ends.
    let mut ways_at_node: HashMap<i64, usize> = HashMap::new();
    for way in &checker.ways {
        let node_ids: BTreeSet<i64> = seed[way.seed_index].node_refs.iter().map(|node| node.id).collect();
        for node_id in node_ids {
            *ways_at_node.entry(node_id).or_default() += 1;
        }
    }
    // Map samples along each way and no other.
    let mut exclusive_samples: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (traced_index, trail) in checker.traced.iter().enumerate() {
        for (sample_index, hits) in trail.sample_hits.iter().enumerate() {
            if let [only] = hits.as_slice() {
                exclusive_samples.entry(*only).or_default().push((traced_index, sample_index));
            }
        }
    }

    let mut candidates: Vec<usize> = way_shown
        .iter()
        .filter(|(_, (inside_share, coverage))| *inside_share >= 0.999 && *coverage >= CONFIRMED_MIN_COVERAGE)
        .map(|(&way, _)| way)
        .filter(|&way| {
            let compared = &checker.ways[way];
            let element = &seed[compared.seed_index];
            let ends = [element.node_refs.first(), element.node_refs.last()];
            let joins_both_ends = ends
                .iter()
                .all(|end| end.is_some_and(|node| ways_at_node.get(&node.id).copied().unwrap_or(0) >= 2));
            let exclusive_length_m = exclusive_samples.get(&way).map_or(0, Vec::len) as f64 * SAMPLE_STEP_METERS;
            compared.length_m >= min_hidden_length_m
                && joins_both_ends
                && element.node_refs.first().map(|node| node.id) != element.node_refs.last().map(|node| node.id)
                && exclusive_length_m >= HIDDEN_WAY_MIN_EXCLUSIVE_SHARE * compared.length_m
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by_key(|&way| (seed[checker.ways[way].seed_index].osm_id, way));
    let chosen: Vec<usize> = if candidates.len() <= MAX_HIDDEN_WAYS {
        candidates
    } else {
        (0..MAX_HIDDEN_WAYS).map(|slot| candidates[slot * candidates.len() / MAX_HIDDEN_WAYS]).collect()
    };

    let mut found = 0;
    let mut missed = Vec::new();
    for &way in &chosen {
        let hidden: HashSet<usize> = [way].into_iter().collect();
        let classification = checker.classify(&hidden);
        let samples = &exclusive_samples[&way];
        let recovered = samples
            .iter()
            .filter(|&&(traced_index, sample_index)| classification.is_in_check[traced_index][sample_index])
            .count();
        if recovered as f64 >= HIDDEN_WAY_FOUND_SHARE * samples.len() as f64 {
            found += 1;
        } else {
            let element = &seed[checker.ways[way].seed_index];
            missed.push(MissedWay {
                osm_id: element.osm_id,
                name: element.name().map(str::to_string),
                length_m: checker.ways[way].length_m,
            });
        }
    }
    Some(DetectionCheck {
        hidden: chosen.len(),
        found,
        recall: found as f64 / chosen.len() as f64,
        missed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::OsmNodeRef;
    use std::collections::BTreeMap;

    const ORIGIN_LATITUDE: f64 = 36.75;
    const ORIGIN_LONGITUDE: f64 = 138.105;

    fn test_bounds() -> GeoBounds {
        GeoBounds {
            min_lat: 36.740,
            max_lat: 36.760,
            min_lon: 138.090,
            max_lon: 138.120,
            center_lat: ORIGIN_LATITUDE,
            center_lon: ORIGIN_LONGITUDE,
        }
    }

    fn plane() -> LocalPlane {
        LocalPlane::new(ORIGIN_LATITUDE, ORIGIN_LONGITUDE)
    }

    /// `(lat, lon)` of a point `east_m`, `north_m` from the origin.
    fn at(east_m: f64, north_m: f64) -> (f64, f64) {
        plane().to_geo((east_m, north_m))
    }

    fn osm_way(osm_id: i64, vertices: &[(i64, f64, f64)], highway: &str) -> OsmSeedElement {
        let node_refs: Vec<OsmNodeRef> = vertices
            .iter()
            .map(|&(id, east_m, north_m)| {
                let (latitude, longitude) = at(east_m, north_m);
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
            tags: [("highway".to_string(), highway.to_string())].into_iter().collect(),
            feature_class: OsmFeatureClass::Path,
            latitude: middle.latitude,
            longitude: middle.longitude,
            node_refs,
            protected_node_ids: Vec::new(),
            relation_ids: Vec::new(),
            is_area: false,
        }
    }

    fn traced(id: &str, from_id: &str, to_id: &str, points: &[(f64, f64)]) -> TrailGraphPath {
        TrailGraphPath {
            id: id.into(),
            edge_type: "PATH_TO".into(),
            kind: "trail".into(),
            difficulty: String::new(),
            is_step_free: None,
            is_bridged: false,
            from_id: from_id.into(),
            to_id: to_id.into(),
            polyline: points.iter().map(|&(east_m, north_m)| at(east_m, north_m)).collect(),
            source: None,
        }
    }

    fn everywhere(_: f64, _: f64) -> bool {
        true
    }

    fn run(paths: &[TrailGraphPath], seed: &[OsmSeedElement], tolerance_m: Option<f64>) -> SimilarityReport {
        check_similarity(&SimilarityInput {
            bounds: test_bounds(),
            paths,
            seed,
            georeference_error_m: None,
            tolerance_m,
            is_on_map: &everywhere,
        })
    }

    /// A square of OSM trails (corners 1–4, 400 m sides) with a diagonal the map also draws.
    fn square_seed() -> Vec<OsmSeedElement> {
        vec![
            osm_way(10, &[(1, 0.0, 0.0), (2, 400.0, 0.0)], "path"),
            osm_way(11, &[(2, 400.0, 0.0), (3, 400.0, 400.0)], "path"),
            osm_way(12, &[(3, 400.0, 400.0), (4, 0.0, 400.0)], "path"),
            osm_way(13, &[(4, 0.0, 400.0), (1, 0.0, 0.0)], "path"),
        ]
    }

    /// The map traces the square 6 m off OSM, plus a diagonal OSM lacks and a loose spur.
    fn square_map() -> Vec<TrailGraphPath> {
        vec![
            traced("south", "a", "b", &[(0.0, 6.0), (400.0, 6.0)]),
            traced("east", "b", "c", &[(394.0, 0.0), (394.0, 400.0)]),
            traced("north", "c", "d", &[(400.0, 394.0), (0.0, 394.0)]),
            traced("west", "d", "a", &[(6.0, 400.0), (6.0, 0.0)]),
            // Two edges of one trail across the square, meeting at a junction in the middle.
            traced("diagonal-1", "a", "m", &[(6.0, 6.0), (200.0, 200.0)]),
            traced("diagonal-2", "m", "c", &[(200.0, 200.0), (394.0, 394.0)]),
            // A spur from the middle that ends nowhere: a tracing artefact, not a trail.
            traced("spur", "m", "loose", &[(200.0, 200.0), (260.0, 140.0)]),
        ]
    }

    #[test]
    fn a_trail_between_two_osm_trails_is_to_check_with_its_branches() {
        let report = run(&square_map(), &square_seed(), Some(16.0));
        assert_eq!(report.trail_counts.confirmed, 4);
        assert_eq!(report.trail_counts.not_in_osm, 3);
        assert_eq!(report.trails_to_check_count, 1);
        let trail = &report.trails_to_check[0];
        // The diagonal and the spur meet at m: one run, joined to OSM at a and c.
        assert_eq!(trail.joins, 2);
        assert!(trail.path_ids.contains(&"diagonal-1".to_string()));
        assert!(trail.path_ids.contains(&"diagonal-2".to_string()));
        assert!(trail.summary.contains("joins OSM at 2 points"));
        // The stretch starts and ends where the diagonal leaves the square's OSM ways.
        let diagonal_m = 2.0 * 194.0_f64.hypot(194.0) + 60.0_f64.hypot(60.0);
        assert!(trail.length_m < diagonal_m && trail.length_m > diagonal_m - 50.0, "{}", trail.length_m);
        assert_eq!(report.unconfirmed_count, 0);
    }

    #[test]
    fn a_missing_run_with_one_loose_end_is_only_unconfirmed() {
        let mut paths = square_map();
        paths.retain(|path| path.id != "diagonal-2");
        let report = run(&paths, &square_seed(), Some(16.0));
        assert_eq!(report.trails_to_check_count, 0);
        assert_eq!(report.unconfirmed_count, 1);
        assert_eq!(report.trail_counts.not_in_osm, 2);
    }

    #[test]
    fn scores_compare_lengths_both_ways() {
        let report = run(&square_map(), &square_seed(), Some(16.0));
        // All 1 600 m of OSM are traced; the traced diagonal and spur are not in OSM.
        assert!((report.recall.unwrap() - 1.0).abs() < 1e-9);
        let diagonal_m = 2.0 * (194.0_f64.hypot(194.0)) + 60.0_f64.hypot(60.0);
        let expected_precision = 1600.0 / (1600.0 + diagonal_m);
        assert!((report.precision.unwrap() - expected_precision).abs() < 0.02, "{:?}", report.precision);
        let agreement = report.agreement.unwrap();
        assert!(agreement > report.precision.unwrap() && agreement < 1.0);
        assert_eq!(report.osm_ways_not_on_map_count, 0);
    }

    #[test]
    fn osm_ways_the_photo_does_not_show_are_listed_only_inside_the_footprint() {
        let mut seed = square_seed();
        seed.push(osm_way(20, &[(5, 1000.0, 0.0), (6, 1000.0, 300.0)], "path"));
        seed.push(osm_way(21, &[(7, -900.0, 0.0), (8, -900.0, 300.0)], "path"));
        // Roads are not something this trail map draws.
        seed.push(osm_way(22, &[(9, 600.0, 0.0), (10, 600.0, 300.0)], "primary"));
        let west_of_minus_500 = |_: f64, longitude: f64| plane().to_plane(ORIGIN_LATITUDE, longitude).0 > -500.0;
        let report = check_similarity(&SimilarityInput {
            bounds: test_bounds(),
            paths: &square_map(),
            seed: &seed,
            georeference_error_m: None,
            tolerance_m: Some(16.0),
            is_on_map: &west_of_minus_500,
        });
        assert_eq!(report.osm_ways_not_on_map_count, 1);
        assert_eq!(report.osm_ways_not_on_map[0].osm_id, 20);
        assert!((report.osm_ways_not_on_map[0].length_m - 300.0).abs() < 1.0);
        assert!(report.recall.unwrap() < 1600.0 / 1800.0 + 0.01);
    }

    #[test]
    fn the_georeference_error_is_estimated_from_the_offset_to_osm() {
        let report = run(&square_map(), &square_seed(), None);
        assert_eq!(report.georeference_error_source, GeoreferenceErrorSource::Estimated);
        assert!((report.georeference_error_m - 6.0).abs() < 0.5, "{}", report.georeference_error_m);
        assert!((report.tolerance_m - 12.0).abs() < 1.0);
        assert_eq!(report.trail_counts.confirmed, 4);
        assert_eq!(report.trails_to_check_count, 1);
    }

    #[test]
    fn too_little_overlap_falls_back_to_the_default_error() {
        let report = run(&square_map()[4..5], &square_seed(), None);
        assert_eq!(report.georeference_error_source, GeoreferenceErrorSource::Default);
        assert_eq!(report.tolerance_m, DEFAULT_GEOREFERENCE_ERROR_METERS * TOLERANCE_PER_GEOREFERENCE_ERROR);
    }

    #[test]
    fn edges_from_the_osm_merge_are_not_compared_but_anchor_trails() {
        let mut paths = square_map();
        // The map's south side came from OSM, not from the photo.
        paths[0].source = Some(OSM_SOURCE.into());
        let report = run(&paths, &square_seed(), Some(16.0));
        assert_eq!(report.trail_counts.confirmed, 3);
        assert_eq!(report.trails_to_check_count, 1);
        let south = report.osm_ways_not_on_map.iter().find(|way| way.osm_id == 10).expect("south way listed");
        assert!(south.added_from_osm);
    }

    #[test]
    fn hiding_osm_ways_measures_how_many_missing_trails_are_found() {
        // A ladder: two OSM rails joined by three OSM rungs, all traced by the map.
        let seed = vec![
            osm_way(30, &[(1, 0.0, 0.0), (2, 300.0, 0.0), (3, 600.0, 0.0)], "path"),
            osm_way(31, &[(4, 0.0, 300.0), (5, 300.0, 300.0), (6, 600.0, 300.0)], "path"),
            osm_way(32, &[(1, 0.0, 0.0), (4, 0.0, 300.0)], "path"),
            osm_way(33, &[(2, 300.0, 0.0), (5, 300.0, 300.0)], "path"),
            osm_way(34, &[(3, 600.0, 0.0), (6, 600.0, 300.0)], "path"),
        ];
        let paths = vec![
            traced("rail-south-1", "s1", "s2", &[(0.0, 4.0), (300.0, 4.0)]),
            traced("rail-south-2", "s2", "s3", &[(300.0, 4.0), (600.0, 4.0)]),
            traced("rail-north-1", "n1", "n2", &[(0.0, 296.0), (300.0, 296.0)]),
            traced("rail-north-2", "n2", "n3", &[(300.0, 296.0), (600.0, 296.0)]),
            traced("rung-west", "s1", "n1", &[(4.0, 4.0), (4.0, 296.0)]),
            // The tracing lost the last 50 m of the middle rung: with its OSM way hidden, it has
            // a loose end and cannot be told from an artefact.
            traced("rung-middle", "s2", "gap", &[(304.0, 4.0), (304.0, 250.0)]),
            traced("rung-east", "s3", "n3", &[(596.0, 4.0), (596.0, 296.0)]),
        ];
        let report = run(&paths, &seed, Some(16.0));
        assert_eq!(report.trails_to_check_count, 0);
        let check = report.detection_check.expect("detection check");
        // Every way joins two others at its ends; each is hidden once.
        assert_eq!(check.hidden, 5);
        assert_eq!(check.found, 4);
        assert!((check.recall - 0.8).abs() < 1e-9);
        assert_eq!(check.missed.len(), 1);
        assert_eq!(check.missed[0].osm_id, 33);
    }

    #[test]
    fn a_hidden_way_with_a_parallel_twin_is_not_used_for_the_detection_check() {
        let mut seed = square_seed();
        // A second OSM path along the south side, 5 m away: hiding either changes nothing.
        seed.push(osm_way(40, &[(1, 0.0, 0.0), (90, 200.0, 5.0), (2, 400.0, 0.0)], "footway"));
        let report = run(&square_map(), &seed, Some(16.0));
        let check = report.detection_check.expect("detection check");
        assert_eq!(check.hidden, 3);
        assert_eq!(check.found, 3);
    }
}
