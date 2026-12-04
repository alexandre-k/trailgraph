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
    collections::HashMap,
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
    let scn = q.get("scenario").map(|s| s.as_str()).unwrap_or("park");
    let default = match scn {
        "ski" => (36.69800, 137.83300),
        "forest" => (35.78700, 139.02950),
        "subway" => (35.68925, 139.70010),
        _ => (35.66905, 139.69850),
    };
    let f = |k: &str, d: f64| q.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    match graph::route(
        &a.db,
        scn,
        f("lat", default.0),
        f("lon", default.1),
        q.get("step_free").map(|v| v == "1" || v == "true"),
        q.get("to").map(|s| s.as_str()),
    ) {
        Ok(j) => Json(j).into_response(),
        Err(e) => err(StatusCode::NOT_FOUND, e),
    }
}

async fn credits_get(State(a): State<App>) -> Json<J> {
    Json(json!({"credits": *a.credits.lock().unwrap()}))
}

#[derive(Deserialize)]
struct TopUp {
    credits: Option<i64>,
}
/// Stub: a real Stripe webhook would call this after payment confirmation.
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
    /// Optional: omitted -> snapped to the VLM-detected 現在地 pixel.
    anchor1_px: Option<[f64; 2]>,
    anchor1_gps: [f64; 2],
    /// Optional: omitted -> `scale_m_per_px` (north-up) is used, else response has needs_pin2.
    anchor2_px: Option<[f64; 2]>,
    anchor2_gps: Option<[f64; 2]>,
    scale_m_per_px: Option<f64>,
    /// "elevator" | "exit" (Quick Subway Mode goal preference)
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
    let (w, h) = (r.img_w.unwrap_or(800.0), r.img_h.unwrap_or(600.0));
    let (ex, engine) = match call_vlm(&r, w, h).await {
        Ok(e) => (e, "llama-server"),
        Err(why) => {
            let e = &why;
            eprintln!("[VLM error] {e:#}");
            (fallback(r.sample.as_deref(), w, h), "fallback")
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
        // one anchor + scale: synthesize a 2nd anchor 100 px due east (north-up photo)
        (_, _, Some(m)) => ((p1[0] + 100.0, p1[1]), (g1.0, g1.1 + 100.0 * m / (111_320.0 * g1.0.to_radians().cos()))),
        _ => {
            refund(&a);
            return Json(json!({
                "engine": engine, "needs_pin2": true, "you_are_here_px": yha, "anchor1_px": p1,
                "credits_left": *a.credits.lock().unwrap(),
            }))
            .into_response();
        }
    };
    let res: R<Vec<String>> = (|| {
        let aff = graph::pixel_to_gps((p1[0], p1[1]), g1, p2, g2)?;
        graph::insert_scanned_graph(&a.db, &ex, &aff, g1, src, r.goal.as_deref())
    })();
    match res {
        Ok(diff) => Json(json!({
            "engine": engine, "scenario": "scan", "credits_left": *a.credits.lock().unwrap(),
            "landmarks": ex.landmarks.len(), "paths": ex.paths.len(), "cypher_diff": diff,
            "you_are_here_px": yha, "anchor1_px": p1, "needs_pin2": false,
        }))
        .into_response(),
        Err(e) => {
            refund(&a);
            err(StatusCode::UNPROCESSABLE_ENTITY, e)
        }
    }
}
async fn call_vlm(r: &Scan, w: f64, h: f64) -> Result<Extraction, String> {
    let url = if r.image_base64.starts_with("data:") {
        r.image_base64.clone()
    } else {
        format!("data:image/jpeg;base64,{}", r.image_base64)
    };

    let prompt = "Analyze this map (town map, ski piste map, hiking trail, or transit diagram). \
Extract ALL points of interest (stations, parks, checkpoints, numbered pins, lifts, peaks, shelters, toilets, exits) AND the actual courses, trails, lifts, or roads connecting them, plus any 'You Are Here' / 現在地 marker. \
Use normalized coordinates 0 to 1000 (x from left, y from top). \
Reply ONLY with valid JSON matching this exact schema:\n\
{\"you_are_here\":[x,y] or null,\
\"landmarks\":[{\"id\":\"p1\",\"name\":\"Exact label or pin number\",\"type\":\"station|park|checkpoint|lift|shelter|toilet|exit|waypoint\",\"x\":500,\"y\":300}],\
\"paths\":[{\"from\":\"p1\",\"to\":\"p2\",\"kind\":\"path|lift|ski_run|exit\",\"difficulty\":\"easy|moderate|hard\",\"points\":[[x1,y1],[x2,y2]]}]}";

let model = std::env::var("VLM_MODEL").unwrap_or_else(|_| "qwen2.5-vl-3b".into());
    let endpoint = std::env::var("VLM_ENDPOINT").unwrap_or_else(|_| LLAMA_URL.into());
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
        "max_tokens": 4096,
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
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = c.post(&endpoint).json(&body);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| format!("http send: {e:?}"))?;
    let status = resp.status();
    let v: J = resp.json().await.map_err(|e| format!("http json ({status}): {e}"))?;
    let t = v["choices"][0]["message"]["content"].as_str().ok_or_else(|| format!("no content in {v}"))?;
    eprintln!("[VLM raw]\n{t}");

    let (i, j) = (t.find('{').ok_or("no json object in VLM output")?, t.rfind('}').ok_or("no json object in VLM output")?);
    let parsed: J = serde_json::from_str(&t[i..=j]).map_err(|e| format!("json parse: {e}"))?;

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

    let yha = parsed["you_are_here"]
        .as_array()
        .and_then(|a| to_px(a.first()?, a.get(1)?));

    let mut lms: Vec<(String, String, String, [f64; 2])> = vec![];
    for (idx, l) in parsed["landmarks"].as_array().ok_or("no landmarks array")?.iter().enumerate() {
        let Some(px) = to_px(&l["x"], &l["y"]) else { continue };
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
            _ => "waypoint",
        };
        let name = l["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| raw_id.clone());
        lms.push((raw_id, name, kind.to_string(), px));
    }

    if lms.len() < 2 {
        return Err(format!("VLM returned too few landmarks ({})", lms.len()));
    }

    // Parse VLM-detected courses / trails / lifts with their intermediate polyline points
    let mut paths = vec![];
    let mut connected = std::collections::HashSet::new();
    if let Some(arr) = parsed["paths"].as_array() {
        for p in arr {
            let f = p["from"].as_str().map(str::to_string).or_else(|| p["from"].as_i64().map(|n| n.to_string()));
            let to = p["to"].as_str().map(str::to_string).or_else(|| p["to"].as_i64().map(|n| n.to_string()));
            if let (Some(f), Some(to)) = (f, to) {
                if f != to && lms.iter().any(|x| x.0 == f) && lms.iter().any(|x| x.0 == to) {
                    let pts: Vec<[f64; 2]> = p["points"]
                        .as_array()
                        .map(|pts| {
                            pts.iter()
                                .filter_map(|pt| pt.as_array().and_then(|a| to_px(a.first()?, a.get(1)?)))
                                .collect()
                        })
                        .unwrap_or_default();
                    let kind = p["kind"].as_str().unwrap_or("path");
                    let diff = p["difficulty"].as_str().unwrap_or("easy");
                    let step_free = kind == "path" && diff == "easy";
                    connected.insert(f.clone());
                    connected.insert(to.clone());
                    paths.push(json!({
                        "from": f,
                        "to": to,
                        "kind": kind,
                        "difficulty": diff,
                        "step_free": step_free,
                        "points": pts
                    }));
                }
            }
        }
    }

    // Ensure every detected POI is reachable in RelateDB even if the VLM omitted an edge
    let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    for i in 1..lms.len() {
        if paths.is_empty() || !connected.contains(&lms[i].0) {
            let j = (0..i).min_by(|&x, &y| d(lms[x].3, lms[i].3).total_cmp(&d(lms[y].3, lms[i].3))).unwrap();
            paths.push(json!({
                "from": lms[j].0,
                "to": lms[i].0,
                "kind": "path",
                "difficulty": "easy",
                "step_free": true,
                "points": []
            }));
        }
    }

    let js = json!({
        "landmarks": lms.iter().map(|(id, n, k, p)| json!({"id": id, "name": n, "type": k, "x": p[0], "y": p[1]})).collect::<Vec<_>>(),
        "paths": paths,
    });
    let mut ex: Extraction = serde_json::from_value(js).map_err(|e| e.to_string())?;
    ex.you_are_here_px = yha;
    Ok(ex)
}

type Lm = (&'static str, &'static str, &'static str, f64, f64);
type Pa = (&'static str, &'static str, f64, f64);

/// Deterministic sample extraction (fractions of image size) matching web/samples/*.svg.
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
        "paths": pa.iter().map(|(f,t,x,y)| json!({"from":f,"to":t,"kind":"path","difficulty":"easy","step_free":true,"points":[[x*w,y*h]]})).collect::<Vec<_>>(),
    });
    let mut ex: Extraction = serde_json::from_value(js).unwrap();
    // sample maps carry a 現在地 marker at their first landmark (lets the auto-pin flow be tested offline)
    ex.you_are_here_px = ex.landmarks.first().map(|l| [l.x, l.y]);
    ex
}
