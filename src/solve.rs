//! `solve.rs` — evidence-priced, tangent-aware, style-gated geodesic bridging
//! and connectivity solver over traced road/trail/lift graphs.

use crate::classical::Evidence;
use crate::style::{ColorFamily, Difficulty, EdgeKind, EdgeStyle};
use crate::trace::{self, poly_len, rdp, Edge, Endpoint, Node, TraceGraph};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolveParams {
    pub max_bridge_width_factor: f32,
    pub min_bridge_length_px: f32,
    pub max_bridge_length_px: f32,
    pub text_bridge_length_px: f32,
    pub max_angle_deviation_deg: f32,
    pub max_style_delta_e: f32,
    pub max_width_ratio: f32,
    pub max_cost_per_px: f32,
    pub min_endpoint_evidence: f32,
    pub close_node_merge_px: f32,
    /// Split polylines that cross without a shared node into a junction (lifts excluded).
    pub split_crossings: bool,
    /// Dead ends are joined to a road within this many px ...
    pub endpoint_snap_px: f32,
    /// ... or within this multiple of their own stroke width, whichever is larger.
    pub endpoint_snap_width_factor: f32,
    /// Upper bound on pixels expanded by one endpoint's bridge search.
    pub max_search_expansions: usize,
    /// Park maps: a dead end whose unpainted walkway visibly continues to another path within
    /// this many px is joined to it along that walkway, even inside one network (0 = off).
    #[serde(default)]
    pub walkway_continuation_px: f32,
}

impl SolveParams {
    /// Parameters suited to `evidence`: on park maps (`Evidence::map_region`) walkways end
    /// at plazas, lawns and bare-board gaps (a bridge between two map parts), which are
    /// walkable open ground; bridges may run up to ~14% of the longer side across it.
    pub fn for_evidence(evidence: &Evidence) -> Self {
        let mut params = Self::default();
        if evidence.map_region.is_some() {
            let longer_side = evidence.w.max(evidence.h) as f32;
            params.max_bridge_width_factor = 40.0;
            params.max_bridge_length_px = (longer_side * 0.14).max(params.max_bridge_length_px);
            params.text_bridge_length_px = params.max_bridge_length_px.max(params.text_bridge_length_px);
            params.max_search_expansions = 131_072;
            params.endpoint_snap_px = (longer_side * 0.025).max(params.endpoint_snap_px);
            // Every walkway is the same unpainted class; the sampled "ink" is just the fill
            // around it, and plazas skeletonize wider than paths.
            params.max_style_delta_e = 60.0;
            params.max_width_ratio = 6.0;
            params.walkway_continuation_px = longer_side * 0.08;
        }
        params
    }
}

