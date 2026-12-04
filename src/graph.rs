//! Relate graph layer: schema, seed, routing query, geo-referencing, scan insert.
use relate::{Connection, Database, Value};
use serde::Deserialize;
use serde_json::{json, Value as J};
use std::{collections::BTreeMap, sync::Arc};

pub type R<T> = Result<T, String>;
fn s<E: ToString>(e: E) -> String {
    e.to_string()
}

#[derive(Clone)]
pub struct N {
    pub label: &'static str,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub goal: bool,
    pub scn: String,
}
#[derive(Clone)]
pub struct E {
    pub typ: &'static str,
    pub from: String,
    pub to: String,
    pub mid: Vec<(f64, f64)>,
    pub diff: String,
    pub sf: bool,
    pub src: String,
    pub scn: String,
}

// ---------- JSON <-> relate::Value ----------
pub fn jv(v: &J) -> Value {
    match v {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Number(n) => n.as_i64().map(Value::Int).unwrap_or_else(|| Value::Float(n.as_f64().unwrap_or(0.0))),
        J::String(t) => Value::String(Arc::from(t.as_str())),
        J::Array(a) => Value::List(Arc::new(a.iter().map(jv).collect())),
        J::Object(o) => Value::Map(Arc::new(o.iter().map(|(k, v)| (k.clone(), jv(v))).collect())),
    }
}
pub fn vj(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Float(f) => json!(f),
        Value::String(t) => json!(&**t),
        Value::List(l) => J::Array(l.iter().map(vj).collect()),
        Value::Map(m) => J::Object(m.iter().map(|(k, v)| (k.clone(), vj(v))).collect()),
        o => json!(o.to_string()),
    }
}

// ---------- geo ----------
pub fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (r, p1, p2) = (6_371_000.0_f64, a.0.to_radians(), b.0.to_radians());
    let (dp, dl) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

/// 2-anchor similarity/affine transform (scale + rotation + translation) pixel -> (lat, lon).
pub struct Affine {
    a: (f64, f64),
    b: (f64, f64),
    k: f64,
}
fn cm(x: (f64, f64), y: (f64, f64)) -> (f64, f64) {
    (x.0 * y.0 - x.1 * y.1, x.0 * y.1 + x.1 * y.0)
}
fn cd(x: (f64, f64), y: (f64, f64)) -> (f64, f64) {
    let d = y.0 * y.0 + y.1 * y.1;
    ((x.0 * y.0 + x.1 * y.1) / d, (x.1 * y.0 - x.0 * y.1) / d)
}
/// px = (x, y_down); gps = (lat, lon).
pub fn pixel_to_gps(p1: (f64, f64), g1: (f64, f64), p2: (f64, f64), g2: (f64, f64)) -> R<Affine> {
    let k = (((g1.0 + g2.0) / 2.0).to_radians()).cos();
    let (z1, z2) = ((p1.0, -p1.1), (p2.0, -p2.1));
    let (w1, w2) = ((g1.1 * k, g1.0), (g2.1 * k, g2.0));
    if (z2.0 - z1.0).abs() + (z2.1 - z1.1).abs() < 1e-6 {
        return Err("anchors must be distinct pixels".into());
    }
    let a = cd((w2.0 - w1.0, w2.1 - w1.1), (z2.0 - z1.0, z2.1 - z1.1));
    let az1 = cm(a, z1);
    Ok(Affine { a, b: (w1.0 - az1.0, w1.1 - az1.1), k })
}
impl Affine {
    pub fn apply(&self, p: (f64, f64)) -> (f64, f64) {
        let w = cm(self.a, (p.0, -p.1));
        ((w.1 + self.b.1), (w.0 + self.b.0) / self.k)
    }
}

// ---------- commit (shared by seed + scan) ----------
fn lit(v: &J) -> String {
    match v {
        J::String(t) => format!("'{}'", t.replace('\\', "\\\\").replace('\'', "\\'")),
        J::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{k}: {}", lit(v))).collect::<Vec<_>>().join(", ")),
        o => o.to_string(),
    }
}
fn poly(nodes: &[N], e: &E) -> R<Vec<(f64, f64)>> {
    let f = nodes.iter().find(|n| n.id == e.from && n.scn == e.scn).ok_or(format!("missing node {}", e.from))?;
    let t = nodes.iter().find(|n| n.id == e.to && n.scn == e.scn).ok_or(format!("missing node {}", e.to))?;
    let mut p = vec![(f.lat, f.lon)];
    p.extend(e.mid.iter().copied());
    p.push((t.lat, t.lon));
    Ok(p)
}

