//! Shortest-path routing over a scenario/map network (distance-weighted Dijkstra).

use super::path_filter::PathFilter;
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

/// Id of the virtual origin node standing for the user's exact `(lat, lon)` during a route query.
pub(super) const USER_ORIGIN_NODE_ID: &str = "user";
/// Prefix for the virtual junctions where the origin joins a road polyline (`gps-snap-0`, ...).
pub(super) const GPS_SNAP_NODE_PREFIX: &str = "gps-snap";
/// Relationship type / kind of the straight off-network leg from the user to a road entry point.
pub(super) const GPS_CONNECTOR_EDGE_TYPE: &str = "GPS_CONNECTOR";
pub(super) const GPS_CONNECTOR_EDGE_KIND: &str = "gps_connector";
/// Number of nearest goal-reachable road edges offered to Dijkstra as origin entry points.
const ORIGIN_ENTRY_CANDIDATE_LIMIT: usize = 6;
/// Off-network walking is weighted heavier than road travel so routes join the closest road
/// that actually leads to the goal instead of cutting across blocks.
const OFF_NETWORK_WEIGHT_FACTOR: f64 = 2.0;
/// Only roads at most this much farther than the nearest goal-reachable road are offered as
/// origin entries: the route starts on the road right next to the user (or an equally close
/// one, e.g. at a corner), never on a farther road reached by a long diagonal shortcut.
const ORIGIN_ENTRY_SLACK_METERS: f64 = 12.0;

/// A point where an off-network origin can join a routable edge, with the edge's polyline split
/// at that point: `toward_end` runs snap → edge end (`to`), `toward_start` runs snap → edge start (`from`).
#[derive(Clone, Debug)]
struct OriginEntry {
    candidate_index: usize,
    snap_point: [f64; 2],
    distance_meters: f64,
    toward_end: Vec<[f64; 2]>,
    toward_start: Vec<[f64; 2]>,
}

fn push_distinct_vertex(polyline: &mut Vec<[f64; 2]>, vertex: [f64; 2]) {
    let is_distinct = polyline.last().is_none_or(|last| {
        haversine((last[0], last[1]), (vertex[0], vertex[1])) > 0.05
    });
    if is_distinct {
        polyline.push(vertex);
    }
}

fn split_polyline_at_projection(
    polyline: &[[f64; 2]],
    segment_index: usize,
    snap_point: [f64; 2],
) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let mut toward_end = vec![snap_point];
    for vertex in &polyline[(segment_index + 1)..] {
        push_distinct_vertex(&mut toward_end, *vertex);
    }
    if toward_end.len() < 2 {
        toward_end.push(*polyline.last().unwrap_or(&snap_point));
    }
    let mut toward_start = vec![snap_point];
    for vertex in polyline[..=segment_index].iter().rev() {
        push_distinct_vertex(&mut toward_start, *vertex);
    }
    if toward_start.len() < 2 {
        toward_start.push(*polyline.first().unwrap_or(&snap_point));
    }
    (toward_end, toward_start)
}

/// Project `(latitude, longitude)` onto every candidate polyline and keep the nearest
/// projection plus any within `ORIGIN_ENTRY_SLACK_METERS` of it (at most
/// `ORIGIN_ENTRY_CANDIDATE_LIMIT`), closest first.
fn collect_origin_entries<'a>(
    latitude: f64,
    longitude: f64,
    candidate_polylines: impl Iterator<Item = (usize, &'a [[f64; 2]])>,
) -> Vec<OriginEntry> {
    let mut projections: Vec<(usize, &'a [[f64; 2]], f64, f64, usize, f64)> = candidate_polylines
        .filter_map(|(candidate_index, polyline)| {
            let (projected_lat, projected_lon, segment_index, distance_meters) =
                project_gps_onto_polyline(latitude, longitude, polyline)?;
            Some((
                candidate_index,
                polyline,
                projected_lat,
                projected_lon,
                segment_index,
                distance_meters,
            ))
        })
        .collect();
    projections.sort_by(|left, right| left.5.total_cmp(&right.5));
    if let Some(nearest_distance) = projections.first().map(|projection| projection.5) {
        projections.retain(|projection| projection.5 <= nearest_distance + ORIGIN_ENTRY_SLACK_METERS);
    }
    projections.truncate(ORIGIN_ENTRY_CANDIDATE_LIMIT);
    projections
        .into_iter()
        .map(
            |(candidate_index, polyline, projected_lat, projected_lon, segment_index, distance_meters)| {
                let snap_point = [projected_lat, projected_lon];
                let (toward_end, toward_start) =
                    split_polyline_at_projection(polyline, segment_index, snap_point);
                OriginEntry {
                    candidate_index,
                    snap_point,
                    distance_meters,
                    toward_end,
                    toward_start,
                }
            },
        )
        .collect()
}

/// Distance from `(latitude, longitude)` to the closest of `polylines`, ignoring reachability.
fn nearest_polyline_distance_meters<'a>(
    latitude: f64,
    longitude: f64,
    polylines: impl Iterator<Item = &'a [[f64; 2]]>,
) -> Option<f64> {
    polylines
        .filter_map(|polyline| project_gps_onto_polyline(latitude, longitude, polyline))
        .map(|projection| projection.3)
        .min_by(f64::total_cmp)
}

fn gps_snap_node_id(entry_index: usize) -> String {
    format!("{GPS_SNAP_NODE_PREFIX}-{entry_index}")
}

/// Id of the virtual goal node standing for a temporary destination (a dropped pin) during a
/// route query. It lives only in the query: nothing is written to the database.
pub const TEMPORARY_DESTINATION_NODE_ID: &str = "temp-dest";
/// Display name of the temporary destination in route results.
pub const TEMPORARY_DESTINATION_NAME: &str = "Dropped Pin";
/// Prefix for the virtual junctions where a road polyline is left for the temporary destination.
const DESTINATION_SNAP_NODE_PREFIX: &str = "temp-dest-snap";
/// Relationship type / kind of the straight off-network leg from a road exit point to the
/// temporary destination.
pub const DESTINATION_CONNECTOR_EDGE_TYPE: &str = "DESTINATION_CONNECTOR";
const DESTINATION_CONNECTOR_EDGE_KIND: &str = "destination_connector";

