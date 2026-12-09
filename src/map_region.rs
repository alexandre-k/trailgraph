//! `map_region.rs` — find the drawn map artwork on a photographed signboard.
//!
//! Park and garden signboards print a coloured (green/teal) map on a neutral grey or white
//! board, next to a title banner, a compass, notes and facility tables in the same dark
//! ink as the map labels. Every stage that reads the photo must stay inside the artwork:
//! the CV path extractor (title glyphs are otherwise traced as roads) and the VLM POI
//! extractor (table rows are otherwise read as places).
//!
//! 1. Fill pixels are clearly chromatic (`Lab` chroma above an Otsu threshold, floored)
//!    and not dark.
//! 2. A morphological closing (Euclidean distance transform, radius ~3% of the longer
//!    side) joins fills separated by paths, plazas and narrow gaps; enclosed holes
//!    (lawns, plazas, labels) are filled; components under 1% of the image or under a
//!    quarter of the largest one are dropped.
//! 3. The result is accepted only when it looks like a coloured map on a neutral board:
//!    the fill hue is green/teal, the region covers 15–85% of the image, the fill covers a
//!    good share of it, and what surrounds it is near-neutral. Town maps on beige paper,
//!    ski maps and full-bleed flyers are left to the existing extractors.
//! 4. `label_area` widens the artwork by a margin so labels printed just outside the fill
//!    (area names, entrances) still count as inside the map, while the title banner and
//!    tables further away do not.
//!
//! All coordinates are in the same pixel space as the input buffer: origin top-left,
//! `x` to the right, `y` down, `index = y * width + x`.

use crate::band::{euclidean_distance_to_background, otsu_threshold};
use crate::classical::{box_blur, srgb_to_lab};

#[derive(Clone, Debug)]
pub struct MapRegionParams {
    /// Lower bound for the fill chroma threshold (Lab chroma units).
    pub min_fill_chroma: f32,
    /// Fill pixels must be at least this light (excludes foliage around a signboard).
    pub min_fill_lightness: f32,
    /// Closing radius as a fraction of the longer image side.
    pub closing_radius_frac: f32,
    /// Components smaller than this fraction of the image are dropped.
    pub min_component_area_frac: f32,
    /// Components smaller than this fraction of the largest one are dropped
    /// (foliage or posters at the photo's edge).
    pub min_component_share_of_largest: f32,
    /// Accepted region size range, as fractions of the image area.
    pub min_region_area_frac: f32,
    pub max_region_area_frac: f32,
    /// Median chroma around the region must stay below this (a neutral board).
    pub max_surround_chroma: f32,
    /// At least this share of the region must be fill-coloured.
    pub min_fill_coverage: f32,
    /// Accepted fill hue range (degrees, `atan2(b*, a*)`): green to teal.
    pub fill_hue_range_deg: (f32, f32),
    /// The region's mean fill colour must be at least this chromatic: a park's green or teal
    /// (chroma 15–17 on the Gyoda boards), not the near-grey average (chroma ~8) of a town
    /// map's scattered parks, water and cream blocks.
    pub min_mean_fill_chroma: f32,
    /// Margin around the artwork that still counts as map (labels), fraction of the longer side.
    pub label_margin_frac: f32,
}

impl Default for MapRegionParams {
    fn default() -> Self {
        Self {
            min_fill_chroma: 8.0,
            min_fill_lightness: 35.0,
            closing_radius_frac: 0.03,
            min_component_area_frac: 0.01,
            min_component_share_of_largest: 0.25,
            min_region_area_frac: 0.15,
            max_region_area_frac: 0.85,
            max_surround_chroma: 6.0,
            min_fill_coverage: 0.3,
            fill_hue_range_deg: (100.0, 235.0),
            min_mean_fill_chroma: 12.0,
            label_margin_frac: 0.03,
        }
    }
}

/// The drawn map artwork found on a photo.
#[derive(Clone, Debug)]
pub struct MapRegion {
    pub width: usize,
    pub height: usize,
    /// Filled map artwork (fill colour plus everything it encloses).
    pub artwork: Vec<bool>,
    /// `artwork` widened by the label margin: POIs must lie here.
    pub label_area: Vec<bool>,
    /// Bounding box of `label_area` as `[x_min, y_min, x_max, y_max]`, max exclusive.
    pub label_bounds: [usize; 4],
    /// Mean Lab colour of the fill pixels.
    pub fill_lab: [f32; 3],
    /// Chroma threshold that separated fill from the board.
    pub fill_chroma_threshold: f32,
}