/// Writes nodes+edges inside ONE transaction. Returns the Cypher diff (display lines).
fn commit(conn: &mut Connection, pre: &[&str], nodes: &[N], edges: &[E]) -> R<Vec<String>> {
    let mut diff: Vec<String> = pre.iter().map(|x| x.to_string()).collect();
    conn.begin().map_err(s)?;
    let r = (|| -> R<()> {
        for q in pre {
            conn.query(q).map_err(s)?;
        }
        for label in ["Waypoint", "Amenity", "TransitDoor", "UserLocation"] {
            let rows: Vec<J> = nodes
                .iter()
                .filter(|n| n.label == label)
                .map(|n| json!({"id":n.id,"name":n.name,"kind":n.kind,"lat":n.lat,"lon":n.lon,"goal":n.goal,"scn":n.scn}))
                .collect();
            if rows.is_empty() {
                continue;
            }
            let q = format!("UNWIND $rows AS r CREATE (:{label} {{id: r.id, name: r.name, kind: r.kind, lat: r.lat, lon: r.lon, goal: r.goal, scn: r.scn}})");
            let mut p = BTreeMap::new();
            p.insert("rows".to_string(), jv(&J::Array(rows.clone())));
            conn.query_with_params(&q, p).map_err(s)?;
            for r in &rows {
                diff.push(format!("CREATE (:{label} {})", lit(r)));
            }
        }
        for typ in ["PATH_TO", "LIFT_TO", "SKI_RUN", "EXIT_TO"] {
            let mut rows = vec![];
            for e in edges.iter().filter(|e| e.typ == typ) {
                let pl = poly(nodes, e)?;
                let d: f64 = pl.windows(2).map(|w| haversine(w[0], w[1])).sum();
                rows.push(json!({"from":e.from,"to":e.to,"scn":e.scn,"dist_m":d.round() as i64,"difficulty":e.diff,
                    "step_free":e.sf,"source":e.src,"polyline":serde_json::to_string(&pl.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>()).unwrap()}));
            }
            if rows.is_empty() {
                continue;
            }
            let q = format!("UNWIND $rows AS e MATCH (a {{id: e.from, scn: e.scn}}) MATCH (b {{id: e.to, scn: e.scn}}) CREATE (a)-[:{typ} {{dist_m: e.dist_m, difficulty: e.difficulty, step_free: e.step_free, source: e.source, polyline: e.polyline, scn: e.scn}}]->(b)");
            let mut p = BTreeMap::new();
            p.insert("rows".to_string(), jv(&J::Array(rows.clone())));
            conn.query_with_params(&q, p).map_err(s)?;
            for r in &rows {
                let mut m = r.clone();
                let (f, t) = (m["from"].as_str().unwrap().to_string(), m["to"].as_str().unwrap().to_string());
                let n = serde_json::from_str::<Vec<J>>(m["polyline"].as_str().unwrap()).map(|v| v.len()).unwrap_or(0);
                for k in ["from", "to"] {
                    m.as_object_mut().unwrap().remove(k);
                }
                m["polyline"] = json!(format!("<{n} pts>"));
                diff.push(format!("MATCH (a {{id:'{f}'}}), (b {{id:'{t}'}}) CREATE (a)-[:{typ} {}]->(b)", lit(&m)));
            }
        }
        Ok(())
    })();
    match r {
        Ok(()) => {
            conn.commit().map_err(s)?;
            Ok(diff)
        }
        Err(e) => {
            let _ = conn.rollback();
            Err(e)
        }
    }
}

// ---------- seed ----------
fn n(scn: &str, label: &'static str, id: &str, name: &str, kind: &str, lat: f64, lon: f64, goal: bool) -> N {
    N { label, id: id.into(), name: name.into(), kind: kind.into(), lat, lon, goal, scn: scn.into() }
}
fn e(scn: &str, typ: &'static str, from: &str, to: &str, mid: &[(f64, f64)], diff: &str, sf: bool, src: &str) -> E {
    E { typ, from: from.into(), to: to.into(), mid: mid.to_vec(), diff: diff.into(), sf, src: src.into(), scn: scn.into() }
}

pub fn open(path: &str) -> R<Arc<Database>> {
    Database::open(path).map(Arc::new).map_err(s)
}