fn destination_snap_node_id(entry_index: usize) -> String {
    format!("{DESTINATION_SNAP_NODE_PREFIX}-{entry_index}")
}

fn is_virtual_route_node(node_id: &str) -> bool {
    node_id == USER_ORIGIN_NODE_ID
        || node_id.starts_with(GPS_SNAP_NODE_PREFIX)
        || node_id == TEMPORARY_DESTINATION_NODE_ID
        || node_id.starts_with(DESTINATION_SNAP_NODE_PREFIX)
}

/// Where a route query ends.
#[derive(Clone, Copy, Debug)]
enum RouteDestination<'a> {
    /// A graph node named by id or name (`None`: the map's goal, else its first visible node).
    Node(Option<&'a str>),
    /// Arbitrary coordinates (a temporary dropped pin), joined to the network by perpendicular
    /// projection like the GPS origin and never stored.
    Point { latitude: f64, longitude: f64 },
}

/// Nodes reachable from `start_ids` along `adjacency` (directed).
fn compute_forward_reachable(
    adjacency: &HashMap<String, Vec<(String, usize, f64)>>,
    start_ids: impl Iterator<Item = String>,
) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    for start_id in start_ids {
        if visited.insert(start_id.clone()) {
            queue.push_back(start_id);
        }
    }
    while let Some(current) = queue.pop_front() {
        if let Some(neighbors) = adjacency.get(&current) {
            for (next_id, _, _) in neighbors {
                if visited.insert(next_id.clone()) {
                    queue.push_back(next_id.clone());
                }
            }
        }
    }
    visited
}

fn connector_weight(distance_meters: f64) -> f64 {
    (distance_meters * OFF_NETWORK_WEIGHT_FACTOR).max(0.1)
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
    route_with_path_filter(
        database,
        scenario,
        latitude,
        longitude,
        require_step_free,
        max_difficulty,
        None,
        destination_id,
        origin_id,
    )
}

/// `route_with_options` that routes only over the edges `path_filter` keeps (Smart Search);
/// `network` still lists every edge, each with its `id` and `path_type`, for the client to draw.
#[allow(clippy::too_many_arguments)]
pub fn route_with_path_filter(
    database: &Database,
    scenario: &str,
    latitude: f64,
    longitude: f64,
    require_step_free: Option<bool>,
    max_difficulty: Option<&str>,
    path_filter: Option<&PathFilter>,
    destination_id: Option<&str>,
    origin_id: Option<&str>,
) -> GraphResult<JsonValue> {
    route_to_destination(
        database,
        scenario,
        latitude,
        longitude,
        require_step_free,
        max_difficulty,
        path_filter,
        RouteDestination::Node(destination_id),
        origin_id,
    )
}

/// Route from `(latitude, longitude)` (or `origin_id`) to the arbitrary point
/// `(destination_latitude, destination_longitude)`: a temporary destination that is never stored.
/// The point joins the nearest roads reachable from the origin (others up to
/// `ORIGIN_ENTRY_SLACK_METERS` farther too, at most `ORIGIN_ENTRY_CANDIDATE_LIMIT`) by a straight
/// `DESTINATION_CONNECTOR` leg weighted `OFF_NETWORK_WEIGHT_FACTOR`×, exactly as the GPS origin
/// does. The result adds `destination_snap` (`dest_lat`, `dest_lon`, `nearest_road_m`, and once a
/// route is found `snap_lat`, `snap_lon`, `snap_dist_m`).
#[allow(clippy::too_many_arguments)]
pub fn route_to_point(
    database: &Database,
    scenario: &str,
    latitude: f64,
    longitude: f64,
    require_step_free: Option<bool>,
    max_difficulty: Option<&str>,
    path_filter: Option<&PathFilter>,
    destination_latitude: f64,
    destination_longitude: f64,
    origin_id: Option<&str>,
) -> GraphResult<JsonValue> {
    if !destination_latitude.is_finite()
        || !destination_longitude.is_finite()
        || destination_latitude.abs() > 90.0
        || destination_longitude.abs() > 180.0
    {
        return Err(format!(
            "invalid destination coordinates {destination_latitude}, {destination_longitude}"
        ));
    }
    route_to_destination(
        database,
        scenario,
        latitude,
        longitude,
        require_step_free,
        max_difficulty,
        path_filter,
        RouteDestination::Point {
            latitude: destination_latitude,
            longitude: destination_longitude,
        },
        origin_id,
    )
}

