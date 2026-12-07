//! Shortest-path routing over a scenario/map network (distance-weighted Dijkstra).

use super::types_and_helpers::{
    decode_midpoint_list, haversine, query_to_row_maps, row_bool, row_f64, row_string, str_param,
    to_error_string, GraphResult,
};
use relate::{Database, Value};
use serde_json::{json, Value as JsonValue};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};
use std::time::Instant;

fn decode_polyline_midpoints(value: Option<&Value>) -> Vec<[f64; 2]> {
    let Some(Value::List(items)) = value else {
        return Vec::new();
    };
    if items.is_empty() {
        return Vec::new();
    }
    if matches!(items[0], Value::Map(_)) {
        return items
            .iter()
            .filter_map(|item| {
                let Value::Map(midpoint_map) = item else {
                    return None;
                };
                let latitude = midpoint_map.get("lat").and_then(|v| match v {
                    Value::Float(float_val) => Some(*float_val),
                    Value::Int(int_val) => Some(*int_val as f64),
                    _ => None,
                })?;
                let longitude = midpoint_map.get("lon").and_then(|v| match v {
                    Value::Float(float_val) => Some(*float_val),
                    Value::Int(int_val) => Some(*int_val as f64),
                    _ => None,
                })?;
                Some([latitude, longitude])
            })
            .collect();
    }
    let floats: Vec<f64> = items
        .iter()
        .filter_map(|item| match item {
            Value::Float(float_val) => Some(*float_val),
            Value::Int(int_val) => Some(*int_val as f64),
            _ => None,
        })
        .collect();
    floats
        .chunks_exact(2)
        .map(|pair| [pair[0], pair[1]])
        .collect()
}

fn difficulty_rank(difficulty: &str) -> u8 {
    match difficulty.to_ascii_lowercase().as_str() {
        "beginner" | "easy" => 1,
        "intermediate" | "moderate" => 2,
        "expert" | "hard" => 3,
        _ => 1,
    }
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

#[derive(Clone)]
struct DijkstraState {
    cost_meters: f64,
    node_id: String,
}

impl PartialEq for DijkstraState {
    fn eq(&self, other: &Self) -> bool {
        self.cost_meters.to_bits() == other.cost_meters.to_bits() && self.node_id == other.node_id
    }
}

impl Eq for DijkstraState {}

impl PartialOrd for DijkstraState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for DijkstraState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost_meters
            .total_cmp(&self.cost_meters)
            .then_with(|| other.node_id.cmp(&self.node_id))
    }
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
    route_with_options(
        database,
        scenario,
        latitude,
        longitude,
        require_step_free,
        None,
        destination_id,
        origin_id,
    )
}

fn resolve_node_identifier(all_nodes: &[JsonValue], query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(exact_id) = all_nodes
        .iter()
        .find(|node| node["id"].as_str() == Some(trimmed))
    {
        return exact_id["id"].as_str().map(str::to_string);
    }
    if let Some(exact_name) = all_nodes.iter().find(|node| {
        node["name"].as_str().map(str::trim) == Some(trimmed)
            || node["name_en"].as_str().map(str::trim) == Some(trimmed)
    }) {
        return exact_name["id"].as_str().map(str::to_string);
    }
    let needle = trimmed.to_ascii_lowercase();
    let mut best_poi_match: Option<String> = None;
    let mut best_any_match: Option<String> = None;
    for node in all_nodes {
        let Some(node_id) = node["id"].as_str() else {
            continue;
        };
        let matches_name = node["name"]
            .as_str()
            .is_some_and(|name| name.to_ascii_lowercase().contains(&needle));
        let matches_name_en = node["name_en"]
            .as_str()
            .is_some_and(|name_en| name_en.to_ascii_lowercase().contains(&needle));
        if matches_name || matches_name_en {
            let is_visible_poi =
                node["label"].as_str() == Some("POI") || !node["hidden"].as_bool().unwrap_or(false);
            if is_visible_poi && best_poi_match.is_none() {
                best_poi_match = Some(node_id.to_string());
            } else if best_any_match.is_none() {
                best_any_match = Some(node_id.to_string());
            }
        }
    }
    best_poi_match.or(best_any_match)
}

struct EdgeSnapCandidate {
    distance_meters: f64,
    projected_lat: f64,
    projected_lon: f64,
    segment_index: usize,
    edge_index: usize,
}

fn project_gps_onto_polyline(
    point_lat: f64,
    point_lon: f64,
    polyline: &[[f64; 2]],
) -> Option<(f64, f64, usize, f64)> {
    if polyline.len() < 2 {
        return None;
    }
    let meters_per_deg_lat = 111_320.0_f64;
    let meters_per_deg_lon = (111_320.0_f64 * point_lat.to_radians().cos().abs()).max(1e-4);

    let to_local_meters = |lat: f64, lon: f64| -> (f64, f64) {
        (
            (lon - point_lon) * meters_per_deg_lon,
            (lat - point_lat) * meters_per_deg_lat,
        )
    };

    let mut best_dist_sq = f64::INFINITY;
    let mut best_lat = polyline[0][0];
    let mut best_lon = polyline[0][1];
    let mut best_segment = 0usize;

    for (segment_index, segment) in polyline.windows(2).enumerate() {
        let start_pt = segment[0];
        let end_pt = segment[1];
        let (start_east, start_north) = to_local_meters(start_pt[0], start_pt[1]);
        let (end_east, end_north) = to_local_meters(end_pt[0], end_pt[1]);
        let delta_east = end_east - start_east;
        let delta_north = end_north - start_north;
        let length_sq = delta_east * delta_east + delta_north * delta_north;
        let fraction = if length_sq < 1e-12 {
            0.0
        } else {
            (-(start_east * delta_east + start_north * delta_north) / length_sq).clamp(0.0, 1.0)
        };
        let proj_east = start_east + fraction * delta_east;
        let proj_north = start_north + fraction * delta_north;
        let dist_sq = proj_east * proj_east + proj_north * proj_north;
        if dist_sq < best_dist_sq {
            best_dist_sq = dist_sq;
            best_lat = start_pt[0] + fraction * (end_pt[0] - start_pt[0]);
            best_lon = start_pt[1] + fraction * (end_pt[1] - start_pt[1]);
            best_segment = segment_index;
        }
    }

    let distance_meters = haversine((point_lat, point_lon), (best_lat, best_lon));
    Some((best_lat, best_lon, best_segment, distance_meters))
}

fn polyline_length_meters(polyline: &[[f64; 2]]) -> f64 {
    polyline
        .windows(2)
        .map(|pair| haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1])))
        .sum()
}

