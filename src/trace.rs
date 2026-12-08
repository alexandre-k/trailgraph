//! `trace.rs` — evidence heatmaps -> topological graph (nodes + curved polylines).
//!
//! Input is the *evidence* produced upstream (net heatmaps, or candidate scores): a
//! centerline probability, a "road-like" class probability, a text mask and an
//! outside-the-map mask. Output is a pixel-accurate graph whose node positions and
//! polylines are in the same pixel frame as the input (rectified map space).
//!
//! Pixel convention: a pixel index `(x, y)` has its centre at coordinates `(x, y)`.
//!
//! Pipeline:
//!   1. prob = centerline * road_like, hysteresis threshold (outside mask excluded)
//!   2. drop connected components that are text (mostly inside the text mask AND not
//!      road-like) or tiny
//!   3. chamfer EDT, then priority-ordered topology-preserving thinning
//!      (remove boundary pixels in order of increasing distance if they are "simple"
//!      points and not line ends) -> 1px skeleton that keeps connectivity exactly
//!   4. classify skeleton pixels (end / path / junction via neighbour components),
//!      cluster junction pixels into nodes, walk paths between nodes (pure cycles too)
//!   5. prune spurs, drop tiny islands, merge degree-2 nodes
//!   6. smooth + RDP-simplify polylines, extend dead ends by half the stroke width
//!      (a medial axis stops one radius short of the true end)

use crate::classical::Evidence;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

// ---------------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct TraceParams {
    /// Hysteresis: pixels >= hi seed, pixels >= lo grow.
    pub hi: f32,
    pub lo: f32,
    pub min_component_px: usize,
    /// Drop a component if this fraction of it lies in the text mask ...
    pub text_drop_frac: f32,
    /// ... and its mean road_like is below this.
    pub text_road_like_max: f32,
    /// Dead-end stubs shorter than max(spur_len, 1.2 * width) are removed.
    pub spur_len: f32,
    /// Isolated segments / loops shorter than this are removed.
    pub min_island_len: f32,
    pub smooth_window: usize,
    pub rdp_eps: f32,
    /// Extend dead ends by half the local stroke width along the end tangent.
    pub extend_ends: bool,
    /// Arc length used to estimate an endpoint tangent.
    pub tangent_len: f32,
}

impl Default for TraceParams {
    fn default() -> Self {
        Self {
            hi: 0.5,
            lo: 0.25,
            min_component_px: 20,
            text_drop_frac: 0.8,
            text_road_like_max: 0.5,
            spur_len: 10.0,
            min_island_len: 12.0,
            smooth_window: 5,
            rdp_eps: 0.8,
            extend_ends: true,
            tangent_len: 12.0,
        }
    }
}

impl TraceParams {
    /// Parameters for a work image of `width × height` px: spurs and islands scale with it.
    pub fn for_work_image(width: usize, height: usize) -> Self {
        let max_side = width.max(height) as f32;
        Self {
            min_component_px: 24,
            spur_len: (max_side / 60.0).max(8.0),
            min_island_len: (max_side / 28.0).max(12.0),
            ..Default::default()
        }
    }
}

/// Trace the path network of `evidence`. On ski maps the lifts are traced on their own and
/// appended, so a lift that crosses a run is not joined to it there (lifts board and leave at
/// their ends; `solve` connects those ends to the runs).
pub fn trace_evidence(evidence: &Evidence, params: &TraceParams) -> TraceGraph {
    let mut graph = trace(
        &TraceInput {
            w: evidence.w,
            h: evidence.h,
            centerline: &evidence.centerline,
            road_like: &evidence.road_like,
            text: &evidence.text,
            outside: &evidence.excluded,
        },
        params,
    );
    if evidence.ski_runs.is_some() {
        let pixel_count = evidence.w * evidence.h;
        let lift_centerline: Vec<f32> = evidence.lift_mask.iter().map(|&is_lift| if is_lift { 1.0 } else { 0.0 }).collect();
        let lifts = trace(
            &TraceInput {
                w: evidence.w,
                h: evidence.h,
                centerline: &lift_centerline,
                road_like: &vec![1.0; pixel_count],
                text: &vec![false; pixel_count],
                outside: &evidence.excluded,
            },
            params,
        );
        let node_offset = graph.nodes.len() as u32;
        graph.nodes.extend(lifts.nodes);
        graph.edges.extend(lifts.edges.into_iter().map(|mut edge| {
            edge.a += node_offset;
            edge.b += node_offset;
            edge
        }));
    }
    graph
}

