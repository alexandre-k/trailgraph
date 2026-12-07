use image::{Rgb, RgbImage};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct SkelNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone)]
pub struct SkelEdge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub points: Vec<[f64; 2]>,
    pub mean_rgb: [u8; 3],
}

pub struct DebugFrames {
    pub stage1_quantized: RgbImage,
    pub stage2_path_mask: RgbImage,
}

pub struct ExtractOutput {
    pub nodes: Vec<SkelNode>,
    pub edges: Vec<SkelEdge>,
    pub debug: Option<DebugFrames>,
}

/// Complete self-contained path extractor:
/// 1. Quantizes image into 8 CIELAB color clusters (Stage 1)
/// 2. Selects elongated ribbon/stroke clusters & runs morphological closing + Zhang-Suen thinning (Stage 2)
/// 3. Traces 1px skeleton pixels into junction `SkelNode`s and polyline `SkelEdge`s
pub fn extract_graph(img: &RgbImage, capture_debug: bool) -> ExtractOutput {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 4 || h < 4 {
        return ExtractOutput { nodes: vec![], edges: vec![], debug: None };
    }

    // --- Stage 1: CIELAB K-Means Quantization (k = 8) ---
    let k = 8usize;
    let labs: Vec<[f32; 3]> = img.pixels().map(|p| rgb_to_lab(p.0)).collect();
    let (labels, centers_lab) = kmeans_lab(&labs, k, 12);
    let centers_rgb: Vec<[u8; 3]> = centers_lab.iter().map(|&c| lab_to_rgb(c)).collect();

    let stage1_quantized = if capture_debug {
        let mut out = RgbImage::new(w as u32, h as u32);
        for (idx, &lbl) in labels.iter().enumerate() {
            out.put_pixel((idx % w) as u32, (idx / w) as u32, Rgb(centers_rgb[lbl]));
        }
        out
    } else {
        RgbImage::new(1, 1)
    };

    // --- Stage 2: Filter Path-Like Color Clusters & Skeletonize ---
    // Discard the dominant background cluster (largest pixel count) and massive solid blobs
    let mut counts = vec![0usize; k];
    for &lbl in &labels {
        counts[lbl] += 1;
    }
    let bg_cluster = counts
        .iter()
        .enumerate()
        .max_by_key(|&(_, &c)| c)
        .map(|(i, _)| i)
        .unwrap_or(0);

    let mut combined_skel = vec![0u8; w * h];
    let mut pixel_cluster = vec![0usize; w * h];

    for c in 0..k {
        if c == bg_cluster {
            continue;
        }
        let frac = counts[c] as f64 / (w * h) as f64;
        // Skip tiny speckles (<0.15%) and huge background/terrain fills (>22%)
        if !(0.0015..=0.22).contains(&frac) {
            continue;
        }

        let mut mask: Vec<u8> = labels.iter().map(|&lbl| u8::from(lbl == c)).collect();
        // Morphological closing (3x3 dilate then erode) to bridge small text/dash gaps
        mask = dilate_3x3(&mask, w, h);
        mask = erode_3x3(&mask, w, h);

        let skel = zhang_suen_thin(&mask, w, h);
        for i in 0..(w * h) {
            if skel[i] == 1 {
                combined_skel[i] = 1;
                pixel_cluster[i] = c;
            }
        }
    }

    let stage2_path_mask = if capture_debug {
        let mut out = RgbImage::from_pixel(w as u32, h as u32, Rgb([18, 18, 22]));
        for i in 0..(w * h) {
            if combined_skel[i] == 1 {
                out.put_pixel((i % w) as u32, (i / w) as u32, Rgb(centers_rgb[pixel_cluster[i]]));
            }
        }
        out
    } else {
        RgbImage::new(1, 1)
    };

    // --- Stage 3: Convert 1px Skeleton into Nodes & Polyline Edges ---
    let (nodes, edges) = trace_skeleton_graph(&combined_skel, &pixel_cluster, &centers_rgb, w, h);

    let debug = capture_debug.then_some(DebugFrames { stage1_quantized, stage2_path_mask });
    ExtractOutput { nodes, edges, debug }
}

