//! Compatibility VLM + CV extraction facade (`ScanRequest`, `call_vlm`, `fallback`).
//!
//! New pipelines use `crate::plan` + `crate::classical` + `crate::trace` +
//! `crate::style` + `crate::solve` + `crate::merge` via `crate::process_map_image`.

use crate::classical::{self, EvidenceParams, ExtractionMode};
use crate::decode_base64_payload;
use crate::graph::Extraction;
use crate::plan::{plan_map_with_fallback, PlanOptions};
use crate::solve::{solve, SolveParams};
use crate::style::{self, Legend};
use crate::trace::{trace, TraceInput, TraceParams};
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use std::collections::{HashMap, HashSet};

/// Request payload for map-scan (JSON body of `POST /api/scan-map`).
#[derive(Deserialize, Clone, Debug)]
pub struct ScanRequest {
    pub image_base64: String,
    pub anchor1_px: Option<[f64; 2]>,
    pub anchor1_gps: [f64; 2],
    pub anchor2_px: Option<[f64; 2]>,
    pub anchor2_gps: Option<[f64; 2]>,
    pub scale_m_per_px: Option<f64>,
    pub goal: Option<String>,
    #[allow(dead_code)]
    pub api_key: Option<String>,
    pub img_w: Option<f64>,
    pub img_h: Option<f64>,
    pub sample: Option<String>,
}

fn point_to_segment(point: [f64; 2], start: [f64; 2], end: [f64; 2]) -> ([f64; 2], f64) {
    let delta_x = end[0] - start[0];
    let delta_y = end[1] - start[1];
    let len_sq = delta_x * delta_x + delta_y * delta_y;
    if len_sq < 1e-9 {
        return (start, (point[0] - start[0]).hypot(point[1] - start[1]));
    }
    let fraction = (((point[0] - start[0]) * delta_x + (point[1] - start[1]) * delta_y) / len_sq)
        .clamp(0.0, 1.0);
    let projected = [start[0] + fraction * delta_x, start[1] + fraction * delta_y];
    (
        projected,
        (point[0] - projected[0]).hypot(point[1] - projected[1]),
    )
}

