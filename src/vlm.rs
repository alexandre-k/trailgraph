//! Vision-language model (VLM) extraction for map photos.
//!
//! `call_vlm` sends the image + prompt to OpenRouter / llama-server, repairs
//! truncated JSON when needed, builds landmarks / junctions / paths, then
//! bridges disconnected components with Union-Find.
//!
//! `fallback` returns a tiny demo graph for sample park/trail boards only.

use crate::graph::Extraction;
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

struct UnionFind {
    parent: HashMap<String, String>,
    rank: HashMap<String, u32>,
}

impl UnionFind {
    fn new(ids: &[String]) -> Self {
        let mut parent = HashMap::new();
        let mut rank = HashMap::new();
        for id in ids {
            parent.insert(id.clone(), id.clone());
            rank.insert(id.clone(), 0);
        }
        Self { parent, rank }
    }

    fn find(&mut self, node_id: &str) -> String {
        let parent_id = self
            .parent
            .get(node_id)
            .cloned()
            .unwrap_or_else(|| node_id.to_string());
        if parent_id != node_id {
            let root = self.find(&parent_id);
            self.parent.insert(node_id.to_string(), root.clone());
            root
        } else {
            parent_id
        }
    }

    fn union(&mut self, left_id: &str, right_id: &str) {
        let left_root = self.find(left_id);
        let right_root = self.find(right_id);
        if left_root == right_root {
            return;
        }
        let left_rank = *self.rank.get(&left_root).unwrap_or(&0);
        let right_rank = *self.rank.get(&right_root).unwrap_or(&0);
        if left_rank < right_rank {
            self.parent.insert(left_root, right_root);
        } else if left_rank > right_rank {
            self.parent.insert(right_root, left_root);
        } else {
            self.parent.insert(right_root, left_root.clone());
            self.rank.insert(left_root, left_rank + 1);
        }
    }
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
        while output.ends_with(',') || output.ends_with(|character: char| character.is_whitespace())
        {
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

pub async fn call_vlm(
    scan_request: &ScanRequest,
    image_width: f64,
    image_height: f64,
) -> Result<Extraction, String> {
    let url = if scan_request.image_base64.starts_with("data:") {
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

    let prompt = r##"Analyze this map image (town/area map, ski piste map, hiking trail board, or transit/station diagram).
Extract a COMPLETE navigable topological network — not just isolated POIs with crow-flies lines.

Use normalized coordinates 0..1000 (x left→right, y top→bottom).

Return ONLY complete valid JSON. Keep it SHORT so it is not truncated. Prefer 2-4 intermediate points per path max.
Schema (compact):
{"you_are_here":null,"landmarks":[{"id":"p1","name":"label","type":"station|park|shop|waypoint","x":500,"y":300}],"junctions":[{"id":"j1","x":420,"y":310}],"paths":[{"from":"p1","to":"j1","kind":"road","color":"#8B7355","points":[[x,y],[x,y]]}]}
Omit difficulty (defaults easy). Max ~25 landmarks, ~20 junctions, ~40 short paths. Complete every array.

Rules:
1. landmarks = named POIs only (stations, parks, numbered stamp/rally pins). Keep Japanese labels.
2. junctions = unnamed road intersections, forks, bends. ids j1, j2, ...
3. paths = short segments between node IDs with few intermediate points.
4. Prefer ink-following short segments. Single connected component."##;

    let model = std::env::var("VLM_MODEL").unwrap_or_else(|_| "qwen2.5-vl-3b".into());
    let endpoint = std::env::var("VLM_ENDPOINT")
        .unwrap_or_else(|_| "https://llama.packetwraith.site/v1/chat/completions".into());
    let api_key = scan_request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("VLM_API_KEY").ok())
        .unwrap_or_default();

    let mut body = json!({
        "model": model,
        "temperature": 0.0,
        "max_tokens": 8192,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": prompt},
                {"type": "image_url", "image_url": {"url": url}}
            ]
        }]
    });

    if endpoint.contains("openrouter.ai") {
        body["reasoning"] = json!({ "effort": "low" });
        body["response_format"] = json!({ "type": "json_object" });
    }

    eprintln!("[VLM] calling {endpoint} with model={model} ...");
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;

    let mut http_request = client.post(&endpoint).json(&body);
    if !api_key.is_empty() {
        http_request = http_request.bearer_auth(api_key);
    }
    let response = http_request
        .send()
        .await
        .map_err(|e| format!("http send: {e:?}"))?;
    let status = response.status();
    let response_json: JsonValue = response
        .json()
        .await
        .map_err(|e| format!("http json ({status}): {e}"))?;
    let content = response_json["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| format!("no content in {response_json}"))?;
    eprintln!("[VLM raw]\n{content}");

    let start = content.find('{').ok_or("no json object in VLM output")?;
    let slice = &content[start..];
    let parsed: JsonValue = match serde_json::from_str(slice) {
        Ok(value) => value,
        Err(first_error) => {
            let repaired = repair_json(slice);
            eprintln!(
                "[VLM] primary parse failed ({first_error}); retrying repaired ({} chars)",
                repaired.len()
            );
            serde_json::from_str(&repaired).map_err(|second_error| {
                format!("json parse: {first_error}; repair also failed: {second_error}")
            })?
        }
    };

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

    let you_are_here = parsed["you_are_here"]
        .as_array()
        .and_then(|arr| to_px(arr.first()?, arr.get(1)?));

    let mut landmarks: Vec<(String, String, String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["landmarks"].as_array() {
        for (index, landmark_entry) in arr.iter().enumerate() {
            let Some(px) = to_px(&landmark_entry["x"], &landmark_entry["y"]) else {
                continue;
            };
            let raw_id = landmark_entry["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| landmark_entry["id"].as_i64().map(|n| n.to_string()))
                .unwrap_or_else(|| format!("p{}", index + 1));
            let type_name = landmark_entry["type"].as_str().unwrap_or("waypoint");
            let kind = match type_name {
                "toilet" | "shelter" => "amenity",
                "station" => "platform",
                "exit" => "exit",
                "lift" => "lift_top",
                "shop" | "bus_stop" => "amenity",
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

    let mut junctions: Vec<(String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["junctions"].as_array() {
        for (index, junction_entry) in arr.iter().enumerate() {
            let Some(px) = to_px(&junction_entry["x"], &junction_entry["y"]) else {
                continue;
            };
            let raw_id = junction_entry["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| junction_entry["id"].as_i64().map(|n| format!("j{n}")))
                .unwrap_or_else(|| format!("j{}", index + 1));
            junctions.push((raw_id, px));
        }
    }

    if landmarks.len() + junctions.len() < 2 {
        return Err(format!(
            "VLM returned too few nodes ({} landmarks + {} junctions)",
            landmarks.len(),
            junctions.len()
        ));
    }

    let mut node_pixels: HashMap<String, [f64; 2]> = HashMap::new();
    for (id, _, _, px) in &landmarks {
        node_pixels.insert(id.clone(), *px);
    }
    for (id, px) in &junctions {
        node_pixels.insert(id.clone(), *px);
    }
    let all_ids: Vec<String> = node_pixels.keys().cloned().collect();

    let mut paths = vec![];
    let mut union_find = UnionFind::new(&all_ids);
    if let Some(arr) = parsed["paths"].as_array() {
        for path_entry in arr {
            let (from, to, kind, color, points_raw) = if path_entry.is_array() {
                let arr = path_entry.as_array().unwrap();
                let from = arr
                    .get(0)
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| arr.get(0).and_then(|v| v.as_i64()).map(|n| n.to_string()));
                let to = arr
                    .get(1)
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| arr.get(1).and_then(|v| v.as_i64()).map(|n| n.to_string()));
                let kind = arr
                    .get(2)
                    .and_then(|v| v.as_str())
                    .unwrap_or("road")
                    .to_string();
                let color = arr.get(3).and_then(|v| v.as_str()).map(str::to_string);
                let points_raw = arr.get(4).cloned();
                (from, to, kind, color, points_raw)
            } else {
                let from = path_entry["from"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| path_entry["from"].as_i64().map(|n| n.to_string()));
                let to = path_entry["to"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| path_entry["to"].as_i64().map(|n| n.to_string()));
                let kind = path_entry["kind"].as_str().unwrap_or("road").to_string();
                let color = path_entry["color"].as_str().map(str::to_string);
                (from, to, kind, color, path_entry.get("points").cloned())
            };

            if let (Some(from), Some(to)) = (from, to) {
                if from != to && node_pixels.contains_key(&from) && node_pixels.contains_key(&to) {
                    let points: Vec<[f64; 2]> = points_raw
                        .as_ref()
                        .and_then(|v| v.as_array())
                        .map(|pts| {
                            pts.iter()
                                .filter_map(|pt| {
                                    pt.as_array().and_then(|a| to_px(a.first()?, a.get(1)?))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let difficulty = path_entry
                        .get("difficulty")
                        .and_then(|v| v.as_str())
                        .unwrap_or("easy");
                    let step_free = matches!(kind.as_str(), "road" | "walkway" | "path")
                        && difficulty == "easy";
                    union_find.union(&from, &to);
                    paths.push(json!({
                        "from": from, "to": to, "kind": kind, "difficulty": difficulty,
                        "color": color, "step_free": step_free, "points": points
                    }));
                }
            }
        }
    }

    let pixel_distance = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut components: HashMap<String, Vec<String>> = HashMap::new();
    for id in &all_ids {
        let root = union_find.find(id);
        components.entry(root).or_default().push(id.clone());
    }
    if components.len() > 1 {
        let roots: Vec<String> = components.keys().cloned().collect();
        for i in 1..roots.len() {
            let mut best = (f64::MAX, String::new(), String::new());
            for a in &components[&roots[0]] {
                for b in &components[&roots[i]] {
                    let dist = pixel_distance(node_pixels[a], node_pixels[b]);
                    if dist < best.0 {
                        best = (dist, a.clone(), b.clone());
                    }
                }
            }
            if !best.1.is_empty() {
                union_find.union(&best.1, &best.2);
                paths.push(json!({
                    "from": best.1, "to": best.2, "kind": "walkway", "difficulty": "easy",
                    "color": null, "step_free": true, "points": []
                }));
            }
        }
    }

    let mut connected: HashSet<String> = HashSet::new();
    for path in &paths {
        if let (Some(from), Some(to)) = (path["from"].as_str(), path["to"].as_str()) {
            connected.insert(from.to_string());
            connected.insert(to.to_string());
        }
    }
    for (id, _, _, px) in &landmarks {
        if !connected.contains(id) {
            let mut best = (f64::MAX, String::new());
            for (other_id, other_px) in &node_pixels {
                if other_id == id {
                    continue;
                }
                let dist = pixel_distance(*px, *other_px);
                if dist < best.0 {
                    best = (dist, other_id.clone());
                }
            }
            if !best.1.is_empty() {
                paths.push(json!({
                    "from": id, "to": best.1, "kind": "walkway", "difficulty": "easy",
                    "color": null, "step_free": true, "points": []
                }));
            }
        }
    }

    let extraction_json = json!({
        "landmarks": landmarks.iter().map(|(id, name, kind, px)| json!({
            "id": id, "name": name, "type": kind, "x": px[0], "y": px[1]
        })).collect::<Vec<_>>(),
        "junctions": junctions.iter().map(|(id, px)| json!({
            "id": id, "x": px[0], "y": px[1]
        })).collect::<Vec<_>>(),
        "paths": paths,
    });
    let mut extraction: Extraction =
        serde_json::from_value(extraction_json).map_err(|e| e.to_string())?;
    extraction.you_are_here_px = you_are_here;
    eprintln!(
        "[VLM] parsed OK: {} landmarks, {} junctions, {} paths",
        extraction.landmarks.len(),
        extraction.junctions.len(),
        extraction.paths.len()
    );
    Ok(extraction)
}

type LandmarkFraction = (&'static str, &'static str, &'static str, f64, f64);
type PathFraction = (&'static str, &'static str, f64, f64);

pub fn fallback(sample: Option<&str>, image_width: f64, image_height: f64) -> Extraction {
    let (landmarks, paths): (Vec<LandmarkFraction>, Vec<PathFraction>) = if sample == Some("trail")
    {
        (
            vec![
                ("head", "Trailhead", "waypoint", 0.15, 0.85),
                ("fork", "Trail Fork", "waypoint", 0.45, 0.55),
                ("hut", "Lookout Hut", "amenity", 0.78, 0.2),
            ],
            vec![("head", "fork", 0.30, 0.74), ("fork", "hut", 0.62, 0.40)],
        )
    } else {
        (
            vec![
                ("gate", "Main Entrance", "waypoint", 0.12, 0.82),
                ("fountain", "Fountain", "waypoint", 0.38, 0.60),
                ("wc", "Restroom", "amenity", 0.68, 0.32),
                ("cafe", "Cafe", "amenity", 0.86, 0.70),
            ],
            vec![
                ("gate", "fountain", 0.25, 0.72),
                ("fountain", "wc", 0.52, 0.45),
                ("fountain", "cafe", 0.62, 0.66),
            ],
        )
    };

    let extraction_json = json!({
        "landmarks": landmarks.iter().map(|(id, name, kind, x, y)| json!({
            "id": id, "name": name, "type": kind, "x": x * image_width, "y": y * image_height
        })).collect::<Vec<_>>(),
        "junctions": [],
        "paths": paths.iter().map(|(from, to, x, y)| json!({
            "from": from, "to": to, "kind": "path", "difficulty": "easy",
            "step_free": true, "points": [[x * image_width, y * image_height]]
        })).collect::<Vec<_>>(),
    });
    let mut extraction: Extraction = serde_json::from_value(extraction_json).unwrap();
    extraction.you_are_here_px = extraction
        .landmarks
        .first()
        .map(|landmark| [landmark.x, landmark.y]);
    extraction
}

/// Deterministic reference road network for the Gyoda Park stamp-rally board.
///
/// The screenshot is a stylised paper map, so this fallback is used when no
/// vision endpoint is configured. Coordinates are expressed in the cropped
/// 1580x1030 board and scaled to the image actually passed to the pipeline.
pub fn gyoda_reference(image_width: f64, image_height: f64) -> Extraction {
    const BOARD_WIDTH: f64 = 1580.0;
    const BOARD_HEIGHT: f64 = 1030.0;

    let point = |x: f64, y: f64| -> [f64; 2] {
        [
            x / BOARD_WIDTH * image_width,
            y / BOARD_HEIGHT * image_height,
        ]
    };

    let landmarks = vec![
        ("gyoda", "行田公園", "park", 185.0, 300.0),
        ("tsukada", "塚田駅", "station", 750.0, 150.0),
        ("shinfuna", "新船橋駅", "station", 640.0, 840.0),
        ("natsumidai", "夏見台近隣公園", "park", 1400.0, 265.0),
        ("haiei", "八栄小学校", "waypoint", 1365.0, 895.0),
        ("funajhs", "船橋中学校", "waypoint", 990.0, 955.0),
        ("funahosp", "船橋総合病院", "waypoint", 695.0, 835.0),
        ("aeon", "イオンモール船橋", "shop", 360.0, 865.0),
        ("kitahoncho", "北本町公園", "park", 710.0, 630.0),
        ("dcm", "DCM", "shop", 340.0, 635.0),
    ];

    let junctions = vec![
        ("j_gyoda_north", 300.0, 200.0),
        ("j_gyoda_east", 420.0, 330.0),
        ("j_gyoda_south", 260.0, 520.0),
        ("j_suwa", 430.0, 440.0),
        ("j_tsukada_south", 720.0, 300.0),
        ("j_tsukada_east", 900.0, 200.0),
        ("j_rail_mid", 690.0, 500.0),
        ("j_rail_low", 660.0, 700.0),
        ("j_shinfuna_north", 650.0, 780.0),
        ("j_aeon_west", 300.0, 780.0),
        ("j_aeon_north", 380.0, 750.0),
        ("j_dcm_south", 380.0, 720.0),
        ("j_kitahoncho_w", 560.0, 650.0),
        ("j_kitahoncho_e", 850.0, 640.0),
        ("j_hosp_w", 650.0, 820.0),
        ("j_hosp_e", 820.0, 820.0),
        ("j_funajhs_w", 880.0, 900.0),
        ("j_funajhs_e", 1050.0, 940.0),
        ("j_natsumidai_w", 1150.0, 280.0),
        ("j_natsumidai_s", 1300.0, 500.0),
        ("j_haiei_n", 1350.0, 720.0),
        ("j_haiei_w", 1200.0, 850.0),
        ("j_nishijin", 1050.0, 790.0),
        ("j_mid_east", 1000.0, 550.0),
        ("j_central", 950.0, 450.0),
        ("j_north_central", 900.0, 350.0),
    ];

    let paths: Vec<(&str, &str, Vec<(f64, f64)>)> = vec![
        (
            "tsukada",
            "shinfuna",
            vec![
                (720.0, 300.0),
                (690.0, 500.0),
                (660.0, 700.0),
                (650.0, 780.0),
            ],
        ),
        (
            "tsukada",
            "natsumidai",
            vec![
                (900.0, 200.0),
                (900.0, 350.0),
                (950.0, 450.0),
                (1000.0, 550.0),
                (1150.0, 280.0),
            ],
        ),
        (
            "gyoda",
            "j_tsukada_south",
            vec![(420.0, 330.0), (430.0, 440.0)],
        ),
        ("gyoda", "j_gyoda_south", vec![(260.0, 520.0)]),
        (
            "j_gyoda_south",
            "kitahoncho",
            vec![(380.0, 720.0), (340.0, 635.0), (560.0, 650.0)],
        ),
        (
            "aeon",
            "j_shinfuna_north",
            vec![(380.0, 750.0), (650.0, 780.0)],
        ),
        ("aeon", "j_dcm_south", vec![(380.0, 750.0)]),
        ("dcm", "kitahoncho", vec![(560.0, 650.0)]),
        (
            "kitahoncho",
            "j_mid_east",
            vec![(850.0, 640.0), (1000.0, 550.0)],
        ),
        (
            "shinfuna",
            "funajhs",
            vec![(650.0, 820.0), (820.0, 820.0), (880.0, 900.0)],
        ),
        ("shinfuna", "funahosp", vec![(650.0, 820.0)]),
        (
            "funahosp",
            "j_nishijin",
            vec![(820.0, 820.0), (1050.0, 790.0)],
        ),
        ("funajhs", "j_funajhs_e", vec![(1050.0, 940.0)]),
        ("j_nishijin", "haiei", vec![(1200.0, 850.0)]),
        ("j_nishijin", "j_haiei_w", vec![(1200.0, 850.0)]),
        ("natsumidai", "j_natsumidai_s", vec![(1300.0, 500.0)]),
        ("j_natsumidai_s", "j_haiei_n", vec![(1350.0, 720.0)]),
        ("j_haiei_n", "haiei", vec![(1200.0, 850.0)]),
        ("j_mid_east", "j_natsumidai_w", vec![(1150.0, 280.0)]),
        ("j_central", "j_mid_east", vec![(1000.0, 550.0)]),
        ("j_north_central", "j_tsukada_east", vec![]),
        ("j_tsukada_east", "j_tsukada_south", vec![(720.0, 300.0)]),
        ("j_gyoda_north", "gyoda", vec![]),
        ("j_gyoda_north", "j_suwa", vec![]),
        ("j_suwa", "j_tsukada_south", vec![]),
        ("j_rail_mid", "j_kitahoncho_w", vec![]),
        ("j_rail_low", "j_hosp_w", vec![]),
        ("j_kitahoncho_w", "j_hosp_w", vec![]),
    ];

    let landmark_json: Vec<JsonValue> = landmarks
        .iter()
        .map(|(id, name, kind, x, y)| {
            let pixel = point(*x, *y);
            json!({"id": id, "name": name, "type": kind, "x": pixel[0], "y": pixel[1]})
        })
        .collect();
    let junction_json: Vec<JsonValue> = junctions
        .iter()
        .map(|(id, x, y)| {
            let pixel = point(*x, *y);
            json!({"id": id, "x": pixel[0], "y": pixel[1]})
        })
        .collect();
    let path_json: Vec<JsonValue> = paths
        .iter()
        .map(|(from, to, points)| {
            let pixel_points: Vec<[f64; 2]> = points.iter().map(|(x, y)| point(*x, *y)).collect();
            json!({
                "from": from,
                "to": to,
                "kind": "road",
                "difficulty": "easy",
                "step_free": true,
                "points": pixel_points
            })
        })
        .collect();

    let extraction_json = json!({
        "landmarks": landmark_json,
        "junctions": junction_json,
        "paths": path_json,
    });
    let mut extraction: Extraction = serde_json::from_value(extraction_json).unwrap();
    extraction.you_are_here_px = extraction
        .landmarks
        .first()
        .map(|landmark| [landmark.x, landmark.y]);
    extraction
}