// -----------------------------------------------------------------------------
// CIELAB & K-Means Helpers
// -----------------------------------------------------------------------------

fn rgb_to_lab(rgb: [u8; 3]) -> [f32; 3] {
    let lin = |u: u8| -> f32 {
        let s = u as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
    let x = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047;
    let y = r * 0.2126 + g * 0.7152 + b * 0.0722;
    let z = (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883;

    let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_to_rgb(lab: [f32; 3]) -> [u8; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = lab[1] / 500.0 + fy;
    let fz = fy - lab[2] / 200.0;

    let finv = |t: f32| {
        let t3 = t * t * t;
        if t3 > 0.008856 { t3 } else { (t - 16.0 / 116.0) / 7.787 }
    };
    let (x, y, z) = (finv(fx) * 0.95047, finv(fy), finv(fz) * 1.08883);
    let r = x * 3.2406 + y * -1.5372 + z * -0.4986;
    let g = x * -0.9689 + y * 1.8758 + z * 0.0415;
    let b = x * 0.0557 + y * -0.2040 + z * 1.0570;

    let gamma = |u: f32| -> u8 {
        let c = u.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u8
    };
    [gamma(r), gamma(g), gamma(b)]
}

fn kmeans_lab(pixels: &[[f32; 3]], k: usize, iters: usize) -> (Vec<usize>, Vec<[f32; 3]>) {
    let step = (pixels.len() / k).max(1);
    let mut centers: Vec<[f32; 3]> = (0..k).map(|i| pixels[(i * step) % pixels.len()]).collect();
    let mut labels = vec![0usize; pixels.len()];

    for _ in 0..iters {
        let mut sums = vec![[0.0f64; 3]; k];
        let mut cnts = vec![0usize; k];

        for (i, p) in pixels.iter().enumerate() {
            let mut best_c = 0;
            let mut best_d = f32::INFINITY;
            for (c, cen) in centers.iter().enumerate() {
                let d = (p[0] - cen[0]).powi(2) + (p[1] - cen[1]).powi(2) + (p[2] - cen[2]).powi(2);
                if d < best_d {
                    best_d = d;
                    best_c = c;
                }
            }
            labels[i] = best_c;
            sums[best_c][0] += p[0] as f64;
            sums[best_c][1] += p[1] as f64;
            sums[best_c][2] += p[2] as f64;
            cnts[best_c] += 1;
        }

        for c in 0..k {
            if cnts[c] > 0 {
                let n = cnts[c] as f64;
                centers[c] = [(sums[c][0] / n) as f32, (sums[c][1] / n) as f32, (sums[c][2] / n) as f32];
            }
        }
    }
    (labels, centers)
}

// -----------------------------------------------------------------------------
// Morphology & Zhang-Suen Thinning
// -----------------------------------------------------------------------------

fn dilate_3x3(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut dst = vec![0u8; w * h];
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let mut hit = 0u8;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    if src[(y as isize + dy) as usize * w + (x as isize + dx) as usize] == 1 {
                        hit = 1;
                    }
                }
            }
            dst[y * w + x] = hit;
        }
    }
    dst
}

fn erode_3x3(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut dst = vec![0u8; w * h];
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let mut all = 1u8;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    if src[(y as isize + dy) as usize * w + (x as isize + dx) as usize] == 0 {
                        all = 0;
                    }
                }
            }
            dst[y * w + x] = all;
        }
    }
    dst
}

