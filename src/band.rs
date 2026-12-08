//! `band.rs` — colour-agnostic extraction of road/trail *bands*.
//!
//! Map roads are drawn as strokes of a roughly constant width in an ink that differs from
//! the paper: grey or beige roads on cream paper, white roads between building blocks,
//! coloured trails. The Hessian ridge detector in `classical.rs` finds thin lines well but
//! loses wide, low-contrast bands to text and badges. This module finds them directly:
//!
//! 1. Estimate the local paper colour with a masked mean that ignores inked pixels.
//! 2. Threshold the CIE Lab ΔE to that background adaptively (Otsu, clamped) for ink darker
//!    than the paper. Lighter, near-neutral ink (white roads) is found by *whiteness*:
//!    lightness gain plus chroma lost against a wide paper estimate, which must also stand
//!    out from its surroundings (white top-hat). Water-blue and park-green fills are excluded.
//! 3. Measure the dominant stroke half-width from the distance-transform values on the
//!    medial axis of the ink, so the filter adapts to the map's scale, not its resolution.
//! 4. Morphological opening removes strokes thinner than a road (text, hairlines); pixels
//!    within reach of anything much thicker than a road (area fills) are removed; small
//!    components (glyph clusters, symbols) are dropped.
//!
//! The resulting mask is fed into the trace centerline evidence, where topology-preserving
//! thinning skeletonizes it: crossing roads share one blob and therefore one junction.

#[derive(Clone, Debug)]
pub struct BandParams {
    /// Radius of the paper-colour window, as a fraction of the longer image side.
    pub background_radius_frac: f32,
    /// Masked-mean refinement rounds for the paper colour.
    pub background_rounds: usize,
    /// Radius of the paper-colour window that light ink is judged against, as a fraction
    /// of the longer image side.
    pub light_background_radius_frac: f32,
    /// Masked-mean refinement rounds for that paper colour.
    pub light_background_rounds: usize,
    /// Pixels at least this ΔE from the current background estimate are ink and ignored.
    pub background_ink_delta_e: f32,
    /// Lower clamp for the adaptive dark-ink ΔE threshold.
    pub min_dark_contrast: f32,
    /// Upper clamp for the adaptive dark-ink ΔE threshold.
    pub max_dark_contrast: f32,
    /// Lightness gain over the paper above which a pixel is never dark ink.
    pub min_light_contrast: f32,
    /// Whiteness over the paper for light (white-road) ink: lightness gain plus
    /// `light_chroma_weight` times the chroma lost against the paper, smoothed over 3×3.
    /// White roads on a tinted block fill differ from it more by losing the tint than by
    /// getting lighter.
    pub min_light_whiteness: f32,
    /// Radius of the white top-hat that isolates light bands from smooth paper gradients,
    /// as a fraction of the longer image side.
    pub light_tophat_radius_frac: f32,
    /// Weight of the chroma drop (paper chroma minus pixel chroma) in the whiteness.
    pub light_chroma_weight: f32,
    /// Light ink may not be darker than the paper by more than this (L units).
    pub max_light_darkening: f32,
    /// Smallest dominant half-width for light bands (px). White lanes between blocks are
    /// thinner than dark roads, and text is rarely printed in white.
    pub min_light_band_half_width: f32,
    /// Light ink must be near-neutral (Lab chroma below this).
    pub max_light_chroma: f32,
    /// Smallest dominant half-width considered a band (px); thinner strokes are text.
    pub min_band_half_width: f32,
    /// Largest dominant half-width considered, as a fraction of the longer image side.
    pub max_band_half_width_frac: f32,
    /// Components must span at least this fraction of the longer side.
    pub min_extent_frac: f32,
}

