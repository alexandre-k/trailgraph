//! TrailGraph core library: VLM + Classical CV map extraction, pixel-to-GPS affine
//! transposition, and RelateDB Cypher generation.

pub mod graph;
pub mod skeleton;
pub mod vlm;

pub use image;

use base64::Engine;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::Path;

/// 2D similarity/affine transform mapping pixel `(x, y)` to `(lat, lon)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AffineTransform {
    pub origin_px: [f64; 2],
    pub origin_gps: [f64; 2],
    /// 2x2 matrix mapping `[dx_px, dy_px]` -> `[d_east_m, d_north_m]`
    pub scale_rotate: [[f64; 2]; 2],
    /// Meters per degree of latitude (~111,320 m)
    pub latitude_scale: f64,
    /// Meters per degree of longitude (`111,320 * cos(lat)`)
    pub longitude_scale: f64,
}

impl AffineTransform {
    pub fn apply(&self, px: (f64, f64)) -> (f64, f64) {
        let dx = px.0 - self.origin_px[0];
        let dy = px.1 - self.origin_px[1];
        let d_east = self.scale_rotate[0][0] * dx + self.scale_rotate[0][1] * dy;
        let d_north = self.scale_rotate[1][0] * dx + self.scale_rotate[1][1] * dy;
        let lat = self.origin_gps[0] + (d_north / self.latitude_scale);
        let lon = self.origin_gps[1] + (d_east / self.longitude_scale);
        (lat, lon)
    }
}

/// Calibrate a similarity transform (uniform scale + rotation + translation) from two anchor points.
pub fn pixel_to_gps(
    anchor1_px: (f64, f64),
    anchor1_gps: (f64, f64),
    anchor2_px: (f64, f64),
    anchor2_gps: (f64, f64),
) -> Result<AffineTransform, String> {
    let dx_px = anchor2_px.0 - anchor1_px.0;
    let dy_px = anchor2_px.1 - anchor1_px.1;
    let px_dist_sq = dx_px * dx_px + dy_px * dy_px;
    if px_dist_sq < 1e-6 {
        return Err("anchor pixel coordinates must be distinct".into());
    }

    let mid_lat_rad = ((anchor1_gps.0 + anchor2_gps.0) * 0.5).to_radians();
    let latitude_scale = 111_320.0;
    let longitude_scale = 111_320.0 * mid_lat_rad.cos().max(1e-4);

    let d_east = (anchor2_gps.1 - anchor1_gps.1) * longitude_scale;
    let d_north = (anchor2_gps.0 - anchor1_gps.0) * latitude_scale;

    // Solve similarity matrix [[a, -b], [b, a]] * [dx_px, dy_px]^T = [d_east, d_north]^T
    let a = (d_east * dx_px + d_north * dy_px) / px_dist_sq;
    let b = (d_north * dx_px - d_east * dy_px) / px_dist_sq;

    Ok(AffineTransform {
        origin_px: [anchor1_px.0, anchor1_px.1],
        origin_gps: [anchor1_gps.0, anchor1_gps.1],
        scale_rotate: [[a, -b], [b, a]],
        latitude_scale,
        longitude_scale,
    })
}