fn compute_reverse_reachable(
    adjacency: &HashMap<String, Vec<(String, usize, f64)>>,
    goal_id: &str,
) -> HashSet<String> {
    let mut reverse_adj: HashMap<String, Vec<String>> = HashMap::new();
    for (from_id, neighbors) in adjacency {
        for (to_id, _, _) in neighbors {
            reverse_adj
                .entry(to_id.clone())
                .or_default()
                .push(from_id.clone());
        }
    }
    let mut visited = HashSet::new();
    if goal_id.is_empty() {
        return visited;
    }
    let mut queue = VecDeque::new();
    visited.insert(goal_id.to_string());
    queue.push_back(goal_id.to_string());
    while let Some(current) = queue.pop_front() {
        if let Some(predecessors) = reverse_adj.get(&current) {
            for prev_id in predecessors {
                if visited.insert(prev_id.clone()) {
                    queue.push_back(prev_id.clone());
                }
            }
        }
    }
    visited
}

pub fn route_with_options(
    database: &Database,
    scenario: &str,
    latitude: f64,
    longitude: f64,
    require_step_free: Option<bool>,
    max_difficulty: Option<&str>,
    destination_id: Option<&str>,
    origin_id: Option<&str>,
) -> GraphResult<JsonValue> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let escaped_scenario = scenario.replace('\'', "\\'");

    let nodes_query = format!(
        "MATCH (n) WHERE n.scn = '{escaped_scenario}' AND NOT n:MapRecord RETURN n.id AS id, n.name AS name, n.name_en AS name_en, n.kind AS kind, n.category AS category, n.lat AS lat, n.lon AS lon, n.goal AS goal, n.hidden AS hidden, labels(n)[0] AS label"
    );
    let node_rows = query_rows(&mut connection, &nodes_query)?;
    let mut all_nodes = Vec::with_capacity(node_rows.len());
    for row in node_rows {
        let id = row_string(&row, "id").unwrap_or_default();
        let name = row_string(&row, "name").unwrap_or_else(|| id.clone());
        let name_en = row_string(&row, "name_en");
        let kind = row_string(&row, "kind").unwrap_or_default();
        let category = row_string(&row, "category").unwrap_or_else(|| kind.clone());
        let node_latitude = row_f64(&row, "lat").unwrap_or(0.0);
        let node_longitude = row_f64(&row, "lon").unwrap_or(0.0);
        let is_goal = row_bool(&row, "goal").unwrap_or(false);
        let label = row_string(&row, "label").unwrap_or_else(|| "Waypoint".into());
        let is_hidden = row_bool(&row, "hidden").unwrap_or(label == "Junction");
        all_nodes.push(json!({
            "id": id,
            "name": name,
            "name_en": name_en,
            "kind": kind,
            "category": category,
            "lat": node_latitude,
            "lon": node_longitude,
            "goal": is_goal,
            "hidden": is_hidden,
            "label": label,
        }));
    }

    let network_query = format!(
        "MATCH (a)-[r]->(b) WHERE a.scn = '{escaped_scenario}' AND b.scn = '{escaped_scenario}' RETURN type(r) AS type, a.id AS from_id, b.id AS to_id, a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, r.mid AS mid, r.dist_m AS dist_m, r.distance_m AS distance_m, r.length_m AS length_m, r.kind AS kind, r.difficulty AS difficulty, r.step_free AS step_free, r.source AS source, r.color AS color, r.bridged AS bridged, r.bidirectional AS bidirectional"
    );
    let edge_rows = query_rows(&mut connection, &network_query)?;
    let mut network = Vec::with_capacity(edge_rows.len());
    for row in edge_rows {
        let kind = row_string(&row, "kind").unwrap_or_else(|| "road".into());
        if kind == "poi_snap" {
            continue;
        }
        let edge_type = row_string(&row, "type").unwrap_or_else(|| "PATH_TO".into());
        let from_id = row_string(&row, "from_id").unwrap_or_default();
        let to_id = row_string(&row, "to_id").unwrap_or_default();
        let from_latitude = row_f64(&row, "a_lat").unwrap_or(0.0);
        let from_longitude = row_f64(&row, "a_lon").unwrap_or(0.0);
        let to_latitude = row_f64(&row, "b_lat").unwrap_or(0.0);
        let to_longitude = row_f64(&row, "b_lon").unwrap_or(0.0);

        let mut polyline = Vec::new();
        polyline.push([from_latitude, from_longitude]);
        polyline.extend(decode_polyline_midpoints(row.get("mid")));
        polyline.push([to_latitude, to_longitude]);

        let mut distance_meters = row_f64(&row, "dist_m")
            .or_else(|| row_f64(&row, "distance_m"))
            .or_else(|| row_f64(&row, "length_m"))
            .unwrap_or(0.0);
        if distance_meters <= 0.0 {
            distance_meters = polyline_length_meters(&polyline);
        }
        let difficulty = row_string(&row, "difficulty").unwrap_or_else(|| "easy".into());
        let is_step_free = row_bool(&row, "step_free").unwrap_or(true);
        let source = row_string(&row, "source").unwrap_or_default();
        let color = row_string(&row, "color");
        let is_bridged = row_bool(&row, "bridged").unwrap_or(false);
        let is_bidirectional = row_bool(&row, "bidirectional").unwrap_or(edge_type != "LIFT_TO");

        network.push(json!({
            "type": edge_type,
            "from": from_id,
            "to": to_id,
            "polyline": polyline,
            "dist_m": distance_meters.round() as i64,
            "kind": kind,
            "difficulty": difficulty,
            "step_free": is_step_free,
            "source": source,
            "color": color,
            "bridged": is_bridged,
            "bidirectional": is_bidirectional,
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
        "start_id": JsonValue::Null,
        "goal_id": JsonValue::Null,
        "cypher": nodes_query,
    });

    let max_diff_rank = max_difficulty.map(difficulty_rank);
    let mut adjacency: HashMap<String, Vec<(String, usize, f64)>> = HashMap::new();
    let mut routable_edge_indices: Vec<usize> = Vec::new();
    let mut directed_edge_pairs: HashSet<(String, String)> = HashSet::new();

    for (edge_index, edge) in network.iter().enumerate() {
        let from_id = edge["from"].as_str().unwrap_or("").to_string();
        let to_id = edge["to"].as_str().unwrap_or("").to_string();
        let edge_type = edge["type"].as_str().unwrap_or("");
        let edge_diff = edge["difficulty"].as_str().unwrap_or("easy");
        if require_step_free == Some(true) && edge["step_free"].as_bool() == Some(false) {
            continue;
        }
        if let Some(limit_rank) = max_diff_rank {
            if edge_type != "SNAPPED_TO" && difficulty_rank(edge_diff) > limit_rank {
                continue;
            }
        }
        let base_dist = edge["dist_m"].as_f64().unwrap_or(1.0).max(0.5);
        let weight = if edge["bridged"].as_bool() == Some(true) {
            base_dist * 1.35
        } else {
            base_dist
        };
        adjacency
            .entry(from_id.clone())
            .or_default()
            .push((to_id.clone(), edge_index, weight));
        directed_edge_pairs.insert((from_id.clone(), to_id.clone()));
        if edge_type == "SNAPPED_TO" {
            adjacency
                .entry(to_id.clone())
                .or_default()
                .push((from_id.clone(), edge_index, weight));
            directed_edge_pairs.insert((to_id, from_id));
        } else {
            routable_edge_indices.push(edge_index);
        }
    }

    let explicit_goal_id = destination_id.and_then(|destination| {
        resolve_node_identifier(&all_nodes, destination).or_else(|| Some(destination.to_string()))
    });

    let mut goal_id = if let Some(resolved_goal) = explicit_goal_id.clone() {
        resolved_goal
    } else {
        all_nodes
            .iter()
            .find(|node| node["goal"].as_bool().unwrap_or(false))
            .or_else(|| {
                all_nodes
                    .iter()
                    .find(|node| !node["hidden"].as_bool().unwrap_or(false))
            })
            .and_then(|node| node["id"].as_str().map(str::to_string))
            .unwrap_or_default()
    };

    let mut virtual_snap_node: Option<JsonValue> = None;

    let start_id = if let Some(origin) = origin_id {
        resolve_node_identifier(&all_nodes, origin).unwrap_or_else(|| origin.to_string())
    } else {
        let reachable_to_goal = compute_reverse_reachable(&adjacency, &goal_id);
        let mut best_node_reachable: Option<(f64, String)> = None;
        let mut best_node_any: Option<(f64, String)> = None;

        for node in &all_nodes {
            let node_id = node["id"].as_str().unwrap_or("");
            if !adjacency.contains_key(node_id) {
                continue;
            }
            let node_latitude = node["lat"].as_f64().unwrap_or(0.0);
            let node_longitude = node["lon"].as_f64().unwrap_or(0.0);
            let distance = haversine((latitude, longitude), (node_latitude, node_longitude));
            let is_goal_node = !goal_id.is_empty() && node_id == goal_id;

            if best_node_any
                .as_ref()
                .is_none_or(|(best_dist, _)| distance < *best_dist)
            {
                best_node_any = Some((distance, node_id.to_string()));
            }
            if (!is_goal_node || distance < 5.0)
                && (reachable_to_goal.is_empty() || reachable_to_goal.contains(node_id))
                && best_node_reachable
                    .as_ref()
                    .is_none_or(|(best_dist, _)| distance < *best_dist)
            {
                best_node_reachable = Some((distance, node_id.to_string()));
            }
        }

        let mut best_edge_reachable: Option<EdgeSnapCandidate> = None;
        let mut best_edge_any: Option<EdgeSnapCandidate> = None;

        for &edge_index in &routable_edge_indices {
            let edge = &network[edge_index];
            let Some(polyline_arr) = edge["polyline"].as_array() else {
                continue;
            };
            let polyline: Vec<[f64; 2]> = polyline_arr
                .iter()
                .filter_map(|pair| Some([pair[0].as_f64()?, pair[1].as_f64()?]))
                .collect();
            let Some((projected_lat, projected_lon, segment_index, distance_meters)) =
                project_gps_onto_polyline(latitude, longitude, &polyline)
            else {
                continue;
            };
            let from_id = edge["from"].as_str().unwrap_or("");
            let to_id = edge["to"].as_str().unwrap_or("");
            let is_bidir = edge["bidirectional"].as_bool().unwrap_or(false)
                || directed_edge_pairs.contains(&(to_id.to_string(), from_id.to_string()));
            let edge_can_reach_goal = reachable_to_goal.is_empty()
                || reachable_to_goal.contains(to_id)
                || (is_bidir && reachable_to_goal.contains(from_id));

            if best_edge_any
                .as_ref()
                .is_none_or(|best| distance_meters < best.distance_meters)
            {
                best_edge_any = Some(EdgeSnapCandidate {
                    distance_meters,
                    projected_lat,
                    projected_lon,
                    segment_index,
                    edge_index,
                });
            }
            if edge_can_reach_goal
                && best_edge_reachable
                    .as_ref()
                    .is_none_or(|best| distance_meters < best.distance_meters)
            {
                best_edge_reachable = Some(EdgeSnapCandidate {
                    distance_meters,
                    projected_lat,
                    projected_lon,
                    segment_index,
                    edge_index,
                });
            }
        }

        let chosen_node = best_node_reachable.or(best_node_any);
        let chosen_edge = best_edge_reachable.or(best_edge_any);

        let use_edge_split = match (&chosen_edge, &chosen_node) {
            (Some(edge_cand), Some((node_dist, _))) => {
                edge_cand.distance_meters + 5.0 < *node_dist && *node_dist > 5.0
            }
            (Some(_), None) => true,
            _ => false,
        };

        if use_edge_split {
            let edge_cand = chosen_edge.unwrap();
            let base_edge = network[edge_cand.edge_index].clone();
            let from_id = base_edge["from"].as_str().unwrap_or("").to_string();
            let to_id = base_edge["to"].as_str().unwrap_or("").to_string();
            let polyline: Vec<[f64; 2]> = base_edge["polyline"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|pair| Some([pair[0].as_f64()?, pair[1].as_f64()?]))
                .collect();

            let snap_coord = [edge_cand.projected_lat, edge_cand.projected_lon];
            let dist_to_from = polyline
                .first()
                .map(|pt| haversine((pt[0], pt[1]), (snap_coord[0], snap_coord[1])))
                .unwrap_or(f64::INFINITY);
            let dist_to_to = polyline
                .last()
                .map(|pt| haversine((pt[0], pt[1]), (snap_coord[0], snap_coord[1])))
                .unwrap_or(f64::INFINITY);

            let is_bidir = base_edge["bidirectional"].as_bool().unwrap_or(false)
                || directed_edge_pairs.contains(&(to_id.clone(), from_id.clone()));

            if dist_to_from <= 5.0
                && is_bidir
                && (reachable_to_goal.is_empty() || reachable_to_goal.contains(&from_id))
            {
                result["snap_m"] = json!(edge_cand.distance_meters.round() as i64);
                from_id
            } else if dist_to_to <= 5.0
                && (reachable_to_goal.is_empty() || reachable_to_goal.contains(&to_id))
            {
                result["snap_m"] = json!(edge_cand.distance_meters.round() as i64);
                to_id
            } else {
                let virtual_id = "gps-snap".to_string();
                virtual_snap_node = Some(json!({
                    "id": virtual_id,
                    "name": "Road Snap Point",
                    "kind": "junction",
                    "category": "junction",
                    "lat": snap_coord[0],
                    "lon": snap_coord[1],
                    "goal": false,
                    "hidden": true,
                    "label": "Junction",
                }));

                // Forward sub-edge: gps-snap -> to_id
                let mut forward_poly = vec![snap_coord];
                for vertex in &polyline[(edge_cand.segment_index + 1)..] {
                    if haversine(
                        (forward_poly.last().unwrap()[0], forward_poly.last().unwrap()[1]),
                        (vertex[0], vertex[1]),
                    ) > 0.05
                    {
                        forward_poly.push(*vertex);
                    }
                }
                if forward_poly.len() < 2 {
                    if let Some(last_pt) = polyline.last() {
                        forward_poly.push(*last_pt);
                    }
                }
                let forward_dist_m = polyline_length_meters(&forward_poly).max(0.5);
                let forward_weight = if base_edge["bridged"].as_bool() == Some(true) {
                    forward_dist_m * 1.35
                } else {
                    forward_dist_m
                };
                let forward_edge_idx = network.len();
                let mut forward_edge = base_edge.clone();
                forward_edge["from"] = json!(virtual_id);
                forward_edge["to"] = json!(to_id);
                forward_edge["polyline"] = json!(forward_poly);
                forward_edge["dist_m"] = json!(forward_dist_m.round() as i64);
                network.push(forward_edge);
                adjacency
                    .entry(virtual_id.clone())
                    .or_default()
                    .push((to_id.clone(), forward_edge_idx, forward_weight));

                // Reverse sub-edge: gps-snap -> from_id (when edge is bidirectional)
                if is_bidir {
                    let mut reverse_poly = vec![snap_coord];
                    for vertex in polyline[..=edge_cand.segment_index].iter().rev() {
                        if haversine(
                            (reverse_poly.last().unwrap()[0], reverse_poly.last().unwrap()[1]),
                            (vertex[0], vertex[1]),
                        ) > 0.05
                        {
                            reverse_poly.push(*vertex);
                        }
                    }
                    if reverse_poly.len() < 2 {
                        if let Some(first_pt) = polyline.first() {
                            reverse_poly.push(*first_pt);
                        }
                    }
                    let reverse_dist_m = polyline_length_meters(&reverse_poly).max(0.5);
                    let reverse_weight = if base_edge["bridged"].as_bool() == Some(true) {
                        reverse_dist_m * 1.35
                    } else {
                        reverse_dist_m
                    };
                    let reverse_edge_idx = network.len();
                    let mut reverse_edge = base_edge;
                    reverse_edge["from"] = json!(virtual_id);
                    reverse_edge["to"] = json!(from_id);
                    reverse_edge["polyline"] = json!(reverse_poly);
                    reverse_edge["dist_m"] = json!(reverse_dist_m.round() as i64);
                    network.push(reverse_edge);
                    adjacency
                        .entry(virtual_id.clone())
                        .or_default()
                        .push((from_id, reverse_edge_idx, reverse_weight));
                }

                result["snap_m"] = json!(edge_cand.distance_meters.round() as i64);
                virtual_id
            }
        } else if let Some((node_dist, node_id)) = chosen_node {
            result["snap_m"] = json!(node_dist.round() as i64);
            node_id
        } else {
            String::new()
        }
    };

    if explicit_goal_id.is_none() && (goal_id.is_empty() || goal_id == start_id) {
        goal_id = all_nodes
            .iter()
            .find(|node| {
                node["goal"].as_bool().unwrap_or(false)
                    && node["id"].as_str() != Some(start_id.as_str())
            })
            .or_else(|| {
                all_nodes.iter().find(|node| {
                    !node["hidden"].as_bool().unwrap_or(false)
                        && node["id"].as_str() != Some(start_id.as_str())
                })
            })
            .and_then(|node| node["id"].as_str().map(str::to_string))
            .unwrap_or_default();
    }

    result["start_id"] = json!(start_id);
    result["goal_id"] = json!(goal_id);

    if start_id.is_empty() || goal_id.is_empty() || start_id == goal_id {
        return Ok(result);
    }

    let mut distances: HashMap<String, f64> = HashMap::new();
    let mut previous: HashMap<String, (String, usize)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    distances.insert(start_id.clone(), 0.0);
    heap.push(DijkstraState {
        cost_meters: 0.0,
        node_id: start_id.clone(),
    });

    let mut found = false;
    while let Some(DijkstraState {
        cost_meters,
        node_id,
    }) = heap.pop()
    {
        if node_id == goal_id {
            found = true;
            break;
        }
        if cost_meters > distances.get(&node_id).copied().unwrap_or(f64::INFINITY) + 1e-6 {
            continue;
        }
        for (next_id, edge_index, step_weight) in
            adjacency.get(&node_id).cloned().unwrap_or_default()
        {
            let next_cost = cost_meters + step_weight;
            if next_cost < distances.get(&next_id).copied().unwrap_or(f64::INFINITY) {
                distances.insert(next_id.clone(), next_cost);
                previous.insert(next_id.clone(), (node_id.clone(), edge_index));
                heap.push(DijkstraState {
                    cost_meters: next_cost,
                    node_id: next_id,
                });
            }
        }
    }

    if !found {
        return Ok(result);
    }

    let mut path_ids = vec![goal_id.clone()];
    let mut edge_indices = Vec::new();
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

    let mut id_to_node: HashMap<String, JsonValue> = result["all_nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| {
            node["id"]
                .as_str()
                .map(|id| (id.to_string(), node.clone()))
        })
        .collect();
    if let Some(snap_node) = virtual_snap_node {
        id_to_node.insert("gps-snap".to_string(), snap_node);
    }

    let mut path_nodes = Vec::new();
    for id in &path_ids {
        if let Some(node) = id_to_node.get(id) {
            path_nodes.push(node.clone());
        }
    }
    if origin_id.is_none() {
        path_nodes.insert(
            0,
            json!({
                "id": "user",
                "name": "You (GPS)",
                "kind": "user",
                "lat": latitude,
                "lon": longitude,
                "label": "UserLocation"
            }),
        );
    }

    let mut path_edges = Vec::new();
    let mut total_meters = 0.0;
    for edge_index in edge_indices {
        let edge = &network[edge_index];
        total_meters += edge["dist_m"].as_f64().unwrap_or(0.0);
        path_edges.push(edge.clone());
    }

    let cypher_start_id = path_ids
        .iter()
        .find(|node_id| node_id.as_str() != "gps-snap")
        .cloned()
        .unwrap_or_else(|| start_id.clone());

    let goal_display_name = id_to_node
        .get(&goal_id)
        .and_then(|node| node["name"].as_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&goal_id);
    let escaped_goal_name = goal_display_name.replace('\\', "\\\\").replace('"', "\\\"");
    let cypher_query = if origin_id.is_none() {
        format!("CALL trailgraph.route_from_gps($user_lat, $user_lon, \"{escaped_goal_name}\")")
    } else {
        format!(
            "MATCH (a {{id: '{cypher_start_id}', scn: '{escaped_scenario}'}}), (b {{id: '{goal_id}', scn: '{escaped_scenario}'}}) MATCH p = shortestPath((a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO|PATH|EXIT_TO*1..60]-(b)) RETURN p"
        )
    };

    result["nodes"] = json!(path_nodes);
    result["edges"] = json!(path_edges);
    result["total_m"] = json!(total_meters.round() as i64);
    result["cypher"] = json!(cypher_query);
    Ok(result)
}