impl Default for BandParams {
    fn default() -> Self {
        Self {
            background_radius_frac: 1.0 / 25.0,
            background_rounds: 2,
            light_background_radius_frac: 1.0 / 6.0,
            light_background_rounds: 3,
            background_ink_delta_e: 10.0,
            min_dark_contrast: 10.0,
            max_dark_contrast: 22.0,
            min_light_contrast: 6.0,
            min_light_whiteness: 4.0,
            light_tophat_radius_frac: 1.0 / 120.0,
            light_chroma_weight: 1.0,
            max_light_darkening: 1.0,
            min_light_band_half_width: 1.6,
            max_light_chroma: 12.0,
            min_band_half_width: 2.6,
            max_band_half_width_frac: 1.0 / 40.0,
            min_extent_frac: 1.0 / 22.0,
        }
    }
}

/// Bands found in one image.
pub struct InkBands {
    /// Union of dark and light band pixels.
    pub mask: Vec<bool>,
    /// Dominant half-width (px) of dark-ink bands, if any were found.
    pub dark_half_width: Option<f32>,
    /// Dominant half-width (px) of light-ink bands, if any were found.
    pub light_half_width: Option<f32>,
    /// The adaptive ΔE threshold chosen for dark ink.
    pub dark_contrast_threshold: f32,
}

/// Find road/trail bands in `lab` (row-major, `width * height`), ignoring `outside`.
pub fn extract_ink_bands(
    lab: &[[f32; 3]],
    outside: &[bool],
    width: usize,
    height: usize,
    params: &BandParams,
) -> InkBands {
    let pixel_count = width * height;
    let longer_side = width.max(height) as f32;
    let background = estimate_paper_background(
        lab,
        width,
        height,
        params.background_radius_frac,
        params.background_rounds,
        params.background_ink_delta_e,
    );
    // White roads are judged against a wider paper estimate. In a small window the mean
    // still carries a park's green or a building's grey into the nearby paper, which then
    // reads as whiter than the paper around it; a wide window dilutes such fills.
    let light_background = estimate_paper_background(
        lab,
        width,
        height,
        params.light_background_radius_frac,
        params.light_background_rounds,
        params.background_ink_delta_e,
    );

    let mut delta_values = Vec::with_capacity(pixel_count);
    let mut delta_e = vec![0f32; pixel_count];
    for index in 0..pixel_count {
        let delta = lab_distance(lab[index], background[index]);
        delta_e[index] = delta;
        if !outside[index] && delta < 80.0 {
            delta_values.push(delta);
        }
    }
    let dark_contrast_threshold = otsu_threshold(&delta_values)
        .unwrap_or(params.max_dark_contrast)
        .clamp(params.min_dark_contrast, params.max_dark_contrast);

    let mut whiteness = vec![0f32; pixel_count];
    for index in 0..pixel_count {
        let [lightness, green_red, blue_yellow] = lab[index];
        let paper_chroma = light_background[index][1].hypot(light_background[index][2]);
        whiteness[index] = lightness - light_background[index][0]
            + params.light_chroma_weight * (paper_chroma - green_red.hypot(blue_yellow));
    }
    crate::classical::box_blur(&mut whiteness, width, height, 1);
    // White top-hat: keep whiteness that stands out from its surroundings within a road's
    // reach. Smooth paper gradients and halos beside coloured fills are wider than that and
    // vanish; white lanes and streets between blocks keep their full contrast. Light ink
    // must pass both this and the plain whiteness against the paper, so paper strips
    // between dark roads are not mistaken for white roads either.
    let tophat_radius = ((longer_side * params.light_tophat_radius_frac).round() as usize).max(2);
    let opened = grey_dilate(&grey_erode(&whiteness, width, height, tophat_radius), width, height, tophat_radius);
    let whiteness_tophat: Vec<f32> = whiteness.iter().zip(&opened).map(|(value, base)| value - base).collect();

    let mut dark_ink = vec![false; pixel_count];
    let mut light_ink = vec![false; pixel_count];
    for index in 0..pixel_count {
        if outside[index] {
            continue;
        }
        let [lightness, green_red, blue_yellow] = lab[index];
        let chroma = green_red.hypot(blue_yellow);
        let hue_deg = blue_yellow.atan2(green_red).to_degrees().rem_euclid(360.0);
        let is_water = (200.0..290.0).contains(&hue_deg) && chroma > 8.0 && lightness > 45.0;
        let is_green_fill = (95.0..160.0).contains(&hue_deg) && chroma > 15.0;
        let lightness_gain = lightness - background[index][0];
        dark_ink[index] = delta_e[index] > dark_contrast_threshold
            && !is_water
            && !is_green_fill
            && lightness_gain <= params.min_light_contrast;
        light_ink[index] = whiteness[index] > params.min_light_whiteness
            && whiteness_tophat[index] > params.min_light_whiteness
            && lightness - light_background[index][0] > -params.max_light_darkening
            && chroma < params.max_light_chroma
            && !is_water
            && !is_green_fill;
    }

    let max_half_width = (longer_side * params.max_band_half_width_frac).max(params.min_band_half_width + 1.0);
    let min_extent = (longer_side * params.min_extent_frac) as usize;
    let mut mask = vec![false; pixel_count];
    let mut half_widths = [None, None];
    let min_half_widths = [params.min_band_half_width, params.min_light_band_half_width];
    for (slot, ink) in [&dark_ink, &light_ink].into_iter().enumerate() {
        let Some(half_width) =
            dominant_half_width(ink, width, height, min_half_widths[slot], max_half_width)
        else {
            continue;
        };
        half_widths[slot] = Some(half_width);
        let band = filter_band_width(ink, width, height, half_width, min_extent, slot == 1);
        for index in 0..pixel_count {
            mask[index] |= band[index];
        }
    }

    InkBands {
        mask,
        dark_half_width: half_widths[0],
        light_half_width: half_widths[1],
        dark_contrast_threshold,
    }
}

