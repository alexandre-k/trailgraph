//! `merge.rs` — POI-to-polyline projection, batch edge splitting, and pixel-to-GPS
//! transposition producing a unified `MergedGraph` and RFC 7946 GeoJSON export.

use crate::classical::ExtractionMode;
use crate::graph::{haversine, AffineTransform};
use crate::plan::{normalize_poi_coords_to_uv, VlmPlan};
use crate::solve::{EdgeProvenance, SolvedEdge, SolvedGraph};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
use std::collections::HashMap;

fn default_max_component_gap_px() -> f64 {
    40.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergeParams {
    /// Maximum pixel distance from a VLM POI to a polyline segment for snapping.
    pub snap_threshold_px: f64,
    /// Distance within which a POI attaches directly to an existing junction node without splitting.
    pub existing_junction_snap_px: f64,
    /// Two projected splits on the same edge closer than this coalesce into one split junction.
    pub merge_split_tolerance_px: f64,
    /// Maximum pixel gap between disconnected skeleton components to bridge during merge.
    #[serde(default = "default_max_component_gap_px")]
    pub max_component_gap_px: f64,
    /// Turn every lift so it runs from the lower end of the image to the upper one (a lift's
    /// bottom station is drawn below its top). Off for a rectified oblique map, whose lifts are
    /// oriented in the source drawing before rectification turns it north-up.
    #[serde(default = "default_orient_lifts_by_image_y")]
    pub orient_lifts_by_image_y: bool,
}

fn default_orient_lifts_by_image_y() -> bool {
    true
}

impl MergeParams {
    pub fn for_image_dimensions(width: usize, height: usize) -> Self {
        let max_side = width.max(height).max(1) as f64;
        Self {
            snap_threshold_px: (max_side * 0.18).clamp(48.0, 260.0),
            existing_junction_snap_px: 6.0,
            merge_split_tolerance_px: 2.5,
            max_component_gap_px: (max_side * 0.045).clamp(24.0, 56.0),
            orient_lifts_by_image_y: true,
        }
    }
}

impl Default for MergeParams {
    fn default() -> Self {
        Self::for_image_dimensions(1000, 1000)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergedJunction {
    pub id: String,
    pub pixel_coord: [f64; 2],
    pub latitude: f64,
    pub longitude: f64,
    pub is_split_node: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergedPoi {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub name_en: Option<String>,
    pub category: String,
    pub pixel_coord: [f64; 2],
    pub latitude: f64,
    pub longitude: f64,
    pub snapped_junction_id: Option<String>,
    pub snap_distance_px: Option<f64>,
    pub snap_distance_meters: Option<f64>,
    pub is_goal: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergedEdge {
    pub id: String,
    pub from_id: String,
    pub to_id: String,
    pub edge_type: String,
    pub kind: String,
    pub difficulty: String,
    pub color: Option<String>,
    pub is_step_free: bool,
    pub is_bridged: bool,
    pub confidence: f32,
    pub is_bidirectional: bool,
    pub polyline_px: Vec<[f64; 2]>,
    pub polyline_gps: Vec<[f64; 2]>,
    pub distance_meters: f64,
    /// Where the edge came from when not the map's own extraction (`osm`); `None` = traced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergedGraph {
    pub map_id: String,
    pub width: usize,
    pub height: usize,
    pub junctions: Vec<MergedJunction>,
    pub pois: Vec<MergedPoi>,
    pub edges: Vec<MergedEdge>,
    pub unsnapped_poi_ids: Vec<String>,
}

impl MergedGraph {
    /// Export the merged graph as an RFC 7946 GeoJSON `FeatureCollection`
    /// (with `[longitude, latitude]` coordinate order).
    pub fn to_geojson(&self) -> JsonValue {
        let mut features = Vec::with_capacity(
            self.edges.len() + self.pois.len() + self.junctions.len(),
        );

        for edge in &self.edges {
            let coords: Vec<[f64; 2]> = edge
                .polyline_gps
                .iter()
                .map(|&[latitude, longitude]| [longitude, latitude])
                .collect();
            features.push(json!({
                "type": "Feature",
                "geometry": {
                    "type": "LineString",
                    "coordinates": coords
                },
                "properties": {
                    "id": edge.id,
                    "feature_kind": "edge",
                    "from": edge.from_id,
                    "to": edge.to_id,
                    "edge_type": edge.edge_type,
                    "kind": edge.kind,
                    "difficulty": edge.difficulty,
                    "color": edge.color,
                    "step_free": edge.is_step_free,
                    "bridged": edge.is_bridged,
                    "confidence": edge.confidence,
                    "bidirectional": edge.is_bidirectional,
                    "dist_m": edge.distance_meters.round() as i64
                }
            }));
        }

        let junction_lookup: HashMap<&str, &MergedJunction> = self
            .junctions
            .iter()
            .map(|junction| (junction.id.as_str(), junction))
            .collect();

        for poi in &self.pois {
            if let Some(junction_id) = &poi.snapped_junction_id {
                if let Some(junction) = junction_lookup.get(junction_id.as_str()) {
                    features.push(json!({
                        "type": "Feature",
                        "geometry": {
                            "type": "LineString",
                            "coordinates": [
                                [poi.longitude, poi.latitude],
                                [junction.longitude, junction.latitude]
                            ]
                        },
                        "properties": {
                            "id": format!("{}-snap", poi.id),
                            "feature_kind": "snap_link",
                            "edge_type": "SNAPPED_TO",
                            "from": poi.id,
                            "to": junction_id,
                            "dist_m": poi.snap_distance_meters.unwrap_or(0.0).round() as i64
                        }
                    }));
                }
            }
            features.push(json!({
                "type": "Feature",
                "geometry": {
                    "type": "Point",
                    "coordinates": [poi.longitude, poi.latitude]
                },
                "properties": {
                    "id": poi.id,
                    "feature_kind": "poi",
                    "label": "POI",
                    "name": poi.name,
                    "name_en": poi.name_en,
                    "category": poi.category,
                    "snapped_junction_id": poi.snapped_junction_id,
                    "snap_distance_px": poi.snap_distance_px,
                    "goal": poi.is_goal
                }
            }));
        }

        for junction in &self.junctions {
            features.push(json!({
                "type": "Feature",
                "geometry": {
                    "type": "Point",
                    "coordinates": [junction.longitude, junction.latitude]
                },
                "properties": {
                    "id": junction.id,
                    "feature_kind": "junction",
                    "label": "Junction",
                    "is_split_node": junction.is_split_node
                }
            }));
        }

        json!({
            "type": "FeatureCollection",
            "features": features
        })
    }
}

struct SegmentProjection {
    projected_px: [f64; 2],
    distance_px: f64,
    segment_index: usize,
    arc_length_px: f64,
}

fn project_onto_edge_polyline(point: [f64; 2], polyline: &[[f32; 2]]) -> SegmentProjection {
    let mut best_distance = f64::MAX;
    let mut best_projected = polyline
        .first()
        .map(|pt| [pt[0] as f64, pt[1] as f64])
        .unwrap_or(point);
    let mut best_segment = 0usize;
    let mut best_arc = 0.0f64;
    let mut accumulated_arc = 0.0f64;

    for (segment_index, segment) in polyline.windows(2).enumerate() {
        let start_x = segment[0][0] as f64;
        let start_y = segment[0][1] as f64;
        let end_x = segment[1][0] as f64;
        let end_y = segment[1][1] as f64;
        let delta_x = end_x - start_x;
        let delta_y = end_y - start_y;
        let len_sq = delta_x * delta_x + delta_y * delta_y;
        let seg_len = len_sq.sqrt();
        let fraction = if len_sq < 1e-9 {
            0.0
        } else {
            (((point[0] - start_x) * delta_x + (point[1] - start_y) * delta_y) / len_sq)
                .clamp(0.0, 1.0)
        };
        let proj = [start_x + fraction * delta_x, start_y + fraction * delta_y];
        let distance = (point[0] - proj[0]).hypot(point[1] - proj[1]);
        if distance < best_distance {
            best_distance = distance;
            best_projected = proj;
            best_segment = segment_index;
            best_arc = accumulated_arc + fraction * seg_len;
        }
        accumulated_arc += seg_len;
    }

    SegmentProjection {
        projected_px: best_projected,
        distance_px: best_distance,
        segment_index: best_segment,
        arc_length_px: best_arc,
    }
}

struct PendingEdgeSplit {
    arc_length_px: f64,
    segment_index: usize,
    projected_px: [f64; 2],
    poi_index: usize,
}

fn push_distinct_point(points: &mut Vec<[f64; 2]>, candidate: [f64; 2]) {
    if points.last().is_none_or(|last| {
        (last[0] - candidate[0]).hypot(last[1] - candidate[1]) > 0.05
    }) {
        points.push(candidate);
    }
}

fn polyline_gps_and_distance(
    polyline_px: &[[f64; 2]],
    transform: &AffineTransform,
) -> (Vec<[f64; 2]>, f64) {
    let polyline_gps: Vec<[f64; 2]> = polyline_px
        .iter()
        .map(|&[pixel_x, pixel_y]| {
            let (latitude, longitude) = transform.apply((pixel_x, pixel_y));
            [latitude, longitude]
        })
        .collect();
    let mut distance_meters = 0.0f64;
    for pair in polyline_gps.windows(2) {
        distance_meters += haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1]));
    }
    (polyline_gps, distance_meters)
}

fn build_merged_edge(
    edge_id: String,
    from_id: String,
    to_id: String,
    polyline_px: Vec<[f64; 2]>,
    solved_edge: &SolvedEdge,
    extraction_mode: ExtractionMode,
    transform: &AffineTransform,
) -> MergedEdge {
    let (edge_type, kind, difficulty, hex_color) =
        solved_edge.style.to_wire_attributes(extraction_mode);
    let is_bridged = matches!(solved_edge.provenance, EdgeProvenance::Bridged { .. });
    let is_bidirectional = edge_type != "LIFT_TO";
    let is_step_free =
        matches!(kind, "road" | "walkway" | "path") && matches!(difficulty, "easy" | "beginner");
    let (polyline_gps, distance_meters) = polyline_gps_and_distance(&polyline_px, transform);

    MergedEdge {
        id: edge_id,
        from_id,
        to_id,
        edge_type: edge_type.to_string(),
        kind: kind.to_string(),
        difficulty: difficulty.to_string(),
        color: Some(hex_color),
        is_step_free,
        is_bridged,
        confidence: solved_edge.confidence,
        is_bidirectional,
        polyline_px,
        polyline_gps,
        distance_meters,
        source: None,
    }
}

fn find_union_find_root(parents: &mut [usize], mut node: usize) -> usize {
    while parents[node] != node {
        parents[node] = parents[parents[node]];
        node = parents[node];
    }
    node
}

/// Bridge small Euclidean pixel gaps between disconnected skeleton components in Kruskal order
/// so nearby road/trail islands become traversable without altering distant disconnected pieces.
fn bridge_small_component_gaps(
    junctions: &[MergedJunction],
    oriented_edges: &mut Vec<SolvedEdge>,
    extraction_mode: ExtractionMode,
    max_component_gap_px: f64,
) {
    if max_component_gap_px <= 0.0 || oriented_edges.is_empty() || junctions.len() < 2 {
        return;
    }

    let node_count = junctions.len();
    let mut degrees = vec![0usize; node_count];
    let mut parents: Vec<usize> = (0..node_count).collect();

    for solved_edge in oriented_edges.iter() {
        let node_a = solved_edge.edge.a as usize;
        let node_b = solved_edge.edge.b as usize;
        if node_a < node_count && node_b < node_count {
            degrees[node_a] += 1;
            degrees[node_b] += 1;
            let root_a = find_union_find_root(&mut parents, node_a);
            let root_b = find_union_find_root(&mut parents, node_b);
            if root_a != root_b {
                parents[root_b] = root_a;
            }
        }
    }

    let mut active_roots = std::collections::HashSet::new();
    for (node_index, &degree) in degrees.iter().enumerate() {
        if degree > 0 {
            active_roots.insert(find_union_find_root(&mut parents, node_index));
        }
    }
    if active_roots.len() <= 1 {
        return;
    }

    let mut candidate_bridges: Vec<(f64, usize, usize)> = Vec::new();
    for node_a in 0..node_count {
        if degrees[node_a] == 0 {
            continue;
        }
        let root_a = find_union_find_root(&mut parents, node_a);
        for node_b in (node_a + 1)..node_count {
            if degrees[node_b] == 0 {
                continue;
            }
            let root_b = find_union_find_root(&mut parents, node_b);
            if root_a == root_b {
                continue;
            }
            let coord_a = junctions[node_a].pixel_coord;
            let coord_b = junctions[node_b].pixel_coord;
            let distance_px = (coord_a[0] - coord_b[0]).hypot(coord_a[1] - coord_b[1]);
            if distance_px > 0.0 && distance_px <= max_component_gap_px {
                candidate_bridges.push((distance_px, node_a, node_b));
            }
        }
    }

    candidate_bridges.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.2.cmp(&right.2))
    });

    let bridged_kind = if extraction_mode == ExtractionMode::Ski {
        crate::style::EdgeKind::Course
    } else {
        crate::style::EdgeKind::Plain
    };

    for (distance_px, node_a, node_b) in candidate_bridges {
        let root_a = find_union_find_root(&mut parents, node_a);
        let root_b = find_union_find_root(&mut parents, node_b);
        if root_a == root_b {
            continue;
        }
        parents[root_b] = root_a;

        let coord_a = junctions[node_a].pixel_coord;
        let coord_b = junctions[node_b].pixel_coord;
        oriented_edges.push(SolvedEdge {
            edge: crate::trace::Edge {
                a: node_a as u32,
                b: node_b as u32,
                pts: vec![
                    [coord_a[0] as f32, coord_a[1] as f32],
                    [coord_b[0] as f32, coord_b[1] as f32],
                ],
                length: distance_px as f32,
                width: 3.0,
                mean_p: 0.5,
                text_frac: 0.0,
            },
            style: crate::style::EdgeStyle {
                ink_lab: [50.0, 0.0, 0.0],
                family: crate::style::ColorFamily::Grey,
                kind: bridged_kind,
                difficulty: crate::style::Difficulty::Beginner,
                coverage: 0.5,
                is_dashed: false,
            },
            provenance: EdgeProvenance::Bridged {
                geodesic_cost: distance_px as f32,
                crosses_text: false,
            },
            confidence: 0.55,
        });
    }
}

