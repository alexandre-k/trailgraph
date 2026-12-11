//! Graph types, value conversion, geo-referencing, and commit helpers.
//!
//! Cypher property keys (`lat`, `lon`, `scn`, `difficulty`, `step_free`, …) stay
//! stable on the wire; Rust identifiers use full domain words.

use super::proximity::{
    is_traversable_relationship, line_style_for, path_type_for, rebuild_near_links_in_connection,
    DEFAULT_NEAR_RADIUS_METERS,
};
use crate::merge::MergedGraph;
use relate::{params_from_value, query_result_to_wire, Connection, Database, Value};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map as JsonMap, Value as JsonValue};
use std::collections::{BTreeMap, HashMap, HashSet};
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

#[allow(dead_code)]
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

#[allow(dead_code)]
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
        Value::Node(node) => {
            let mut props = JsonMap::new();
            for (key, child) in node.properties.iter() {
                props.insert(key.clone(), relate_value_to_json(child));
            }
            json!({
                "kind": "node",
                "labels": *node.labels,
                "properties": props,
            })
        }
        Value::Relationship(relationship) => {
            let mut props = JsonMap::new();
            for (key, child) in relationship.properties.iter() {
                props.insert(key.clone(), relate_value_to_json(child));
            }
            json!({
                "kind": "relationship",
                "type": relationship.rel_type,
                "properties": props,
            })
        }
        Value::Path(path) => {
            let nodes: Vec<JsonValue> = path
                .nodes
                .iter()
                .map(|node| {
                    let mut props = JsonMap::new();
                    for (key, child) in node.properties.iter() {
                        props.insert(key.clone(), relate_value_to_json(child));
                    }
                    json!({
                        "kind": "node",
                        "labels": *node.labels,
                        "properties": props,
                    })
                })
                .collect();
            let relationships: Vec<JsonValue> = path
                .rels
                .iter()
                .map(|rel| {
                    let mut props = JsonMap::new();
                    for (key, child) in rel.properties.iter() {
                        props.insert(key.clone(), relate_value_to_json(child));
                    }
                    json!({
                        "kind": "relationship",
                        "type": rel.rel_type,
                        "properties": props,
                    })
                })
                .collect();
            json!({
                "kind": "path",
                "nodes": nodes,
                "relationships": relationships,
            })
        }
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

/// Geographic bounding box and center point computed from transformed image corners.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GeoBounds {
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
    pub center_lat: f64,
    pub center_lon: f64,
}