pub fn seed_demo(db: &Database) -> R<Vec<String>> {
    let mut nodes = vec![];
    let mut edges = vec![];
    // 1) Yoyogi Park: South Gate -> step-free path to nearest toilet (stairs shortcut is NOT step-free)
    let p = "park";
    nodes.extend([
        n(p, "UserLocation", "park-gate", "You: South Gate", "gps", 35.66905, 139.69850, false),
        n(p, "Waypoint", "park-plaza", "Central Plaza", "plaza", 35.67000, 139.69770, false),
        n(p, "Waypoint", "park-ramp", "Ramp Junction", "ramp", 35.67060, 139.69720, false),
        n(p, "Waypoint", "park-stairs", "Stair Shortcut", "stairs", 35.67015, 139.69705, false),
        n(p, "Amenity", "park-wc", "Accessible Toilet (Zelkova Grove)", "toilet", 35.67110, 139.69690, true),
    ]);
    edges.extend([
        e(p, "PATH_TO", "park-gate", "park-plaza", &[(35.66950, 139.69810)], "easy", true, "osm"),
        e(p, "PATH_TO", "park-plaza", "park-ramp", &[(35.67030, 139.69745)], "easy", true, "osm"),
        e(p, "PATH_TO", "park-ramp", "park-wc", &[(35.67085, 139.69700)], "easy", true, "osm"),
        e(p, "PATH_TO", "park-plaza", "park-stairs", &[], "moderate", false, "survey"),
        e(p, "PATH_TO", "park-stairs", "park-wc", &[], "moderate", false, "survey"),
    ]);
    // 2) Happo-One: Base Gondola -> lift -> green run loop back to base
    let k = "ski";
    nodes.extend([
        n(k, "UserLocation", "ski-base", "You: Base Gondola (Adam)", "gps", 36.69800, 137.83300, false),
        n(k, "Waypoint", "ski-top", "Gondola Top Station", "lift_top", 36.70620, 137.82350, false),
        n(k, "Waypoint", "ski-mid", "Green Run Junction", "junction", 36.70230, 137.82900, false),
        n(k, "Waypoint", "ski-return", "Base Return", "base", 36.69820, 137.83280, true),
        n(k, "Amenity", "ski-lodge", "Base Lodge Cafe", "cafe", 36.69830, 137.83250, false),
    ]);
    edges.extend([
        e(k, "LIFT_TO", "ski-base", "ski-top", &[(36.70200, 137.82820)], "easy", false, "survey"),
        e(k, "SKI_RUN", "ski-top", "ski-mid", &[(36.70500, 137.82550), (36.70380, 137.82740)], "easy", false, "survey"),
        e(k, "SKI_RUN", "ski-mid", "ski-return", &[(36.70050, 137.83080)], "easy", false, "survey"),
        e(k, "SKI_RUN", "ski-top", "ski-return", &[(36.70300, 137.82800)], "hard", false, "survey"),
        e(k, "EXIT_TO", "ski-return", "ski-lodge", &[], "easy", true, "osm"),
    ]);
    // 3) Okutama Forest: trailhead loop
    let f = "forest";
    nodes.extend([
        n(f, "UserLocation", "for-head", "You: Trailhead", "gps", 35.78700, 139.02950, false),
        n(f, "Waypoint", "for-bridge", "Suspension Bridge", "bridge", 35.78850, 139.03180, false),
        n(f, "Waypoint", "for-view", "Ridge Viewpoint", "viewpoint", 35.79050, 139.03050, false),
        n(f, "Amenity", "for-spring", "Spring Water Point", "water", 35.78950, 139.02800, false),
        n(f, "Waypoint", "for-end", "Trailhead (loop end)", "trailhead", 35.78710, 139.02960, true),
    ]);
    edges.extend([
        e(f, "PATH_TO", "for-head", "for-bridge", &[(35.78780, 139.03080)], "easy", false, "osm"),
        e(f, "PATH_TO", "for-bridge", "for-view", &[(35.78960, 139.03150)], "moderate", false, "osm"),
        e(f, "PATH_TO", "for-view", "for-spring", &[(35.79020, 139.02920)], "moderate", false, "osm"),
        e(f, "PATH_TO", "for-spring", "for-end", &[(35.78830, 139.02860)], "easy", false, "osm"),
        e(f, "PATH_TO", "for-head", "for-view", &[], "hard", false, "survey"),
    ]);
    // 4) Shinjuku Subway: Car #4 -> elevator -> Exit B2
    let w = "subway";
    nodes.extend([
        n(w, "UserLocation", "sub-car", "You: Car #4 Platform", "gps", 35.68925, 139.70010, false),
        n(w, "TransitDoor", "sub-door", "Car #4 Door 3", "train_door", 35.68927, 139.70014, false),
        n(w, "Waypoint", "sub-elev", "Elevator E4", "elevator", 35.68940, 139.70040, false),
        n(w, "Waypoint", "sub-conc", "Concourse B1", "concourse", 35.68960, 139.70060, false),
        n(w, "TransitDoor", "sub-exit", "Exit B2", "exit", 35.68990, 139.70100, true),
    ]);
    edges.extend([
        e(w, "PATH_TO", "sub-car", "sub-door", &[], "easy", true, "survey"),
        e(w, "PATH_TO", "sub-door", "sub-elev", &[(35.68934, 139.70028)], "easy", true, "survey"),
        e(w, "LIFT_TO", "sub-elev", "sub-conc", &[], "easy", true, "survey"),
        e(w, "EXIT_TO", "sub-conc", "sub-exit", &[(35.68975, 139.70080)], "easy", true, "survey"),
        e(w, "PATH_TO", "sub-door", "sub-conc", &[], "moderate", false, "survey"),
    ]);
    let mut conn = db.connect().map_err(s)?;
    let d = commit(&mut conn, &[], &nodes, &edges)?;
    db.checkpoint().map_err(s)?;
    Ok(d)
}

