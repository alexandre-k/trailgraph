//! TrailGraph library: graph layer, VLM extraction, and high-level map transposition.
//!
//! Used by the axum binary (`src/main.rs`) and by interactive notebooks
//! (`notebooks/test_transpose.ipynb` via the `evcxr` Rust kernel).

pub mod graph;
pub mod map_image;
pub mod satellite_overlay;
pub mod vlm;

pub use graph::{
    AffineTransform, Extraction, GeoAnchor, GeoTransform, GraphEdge, GraphNode, GraphResult,
    PixelTransform, StoredEdge, StoredGraph, StoredNode, haversine, load_scenario_graph,
    load_scenario_graph_from_path, pixel_to_gps,
};
pub use map_image::{ImageDimensions, crop_image, read_image_dimensions, rotate_image_clockwise};
pub use satellite_overlay::{OverlayInfo, OverlayOptions, render_satellite_overlay};
pub use vlm::{ScanRequest, call_vlm, fallback};

use graph::{insert_scanned_graph, open};
use serde::Serialize;
use std::path::Path;

/// Full result of a map transposition pipeline run.
#[derive(Debug, Clone, Serialize)]
pub struct TransposeResult {
    pub extraction: Extraction,
    pub transform: GeoTransform,
    pub nodes: Vec<GeoNode>,
    pub edges: Vec<GeoEdge>,
    pub cypher: Vec<String>,
    pub map_id: Option<String>,
    pub engine: String,
    pub engine_detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeoNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub is_goal: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeoEdge {
    pub from_id: String,
    pub to_id: String,
    pub points: Vec<[f64; 2]>,
    pub kind: String,
    pub difficulty: String,
}

/// Inputs for a full transposition run.
pub struct TransposeOptions<'a> {
    pub image_path: &'a str,
    /// Two anchors give a similarity transform; three or more use a least-squares affine fit.
    pub anchors: &'a [GeoAnchor],
    /// Persistent RelateDB path. `None` writes to a temporary database.
    pub db_path: Option<&'a str>,
    /// Scenario (`scn`) name written into RelateDB.
    pub scenario: &'a str,
    /// Optional deterministic extraction name used when the VLM is offline.
    pub sample: Option<&'a str>,
}

impl Serialize for AffineTransform {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("AffineTransform", 3)?;
        state.serialize_field("scale_rotate", &self.scale_rotate)?;
        state.serialize_field("translation", &self.translation)?;
        state.serialize_field("longitude_scale", &self.longitude_scale)?;
        state.end()
    }
}

/// High-level entry point kept for the original two-anchor notebook flow.
pub async fn transpose_map_from_file(
    image_path: &str,
    anchor1_px: [f64; 2],
    anchor1_gps: [f64; 2],
    anchor2_px: [f64; 2],
    anchor2_gps: [f64; 2],
    db_path: Option<&str>,
) -> Result<TransposeResult, String> {
    let anchors = [
        GeoAnchor::new(anchor1_px, anchor1_gps),
        GeoAnchor::new(anchor2_px, anchor2_gps),
    ];
    let sample = infer_sample_name(image_path);
    transpose_map_with_options(TransposeOptions {
        image_path,
        anchors: &anchors,
        db_path,
        scenario: "scan",
        sample: sample.as_deref(),
    })
    .await
}

