//! `classical.rs` — model-free pixel evidence for `trace`: multi-scale CIE Lab
//! Hessian ridge detection plus ski-map ribbon/lift/pine-texture awareness.
//!
//! Outputs `Evidence` buffers (`centerline`, `road_like`, `text`, `tree`,
//! `excluded`, `lift_mask`, `lab`, `bg`) consumed by `trace`, `style`, and `solve`.

use std::f32::consts::PI;

use crate::band::{extract_ink_bands, BandParams};
use crate::map_region::{detect_map_region, MapRegion, MapRegionParams};
use crate::park_paths::{extract_park_paths, ParkPathParams};
use crate::trace::chamfer_edt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtractionMode {
    Auto,
    General,
    Ski,
    Town,
    Station,
}

#[derive(Clone, Debug)]
pub struct EvidenceParams {
    /// Extraction mode (`Auto` detects ski maps from snow + vivid slope/lift palette).
    pub mode: ExtractionMode,
    /// Ridge scales (sigma, px). Wide scales catch wide bands (motorways, ski slopes).
    pub scales: Vec<f32>,
    /// Multiplier on both relative thresholds (higher = more sensitive; finds fainter roads).
    pub strong_scale: f32,
    /// Ridge must exceed this multiple of the *local mean ridge level* (CFAR-style).
    pub rel_strong: f32,
    /// Weak (link) threshold as a fraction of the strong one; lower bridges more broken strokes.
    pub weak_ratio: f32,
    /// Radius of the local-level window, fraction of the longer side.
    pub local_radius_frac: f32,
    /// Absolute floor on the local level (ridge units), so flat regions don't amplify noise.
    pub abs_floor: f32,
    pub bg_radius_frac: f32,
    pub tree_radius: usize,
    pub tree_density: f32,
    pub tree_coherence: f32,
    /// Tree regions must be at least this thick (fraction of the longer image side).
    pub tree_min_dim: f32,
    pub glyph_max_frac: f32,
    /// A glyph-like component only counts as text if at least this many sit in one window.
    pub text_cluster_min: f32,
    pub enable_tree_mask: bool,
    /// Add colour-agnostic road/trail *bands* (`band.rs`) to the centerline evidence on
    /// non-ski maps, so wide grey/beige/white roads are traced, not only thin ridges.
    pub enable_band_extraction: bool,
    pub band: BandParams,
    /// On non-ski maps, look for a coloured park map on a neutral signboard (`map_region`).
    /// When found, everything outside the artwork is excluded and the pale walkways inside
    /// it (`park_paths`) replace the ridge and band evidence.
    pub enable_park_paths: bool,
    pub map_region: MapRegionParams,
    pub park_paths: ParkPathParams,
}

impl Default for EvidenceParams {
    fn default() -> Self {
        Self {
            mode: ExtractionMode::Auto,
            scales: vec![1.2, 2.0, 3.2, 5.0, 8.0, 12.0],
            strong_scale: 1.0,
            rel_strong: 1.6,
            weak_ratio: 0.75,
            local_radius_frac: 1.0 / 30.0,
            abs_floor: 2.0,
            bg_radius_frac: 1.0 / 55.0,
            tree_radius: 9,
            tree_density: 0.13,
            tree_coherence: 0.58,
            tree_min_dim: 0.028,
            glyph_max_frac: 0.035,
            text_cluster_min: 5.0,
            enable_tree_mask: false,
            enable_band_extraction: true,
            band: BandParams::default(),
            enable_park_paths: true,
            map_region: MapRegionParams::default(),
            park_paths: ParkPathParams::default(),
        }
    }
}

pub struct Evidence {
    pub w: usize,
    pub h: usize,
    /// Input to `TraceInput::centerline`.
    pub centerline: Vec<f32>,
    pub road_like: Vec<f32>,
    pub text: Vec<bool>,
    pub tree: Vec<bool>,
    /// `outside || tree`: the mask to hand to `TraceInput::outside`.
    pub excluded: Vec<bool>,
    /// Consolidated dashed lift mask (used by `style` and `solve`).
    pub lift_mask: Vec<bool>,
    /// Wide colored slope/ribbon interior mask (used by `solve` to bridge entering runs).
    pub ribbon_mask: Vec<bool>,
    /// Road/trail band pixels from `band::extract_ink_bands` (empty-false on ski maps).
    pub band_mask: Vec<bool>,
    /// Map artwork on a photographed park signboard, when one was detected.
    pub map_region: Option<MapRegion>,
    /// Pale walkway pixels from `park_paths::extract_park_paths` (all false without a region).
    pub park_path_mask: Vec<bool>,
    /// Walkable open ground on a park map (lawns, plazas, bare board between map parts);
    /// cheap for the solver's bridges. All false without a region.
    pub open_area_mask: Vec<bool>,
    /// Resolved extraction mode (`Ski`, `Town`, `Station`, or `General`).
    pub resolved_mode: ExtractionMode,
    /// Raw scale-normalised ridge strength (max over scales/channels).
    pub ridge: Vec<f32>,
    pub lab: Vec<[f32; 3]>,
    /// Local-mean background colour (Lab); ink = pixel far from this.
    pub bg: Vec<[f32; 3]>,
    pub strong_thr: f32,
}

