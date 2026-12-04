mod graph;
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Query, State},
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use graph::{Extraction, R};
use relate::Database;
use serde::Deserialize;
use serde_json::{json, Value as J};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
};

const DB_PATH: &str = "trailgraph.rl";
const CREDITS_FILE: &str = "credits.txt";
const LLAMA_URL: &str = "https://llama.packetwraith.site/v1/chat/completions";

#[derive(Clone)]
struct App {
    db: Arc<Database>,
    credits: Arc<Mutex<i64>>,
}

fn save_credits(c: i64) {
    let _ = std::fs::write(CREDITS_FILE, c.to_string());
}
fn err(code: StatusCode, m: impl ToString) -> Response {
    (code, Json(json!({"error": m.to_string()}))).into_response()
}

#[tokio::main]
async fn main() {
    let fresh = !Path::new(DB_PATH).exists();
    let db = graph::open(DB_PATH).expect("open trailgraph.rl");
    if fresh {
        let d = graph::seed_demo(&db).expect("seed_demo");
        println!("seeded {DB_PATH}: {} cypher statements", d.len());
    }
    let credits = std::fs::read_to_string(CREDITS_FILE).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(5);
    let app = App { db, credits: Arc::new(Mutex::new(credits)) };
    let router = Router::new()
        .route("/api/route", get(route))
        .route("/api/scan-map", post(scan_map))
        .route("/api/billing/credits", get(credits_get))
        .route("/api/billing/topup", post(topup))
        .fallback(static_file)
        .layer(DefaultBodyLimit::max(40 * 1024 * 1024))
        .with_state(app);
    let l = tokio::net::TcpListener::bind("127.0.0.1:3000").await.expect("bind :3000");
    println!("TrailGraph on http://127.0.0.1:3000");
    axum::serve(l, router).await.unwrap();
}

async fn static_file(uri: Uri) -> Response {
    let p = uri.path().trim_start_matches('/');
    let p = if p.is_empty() { "index.html" } else { p };
    if p.contains("..") {
        return err(StatusCode::BAD_REQUEST, "bad path");
    }
    match tokio::fs::read(Path::new("web").join(p)).await {
        Ok(b) => {
            let ct = match p.rsplit('.').next().unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" => "text/javascript",
                "css" => "text/css",
                "svg" => "image/svg+xml",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "json" => "application/json",
                _ => "application/octet-stream",
            };
            Response::builder().header(header::CONTENT_TYPE, ct).body(Body::from(b)).unwrap()
        }
        Err(_) => err(StatusCode::NOT_FOUND, "not found"),
    }
}

async fn route(State(a): State<App>, Query(q): Query<HashMap<String, String>>) -> Response {
    let scn = q.get("scenario").cloned().unwrap_or_else(|| "park".into());
    let default = match scn.as_str() {
        "ski" => (36.69800, 137.83300),
        "forest" => (35.78700, 139.02950),
        "subway" => (35.68925, 139.70010),
        "scan" => (35.71737, 139.97467),
        _ => (35.66905, 139.69850),
    };
    let lat = q.get("lat").and_then(|v| v.parse().ok()).unwrap_or(default.0);
    let lon = q.get("lon").and_then(|v| v.parse().ok()).unwrap_or(default.1);
    let sf = q.get("step_free").map(|v| v == "1" || v == "true");
    let to = q.get("to").cloned();
    let from = q.get("from").cloned();
    let db = a.db.clone();
    let res = tokio::task::spawn_blocking(move || {
        graph::route(&db, &scn, lat, lon, sf, to.as_deref(), from.as_deref())
    })
    .await;
    match res {
        Ok(Ok(j)) => Json(j).into_response(),
        Ok(Err(e)) => err(StatusCode::NOT_FOUND, e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("route task: {e}")),
    }
}

async fn credits_get(State(a): State<App>) -> Json<J> {
    Json(json!({"credits": *a.credits.lock().unwrap()}))
}