// ---------- route ----------
pub const ROUTE_CYPHER: &str = "MATCH (u:UserLocation {scn: $scn})
WITH u, point.distance(point({latitude: u.lat, longitude: u.lon}), point({latitude: $lat, longitude: $lon})) AS snap_m
ORDER BY snap_m LIMIT 1
MATCH p = (u)-[rels:PATH_TO|LIFT_TO|SKI_RUN|EXIT_TO*1..12]-(g {scn: $scn})
WHERE ($goal_id <> '' AND g.id = $goal_id) OR ($goal_id = '' AND g.goal = true)
WITH p, snap_m, reduce(t = 0, r IN rels | t + r.dist_m) AS total_m
ORDER BY total_m LIMIT 1
RETURN [x IN nodes(p) | properties(x)] AS nodes, [x IN nodes(p) | labels(x)[0]] AS labels,
       [r IN relationships(p) | properties(r)] AS edges, [r IN relationships(p) | type(r)] AS types, total_m, snap_m";

pub fn route(db: &Database, scn: &str, lat: f64, lon: f64, sf: Option<bool>, goal_id: Option<&str>) -> R<J> {
    let step_free = sf.unwrap_or(matches!(scn, "park" | "subway"));
    let gid = goal_id.unwrap_or("");
    let mut conn = db.connect().map_err(s)?;
    let mut p = BTreeMap::new();
    p.insert("scn".into(), Value::String(Arc::from(scn)));
    p.insert("lat".into(), Value::Float(lat));
    p.insert("lon".into(), Value::Float(lon));
    p.insert("goal_id".into(), Value::String(Arc::from(gid)));
    let res = conn.query_with_params(ROUTE_CYPHER, p).map_err(s)?;
    let row = res.rows.first().ok_or("no route found for scenario")?;
    let c: Vec<J> = row.iter().map(vj).collect();
    let (ns, ls, es, ts) = (c[0].as_array().unwrap(), c[1].as_array().unwrap(), c[2].as_array().unwrap(), c[3].as_array().unwrap());
    let nodes: Vec<J> = ns.iter().zip(ls).map(|(n, l)| { let mut n = n.clone(); n["label"] = l.clone(); n }).collect();
    let mut full: Vec<J> = vec![];
    let edges: Vec<J> = es
        .iter()
        .zip(ts)
        .enumerate()
        .map(|(i, (e, t))| {
            let pl: J = serde_json::from_str(e["polyline"].as_str().unwrap_or("[]")).unwrap_or(json!([]));
            full.extend(pl.as_array().cloned().unwrap_or_default());
            json!({"type":t,"from":nodes[i]["id"],"to":nodes[i+1]["id"],"dist_m":e["dist_m"],"difficulty":e["difficulty"],
                   "step_free":e["step_free"],"source":e["source"],"polyline":pl})
        })
        .collect();

    // Fetch all landmarks in this scenario so the UI can render every POI & let the user tap any destination
    let mut ap = BTreeMap::new();
    ap.insert("scn".into(), Value::String(Arc::from(scn)));
    let all_res = conn
        .query_with_params("MATCH (n {scn: $scn}) WHERE NOT n:UserLocation RETURN properties(n) AS props, labels(n)[0] AS lbl", ap)
        .map_err(s)?;
    let all_nodes: Vec<J> = all_res
        .rows
        .iter()
        .map(|r| {
            let mut obj = vj(&r[0]);
            obj["label"] = vj(&r[1]);
            obj
        })
        .collect();

    let executed = ROUTE_CYPHER
        .replace("$scn", &format!("'{scn}'"))
        .replace("$lat", &lat.to_string())
        .replace("$lon", &lon.to_string())
        .replace("$goal_id", &format!("'{gid}'"));
    Ok(json!({"scenario":scn,"nodes":nodes,"all_nodes":all_nodes,"edges":edges,"polyline":full,"total_m":c[4],"snap_m":c[5],
              "cypher":ROUTE_CYPHER,"cypher_executed":executed,"step_free":step_free}))
}