/// Rotate/crop-aware entry point used by the Gyoda Park notebook.
pub async fn transpose_map_with_options(
    options: TransposeOptions<'_>,
) -> Result<TransposeResult, String> {
    let path = Path::new(options.image_path);
    if !path.exists() {
        return Err(format!("image not found: {}", options.image_path));
    }
    if options.anchors.len() < 2 {
        return Err("at least two anchors are required".into());
    }

    let dimensions = read_image_dimensions(options.image_path)?;
    let (image_width, image_height) = dimensions.as_tuple();
    let bytes = std::fs::read(path).map_err(|error| format!("read image: {error}"))?;
    let image_base64 = base64_encode(&bytes);

    let first_anchor = options.anchors[0];
    let second_anchor = options.anchors[1];
    let scan_request = ScanRequest {
        image_base64,
        anchor1_px: Some(first_anchor.pixel),
        anchor1_gps: first_anchor.gps,
        anchor2_px: Some(second_anchor.pixel),
        anchor2_gps: Some(second_anchor.gps),
        scale_m_per_px: None,
        goal: None,
        api_key: None,
        img_w: Some(image_width),
        img_h: Some(image_height),
        sample: options.sample.map(str::to_string),
    };

    let (extraction, engine, engine_detail) = match call_vlm(
        &scan_request,
        image_width,
        image_height,
    )
    .await
    {
        Ok(extraction) => {
            let model = std::env::var("VLM_MODEL").unwrap_or_else(|_| "default".into());
            (
                extraction,
                "vlm".to_string(),
                format!("vision model {model} returned a valid extraction"),
            )
        }
        Err(reason) => {
            let fallback_extraction = match options.sample {
                Some("gyoda") => {
                    eprintln!(
                        "[transpose] VLM failed ({reason}); using Gyoda reference extraction"
                    );
                    Some(vlm::gyoda_reference(image_width, image_height))
                }
                Some(sample_name @ ("park" | "trail")) => {
                    eprintln!(
                        "[transpose] VLM failed ({reason}); using sample fallback for {sample_name}"
                    );
                    Some(fallback(Some(sample_name), image_width, image_height))
                }
                _ => None,
            };
            match fallback_extraction {
                Some(extraction) => {
                    let engine_name = match options.sample {
                        Some("gyoda") => "gyoda-reference".to_string(),
                        Some(sample_name) => format!("{sample_name}-fallback"),
                        None => "reference".to_string(),
                    };
                    let detail = format!("VLM unavailable: {reason}");
                    (extraction, engine_name, detail)
                }
                None => return Err(format!("VLM extraction failed: {reason}")),
            }
        }
    };

    let transform = GeoTransform::from_anchors(options.anchors)?;
    let (nodes, edges) = build_geo_nodes_and_edges(&extraction, &transform);

    let source = if engine == "vlm" {
        "vlm-scan"
    } else {
        "reference-scan"
    };
    let anchor_gps = (first_anchor.gps[0], first_anchor.gps[1]);

    let (cypher, map_id) = if let Some(database_path) = options.db_path {
        let database = open(database_path)?;
        let statements = insert_scanned_graph(
            &database,
            &extraction,
            &transform,
            anchor_gps,
            source,
            None,
            options.scenario,
        )?;
        (statements, Some(options.scenario.to_string()))
    } else {
        let temporary_path = std::env::temp_dir().join(format!(
            "trailgraph-notebook-{}.rl",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or(0)
        ));
        let database = open(temporary_path.to_str().unwrap_or("trailgraph-tmp.rl"))?;
        let statements = insert_scanned_graph(
            &database,
            &extraction,
            &transform,
            anchor_gps,
            source,
            None,
            options.scenario,
        )?;
        let _ = std::fs::remove_file(&temporary_path);
        (statements, None)
    };

    Ok(TransposeResult {
        extraction,
        transform,
        nodes,
        edges,
        cypher,
        map_id,
        engine,
        engine_detail,
    })
}

fn build_geo_nodes_and_edges(
    extraction: &Extraction,
    transform: &GeoTransform,
) -> (Vec<GeoNode>, Vec<GeoEdge>) {
    let mut nodes = Vec::new();
    for landmark in &extraction.landmarks {
        let (latitude, longitude) = transform.apply((landmark.x, landmark.y));
        nodes.push(GeoNode {
            id: landmark.id.clone(),
            name: landmark.name.clone().unwrap_or_else(|| landmark.id.clone()),
            kind: landmark.kind.clone().unwrap_or_else(|| "waypoint".into()),
            lat: latitude,
            lon: longitude,
            is_goal: false,
        });
    }
    for junction in &extraction.junctions {
        let (latitude, longitude) = transform.apply((junction.x, junction.y));
        nodes.push(GeoNode {
            id: junction.id.clone(),
            name: junction.id.clone(),
            kind: "junction".into(),
            lat: latitude,
            lon: longitude,
            is_goal: false,
        });
    }

    let mut edges = Vec::new();
    for path_segment in &extraction.paths {
        let points: Vec<[f64; 2]> = path_segment
            .points
            .as_ref()
            .map(|points| {
                points
                    .iter()
                    .map(|point| {
                        let (latitude, longitude) = transform.apply((point[0], point[1]));
                        [latitude, longitude]
                    })
                    .collect()
            })
            .unwrap_or_default();
        edges.push(GeoEdge {
            from_id: path_segment.from.clone(),
            to_id: path_segment.to.clone(),
            points,
            kind: path_segment.kind.clone().unwrap_or_else(|| "path".into()),
            difficulty: path_segment
                .difficulty
                .clone()
                .unwrap_or_else(|| "easy".into()),
        });
    }
    (nodes, edges)
}

fn infer_sample_name(image_path: &str) -> Option<String> {
    Path::new(image_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| {
            let lower = stem.to_lowercase();
            if lower.contains("gyoda") {
                "gyoda"
            } else if lower.contains("park") {
                "park"
            } else if lower.contains("trail") {
                "trail"
            } else {
                ""
            }
        })
        .filter(|sample| !sample.is_empty())
        .map(str::to_string)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let byte_0 = chunk[0] as u32;
        let byte_1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let byte_2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (byte_0 << 16) | (byte_1 << 8) | byte_2;
        output.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        output.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            output.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}