#[derive(Deserialize)]
struct TopUp {
    credits: Option<i64>,
}
async fn topup(State(a): State<App>, body: Option<Json<TopUp>>) -> Json<J> {
    let add = body.and_then(|b| b.0.credits).unwrap_or(10).clamp(1, 1000);
    let mut c = a.credits.lock().unwrap();
    *c += add;
    save_credits(*c);
    Json(json!({"credits": *c, "added": add, "stub": true}))
}

#[derive(Deserialize)]
struct Scan {
    image_base64: String,
    anchor1_px: Option<[f64; 2]>,
    anchor1_gps: [f64; 2],
    anchor2_px: Option<[f64; 2]>,
    anchor2_gps: Option<[f64; 2]>,
    scale_m_per_px: Option<f64>,
    goal: Option<String>,
    #[allow(dead_code)]
    api_key: Option<String>,
    img_w: Option<f64>,
    img_h: Option<f64>,
    sample: Option<String>,
}

fn refund(a: &App) {
    let mut c = a.credits.lock().unwrap();
    *c += 1;
    save_credits(*c);
}

async fn scan_map(State(a): State<App>, Json(r): Json<Scan>) -> Response {
    {
        let mut c = a.credits.lock().unwrap();
        if *c <= 0 {
            return err(StatusCode::PAYMENT_REQUIRED, "no scan credits left; POST /api/billing/topup");
        }
        *c -= 1;
        save_credits(*c);
    }
    let (w, h) = (r.img_w.unwrap_or(1024.0), r.img_h.unwrap_or(768.0));
    let (ex, engine) = match call_vlm(&r, w, h).await {
        Ok(e) => (e, "llama-server"),
        Err(why) => {
            eprintln!("[VLM error] {why:#}");
            if r.sample.as_deref().map(|s| s == "park" || s == "trail").unwrap_or(false) {
                (fallback(r.sample.as_deref(), w, h), "fallback")
            } else {
                refund(&a);
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("VLM extraction failed: {why}. Tap Retry Scan."),
                );
            }
        }
    };
    let src = if engine == "fallback" { "fallback-scan" } else { "vlm-scan" };
    let yha = ex.you_are_here_px;
    let Some(p1) = r.anchor1_px.or(yha) else {
        refund(&a);
        return err(StatusCode::UNPROCESSABLE_ENTITY, "no 現在地 marker found; set Pin 1 manually");
    };
    let g1 = (r.anchor1_gps[0], r.anchor1_gps[1]);
    let (p2, g2) = match (r.anchor2_px, r.anchor2_gps, r.scale_m_per_px.filter(|m| m.is_finite() && *m > 0.0)) {
        (Some(p), Some(g), _) => ((p[0], p[1]), (g[0], g[1])),
        (_, _, Some(m)) => ((p1[0] + 100.0, p1[1]), (g1.0, g1.1 + 100.0 * m / (111_320.0 * g1.0.to_radians().cos()))),
        _ => {
            refund(&a);
            return Json(json!({
                "engine": engine, "needs_pin2": true, "you_are_here_px": yha, "anchor1_px": p1,
                "credits_left": *a.credits.lock().unwrap(),
            })).into_response();
        }
    };
    let db = a.db.clone();
    let goal = r.goal.clone();
    let lm_n = ex.landmarks.len();
    let jn_n = ex.junctions.len();
    let pa_n = ex.paths.len();
    let res = tokio::task::spawn_blocking(move || {
        let aff = graph::pixel_to_gps((p1[0], p1[1]), g1, p2, g2)?;
        graph::insert_scanned_graph(&db, &ex, &aff, g1, src, goal.as_deref())
    })
    .await;
    match res {
        Ok(Ok(diff)) => {
            eprintln!("[scan] insert OK: engine={engine} lm={lm_n} jn={jn_n} paths={pa_n}");
            Json(json!({
                "engine": engine, "scenario": "scan", "credits_left": *a.credits.lock().unwrap(),
                "landmarks": lm_n, "junctions": jn_n, "paths": pa_n,
                "cypher_diff": diff, "you_are_here_px": yha, "anchor1_px": p1, "needs_pin2": false,
            })).into_response()
        }
        Ok(Err(e)) => {
            eprintln!("[scan] insert FAILED: {e}");
            refund(&a);
            err(StatusCode::UNPROCESSABLE_ENTITY, e)
        }
        Err(e) => {
            eprintln!("[scan] insert task FAILED: {e}");
            refund(&a);
            err(StatusCode::INTERNAL_SERVER_ERROR, format!("insert task: {e}"))
        }
    }
}

