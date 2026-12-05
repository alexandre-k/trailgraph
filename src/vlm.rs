//! Vision-language model (VLM) extraction for map photos.
//!
//! `call_vlm` sends the image + prompt to OpenRouter / llama-server, repairs
//! truncated JSON when needed, builds landmarks / junctions / paths, then
//! bridges disconnected components with Union-Find.
//!
//! `fallback` returns a tiny demo graph for sample park/trail boards only.

use crate::Scan;
use crate::graph::Extraction;
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Union-Find — connect path components into one navigable network
// ---------------------------------------------------------------------------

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

    fn find(&mut self, x: &str) -> String {
        let p = self.parent.get(x).cloned().unwrap_or_else(|| x.to_string());
        if p != x {
            let root = self.find(&p);
            self.parent.insert(x.to_string(), root.clone());
            root
        } else {
            p
        }
    }

    fn union(&mut self, a: &str, b: &str) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        let ra_rank = *self.rank.get(&ra).unwrap_or(&0);
        let rb_rank = *self.rank.get(&rb).unwrap_or(&0);
        if ra_rank < rb_rank {
            self.parent.insert(ra, rb);
        } else if ra_rank > rb_rank {
            self.parent.insert(rb, ra);
        } else {
            self.parent.insert(rb, ra.clone());
            self.rank.insert(ra, ra_rank + 1);
        }
    }
}

// ---------------------------------------------------------------------------
// Truncated JSON recovery (models often hit max_tokens mid-array)
// ---------------------------------------------------------------------------

