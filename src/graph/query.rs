//! Read back a scanned scenario as serializable RelateDB objects.

use super::types_and_helpers::{GraphResult, open, relate_value_to_json, to_error_string};
use relate::Database;
use serde::Serialize;
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Serialize)]
pub struct StoredNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
    pub is_hidden: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredEdge {
    pub from_id: String,
    pub to_id: String,
    pub edge_type: String,
    pub difficulty: String,
    pub is_step_free: bool,
    pub intermediate_points: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredGraph {
    pub nodes: Vec<StoredNode>,
    pub edges: Vec<StoredEdge>,
}

pub fn load_scenario_graph(database: &Database, scenario: &str) -> GraphResult<StoredGraph> {
    let escaped_scenario = scenario.replace('\'', "\\'");
    let mut connection = database.connect().map_err(to_error_string)?;

    let node_query = format!(
        "MATCH (n {{scn: '{escaped_scenario}'}}) RETURN n.id AS id, n.name AS name, n.kind AS kind, labels(n)[0] AS label, n.lat AS lat, n.lon AS lon, n.hidden AS hidden ORDER BY id"
    );
    let node_result = connection.query(&node_query).map_err(to_error_string)?;
    let node_columns = node_result.header.columns.clone();
    let mut nodes = Vec::new();
    for row in node_result.rows {
        let object = row_to_object(&node_columns, &row);
        nodes.push(StoredNode {
            id: json_string(&object, "id"),
            name: json_string(&object, "name"),
            kind: json_string(&object, "kind"),
            label: json_string(&object, "label"),
            latitude: json_number(&object, "lat"),
            longitude: json_number(&object, "lon"),
            is_hidden: json_bool(&object, "hidden"),
        });
    }

    let edge_query = format!(
        "MATCH (a {{scn: '{escaped_scenario}'}})-[r]->(b) RETURN a.id AS from_id, b.id AS to_id, type(r) AS edge_type, r.difficulty AS difficulty, r.step_free AS step_free, r.mid AS mid ORDER BY from_id, to_id"
    );
    let edge_result = connection.query(&edge_query).map_err(to_error_string)?;
    let edge_columns = edge_result.header.columns.clone();
    let mut edges = Vec::new();
    for row in edge_result.rows {
        let object = row_to_object(&edge_columns, &row);
        edges.push(StoredEdge {
            from_id: json_string(&object, "from_id"),
            to_id: json_string(&object, "to_id"),
            edge_type: json_string(&object, "edge_type"),
            difficulty: json_string(&object, "difficulty"),
            is_step_free: json_bool(&object, "step_free"),
            intermediate_points: json_points(&object, "mid"),
        });
    }

    Ok(StoredGraph { nodes, edges })
}

pub fn load_scenario_graph_from_path(
    database_path: &str,
    scenario: &str,
) -> GraphResult<StoredGraph> {
    let database = open(database_path)?;
    load_scenario_graph(&database, scenario)
}

fn row_to_object(columns: &[String], row: &[relate::Value]) -> serde_json::Map<String, JsonValue> {
    let mut object = serde_json::Map::new();
    for (column, value) in columns.iter().zip(row.iter()) {
        object.insert(column.clone(), relate_value_to_json(value));
    }
    object
}

fn json_string(object: &serde_json::Map<String, JsonValue>, key: &str) -> String {
    match object.get(key) {
        Some(JsonValue::String(text)) => text.clone(),
        Some(JsonValue::Null) | None => String::new(),
        Some(other) => other.to_string().trim_matches('"').to_string(),
    }
}

fn json_number(object: &serde_json::Map<String, JsonValue>, key: &str) -> f64 {
    object.get(key).and_then(JsonValue::as_f64).unwrap_or(0.0)
}

fn json_bool(object: &serde_json::Map<String, JsonValue>, key: &str) -> bool {
    object
        .get(key)
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
}

fn json_points(object: &serde_json::Map<String, JsonValue>, key: &str) -> Vec<[f64; 2]> {
    let Some(items) = object.get(key).and_then(JsonValue::as_array) else {
        return Vec::new();
    };
    if items.iter().any(JsonValue::is_object) {
        return items
            .iter()
            .filter_map(|item| {
                let latitude = item.get("lat").and_then(JsonValue::as_f64)?;
                let longitude = item.get("lon").and_then(JsonValue::as_f64)?;
                Some([latitude, longitude])
            })
            .collect();
    }
    items
        .chunks(2)
        .filter_map(|pair| {
            let latitude = pair.first().and_then(JsonValue::as_f64)?;
            let longitude = pair.get(1).and_then(JsonValue::as_f64)?;
            Some([latitude, longitude])
        })
        .collect()
}