struct Uf {
    parent: HashMap<String, String>,
    rank: HashMap<String, u32>,
}
impl Uf {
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
        if ra == rb { return; }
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

async fn call_vlm(r: &Scan, w: f64, h: f64) -> Result<Extraction, String> {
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
    let endpoint = std::env::var("VLM_ENDPOINT").unwrap_or_else(|_| LLAMA_URL.into());
    let api_key = r.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
        .or_else(|| std::env::var("VLM_API_KEY").ok()).unwrap_or_default();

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
    let c = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = c.post(&endpoint).json(&body);
    if !api_key.is_empty() { req = req.bearer_auth(api_key); }
    let resp = req.send().await.map_err(|e| format!("http send: {e:?}"))?;
    let status = resp.status();
    let v: J = resp.json().await.map_err(|e| format!("http json ({status}): {e}"))?;
    let t = v["choices"][0]["message"]["content"].as_str().ok_or_else(|| format!("no content in {v}"))?;
    eprintln!("[VLM raw]\n{t}");

    fn repair_json(s: &str) -> String {
        let mut out = s.trim().to_string();
        {
            let mut in_str = false;
            let mut esc = false;
            for c in out.chars() {
                if in_str {
                    if esc { esc = false; }
                    else if c == '\\' { esc = true; }
                    else if c == '"' { in_str = false; }
                } else if c == '"' {
                    in_str = true;
                }
            }
            if in_str { out.push('"'); }
        }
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
                if esc { esc = false; }
                else if c == '\\' { esc = true; }
                else if c == '"' { in_str = false; }
                i += 1;
                continue;
            }
            match c {
                '"' => in_str = true,
                '{' => brace += 1,
                '}' => { brace -= 1; if brace >= 0 && bracket >= 0 { last_good = i + 1; } }
                '[' => bracket += 1,
                ']' => { bracket -= 1; if brace >= 0 && bracket >= 0 { last_good = i + 1; } }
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
            brace = 0; bracket = 0; in_str = false; esc = false;
            for c in out.chars() {
                if in_str {
                    if esc { esc = false; }
                    else if c == '\\' { esc = true; }
                    else if c == '"' { in_str = false; }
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
            for _ in 0..bracket.max(0) { out.push(']'); }
            for _ in 0..brace.max(0) { out.push('}'); }
        }
        out
    }

    let start = t.find('{').ok_or("no json object in VLM output")?;
    let slice = &t[start..];
    let parsed: J = match serde_json::from_str(slice) {
        Ok(v) => v,
        Err(e1) => {
            let repaired = repair_json(slice);
            eprintln!("[VLM] primary parse failed ({e1}); retrying repaired ({} chars)", repaired.len());
            serde_json::from_str(&repaired).map_err(|e2| format!("json parse: {e1}; repair also failed: {e2}"))?
        }
    };

    let to_px = |xv: &J, yv: &J| -> Option<[f64; 2]> {
        let mut x = xv.as_f64()?;
        let mut y = yv.as_f64()?;
        if x <= 1.0 && y <= 1.0 { x *= w; y *= h; }
        else if x <= 1000.0 && y <= 1000.0 && (w != 1000.0 || h != 1000.0) {
            x = (x / 1000.0) * w; y = (y / 1000.0) * h;
        }
        ((0.0..=w).contains(&x) && (0.0..=h).contains(&y)).then_some([x, y])
    };

    let yha = parsed["you_are_here"].as_array().and_then(|a| to_px(a.first()?, a.get(1)?));

    let mut lms: Vec<(String, String, String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["landmarks"].as_array() {
        for (idx, l) in arr.iter().enumerate() {
            let Some(px) = to_px(&l["x"], &l["y"]) else { continue };
            let raw_id = l["id"].as_str().map(str::to_string)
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
            let name = l["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| raw_id.clone());
            lms.push((raw_id, name, kind.to_string(), px));
        }
    }

    let mut jns: Vec<(String, [f64; 2])> = vec![];
    if let Some(arr) = parsed["junctions"].as_array() {
        for (idx, jn) in arr.iter().enumerate() {
            let Some(px) = to_px(&jn["x"], &jn["y"]) else { continue };
            let raw_id = jn["id"].as_str().map(str::to_string)
                .or_else(|| jn["id"].as_i64().map(|n| format!("j{n}")))
                .unwrap_or_else(|| format!("j{}", idx + 1));
            jns.push((raw_id, px));
        }
    }

    if lms.len() + jns.len() < 2 {
        return Err(format!("VLM returned too few nodes ({} landmarks + {} junctions)", lms.len(), jns.len()));
    }

    let mut node_px: HashMap<String, [f64; 2]> = HashMap::new();
    for (id, _, _, px) in &lms { node_px.insert(id.clone(), *px); }
    for (id, px) in &jns { node_px.insert(id.clone(), *px); }
    let all_ids: Vec<String> = node_px.keys().cloned().collect();

    let mut paths = vec![];
    let mut uf = Uf::new(&all_ids);
    if let Some(arr) = parsed["paths"].as_array() {
        for p in arr {
            let (f, to, kind, color, pts_raw) = if p.is_array() {
                let a = p.as_array().unwrap();
                let f = a.get(0).and_then(|v| v.as_str()).map(str::to_string)
                    .or_else(|| a.get(0).and_then(|v| v.as_i64()).map(|n| n.to_string()));
                let to = a.get(1).and_then(|v| v.as_str()).map(str::to_string)
                    .or_else(|| a.get(1).and_then(|v| v.as_i64()).map(|n| n.to_string()));
                let kind = a.get(2).and_then(|v| v.as_str()).unwrap_or("road").to_string();
                let color = a.get(3).and_then(|v| v.as_str()).map(str::to_string);
                let pts_raw = a.get(4).cloned();
                (f, to, kind, color, pts_raw)
            } else {
                let f = p["from"].as_str().map(str::to_string).or_else(|| p["from"].as_i64().map(|n| n.to_string()));
                let to = p["to"].as_str().map(str::to_string).or_else(|| p["to"].as_i64().map(|n| n.to_string()));
                let kind = p["kind"].as_str().unwrap_or("road").to_string();
                let color = p["color"].as_str().map(str::to_string);
                (f, to, kind, color, p.get("points").cloned())
            };
            if let (Some(f), Some(to)) = (f, to) {
                if f != to && node_px.contains_key(&f) && node_px.contains_key(&to) {
                    let pts: Vec<[f64; 2]> = pts_raw.as_ref().and_then(|v| v.as_array()).map(|pts| {
                        pts.iter().filter_map(|pt| pt.as_array().and_then(|a| to_px(a.first()?, a.get(1)?))).collect()
                    }).unwrap_or_default();
                    let diff = p.get("difficulty").and_then(|v| v.as_str()).unwrap_or("easy");
                    let step_free = matches!(kind.as_str(), "road" | "walkway" | "path") && diff == "easy";
                    uf.union(&f, &to);
                    paths.push(json!({"from": f, "to": to, "kind": kind, "difficulty": diff, "color": color, "step_free": step_free, "points": pts}));
                }
            }
        }
    }

    let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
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
                    let dist = d(node_px[a], node_px[b]);
                    if dist < best.0 { best = (dist, a.clone(), b.clone()); }
                }
            }
            if !best.1.is_empty() {
                uf.union(&best.1, &best.2);
                paths.push(json!({"from": best.1, "to": best.2, "kind": "walkway", "difficulty": "easy", "color": null, "step_free": true, "points": []}));
            }
        }
    }