/// Similarity transform from map-pixel space `(x, y)` to GPS `(latitude, longitude)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AffineTransform {
    pub scale_rotate: (f64, f64),
    pub translation: (f64, f64),
    pub longitude_scale: f64,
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
    let longitude_scale = (((gps_anchor_1.0 + gps_anchor_2.0) / 2.0).to_radians())
        .cos()
        .max(1e-4);
    let pixel_1 = (pixel_anchor_1.0, -pixel_anchor_1.1);
    let pixel_2 = (pixel_anchor_2.0, -pixel_anchor_2.1);
    let world_1 = (gps_anchor_1.1 * longitude_scale, gps_anchor_1.0);
    let world_2 = (gps_anchor_2.1 * longitude_scale, gps_anchor_2.0);
    if (pixel_2.0 - pixel_1.0).hypot(pixel_2.1 - pixel_1.1) < 1e-3 {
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
    /// Transform map pixel `(x, y)` into `(latitude, longitude)`.
    pub fn apply(&self, pixel: (f64, f64)) -> (f64, f64) {
        let world = complex_multiply(self.scale_rotate, (pixel.0, -pixel.1));
        (
            world.1 + self.translation.1,
            (world.0 + self.translation.0) / self.longitude_scale,
        )
    }

    /// Transform normalized `[0.0, 1.0]` UV coordinate into `(latitude, longitude)`
    /// using the reference pixel dimensions `(reference_width, reference_height)`
    /// for which this transform was calibrated.
    pub fn apply_uv(
        &self,
        uv_coord: (f64, f64),
        reference_width: f64,
        reference_height: f64,
    ) -> (f64, f64) {
        self.apply((uv_coord.0 * reference_width, uv_coord.1 * reference_height))
    }

    /// Invert `(latitude, longitude)` back into map pixel `(x, y)`.
    pub fn inverse(&self, gps_coordinate: (f64, f64)) -> (f64, f64) {
        let world = (
            gps_coordinate.1 * self.longitude_scale - self.translation.0,
            gps_coordinate.0 - self.translation.1,
        );
        let flipped_pixel = complex_divide(world, self.scale_rotate);
        (flipped_pixel.0, -flipped_pixel.1)
    }

    /// Invert `(latitude, longitude)` into normalized `[0.0, 1.0]` UV coordinates.
    pub fn inverse_uv(
        &self,
        gps_coordinate: (f64, f64),
        reference_width: f64,
        reference_height: f64,
    ) -> (f64, f64) {
        let (pixel_x, pixel_y) = self.inverse(gps_coordinate);
        (
            pixel_x / reference_width.max(1.0),
            pixel_y / reference_height.max(1.0),
        )
    }

    /// Ground resolution in meters per pixel derived from the similarity scale factor.
    pub fn meters_per_pixel(&self) -> f64 {
        self.scale_rotate.0.hypot(self.scale_rotate.1) * 111_320.0
    }

    /// Geographic bounding box and center obtained by projecting the four image corners.
    pub fn image_bounds(&self, width: f64, height: f64) -> GeoBounds {
        let corners = [
            self.apply((0.0, 0.0)),
            self.apply((width, 0.0)),
            self.apply((width, height)),
            self.apply((0.0, height)),
        ];
        let mut min_lat = f64::INFINITY;
        let mut max_lat = f64::NEG_INFINITY;
        let mut min_lon = f64::INFINITY;
        let mut max_lon = f64::NEG_INFINITY;
        for (latitude, longitude) in corners {
            min_lat = min_lat.min(latitude);
            max_lat = max_lat.max(latitude);
            min_lon = min_lon.min(longitude);
            max_lon = max_lon.max(longitude);
        }
        GeoBounds {
            min_lat,
            max_lat,
            min_lon,
            max_lon,
            center_lat: 0.5 * (min_lat + max_lat),
            center_lon: 0.5 * (min_lon + max_lon),
        }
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
        connection.query(query).map_err(to_error_string)?;
        statements.push((*query).into());
    }
    for node in nodes {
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
        connection.query(&query).map_err(to_error_string)?;
        statements.push(query);
    }
    for edge in edges {
        let midpoints_flat: Vec<String> = edge
            .intermediate_points
            .iter()
            .flat_map(|(latitude, longitude)| [format!("{latitude:.7}"), format!("{longitude:.7}")])
            .collect();
        let color_literal = edge
            .color
            .as_ref()
            .map(|color| format!("'{}'", color.replace('\'', "\\'")))
            .unwrap_or_else(|| "null".into());
        let query = format!(
            "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (a)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}', color: {}, bidirectional: {}}}]->(b)",
            edge.from_id.replace('\'', "\\'"),
            edge.to_id.replace('\'', "\\'"),
            edge.edge_type,
            midpoints_flat.join(", "),
            edge.difficulty.replace('\'', "\\'"),
            edge.is_step_free,
            edge.source.replace('\'', "\\'"),
            edge.scenario.replace('\'', "\\'"),
            color_literal,
            edge.is_bidirectional,
        );
        connection.query(&query).map_err(to_error_string)?;
        statements.push(query);
        if edge.is_bidirectional {
            let midpoints_reversed: Vec<String> = edge
                .intermediate_points
                .iter()
                .rev()
                .flat_map(|(latitude, longitude)| {
                    [format!("{latitude:.7}"), format!("{longitude:.7}")]
                })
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
                .query(&reverse_query)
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapRecord {
    pub id: String,
    pub name: String,
    pub map_type: String,
    pub created_at: i64,
    pub image_width: usize,
    pub image_height: usize,
    pub bounds: GeoBounds,
    pub transform: AffineTransform,
    pub image_path: String,
    pub vlm_status: String,
    pub source: String,
}

pub(super) fn str_param(value: &str) -> Value {
    Value::String(Arc::from(value))
}

pub(super) fn decode_midpoint_list(value: Option<&Value>) -> Vec<[f64; 2]> {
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
                let Value::Map(entry) = item else {
                    return None;
                };
                let latitude = match entry.get("lat") {
                    Some(Value::Float(float_val)) => *float_val,
                    Some(Value::Int(int_val)) => *int_val as f64,
                    _ => return None,
                };
                let longitude = match entry.get("lon") {
                    Some(Value::Float(float_val)) => *float_val,
                    Some(Value::Int(int_val)) => *int_val as f64,
                    _ => return None,
                };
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

pub fn row_string(row: &HashMap<String, Value>, key: &str) -> Option<String> {
    row.get(key).and_then(|value| match value {
        Value::String(text) => Some(text.to_string()),
        _ => None,
    })
}

pub fn row_f64(row: &HashMap<String, Value>, key: &str) -> Option<f64> {
    row.get(key).and_then(|value| match value {
        Value::Float(float_val) => Some(*float_val),
        Value::Int(int_val) => Some(*int_val as f64),
        _ => None,
    })
}

pub fn row_i64(row: &HashMap<String, Value>, key: &str) -> Option<i64> {
    row.get(key).and_then(|value| match value {
        Value::Int(int_val) => Some(*int_val),
        Value::Float(float_val) => Some(*float_val as i64),
        _ => None,
    })
}

pub fn row_bool(row: &HashMap<String, Value>, key: &str) -> Option<bool> {
    row.get(key).and_then(|value| match value {
        Value::Bool(flag) => Some(*flag),
        _ => None,
    })
}

pub(super) fn query_to_row_maps(
    connection: &mut Connection,
    cypher: &str,
    parameters: &BTreeMap<String, Value>,
) -> GraphResult<Vec<HashMap<String, Value>>> {
    let query_result = connection
        .query_with_params(cypher, parameters.clone())
        .map_err(to_error_string)?;
    let columns = query_result.header.columns;
    Ok(query_result
        .rows
        .into_iter()
        .map(|row| columns.iter().cloned().zip(row).collect())
        .collect())
}

/// Persist a `MapRecord`, `:Junction` vertices, `:POI` vertices, path/lift/run edges,
/// and `(:POI)-[:SNAPPED_TO]->(:Junction)` relationships into RelateDB.
pub fn persist_merged_graph(
    database: &Database,
    map_record: &MapRecord,
    merged: &MergedGraph,
) -> GraphResult<Vec<String>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut statements = Vec::new();

    let mut clean_params = BTreeMap::new();
    clean_params.insert("scn".into(), str_param(&map_record.id));
    // The OSM merge settings outlive a rebuild of the map's graph.
    let osm_record_rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord {id: $scn}) RETURN m.osm_tolerance_m AS osm_tolerance_m, m.osm_changeset_id AS osm_changeset_id",
        &clean_params,
    )?;
    let kept_osm_tolerance = osm_record_rows.first().and_then(|row| row_f64(row, "osm_tolerance_m"));
    let kept_osm_changeset = osm_record_rows.first().and_then(|row| row_i64(row, "osm_changeset_id"));
    connection
        .query_with_params(
            "MATCH (existing {scn: $scn}) DETACH DELETE existing",
            clean_params.clone(),
        )
        .map_err(to_error_string)?;
    connection
        .query_with_params(
            "MATCH (existing_rec:MapRecord {id: $scn}) DETACH DELETE existing_rec",
            clean_params,
        )
        .map_err(to_error_string)?;
    statements.push(format!(
        "MATCH (existing {{scn: '{}'}}) DETACH DELETE existing",
        map_record.id
    ));

    let transform_json = serde_json::to_string(&map_record.transform).map_err(to_error_string)?;
    let mut record_params = BTreeMap::new();
    record_params.insert("id".into(), str_param(&map_record.id));
    record_params.insert("name".into(), str_param(&map_record.name));
    record_params.insert("map_type".into(), str_param(&map_record.map_type));
    record_params.insert("created_at".into(), Value::Int(map_record.created_at));
    record_params.insert("image_width".into(), Value::Int(map_record.image_width as i64));
    record_params.insert("image_height".into(), Value::Int(map_record.image_height as i64));
    record_params.insert("center_lat".into(), Value::Float(map_record.bounds.center_lat));
    record_params.insert("center_lon".into(), Value::Float(map_record.bounds.center_lon));
    record_params.insert("min_lat".into(), Value::Float(map_record.bounds.min_lat));
    record_params.insert("max_lat".into(), Value::Float(map_record.bounds.max_lat));
    record_params.insert("min_lon".into(), Value::Float(map_record.bounds.min_lon));
    record_params.insert("max_lon".into(), Value::Float(map_record.bounds.max_lon));
    record_params.insert("transform_json".into(), str_param(&transform_json));
    record_params.insert("image_path".into(), str_param(&map_record.image_path));
    record_params.insert("vlm_status".into(), str_param(&map_record.vlm_status));
    record_params.insert("source".into(), str_param(&map_record.source));
    record_params.insert("node_count".into(), Value::Int(merged.junctions.len() as i64));
    record_params.insert("poi_count".into(), Value::Int(merged.pois.len() as i64));
    record_params.insert("edge_count".into(), Value::Int(merged.edges.len() as i64));

    let create_record_cypher = "CREATE (:MapRecord {id: $id, map_id: $id, name: $name, map_type: $map_type, created_at: $created_at, image_width: $image_width, image_height: $image_height, center_lat: $center_lat, center_lon: $center_lon, min_lat: $min_lat, max_lat: $max_lat, min_lon: $min_lon, max_lon: $max_lon, transform_json: $transform_json, image_path: $image_path, vlm_status: $vlm_status, source: $source, node_count: $node_count, poi_count: $poi_count, edge_count: $edge_count})";
    connection
        .query_with_params(create_record_cypher, record_params)
        .map_err(to_error_string)?;
    statements.push(format!("CREATE (:MapRecord {{id: '{}', name: '{}'}})", map_record.id, map_record.name));
    if kept_osm_tolerance.is_some() || kept_osm_changeset.is_some() {
        let mut osm_params = BTreeMap::new();
        osm_params.insert("id".into(), str_param(&map_record.id));
        osm_params.insert("tolerance_m".into(), kept_osm_tolerance.map(Value::Float).unwrap_or(Value::Null));
        osm_params.insert("changeset_id".into(), kept_osm_changeset.map(Value::Int).unwrap_or(Value::Null));
        connection
            .query_with_params(
                "MATCH (m:MapRecord {id: $id}) SET m.osm_tolerance_m = $tolerance_m, m.osm_changeset_id = $changeset_id",
                osm_params,
            )
            .map_err(to_error_string)?;
    }

    let create_junction_cypher = "CREATE (:Junction {id: $id, name: $name, kind: 'junction', lat: $lat, lon: $lon, px_x: $px_x, px_y: $px_y, split: $split, scn: $scn, map_id: $scn, hidden: true, goal: false})";
    for junction in &merged.junctions {
        let mut junction_params = BTreeMap::new();
        junction_params.insert("id".into(), str_param(&junction.id));
        junction_params.insert("name".into(), str_param(&junction.id));
        junction_params.insert("lat".into(), Value::Float(junction.latitude));
        junction_params.insert("lon".into(), Value::Float(junction.longitude));
        junction_params.insert("px_x".into(), Value::Float(junction.pixel_coord[0]));
        junction_params.insert("px_y".into(), Value::Float(junction.pixel_coord[1]));
        junction_params.insert("split".into(), Value::Bool(junction.is_split_node));
        junction_params.insert("scn".into(), str_param(&map_record.id));
        connection
            .query_with_params(create_junction_cypher, junction_params)
            .map_err(to_error_string)?;
    }
    statements.push(format!("CREATE {} :Junction vertices", merged.junctions.len()));

    let create_poi_cypher = "CREATE (:POI {id: $id, name: $name, name_en: $name_en, kind: $category, category: $category, lat: $lat, lon: $lon, px_x: $px_x, px_y: $px_y, scn: $scn, map_id: $scn, hidden: false, goal: $goal, snapped: $snapped})";
    let snap_poi_cypher = "MATCH (p:POI {id: $poi_id}), (j:Junction {id: $junction_id}) \
         CREATE (p)-[:SNAPPED_TO {dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, snap_px: $snap_px, difficulty: 'easy', step_free: true, source: 'merge', scn: $scn, map_id: $scn}]->(j)";
    let path_snap_forward_cypher = "MATCH (p:POI {id: $poi_id}), (j:Junction {id: $junction_id}) \
         CREATE (p)-[:PATH_TO {id: $fwd_id, mid: [], dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: 'poi_snap', path_type: 'walkway', grade: 'easy', line_style: 'solid', extraction: 'poi_snap', difficulty: 'easy', step_free: true, source: 'merge', scn: $scn, map_id: $scn, color: null, bridged: false, confidence: 1.0, bidirectional: true}]->(j)";
    let path_snap_reverse_cypher = "MATCH (p:POI {id: $poi_id}), (j:Junction {id: $junction_id}) \
         CREATE (j)-[:PATH_TO {id: $rev_id, mid: [], dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: 'poi_snap', path_type: 'walkway', grade: 'easy', line_style: 'solid', extraction: 'poi_snap', difficulty: 'easy', step_free: true, source: 'merge', scn: $scn, map_id: $scn, color: null, bridged: false, confidence: 1.0, bidirectional: true}]->(p)";
    for poi in &merged.pois {
        let mut poi_params = BTreeMap::new();
        let name_en_value = poi
            .name_en
            .as_deref()
            .map(str_param)
            .unwrap_or(Value::Null);
        poi_params.insert("id".into(), str_param(&poi.id));
        poi_params.insert("name".into(), str_param(&poi.name));
        poi_params.insert("name_en".into(), name_en_value);
        poi_params.insert("category".into(), str_param(&poi.category));
        poi_params.insert("lat".into(), Value::Float(poi.latitude));
        poi_params.insert("lon".into(), Value::Float(poi.longitude));
        poi_params.insert("px_x".into(), Value::Float(poi.pixel_coord[0]));
        poi_params.insert("px_y".into(), Value::Float(poi.pixel_coord[1]));
        poi_params.insert("scn".into(), str_param(&map_record.id));
        poi_params.insert("goal".into(), Value::Bool(poi.is_goal));
        poi_params.insert("snapped".into(), Value::Bool(poi.snapped_junction_id.is_some()));
        connection
            .query_with_params(create_poi_cypher, poi_params)
            .map_err(to_error_string)?;

        if let Some(junction_id) = &poi.snapped_junction_id {
            let mut snap_params = BTreeMap::new();
            let snap_distance_meters = poi.snap_distance_meters.unwrap_or(0.0);
            snap_params.insert("poi_id".into(), str_param(&poi.id));
            snap_params.insert("junction_id".into(), str_param(junction_id));
            snap_params.insert("dist_m".into(), Value::Float(snap_distance_meters));
            snap_params.insert("snap_px".into(), Value::Float(poi.snap_distance_px.unwrap_or(0.0)));
            snap_params.insert("scn".into(), str_param(&map_record.id));
            connection
                .query_with_params(snap_poi_cypher, snap_params.clone())
                .map_err(to_error_string)?;

            let mut path_forward_params = snap_params.clone();
            path_forward_params.insert("fwd_id".into(), str_param(&format!("{}-path-snap", poi.id)));
            connection
                .query_with_params(path_snap_forward_cypher, path_forward_params)
                .map_err(to_error_string)?;

            let mut path_reverse_params = snap_params;
            path_reverse_params.insert("rev_id".into(), str_param(&format!("{}-path-snap-rev", poi.id)));
            connection
                .query_with_params(path_snap_reverse_cypher, path_reverse_params)
                .map_err(to_error_string)?;
        }
    }
    statements.push(format!("CREATE {} :POI vertices and :SNAPPED_TO / :PATH_TO links", merged.pois.len()));

    // Labelled lookups use the node id indexes, where a database has them; an id that is
    // neither a junction nor a POI of this graph keeps the label-free match.
    let junction_ids: HashSet<&str> = merged.junctions.iter().map(|junction| junction.id.as_str()).collect();
    let poi_ids: HashSet<&str> = merged.pois.iter().map(|poi| poi.id.as_str()).collect();
    let node_pattern = |variable: &str, node_id: &str, parameter: &str| {
        if junction_ids.contains(node_id) {
            format!("({variable}:Junction {{id: ${parameter}}})")
        } else if poi_ids.contains(node_id) {
            format!("({variable}:POI {{id: ${parameter}}})")
        } else {
            format!("({variable} {{id: ${parameter}}})")
        }
    };
    for edge in &merged.edges {
        let edge_label = match edge.edge_type.as_str() {
            "LIFT_TO" => "LIFT_TO",
            "SKI_RUN" => "SKI_RUN",
            "EXIT_TO" => "EXIT_TO",
            "PATH" => "PATH",
            _ => "PATH_TO",
        };
        let interior = if edge.polyline_gps.len() > 2 {
            &edge.polyline_gps[1..edge.polyline_gps.len() - 1]
        } else {
            &[]
        };
        let mid_forward: Vec<Value> = interior
            .iter()
            .flat_map(|&[latitude, longitude]| [Value::Float(latitude), Value::Float(longitude)])
            .collect();
        let color_value = edge
            .color
            .as_deref()
            .map(str_param)
            .unwrap_or(Value::Null);

        let endpoints_match = format!(
            "MATCH {}, {}",
            node_pattern("a", &edge.from_id, "from_id"),
            node_pattern("b", &edge.to_id, "to_id"),
        );
        let forward_cypher = format!(
            "{endpoints_match} CREATE (a)-[:{edge_label} {{id: $id, mid: $mid, dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: $kind, path_type: $path_type, grade: $difficulty, line_style: $line_style, extraction: $extraction, difficulty: $difficulty, step_free: $step_free, source: $source, scn: $scn, map_id: $scn, color: $color, bridged: $bridged, confidence: $confidence, bidirectional: $bidirectional}}]->(b)"
        );
        let mut edge_params = BTreeMap::new();
        edge_params.insert("id".into(), str_param(&edge.id));
        edge_params.insert("from_id".into(), str_param(&edge.from_id));
        edge_params.insert("to_id".into(), str_param(&edge.to_id));
        edge_params.insert("mid".into(), Value::List(Arc::new(mid_forward)));
        edge_params.insert("dist_m".into(), Value::Float(edge.distance_meters));
        edge_params.insert("kind".into(), str_param(&edge.kind));
        edge_params.insert("path_type".into(), str_param(path_type_for(edge_label, &edge.kind)));
        edge_params.insert("line_style".into(), str_param(line_style_for(&edge.kind)));
        let is_from_osm = edge.source.as_deref() == Some(crate::osm_import::OSM_SOURCE);
        edge_params.insert(
            "extraction".into(),
            str_param(if is_from_osm {
                "osm"
            } else if edge.is_bridged {
                "bridged"
            } else {
                "traced"
            }),
        );
        edge_params.insert("difficulty".into(), str_param(&edge.difficulty));
        edge_params.insert("step_free".into(), Value::Bool(edge.is_step_free));
        edge_params.insert("source".into(), str_param(edge.source.as_deref().unwrap_or(&map_record.source)));
        edge_params.insert("scn".into(), str_param(&map_record.id));
        edge_params.insert("color".into(), color_value);
        edge_params.insert("bridged".into(), Value::Bool(edge.is_bridged));
        edge_params.insert("confidence".into(), Value::Float(edge.confidence as f64));
        edge_params.insert("bidirectional".into(), Value::Bool(edge.is_bidirectional));

        if edge.is_bidirectional {
            connection
                .query_with_params(&forward_cypher, edge_params.clone())
                .map_err(to_error_string)?;

            let mid_reverse: Vec<Value> = interior
                .iter()
                .rev()
                .flat_map(|&[latitude, longitude]| [Value::Float(latitude), Value::Float(longitude)])
                .collect();
            let reverse_cypher = format!(
                "{endpoints_match} CREATE (b)-[:{edge_label} {{id: $rev_id, mid: $mid, dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: $kind, path_type: $path_type, grade: $difficulty, line_style: $line_style, extraction: $extraction, difficulty: $difficulty, step_free: $step_free, source: $source, scn: $scn, map_id: $scn, color: $color, bridged: $bridged, confidence: $confidence, bidirectional: true}}]->(a)"
            );
            edge_params.insert("rev_id".into(), str_param(&format!("{}-rev", edge.id)));
            edge_params.insert("mid".into(), Value::List(Arc::new(mid_reverse)));
            connection
                .query_with_params(&reverse_cypher, edge_params)
                .map_err(to_error_string)?;
        } else {
            connection
                .query_with_params(&forward_cypher, edge_params)
                .map_err(to_error_string)?;
        }
    }
    statements.push(format!("CREATE {} graph edges", merged.edges.len()));

    let near_link_count =
        rebuild_near_links_in_connection(&mut connection, &map_record.id, DEFAULT_NEAR_RADIUS_METERS)?;
    statements.push(format!("CREATE {near_link_count} :NEAR proximity links"));

    database.checkpoint().map_err(to_error_string)?;
    Ok(statements)
}

/// List all saved `:MapRecord` entries ordered newest first.
pub fn list_map_records(database: &Database) -> GraphResult<Vec<JsonValue>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord) RETURN m.id AS id, m.name AS name, m.map_type AS map_type, m.created_at AS created_at, m.center_lat AS center_lat, m.center_lon AS center_lon, m.min_lat AS min_lat, m.max_lat AS max_lat, m.min_lon AS min_lon, m.max_lon AS max_lon, m.image_width AS image_width, m.image_height AS image_height, m.image_path AS image_path, m.node_count AS node_count, m.poi_count AS poi_count, m.edge_count AS edge_count, m.vlm_status AS vlm_status ORDER BY m.created_at DESC",
        &BTreeMap::new(),
    )?;

    let mut maps = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row_string(&row, "id").unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let image_path = row_string(&row, "image_path").unwrap_or_default();
        let image_url = if image_path.is_empty() {
            None
        } else {
            Some(format!("/api/maps/{id}/image"))
        };
        let min_lat = row_f64(&row, "min_lat");
        let max_lat = row_f64(&row, "max_lat");
        let min_lon = row_f64(&row, "min_lon");
        let max_lon = row_f64(&row, "max_lon");
        let bounds = match (min_lat, max_lat, min_lon, max_lon) {
            (Some(s), Some(n), Some(w), Some(e)) => Some(json!({
                "min_lat": s, "max_lat": n, "min_lon": w, "max_lon": e,
                "center_lat": row_f64(&row, "center_lat").unwrap_or(0.5 * (s + n)),
                "center_lon": row_f64(&row, "center_lon").unwrap_or(0.5 * (w + e)),
            })),
            _ => None,
        };
        maps.push(json!({
            "id": id,
            "scenario": row_string(&row, "id").unwrap_or_default(),
            "name": row_string(&row, "name").unwrap_or_else(|| id.clone()),
            "map_type": row_string(&row, "map_type").unwrap_or_else(|| "auto".into()),
            "created_at": row_i64(&row, "created_at").unwrap_or(0),
            "center_lat": row_f64(&row, "center_lat").unwrap_or(0.0),
            "center_lon": row_f64(&row, "center_lon").unwrap_or(0.0),
            "bounds": bounds,
            "image_width": row_i64(&row, "image_width").unwrap_or(0),
            "image_height": row_i64(&row, "image_height").unwrap_or(0),
            "image_url": image_url,
            "node_count": row_i64(&row, "node_count").unwrap_or(0),
            "poi_count": row_i64(&row, "poi_count").unwrap_or(0),
            "edge_count": row_i64(&row, "edge_count").unwrap_or(0),
            "vlm_status": row_string(&row, "vlm_status").unwrap_or_default(),
        }));
    }
    Ok(maps)
}