/// Square-window minimum (`take_max` false) or maximum filter: separable van Herk /
/// Gil–Werman passes, constant work per pixel whatever the radius.
fn grey_extreme(values: &[f32], width: usize, height: usize, radius: usize, take_max: bool) -> Vec<f32> {
    let mut horizontal = vec![0f32; values.len()];
    let mut line = Vec::new();
    let mut filtered = Vec::new();
    for y in 0..height {
        line.clear();
        line.extend_from_slice(&values[y * width..(y + 1) * width]);
        window_extreme_1d(&line, radius, take_max, &mut filtered);
        horizontal[y * width..(y + 1) * width].copy_from_slice(&filtered);
    }
    let mut result = vec![0f32; values.len()];
    for x in 0..width {
        line.clear();
        line.extend((0..height).map(|y| horizontal[y * width + x]));
        window_extreme_1d(&line, radius, take_max, &mut filtered);
        for (y, value) in filtered.iter().enumerate() {
            result[y * width + x] = *value;
        }
    }
    result
}

/// `output[i]` = min or max of `input[i - radius ..= i + radius]`, clipped to the line.
fn window_extreme_1d(input: &[f32], radius: usize, take_max: bool, output: &mut Vec<f32>) {
    let pick = |left: f32, right: f32| if take_max { left.max(right) } else { left.min(right) };
    let length = input.len();
    output.clear();
    if length == 0 {
        return;
    }
    let block = 2 * radius + 1;
    // Running extreme from each block start forwards (prefix) and from each block end
    // backwards (suffix); any window of `block` samples spans one boundary.
    let mut prefix = input.to_vec();
    let mut suffix = input.to_vec();
    for index in 1..length {
        if index % block != 0 {
            prefix[index] = pick(prefix[index - 1], input[index]);
        }
    }
    for index in (0..length - 1).rev() {
        if (index + 1) % block != 0 {
            suffix[index] = pick(suffix[index + 1], input[index]);
        }
    }
    output.extend((0..length).map(|center| {
        let start = center.saturating_sub(radius);
        let end = (center + radius).min(length - 1);
        if start / block != end / block {
            pick(suffix[start], prefix[end])
        } else if start % block == 0 {
            // A window inside one block is clipped at the line start or at the line end.
            prefix[end]
        } else {
            suffix[start]
        }
    }));
}

