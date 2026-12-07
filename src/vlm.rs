//! Hybrid VLM + Classical CV map extraction.
//!
//! 1. VLM (Gemma 3) extracts `map_bbox`, semantic `landmarks`, and `style_seeds`
//!    (sample points placed directly on visible roads, park paths, station corridors, or ski runs).
//! 2. `crate::skeleton::extract_skeleton_graph` samples the local Lab color at those seeds
//!    within `map_bbox`, masks and thins the path ribbons to a 1-pixel centerline, and vectorizes
//!    clustered junctions and A*-bridged edges.
//! 3. Each VLM landmark is snapped onto the nearest skeleton node or segment.

use crate::graph::Extraction;
use crate::skeleton::{SkelEdge, SkelNode, extract_skeleton_graph};
use image::DynamicImage;
use serde::Deserialize;
use serde_json::{Value as JsonValue, json};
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

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let clean: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in clean.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return Err(format!("invalid base64 byte: {b}")),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn decode_scan_image(image_base64: &str) -> Result<DynamicImage, String> {
    let raw_b64 = match image_base64.split_once(",") {
        Some((_, payload)) if image_base64.starts_with("data:") => payload,
        _ => image_base64,
    };
    let bytes = base64_decode(raw_b64)?;
    image::load_from_memory(&bytes).map_err(|e| format!("decode image: {e}"))
}