pub fn srgb_to_lab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let lin = |value: u8| {
        let normalized = value as f32 / 255.0;
        if normalized <= 0.04045 {
            normalized / 12.92
        } else {
            ((normalized + 0.055) / 1.055).powf(2.4)
        }
    };
    let (red, green, blue) = (lin(r), lin(g), lin(b));
    let x = (0.4124 * red + 0.3576 * green + 0.1805 * blue) / 0.95047;
    let y = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    let z = (0.0193 * red + 0.1192 * green + 0.9505 * blue) / 1.08883;
    let transfer = |t: f32| {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (transfer(x), transfer(y), transfer(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

pub fn lab_hue_deg(lab: [f32; 3]) -> f32 {
    let mut hue = lab[2].atan2(lab[1]).to_degrees();
    if hue < 0.0 {
        hue += 360.0;
    }
    hue
}

pub fn lab_chroma(lab: [f32; 3]) -> f32 {
    lab[1].hypot(lab[2])
}

pub fn lab_delta_e(left: [f32; 3], right: [f32; 3]) -> f32 {
    ((left[0] - right[0]).powi(2) + (left[1] - right[1]).powi(2) + (left[2] - right[2]).powi(2))
        .sqrt()
}

pub fn box_blur(buf: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0f32; w * h];
    let k = (2 * r + 1) as f32;
    for y in 0..h {
        let row = &buf[y * w..(y + 1) * w];
        let mut acc: f32 = (0..=r).map(|i| row[i.min(w - 1)]).sum::<f32>() + row[0] * r as f32;
        for x in 0..w {
            tmp[y * w + x] = acc / k;
            acc += row[(x + r + 1).min(w - 1)] - row[x.saturating_sub(r)];
        }
    }
    for x in 0..w {
        let mut acc: f32 =
            (0..=r).map(|i| tmp[i.min(h - 1) * w + x]).sum::<f32>() + tmp[x] * r as f32;
        for y in 0..h {
            buf[y * w + x] = acc / k;
            acc += tmp[(y + r + 1).min(h - 1) * w + x] - tmp[y.saturating_sub(r) * w + x];
        }
    }
}

/// Gaussian approximation: three box passes (variance of each pass = r^2 + r).
fn gauss(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    let r = (((1.0 + 4.0 * sigma * sigma).sqrt() - 1.0) * 0.5)
        .round()
        .max(1.0) as usize;
    for _ in 0..3 {
        box_blur(buf, w, h, r);
    }
}

#[allow(dead_code)]
fn otsu_log(v: &[f32]) -> f32 {
    if v.len() < 16 {
        return 0.0;
    }
    let lg: Vec<f32> = v.iter().map(|&x| (x + 1e-3).ln()).collect();
    let (mn, mx) = lg
        .iter()
        .fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
    let bins = 128usize;
    let mut hist = vec![0f64; bins];
    for &x in &lg {
        hist[(((x - mn) / (mx - mn + 1e-6)) * bins as f32).min(bins as f32 - 1.0) as usize] += 1.0;
    }
    let tot: f64 = hist.iter().sum();
    let sum: f64 = hist.iter().enumerate().map(|(i, h)| i as f64 * h).sum();
    let (mut wb, mut sb, mut best, mut bt) = (0.0, 0.0, 0.0, 0usize);
    for t in 0..bins {
        wb += hist[t];
        if wb == 0.0 {
            continue;
        }
        let wf = tot - wb;
        if wf == 0.0 {
            break;
        }
        sb += t as f64 * hist[t];
        let (mb, mf) = (sb / wb, (sum - sb) / wf);
        let var = wb * wf * (mb - mf) * (mb - mf);
        if var > best {
            best = var;
            bt = t;
        }
    }
    ((bt as f32 + 1.0) / bins as f32 * (mx - mn) + mn).exp() - 1e-3
}

fn components(mask: &[bool], w: usize, h: usize) -> Vec<(Vec<usize>, [usize; 4])> {
    let n = w * h;
    let mut seen = vec![false; n];
    let mut out = vec![];
    for s in 0..n {
        if !mask[s] || seen[s] {
            continue;
        }
        let mut st = vec![s];
        seen[s] = true;
        let mut pix = vec![];
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        while let Some(i) = st.pop() {
            pix.push(i);
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if mask[j] && !seen[j] {
                        seen[j] = true;
                        st.push(j);
                    }
                }
            }
        }
        out.push((pix, [x0, y0, x1, y1]));
    }
    out
}

fn dilate3(m: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut o = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut v = 0f32;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                        v = v.max(m[ny as usize * w + nx as usize]);
                    }
                }
            }
            o[y * w + x] = v;
        }
    }
    o
}

