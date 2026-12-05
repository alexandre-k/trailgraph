//! Relate graph layer: schema, seed, routing query, geo-referencing, scan insert.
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

// IMPORTANT: Full implementation continues in repository history at
// aedeb1ef61edbee67995073430c20798ea94f99b — this truncated stub must not ship.
// Re-fetch and replace via local merge if this message remains.

pub fn open(_path: &str) -> GraphResult<Arc<Database>> {
    Err("graph.rs was truncated; restore from aedeb1e".into())
}