impl MapRegion {
    /// Whether a point in `[0, 1]` UV space (of this image) lies in the map's label area.
    pub fn contains_uv(&self, uv: [f64; 2]) -> bool {
        let [u, v] = uv;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return false;
        }
        let x = ((u * self.width as f64) as usize).min(self.width - 1);
        let y = ((v * self.height as f64) as usize).min(self.height - 1);
        self.label_area[y * self.width + x]
    }

    /// Share of the image covered by the artwork.
    pub fn artwork_fraction(&self) -> f64 {
        self.artwork.iter().filter(|&&inside| inside).count() as f64 / self.artwork.len().max(1) as f64
    }
}

/// Detect the map artwork in an RGB image (`rgb.len() == width * height * 3`).
pub fn detect_map_region_rgb(
    rgb: &[u8],
    width: usize,
    height: usize,
    params: &MapRegionParams,
) -> Option<MapRegion> {
    let lab: Vec<[f32; 3]> = rgb
        .chunks_exact(3)
        .map(|pixel| srgb_to_lab(pixel[0], pixel[1], pixel[2]))
        .collect();
    detect_map_region(&lab, width, height, params)
}

/// Detect the map artwork in a Lab image; `None` when the photo does not look like a
/// coloured map printed on a neutral board.
pub fn detect_map_region(
    lab: &[[f32; 3]],
    width: usize,
    height: usize,
    params: &MapRegionParams,
) -> Option<MapRegion> {
    let pixel_count = width * height;
    if pixel_count < 64 * 64 || lab.len() != pixel_count {
        return None;
    }
    let longer_side = width.max(height) as f32;

    let mut green_red: Vec<f32> = lab.iter().map(|color| color[1]).collect();
    let mut blue_yellow: Vec<f32> = lab.iter().map(|color| color[2]).collect();
    box_blur(&mut green_red, width, height, 1);
    box_blur(&mut blue_yellow, width, height, 1);
    let chroma: Vec<f32> = (0..pixel_count)
        .map(|index| green_red[index].hypot(blue_yellow[index]))
        .collect();

    let fill_chroma_threshold = otsu_threshold(&chroma)?.max(params.min_fill_chroma);
    let fill: Vec<bool> = (0..pixel_count)
        .map(|index| chroma[index] > fill_chroma_threshold && lab[index][0] >= params.min_fill_lightness)
        .collect();

    let closing_radius = (longer_side * params.closing_radius_frac).max(3.0);
    let closed = close_mask(&fill, width, height, closing_radius);
    let mut artwork = fill_holes(&closed, width, height);
    let largest_component = connected_components(&artwork, width, height)
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    let min_component_area = ((pixel_count as f32 * params.min_component_area_frac) as usize)
        .max((largest_component as f32 * params.min_component_share_of_largest) as usize);
    keep_large_components(&mut artwork, width, height, min_component_area);

    let region_area = artwork.iter().filter(|&&inside| inside).count();
    let region_fraction = region_area as f32 / pixel_count as f32;
    if !(params.min_region_area_frac..=params.max_region_area_frac).contains(&region_fraction) {
        return None;
    }

    let (mut fill_count, mut fill_sum) = (0usize, [0f64; 3]);
    for index in 0..pixel_count {
        if artwork[index] && fill[index] {
            fill_count += 1;
            for channel in 0..3 {
                fill_sum[channel] += lab[index][channel] as f64;
            }
        }
    }
    if (fill_count as f32) < params.min_fill_coverage * region_area as f32 {
        return None;
    }
    let fill_lab = fill_sum.map(|sum| (sum / fill_count as f64) as f32);
    if fill_lab[1].hypot(fill_lab[2]) < params.min_mean_fill_chroma {
        return None;
    }
    let fill_hue_deg = fill_lab[2].atan2(fill_lab[1]).to_degrees().rem_euclid(360.0);
    if !(params.fill_hue_range_deg.0..=params.fill_hue_range_deg.1).contains(&fill_hue_deg) {
        return None;
    }

    let surround = dilate_mask(&artwork, width, height, (longer_side * 0.005).max(2.0));
    let mut surround_chroma: Vec<f32> = (0..pixel_count)
        .filter(|&index| !surround[index])
        .map(|index| chroma[index])
        .collect();
    if surround_chroma.len() < pixel_count / 10 {
        return None;
    }
    let middle = surround_chroma.len() / 2;
    let (_, median_surround_chroma, _) =
        surround_chroma.select_nth_unstable_by(middle, |left, right| left.total_cmp(right));
    if *median_surround_chroma > params.max_surround_chroma {
        return None;
    }

    let label_area = dilate_mask(&artwork, width, height, longer_side * params.label_margin_frac);
    let label_bounds = mask_bounds(&label_area, width, height)?;

    Some(MapRegion {
        width,
        height,
        artwork,
        label_area,
        label_bounds,
        fill_lab,
        fill_chroma_threshold,
    })
}