pub async fn call_vlm(
    scan_request: &ScanRequest,
    image_width: f64,
    image_height: f64,
) -> Result<Extraction, String> {
    let image_url = if scan_request.image_base64.starts_with("data:") {
        scan_request.image_base64.clone()
    } else {
        format!("data:image/jpeg;base64,{}", scan_request.image_base64)
    };
    let raw_bytes = decode_base64_payload(&scan_request.image_base64)?;
    let raster =
        image::load_from_memory(&raw_bytes).map_err(|error| format!("decode image: {error}"))?;
    let rgb_image = raster.to_rgb8();
    let (raster_width, raster_height) = (rgb_image.width() as usize, rgb_image.height() as usize);
    let inv_scale_x = image_width / raster_width as f64;
    let inv_scale_y = image_height / raster_height as f64;

    let plan_outcome = plan_map_with_fallback(
        &image_url,
        raster_width as f64,
        raster_height as f64,
        &PlanOptions {
            api_key: scan_request.api_key.clone(),
            requested_map_type: scan_request.sample.clone(),
            ..Default::default()
        },
    )
    .await;

    let plan = plan_outcome.plan;
    let mode = plan.resolved_extraction_mode(scan_request.sample.as_deref());
    let plan_legend = plan.to_style_legend();
    let bbox_full = plan.map_bbox.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let box_x0 = (bbox_full[0] * raster_width as f64).floor().max(0.0) as usize;
    let box_y0 = (bbox_full[1] * raster_height as f64).floor().max(0.0) as usize;
    let box_x1 = (bbox_full[2] * raster_width as f64)
        .ceil()
        .min(raster_width as f64) as usize;
    let box_y1 = (bbox_full[3] * raster_height as f64)
        .ceil()
        .min(raster_height as f64) as usize;

    let mut outside = vec![false; raster_width * raster_height];
    for y in 0..raster_height {
        for x in 0..raster_width {
            if x < box_x0 || x >= box_x1 || y < box_y0 || y >= box_y1 {
                outside[y * raster_width + x] = true;
            }
        }
    }

    let evidence = classical::compute(
        rgb_image.as_raw(),
        raster_width,
        raster_height,
        &outside,
        &EvidenceParams {
            mode,
            ..Default::default()
        },
    );
    let max_side = raster_width.max(raster_height) as f32;
    let traced = trace(
        &TraceInput {
            w: raster_width,
            h: raster_height,
            centerline: &evidence.centerline,
            road_like: &evidence.road_like,
            text: &evidence.text,
            outside: &evidence.excluded,
        },
        &TraceParams {
            min_component_px: 24,
            spur_len: (max_side / 60.0).max(8.0),
            min_island_len: (max_side / 28.0).max(12.0),
            ..Default::default()
        },
    );
    let legend = plan_legend.or_else(|| {
        (evidence.resolved_mode == ExtractionMode::Ski).then(Legend::ski_convention)
    });
    let styles = style::classify(&traced, &evidence, legend.as_ref());
    let solved = solve(&traced, &styles, &evidence, &SolveParams::default());

    struct ExtractedJunction {
        id: String,
        x: f64,
        y: f64,
    }
    struct ExtractedEdge {
        from: String,
        to: String,
        kind: String,
        difficulty: String,
        color: Option<String>,
        points: Vec<[f64; 2]>,
    }

    let mut all_junctions: Vec<ExtractedJunction> = solved
        .nodes
        .iter()
        .enumerate()
        .map(|(node_index, node)| ExtractedJunction {
            id: format!("j_{node_index}"),
            x: node.pos[0] as f64 * inv_scale_x,
            y: node.pos[1] as f64 * inv_scale_y,
        })
        .collect();

    let all_edges: Vec<ExtractedEdge> = solved
        .edges
        .iter()
        .map(|solved_edge| {
            let (_edge_type, kind, difficulty, hex_color) =
                solved_edge.style.to_wire_attributes(evidence.resolved_mode);
            let interior_points: Vec<[f64; 2]> = if solved_edge.edge.pts.len() > 2 {
                solved_edge.edge.pts[1..solved_edge.edge.pts.len() - 1]
                    .iter()
                    .map(|pt| [pt[0] as f64 * inv_scale_x, pt[1] as f64 * inv_scale_y])
                    .collect()
            } else {
                Vec::new()
            };
            ExtractedEdge {
                from: format!("j_{}", solved_edge.edge.a),
                to: format!("j_{}", solved_edge.edge.b),
                kind: kind.to_string(),
                difficulty: difficulty.to_string(),
                color: Some(hex_color),
                points: interior_points,
            }
        })
        .collect();

    let landmarks: Vec<(String, String, String, [f64; 2])> = plan
        .pois
        .iter()
        .map(|poi| {
            (
                poi.id.clone(),
                poi.name.clone(),
                poi.category.clone(),
                [poi.x * image_width, poi.y * image_height],
            )
        })
        .collect();

    let mut node_coords: HashMap<String, [f64; 2]> = HashMap::new();
    for junction in &all_junctions {
        node_coords.insert(junction.id.clone(), [junction.x, junction.y]);
    }
    for (id, _, _, pixel) in &landmarks {
        node_coords.insert(id.clone(), *pixel);
    }

    let max_snap_px = image_width.max(image_height) * 0.06;
    let mut paths_json = Vec::new();
    let mut connected_landmarks: HashSet<String> = HashSet::new();

    for (landmark_id, _, _, landmark_px) in &landmarks {
        let mut best_junction = (f64::MAX, String::new());
        for junction in &all_junctions {
            let distance = (landmark_px[0] - junction.x).hypot(landmark_px[1] - junction.y);
            if distance < best_junction.0 {
                best_junction = (distance, junction.id.clone());
            }
        }
        if !best_junction.1.is_empty() && best_junction.0 <= max_snap_px * 0.45 {
            connected_landmarks.insert(landmark_id.clone());
            paths_json.push(json!({
                "from": landmark_id, "to": best_junction.1, "kind": "walkway", "difficulty": "easy",
                "color": null, "step_free": true, "points": []
            }));
            continue;
        }

        let mut best_segment = (f64::MAX, [0.0, 0.0], String::new());
        for edge in &all_edges {
            let Some(&start_pt) = node_coords.get(&edge.from) else {
                continue;
            };
            let Some(&end_pt) = node_coords.get(&edge.to) else {
                continue;
            };
            let mut poly = Vec::with_capacity(edge.points.len() + 2);
            poly.push(start_pt);
            poly.extend_from_slice(&edge.points);
            poly.push(end_pt);
            for window in poly.windows(2) {
                let (projected, distance) = point_to_segment(*landmark_px, window[0], window[1]);
                if distance < best_segment.0 {
                    best_segment = (distance, projected, edge.from.clone());
                }
            }
        }
        if !best_segment.2.is_empty() && best_segment.0 <= max_snap_px {
            let snap_id = format!("j_snap_{landmark_id}");
            all_junctions.push(ExtractedJunction {
                id: snap_id.clone(),
                x: best_segment.1[0],
                y: best_segment.1[1],
            });
            node_coords.insert(snap_id.clone(), best_segment.1);
            connected_landmarks.insert(landmark_id.clone());
            paths_json.push(json!({
                "from": landmark_id, "to": snap_id, "kind": "walkway", "difficulty": "easy",
                "color": null, "step_free": true, "points": []
            }));
            paths_json.push(json!({
                "from": snap_id, "to": best_segment.2, "kind": "walkway", "difficulty": "easy",
                "color": null, "step_free": true, "points": []
            }));
        }
    }

    for edge in all_edges {
        let step_free =
            matches!(edge.kind.as_str(), "road" | "walkway" | "path") && edge.difficulty == "easy";
        paths_json.push(json!({
            "from": edge.from,
            "to": edge.to,
            "kind": edge.kind,
            "difficulty": edge.difficulty,
            "color": edge.color,
            "step_free": step_free,
            "points": edge.points,
        }));
    }

    let you_are_here_px = plan
        .you_are_here
        .map(|[nx, ny]| [nx * image_width, ny * image_height]);

    let extraction_json = json!({
        "landmarks": landmarks.iter().map(|(id, name, kind, px)| json!({
            "id": id, "name": name, "type": kind, "x": px[0], "y": px[1]
        })).collect::<Vec<JsonValue>>(),
        "junctions": all_junctions.iter().map(|junction| json!({
            "id": junction.id, "x": junction.x, "y": junction.y
        })).collect::<Vec<JsonValue>>(),
        "paths": paths_json,
    });
    let mut extraction: Extraction =
        serde_json::from_value(extraction_json).map_err(|error| error.to_string())?;
    extraction.you_are_here_px = you_are_here_px;
    let _ = connected_landmarks;
    Ok(extraction)
}

