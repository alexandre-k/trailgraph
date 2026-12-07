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
    let max_expansions = ((max_budget_len * max_budget_len * 3.5) as usize).clamp(1024, 32768);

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