/// Load a saved map's metadata, bounds, transform, GeoJSON, and graph from RelateDB.
pub fn load_map_record_and_graph(
    database: &Database,
    map_id: &str,
) -> GraphResult<Option<JsonValue>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));

    let record_rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord {id: $id}) RETURN m.id AS id, m.name AS name, m.map_type AS map_type, m.created_at AS created_at, m.center_lat AS center_lat, m.center_lon AS center_lon, m.min_lat AS min_lat, m.max_lat AS max_lat, m.min_lon AS min_lon, m.max_lon AS max_lon, m.image_width AS image_width, m.image_height AS image_height, m.transform_json AS transform_json, m.image_path AS image_path, m.vlm_status AS vlm_status, m.source AS source, m.node_count AS node_count, m.poi_count AS poi_count, m.edge_count AS edge_count, m.original_image_path AS original_image_path, m.original_width AS original_width, m.original_height AS original_height, m.original_model_json AS original_model_json",
        &params,
    )?;

    let node_rows = query_to_row_maps(
        &mut connection,
        "MATCH (n) WHERE n.scn = $id AND NOT n:MapRecord RETURN n.id AS id, n.name AS name, n.name_en AS name_en, n.kind AS kind, n.category AS category, n.lat AS lat, n.lon AS lon, n.px_x AS px_x, n.px_y AS px_y, n.goal AS goal, n.hidden AS hidden, n.split AS split, n.snapped AS snapped, labels(n)[0] AS label",
        &params,
    )?;

    if record_rows.is_empty() && node_rows.is_empty() {
        return Ok(None);
    }

    let edge_rows = query_to_row_maps(
        &mut connection,
        "MATCH (a)-[r]->(b) WHERE a.scn = $id AND b.scn = $id AND coalesce(r.kind, '') <> 'poi_snap' RETURN r.id AS edge_id, type(r) AS edge_type, a.id AS from_id, b.id AS to_id, a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, r.mid AS mid, coalesce(r.dist_m, r.distance_m, r.length_m) AS dist_m, r.kind AS kind, r.difficulty AS difficulty, r.step_free AS step_free, r.source AS source, r.color AS color, r.bridged AS bridged, r.confidence AS confidence, r.bidirectional AS bidirectional",
        &params,
    )?;

    let mut features = Vec::new();
    let mut nodes_json = Vec::new();
    for row in &node_rows {
        let id = row_string(row, "id").unwrap_or_default();
        let name = row_string(row, "name").unwrap_or_else(|| id.clone());
        let name_en = row_string(row, "name_en");
        let label = row_string(row, "label").unwrap_or_else(|| "Junction".into());
        let kind = row_string(row, "kind").unwrap_or_default();
        let category = row_string(row, "category").unwrap_or_else(|| kind.clone());
        let latitude = row_f64(row, "lat").unwrap_or(0.0);
        let longitude = row_f64(row, "lon").unwrap_or(0.0);
        let is_goal = row_bool(row, "goal").unwrap_or(false);
        let is_hidden = row_bool(row, "hidden").unwrap_or(label == "Junction");
        let is_split = row_bool(row, "split").unwrap_or(false);
        nodes_json.push(json!({
            "id": id,
            "name": name,
            "name_en": name_en,
            "label": label,
            "kind": kind,
            "category": category,
            "lat": latitude,
            "lon": longitude,
            "px_x": row_f64(row, "px_x"),
            "px_y": row_f64(row, "px_y"),
            "goal": is_goal,
            "hidden": is_hidden,
            "split": is_split,
        }));
        let feature_kind = if label == "POI" { "poi" } else { "junction" };
        features.push(json!({
            "type": "Feature",
            "geometry": { "type": "Point", "coordinates": [longitude, latitude] },
            "properties": {
                "id": id,
                "name": name,
                "name_en": name_en,
                "label": label,
                "feature_kind": feature_kind,
                "category": category,
                "goal": is_goal,
                "is_split_node": is_split
            }
        }));
    }

    let mut edges_json = Vec::new();
    for row in &edge_rows {
        let edge_type = row_string(row, "edge_type").unwrap_or_else(|| "PATH_TO".into());
        if !is_traversable_relationship(&edge_type) {
            continue;
        }
        let from_id = row_string(row, "from_id").unwrap_or_default();
        let to_id = row_string(row, "to_id").unwrap_or_default();
        let a_lat = row_f64(row, "a_lat").unwrap_or(0.0);
        let a_lon = row_f64(row, "a_lon").unwrap_or(0.0);
        let b_lat = row_f64(row, "b_lat").unwrap_or(0.0);
        let b_lon = row_f64(row, "b_lon").unwrap_or(0.0);

        let mut polyline = Vec::new();
        polyline.push([a_lat, a_lon]);
        for pt in decode_midpoint_list(row.get("mid")) {
            polyline.push(pt);
        }
        polyline.push([b_lat, b_lon]);

        let mut dist_m = row_f64(row, "dist_m").unwrap_or(0.0);
        if dist_m <= 0.0 {
            for pair in polyline.windows(2) {
                dist_m += haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1]));
            }
        }
        let difficulty = row_string(row, "difficulty").unwrap_or_else(|| "easy".into());
        let kind = row_string(row, "kind").unwrap_or_else(|| "road".into());
        let is_step_free = row_bool(row, "step_free").unwrap_or(true);
        let is_bridged = row_bool(row, "bridged").unwrap_or(false);
        let confidence = row_f64(row, "confidence").unwrap_or(1.0);
        let color = row_string(row, "color");
        let coords: Vec<[f64; 2]> = polyline.iter().map(|&[lat, lon]| [lon, lat]).collect();

        features.push(json!({
            "type": "Feature",
            "geometry": { "type": "LineString", "coordinates": coords },
            "properties": {
                "id": row_string(row, "edge_id").unwrap_or_default(),
                "feature_kind": if edge_type == "SNAPPED_TO" { "snap_link" } else { "edge" },
                "edge_type": edge_type,
                "from": from_id,
                "to": to_id,
                "kind": kind,
                "difficulty": difficulty,
                "step_free": is_step_free,
                "bridged": is_bridged,
                "confidence": confidence,
                "color": color,
                "dist_m": dist_m.round() as i64
            }
        }));
        edges_json.push(json!({
            "type": edge_type,
            "from": from_id,
            "to": to_id,
            "polyline": polyline,
            "dist_m": dist_m.round() as i64,
            "kind": kind,
            "difficulty": difficulty,
            "step_free": is_step_free,
            "bridged": is_bridged,
            "confidence": confidence,
            "color": color
        }));
    }

    let record = record_rows.first();
    let image_path = record.and_then(|r| row_string(r, "image_path")).unwrap_or_default();
    let image_url = if image_path.is_empty() {
        None
    } else {
        Some(format!("/api/maps/{map_id}/image"))
    };
    let transform: Option<JsonValue> = record
        .and_then(|r| row_string(r, "transform_json"))
        .and_then(|raw| serde_json::from_str(&raw).ok());
    let original_image = record
        .and_then(original_image_from_row)
        .and_then(|original| {
            let model: JsonValue = serde_json::from_str(&original.model_json).ok()?;
            Some(json!({
                "image_url": format!("/api/maps/{map_id}/original-image"),
                "width": original.width,
                "height": original.height,
                "rectification": model,
            }))
        });
    let bounds = record.and_then(|r| {
        Some(json!({
            "min_lat": row_f64(r, "min_lat")?,
            "max_lat": row_f64(r, "max_lat")?,
            "min_lon": row_f64(r, "min_lon")?,
            "max_lon": row_f64(r, "max_lon")?,
            "center_lat": row_f64(r, "center_lat")?,
            "center_lon": row_f64(r, "center_lon")?,
        }))
    });

    let suggested_gps_route = nodes_json
        .iter()
        .find(|node| node["label"].as_str() == Some("POI") && node["goal"].as_bool().unwrap_or(false))
        .or_else(|| nodes_json.iter().find(|node| node["label"].as_str() == Some("POI")))
        .and_then(|node| node["name"].as_str())
        .filter(|name| !name.trim().is_empty())
        .map(|name| {
            let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
            format!("CALL trailgraph.route_from_gps($user_lat, $user_lon, \"{escaped}\")")
        })
        .unwrap_or_else(|| {
            "CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)".to_string()
        });

    Ok(Some(json!({
        "id": map_id,
        "scenario": map_id,
        "name": record.and_then(|r| row_string(r, "name")).unwrap_or_else(|| map_id.to_string()),
        "map_type": record.and_then(|r| row_string(r, "map_type")).unwrap_or_else(|| "auto".into()),
        "created_at": record.and_then(|r| row_i64(r, "created_at")).unwrap_or(0),
        "image_width": record.and_then(|r| row_i64(r, "image_width")).unwrap_or(0),
        "image_height": record.and_then(|r| row_i64(r, "image_height")).unwrap_or(0),
        "image_path": image_path,
        "image_url": image_url,
        "vlm_status": record.and_then(|r| row_string(r, "vlm_status")).unwrap_or_default(),
        "bounds": bounds,
        "transform": transform,
        "original_image": original_image,
        "geojson": {
            "type": "FeatureCollection",
            "features": features
        },
        "graph": {
            "all_nodes": nodes_json,
            "network": edges_json
        },
        "suggested_cypher": [
            suggested_gps_route,
            "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) RETURN p.name AS poi, p.name_en AS name_en, p.category AS category, p.lat AS lat, p.lon AS lon, j.id AS junction",
            "MATCH (a:POI {map_id: $map_id}), (b:POI {map_id: $map_id}) WHERE a.id <> b.id MATCH p = shortestPath((a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO|PATH*1..30]-(b)) RETURN a.name AS from_poi, b.name AS to_poi, length(p) AS hops LIMIT 5"
        ]
    })))
}