#[derive(Clone, Debug)]
struct RouteFromGpsArgs {
    user_lat: f64,
    user_lon: f64,
    target_poi_name: Option<String>,
}

#[derive(Clone, Debug)]
struct InMemoryTraversalEdge {
    polyline_gps: Vec<[f64; 2]>,
    distance_meters: f64,
}

#[derive(Clone, Debug)]
struct RoadSnapSourceEdge {
    from_id: String,
    to_id: String,
    polyline_gps: Vec<[f64; 2]>,
    is_bridged: bool,
}

/// Detect whether a Cypher query invokes `CALL trailgraph.route_from_gps(...)`.
pub fn is_route_from_gps_procedure_call(cypher: &str) -> bool {
    let stripped = super::poi_snap::strip_cypher_comments(cypher);
    let compact = stripped.trim().trim_end_matches(';').trim();
    let lower = compact.to_ascii_lowercase();
    let Some(after_call) = lower.strip_prefix("call") else {
        return false;
    };
    if !after_call.starts_with(char::is_whitespace) {
        return false;
    }
    let after_name = after_call.trim_start();
    let Some(after_proc) = after_name.strip_prefix("trailgraph.route_from_gps") else {
        return false;
    };
    after_proc.trim_start().starts_with('(')
}

fn find_matching_paren_slice(source: &str, open_paren_offset: usize) -> GraphResult<&str> {
    let mut depth = 0usize;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escape_next = false;

    for (relative_offset, character) in source[open_paren_offset..].char_indices() {
        if escape_next {
            escape_next = false;
            continue;
        }
        if in_single_quote {
            if character == '\\' {
                escape_next = true;
            } else if character == '\'' {
                in_single_quote = false;
            }
            continue;
        }
        if in_double_quote {
            if character == '\\' {
                escape_next = true;
            } else if character == '"' {
                in_double_quote = false;
            }
            continue;
        }
        match character {
            '\'' => in_single_quote = true,
            '"' => in_double_quote = true,
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(&source[open_paren_offset + 1..open_paren_offset + relative_offset]);
                }
            }
            _ => {}
        }
    }

    Err("unclosed parenthesis in CALL trailgraph.route_from_gps(...)".to_string())
}

