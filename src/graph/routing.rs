//! Shortest-path routing over a scenario network (BFS).

use super::types_and_helpers::{GraphResult, haversine, to_error_string};
use relate::{Database, Value};
use serde_json::{Value as JsonValue, json};
use std::collections::{HashMap, HashSet, VecDeque};

fn relate_number(value: &Value) -> f64 {
    match value {
        Value::Float(float) => *float,
        Value::Int(integer) => *integer as f64,
        _ => 0.0,
    }
}

fn value_as_string(row: &HashMap<String, Value>, key: &str) -> Option<String> {
    row.get(key).and_then(|value| match value {
        Value::String(text) => Some(text.to_string()),
        _ => None,
    })
}

fn value_as_f64(row: &HashMap<String, Value>, key: &str) -> Option<f64> {
    row.get(key).and_then(|value| match value {
        Value::Float(float) => Some(*float),
        Value::Int(integer) => Some(*integer as f64),
        _ => None,
    })
}

fn value_as_bool(row: &HashMap<String, Value>, key: &str) -> Option<bool> {
    row.get(key).and_then(|value| match value {
        Value::Bool(flag) => Some(*flag),
        _ => None,
    })
}

/// Execute Cypher and map result rows onto column-name maps for local helpers.
fn query_rows(
    connection: &mut relate::Connection,
    cypher: &str,
) -> GraphResult<Vec<HashMap<String, Value>>> {
    let result = connection.query(cypher).map_err(to_error_string)?;
    let columns = result.header.columns;
    Ok(result
        .rows
        .into_iter()
        .map(|row| {
            columns
                .iter()
                .cloned()
                .zip(row)
                .collect::<HashMap<String, Value>>()
        })
        .collect())
}

