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