fn grey_erode(values: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    grey_extreme(values, width, height, radius, false)
}

fn grey_dilate(values: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    grey_extreme(values, width, height, radius, true)
}

fn lab_distance(left: [f32; 3], right: [f32; 3]) -> f32 {
    ((left[0] - right[0]).powi(2) + (left[1] - right[1]).powi(2) + (left[2] - right[2]).powi(2)).sqrt()
}

/// Local paper colour: a box mean that, after the first round, ignores pixels far from it.
fn estimate_paper_background(
    lab: &[[f32; 3]],
    width: usize,
    height: usize,
    radius_frac: f32,
    rounds: usize,
    ink_delta_e: f32,
) -> Vec<[f32; 3]> {
    let pixel_count = width * height;
    let radius = ((width.max(height) as f32 * radius_frac) as usize).max(4);
    let mut weight = vec![1f32; pixel_count];
    let mut background = lab.to_vec();
    for _ in 0..rounds.max(1) {
        let mut weight_sum = weight.clone();
        crate::classical::box_blur(&mut weight_sum, width, height, radius);
        let mut channel_means = [vec![0f32; pixel_count], vec![0f32; pixel_count], vec![0f32; pixel_count]];
        for (channel, means) in channel_means.iter_mut().enumerate() {
            for index in 0..pixel_count {
                means[index] = lab[index][channel] * weight[index];
            }
            crate::classical::box_blur(means, width, height, radius);
        }
        for index in 0..pixel_count {
            if weight_sum[index] > 1e-3 {
                background[index] = [
                    channel_means[0][index] / weight_sum[index],
                    channel_means[1][index] / weight_sum[index],
                    channel_means[2][index] / weight_sum[index],
                ];
            }
        }
        for index in 0..pixel_count {
            weight[index] =
                if lab_distance(lab[index], background[index]) < ink_delta_e { 1.0 } else { 0.0 };
        }
    }
    background
}

/// Otsu threshold over a 256-bin histogram of `values`.
pub(crate) fn otsu_threshold(values: &[f32]) -> Option<f32> {
    let (min_value, max_value) = values
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), &value| (low.min(value), high.max(value)));
    if values.len() < 16 || max_value - min_value < 1e-3 {
        return None;
    }
    const BIN_COUNT: usize = 256;
    let bin_width = (max_value - min_value) / BIN_COUNT as f32;
    let mut histogram = [0f64; BIN_COUNT];
    for &value in values {
        histogram[(((value - min_value) / bin_width) as usize).min(BIN_COUNT - 1)] += 1.0;
    }
    let total: f64 = histogram.iter().sum();
    let total_moment: f64 = histogram.iter().enumerate().map(|(bin, count)| bin as f64 * count).sum();
    let (mut lower_count, mut lower_moment) = (0f64, 0f64);
    let (mut best_bin, mut best_variance) = (0usize, -1f64);
    for (bin, &count) in histogram.iter().enumerate() {
        lower_count += count;
        lower_moment += bin as f64 * count;
        let upper_count = total - lower_count;
        if lower_count == 0.0 || upper_count == 0.0 {
            continue;
        }
        let mean_gap = lower_moment / lower_count - (total_moment - lower_moment) / upper_count;
        let variance = lower_count * upper_count * mean_gap * mean_gap;
        if variance > best_variance {
            best_variance = variance;
            best_bin = bin;
        }
    }
    Some(min_value + (best_bin as f32 + 0.5) * bin_width)
}