impl Default for SolveParams {
    fn default() -> Self {
        Self {
            max_bridge_width_factor: 8.0,
            min_bridge_length_px: 32.0,
            max_bridge_length_px: 95.0,
            text_bridge_length_px: 135.0,
            max_angle_deviation_deg: 38.0,
            max_style_delta_e: 26.0,
            max_width_ratio: 2.8,
            max_cost_per_px: 4.8,
            min_endpoint_evidence: 0.28,
            close_node_merge_px: 5.0,
            split_crossings: true,
            endpoint_snap_px: 12.0,
            endpoint_snap_width_factor: 2.5,
            max_search_expansions: 32_768,
            walkway_continuation_px: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EdgeProvenance {
    Traced,
    Bridged { geodesic_cost: f32, crosses_text: bool },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolvedEdge {
    pub edge: Edge,
    pub style: EdgeStyle,
    pub provenance: EdgeProvenance,
    pub confidence: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolvedGraph {
    pub width: usize,
    pub height: usize,
    pub nodes: Vec<Node>,
    pub edges: Vec<SolvedEdge>,
    pub bridges_added: usize,
    pub bridged_length_px: f32,
    pub component_count: usize,
}

#[derive(Clone, Copy)]
struct HeapEntry {
    cost: f32,
    pixel_index: usize,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.cost.to_bits() == other.cost.to_bits() && self.pixel_index == other.pixel_index
    }
}

impl Eq for HeapEntry {}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.pixel_index.cmp(&self.pixel_index))
    }
}

struct BridgeCandidate {
    source_endpoint_index: usize,
    source_node: u32,
    source_edge: usize,
    target_edge: usize,
    target_node_opt: Option<u32>,
    landing_point: [f32; 2],
    polyline: Vec<[f32; 2]>,
    length_px: f32,
    geodesic_cost: f32,
    cost_per_px: f32,
    crosses_text: bool,
    source_component: u32,
    target_component: u32,
}

fn color_delta_e(left: [f32; 3], right: [f32; 3]) -> f32 {
    ((left[0] - right[0]).powi(2) + (left[1] - right[1]).powi(2) + (left[2] - right[2]).powi(2))
        .sqrt()
}

fn is_chromatic_family(family: ColorFamily) -> bool {
    !matches!(
        family,
        ColorFamily::Black | ColorFamily::White | ColorFamily::Grey
    )
}

/// Strict style compatibility check: never bridge across lifts vs courses,
/// conflicting ski difficulties, or distinct chromatic families.
pub fn styles_are_compatible(
    left_style: &EdgeStyle,
    left_width: f32,
    right_style: &EdgeStyle,
    right_width: f32,
    params: &SolveParams,
) -> bool {
    if (left_style.kind == EdgeKind::Lift) != (right_style.kind == EdgeKind::Lift) {
        return false;
    }
    if left_style.difficulty != Difficulty::Unknown
        && right_style.difficulty != Difficulty::Unknown
        && left_style.difficulty != right_style.difficulty
    {
        return false;
    }

    let left_chroma = left_style.ink_lab[1].hypot(left_style.ink_lab[2]);
    let right_chroma = right_style.ink_lab[1].hypot(right_style.ink_lab[2]);
    if left_chroma >= 25.0
        && right_chroma >= 25.0
        && is_chromatic_family(left_style.family)
        && is_chromatic_family(right_style.family)
        && left_style.family != right_style.family
    {
        return false;
    }

    let delta_e = color_delta_e(left_style.ink_lab, right_style.ink_lab);
    if delta_e > params.max_style_delta_e {
        return false;
    }

    let min_width = left_width.min(right_width).max(1.0);
    let max_width = left_width.max(right_width).max(1.0);
    if max_width / min_width > params.max_width_ratio {
        return false;
    }

    true
}

fn build_cost_field(evidence: &Evidence) -> Vec<f32> {
    let pixel_count = evidence.w * evidence.h;
    let mut costs = vec![8.5f32; pixel_count];
    for pixel_index in 0..pixel_count {
        if evidence.excluded[pixel_index] {
            costs[pixel_index] = f32::INFINITY;
            continue;
        }
        let prob = (evidence.centerline[pixel_index] * evidence.road_like[pixel_index])
            .clamp(0.0, 1.0);
        if evidence.lift_mask[pixel_index] {
            costs[pixel_index] = 1.3;
        } else if prob >= 0.25 {
            costs[pixel_index] = (1.0 / (0.15 + prob)).min(3.5);
        } else if evidence.ribbon_mask[pixel_index] {
            costs[pixel_index] = 1.6;
        } else if evidence.open_area_mask[pixel_index] {
            costs[pixel_index] = 2.0;
        } else if evidence.text[pixel_index] {
            costs[pixel_index] = 2.2;
        }
    }
    costs
}

fn project_point_onto_polyline(
    point: [f32; 2],
    polyline: &[[f32; 2]],
) -> ([f32; 2], usize, f32, f32) {
    let mut best_dist = f32::MAX;
    let mut best_proj = polyline.first().copied().unwrap_or(point);
    let mut best_seg = 0usize;
    let mut best_t = 0.0f32;
    let mut best_arc = 0.0f32;
    let mut accumulated_arc = 0.0f32;

    for (segment_index, segment) in polyline.windows(2).enumerate() {
        let delta_x = segment[1][0] - segment[0][0];
        let delta_y = segment[1][1] - segment[0][1];
        let seg_len_sq = delta_x * delta_x + delta_y * delta_y;
        let seg_len = seg_len_sq.sqrt();
        let t = if seg_len_sq < 1e-8 {
            0.0
        } else {
            (((point[0] - segment[0][0]) * delta_x + (point[1] - segment[0][1]) * delta_y)
                / seg_len_sq)
                .clamp(0.0, 1.0)
        };
        let proj = [segment[0][0] + t * delta_x, segment[0][1] + t * delta_y];
        let dist = (point[0] - proj[0]).hypot(point[1] - proj[1]);
        if dist < best_dist {
            best_dist = dist;
            best_proj = proj;
            best_seg = segment_index;
            best_t = t;
            best_arc = accumulated_arc + t * seg_len;
        }
        accumulated_arc += seg_len;
    }

    (best_proj, best_seg, best_t, best_arc)
}

fn edge_tangent_near_point(edge: &Edge, point: [f32; 2]) -> [f32; 2] {
    if edge.pts.len() < 2 {
        return [1.0, 0.0];
    }
    let (_, segment_index, _, _) = project_point_onto_polyline(point, &edge.pts);
    let clamped = segment_index.min(edge.pts.len() - 2);
    let delta_x = edge.pts[clamped + 1][0] - edge.pts[clamped][0];
    let delta_y = edge.pts[clamped + 1][1] - edge.pts[clamped][1];
    let norm = delta_x.hypot(delta_y).max(1e-6);
    [delta_x / norm, delta_y / norm]
}

fn crossing_incompatible_parallel(
    path_pixels: &[usize],
    width: usize,
    source_edge: usize,
    target_edge: usize,
    source_style: &EdgeStyle,
    source_width: f32,
    graph: &TraceGraph,
    styles: &[EdgeStyle],
    edge_raster: &[i32],
    params: &SolveParams,
) -> bool {
    let mut parallel_conflict_hits = 0usize;
    for step in 1..path_pixels.len().saturating_sub(1) {
        let pixel_index = path_pixels[step];
        let hit_edge_raw = edge_raster[pixel_index];
        if hit_edge_raw < 0 {
            continue;
        }
        let hit_edge = hit_edge_raw as usize;
        if hit_edge == source_edge || hit_edge == target_edge {
            continue;
        }
        if styles_are_compatible(
            source_style,
            source_width,
            &styles[hit_edge],
            graph.edges[hit_edge].width,
            params,
        ) {
            continue;
        }
        let prev_pixel = path_pixels[step - 1];
        let next_pixel = path_pixels[step + 1];
        let bridge_dx = (next_pixel % width) as f32 - (prev_pixel % width) as f32;
        let bridge_dy = (next_pixel / width) as f32 - (prev_pixel / width) as f32;
        let bridge_norm = bridge_dx.hypot(bridge_dy).max(1e-6);
        let bridge_dir = [bridge_dx / bridge_norm, bridge_dy / bridge_norm];

        let point = [(pixel_index % width) as f32, (pixel_index / width) as f32];
        let other_dir = edge_tangent_near_point(&graph.edges[hit_edge], point);
        let alignment = (bridge_dir[0] * other_dir[0] + bridge_dir[1] * other_dir[1]).abs();
        // Near-orthogonal crossing (`alignment < 0.707`) is permitted; running parallel along a
        // conflicting-style edge is rejected.
        if alignment > 0.707 {
            parallel_conflict_hits += 1;
            if parallel_conflict_hits >= 2 {
                return true;
            }
        }
    }
    false
}

fn search_bridge_from_endpoint(
    endpoint_index: usize,
    endpoint: &Endpoint,
    endpoints_by_node: &HashMap<u32, usize>,
    all_endpoints: &[Endpoint],
    graph: &TraceGraph,
    styles: &[EdgeStyle],
    evidence: &Evidence,
    cost_field: &[f32],
    component_raster: &[u32],
    edge_raster: &[i32],
    params: &SolveParams,
) -> Vec<BridgeCandidate> {
    let width = graph.w;
    let height = graph.h;
    let source_style = &styles[endpoint.edge];
    let source_width = endpoint.width;
    let source_component_label = endpoint.comp + 1;

    let max_budget_len = (params.max_bridge_width_factor * source_width)
        .max(params.min_bridge_length_px)
        .min(params.text_bridge_length_px);
    let max_search_cost = max_budget_len * params.max_cost_per_px;
    let cos_max_angle = params.max_angle_deviation_deg.to_radians().cos();

    let start_x = (endpoint.pos[0].round() as isize).clamp(0, width as isize - 1) as usize;
    let start_y = (endpoint.pos[1].round() as isize).clamp(0, height as isize - 1) as usize;
    let start_pixel = start_y * width + start_x;

    let mut dist_map: HashMap<usize, f32> = HashMap::new();
    let mut parent_map: HashMap<usize, usize> = HashMap::new();
    let mut heap = BinaryHeap::new();
    dist_map.insert(start_pixel, 0.0);
    heap.push(HeapEntry {
        cost: 0.0,
        pixel_index: start_pixel,
    });

    const NEIGHBORS: [(isize, isize, f32); 8] = [
        (1, 0, 1.0),
        (-1, 0, 1.0),
        (0, 1, 1.0),
        (0, -1, 1.0),
        (1, 1, std::f32::consts::SQRT_2),
        (-1, 1, std::f32::consts::SQRT_2),
        (1, -1, std::f32::consts::SQRT_2),
        (-1, -1, std::f32::consts::SQRT_2),
    ];

    let mut landed_components: HashSet<u32> = HashSet::new();
    let mut candidates = Vec::new();
    let mut expansions = 0usize;
    let max_expansions = ((max_budget_len * max_budget_len * 3.5) as usize).clamp(1024, params.max_search_expansions.max(1024));

    while let Some(HeapEntry { cost, pixel_index }) = heap.pop() {
        if let Some(&recorded) = dist_map.get(&pixel_index) {
            if cost > recorded + 1e-5 {
                continue;
            }
        }
        expansions += 1;
        if expansions > max_expansions || cost > max_search_cost {
            break;
        }

        let current_x = pixel_index % width;
        let current_y = pixel_index / width;
        let euclid_from_start =
            (current_x as f32 - endpoint.pos[0]).hypot(current_y as f32 - endpoint.pos[1]);
        if euclid_from_start > max_budget_len {
            continue;
        }

        let landed_comp_label = component_raster[pixel_index];
        if landed_comp_label != 0 && landed_comp_label != source_component_label {
            let target_component = landed_comp_label - 1;
            let landed_edge_raw = edge_raster[pixel_index];
            if landed_edge_raw >= 0 && !landed_components.contains(&target_component) {
                let target_edge = landed_edge_raw as usize;
                let target_style = &styles[target_edge];
                let target_width = graph.edges[target_edge].width;
                let style_match = styles_are_compatible(
                    source_style,
                    source_width,
                    target_style,
                    target_width,
                    params,
                );
                // Reconstruct pixel path from start_pixel to pixel_index.
                let mut path_pixels = vec![pixel_index];
                let mut cursor = pixel_index;
                while let Some(&prev) = parent_map.get(&cursor) {
                    path_pixels.push(prev);
                    cursor = prev;
                    if cursor == start_pixel {
                        break;
                    }
                }
                path_pixels.reverse();

                let crosses_text = path_pixels
                    .iter()
                    .any(|&path_pixel| evidence.text[path_pixel]);
                let crosses_ribbon = path_pixels
                    .iter()
                    .any(|&path_pixel| evidence.ribbon_mask[path_pixel]);
                let allowed_len = if crosses_text {
                    (params.max_bridge_width_factor * source_width)
                        .max(params.min_bridge_length_px)
                        .min(params.text_bridge_length_px)
                } else {
                    (params.max_bridge_width_factor * source_width)
                        .max(params.min_bridge_length_px)
                        .min(params.max_bridge_length_px)
                };

                let mut polyline: Vec<[f32; 2]> = Vec::with_capacity(path_pixels.len() + 1);
                polyline.push(endpoint.pos);
                for &path_pixel in &path_pixels[1..] {
                    polyline.push([(path_pixel % width) as f32, (path_pixel / width) as f32]);
                }
                let length_px = poly_len(&polyline).max(1.0);
                let cost_per_px = cost / length_px;

                let landing_point = *polyline.last().unwrap();
                let chord_dx = landing_point[0] - endpoint.pos[0];
                let chord_dy = landing_point[1] - endpoint.pos[1];
                let chord_len = chord_dx.hypot(chord_dy).max(1e-6);
                let chord_dir = [chord_dx / chord_len, chord_dy / chord_len];
                let source_alignment =
                    endpoint.tangent[0] * chord_dir[0] + endpoint.tangent[1] * chord_dir[1];

                // Check if landing near a dead-end node of target_edge; if so verify opposing tangent.
                let target_edge_ref = &graph.edges[target_edge];
                let dist_a = (landing_point[0] - graph.nodes[target_edge_ref.a as usize].pos[0])
                    .hypot(landing_point[1] - graph.nodes[target_edge_ref.a as usize].pos[1]);
                let dist_b = (landing_point[0] - graph.nodes[target_edge_ref.b as usize].pos[0])
                    .hypot(landing_point[1] - graph.nodes[target_edge_ref.b as usize].pos[1]);
                let target_node_opt = if dist_a <= 6.0 {
                    Some(target_edge_ref.a)
                } else if dist_b <= 6.0 {
                    Some(target_edge_ref.b)
                } else {
                    None
                };

                let mut target_tangent_ok = true;
                if let Some(target_node) = target_node_opt {
                    if let Some(&target_ep_idx) = endpoints_by_node.get(&target_node) {
                        let target_ep = &all_endpoints[target_ep_idx];
                        let target_alignment = -(target_ep.tangent[0] * chord_dir[0]
                            + target_ep.tangent[1] * chord_dir[1]);
                        if target_alignment < cos_max_angle {
                            target_tangent_ok = false;
                        }
                    }
                }

                // Short transverse T-junction snaps (e.g., side trail or red run merging into
                // the interior of a wide green slope) are allowed when clearly non-parallel
                // or traversing the colored slope interior (`ribbon_mask`).
                let target_dir = edge_tangent_near_point(target_edge_ref, landing_point);
                let cross_sin = (chord_dir[0] * target_dir[1] - chord_dir[1] * target_dir[0]).abs();
                let is_t_junction_snap = !style_match
                    && length_px <= (target_width * 1.8).max(26.0)
                    && ((target_node_opt.is_none() && cross_sin >= 0.42 && cost_per_px <= 5.0)
                        || (crosses_ribbon && cross_sin >= 0.35 && cost_per_px <= 3.5));

                let tiny_collinear_gap =
                    length_px <= 10.0 && source_alignment >= 0.88 && cost_per_px <= 7.0;
                let cost_ok =
                    cost_per_px <= params.max_cost_per_px || tiny_collinear_gap || is_t_junction_snap;

                if (style_match || is_t_junction_snap)
                    && length_px <= allowed_len
                    && source_alignment >= cos_max_angle
                    && (target_tangent_ok || is_t_junction_snap)
                    && cost_ok
                    && !crossing_incompatible_parallel(
                        &path_pixels,
                        width,
                        endpoint.edge,
                        target_edge,
                        source_style,
                        source_width,
                        graph,
                        styles,
                        edge_raster,
                        params,
                    )
                {
                    landed_components.insert(target_component);
                    let mut final_landing = landing_point;
                    if let Some(target_node) = target_node_opt {
                        final_landing = graph.nodes[target_node as usize].pos;
                        *polyline.last_mut().unwrap() = final_landing;
                    }
                    candidates.push(BridgeCandidate {
                        source_endpoint_index: endpoint_index,
                        source_node: endpoint.node,
                        source_edge: endpoint.edge,
                        target_edge,
                        target_node_opt,
                        landing_point: final_landing,
                        polyline: rdp(&polyline, 1.0),
                        length_px,
                        geodesic_cost: cost,
                        cost_per_px,
                        crosses_text,
                        source_component: endpoint.comp,
                        target_component,
                    });
                }
            }
            continue;
        }

        for (step_dx, step_dy, step_mult) in NEIGHBORS {
            let next_x = current_x as isize + step_dx;
            let next_y = current_y as isize + step_dy;
            if next_x < 0
                || next_y < 0
                || next_x >= width as isize
                || next_y >= height as isize
            {
                continue;
            }
            let next_pixel = next_y as usize * width + next_x as usize;
            let cell_cost = cost_field[next_pixel];
            if !cell_cost.is_finite() {
                continue;
            }
            let next_cost = cost + step_mult * cell_cost;
            if next_cost > max_search_cost {
                continue;
            }
            let prev_best = dist_map.get(&next_pixel).copied().unwrap_or(f32::INFINITY);
            if next_cost < prev_best {
                dist_map.insert(next_pixel, next_cost);
                parent_map.insert(next_pixel, pixel_index);
                heap.push(HeapEntry {
                    cost: next_cost,
                    pixel_index: next_pixel,
                });
            }
        }
    }

    candidates
}

struct DisjointSet {
    parent: Vec<u32>,
}

impl DisjointSet {
    fn new(size: usize) -> Self {
        Self {
            parent: (0..size as u32).collect(),
        }
    }