fn dilate_bool_disk(mask: &[bool], width: usize, height: usize, radius: i32) -> Vec<bool> {
    let mut result = vec![false; width * height];
    let radius_sq = radius * radius;
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            if !mask[y as usize * width + x as usize] {
                continue;
            }
            for dy in -radius..=radius {
                let ny = y + dy;
                if ny < 0 || ny >= height as i32 {
                    continue;
                }
                for dx in -radius..=radius {
                    if dx * dx + dy * dy > radius_sq {
                        continue;
                    }
                    let nx = x + dx;
                    if nx >= 0 && nx < width as i32 {
                        result[ny as usize * width + nx as usize] = true;
                    }
                }
            }
        }
    }
    result
}

fn erode_bool_disk(mask: &[bool], width: usize, height: usize, radius: i32) -> Vec<bool> {
    let mut result = vec![false; width * height];
    let radius_sq = radius * radius;
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            if !mask[y as usize * width + x as usize] {
                continue;
            }
            let mut all_set = true;
            'outer: for dy in -radius..=radius {
                let ny = y + dy;
                if ny < 0 || ny >= height as i32 {
                    all_set = false;
                    break;
                }
                for dx in -radius..=radius {
                    if dx * dx + dy * dy > radius_sq {
                        continue;
                    }
                    let nx = x + dx;
                    if nx < 0 || nx >= width as i32 || !mask[ny as usize * width + nx as usize] {
                        all_set = false;
                        break 'outer;
                    }
                }
            }
            result[y as usize * width + x as usize] = all_set;
        }
    }
    result
}

fn close_bool_disk(mask: &[bool], width: usize, height: usize, radius: i32) -> Vec<bool> {
    let dilated = dilate_bool_disk(mask, width, height, radius);
    erode_bool_disk(&dilated, width, height, radius)
}

/// Detect whether an image has the visual signature of a ski resort map:
/// bright snow background + cool pine/shadow texture + vivid trail/lift ink.
pub fn detect_ski_map(lab: &[[f32; 3]], outside: &[bool]) -> bool {
    let mut inside_count = 0usize;
    let mut snow_count = 0usize;
    let mut vivid_trail_count = 0usize;
    let mut cool_shadow_count = 0usize;

    for (pixel_index, &color) in lab.iter().enumerate() {
        if outside[pixel_index] {
            continue;
        }
        inside_count += 1;
        let chroma = lab_chroma(color);
        if color[0] > 84.0 && chroma < 14.0 {
            snow_count += 1;
        }
        if color[2] < -4.0 && color[0] < 65.0 && chroma > 8.0 && chroma < 38.0 {
            cool_shadow_count += 1;
        }
        let hue = lab_hue_deg(color);
        let is_trail_hue = (92.0..175.0).contains(&hue)
            || (190.0..275.0).contains(&hue)
            || (32.0..82.0).contains(&hue)
            || !(48.0..350.0).contains(&hue);
        if chroma > 34.0 && is_trail_hue {
            vivid_trail_count += 1;
        }
    }

    if inside_count < 64 {
        return false;
    }
    let snow_fraction = snow_count as f32 / inside_count as f32;
    let vivid_fraction = vivid_trail_count as f32 / inside_count as f32;
    let cool_fraction = cool_shadow_count as f32 / inside_count as f32;
    snow_fraction >= 0.18 && vivid_fraction >= 0.008 && cool_fraction >= 0.03
}

struct SkiPriors {
    ribbon_mask: Vec<bool>,
    ribbon_centerline: Vec<f32>,
    ribbon_border_suppress: Vec<bool>,
    lift_mask: Vec<bool>,
    lift_centerline: Vec<f32>,
    badge_text_mask: Vec<bool>,
}