fn zhang_suen_thin(mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut img = mask.to_vec();
    let mut to_clear = Vec::new();
    let mut changed = true;

    while changed {
        changed = false;
        for step in 0..2 {
            to_clear.clear();
            for y in 1..(h - 1) {
                for x in 1..(w - 1) {
                    let idx = y * w + x;
                    if img[idx] == 0 {
                        continue;
                    }
                    let p2 = img[(y - 1) * w + x];
                    let p3 = img[(y - 1) * w + (x + 1)];
                    let p4 = img[y * w + (x + 1)];
                    let p5 = img[(y + 1) * w + (x + 1)];
                    let p6 = img[(y + 1) * w + x];
                    let p7 = img[(y + 1) * w + (x - 1)];
                    let p8 = img[y * w + (x - 1)];
                    let p9 = img[(y - 1) * w + (x - 1)];

                    let b = p2 + p3 + p4 + p5 + p6 + p7 + p8 + p9;
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    let seq = [p2, p3, p4, p5, p6, p7, p8, p9, p2];
                    let a = seq.windows(2).filter(|pair| pair[0] == 0 && pair[1] == 1).count();
                    if a != 1 {
                        continue;
                    }
                    let cond = if step == 0 {
                        p2 * p4 * p6 == 0 && p4 * p6 * p8 == 0
                    } else {
                        p2 * p4 * p8 == 0 && p2 * p6 * p8 == 0
                    };
                    if cond {
                        to_clear.push(idx);
                    }
                }
            }
            if !to_clear.is_empty() {
                changed = true;
                for idx in &to_clear {
                    img[*idx] = 0;
                }
            }
        }
    }
    img
}

// -----------------------------------------------------------------------------
// Skeleton Pixel Graph Tracing
// -----------------------------------------------------------------------------

fn trace_skeleton_graph(
    skel: &[u8],
    pixel_cluster: &[usize],
    centers_rgb: &[[u8; 3]],
    w: usize,
    h: usize,
) -> (Vec<SkelNode>, Vec<SkelEdge>) {
    let neighbors = |x: usize, y: usize| -> Vec<(usize, usize)> {
        let mut nb = Vec::with_capacity(8);
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let (ux, uy) = (nx as usize, ny as usize);
                    if skel[uy * w + ux] == 1 {
                        nb.push((ux, uy));
                    }
                }
            }
        }
        nb
    };

    // Nodes are endpoints (degree 1) and junctions (degree >= 3)
    let mut node_map: HashMap<usize, usize> = HashMap::new();
    let mut nodes = Vec::new();

    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            if skel[idx] == 1 {
                let deg = neighbors(x, y).len();
                if deg == 1 || deg >= 3 {
                    let id = format!("n{}", nodes.len());
                    node_map.insert(idx, nodes.len());
                    nodes.push(SkelNode { id, x: x as f64, y: y as f64 });
                }
            }
        }
    }

    let mut visited_edges = vec![false; w * h];
    let mut edges = Vec::new();

    for (&start_idx, &u_node) in &node_map {
        let (sx, sy) = (start_idx % w, start_idx / w);
        for (nx, ny) in neighbors(sx, sy) {
            let n_idx = ny * w + nx;
            if visited_edges[n_idx] && !node_map.contains_key(&n_idx) {
                continue;
            }
            let mut pts = vec![[sx as f64, sy as f64], [nx as f64, ny as f64]];
            let mut prev = start_idx;
            let mut curr = n_idx;
            if !node_map.contains_key(&curr) {
                visited_edges[curr] = true;
            }

            while !node_map.contains_key(&curr) {
                let (cx, cy) = (curr % w, curr / w);
                let next_opt = neighbors(cx, cy)
                    .into_iter()
                    .map(|(ax, ay)| ay * w + ax)
                    .find(|&cand| cand != prev && (!visited_edges[cand] || node_map.contains_key(&cand)));
                let Some(next) = next_opt else { break };
                prev = curr;
                curr = next;
                if !node_map.contains_key(&curr) {
                    visited_edges[curr] = true;
                }
                pts.push([(curr % w) as f64, (curr / w) as f64]);
            }

            // Filter out tiny 1–5 px spurs (mostly text character strokes)
            if let Some(&v_node) = node_map.get(&curr)
                && u_node != v_node
                && pts.len() >= 8
            {
                let c = pixel_cluster[n_idx];
                // Subsample polyline points every 3 pixels for compact edges
                let sampled: Vec<[f64; 2]> = pts.iter().step_by(3).copied().collect();
                edges.push(SkelEdge {
                    from: nodes[u_node].id.clone(),
                    to: nodes[v_node].id.clone(),
                    kind: format!("cluster_{c}"),
                    points: sampled,
                    mean_rgb: centers_rgb[c],
                });
            }
        }
    }

    (nodes, edges)
}