    fn find(&mut self, item: u32) -> u32 {
        let mut root = item;
        while self.parent[root as usize] != root {
            root = self.parent[root as usize];
        }
        let mut cursor = item;
        while self.parent[cursor as usize] != root {
            let next_item = self.parent[cursor as usize];
            self.parent[cursor as usize] = root;
            cursor = next_item;
        }
        root
    }

    fn union(&mut self, left: u32, right: u32) -> bool {
        let root_left = self.find(left);
        let root_right = self.find(right);
        if root_left == root_right {
            return false;
        }
        self.parent[root_left as usize] = root_right;
        true
    }
}

fn slice_polyline_at_splits(
    polyline: &[[f32; 2]],
    splits: &[(f32, usize, f32, [f32; 2], u32)],
    start_node: u32,
    end_node: u32,
) -> Vec<(u32, u32, Vec<[f32; 2]>)> {
    if splits.is_empty() || polyline.len() < 2 {
        return vec![(start_node, end_node, polyline.to_vec())];
    }

    let mut result = Vec::with_capacity(splits.len() + 1);
    let mut current_start_node = start_node;
    let mut current_pts = vec![polyline[0]];
    let mut next_seg_start = 0usize;

    for &(_, split_seg, _, split_point, split_node) in splits {
        for seg_idx in next_seg_start..split_seg {
            current_pts.push(polyline[seg_idx + 1]);
        }
        if current_pts
            .last()
            .is_none_or(|last| (last[0] - split_point[0]).hypot(last[1] - split_point[1]) > 0.25)
        {
            current_pts.push(split_point);
        }
        if current_pts.len() < 2 {
            current_pts.push(split_point);
        }
        result.push((current_start_node, split_node, current_pts));

        current_start_node = split_node;
        current_pts = vec![split_point];
        next_seg_start = split_seg;
    }

    for seg_idx in next_seg_start..polyline.len() - 1 {
        let tail_pt = polyline[seg_idx + 1];
        if current_pts
            .last()
            .is_none_or(|last| (last[0] - tail_pt[0]).hypot(last[1] - tail_pt[1]) > 0.25)
        {
            current_pts.push(tail_pt);
        }
    }
    if current_pts.len() < 2 {
        current_pts.push(*polyline.last().unwrap());
    }
    result.push((current_start_node, end_node, current_pts));
    result
}

fn merge_close_compatible_nodes(
    nodes: &mut Vec<Node>,
    edges: &mut Vec<SolvedEdge>,
    params: &SolveParams,
) {
    if nodes.len() < 2 || params.close_node_merge_px <= 0.0 {
        return;
    }
    let node_count = nodes.len();
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    for (edge_index, solved_edge) in edges.iter().enumerate() {
        incident[solved_edge.edge.a as usize].push(edge_index);
        incident[solved_edge.edge.b as usize].push(edge_index);
    }

    let mut remap: Vec<u32> = (0..node_count as u32).collect();
    for left in 0..node_count {
        if remap[left] != left as u32 || incident[left].is_empty() {
            continue;
        }
        for right in (left + 1)..node_count {
            if remap[right] != right as u32 || incident[right].is_empty() {
                continue;
            }
            let dist = (nodes[left].pos[0] - nodes[right].pos[0])
                .hypot(nodes[left].pos[1] - nodes[right].pos[1]);
            if dist > params.close_node_merge_px {
                continue;
            }
            let already_connected = incident[left].iter().any(|&ei| {
                let e = &edges[ei].edge;
                (e.a as usize == left && e.b as usize == right)
                    || (e.a as usize == right && e.b as usize == left)
            });
            if already_connected {
                continue;
            }
            let mut all_compatible = true;
            'compat: for &ei_l in &incident[left] {
                for &ei_r in &incident[right] {
                    if !styles_are_compatible(
                        &edges[ei_l].style,
                        edges[ei_l].edge.width,
                        &edges[ei_r].style,
                        edges[ei_r].edge.width,
                        params,
                    ) {
                        all_compatible = false;
                        break 'compat;
                    }
                }
            }
            if all_compatible {
                remap[right] = left as u32;
                let merged_pos = [
                    0.5 * (nodes[left].pos[0] + nodes[right].pos[0]),
                    0.5 * (nodes[left].pos[1] + nodes[right].pos[1]),
                ];
                nodes[left].pos = merged_pos;
            }
        }
    }

    // Flatten remap chains and update edge endpoints.
    for index in 0..node_count {
        let mut root = remap[index];
        while remap[root as usize] != root {
            root = remap[root as usize];
        }
        remap[index] = root;
    }

    for solved_edge in edges.iter_mut() {
        let new_a = remap[solved_edge.edge.a as usize];
        let new_b = remap[solved_edge.edge.b as usize];
        if new_a != solved_edge.edge.a {
            solved_edge.edge.a = new_a;
            if let Some(first) = solved_edge.edge.pts.first_mut() {
                *first = nodes[new_a as usize].pos;
            }
        }
        if new_b != solved_edge.edge.b {
            solved_edge.edge.b = new_b;
            if let Some(last) = solved_edge.edge.pts.last_mut() {
                *last = nodes[new_b as usize].pos;
            }
        }
        solved_edge.edge.length = poly_len(&solved_edge.edge.pts);
    }
    edges.retain(|solved_edge| solved_edge.edge.a != solved_edge.edge.b && solved_edge.edge.length > 1.0);
}

fn compact_nodes(nodes: Vec<Node>, edges: &mut [SolvedEdge]) -> (Vec<Node>, usize) {
    let mut degrees = vec![0usize; nodes.len()];
    for solved_edge in edges.iter() {
        degrees[solved_edge.edge.a as usize] += 1;
        degrees[solved_edge.edge.b as usize] += 1;
    }
    let mut remap = vec![u32::MAX; nodes.len()];
    let mut compacted_nodes = Vec::new();
    for (old_index, node) in nodes.into_iter().enumerate() {
        if degrees[old_index] > 0 {
            remap[old_index] = compacted_nodes.len() as u32;
            compacted_nodes.push(node);
        }
    }
    for solved_edge in edges.iter_mut() {
        solved_edge.edge.a = remap[solved_edge.edge.a as usize];
        solved_edge.edge.b = remap[solved_edge.edge.b as usize];
    }

    let mut uf = DisjointSet::new(compacted_nodes.len());
    for solved_edge in edges.iter() {
        uf.union(solved_edge.edge.a, solved_edge.edge.b);
    }
    let mut roots = HashSet::new();
    for node_index in 0..compacted_nodes.len() {
        roots.insert(uf.find(node_index as u32));
    }
    (compacted_nodes, roots.len())
}