pub(super) fn load_map_record_from_connection(
    connection: &mut Connection,
    map_id: &str,
) -> GraphResult<Option<MapRecord>> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));
    let rows = query_to_row_maps(
        connection,
        "MATCH (m:MapRecord {id: $id}) \
         RETURN m.id AS id, m.name AS name, m.map_type AS map_type, m.created_at AS created_at, \
                m.image_width AS image_width, m.image_height AS image_height, \
                m.min_lat AS min_lat, m.max_lat AS max_lat, m.min_lon AS min_lon, m.max_lon AS max_lon, \
                m.center_lat AS center_lat, m.center_lon AS center_lon, \
                m.transform_json AS transform_json, m.image_path AS image_path, \
                m.vlm_status AS vlm_status, m.source AS source",
        &params,
    )?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let transform_raw = row_string(row, "transform_json")
        .ok_or_else(|| "map record is missing GPS calibration transform".to_string())?;
    let transform: AffineTransform = serde_json::from_str(&transform_raw)
        .map_err(|error| format!("parse map record transform: {error}"))?;
    let min_lat = row_f64(row, "min_lat").unwrap_or(0.0);
    let max_lat = row_f64(row, "max_lat").unwrap_or(0.0);
    let min_lon = row_f64(row, "min_lon").unwrap_or(0.0);
    let max_lon = row_f64(row, "max_lon").unwrap_or(0.0);

    Ok(Some(MapRecord {
        id: row_string(row, "id").unwrap_or_else(|| map_id.to_string()),
        name: row_string(row, "name").unwrap_or_else(|| map_id.to_string()),
        map_type: row_string(row, "map_type").unwrap_or_else(|| "auto".to_string()),
        created_at: row_i64(row, "created_at").unwrap_or(0),
        image_width: row_i64(row, "image_width").unwrap_or(0).max(0) as usize,
        image_height: row_i64(row, "image_height").unwrap_or(0).max(0) as usize,
        bounds: GeoBounds {
            min_lat,
            max_lat,
            min_lon,
            max_lon,
            center_lat: row_f64(row, "center_lat").unwrap_or(0.5 * (min_lat + max_lat)),
            center_lon: row_f64(row, "center_lon").unwrap_or(0.5 * (min_lon + max_lon)),
        },
        transform,
        image_path: row_string(row, "image_path").unwrap_or_default(),
        vlm_status: row_string(row, "vlm_status").unwrap_or_default(),
        source: row_string(row, "source").unwrap_or_else(|| "unified-cv-vlm".to_string()),
    }))
}

