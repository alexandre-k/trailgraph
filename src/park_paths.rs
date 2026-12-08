//! `park_paths.rs` — pale walkways inside a coloured park map.
//!
//! On park signboards the walkways, plazas and bridges are left unpainted: pale grey
//! bands cut through a green/teal fill. They have the same colour as the board around
//! the map, so the colour-agnostic band extractor (`band.rs`, which looks for ink that
//! differs from the paper) cannot see them. Inside the artwork found by `map_region`
//! the problem flips: a walkway is any pixel that lacks the fill colour.
//!
//! 1. Project each pixel's `(a*, b*)` onto the mean fill direction: fill pixels
//!    score high, neutral walkways near zero, pale lawns in between.
//! 2. Normalize by the *local* fill strength (masked box mean of the fill score over a
//!    window ~5% of the longer side). Lighting gradients across a photographed board
//!    (shadow on one side, glare on the other) scale the fill score; a pixel is pale when
//!    its score is below a fixed fraction of the local fill, with hysteresis: certainly
//!    pale pixels seed, and less pale pixels connected to them grow the walkway, because
//!    thin walkways blend with the fill in downscaled JPEG photos. CLAHE followed by a global
//!    Otsu cut was tried on the same channel and rejected: equalising each tile pushes
//!    walkways in mostly-fill tiles into the middle of the range and floods the lawns.
//! 3. Dark, glyph-sized label ink (lightness well below the local unpainted level) is
//!    treated as walkway when it sits in a walkway, so labels printed across paths do not
//!    cut them; long ink lines (bridge and plaza outlines) stay barriers. Then
//!    an opening at the walkway's own half-width removes glyph strokes standing in the
//!    fill, and components that are mostly ink are dropped.
//! 4. Areas far thicker than a walkway (lawns, unpainted gaps between map parts) are
//!    removed; plazas a few walkway-widths wide stay and are skeletonized with the paths,
//!    so routes cross them.
//!
//! The mask is fed into the trace centerline evidence in place of the ridge detector.

use crate::band::{dilate_disk, dominant_half_width, erode_disk, euclidean_distance_to_background, remove_small_components};
use crate::classical::box_blur;
use crate::map_region::{connected_components, MapRegion};

#[derive(Clone, Debug)]
pub struct ParkPathParams {
    /// A pixel is certainly pale when its fill score is below this fraction of the local fill level.
    pub pale_fill_ratio: f32,
    /// Pixels below this fraction are pale when connected to a certainly pale pixel
    /// (hysteresis: thin walkways blend with the fill in downscaled JPEG photos).
    pub weak_pale_fill_ratio: f32,
    /// Window radius for the local fill and unpainted-lightness levels (fraction of the longer side).
    pub level_window_frac: f32,
    /// Ink is at least this much darker (L*) than the local unpainted level.
    pub ink_lightness_drop: f32,
    /// Outline lines are at least this much darker (L*) than the local unpainted level.
    pub outline_lightness_drop: f32,
    /// Ink components spanning less than this fraction of the longer side are glyphs.
    pub max_glyph_extent_frac: f32,
    /// Smallest walkway half-width considered (px).
    pub min_half_width: f32,
    /// Largest walkway half-width considered (fraction of the longer side).
    pub max_half_width_frac: f32,
    /// Areas whose core is thicker than this many walkway half-widths are removed.
    pub thick_area_factor: f32,
    /// Components must span at least this fraction of the longer side.
    pub min_extent_frac: f32,
    /// Components with less than this share of genuinely pale pixels are label ink.
    pub min_pale_share: f32,
}

impl Default for ParkPathParams {
    fn default() -> Self {
        Self {
            pale_fill_ratio: 0.32,
            weak_pale_fill_ratio: 0.5,
            level_window_frac: 0.05,
            ink_lightness_drop: 12.0,
            outline_lightness_drop: 6.0,
            max_glyph_extent_frac: 0.025,
            min_half_width: 1.5,
            max_half_width_frac: 1.0 / 60.0,
            thick_area_factor: 4.0,
            min_extent_frac: 1.0 / 30.0,
            min_pale_share: 0.5,
        }
    }
}

/// Walkways found inside a park map.
pub struct ParkPaths {
    /// Walkway, plaza and bridge pixels.
    pub mask: Vec<bool>,
    /// Dominant walkway half-width (px), when enough walkway was found to measure it.
    pub half_width: Option<f32>,
    /// Dark label ink inside the artwork that is not part of a walkway.
    pub label_ink: Vec<bool>,
    /// Pale, unpainted ground too wide to be a walkway (lawns, plazas, bare board between
    /// map parts): walkable, so the connectivity solver may bridge across it.
    pub open_area: Vec<bool>,
}