/// One pending split of an edge polyline: `(arc_length, segment_index, t, point, node_id)`,
/// the layout `slice_polyline_at_splits` expects.
type PolylineSplit = (f32, usize, f32, [f32; 2], u32);

/// Proper intersection of segments `start_a→end_a` and `start_b→end_b`, as the
/// parameters `(t_a, t_b)` along each.
fn segment_intersection(
    start_a: [f32; 2],
    end_a: [f32; 2],
    start_b: [f32; 2],
    end_b: [f32; 2],
) -> Option<(f32, f32)> {
    let direction_a = [end_a[0] - start_a[0], end_a[1] - start_a[1]];
    let direction_b = [end_b[0] - start_b[0], end_b[1] - start_b[1]];
    let denominator = direction_a[0] * direction_b[1] - direction_a[1] * direction_b[0];
    if denominator.abs() < 1e-9 {
        return None;
    }
    let offset = [start_b[0] - start_a[0], start_b[1] - start_a[1]];
    let t_a = (offset[0] * direction_b[1] - offset[1] * direction_b[0]) / denominator;
    let t_b = (offset[0] * direction_a[1] - offset[1] * direction_a[0]) / denominator;
    ((0.0..=1.0).contains(&t_a) && (0.0..=1.0).contains(&t_b)).then_some((t_a, t_b))
}

fn polyline_arc_at(polyline: &[[f32; 2]], segment_index: usize, t: f32) -> f32 {
    let mut arc = 0.0;
    for segment in polyline.windows(2).take(segment_index) {
        arc += (segment[1][0] - segment[0][0]).hypot(segment[1][1] - segment[0][1]);
    }
    let segment = &polyline[segment_index..segment_index + 2];
    arc + t * (segment[1][0] - segment[0][0]).hypot(segment[1][1] - segment[0][1])
}

fn polyline_bounds(polyline: &[[f32; 2]]) -> [f32; 4] {
    polyline.iter().fold(
        [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
        |bounds, point| {
            [bounds[0].min(point[0]), bounds[1].min(point[1]), bounds[2].max(point[0]), bounds[3].max(point[1])]
        },
    )
}

fn bounds_overlap(left: [f32; 4], right: [f32; 4], margin: f32) -> bool {
    left[0] - margin <= right[2] && right[0] - margin <= left[2] && left[1] - margin <= right[3] && right[1] - margin <= left[3]
}

/// Replace every edge that has pending splits by its pieces.
fn apply_polyline_splits(edges: &mut Vec<SolvedEdge>, mut splits_by_edge: HashMap<usize, Vec<PolylineSplit>>) {
    if splits_by_edge.is_empty() {
        return;
    }
    let mut rebuilt = Vec::with_capacity(edges.len() + splits_by_edge.len() * 2);
    for (edge_index, solved_edge) in edges.drain(..).enumerate() {
        let Some(mut splits) = splits_by_edge.remove(&edge_index) else {
            rebuilt.push(solved_edge);
            continue;
        };
        splits.sort_by(|left, right| left.0.total_cmp(&right.0));
        splits.dedup_by(|later, earlier| (later.0 - earlier.0).abs() < 0.5);
        let edge = &solved_edge.edge;
        for (piece_start, piece_end, piece_points) in slice_polyline_at_splits(&edge.pts, &splits, edge.a, edge.b) {
            let piece_length = poly_len(&piece_points);
            rebuilt.push(SolvedEdge {
                edge: Edge { a: piece_start, b: piece_end, pts: piece_points, length: piece_length, ..edge.clone() },
                style: solved_edge.style.clone(),
                provenance: solved_edge.provenance.clone(),
                confidence: solved_edge.confidence,
            });
        }
    }
    *edges = rebuilt;
}

/// Split edges that cross each other without a shared node, creating one junction per
/// crossing. Lifts pass over runs and roads, so they are never split this way.
fn split_unjunctioned_crossings(nodes: &mut Vec<Node>, edges: &mut Vec<SolvedEdge>) -> usize {
    const ENDPOINT_CLEARANCE_PX: f32 = 2.0;
    let bounds: Vec<[f32; 4]> = edges.iter().map(|solved_edge| polyline_bounds(&solved_edge.edge.pts)).collect();
    let mut splits_by_edge: HashMap<usize, Vec<PolylineSplit>> = HashMap::new();
    let mut crossings_split = 0usize;
    for left_index in 0..edges.len() {
        let left = &edges[left_index];
        if left.style.kind == EdgeKind::Lift {
            continue;
        }
        for right_index in (left_index + 1)..edges.len() {
            let right = &edges[right_index];
            if right.style.kind == EdgeKind::Lift
                || !bounds_overlap(bounds[left_index], bounds[right_index], 0.0)
                || [left.edge.a, left.edge.b].iter().any(|node| *node == right.edge.a || *node == right.edge.b)
            {
                continue;
            }
            let endpoint_positions = [left.edge.a, left.edge.b, right.edge.a, right.edge.b].map(|node| nodes[node as usize].pos);
            let mut found = None;
            'search: for (left_segment, left_pair) in left.edge.pts.windows(2).enumerate() {
                for (right_segment, right_pair) in right.edge.pts.windows(2).enumerate() {
                    if let Some((left_t, right_t)) = segment_intersection(left_pair[0], left_pair[1], right_pair[0], right_pair[1]) {
                        let point = [
                            left_pair[0][0] + left_t * (left_pair[1][0] - left_pair[0][0]),
                            left_pair[0][1] + left_t * (left_pair[1][1] - left_pair[0][1]),
                        ];
                        let near_endpoint = endpoint_positions
                            .iter()
                            .any(|position| (position[0] - point[0]).hypot(position[1] - point[1]) < ENDPOINT_CLEARANCE_PX);
                        if !near_endpoint {
                            found = Some((left_segment, left_t, right_segment, right_t, point));
                            break 'search;
                        }
                    }
                }
            }
            let Some((left_segment, left_t, right_segment, right_t, point)) = found else {
                continue;
            };
            let junction = nodes.len() as u32;
            nodes.push(Node { pos: point });
            let left_arc = polyline_arc_at(&edges[left_index].edge.pts, left_segment, left_t);
            let right_arc = polyline_arc_at(&edges[right_index].edge.pts, right_segment, right_t);
            splits_by_edge.entry(left_index).or_default().push((left_arc, left_segment, left_t, point, junction));
            splits_by_edge.entry(right_index).or_default().push((right_arc, right_segment, right_t, point, junction));
            crossings_split += 1;
        }
    }
    // An edge crossed by several others may only be split once per arc position; a
    // dropped duplicate leaves its junction on the other edge only, which stays valid.
    apply_polyline_splits(edges, splits_by_edge);
    crossings_split
}

/// Shortest network distance (px along edges) from `source` to every node within `radius`.
fn bounded_network_distances(
    adjacency: &[Vec<(u32, f32)>],
    source: u32,
    radius: f32,
) -> HashMap<u32, f32> {
    let mut distances: HashMap<u32, f32> = HashMap::new();
    let mut heap = BinaryHeap::new();
    distances.insert(source, 0.0);
    heap.push(HeapEntry { cost: 0.0, pixel_index: source as usize });
    while let Some(HeapEntry { cost, pixel_index }) = heap.pop() {
        if cost > distances.get(&(pixel_index as u32)).copied().unwrap_or(f32::INFINITY) {
            continue;
        }
        for &(neighbor, length) in &adjacency[pixel_index] {
            let next_cost = cost + length;
            if next_cost <= radius && next_cost < distances.get(&neighbor).copied().unwrap_or(f32::INFINITY) {
                distances.insert(neighbor, next_cost);
                heap.push(HeapEntry { cost: next_cost, pixel_index: neighbor as usize });
            }
        }
    }
    distances
}