    let mut connected: HashSet<String> = HashSet::new();
    for p in &paths {
        if let (Some(f), Some(t)) = (p["from"].as_str(), p["to"].as_str()) {
            connected.insert(f.to_string());
            connected.insert(t.to_string());
        }
    }
    for (id, _, _, px) in &lms {
        if !connected.contains(id) {
            let mut best = (f64::MAX, String::new());
            for (oid, opx) in &node_px {
                if oid == id { continue; }
                let dist = d(*px, *opx);
                if dist < best.0 { best = (dist, oid.clone()); }
            }
            if !best.1.is_empty() {
                paths.push(json!({"from": id, "to": best.1, "kind": "walkway", "difficulty": "easy", "color": null, "step_free": true, "points": []}));
            }
        }
    }

    let js = json!({
        "landmarks": lms.iter().map(|(id, n, k, p)| json!({"id": id, "name": n, "type": k, "x": p[0], "y": p[1]})).collect::<Vec<_>>(),
        "junctions": jns.iter().map(|(id, p)| json!({"id": id, "x": p[0], "y": p[1]})).collect::<Vec<_>>(),
        "paths": paths,
    });
    let mut ex: Extraction = serde_json::from_value(js).map_err(|e| e.to_string())?;
    ex.you_are_here_px = yha;
    eprintln!("[VLM] parsed OK: {} landmarks, {} junctions, {} paths", ex.landmarks.len(), ex.junctions.len(), ex.paths.len());
    Ok(ex)
}