/// Deterministic fallback extraction used when no raster or VLM is available for samples.
pub fn fallback(sample: Option<&str>, image_width: f64, image_height: f64) -> Extraction {
    let scale_x = image_width / 1000.0;
    let scale_y = image_height / 1000.0;

    let raw_json = match sample.unwrap_or("park") {
        "ski" => json!({
            "landmarks": [
                {"id": "p1", "name": "Summit Station", "type": "lift_top", "x": 540.0 * scale_x, "y": 175.0 * scale_y},
                {"id": "p2", "name": "Mid-Mountain Lodge", "type": "amenity", "x": 495.0 * scale_x, "y": 460.0 * scale_y},
                {"id": "p3", "name": "Gondola Base", "type": "platform", "x": 585.0 * scale_x, "y": 685.0 * scale_y}
            ],
            "junctions": [
                {"id": "j1", "x": 520.0 * scale_x, "y": 320.0 * scale_y}
            ],
            "paths": [
                {"from": "p1", "to": "j1", "kind": "ski_run", "difficulty": "intermediate", "color": "red", "step_free": false, "points": []},
                {"from": "j1", "to": "p2", "kind": "ski_run", "difficulty": "easy", "color": "green", "step_free": false, "points": []},
                {"from": "p2", "to": "p3", "kind": "ski_run", "difficulty": "easy", "color": "green", "step_free": false, "points": []},
                {"from": "p3", "to": "p1", "kind": "lift", "difficulty": "easy", "color": "orange", "step_free": false, "points": []}
            ]
        }),
        _ => json!({
            "landmarks": [
                {"id": "p1", "name": "West Entrance", "type": "exit", "x": 120.0 * scale_x, "y": 340.0 * scale_y},
                {"id": "p2", "name": "Central Plaza", "type": "waypoint", "x": 460.0 * scale_x, "y": 360.0 * scale_y},
                {"id": "p3", "name": "East Entrance", "type": "exit", "x": 800.0 * scale_x, "y": 340.0 * scale_y}
            ],
            "junctions": [
                {"id": "j1", "x": 310.0 * scale_x, "y": 350.0 * scale_y},
                {"id": "j2", "x": 630.0 * scale_x, "y": 350.0 * scale_y}
            ],
            "paths": [
                {"from": "p1", "to": "j1", "kind": "walkway", "difficulty": "easy", "color": null, "step_free": true, "points": []},
                {"from": "j1", "to": "p2", "kind": "walkway", "difficulty": "easy", "color": null, "step_free": true, "points": []},
                {"from": "p2", "to": "j2", "kind": "walkway", "difficulty": "easy", "color": null, "step_free": true, "points": []},
                {"from": "j2", "to": "p3", "kind": "walkway", "difficulty": "easy", "color": null, "step_free": true, "points": []}
            ]
        }),
    };

    serde_json::from_value(raw_json).expect("valid fallback Extraction JSON")
}