/// Join dead ends to a road just across a small gap (text label, badge, dashed-trail break)
/// with a short straight bridge, splitting the target edge at the landing point. A gap is
/// only bridged when going around through the existing network is much longer than the gap,
/// and, beyond a few pixels, when the dead end points towards the landing point and both
/// strokes share a compatible style (a green run never joins a red one). Lifts are skipped.
fn join_dead_ends_across_small_gaps(
    nodes: &mut Vec<Node>,
    edges: &mut Vec<SolvedEdge>,
    params: &SolveParams,
) -> (usize, f32) {
    const NODE_LANDING_PX: f32 = 2.0;
    const SHORT_GAP_PX: f32 = 4.0;
    const MAX_HEADING_DEVIATION_DEG: f32 = 75.0;
    let mut adjacency: Vec<Vec<(u32, f32)>> = vec![Vec::new(); nodes.len()];
    let mut incident_edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (edge_index, solved_edge) in edges.iter().enumerate() {
        let edge = &solved_edge.edge;
        adjacency[edge.a as usize].push((edge.b, edge.length));
        adjacency[edge.b as usize].push((edge.a, edge.length));
        incident_edges[edge.a as usize].push(edge_index);
        incident_edges[edge.b as usize].push(edge_index);
    }
    let bounds: Vec<[f32; 4]> = edges.iter().map(|solved_edge| polyline_bounds(&solved_edge.edge.pts)).collect();
    let min_heading_cosine = MAX_HEADING_DEVIATION_DEG.to_radians().cos();

    struct GapBridge {
        dead_end: u32,
        source_edge: usize,
        target_edge: usize,
        landing: [f32; 2],
        segment_index: usize,
        t: f32,
        gap: f32,
    }
    let mut proposals = Vec::new();
    for dead_end in 0..nodes.len() {
        if incident_edges[dead_end].len() != 1 {
            continue;
        }
        let source_edge = incident_edges[dead_end][0];
        let source = &edges[source_edge];
        if source.style.kind == EdgeKind::Lift {
            continue;
        }
        let reach = params.endpoint_snap_px.max(source.edge.width * params.endpoint_snap_width_factor);
        let position = nodes[dead_end].pos;
        let at_start = source.edge.a as usize == dead_end;
        let heading = trace::end_tangent(&source.edge.pts, at_start, 8.0);
        let network_distances = bounded_network_distances(&adjacency, dead_end as u32, 4.0 * reach + 20.0);
        let mut best: Option<GapBridge> = None;
        for (target_edge, target) in edges.iter().enumerate() {
            if target_edge == source_edge
                || target.style.kind == EdgeKind::Lift
                || !bounds_overlap(bounds[target_edge], [position[0], position[1], position[0], position[1]], reach)
            {
                continue;
            }
            let (landing, segment_index, t, arc) = project_point_onto_polyline(position, &target.edge.pts);
            let gap = (landing[0] - position[0]).hypot(landing[1] - position[1]);
            if gap > reach || best.as_ref().is_some_and(|current| current.gap <= gap) {
                continue;
            }
            let around_network = [
                network_distances.get(&target.edge.a).map(|distance| distance + arc),
                network_distances.get(&target.edge.b).map(|distance| distance + (target.edge.length - arc).max(0.0)),
            ]
            .into_iter()
            .flatten()
            .fold(f32::INFINITY, f32::min);
            if around_network <= 3.0 * gap + 10.0 {
                continue;
            }
            if gap > SHORT_GAP_PX
                && !styles_are_compatible(&source.style, source.edge.width, &target.style, target.edge.width, params)
            {
                continue;
            }
            if gap > SHORT_GAP_PX {
                let towards = [(landing[0] - position[0]) / gap, (landing[1] - position[1]) / gap];
                if heading[0] * towards[0] + heading[1] * towards[1] < min_heading_cosine {
                    continue;
                }
            }
            best = Some(GapBridge { dead_end: dead_end as u32, source_edge, target_edge, landing, segment_index, t, gap });
        }
        proposals.extend(best);
    }
    proposals.sort_by(|left, right| left.gap.total_cmp(&right.gap));

    let mut splits_by_edge: HashMap<usize, Vec<PolylineSplit>> = HashMap::new();
    let mut new_bridges = Vec::new();
    let mut joined_dead_ends: HashSet<u32> = HashSet::new();
    for proposal in proposals {
        // Two dead ends bridging to each other would produce a duplicate link.
        if joined_dead_ends.contains(&proposal.dead_end) {
            continue;
        }
        let target = &edges[proposal.target_edge].edge;
        let endpoint_landing = [target.a, target.b].into_iter().find(|&node| {
            let node_position = nodes[node as usize].pos;
            (node_position[0] - proposal.landing[0]).hypot(node_position[1] - proposal.landing[1]) <= NODE_LANDING_PX
        });
        let landing_node = if let Some(node) = endpoint_landing {
            node
        } else if let Some(existing) = splits_by_edge.get(&proposal.target_edge).and_then(|splits| {
            splits.iter().find(|split| (split.3[0] - proposal.landing[0]).hypot(split.3[1] - proposal.landing[1]) <= NODE_LANDING_PX)
        }) {
            existing.4
        } else {
            let node = nodes.len() as u32;
            nodes.push(Node { pos: proposal.landing });
            let arc = polyline_arc_at(&target.pts, proposal.segment_index, proposal.t);
            splits_by_edge
                .entry(proposal.target_edge)
                .or_default()
                .push((arc, proposal.segment_index, proposal.t, proposal.landing, node));
            node
        };
        if landing_node == proposal.dead_end {
            continue;
        }
        joined_dead_ends.insert(proposal.dead_end);
        joined_dead_ends.insert(landing_node);
        let source = &edges[proposal.source_edge];
        let bridge_points = vec![nodes[proposal.dead_end as usize].pos, nodes[landing_node as usize].pos];
        new_bridges.push(SolvedEdge {
            edge: Edge {
                a: proposal.dead_end,
                b: landing_node,
                length: poly_len(&bridge_points),
                pts: bridge_points,
                width: source.edge.width,
                mean_p: source.edge.mean_p,
                text_frac: 0.0,
            },
            style: source.style.clone(),
            provenance: EdgeProvenance::Bridged { geodesic_cost: proposal.gap, crosses_text: false },
            confidence: 0.6,
        });
    }
    apply_polyline_splits(edges, splits_by_edge);
    let bridged_length = new_bridges.iter().map(|bridge| bridge.edge.length).sum();
    let bridge_count = new_bridges.len();
    edges.extend(new_bridges);
    (bridge_count, bridged_length)
}

/// Per pixel, the index of the solved edge drawn there (-1 for none). Each polyline point
/// and its 4-neighbours are stamped, so diagonal steps cannot slip between two pixels.
fn rasterize_edge_owners(edges: &[SolvedEdge], width: usize, height: usize) -> Vec<i32> {
    let mut owners = vec![-1i32; width * height];
    for (edge_index, solved_edge) in edges.iter().enumerate() {
        for segment in solved_edge.edge.pts.windows(2) {
            let [start, end] = [segment[0], segment[1]];
            let steps = ((end[0] - start[0]).abs().max((end[1] - start[1]).abs()).ceil() as usize).max(1);
            for step in 0..=steps {
                let fraction = step as f32 / steps as f32;
                let x = (start[0] + (end[0] - start[0]) * fraction).round() as isize;
                let y = (start[1] + (end[1] - start[1]) * fraction).round() as isize;
                for (offset_x, offset_y) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (pixel_x, pixel_y) = (x + offset_x, y + offset_y);
                    if pixel_x >= 0 && pixel_y >= 0 && (pixel_x as usize) < width && (pixel_y as usize) < height {
                        owners[pixel_y as usize * width + pixel_x as usize] = edge_index as i32;
                    }
                }
            }
        }
    }
    owners
}