fn repair_json(input: &str) -> String {
    let mut output = input.trim().to_string();
    {
        let mut inside_string = false;
        let mut escape_next = false;
        for character in output.chars() {
            if inside_string {
                if escape_next {
                    escape_next = false;
                } else if character == '\\' {
                    escape_next = true;
                } else if character == '"' {
                    inside_string = false;
                }
            } else if character == '"' {
                inside_string = true;
            }
        }
        if inside_string {
            output.push('"');
        }
    }
    let mut last_good = 0usize;
    let mut brace_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut inside_string = false;
    let mut escape_next = false;
    let bytes = output.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let character = bytes[index] as char;
        if inside_string {
            if escape_next {
                escape_next = false;
            } else if character == '\\' {
                escape_next = true;
            } else if character == '"' {
                inside_string = false;
            }
            index += 1;
            continue;
        }
        match character {
            '"' => inside_string = true,
            '{' => brace_depth += 1,
            '}' => {
                brace_depth -= 1;
                if brace_depth >= 0 && bracket_depth >= 0 {
                    last_good = index + 1;
                }
            }
            '[' => bracket_depth += 1,
            ']' => {
                bracket_depth -= 1;
                if brace_depth >= 0 && bracket_depth >= 0 {
                    last_good = index + 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    if brace_depth != 0 || bracket_depth != 0 {
        if last_good > 0 && last_good < output.len() {
            output.truncate(last_good);
        }
        while output.ends_with(',') || output.ends_with(|c: char| c.is_whitespace()) {
            output.pop();
        }
        brace_depth = 0;
        bracket_depth = 0;
        inside_string = false;
        escape_next = false;
        for character in output.chars() {
            if inside_string {
                if escape_next {
                    escape_next = false;
                } else if character == '\\' {
                    escape_next = true;
                } else if character == '"' {
                    inside_string = false;
                }
                continue;
            }
            match character {
                '"' => inside_string = true,
                '{' => brace_depth += 1,
                '}' => brace_depth -= 1,
                '[' => bracket_depth += 1,
                ']' => bracket_depth -= 1,
                _ => {}
            }
        }
        for _ in 0..bracket_depth.max(0) {
            output.push(']');
        }
        for _ in 0..brace_depth.max(0) {
            output.push('}');
        }
    }
    output
}

fn extract_first_json_object(input: &str) -> Option<&str> {
    let start = input.find('{')?;
    let mut depth = 0i32;
    let mut inside_string = false;
    let mut escape_next = false;

    for (offset, ch) in input[start..].char_indices() {
        if inside_string {
            if escape_next {
                escape_next = false;
            } else if ch == '\\' {
                escape_next = true;
            } else if ch == '"' {
                inside_string = false;
            }
            continue;
        }
        match ch {
            '"' => inside_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&input[start..start + offset + ch.len_utf8()]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_vlm_json(content: &str, tag: &str) -> Result<JsonValue, String> {
    if let Some(exact_object) = extract_first_json_object(content)
        && let Ok(value) = serde_json::from_str(exact_object)
    {
        return Ok(value);
    }

    let start = content
        .find('{')
        .ok_or_else(|| format!("[{tag}] no json object in VLM output"))?;
    let slice = &content[start..];
    match serde_json::from_str(slice) {
        Ok(value) => Ok(value),
        Err(first_error) => {
            let repaired = repair_json(slice);
            eprintln!(
                "[VLM:{tag}] primary parse failed ({first_error}); retrying repaired ({} chars)",
                repaired.len()
            );
            serde_json::from_str(&repaired).map_err(|second_error| {
                format!("[{tag}] json parse: {first_error}; repair failed: {second_error}")
            })
        }
    }
}

async fn query_vlm(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: &str,
    model: &str,
    image_url: &str,
    prompt: &str,
    max_tokens: u32,
    tag: &str,
) -> Result<JsonValue, String> {
    let body = json!({
        "model": model,
        "temperature": 0.0,
        "max_tokens": max_tokens,
        "repeat_penalty": 1.05,
        "response_format": { "type": "json_object" },
        "messages": [{
            "role": "user",
            "content": [
                {"type": "image_url", "image_url": {"url": image_url}},
                {"type": "text", "text": prompt}
            ]
        }]
    });

    eprintln!("[VLM:{tag}] calling {endpoint} with model={model} ...");
    let mut http_request = client.post(endpoint).json(&body);
    if !api_key.is_empty() {
        http_request = http_request.bearer_auth(api_key);
    }
    let response = http_request
        .send()
        .await
        .map_err(|e| format!("[{tag}] http send: {e:?}"))?;
    let status = response.status();
    let response_json: JsonValue = response
        .json()
        .await
        .map_err(|e| format!("[{tag}] http json ({status}): {e}"))?;
    let content = response_json["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| format!("[{tag}] no content in {response_json}"))?;
    eprintln!("[VLM:{tag} raw]\n{content}");
    parse_vlm_json(content, tag)
}

/// Closest point on segment AB to P, returning `(closest_xy, distance)`.
fn point_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> ([f64; 2], f64) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-9 {
        return (a, (p[0] - a[0]).hypot(p[1] - a[1]));
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    let proj = [a[0] + t * dx, a[1] + t * dy];
    (proj, (p[0] - proj[0]).hypot(p[1] - proj[1]))
}

pub async fn call_vlm(
    scan_request: &ScanRequest,
    image_width: f64,
    image_height: f64,
) -> Result<Extraction, String> {
    let image_url = if scan_request.image_base64.starts_with("data:") {
        scan_request.image_base64.clone()
    } else {
        let mime_type = if scan_request.image_base64.starts_with("iVBORw0KGgo") {
            "image/png"
        } else if scan_request.image_base64.starts_with("UklGR") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        format!("data:{mime_type};base64,{}", scan_request.image_base64)
    };

    let model = std::env::var("VLM_MODEL").unwrap_or_else(|_| "gemma-3-12b-it-Q4_K_M".into());
    let endpoint = std::env::var("VLM_ENDPOINT")
        .unwrap_or_else(|_| "http://127.0.0.1:9931/v1/chat/completions".into());

    let api_key = scan_request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("VLM_API_KEY").ok())
        .unwrap_or_default();

    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(380))
        .build()
        .map_err(|e| e.to_string())?;

    let prompt = r##"Analyze this map image and extract the primary map bounding box, landmarks, and sample points sitting directly on traversable paths.
Coordinate system: normalized integers 0..1000 where "x" is horizontal (0=left, 1000=right) and "y" is vertical (0=top, 1000=bottom). Do NOT swap x and y.

Rules:
1. "map_bbox": [xmin, ymin, xmax, ymax] tightly enclosing ONLY the main map area (exclude legend tables, title headers, outer sign borders/trees, and disconnected inset maps like "Back Bowl").
2. "landmarks": Every named place, park, plaza, station, exit, lift terminal, trailhead, or numbered course marker inside "map_bbox", centered on its icon/pin.
3. "style_seeds": Pick 4 to 8 sample points inside "map_bbox" whose (x, y) coordinates fall squarely inside the colored ribbon or line of the traversable routes (e.g. grey road, tan park footpath, colored subway line, green/red/blue/black ski run, or orange/red lift line).
  - NEVER place a seed on white snow, background paper, rivers/water, trees, or text labels.
  - "kind": "road", "walkway", "ski_run", or "lift"
  - "color": "green", "red", "black", "blue", "yellow", "orange", or null

Return ONLY valid JSON without markdown fences:
{
  "map_bbox": [0, 0, 1000, 1000],
  "you_are_here": {"x": <0..1000>, "y": <0..1000>} or null,
  "landmarks": [{"id": "p1", "name": "<label>", "type": "station|park|shop|exit|lift|toilet|waypoint", "x": <0..1000>, "y": <0..1000>}],
  "style_seeds": [{"kind": "road|walkway|ski_run|lift", "color": null, "x": <0..1000>, "y": <0..1000>}]
}"##;

    let parsed = query_vlm(
        &client,
        &endpoint,
        &api_key,
        &model,
        &image_url,
        prompt,
        2048,
        "grounding",
    )
    .await?;

    let to_px = |x_value: &JsonValue, y_value: &JsonValue| -> Option<[f64; 2]> {
        let mut x = x_value.as_f64()?;
        let mut y = y_value.as_f64()?;
        if x <= 1.0 && y <= 1.0 {
            x *= image_width;
            y *= image_height;
        } else if x <= 1000.0 && y <= 1000.0 && (image_width != 1000.0 || image_height != 1000.0) {
            x = (x / 1000.0) * image_width;
            y = (y / 1000.0) * image_height;
        }
        ((0.0..=image_width).contains(&x) && (0.0..=image_height).contains(&y)).then_some([x, y])
    };

    let bbox_full = if let Some(arr) = parsed["map_bbox"].as_array()
        && arr.len() == 4
        && let (Some(p0), Some(p1)) = (to_px(&arr[0], &arr[1]), to_px(&arr[2], &arr[3]))
        && (p1[0] - p0[0]) > image_width * 0.2
        && (p1[1] - p0[1]) > image_height * 0.2
    {
        [p0[0], p0[1], p1[0], p1[1]]
    } else {
        [0.0, 0.0, image_width, image_height]
    };

    let you_are_here = if let Some(obj) = parsed["you_are_here"].as_object() {
        obj.get("x")
            .and_then(|x| obj.get("y").and_then(|y| to_px(x, y)))
    } else {
        parsed["you_are_here"]
            .as_array()
            .and_then(|arr| to_px(arr.first()?, arr.get(1)?))
    };

    let mut landmarks: Vec<(String, String, String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["landmarks"].as_array() {
        for (index, landmark_entry) in arr.iter().enumerate() {
            let Some(px) = to_px(&landmark_entry["x"], &landmark_entry["y"]) else {
                continue;
            };
            let raw_id = landmark_entry["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| landmark_entry["id"].as_i64().map(|n| format!("p{n}")))
                .unwrap_or_else(|| format!("p{}", index + 1));
            let type_name = landmark_entry["type"].as_str().unwrap_or("waypoint");
            let kind = match type_name {
                "toilet" | "shelter" | "shop" | "bus_stop" => "amenity",
                "station" => "platform",
                "exit" => "exit",
                "lift" => "lift_top",
                _ => "waypoint",
            };
            let name = landmark_entry["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| raw_id.clone());
            landmarks.push((raw_id, name, kind.to_string(), px));
        }
    }

    let mut seed_groups: HashMap<(String, Option<String>), Vec<[f64; 2]>> = HashMap::new();
    if let Some(arr) = parsed["style_seeds"].as_array() {
        for seed in arr {
            let Some(px) = to_px(&seed["x"], &seed["y"]) else {
                continue;
            };
            if px[0] < bbox_full[0]
                || px[0] > bbox_full[2]
                || px[1] < bbox_full[1]
                || px[1] > bbox_full[3]
            {
                continue;
            }
            let kind = seed["kind"].as_str().unwrap_or("road").to_string();
            let color = seed["color"].as_str().map(str::to_string);
            seed_groups.entry((kind, color)).or_default().push(px);
        }
    }

    let raster = decode_scan_image(&scan_request.image_base64)?;
    let (rw, rh) = (raster.width() as f64, raster.height() as f64);
    let sx = rw / image_width;
    let sy = rh / image_height;
    let inv_sx = image_width / rw;
    let inv_sy = image_height / rh;

    let crop_x = (bbox_full[0] * sx).floor().max(0.0) as u32;
    let crop_y = (bbox_full[1] * sy).floor().max(0.0) as u32;
    let crop_w = ((bbox_full[2] - bbox_full[0]) * sx)
        .ceil()
        .max(1.0)
        .min((raster.width() - crop_x) as f64) as u32;
    let crop_h = ((bbox_full[3] - bbox_full[1]) * sy)
        .ceil()
        .max(1.0)
        .min((raster.height() - crop_y) as f64) as u32;
    let roi_raster = raster.crop_imm(crop_x, crop_y, crop_w, crop_h);

    let mut all_junctions: Vec<SkelNode> = Vec::new();
    let mut all_edges: Vec<(SkelEdge, Option<String>)> = Vec::new();

    for ((kind, color), seeds_full_px) in &seed_groups {
        let seeds_roi: Vec<[f64; 2]> = seeds_full_px
            .iter()
            .map(|&[x, y]| [x * sx - crop_x as f64, y * sy - crop_y as f64])
            .collect();
        let (nodes, edges) = extract_skeleton_graph(
            &roi_raster,
            &seeds_roi,
            14.0,
            12.0,
            2.5,
            kind,
        );
        let prefix = format!("g{}_", all_junctions.len());
        for node in nodes {
            all_junctions.push(SkelNode {
                id: format!("{prefix}{}", node.id),
                x: (node.x + crop_x as f64) * inv_sx,
                y: (node.y + crop_y as f64) * inv_sy,
            });
        }
        for edge in edges {
            all_edges.push((
                SkelEdge {
                    from: format!("{prefix}{}", edge.from),
                    to: format!("{prefix}{}", edge.to),
                    kind: edge.kind,
                    mean_rgb: [128, 128, 128],
                    points: edge
                        .points
                        .into_iter()
                        .map(|[x, y]| [(x + crop_x as f64) * inv_sx, (y + crop_y as f64) * inv_sy])
                        .collect(),
                },
                color.clone(),
            ));
        }
    }

    let mut node_coords: HashMap<String, [f64; 2]> = HashMap::new();
    for j in &all_junctions {
        node_coords.insert(j.id.clone(), [j.x, j.y]);
    }
    for (id, _, _, px) in &landmarks {
        node_coords.insert(id.clone(), *px);
    }

    let max_snap_px = image_width.max(image_height) * 0.06;
    let mut paths_json = Vec::new();
    let mut connected_landmarks: HashSet<String> = HashSet::new();

    for (lm_id, _, _, lm_px) in &landmarks {
        let mut best_junc = (f64::MAX, String::new());
        for j in &all_junctions {
            let d = (lm_px[0] - j.x).hypot(lm_px[1] - j.y);
            if d < best_junc.0 {
                best_junc = (d, j.id.clone());
            }
        }
        if !best_junc.1.is_empty() && best_junc.0 <= max_snap_px * 0.45 {
            connected_landmarks.insert(lm_id.clone());
            paths_json.push(json!({
                "from": lm_id, "to": best_junc.1, "kind": "walkway", "difficulty": "easy",
                "color": null, "step_free": true, "points": []
            }));
            continue;
        }

        let mut best_seg = (f64::MAX, [0.0, 0.0], String::new());
        for (edge, _) in &all_edges {
            let Some(&a) = node_coords.get(&edge.from) else {
                continue;
            };
            let Some(&b) = node_coords.get(&edge.to) else {
                continue;
            };
            let mut poly = Vec::with_capacity(edge.points.len() + 2);
            poly.push(a);
            poly.extend_from_slice(&edge.points);
            poly.push(b);
            for win in poly.windows(2) {
                let (proj, dist) = point_to_segment(*lm_px, win[0], win[1]);
                if dist < best_seg.0 {
                    best_seg = (dist, proj, edge.from.clone());
                }
            }
        }
        if !best_seg.2.is_empty() && best_seg.0 <= max_snap_px {
            let snap_id = format!("j_snap_{lm_id}");
            all_junctions.push(SkelNode {
                id: snap_id.clone(),
                x: best_seg.1[0],
                y: best_seg.1[1],
            });
            node_coords.insert(snap_id.clone(), best_seg.1);
            connected_landmarks.insert(lm_id.clone());
            paths_json.push(json!({
                "from": lm_id, "to": snap_id, "kind": "walkway", "difficulty": "easy",
                "color": null, "step_free": true, "points": []
            }));
            paths_json.push(json!({
                "from": snap_id, "to": best_seg.2, "kind": "walkway", "difficulty": "easy",
                "color": null, "step_free": true, "points": []
            }));
        }
    }

    for (edge, color) in all_edges {
        let difficulty = match color.as_deref() {
            Some("red") => "intermediate",
            Some("black") => "hard",
            _ if edge.kind == "stairs" => "hard",
            _ => "easy",
        };
        let step_free =
            matches!(edge.kind.as_str(), "road" | "walkway" | "path") && difficulty == "easy";
        paths_json.push(json!({
            "from": edge.from,
            "to": edge.to,
            "kind": edge.kind,
            "difficulty": difficulty,
            "color": color,
            "step_free": step_free,
            "points": edge.points,
        }));
    }

    let extraction_json = json!({
        "landmarks": landmarks.iter().map(|(id, name, kind, px)| json!({
            "id": id, "name": name, "type": kind, "x": px[0], "y": px[1]
        })).collect::<Vec<_>>(),
        "junctions": all_junctions.iter().map(|j| json!({
            "id": j.id, "x": j.x, "y": j.y
        })).collect::<Vec<_>>(),
        "paths": paths_json,
    });
    let mut extraction: Extraction =
        serde_json::from_value(extraction_json).map_err(|e| e.to_string())?;
    extraction.you_are_here_px = you_are_here;
    eprintln!(
        "[VLM+CV] parsed OK: {} landmarks ({} snapped), {} skeleton junctions, {} paths",
        extraction.landmarks.len(),
        connected_landmarks.len(),
        extraction.junctions.len(),
        extraction.paths.len()
    );
    Ok(extraction)
}

/// Deterministic fallback extraction used by `src/main.rs` when the VLM server is unreachable.
pub fn fallback(sample: Option<&str>, image_width: f64, image_height: f64) -> Extraction {
    let sx = image_width / 1000.0;
    let sy = image_height / 1000.0;

    let raw_json = match sample.unwrap_or("park") {
        "ski" => json!({
            "landmarks": [
                {"id": "p1", "name": "Summit Station", "type": "lift_top", "x": 540.0 * sx, "y": 175.0 * sy},
                {"id": "p2", "name": "Mid-Mountain Lodge", "type": "amenity", "x": 495.0 * sx, "y": 460.0 * sy},
                {"id": "p3", "name": "Gondola Base", "type": "platform", "x": 585.0 * sx, "y": 685.0 * sy}
            ],
            "junctions": [
                {"id": "j1", "x": 520.0 * sx, "y": 320.0 * sy}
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
                {"id": "p1", "name": "West Entrance", "type": "exit", "x": 120.0 * sx, "y": 340.0 * sy},
                {"id": "p2", "name": "Central Plaza", "type": "waypoint", "x": 460.0 * sx, "y": 360.0 * sy},
                {"id": "p3", "name": "East Entrance", "type": "exit", "x": 800.0 * sx, "y": 340.0 * sy}
            ],
            "junctions": [
                {"id": "j1", "x": 310.0 * sx, "y": 350.0 * sy},
                {"id": "j2", "x": 630.0 * sx, "y": 350.0 * sy}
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
