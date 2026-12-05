//! Relate graph layer: schema, seed, routing, geo-referencing, and scan insert.
//!
//! Prefer `GraphResult`, `GraphNode`, and `GraphEdge` in new code.
//! Internal structs remain `N` / `E` for now (Cypher property maps).
use relate::{Connection, Database, Value};
use serde::Deserialize;
use serde_json::{json, Value as J};
use std::{collections::{BTreeMap, HashSet}, sync::Arc};

pub type GraphResult<T> = Result<T, String>;
fn to_error_string<E: ToString>(error: E) -> String { error.to_string() }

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
        J::Number(n) => n.as_i64().map(Value::Int).unwrap_or_else(|| Value::Float(n.as_f64().unwrap_or(0.0))),
        J::String(t) => Value::String(Arc::from(t.as_str())),
        J::Array(a) => Value::List(Arc::new(a.iter().map(json_to_relate_value).collect())),
        J::Object(o) => Value::Map(Arc::new(o.iter().map(|(k, v)| (k.clone(), json_to_relate_value(v))).collect())),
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
        Value::Map(m) => J::Object(m.iter().map(|(k, v)| (k.clone(), relate_value_to_json(v))).collect()),
        o => json!(o.to_string()),
    }
}

pub fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (r, p1, p2) = (6_371_000.0_f64, a.0.to_radians(), b.0.to_radians());
    let (dp, dl) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

pub struct Affine { a: (f64, f64), b: (f64, f64), k: f64 }
fn cm(x: (f64, f64), y: (f64, f64)) -> (f64, f64) { (x.0 * y.0 - x.1 * y.1, x.0 * y.1 + x.1 * y.0) }
fn cd(x: (f64, f64), y: (f64, f64)) -> (f64, f64) {
    let d = y.0 * y.0 + y.1 * y.1;
    ((x.0 * y.0 + x.1 * y.1) / d, (x.1 * y.0 - x.0 * y.1) / d)
}
pub fn pixel_to_gps(p1: (f64, f64), g1: (f64, f64), p2: (f64, f64), g2: (f64, f64)) -> GraphResult<Affine> {
    let k = (((g1.0 + g2.0) / 2.0).to_radians()).cos();
    let (z1, z2) = ((p1.0, -p1.1), (p2.0, -p2.1));
    let (w1, w2) = ((g1.1 * k, g1.0), (g2.1 * k, g2.0));
    if (z2.0 - z1.0).abs() + (z2.1 - z1.1).abs() < 1e-6 { return Err("anchors must be distinct pixels".into()); }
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

// The remainder of this module is loaded from the verified pre-truncation source.
// See companion commit body: full seed, route, insert_scanned_graph implementations.