/// Extract ski-specific chromatic priors:
/// - wide green & blue slope ribbons -> crisp medial centerlines + double-border suppression
/// - dashed orange lift lines -> consolidated via disk closing, square lift badges suppressed
/// - compact course number circles -> flagged into `badge_text_mask`
fn compute_ski_priors(
    lab: &[[f32; 3]],
    bg: &[[f32; 3]],
    outside: &[bool],
    width: usize,
    height: usize,
) -> SkiPriors {
    let pixel_count = width * height;
    let max_side = width.max(height) as f32;
    let mut green_mask = vec![false; pixel_count];
    let mut blue_mask = vec![false; pixel_count];
    let mut orange_mask = vec![false; pixel_count];
    let mut badge_text_mask = vec![false; pixel_count];

    for pixel_index in 0..pixel_count {
        if outside[pixel_index] {
            continue;
        }
        let color = lab[pixel_index];
        let chroma = lab_chroma(color);
        let hue = lab_hue_deg(color);
        let delta_bg = lab_delta_e(color, bg[pixel_index]);

        if chroma > 28.0 && (92.0..175.0).contains(&hue) {
            green_mask[pixel_index] = true;
        } else if chroma > 30.0
            && (190.0..272.0).contains(&hue)
            && color[0] > 35.0
            && color[1] <= 10.0
        {
            blue_mask[pixel_index] = true;
        } else if chroma > 32.0 && (32.0..82.0).contains(&hue) && delta_bg > 18.0 {
            orange_mask[pixel_index] = true;
        }
    }

    let mut ribbon_mask = vec![false; pixel_count];
    let mut ribbon_centerline = vec![0.0f32; pixel_count];
    let mut ribbon_border_suppress = vec![false; pixel_count];

    // Process wide green and blue ski slope ribbons independently so they never merge borders.
    for band_mask in [&mut green_mask, &mut blue_mask] {
        let band_components = components(band_mask, width, height);
        let mut wide_band_mask = vec![false; pixel_count];
        for (pixels, bbox) in band_components {
            let bbox_w = bbox[2] - bbox[0] + 1;
            let bbox_h = bbox[3] - bbox[1] + 1;
            let span = bbox_w.max(bbox_h) as f32;
            let fill_ratio = pixels.len() as f32 / (bbox_w * bbox_h) as f32;
            let is_compact_badge =
                span < 0.062 * max_side && fill_ratio > 0.45 && pixels.len() >= 25;
            if is_compact_badge {
                for &pixel_index in &pixels {
                    band_mask[pixel_index] = false;
                    badge_text_mask[pixel_index] = true;
                }
                continue;
            }
            if pixels.len() >= 18 {
                for &pixel_index in &pixels {
                    ribbon_mask[pixel_index] = true;
                    wide_band_mask[pixel_index] = true;
                }
            }
        }

        // Compute EDT inside this color band: only wide ribbons (max EDT >= 12 chamfer units ~ 4px half-width)
        // have border double-ridges that need suppression and medial-spine injection.
        let band_edt = chamfer_edt(&wide_band_mask, width, height);
        let mut local_max_edt = vec![0u32; pixel_count];
        for y in 0..height {
            for x in 0..width {
                let center_index = y * width + x;
                if band_edt[center_index] == 0 {
                    continue;
                }
                let mut best = band_edt[center_index];
                for dy in -3i32..=3 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= height as i32 {
                        continue;
                    }
                    for dx in -3i32..=3 {
                        let nx = x as i32 + dx;
                        if nx >= 0 && nx < width as i32 {
                            best = best.max(band_edt[ny as usize * width + nx as usize]);
                        }
                    }
                }
                local_max_edt[center_index] = best;
            }
        }

        for pixel_index in 0..pixel_count {
            let dist = band_edt[pixel_index];
            let local_peak = local_max_edt[pixel_index];
            // Wide ribbon: half-width >= 4 px (chamfer >= 12).
            if local_peak >= 12 {
                // Suppress the two parallel outer edge ridges near the ribbon boundary.
                if dist <= 6 {
                    ribbon_border_suppress[pixel_index] = true;
                }
                // Inject medial centerline along the spine of the wide slope ribbon.
                let ratio = dist as f32 / local_peak.max(1) as f32;
                if ratio >= 0.72 {
                    let score = (0.68 + 0.30 * ratio).clamp(0.0, 0.98);
                    ribbon_centerline[pixel_index] = ribbon_centerline[pixel_index].max(score);
                }
            }
        }

        // Also suppress border ridges up to 2 px outside wide ribbons where snow meets slope.
        for y in 0..height {
            for x in 0..width {
                let pixel_index = y * width + x;
                if band_edt[pixel_index] > 0 {
                    continue;
                }
                let mut touches_wide = false;
                for dy in -2i32..=2 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= height as i32 {
                        continue;
                    }
                    for dx in -2i32..=2 {
                        let nx = x as i32 + dx;
                        if nx >= 0 && nx < width as i32 {
                            let neighbor = ny as usize * width + nx as usize;
                            if local_max_edt[neighbor] >= 12 {
                                touches_wide = true;
                            }
                        }
                    }
                }
                if touches_wide {
                    ribbon_border_suppress[pixel_index] = true;
                }
            }
        }
    }

    // Remove compact square orange lift badges (E, F, G, H, J, K) BEFORE closing dashed lift lines.
    let raw_orange_edt = chamfer_edt(&orange_mask, width, height);
    for (pixels, bbox) in components(&orange_mask, width, height) {
        let bbox_w = bbox[2] - bbox[0] + 1;
        let bbox_h = bbox[3] - bbox[1] + 1;
        let span = bbox_w.max(bbox_h) as f32;
        let min_span = bbox_w.min(bbox_h) as f32;
        let fill_ratio = pixels.len() as f32 / (bbox_w * bbox_h) as f32;
        let max_edt = pixels
            .iter()
            .map(|&pixel_index| raw_orange_edt[pixel_index])
            .max()
            .unwrap_or(0);
        // Badges are ~16-32 px compact squares (`fill > 0.44`, `min_span >= 10`) vs dashes (`<= 7 px` thick).
        if span < 0.075 * max_side && min_span >= 10.0 && fill_ratio > 0.42 && max_edt >= 7 {
            for &pixel_index in &pixels {
                orange_mask[pixel_index] = false;
                badge_text_mask[pixel_index] = true;
            }
        }
    }

    // Morphologically close remaining orange pixels (radius 5) to bridge dash gaps in lift lines.
    let closed_orange = close_bool_disk(&orange_mask, width, height, 5);
    let mut lift_mask = vec![false; pixel_count];
    let mut lift_centerline = vec![0.0f32; pixel_count];

    for (pixels, bbox) in components(&closed_orange, width, height) {
        let bbox_w = bbox[2] - bbox[0] + 1;
        let bbox_h = bbox[3] - bbox[1] + 1;
        let span = bbox_w.max(bbox_h) as f32;
        // Keep genuine linear lift runs (exclude stray tiny orange dots / terminal roof spots).
        if span >= 0.045 * max_side && pixels.len() >= 35 {
            for &pixel_index in &pixels {
                lift_mask[pixel_index] = true;
            }
        }
    }

    let lift_edt = chamfer_edt(&lift_mask, width, height);
    for pixel_index in 0..pixel_count {
        if lift_mask[pixel_index] {
            let strength = if lift_edt[pixel_index] >= 3 {
                0.92
            } else {
                0.55
            };
            lift_centerline[pixel_index] = strength;
        }
    }

    // Dark legend/station banner boxes (very dark rectangle containing bright white text glyphs).
    let dark_mask: Vec<bool> = (0..pixel_count)
        .map(|pixel_index| {
            !outside[pixel_index]
                && !ribbon_mask[pixel_index]
                && !lift_mask[pixel_index]
                && lab[pixel_index][0] < 28.0
                && lab_chroma(lab[pixel_index]) < 22.0
        })
        .collect();
    for (pixels, bbox) in components(&dark_mask, width, height) {
        let bbox_w = bbox[2] - bbox[0] + 1;
        let bbox_h = bbox[3] - bbox[1] + 1;
        let bbox_area = (bbox_w * bbox_h).max(1) as f32;
        let fill_ratio = pixels.len() as f32 / bbox_area;
        // Legend / amenity boxes are wide horizontal rectangular strips filled with icons/text.
        if bbox_w >= 26 && bbox_h >= 12 && fill_ratio >= 0.38 && bbox_w <= width / 2 {
            let mut has_bright_glyphs = 0usize;
            for y in bbox[1]..=bbox[3] {
                for x in bbox[0]..=bbox[2] {
                    if lab[y * width + x][0] > 72.0 {
                        has_bright_glyphs += 1;
                    }
                }
            }
            if has_bright_glyphs >= 15 {
                for y in bbox[1].saturating_sub(2)..=(bbox[3] + 2).min(height - 1) {
                    for x in bbox[0].saturating_sub(2)..=(bbox[2] + 2).min(width - 1) {
                        badge_text_mask[y * width + x] = true;
                    }
                }
            }
        }
    }

    SkiPriors {
        ribbon_mask,
        ribbon_centerline,
        ribbon_border_suppress,
        lift_mask,
        lift_centerline,
        badge_text_mask,
    }
}