// ---------- scan insert ----------
#[derive(Deserialize, Clone, Debug)]
pub struct Lm {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub x: f64,
    pub y: f64,
}
#[derive(Deserialize, Clone, Debug)]
pub struct Pa {
    pub from: String,
    pub to: String,
    pub kind: Option<String>,
    pub difficulty: Option<String>,
    pub step_free: Option<bool>,
    pub points: Option<Vec<[f64; 2]>>,
}
#[derive(Deserialize, Clone, Debug)]
pub struct Extraction {
    pub landmarks: Vec<Lm>,
    pub paths: Vec<Pa>,
    #[serde(skip)]
    pub you_are_here_px: Option<[f64; 2]>,
}

pub fn insert_scanned_graph(db: &Database, ex: &Extraction, aff: &Affine, a1_gps: (f64, f64), source: &str, goal: Option<&str>) -> R<Vec<String>> {
    let sc = "scan";
    let g = |x: f64, y: f64| aff.apply((x, y));
    let mut nodes = vec![];
    for l in &ex.landmarks {
        let (lat, lon) = g(l.x, l.y);
        let label = match l.kind.as_deref().unwrap_or("waypoint") {
            "amenity" => "Amenity",
            "transit_door" | "exit" | "elevator" => "TransitDoor",
            _ => "Waypoint",
        };
        nodes.push(n(sc, label, &format!("scan-{}", l.id), l.name.as_deref().unwrap_or(&l.id), l.kind.as_deref().unwrap_or("waypoint"), lat, lon, false));
    }
    if nodes.len() < 2 {
        return Err("need at least 2 landmarks".into());
    }
    let d1 = |x: &N| haversine((x.lat, x.lon), a1_gps);
    let nearest = |k: &str| nodes.iter().enumerate().filter(|(_, x)| x.kind == k).min_by(|a, b| d1(a.1).total_cmp(&d1(b.1))).map(|(i, _)| i);
    let gi = goal
        .and_then(|g| nodes.iter().position(|x| x.id == g || x.name == g).or_else(|| nearest(g)))
        .or_else(|| nodes.iter().position(|x| x.label == "Amenity"))
        .unwrap_or(0);
    nodes[gi].goal = true;
    let first = nodes.iter().min_by(|a, b| d1(a).total_cmp(&d1(b))).map(|x| x.id.clone()).unwrap();
    nodes.push(n(sc, "UserLocation", "scan-you", "You (GPS)", "gps", a1_gps.0, a1_gps.1, false));
    let mut edges = vec![e(sc, "PATH_TO", "scan-you", &first, &[], "easy", true, source)];
    for p in &ex.paths {
        let typ = match p.kind.as_deref().unwrap_or("path") {
            "lift" => "LIFT_TO",
            "ski_run" => "SKI_RUN",
            "exit" => "EXIT_TO",
            _ => "PATH_TO",
        };
        let (f, t) = (format!("scan-{}", p.from), format!("scan-{}", p.to));
        if !nodes.iter().any(|x| x.id == f) || !nodes.iter().any(|x| x.id == t) {
            continue;
        }
        let mid: Vec<(f64, f64)> = p.points.clone().unwrap_or_default().iter().map(|q| g(q[0], q[1])).collect();
        edges.push(e(sc, typ, &f, &t, &mid, p.difficulty.as_deref().unwrap_or("easy"), p.step_free.unwrap_or(true), source));
    }
    if edges.len() < 2 {
        return Err("no valid paths extracted".into());
    }
    let mut conn = db.connect().map_err(s)?;
    let d = commit(&mut conn, &["MATCH (x {scn: 'scan'}) DETACH DELETE x"], &nodes, &edges)?;
    db.checkpoint().map_err(s)?;
    Ok(d)
}