fn split_top_level_args(arg_slice: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escape_next = false;
    let mut paren_depth = 0usize;

    for (offset, character) in arg_slice.char_indices() {
        if escape_next {
            escape_next = false;
            continue;
        }
        if in_single_quote {
            if character == '\\' {
                escape_next = true;
            } else if character == '\'' {
                in_single_quote = false;
            }
            continue;
        }
        if in_double_quote {
            if character == '\\' {
                escape_next = true;
            } else if character == '"' {
                in_double_quote = false;
            }
            continue;
        }
        match character {
            '\'' => in_single_quote = true,
            '"' => in_double_quote = true,
            '(' | '[' | '{' => paren_depth += 1,
            ')' | ']' | '}' => paren_depth = paren_depth.saturating_sub(1),
            ',' if paren_depth == 0 => {
                parts.push(arg_slice[start..offset].trim());
                start = offset + 1;
            }
            _ => {}
        }
    }

    let tail = arg_slice[start..].trim();
    if !tail.is_empty() || !parts.is_empty() {
        parts.push(tail);
    }
    parts
}

fn json_value_as_f64(value: &JsonValue) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|integer| integer as f64))
        .or_else(|| value.as_str().and_then(|text| text.trim().parse::<f64>().ok()))
}

fn unescape_quoted_literal(raw_literal: &str) -> Option<String> {
    let trimmed = raw_literal.trim();
    let quote_char = if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        '"'
    } else if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        '\''
    } else {
        return None;
    };
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut result = String::with_capacity(inner.len());
    let mut escape_next = false;
    for character in inner.chars() {
        if escape_next {
            match character {
                '\\' => result.push('\\'),
                '"' => result.push('"'),
                '\'' => result.push('\''),
                'n' => result.push('\n'),
                't' => result.push('\t'),
                other => {
                    let _ = quote_char;
                    result.push(other);
                }
            }
            escape_next = false;
        } else if character == '\\' {
            escape_next = true;
        } else {
            result.push(character);
        }
    }
    Some(result)
}