pub struct TraceInput<'a> {
    pub w: usize,
    pub h: usize,
    /// P(pixel is on a centerline), row-major, [0,1].
    pub centerline: &'a [f32],
    /// P(pixel belongs to a routable stroke class), [0,1].
    pub road_like: &'a [f32],
    /// Dilated text / legend mask: traversable evidence-wise, but a component that is
    /// almost entirely inside it and not road-like is text, not a path.
    pub text: &'a [bool],
    /// Pixels outside the map frame, or inside the border band: always ignored.
    pub outside: &'a [bool],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub pos: [f32; 2],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    /// Polyline from node `a` to node `b`, endpoints included.
    pub pts: Vec<[f32; 2]>,
    pub length: f32,
    /// Median thickness of the supporting mask along the edge, in px.
    pub width: f32,
    /// Mean evidence (centerline * road_like) along the edge.
    pub mean_p: f32,
    /// Fraction of the edge's pixels lying in the text mask.
    pub text_frac: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Endpoint {
    pub node: u32,
    pub edge: usize,
    pub pos: [f32; 2],
    /// Unit vector pointing *out of* the path at this dead end.
    pub tangent: [f32; 2],
    pub width: f32,
    pub comp: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceGraph {
    pub w: usize,
    pub h: usize,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl TraceGraph {
    pub fn degrees(&self) -> Vec<u32> {
        let mut degrees = vec![0u32; self.nodes.len()];
        for edge in &self.edges {
            degrees[edge.a as usize] += 1;
            degrees[edge.b as usize] += 1;
        }
        degrees
    }

    /// Connected component id per node, and the number of components.
    pub fn node_components(&self) -> (Vec<u32>, usize) {
        let node_count = self.nodes.len();
        let mut parent: Vec<u32> = (0..node_count as u32).collect();
        fn find_root(parent: &mut [u32], node: u32) -> u32 {
            let mut root = node;
            while parent[root as usize] != root {
                root = parent[root as usize];
            }
            let mut cursor = node;
            while parent[cursor as usize] != root {
                let next_parent = parent[cursor as usize];
                parent[cursor as usize] = root;
                cursor = next_parent;
            }
            root
        }
        for edge in &self.edges {
            let (root_a, root_b) = (find_root(&mut parent, edge.a), find_root(&mut parent, edge.b));
            if root_a != root_b {
                parent[root_a as usize] = root_b;
            }
        }
        let mut mapping = std::collections::HashMap::new();
        let mut component_ids = vec![0u32; node_count];
        for node_index in 0..node_count {
            let root = find_root(&mut parent, node_index as u32);
            let next_id = mapping.len() as u32;
            component_ids[node_index] = *mapping.entry(root).or_insert(next_id);
        }
        (component_ids, mapping.len())
    }

    /// Dead ends with outward tangents; input for style-gated, tangent-aware bridging.
    pub fn endpoints(&self, tangent_len: f32) -> Vec<Endpoint> {
        let degrees = self.degrees();
        let (components, _) = self.node_components();
        let mut endpoints = Vec::new();
        for (edge_index, edge) in self.edges.iter().enumerate() {
            for (node, at_start) in [(edge.a, true), (edge.b, false)] {
                if edge.a == edge.b || degrees[node as usize] != 1 {
                    continue;
                }
                let tangent = end_tangent(&edge.pts, at_start, tangent_len);
                let position = if at_start {
                    edge.pts[0]
                } else {
                    *edge.pts.last().unwrap()
                };
                endpoints.push(Endpoint {
                    node,
                    edge: edge_index,
                    pos: position,
                    tangent,
                    width: edge.width,
                    comp: components[node as usize],
                });
            }
        }
        endpoints
    }

    /// Rasterise the graph: 0 = background, otherwise `component id + 1`.
    pub fn label_raster(&self) -> Vec<u32> {
        let (components, _) = self.node_components();
        let mut raster = vec![0u32; self.w * self.h];
        for edge in &self.edges {
            let component_label = components[edge.a as usize] + 1;
            for segment in edge.pts.windows(2) {
                raster_line(&mut raster, self.w, self.h, segment[0], segment[1], component_label);
            }
        }
        raster
    }

    /// Rasterise both component labels (`0 = background`, else `component + 1`)
    /// and edge indices (`-1 = background`, else `edge_index as i32`).
    pub fn edge_label_raster(&self) -> (Vec<u32>, Vec<i32>) {
        let (components, _) = self.node_components();
        let mut component_raster = vec![0u32; self.w * self.h];
        let mut edge_raster = vec![-1i32; self.w * self.h];
        for (edge_index, edge) in self.edges.iter().enumerate() {
            let component_label = components[edge.a as usize] + 1;
            let edge_label = edge_index as i32;
            for segment in edge.pts.windows(2) {
                raster_line_with_edge(
                    &mut component_raster,
                    &mut edge_raster,
                    self.w,
                    self.h,
                    segment[0],
                    segment[1],
                    component_label,
                    edge_label,
                );
            }
        }
        (component_raster, edge_raster)
    }

    pub fn total_length(&self) -> f32 {
        self.edges.iter().map(|edge| edge.length).sum()
    }
}

// ---------------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------------

pub fn trace(inp: &TraceInput, prm: &TraceParams) -> TraceGraph {
    let (w, h) = (inp.w, inp.h);
    let n = w * h;
    assert!(
        inp.centerline.len() == n
            && inp.road_like.len() == n
            && inp.text.len() == n
            && inp.outside.len() == n,
        "trace: input buffers must all be w*h"
    );
    let prob: Vec<f32> = (0..n)
        .map(|i| (inp.centerline[i] * inp.road_like[i]).clamp(0.0, 1.0))
        .collect();

    let mut mask = hysteresis(&prob, w, h, prm.hi, prm.lo, inp.outside);
    filter_components(&mut mask, w, h, prm, inp.road_like, inp.text);
    let edt = chamfer_edt(&mask, w, h);
    let mut skel = mask;
    thin(&mut skel, &edt, w, h);
    let raw = skeleton_to_graph(&mut skel, &edt, &prob, inp.text, w, h);
    finalize(raw, prm, w, h)
}

// ---------------------------------------------------------------------------------
// Stage 1-2: hysteresis + component filtering
// ---------------------------------------------------------------------------------

const RING: [(i32, i32); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

fn hysteresis(p: &[f32], w: usize, h: usize, hi: f32, lo: f32, outside: &[bool]) -> Vec<bool> {
    let n = w * h;
    let mut m = vec![false; n];
    let mut stack = Vec::new();
    for i in 0..n {
        if !outside[i] && p[i] >= hi {
            m[i] = true;
            stack.push(i);
        }
    }
    while let Some(i) = stack.pop() {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (dx, dy) in RING {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if !m[j] && !outside[j] && p[j] >= lo {
                m[j] = true;
                stack.push(j);
            }
        }
    }
    m
}

fn filter_components(
    mask: &mut [bool],
    w: usize,
    h: usize,
    prm: &TraceParams,
    road_like: &[f32],
    text: &[bool],
) {
    let n = w * h;
    let mut seen = vec![false; n];
    let mut pix = Vec::new();
    for s in 0..n {
        if !mask[s] || seen[s] {
            continue;
        }
        pix.clear();
        pix.push(s);
        seen[s] = true;
        let mut k = 0;
        while k < pix.len() {
            let i = pix[k];
            k += 1;
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for (dx, dy) in RING {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    pix.push(j);
                }
            }
        }
        let cnt = pix.len() as f32;
        let tcnt = pix.iter().filter(|&&i| text[i]).count() as f32;
        let rl = pix.iter().map(|&i| road_like[i]).sum::<f32>() / cnt;
        let is_text = tcnt / cnt >= prm.text_drop_frac && rl < prm.text_road_like_max;
        if pix.len() < prm.min_component_px || is_text {
            for &i in &pix {
                mask[i] = false;
            }
        }
    }
}

// ---------------------------------------------------------------------------------
// Stage 3: EDT + thinning
// ---------------------------------------------------------------------------------

/// 3-4 chamfer distance (3 per axial step ~ 1 px). Outside the image counts as background.
pub fn chamfer_edt(mask: &[bool], w: usize, h: usize) -> Vec<u32> {
    const INF: u32 = u32::MAX / 4;
    let mut d: Vec<u32> = mask.iter().map(|&m| if m { INF } else { 0 }).collect();
    let get = |d: &[u32], x: i32, y: i32| -> u32 {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            0
        } else {
            d[y as usize * w + x as usize]
        }
    };
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let v = (get(&d, x - 1, y) + 3)
                .min(get(&d, x - 1, y - 1) + 4)
                .min(get(&d, x, y - 1) + 3)
                .min(get(&d, x + 1, y - 1) + 4);
            d[i] = d[i].min(v);
        }
    }
    for y in (0..h as i32).rev() {
        for x in (0..w as i32).rev() {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let v = (get(&d, x + 1, y) + 3)
                .min(get(&d, x + 1, y + 1) + 4)
                .min(get(&d, x, y + 1) + 3)
                .min(get(&d, x - 1, y + 1) + 4);
            d[i] = d[i].min(v);
        }
    }
    d
}

