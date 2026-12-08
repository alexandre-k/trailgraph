//! `classical.rs` — model-free pixel evidence for `trace`: multi-scale CIE Lab
//! Hessian ridge detection; on ski maps the colour-classified runs, lifts and badges of
//! `ski_runs`, on park signboards the walkways of `park_paths`, replace it.
//!
//! Outputs `Evidence` buffers (`centerline`, `road_like`, `text`, `tree`,
//! `excluded`, `lift_mask`, `lab`, `bg`) consumed by `trace`, `style`, and `solve`.

use std::f32::consts::PI;

use crate::band::{extract_ink_bands, BandParams};
use crate::map_region::{detect_map_region, MapRegion, MapRegionParams};
use crate::park_paths::{extract_park_paths, ParkPathParams};
use crate::ski_runs::{extract_ski_runs, SkiRunParams, SkiRuns};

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
    /// Ski maps: run / lift / badge extraction (`ski_runs`), which replaces ridge evidence.
    pub ski_runs: SkiRunParams,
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
            ski_runs: SkiRunParams::default(),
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
    /// Consolidated dashed lift mask (used by `style` and `solve`; traced on its own by
    /// `trace::trace_evidence`, so lifts meet runs only at their ends).
    pub lift_mask: Vec<bool>,
    /// Ski run interior (lines and wide bands), used by `solve` to bridge entering runs.
    pub ribbon_mask: Vec<bool>,
    /// Ski maps: runs with their level per pixel, lifts, labels and course badges.
    pub ski_runs: Option<SkiRuns>,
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

    let ski_runs = is_ski.then(|| extract_ski_runs(&lab, outside, w, h, &p.ski_runs));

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
    if !is_ski && p.enable_tree_mask {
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
    let strong_mask: Vec<bool> = (0..n).map(|i| nms[i] >= strong && !tree[i]).collect();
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

    // ---- ski maps: colour-classified runs replace ridge evidence; lifts are kept apart
    let lift_mask = match &ski_runs {
        Some(runs) => {
            for i in 0..n {
                centerline[i] = if runs.run_mask[i] { 1.0 } else { 0.0 };
                text[i] = runs.label_mask[i];
            }
            runs.lift_mask.clone()
        }
        None => vec![false; n],
    };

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
            if let Some(runs) = &ski_runs {
                if runs.run_mask[i] || runs.lift_mask[i] {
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
    let excluded: Vec<bool> = (0..n)
        .map(|i| outside[i] || tree[i] || ski_runs.as_ref().is_some_and(|runs| runs.boundary_mask[i]))
        .collect();
    let ribbon_mask = ski_runs
        .as_ref()
        .map(|runs| runs.run_mask.clone())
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
        ski_runs,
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