fn resolve_float_arg(
    raw_token: Option<&str>,
    raw_params: Option<&JsonValue>,
    fallback_keys: &[&str],
    arg_name: &str,
) -> GraphResult<f64> {
    if let Some(token) = raw_token.map(str::trim).filter(|value| !value.is_empty()) {
        if let Some(param_key) = token.strip_prefix('$') {
            if let Some(param_value) = raw_params.and_then(|params| params.get(param_key)) {
                if let Some(number) = json_value_as_f64(param_value) {
                    return Ok(number);
                }
            }
            return Err(format!(
                "missing or invalid numeric Cypher parameter ${param_key} for {arg_name}"
            ));
        }
        return token
            .parse::<f64>()
            .map_err(|error| format!("invalid float argument for {arg_name} ('{token}'): {error}"));
    }

    for key in fallback_keys {
        if let Some(param_value) = raw_params.and_then(|params| params.get(*key)) {
            if let Some(number) = json_value_as_f64(param_value) {
                return Ok(number);
            }
        }
    }

    Err(format!(
        "missing coordinate parameter for {arg_name} in CALL trailgraph.route_from_gps(...)"
    ))
}

fn resolve_optional_string_arg(
    raw_token: Option<&str>,
    raw_params: Option<&JsonValue>,
    fallback_keys: &[&str],
) -> GraphResult<Option<String>> {
    if let Some(token) = raw_token.map(str::trim).filter(|value| !value.is_empty()) {
        if token.eq_ignore_ascii_case("null") {
            return Ok(None);
        }
        if let Some(param_key) = token.strip_prefix('$') {
            let Some(param_value) = raw_params.and_then(|params| params.get(param_key)) else {
                return Ok(None);
            };
            if param_value.is_null() {
                return Ok(None);
            }
            return Ok(param_value
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string));
        }
        if let Some(unescaped) = unescape_quoted_literal(token) {
            let trimmed = unescaped.trim().to_string();
            return Ok((!trimmed.is_empty()).then_some(trimmed));
        }
        return Err(format!(
            "target POI argument must be a quoted string, $parameter, or null (got '{token}')"
        ));
    }

    for key in fallback_keys {
        if let Some(param_value) = raw_params.and_then(|params| params.get(*key)) {
            if let Some(text) = param_value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                return Ok(Some(text.to_string()));
            }
        }
    }
    Ok(None)
}