/// Detect snowy pine forest regions in ski maps: high local lightness variance
/// interleaved with cool blue-grey shadows, high ridge density, and low orientation
/// coherence, while protecting actual colored slope ribbons, lifts, and clean curves.
fn detect_snowy_pine_trees(
    lab: &[[f32; 3]],
    nms: &[f32],
    theta: &[f32],
    outside: &[bool],
    protected: &[bool],
    weak_thr: f32,
    width: usize,
    height: usize,
    params: &EvidenceParams,
) -> Vec<bool> {
    let pixel_count = width * height;
    let mut lum_mean: Vec<f32> = lab.iter().map(|c| c[0]).collect();
    let mut lum_sq_mean: Vec<f32> = lab.iter().map(|c| c[0] * c[0]).collect();
    let mut b_mean: Vec<f32> = lab.iter().map(|c| c[2]).collect();
    let mut cool_shadow_frac: Vec<f32> = lab
        .iter()
        .map(|c| {
            let chroma = lab_chroma(*c);
            if c[2] < -4.0 && c[0] < 68.0 && chroma < 38.0 {
                1.0
            } else {
                0.0
            }
        })
        .collect();
    let mut snow_frac: Vec<f32> = lab
        .iter()
        .map(|c| {
            if c[0] > 80.0 && lab_chroma(*c) < 18.0 {
                1.0
            } else {
                0.0
            }
        })
        .collect();

    let texture_radius = params.tree_radius.max(6);
    for buffer in [
        &mut lum_mean,
        &mut lum_sq_mean,
        &mut b_mean,
        &mut cool_shadow_frac,
        &mut snow_frac,
    ] {
        box_blur(buffer, width, height, texture_radius);
    }

    let pine_ridge_thr = weak_thr * 0.65;
    let weak_binary: Vec<f32> = nms
        .iter()
        .map(|&strength| if strength >= pine_ridge_thr { 1.0 } else { 0.0 })
        .collect();
    let mut ridge_density = dilate3(&weak_binary, width, height);
    let mut cos2_sum = vec![0f32; pixel_count];
    let mut sin2_sum = vec![0f32; pixel_count];
    let mut weight_sum = vec![0f32; pixel_count];
    for pixel_index in 0..pixel_count {
        if nms[pixel_index] >= pine_ridge_thr {
            cos2_sum[pixel_index] = nms[pixel_index] * (2.0 * theta[pixel_index]).cos();
            sin2_sum[pixel_index] = nms[pixel_index] * (2.0 * theta[pixel_index]).sin();
            weight_sum[pixel_index] = nms[pixel_index];
        }
    }
    for buffer in [&mut ridge_density, &mut cos2_sum, &mut sin2_sum, &mut weight_sum] {
        box_blur(buffer, width, height, texture_radius);
    }

    let raw_trees: Vec<bool> = (0..pixel_count)
        .map(|pixel_index| {
            if outside[pixel_index] || protected[pixel_index] {
                return false;
            }
            let variance_lum =
                (lum_sq_mean[pixel_index] - lum_mean[pixel_index] * lum_mean[pixel_index]).max(0.0);
            let std_lum = variance_lum.sqrt();
            let coherence = if weight_sum[pixel_index] > 1e-6 {
                cos2_sum[pixel_index].hypot(sin2_sum[pixel_index]) / weight_sum[pixel_index]
            } else {
                1.0
            };
            let is_cool_foliage = b_mean[pixel_index] < -2.0
                && cool_shadow_frac[pixel_index] >= 0.12
                && snow_frac[pixel_index] >= 0.04;
            is_cool_foliage
                && std_lum >= 8.0
                && ridge_density[pixel_index] >= 0.025
                && coherence < params.tree_coherence.max(0.72)
        })
        .collect();

    let min_dim = (params.tree_min_dim * width.max(height) as f32).max(8.0) as usize;
    let mut tree_mask = vec![false; pixel_count];
    for (pixels, bbox) in components(&raw_trees, width, height) {
        if (bbox[2] - bbox[0]).min(bbox[3] - bbox[1]) >= min_dim {
            for pixel_index in pixels {
                if !protected[pixel_index] {
                    tree_mask[pixel_index] = true;
                }
            }
        }
    }
    tree_mask
}