/// Exact Euclidean distance (px) from each `mask` pixel to the nearest non-mask pixel
/// (0 outside the mask). Felzenszwalb–Huttenlocher separable squared transform.
pub fn euclidean_distance_to_background(mask: &[bool], width: usize, height: usize) -> Vec<f32> {
    const FAR: f32 = 1e12;
    let mut squared = vec![0f32; width * height];
    let mut column = vec![0f32; height];
    let mut transformed = vec![0f32; width.max(height)];
    for x in 0..width {
        for y in 0..height {
            column[y] = if mask[y * width + x] { FAR } else { 0.0 };
        }
        squared_distance_1d(&column, &mut transformed[..height]);
        for y in 0..height {
            squared[y * width + x] = transformed[y];
        }
    }
    let mut row = vec![0f32; width];
    for y in 0..height {
        row.copy_from_slice(&squared[y * width..(y + 1) * width]);
        squared_distance_1d(&row, &mut transformed[..width]);
        for x in 0..width {
            squared[y * width + x] = transformed[x];
        }
    }
    squared.iter().map(|value| value.sqrt()).collect()
}

fn squared_distance_1d(input: &[f32], output: &mut [f32]) {
    let length = input.len();
    if length == 0 {
        return;
    }
    let mut parabola_sites = vec![0usize; length];
    let mut boundaries = vec![0f32; length + 1];
    let mut rightmost = 0usize;
    boundaries[0] = f32::NEG_INFINITY;
    boundaries[1] = f32::INFINITY;
    for site in 1..length {
        loop {
            let previous = parabola_sites[rightmost];
            let intersection = ((input[site] + (site * site) as f32)
                - (input[previous] + (previous * previous) as f32))
                / (2.0 * (site as f32 - previous as f32));
            if intersection <= boundaries[rightmost] && rightmost > 0 {
                rightmost -= 1;
                continue;
            }
            if intersection <= boundaries[rightmost] {
                parabola_sites[0] = site;
                boundaries[0] = f32::NEG_INFINITY;
                boundaries[1] = f32::INFINITY;
                break;
            }
            rightmost += 1;
            parabola_sites[rightmost] = site;
            boundaries[rightmost] = intersection;
            boundaries[rightmost + 1] = f32::INFINITY;
            break;
        }
    }
    let mut parabola = 0usize;
    for position in 0..length {
        while boundaries[parabola + 1] < position as f32 {
            parabola += 1;
        }
        let site = parabola_sites[parabola];
        let offset = position as f32 - site as f32;
        output[position] = offset * offset + input[site];
    }
}

/// Most common medial-axis half-width (0.5 px bins) between `min_half_width` and
/// `max_half_width`; `None` when there are too few medial pixels to tell.
pub(crate) fn dominant_half_width(
    ink: &[bool],
    width: usize,
    height: usize,
    min_half_width: f32,
    max_half_width: f32,
) -> Option<f32> {
    let distance = euclidean_distance_to_background(ink, width, height);
    const BIN_WIDTH: f32 = 0.5;
    let first_bin_start = min_half_width.floor() + 0.75;
    let bin_count = (((max_half_width - first_bin_start) / BIN_WIDTH).ceil() as usize).max(1);
    let mut histogram = vec![0usize; bin_count];
    let mut medial_count = 0usize;
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            let index = y * width + x;
            let value = distance[index];
            if value < min_half_width || value > max_half_width {
                continue;
            }
            let is_medial = [
                index - width - 1,
                index - width,
                index - width + 1,
                index - 1,
                index + 1,
                index + width - 1,
                index + width,
                index + width + 1,
            ]
            .iter()
            .all(|&neighbor| distance[neighbor] <= value);
            if !is_medial {
                continue;
            }
            let bin = ((value - first_bin_start) / BIN_WIDTH).floor();
            if bin >= 0.0 && (bin as usize) < bin_count {
                histogram[bin as usize] += 1;
                medial_count += 1;
            }
        }
    }
    if medial_count < 50 {
        return None;
    }
    let (best_bin, _) = histogram.iter().enumerate().max_by_key(|(_, count)| **count)?;
    Some(first_bin_start + (best_bin as f32 + 0.5) * BIN_WIDTH)
}

