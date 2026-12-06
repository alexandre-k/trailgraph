//! Color-seeded morphological skeletonization, junction clustering, A* gap-bridging, and polyline vectorization.

use image::{DynamicImage, GenericImageView, Rgba};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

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
}

#[derive(Clone, Copy, Debug)]
struct Lab {
    l: f64,
    a: f64,
    b: f64,
}

impl Lab {
    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        let pivot = |c: u8| -> f64 {
            let v = c as f64 / 255.0;
            if v > 0.04045 {
                ((v + 0.055) / 1.055).powf(2.4)
            } else {
                v / 12.92
            }
        };
        let (lr, lg, lb) = (pivot(r), pivot(g), pivot(b));
        let x = (lr * 0.4124564 + lg * 0.3575761 + lb * 0.1804375) / 0.95047;
        let y = (lr * 0.2126729 + lg * 0.7151522 + lb * 0.0721750) / 1.00000;
        let z = (lr * 0.0193339 + lg * 0.1191920 + lb * 0.9503041) / 1.08883;

        let f = |t: f64| -> f64 {
            if t > 0.008856 {
                t.cbrt()
            } else {
                (7.787 * t) + (16.0 / 116.0)
            }
        };
        let (fx, fy, fz) = (f(x), f(y), f(z));
        Self {
            l: 116.0 * fy - 16.0,
            a: 500.0 * (fx - fy),
            b: 200.0 * (fy - fz),
        }
    }

    fn chroma(&self) -> f64 {
        self.a.hypot(self.b)
    }

    fn delta_e(&self, other: &Self) -> f64 {
        ((self.l - other.l).powi(2) + (self.a - other.a).powi(2) + (self.b - other.b).powi(2))
            .sqrt()
    }

    /// Down-weights lightness shifts on chromatic lines (shaded ski slopes, subway lines)
    /// while preserving full lightness sensitivity on achromatic roads/footpaths.
    fn adaptive_delta_e(&self, seed: &Self) -> f64 {
        let dl = self.l - seed.l;
        let da = self.a - seed.a;
        let db = self.b - seed.b;
        let l_weight = if seed.chroma() > 18.0 { 0.5 } else { 1.0 };
        ((l_weight * dl).powi(2) + da * da + db * db).sqrt()
    }
}

/// Estimate dominant background Lab color from the mode of the ROI.
fn estimate_dominant_lab(img: &DynamicImage) -> Lab {
    let (w, h) = img.dimensions();
    let step = ((w * h) / 40_000).max(1) as u32;
    let mut bins: HashMap<(i32, i32, i32), (usize, f64, f64, f64)> = HashMap::new();

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let Rgba([r, g, b, _]) = img.get_pixel(x, y);
            let lab = Lab::from_rgb(r, g, b);
            let key = (
                (lab.l / 4.0).round() as i32,
                (lab.a / 4.0).round() as i32,
                (lab.b / 4.0).round() as i32,
            );
            let entry = bins.entry(key).or_insert((0, 0.0, 0.0, 0.0));
            entry.0 += 1;
            entry.1 += lab.l;
            entry.2 += lab.a;
            entry.3 += lab.b;
            x += step;
        }
        y += step;
    }

    bins.into_values()
        .max_by_key(|v| v.0)
        .map(|(n, l, a, b)| Lab {
            l: l / n as f64,
            a: a / n as f64,
            b: b / n as f64,
        })
        .unwrap_or(Lab {
            l: 92.0,
            a: 0.0,
            b: 5.0,
        })
}