pub fn compute(rgb: &[u8], w: usize, h: usize, outside: &[bool], p: &EvidenceParams) -> Evidence {
    let n = w * h;
    let lab: Vec<[f32; 3]> = rgb
        .chunks_exact(3)
        .map(|c| srgb_to_lab(c[0], c[1], c[2]))
        .collect();
    let chan: Vec<Vec<f32>> = (0..3).map(|c| lab.iter().map(|l| l[c]).collect()).collect();

    let resolved_mode = match p.mode {
        ExtractionMode::Auto => {
            if detect_ski_map(&lab, outside) {
                ExtractionMode::Ski
            } else {
                ExtractionMode::General
            }
        }
        explicit => explicit,
    };
    let is_ski = resolved_mode == ExtractionMode::Ski;

    // ---- park signboard: restrict every stage to the drawn artwork
    let map_region = if !is_ski && p.enable_park_paths {
        detect_map_region(&lab, w, h, &p.map_region)
    } else {
        None
    };
    let region_outside: Vec<bool>;
    let outside: &[bool] = match &map_region {
        Some(region) => {
            region_outside = region.label_area.iter().map(|&inside| !inside).collect();
            &region_outside
        }
        None => outside,
    };

    // ---- background (local mean) for ink-colour sampling
    let r = ((w.max(h) as f32 * p.bg_radius_frac) as usize).max(8);
    let mut bgc = chan.clone();
    for c in bgc.iter_mut() {
        box_blur(c, w, h, r);
    }
    let bg: Vec<[f32; 3]> = (0..n).map(|i| [bgc[0][i], bgc[1][i], bgc[2][i]]).collect();

    let ski_priors = is_ski.then(|| compute_ski_priors(&lab, &bg, outside, w, h));

    // ---- multi-scale ridge strength + normal direction
    let mut best = vec![0f32; n];
    let mut bth = vec![0f32; n];
    for &sg in &p.scales {
        let mut s2 = vec![0f32; n];
        let mut cmax = vec![0f32; n];
        let mut th = vec![0f32; n];
        for c in 0..3 {
            let mut b = chan[c].clone();
            gauss(&mut b, w, h, sg);
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let at = |dx: i32, dy: i32| {
                        b[(y as i32 + dy).clamp(0, h as i32 - 1) as usize * w
                            + (x as i32 + dx).clamp(0, w as i32 - 1) as usize]
                    };
                    let c0 = b[i];
                    let xx = at(1, 0) + at(-1, 0) - 2.0 * c0;
                    let yy = at(0, 1) + at(0, -1) - 2.0 * c0;
                    let xy = 0.25 * (at(1, 1) + at(-1, -1) - at(1, -1) - at(-1, 1));
                    let m = 0.5 * (xx + yy);
                    let d = (0.25 * (xx - yy) * (xx - yy) + xy * xy).sqrt();
                    let (l1, l2) = (m + d, m - d);
                    let (main, other) = if l1.abs() >= l2.abs() {
                        (l1, l2)
                    } else {
                        (l2, l1)
                    };
                    let line = (1.0 - other.abs() / main.abs().max(1e-6)).max(0.0);
                    let s = sg * sg * main.abs() * line;
                    s2[i] += s * s;
                    if s > cmax[i] {
                        cmax[i] = s;
                        let (vx, vy) = if (main - yy).abs() >= (main - xx).abs() {
                            (main - yy, xy)
                        } else {
                            (xy, main - xx)
                        };
                        th[i] = vy.atan2(vx);
                    }
                }
            }
        }
        for i in 0..n {
            let s = s2[i].sqrt();
            if s > best[i] {
                best[i] = s;
                bth[i] = th[i];
            }
        }
    }
    for i in 0..n {
        if outside[i] {
            best[i] = 0.0;
        }
    }

    // ---- relative ridge strength: ridge / (local mean ridge level + floor)
    let mut loc = best.clone();
    box_blur(
        &mut loc,
        w,
        h,
        ((w.max(h) as f32 * p.local_radius_frac) as usize).max(6),
    );
    let rel: Vec<f32> = (0..n).map(|i| best[i] / (loc[i] + p.abs_floor)).collect();

    // ---- non-max suppression across the line (on the raw strength; value stored = relative)
    let mut nms = vec![0f32; n];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            let s = best[i];
            if s <= 0.0 {
                continue;
            }
            let (dx, dy) = (bth[i].cos().round() as i32, bth[i].sin().round() as i32);
            let a = best[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize];
            let b = best[(y as i32 - dy) as usize * w + (x as i32 - dx) as usize];
            if s >= a && s >= b {
                nms[i] = rel[i];
            }
        }
    }
    let strong = (p.rel_strong / p.strong_scale).max(1e-3);
    let weak = (strong * p.weak_ratio).max(1e-3);

    // ---- tree / texture mask
    let mut tree = vec![false; n];
    if is_ski {
        let priors = ski_priors.as_ref().unwrap();
        let protected: Vec<bool> = (0..n)
            .map(|i| priors.ribbon_mask[i] || priors.lift_mask[i])
            .collect();
        tree = detect_snowy_pine_trees(&lab, &nms, &bth, outside, &protected, weak, w, h, p);
    } else if p.enable_tree_mask {
        let mut dens: Vec<f32> = nms
            .iter()
            .map(|&s| if s >= weak { 1.0 } else { 0.0 })
            .collect();
        let (mut cx, mut cy, mut cs) = (vec![0f32; n], vec![0f32; n], vec![0f32; n]);
        for i in 0..n {
            if nms[i] >= weak {
                cx[i] = nms[i] * (2.0 * bth[i]).cos();
                cy[i] = nms[i] * (2.0 * bth[i]).sin();
                cs[i] = nms[i];
            }
        }
        for b in [&mut dens, &mut cx, &mut cy, &mut cs] {
            box_blur(b, w, h, p.tree_radius);
        }
        let raw: Vec<bool> = (0..n)
            .map(|i| {
                !outside[i]
                    && dens[i] > p.tree_density
                    && cs[i] > 1e-6
                    && (cx[i].hypot(cy[i]) / cs[i]) < p.tree_coherence
            })
            .collect();
        let min_dim = (p.tree_min_dim * w.max(h) as f32) as usize;
        for (pix, bb) in components(&raw, w, h) {
            if (bb[2] - bb[0]).min(bb[3] - bb[1]) >= min_dim {
                for i in pix {
                    tree[i] = true;
                }
            }
        }
    }

    // ---- text mask: small glyph-like components of the strong ridge set, dilated
    let mut strong_mask: Vec<bool> = (0..n).map(|i| nms[i] >= strong && !tree[i]).collect();
    if let Some(priors) = &ski_priors {
        // Consolidated orange lifts and wide ribbons are protected from being flagged as glyphs.
        for i in 0..n {
            if priors.lift_mask[i] || priors.ribbon_mask[i] {
                strong_mask[i] = false;
            }
        }
    }
    let lim = (p.glyph_max_frac * w.max(h) as f32) as usize;
    let mut glyph = vec![0f32; n];
    let mut cen = vec![0f32; n];
    for (pix, bb) in components(&strong_mask, w, h) {
        if (bb[2] - bb[0]).max(bb[3] - bb[1]) < lim && pix.len() >= 4 {
            for &i in &pix {
                glyph[i] = 1.0;
            }
            cen[((bb[1] + bb[3]) / 2) * w + (bb[0] + bb[2]) / 2] = 1.0;
        }
    }
    let rc = (w.max(h) / 60).max(10);
    let area = ((2 * rc + 1) * (2 * rc + 1)) as f32;
    box_blur(&mut cen, w, h, rc);
    let mut g = dilate3(&glyph, w, h);
    g = dilate3(&g, w, h);
    g = dilate3(&g, w, h);
    let mut text: Vec<bool> = (0..n)
        .map(|i| g[i] > 0.0 && cen[i] * area >= p.text_cluster_min)
        .collect();
    if let Some(priors) = &ski_priors {
        for i in 0..n {
            if priors.badge_text_mask[i] {
                text[i] = true;
            }
            if priors.lift_mask[i] || priors.ribbon_centerline[i] >= 0.65 {
                text[i] = false;
            }
        }
    }

    // ---- outputs for trace
    let near: Vec<f32> = nms.iter().map(|&s| if s >= weak { s } else { 0.0 }).collect();
    let near = dilate3(&near, w, h);
    let mut centerline: Vec<f32> = (0..n)
        .map(|i| {
            if tree[i] {
                0.0
            } else {
                (near[i] / (2.0 * strong)).clamp(0.0, 1.0)
            }
        })
        .collect();

    let mut lift_mask = vec![false; n];
    if let Some(priors) = &ski_priors {
        lift_mask = priors.lift_mask.clone();
        for i in 0..n {
            if priors.badge_text_mask[i] {
                centerline[i] *= 0.25;
                continue;
            }
            // Suppress outer border double-ridges along wide green/blue slopes, while preserving
            // non-ribbon crossing strokes (red, orange, or black runs entering the slope).
            if priors.ribbon_border_suppress[i] && priors.ribbon_centerline[i] < 0.5 {
                let hue = lab_hue_deg(lab[i]);
                let chroma = lab_chroma(lab[i]);
                let is_crossing_ink = (chroma > 22.0 && !(88.0..280.0).contains(&hue))
                    || (lab[i][0] < 38.0 && chroma < 20.0);
                if !is_crossing_ink {
                    centerline[i] *= 0.15;
                }
            }
            // Inject crisp medial spine for wide slopes and consolidated dashed orange lifts.
            if priors.ribbon_centerline[i] > 0.0 {
                centerline[i] = centerline[i].max(priors.ribbon_centerline[i]);
            }
            if priors.lift_centerline[i] > 0.0 {
                centerline[i] = centerline[i].max(priors.lift_centerline[i]);
            }
        }
    }

    // ---- park walkways replace ridge and band evidence inside a detected park map
    let park_paths = map_region
        .as_ref()
        .map(|region| extract_park_paths(&lab, region, &p.park_paths));
    let park_path_mask = match &park_paths {
        Some(paths) => {
            for i in 0..n {
                centerline[i] = if paths.mask[i] { 1.0 } else { 0.0 };
                text[i] = paths.label_ink[i];
            }
            paths.mask.clone()
        }
        None => vec![false; n],
    };
    let open_area_mask = park_paths
        .as_ref()
        .map(|paths| paths.open_area.clone())
        .unwrap_or_else(|| vec![false; n]);

    // ---- colour-agnostic road bands: full-strength centerline, never text
    let band_mask = if !is_ski && p.enable_band_extraction && park_paths.is_none() {
        extract_ink_bands(&lab, outside, w, h, &p.band).mask
    } else {
        vec![false; n]
    };
    for i in 0..n {
        if band_mask[i] {
            centerline[i] = 1.0;
            text[i] = false;
        }
    }

    let road_like: Vec<f32> = (0..n)
        .map(|i| {
            if band_mask[i] || park_path_mask[i] {
                return 1.0;
            }
            if let Some(priors) = &ski_priors {
                if priors.badge_text_mask[i] {
                    return 0.25;
                }
                if priors.ribbon_centerline[i] >= 0.65 || priors.lift_mask[i] {
                    return 1.0;
                }
            }
            if text[i] {
                0.3
            } else {
                1.0
            }
        })
        .collect();
    let excluded: Vec<bool> = (0..n).map(|i| outside[i] || tree[i]).collect();
    let ribbon_mask = ski_priors
        .as_ref()
        .map(|priors| priors.ribbon_mask.clone())
        .unwrap_or_else(|| vec![false; n]);

    Evidence {
        w,
        h,
        centerline,
        road_like,
        text,
        tree,
        excluded,
        lift_mask,
        ribbon_mask,
        band_mask,
        map_region,
        park_path_mask,
        open_area_mask,
        resolved_mode,
        ridge: rel,
        lab,
        bg,
        strong_thr: strong,
    }
}

