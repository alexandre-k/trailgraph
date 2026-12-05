//! Graph types, value conversion, geo-referencing, and commit helpers.
//!
//! Cypher property keys (`lat`, `lon`, `scn`, `difficulty`, `step_free`, …) stay
//! stable on the wire; Rust identifiers use full domain words.

use relate::{Connection, Database, Value};
use serde_json::{json, Value as JsonValue};
use std::sync::Arc;

pub type GraphResult<T> = Result<T, String>;

/// Map any error into a String (Relate / IO / parse).
pub(super) fn to_error_string<ErrorType: ToString>(error: ErrorType) -> String {
    error.to_string()
}

#[derive(Clone)]
pub struct GraphNode {
    pub label: &'static str,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub latitude: f64,
    pub longitude: f64,
    pub is_goal: bool,
    pub scenario: String,
    pub is_hidden: bool,
}

#[derive(Clone)]
pub struct GraphEdge {
    pub edge_type: &'static str,
    pub from_id: String,
    pub to_id: String,
    pub intermediate_points: Vec<(f64, f64)>,
    pub difficulty: String,
    pub is_step_free: bool,
    pub source: String,
    pub scenario: String,
    pub color: Option<String>,
    pub is_bidirectional: bool,
}

pub fn json_to_relate_value(value: &JsonValue) -> Value {
    match value {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(flag) => Value::Bool(*flag),
        JsonValue::Number(number) => number
            .as_i64()
            .map(Value::Int)
            .unwrap_or_else(|| Value::Float(number.as_f64().unwrap_or(0.0))),
        JsonValue::String(text) => Value::String(Arc::from(text.as_str())),
        JsonValue::Array(items) => {
            Value::List(Arc::new(items.iter().map(json_to_relate_value).collect()))
        }
        JsonValue::Object(map) => Value::Map(Arc::new(
            map.iter()
                .map(|(key, child)| (key.clone(), json_to_relate_value(child)))
                .collect(),
        )),
    }
}

pub fn relate_value_to_json(value: &Value) -> JsonValue {
    match value {
        Value::Null => JsonValue::Null,
        Value::Bool(flag) => json!(flag),
        Value::Int(integer) => json!(integer),
        Value::Float(float) => json!(float),
        Value::String(text) => json!(&**text),
        Value::List(items) => JsonValue::Array(items.iter().map(relate_value_to_json).collect()),
        Value::Map(map) => JsonValue::Object(
            map.iter()
                .map(|(key, child)| (key.clone(), relate_value_to_json(child)))
                .collect(),
        ),
        other => json!(other.to_string()),
    }
}

pub fn haversine(from: (f64, f64), to: (f64, f64)) -> f64 {
    let earth_radius_meters = 6_371_000.0_f64;
    let from_lat_rad = from.0.to_radians();
    let to_lat_rad = to.0.to_radians();
    let delta_lat = (to.0 - from.0).to_radians();
    let delta_lon = (to.1 - from.1).to_radians();
    let half_chord = (delta_lat / 2.0).sin().powi(2)
        + from_lat_rad.cos() * to_lat_rad.cos() * (delta_lon / 2.0).sin().powi(2);
    2.0 * earth_radius_meters * half_chord.sqrt().asin()
}

/// Affine transform from map-pixel space to GPS (latitude, longitude).
pub struct AffineTransform {
    scale_rotate: (f64, f64),
    translation: (f64, f64),
    longitude_scale: f64,
}

fn complex_multiply(left: (f64, f64), right: (f64, f64)) -> (f64, f64) {
    (
        left.0 * right.0 - left.1 * right.1,
        left.0 * right.1 + left.1 * right.0,
    )
}

fn complex_divide(numerator: (f64, f64), denominator: (f64, f64)) -> (f64, f64) {
    let norm_squared = denominator.0 * denominator.0 + denominator.1 * denominator.1;
    (
        (numerator.0 * denominator.0 + numerator.1 * denominator.1) / norm_squared,
        (numerator.1 * denominator.0 - numerator.0 * denominator.1) / norm_squared,
    )
}

pub fn pixel_to_gps(
    pixel_anchor_1: (f64, f64),
    gps_anchor_1: (f64, f64),
    pixel_anchor_2: (f64, f64),
    gps_anchor_2: (f64, f64),
) -> GraphResult<AffineTransform> {
    let longitude_scale = (((gps_anchor_1.0 + gps_anchor_2.0) / 2.0).to_radians()).cos();
    let pixel_1 = (pixel_anchor_1.0, -pixel_anchor_1.1);
    let pixel_2 = (pixel_anchor_2.0, -pixel_anchor_2.1);
    let world_1 = (gps_anchor_1.1 * longitude_scale, gps_anchor_1.0);
    let world_2 = (gps_anchor_2.1 * longitude_scale, gps_anchor_2.0);
    if (pixel_2.0 - pixel_1.0).abs() + (pixel_2.1 - pixel_1.1).abs() < 1e-6 {
        return Err("anchors must be distinct pixels".into());
    }
    let scale_rotate = complex_divide(
        (world_2.0 - world_1.0, world_2.1 - world_1.1),
        (pixel_2.0 - pixel_1.0, pixel_2.1 - pixel_1.1),
    );
    let scaled_pixel_1 = complex_multiply(scale_rotate, pixel_1);
    Ok(AffineTransform {
        scale_rotate,
        translation: (world_1.0 - scaled_pixel_1.0, world_1.1 - scaled_pixel_1.1),
        longitude_scale,
    })
}