/// Snap each seed within `search_radius` to the lowest-variance 3x3 Lab patch
/// that is distinct from the dominant map background (`dominant_lab`).
fn sample_seed_labs(
    img: &DynamicImage,
    seeds: &[[f64; 2]],
    search_radius: i32,
    dominant_lab: Lab,
) -> Vec<(Lab, [f64; 2])> {
    let (w, h) = img.dimensions();
    let mut out = Vec::new();

    let patch_stats = |cx: i32, cy: i32| -> Option<(Lab, f64)> {
        let (mut l_sum, mut a_sum, mut b_sum, mut count) = (0.0, 0.0, 0.0, 0.0);
        let mut samples = Vec::with_capacity(9);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let x = cx + dx;
                let y = cy + dy;
                if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                    let Rgba([r, g, b, _]) = img.get_pixel(x as u32, y as u32);
                    let lab = Lab::from_rgb(r, g, b);
                    l_sum += lab.l;
                    a_sum += lab.a;
                    b_sum += lab.b;
                    samples.push(lab);
                    count += 1.0;
                }
            }
        }
        if count < 9.0 {
            return None;
        }
        let mean = Lab {
            l: l_sum / count,
            a: a_sum / count,
            b: b_sum / count,
        };
        if mean.delta_e(&dominant_lab) < 9.0 {
            return None;
        }
        let var: f64 = samples
            .iter()
            .map(|c| {
                (c.l - mean.l).powi(2) + (c.a - mean.a).powi(2) + (c.b - mean.b).powi(2)
            })
            .sum::<f64>()
            / count;
        Some((mean, var))
    };

    for &[sx, sy] in seeds {
        let cx = sx.round() as i32;
        let cy = sy.round() as i32;
        let mut best = (f64::MAX, Lab { l: 0.0, a: 0.0, b: 0.0 }, [sx, sy]);
        for dy in -search_radius..=search_radius {
            for dx in -search_radius..=search_radius {
                if let Some((mean, var)) = patch_stats(cx + dx, cy + dy)
                    && var < best.0
                {
                    best = (var, mean, [(cx + dx) as f64, (cy + dy) as f64]);
                }
            }
        }
        if best.0 < f64::MAX {
            out.push((best.1, best.2));
        }
    }
    out
}

/// Validate a candidate seed Lab color by checking that matching pixels cover
/// a plausible path fraction (0.1% .. 45%) of the map ROI.
fn is_valid_path_color(img: &DynamicImage, seed_lab: Lab, delta_e_tol: f64) -> bool {
    let (w, h) = img.dimensions();
    let step = ((w * h) / 40_000).max(1) as u32;
    let (mut matched, mut total) = (0usize, 0usize);
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let Rgba([r, g, b, _]) = img.get_pixel(x, y);
            let lab = Lab::from_rgb(r, g, b);
            if lab.adaptive_delta_e(&seed_lab) <= delta_e_tol {
                matched += 1;
            }
            total += 1;
            x += step;
        }
        y += step;
    }
    let ratio = matched as f64 / total.max(1) as f64;
    (0.001..=0.45).contains(&ratio)
}

/// 2-pass Chamfer (3-4) distance transform returning approximate Euclidean radius in pixels.
fn distance_transform(mask: &[u8], w: usize, h: usize) -> Vec<f32> {
    let mut dist = vec![1e6f32; w * h];
    for i in 0..(w * h) {
        if mask[i] == 0 {
            dist[i] = 0.0;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let mut d = dist[idx];
            if d == 0.0 {
                continue;
            }
            if x > 0 {
                d = d.min(dist[idx - 1] + 1.0);
            }
            if y > 0 {
                d = d.min(dist[idx - w] + 1.0);
                if x > 0 {
                    d = d.min(dist[idx - w - 1] + 1.414);
                }
                if x + 1 < w {
                    d = d.min(dist[idx - w + 1] + 1.414);
                }
            }
            dist[idx] = d;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let idx = y * w + x;
            let mut d = dist[idx];
            if d == 0.0 {
                continue;
            }
            if x + 1 < w {
                d = d.min(dist[idx + 1] + 1.0);
            }
            if y + 1 < h {
                d = d.min(dist[idx + w] + 1.0);
                if x > 0 {
                    d = d.min(dist[idx + w - 1] + 1.414);
                }
                if x + 1 < w {
                    d = d.min(dist[idx + w + 1] + 1.414);
                }
            }
            dist[idx] = d;
        }
    }
    dist
}