#[allow(dead_code)]
const _: f32 = PI;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ski_detector_distinguishes_snow_and_pine_map() {
        let (width, height) = (120usize, 120usize);
        let mut rgb = vec![250u8; width * height * 3];
        // Draw cool blue-grey pine patch
        for y in 15..55 {
            for x in 15..55 {
                let offset = (y * width + x) * 3;
                if (x + y) % 3 == 0 {
                    rgb[offset] = 55;
                    rgb[offset + 1] = 75;
                    rgb[offset + 2] = 125;
                }
            }
        }
        // Draw vivid green slope ribbon
        for y in 65..82 {
            for x in 15..105 {
                let offset = (y * width + x) * 3;
                rgb[offset] = 160;
                rgb[offset + 1] = 205;
                rgb[offset + 2] = 10;
            }
        }
        // Draw dashed orange lift line
        for y in 20..105 {
            if (y / 6) % 2 == 0 {
                for x in 80..83 {
                    let offset = (y * width + x) * 3;
                    rgb[offset] = 245;
                    rgb[offset + 1] = 135;
                    rgb[offset + 2] = 20;
                }
            }
        }

        let outside = vec![false; width * height];
        let evidence = compute(&rgb, width, height, &outside, &EvidenceParams::default());
        assert_eq!(evidence.resolved_mode, ExtractionMode::Ski);
        assert!(
            evidence.centerline[73 * width + 60] >= 0.7,
            "wide green ribbon should yield strong medial centerline"
        );
        assert!(
            evidence.lift_mask[44 * width + 81],
            "dashed orange lift should be consolidated across gaps"
        );
    }
}