/// Load a persisted `:MapRecord` including its stored GPS `AffineTransform`.
pub fn load_map_record(database: &Database, map_id: &str) -> GraphResult<Option<MapRecord>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    load_map_record_from_connection(&mut connection, map_id)
}

/// Resolve the relative image path stored on a `:MapRecord`.
/// The original (unwarped) photo of a rectified map, as stored on its `:MapRecord`
/// (`original_image_path`, `original_width`, `original_height`, `original_model_json`).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredOriginalImage {
    /// Relative to `$DATA_DIR`.
    pub image_path: String,
    /// Pixel size the model maps into (the scan's work image).
    pub width: usize,
    pub height: usize,
    /// `rectify::RectificationModel` as JSON.
    pub model_json: String,
}

fn original_image_from_row(row: &HashMap<String, Value>) -> Option<StoredOriginalImage> {
    let image_path = row_string(row, "original_image_path").filter(|path| !path.trim().is_empty())?;
    let model_json = row_string(row, "original_model_json").filter(|json| !json.trim().is_empty())?;
    let width = row_i64(row, "original_width").filter(|width| *width > 0)? as usize;
    let height = row_i64(row, "original_height").filter(|height| *height > 0)? as usize;
    Some(StoredOriginalImage { image_path, width, height, model_json })
}

