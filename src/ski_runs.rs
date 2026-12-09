//! Ski course maps: runs by level, lifts, course badges.
//!
//! On a ski map the runs are drawn as coloured lines and wide translucent bands, their level
//! given by colour (green beginner, red or blue intermediate, black advanced), lifts as orange
//! dashed lines with lettered station boxes, the area boundary as a red dashed line, and every
//! run carries a filled circle badge with its number in the run's colour. Ridge evidence on such
//! maps picks up the forest texture, the boundary dashes and the badges, so this module replaces
//! it, as `park_paths` does on park signboards:
//!
//! 1. Classify pixels into green, red, orange, blue and dark ink (Lab chroma / hue / lightness).
//! 2. Erode each class by ~1 % of the side: thin lines vanish, compact blobs survive. A compact,
//!    round or square, well-filled blob is a badge: a course badge (its colour is the course's
//!    level) or, in orange, a lift station letter box. Other dark or red blobs are banners and
//!    icon boxes. Badges and banners are cut out of the line masks.
//! 3. Short red pieces are boundary dashes (runs are continuous lines), so they are dropped.
//! 4. Orange dashes are closed into lift lines (kept when long enough).
//! 5. The level colours in use are those of the course badges found: a colour without any badge
//!    (e.g. the blue forest shading of a map whose courses are green / red / black) is not a run.
//!    A map needs `min_course_badges_for_colors` badges for this; with fewer (no badges, or one
//!    stray blob) every colour counts.
//!
//! Panorama maps in the Japanese style (Togakushi) add: course name banners instead of badges,
//! lifts drawn as black dotted lines between white station rings, a magenta management-area band
//! with hatching, four levels by colour (blue 初心者 and green 初級者 beginner, red 中級者
//! intermediate, black 上級者 advanced) and painted forest whose shadows are dark grey:
//!
//! - Magenta ink (hue 300–345°) is the area boundary, never a run; red fringes along it too.
//! - Blue is a beginner colour when the map also has red runs (European and Japanese
//!   conventions: blue below red), an intermediate one otherwise (North American: green, blue,
//!   black).
//! - When the dark pixels are mostly mid-grey texture rather than ink (`dark_ink_limits`), only
//!   ink close to the map's darkest tone counts as black.
//! - Small dark dots in a straight row are a dotted lift line.
//!
//! `run_class` holds the level of every run pixel; `style::classify` takes an edge's level from
//! the majority class along it, and `trace_map_evidence` (`lib.rs`) traces lifts separately so a
//! lift crossing a run is not joined to it.

use crate::map_labels::LabelBox;
use crate::map_region::{close_mask, connected_components, dilate_mask, erode_mask};
use crate::plan::VlmPoi;

/// Level of a run pixel in `SkiRuns::run_class`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SkiLevel {
    None = 0,
    Beginner = 1,
    Intermediate = 2,
    Advanced = 3,
}

impl SkiLevel {
    pub fn from_code(code: u8) -> Self {
        match code {
            1 => SkiLevel::Beginner,
            2 => SkiLevel::Intermediate,
            3 => SkiLevel::Advanced,
            _ => SkiLevel::None,
        }
    }

    /// Wire `difficulty` (`beginner` / `intermediate` / `expert`, as `graph::routing::difficulty_rank`).
    pub fn wire_difficulty(self) -> &'static str {
        match self {
            SkiLevel::Beginner | SkiLevel::None => "beginner",
            SkiLevel::Intermediate => "intermediate",
            SkiLevel::Advanced => "expert",
        }
    }

    /// Human word for names and messages.
    pub fn describe(self) -> &'static str {
        match self {
            SkiLevel::Beginner => "beginner",
            SkiLevel::Intermediate => "intermediate",
            SkiLevel::Advanced => "advanced",
            SkiLevel::None => "unknown level",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InkClass {
    Green,
    Red,
    Orange,
    Blue,
    Dark,
    /// Area boundary band (never a run, never a blob pass).
    Magenta,
}

const INK_CLASSES: [InkClass; 5] = [InkClass::Green, InkClass::Red, InkClass::Orange, InkClass::Blue, InkClass::Dark];

impl InkClass {
    fn level(self) -> SkiLevel {
        match self {
            InkClass::Green => SkiLevel::Beginner,
            InkClass::Red | InkClass::Blue => SkiLevel::Intermediate,
            InkClass::Dark => SkiLevel::Advanced,
            InkClass::Orange | InkClass::Magenta => SkiLevel::None,
        }
    }
}

/// What a badge marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkiBadgeKind {
    /// A course number circle; its colour is the course's level.
    Course(SkiLevel),
    /// A lift station letter box.
    LiftStation,
}

#[derive(Clone, Debug)]
pub struct SkiBadge {
    pub kind: SkiBadgeKind,
    /// `[x_min, y_min, x_max, y_max]`, max exclusive, in work-image pixels.
    pub bounds: [usize; 4],
}

impl SkiBadge {
    pub fn center(&self) -> [f32; 2] {
        [
            (self.bounds[0] + self.bounds[2]) as f32 * 0.5,
            (self.bounds[1] + self.bounds[3]) as f32 * 0.5,
        ]
    }
}

#[derive(Clone, Debug)]
pub struct SkiRunParams {
    /// Minimum chroma and hue range (degrees) of green run ink. Chroma floors are low because
    /// JPEG chroma subsampling halves the chroma of 1–2 px lines (red runs: C ≈ 45 → 21 after
    /// one re-encode) while their hue holds; size and shape filters reject the noise.
    pub green_min_chroma: f32,
    pub green_hue: [f32; 2],
    /// Red run ink: chroma, lightness ceiling; hue below `red_hue_max` or above `red_hue_min_wrap`.
    pub red_min_chroma: f32,
    pub red_max_lightness: f32,
    pub red_hue_max: f32,
    pub red_hue_min_wrap: f32,
    /// Orange (lift) ink: lift dashes are pale (chroma ~10–50), hence the low chroma floor and
    /// the lightness floor that keeps brown text and shading out.
    pub orange_min_chroma: f32,
    pub orange_min_lightness: f32,
    pub orange_hue: [f32; 2],
    pub blue_min_chroma: f32,
    pub blue_hue: [f32; 2],
    pub blue_lightness: [f32; 2],
    /// Dark (black run) ink: lightness ceiling and chroma ceiling.
    pub dark_max_lightness: f32,
    pub dark_max_chroma: f32,
    /// Very dark ink may carry more chroma: black lines drawn on coloured bands pick up the
    /// band's colour under JPEG chroma subsampling (L ≈ 24, C ≈ 23 on a blue band).
    pub deep_dark_max_lightness: f32,
    pub deep_dark_max_chroma: f32,
    /// Erosion radius separating blobs (badges, bands, banners) from lines, × longer side.
    pub blob_radius_frac: f32,
    /// Badge outer size range, × longer side, and its largest side ratio / smallest fill.
    pub badge_min_span_frac: f32,
    pub badge_max_span_frac: f32,
    pub badge_max_aspect: f32,
    pub badge_min_fill: f32,
    /// Badges are kept within this range × the median badge span (one print size per map).
    pub badge_min_size_ratio: f32,
    pub badge_max_size_ratio: f32,
    /// Holes up to this size (× longer side, squared) are filled first (digits inside badges).
    pub hole_max_span_frac: f32,
    /// Red pieces shorter than this (× longer side) are boundary dashes.
    pub dash_max_span_frac: f32,
    /// Run pieces shorter than this (× longer side) are dropped.
    pub min_run_span_frac: f32,
    /// Dash gaps of lift lines closed up to this radius, × longer side.
    pub lift_close_frac: f32,
    /// Lifts shorter than this, × longer side, are dropped.
    pub min_lift_span_frac: f32,
    /// Lifts are straight: RMS distance from the fitted line at most this × their length
    /// (and at least 1.5 px).
    pub lift_max_deviation_frac: f32,
    /// Collinear lift pieces (cut where the lift crosses runs) are joined across gaps up to
    /// this × longer side when their directions differ by at most `lift_join_max_angle_deg`
    /// and each piece's near end lies within `lift_join_max_offset_px` of the other's line.
    pub lift_join_gap_frac: f32,
    pub lift_join_max_angle_deg: f32,
    pub lift_join_max_offset_px: f32,
    /// A curved orange stroke at least this vivid is a red run drawn over a green band, when it
    /// is no thicker on average than `blended_run_max_thickness_frac` × longer side (at least
    /// 4 px): thicker orange strokes are name banners (restaurants, lodges).
    pub blended_run_min_chroma: f32,
    pub blended_run_max_thickness_frac: f32,
    /// Gaps in a run where a lift or label crosses it, closed up to this radius × longer side.
    pub run_gap_close_frac: f32,
    /// Magenta (area boundary band) ink: chroma floor and hue range. Only magenta surviving an
    /// erosion by `magenta_band_core_frac` × longer side (a band, not a line's fringe) counts.
    pub magenta_min_chroma: f32,
    pub magenta_hue: [f32; 2],
    pub magenta_band_core_frac: f32,
    /// Badge colours restrict the run colours only when at least this many course badges exist.
    pub min_course_badges_for_colors: usize,
    /// Red run pixels (× image pixels) above which red runs are present, making blue a beginner
    /// colour.
    pub red_runs_min_fraction: f32,
    /// Mid-grey texture test of `dark_ink_limits`: when the mean density of low-chroma pixels per
    /// 5-L bin over L 25–40 exceeds this × the densest ink bin below L 25, the dark limit drops
    /// to `strict_dark_margin` above that ink bin (chroma `strict_dark_max_chroma`).
    pub dark_texture_ratio: f32,
    /// …and when that texture density is at least this × the emptiest bin between the ink and L 25.
    pub dark_texture_rise: f32,
    pub strict_dark_margin: f32,
    pub strict_dark_max_chroma: f32,
    /// Lift dots: dark pieces no longer than this (× longer side); dots within `dot_join_frac`
    /// × longer side of each other form one row.
    pub dot_max_span_frac: f32,
    pub dot_join_frac: f32,
    /// Pictogram squares: size range (× longer side), largest side ratio, smallest fill (a red
    /// cross: `icon_cross_min_fill`).
    pub icon_min_span_frac: f32,
    pub icon_max_span_frac: f32,
    pub icon_max_aspect: f32,
    pub icon_min_fill: f32,
    pub icon_cross_min_fill: f32,
    /// A dotted lift row has at least this many dots within `dot_line_tolerance_frac` × longer
    /// side of its line.
    pub min_lift_dots: usize,
    pub dot_line_tolerance_frac: f32,
}