fn parse_route_from_gps_args(
    cypher: &str,
    raw_params: Option<&JsonValue>,
) -> GraphResult<RouteFromGpsArgs> {
    let stripped = super::poi_snap::strip_cypher_comments(cypher);
    let lower = stripped.to_ascii_lowercase();
    let proc_offset = lower
        .find("trailgraph.route_from_gps")
        .ok_or_else(|| "missing trailgraph.route_from_gps procedure name".to_string())?;
    let after_proc_offset = proc_offset + "trailgraph.route_from_gps".len();
    let rel_open_paren = stripped[after_proc_offset..]
        .find('(')
        .ok_or_else(|| "missing '(' in CALL trailgraph.route_from_gps(...)".to_string())?;
    let arg_slice = find_matching_paren_slice(&stripped, after_proc_offset + rel_open_paren)?;
    let args = split_top_level_args(arg_slice);

    let user_lat = resolve_float_arg(args.first().copied(), raw_params, &["user_lat", "lat"], "user_lat")?;
    let user_lon = resolve_float_arg(args.get(1).copied(), raw_params, &["user_lon", "lon"], "user_lon")?;
    if !user_lat.is_finite() || !(-90.0..=90.0).contains(&user_lat) {
        return Err(format!("user_lat out of range: {user_lat}"));
    }
    if !user_lon.is_finite() || !(-180.0..=180.0).contains(&user_lon) {
        return Err(format!("user_lon out of range: {user_lon}"));
    }

    let target_poi_name = resolve_optional_string_arg(
        args.get(2).copied(),
        raw_params,
        &["target_poi_name", "target_poi", "to", "dest", "destination"],
    )?;

    Ok(RouteFromGpsArgs {
        user_lat,
        user_lon,
        target_poi_name,
    })
}

fn push_unique_lat_lon(coords: &mut Vec<[f64; 2]>, candidate: [f64; 2]) {
    if !candidate[0].is_finite() || !candidate[1].is_finite() {
        return;
    }
    let should_push = coords.last().is_none_or(|previous| {
        (previous[0] - candidate[0]).abs() > 1e-7 || (previous[1] - candidate[1]).abs() > 1e-7
    });
    if should_push {
        coords.push(candidate);
    }
}

fn insert_undirected_edge(
    traversal_edges: &mut Vec<InMemoryTraversalEdge>,
    best_pair_lookup: &mut HashMap<(String, String), (usize, f64)>,
    adjacency: &mut HashMap<String, Vec<(String, usize, f64)>>,
    from_id: String,
    to_id: String,
    polyline_gps: Vec<[f64; 2]>,
    distance_meters: f64,
    weight: f64,
) {
    if from_id.is_empty() || to_id.is_empty() || from_id == to_id || polyline_gps.len() < 2 {
        return;
    }
    let key = (from_id.clone(), to_id.clone());
    if let Some(&(existing_edge_index, existing_weight)) = best_pair_lookup.get(&key) {
        if weight >= existing_weight {
            return;
        }
        traversal_edges[existing_edge_index] = InMemoryTraversalEdge {
            polyline_gps,
            distance_meters,
        };
        best_pair_lookup.insert(key, (existing_edge_index, weight));
        if let Some(neighbors) = adjacency.get_mut(&from_id) {
            for entry in neighbors.iter_mut() {
                if entry.0 == to_id && entry.1 == existing_edge_index {
                    entry.2 = weight;
                }
            }
        }
        return;
    }

    let edge_index = traversal_edges.len();
    traversal_edges.push(InMemoryTraversalEdge {
        polyline_gps,
        distance_meters,
    });
    best_pair_lookup.insert(key, (edge_index, weight));
    adjacency
        .entry(from_id)
        .or_default()
        .push((to_id, edge_index, weight));
}