/// Build clean binary mask using CIE Lab perceptual distance, EDT stroke-width filtering
/// (removes thin text strokes), and 5x5 closing.
fn build_clean_mask(
    img: &DynamicImage,
    seed_labs: &[(Lab, [f64; 2])],
    delta_e_tol: f64,
    min_blob_span_px: i32,
) -> (Vec<u8>, Vec<u8>, Vec<Lab>, usize, usize) {
    let (w_u32, h_u32) = img.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    let mut lab_img = Vec::with_capacity(w * h);
    let mut raw = vec![0u8; w * h];

    for y in 0..h {
        for x in 0..w {
            let Rgba([r, g, b, _]) = img.get_pixel(x as u32, y as u32);
            let lab = Lab::from_rgb(r, g, b);
            lab_img.push(lab);

            let matched = seed_labs
                .iter()
                .any(|(seed_lab, _)| lab.adaptive_delta_e(seed_lab) <= delta_e_tol);
            if matched {
                raw[y * w + x] = 1;
            }
        }
    }

    // Distance-transform stroke width filter: rejects thin text characters (1-1.5px radius)
    // and open background leaks (> 42px radius) while preserving roads, footpaths, and ski lines.
    let edt = distance_transform(&raw, w, h);
    let valid_seed_radii: Vec<f32> = seed_labs
        .iter()
        .filter_map(|(_, [sx, sy])| {
            let x = (sx.round() as usize).min(w.saturating_sub(1));
            let y = (sy.round() as usize).min(h.saturating_sub(1));
            let r = edt[y * w + x];
            (r >= 1.2 && r <= 42.0).then_some(r)
        })
        .collect();

    if !valid_seed_radii.is_empty() {
        let min_seed_r = valid_seed_radii
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
        let max_seed_r = valid_seed_radii.iter().copied().fold(0.0f32, f32::max);
        if min_seed_r >= 3.2 {
            let min_core_r = (min_seed_r * 0.42).max(1.8);
            let max_core_r = (max_seed_r * 2.5).max(38.0);
            let mut opened = vec![0u8; w * h];
            for y in 0..h {
                for x in 0..w {
                    let idx = y * w + x;
                    let r = edt[idx];
                    if r >= min_core_r && r <= max_core_r {
                        let reach = min_core_r.ceil() as isize;
                        for dy in -reach..=reach {
                            for dx in -reach..=reach {
                                if (dx * dx + dy * dy) as f32 <= min_core_r * min_core_r {
                                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                                    if nx >= 0
                                        && ny >= 0
                                        && (nx as usize) < w
                                        && (ny as usize) < h
                                    {
                                        let nidx = ny as usize * w + nx as usize;
                                        if raw[nidx] == 1 {
                                            opened[nidx] = 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            raw = opened;
        }
    }

    // Remove small disconnected blobs
    let mut visited = vec![0u8; w * h];
    let mut queue = VecDeque::new();
    let mut comp = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let start = y * w + x;
            if raw[start] == 0 || visited[start] == 1 {
                continue;
            }
            visited[start] = 1;
            queue.push_back((x, y));
            comp.clear();
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (x, x, y, y);

            while let Some((cx, cy)) = queue.pop_front() {
                comp.push(cy * w + cx);
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);

                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let nx = cx as isize + dx;
                        let ny = cy as isize + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            let nidx = ny as usize * w + nx as usize;
                            if raw[nidx] == 1 && visited[nidx] == 0 {
                                visited[nidx] = 1;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }

            let span = ((max_x - min_x) as i32).max((max_y - min_y) as i32);
            if span < min_blob_span_px {
                for &idx in &comp {
                    raw[idx] = 0;
                }
            }
        }
    }

    // 5x5 Morphological Closing
    let r = 2isize;
    let mut dilated = vec![0u8; w * h];
    for y in 2..(h.saturating_sub(2)) {
        for x in 2..(w.saturating_sub(2)) {
            let mut any = 0u8;
            'outer: for dy in -r..=r {
                for dx in -r..=r {
                    if raw[(y as isize + dy) as usize * w + (x as isize + dx) as usize] == 1 {
                        any = 1;
                        break 'outer;
                    }
                }
            }
            dilated[y * w + x] = any;
        }
    }

    let mut closed = vec![0u8; w * h];
    for y in 2..(h.saturating_sub(2)) {
        for x in 2..(w.saturating_sub(2)) {
            let mut all = 1u8;
            'outer2: for dy in -r..=r {
                for dx in -r..=r {
                    if dilated[(y as isize + dy) as usize * w + (x as isize + dx) as usize] == 0 {
                        all = 0;
                        break 'outer2;
                    }
                }
            }
            closed[y * w + x] = all;
        }
    }

    (closed, raw, lab_img, w, h)
}

/// Zhang-Suen parallel thinning (in-place on binary `0/1` buffer).
fn zhang_suen_thin(buf: &mut [u8], w: usize, h: usize) {
    let mut changed = true;
    let mut to_clear = Vec::new();

    while changed {
        changed = false;
        for step in 0..2 {
            to_clear.clear();
            for y in 1..(h.saturating_sub(1)) {
                for x in 1..(w.saturating_sub(1)) {
                    let idx = y * w + x;
                    if buf[idx] == 0 {
                        continue;
                    }
                    let p2 = buf[(y - 1) * w + x];
                    let p3 = buf[(y - 1) * w + (x + 1)];
                    let p4 = buf[y * w + (x + 1)];
                    let p5 = buf[(y + 1) * w + (x + 1)];
                    let p6 = buf[(y + 1) * w + x];
                    let p7 = buf[(y + 1) * w + (x - 1)];
                    let p8 = buf[y * w + (x - 1)];
                    let p9 = buf[(y - 1) * w + (x - 1)];

                    let b = p2 + p3 + p4 + p5 + p6 + p7 + p8 + p9;
                    if !(2..=6).contains(&b) {
                        continue;
                    }

                    let seq = [p2, p3, p4, p5, p6, p7, p8, p9, p2];
                    let a = seq
                        .windows(2)
                        .filter(|pair| pair[0] == 0 && pair[1] == 1)
                        .count();
                    if a != 1 {
                        continue;
                    }

                    let cond = if step == 0 {
                        (p2 * p4 * p6 == 0) && (p4 * p6 * p8 == 0)
                    } else {
                        (p2 * p4 * p8 == 0) && (p2 * p6 * p8 == 0)
                    };

                    if cond {
                        to_clear.push(idx);
                    }
                }
            }
            if !to_clear.is_empty() {
                changed = true;
                for &idx in &to_clear {
                    buf[idx] = 0;
                }
            }
        }
    }
}

/// Iteratively shave short terminal spurs (degree-1 branches shorter than `max_spur_steps`).
fn prune_spurs(buf: &mut [u8], w: usize, h: usize, max_spur_steps: usize) {
    let count_n8 = |b: &[u8], x: usize, y: usize| -> usize {
        let mut c = 0;
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = (x as isize + dx) as usize;
                let ny = (y as isize + dy) as usize;
                if b[ny * w + nx] == 1 {
                    c += 1;
                }
            }
        }
        c
    };

    for _ in 0..max_spur_steps {
        let mut endpoints = Vec::new();
        for y in 1..(h.saturating_sub(1)) {
            for x in 1..(w.saturating_sub(1)) {
                if buf[y * w + x] == 1 && count_n8(buf, x, y) == 1 {
                    endpoints.push(y * w + x);
                }
            }
        }
        if endpoints.is_empty() {
            break;
        }
        for idx in endpoints {
            buf[idx] = 0;
        }
    }
}

/// Ramer-Douglas-Peucker polyline simplification.
fn rdp_simplify(points: &[[f64; 2]], epsilon: f64) -> Vec<[f64; 2]> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let (a, b) = (points[0], points[points.len() - 1]);
    let ab_len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut max_dist = 0.0;
    let mut split_idx = 0;

    for (i, &p) in points.iter().enumerate().skip(1).take(points.len() - 2) {
        let dist = if ab_len < 1e-6 {
            (p[0] - a[0]).hypot(p[1] - a[1])
        } else {
            ((b[1] - a[1]) * p[0] - (b[0] - a[0]) * p[1] + b[0] * a[1] - b[1] * a[0]).abs()
                / ab_len
        };
        if dist > max_dist {
            max_dist = dist;
            split_idx = i;
        }
    }

    if max_dist > epsilon {
        let mut left = rdp_simplify(&points[..=split_idx], epsilon);
        let right = rdp_simplify(&points[split_idx..], epsilon);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

#[derive(Copy, Clone, PartialEq)]
struct AStarState {
    cost: f64,
    pos: (usize, usize),
}
impl Eq for AStarState {}
impl Ord for AStarState {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.partial_cmp(&self.cost).unwrap_or(Ordering::Equal)
    }
}
impl PartialOrd for AStarState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Geodesic grid A* to bridge gaps punched by traffic-light icons, station boxes, or dashed routes.
fn astar_bridge(
    start: (usize, usize),
    goal: (usize, usize),
    w: usize,
    h: usize,
    raw_mask: &[u8],
    lab_img: &[Lab],
    dominant_lab: Lab,
    max_budget: f64,
) -> Option<Vec<[f64; 2]>> {
    let mut dist: HashMap<(usize, usize), f64> = HashMap::new();
    let mut came_from: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let mut heap = BinaryHeap::new();

    let heuristic = |(x, y): (usize, usize)| -> f64 {
        (x as f64 - goal.0 as f64).hypot(y as f64 - goal.1 as f64)
    };

    let pad = 18isize;
    let min_x = start.0.min(goal.0) as isize - pad;
    let max_x = start.0.max(goal.0) as isize + pad;
    let min_y = start.1.min(goal.1) as isize - pad;
    let max_y = start.1.max(goal.1) as isize + pad;

    dist.insert(start, 0.0);
    heap.push(AStarState {
        cost: heuristic(start),
        pos: start,
    });

    while let Some(AStarState { pos: cur, .. }) = heap.pop() {
        if cur == goal {
            let mut path = vec![[goal.0 as f64, goal.1 as f64]];
            let mut c = goal;
            while let Some(&prev) = came_from.get(&c) {
                path.push([prev.0 as f64, prev.1 as f64]);
                c = prev;
            }
            path.reverse();
            return Some(path);
        }

        let g_cur = *dist.get(&cur).unwrap_or(&f64::INFINITY);
        if g_cur > max_budget {
            continue;
        }

        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let (nx, ny) = (cur.0 as isize + dx, cur.1 as isize + dy);
                if nx < 0 || ny < 0 || (nx as usize) >= w || (ny as usize) >= h {
                    continue;
                }
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y {
                    continue;
                }
                let next = (nx as usize, ny as usize);
                let idx = next.1 * w + next.0;

                // Cheap on path/dash pixels, moderate on icons/label boxes, expensive on open background
                let step_penalty = if raw_mask[idx] == 1 {
                    1.0
                } else if lab_img[idx].delta_e(&dominant_lab) < 9.0 {
                    10.0
                } else {
                    2.2
                };

                let step_len = if dx != 0 && dy != 0 {
                    std::f64::consts::SQRT_2
                } else {
                    1.0
                };
                let tentative_g = g_cur + step_len * step_penalty;

                if tentative_g < *dist.get(&next).unwrap_or(&f64::INFINITY)
                    && tentative_g <= max_budget
                {
                    dist.insert(next, tentative_g);
                    came_from.insert(next, cur);
                    heap.push(AStarState {
                        cost: tentative_g + heuristic(next),
                        pos: next,
                    });
                }
            }
        }
    }
    None
}