impl Default for SkiRunParams {
    fn default() -> Self {
        Self {
            green_min_chroma: 18.0,
            green_hue: [95.0, 150.0],
            red_min_chroma: 15.0,
            red_max_lightness: 75.0,
            red_hue_max: 45.0,
            red_hue_min_wrap: 345.0,
            orange_min_chroma: 9.0,
            orange_min_lightness: 55.0,
            orange_hue: [45.0, 85.0],
            blue_min_chroma: 45.0,
            blue_hue: [250.0, 300.0],
            blue_lightness: [35.0, 75.0],
            dark_max_lightness: 40.0,
            dark_max_chroma: 22.0,
            deep_dark_max_lightness: 30.0,
            deep_dark_max_chroma: 30.0,
            blob_radius_frac: 0.010,
            badge_min_span_frac: 0.022,
            badge_max_span_frac: 0.075,
            badge_max_aspect: 1.3,
            badge_min_fill: 0.55,
            badge_min_size_ratio: 0.75,
            badge_max_size_ratio: 1.33,
            hole_max_span_frac: 0.03,
            dash_max_span_frac: 0.035,
            min_run_span_frac: 0.03,
            lift_close_frac: 0.009,
            min_lift_span_frac: 0.06,
            lift_max_deviation_frac: 0.025,
            lift_join_gap_frac: 0.15,
            lift_join_max_angle_deg: 6.0,
            lift_join_max_offset_px: 3.0,
            blended_run_min_chroma: 40.0,
            blended_run_max_thickness_frac: 0.008,
            run_gap_close_frac: 0.004,
            magenta_min_chroma: 20.0,
            magenta_hue: [300.0, 345.0],
            magenta_band_core_frac: 0.0016,
            min_course_badges_for_colors: 3,
            red_runs_min_fraction: 0.0005,
            dark_texture_ratio: 0.25,
            dark_texture_rise: 2.0,
            strict_dark_margin: 7.5,
            strict_dark_max_chroma: 10.0,
            dot_max_span_frac: 0.006,
            dot_join_frac: 0.0045,
            min_lift_dots: 5,
            icon_min_span_frac: 0.011,
            icon_max_span_frac: 0.026,
            icon_max_aspect: 1.25,
            icon_min_fill: 0.8,
            icon_cross_min_fill: 0.45,
            dot_line_tolerance_frac: 0.0025,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkiRuns {
    /// Run strokes (lines and bands) of every level in use.
    pub run_mask: Vec<bool>,
    /// `SkiLevel` code per pixel (0 outside runs).
    pub run_class: Vec<u8>,
    /// Lift lines (dashes closed).
    pub lift_mask: Vec<bool>,
    /// Badges, banners and icon boxes: never paths.
    pub label_mask: Vec<bool>,
    /// Red boundary dashes.
    pub boundary_mask: Vec<bool>,
    pub badges: Vec<SkiBadge>,
    /// Pictogram squares (WC, restaurant, first aid, parking, information, lift…): facility
    /// POIs once the VLM names them.
    pub icons: Vec<SkiIcon>,
}

/// A pictogram: a small filled square of one ink colour (or a red cross), glyph inside.
#[derive(Clone, Debug)]
pub struct SkiIcon {
    /// `[x_min, y_min, x_max, y_max]`, max exclusive, in work-image pixels.
    pub bounds: [usize; 4],
}

impl SkiIcon {
    pub fn center(&self) -> [f32; 2] {
        [(self.bounds[0] + self.bounds[2]) as f32 * 0.5, (self.bounds[1] + self.bounds[3]) as f32 * 0.5]
    }

    fn span(&self) -> f32 {
        span_of(self.bounds) as f32
    }

    /// The icon as a label box for `map_labels::build_label_strips`.
    pub fn label_box(&self) -> LabelBox {
        LabelBox {
            x_min: self.bounds[0] as u32,
            y_min: self.bounds[1] as u32,
            x_max: self.bounds[2] as u32,
            y_max: self.bounds[3] as u32,
            glyph_pixels: (self.bounds[2] - self.bounds[0]) * (self.bounds[3] - self.bounds[1]),
        }
    }
}

/// Pictograms: per ink class, glyph holes filled, the components of square shape and icon size
/// that are well filled (a red cross, the first-aid sign, fills less). Badges are not icons.
fn detect_icons(classes: &[Option<InkClass>], badges: &[SkiBadge], width: usize, height: usize, params: &SkiRunParams) -> Vec<SkiIcon> {
    let longer_side = width.max(height) as f32;
    let span_range = (longer_side * params.icon_min_span_frac).max(6.0)..=(longer_side * params.icon_max_span_frac);
    let hole_max_area = (*span_range.end() * *span_range.end()) as usize;
    let mut icons: Vec<SkiIcon> = Vec::new();
    for ink_class in [InkClass::Red, InkClass::Orange, InkClass::Blue, InkClass::Green, InkClass::Dark, InkClass::Magenta] {
        let mask: Vec<bool> = classes.iter().map(|&class| class == Some(ink_class)).collect();
        let filled = fill_small_holes(&mask, width, height, hole_max_area);
        for component in connected_components(&filled, width, height) {
            let bounds = component_bounds(&component, width);
            let (box_width, box_height) = ((bounds[2] - bounds[0]) as f32, (bounds[3] - bounds[1]) as f32);
            if !span_range.contains(&box_width.max(box_height)) || box_width.max(box_height) / box_width.min(box_height).max(1.0) > params.icon_max_aspect {
                continue;
            }
            let fill = component.len() as f32 / (box_width * box_height).max(1.0);
            let min_fill = if ink_class == InkClass::Red { params.icon_cross_min_fill } else { params.icon_min_fill };
            if fill < min_fill {
                continue;
            }
            let icon = SkiIcon { bounds };
            let center = icon.center();
            let on_badge = badges.iter().any(|badge| {
                let badge_center = badge.center();
                (center[0] - badge_center[0]).hypot(center[1] - badge_center[1]) <= badge.span() * 0.6
            });
            let duplicate = icons.iter().any(|other| {
                let other_center = other.center();
                (center[0] - other_center[0]).hypot(center[1] - other_center[1]) <= other.span() * 0.5
            });
            if !on_badge && !duplicate {
                icons.push(icon);
            }
        }
    }
    icons.sort_by_key(|icon| (icon.bounds[1], icon.bounds[0]));
    icons
}

fn lab_chroma(color: [f32; 3]) -> f32 {
    color[1].hypot(color[2])
}

fn lab_hue(color: [f32; 3]) -> f32 {
    let hue = color[2].atan2(color[1]).to_degrees();
    if hue < 0.0 { hue + 360.0 } else { hue }
}

/// Lightness and chroma ceilings of black ink: `[max_lightness, max_chroma, deep_max_lightness,
/// deep_max_chroma]`.
type DarkLimits = [f32; 4];

/// The black-ink limits for this map. Printed black ink is the darkest low-chroma tone; painted
/// forest and shadows add mid-grey texture. When that texture (L 25–40) is dense compared with
/// the ink peak (below L 25) and rises again after a valley above it, only ink within `strict_dark_margin` of the peak bin counts, so
/// the forest is not traced as black runs. Otherwise (line-art maps, JPEG fringes of thin black
/// lines) the default limits apply.
fn dark_ink_limits(lab: &[[f32; 3]], outside: &[bool], params: &SkiRunParams) -> DarkLimits {
    const BIN_WIDTH: f32 = 5.0;
    let mut bins = [0usize; 8];
    for (index, color) in lab.iter().enumerate() {
        if outside[index] || lab_chroma(*color) >= params.dark_max_chroma || color[0] >= 40.0 {
            continue;
        }
        bins[((color[0].max(0.0) / BIN_WIDTH) as usize).min(7)] += 1;
    }
    let defaults = [params.dark_max_lightness, params.dark_max_chroma, params.deep_dark_max_lightness, params.deep_dark_max_chroma];
    let (ink_bin, ink_count) = bins[..5].iter().copied().enumerate().max_by_key(|(_, count)| *count).unwrap_or((0, 0));
    if ink_count == 0 {
        return defaults;
    }
    let texture_mean = bins[5..8].iter().sum::<usize>() as f32 / 3.0;
    // Painted texture rises again after a valley above the ink; JPEG fringes and anti-aliasing
    // of line art stay flat.
    let valley = bins[ink_bin + 1..5].iter().copied().min();
    let texture_rises = valley.is_some_and(|valley| texture_mean >= params.dark_texture_rise * valley.max(1) as f32);
    if texture_mean <= params.dark_texture_ratio * ink_count as f32 || !texture_rises {
        return defaults;
    }
    let strict_lightness = (ink_bin as f32 + 1.0) * BIN_WIDTH + params.strict_dark_margin;
    [strict_lightness, params.strict_dark_max_chroma, strict_lightness, params.strict_dark_max_chroma]
}

fn classify_ink(color: [f32; 3], params: &SkiRunParams, dark_limits: &DarkLimits) -> Option<InkClass> {
    let (lightness, chroma, hue) = (color[0], lab_chroma(color), lab_hue(color));
    let in_range = |range: [f32; 2]| (range[0]..range[1]).contains(&hue);
    if chroma >= params.green_min_chroma && in_range(params.green_hue) {
        return Some(InkClass::Green);
    }
    if chroma >= params.magenta_min_chroma && in_range(params.magenta_hue) {
        return Some(InkClass::Magenta);
    }
    if chroma >= params.red_min_chroma
        && lightness < params.red_max_lightness
        && (hue < params.red_hue_max || hue >= params.red_hue_min_wrap)
    {
        return Some(InkClass::Red);
    }
    if chroma >= params.orange_min_chroma && lightness >= params.orange_min_lightness && in_range(params.orange_hue) {
        return Some(InkClass::Orange);
    }
    if chroma >= params.blue_min_chroma
        && in_range(params.blue_hue)
        && (params.blue_lightness[0]..params.blue_lightness[1]).contains(&lightness)
    {
        return Some(InkClass::Blue);
    }
    let is_dark = lightness < dark_limits[0] && chroma < dark_limits[1];
    let is_deep_dark = lightness < dark_limits[2] && chroma < dark_limits[3];
    if is_dark || is_deep_dark {
        return Some(InkClass::Dark);
    }
    None
}

fn component_bounds(pixels: &[usize], width: usize) -> [usize; 4] {
    let mut bounds = [usize::MAX, usize::MAX, 0, 0];
    for &index in pixels {
        let (x, y) = (index % width, index / width);
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x + 1);
        bounds[3] = bounds[3].max(y + 1);
    }
    bounds
}

fn span_of(bounds: [usize; 4]) -> usize {
    (bounds[2] - bounds[0]).max(bounds[3] - bounds[1])
}

/// A straight lift piece: its end points along the principal axis.
#[derive(Clone, Copy, Debug)]
struct LiftSegment {
    start: [f32; 2],
    end: [f32; 2],
}

impl LiftSegment {
    fn direction(&self) -> [f32; 2] {
        let (delta_x, delta_y) = (self.end[0] - self.start[0], self.end[1] - self.start[1]);
        let length = delta_x.hypot(delta_y).max(1e-6);
        [delta_x / length, delta_y / length]
    }

    /// Distance of `point` from this segment's infinite line.
    fn line_offset(&self, point: [f32; 2]) -> f32 {
        let direction = self.direction();
        ((point[0] - self.start[0]) * -direction[1] + (point[1] - self.start[1]) * direction[0]).abs()
    }
}

/// Draw a 3 px wide straight line into `mask`.
fn draw_thick_line(mask: &mut [bool], width: usize, height: usize, from: [f32; 2], to: [f32; 2]) {
    let length = (to[0] - from[0]).hypot(to[1] - from[1]);
    let steps = length.ceil().max(1.0) as usize;
    for step in 0..=steps {
        let fraction = step as f32 / steps as f32;
        let (x, y) = (from[0] + (to[0] - from[0]) * fraction, from[1] + (to[1] - from[1]) * fraction);
        for offset_y in -1..=1 {
            for offset_x in -1..=1 {
                let (pixel_x, pixel_y) = (x.round() as i64 + offset_x, y.round() as i64 + offset_y);
                if pixel_x >= 0 && pixel_y >= 0 && pixel_x < width as i64 && pixel_y < height as i64 {
                    mask[pixel_y as usize * width + pixel_x as usize] = true;
                }
            }
        }
    }
}

/// Join collinear lift pieces across the gaps where runs or labels cut them.
fn join_collinear_lifts(segments: &[LiftSegment], lift_mask: &mut [bool], width: usize, height: usize, max_gap: f32, params: &SkiRunParams) {
    let cos_max_angle = params.lift_join_max_angle_deg.to_radians().cos();
    for (first_index, first) in segments.iter().enumerate() {
        for second in &segments[first_index + 1..] {
            let (first_direction, second_direction) = (first.direction(), second.direction());
            let alignment = (first_direction[0] * second_direction[0] + first_direction[1] * second_direction[1]).abs();
            if alignment < cos_max_angle {
                continue;
            }
            // Nearest pair of end points.
            let mut nearest = (f32::MAX, first.start, second.start);
            for first_end in [first.start, first.end] {
                for second_end in [second.start, second.end] {
                    let gap = (first_end[0] - second_end[0]).hypot(first_end[1] - second_end[1]);
                    if gap < nearest.0 {
                        nearest = (gap, first_end, second_end);
                    }
                }
            }
            let (gap, first_end, second_end) = nearest;
            if gap > max_gap
                || first.line_offset(second_end) > params.lift_join_max_offset_px
                || second.line_offset(first_end) > params.lift_join_max_offset_px
            {
                continue;
            }
            draw_thick_line(lift_mask, width, height, first_end, second_end);
        }
    }
}

/// Length along the principal axis and RMS distance from it, for a straightness test.
fn principal_axis_fit(pixels: &[usize], width: usize) -> (f32, f32) {
    let (length, deviation, _) = principal_axis_segment(pixels, width);
    (length, deviation)
}

/// Principal-axis fit: length, RMS distance from the axis, and the end points on it.
fn principal_axis_segment(pixels: &[usize], width: usize) -> (f32, f32, LiftSegment) {
    let count = pixels.len().max(1) as f32;
    let (mut mean_x, mut mean_y) = (0.0f32, 0.0f32);
    for &index in pixels {
        mean_x += (index % width) as f32;
        mean_y += (index / width) as f32;
    }
    mean_x /= count;
    mean_y /= count;
    let (mut xx, mut yy, mut xy) = (0.0f32, 0.0f32, 0.0f32);
    for &index in pixels {
        let (delta_x, delta_y) = ((index % width) as f32 - mean_x, (index / width) as f32 - mean_y);
        xx += delta_x * delta_x;
        yy += delta_y * delta_y;
        xy += delta_x * delta_y;
    }
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    let (axis_x, axis_y) = (angle.cos(), angle.sin());
    let (mut along_min, mut along_max, mut squared_off) = (f32::MAX, f32::MIN, 0.0f32);
    for &index in pixels {
        let (delta_x, delta_y) = ((index % width) as f32 - mean_x, (index / width) as f32 - mean_y);
        let along = delta_x * axis_x + delta_y * axis_y;
        let across = -delta_x * axis_y + delta_y * axis_x;
        along_min = along_min.min(along);
        along_max = along_max.max(along);
        squared_off += across * across;
    }
    let segment = LiftSegment {
        start: [mean_x + axis_x * along_min, mean_y + axis_y * along_min],
        end: [mean_x + axis_x * along_max, mean_y + axis_y * along_max],
    };
    // Length in pixels covered (end pixels included), not centre-to-centre distance.
    ((along_max - along_min).max(0.0) + 1.0, (squared_off / count).sqrt(), segment)
}

/// Fill background holes no larger than `max_area` (glyphs inside badges and boxes); large
/// enclosed areas (a run looping round a forest) stay open.
fn fill_small_holes(mask: &[bool], width: usize, height: usize, max_area: usize) -> Vec<bool> {
    let background: Vec<bool> = mask.iter().map(|&set| !set).collect();
    let mut filled = mask.to_vec();
    for hole in connected_components(&background, width, height) {
        if hole.len() > max_area {
            continue;
        }
        let bounds = component_bounds(&hole, width);
        if bounds[0] == 0 || bounds[1] == 0 || bounds[2] == width || bounds[3] == height {
            continue;
        }
        for index in hole {
            filled[index] = true;
        }
    }
    filled
}

/// Fill holes up to `max_area` inside the run mask; each takes the most common level among
/// the run pixels bordering it.
fn fill_run_holes(run_mask: &mut [bool], run_class: &mut [u8], width: usize, height: usize, max_area: usize) {
    let background: Vec<bool> = run_mask.iter().map(|&set| !set).collect();
    for hole in connected_components(&background, width, height) {
        if hole.len() > max_area {
            continue;
        }
        let bounds = component_bounds(&hole, width);
        if bounds[0] == 0 || bounds[1] == 0 || bounds[2] == width || bounds[3] == height {
            continue;
        }
        let mut level_counts = [0usize; 4];
        for &index in &hole {
            let (x, y) = (index % width, index / width);
            for neighbor in [index - 1, index + 1, index - width, index + width] {
                if (neighbor % width).abs_diff(x) <= 1 && (neighbor / width).abs_diff(y) <= 1 && run_mask[neighbor] {
                    level_counts[run_class[neighbor] as usize] += 1;
                }
            }
        }
        let level = (1..4).max_by_key(|&level| level_counts[level]).unwrap_or(1) as u8;
        for index in hole {
            run_mask[index] = true;
            run_class[index] = level;
        }
    }
}

/// Line through dot centres with outliers trimmed one at a time (the farthest, while beyond
/// `tolerance`): the segment between the extreme inliers and the inlier flags, or `None` when
/// fewer than `min_dots` remain.
fn fit_dot_line(centers: &[[f32; 2]], tolerance: f32, min_dots: usize) -> Option<(LiftSegment, Vec<bool>)> {
    let mut inliers = vec![true; centers.len()];
    loop {
        let members: Vec<[f32; 2]> = centers.iter().zip(&inliers).filter(|(_, inside)| **inside).map(|(center, _)| *center).collect();
        if members.len() < min_dots {
            return None;
        }
        let count = members.len() as f32;
        let mean = [members.iter().map(|center| center[0]).sum::<f32>() / count, members.iter().map(|center| center[1]).sum::<f32>() / count];
        let (mut xx, mut yy, mut xy) = (0.0f32, 0.0f32, 0.0f32);
        for center in &members {
            let (delta_x, delta_y) = (center[0] - mean[0], center[1] - mean[1]);
            xx += delta_x * delta_x;
            yy += delta_y * delta_y;
            xy += delta_x * delta_y;
        }
        let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
        let axis = [angle.cos(), angle.sin()];
        let offset = |center: &[f32; 2]| (-(center[0] - mean[0]) * axis[1] + (center[1] - mean[1]) * axis[0]).abs();
        let farthest = (0..centers.len())
            .filter(|&position| inliers[position])
            .max_by(|&first, &second| offset(&centers[first]).total_cmp(&offset(&centers[second])))?;
        if offset(&centers[farthest]) > tolerance {
            inliers[farthest] = false;
            continue;
        }
        let along = |center: &[f32; 2]| (center[0] - mean[0]) * axis[0] + (center[1] - mean[1]) * axis[1];
        let (low, high) = members.iter().fold((f32::MAX, f32::MIN), |(low, high), center| (low.min(along(center)), high.max(along(center))));
        let segment = LiftSegment {
            start: [mean[0] + axis[0] * low, mean[1] + axis[1] * low],
            end: [mean[0] + axis[0] * high, mean[1] + axis[1] * high],
        };
        return Some((segment, inliers));
    }
}

/// True when at least 70 % of the dots have about the median size (½–2×) and at least 70 % of
/// the gaps between neighbours along the line about the median gap (0.6–1.6×).
fn is_regular_dot_row(dots: &[([f32; 2], usize)], segment: &LiftSegment) -> bool {
    let fraction_near = |values: &[f32], low: f32, high: f32| {
        let mut sorted = values.to_vec();
        sorted.sort_by(f32::total_cmp);
        let median = sorted[sorted.len() / 2];
        values.iter().filter(|&&value| value >= low * median && value <= high * median).count() as f32 / values.len() as f32
    };
    let sizes: Vec<f32> = dots.iter().map(|(_, size)| *size as f32).collect();
    let direction = segment.direction();
    let mut positions: Vec<f32> = dots
        .iter()
        .map(|(center, _)| (center[0] - segment.start[0]) * direction[0] + (center[1] - segment.start[1]) * direction[1])
        .collect();
    positions.sort_by(f32::total_cmp);
    let gaps: Vec<f32> = positions.windows(2).map(|pair| pair[1] - pair[0]).collect();
    !gaps.is_empty() && fraction_near(&sizes, 0.5, 2.0) >= 0.7 && fraction_near(&gaps, 0.6, 1.6) >= 0.7
}

/// Dotted lift lines: dark pieces no longer than a dot, grouped into rows of nearby dots; a
/// straight row of enough dots is drawn as its fitted segment, and collinear rows cut by stations
/// and labels are joined. The dots of accepted rows are removed from `dark_lines`.
fn extract_dotted_lifts(
    dark_lines: &mut [bool],
    lift_mask: &mut [bool],
    label_mask: &[bool],
    width: usize,
    height: usize,
    params: &SkiRunParams,
) {
    let pixel_count = width * height;
    let longer_side = width.max(height) as f32;
    let dot_max_span = (longer_side * params.dot_max_span_frac).max(3.0) as usize;
    let mut dots = vec![false; pixel_count];
    let mut dot_id = vec![u32::MAX; pixel_count];
    let mut dot_count = 0u32;
    for component in connected_components(dark_lines, width, height) {
        if component.len() >= 2 && span_of(component_bounds(&component, width)) <= dot_max_span {
            for index in component {
                dots[index] = true;
                dot_id[index] = dot_count;
            }
            dot_count += 1;
        }
    }
    // Dilation alone groups a row: a Euclidean closing breaks the neck between dots spaced
    // about twice their gap.
    let rows = dilate_mask(&dots, width, height, (longer_side * params.dot_join_frac).max(2.0));
    let piece_min_span = (longer_side * params.min_run_span_frac).max(6.0);
    let inlier_tolerance = (longer_side * params.dot_line_tolerance_frac).max(1.5);
    let mut dot_centers = vec![[0.0f32; 2]; dot_count as usize];
    let mut dot_sizes = vec![0usize; dot_count as usize];
    for index in 0..pixel_count {
        if dot_id[index] != u32::MAX {
            let dot = dot_id[index] as usize;
            dot_centers[dot][0] += (index % width) as f32;
            dot_centers[dot][1] += (index / width) as f32;
            dot_sizes[dot] += 1;
        }
    }
    for (center, &size) in dot_centers.iter_mut().zip(&dot_sizes) {
        center[0] /= size.max(1) as f32;
        center[1] /= size.max(1) as f32;
    }
    let mut segments = Vec::new();
    let mut pieces = vec![false; pixel_count];
    let mut lift_dot_ids: Vec<u32> = Vec::new();
    for row in connected_components(&rows, width, height) {
        let mut row_dots: Vec<u32> = row.iter().filter(|&&index| dots[index]).map(|&index| dot_id[index]).collect();
        row_dots.sort_unstable();
        row_dots.dedup();
        let mut remaining: Vec<([f32; 2], usize, u32)> =
            row_dots.iter().map(|&dot| (dot_centers[dot as usize], dot_sizes[dot as usize], dot)).collect();
        // Glyphs of the lift's name label and other small marks share the row: take out straight
        // runs of dots one at a time, trimming outliers.
        while remaining.len() >= params.min_lift_dots {
            let centers: Vec<[f32; 2]> = remaining.iter().map(|(center, _, _)| *center).collect();
            let Some((segment, inliers)) = fit_dot_line(&centers, inlier_tolerance, params.min_lift_dots) else {
                break;
            };
            let length = (segment.end[0] - segment.start[0]).hypot(segment.end[1] - segment.start[1]);
            let members: Vec<([f32; 2], usize)> =
                remaining.iter().zip(&inliers).filter(|(_, inside)| **inside).map(|(dot, _)| (dot.0, dot.1)).collect();
            // A name label's glyphs line up too, but unevenly: lift dots share one size and spacing.
            if length >= piece_min_span && is_regular_dot_row(&members, &segment) {
                segments.push(segment);
                draw_thick_line(&mut pieces, width, height, segment.start, segment.end);
                for (dot, _) in remaining.iter().zip(&inliers).filter(|(_, inside)| **inside) {
                    lift_dot_ids.push(dot.2);
                }
            }
            remaining = remaining.into_iter().zip(&inliers).filter(|(_, inside)| !**inside).map(|(dot, _)| dot).collect();
        }
    }
    // Only dots of accepted lift rows leave the black ink: short pieces of a thin black run
    // broken by subsampling stay run evidence.
    lift_dot_ids.sort_unstable();
    for index in 0..pixel_count {
        if dot_id[index] != u32::MAX && lift_dot_ids.binary_search(&dot_id[index]).is_ok() {
            dark_lines[index] = false;
        }
    }
    join_collinear_lifts(&segments, &mut pieces, width, height, longer_side * params.lift_join_gap_frac, params);
    let min_lift_span = longer_side * params.min_lift_span_frac;
    for component in connected_components(&pieces, width, height) {
        if principal_axis_fit(&component, width).0 >= min_lift_span {
            for index in component {
                if !label_mask[index] {
                    lift_mask[index] = true;
                }
            }
        }
    }
}

/// Classify, separate blobs from lines, and assemble runs, lifts and badges (see module docs).
pub fn extract_ski_runs(lab: &[[f32; 3]], outside: &[bool], width: usize, height: usize, params: &SkiRunParams) -> SkiRuns {
    let pixel_count = width * height;
    let longer_side = width.max(height) as f32;
    let dark_limits = dark_ink_limits(lab, outside, params);
    let mut classes: Vec<Option<InkClass>> = (0..pixel_count)
        .map(|index| if outside[index] { None } else { classify_ink(lab[index], params, &dark_limits) })
        .collect();
    // The boundary is a thick magenta band. Thin magenta is the anti-aliased edge of a red line
    // over bluish snow (red and blue blend to magenta): it joins the red line next to it, or is
    // left unclassified.
    let magenta_pixels: Vec<bool> = classes.iter().map(|&class| class == Some(InkClass::Magenta)).collect();
    let band_radius = (longer_side * params.magenta_band_core_frac).max(1.5);
    let magenta_band = dilate_mask(&erode_mask(&magenta_pixels, width, height, band_radius), width, height, band_radius + 1.5);
    let red_pixels: Vec<bool> = classes.iter().map(|&class| class == Some(InkClass::Red)).collect();
    let near_red = dilate_mask(&red_pixels, width, height, 1.5);
    let mut magenta_mask = vec![false; pixel_count];
    for index in 0..pixel_count {
        if !magenta_pixels[index] {
            continue;
        }
        if magenta_band[index] {
            magenta_mask[index] = true;
        } else {
            classes[index] = near_red[index].then_some(InkClass::Red);
        }
    }
    let near_magenta = dilate_mask(&magenta_mask, width, height, 2.5);

    let blob_radius = (longer_side * params.blob_radius_frac).max(2.0);
    let hole_max_span = longer_side * params.hole_max_span_frac;
    let hole_max_area = (hole_max_span * hole_max_span) as usize;
    let badge_span_range = (longer_side * params.badge_min_span_frac)..=(longer_side * params.badge_max_span_frac);

    let mut label_mask = vec![false; pixel_count];
    // Compact blobs of badge shape, with their ink class.
    let mut badge_candidates: Vec<(SkiBadge, InkClass)> = Vec::new();
    // Line pixels per class after badges and banners are cut out.
    let mut class_lines: Vec<(InkClass, Vec<bool>)> = Vec::new();

    for ink_class in INK_CLASSES {
        let class_mask: Vec<bool> = classes.iter().map(|&class| class == Some(ink_class)).collect();
        let filled = fill_small_holes(&class_mask, width, height, hole_max_area);
        let cores = erode_mask(&filled, width, height, blob_radius);
        let mut blob_mask = vec![false; pixel_count];
        for core in connected_components(&cores, width, height) {
            let core_bounds = component_bounds(&core, width);
            let core_width = (core_bounds[2] - core_bounds[0]) as f32;
            let core_height = (core_bounds[3] - core_bounds[1]) as f32;
            let outer_width = core_width + 2.0 * blob_radius;
            let outer_height = core_height + 2.0 * blob_radius;
            let aspect = outer_width.max(outer_height) / outer_width.min(outer_height).max(1.0);
            let fill = core.len() as f32 / (core_width * core_height).max(1.0);
            let is_badge = badge_span_range.contains(&outer_width.max(outer_height))
                && aspect <= params.badge_max_aspect
                && fill >= params.badge_min_fill;
            let is_band = matches!(ink_class, InkClass::Green | InkClass::Blue) && !is_badge;
            if is_band {
                continue;
            }
            let mut core_mask = vec![false; pixel_count];
            for &index in &core {
                core_mask[index] = true;
            }
            let reach = dilate_mask(&core_mask, width, height, blob_radius + 1.5);
            let mut blob_bounds = [usize::MAX, usize::MAX, 0, 0];
            for index in 0..pixel_count {
                if reach[index] && filled[index] {
                    blob_mask[index] = true;
                    let (x, y) = (index % width, index / width);
                    blob_bounds[0] = blob_bounds[0].min(x);
                    blob_bounds[1] = blob_bounds[1].min(y);
                    blob_bounds[2] = blob_bounds[2].max(x + 1);
                    blob_bounds[3] = blob_bounds[3].max(y + 1);
                }
            }
            if is_badge {
                let kind = match ink_class {
                    InkClass::Orange => SkiBadgeKind::LiftStation,
                    other => SkiBadgeKind::Course(other.level()),
                };
                badge_candidates.push((SkiBadge { kind, bounds: blob_bounds }, ink_class));
            }
        }
        // Badges, banners and boxes (a little halo for anti-aliasing) are labels, not lines.
        let blob_halo = dilate_mask(&blob_mask, width, height, 1.5);
        for index in 0..pixel_count {
            if blob_halo[index] && (blob_mask[index] || classes[index].is_some()) {
                label_mask[index] = true;
            }
        }
        let lines: Vec<bool> = (0..pixel_count).map(|index| class_mask[index] && !blob_halo[index]).collect();
        class_lines.push((ink_class, lines));
    }

    // A map prints all its badges at one size: blobs much smaller or larger than the median
    // are forest texture or banner pieces (they stay in `label_mask`).
    let mut spans: Vec<f32> = badge_candidates.iter().map(|(badge, _)| badge.span()).collect();
    spans.sort_by(f32::total_cmp);
    let median_span = spans.get(spans.len() / 2).copied().unwrap_or(0.0);
    let size_range = (median_span * params.badge_min_size_ratio)..=(median_span * params.badge_max_size_ratio);
    badge_candidates.retain(|(badge, _)| size_range.contains(&badge.span()));
    // Ink classes of the course badges: the level colours this map uses.
    let course_badge_classes: Vec<InkClass> = badge_candidates
        .iter()
        .filter(|(_, ink_class)| *ink_class != InkClass::Orange)
        .map(|(_, ink_class)| *ink_class)
        .collect();
    let badges: Vec<SkiBadge> = badge_candidates.into_iter().map(|(badge, _)| badge).collect();

    // A run colour counts only when the map has course badges of that colour (all colours
    // count on a map with fewer than `min_course_badges_for_colors` badges).
    let badge_color_found = |ink_class: InkClass| {
        course_badge_classes.len() < params.min_course_badges_for_colors || course_badge_classes.contains(&ink_class)
    };

    let mut run_mask = vec![false; pixel_count];
    let mut run_class = vec![0u8; pixel_count];
    let mut lift_mask = vec![false; pixel_count];
    let mut boundary_mask = magenta_mask.clone();
    // Blue run pixels get their level once it is known whether the map has red runs.
    let mut blue_run_pixels: Vec<usize> = Vec::new();
    let dash_max_span = (longer_side * params.dash_max_span_frac) as usize;
    let min_run_span = (longer_side * params.min_run_span_frac) as usize;

    let run_gap_radius = (longer_side * params.run_gap_close_frac).max(2.0);
    // Anti-aliased edges of red and green strokes fall into the pale orange range; orange next
    // to them is a blend fringe, not lift ink.
    let red_or_green: Vec<bool> = classes
        .iter()
        .map(|&class| matches!(class, Some(InkClass::Red) | Some(InkClass::Green)))
        .collect();
    let blend_fringe = dilate_mask(&red_or_green, width, height, 1.5);
    for (ink_class, lines) in &class_lines {
        match ink_class {
            InkClass::Orange => {
                let lift_ink: Vec<bool> = (0..pixel_count).map(|index| lines[index] && !blend_fringe[index]).collect();
                let closed = close_mask(&lift_ink, width, height, (longer_side * params.lift_close_frac).max(2.0));
                // Pieces cut by runs are short: join them first, then require the full length.
                let piece_min_span = (longer_side * params.min_run_span_frac).max(6.0);
                let mut lift_segments = Vec::new();
                let mut lift_pieces = vec![false; pixel_count];
                for component in connected_components(&closed, width, height) {
                    let (length, deviation, segment) = principal_axis_segment(&component, width);
                    if length < piece_min_span {
                        continue;
                    }
                    let is_straight = deviation <= (length * params.lift_max_deviation_frac).max(1.5);
                    if is_straight {
                        lift_segments.push(segment);
                        for index in component {
                            if !label_mask[index] {
                                lift_pieces[index] = true;
                            }
                        }
                        continue;
                    }
                    if length < longer_side * params.min_lift_span_frac {
                        continue;
                    }
                    // Curved and vivid: a red run blended with the green band under it.
                    let original: Vec<usize> = component.iter().copied().filter(|&index| lift_ink[index]).collect();
                    let mean_chroma =
                        original.iter().map(|&index| lab_chroma(lab[index])).sum::<f32>() / original.len().max(1) as f32;
                    let mean_thickness = original.len() as f32 / length.max(1.0);
                    let max_thickness = (longer_side * params.blended_run_max_thickness_frac).max(4.0);
                    if mean_chroma >= params.blended_run_min_chroma
                        && mean_thickness <= max_thickness
                        && badge_color_found(InkClass::Red)
                    {
                        for index in original {
                            run_mask[index] = true;
                            run_class[index] = SkiLevel::Intermediate as u8;
                        }
                    }
                }
                join_collinear_lifts(&lift_segments, &mut lift_pieces, width, height, longer_side * params.lift_join_gap_frac, params);
                let min_lift_span = longer_side * params.min_lift_span_frac;
                for component in connected_components(&lift_pieces, width, height) {
                    if principal_axis_fit(&component, width).0 >= min_lift_span {
                        for index in component {
                            lift_mask[index] = true;
                        }
                    }
                }
            }
            InkClass::Magenta => {}
            run_ink => {
                if !badge_color_found(*run_ink) {
                    continue;
                }
                // Boundary dashes first (short red pieces), before any gap closing joins them.
                let mut lines = lines.clone();
                if *run_ink == InkClass::Dark {
                    extract_dotted_lifts(&mut lines, &mut lift_mask, &label_mask, width, height, params);
                }
                if *run_ink == InkClass::Red {
                    for index in 0..pixel_count {
                        if lines[index] && near_magenta[index] {
                            lines[index] = false;
                            boundary_mask[index] = true;
                        }
                    }
                    let red_pieces = connected_components(&lines, width, height);
                    for component in &red_pieces {
                        if span_of(component_bounds(component, width)) < dash_max_span {
                            for &index in component {
                                boundary_mask[index] = true;
                                lines[index] = false;
                            }
                        }
                    }
                    // Blurred or subsampled images fuse a few dashes into one piece: a piece up to
                    // twice the dash length that continues the dashed line is boundary too.
                    let near_boundary = dilate_mask(&boundary_mask, width, height, dash_max_span as f32 * 0.35);
                    for component in &red_pieces {
                        let span = span_of(component_bounds(component, width));
                        let touches_boundary = component.iter().any(|&index| near_boundary[index] && !boundary_mask[index]);
                        if span >= dash_max_span && span < 2 * dash_max_span && touches_boundary {
                            for &index in component {
                                boundary_mask[index] = true;
                                lines[index] = false;
                            }
                        }
                    }
                }
                // Lifts and labels crossing a run cut it: close those small gaps.
                let closed_lines = close_mask(&lines, width, height, run_gap_radius);
                let lines: Vec<bool> = (0..pixel_count)
                    .map(|index| lines[index] || (closed_lines[index] && !label_mask[index] && !boundary_mask[index]))
                    .collect();
                for component in connected_components(&lines, width, height) {
                    let span = span_of(component_bounds(&component, width));
                    if span < min_run_span {
                        continue;
                    }
                    let level = run_ink.level() as u8;
                    for index in component {
                        run_mask[index] = true;
                        run_class[index] = level;
                        if *run_ink == InkClass::Blue {
                            blue_run_pixels.push(index);
                        }
                    }
                }
            }
        }
    }

    // Blue is a beginner colour next to red runs, an intermediate one without them. Red runs were
    // drawn before blue, so every intermediate pixel not from blue is red.
    let red_run_pixels = run_class.iter().filter(|&&code| code == SkiLevel::Intermediate as u8).count() - blue_run_pixels.iter().filter(|&&index| run_class[index] == SkiLevel::Intermediate as u8).count();
    if red_run_pixels as f32 >= params.red_runs_min_fraction * pixel_count as f32 {
        for &index in &blue_run_pixels {
            if run_class[index] == SkiLevel::Intermediate as u8 {
                run_class[index] = SkiLevel::Beginner as u8;
            }
        }
    }

    // Boundary dashes and labels drawn across a wide band punch small holes in it, which
    // thinning would turn into a mesh: fill them with the band's level.
    fill_run_holes(&mut run_mask, &mut run_class, width, height, hole_max_area);
    for index in 0..pixel_count {
        if run_mask[index] {
            boundary_mask[index] = false;
        }
    }

    let icons = detect_icons(&classes, &badges, width, height, params);
    SkiRuns {
        run_mask,
        run_class,
        lift_mask,
        label_mask,
        boundary_mask,
        badges,
        icons,
    }
}

/// Majority run level along a polyline (samples within 1.5 px of each point), or `None` when
/// fewer than a third of the samples touch a run.
pub fn majority_level(run_class: &[u8], width: usize, height: usize, points: &[[f32; 2]]) -> Option<SkiLevel> {
    let mut counts = [0usize; 4];
    let mut samples = 0usize;
    for segment in points.windows(2) {
        let length = (segment[1][0] - segment[0][0]).hypot(segment[1][1] - segment[0][1]);
        let steps = (length / 1.5).ceil().max(1.0) as usize;
        for step in 0..steps {
            let fraction = step as f32 / steps as f32;
            let center_x = segment[0][0] + (segment[1][0] - segment[0][0]) * fraction;
            let center_y = segment[0][1] + (segment[1][1] - segment[0][1]) * fraction;
            samples += 1;
            let mut found = [false; 4];
            for offset_y in -1..=1 {
                for offset_x in -1..=1 {
                    let (sample_x, sample_y) = (center_x.round() as i64 + offset_x, center_y.round() as i64 + offset_y);
                    if sample_x < 0 || sample_y < 0 || sample_x >= width as i64 || sample_y >= height as i64 {
                        continue;
                    }
                    found[run_class[sample_y as usize * width + sample_x as usize] as usize] = true;
                }
            }
            for level in 1..4 {
                if found[level] {
                    counts[level] += 1;
                }
            }
        }
    }
    let (best_level, best_count) = (1..4).map(|level| (level, counts[level])).max_by_key(|(_, count)| *count)?;
    (best_count * 3 >= samples.max(1)).then(|| SkiLevel::from_code(best_level as u8))
}

impl SkiBadge {
    /// The badge as a label box for `map_labels::build_label_strips`.
    pub fn label_box(&self) -> LabelBox {
        LabelBox {
            x_min: self.bounds[0] as u32,
            y_min: self.bounds[1] as u32,
            x_max: self.bounds[2] as u32,
            y_max: self.bounds[3] as u32,
            glyph_pixels: (self.bounds[2] - self.bounds[0]) * (self.bounds[3] - self.bounds[1]),
        }
    }

    fn span(&self) -> f32 {
        span_of(self.bounds) as f32
    }
}

/// Keep a badge reading only when it looks like what the badge holds: a course number
/// (1–3 characters starting with a digit) or a lift name (1–3 letters or digits).
fn clean_badge_text(kind: SkiBadgeKind, text: &str) -> Option<String> {
    let cleaned: String = text.chars().filter(|character| !character.is_whitespace()).collect::<String>().to_ascii_uppercase();
    let is_short = (1..=3).contains(&cleaned.chars().count());
    let is_alphanumeric = cleaned.chars().all(|character| character.is_ascii_alphanumeric());
    let starts_with_digit = cleaned.starts_with(|character: char| character.is_ascii_digit());
    let fits_kind = match kind {
        SkiBadgeKind::Course(_) => starts_with_digit,
        SkiBadgeKind::LiftStation => true,
    };
    (is_short && is_alphanumeric && fits_kind).then_some(cleaned)
}

/// Cleaned reading of every badge (`None` where unread or implausible).
pub fn clean_badge_readings(badges: &[SkiBadge], readings: &[Option<String>]) -> Vec<Option<String>> {
    badges
        .iter()
        .enumerate()
        .map(|(badge_index, badge)| readings.get(badge_index).cloned().flatten().and_then(|text| clean_badge_text(badge.kind, &text)))
        .collect()
}

fn capitalize(word: &str) -> String {
    let mut characters = word.chars();
    characters.next().map(|first| first.to_ascii_uppercase().to_string() + characters.as_str()).unwrap_or_default()
}

/// POIs for ski badges: course badges (`pin`) named by number and level, lift station boxes
/// (`station`) by letter. `readings[i]` is the VLM reading of `badges[i]`, if any; without
/// a plausible one the name gives the level only. Coordinates are in `[0, 1]` UV space.
pub fn badge_pois(badges: &[SkiBadge], readings: &[Option<String>], width: usize, height: usize) -> Vec<VlmPoi> {
    let readings = clean_badge_readings(badges, readings);
    badges
        .iter()
        .enumerate()
        .map(|(badge_index, badge)| {
            let reading = readings[badge_index].clone();
            let (name, name_en, category) = match (badge.kind, reading) {
                (SkiBadgeKind::Course(level), Some(number)) => (
                    format!("Course {number}"),
                    format!("Course {number} ({})", level.describe()),
                    "pin",
                ),
                (SkiBadgeKind::Course(level), None) => {
                    let name = format!("{} course", capitalize(level.describe()));
                    (name.clone(), name, "pin")
                }
                (SkiBadgeKind::LiftStation, Some(letter)) => (format!("Lift {letter}"), format!("Lift {letter} station"), "station"),
                (SkiBadgeKind::LiftStation, None) => ("Lift station".to_string(), "Lift station".to_string(), "station"),
            };
            let [center_x, center_y] = badge.center();
            VlmPoi {
                id: format!("ski_badge_{}", badge_index + 1),
                name,
                name_en: Some(name_en),
                category: category.to_string(),
                x: center_x as f64 / width.max(1) as f64,
                y: center_y as f64 / height.max(1) as f64,
            }
        })
        .collect()
}

/// Drop POIs (UV space) that the badge POIs replace: those on or right next to a badge, and
/// those named like a badge's reading (whole-image VLM answers list badge numbers and
/// letters, often well off their place).
/// What a pictogram stands for, from the VLM's one-word reading: `(category, name)`.
pub fn icon_meaning(reading: &str) -> Option<(&'static str, &'static str)> {
    let word: String = reading.trim().to_ascii_lowercase().chars().filter(|character| character.is_ascii_alphabetic() || *character == '_').collect();
    Some(match word.as_str() {
        "toilet" | "toilets" | "wc" | "restroom" => ("toilet", "Toilet"),
        "restaurant" | "food" | "cafe" | "dining" => ("restaurant", "Restaurant"),
        "first_aid" | "firstaid" | "aid" | "medical" | "patrol" => ("first_aid", "First aid / ski patrol"),
        "parking" | "p" => ("parking", "Parking"),
        "information" | "info" => ("information", "Information"),
        "ticket" | "tickets" => ("ticket", "Ticket office"),
        "rental" | "rentals" => ("rental", "Rental"),
        "nursery" | "kids" | "childcare" => ("nursery", "Nursery"),
        "shop" | "store" => ("store", "Shop"),
        "lift" | "chairlift" | "gondola" => ("station", "Lift station"),
        "ski_school" | "school" | "skischool" => ("school", "Ski school"),
        _ => return None,
    })
}

/// POIs (UV) for the pictograms the VLM named; unnamed or unknown symbols are left out.
pub fn icon_pois(icons: &[SkiIcon], readings: &[Option<String>], width: usize, height: usize) -> Vec<VlmPoi> {
    icons
        .iter()
        .zip(readings)
        .enumerate()
        .filter_map(|(index, (icon, reading))| {
            let (category, name) = icon_meaning(reading.as_deref()?)?;
            let [center_x, center_y] = icon.center();
            Some(VlmPoi {
                id: format!("icon_{}", index + 1),
                name: name.to_string(),
                name_en: Some(name.to_string()),
                category: category.to_string(),
                x: center_x as f64 / width.max(1) as f64,
                y: center_y as f64 / height.max(1) as f64,
            })
        })
        .collect()
}

pub fn drop_pois_on_badges(pois: &mut Vec<VlmPoi>, badges: &[SkiBadge], readings: &[Option<String>], width: usize, height: usize) {
    let badge_texts: Vec<String> = clean_badge_readings(badges, readings).into_iter().flatten().collect();
    pois.retain(|poi| {
        let name: String = poi.name.chars().filter(|character| !character.is_whitespace()).collect::<String>().to_ascii_uppercase();
        if badge_texts.contains(&name) {
            return false;
        }
        let (x, y) = ((poi.x * width as f64) as f32, (poi.y * height as f64) as f32);
        !badges.iter().any(|badge| {
            let [center_x, center_y] = badge.center();
            (x - center_x).hypot(y - center_y) <= badge.span() * 1.2
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::srgb_to_lab;

    const SIZE: usize = 400;

    fn paint_disc(pixels: &mut [[u8; 3]], center: [i64; 2], radius: i64, color: [u8; 3]) {
        for y in center[1] - radius..=center[1] + radius {
            for x in center[0] - radius..=center[0] + radius {
                if (x - center[0]).pow(2) + (y - center[1]).pow(2) <= radius * radius {
                    pixels[y as usize * SIZE + x as usize] = color;
                }
            }
        }
    }

    fn paint_line(pixels: &mut [[u8; 3]], from: [f32; 2], to: [f32; 2], half_width: f32, color: [u8; 3], dash: Option<(f32, f32)>) {
        let length = (to[0] - from[0]).hypot(to[1] - from[1]);
        for step in 0..=(length * 2.0) as usize {
            let along = step as f32 * 0.5;
            if let Some((on, off)) = dash {
                if along % (on + off) >= on {
                    continue;
                }
            }
            let fraction = along / length;
            let (x, y) = (from[0] + (to[0] - from[0]) * fraction, from[1] + (to[1] - from[1]) * fraction);
            let reach = half_width.ceil() as i64;
            for offset_y in -reach..=reach {
                for offset_x in -reach..=reach {
                    if ((offset_x * offset_x + offset_y * offset_y) as f32).sqrt() <= half_width {
                        let (pixel_x, pixel_y) = (x.round() as i64 + offset_x, y.round() as i64 + offset_y);
                        pixels[pixel_y as usize * SIZE + pixel_x as usize] = color;
                    }
                }
            }
        }
    }

    /// A small ski map: a green, a red and a black run each with its badge, a dashed orange
    /// lift with a station box, and a red dashed boundary.
    fn synthetic_ski_map() -> Vec<[f32; 3]> {
        let mut pixels = vec![[250u8, 250, 252]; SIZE * SIZE];
        paint_line(&mut pixels, [60.0, 40.0], [80.0, 360.0], 1.6, [60, 170, 40], None);
        paint_line(&mut pixels, [180.0, 40.0], [170.0, 360.0], 1.6, [210, 35, 42], None);
        paint_line(&mut pixels, [300.0, 40.0], [320.0, 360.0], 1.6, [25, 25, 30], None);
        paint_line(&mut pixels, [120.0, 360.0], [240.0, 60.0], 1.2, [245, 150, 40], Some((4.0, 3.0)));
        paint_line(&mut pixels, [370.0, 20.0], [370.0, 380.0], 1.2, [215, 40, 45], Some((6.0, 6.0)));
        paint_disc(&mut pixels, [40, 200], 7, [60, 170, 40]);
        paint_disc(&mut pixels, [200, 200], 7, [210, 35, 42]);
        paint_disc(&mut pixels, [340, 200], 7, [25, 25, 30]);
        for y in 44..60 {
            for x in 242..258 {
                pixels[y * SIZE + x] = [245, 150, 40];
            }
        }
        pixels.iter().map(|pixel| srgb_to_lab(pixel[0], pixel[1], pixel[2])).collect()
    }

    fn level_at(runs: &SkiRuns, x: usize, y: usize) -> u8 {
        let mut best = 0;
        for offset_y in 0..3 {
            for offset_x in 0..3 {
                best = best.max(runs.run_class[(y + offset_y - 1) * SIZE + x + offset_x - 1]);
            }
        }
        best
    }

    /// Japanese panorama style: blue and red runs, a black dotted lift, a magenta boundary band
    /// and a blue WC pictogram.
    #[test]
    fn panorama_style_blue_beginner_dotted_lift_magenta_band_and_pictogram() {
        let mut pixels = vec![[250u8, 250, 252]; SIZE * SIZE];
        paint_line(&mut pixels, [60.0, 40.0], [80.0, 360.0], 1.6, [40, 110, 200], None);
        paint_line(&mut pixels, [180.0, 40.0], [170.0, 360.0], 1.6, [225, 45, 40], None);
        // Black dots, 2 × 2 px every 6 px.
        for step in 0..45 {
            let (x, y) = (260 + step / 3, 60 + step * 6);
            for (offset_x, offset_y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                pixels[(y + offset_y) * SIZE + x + offset_x] = [15, 15, 18];
            }
        }
        paint_line(&mut pixels, [330.0, 20.0], [330.0, 380.0], 4.0, [215, 60, 170], None);
        for y in 300..308 {
            for x in 110..118 {
                pixels[y * SIZE + x] = if (112..116).contains(&x) && (302..306).contains(&y) { [255, 255, 255] } else { [40, 110, 200] };
            }
        }
        let lab: Vec<[f32; 3]> = pixels.iter().map(|pixel| srgb_to_lab(pixel[0], pixel[1], pixel[2])).collect();
        let runs = extract_ski_runs(&lab, &vec![false; SIZE * SIZE], SIZE, SIZE, &SkiRunParams::default());

        // Blue next to red runs is the beginner colour.
        assert_eq!(level_at(&runs, 70, 200), SkiLevel::Beginner as u8);
        assert_eq!(level_at(&runs, 175, 200), SkiLevel::Intermediate as u8);
        // The dotted line is a lift, not a run.
        let lift_rows = (80..300).step_by(10).filter(|&y| (255..280).any(|x| runs.lift_mask[y * SIZE + x])).count();
        assert!(lift_rows >= 18, "dotted lift found on {lift_rows} of 22 rows");
        assert!((80..300).all(|y| (255..280).all(|x| runs.run_class[y * SIZE + x] != SkiLevel::Advanced as u8)));
        // The magenta band is boundary.
        assert!((20..380).all(|y| runs.run_class[y * SIZE + 330] == 0));
        assert!(runs.boundary_mask[200 * SIZE + 330]);
        // The pictogram is found.
        assert!(runs.icons.iter().any(|icon| {
            let [x, y] = icon.center();
            (x - 114.0).abs() < 2.0 && (y - 304.0).abs() < 2.0
        }), "icons: {:?}", runs.icons);
    }

    #[test]
    fn pictogram_words_map_to_poi_categories() {
        assert_eq!(icon_meaning("WC"), Some(("toilet", "Toilet")));
        assert_eq!(icon_meaning(" first_aid "), Some(("first_aid", "First aid / ski patrol")));
        assert_eq!(icon_meaning("lift"), Some(("station", "Lift station")));
        assert_eq!(icon_meaning("other"), None);
        let icons = vec![SkiIcon { bounds: [10, 10, 20, 20] }, SkiIcon { bounds: [50, 50, 60, 60] }];
        let pois = icon_pois(&icons, &[Some("parking".into()), Some("other".into())], 100, 100);
        assert_eq!(pois.len(), 1);
        assert_eq!(pois[0].category, "parking");
        assert!((pois[0].x - 0.15).abs() < 1e-9);
    }

    #[test]
    fn separates_runs_by_level_from_lifts_badges_and_boundary() {
        let lab = synthetic_ski_map();
        let runs = extract_ski_runs(&lab, &vec![false; SIZE * SIZE], SIZE, SIZE, &SkiRunParams::default());

        assert_eq!(level_at(&runs, 70, 200), SkiLevel::Beginner as u8);
        assert_eq!(level_at(&runs, 175, 200), SkiLevel::Intermediate as u8);
        assert_eq!(level_at(&runs, 310, 200), SkiLevel::Advanced as u8);
        // Boundary dashes are not runs.
        assert!((20..380).all(|y| runs.run_class[y * SIZE + 370] == 0));
        assert!(runs.boundary_mask[30 * SIZE + 370] || runs.boundary_mask[30 * SIZE + 371] || runs.boundary_mask[31 * SIZE + 370]);
        // The dashed lift is one closed line.
        assert!((100..330).step_by(10).all(|y| {
            let x = 120.0 + (240.0 - 120.0) * (360.0 - y as f32) / 300.0;
            (-2..=2).any(|offset| runs.lift_mask[y * SIZE + (x.round() as i64 + offset) as usize])
        }));

        let mut kinds: Vec<SkiBadgeKind> = runs.badges.iter().map(|badge| badge.kind).collect();
        kinds.sort_by_key(|kind| format!("{kind:?}"));
        assert_eq!(
            kinds,
            vec![
                SkiBadgeKind::Course(SkiLevel::Advanced),
                SkiBadgeKind::Course(SkiLevel::Beginner),
                SkiBadgeKind::Course(SkiLevel::Intermediate),
                SkiBadgeKind::LiftStation,
            ]
        );
        // Badges are labels, not runs.
        assert_eq!(runs.run_class[200 * SIZE + 40], 0);
        assert!(runs.label_mask[200 * SIZE + 40]);
    }

    #[test]
    fn edge_level_is_the_majority_along_the_polyline() {
        let lab = synthetic_ski_map();
        let runs = extract_ski_runs(&lab, &vec![false; SIZE * SIZE], SIZE, SIZE, &SkiRunParams::default());
        let red_edge = [[179.0, 80.0], [176.0, 180.0], [173.0, 300.0]];
        assert_eq!(majority_level(&runs.run_class, SIZE, SIZE, &red_edge), Some(SkiLevel::Intermediate));
        let off_runs = [[120.0, 300.0], [140.0, 300.0]];
        assert_eq!(majority_level(&runs.run_class, SIZE, SIZE, &off_runs), None);
    }

    #[test]
    fn badge_pois_name_courses_and_lifts() {
        let badges = vec![
            SkiBadge { kind: SkiBadgeKind::Course(SkiLevel::Beginner), bounds: [10, 10, 30, 30] },
            SkiBadge { kind: SkiBadgeKind::Course(SkiLevel::Advanced), bounds: [50, 10, 70, 30] },
            SkiBadge { kind: SkiBadgeKind::LiftStation, bounds: [10, 50, 30, 70] },
        ];
        let readings = vec![Some("18".to_string()), Some("II".to_string()), Some(" g ".to_string())];
        let pois = badge_pois(&badges, &readings, 100, 100);
        assert_eq!(pois[0].name, "Course 18");
        assert_eq!(pois[0].name_en.as_deref(), Some("Course 18 (beginner)"));
        assert_eq!(pois[0].category, "pin");
        assert_eq!(pois[1].name, "Advanced course");
        assert_eq!((pois[2].name.as_str(), pois[2].category.as_str()), ("Lift G", "station"));
        assert!((pois[2].x - 0.2).abs() < 1e-9 && (pois[2].y - 0.6).abs() < 1e-9);

        let mut whole_image_pois = vec![
            VlmPoi { id: "a".into(), name: "18".into(), name_en: None, category: "pin".into(), x: 0.21, y: 0.2 },
            VlmPoi { id: "b".into(), name: "Lodge".into(), name_en: None, category: "landmark".into(), x: 0.9, y: 0.9 },
            VlmPoi { id: "c".into(), name: "G".into(), name_en: None, category: "pin".into(), x: 0.8, y: 0.1 },
            VlmPoi { id: "d".into(), name: "Hut".into(), name_en: None, category: "landmark".into(), x: 0.6, y: 0.2 },
        ];
        drop_pois_on_badges(&mut whole_image_pois, &badges, &readings, 100, 100);
        let kept: Vec<&str> = whole_image_pois.iter().map(|poi| poi.name.as_str()).collect();
        assert_eq!(kept, vec!["Lodge"]);
    }
}