/// Record a rectified map's original photo and model on its `:MapRecord`.
pub fn store_original_image(database: &Database, map_id: &str, original: &StoredOriginalImage) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));
    params.insert("original_image_path".into(), str_param(&original.image_path));
    params.insert("original_width".into(), Value::Int(original.width as i64));
    params.insert("original_height".into(), Value::Int(original.height as i64));
    params.insert("original_model_json".into(), str_param(&original.model_json));
    connection
        .query_with_params(
            "MATCH (m:MapRecord {id: $id}) SET m.original_image_path = $original_image_path, m.original_width = $original_width, m.original_height = $original_height, m.original_model_json = $original_model_json",
            params,
        )
        .map_err(to_error_string)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(())
}

/// A map's stored original photo, when it was rectified and the photo was kept.
pub fn load_original_image(database: &Database, map_id: &str) -> GraphResult<Option<StoredOriginalImage>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord {id: $id}) RETURN m.original_image_path AS original_image_path, m.original_width AS original_width, m.original_height AS original_height, m.original_model_json AS original_model_json",
        &params,
    )?;
    Ok(rows.first().and_then(original_image_from_row))
}

/// The georeferencing model of a map rectified from an oblique photo (stored with its original
/// photo), or `None` for a map placed from two pins or one whose stored model does not load.
pub fn load_map_rectification(database: &Database, map_id: &str) -> GraphResult<Option<crate::rectify::Rectification>> {
    let Some(original) = load_original_image(database, map_id)? else {
        return Ok(None);
    };
    let rectification = serde_json::from_str::<crate::rectify::RectificationModel>(&original.model_json)
        .map_err(|error| error.to_string())
        .and_then(|model| crate::rectify::Rectification::from_model(&model));
    match rectification {
        Ok(rectification) => Ok(Some(rectification)),
        Err(error) => {
            eprintln!("[graph] {map_id}: stored rectification unusable ({error})");
            Ok(None)
        }
    }
}

pub fn get_map_image_path(database: &Database, map_id: &str) -> GraphResult<Option<String>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord {id: $id}) RETURN m.image_path AS image_path",
        &params,
    )?;
    Ok(rows
        .first()
        .and_then(|row| row_string(row, "image_path"))
        .filter(|path| !path.is_empty()))
}