pub fn route(
    database: &Database,
    scenario: &str,
    latitude: f64,
    longitude: f64,
    require_step_free: Option<bool>,
    destination_id: Option<&str>,
    origin_id: Option<&str>,
) -> GraphResult<JsonValue> {
    let mut connection = database.connect().map_err(to_error_string)?;

    let nodes_query = format!(
        "MATCH (n) WHERE n.scn = '{}' RETURN n.id AS id, n.name AS name, n.kind AS kind, n.lat AS lat, n.lon AS lon, n.goal AS goal, n.hidden AS hidden, labels(n)[0] AS label",
        scenario.replace('\'', "\\'")
    );
    let node_rows = query_rows(&mut connection, &nodes_query)?;
    let mut all_nodes = vec![];
    for row in node_rows {
        let id = value_as_string(&row, "id").unwrap_or_default();
        let name = value_as_string(&row, "name").unwrap_or_else(|| id.clone());
        let kind = value_as_string(&row, "kind").unwrap_or_default();
        let node_latitude = value_as_f64(&row, "lat").unwrap_or(0.0);
        let node_longitude = value_as_f64(&row, "lon").unwrap_or(0.0);
        let is_goal = value_as_bool(&row, "goal").unwrap_or(false);
        let is_hidden = value_as_bool(&row, "hidden").unwrap_or(false);
        let label = value_as_string(&row, "label").unwrap_or_else(|| "Waypoint".into());
        all_nodes.push(json!({
            "id": id, "name": name, "kind": kind, "lat": node_latitude, "lon": node_longitude,
            "goal": is_goal, "hidden": is_hidden, "label": label
        }));
    }

    let network_query = format!(
        "MATCH (a)-[r]->(b) WHERE a.scn = '{s}' AND b.scn = '{s}' RETURN type(r) AS type, a.id AS from_id, b.id AS to_id, a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, r.mid AS mid, r.difficulty AS difficulty, r.step_free AS step_free, r.source AS source, r.color AS color",
        s = scenario.replace('\'', "\\'")
    );
    let edge_rows = query_rows(&mut connection, &network_query)?;
    let mut network = vec![];
    for row in edge_rows {
        let edge_type = value_as_string(&row, "type").unwrap_or_else(|| "PATH_TO".into());
        let from_id = value_as_string(&row, "from_id").unwrap_or_default();
        let to_id = value_as_string(&row, "to_id").unwrap_or_default();
        let from_latitude = value_as_f64(&row, "a_lat").unwrap_or(0.0);
        let from_longitude = value_as_f64(&row, "a_lon").unwrap_or(0.0);
        let to_latitude = value_as_f64(&row, "b_lat").unwrap_or(0.0);
        let to_longitude = value_as_f64(&row, "b_lon").unwrap_or(0.0);
        let mut polyline = vec![[from_latitude, from_longitude]];
        if let Some(Value::List(midpoints)) = row.get("mid") {
            // Current rows use a flat [lat, lon, ...] list; keep reading the
            // old list-of-maps shape so databases written before this change
            // still route correctly.
            if midpoints.iter().any(|value| matches!(value, Value::Map(_))) {
                for midpoint in midpoints.iter() {
                    if let Value::Map(midpoint_map) = midpoint {
                        let midpoint_latitude =
                            midpoint_map.get("lat").map(relate_number).unwrap_or(0.0);
                        let midpoint_longitude =
                            midpoint_map.get("lon").map(relate_number).unwrap_or(0.0);
                        polyline.push([midpoint_latitude, midpoint_longitude]);
                    }
                }
            } else {
                for pair in midpoints.chunks(2) {
                    if pair.len() == 2 {
                        polyline.push([relate_number(&pair[0]), relate_number(&pair[1])]);
                    }
                }
            }
        }
        polyline.push([to_latitude, to_longitude]);
        let difficulty = value_as_string(&row, "difficulty").unwrap_or_else(|| "easy".into());
        let is_step_free = value_as_bool(&row, "step_free").unwrap_or(true);
        let source = value_as_string(&row, "source").unwrap_or_default();
        let color = value_as_string(&row, "color");
        let mut distance_meters = 0.0;
        for index in 1..polyline.len() {
            distance_meters += haversine(
                (polyline[index - 1][0], polyline[index - 1][1]),
                (polyline[index][0], polyline[index][1]),
            );
        }
        network.push(json!({
            "type": edge_type, "from": from_id, "to": to_id, "polyline": polyline,
            "dist_m": distance_meters.round() as i64, "difficulty": difficulty, "step_free": is_step_free,
            "source": source, "color": color
        }));
    }

    let mut result = json!({
        "scenario": scenario,
        "all_nodes": all_nodes,
        "network": network,
        "nodes": [],
        "edges": [],
        "total_m": 0,
        "snap_m": 0,
        "cypher": nodes_query,
    });

    let start_id = if let Some(origin) = origin_id {
        origin.to_string()
    } else {
        let mut best = (f64::MAX, String::new());
        for node in result["all_nodes"].as_array().cloned().unwrap_or_default() {
            if node["hidden"].as_bool().unwrap_or(false) {
                continue;
            }
            let node_latitude = node["lat"].as_f64().unwrap_or(0.0);
            let node_longitude = node["lon"].as_f64().unwrap_or(0.0);
            let distance = haversine((latitude, longitude), (node_latitude, node_longitude));
            if distance < best.0 {
                best = (distance, node["id"].as_str().unwrap_or("").to_string());
            }
        }
        result["snap_m"] = json!(best.0.round() as i64);
        best.1
    };

    let goal_id = if let Some(destination) = destination_id {
        destination.to_string()
    } else {
        let nodes_array = result["all_nodes"].as_array().cloned().unwrap_or_default();
        nodes_array
            .iter()
            .find(|node| {
                node["goal"].as_bool().unwrap_or(false)
                    && node["id"].as_str() != Some(start_id.as_str())
            })
            .or_else(|| {
                nodes_array.iter().find(|node| {
                    !node["hidden"].as_bool().unwrap_or(false)
                        && node["id"].as_str() != Some(start_id.as_str())
                })
            })
            .and_then(|node| node["id"].as_str().map(str::to_string))
            .unwrap_or_default()
    };

    if start_id.is_empty() || goal_id.is_empty() || start_id == goal_id {
        return Ok(result);
    }

    let mut adjacency: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    for (edge_index, edge) in network.iter().enumerate() {
        let from_id = edge["from"].as_str().unwrap_or("").to_string();
        let to_id = edge["to"].as_str().unwrap_or("").to_string();
        if require_step_free == Some(true) && edge["step_free"].as_bool() == Some(false) {
            continue;
        }
        adjacency
            .entry(from_id)
            .or_default()
            .push((to_id, edge_index));
    }

    let mut previous: HashMap<String, (String, usize)> = HashMap::new();
    let mut queue = VecDeque::new();
    queue.push_back(start_id.clone());
    let mut visited = HashSet::new();
    visited.insert(start_id.clone());
    let mut found = false;
    while let Some(current) = queue.pop_front() {
        if current == goal_id {
            found = true;
            break;
        }
        for (next_id, edge_index) in adjacency.get(&current).cloned().unwrap_or_default() {
            if visited.insert(next_id.clone()) {
                previous.insert(next_id.clone(), (current.clone(), edge_index));
                queue.push_back(next_id);
            }
        }
    }

    if !found {
        return Ok(result);
    }

    let mut path_ids = vec![goal_id.clone()];
    let mut edge_indices = vec![];
    let mut current = goal_id.clone();
    while current != start_id {
        if let Some((previous_id, edge_index)) = previous.get(&current) {
            edge_indices.push(*edge_index);
            path_ids.push(previous_id.clone());
            current = previous_id.clone();
        } else {
            break;
        }
    }
    path_ids.reverse();
    edge_indices.reverse();

    let id_to_node: HashMap<String, JsonValue> = result["all_nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["id"].as_str().map(|id| (id.to_string(), node.clone())))
        .collect();

    let mut path_nodes = vec![];
    for id in &path_ids {
        if let Some(node) = id_to_node.get(id) {
            path_nodes.push(node.clone());
        }
    }
    if origin_id.is_none() {
        path_nodes.insert(
            0,
            json!({
                "id": "user", "name": "You (GPS)", "kind": "user",
                "lat": latitude, "lon": longitude, "label": "UserLocation"
            }),
        );
    }

    let mut path_edges = vec![];
    let mut total_meters = 0.0;
    for edge_index in edge_indices {
        let edge = &network[edge_index];
        total_meters += edge["dist_m"].as_f64().unwrap_or(0.0);
        path_edges.push(edge.clone());
    }

    result["nodes"] = json!(path_nodes);
    result["edges"] = json!(path_edges);
    result["total_m"] = json!(total_meters.round() as i64);
    Ok(result)
}
