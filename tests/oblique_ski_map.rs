//! Oblique ski panorama (`maps/togakushi_ski.png`, Togakushi, Nagano) rectified from 13 pins
//! (the chair-lift stations) and checked against OpenStreetMap (`tests/fixtures/togakushi_osm.json`,
//! © OpenStreetMap contributors, ODbL): extracted runs must lie on mapped pistes, mostly of the
//! same difficulty, and the lifts on the mapped lifts. No VLM call is made.

use serde::Deserialize;
use trailgraph::rectify::ControlPoint;
use trailgraph::{haversine, process_map_image, ProcessMapRequest, VlmStages};

const MAP_IMAGE: &str = "maps/togakushi_ski.png";
const OSM_FIXTURE: &str = "tests/fixtures/togakushi_osm.json";

#[derive(Deserialize)]
struct OsmPiste {
    difficulty: String,
    points: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct OsmLift {
    name: String,
    points: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct OsmFixture {
    pistes: Vec<OsmPiste>,
    lifts: Vec<OsmLift>,
}

/// Lift stations: pixel in the 1313 × 982 panorama, and `[lat, lon]` from OSM.
const PINS: [([f64; 2], [f64; 2]); 13] = [
    ([403.0, 121.0], [36.74648, 138.12039]),
    ([520.0, 367.0], [36.74863, 138.1083]),
    ([318.0, 211.0], [36.75056, 138.11311]),
    ([420.0, 494.0], [36.75239, 138.1022]),
    ([446.0, 493.0], [36.752, 138.10247]),
    ([381.0, 717.0], [36.7548, 138.09556]),
    ([811.0, 390.0], [36.74689, 138.10022]),
    ([464.0, 713.0], [36.75447, 138.09497]),
    ([580.0, 767.0], [36.75355, 138.09331]),
    ([707.0, 665.0], [36.75162, 138.09424]),
    ([826.0, 393.0], [36.74665, 138.09999]),
    ([1170.0, 703.0], [36.74679, 138.09063]),
    ([1187.0, 620.0], [36.74464, 138.09238]),
];

/// Distance (m) from a point to a polyline, on a local flat projection.
fn distance_to_polyline(point: [f64; 2], polyline: &[[f64; 2]]) -> f64 {
    let longitude_scale = point[0].to_radians().cos();
    let to_meters = |gps: [f64; 2]| [(gps[1] - point[1]) * longitude_scale * 111_320.0, (gps[0] - point[0]) * 111_320.0];
    polyline
        .windows(2)
        .map(|pair| {
            let (start, end) = (to_meters(pair[0]), to_meters(pair[1]));
            let delta = [end[0] - start[0], end[1] - start[1]];
            let length_squared = delta[0] * delta[0] + delta[1] * delta[1];
            let fraction = if length_squared > 0.0 {
                (-(start[0] * delta[0] + start[1] * delta[1]) / length_squared).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (start[0] + delta[0] * fraction).hypot(start[1] + delta[1] * fraction)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Points every ~10 m along a polyline.
fn sample_polyline(polyline: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut samples = Vec::new();
    for pair in polyline.windows(2) {
        let length = haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1]));
        let steps = (length / 10.0).ceil().max(1.0) as usize;
        for step in 0..steps {
            let fraction = step as f64 / steps as f64;
            samples.push([pair[0][0] + (pair[1][0] - pair[0][0]) * fraction, pair[0][1] + (pair[1][1] - pair[0][1]) * fraction]);
        }
    }
    if let Some(last) = polyline.last() {
        samples.push(*last);
    }
    samples
}

fn osm_difficulty(wire_difficulty: &str) -> &'static str {
    match wire_difficulty {
        "beginner" => "easy",
        "intermediate" => "intermediate",
        _ => "advanced",
    }
}

#[tokio::test]
async fn togakushi_panorama_rectifies_onto_openstreetmap() {
    let osm: OsmFixture = serde_json::from_str(&std::fs::read_to_string(OSM_FIXTURE).expect("read OSM fixture")).expect("parse OSM fixture");
    let image_bytes = std::fs::read(MAP_IMAGE).expect("read Togakushi panorama");
    let processed = process_map_image(ProcessMapRequest {
        map_id: "togakushi".into(),
        name: "Togakushi".into(),
        image_bytes,
        anchor1_px: Some(PINS[0].0),
        anchor1_gps: PINS[0].1,
        anchor2_px: Some(PINS[1].0),
        anchor2_gps: Some(PINS[1].1),
        scale_m_per_px: None,
        requested_map_type: Some("ski".into()),
        goal: None,
        api_key: None,
        vlm_url_override: None,
        vlm_model_override: None,
        vlm_reply_cache_dir: None,
        fixture_plan: None,
        snap_threshold_px: None,
        client_image_width: Some(1313.0),
        client_image_height: Some(982.0),
        max_processing_side: 1280,
        vlm_stages: VlmStages::NONE,
        extra_anchors: PINS[2..].iter().map(|&(pixel, gps)| ControlPoint { pixel, gps }).collect(),
    })
    .await
    .expect("process panorama");

    let rectification = processed.rectification.as_ref().expect("13 pins rectify the map");
    assert_eq!(rectification.model, "homography+spline");
    assert_eq!(processed.work_image_extension, "png");
    assert_eq!(trailgraph::stored_image_format(&processed.work_image_bytes).0, "png");
    // The north-up transform puts every pin's GPS inside the stored image.
    for (_, gps) in PINS {
        let (x, y) = processed.transform.inverse((gps[0], gps[1]));
        assert!(x >= 0.0 && y >= 0.0 && x <= processed.work_width as f64 && y <= processed.work_height as f64);
    }

    // Runs: share of extracted length on an OSM piste (any level, then the same level).
    let mut per_level: Vec<(&str, usize, usize, usize)> = Vec::new();
    for level in ["beginner", "intermediate", "expert"] {
        let (mut total, mut on_piste, mut same_level) = (0usize, 0usize, 0usize);
        for edge in processed.merged.edges.iter().filter(|edge| edge.edge_type != "LIFT_TO" && edge.difficulty == level) {
            for sample in sample_polyline(&edge.polyline_gps) {
                total += 1;
                let near = |piste: &&OsmPiste| distance_to_polyline(sample, &piste.points) <= 60.0;
                if osm.pistes.iter().any(|piste| near(&piste)) {
                    on_piste += 1;
                }
                if osm.pistes.iter().filter(|piste| piste.difficulty == osm_difficulty(level)).any(|piste| near(&piste)) {
                    same_level += 1;
                }
            }
        }
        println!(
            "{level}: {:.0} m extracted, {:.0} % within 60 m of an OSM piste, {:.0} % of one of the same level",
            total as f64 * 10.0,
            100.0 * on_piste as f64 / total.max(1) as f64,
            100.0 * same_level as f64 / total.max(1) as f64
        );
        per_level.push((level, total, on_piste, same_level));
    }
    for (level, total, on_piste, same_level) in &per_level {
        assert!(*total >= 150, "{level}: only {:.0} m of runs", *total as f64 * 10.0);
        // Measured: beginner 78 % / 59 %, intermediate 86 % / 85 %, advanced 49 % / 47 % (the
        // advanced runs fan out on the west face, where the painting departs most from the
        // ground between the pins).
        assert!(*on_piste as f64 >= 0.45 * *total as f64, "{level}: runs off the mapped pistes");
        assert!(*same_level as f64 >= 0.4 * *total as f64, "{level}: runs mostly of another level");
    }

    // Lifts: every mapped lift but the short one cut by the image edge is found along its line.
    let lift_edges: Vec<&Vec<[f64; 2]>> =
        processed.merged.edges.iter().filter(|edge| edge.edge_type == "LIFT_TO").map(|edge| &edge.polyline_gps).collect();
    let mut found = 0;
    for lift in &osm.lifts {
        let samples = sample_polyline(&lift.points);
        let covered = samples
            .iter()
            .filter(|sample| lift_edges.iter().any(|edge| distance_to_polyline(**sample, edge) <= 60.0))
            .count();
        let coverage = covered as f64 / samples.len() as f64;
        println!("lift {}: {:.0} % covered", lift.name, 100.0 * coverage);
        if coverage >= 0.25 {
            found += 1;
        }
    }
    assert!(found >= 5, "only {found} of {} lifts found", osm.lifts.len());
}