/// Result of deleting one persisted map: its id and the stored relative image path (if any),
/// so the caller can remove the image file from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedMapRecord {
    pub map_id: String,
    pub image_path: Option<String>,
    /// The original photo of a rectified map (`original_image_path`), if stored.
    pub original_image_path: Option<String>,
}

fn delete_map_from_connection(
    connection: &mut Connection,
    map_id: &str,
) -> GraphResult<Option<DeletedMapRecord>> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));
    let record_rows = query_to_row_maps(
        connection,
        "MATCH (m:MapRecord {id: $id}) RETURN m.image_path AS image_path, m.original_image_path AS original_image_path",
        &params,
    )?;
    let Some(record_row) = record_rows.first() else {
        return Ok(None);
    };
    let image_path = row_string(record_row, "image_path").filter(|path| !path.is_empty());
    let original_image_path = row_string(record_row, "original_image_path").filter(|path| !path.is_empty());

    connection
        .query_with_params(
            "MATCH (graph_node {scn: $id}) DETACH DELETE graph_node",
            params.clone(),
        )
        .map_err(to_error_string)?;
    connection
        .query_with_params(
            "MATCH (graph_node {map_id: $id}) DETACH DELETE graph_node",
            params.clone(),
        )
        .map_err(to_error_string)?;
    connection
        .query_with_params(
            "MATCH (record:MapRecord {id: $id}) DETACH DELETE record",
            params,
        )
        .map_err(to_error_string)?;
    super::osm_store::delete_osm_records_in_connection(connection, map_id)?;

    Ok(Some(DeletedMapRecord {
        map_id: map_id.to_string(),
        image_path,
        original_image_path,
    }))
}

/// Delete a saved `:MapRecord` and every node scoped to it (`scn` / `map_id`).
/// Returns `None` when no `:MapRecord` with that id exists, so graph data
/// without a `:MapRecord` can never be removed through this path.
pub fn delete_map_record(
    database: &Database,
    map_id: &str,
) -> GraphResult<Option<DeletedMapRecord>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let deleted = delete_map_from_connection(&mut connection, map_id)?;
    if deleted.is_some() {
        database.checkpoint().map_err(to_error_string)?;
    }
    Ok(deleted)
}

/// Delete every saved `:MapRecord` together with its scoped graph nodes.
pub fn delete_all_map_records(database: &Database) -> GraphResult<Vec<DeletedMapRecord>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let id_rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord) RETURN m.id AS id",
        &BTreeMap::new(),
    )?;
    let mut deleted_records = Vec::with_capacity(id_rows.len());
    for id_row in id_rows {
        let Some(map_id) = row_string(&id_row, "id").filter(|id| !id.is_empty()) else {
            continue;
        };
        if let Some(deleted) = delete_map_from_connection(&mut connection, &map_id)? {
            deleted_records.push(deleted);
        }
    }
    database.checkpoint().map_err(to_error_string)?;
    Ok(deleted_records)
}