/// Project VLM POIs onto the nearest polyline segments, split edges at projection points,
/// attach POIs to split `:Junction` nodes, and project the entire graph into GPS coordinates.
pub fn merge_graph(
    map_id: &str,
    solved: &SolvedGraph,
    plan: &VlmPlan,
    transform: &AffineTransform,
    extraction_mode: ExtractionMode,
    goal_filter: Option<&str>,
    params: &MergeParams,
) -> MergedGraph {
    let mut junctions: Vec<MergedJunction> = solved
        .nodes
        .iter()
        .enumerate()
        .map(|(node_index, node)| {
            let pixel_coord = [node.pos[0] as f64, node.pos[1] as f64];
            let (latitude, longitude) = transform.apply((pixel_coord[0], pixel_coord[1]));
            MergedJunction {
                id: format!("{map_id}-j_{node_index}"),
                pixel_coord,
                latitude,
                longitude,
                is_split_node: false,
            }
        })
        .collect();

    let work_width = solved.width.max(1) as f64;
    let work_height = solved.height.max(1) as f64;
    let uv_pois = normalize_poi_coords_to_uv(&plan.pois, work_width, work_height);

    let mut pois: Vec<MergedPoi> = uv_pois
        .iter()
        .enumerate()
        .map(|(poi_index, uv_poi)| {
            let pixel_coord = [uv_poi.x * work_width, uv_poi.y * work_height];
            let (latitude, longitude) =
                transform.apply_uv((uv_poi.x, uv_poi.y), work_width, work_height);
            let is_goal = goal_filter
                .map(|goal_text| {
                    let needle = goal_text.to_ascii_lowercase();
                    uv_poi.name.to_ascii_lowercase().contains(&needle)
                        || uv_poi
                            .name_en
                            .as_deref()
                            .is_some_and(|name_en| name_en.to_ascii_lowercase().contains(&needle))
                        || uv_poi.id.to_ascii_lowercase() == needle
                })
                .unwrap_or(false);
            MergedPoi {
                id: format!("{map_id}-poi_{}", poi_index + 1),
                name: uv_poi.name.clone(),
                name_en: uv_poi.name_en.clone(),
                category: uv_poi.category.clone(),
                pixel_coord,
                latitude,
                longitude,
                snapped_junction_id: None,
                snap_distance_px: None,
                snap_distance_meters: None,
                is_goal,
            }
        })
        .collect();

    if !pois.is_empty() && !pois.iter().any(|poi| poi.is_goal) {
        if let Some(last_poi) = pois.last_mut() {
            last_poi.is_goal = true;
        }
    }

    let mut oriented_edges: Vec<SolvedEdge> = solved
        .edges
        .iter()
        .map(|solved_edge| {
            let mut copy = solved_edge.clone();
            let (edge_type, _, _, _) = copy.style.to_wire_attributes(extraction_mode);
            if params.orient_lifts_by_image_y && edge_type == "LIFT_TO" && copy.edge.pts.len() >= 2 {
                let start_y = junctions[copy.edge.a as usize].pixel_coord[1];
                let end_y = junctions[copy.edge.b as usize].pixel_coord[1];
                if start_y < end_y {
                    std::mem::swap(&mut copy.edge.a, &mut copy.edge.b);
                    copy.edge.pts.reverse();
                }
            }
            copy
        })
        .collect();

    bridge_small_component_gaps(
        &junctions,
        &mut oriented_edges,
        extraction_mode,
        params.max_component_gap_px,
    );

    // Compute connected components of solved edges so POIs inside large parks/malls
    // snap onto the main connected road network instead of isolated 1-edge text fragments.
    let node_count = junctions.len();
    let mut uf_parent: Vec<usize> = (0..node_count).collect();
    for solved_edge in &oriented_edges {
        let node_a = solved_edge.edge.a as usize;
        let node_b = solved_edge.edge.b as usize;
        if node_a < node_count && node_b < node_count {
            let root_a = find_union_find_root(&mut uf_parent, node_a);
            let root_b = find_union_find_root(&mut uf_parent, node_b);
            if root_a != root_b {
                uf_parent[root_b] = root_a;
            }
        }
    }

    let mut component_edge_counts: HashMap<usize, usize> = HashMap::new();
    let mut component_total_lengths: HashMap<usize, f64> = HashMap::new();
    let mut edge_component_roots: Vec<usize> = Vec::with_capacity(oriented_edges.len());
    for solved_edge in &oriented_edges {
        let node_a = solved_edge.edge.a as usize;
        let root = if node_a < node_count {
            find_union_find_root(&mut uf_parent, node_a)
        } else {
            usize::MAX
        };
        edge_component_roots.push(root);
        let poly_len: f64 = solved_edge
            .edge
            .pts
            .windows(2)
            .map(|pair| {
                ((pair[1][0] - pair[0][0]) as f64).hypot((pair[1][1] - pair[0][1]) as f64)
            })
            .sum();
        *component_edge_counts.entry(root).or_insert(0) += 1;
        *component_total_lengths.entry(root).or_insert(0.0) += poly_len;
    }

    let max_component_length = component_total_lengths
        .values()
        .copied()
        .fold(0.0_f64, f64::max);
    let edge_in_major_component: Vec<bool> = edge_component_roots
        .iter()
        .map(|root| {
            let count = component_edge_counts.get(root).copied().unwrap_or(0);
            let total_len = component_total_lengths.get(root).copied().unwrap_or(0.0);
            (max_component_length > 0.0 && (total_len - max_component_length).abs() < 1e-6)
                || count >= 3
                || (max_component_length > 0.0 && total_len >= 0.12 * max_component_length)
        })
        .collect();

    let mut splits_by_edge: HashMap<usize, Vec<PendingEdgeSplit>> = HashMap::new();
    let mut unsnapped_poi_ids = Vec::new();

    for (poi_index, poi) in pois.iter_mut().enumerate() {
        let mut best_major_match: Option<(usize, SegmentProjection)> = None;
        let mut best_any_match: Option<(usize, SegmentProjection)> = None;
        for (edge_index, solved_edge) in oriented_edges.iter().enumerate() {
            if solved_edge.edge.pts.len() < 2 {
                continue;
            }
            let projection = project_onto_edge_polyline(poi.pixel_coord, &solved_edge.edge.pts);
            if edge_in_major_component[edge_index]
                && best_major_match
                    .as_ref()
                    .is_none_or(|(_, best)| projection.distance_px < best.distance_px)
            {
                best_major_match = Some((edge_index, projection));
                let projection_copy = project_onto_edge_polyline(poi.pixel_coord, &solved_edge.edge.pts);
                if best_any_match
                    .as_ref()
                    .is_none_or(|(_, best)| projection_copy.distance_px < best.distance_px)
                {
                    best_any_match = Some((edge_index, projection_copy));
                }
            } else if best_any_match
                .as_ref()
                .is_none_or(|(_, best)| projection.distance_px < best.distance_px)
            {
                best_any_match = Some((edge_index, projection));
            }
        }

        let chosen_match = match (best_major_match, best_any_match) {
            (Some((major_idx, major_proj)), _)
                if major_proj.distance_px <= params.snap_threshold_px =>
            {
                Some((major_idx, major_proj))
            }
            (_, Some((any_idx, any_proj))) => Some((any_idx, any_proj)),
            _ => None,
        };

        let Some((best_edge_index, best_projection)) = chosen_match else {
            unsnapped_poi_ids.push(poi.id.clone());
            continue;
        };

        if best_projection.distance_px > params.snap_threshold_px {
            unsnapped_poi_ids.push(poi.id.clone());
            continue;
        }

        let target_edge = &oriented_edges[best_edge_index].edge;
        let start_junction = &junctions[target_edge.a as usize];
        let end_junction = &junctions[target_edge.b as usize];
        let dist_to_start = (best_projection.projected_px[0] - start_junction.pixel_coord[0])
            .hypot(best_projection.projected_px[1] - start_junction.pixel_coord[1]);
        let dist_to_end = (best_projection.projected_px[0] - end_junction.pixel_coord[0])
            .hypot(best_projection.projected_px[1] - end_junction.pixel_coord[1]);

        if dist_to_start <= params.existing_junction_snap_px {
            let direct_dist_px = (poi.pixel_coord[0] - start_junction.pixel_coord[0])
                .hypot(poi.pixel_coord[1] - start_junction.pixel_coord[1]);
            poi.snapped_junction_id = Some(start_junction.id.clone());
            poi.snap_distance_px = Some(direct_dist_px);
            poi.snap_distance_meters = Some(haversine(
                (poi.latitude, poi.longitude),
                (start_junction.latitude, start_junction.longitude),
            ));
        } else if dist_to_end <= params.existing_junction_snap_px {
            let direct_dist_px = (poi.pixel_coord[0] - end_junction.pixel_coord[0])
                .hypot(poi.pixel_coord[1] - end_junction.pixel_coord[1]);
            poi.snapped_junction_id = Some(end_junction.id.clone());
            poi.snap_distance_px = Some(direct_dist_px);
            poi.snap_distance_meters = Some(haversine(
                (poi.latitude, poi.longitude),
                (end_junction.latitude, end_junction.longitude),
            ));
        } else {
            splits_by_edge
                .entry(best_edge_index)
                .or_default()
                .push(PendingEdgeSplit {
                    arc_length_px: best_projection.arc_length_px,
                    segment_index: best_projection.segment_index,
                    projected_px: best_projection.projected_px,
                    poi_index,
                });
        }
    }

    let mut merged_edges = Vec::with_capacity(oriented_edges.len() + pois.len());

    for (edge_index, solved_edge) in oriented_edges.iter().enumerate() {
        let from_junction_id = junctions[solved_edge.edge.a as usize].id.clone();
        let to_junction_id = junctions[solved_edge.edge.b as usize].id.clone();
        let base_polyline_px: Vec<[f64; 2]> = solved_edge
            .edge
            .pts
            .iter()
            .map(|pt| [pt[0] as f64, pt[1] as f64])
            .collect();

        let Some(mut edge_splits) = splits_by_edge.remove(&edge_index) else {
            merged_edges.push(build_merged_edge(
                format!("{map_id}-e_{edge_index}"),
                from_junction_id,
                to_junction_id,
                base_polyline_px,
                solved_edge,
                extraction_mode,
                transform,
            ));
            continue;
        };

        edge_splits.sort_by(|left, right| left.arc_length_px.total_cmp(&right.arc_length_px));

        // Coalesce nearly identical split positions into shared split junctions.
        struct ResolvedSplit {
            junction_id: String,
            pixel_coord: [f64; 2],
            segment_index: usize,
        }
        let mut resolved_splits: Vec<ResolvedSplit> = Vec::new();
        let mut last_arc = f64::NEG_INFINITY;

        for split in edge_splits {
            let coalesce_with_previous = !resolved_splits.is_empty()
                && (split.arc_length_px - last_arc) <= params.merge_split_tolerance_px;
            let (split_junction_id, split_lat, split_lon, split_px) = if coalesce_with_previous {
                let prev = resolved_splits.last().unwrap();
                let existing = junctions
                    .iter()
                    .find(|junction| junction.id == prev.junction_id)
                    .unwrap();
                (
                    existing.id.clone(),
                    existing.latitude,
                    existing.longitude,
                    existing.pixel_coord,
                )
            } else {
                let split_id =
                    format!("{map_id}-j_split_{edge_index}_{}", resolved_splits.len());
                let (latitude, longitude) =
                    transform.apply((split.projected_px[0], split.projected_px[1]));
                junctions.push(MergedJunction {
                    id: split_id.clone(),
                    pixel_coord: split.projected_px,
                    latitude,
                    longitude,
                    is_split_node: true,
                });
                resolved_splits.push(ResolvedSplit {
                    junction_id: split_id.clone(),
                    pixel_coord: split.projected_px,
                    segment_index: split.segment_index,
                });
                last_arc = split.arc_length_px;
                (split_id, latitude, longitude, split.projected_px)
            };

            let poi = &mut pois[split.poi_index];
            let snap_px = (poi.pixel_coord[0] - split_px[0]).hypot(poi.pixel_coord[1] - split_px[1]);
            poi.snapped_junction_id = Some(split_junction_id);
            poi.snap_distance_px = Some(snap_px);
            poi.snap_distance_meters = Some(haversine((poi.latitude, poi.longitude), (split_lat, split_lon)));
        }

        // Slice polyline cleanly across every resolved split junction in arc-length order.
        let mut current_from_id = from_junction_id;
        let mut current_points = vec![base_polyline_px[0]];
        let mut next_segment_cursor = 0usize;

        for (piece_index, resolved_split) in resolved_splits.iter().enumerate() {
            for seg_idx in next_segment_cursor..resolved_split.segment_index {
                push_distinct_point(&mut current_points, base_polyline_px[seg_idx + 1]);
            }
            push_distinct_point(&mut current_points, resolved_split.pixel_coord);
            if current_points.len() < 2 {
                current_points.push(resolved_split.pixel_coord);
            }
            merged_edges.push(build_merged_edge(
                format!("{map_id}-e_{edge_index}_s{piece_index}"),
                current_from_id,
                resolved_split.junction_id.clone(),
                current_points,
                solved_edge,
                extraction_mode,
                transform,
            ));

            current_from_id = resolved_split.junction_id.clone();
            current_points = vec![resolved_split.pixel_coord];
            next_segment_cursor = resolved_split.segment_index;
        }

        for seg_idx in next_segment_cursor..base_polyline_px.len().saturating_sub(1) {
            push_distinct_point(&mut current_points, base_polyline_px[seg_idx + 1]);
        }
        if current_points.len() < 2 {
            current_points.push(*base_polyline_px.last().unwrap());
        }
        merged_edges.push(build_merged_edge(
            format!("{map_id}-e_{edge_index}_s{}", resolved_splits.len()),
            current_from_id,
            to_junction_id,
            current_points,
            solved_edge,
            extraction_mode,
            transform,
        ));
    }

    MergedGraph {
        map_id: map_id.to_string(),
        width: solved.width,
        height: solved.height,
        junctions,
        pois,
        edges: merged_edges,
        unsnapped_poi_ids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::srgb_to_lab;
    use crate::graph::pixel_to_gps;
    use crate::plan::VlmPoi;
    use crate::style::{ColorFamily, Difficulty, EdgeKind, EdgeStyle};
    use crate::trace::{Edge, Node};

    fn sample_solved_graph() -> SolvedGraph {
        SolvedGraph {
            width: 100,
            height: 100,
            nodes: vec![
                Node { pos: [10.0, 50.0] },
                Node { pos: [90.0, 50.0] },
            ],
            edges: vec![SolvedEdge {
                edge: Edge {
                    a: 0,
                    b: 1,
                    pts: vec![[10.0, 50.0], [50.0, 50.0], [90.0, 50.0]],
                    length: 80.0,
                    width: 6.0,
                    mean_p: 0.9,
                    text_frac: 0.0,
                },
                style: EdgeStyle {
                    ink_lab: srgb_to_lab(160, 205, 0),
                    family: ColorFamily::Green,
                    kind: EdgeKind::Course,
                    difficulty: Difficulty::Beginner,
                    coverage: 0.95,
                    is_dashed: false,
                },
                provenance: EdgeProvenance::Traced,
                confidence: 0.9,
            }],
            bridges_added: 0,
            bridged_length_px: 0.0,
            component_count: 1,
        }
    }

    fn sample_transform() -> AffineTransform {
        pixel_to_gps(
            (10.0, 50.0),
            (36.7000, 137.8300),
            (90.0, 50.0),
            (36.7000, 137.8310),
        )
        .unwrap()
    }

    #[test]
    fn single_mid_edge_poi_splits_edge_into_two_sub_edges() {
        let solved = sample_solved_graph();
        let transform = sample_transform();
        let plan = VlmPlan {
            map_type: "ski".into(),
            pois: vec![VlmPoi {
                id: "p1".into(),
                name: "Mid Lodge".into(),
                name_en: None,
                category: "amenity".into(),
                x: 0.40,
                y: 0.45,
            }],
            ..Default::default()
        };
        let merged = merge_graph(
            "m1",
            &solved,
            &plan,
            &transform,
            ExtractionMode::Ski,
            None,
            &MergeParams {
                snap_threshold_px: 15.0,
                ..Default::default()
            },
        );
        assert_eq!(merged.edges.len(), 2);
        assert_eq!(merged.junctions.len(), 3);
        assert!(merged.junctions[2].is_split_node);
        assert_eq!(
            merged.pois[0].snapped_junction_id.as_deref(),
            Some("m1-j_split_0_0")
        );
        let original_dist = haversine((36.7000, 137.8300), (36.7000, 137.8310));
        let sum_dist: f64 = merged.edges.iter().map(|edge| edge.distance_meters).sum();
        assert!((sum_dist - original_dist).abs() < 0.1);
    }

    #[test]
    fn multiple_unsorted_pois_on_same_edge_split_in_arc_order() {
        let solved = sample_solved_graph();
        let transform = sample_transform();
        let plan = VlmPlan {
            map_type: "ski".into(),
            pois: vec![
                VlmPoi {
                    id: "far".into(),
                    name: "Far Hut".into(),
                    name_en: None,
                    category: "amenity".into(),
                    x: 0.75,
                    y: 0.46,
                },
                VlmPoi {
                    id: "near".into(),
                    name: "Near Gate".into(),
                    name_en: None,
                    category: "exit".into(),
                    x: 0.25,
                    y: 0.54,
                },
            ],
            ..Default::default()
        };
        let merged = merge_graph(
            "m2",
            &solved,
            &plan,
            &transform,
            ExtractionMode::Ski,
            None,
            &MergeParams {
                snap_threshold_px: 15.0,
                ..Default::default()
            },
        );
        assert_eq!(merged.edges.len(), 3);
        assert_eq!(merged.edges[0].from_id, "m2-j_0");
        assert_eq!(merged.edges[0].to_id, merged.edges[1].from_id);
        assert_eq!(merged.edges[1].to_id, merged.edges[2].from_id);
        assert_eq!(merged.edges[2].to_id, "m2-j_1");
        assert_eq!(
            merged.pois[1].snapped_junction_id.as_deref(),
            Some(merged.edges[0].to_id.as_str())
        );
        assert_eq!(
            merged.pois[0].snapped_junction_id.as_deref(),
            Some(merged.edges[1].to_id.as_str())
        );
    }

    #[test]
    fn out_of_threshold_poi_stays_unsnapped_and_geojson_uses_lon_lat() {
        let solved = sample_solved_graph();
        let transform = sample_transform();
        let plan = VlmPlan {
            map_type: "ski".into(),
            pois: vec![VlmPoi {
                id: "off".into(),
                name: "Distant Peak".into(),
                name_en: None,
                category: "waypoint".into(),
                x: 0.50,
                y: 0.10,
            }],
            ..Default::default()
        };
        let merged = merge_graph(
            "m3",
            &solved,
            &plan,
            &transform,
            ExtractionMode::Ski,
            None,
            &MergeParams {
                snap_threshold_px: 12.0,
                ..Default::default()
            },
        );
        assert_eq!(merged.edges.len(), 1);
        assert_eq!(merged.unsnapped_poi_ids, vec!["m3-poi_1"]);
        assert!(merged.pois[0].snapped_junction_id.is_none());

        let geojson = merged.to_geojson();
        assert_eq!(geojson["type"], "FeatureCollection");
        let first_coord = geojson["features"][0]["geometry"]["coordinates"][0]
            .as_array()
            .unwrap();
        // RFC 7946 GeoJSON places longitude (~137.83) before latitude (~36.70)
        assert!((first_coord[0].as_f64().unwrap() - 137.8300).abs() < 1e-4);
        assert!((first_coord[1].as_f64().unwrap() - 36.7000).abs() < 1e-4);
    }

    #[test]
    fn bridges_small_skeleton_gap_between_disconnected_components_but_not_large_gaps() {
        let base_style = EdgeStyle {
            ink_lab: srgb_to_lab(40, 40, 40),
            family: ColorFamily::Black,
            kind: EdgeKind::Plain,
            difficulty: Difficulty::Beginner,
            coverage: 0.95,
            is_dashed: false,
        };
        let solved = SolvedGraph {
            width: 200,
            height: 100,
            nodes: vec![
                Node { pos: [10.0, 50.0] },
                Node { pos: [40.0, 50.0] },
                Node { pos: [56.0, 50.0] },
                Node { pos: [90.0, 50.0] },
                Node { pos: [170.0, 50.0] },
                Node { pos: [195.0, 50.0] },
            ],
            edges: vec![
                SolvedEdge {
                    edge: Edge {
                        a: 0,
                        b: 1,
                        pts: vec![[10.0, 50.0], [40.0, 50.0]],
                        length: 30.0,
                        width: 4.0,
                        mean_p: 0.9,
                        text_frac: 0.0,
                    },
                    style: base_style.clone(),
                    provenance: EdgeProvenance::Traced,
                    confidence: 0.9,
                },
                SolvedEdge {
                    edge: Edge {
                        a: 2,
                        b: 3,
                        pts: vec![[56.0, 50.0], [90.0, 50.0]],
                        length: 34.0,
                        width: 4.0,
                        mean_p: 0.9,
                        text_frac: 0.0,
                    },
                    style: base_style.clone(),
                    provenance: EdgeProvenance::Traced,
                    confidence: 0.9,
                },
                SolvedEdge {
                    edge: Edge {
                        a: 4,
                        b: 5,
                        pts: vec![[170.0, 50.0], [195.0, 50.0]],
                        length: 25.0,
                        width: 4.0,
                        mean_p: 0.9,
                        text_frac: 0.0,
                    },
                    style: base_style,
                    provenance: EdgeProvenance::Traced,
                    confidence: 0.9,
                },
            ],
            bridges_added: 0,
            bridged_length_px: 0.0,
            component_count: 3,
        };
        let transform = sample_transform();
        let merged = merge_graph(
            "gap_test",
            &solved,
            &VlmPlan::default(),
            &transform,
            ExtractionMode::Town,
            None,
            &MergeParams {
                max_component_gap_px: 30.0,
                ..Default::default()
            },
        );
        let bridged_edges: Vec<&MergedEdge> =
            merged.edges.iter().filter(|edge| edge.is_bridged).collect();
        assert_eq!(bridged_edges.len(), 1);
        assert_eq!(bridged_edges[0].from_id, "gap_test-j_1");
        assert_eq!(bridged_edges[0].to_id, "gap_test-j_2");
        assert_eq!(merged.edges.len(), 4);
    }
}