type Lm = (&'static str, &'static str, &'static str, f64, f64);
type Pa = (&'static str, &'static str, f64, f64);

fn fallback(sample: Option<&str>, w: f64, h: f64) -> Extraction {
    let (lm, pa): (Vec<Lm>, Vec<Pa>) = if sample == Some("trail") {
        (
            vec![("head", "Trailhead", "waypoint", 0.15, 0.85), ("fork", "Trail Fork", "waypoint", 0.45, 0.55), ("hut", "Lookout Hut", "amenity", 0.78, 0.2)],
            vec![("head", "fork", 0.30, 0.74), ("fork", "hut", 0.62, 0.40)],
        )
    } else {
        (
            vec![("gate", "Main Entrance", "waypoint", 0.12, 0.82), ("fountain", "Fountain", "waypoint", 0.38, 0.60), ("wc", "Restroom", "amenity", 0.68, 0.32), ("cafe", "Cafe", "amenity", 0.86, 0.70)],
            vec![("gate", "fountain", 0.25, 0.72), ("fountain", "wc", 0.52, 0.45), ("fountain", "cafe", 0.62, 0.66)],
        )
    };
    let js = json!({
        "landmarks": lm.iter().map(|(i,n,t,x,y)| json!({"id":i,"name":n,"type":t,"x":x*w,"y":y*h})).collect::<Vec<_>>(),
        "junctions": [],
        "paths": pa.iter().map(|(f,t,x,y)| json!({"from":f,"to":t,"kind":"path","difficulty":"easy","step_free":true,"points":[[x*w,y*h]]})).collect::<Vec<_>>(),
    });
    let mut ex: Extraction = serde_json::from_value(js).unwrap();
    ex.you_are_here_px = ex.landmarks.first().map(|l| [l.x, l.y]);
    ex
}