/// Park maps draw walkways, plazas and lawns as one unpainted ground, so a traced walkway
/// often stops where its mask thins out or opens onto a plaza although the board shows it
/// carrying on. The component bridging only joins separate networks, so these dead ends
/// stay open when the walkway leads back into the same network. Here every dead end follows
/// the cheapest route over unpainted ground (walkway, plaza, label; painted fill is costly
/// and the bare board beyond a narrow rim around the artwork is closed) for up to
/// `walkway_continuation_px`.
/// It is joined where that route first meets another path when:
/// - the route leaves the dead end ahead of it (its first 15 px or its chord within 75° of
///   the dead end's heading),
/// - it stays on unpainted ground (mean cost per px at most `MAX_COST_PER_PX`),
/// - and going round through the network is much longer (a real shortcut, not a parallel
///   stub next to its own junction).
///
/// Lifts are skipped. Each dead end is used once; the cheapest routes are taken first.
fn continue_dead_ends_along_walkways(
    nodes: &mut Vec<Node>,
    edges: &mut Vec<SolvedEdge>,
    evidence: &Evidence,
    artwork: &[bool],
    cost_field: &[f32],
    params: &SolveParams,
) -> (usize, f32) {
    const MAX_COST_PER_PX: f32 = 2.4;
    const MAX_HEADING_DEVIATION_DEG: f32 = 75.0;
    const HEADING_PROBE_PX: f32 = 15.0;
    const NODE_LANDING_PX: f32 = 4.0;
    let (width, height) = (evidence.w, evidence.h);
    let reach = params.walkway_continuation_px;
    let max_search_cost = reach * MAX_COST_PER_PX;
    let min_heading_cosine = MAX_HEADING_DEVIATION_DEG.to_radians().cos();
    let owners = rasterize_edge_owners(edges, width, height);
    // Outer walkways run along the artwork's rim, just outside the painted fill.
    let rim_px = (width.max(height) as f32 * 0.012).ceil() as i32;
    let walkable_area = crate::band::dilate_disk(artwork, width, height, rim_px);

    let mut adjacency: Vec<Vec<(u32, f32)>> = vec![Vec::new(); nodes.len()];
    let mut incident_edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (edge_index, solved_edge) in edges.iter().enumerate() {
        let edge = &solved_edge.edge;
        adjacency[edge.a as usize].push((edge.b, edge.length));
        adjacency[edge.b as usize].push((edge.a, edge.length));
        incident_edges[edge.a as usize].push(edge_index);
        incident_edges[edge.b as usize].push(edge_index);
    }

    struct WalkwayContinuation {
        dead_end: u32,
        source_edge: usize,
        target_edge: usize,
        route: Vec<[f32; 2]>,
        cost: f32,
    }
    const NEIGHBORS: [(isize, isize, f32); 8] = [
        (1, 0, 1.0),
        (-1, 0, 1.0),
        (0, 1, 1.0),
        (0, -1, 1.0),
        (1, 1, std::f32::consts::SQRT_2),
        (-1, 1, std::f32::consts::SQRT_2),
        (1, -1, std::f32::consts::SQRT_2),
        (-1, -1, std::f32::consts::SQRT_2),
    ];
    let mut proposals = Vec::new();
    for dead_end in 0..nodes.len() {
        if incident_edges[dead_end].len() != 1 {
            continue;
        }
        let source_edge = incident_edges[dead_end][0];
        let source = &edges[source_edge];
        if source.style.kind == EdgeKind::Lift {
            continue;
        }
        let position = nodes[dead_end].pos;
        let heading = trace::end_tangent(&source.edge.pts, source.edge.a as usize == dead_end, 8.0);
        let network_distances = bounded_network_distances(&adjacency, dead_end as u32, 4.0 * reach + 20.0);
        let start_x = (position[0].round() as isize).clamp(0, width as isize - 1) as usize;
        let start_y = (position[1].round() as isize).clamp(0, height as isize - 1) as usize;
        let start_pixel = start_y * width + start_x;

        let mut route_costs: HashMap<usize, f32> = HashMap::from([(start_pixel, 0.0)]);
        let mut previous_pixel: HashMap<usize, usize> = HashMap::new();
        let mut heap = BinaryHeap::from([HeapEntry { cost: 0.0, pixel_index: start_pixel }]);
        let mut rejected_targets: HashSet<usize> = HashSet::from([source_edge]);
        let mut expansions = 0usize;
        let mut found: Option<WalkwayContinuation> = None;
        while let Some(HeapEntry { cost, pixel_index }) = heap.pop() {
            if cost > route_costs.get(&pixel_index).copied().unwrap_or(f32::INFINITY) + 1e-5 {
                continue;
            }
            expansions += 1;
            if expansions > params.max_search_expansions {
                break;
            }
            let (pixel_x, pixel_y) = (pixel_index % width, pixel_index / width);
            let owner = owners[pixel_index];
            if owner >= 0 && !rejected_targets.contains(&(owner as usize)) {
                let target_edge = owner as usize;
                let target = &edges[target_edge];
                let mut route_pixels = vec![pixel_index];
                let mut cursor = pixel_index;
                while let Some(&previous) = previous_pixel.get(&cursor) {
                    route_pixels.push(previous);
                    cursor = previous;
                }
                route_pixels.reverse();
                let mut route: Vec<[f32; 2]> = vec![position];
                route.extend(route_pixels[1..].iter().map(|&pixel| [(pixel % width) as f32, (pixel / width) as f32]));
                let route_length = poly_len(&route);
                let (landing, _, _, arc) = project_point_onto_polyline(*route.last().unwrap(), &target.edge.pts);
                *route.last_mut().unwrap() = landing;
                let probe = route
                    .iter()
                    .find(|point| (point[0] - position[0]).hypot(point[1] - position[1]) >= HEADING_PROBE_PX)
                    .copied()
                    .unwrap_or(landing);
                // The route's first stretch or its overall chord must point ahead: a route may
                // step round a label before following the walkway.
                let leaves_ahead = [probe, landing].into_iter().any(|point| {
                    let distance = (point[0] - position[0]).hypot(point[1] - position[1]).max(1e-3);
                    (heading[0] * (point[0] - position[0]) + heading[1] * (point[1] - position[1])) / distance
                        >= min_heading_cosine
                });
                let around_network = [
                    network_distances.get(&target.edge.a).map(|distance| distance + arc),
                    network_distances.get(&target.edge.b).map(|distance| distance + (target.edge.length - arc).max(0.0)),
                ]
                .into_iter()
                .flatten()
                .fold(f32::INFINITY, f32::min);
                let is_shortcut = around_network > 3.0 * route_length + 20.0;
                let stays_on_ground = cost / route_length.max(1.0) <= MAX_COST_PER_PX;
                if target.style.kind != EdgeKind::Lift && leaves_ahead && is_shortcut && stays_on_ground {
                    found = Some(WalkwayContinuation {
                        dead_end: dead_end as u32,
                        source_edge,
                        target_edge,
                        route: rdp(&route, 1.0),
                        cost,
                    });
                    break;
                }
                // The first contact with a path decides for that path; search on past it.
                rejected_targets.insert(target_edge);
            }
            if (pixel_x as f32 - position[0]).hypot(pixel_y as f32 - position[1]) > reach {
                continue;
            }
            for (step_x, step_y, step_length) in NEIGHBORS {
                let (next_x, next_y) = (pixel_x as isize + step_x, pixel_y as isize + step_y);
                if next_x < 0 || next_y < 0 || next_x >= width as isize || next_y >= height as isize {
                    continue;
                }
                let next_pixel = next_y as usize * width + next_x as usize;
                if !walkable_area[next_pixel] && !evidence.park_path_mask[next_pixel] {
                    continue;
                }
                let next_cost = cost + step_length * cost_field[next_pixel];
                if next_cost > max_search_cost || next_cost >= route_costs.get(&next_pixel).copied().unwrap_or(f32::INFINITY) {
                    continue;
                }
                route_costs.insert(next_pixel, next_cost);
                previous_pixel.insert(next_pixel, pixel_index);
                heap.push(HeapEntry { cost: next_cost, pixel_index: next_pixel });
            }
        }
        proposals.extend(found);
    }
    proposals.sort_by(|left, right| left.cost.total_cmp(&right.cost));

    let mut splits_by_edge: HashMap<usize, Vec<PolylineSplit>> = HashMap::new();
    let mut new_bridges = Vec::new();
    let mut joined_dead_ends: HashSet<u32> = HashSet::new();
    for proposal in proposals {
        if joined_dead_ends.contains(&proposal.dead_end) {
            continue;
        }
        let target = &edges[proposal.target_edge].edge;
        let landing = *proposal.route.last().unwrap();
        let endpoint_landing = [target.a, target.b].into_iter().find(|&node| {
            let node_position = nodes[node as usize].pos;
            (node_position[0] - landing[0]).hypot(node_position[1] - landing[1]) <= NODE_LANDING_PX
        });
        let landing_node = if let Some(node) = endpoint_landing {
            node
        } else if let Some(existing) = splits_by_edge.get(&proposal.target_edge).and_then(|splits| {
            splits.iter().find(|split| (split.3[0] - landing[0]).hypot(split.3[1] - landing[1]) <= NODE_LANDING_PX)
        }) {
            existing.4
        } else {
            let (projected, segment_index, t, arc) = project_point_onto_polyline(landing, &target.pts);
            let node = nodes.len() as u32;
            nodes.push(Node { pos: projected });
            splits_by_edge.entry(proposal.target_edge).or_default().push((arc, segment_index, t, projected, node));
            node
        };
        if landing_node == proposal.dead_end {
            continue;
        }
        joined_dead_ends.insert(proposal.dead_end);
        joined_dead_ends.insert(landing_node);
        let source = &edges[proposal.source_edge];
        let mut route = proposal.route;
        *route.last_mut().unwrap() = nodes[landing_node as usize].pos;
        new_bridges.push(SolvedEdge {
            edge: Edge {
                a: proposal.dead_end,
                b: landing_node,
                length: poly_len(&route),
                pts: route,
                width: source.edge.width,
                mean_p: source.edge.mean_p,
                text_frac: 0.0,
            },
            style: source.style.clone(),
            provenance: EdgeProvenance::Bridged { geodesic_cost: proposal.cost, crosses_text: false },
            confidence: 0.55,
        });
    }
    apply_polyline_splits(edges, splits_by_edge);
    let bridged_length = new_bridges.iter().map(|bridge| bridge.edge.length).sum();
    let bridge_count = new_bridges.len();
    edges.extend(new_bridges);
    (bridge_count, bridged_length)
}

