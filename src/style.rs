//! `style.rs` — per-edge appearance, sampled from the stroke itself (no colour presets):
//! the "ink" colour along each traced polyline, its colour family, dashed flag, and —
//! when a legend says so — what that colour *means* (ski difficulty, lift, ...).

use crate::ski_runs::{majority_level, SkiLevel};
use crate::classical::{Evidence, ExtractionMode};
use crate::trace::TraceGraph;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorFamily {
    Black,
    White,
    Grey,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Difficulty {
    Beginner,
    Intermediate,
    Expert,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EdgeKind {
    /// Not classified (non-ski maps, or a colour the legend doesn't mention).
    Plain,
    Course,
    Lift,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Legend {
    pub entries: Vec<(ColorFamily, EdgeKind, Difficulty)>,
    /// Minimum Lab chroma for a chromatic family to count as a "code colour".
    pub min_chroma: f32,
}

impl Legend {
    /// Default ski-map convention. Replace with the map's own legend when the VLM reads one.
    pub fn ski_convention() -> Self {
        use ColorFamily::*;
        use Difficulty::*;
        use EdgeKind::*;
        Self {
            entries: vec![
                (Green, Course, Beginner),
                (Red, Course, Intermediate),
                (Blue, Course, Intermediate),
                (Black, Course, Expert),
                (Orange, Lift, Unknown),
            ],
            min_chroma: 28.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EdgeStyle {
    pub ink_lab: [f32; 3],
    pub family: ColorFamily,
    pub kind: EdgeKind,
    pub difficulty: Difficulty,
    /// Fraction of samples along the edge that actually look like ink (dashes < 1).
    pub coverage: f32,
    /// True when the edge is dashed (e.g., ski lifts or dashed trails) or falls on `lift_mask`.
    pub is_dashed: bool,
}

impl EdgeStyle {
    /// Convert classified style into RelateDB / GeoJSON wire attributes:
    /// `(edge_type, kind, difficulty, hex_color)`.
    pub fn to_wire_attributes(
        &self,
        extraction_mode: ExtractionMode,
    ) -> (&'static str, &'static str, &'static str, String) {
        let hex_color = match self.family {
            ColorFamily::Green => "#10B981",
            ColorFamily::Blue => "#3B82F6",
            ColorFamily::Red => "#EF4444",
            ColorFamily::Orange => "#F97316",
            ColorFamily::Yellow => "#EAB308",
            ColorFamily::Black => "#1E293B",
            ColorFamily::Purple => "#A855F7",
            ColorFamily::White => "#E2E8F0",
            ColorFamily::Grey => "#94A3B8",
        }
        .to_string();

        if self.kind == EdgeKind::Lift
            || (self.is_dashed && self.family == ColorFamily::Orange)
        {
            return ("LIFT_TO", "lift", "easy", "#F97316".to_string());
        }

        if self.kind == EdgeKind::Course || extraction_mode == ExtractionMode::Ski {
            let difficulty = match self.difficulty {
                Difficulty::Beginner => "beginner",
                Difficulty::Intermediate => "intermediate",
                Difficulty::Expert => "expert",
                Difficulty::Unknown => match self.family {
                    ColorFamily::Green => "beginner",
                    ColorFamily::Red | ColorFamily::Blue => "intermediate",
                    ColorFamily::Black => "expert",
                    _ => "easy",
                },
            };
            return ("SKI_RUN", "ski_run", difficulty, hex_color);
        }

        let difficulty = match self.difficulty {
            Difficulty::Beginner => "easy",
            Difficulty::Intermediate => "moderate",
            Difficulty::Expert => "hard",
            Difficulty::Unknown => "easy",
        };
        let kind = if self.is_dashed { "trail" } else { "road" };
        ("PATH_TO", kind, difficulty, hex_color)
    }
}

pub fn family_of(lab: [f32; 3]) -> ColorFamily {
    let (lightness, a_axis, b_axis) = (lab[0], lab[1], lab[2]);
    let chroma = a_axis.hypot(b_axis);
    if chroma < 14.0 {
        return if lightness < 45.0 {
            ColorFamily::Black
        } else if lightness > 85.0 {
            ColorFamily::White
        } else {
            ColorFamily::Grey
        };
    }
    let mut hue = b_axis.atan2(a_axis).to_degrees();
    if hue < 0.0 {
        hue += 360.0;
    }
    match hue {
        hue if !(48.0..350.0).contains(&hue) => ColorFamily::Red,
        hue if hue < 82.0 => ColorFamily::Orange,
        hue if hue < 92.0 => ColorFamily::Yellow,
        hue if hue < 175.0 => ColorFamily::Green,
        hue if hue < 290.0 => ColorFamily::Blue,
        _ => ColorFamily::Purple,
    }
}

fn median(values: &mut Vec<f32>) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|left, right| left.total_cmp(right));
    values[values.len() / 2]
}

/// Samples the ink colour along every edge: at each point (every ~2 px) take the pixel within
/// radius 2 that differs most from the local background, then the per-channel median over the
/// edge. Robust to anti-aliasing, casings and halos; works for 1 px lines and wide bands.
pub fn classify(g: &TraceGraph, ev: &Evidence, legend: Option<&Legend>) -> Vec<EdgeStyle> {
    let (width, height) = (g.w as i32, g.h as i32);
    g.edges
        .iter()
        .map(|edge| {
            let (mut l_samples, mut a_samples, mut b_samples) = (vec![], vec![], vec![]);
            let mut total_samples = 0usize;
            let mut direct_ink_hits = 0usize;
            let mut lift_mask_hits = 0usize;

            for segment in edge.pts.windows(2) {
                let seg_len = ((segment[1][0] - segment[0][0]).powi(2)
                    + (segment[1][1] - segment[0][1]).powi(2))
                .sqrt();
                let steps = (seg_len / 2.0).ceil().max(1.0) as usize;
                for step in 0..steps {
                    let fraction = step as f32 / steps as f32;
                    let center_x =
                        (segment[0][0] + (segment[1][0] - segment[0][0]) * fraction).round() as i32;
                    let center_y =
                        (segment[0][1] + (segment[1][1] - segment[0][1]) * fraction).round() as i32;

                    let mut best = (0.0f32, None);
                    let mut center_is_ink = false;
                    let mut center_is_lift = false;

                    if center_x >= 0 && center_y >= 0 && center_x < width && center_y < height {
                        let center_offset = (center_y * width + center_x) as usize;
                        center_is_lift = ev.lift_mask[center_offset];
                        let center_lab = ev.lab[center_offset];
                        let center_bg = ev.bg[center_offset];
                        let center_delta = ((center_lab[0] - center_bg[0]).powi(2)
                            + (center_lab[1] - center_bg[1]).powi(2)
                            + (center_lab[2] - center_bg[2]).powi(2))
                        .sqrt();
                        center_is_ink = center_delta > 12.0;
                    }

                    for dy in -2..=2 {
                        for dx in -2..=2 {
                            let (sample_x, sample_y) = (center_x + dx, center_y + dy);
                            if sample_x < 0 || sample_y < 0 || sample_x >= width || sample_y >= height
                            {
                                continue;
                            }
                            let sample_offset = (sample_y * width + sample_x) as usize;
                            let (pixel_lab, bg_lab) = (ev.lab[sample_offset], ev.bg[sample_offset]);
                            let pixel_chroma = pixel_lab[1].hypot(pixel_lab[2]);
                            let delta_e = ((pixel_lab[0] - bg_lab[0]).powi(2)
                                + (pixel_lab[1] - bg_lab[1]).powi(2)
                                + (pixel_lab[2] - bg_lab[2]).powi(2))
                            .sqrt();
                            // On wide colored ski slopes, the local mean bg inside the slope is the
                            // same hue as the ink; score strong chromatic ink directly too.
                            let ink_score = if ev.resolved_mode == ExtractionMode::Ski && pixel_chroma >= 26.0 {
                                delta_e.max(pixel_chroma)
                            } else {
                                delta_e
                            };
                            if ink_score > best.0 {
                                best = (ink_score, Some(pixel_lab));
                            }
                        }
                    }

                    total_samples += 1;
                    if center_is_ink {
                        direct_ink_hits += 1;
                    }
                    if center_is_lift {
                        lift_mask_hits += 1;
                    }
                    if let (delta_e, Some(pixel_lab)) = best {
                        if delta_e > 10.0 {
                            l_samples.push(pixel_lab[0]);
                            a_samples.push(pixel_lab[1]);
                            b_samples.push(pixel_lab[2]);
                        }
                    }
                }
            }

            let coverage = l_samples.len() as f32 / total_samples.max(1) as f32;
            let direct_coverage = direct_ink_hits as f32 / total_samples.max(1) as f32;
            let lift_fraction = lift_mask_hits as f32 / total_samples.max(1) as f32;
            let ink_lab = [
                median(&mut l_samples),
                median(&mut a_samples),
                median(&mut b_samples),
            ];
            let family = family_of(ink_lab);
            let is_dashed = coverage < 0.72
                || (direct_coverage < 0.78 && lift_fraction > 0.20)
                || (lift_fraction >= 0.45 && family == ColorFamily::Orange);

            let (mut kind, mut difficulty) = (EdgeKind::Plain, Difficulty::Unknown);
            if let Some(active_legend) = legend {
                let chroma = ink_lab[1].hypot(ink_lab[2]);
                for (entry_family, entry_kind, entry_difficulty) in &active_legend.entries {
                    let is_chromatic = !matches!(
                        entry_family,
                        ColorFamily::Black | ColorFamily::White | ColorFamily::Grey
                    );
                    if *entry_family == family
                        && (!is_chromatic || chroma >= active_legend.min_chroma)
                    {
                        kind = *entry_kind;
                        difficulty = *entry_difficulty;
                    }
                }
            }

            if is_dashed
                && family == ColorFamily::Orange
                && legend.is_some()
                && kind == EdgeKind::Plain
            {
                kind = EdgeKind::Lift;
            }

            let (mut family, mut is_dashed) = (family, is_dashed);
            // Ski maps: `ski_runs` already classified every run pixel by colour; an edge takes
            // the majority level along it, and an edge mostly on the lift mask is a lift.
            if let Some(ski_runs) = &ev.ski_runs {
                if lift_fraction >= 0.5 {
                    (kind, difficulty, family, is_dashed) = (EdgeKind::Lift, Difficulty::Unknown, ColorFamily::Orange, true);
                } else if let Some(level) = majority_level(&ski_runs.run_class, g.w, g.h, &edge.pts) {
                    kind = EdgeKind::Course;
                    (difficulty, family) = match level {
                        SkiLevel::Beginner => (Difficulty::Beginner, ColorFamily::Green),
                        SkiLevel::Intermediate if family == ColorFamily::Blue => (Difficulty::Intermediate, ColorFamily::Blue),
                        SkiLevel::Intermediate => (Difficulty::Intermediate, ColorFamily::Red),
                        SkiLevel::Advanced | SkiLevel::None => (Difficulty::Expert, ColorFamily::Black),
                    };
                    is_dashed = false;
                }
            }

            EdgeStyle {
                ink_lab,
                family,
                kind,
                difficulty,
                coverage,
                is_dashed,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::srgb_to_lab;

    #[test]
    fn ski_color_families_cover_lime_red_blue_black_orange() {
        assert_eq!(family_of(srgb_to_lab(164, 206, 0)), ColorFamily::Green);
        assert_eq!(family_of(srgb_to_lab(0, 149, 217)), ColorFamily::Blue);
        assert_eq!(family_of(srgb_to_lab(210, 35, 42)), ColorFamily::Red);
        assert_eq!(family_of(srgb_to_lab(245, 130, 32)), ColorFamily::Orange);
        assert_eq!(family_of(srgb_to_lab(20, 20, 25)), ColorFamily::Black);
    }

    #[test]
    fn wire_attributes_map_ski_courses_and_lifts() {
        let lift_style = EdgeStyle {
            ink_lab: srgb_to_lab(245, 130, 32),
            family: ColorFamily::Orange,
            kind: EdgeKind::Lift,
            difficulty: Difficulty::Unknown,
            coverage: 0.60,
            is_dashed: true,
        };
        let (edge_type, kind, difficulty, _) =
            lift_style.to_wire_attributes(ExtractionMode::Ski);
        assert_eq!((edge_type, kind, difficulty), ("LIFT_TO", "lift", "easy"));

        let green_style = EdgeStyle {
            ink_lab: srgb_to_lab(164, 206, 0),
            family: ColorFamily::Green,
            kind: EdgeKind::Course,
            difficulty: Difficulty::Beginner,
            coverage: 0.95,
            is_dashed: false,
        };
        let (edge_type, kind, difficulty, _) =
            green_style.to_wire_attributes(ExtractionMode::Ski);
        assert_eq!(
            (edge_type, kind, difficulty),
            ("SKI_RUN", "ski_run", "beginner")
        );
    }
}