fn disk_offsets(radius: i32) -> Vec<(i32, i32)> {
    let mut offsets = Vec::new();
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= radius * radius + radius {
                offsets.push((dx, dy));
            }
        }
    }
    offsets
}

pub(crate) fn erode_disk(mask: &[bool], width: usize, height: usize, radius: i32) -> Vec<bool> {
    let offsets = disk_offsets(radius);
    let mut result = vec![false; width * height];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            if !mask[y as usize * width + x as usize] {
                continue;
            }
            result[y as usize * width + x as usize] = offsets.iter().all(|(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                nx >= 0 && ny >= 0 && nx < width as i32 && ny < height as i32
                    && mask[ny as usize * width + nx as usize]
            });
        }
    }
    result
}

pub(crate) fn dilate_disk(mask: &[bool], width: usize, height: usize, radius: i32) -> Vec<bool> {
    let offsets = disk_offsets(radius);
    let mut result = vec![false; width * height];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            if !mask[y as usize * width + x as usize] {
                continue;
            }
            for (dx, dy) in &offsets {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < width as i32 && ny < height as i32 {
                    result[ny as usize * width + nx as usize] = true;
                }
            }
        }
    }
    result
}

/// Keep strokes about `half_width` thick: open away thinner strokes, remove area fills
/// (anything near a core thicker than ~2.2× the road), and drop components spanning
/// less than `min_extent` px. Light bands (`is_light`) skip the opening, since white lanes
/// are thin and white text is rare, and tolerate cores up to 3.5× the lane width, since
/// main white streets are several times wider than the lanes between blocks.
fn filter_band_width(
    ink: &[bool],
    width: usize,
    height: usize,
    half_width: f32,
    min_extent: usize,
    is_light: bool,
) -> Vec<bool> {
    let opening_radius = if is_light { 0 } else { ((half_width * 0.6).floor() as i32).max(1) };
    let fill_half_width = (half_width * if is_light { 3.5 } else { 2.2 }).ceil() as i32 + 1;
    let mut band = if opening_radius > 0 {
        dilate_disk(&erode_disk(ink, width, height, opening_radius), width, height, opening_radius)
    } else {
        ink.to_vec()
    };
    for index in 0..band.len() {
        band[index] &= ink[index];
    }
    let distance = euclidean_distance_to_background(&band, width, height);
    let fill_core: Vec<bool> = distance.iter().map(|&value| value > fill_half_width as f32).collect();
    let fill_region = dilate_disk(&fill_core, width, height, fill_half_width + 1);
    for index in 0..band.len() {
        band[index] &= !fill_region[index];
    }
    remove_small_components(&mut band, width, height, min_extent);
    band
}