/// Bridge fragmented gaps across text, icons, and dashed lines using bounded
/// style-gated Dijkstra + Kruskal union-find spanning forest selection.
pub fn solve(
    graph: &TraceGraph,
    styles: &[EdgeStyle],
    evidence: &Evidence,
    params: &SolveParams,
) -> SolvedGraph {
    assert_eq!(
        graph.edges.len(),
        styles.len(),
        "solve: styles length must match graph.edges length"
    );

    let mut nodes = graph.nodes.clone();
    let (_, initial_components) = graph.node_components();
    let cost_field = build_cost_field(evidence);
    let (component_raster, edge_raster) = graph.edge_label_raster();
    let all_endpoints = graph.endpoints(12.0);
    let mut endpoints_by_node: HashMap<u32, usize> = HashMap::new();
    for (ep_index, endpoint) in all_endpoints.iter().enumerate() {
        endpoints_by_node.insert(endpoint.node, ep_index);
    }

    let mut candidates = Vec::new();
    for (ep_index, endpoint) in all_endpoints.iter().enumerate() {
        if graph.edges[endpoint.edge].mean_p < params.min_endpoint_evidence {
            continue;
        }
        candidates.extend(search_bridge_from_endpoint(
            ep_index,
            endpoint,
            &endpoints_by_node,
            &all_endpoints,
            graph,
            styles,
            evidence,
            &cost_field,
            &component_raster,
            &edge_raster,
            params,
        ));
    }

    candidates.sort_by(|left, right| {
        left.cost_per_px
            .total_cmp(&right.cost_per_px)
            .then_with(|| left.length_px.total_cmp(&right.length_px))
    });

    let mut uf = DisjointSet::new(initial_components.max(1));
    let mut used_endpoints = HashSet::new();
    let mut accepted_bridges = Vec::new();
    for candidate in candidates {
        if used_endpoints.contains(&candidate.source_endpoint_index) {
            continue;
        }
        if let Some(target_node) = candidate.target_node_opt {
            if let Some(&target_ep_index) = endpoints_by_node.get(&target_node) {
                if used_endpoints.contains(&target_ep_index) {
                    continue;
                }
            }
        }
        if uf.union(candidate.source_component, candidate.target_component) {
            used_endpoints.insert(candidate.source_endpoint_index);
            if let Some(target_node) = candidate.target_node_opt {
                if let Some(&target_ep_index) = endpoints_by_node.get(&target_node) {
                    used_endpoints.insert(target_ep_index);
                }
            }
            accepted_bridges.push(candidate);
        }
    }

    // Group interior-edge landings by target edge so we can split edges cleanly.
    let mut interior_splits: HashMap<usize, Vec<(f32, usize, f32, [f32; 2], u32)>> =
        HashMap::new();
    let mut resolved_bridge_targets: Vec<u32> = Vec::with_capacity(accepted_bridges.len());
    for bridge in &accepted_bridges {
        if let Some(target_node) = bridge.target_node_opt {
            resolved_bridge_targets.push(target_node);
        } else {
            let target_poly = &graph.edges[bridge.target_edge].pts;
            let (proj, seg_idx, t, arc) =
                project_point_onto_polyline(bridge.landing_point, target_poly);
            let split_node_id = nodes.len() as u32;
            nodes.push(Node { pos: proj });
            interior_splits
                .entry(bridge.target_edge)
                .or_default()
                .push((arc, seg_idx, t, proj, split_node_id));
            resolved_bridge_targets.push(split_node_id);
        }
    }

    let mut solved_edges = Vec::with_capacity(graph.edges.len() + accepted_bridges.len());
    for (edge_index, edge) in graph.edges.iter().enumerate() {
        let style = styles[edge_index].clone();
        let confidence = edge.mean_p.clamp(0.1, 1.0);
        if let Some(mut splits) = interior_splits.remove(&edge_index) {
            splits.sort_by(|left, right| left.0.total_cmp(&right.0));
            let pieces = slice_polyline_at_splits(&edge.pts, &splits, edge.a, edge.b);
            for (piece_a, piece_b, piece_pts) in pieces {
                let piece_len = poly_len(&piece_pts);
                solved_edges.push(SolvedEdge {
                    edge: Edge {
                        a: piece_a,
                        b: piece_b,
                        pts: piece_pts,
                        length: piece_len,
                        width: edge.width,
                        mean_p: edge.mean_p,
                        text_frac: edge.text_frac,
                    },
                    style: style.clone(),
                    provenance: EdgeProvenance::Traced,
                    confidence,
                });
            }
        } else {
            solved_edges.push(SolvedEdge {
                edge: edge.clone(),
                style,
                provenance: EdgeProvenance::Traced,
                confidence,
            });
        }
    }

    let mut bridges_added = 0usize;
    let mut bridged_length_px = 0.0f32;
    for (bridge_index, mut bridge) in accepted_bridges.into_iter().enumerate() {
        let target_node = resolved_bridge_targets[bridge_index];
        *bridge.polyline.last_mut().unwrap() = nodes[target_node as usize].pos;
        let length = poly_len(&bridge.polyline);
        let source_style = styles[bridge.source_edge].clone();
        let confidence = (1.0 / (1.0 + 0.15 * bridge.cost_per_px)).clamp(0.2, 0.92);
        solved_edges.push(SolvedEdge {
            edge: Edge {
                a: bridge.source_node,
                b: target_node,
                pts: bridge.polyline,
                length,
                width: graph.edges[bridge.source_edge].width,
                mean_p: graph.edges[bridge.source_edge].mean_p,
                text_frac: if bridge.crosses_text { 0.5 } else { 0.0 },
            },
            style: source_style,
            provenance: EdgeProvenance::Bridged {
                geodesic_cost: bridge.geodesic_cost,
                crosses_text: bridge.crosses_text,
            },
            confidence,
        });
        bridges_added += 1;
        bridged_length_px += length;
    }

    if params.split_crossings {
        split_unjunctioned_crossings(&mut nodes, &mut solved_edges);
    }
    if params.endpoint_snap_px > 0.0 {
        let (gap_bridges, gap_bridge_length) =
            join_dead_ends_across_small_gaps(&mut nodes, &mut solved_edges, params);
        bridges_added += gap_bridges;
        bridged_length_px += gap_bridge_length;
    }

    if params.walkway_continuation_px > 0.0 {
        if let Some(region) = &evidence.map_region {
            let (continuations, continuation_length) =
                continue_dead_ends_along_walkways(&mut nodes, &mut solved_edges, evidence, &region.artwork, &cost_field, params);
            bridges_added += continuations;
            bridged_length_px += continuation_length;
        }
    }

    merge_close_compatible_nodes(&mut nodes, &mut solved_edges, params);
    let (compacted_nodes, component_count) = compact_nodes(nodes, &mut solved_edges);

    let _ = trace::poly_len;
    SolvedGraph {
        width: graph.w,
        height: graph.h,
        nodes: compacted_nodes,
        edges: solved_edges,
        bridges_added,
        bridged_length_px,
        component_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::{srgb_to_lab, Evidence, ExtractionMode};
    use crate::trace::{trace, TraceInput, TraceParams};

    fn make_synthetic_evidence(
        width: usize,
        height: usize,
        lab_bg: [f32; 3],
    ) -> Evidence {
        let pixel_count = width * height;
        Evidence {
            w: width,
            h: height,
            centerline: vec![0.0; pixel_count],
            road_like: vec![1.0; pixel_count],
            text: vec![false; pixel_count],
            tree: vec![false; pixel_count],
            excluded: vec![false; pixel_count],
            lift_mask: vec![false; pixel_count],
            ribbon_mask: vec![false; pixel_count],
            ski_runs: None,
            band_mask: vec![false; pixel_count],
            map_region: None,
            park_path_mask: vec![false; pixel_count],
            open_area_mask: vec![false; pixel_count],
            resolved_mode: ExtractionMode::Ski,
            ridge: vec![0.0; pixel_count],
            lab: vec![lab_bg; pixel_count],
            bg: vec![lab_bg; pixel_count],
            strong_thr: 1.6,
        }
    }

    fn paint_segment(
        evidence: &mut Evidence,
        start: [f32; 2],
        end: [f32; 2],
        thickness: f32,
        ink_lab: [f32; 3],
    ) {
        let delta_x = end[0] - start[0];
        let delta_y = end[1] - start[1];
        let len_sq = (delta_x * delta_x + delta_y * delta_y).max(1e-6);
        for y in 0..evidence.h {
            for x in 0..evidence.w {
                let t = (((x as f32 - start[0]) * delta_x + (y as f32 - start[1]) * delta_y)
                    / len_sq)
                    .clamp(0.0, 1.0);
                let px = start[0] + t * delta_x;
                let py = start[1] + t * delta_y;
                if (x as f32 - px).hypot(y as f32 - py) <= thickness * 0.5 {
                    let offset = y * evidence.w + x;
                    evidence.centerline[offset] = 1.0;
                    evidence.lab[offset] = ink_lab;
                }
            }
        }
    }

    #[test]
    fn bridges_road_split_by_text_gap() {
        let (width, height) = (160, 80);
        let snow = srgb_to_lab(245, 245, 245);
        let road = srgb_to_lab(90, 90, 90);
        let mut evidence = make_synthetic_evidence(width, height, snow);
        paint_segment(&mut evidence, [15.0, 40.0], [65.0, 40.0], 5.0, road);
        paint_segment(&mut evidence, [95.0, 40.0], [145.0, 40.0], 5.0, road);
        for y in 30..50 {
            for x in 63..98 {
                evidence.text[y * width + x] = true;
            }
        }
        let traced = trace(
            &TraceInput {
                w: width,
                h: height,
                centerline: &evidence.centerline,
                road_like: &evidence.road_like,
                text: &evidence.text,
                outside: &evidence.excluded,
            },
            &TraceParams::default(),
        );
        assert_eq!(traced.node_components().1, 2);
        let styles = crate::style::classify(&traced, &evidence, None);
        let solved = solve(&traced, &styles, &evidence, &SolveParams::default());
        assert_eq!(solved.bridges_added, 1);
        assert_eq!(solved.component_count, 1);
        assert!(solved.edges.iter().any(|e| matches!(
            e.provenance,
            EdgeProvenance::Bridged {
                crosses_text: true,
                ..
            }
        )));
    }

    #[test]
    fn bridges_dashed_orange_lift_segments() {
        let (width, height) = (180, 80);
        let snow = srgb_to_lab(245, 245, 245);
        let orange = srgb_to_lab(245, 130, 25);
        let mut evidence = make_synthetic_evidence(width, height, snow);
        paint_segment(&mut evidence, [20.0, 40.0], [75.0, 40.0], 4.0, orange);
        paint_segment(&mut evidence, [92.0, 40.0], [155.0, 40.0], 4.0, orange);
        for y in 36..44 {
            for x in 72..95 {
                evidence.lift_mask[y * width + x] = true;
            }
        }
        let traced = trace(
            &TraceInput {
                w: width,
                h: height,
                centerline: &evidence.centerline,
                road_like: &evidence.road_like,
                text: &evidence.text,
                outside: &evidence.excluded,
            },
            &TraceParams::default(),
        );
        assert_eq!(traced.node_components().1, 2);
        let legend = crate::style::Legend::ski_convention();
        let styles = crate::style::classify(&traced, &evidence, Some(&legend));
        let solved = solve(&traced, &styles, &evidence, &SolveParams::default());
        assert_eq!(solved.bridges_added, 1);
        assert_eq!(solved.component_count, 1);
    }

    fn grey_road_style(kind: EdgeKind) -> EdgeStyle {
        EdgeStyle {
            ink_lab: srgb_to_lab(170, 160, 140),
            family: ColorFamily::Grey,
            kind,
            difficulty: Difficulty::Unknown,
            coverage: 0.9,
            is_dashed: false,
        }
    }

    fn straight_edge(a: u32, b: u32, start: [f32; 2], end: [f32; 2], kind: EdgeKind) -> SolvedEdge {
        let pts = vec![start, [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0], end];
        SolvedEdge {
            edge: Edge { a, b, length: poly_len(&pts), pts, width: 4.0, mean_p: 0.9, text_frac: 0.0 },
            style: grey_road_style(kind),
            provenance: EdgeProvenance::Traced,
            confidence: 0.9,
        }
    }

    fn component_count_of(node_count: usize, edges: &[SolvedEdge]) -> usize {
        let mut sets = DisjointSet::new(node_count);
        for solved_edge in edges {
            sets.union(solved_edge.edge.a, solved_edge.edge.b);
        }
        let used: HashSet<u32> = edges.iter().flat_map(|solved_edge| [solved_edge.edge.a, solved_edge.edge.b]).collect();
        used.into_iter().map(|node| sets.find(node)).collect::<HashSet<_>>().len()
    }

    #[test]
    fn crossing_roads_get_a_shared_junction_but_lifts_pass_over() {
        let mut nodes = vec![
            Node { pos: [0.0, 50.0] },
            Node { pos: [100.0, 50.0] },
            Node { pos: [50.0, 0.0] },
            Node { pos: [50.0, 100.0] },
        ];
        let mut edges = vec![
            straight_edge(0, 1, [0.0, 50.0], [100.0, 50.0], EdgeKind::Plain),
            straight_edge(2, 3, [50.0, 0.0], [50.0, 100.0], EdgeKind::Plain),
        ];
        assert_eq!(split_unjunctioned_crossings(&mut nodes, &mut edges), 1);
        assert_eq!(edges.len(), 4, "each road split into two pieces");
        let junction = nodes.len() as u32 - 1;
        assert!((nodes[junction as usize].pos[0] - 50.0).abs() < 1e-3 && (nodes[junction as usize].pos[1] - 50.0).abs() < 1e-3);
        assert_eq!(edges.iter().filter(|solved_edge| solved_edge.edge.a == junction || solved_edge.edge.b == junction).count(), 4);
        assert!((edges.iter().map(|solved_edge| solved_edge.edge.length).sum::<f32>() - 200.0).abs() < 1e-3);
        assert_eq!(component_count_of(nodes.len(), &edges), 1);

        let mut lift_nodes = vec![
            Node { pos: [0.0, 50.0] },
            Node { pos: [100.0, 50.0] },
            Node { pos: [50.0, 0.0] },
            Node { pos: [50.0, 100.0] },
        ];
        let mut lift_edges = vec![
            straight_edge(0, 1, [0.0, 50.0], [100.0, 50.0], EdgeKind::Plain),
            straight_edge(2, 3, [50.0, 0.0], [50.0, 100.0], EdgeKind::Lift),
        ];
        assert_eq!(split_unjunctioned_crossings(&mut lift_nodes, &mut lift_edges), 0);
        assert_eq!(lift_edges.len(), 2);
    }

    #[test]
    fn dead_end_stopping_short_of_a_road_is_joined_with_a_split() {
        // A side road stops 8 px short of a main road (a label covered the join).
        let mut nodes = vec![
            Node { pos: [0.0, 50.0] },
            Node { pos: [120.0, 50.0] },
            Node { pos: [60.0, 0.0] },
            Node { pos: [60.0, 42.0] },
        ];
        let mut edges = vec![
            straight_edge(0, 1, [0.0, 50.0], [120.0, 50.0], EdgeKind::Plain),
            straight_edge(2, 3, [60.0, 0.0], [60.0, 42.0], EdgeKind::Plain),
        ];
        let (bridges, bridged_length) = join_dead_ends_across_small_gaps(&mut nodes, &mut edges, &SolveParams::default());
        assert_eq!(bridges, 1);
        assert!((bridged_length - 8.0).abs() < 1e-3);
        assert_eq!(component_count_of(nodes.len(), &edges), 1);
        let landing = nodes.len() - 1;
        assert!((nodes[landing].pos[0] - 60.0).abs() < 1e-3 && (nodes[landing].pos[1] - 50.0).abs() < 1e-3);
        assert_eq!(edges.len(), 4, "main road split at the landing point plus the bridge");

        // Already connected nearby through the network: no redundant shortcut.
        let mut looped_nodes = vec![Node { pos: [0.0, 50.0] }, Node { pos: [40.0, 50.0] }, Node { pos: [40.0, 44.0] }];
        let mut looped_edges = vec![
            straight_edge(0, 1, [0.0, 50.0], [40.0, 50.0], EdgeKind::Plain),
            straight_edge(1, 2, [40.0, 50.0], [40.0, 44.0], EdgeKind::Plain),
        ];
        assert_eq!(join_dead_ends_across_small_gaps(&mut looped_nodes, &mut looped_edges, &SolveParams::default()).0, 0);

        // A dead end facing the road joins it; one running parallel beside it does not.
        let mut facing_nodes = vec![Node { pos: [0.0, 50.0] }, Node { pos: [120.0, 50.0] }, Node { pos: [60.0, 58.0] }, Node { pos: [60.0, 100.0] }];
        let mut facing_edges = vec![
            straight_edge(0, 1, [0.0, 50.0], [120.0, 50.0], EdgeKind::Plain),
            straight_edge(2, 3, [60.0, 58.0], [60.0, 100.0], EdgeKind::Plain),
        ];
        let mut params = SolveParams::default();
        params.endpoint_snap_px = 12.0;
        let (facing_bridges, _) = join_dead_ends_across_small_gaps(&mut facing_nodes, &mut facing_edges, &params);
        assert_eq!(facing_bridges, 1, "the end at y=58 faces the road and joins it");
        let mut sideways_nodes = vec![Node { pos: [0.0, 50.0] }, Node { pos: [120.0, 50.0] }, Node { pos: [60.0, 58.0] }, Node { pos: [100.0, 58.0] }];
        let mut sideways_edges = vec![
            straight_edge(0, 1, [0.0, 50.0], [120.0, 50.0], EdgeKind::Plain),
            straight_edge(2, 3, [60.0, 58.0], [100.0, 58.0], EdgeKind::Plain),
        ];
        assert_eq!(join_dead_ends_across_small_gaps(&mut sideways_nodes, &mut sideways_edges, &params).0, 0, "parallel ends are not joined sideways");
    }

    #[test]
    fn refuses_to_bridge_parallel_green_and_red_ski_runs() {
        let (width, height) = (160, 100);
        let snow = srgb_to_lab(245, 245, 245);
        let green = srgb_to_lab(160, 205, 0);
        let red = srgb_to_lab(215, 35, 40);
        let mut evidence = make_synthetic_evidence(width, height, snow);
        paint_segment(&mut evidence, [20.0, 40.0], [75.0, 40.0], 5.0, green);
        paint_segment(&mut evidence, [88.0, 40.0], [140.0, 40.0], 5.0, red);
        for y in 32..48 {
            for x in 72..92 {
                evidence.text[y * width + x] = true;
            }
        }
        let traced = trace(
            &TraceInput {
                w: width,
                h: height,
                centerline: &evidence.centerline,
                road_like: &evidence.road_like,
                text: &evidence.text,
                outside: &evidence.excluded,
            },
            &TraceParams::default(),
        );
        let legend = crate::style::Legend::ski_convention();
        let styles = crate::style::classify(&traced, &evidence, Some(&legend));
        let solved = solve(&traced, &styles, &evidence, &SolveParams::default());
        assert_eq!(solved.bridges_added, 0);
        assert_eq!(solved.component_count, 2);
    }

    #[test]
    fn refuses_to_bridge_across_open_empty_canvas_beyond_budget() {
        let (width, height) = (160, 80);
        let paper = srgb_to_lab(240, 235, 220);
        let road = srgb_to_lab(100, 95, 85);
        let mut evidence = make_synthetic_evidence(width, height, paper);
        paint_segment(&mut evidence, [15.0, 40.0], [55.0, 40.0], 5.0, road);
        paint_segment(&mut evidence, [95.0, 40.0], [145.0, 40.0], 5.0, road);
        let traced = trace(
            &TraceInput {
                w: width,
                h: height,
                centerline: &evidence.centerline,
                road_like: &evidence.road_like,
                text: &evidence.text,
                outside: &evidence.excluded,
            },
            &TraceParams::default(),
        );
        let styles = crate::style::classify(&traced, &evidence, None);
        let solved = solve(&traced, &styles, &evidence, &SolveParams::default());
        assert_eq!(solved.bridges_added, 0);
        assert_eq!(solved.component_count, 2);
    }
}