/// Vectorize a 1-pixel skeleton into `(SkelNode, SkelEdge)` chains, clustering junctions
/// and bridging collinear gaps via geodesic A*.
pub fn extract_skeleton_graph(
    img: &DynamicImage,
    seeds_px: &[[f64; 2]],
    rgb_tolerance: f64,
    min_spur_px: f64,
    rdp_epsilon: f64,
    default_kind: &str,
) -> (Vec<SkelNode>, Vec<SkelEdge>) {
    let dominant_lab = estimate_dominant_lab(img);
    let delta_e_tol = (rgb_tolerance * 0.68).clamp(7.5, 16.0);
    // Tight 6px snap radius keeps seeds on thin 4-8px ski/subway ribbons without jumping onto snow/paper
    let raw_seed_labs = sample_seed_labs(img, seeds_px, 6, dominant_lab);
    let seed_labs: Vec<(Lab, [f64; 2])> = raw_seed_labs
        .into_iter()
        .filter(|(lab, _)| is_valid_path_color(img, *lab, delta_e_tol))
        .collect();

    if seed_labs.is_empty() {
        return (vec![], vec![]);
    }

    let (mut skel, raw_mask, lab_img, w, h) =
        build_clean_mask(img, &seed_labs, delta_e_tol, 36);
    zhang_suen_thin(&mut skel, w, h);
    prune_spurs(&mut skel, w, h, min_spur_px.round() as usize);

    let neighbors8 = |x: usize, y: usize| -> Vec<(usize, usize)> {
        let mut out = Vec::with_capacity(8);
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let (ux, uy) = (nx as usize, ny as usize);
                    if skel[uy * w + ux] == 1 {
                        out.push((ux, uy));
                    }
                }
            }
        }
        out
    };

    // 1. Identify all degree != 2 pixels and cluster adjacent ones (radius 2px) into single centroids
    let mut is_junc_px = vec![false; w * h];
    let mut deg_map = vec![0usize; w * h];
    for y in 0..h {
        for x in 0..w {
            if skel[y * w + x] == 1 {
                let d = neighbors8(x, y).len();
                deg_map[y * w + x] = d;
                if d != 2 {
                    is_junc_px[y * w + x] = true;
                }
            }
        }
    }

    let mut visited_junc = vec![false; w * h];
    let mut px_to_node: HashMap<(usize, usize), String> = HashMap::new();
    let mut nodes: Vec<SkelNode> = Vec::new();
    let mut endpoint_nodes: HashMap<String, (usize, usize)> = HashMap::new();

    for y in 0..h {
        for x in 0..w {
            let start = y * w + x;
            if !is_junc_px[start] || visited_junc[start] {
                continue;
            }
            visited_junc[start] = true;
            let mut q = VecDeque::from([(x, y)]);
            let mut cluster = Vec::new();

            while let Some((cx, cy)) = q.pop_front() {
                cluster.push((cx, cy));
                for dy in -2isize..=2 {
                    for dx in -2isize..=2 {
                        let (nx, ny) = (cx as isize + dx, cy as isize + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            let nidx = ny as usize * w + nx as usize;
                            if is_junc_px[nidx] && !visited_junc[nidx] {
                                visited_junc[nidx] = true;
                                q.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }

            let id = format!("sk{}", nodes.len() + 1);
            let sum_x: usize = cluster.iter().map(|p| p.0).sum();
            let sum_y: usize = cluster.iter().map(|p| p.1).sum();
            let n = cluster.len() as f64;
            if cluster.len() == 1 && deg_map[start] == 1 {
                endpoint_nodes.insert(id.clone(), cluster[0]);
            }
            for &pt in &cluster {
                px_to_node.insert(pt, id.clone());
            }
            nodes.push(SkelNode {
                id,
                x: sum_x as f64 / n,
                y: sum_y as f64 / n,
            });
        }
    }

    // 2. Trace degree-2 chains between clustered junction nodes
    let mut visited_steps: HashSet<((usize, usize), (usize, usize))> = HashSet::new();
    let mut edges: Vec<SkelEdge> = Vec::new();
    let mut endpoint_tangents: HashMap<String, [f64; 2]> = HashMap::new();

    for (&start_pt, start_id) in &px_to_node {
        for next_pt in neighbors8(start_pt.0, start_pt.1) {
            if visited_steps.contains(&(start_pt, next_pt)) {
                continue;
            }
            if px_to_node.get(&next_pt) == Some(start_id) {
                visited_steps.insert((start_pt, next_pt));
                visited_steps.insert((next_pt, start_pt));
                continue;
            }

            let mut chain = vec![start_pt, next_pt];
            visited_steps.insert((start_pt, next_pt));
            visited_steps.insert((next_pt, start_pt));

            let mut prev = start_pt;
            let mut curr = next_pt;
            while !px_to_node.contains_key(&curr) {
                let next_opt = neighbors8(curr.0, curr.1)
                    .into_iter()
                    .find(|&cand| cand != prev);
                let Some(nxt) = next_opt else { break };
                visited_steps.insert((curr, nxt));
                visited_steps.insert((nxt, curr));
                chain.push(nxt);
                prev = curr;
                curr = nxt;
            }

            if let Some(end_id) = px_to_node.get(&curr)
                && end_id != start_id
            {
                if endpoint_nodes.contains_key(start_id) && chain.len() >= 3 {
                    let ref_pt = chain[chain.len().min(8) - 1];
                    let dx = start_pt.0 as f64 - ref_pt.0 as f64;
                    let dy = start_pt.1 as f64 - ref_pt.1 as f64;
                    let len = dx.hypot(dy);
                    if len > 1e-3 {
                        endpoint_tangents.insert(start_id.clone(), [dx / len, dy / len]);
                    }
                }
                if endpoint_nodes.contains_key(end_id) && chain.len() >= 3 {
                    let ref_pt = chain[chain.len().saturating_sub(8)];
                    let dx = curr.0 as f64 - ref_pt.0 as f64;
                    let dy = curr.1 as f64 - ref_pt.1 as f64;
                    let len = dx.hypot(dy);
                    if len > 1e-3 {
                        endpoint_tangents.insert(end_id.clone(), [dx / len, dy / len]);
                    }
                }

                let raw_pts: Vec<[f64; 2]> =
                    chain.iter().map(|&(x, y)| [x as f64, y as f64]).collect();
                let simplified = rdp_simplify(&raw_pts, rdp_epsilon);
                let inner_points = if simplified.len() > 2 {
                    simplified[1..simplified.len() - 1].to_vec()
                } else {
                    vec![]
                };
                edges.push(SkelEdge {
                    from: start_id.clone(),
                    to: end_id.clone(),
                    kind: default_kind.to_string(),
                    points: inner_points,
                });
            }
        }
    }

    // 3. Geodesic A* gap bridging between collinear dead-end endpoints
    let gap_scale = if default_kind == "lift" { 0.065 } else { 0.042 };
    let max_gap_px = (w.max(h) as f64 * gap_scale).clamp(28.0, 85.0);
    let ep_list: Vec<(String, (usize, usize), [f64; 2])> = endpoint_nodes
        .into_iter()
        .filter_map(|(id, pt)| endpoint_tangents.get(&id).map(|&dir| (id, pt, dir)))
        .collect();

    let mut bridged_pairs: HashSet<(String, String)> = HashSet::new();
    for i in 0..ep_list.len() {
        let (ref id_a, pt_a, dir_a) = ep_list[i];
        let mut best_match: Option<(f64, usize)> = None;

        for (j, (id_b, pt_b, dir_b)) in ep_list.iter().enumerate() {
            if i == j {
                continue;
            }
            let vx = pt_b.0 as f64 - pt_a.0 as f64;
            let vy = pt_b.1 as f64 - pt_a.1 as f64;
            let dist = vx.hypot(vy);
            if !(4.0..=max_gap_px).contains(&dist) {
                continue;
            }
            let ux = vx / dist;
            let uy = vy / dist;
            let align_a = dir_a[0] * ux + dir_a[1] * uy;
            let align_b = -(dir_b[0] * ux + dir_b[1] * uy);
            if align_a > 0.78 && align_b > 0.78 {
                let score = dist / (align_a * align_b);
                if best_match.is_none_or(|(best_s, _)| score < best_s) {
                    best_match = Some((score, j));
                }
            }
        }

        if let Some((_, j)) = best_match {
            let (ref id_b, pt_b, _) = ep_list[j];
            let pair_key = if id_a < id_b {
                (id_a.clone(), id_b.clone())
            } else {
                (id_b.clone(), id_a.clone())
            };
            if bridged_pairs.contains(&pair_key) {
                continue;
            }
            let dist = (pt_b.0 as f64 - pt_a.0 as f64).hypot(pt_b.1 as f64 - pt_a.1 as f64);
            if let Some(raw_bridge) = astar_bridge(
                pt_a,
                pt_b,
                w,
                h,
                &raw_mask,
                &lab_img,
                dominant_lab,
                dist * 3.2,
            ) {
                bridged_pairs.insert(pair_key);
                let simplified = rdp_simplify(&raw_bridge, rdp_epsilon);
                let inner_points = if simplified.len() > 2 {
                    simplified[1..simplified.len() - 1].to_vec()
                } else {
                    vec![]
                };
                edges.push(SkelEdge {
                    from: id_a.clone(),
                    to: id_b.clone(),
                    kind: default_kind.to_string(),
                    points: inner_points,
                });
            }
        }
    }

    (nodes, edges)
}