impl AffineTransform {
    pub fn apply(&self, pixel: (f64, f64)) -> (f64, f64) {
        let world = complex_multiply(self.scale_rotate, (pixel.0, -pixel.1));
        (
            (world.1 + self.translation.1),
            (world.0 + self.translation.0) / self.longitude_scale,
        )
    }
}

pub(super) fn commit_graph(
    connection: &mut Connection,
    preamble_queries: &[&str],
    nodes: &[GraphNode],
    edges: &[GraphEdge],
) -> GraphResult<Vec<String>> {
    let mut statements = Vec::new();
    for query in preamble_queries {
        connection.run(query, None).map_err(to_error_string)?;
        statements.push((*query).into());
    }
    for node in nodes {
        // Cypher property keys remain lat/lon/scn/goal/hidden for wire stability.
        let query = format!(
            "CREATE (:{} {{id: '{}', name: '{}', kind: '{}', lat: {}, lon: {}, goal: {}, scn: '{}', hidden: {}}})",
            node.label,
            node.id.replace('\'', "\\'"),
            node.name.replace('\'', "\\'"),
            node.kind.replace('\'', "\\'"),
            node.latitude,
            node.longitude,
            node.is_goal,
            node.scenario.replace('\'', "\\'"),
            node.is_hidden,
        );
        connection.run(&query, None).map_err(to_error_string)?;
        statements.push(query);
    }
    for edge in edges {
        let midpoints: Vec<String> = edge
            .intermediate_points
            .iter()
            .map(|(latitude, longitude)| format!("{{lat: {latitude}, lon: {longitude}}}"))
            .collect();
        let color_literal = edge
            .color
            .as_ref()
            .map(|color| format!("'{}'", color.replace('\'', "\\'")))
            .unwrap_or_else(|| "null".into());
        let query = format!(
            "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (a)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}', color: {}, bidirectional: {}}}] ->(b)",
            edge.from_id.replace('\'', "\\'"),
            edge.to_id.replace('\'', "\\'"),
            edge.edge_type,
            midpoints.join(", "),
            edge.difficulty.replace('\'', "\\'"),
            edge.is_step_free,
            edge.source.replace('\'', "\\'"),
            edge.scenario.replace('\'', "\\'"),
            color_literal,
            edge.is_bidirectional,
        );
        let query = query.replace("] ->(", "]->(");
        connection.run(&query, None).map_err(to_error_string)?;
        statements.push(query);
        if edge.is_bidirectional {
            let midpoints_reversed: Vec<String> = edge
                .intermediate_points
                .iter()
                .rev()
                .map(|(latitude, longitude)| format!("{{lat: {latitude}, lon: {longitude}}}"))
                .collect();
            let reverse_query = format!(
                "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (b)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}', color: {}, bidirectional: true}}]->(a)",
                edge.from_id.replace('\'', "\\'"),
                edge.to_id.replace('\'', "\\'"),
                edge.edge_type,
                midpoints_reversed.join(", "),
                edge.difficulty.replace('\'', "\\'"),
                edge.is_step_free,
                edge.source.replace('\'', "\\'"),
                edge.scenario.replace('\'', "\\'"),
                color_literal,
            );
            connection
                .run(&reverse_query, None)
                .map_err(to_error_string)?;
            statements.push(reverse_query);
        }
    }
    Ok(statements)
}

pub(super) fn make_node(
    scenario: &str,
    label: &'static str,
    id: &str,
    name: &str,
    kind: &str,
    latitude: f64,
    longitude: f64,
    is_goal: bool,
) -> GraphNode {
    GraphNode {
        label,
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        latitude,
        longitude,
        is_goal,
        scenario: scenario.into(),
        is_hidden: false,
    }
}

pub(super) fn make_hidden_node(
    scenario: &str,
    label: &'static str,
    id: &str,
    name: &str,
    kind: &str,
    latitude: f64,
    longitude: f64,
) -> GraphNode {
    GraphNode {
        label,
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        latitude,
        longitude,
        is_goal: false,
        scenario: scenario.into(),
        is_hidden: true,
    }
}

pub(super) fn make_bidirectional_edge(
    scenario: &str,
    edge_type: &'static str,
    from_id: &str,
    to_id: &str,
    intermediate_points: Vec<(f64, f64)>,
    difficulty: &str,
    is_step_free: bool,
    source: &str,
    color: Option<&str>,
) -> GraphEdge {
    GraphEdge {
        edge_type,
        from_id: from_id.into(),
        to_id: to_id.into(),
        intermediate_points,
        difficulty: difficulty.into(),
        is_step_free,
        source: source.into(),
        scenario: scenario.into(),
        color: color.map(str::to_string),
        is_bidirectional: true,
    }
}

pub(super) fn make_directed_edge(
    scenario: &str,
    edge_type: &'static str,
    from_id: &str,
    to_id: &str,
    intermediate_points: Vec<(f64, f64)>,
    difficulty: &str,
    is_step_free: bool,
    source: &str,
    color: Option<&str>,
) -> GraphEdge {
    GraphEdge {
        edge_type,
        from_id: from_id.into(),
        to_id: to_id.into(),
        intermediate_points,
        difficulty: difficulty.into(),
        is_step_free,
        source: source.into(),
        scenario: scenario.into(),
        color: color.map(str::to_string),
        is_bidirectional: false,
    }
}

pub fn open(path: &str) -> GraphResult<Arc<Database>> {
    Database::open(path)
        .map(Arc::new)
        .map_err(to_error_string)
}
