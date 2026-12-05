//! Graph types, value conversion, geo-referencing, and commit helpers.
//!
//! Cypher property keys (`lat`, `lon`, `scn`, `difficulty`, `step_free`, …) stay
//! stable on the wire; Rust identifiers use full domain words.

use relate::{Connection, Database, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};
use std::sync::Arc;

pub type GraphResult<T> = Result<T, String>;

/// One calibration point: a pixel on the map photo and its real GPS position.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GeoAnchor {
    pub pixel: [f64; 2],
    pub gps: [f64; 2],
}

impl GeoAnchor {
    pub fn new(pixel: [f64; 2], gps: [f64; 2]) -> Self {
        Self { pixel, gps }
    }
}

/// A pixel-to-GPS transform shared by the scan inserter and overlay renderer.
pub trait PixelTransform {
    fn apply(&self, pixel: (f64, f64)) -> (f64, f64);
}

/// General affine pixel-to-GPS transform (non-uniform scale and shear allowed).
///
/// `east = east_coeffs[0] * x + east_coeffs[1] * y + east_coeffs[2]`
/// `north = north_coeffs[0] * x + north_coeffs[1] * y + north_coeffs[2]`
///
/// `east` is longitude multiplied by the cosine of the reference latitude so
/// both axes use the same meter scale.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoTransform {
    pub east_coeffs: [f64; 3],
    pub north_coeffs: [f64; 3],
    pub longitude_scale: f64,
}

impl GeoTransform {
    /// Fit a general affine transform to two or more anchors.
    ///
    /// Two anchors produce the same similarity transform as [`pixel_to_gps`].
    /// Three or more anchors use a least-squares affine fit, which absorbs the
    /// slight rotation and shear of a photographed paper map.
    pub fn from_anchors(anchors: &[GeoAnchor]) -> GraphResult<Self> {
        match anchors.len() {
            0 | 1 => Err("at least two anchors are required".into()),
            2 => {
                let first = anchors[0];
                let second = anchors[1];
                let similarity = pixel_to_gps(
                    (first.pixel[0], first.pixel[1]),
                    (first.gps[0], first.gps[1]),
                    (second.pixel[0], second.pixel[1]),
                    (second.gps[0], second.gps[1]),
                )?;
                Ok(Self::from_affine(&similarity))
            }
            _ => fit_affine(anchors),
        }
    }

    pub fn from_affine(transform: &AffineTransform) -> Self {
        let (scale_x, scale_y) = transform.scale_rotate;
        Self {
            east_coeffs: [scale_x, scale_y, transform.translation.0],
            north_coeffs: [scale_y, -scale_x, transform.translation.1],
            longitude_scale: transform.longitude_scale,
        }
    }

    pub fn apply(&self, pixel: (f64, f64)) -> (f64, f64) {
        let east =
            self.east_coeffs[0] * pixel.0 + self.east_coeffs[1] * pixel.1 + self.east_coeffs[2];
        let north =
            self.north_coeffs[0] * pixel.0 + self.north_coeffs[1] * pixel.1 + self.north_coeffs[2];
        (north, east / self.longitude_scale)
    }

    /// Map GPS back to map pixels. Returns `None` when the anchor matrix is singular.
    pub fn inverse_apply(&self, gps: (f64, f64)) -> Option<(f64, f64)> {
        let east = gps.1 * self.longitude_scale;
        let north = gps.0;
        let a = self.east_coeffs[0];
        let b = self.east_coeffs[1];
        let d = self.north_coeffs[0];
        let e = self.north_coeffs[1];
        let determinant = a * e - b * d;
        if determinant.abs() < f64::EPSILON {
            return None;
        }
        let east_offset = east - self.east_coeffs[2];
        let north_offset = north - self.north_coeffs[2];
        let pixel_x = (e * east_offset - b * north_offset) / determinant;
        let pixel_y = (a * north_offset - d * east_offset) / determinant;
        Some((pixel_x, pixel_y))
    }
}

impl PixelTransform for GeoTransform {
    fn apply(&self, pixel: (f64, f64)) -> (f64, f64) {
        GeoTransform::apply(self, pixel)
    }
}

impl PixelTransform for AffineTransform {
    fn apply(&self, pixel: (f64, f64)) -> (f64, f64) {
        AffineTransform::apply(self, pixel)
    }
}

fn fit_affine(anchors: &[GeoAnchor]) -> GraphResult<GeoTransform> {
    let anchor_count = anchors.len() as f64;
    let mean_latitude = anchors.iter().map(|anchor| anchor.gps[0]).sum::<f64>() / anchor_count;
    let longitude_scale = mean_latitude.to_radians().cos();

    let mut normal_matrix = [[0.0_f64; 3]; 3];
    let mut east_rhs = [0.0_f64; 3];
    let mut north_rhs = [0.0_f64; 3];

    for anchor in anchors {
        let row = [anchor.pixel[0], anchor.pixel[1], 1.0];
        let east = anchor.gps[1] * longitude_scale;
        let north = anchor.gps[0];
        for row_index in 0..3 {
            for column_index in 0..3 {
                normal_matrix[row_index][column_index] += row[row_index] * row[column_index];
            }
            east_rhs[row_index] += row[row_index] * east;
            north_rhs[row_index] += row[row_index] * north;
        }
    }

    let east_coeffs = solve_3x3(normal_matrix, east_rhs)
        .ok_or_else(|| "anchor pixels are collinear; add a third spread-out anchor".to_string())?;
    let north_coeffs = solve_3x3(normal_matrix, north_rhs)
        .ok_or_else(|| "anchor pixels are collinear; add a third spread-out anchor".to_string())?;

    Ok(GeoTransform {
        east_coeffs,
        north_coeffs,
        longitude_scale,
    })
}