/// Euclidean dilation: pixels within `radius` px of the mask.
pub(crate) fn dilate_mask(mask: &[bool], width: usize, height: usize, radius: f32) -> Vec<bool> {
    let complement: Vec<bool> = mask.iter().map(|&inside| !inside).collect();
    let distance_to_mask = euclidean_distance_to_background(&complement, width, height);
    (0..mask.len())
        .map(|index| mask[index] || distance_to_mask[index] <= radius)
        .collect()
}

/// Euclidean erosion: mask pixels farther than `radius` px from any non-mask pixel or
/// from the image border (the image is treated as surrounded by background).
pub(crate) fn erode_mask(mask: &[bool], width: usize, height: usize, radius: f32) -> Vec<bool> {
    let (padded_width, padded_height) = (width + 2, height + 2);
    let mut padded = vec![false; padded_width * padded_height];
    for y in 0..height {
        padded[(y + 1) * padded_width + 1..(y + 1) * padded_width + 1 + width]
            .copy_from_slice(&mask[y * width..(y + 1) * width]);
    }
    let distance_inside = euclidean_distance_to_background(&padded, padded_width, padded_height);
    (0..mask.len())
        .map(|index| {
            let (x, y) = (index % width, index / width);
            mask[index] && distance_inside[(y + 1) * padded_width + x + 1] > radius
        })
        .collect()
}

pub(crate) fn close_mask(mask: &[bool], width: usize, height: usize, radius: f32) -> Vec<bool> {
    erode_mask(&dilate_mask(mask, width, height, radius), width, height, radius)
}

/// Set every non-mask pixel that is not 4-connected to the image border.
pub(crate) fn fill_holes(mask: &[bool], width: usize, height: usize) -> Vec<bool> {
    let mut reached = vec![false; mask.len()];
    let mut stack = Vec::new();
    let seed = |index: usize, reached: &mut Vec<bool>, stack: &mut Vec<usize>| {
        if !mask[index] && !reached[index] {
            reached[index] = true;
            stack.push(index);
        }
    };
    for x in 0..width {
        seed(x, &mut reached, &mut stack);
        seed((height - 1) * width + x, &mut reached, &mut stack);
    }
    for y in 0..height {
        seed(y * width, &mut reached, &mut stack);
        seed(y * width + width - 1, &mut reached, &mut stack);
    }
    while let Some(index) = stack.pop() {
        let (x, y) = (index % width, index / width);
        let mut visit = |neighbor: usize| {
            if !mask[neighbor] && !reached[neighbor] {
                reached[neighbor] = true;
                stack.push(neighbor);
            }
        };
        if x > 0 {
            visit(index - 1);
        }
        if x + 1 < width {
            visit(index + 1);
        }
        if y > 0 {
            visit(index - width);
        }
        if y + 1 < height {
            visit(index + width);
        }
    }
    reached.iter().map(|&outside| !outside).collect()
}

/// Remove 8-connected components with fewer than `min_area` pixels.
pub(crate) fn keep_large_components(mask: &mut [bool], width: usize, height: usize, min_area: usize) {
    for component in connected_components(mask, width, height) {
        if component.len() < min_area {
            for index in component {
                mask[index] = false;
            }
        }
    }
}