#[allow(clippy::too_many_arguments)]
fn route_to_destination(
    database: &Database,
    scenario: &str,
    latitude: f64,
    longitude: f64,
    require_step_free: Option<bool>,
    max_difficulty: Option<&str>,
    path_filter: Option<&PathFilter>,
    destination: RouteDestination<'_>,
    origin_id: Option<&str>,
) -> GraphResult<JsonValue> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let escaped_scenario = scenario.replace('\'', "\\'");

    let nodes_query = format!(
        "MATCH (n) WHERE n.scn = '{escaped_scenario}' AND NOT n:MapRecord RETURN n.id AS id, n.name AS name, n.name_en AS name_en, n.kind AS kind, n.category AS category, n.lat AS lat, n.lon AS lon, n.goal AS goal, n.hidden AS hidden, n.source AS source, labels(n)[0] AS label"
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
        // `osm` for places merged in from OpenStreetMap: the client's Map view leaves them out.
        let node_source = row_string(&row, "source");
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
            "source": node_source,
        }));
    }

    let network_query = format!(
        "MATCH (a)-[r]->(b) WHERE a.scn = '{escaped_scenario}' AND b.scn = '{escaped_scenario}' RETURN type(r) AS type, a.id AS from_id, b.id AS to_id, a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, r.mid AS mid, r.dist_m AS dist_m, r.distance_m AS distance_m, r.length_m AS length_m, r.kind AS kind, r.difficulty AS difficulty, r.step_free AS step_free, r.source AS source, r.color AS color, r.bridged AS bridged, r.bidirectional AS bidirectional, r.id AS edge_id, r.path_type AS path_type"
    );
    let edge_rows = query_rows(&mut connection, &network_query)?;
    let mut network = Vec::with_capacity(edge_rows.len());
    for row in edge_rows {
        let kind = row_string(&row, "kind").unwrap_or_else(|| "road".into());
        if kind == "poi_snap" {
            continue;
        }
        let edge_type = row_string(&row, "type").unwrap_or_else(|| "PATH_TO".into());
        if !super::proximity::is_traversable_relationship(&edge_type) {
            continue;
        }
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
        let path_type = row_string(&row, "path_type")
            .filter(|path_type| !path_type.is_empty())
            .unwrap_or_else(|| super::proximity::path_type_for(&edge_type, &kind).to_string());

        network.push(json!({
            "id": row_string(&row, "edge_id"),
            "path_type": path_type,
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
        if let Some(filter) = path_filter {
            if !filter.matches(
                edge_type,
                edge["kind"].as_str().unwrap_or(""),
                edge["path_type"].as_str(),
                edge_diff,
                edge["step_free"].as_bool(),
            ) {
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

    // Per network edge (virtual edges appended below get their entries too).
    let mut edge_polylines: Vec<Vec<[f64; 2]>> = network
        .iter()
        .map(|edge| {
            edge["polyline"]
                .as_array()
                .map(|pairs| {
                    pairs
                        .iter()
                        .filter_map(|pair| Some([pair[0].as_f64()?, pair[1].as_f64()?]))
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    let mut edge_bidirectional_flags: Vec<bool> = network
        .iter()
        .map(|edge| {
            let from_id = edge["from"].as_str().unwrap_or("").to_string();
            let to_id = edge["to"].as_str().unwrap_or("").to_string();
            edge["bidirectional"].as_bool().unwrap_or(false)
                || directed_edge_pairs.contains(&(to_id, from_id))
        })
        .collect();

    let mut virtual_nodes: Vec<JsonValue> = Vec::new();

    let explicit_goal_id = match destination {
        RouteDestination::Node(destination_id) => destination_id.and_then(|destination| {
            resolve_node_identifier(&all_nodes, destination).or_else(|| Some(destination.to_string()))
        }),
        RouteDestination::Point {
            latitude: destination_latitude,
            longitude: destination_longitude,
        } => {
            // Roads the origin can get onto: from an explicit origin node, else from the roads
            // next to the user's position (the same candidates the origin may join).
            let origin_start_ids: Vec<String> = match origin_id {
                Some(origin) => vec![
                    resolve_node_identifier(&all_nodes, origin).unwrap_or_else(|| origin.to_string())
                ],
                None => collect_origin_entries(
                    latitude,
                    longitude,
                    routable_edge_indices
                        .iter()
                        .map(|&edge_index| (edge_index, edge_polylines[edge_index].as_slice())),
                )
                .iter()
                .flat_map(|entry| {
                    let edge = &network[entry.candidate_index];
                    let mut starts = vec![edge["to"].as_str().unwrap_or("").to_string()];
                    if edge_bidirectional_flags[entry.candidate_index] {
                        starts.push(edge["from"].as_str().unwrap_or("").to_string());
                    }
                    starts
                })
                .collect(),
            };
            let reachable_from_origin =
                compute_forward_reachable(&adjacency, origin_start_ids.into_iter());
            let edge_reached_from_origin = |edge_index: usize| {
                let edge = &network[edge_index];
                let from_id = edge["from"].as_str().unwrap_or("");
                let to_id = edge["to"].as_str().unwrap_or("");
                reachable_from_origin.is_empty()
                    || reachable_from_origin.contains(from_id)
                    || (edge_bidirectional_flags[edge_index] && reachable_from_origin.contains(to_id))
            };
            let nearest_road_m = nearest_polyline_distance_meters(
                destination_latitude,
                destination_longitude,
                routable_edge_indices
                    .iter()
                    .map(|&edge_index| edge_polylines[edge_index].as_slice()),
            );
            let destination_entries = collect_origin_entries(
                destination_latitude,
                destination_longitude,
                routable_edge_indices
                    .iter()
                    .copied()
                    .filter(|&edge_index| edge_reached_from_origin(edge_index))
                    .map(|edge_index| (edge_index, edge_polylines[edge_index].as_slice())),
            );
            let destination_node_id = TEMPORARY_DESTINATION_NODE_ID.to_string();
            for (entry_index, entry) in destination_entries.iter().enumerate() {
                let base_edge = network[entry.candidate_index].clone();
                let from_id = base_edge["from"].as_str().unwrap_or("").to_string();
                let to_id = base_edge["to"].as_str().unwrap_or("").to_string();
                let weight_multiplier = if base_edge["bridged"].as_bool() == Some(true) {
                    1.35
                } else {
                    1.0
                };
                let snap_id = destination_snap_node_id(entry_index);
                virtual_nodes.push(json!({
                    "id": snap_id,
                    "name": "Road Exit Point",
                    "kind": "junction",
                    "category": "junction",
                    "lat": entry.snap_point[0],
                    "lon": entry.snap_point[1],
                    "goal": false,
                    "hidden": true,
                    "label": "Junction",
                }));
                // Walking the edge forward passes the exit point coming from its start; a
                // two-way edge is also left coming from its end.
                let mut arriving_sub_edges = vec![(from_id, entry.toward_start.clone())];
                if edge_bidirectional_flags[entry.candidate_index] {
                    arriving_sub_edges.push((to_id, entry.toward_end.clone()));
                }
                for (source_id, snap_outward_polyline) in arriving_sub_edges {
                    let mut sub_polyline = snap_outward_polyline;
                    sub_polyline.reverse();
                    let sub_distance_m = polyline_length_meters(&sub_polyline).max(0.5);
                    let sub_edge_index = network.len();
                    let mut sub_edge = base_edge.clone();
                    sub_edge["from"] = json!(source_id);
                    sub_edge["to"] = json!(snap_id);
                    sub_edge["polyline"] = json!(sub_polyline);
                    sub_edge["dist_m"] = json!(sub_distance_m.round() as i64);
                    network.push(sub_edge);
                    // The origin may join these partial edges too, so a pin on the user's own
                    // road is reached along it without a detour to the road's end.
                    routable_edge_indices.push(sub_edge_index);
                    edge_polylines.push(sub_polyline);
                    edge_bidirectional_flags.push(false);
                    adjacency.entry(source_id).or_default().push((
                        snap_id.clone(),
                        sub_edge_index,
                        sub_distance_m * weight_multiplier,
                    ));
                }
                let connector_index = network.len();
                network.push(json!({
                    "type": DESTINATION_CONNECTOR_EDGE_TYPE,
                    "from": snap_id,
                    "to": destination_node_id,
                    "polyline": [entry.snap_point, [destination_latitude, destination_longitude]],
                    "dist_m": entry.distance_meters.round() as i64,
                    "kind": DESTINATION_CONNECTOR_EDGE_KIND,
                    "difficulty": "easy",
                    "step_free": true,
                    "source": "destination_snap",
                    "color": JsonValue::Null,
                    "bridged": false,
                    "bidirectional": false,
                }));
                edge_polylines.push(vec![entry.snap_point, [destination_latitude, destination_longitude]]);
                edge_bidirectional_flags.push(false);
                adjacency.entry(snap_id.clone()).or_default().push((
                    destination_node_id.clone(),
                    connector_index,
                    connector_weight(entry.distance_meters),
                ));
            }
            virtual_nodes.push(json!({
                "id": destination_node_id,
                "name": TEMPORARY_DESTINATION_NAME,
                "kind": "temporary_destination",
                "category": "temporary_destination",
                "lat": destination_latitude,
                "lon": destination_longitude,
                "goal": true,
                "hidden": false,
                "temporary": true,
                "label": "TemporaryDestination",
            }));
            result["destination_snap"] = json!({
                "dest_lat": destination_latitude,
                "dest_lon": destination_longitude,
                "nearest_road_m": nearest_road_m.map(|meters| (meters * 10.0).round() / 10.0),
                "entry_candidates": destination_entries.len(),
            });
            Some(destination_node_id)
        }
    };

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

    let start_id = if let Some(origin) = origin_id {
        resolve_node_identifier(&all_nodes, origin).unwrap_or_else(|| origin.to_string())
    } else {
        let reachable_to_goal = compute_reverse_reachable(&adjacency, &goal_id);
        let edge_reaches_goal_flags: Vec<bool> = network
            .iter()
            .enumerate()
            .map(|(edge_index, edge)| {
                let from_id = edge["from"].as_str().unwrap_or("");
                let to_id = edge["to"].as_str().unwrap_or("");
                reachable_to_goal.is_empty()
                    || reachable_to_goal.contains(to_id)
                    || (edge_bidirectional_flags[edge_index] && reachable_to_goal.contains(from_id))
            })
            .collect();

        let nearest_road_m = nearest_polyline_distance_meters(
            latitude,
            longitude,
            routable_edge_indices
                .iter()
                .map(|&edge_index| edge_polylines[edge_index].as_slice()),
        );
        let origin_entries = collect_origin_entries(
            latitude,
            longitude,
            routable_edge_indices
                .iter()
                .copied()
                .filter(|&edge_index| edge_reaches_goal_flags[edge_index])
                .map(|edge_index| (edge_index, edge_polylines[edge_index].as_slice())),
        );

        let user_node_id = USER_ORIGIN_NODE_ID.to_string();
        for (entry_index, entry) in origin_entries.iter().enumerate() {
            let base_edge = network[entry.candidate_index].clone();
            let from_id = base_edge["from"].as_str().unwrap_or("").to_string();
            let to_id = base_edge["to"].as_str().unwrap_or("").to_string();
            let weight_multiplier = if base_edge["bridged"].as_bool() == Some(true) {
                1.35
            } else {
                1.0
            };
            let snap_id = gps_snap_node_id(entry_index);
            virtual_nodes.push(json!({
                "id": snap_id,
                "name": "Road Snap Point",
                "kind": "junction",
                "category": "junction",
                "lat": entry.snap_point[0],
                "lon": entry.snap_point[1],
                "goal": false,
                "hidden": true,
                "label": "Junction",
            }));

            let mut sub_edges = vec![(to_id, entry.toward_end.clone())];
            if edge_bidirectional_flags[entry.candidate_index] {
                sub_edges.push((from_id, entry.toward_start.clone()));
            }
            for (target_id, sub_polyline) in sub_edges {
                let sub_distance_m = polyline_length_meters(&sub_polyline).max(0.5);
                let sub_edge_index = network.len();
                let mut sub_edge = base_edge.clone();
                sub_edge["from"] = json!(snap_id);
                sub_edge["to"] = json!(target_id);
                sub_edge["polyline"] = json!(sub_polyline);
                sub_edge["dist_m"] = json!(sub_distance_m.round() as i64);
                network.push(sub_edge);
                adjacency.entry(snap_id.clone()).or_default().push((
                    target_id,
                    sub_edge_index,
                    sub_distance_m * weight_multiplier,
                ));
            }

            let connector_index = network.len();
            network.push(json!({
                "type": GPS_CONNECTOR_EDGE_TYPE,
                "from": user_node_id,
                "to": snap_id,
                "polyline": [[latitude, longitude], entry.snap_point],
                "dist_m": entry.distance_meters.round() as i64,
                "kind": GPS_CONNECTOR_EDGE_KIND,
                "difficulty": "easy",
                "step_free": true,
                "source": "gps_snap",
                "color": JsonValue::Null,
                "bridged": false,
                "bidirectional": false,
            }));
            adjacency.entry(user_node_id.clone()).or_default().push((
                snap_id,
                connector_index,
                connector_weight(entry.distance_meters),
            ));
        }

        let nearest_entry_m = origin_entries.first().map(|entry| entry.distance_meters);
        result["snap_m"] = json!(nearest_entry_m.unwrap_or(0.0).round() as i64);
        result["origin_snap"] = json!({
            "user_lat": latitude,
            "user_lon": longitude,
            "nearest_road_m": nearest_road_m.map(|meters| (meters * 10.0).round() / 10.0),
            "entry_candidates": origin_entries.len(),
        });
        if origin_entries.is_empty() {
            String::new()
        } else {
            user_node_id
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
    for virtual_node in virtual_nodes {
        if let Some(virtual_id) = virtual_node["id"].as_str() {
            id_to_node.insert(virtual_id.to_string(), virtual_node.clone());
        }
    }
    id_to_node.insert(
        USER_ORIGIN_NODE_ID.to_string(),
        json!({
            "id": USER_ORIGIN_NODE_ID,
            "name": "You (GPS)",
            "kind": "user",
            "lat": latitude,
            "lon": longitude,
            "label": "UserLocation"
        }),
    );

    let mut path_nodes = Vec::new();
    for id in &path_ids {
        if let Some(node) = id_to_node.get(id) {
            path_nodes.push(node.clone());
        }
    }

    let mut path_edges = Vec::new();
    let mut total_meters = 0.0;
    for edge_index in edge_indices {
        let edge = &network[edge_index];
        total_meters += edge["dist_m"].as_f64().unwrap_or(0.0);
        if edge["type"].as_str() == Some(GPS_CONNECTOR_EDGE_TYPE) {
            let connector_m = edge["dist_m"].as_f64().unwrap_or(0.0);
            let entry_point = edge["polyline"][1].clone();
            result["snap_m"] = json!(connector_m.round() as i64);
            result["start_id"] = edge["to"].clone();
            if let Some(origin_snap) = result["origin_snap"].as_object_mut() {
                origin_snap.insert("snap_lat".into(), entry_point[0].clone());
                origin_snap.insert("snap_lon".into(), entry_point[1].clone());
                origin_snap.insert("snap_dist_m".into(), json!(connector_m));
            }
        }
        if edge["type"].as_str() == Some(DESTINATION_CONNECTOR_EDGE_TYPE) {
            let connector_m = edge["dist_m"].as_f64().unwrap_or(0.0);
            let exit_point = edge["polyline"][0].clone();
            if let Some(destination_snap) = result["destination_snap"].as_object_mut() {
                destination_snap.insert("snap_lat".into(), exit_point[0].clone());
                destination_snap.insert("snap_lon".into(), exit_point[1].clone());
                destination_snap.insert("snap_dist_m".into(), json!(connector_m));
            }
        }
        path_edges.push(edge.clone());
    }

    let cypher_start_id = path_ids
        .iter()
        .find(|node_id| !is_virtual_route_node(node_id))
        .cloned()
        .unwrap_or_else(|| start_id.clone());

    let goal_display_name = id_to_node
        .get(&goal_id)
        .and_then(|node| node["name"].as_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&goal_id);
    let escaped_goal_name = goal_display_name.replace('\\', "\\\\").replace('"', "\\\"");
    let cypher_query = if matches!(destination, RouteDestination::Point { .. }) {
        // A dropped pin is no graph node, so no Cypher reproduces the route: keep the node query.
        nodes_query
    } else if origin_id.is_none() {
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
    /// Optional `$step_free` param: skip edges marked `step_free: false`.
    require_step_free: bool,
    /// Optional `$max_difficulty` param (`beginner` | `intermediate` | `expert`).
    max_difficulty_rank: Option<u8>,
    /// Optional `$path_filter` param (Smart Search, see `path_filter.rs`).
    path_filter: Option<PathFilter>,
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

    let require_step_free = raw_params
        .and_then(|params| params.get("step_free"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let max_difficulty_rank = raw_params
        .and_then(|params| params.get("max_difficulty"))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|difficulty| !difficulty.is_empty())
        .map(difficulty_rank);
    let path_filter = raw_params
        .and_then(|params| params.get("path_filter"))
        .and_then(PathFilter::from_json);

    Ok(RouteFromGpsArgs {
        user_lat,
        user_lon,
        target_poi_name,
        require_step_free,
        max_difficulty_rank,
        path_filter,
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
                r.kind AS kind, r.bridged AS bridged, r.path_type AS path_type, \
                r.difficulty AS difficulty, r.step_free AS step_free",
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
        if edge_type != "SNAPPED_TO" {
            if args.require_step_free && row_bool(&row, "step_free") == Some(false) {
                continue;
            }
            if let Some(limit_rank) = args.max_difficulty_rank {
                let edge_difficulty = row_string(&row, "difficulty").unwrap_or_default();
                if difficulty_rank(&edge_difficulty) > limit_rank {
                    continue;
                }
            }
            if let Some(filter) = &args.path_filter {
                let edge_difficulty = row_string(&row, "difficulty").unwrap_or_default();
                let stored_path_type = row_string(&row, "path_type");
                if !filter.matches(&edge_type, &kind, stored_path_type.as_deref(), &edge_difficulty, row_bool(&row, "step_free")) {
                    continue;
                }
            }
        }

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
    let nearest_road_m = nearest_polyline_distance_meters(
        args.user_lat,
        args.user_lon,
        road_snap_candidates
            .iter()
            .map(|candidate| candidate.polyline_gps.as_slice()),
    );
    let origin_entries = collect_origin_entries(
        args.user_lat,
        args.user_lon,
        road_snap_candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                reachable_to_goal.contains(&candidate.from_id)
                    || reachable_to_goal.contains(&candidate.to_id)
            })
            .map(|(candidate_index, candidate)| (candidate_index, candidate.polyline_gps.as_slice())),
    );

    let user_node_id = USER_ORIGIN_NODE_ID.to_string();
    let mut connector_entries: HashMap<usize, ([f64; 2], f64)> = HashMap::new();
    for (entry_index, entry) in origin_entries.iter().enumerate() {
        let candidate = &road_snap_candidates[entry.candidate_index];
        let snap_id = gps_snap_node_id(entry_index);
        let weight_multiplier = if candidate.is_bridged { 1.35 } else { 1.0 };
        for (target_id, sub_polyline) in [
            (candidate.to_id.clone(), entry.toward_end.clone()),
            (candidate.from_id.clone(), entry.toward_start.clone()),
        ] {
            let sub_distance_m = polyline_length_meters(&sub_polyline).max(0.1);
            insert_undirected_edge(
                &mut traversal_edges,
                &mut best_pair_lookup,
                &mut adjacency,
                snap_id.clone(),
                target_id,
                sub_polyline,
                sub_distance_m,
                sub_distance_m * weight_multiplier,
            );
        }
        let connector_index = traversal_edges.len();
        insert_undirected_edge(
            &mut traversal_edges,
            &mut best_pair_lookup,
            &mut adjacency,
            user_node_id.clone(),
            snap_id,
            vec![[args.user_lat, args.user_lon], entry.snap_point],
            entry.distance_meters,
            connector_weight(entry.distance_meters),
        );
        if traversal_edges.len() > connector_index {
            connector_entries.insert(connector_index, (entry.snap_point, entry.distance_meters));
        }
    }

    let start_id = if connector_entries.is_empty() {
        String::new()
    } else {
        user_node_id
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

    let mut snap_coord = [args.user_lat, args.user_lon];
    let mut snap_dist_m = 0.0_f64;
    let mut road_dist_m = 0.0_f64;
    for &edge_index in &traversed_edge_indices {
        let traversed_edge = &traversal_edges[edge_index];
        if let Some(&(entry_point, connector_m)) = connector_entries.get(&edge_index) {
            snap_coord = entry_point;
            snap_dist_m = connector_m;
        } else {
            road_dist_m += traversed_edge.distance_meters;
        }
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
            "nearest_road_m": nearest_road_m.map(|meters| (meters * 100.0).round() / 100.0),
            "target_poi_id": goal_id,
            "target_poi_name": goal_name,
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_MAP_ID: &str = "origin_snap_test";

    /// Two disconnected roads: the goal road `j1 — j2` (with POI "Goal" snapped at `j2`)
    /// and a stray road `k1 — k2` about 111 m further north.
    fn seed_two_component_map() -> Database {
        let database = Database::open(":memory:").expect("open in-memory RelateDB");
        let mut connection = database.connect().expect("connect");
        for statement in [
            "CREATE (:Junction {id: 'j1', scn: 'origin_snap_test', lat: 35.0, lon: 139.0, hidden: true})",
            "CREATE (:Junction {id: 'j2', scn: 'origin_snap_test', lat: 35.0, lon: 139.002, hidden: true})",
            "CREATE (:Junction {id: 'k1', scn: 'origin_snap_test', lat: 35.001, lon: 139.0, hidden: true})",
            "CREATE (:Junction {id: 'k2', scn: 'origin_snap_test', lat: 35.001, lon: 139.002, hidden: true})",
            "CREATE (:POI {id: 'goal', name: 'Goal', scn: 'origin_snap_test', lat: 35.0, lon: 139.002, hidden: false, goal: false})",
            "MATCH (a {id: 'j1'}), (b {id: 'j2'}) CREATE (a)-[:PATH_TO {dist_m: 182.0, kind: 'road', bidirectional: true, mid: [35.0, 139.001]}]->(b)",
            "MATCH (a {id: 'k1'}), (b {id: 'k2'}) CREATE (a)-[:PATH_TO {dist_m: 182.0, kind: 'road', bidirectional: true}]->(b)",
            "MATCH (p {id: 'goal'}), (j {id: 'j2'}) CREATE (p)-[:SNAPPED_TO {dist_m: 0.5}]->(j)",
        ] {
            connection.query(statement).expect(statement);
        }
        drop(connection);
        database
    }

    fn route_from(database: &Database, latitude: f64, longitude: f64) -> JsonValue {
        route_with_options(database, TEST_MAP_ID, latitude, longitude, None, None, Some("Goal"), None)
            .expect("route_with_options")
    }

    fn cypher_route_from(database: &Database, latitude: f64, longitude: f64) -> JsonValue {
        route_from_gps_cypher(
            database,
            TEST_MAP_ID,
            "CALL trailgraph.route_from_gps($user_lat, $user_lon, \"Goal\")",
            Some(&json!({ "user_lat": latitude, "user_lon": longitude })),
        )
        .expect("route_from_gps_cypher")
    }

    #[test]
    fn origin_projects_onto_road_interior_and_route_starts_at_user() {
        let database = seed_two_component_map();
        let (user_lat, user_lon) = (35.00002, 139.0005);

        let route = route_from(&database, user_lat, user_lon);
        let edges = route["edges"].as_array().unwrap();
        assert_eq!(edges[0]["type"], GPS_CONNECTOR_EDGE_TYPE);
        assert_eq!(edges[0]["polyline"][0][0].as_f64().unwrap(), user_lat);
        assert_eq!(edges[0]["polyline"][0][1].as_f64().unwrap(), user_lon);
        let snap_lon = edges[0]["polyline"][1][1].as_f64().unwrap();
        assert!((snap_lon - user_lon).abs() < 1e-6, "projected along the segment, not to an endpoint");
        assert!(route["snap_m"].as_i64().unwrap() <= 3);
        assert_eq!(route["nodes"][0]["id"], USER_ORIGIN_NODE_ID);
        let total_m = route["total_m"].as_i64().unwrap();
        assert!((136..=142).contains(&total_m), "{total_m}");

        let cypher_route = cypher_route_from(&database, user_lat, user_lon);
        let route_coords = cypher_route["rows"][0]["route_coords"].as_array().unwrap();
        assert_eq!(route_coords[0][0].as_f64().unwrap(), user_lat);
        assert_eq!(route_coords[0][1].as_f64().unwrap(), user_lon);
        let snap = &cypher_route["stateless_gps_snap"];
        assert!((snap["snap_lon"].as_f64().unwrap() - user_lon).abs() < 1e-6);
        assert!(snap["snap_dist_m"].as_f64().unwrap() <= 3.0);
    }

    #[test]
    fn disconnected_nearest_road_reports_distance_and_joins_goal_component() {
        let database = seed_two_component_map();
        // ~5.5 m from the stray k-road, ~105 m from the goal road.
        let (user_lat, user_lon) = (35.00095, 139.001);

        let route = route_from(&database, user_lat, user_lon);
        let edges = route["edges"].as_array().unwrap();
        assert_eq!(edges[0]["type"], GPS_CONNECTOR_EDGE_TYPE);
        let entry_lat = edges[0]["polyline"][1][0].as_f64().unwrap();
        assert!((entry_lat - 35.0).abs() < 1e-6, "joins the goal road, not the stray one");
        let nearest_road_m = route["origin_snap"]["nearest_road_m"].as_f64().unwrap();
        assert!((4.0..7.0).contains(&nearest_road_m), "{nearest_road_m}");
        let snap_m = route["snap_m"].as_i64().unwrap();
        assert!((100..=110).contains(&snap_m), "{snap_m}");

        let cypher_route = cypher_route_from(&database, user_lat, user_lon);
        let snap = &cypher_route["stateless_gps_snap"];
        assert!((snap["snap_lat"].as_f64().unwrap() - 35.0).abs() < 1e-6);
        let reported_nearest = snap["nearest_road_m"].as_f64().unwrap();
        assert!((4.0..7.0).contains(&reported_nearest), "{reported_nearest}");
    }

    #[test]
    fn near_proximity_links_are_never_walked() {
        let database = seed_two_component_map();
        let mut connection = database.connect().expect("connect");
        connection
            .query("MATCH (a {id: 'k2'}), (b {id: 'j2'}) CREATE (a)-[:NEAR {distance_m: 111.0, scn: 'origin_snap_test'}]->(b)")
            .expect("create NEAR");
        drop(connection);
        let (user_lat, user_lon) = (35.00095, 139.001);

        let route = route_from(&database, user_lat, user_lon);
        let entry_lat = route["edges"][0]["polyline"][1][0].as_f64().unwrap();
        assert!((entry_lat - 35.0).abs() < 1e-6, "the stray road stays disconnected despite :NEAR");
        assert!(route["edges"].as_array().unwrap().iter().all(|edge| edge["type"] != "NEAR"));

        let cypher_route = cypher_route_from(&database, user_lat, user_lon);
        assert!((cypher_route["stateless_gps_snap"]["snap_lat"].as_f64().unwrap() - 35.0).abs() < 1e-6);
    }

    #[test]
    fn origin_joins_the_nearest_connected_road_not_a_farther_shortcut() {
        // Road B (j1 — j2) leads straight to the goal at j2. Road A runs 20 m north of the
        // user and only reaches the goal by a long loop west through j1. The user is 40 m
        // from road B, so joining B would be a shorter total route, but the route must start
        // on the road right next to the user.
        let database = seed_two_component_map();
        let mut connection = database.connect().expect("connect");
        for statement in [
            "CREATE (:Junction {id: 'a1', scn: 'origin_snap_test', lat: 35.00054, lon: 138.998, hidden: true})",
            "CREATE (:Junction {id: 'a2', scn: 'origin_snap_test', lat: 35.00054, lon: 139.0022, hidden: true})",
            "MATCH (a {id: 'a1'}), (b {id: 'a2'}) CREATE (a)-[:PATH_TO {dist_m: 380.0, kind: 'road', bidirectional: true}]->(b)",
            "MATCH (a {id: 'a1'}), (b {id: 'j1'}) CREATE (a)-[:PATH_TO {dist_m: 190.0, kind: 'road', bidirectional: true}]->(b)",
        ] {
            connection.query(statement).expect(statement);
        }
        drop(connection);
        let (user_lat, user_lon) = (35.00036, 139.0019);

        let route = route_from(&database, user_lat, user_lon);
        let entry_lat = route["edges"][0]["polyline"][1][0].as_f64().unwrap();
        assert!((entry_lat - 35.00054).abs() < 1e-6, "starts on road A, {entry_lat}");
        let snap_m = route["snap_m"].as_i64().unwrap();
        assert!((18..=22).contains(&snap_m), "{snap_m}");

        let cypher_route = cypher_route_from(&database, user_lat, user_lon);
        let snap = &cypher_route["stateless_gps_snap"];
        assert!((snap["snap_lat"].as_f64().unwrap() - 35.00054).abs() < 1e-6);
        assert!((snap["snap_dist_m"].as_f64().unwrap() - snap["nearest_road_m"].as_f64().unwrap()).abs() < 0.5);
    }

    #[test]
    fn route_from_gps_honors_step_free_and_max_difficulty_params() {
        let database = seed_two_component_map();
        database
            .connect()
            .unwrap()
            .query(
                "MATCH (a {id: 'j1'})-[r:PATH_TO]->(b {id: 'j2'}) SET r.step_free = false, r.difficulty = 'expert'",
            )
            .unwrap();
        let query = "CALL trailgraph.route_from_gps($user_lat, $user_lon, \"Goal\")";
        let run = |params: JsonValue| {
            route_from_gps_cypher(&database, TEST_MAP_ID, query, Some(&params)).unwrap()["row_count"]
                .as_u64()
                .unwrap()
        };
        let base = json!({ "user_lat": 35.00002, "user_lon": 139.0005 });
        assert_eq!(run(base.clone()), 1);
        let mut step_free = base.clone();
        step_free["step_free"] = json!(true);
        assert_eq!(run(step_free), 0);
        let mut beginner_only = base.clone();
        beginner_only["max_difficulty"] = json!("beginner");
        assert_eq!(run(beginner_only), 0);
        let mut expert_ok = base;
        expert_ok["max_difficulty"] = json!("expert");
        assert_eq!(run(expert_ok), 1);
    }

    #[test]
    fn path_filter_limits_both_routers_and_network_lists_edge_types() {
        let database = seed_two_component_map();
        database
            .connect()
            .unwrap()
            .query("MATCH (a {id: 'j1'})-[r:PATH_TO]->(b {id: 'j2'}) SET r.difficulty = 'expert'")
            .unwrap();
        let query = "CALL trailgraph.route_from_gps($user_lat, $user_lon, \"Goal\")";
        let run = |path_filter: JsonValue| {
            let params = json!({ "user_lat": 35.00002, "user_lon": 139.0005, "path_filter": path_filter });
            route_from_gps_cypher(&database, TEST_MAP_ID, query, Some(&params)).unwrap()["row_count"]
                .as_u64()
                .unwrap()
        };
        assert_eq!(run(json!({"difficulty": ["expert"]})), 1);
        assert_eq!(run(json!({"difficulty": ["beginner"]})), 0);
        assert_eq!(run(json!({"path_type": ["ski_run"]})), 0);

        let beginner = PathFilter::from_json(&json!({"difficulty": ["beginner"]})).unwrap();
        let unfiltered =
            route_with_path_filter(&database, TEST_MAP_ID, 0.0, 0.0, None, None, None, Some("Goal"), Some("j1")).unwrap();
        let filtered =
            route_with_path_filter(&database, TEST_MAP_ID, 0.0, 0.0, None, None, Some(&beginner), Some("Goal"), Some("j1"))
                .unwrap();
        assert!(!unfiltered["edges"].as_array().unwrap().is_empty());
        assert!(filtered["edges"].as_array().unwrap().is_empty());
        // The network still lists every edge, with its path type, for the client to draw.
        assert_eq!(filtered["network"], unfiltered["network"]);
        assert!(filtered["network"].as_array().unwrap().iter().all(|edge| edge["path_type"].is_string()));
    }

    fn route_to_pin(database: &Database, user: (f64, f64), pin: (f64, f64)) -> JsonValue {
        route_to_point(database, TEST_MAP_ID, user.0, user.1, None, None, None, pin.0, pin.1, None)
            .expect("route_to_point")
    }

    fn count_stored_nodes(database: &Database) -> usize {
        let mut connection = database.connect().expect("connect");
        query_rows(&mut connection, "MATCH (n) RETURN n.id AS id").expect("count nodes").len()
    }

    #[test]
    fn temporary_destination_on_the_users_road_is_reached_along_it() {
        let database = seed_two_component_map();
        let stored_before = count_stored_nodes(&database);
        let (pin_lat, pin_lon) = (35.00003, 139.0015);

        let route = route_to_pin(&database, (35.00002, 139.0005), (pin_lat, pin_lon));
        let edges = route["edges"].as_array().unwrap();
        assert_eq!(edges.first().unwrap()["type"], GPS_CONNECTOR_EDGE_TYPE);
        let last_edge = edges.last().unwrap();
        assert_eq!(last_edge["type"], DESTINATION_CONNECTOR_EDGE_TYPE);
        assert_eq!(last_edge["polyline"][1][0].as_f64().unwrap(), pin_lat);
        assert_eq!(last_edge["polyline"][1][1].as_f64().unwrap(), pin_lon);
        let exit_lon = last_edge["polyline"][0][1].as_f64().unwrap();
        assert!((exit_lon - pin_lon).abs() < 1e-6, "left the road at the pin's perpendicular foot");
        // 0.001° of longitude at 35° N is 91 m; the two snaps add about 5 m.
        let total_m = route["total_m"].as_i64().unwrap();
        assert!((90..=100).contains(&total_m), "no detour to the road's end: {total_m}");
        assert_eq!(route["goal_id"], TEMPORARY_DESTINATION_NODE_ID);
        let goal_node = route["nodes"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(goal_node["name"], TEMPORARY_DESTINATION_NAME);
        assert_eq!(goal_node["temporary"], true);
        let destination_snap = &route["destination_snap"];
        assert!(destination_snap["snap_dist_m"].as_f64().unwrap() <= 4.0);
        assert!((destination_snap["snap_lon"].as_f64().unwrap() - pin_lon).abs() < 1e-6);
        assert_eq!(count_stored_nodes(&database), stored_before, "nothing is written to the graph");
    }

    #[test]
    fn temporary_destination_joins_a_road_reachable_from_the_user() {
        let database = seed_two_component_map();
        // ~5.5 m from the stray k-road, ~105 m from the user's road.
        let route = route_to_pin(&database, (35.00002, 139.0005), (35.00095, 139.001));
        let last_edge = route["edges"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last_edge["type"], DESTINATION_CONNECTOR_EDGE_TYPE);
        let exit_lat = last_edge["polyline"][0][0].as_f64().unwrap();
        assert!((exit_lat - 35.0).abs() < 1e-6, "leaves the user's road, not the stray one");
        let nearest_road_m = route["destination_snap"]["nearest_road_m"].as_f64().unwrap();
        assert!((4.0..7.0).contains(&nearest_road_m), "{nearest_road_m}");
        let snap_m = route["destination_snap"]["snap_dist_m"].as_f64().unwrap();
        assert!((100.0..110.0).contains(&snap_m), "{snap_m}");
    }

    #[test]
    fn temporary_destination_rejects_invalid_coordinates() {
        let database = seed_two_component_map();
        for (latitude, longitude) in [(f64::NAN, 139.0), (95.0, 139.0), (35.0, 181.0)] {
            assert!(route_to_point(&database, TEST_MAP_ID, 35.0, 139.0, None, None, None, latitude, longitude, None).is_err());
        }
    }

    #[test]
    fn explicit_origin_id_routes_without_virtual_nodes() {
        let database = seed_two_component_map();
        let route = route_with_options(
            &database, TEST_MAP_ID, 0.0, 0.0, None, None, Some("Goal"), Some("j1"),
        )
        .unwrap();
        assert_eq!(route["start_id"], "j1");
        assert!(route["edges"]
            .as_array()
            .unwrap()
            .iter()
            .all(|edge| edge["type"] != GPS_CONNECTOR_EDGE_TYPE));
    }
}