fn repair_json(s: &str) -> String {
    let mut out = s.trim().to_string();

    // Close an unclosed string if the stream died mid-literal.
    {
        let mut in_str = false;
        let mut esc = false;
        for c in out.chars() {
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
            } else if c == '"' {
                in_str = true;
            }
        }
        if in_str {
            out.push('"');
        }
    }

    // Truncate to the last fully closed value, then close remaining brackets.
    let mut last_good = 0usize;
    let mut brace = 0i32;
    let mut bracket = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let bytes = out.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => brace += 1,
            '}' => {
                brace -= 1;
                if brace >= 0 && bracket >= 0 {
                    last_good = i + 1;
                }
            }
            '[' => bracket += 1,
            ']' => {
                bracket -= 1;
                if brace >= 0 && bracket >= 0 {
                    last_good = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    if brace != 0 || bracket != 0 {
        if last_good > 0 && last_good < out.len() {
            out.truncate(last_good);
        }
        while out.ends_with(',') || out.ends_with(|c: char| c.is_whitespace()) {
            out.pop();
        }
        brace = 0;
        bracket = 0;
        in_str = false;
        esc = false;
        for c in out.chars() {
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
                continue;
            }
            match c {
                '"' => in_str = true,
                '{' => brace += 1,
                '}' => brace -= 1,
                '[' => bracket += 1,
                ']' => bracket -= 1,
                _ => {}
            }
        }
        for _ in 0..bracket.max(0) {
            out.push(']');
        }
        for _ in 0..brace.max(0) {
            out.push('}');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// call_vlm — main extraction entry point
// ---------------------------------------------------------------------------

pub async fn call_vlm(r: &Scan, w: f64, h: f64) -> Result<Extraction, String> {
    let url = if r.image_base64.starts_with("data:") {
        r.image_base64.clone()
    } else {
        format!("data:image/jpeg;base64,{}", r.image_base64)
    };

    let prompt = r##"Analyze this map image (town/area map, ski piste map, hiking trail board, or transit/station diagram).
Extract a COMPLETE navigable topological network — not just isolated POIs with crow-flies lines.

Use normalized coordinates 0..1000 (x left→right, y top→bottom).

Return ONLY complete valid JSON. Keep it SHORT so it is not truncated. Prefer 2-4 intermediate points per path max.
Schema (compact):
{"you_are_here":null,"landmarks":[{"id":"p1","name":"label","type":"station|park|shop|waypoint","x":500,"y":300}],"junctions":[{"id":"j1","x":420,"y":310}],"paths":[{"from":"p1","to":"j1","kind":"road","color":"#8B7355","points":[[x,y],[x,y]]}]}
Omit difficulty (defaults easy). Max ~25 landmarks, ~20 junctions, ~40 short paths. Complete every array.

Rules:
1. landmarks = named POIs only (stations 駅, parks, numbered stamp/rally pins). Keep Japanese labels.
2. junctions = unnamed road intersections, forks, bends. ids j1, j2, ...
3. paths = short segments between node IDs with few intermediate points.
4. Prefer ink-following short segments. Single connected component."##;

    let model = std::env::var("VLM_MODEL").unwrap_or_else(|_| "qwen2.5-vl-3b".into());
    let endpoint = std::env::var("VLM_ENDPOINT")
        .unwrap_or_else(|_| "https://llama.packetwraith.site/v1/chat/completions".into());
    let api_key = r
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

    let mut req = client.post(&endpoint).json(&body);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| format!("http send: {e:?}"))?;
    let status = resp.status();
    let v: J = resp
        .json()
        .await
        .map_err(|e| format!("http json ({status}): {e}"))?;
    let content = v["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| format!("no content in {v}"))?;
    eprintln!("[VLM raw]\n{content}");

    // Parse JSON (with truncation repair).
    let start = content
        .find('{')
        .ok_or("no json object in VLM output")?;
    let slice = &content[start..];
    let parsed: J = match serde_json::from_str(slice) {
        Ok(v) => v,
        Err(e1) => {
            let repaired = repair_json(slice);
            eprintln!(
                "[VLM] primary parse failed ({e1}); retrying repaired ({} chars)",
                repaired.len()
            );
            serde_json::from_str(&repaired)
                .map_err(|e2| format!("json parse: {e1}; repair also failed: {e2}"))?
        }
    };

    // Map model coordinates (0..1, 0..1000, or already pixels) → image pixels.
    let to_px = |xv: &J, yv: &J| -> Option<[f64; 2]> {
        let mut x = xv.as_f64()?;
        let mut y = yv.as_f64()?;
        if x <= 1.0 && y <= 1.0 {
            x *= w;
            y *= h;
        } else if x <= 1000.0 && y <= 1000.0 && (w != 1000.0 || h != 1000.0) {
            x = (x / 1000.0) * w;
            y = (y / 1000.0) * h;
        }
        ((0.0..=w).contains(&x) && (0.0..=h).contains(&y)).then_some([x, y])
    };

    let you_are_here = parsed["you_are_here"]
        .as_array()
        .and_then(|a| to_px(a.first()?, a.get(1)?));

    // --- Landmarks ---
    let mut landmarks: Vec<(String, String, String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["landmarks"].as_array() {
        for (idx, l) in arr.iter().enumerate() {
            let Some(px) = to_px(&l["x"], &l["y"]) else {
                continue;
            };
            let raw_id = l["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| l["id"].as_i64().map(|n| n.to_string()))
                .unwrap_or_else(|| format!("p{}", idx + 1));
            let ty = l["type"].as_str().unwrap_or("waypoint");
            let kind = match ty {
                "toilet" | "shelter" => "amenity",
                "station" => "platform",
                "exit" => "exit",
                "lift" => "lift_top",
                "shop" | "bus_stop" => "amenity",
                _ => "waypoint",
            };
            let name = l["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| raw_id.clone());
            landmarks.push((raw_id, name, kind.to_string(), px));
        }
    }

    // --- Junctions ---
    let mut junctions: Vec<(String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["junctions"].as_array() {
        for (idx, jn) in arr.iter().enumerate() {
            let Some(px) = to_px(&jn["x"], &jn["y"]) else {
                continue;
            };
            let raw_id = jn["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| jn["id"].as_i64().map(|n| format!("j{n}")))
                .unwrap_or_else(|| format!("j{}", idx + 1));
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

    let mut node_px: HashMap<String, [f64; 2]> = HashMap::new();
    for (id, _, _, px) in &landmarks {
        node_px.insert(id.clone(), *px);
    }
    for (id, px) in &junctions {
        node_px.insert(id.clone(), *px);
    }
    let all_ids: Vec<String> = node_px.keys().cloned().collect();

    // --- Paths (object or compact tuple form) ---
    let mut paths = vec![];
    let mut uf = UnionFind::new(&all_ids);
    if let Some(arr) = parsed["paths"].as_array() {
        for p in arr {
            let (from, to, kind, color, pts_raw) = if p.is_array() {
                let a = p.as_array().unwrap();
                let from = a
                    .get(0)
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| a.get(0).and_then(|v| v.as_i64()).map(|n| n.to_string()));
                let to = a
                    .get(1)
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| a.get(1).and_then(|v| v.as_i64()).map(|n| n.to_string()));
                let kind = a.get(2).and_then(|v| v.as_str()).unwrap_or("road").to_string();
                let color = a.get(3).and_then(|v| v.as_str()).map(str::to_string);
                let pts_raw = a.get(4).cloned();
                (from, to, kind, color, pts_raw)
            } else {
                let from = p["from"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| p["from"].as_i64().map(|n| n.to_string()));
                let to = p["to"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| p["to"].as_i64().map(|n| n.to_string()));
                let kind = p["kind"].as_str().unwrap_or("road").to_string();
                let color = p["color"].as_str().map(str::to_string);
                (from, to, kind, color, p.get("points").cloned())
            };

            if let (Some(from), Some(to)) = (from, to) {
                if from != to && node_px.contains_key(&from) && node_px.contains_key(&to) {
                    let pts: Vec<[f64; 2]> = pts_raw
                        .as_ref()
                        .and_then(|v| v.as_array())
                        .map(|pts| {
                            pts.iter()
                                .filter_map(|pt| {
                                    pt.as_array()
                                        .and_then(|a| to_px(a.first()?, a.get(1)?))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let difficulty = p.get("difficulty").and_then(|v| v.as_str()).unwrap_or("easy");
                    let step_free =
                        matches!(kind.as_str(), "road" | "walkway" | "path") && difficulty == "easy";
                    uf.union(&from, &to);
                    paths.push(json!({
                        "from": from,
                        "to": to,
                        "kind": kind,
                        "difficulty": difficulty,
                        "color": color,
                        "step_free": step_free,
                        "points": pts
                    }));
                }
            }
        }
    }

    // Bridge disconnected components (closest pair between components).
    let pixel_dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut components: HashMap<String, Vec<String>> = HashMap::new();
    for id in &all_ids {
        let root = uf.find(id);
        components.entry(root).or_default().push(id.clone());
    }
    if components.len() > 1 {
        let roots: Vec<String> = components.keys().cloned().collect();
        for i in 1..roots.len() {
            let mut best = (f64::MAX, String::new(), String::new());
            for a in &components[&roots[0]] {
                for b in &components[&roots[i]] {
                    let dist = pixel_dist(node_px[a], node_px[b]);
                    if dist < best.0 {
                        best = (dist, a.clone(), b.clone());
                    }
                }
            }
            if !best.1.is_empty() {
                uf.union(&best.1, &best.2);
                paths.push(json!({
                    "from": best.1,
                    "to": best.2,
                    "kind": "walkway",
                    "difficulty": "easy",
                    "color": null,
                    "step_free": true,
                    "points": []
                }));
            }
        }
    }

    // Snap orphan landmarks onto the nearest networked node.
    let mut connected: HashSet<String> = HashSet::new();
    for p in &paths {
        if let (Some(f), Some(t)) = (p["from"].as_str(), p["to"].as_str()) {
            connected.insert(f.to_string());
            connected.insert(t.to_string());
        }
    }
    for (id, _, _, px) in &landmarks {
        if !connected.contains(id) {
            let mut best = (f64::MAX, String::new());
            for (other_id, other_px) in &node_px {
                if other_id == id {
                    continue;
                }
                let dist = pixel_dist(*px, *other_px);
                if dist < best.0 {
                    best = (dist, other_id.clone());
                }
            }
            if !best.1.is_empty() {
                paths.push(json!({
                    "from": id,
                    "to": best.1,
                    "kind": "walkway",
                    "difficulty": "easy",
                    "color": null,
                    "step_free": true,
                    "points": []
                }));
            }
        }
    }

    let js = json!({
        "landmarks": landmarks.iter().map(|(id, n, k, p)| json!({
            "id": id, "name": n, "type": k, "x": p[0], "y": p[1]
        })).collect::<Vec<_>>(),
        "junctions": junctions.iter().map(|(id, p)| json!({
            "id": id, "x": p[0], "y": p[1]
        })).collect::<Vec<_>>(),
        "paths": paths,
    });
    let mut extraction: Extraction = serde_json::from_value(js).map_err(|e| e.to_string())?;
    extraction.you_are_here_px = you_are_here;
    eprintln!(
        "[VLM] parsed OK: {} landmarks, {} junctions, {} paths",
        extraction.landmarks.len(),
        extraction.junctions.len(),
        extraction.paths.len()
    );
    Ok(extraction)
}

// ---------------------------------------------------------------------------
// Demo fallback (sample boards only — never used for real photo failures)
// ---------------------------------------------------------------------------

type LandmarkFrac = (&'static str, &'static str, &'static str, f64, f64);
type PathFrac = (&'static str, &'static str, f64, f64);

pub fn fallback(sample: Option<&str>, w: f64, h: f64) -> Extraction {
    let (landmarks, paths): (Vec<LandmarkFrac>, Vec<PathFrac>) = if sample == Some("trail") {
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

    let js = json!({
        "landmarks": landmarks.iter().map(|(i, n, t, x, y)| json!({
            "id": i, "name": n, "type": t, "x": x * w, "y": y * h
        })).collect::<Vec<_>>(),
        "junctions": [],
        "paths": paths.iter().map(|(f, t, x, y)| json!({
            "from": f, "to": t, "kind": "path", "difficulty": "easy",
            "step_free": true, "points": [[x * w, y * h]]
        })).collect::<Vec<_>>(),
    });
    let mut extraction: Extraction = serde_json::from_value(js).unwrap();
    extraction.you_are_here_px = extraction.landmarks.first().map(|l| [l.x, l.y]);
    extraction
}