/// 8-connected components of `mask`, each as a list of pixel indices.
pub(crate) fn connected_components(mask: &[bool], width: usize, height: usize) -> Vec<Vec<usize>> {
    let mut visited = vec![false; mask.len()];
    let mut components = Vec::new();
    let mut stack = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        stack.push(start);
        let mut component = Vec::new();
        while let Some(index) = stack.pop() {
            component.push(index);
            let (x, y) = ((index % width) as i32, (index / width) as i32);
            for offset_y in -1..=1 {
                for offset_x in -1..=1 {
                    let (neighbor_x, neighbor_y) = (x + offset_x, y + offset_y);
                    if neighbor_x < 0 || neighbor_y < 0 || neighbor_x >= width as i32 || neighbor_y >= height as i32 {
                        continue;
                    }
                    let neighbor = neighbor_y as usize * width + neighbor_x as usize;
                    if mask[neighbor] && !visited[neighbor] {
                        visited[neighbor] = true;
                        stack.push(neighbor);
                    }
                }
            }
        }
        components.push(component);
    }
    components
}

fn mask_bounds(mask: &[bool], width: usize, height: usize) -> Option<[usize; 4]> {
    let (mut x_min, mut y_min, mut x_max, mut y_max) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..height {
        for x in 0..width {
            if mask[y * width + x] {
                x_min = x_min.min(x);
                y_min = y_min.min(y);
                x_max = x_max.max(x + 1);
                y_max = y_max.max(y + 1);
            }
        }
    }
    (x_min < x_max && y_min < y_max).then_some([x_min, y_min, x_max, y_max])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Grey board, dark title bar and table, a teal map with a pale path through it.
    fn synthetic_signboard() -> (Vec<u8>, usize, usize) {
        let (width, height) = (240usize, 180usize);
        let mut rgb = vec![0u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                let offset = (y * width + x) * 3;
                let mut color = [130u8, 133, 138];
                if (20..30).contains(&y) && (60..200).contains(&x) && x % 12 < 8 {
                    color = [40, 44, 50];
                }
                if (140..170).contains(&y) && (150..230).contains(&x) && (x % 20 == 0 || y % 6 == 0) {
                    color = [40, 44, 50];
                }
                if (50..130).contains(&y) && (20..140).contains(&x) {
                    color = [105, 165, 150];
                    if (88..93).contains(&y) || (78..83).contains(&x) {
                        color = [165, 160, 155];
                    }
                }
                rgb[offset..offset + 3].copy_from_slice(&color);
            }
        }
        (rgb, width, height)
    }

    #[test]
    fn finds_teal_artwork_and_excludes_title_and_table() {
        let (rgb, width, height) = synthetic_signboard();
        let region = detect_map_region_rgb(&rgb, width, height, &MapRegionParams::default())
            .expect("teal map on a grey board is detected");
        assert!(region.artwork[90 * width + 80], "pale path inside the map belongs to the artwork");
        assert!(region.contains_uv([80.0 / 240.0, 90.0 / 180.0]));
        assert!(!region.contains_uv([100.0 / 240.0, 25.0 / 180.0]), "title banner is outside");
        assert!(!region.contains_uv([190.0 / 240.0, 155.0 / 180.0]), "facility table is outside");
        let [x_min, y_min, x_max, y_max] = region.label_bounds;
        assert!(x_min <= 20 && y_min <= 50 && x_max >= 140 && y_max >= 130);
        assert!(y_min > 30 && x_max < 150);
    }

    #[test]
    fn rejects_full_bleed_and_beige_maps() {
        let (width, height) = (160usize, 120usize);
        let teal = [105u8, 165, 150].repeat(width * height);
        assert!(detect_map_region_rgb(&teal, width, height, &MapRegionParams::default()).is_none());
        let mut beige = [235u8, 222, 190].repeat(width * height);
        for y in 30..90 {
            for x in 30..130 {
                let offset = (y * width + x) * 3;
                beige[offset..offset + 3].copy_from_slice(&[214, 168, 96]);
            }
        }
        assert!(detect_map_region_rgb(&beige, width, height, &MapRegionParams::default()).is_none());
    }
}