/// Execute an arbitrary Cypher query scoped with `$map_id` and `$scn` bound to `map_id`.
/// After any mutating query, automatically snaps unsnapped `:POI` vertices onto the nearest
/// edge/junction and updates `:MapRecord` counts.
pub fn execute_map_cypher(
    database: &Database,
    map_id: &str,
    cypher: &str,
    raw_params: Option<JsonValue>,
) -> GraphResult<JsonValue> {
    if super::routing::is_route_from_gps_procedure_call(cypher) {
        return super::routing::route_from_gps_cypher(
            database,
            map_id,
            cypher,
            raw_params.as_ref(),
        );
    }

    let snap_threshold_meters = raw_params
        .as_ref()
        .and_then(|params| params.get("snap_threshold_m"))
        .and_then(JsonValue::as_f64)
        .filter(|meters| meters.is_finite() && *meters > 0.0)
        .unwrap_or(super::poi_snap::DEFAULT_MANUAL_POI_SNAP_METERS);

    let mut connection = database.connect().map_err(to_error_string)?;
    let mut parameter_map: BTreeMap<String, Value> = match raw_params {
        Some(value) if !value.is_null() => params_from_value(&value)?,
        _ => BTreeMap::new(),
    };
    parameter_map
        .entry("map_id".to_string())
        .or_insert_with(|| str_param(map_id));
    parameter_map
        .entry("scn".to_string())
        .or_insert_with(|| str_param(map_id));

    let query_result = connection
        .query_with_params(cypher, parameter_map)
        .map_err(to_error_string)?;
    let stats = &query_result.stats;
    let query_mutated = stats.nodes_created > 0
        || stats.nodes_deleted > 0
        || stats.relationships_created > 0
        || stats.relationships_deleted > 0
        || stats.properties_written > 0
        || stats.node_labels_added > 0
        || stats.node_labels_removed > 0
        || super::poi_snap::is_mutating_cypher(cypher);
    let row_count = query_result.rows.len();
    let wire_envelope = query_result_to_wire(&query_result).map_err(to_error_string)?;

    let mut auto_snapped_pois = Vec::new();
    let mut unsnapped_pois = Vec::new();
    if query_mutated {
        let transform = load_map_record_from_connection(&mut connection, map_id)
            .ok()
            .flatten()
            .map(|record| record.transform);
        let snap_summary = super::poi_snap::snap_unsnapped_pois_in_connection(
            &mut connection,
            map_id,
            transform.as_ref(),
            super::poi_snap::PoiSnapPolicy::manual(snap_threshold_meters),
            "cypher_auto_snap",
        )?;
        auto_snapped_pois = snap_summary.snapped_pois;
        unsnapped_pois = snap_summary.unsnapped_pois;
        rebuild_near_links_in_connection(&mut connection, map_id, DEFAULT_NEAR_RADIUS_METERS)?;
        super::poi_snap::sync_map_record_counts(&mut connection, map_id)?;
        database.checkpoint().map_err(to_error_string)?;
    }

    Ok(json!({
        "map_id": map_id,
        "query": cypher,
        "columns": wire_envelope["columns"],
        "column_types": wire_envelope["columnTypes"],
        "rows": wire_envelope["rows"],
        "row_count": row_count,
        "stats": wire_envelope["stats"],
        "elapsed_ms": wire_envelope["elapsed_ms"],
        "mutated": query_mutated,
        "auto_snapped": auto_snapped_pois,
        "unsnapped": unsnapped_pois,
        "snap_threshold_m": snap_threshold_meters,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::srgb_to_lab;
    use crate::merge::{merge_graph, MergeParams};
    use crate::plan::{VlmPlan, VlmPoi};
    use crate::solve::{EdgeProvenance, SolvedEdge, SolvedGraph};
    use crate::style::{ColorFamily, Difficulty, EdgeKind, EdgeStyle};
    use crate::trace::{Edge, Node};
    use crate::classical::ExtractionMode;

    #[test]
    fn similarity_transform_is_metric_isotropic_and_exact_at_anchors() {
        let anchor1_pixel = (185.0, 300.0);
        let anchor1_gps = (35.7195830, 139.9730083);
        let anchor2_pixel = (1400.0, 265.0);
        let anchor2_gps = (35.7199986, 139.9950461);
        let transform = pixel_to_gps(anchor1_pixel, anchor1_gps, anchor2_pixel, anchor2_gps).unwrap();

        let mapped1 = transform.apply(anchor1_pixel);
        let mapped2 = transform.apply(anchor2_pixel);
        assert!((mapped1.0 - anchor1_gps.0).abs() < 1e-12 && (mapped1.1 - anchor1_gps.1).abs() < 1e-12);
        assert!((mapped2.0 - anchor2_gps.0).abs() < 1e-12 && (mapped2.1 - anchor2_gps.1).abs() < 1e-12);

        // One image pixel step east and south must cover equal, perpendicular ground distances.
        let origin = transform.apply((700.0, 280.0));
        let east = transform.apply((800.0, 280.0));
        let south = transform.apply((700.0, 380.0));
        let east_meters = haversine(origin, east);
        let south_meters = haversine(origin, south);
        assert!((east_meters / south_meters - 1.0).abs() < 1e-3, "{east_meters} vs {south_meters}");
        let diagonal_meters = haversine(east, south);
        let pythagorean_meters = east_meters.hypot(south_meters);
        assert!((diagonal_meters / pythagorean_meters - 1.0).abs() < 1e-3);
        assert!((transform.meters_per_pixel() * 100.0 / east_meters - 1.0).abs() < 1e-2);

        let round_trip = transform.inverse(transform.apply((512.0, 230.0)));
        assert!((round_trip.0 - 512.0).abs() < 1e-6 && (round_trip.1 - 230.0).abs() < 1e-6);
    }

    #[test]
    fn persists_merged_graph_with_snapped_pois_and_runs_shortest_path_cypher() {
        let database = Database::open(":memory:").expect("open in-memory RelateDB");
        let transform = pixel_to_gps(
            (10.0, 50.0),
            (36.7000, 137.8300),
            (90.0, 50.0),
            (36.7000, 137.8310),
        )
        .unwrap();

        let solved = SolvedGraph {
            width: 100,
            height: 100,
            nodes: vec![
                Node { pos: [10.0, 50.0] },
                Node { pos: [90.0, 50.0] },
            ],
            edges: vec![SolvedEdge {
                edge: Edge {
                    a: 0,
                    b: 1,
                    pts: vec![[10.0, 50.0], [50.0, 50.0], [90.0, 50.0]],
                    length: 80.0,
                    width: 6.0,
                    mean_p: 0.9,
                    text_frac: 0.0,
                },
                style: EdgeStyle {
                    ink_lab: srgb_to_lab(160, 205, 0),
                    family: ColorFamily::Green,
                    kind: EdgeKind::Course,
                    difficulty: Difficulty::Beginner,
                    coverage: 0.95,
                    is_dashed: false,
                },
                provenance: EdgeProvenance::Traced,
                confidence: 0.9,
            }],
            bridges_added: 0,
            bridged_length_px: 0.0,
            component_count: 1,
        };

        let plan = VlmPlan {
            map_type: "ski".into(),
            pois: vec![
                VlmPoi {
                    id: "p1".into(),
                    name: "Top Gate".into(),
                    name_en: None,
                    category: "lift_top".into(),
                    x: 0.20,
                    y: 0.50,
                },
                VlmPoi {
                    id: "p2".into(),
                    name: "Base Cafe".into(),
                    name_en: None,
                    category: "amenity".into(),
                    x: 0.80,
                    y: 0.50,
                },
            ],
            ..Default::default()
        };

        let merged = merge_graph(
            "ski_unit",
            &solved,
            &plan,
            &transform,
            ExtractionMode::Ski,
            None,
            &MergeParams::default(),
        );
        let bounds = transform.image_bounds(100.0, 100.0);
        let record = MapRecord {
            id: "ski_unit".into(),
            name: "Ski Unit Test".into(),
            map_type: "ski".into(),
            created_at: 1_700_000_000,
            image_width: 100,
            image_height: 100,
            bounds,
            transform,
            image_path: "maps/ski_unit.jpg".into(),
            vlm_status: "fixture".into(),
            source: "test".into(),
        };

        persist_merged_graph(&database, &record, &merged).expect("persist");
        let maps = list_map_records(&database).expect("list maps");
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0]["name"], "Ski Unit Test");

        let loaded = load_map_record_and_graph(&database, "ski_unit")
            .expect("load map")
            .expect("present");
        assert_eq!(loaded["geojson"]["type"], "FeatureCollection");

        let cypher_res = execute_map_cypher(
            &database,
            "ski_unit",
            "MATCH (a:POI {name: 'Top Gate', map_id: $map_id}), (b:POI {name: 'Base Cafe', map_id: $map_id}) MATCH p = shortestPath((a)-[:SNAPPED_TO|SKI_RUN*1..10]-(b)) RETURN a.name AS start_poi, b.name AS end_poi, length(p) AS hops",
            None,
        )
        .expect("execute shortestPath Cypher");
        assert_eq!(cypher_res["row_count"], 1);
        assert_eq!(cypher_res["rows"][0]["start_poi"], "Top Gate");
        assert_eq!(cypher_res["rows"][0]["end_poi"], "Base Cafe");
        assert!(cypher_res["rows"][0]["hops"].as_i64().unwrap() >= 3);

        // Path edges carry structured properties for filtering and weighting.
        let typed_edges = execute_map_cypher(
            &database,
            "ski_unit",
            "MATCH (a:Junction {map_id: $map_id})-[r:SKI_RUN]->(b) RETURN r.path_type AS path_type, r.grade AS grade, r.length_m AS length_m, r.line_style AS line_style, r.extraction AS extraction",
            None,
        )
        .expect("typed edges");
        assert!(typed_edges["row_count"].as_u64().unwrap() >= 1);
        for row in typed_edges["rows"].as_array().unwrap() {
            assert_eq!(row["path_type"], "ski_run");
            assert!(row["grade"].is_string());
            assert!(row["length_m"].as_f64().unwrap() > 0.0);
            assert!(row["line_style"].is_string());
            assert!(row["extraction"] == "traced" || row["extraction"] == "bridged");
        }

        // :NEAR links relate POIs to nearby path nodes by distance ...
        let nearby = execute_map_cypher(
            &database,
            "ski_unit",
            "MATCH (p:POI {map_id: $map_id})-[n:NEAR]->(j:Junction) WHERE n.distance_m <= $radius RETURN p.name AS poi, j.id AS junction, n.distance_m AS distance_m ORDER BY n.distance_m",
            Some(json!({ "radius": 500.0 })),
        )
        .expect("nearby path nodes");
        assert!(nearby["row_count"].as_u64().unwrap() >= 2, "{nearby}");
        // ... but are never part of the walkable network the map view and routers read.
        let network = loaded["graph"]["network"].as_array().unwrap();
        assert!(network.iter().all(|edge| edge["type"] != "NEAR"));

        // Reachable nodes within a distance and grade threshold, by plain Cypher.
        let reachable = execute_map_cypher(
            &database,
            "ski_unit",
            "MATCH (p:POI {name: 'Top Gate', map_id: $map_id})-[:SNAPPED_TO]->(start) \
             MATCH path = (start)-[:SKI_RUN|PATH_TO|LIFT_TO*1..6]->(node) \
             WHERE all(r IN relationships(path) WHERE r.grade IN $grades) \
             WITH node, reduce(total = 0.0, r IN relationships(path) | total + r.length_m) AS walked_m \
             WHERE walked_m <= $max_m \
             RETURN node.id AS node_id, min(walked_m) AS distance_m",
            Some(json!({ "grades": ["easy", "beginner", "intermediate", "expert"], "max_m": 100000.0 })),
        )
        .expect("reachable within threshold");
        assert!(reachable["row_count"].as_u64().unwrap() >= 1, "{reachable}");
    }
}