fn ring_of(mask: &[bool], w: usize, h: usize, x: i32, y: i32) -> [bool; 8] {
    let mut nb = [false; 8];
    for (k, (dx, dy)) in RING.iter().enumerate() {
        let (nx, ny) = (x + dx, y + dy);
        nb[k] = nx >= 0
            && ny >= 0
            && nx < w as i32
            && ny < h as i32
            && mask[ny as usize * w + nx as usize];
    }
    nb
}

fn adj8(i: usize, j: usize) -> bool {
    let (a, b) = (RING[i], RING[j]);
    i != j && (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1
}

fn adj4(i: usize, j: usize) -> bool {
    let (a, b) = (RING[i], RING[j]);
    (a.0 - b.0).abs() + (a.1 - b.1).abs() == 1
}

/// Connected components among ring entries equal to `val` under the given adjacency.
fn ring_components(nb: &[bool; 8], val: bool, adj: fn(usize, usize) -> bool) -> ([i8; 8], i8) {
    let mut lab = [-1i8; 8];
    let mut n = 0i8;
    for s in 0..8 {
        if nb[s] != val || lab[s] >= 0 {
            continue;
        }
        let mut stack = [0usize; 8];
        let mut sp = 1;
        stack[0] = s;
        lab[s] = n;
        while sp > 0 {
            sp -= 1;
            let i = stack[sp];
            for j in 0..8 {
                if nb[j] == val && lab[j] < 0 && adj(i, j) {
                    lab[j] = n;
                    stack[sp] = j;
                    sp += 1;
                }
            }
        }
        n += 1;
    }
    (lab, n)
}

/// (8,4) simple point: deleting it changes neither the foreground nor background topology.
fn is_simple(nb: &[bool; 8]) -> bool {
    let (_, nf) = ring_components(nb, true, adj8);
    if nf != 1 {
        return false;
    }
    let (lab, _) = ring_components(nb, false, adj4);
    let mut seen = 0u8;
    for k in [0usize, 2, 4, 6] {
        if !nb[k] {
            seen |= 1 << lab[k];
        }
    }
    seen.count_ones() == 1
}

fn thin(mask: &mut [bool], edt: &[u32], w: usize, h: usize) {
    let n = w * h;
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    for i in 0..n {
        if mask[i] {
            let nb = ring_of(mask, w, h, (i % w) as i32, (i / w) as i32);
            if nb.iter().any(|&b| !b) {
                heap.push(Reverse((edt[i], i as u32)));
            }
        }
    }
    while let Some(Reverse((_, i))) = heap.pop() {
        let i = i as usize;
        if !mask[i] {
            continue;
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let nb = ring_of(mask, w, h, x, y);
        if nb.iter().filter(|&&b| b).count() <= 1 {
            continue; // line end or isolated pixel: keep
        }
        if is_simple(&nb) {
            mask[i] = false;
            for (k, (dx, dy)) in RING.iter().enumerate() {
                if nb[k] {
                    let j = (y + dy) as usize * w + (x + dx) as usize;
                    heap.push(Reverse((edt[j], j as u32)));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------
// Stage 4: skeleton -> raw graph
// ---------------------------------------------------------------------------------

struct RawEdge {
    a: usize,
    b: usize,
    pts: Vec<[f32; 2]>,
    /// (evidence, in_text, stroke width) per interior pixel.
    stats: Vec<(f32, bool, f32)>,
}

struct RawGraph {
    nodes: Vec<[f32; 2]>,
    edges: Vec<RawEdge>,
}

/// Skeleton-pixel neighbours with redundant diagonal links removed: a diagonal neighbour
/// is dropped when one of the two shared 4-neighbours is also skeleton (the path goes
/// through that pixel instead). This makes pixel degree == true graph degree, so staircase
/// corners are degree 2 and junctions are never hidden by touching branch pixels.
fn skel_nbrs(skel: &[bool], w: usize, h: usize, i: usize) -> ([usize; 8], usize) {
    let (x, y) = ((i % w) as i32, (i / w) as i32);
    let at = |dx: i32, dy: i32| -> bool {
        let (nx, ny) = (x + dx, y + dy);
        nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 && skel[ny as usize * w + nx as usize]
    };
    let mut out = [0usize; 8];
    let mut c = 0;
    for k in [0usize, 2, 4, 6, 1, 3, 5, 7] {
        let (dx, dy) = RING[k];
        if !at(dx, dy) {
            continue;
        }
        if dx != 0 && dy != 0 && (at(dx, 0) || at(0, dy)) {
            continue;
        }
        out[c] = (y + dy) as usize * w + (x + dx) as usize;
        c += 1;
    }
    (out, c)
}

fn skeleton_to_graph(
    skel: &mut [bool],
    edt: &[u32],
    prob: &[f32],
    text: &[bool],
    w: usize,
    h: usize,
) -> RawGraph {
    let n = w * h;
    // 0 = none, 1 = path pixel, 2 = node pixel (end or junction)
    let mut kind = vec![0u8; n];
    for i in 0..n {
        if !skel[i] {
            continue;
        }
        let (_, c) = skel_nbrs(skel, w, h, i);
        kind[i] = match c {
            0 => 0, // isolated pixel
            2 => 1,
            _ => 2,
        };
    }

    // cluster node pixels (8-connected)
    let mut cluster = vec![-1i32; n];
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for s in 0..n {
        if kind[s] != 2 || cluster[s] >= 0 {
            continue;
        }
        let id = clusters.len() as i32;
        let mut members = vec![s];
        cluster[s] = id;
        let mut k = 0;
        while k < members.len() {
            let i = members[k];
            k += 1;
            for (dx, dy) in RING {
                let (nx, ny) = ((i % w) as i32 + dx, (i / w) as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if kind[j] == 2 && cluster[j] < 0 {
                    cluster[j] = id;
                    members.push(j);
                }
            }
        }
        clusters.push(members);
    }
    let centroid = |m: &[usize]| -> [f32; 2] {
        let (mut sx, mut sy) = (0.0, 0.0);
        for &i in m {
            sx += (i % w) as f32;
            sy += (i / w) as f32;
        }
        [sx / m.len() as f32, sy / m.len() as f32]
    };
    let mut nodes: Vec<[f32; 2]> = clusters.iter().map(|m| centroid(m)).collect();

    let mut visited = vec![false; n];
    let mut edges: Vec<RawEdge> = Vec::new();

    let walk = |start: usize,
                first: usize,
                start_cluster: i32,
                visited: &mut Vec<bool>,
                cluster: &Vec<i32>,
                kind: &Vec<u8>|
     -> Option<(Vec<usize>, i32)> {
        let mut path = vec![first];
        visited[first] = true;
        let (mut prev, mut cur) = (start, first);
        loop {
            let mut next = None;
            let mut term = None;
            let (nbr, nc) = skel_nbrs(skel, w, h, cur);
            for &j in &nbr[..nc] {
                if j == prev {
                    continue;
                }
                if cluster[j] >= 0 {
                    if cluster[j] != start_cluster || path.len() >= 3 {
                        term = Some(j);
                        break;
                    }
                    continue;
                }
                if kind[j] == 1 && !visited[j] && next.is_none() {
                    next = Some(j);
                }
            }
            if let Some(t) = term {
                return Some((path, cluster[t]));
            }
            match next {
                Some(j) => {
                    visited[j] = true;
                    path.push(j);
                    prev = cur;
                    cur = j;
                }
                None => return None,
            }
        }
    };

    let make_edge = |a: usize, b: usize, path: &[usize], nodes: &Vec<[f32; 2]>| -> RawEdge {
        let mut pts = Vec::with_capacity(path.len() + 2);
        pts.push(nodes[a]);
        let mut stats = Vec::with_capacity(path.len());
        for &i in path {
            pts.push([(i % w) as f32, (i / w) as f32]);
            stats.push((prob[i], text[i], 2.0 * edt[i] as f32 / 3.0));
        }
        pts.push(nodes[b]);
        RawEdge { a, b, pts, stats }
    };

    let mut ci = 0;
    loop {
        if ci >= clusters.len() {
            // Pure cycles (no junction/end pixel anywhere on them): once all
            // node-anchored walks are done, promote one untouched pixel to a node.
            match (0..n).find(|&i| kind[i] == 1 && !visited[i] && cluster[i] < 0) {
                Some(i) => {
                    cluster[i] = clusters.len() as i32;
                    kind[i] = 2;
                    clusters.push(vec![i]);
                    nodes.push([(i % w) as f32, (i / w) as f32]);
                }
                None => break,
            }
        }
        let members = clusters[ci].clone();
        for &m in &members {
            let (nbr, nc) = skel_nbrs(skel, w, h, m);
            for &j in &nbr[..nc] {
                if kind[j] == 1 && !visited[j] && cluster[j] < 0 {
                    if let Some((path, end)) = walk(m, j, ci as i32, &mut visited, &cluster, &kind) {
                        edges.push(make_edge(ci, end as usize, &path, &nodes));
                    }
                }
            }
        }
        ci += 1;
    }
    RawGraph { nodes, edges }
}

// ---------------------------------------------------------------------------------
// Stage 5-6: prune, merge, smooth, simplify
// ---------------------------------------------------------------------------------

pub fn poly_len(pts: &[[f32; 2]]) -> f32 {
    pts.windows(2)
        .map(|s| ((s[1][0] - s[0][0]).powi(2) + (s[1][1] - s[0][1]).powi(2)).sqrt())
        .sum()
}

fn median(v: &mut Vec<f32>) -> f32 {
    if v.is_empty() {
        return 1.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn raw_width(e: &RawEdge) -> f32 {
    let mut v: Vec<f32> = e.stats.iter().map(|s| s.2).collect();
    median(&mut v).max(1.0)
}

fn raw_degrees(nn: usize, edges: &[Option<RawEdge>]) -> Vec<u32> {
    let mut d = vec![0u32; nn];
    for e in edges.iter().flatten() {
        d[e.a] += 1;
        d[e.b] += 1;
    }
    d
}

fn finalize(raw: RawGraph, prm: &TraceParams, w: usize, h: usize) -> TraceGraph {
    let nn = raw.nodes.len();
    let mut nodes = raw.nodes;
    let mut edges: Vec<Option<RawEdge>> = raw.edges.into_iter().map(Some).collect();

    // --- prune spurs / islands (shortest offender first, recompute degrees each time)
    loop {
        let deg = raw_degrees(nn, &edges);
        let mut worst: Option<(usize, f32)> = None;
        for (i, e) in edges.iter().enumerate() {
            let Some(e) = e else { continue };
            let len = poly_len(&e.pts);
            let thr = prm.spur_len.max(1.2 * raw_width(e));
            let remove = if e.a == e.b {
                len < prm.min_island_len
            } else {
                let (da, db) = (deg[e.a], deg[e.b]);
                if da == 1 && db == 1 {
                    len < prm.min_island_len
                } else if da == 1 || db == 1 {
                    len < thr
                } else {
                    false
                }
            };
            if remove && worst.map_or(true, |(_, l)| len < l) {
                worst = Some((i, len));
            }
        }
        match worst {
            Some((i, _)) => edges[i] = None,
            None => break,
        }
    }

    // --- merge degree-2 nodes
    loop {
        let mut inc: Vec<Vec<usize>> = vec![Vec::new(); nn];
        for (i, e) in edges.iter().enumerate() {
            if let Some(e) = e {
                inc[e.a].push(i);
                inc[e.b].push(i);
            }
        }
        let Some(nd) = (0..nn).find(|&v| inc[v].len() == 2 && inc[v][0] != inc[v][1]) else {
            break;
        };
        let (i1, i2) = (inc[nd][0], inc[nd][1]);
        let mut e1 = edges[i1].take().unwrap();
        let mut e2 = edges[i2].take().unwrap();
        if e1.a == nd {
            e1.pts.reverse();
            e1.stats.reverse();
            std::mem::swap(&mut e1.a, &mut e1.b);
        }
        if e2.b == nd {
            e2.pts.reverse();
            e2.stats.reverse();
            std::mem::swap(&mut e2.a, &mut e2.b);
        }
        let mut pts = e1.pts;
        pts.extend_from_slice(&e2.pts[1..]);
        let mut stats = e1.stats;
        stats.extend(e2.stats);
        edges.push(Some(RawEdge { a: e1.a, b: e2.b, pts, stats }));
    }

    // --- compact node ids
    let deg = raw_degrees(nn, &edges);
    let mut remap = vec![u32::MAX; nn];
    let mut out_nodes = Vec::new();
    for v in 0..nn {
        if deg[v] > 0 {
            remap[v] = out_nodes.len() as u32;
            out_nodes.push(Node { pos: nodes[v] });
        }
    }
    nodes.clear();

    // --- finalize edges
    let mut out_edges = Vec::new();
    for e in edges.into_iter().flatten() {
        let width = raw_width(&e);
        let (sp, st): (f32, f32) = (
            e.stats.iter().map(|s| s.0).sum::<f32>(),
            e.stats.iter().filter(|s| s.1).count() as f32,
        );
        let cnt = e.stats.len().max(1) as f32;
        let mut pts = e.pts;
        smooth(&mut pts, prm.smooth_window);
        let mut pts = rdp(&pts, prm.rdp_eps);
        let (a, b) = (remap[e.a], remap[e.b]);
        out_edges.push(Edge {
            a,
            b,
            length: 0.0,
            width,
            mean_p: sp / cnt,
            text_frac: st / cnt,
            pts: std::mem::take(&mut pts),
        });
    }
    let mut g = TraceGraph { w, h, nodes: out_nodes, edges: out_edges };

    // --- extend dead ends by half a stroke width
    if prm.extend_ends {
        let deg = g.degrees();
        for ei in 0..g.edges.len() {
            let (a, b) = (g.edges[ei].a, g.edges[ei].b);
            if a == b {
                continue;
            }
            let ext = (g.edges[ei].width * 0.5).min(25.0);
            if deg[a as usize] == 1 {
                let t = end_tangent(&g.edges[ei].pts, true, prm.tangent_len);
                let p0 = g.edges[ei].pts[0];
                let np = [p0[0] + t[0] * ext, p0[1] + t[1] * ext];
                g.edges[ei].pts.insert(0, np);
                g.nodes[a as usize].pos = np;
            }
            if deg[b as usize] == 1 {
                let t = end_tangent(&g.edges[ei].pts, false, prm.tangent_len);
                let p1 = *g.edges[ei].pts.last().unwrap();
                let np = [p1[0] + t[0] * ext, p1[1] + t[1] * ext];
                g.edges[ei].pts.push(np);
                g.nodes[b as usize].pos = np;
            }
        }
    }
    for e in &mut g.edges {
        e.length = poly_len(&e.pts);
    }
    g
}

fn smooth(pts: &mut Vec<[f32; 2]>, win: usize) {
    let n = pts.len();
    if n < 3 || win < 3 {
        return;
    }
    let r = win / 2;
    let src = pts.clone();
    for i in 1..n - 1 {
        let rr = r.min(i).min(n - 1 - i);
        let (mut sx, mut sy) = (0.0, 0.0);
        for p in &src[i - rr..=i + rr] {
            sx += p[0];
            sy += p[1];
        }
        let c = (2 * rr + 1) as f32;
        pts[i] = [sx / c, sy / c];
    }
}

/// Ramer-Douglas-Peucker (iterative).
pub fn rdp(pts: &[[f32; 2]], eps: f32) -> Vec<[f32; 2]> {
    let n = pts.len();
    if n < 3 || eps <= 0.0 {
        return pts.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((s, e)) = stack.pop() {
        let (a, b) = (pts[s], pts[e]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let (mut best, mut bi) = (0.0f32, s);
        for i in s + 1..e {
            let d = if l2 < 1e-12 {
                ((pts[i][0] - a[0]).powi(2) + (pts[i][1] - a[1]).powi(2)).sqrt()
            } else {
                ((pts[i][0] - a[0]) * dy - (pts[i][1] - a[1]) * dx).abs() / l2.sqrt()
            };
            if d > best {
                best = d;
                bi = i;
            }
        }
        if best > eps {
            keep[bi] = true;
            stack.push((s, bi));
            stack.push((bi, e));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Outward unit tangent at one end of a polyline, from ~`len` px of arc.
pub fn end_tangent(pts: &[[f32; 2]], at_start: bool, len: f32) -> [f32; 2] {
    let n = pts.len();
    if n < 2 {
        return [1.0, 0.0];
    }
    let idx = |k: usize| if at_start { k } else { n - 1 - k };
    let tip = pts[idx(0)];
    let mut acc = 0.0;
    let mut far = pts[idx(1)];
    for k in 1..n {
        let (p, q) = (pts[idx(k - 1)], pts[idx(k)]);
        acc += ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
        far = q;
        if acc >= len {
            break;
        }
    }
    let (dx, dy) = (tip[0] - far[0], tip[1] - far[1]);
    let l = (dx * dx + dy * dy).sqrt().max(1e-6);
    [dx / l, dy / l]
}

fn raster_line(img: &mut [u32], w: usize, h: usize, a: [f32; 2], b: [f32; 2], id: u32) {
    let (mut x0, mut y0) = (a[0].round() as i32, a[1].round() as i32);
    let (x1, y1) = (b[0].round() as i32, b[1].round() as i32);
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 && (x0 as usize) < w && (y0 as usize) < h {
            img[y0 as usize * w + x0 as usize] = id;
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn raster_line_with_edge(
    component_raster: &mut [u32],
    edge_raster: &mut [i32],
    width: usize,
    height: usize,
    start: [f32; 2],
    end: [f32; 2],
    component_id: u32,
    edge_id: i32,
) {
    let (mut cursor_x, mut cursor_y) = (start[0].round() as i32, start[1].round() as i32);
    let (end_x, end_y) = (end[0].round() as i32, end[1].round() as i32);
    let (delta_x, delta_y) = ((end_x - cursor_x).abs(), -(end_y - cursor_y).abs());
    let (step_x, step_y) = (
        if cursor_x < end_x { 1 } else { -1 },
        if cursor_y < end_y { 1 } else { -1 },
    );
    let mut error = delta_x + delta_y;
    loop {
        if cursor_x >= 0
            && cursor_y >= 0
            && (cursor_x as usize) < width
            && (cursor_y as usize) < height
        {
            let pixel_offset = cursor_y as usize * width + cursor_x as usize;
            component_raster[pixel_offset] = component_id;
            edge_raster[pixel_offset] = edge_id;
        }
        if cursor_x == end_x && cursor_y == end_y {
            break;
        }
        let doubled_error = 2 * error;
        if doubled_error >= delta_y {
            error += delta_y;
            cursor_x += step_x;
        }
        if doubled_error <= delta_x {
            error += delta_x;
            cursor_y += step_y;
        }
    }
}

// ---------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    struct Canvas {
        w: usize,
        h: usize,
        cl: Vec<f32>,
        rl: Vec<f32>,
        text: Vec<bool>,
        out: Vec<bool>,
    }

    impl Canvas {
        fn new(w: usize, h: usize) -> Self {
            Self {
                w,
                h,
                cl: vec![0.0; w * h],
                rl: vec![1.0; w * h],
                text: vec![false; w * h],
                out: vec![false; w * h],
            }
        }
        fn seg(&mut self, a: [f32; 2], b: [f32; 2], thick: f32, v: f32) {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            for y in 0..self.h {
                for x in 0..self.w {
                    let t = (((x as f32 - a[0]) * dx + (y as f32 - a[1]) * dy) / l2).clamp(0.0, 1.0);
                    let (px, py) = (a[0] + t * dx, a[1] + t * dy);
                    let d = ((x as f32 - px).powi(2) + (y as f32 - py).powi(2)).sqrt();
                    if d <= thick * 0.5 {
                        self.cl[y * self.w + x] = self.cl[y * self.w + x].max(v);
                    }
                }
            }
        }
        fn arc(&mut self, c: [f32; 2], r: f32, a0: f32, a1: f32, thick: f32) {
            let steps = 400;
            for s in 0..steps {
                let t0 = a0 + (a1 - a0) * s as f32 / steps as f32;
                let t1 = a0 + (a1 - a0) * (s + 1) as f32 / steps as f32;
                self.seg(
                    [c[0] + r * t0.cos(), c[1] + r * t0.sin()],
                    [c[0] + r * t1.cos(), c[1] + r * t1.sin()],
                    thick,
                    1.0,
                );
            }
        }
        fn run(&self, prm: &TraceParams) -> TraceGraph {
            trace(
                &TraceInput {
                    w: self.w,
                    h: self.h,
                    centerline: &self.cl,
                    road_like: &self.rl,
                    text: &self.text,
                    outside: &self.out,
                },
                prm,
            )
        }
    }

    fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    #[test]
    fn cross_gives_one_junction_four_edges() {
        let mut c = Canvas::new(120, 120);
        c.seg([10.0, 60.0], [110.0, 60.0], 7.0, 1.0);
        c.seg([60.0, 10.0], [60.0, 110.0], 7.0, 1.0);
        let g = c.run(&TraceParams::default());
        let deg = g.degrees();
        assert_eq!(g.nodes.len(), 5, "1 junction + 4 ends");
        assert_eq!(g.edges.len(), 4);
        assert_eq!(deg.iter().filter(|&&d| d == 4).count(), 1);
        let j = deg.iter().position(|&d| d == 4).unwrap();
        assert!(dist(g.nodes[j].pos, [60.0, 60.0]) < 2.0, "junction at {:?}", g.nodes[j].pos);
        // dead ends extended close to the true stroke ends
        for (i, d) in deg.iter().enumerate() {
            if *d == 1 {
                let p = g.nodes[i].pos;
                let near = [[10.0, 60.0], [110.0, 60.0], [60.0, 10.0], [60.0, 110.0]]
                    .iter()
                    .any(|t| dist(p, *t) < 6.0);
                assert!(near, "endpoint {p:?} not near a stroke end");
            }
        }
        assert_eq!(g.node_components().1, 1);
    }

    #[test]
    fn short_spur_is_pruned_and_degree2_merged() {
        let mut c = Canvas::new(120, 80);
        c.seg([10.0, 40.0], [110.0, 40.0], 9.0, 1.0);
        c.seg([60.0, 40.0], [60.0, 30.0], 5.0, 1.0);
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 1, "spur pruned, junction merged away: {:?}", g.degrees());
        assert_eq!(g.nodes.len(), 2);
        assert!(g.edges[0].length > 95.0);
    }

    #[test]
    fn long_branch_is_kept() {
        let mut c = Canvas::new(120, 100);
        c.seg([10.0, 60.0], [110.0, 60.0], 7.0, 1.0);
        c.seg([60.0, 60.0], [60.0, 10.0], 7.0, 1.0);
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 3);
        assert_eq!(g.degrees().iter().filter(|&&d| d == 3).count(), 1);
    }

    #[test]
    fn ring_alone_is_a_loop_edge() {
        let mut c = Canvas::new(120, 120);
        c.arc([60.0, 60.0], 30.0, 0.0, std::f32::consts::TAU, 5.0);
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.edges[0].a, g.edges[0].b);
        let circ = std::f32::consts::TAU * 30.0;
        assert!((g.edges[0].length - circ).abs() / circ < 0.06, "len {}", g.edges[0].length);
    }

    #[test]
    fn ring_with_tail() {
        let mut c = Canvas::new(130, 120);
        c.arc([50.0, 60.0], 30.0, 0.0, std::f32::consts::TAU, 5.0);
        c.seg([80.0, 60.0], [122.0, 60.0], 5.0, 1.0);
        let g = c.run(&TraceParams::default());
        assert_eq!(g.node_components().1, 1);
        assert_eq!(g.edges.len(), 2, "loop + tail");
        assert!(g.edges.iter().any(|e| e.a == e.b));
    }

    #[test]
    fn curved_arc_is_pixel_accurate() {
        let mut c = Canvas::new(160, 160);
        let (cx, r) = ([20.0, 20.0], 100.0);
        c.arc(cx, r, 0.1, 1.45, 8.0);
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 1);
        let mut worst = 0.0f32;
        for p in &g.edges[0].pts {
            let d = ((p[0] - cx[0]).powi(2) + (p[1] - cx[1]).powi(2)).sqrt();
            worst = worst.max((d - r).abs());
        }
        assert!(worst < 1.6, "max deviation from true arc {worst}");
    }

    #[test]
    fn diagonal_band_single_edge() {
        let mut c = Canvas::new(120, 120);
        c.seg([10.0, 10.0], [100.0, 90.0], 11.0, 1.0);
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 1);
        // the drawn stroke has round caps, so it extends half a width past each end
        let truth = dist([10.0, 10.0], [100.0, 90.0]) + 11.0;
        assert!((g.edges[0].length - truth).abs() / truth < 0.05, "len {} vs {truth}", g.edges[0].length);
    }

    #[test]
    fn text_blob_dropped_but_road_under_text_kept() {
        let mut c = Canvas::new(160, 100);
        // dense "text" blob, flagged as text, not road-like
        for y in 10..30 {
            for x in 10..60 {
                if (x / 3 + y / 3) % 2 == 0 {
                    c.cl[y * 160 + x] = 0.9;
                    c.rl[y * 160 + x] = 0.1;
                }
                c.text[y * 160 + x] = true;
            }
        }
        // road passing under a label box (road-like stays high there)
        c.seg([10.0, 70.0], [150.0, 70.0], 6.0, 1.0);
        for y in 60..80 {
            for x in 60..100 {
                c.text[y * 160 + x] = true;
            }
        }
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 1, "only the road survives");
        assert!(g.edges[0].pts.iter().all(|p| p[1] > 60.0));
        assert!(g.edges[0].text_frac > 0.1, "text_frac reported");
        assert!(g.edges[0].length > 135.0, "road not cut by label: {}", g.edges[0].length);
    }

    #[test]
    fn hysteresis_bridges_weak_pixels_and_drops_weak_islands() {
        let mut c = Canvas::new(140, 60);
        c.seg([10.0, 30.0], [60.0, 30.0], 5.0, 0.9);
        c.seg([60.0, 30.0], [80.0, 30.0], 5.0, 0.3); // weak link
        c.seg([80.0, 30.0], [130.0, 30.0], 5.0, 0.9);
        c.seg([20.0, 10.0], [50.0, 10.0], 5.0, 0.3); // weak island
        let g = c.run(&TraceParams::default());
        assert_eq!(g.edges.len(), 1);
        assert!(g.edges[0].length > 105.0);
    }

    #[test]
    fn outside_mask_is_respected() {
        let mut c = Canvas::new(100, 100);
        c.seg([5.0, 50.0], [95.0, 50.0], 5.0, 1.0);
        for y in 0..100 {
            for x in 0..30 {
                c.out[y * 100 + x] = true;
            }
        }
        let g = c.run(&TraceParams::default());
        assert!(g.edges.iter().all(|e| e.pts.iter().all(|p| p[0] > 26.0)));
    }

    #[test]
    fn endpoints_carry_outward_tangents_and_label_raster_matches() {
        let mut c = Canvas::new(120, 60);
        c.seg([10.0, 30.0], [110.0, 30.0], 5.0, 1.0);
        let g = c.run(&TraceParams::default());
        let eps = g.endpoints(12.0);
        assert_eq!(eps.len(), 2);
        for e in &eps {
            let expect = if e.pos[0] < 60.0 { -1.0 } else { 1.0 };
            assert!(e.tangent[0] * expect > 0.95, "tangent {:?}", e.tangent);
        }
        let lab = g.label_raster();
        assert!(lab[30 * 120 + 60] == 1);
        assert!(lab[5 * 120 + 60] == 0);
    }
}
