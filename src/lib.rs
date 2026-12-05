//! TrailGraph library: graph layer, VLM extraction, and high-level map transposition.
//!
//! Used by the axum binary (`src/main.rs`) and by interactive notebooks
//! (`notebooks/test_transpose.ipynb` via the `evcxr` Rust kernel).

pub mod graph;
pub mod vlm;

pub use graph::{
    haversine, pixel_to_gps, AffineTransform, Extraction, GraphEdge, GraphNode, GraphResult,
};
pub use vlm::{call_vlm, fallback, ScanRequest};

use graph::{insert_scanned_graph, open};
use serde::Serialize;
use std::path::Path;

/// Full result of a map transposition pipeline run.
#[derive(Debug, Clone, Serialize)]
pub struct TransposeResult {
    pub extraction: Extraction,
    pub transform: AffineTransform,
    pub nodes: Vec<GeoNode>,
    pub edges: Vec<GeoEdge>,
    pub cypher: Vec<String>,
    pub map_id: Option<String>,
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

/// High-level entry point for interactive testing (notebooks, scripts).
pub async fn transpose_map_from_file(
    image_path: &str,
    anchor1_px: [f64; 2],
    anchor1_gps: [f64; 2],
    anchor2_px: [f64; 2],
    anchor2_gps: [f64; 2],
    db_path: Option<&str>,
) -> Result<TransposeResult, String> {
    let path = Path::new(image_path);
    if !path.exists() {
        return Err(format!("image not found: {image_path}"));
    }

    let bytes = std::fs::read(path).map_err(|e| format!("read image: {e}"))?;
    let image_base64 = base64_encode(&bytes);
    let (image_width, image_height) = (1024.0_f64, 768.0_f64);

    let sample_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| {
            if s.contains("park") {
                "park"
            } else if s.contains("trail") {
                "trail"
            } else {
                ""
            }
        })
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let scan_request = ScanRequest {
        image_base64,
        anchor1_px: Some(anchor1_px),
        anchor1_gps,
        anchor2_px: Some(anchor2_px),
        anchor2_gps: Some(anchor2_gps),
        scale_m_per_px: None,
        goal: None,
        api_key: None,
        img_w: Some(image_width),
        img_h: Some(image_height),
        sample: sample_name.clone(),
    };

    let extraction = match call_vlm(&scan_request, image_width, image_height).await {
        Ok(e) => e,
        Err(reason) => {
            if let Some(ref sample) = sample_name {
                eprintln!("[transpose] VLM failed ({reason}); using fallback for sample={sample}");
                fallback(Some(sample.as_str()), image_width, image_height)
            } else {
                return Err(format!("VLM extraction failed: {reason}"));
            }
        }
    };

    let transform = pixel_to_gps(
        (anchor1_px[0], anchor1_px[1]),
        (anchor1_gps[0], anchor1_gps[1]),
        (anchor2_px[0], anchor2_px[1]),
        (anchor2_gps[0], anchor2_gps[1]),
    )?;

    let mut nodes = Vec::new();
    for landmark in &extraction.landmarks {
        let (lat, lon) = transform.apply((landmark.x, landmark.y));
        nodes.push(GeoNode {
            id: landmark.id.clone(),
            name: landmark.name.clone().unwrap_or_else(|| landmark.id.clone()),
            kind: landmark.kind.clone().unwrap_or_else(|| "waypoint".into()),
            lat,
            lon,
            is_goal: false,
        });
    }
    for junction in &extraction.junctions {
        let (lat, lon) = transform.apply((junction.x, junction.y));
        nodes.push(GeoNode {
            id: junction.id.clone(),
            name: junction.id.clone(),
            kind: "junction".into(),
            lat,
            lon,
            is_goal: false,
        });
    }

    let mut edges = Vec::new();
    for path_seg in &extraction.paths {
        let points: Vec<[f64; 2]> = path_seg
            .points
            .as_ref()
            .map(|pts| {
                pts.iter()
                    .map(|p| {
                        let (lat, lon) = transform.apply((p[0], p[1]));
                        [lat, lon]
                    })
                    .collect()
            })
            .unwrap_or_default();
        edges.push(GeoEdge {
            from_id: path_seg.from.clone(),
            to_id: path_seg.to.clone(),
            points,
            kind: path_seg.kind.clone().unwrap_or_else(|| "path".into()),
            difficulty: path_seg.difficulty.clone().unwrap_or_else(|| "easy".into()),
        });
    }

    let (cypher, map_id) = if let Some(db) = db_path {
        let database = open(db)?;
        let statements = insert_scanned_graph(
            &database,
            &extraction,
            &transform,
            (anchor1_gps[0], anchor1_gps[1]),
            "notebook-scan",
            None,
            "scan",
        )?;
        (statements, Some("scan".to_string()))
    } else {
        let tmp = std::env::temp_dir().join(format!(
            "trailgraph-notebook-{}.rl",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        ));
        let database = open(tmp.to_str().unwrap_or("trailgraph-tmp.rl"))?;
        let statements = insert_scanned_graph(
            &database,
            &extraction,
            &transform,
            (anchor1_gps[0], anchor1_gps[1]),
            "notebook-scan",
            None,
            "scan",
        )?;
        let _ = std::fs::remove_file(&tmp);
        (statements, None)
    };

    Ok(TransposeResult {
        extraction,
        transform,
        nodes,
        edges,
        cypher,
        map_id,
    })
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    ;
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