/// Encode an image file as a base64 JPEG resized to `max_dim` on its longest side,
/// returning `(base64_jpeg, original_width, original_height)`.
pub fn encode_vlm_image<P: AsRef<Path>>(
    path: P,
    max_dim: u32,
) -> Result<(String, u32, u32), String> {
    let img = image::open(&path).map_err(|e| format!("open image: {e}"))?;
    let (orig_w, orig_h) = (img.width(), img.height());
    let resized = if orig_w.max(orig_h) > max_dim {
        img.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        img
    };
    let mut buf = Cursor::new(Vec::new());
    resized
        .to_rgb8()
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .map_err(|e| format!("encode jpeg: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok((b64, orig_w, orig_h))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranspositionResult {
    pub extraction: graph::Extraction,
    pub nodes: Vec<GeoNode>,
    pub cypher: Vec<String>,
}

/// End-to-end helper: extract traversable graph from a map image file, project to GPS,
/// and emit RelateDB Cypher statements.
pub async fn transpose_map_from_file<P: AsRef<Path>>(
    path: P,
    anchor1_px: [f64; 2],
    anchor1_gps: [f64; 2],
    anchor2_px: [f64; 2],
    anchor2_gps: [f64; 2],
    goal: Option<String>,
) -> Result<TranspositionResult, String> {
    let path_ref = path.as_ref();
    let (image_base64, orig_w, orig_h) = if path_ref.extension().is_some_and(|e| e == "svg") {
        let raw = std::fs::read(path_ref).map_err(|e| format!("read svg: {e}"))?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        (format!("data:image/svg+xml;base64,{b64}"), 1000, 1000)
    } else {
        encode_vlm_image(path_ref, 896)?
    };

    let req = vlm::ScanRequest {
        image_base64,
        anchor1_px: Some(anchor1_px),
        anchor1_gps,
        anchor2_px: Some(anchor2_px),
        anchor2_gps: Some(anchor2_gps),
        scale_m_per_px: None,
        goal,
        api_key: None,
        img_w: Some(orig_w as f64),
        img_h: Some(orig_h as f64),
        sample: None,
    };

    let extraction = vlm::call_vlm(&req, orig_w as f64, orig_h as f64).await?;
    let transform = pixel_to_gps(
        (anchor1_px[0], anchor1_px[1]),
        (anchor1_gps[0], anchor1_gps[1]),
        (anchor2_px[0], anchor2_px[1]),
        (anchor2_gps[0], anchor2_gps[1]),
    )?;

    let mut nodes = Vec::new();
    let mut cypher = Vec::new();

    for lm in &extraction.landmarks {
        let (lat, lon) = transform.apply((lm.x, lm.y));
        let lm_name = lm.name.clone().unwrap_or_else(|| lm.id.clone());
        let lm_kind = lm.kind.as_deref().unwrap_or("waypoint");
        nodes.push(GeoNode {
            id: lm.id.clone(),
            name: lm_name.clone(),
            kind: lm_kind.to_string(),
            lat,
            lon,
        });
        let esc_name = lm_name.replace('\'', "\\'");
        cypher.push(format!(
            "MERGE (n:Landmark {{id: '{}'}}) SET n.name = '{}', n.type = '{}', n.lat = {:.7}, n.lon = {:.7};",
            lm.id, esc_name, lm_kind, lat, lon
        ));
    }

    for j in &extraction.junctions {
        let (lat, lon) = transform.apply((j.x, j.y));
        nodes.push(GeoNode {
            id: j.id.clone(),
            name: j.id.clone(),
            kind: "junction".into(),
            lat,
            lon,
        });
        cypher.push(format!(
            "MERGE (j:Junction {{id: '{}'}}) SET j.lat = {:.7}, j.lon = {:.7};",
            j.id, lat, lon
        ));
    }

    for p in &extraction.paths {
        let gps_pts: Vec<[f64; 2]> = p
            .points
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|&[x, y]| {
                let (lat, lon) = transform.apply((x, y));
                [lat, lon]
            })
            .collect();
        let pts_json = serde_json::to_string(&gps_pts).unwrap_or_else(|_| "[]".into());
        let kind = p.kind.as_deref().unwrap_or("path");
        let difficulty = p.difficulty.as_deref().unwrap_or("easy");
        let step_free = p.step_free.unwrap_or(true);
        cypher.push(format!(
            "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) MERGE (a)-[r:PATH {{kind: '{}'}}]->(b) SET r.difficulty = '{}', r.step_free = {}, r.waypoints = '{}';",
            p.from, p.to, kind, difficulty, step_free, pts_json
        ));
    }

    Ok(TranspositionResult {
        extraction,
        nodes,
        cypher,
    })
}
