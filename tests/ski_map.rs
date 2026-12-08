//! Ski course map extraction (`ski_runs`) end to end on the Hakuba fixture: runs of every
//! level, lifts and course badges, also on a 4:2:0 JPEG of it (`hakuba_ski_420.jpg`, libjpeg
//! quality 92): chroma subsampling halves the chroma of 1–2 px coloured lines, and the
//! WebView's canvas JPEG encode does it to every upload from the app, as do cameras and most
//! re-saved JPEGs.

use image::RgbImage;
use std::collections::HashMap;
use trailgraph::classical::{self, EvidenceParams, ExtractionMode};
use trailgraph::ski_runs::SkiBadgeKind;
use trailgraph::solve::{solve, SolveParams};
use trailgraph::style::{self, Difficulty, EdgeKind, Legend};
use trailgraph::trace::{trace_evidence, TraceParams};

const FIXTURE: &str = "tests/fixtures/hakuba_ski.png";
const FIXTURE_420_JPEG: &str = "tests/fixtures/hakuba_ski_420.jpg";

struct SkiSummary {
    /// Solved edge length (px) per `(kind, difficulty)`.
    length_by_style: HashMap<(EdgeKind, Difficulty), f32>,
    course_badges: usize,
    lift_stations: usize,
}

fn summarize(rgb: &RgbImage) -> SkiSummary {
    let (width, height) = (rgb.width() as usize, rgb.height() as usize);
    let evidence = classical::compute(
        rgb.as_raw(),
        width,
        height,
        &vec![false; width * height],
        &EvidenceParams {
            mode: ExtractionMode::Auto,
            ..Default::default()
        },
    );
    assert_eq!(evidence.resolved_mode, ExtractionMode::Ski, "the fixture must be detected as a ski map");
    let traced = trace_evidence(&evidence, &TraceParams::for_work_image(width, height));
    let styles = style::classify(&traced, &evidence, Some(&Legend::ski_convention()));
    let solved = solve(&traced, &styles, &evidence, &SolveParams::for_evidence(&evidence));
    let mut length_by_style = HashMap::new();
    for edge in &solved.edges {
        *length_by_style.entry((edge.style.kind, edge.style.difficulty)).or_insert(0.0) += edge.edge.length;
    }
    let badges = &evidence.ski_runs.as_ref().expect("ski runs on a ski map").badges;
    let lift_stations = badges.iter().filter(|badge| badge.kind == SkiBadgeKind::LiftStation).count();
    SkiSummary {
        length_by_style,
        course_badges: badges.len() - lift_stations,
        lift_stations,
    }
}

fn length_of(summary: &SkiSummary, kind: EdgeKind, difficulty: Difficulty) -> f32 {
    summary.length_by_style.get(&(kind, difficulty)).copied().unwrap_or(0.0)
}

#[test]
fn hakuba_runs_lifts_and_badges_survive_chroma_subsampling() {
    let original = image::open(FIXTURE).expect("open hakuba fixture").to_rgb8();
    let subsampled = image::open(FIXTURE_420_JPEG).expect("open 4:2:0 hakuba fixture").to_rgb8();
    let side = original.width().max(original.height()) as f32;
    for (label, summary) in [("original", summarize(&original)), ("4:2:0 JPEG", summarize(&subsampled))] {
        let beginner = length_of(&summary, EdgeKind::Course, Difficulty::Beginner);
        let intermediate = length_of(&summary, EdgeKind::Course, Difficulty::Intermediate);
        let advanced = length_of(&summary, EdgeKind::Course, Difficulty::Expert);
        let lifts = length_of(&summary, EdgeKind::Lift, Difficulty::Unknown);
        println!(
            "{label}: beginner {beginner:.0} px, intermediate {intermediate:.0} px, advanced {advanced:.0} px, lifts {lifts:.0} px, {} course badges, {} lift stations",
            summary.course_badges, summary.lift_stations
        );
        // Lengths in map sides: green 18 / 24 / 11 + band, red 17 / 21 / 22, black 9 / 12 /
        // 13 / 19 / 23, lifts E–K.
        assert!(beginner >= 2.5 * side, "{label}: beginner runs {beginner:.0} px");
        assert!(intermediate >= 0.9 * side, "{label}: intermediate runs {intermediate:.0} px");
        assert!(advanced >= 1.8 * side, "{label}: advanced runs {advanced:.0} px");
        assert!(lifts >= 2.0 * side, "{label}: lifts {lifts:.0} px");
        assert!(summary.course_badges >= 10, "{label}: {} course badges", summary.course_badges);
        assert!(summary.lift_stations >= 5, "{label}: {} lift stations", summary.lift_stations);
    }
}