/// Execute stateless live GPS-to-POI routing for `CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)`.
/// Keeps `trailgraph.rl` strictly read-only: projects `($user_lat, $user_lon)` onto the nearest
/// `:PATH` segment in memory, traverses undirected `-[:PATH|PATH_TO|SNAPPED_TO|LIFT_TO|SKI_RUN|EXIT_TO*]-`
/// edges, and returns the exact Cypher envelope expected by `extractCypherRouteFromResult`.
pub fn route_from_gps_cypher(
    database: &Database,
    map_id: &str,
    cypher: &str,
    raw_params: Option<&JsonValue>,
) -> GraphResult<JsonValue> {
    let started = Instant::now();
    let args = parse_route_from_gps_args(cypher, raw_params)?;

    let mut connection = database.connect().map_err(to_error_string)?;
    let mut map_params = BTreeMap::new();
    map_params.insert("id".into(), str_param(map_id));

    let node_rows = query_to_row_maps(
        &mut connection,
        "MATCH (n) WHERE (n.scn = $id OR n.map_id = $id) AND NOT n:MapRecord \
         RETURN n.id AS id, n.name AS name, n.name_en AS name_en, n.kind AS kind, \
                n.category AS category, n.lat AS lat, n.lon AS lon, n.goal AS goal, \
                n.hidden AS hidden, labels(n)[0] AS label",
        &map_params,
    )?;

    let mut all_nodes = Vec::with_capacity(node_rows.len());
    for row in node_rows {
        let Some(id) = row_string(&row, "id").filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        let Some(node_lat) = row_f64(&row, "lat") else {
            continue;
        };
        let Some(node_lon) = row_f64(&row, "lon") else {
            continue;
        };
        let name = row_string(&row, "name").unwrap_or_else(|| id.clone());
        let name_en = row_string(&row, "name_en");
        let kind = row_string(&row, "kind").unwrap_or_default();
        let category = row_string(&row, "category").unwrap_or_else(|| kind.clone());
        let is_goal = row_bool(&row, "goal").unwrap_or(false);
        let label = row_string(&row, "label").unwrap_or_else(|| "Junction".into());
        let is_hidden = row_bool(&row, "hidden").unwrap_or(label == "Junction");
        all_nodes.push(json!({
            "id": id,
            "name": name,
            "name_en": name_en,
            "kind": kind,
            "category": category,
            "lat": node_lat,
            "lon": node_lon,
            "goal": is_goal,
            "hidden": is_hidden,
            "label": label,
        }));
    }

    let goal_id = if let Some(target_name) = args.target_poi_name.as_deref() {
        resolve_node_identifier(&all_nodes, target_name).ok_or_else(|| {
            format!("target POI '{target_name}' not found in map '{map_id}'")
        })?
    } else {
        all_nodes
            .iter()
            .find(|node| node["goal"].as_bool().unwrap_or(false))
            .or_else(|| {
                all_nodes.iter().find(|node| {
                    node["label"].as_str() == Some("POI") || !node["hidden"].as_bool().unwrap_or(false)
                })
            })
            .and_then(|node| node["id"].as_str().map(str::to_string))
            .ok_or_else(|| format!("no target POI found in map '{map_id}'"))?
    };

    let goal_node = all_nodes
        .iter()
        .find(|node| node["id"].as_str() == Some(goal_id.as_str()))
        .ok_or_else(|| format!("target node '{goal_id}' missing coordinates"))?;
    let goal_name = goal_node["name"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(&goal_id)
        .to_string();
    let goal_lat = goal_node["lat"].as_f64().unwrap_or(0.0);
    let goal_lon = goal_node["lon"].as_f64().unwrap_or(0.0);

    let edge_rows = query_to_row_maps(
        &mut connection,
        "MATCH (a)-[r]->(b) \
         WHERE (a.scn = $id OR a.map_id = $id) AND (b.scn = $id OR b.map_id = $id) \
           AND NOT a:MapRecord AND NOT b:MapRecord \
         RETURN type(r) AS type, a.id AS from_id, b.id AS to_id, \
                a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, \
                r.mid AS mid, r.dist_m AS dist_m, r.distance_m AS distance_m, r.length_m AS length_m, \
                r.kind AS kind, r.bridged AS bridged",
        &map_params,
    )?;

    let mut traversal_edges: Vec<InMemoryTraversalEdge> = Vec::with_capacity(edge_rows.len() * 2);
    let mut best_pair_lookup: HashMap<(String, String), (usize, f64)> = HashMap::new();
    let mut adjacency: HashMap<String, Vec<(String, usize, f64)>> = HashMap::new();
    let mut road_snap_candidates: Vec<RoadSnapSourceEdge> = Vec::new();

    for row in edge_rows {
        let edge_type = row_string(&row, "type").unwrap_or_default();
        if !matches!(
            edge_type.as_str(),
            "PATH" | "PATH_TO" | "SNAPPED_TO" | "LIFT_TO" | "SKI_RUN" | "EXIT_TO"
        ) {
            continue;
        }
        let from_id = row_string(&row, "from_id").unwrap_or_default();
        let to_id = row_string(&row, "to_id").unwrap_or_default();
        let Some(from_lat) = row_f64(&row, "a_lat") else {
            continue;
        };
        let Some(from_lon) = row_f64(&row, "a_lon") else {
            continue;
        };
        let Some(to_lat) = row_f64(&row, "b_lat") else {
            continue;
        };
        let Some(to_lon) = row_f64(&row, "b_lon") else {
            continue;
        };
        let kind = row_string(&row, "kind").unwrap_or_default();
        let is_bridged = row_bool(&row, "bridged").unwrap_or(false);

        let mut polyline_gps = Vec::new();
        polyline_gps.push([from_lat, from_lon]);
        polyline_gps.extend(decode_midpoint_list(row.get("mid")));
        polyline_gps.push([to_lat, to_lon]);

        let mut distance_meters = row_f64(&row, "dist_m")
            .or_else(|| row_f64(&row, "distance_m"))
            .or_else(|| row_f64(&row, "length_m"))
            .unwrap_or(0.0);
        if distance_meters <= 0.0 {
            distance_meters = polyline_length_meters(&polyline_gps);
        }
        let weight = if is_bridged {
            distance_meters * 1.35
        } else {
            distance_meters
        }
        .max(0.1);

        let reverse_polyline: Vec<[f64; 2]> = polyline_gps.iter().copied().rev().collect();
        insert_undirected_edge(
            &mut traversal_edges,
            &mut best_pair_lookup,
            &mut adjacency,
            from_id.clone(),
            to_id.clone(),
            polyline_gps.clone(),
            distance_meters,
            weight,
        );
        insert_undirected_edge(
            &mut traversal_edges,
            &mut best_pair_lookup,
            &mut adjacency,
            to_id.clone(),
            from_id.clone(),
            reverse_polyline,
            distance_meters,
            weight,
        );

        if edge_type != "SNAPPED_TO" && kind != "poi_snap" && polyline_gps.len() >= 2 {
            road_snap_candidates.push(RoadSnapSourceEdge {
                from_id,
                to_id,
                polyline_gps,
                is_bridged,
            });
        }
    }

    let reachable_to_goal = compute_reverse_reachable(&adjacency, &goal_id);
    let mut best_road_reachable: Option<(usize, f64, f64, usize, f64)> = None;
    let mut best_road_any: Option<(usize, f64, f64, usize, f64)> = None;

    for (candidate_index, candidate) in road_snap_candidates.iter().enumerate() {
        let Some((projected_lat, projected_lon, segment_index, distance_meters)) =
            project_gps_onto_polyline(args.user_lat, args.user_lon, &candidate.polyline_gps)
        else {
            continue;
        };
        let entry = (
            candidate_index,
            projected_lat,
            projected_lon,
            segment_index,
            distance_meters,
        );
        if best_road_any
            .as_ref()
            .is_none_or(|best| distance_meters < best.4)
        {
            best_road_any = Some(entry);
        }
        let can_reach_goal = reachable_to_goal.contains(&candidate.from_id)
            || reachable_to_goal.contains(&candidate.to_id);
        if can_reach_goal
            && best_road_reachable
                .as_ref()
                .is_none_or(|best| distance_meters < best.4)
        {
            best_road_reachable = Some(entry);
        }
    }

    let (start_id, snap_coord, snap_dist_m) = if let Some((
        candidate_index,
        projected_lat,
        projected_lon,
        segment_index,
        distance_meters,
    )) = best_road_reachable.or(best_road_any)
    {
        let candidate = &road_snap_candidates[candidate_index];
        let virtual_id = "gps-snap".to_string();
        let snap_point = [projected_lat, projected_lon];

        let mut forward_poly = vec![snap_point];
        for vertex in &candidate.polyline_gps[(segment_index + 1)..] {
            if haversine(
                (forward_poly.last().unwrap()[0], forward_poly.last().unwrap()[1]),
                (vertex[0], vertex[1]),
            ) > 0.05
            {
                forward_poly.push(*vertex);
            }
        }
        if forward_poly.len() < 2 {
            if let Some(last_vertex) = candidate.polyline_gps.last() {
                forward_poly.push(*last_vertex);
            }
        }
        let forward_dist_m = polyline_length_meters(&forward_poly).max(0.1);
        let forward_weight = if candidate.is_bridged {
            forward_dist_m * 1.35
        } else {
            forward_dist_m
        };
        insert_undirected_edge(
            &mut traversal_edges,
            &mut best_pair_lookup,
            &mut adjacency,
            virtual_id.clone(),
            candidate.to_id.clone(),
            forward_poly,
            forward_dist_m,
            forward_weight,
        );

        let mut reverse_poly = vec![snap_point];
        for vertex in candidate.polyline_gps[..=segment_index].iter().rev() {
            if haversine(
                (reverse_poly.last().unwrap()[0], reverse_poly.last().unwrap()[1]),
                (vertex[0], vertex[1]),
            ) > 0.05
            {
                reverse_poly.push(*vertex);
            }
        }
        if reverse_poly.len() < 2 {
            if let Some(first_vertex) = candidate.polyline_gps.first() {
                reverse_poly.push(*first_vertex);
            }
        }
        let reverse_dist_m = polyline_length_meters(&reverse_poly).max(0.1);
        let reverse_weight = if candidate.is_bridged {
            reverse_dist_m * 1.35
        } else {
            reverse_dist_m
        };
        insert_undirected_edge(
            &mut traversal_edges,
            &mut best_pair_lookup,
            &mut adjacency,
            virtual_id.clone(),
            candidate.from_id.clone(),
            reverse_poly,
            reverse_dist_m,
            reverse_weight,
        );

        (virtual_id, snap_point, distance_meters)
    } else {
        let mut best_node: Option<(f64, String, [f64; 2])> = None;
        for node in &all_nodes {
            let Some(node_id) = node["id"].as_str() else {
                continue;
            };
            if !reachable_to_goal.contains(node_id) {
                continue;
            }
            let node_lat = node["lat"].as_f64().unwrap_or(0.0);
            let node_lon = node["lon"].as_f64().unwrap_or(0.0);
            let dist_m = haversine((args.user_lat, args.user_lon), (node_lat, node_lon));
            if best_node.as_ref().is_none_or(|best| dist_m < best.0) {
                best_node = Some((dist_m, node_id.to_string(), [node_lat, node_lon]));
            }
        }
        if let Some((dist_m, node_id, node_coord)) = best_node {
            (node_id, node_coord, dist_m)
        } else {
            (String::new(), [args.user_lat, args.user_lon], 0.0)
        }
    };

    let empty_stats = json!({
        "nodes_created": 0,
        "nodes_deleted": 0,
        "relationships_created": 0,
        "relationships_deleted": 0,
        "properties_written": 0,
        "node_labels_added": 0,
        "node_labels_removed": 0,
    });
    let columns = json!(["from_poi", "to_poi", "snap_dist_m", "total_dist", "hops", "route_coords"]);
    let column_types = json!(["STRING", "STRING", "FLOAT", "FLOAT", "INT", "LIST"]);

    if start_id.is_empty() {
        let elapsed_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        return Ok(json!({
            "map_id": map_id,
            "query": cypher,
            "columns": columns,
            "column_types": column_types,
            "rows": [],
            "row_count": 0,
            "stats": empty_stats,
            "elapsed_ms": elapsed_ms,
            "mutated": false,
            "auto_snapped": [],
        }));
    }

    let mut distances: HashMap<String, f64> = HashMap::new();
    let mut previous: HashMap<String, (String, usize)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    distances.insert(start_id.clone(), 0.0);
    heap.push(DijkstraState {
        cost_meters: 0.0,
        node_id: start_id.clone(),
    });

    let mut found = false;
    while let Some(DijkstraState {
        cost_meters,
        node_id,
    }) = heap.pop()
    {
        if node_id == goal_id {
            found = true;
            break;
        }
        if cost_meters > distances.get(&node_id).copied().unwrap_or(f64::INFINITY) + 1e-6 {
            continue;
        }
        for (next_id, edge_index, step_weight) in
            adjacency.get(&node_id).cloned().unwrap_or_default()
        {
            let next_cost = cost_meters + step_weight;
            if next_cost < distances.get(&next_id).copied().unwrap_or(f64::INFINITY) {
                distances.insert(next_id.clone(), next_cost);
                previous.insert(next_id.clone(), (node_id.clone(), edge_index));
                heap.push(DijkstraState {
                    cost_meters: next_cost,
                    node_id: next_id,
                });
            }
        }
    }

    if !found {
        let elapsed_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        return Ok(json!({
            "map_id": map_id,
            "query": cypher,
            "columns": columns,
            "column_types": column_types,
            "rows": [],
            "row_count": 0,
            "stats": empty_stats,
            "elapsed_ms": elapsed_ms,
            "mutated": false,
            "auto_snapped": [],
        }));
    }

    let mut traversed_edge_indices = Vec::new();
    let mut current = goal_id.clone();
    while current != start_id {
        if let Some((previous_id, edge_index)) = previous.get(&current) {
            traversed_edge_indices.push(*edge_index);
            current = previous_id.clone();
        } else {
            break;
        }
    }
    traversed_edge_indices.reverse();

    let mut route_coords: Vec<[f64; 2]> = Vec::new();
    push_unique_lat_lon(&mut route_coords, [args.user_lat, args.user_lon]);
    push_unique_lat_lon(&mut route_coords, snap_coord);

    let mut road_dist_m = 0.0_f64;
    for &edge_index in &traversed_edge_indices {
        let traversed_edge = &traversal_edges[edge_index];
        road_dist_m += traversed_edge.distance_meters;
        for &point in &traversed_edge.polyline_gps {
            push_unique_lat_lon(&mut route_coords, point);
        }
    }
    push_unique_lat_lon(&mut route_coords, [goal_lat, goal_lon]);

    let snap_dist_rounded = (snap_dist_m * 100.0).round() / 100.0;
    let total_dist_rounded = ((snap_dist_m + road_dist_m) * 100.0).round() / 100.0;
    let hops = traversed_edge_indices.len();
    let elapsed_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    Ok(json!({
        "map_id": map_id,
        "query": cypher,
        "columns": columns,
        "column_types": column_types,
        "rows": [{
            "from_poi": "Live GPS",
            "to_poi": goal_name,
            "snap_dist_m": snap_dist_rounded,
            "total_dist": total_dist_rounded,
            "hops": hops,
            "route_coords": route_coords,
        }],
        "row_count": 1,
        "stats": empty_stats,
        "elapsed_ms": elapsed_ms,
        "mutated": false,
        "auto_snapped": [],
        "stateless_gps_snap": {
            "user_lat": args.user_lat,
            "user_lon": args.user_lon,
            "snap_lat": snap_coord[0],
            "snap_lon": snap_coord[1],
            "snap_dist_m": snap_dist_rounded,
            "target_poi_id": goal_id,
            "target_poi_name": goal_name,
        },
    }))
}