fn solve_3x3(mut matrix: [[f64; 3]; 3], mut rhs: [f64; 3]) -> Option<[f64; 3]> {
    for pivot_column in 0..3 {
        let mut pivot_row = pivot_column;
        for candidate_row in (pivot_column + 1)..3 {
            if matrix[candidate_row][pivot_column].abs() > matrix[pivot_row][pivot_column].abs() {
                pivot_row = candidate_row;
            }
        }
        if matrix[pivot_row][pivot_column].abs() < 1e-12 {
            return None;
        }
        if pivot_row != pivot_column {
            matrix.swap(pivot_row, pivot_column);
            rhs.swap(pivot_row, pivot_column);
        }
        let pivot = matrix[pivot_column][pivot_column];
        for column_index in pivot_column..3 {
            matrix[pivot_column][column_index] /= pivot;
        }
        rhs[pivot_column] /= pivot;
        for row_index in 0..3 {
            if row_index == pivot_column {
                continue;
            }
            let factor = matrix[row_index][pivot_column];
            if factor == 0.0 {
                continue;
            }
            for column_index in pivot_column..3 {
                matrix[row_index][column_index] -= factor * matrix[pivot_column][column_index];
            }
            rhs[row_index] -= factor * rhs[pivot_column];
        }
    }
    Some(rhs)
}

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
#[derive(Debug, Clone)]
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
        // Relate 1.2 rejects lists of maps as property values, so store
        // intermediate points as a flat [lat, lon, lat, lon, ...] list.
        let midpoints: Vec<String> = edge
            .intermediate_points
            .iter()
            .flat_map(|(latitude, longitude)| [latitude.to_string(), longitude.to_string()])
            .collect();
        let color_property = edge
            .color
            .as_ref()
            .map(|color| format!(", color: '{}'", color.replace('\'', "\\'")))
            .unwrap_or_default();
        let query = format!(
            "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (a)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}'{}, bidirectional: {}}}] ->(b)",
            edge.from_id.replace('\'', "\\'"),
            edge.to_id.replace('\'', "\\'"),
            edge.edge_type,
            midpoints.join(", "),
            edge.difficulty.replace('\'', "\\'"),
            edge.is_step_free,
            edge.source.replace('\'', "\\'"),
            edge.scenario.replace('\'', "\\'"),
            color_property,
            edge.is_bidirectional,
        );
        let query = query.replace("] ->(", "]->(");
        connection.query(&query).map_err(to_error_string)?;
        statements.push(query);
        if edge.is_bidirectional {
            let midpoints_reversed: Vec<String> = edge
                .intermediate_points
                .iter()
                .rev()
                .flat_map(|(latitude, longitude)| [latitude.to_string(), longitude.to_string()])
                .collect();
            let reverse_query = format!(
                "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) CREATE (b)-[:{} {{mid: [{}], difficulty: '{}', step_free: {}, source: '{}', scn: '{}'{}, bidirectional: true}}]->(a)",
                edge.from_id.replace('\'', "\\'"),
                edge.to_id.replace('\'', "\\'"),
                edge.edge_type,
                midpoints_reversed.join(", "),
                edge.difficulty.replace('\'', "\\'"),
                edge.is_step_free,
                edge.source.replace('\'', "\\'"),
                edge.scenario.replace('\'', "\\'"),
                color_property,
            );
            connection.query(&reverse_query).map_err(to_error_string)?;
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
    Database::open(path).map(Arc::new).map_err(to_error_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_fit_round_trips_anchor_pixels() {
        let anchors = [
            GeoAnchor::new([100.0, 200.0], [35.0, 139.0]),
            GeoAnchor::new([900.0, 250.0], [35.0, 139.01]),
            GeoAnchor::new([500.0, 800.0], [34.99, 139.005]),
        ];
        let transform = GeoTransform::from_anchors(&anchors).unwrap();
        for anchor in anchors {
            let gps = transform.apply((anchor.pixel[0], anchor.pixel[1]));
            assert!((gps.0 - anchor.gps[0]).abs() < 1e-9);
            assert!((gps.1 - anchor.gps[1]).abs() < 1e-9);
            let pixel = transform
                .inverse_apply((gps.0, gps.1))
                .expect("invertible transform");
            assert!((pixel.0 - anchor.pixel[0]).abs() < 1e-6);
            assert!((pixel.1 - anchor.pixel[1]).abs() < 1e-6);
        }
    }
}