pub(crate) fn remove_small_components(mask: &mut [bool], width: usize, height: usize, min_extent: usize) {
    let mut visited = vec![false; mask.len()];
    let mut stack = Vec::new();
    let mut component = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        stack.push(start);
        component.clear();
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(index) = stack.pop() {
            component.push(index);
            let (x, y) = (index % width, index / width);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                        continue;
                    }
                    let neighbor = ny as usize * width + nx as usize;
                    if mask[neighbor] && !visited[neighbor] {
                        visited[neighbor] = true;
                        stack.push(neighbor);
                    }
                }
            }
        }
        if (max_x - min_x).max(max_y - min_y) + 1 < min_extent {
            for &index in &component {
                mask[index] = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::srgb_to_lab;

    const PAPER: [u8; 3] = [240, 235, 220];

    struct Canvas {
        width: usize,
        height: usize,
        pixels: Vec<[u8; 3]>,
    }

    impl Canvas {
        fn new(width: usize, height: usize, paper: [u8; 3]) -> Self {
            Self { width, height, pixels: vec![paper; width * height] }
        }
        fn fill_rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, color: [u8; 3]) {
            for y in y0..y1.min(self.height) {
                for x in x0..x1.min(self.width) {
                    self.pixels[y * self.width + x] = color;
                }
            }
        }
        fn lab(&self) -> Vec<[f32; 3]> {
            self.pixels.iter().map(|rgb| srgb_to_lab(rgb[0], rgb[1], rgb[2])).collect()
        }
        fn at(&self, mask: &[bool], x: usize, y: usize) -> bool {
            mask[y * self.width + x]
        }
    }

    /// Paper with two crossing roads of `road_width`, a park-sized grey fill, text-like
    /// hairline strokes and a light-blue river band.
    fn synthetic_map(road_width: usize, road_color: [u8; 3]) -> Canvas {
        let mut canvas = Canvas::new(400, 300, PAPER);
        canvas.fill_rect(20, 150, 380, 150 + road_width, road_color);
        canvas.fill_rect(200, 20, 200 + road_width, 280, road_color);
        canvas.fill_rect(260, 40, 360, 120, [150, 150, 150]);
        for stroke in 0..8 {
            let x = 40 + stroke * 12;
            canvas.fill_rect(x, 60, x + 2, 90, [30, 30, 30]);
        }
        canvas.fill_rect(20, 230, 180, 230 + road_width, [150, 200, 235]);
        canvas
    }

    #[test]
    fn exact_distance_transform_matches_brute_force() {
        let (width, height) = (23, 17);
        let mask: Vec<bool> = (0..width * height)
            .map(|index| {
                let (x, y) = (index % width, index / width);
                (3..19).contains(&x) && (2..14).contains(&y) && !(x == 9 && y == 6)
            })
            .collect();
        let distance = euclidean_distance_to_background(&mask, width, height);
        for index in 0..mask.len() {
            if !mask[index] {
                assert_eq!(distance[index], 0.0);
                continue;
            }
            let (x, y) = ((index % width) as f32, (index / width) as f32);
            let brute_force = (0..mask.len())
                .filter(|&other| !mask[other])
                .map(|other| ((other % width) as f32 - x).hypot((other / width) as f32 - y))
                .fold(f32::INFINITY, f32::min);
            assert!((distance[index] - brute_force).abs() < 1e-3, "pixel {index}");
        }
    }

    #[test]
    fn grey_roads_are_kept_while_text_fills_and_water_are_rejected() {
        for road_width in [6usize, 10] {
            let canvas = synthetic_map(road_width, [170, 160, 140]);
            let bands = extract_ink_bands(
                &canvas.lab(),
                &vec![false; canvas.width * canvas.height],
                canvas.width,
                canvas.height,
                &BandParams::default(),
            );
            let half = road_width / 2;
            let half_width = bands.dark_half_width.expect("roads measured");
            assert!((half_width - road_width as f32 / 2.0).abs() <= 1.0, "width {road_width}: {half_width}");
            assert!(canvas.at(&bands.mask, 100, 150 + half), "horizontal road kept (width {road_width})");
            assert!(canvas.at(&bands.mask, 200 + half, 220), "vertical road kept (width {road_width})");
            assert!(canvas.at(&bands.mask, 200 + half, 150 + half), "crossing kept as one blob");
            assert!(!canvas.at(&bands.mask, 310, 80), "area fill rejected (width {road_width})");
            assert!(!canvas.at(&bands.mask, 41, 75), "text stroke rejected (width {road_width})");
            assert!(!canvas.at(&bands.mask, 100, 230 + half), "water band rejected (width {road_width})");
        }
    }

    #[test]
    fn white_roads_between_blocks_are_found() {
        let mut canvas = Canvas::new(400, 300, [222, 210, 180]);
        canvas.fill_rect(20, 140, 380, 148, [255, 255, 255]);
        canvas.fill_rect(196, 20, 204, 280, [255, 255, 255]);
        let bands = extract_ink_bands(
            &canvas.lab(),
            &vec![false; canvas.width * canvas.height],
            canvas.width,
            canvas.height,
            &BandParams::default(),
        );
        assert!(bands.light_half_width.is_some());
        assert!(canvas.at(&bands.mask, 100, 144));
        assert!(canvas.at(&bands.mask, 200, 60));
        assert!(!canvas.at(&bands.mask, 100, 60));
    }

    /// A dense city map: tinted blocks separated by thin, neutral lanes that are only ~3 L
    /// lighter than the blocks, each edged by a faint grey casing.
    fn city_block_grid(lane_width: usize) -> Canvas {
        // Lab: block L 77.5 / chroma 10, lane L 80.6 / chroma 2 (as on the Monzen photo).
        let block = [198, 191, 173];
        let lane = [201, 200, 196];
        let casing = [175, 173, 165];
        let mut canvas = Canvas::new(480, 360, block);
        for line in 0..6 {
            let offset = 30 + line * 60;
            for (start, color) in [(offset - 1, casing), (offset, lane), (offset + lane_width, casing)] {
                let end = if color == lane { start + lane_width } else { start + 1 };
                canvas.fill_rect(start, 10, end, 350, color);
                if offset < 330 {
                    canvas.fill_rect(10, start, 470, end, color);
                }
            }
        }
        canvas
    }

    #[test]
    fn thin_neutral_lanes_between_tinted_blocks_are_found() {
        for lane_width in [4usize, 6] {
            let canvas = city_block_grid(lane_width);
            let bands = extract_ink_bands(
                &canvas.lab(),
                &vec![false; canvas.width * canvas.height],
                canvas.width,
                canvas.height,
                &BandParams::default(),
            );
            let middle = lane_width / 2;
            for line in 0..5 {
                let offset = 30 + line * 60;
                assert!(canvas.at(&bands.mask, offset + middle, 200), "vertical lane {line} (width {lane_width})");
                assert!(canvas.at(&bands.mask, 240, offset + middle), "horizontal lane {line} (width {lane_width})");
            }
            assert!(!canvas.at(&bands.mask, 60, 60), "block interior rejected (width {lane_width})");
            assert!(!canvas.at(&bands.mask, 300, 120), "block interior rejected (width {lane_width})");
        }
    }

    #[test]
    fn paper_beside_coloured_fills_is_not_a_white_road() {
        let mut canvas = Canvas::new(480, 360, PAPER);
        canvas.fill_rect(40, 40, 220, 220, [150, 190, 110]);
        canvas.fill_rect(280, 60, 420, 200, [150, 150, 150]);
        canvas.fill_rect(20, 280, 460, 288, [170, 160, 140]);
        let bands = extract_ink_bands(
            &canvas.lab(),
            &vec![false; canvas.width * canvas.height],
            canvas.width,
            canvas.height,
            &BandParams::default(),
        );
        assert!(canvas.at(&bands.mask, 240, 284), "grey road kept");
        for (x, y) in [(230, 130), (130, 230), (30, 130), (130, 30), (270, 130), (350, 210), (430, 130)] {
            assert!(!canvas.at(&bands.mask, x, y), "paper at ({x}, {y}) beside a fill is not a band");
        }
    }

    #[test]
    fn window_extreme_matches_brute_force() {
        let input: Vec<f32> = (0..53).map(|index| ((index * 37 % 23) as f32) - 11.0).collect();
        let mut output = Vec::new();
        for radius in [1usize, 2, 5, 30] {
            for take_max in [false, true] {
                window_extreme_1d(&input, radius, take_max, &mut output);
                for center in 0..input.len() {
                    let window = &input[center.saturating_sub(radius)..(center + radius + 1).min(input.len())];
                    let expected = window.iter().copied().fold(
                        if take_max { f32::NEG_INFINITY } else { f32::INFINITY },
                        |left, right| if take_max { left.max(right) } else { left.min(right) },
                    );
                    assert_eq!(output[center], expected, "radius {radius}, max {take_max}, at {center}");
                }
            }
        }
    }
}
