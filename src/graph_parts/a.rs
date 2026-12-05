//! Relate graph layer: schema, seed, routing, geo-referencing, and scan insert.
//!
//! Prefer `GraphResult`, `GraphNode`, and `GraphEdge` in new code.
//! Internal structs remain `N` / `E` for compact seed builders; Cypher property keys stay stable.
use relate::{Connection, Database, Value};
use serde::Deserialize;
use serde_json::{json, Value as J};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

pub type GraphResult<T> = Result<T, String>;

/// Map any error into a String (Relate / IO / parse).
fn to_error_string<E: ToString>(error: E) -> String {
    error.to_string()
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
    pub hidden: bool,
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
    pub color: Option<String>,
    pub bidirectional: bool,
}

/// Preferred names for new code (aliases of internal `N` / `E`).
pub type GraphNode = N;
pub type GraphEdge = E;

pub fn json_to_relate_value(v: &J) -> Value {
    match v {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Number(n) => n
            .as_i64()
            .map(Value::Int)
            .unwrap_or_else(|| Value::Float(n.as_f64().unwrap_or(0.0))),
        J::String(t) => Value::String(Arc::from(t.as_str())),
        J::Array(a) => Value::List(Arc::new(a.iter().map(json_to_relate_value).collect())),
        J::Object(o) => Value::Map(Arc::new(
            o.iter()
                .map(|(k, v)| (k.clone(), json_to_relate_value(v)))
                .collect(),
        )),
    }
}

pub fn relate_value_to_json(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Float(f) => json!(f),
        Value::String(t) => json!(&**t),
        Value::List(l) => J::Array(l.iter().map(relate_value_to_json).collect()),
        Value::Map(m) => {
            J::Object(m.iter().map(|(k, v)| (k.clone(), relate_value_to_json(v))).collect())
        }
        other => json!(other.to_string()),
    }
}

pub fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (r, p1, p2) = (6_371_000.0_f64, a.0.to_radians(), b.0.to_radians());
    let (dp, dl) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

pub struct Affine {
    a: (f64, f64),
    b: (f64, f64),
    k: f64,
}

fn complex_mul(x: (f64, f64), y: (f64, f64)) -> (f64, f64) {
    (x.0 * y.0 - x.1 * y.1, x.0 * y.1 + x.1 * y.0)
}

fn complex_div(x: (f64, f64), y: (f64, f64)) -> (f64, f64) {
    let d = y.0 * y.0 + y.1 * y.1;
    ((x.0 * y.0 + x.1 * y.1) / d, (x.1 * y.0 - x.0 * y.1) / d)
}

pub fn pixel_to_gps(
    p1: (f64, f64),
    g1: (f64, f64),
    p2: (f64, f64),
    g2: (f64, f64),
) -> GraphResult<Affine> {
    let k = (((g1.0 + g2.0) / 2.0).to_radians()).cos();
    let (z1, z2) = ((p1.0, -p1.1), (p2.0, -p2.1));
    let (w1, w2) = ((g1.1 * k, g1.0), (g2.1 * k, g2.0));
    if (z2.0 - z1.0).abs() + (z2.1 - z1.1).abs() < 1e-6 {
        return Err("anchors must be distinct pixels".into());
    }
    let a = complex_div((w2.0 - w1.0, w2.1 - w1.1), (z2.0 - z1.0, z2.1 - z1.1));
    let az1 = complex_mul(a, z1);
    Ok(Affine {
        a,
        b: (w1.0 - az1.0, w1.1 - az1.1),
        k,
    })
}

impl Affine {
    pub fn apply(&self, p: (f64, f64)) -> (f64, f64) {
        let w = complex_mul(self.a, (p.0, -p.1));
        ((w.1 + self.b.1), (w.0 + self.b.0) / self.k)
    }
}