pub fn extract_park_paths(
    lab: &[[f32; 3]],
    region: &MapRegion,
    params: &ParkPathParams,
) -> ParkPaths {
    let (width, height) = (region.width, region.height);
    let pixel_count = width * height;
    let longer_side = width.max(height) as f32;
    let artwork = &region.artwork;
    // Walkways may leave the painted artwork (bridges and entrances drawn on the bare
    // board between map parts); the margin around it is searched too. The bare board
    // there is far wider than a walkway and is removed with the lawns.
    // Margin pixels at the image border are board cut off by the photo frame, not a bridge.
    let border_margin = (longer_side * 0.02) as usize;
    let search_area_values: Vec<bool> = (0..pixel_count)
        .map(|index| {
            let (x, y) = (index % width, index / width);
            let near_border = x < border_margin || y < border_margin || x + border_margin >= width || y + border_margin >= height;
            artwork[index] || (region.label_area[index] && !near_border)
        })
        .collect();
    let search_area = &search_area_values;

    let fill_ab_length = region.fill_lab[1].hypot(region.fill_lab[2]).max(1e-3);
    let fill_direction = [region.fill_lab[1] / fill_ab_length, region.fill_lab[2] / fill_ab_length];
    let green_red: Vec<f32> = lab.iter().map(|color| color[1]).collect();
    let blue_yellow: Vec<f32> = lab.iter().map(|color| color[2]).collect();
    let fill_score: Vec<f32> = (0..pixel_count)
        .map(|index| green_red[index] * fill_direction[0] + blue_yellow[index] * fill_direction[1])
        .collect();
    let is_fill: Vec<bool> = (0..pixel_count)
        .map(|index| {
            artwork[index]
                && green_red[index].hypot(blue_yellow[index]) > region.fill_chroma_threshold
                && fill_score[index] > 0.0
        })
        .collect();

    let window = ((longer_side * params.level_window_frac) as usize).max(4);
    let global_fill_level = masked_mean(&fill_score, &is_fill).unwrap_or(fill_ab_length);
    let local_fill_level = masked_box_mean(&fill_score, &is_fill, width, height, window, global_fill_level);
    let lightness: Vec<f32> = lab.iter().map(|color| color[0]).collect();
    let unpainted: Vec<bool> = (0..pixel_count).map(|index| artwork[index] && !is_fill[index]).collect();
    let global_unpainted_lightness = masked_mean(&lightness, &unpainted).unwrap_or(60.0);
    let local_unpainted_lightness =
        masked_box_mean(&lightness, &unpainted, width, height, window, global_unpainted_lightness);

    let mut strong_pale = vec![false; pixel_count];
    let mut weak_pale = vec![false; pixel_count];
    let mut ink = vec![false; pixel_count];
    for index in 0..pixel_count {
        if !search_area[index] {
            continue;
        }
        let is_ink = !is_fill[index] && lightness[index] < local_unpainted_lightness[index] - params.ink_lightness_drop;
        ink[index] = is_ink;
        if !is_ink {
            strong_pale[index] = fill_score[index] < params.pale_fill_ratio * local_fill_level[index];
            weak_pale[index] = fill_score[index] < params.weak_pale_fill_ratio * local_fill_level[index];
        }
    }
    let mut pale = vec![false; pixel_count];
    for component in connected_components(&weak_pale, width, height) {
        if component.iter().any(|&index| strong_pale[index]) {
            for index in component {
                pale[index] = true;
            }
        }
    }

    let max_half_width = (longer_side * params.max_half_width_frac).max(params.min_half_width + 1.0);
    let half_width = dominant_half_width(&pale, width, height, params.min_half_width, max_half_width);
    let Some(walkway_half_width) = half_width else {
        return ParkPaths {
            mask: vec![false; pixel_count],
            half_width: None,
            open_area: pale,
            label_ink: ink,
        };
    };

    // Glyph-sized ink (labels printed across walkways) fills walkways. Long lines, even
    // faint ones, are outlines (bridge and plaza edges, map borders) and stay barriers, so
    // a bridge drawn on the bare board is not merged with the board around it.
    let max_glyph_extent = (longer_side * params.max_glyph_extent_frac) as usize;
    let faint_ink: Vec<bool> = (0..pixel_count)
        .map(|index| {
            search_area[index]
                && !is_fill[index]
                && lightness[index] < local_unpainted_lightness[index] - params.outline_lightness_drop
        })
        .collect();
    let mut glyph_ink = vec![false; pixel_count];
    let mut outline = vec![false; pixel_count];
    for component in connected_components(&faint_ink, width, height) {
        let (mut x_min, mut y_min, mut x_max, mut y_max) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for &index in &component {
            x_min = x_min.min(index % width);
            x_max = x_max.max(index % width);
            y_min = y_min.min(index / width);
            y_max = y_max.max(index / width);
        }
        let is_line = (x_max - x_min).max(y_max - y_min) >= max_glyph_extent;
        for index in component {
            if is_line {
                outline[index] = true;
            } else if ink[index] {
                glyph_ink[index] = true;
            }
        }
    }

    // Pale or glyph ink, closed by one pixel so anti-aliased label edges do not split a walkway.
    let candidate: Vec<bool> = (0..pixel_count)
        .map(|index| (pale[index] || glyph_ink[index]) && !outline[index])
        .collect();
    let candidate = erode_disk(&dilate_disk(&candidate, width, height, 1), width, height, 1);
    let candidate: Vec<bool> = (0..pixel_count)
        .map(|index| candidate[index] && search_area[index] && !outline[index])
        .collect();

    // Opening at ~60% of the walkway half-width removes glyph strokes standing in the fill.
    let opening_radius = ((walkway_half_width * 0.6).floor() as i32).max(1);
    let opened = dilate_disk(&erode_disk(&candidate, width, height, opening_radius), width, height, opening_radius);
    let mut mask: Vec<bool> = (0..pixel_count).map(|index| opened[index] && candidate[index]).collect();

    // Remove lawn-sized areas: anything within reach of a core much thicker than a walkway.
    let thick_half_width = walkway_half_width * params.thick_area_factor;
    let distance = euclidean_distance_to_background(&mask, width, height);
    let thick_core: Vec<bool> = distance.iter().map(|&value| value > thick_half_width).collect();
    let thick_area = dilate_disk(&thick_core, width, height, thick_half_width.ceil() as i32 + 1);
    for index in 0..pixel_count {
        mask[index] &= !thick_area[index];
    }

    // Drop components that are mostly label ink rather than unpainted walkway.
    for component in connected_components(&mask, width, height) {
        let pale_count = component.iter().filter(|&&index| pale[index]).count();
        if (pale_count as f32) < params.min_pale_share * component.len() as f32 {
            for index in component {
                mask[index] = false;
            }
        }
    }
    let min_extent = (longer_side * params.min_extent_frac) as usize;
    remove_small_components(&mut mask, width, height, min_extent);

    let label_ink = (0..pixel_count).map(|index| ink[index] && !mask[index]).collect();
    let open_area = (0..pixel_count).map(|index| pale[index] && !mask[index]).collect();
    ParkPaths {
        mask,
        half_width,
        label_ink,
        open_area,
    }
}

fn masked_mean(values: &[f32], mask: &[bool]) -> Option<f32> {
    let (mut count, mut sum) = (0usize, 0f64);
    for (value, &inside) in values.iter().zip(mask) {
        if inside {
            count += 1;
            sum += *value as f64;
        }
    }
    (count > 0).then(|| (sum / count as f64) as f32)
}

/// Box mean of `values` over `mask` pixels only; `fallback` where the window holds
/// (almost) none of them.
fn masked_box_mean(
    values: &[f32],
    mask: &[bool],
    width: usize,
    height: usize,
    radius: usize,
    fallback: f32,
) -> Vec<f32> {
    let mut weighted: Vec<f32> = values
        .iter()
        .zip(mask)
        .map(|(value, &inside)| if inside { *value } else { 0.0 })
        .collect();
    let mut weight: Vec<f32> = mask.iter().map(|&inside| if inside { 1.0 } else { 0.0 }).collect();
    box_blur(&mut weighted, width, height, radius);
    box_blur(&mut weight, width, height, radius);
    weighted
        .iter()
        .zip(&weight)
        .map(|(sum, share)| if *share > 0.02 { sum / share } else { fallback })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_region::{detect_map_region_rgb, MapRegionParams};
    use crate::classical::srgb_to_lab;

    #[test]
    fn finds_pale_walkways_through_teal_fill_under_a_lighting_gradient() {
        let (width, height) = (300usize, 220usize);
        let mut rgb = vec![0u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                let offset = (y * width + x) * 3;
                // Shadow on the left: everything darker by up to 30%.
                let shade = 0.7 + 0.3 * x as f32 / width as f32;
                let mut color = [130f32, 133.0, 138.0];
                if (40..190).contains(&y) && (30..270).contains(&x) {
                    color = [105.0, 165.0, 150.0];
                    let on_walkway = (108..115).contains(&y) || (148..155).contains(&x);
                    let on_label = (104..122).contains(&y) && (200..240).contains(&x) && x % 8 < 5 && y % 9 < 6;
                    if on_walkway {
                        color = [150.0, 152.0, 155.0];
                    }
                    if on_label {
                        color = [40.0, 44.0, 50.0];
                    }
                }
                for channel in 0..3 {
                    rgb[offset + channel] = (color[channel] * shade) as u8;
                }
            }
        }
        let region = detect_map_region_rgb(&rgb, width, height, &MapRegionParams::default())
            .expect("park map detected");
        let lab: Vec<[f32; 3]> = rgb.chunks_exact(3).map(|pixel| srgb_to_lab(pixel[0], pixel[1], pixel[2])).collect();
        let paths = extract_park_paths(&lab, &region, &ParkPathParams::default());
        let half_width = paths.half_width.expect("walkway width measured");
        assert!((2.0..=5.0).contains(&half_width), "half width {half_width}");
        for (x, y) in [(50, 111), (260, 111), (151, 60), (151, 180), (220, 111)] {
            assert!(paths.mask[y * width + x], "walkway pixel ({x}, {y}) found");
        }
        for (x, y) in [(80, 70), (250, 170), (100, 20), (151, 205)] {
            assert!(!paths.mask[y * width + x], "pixel ({x}, {y}) is not a walkway");
        }
    }
}