fn commit(
    conn: &mut Connection,
    pre: &[&str],
    nodes: &[N],
    edges: &[E],
) -> GraphResult<Vec<String>> {
    let mut out = Vec::new();
    for q in pre {
        conn.run(q, None).map_err(to_error_string)?;
        out.push((*q).into());
    }
    for n in nodes {
        let q = format!(
            "CREATE (:{} {{id: '{}', name: '{}', kind: '{}', lat: {}, lon: {}, goal: {}, scn: '{}', hidden: {}}})",
            n.label,
            n.id.replace('\'', "\\'"),
            n.name.replace('\'', "\\'"),
            n.kind.replace('\'', "\\'"),
            n.lat,
            n.lon,
            n.goal,
            n.scn.replace('\'', "\\'"),
            n.hidden,
        );
        conn.run(&q, None).map_err(to_error_string)?;
        out.push(q);
    }
    for e in edges {
        let mids: Vec<String> = e
            .mid
            .iter()
            .map(|(la, lo)| format!("{{lat: {la}, lon: {lo}}}"))
            .collect();
        let color = e
            .color
            .as_ref()
            .map(|c| format!("'{}'", c.replace('\'', "\\'")))
            .unwrap_or_else(|| "null".into());
        let q = format!(
            "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (a)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}', color: {}, bidirectional: {}}}] ->(b)",
            e.from.replace('\'', "\\'"),
            e.to.replace('\'', "\\'"),
            e.typ,
            mids.join(", "),
            e.diff.replace('\'', "\\'"),
            e.sf,
            e.src.replace('\'', "\\'"),
            e.scn.replace('\'', "\\'"),
            color,
            e.bidirectional,
        );
        let q = q.replace("] ->(", "]->(");
        conn.run(&q, None).map_err(to_error_string)?;
        out.push(q);
        if e.bidirectional {
            let mids_rev: Vec<String> = e
                .mid
                .iter()
                .rev()
                .map(|(la, lo)| format!("{{lat: {la}, lon: {lo}}}"))
                .collect();
            let q2 = format!(
                "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (b)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}', color: {}, bidirectional: true}}]->(a)",
                e.from.replace('\'', "\\'"),
                e.to.replace('\'', "\\'"),
                e.typ,
                mids_rev.join(", "),
                e.diff.replace('\'', "\\'"),
                e.sf,
                e.src.replace('\'', "\\'"),
                e.scn.replace('\'', "\\'"),
                color,
            );
            conn.run(&q2, None).map_err(to_error_string)?;
            out.push(q2);
        }
    }
    Ok(out)
}

fn n(
    scn: &str,
    label: &'static str,
    id: &str,
    name: &str,
    kind: &str,
    lat: f64,
    lon: f64,
    goal: bool,
) -> N {
    N {
        label,
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        lat,
        lon,
        goal,
        scn: scn.into(),
        hidden: false,
    }
}

fn nh(scn: &str, label: &'static str, id: &str, name: &str, kind: &str, lat: f64, lon: f64) -> N {
    N {
        label,
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        lat,
        lon,
        goal: false,
        scn: scn.into(),
        hidden: true,
    }
}

fn e(
    scn: &str,
    typ: &'static str,
    from: &str,
    to: &str,
    mid: Vec<(f64, f64)>,
    diff: &str,
    sf: bool,
    src: &str,
    color: Option<&str>,
) -> E {
    E {
        typ,
        from: from.into(),
        to: to.into(),
        mid,
        diff: diff.into(),
        sf,
        src: src.into(),
        scn: scn.into(),
        color: color.map(str::to_string),
        bidirectional: true,
    }
}

fn eb(
    scn: &str,
    typ: &'static str,
    from: &str,
    to: &str,
    mid: Vec<(f64, f64)>,
    diff: &str,
    sf: bool,
    src: &str,
    color: Option<&str>,
) -> E {
    E {
        typ,
        from: from.into(),
        to: to.into(),
        mid,
        diff: diff.into(),
        sf,
        src: src.into(),
        scn: scn.into(),
        color: color.map(str::to_string),
        bidirectional: false,
    }
}

pub fn open(path: &str) -> GraphResult<Arc<Database>> {
    Database::open(path)
        .map(Arc::new)
        .map_err(to_error_string)
}
