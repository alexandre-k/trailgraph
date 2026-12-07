//! RelateDB POI snapping, edge-splitting, and VLM POI refresh persistence.

use super::types_and_helpers::{
    decode_midpoint_list, haversine, query_to_row_maps, row_bool, row_f64, row_i64, row_string,
    str_param, to_error_string, AffineTransform, GraphResult, MapRecord,
};
use crate::plan::{normalize_poi_coords_to_uv, VlmPoi};
use relate::{Connection, Database, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static SPLIT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshedPoiRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub name_en: Option<String>,
    pub category: String,
    pub lat: f64,
    pub lon: f64,
    pub px_x: Option<f64>,
    pub px_y: Option<f64>,
    pub snapped: bool,
    pub snapped_junction_id: Option<String>,
    pub snap_dist_m: Option<f64>,
    pub goal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSnappedPoiRecord {
    pub poi_id: String,
    pub poi_name: String,
    pub junction_id: String,
    pub dist_m: f64,
    pub split_created: bool,
}

/// A POI left unconnected because no road edge lies within the snap threshold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnsnappedPoiRecord {
    pub poi_id: String,
    pub poi_name: String,
    /// Distance to the nearest road edge, when any edge exists.
    pub nearest_edge_m: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PoiSnapSummary {
    pub snapped_pois: Vec<AutoSnappedPoiRecord>,
    pub unsnapped_pois: Vec<UnsnappedPoiRecord>,
    pub splits_created: usize,
}

/// Default reach (meters) for snapping a manually created POI onto a road edge.
pub const DEFAULT_MANUAL_POI_SNAP_METERS: f64 = 80.0;
/// A manual POI joins the major road network instead of a nearer minor fragment only
/// when the major edge is at most this much farther away.
const MANUAL_MAJOR_COMPONENT_SLACK_METERS: f64 = 15.0;

/// How pending POIs choose the edge they are split onto.
#[derive(Debug, Clone, Copy)]
pub(super) struct PoiSnapPolicy {
    /// POIs farther than this from every edge stay unsnapped (`None` = unlimited).
    pub max_snap_meters: Option<f64>,
    /// Prefer a major-component edge only while it is within this distance of the
    /// nearest edge (`None` = always prefer major components within `max_snap_meters`).
    pub major_component_slack_meters: Option<f64>,
}

impl PoiSnapPolicy {
    /// Policy for POIs created by hand: nearest road within `snap_threshold_meters`.
    pub fn manual(snap_threshold_meters: f64) -> Self {
        Self {
            max_snap_meters: Some(snap_threshold_meters),
            major_component_slack_meters: Some(MANUAL_MAJOR_COMPONENT_SLACK_METERS),
        }
    }

    /// Policy for VLM-extracted POIs, whose coordinates are approximate: favor the main network.
    pub fn vlm(max_snap_meters: Option<f64>) -> Self {
        Self {
            max_snap_meters,
            major_component_slack_meters: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoiRefreshResult {
    pub pois: Vec<RefreshedPoiRecord>,
    pub snapped_poi_count: usize,
    pub splits_created: usize,
}

#[derive(Clone, Debug)]
struct VertexInfo {
    internal_id: i64,
    id: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Clone, Debug)]
struct RawEdgeRow {
    rel_internal_id: i64,
    edge_id: String,
    edge_type: String,
    from_internal_id: i64,
    to_internal_id: i64,
    polyline_gps: Vec<[f64; 2]>,
    kind: String,
    difficulty: String,
    is_step_free: bool,
    source: String,
    color: Option<String>,
    is_bridged: bool,
    confidence: f64,
    is_bidirectional: bool,
}

#[derive(Clone, Debug)]
struct LogicalEdge {
    base_id: String,
    edge_type: String,
    from_internal_id: i64,
    to_internal_id: i64,
    polyline_gps: Vec<[f64; 2]>,
    kind: String,
    difficulty: String,
    is_step_free: bool,
    source: String,
    color: Option<String>,
    is_bridged: bool,
    confidence: f64,
    is_bidirectional: bool,
    rel_internal_ids: Vec<i64>,
}

#[derive(Clone, Debug)]
struct PendingPoi {
    internal_id: i64,
    id: String,
    name: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Clone, Debug)]
struct PendingEdgeSplit {
    poi_index: usize,
    arc_length_meters: f64,
    segment_index: usize,
    projected_lat: f64,
    projected_lon: f64,
    connector_edge_type: String,
}

#[derive(Clone, Debug)]
struct DirectSnapAssignment {
    poi_index: usize,
    vertex_internal_id: i64,
    vertex_id: String,
    distance_meters: f64,
    split_created: bool,
    connector_edge_type: String,
}

#[derive(Clone, Debug)]
struct PolylineProjection {
    projected_lat: f64,
    projected_lon: f64,
    distance_meters: f64,
    segment_index: usize,
    arc_length_meters: f64,
}

/// Detect whether a Cypher query invokes `CALL trailgraph.refresh_pois(...)`.
pub fn is_refresh_pois_procedure_call(cypher: &str) -> bool {
    let stripped = strip_cypher_comments(cypher);
    let compact = stripped.trim().trim_end_matches(';').trim();
    let lower = compact.to_ascii_lowercase();
    let Some(after_call) = lower.strip_prefix("call") else {
        return false;
    };
    if !after_call.starts_with(char::is_whitespace) {
        return false;
    }
    let after_name = after_call.trim_start();
    let Some(after_proc) = after_name.strip_prefix("trailgraph.refresh_pois") else {
        return false;
    };
    after_proc.trim_start().starts_with('(')
}

/// Detect whether a Cypher query contains write clauses outside string literals and comments.
pub fn is_mutating_cypher(cypher: &str) -> bool {
    let cleaned = strip_cypher_comments(cypher);
    let mut current_word = String::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut in_backtick = false;
    let mut escape_next = false;

    for character in cleaned.chars() {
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
        if in_backtick {
            if character == '`' {
                in_backtick = false;
            }
            continue;
        }
        match character {
            '\'' => {
                if matches_mutating_keyword(&current_word) {
                    return true;
                }
                current_word.clear();
                in_single_quote = true;
            }
            '"' => {
                if matches_mutating_keyword(&current_word) {
                    return true;
                }
                current_word.clear();
                in_double_quote = true;
            }
            '`' => {
                if matches_mutating_keyword(&current_word) {
                    return true;
                }
                current_word.clear();
                in_backtick = true;
            }
            ch if ch.is_ascii_alphanumeric() || ch == '_' => current_word.push(ch),
            _ => {
                if matches_mutating_keyword(&current_word) {
                    return true;
                }
                current_word.clear();
            }
        }
    }
    matches_mutating_keyword(&current_word)
}

fn matches_mutating_keyword(word: &str) -> bool {
    matches!(
        word.to_ascii_uppercase().as_str(),
        "CREATE" | "MERGE" | "SET" | "DELETE" | "REMOVE"
    )
}

pub(super) fn strip_cypher_comments(cypher: &str) -> String {
    let mut output = String::with_capacity(cypher.len());
    let chars: Vec<char> = cypher.chars().collect();
    let mut cursor = 0usize;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escape_next = false;

    while cursor < chars.len() {
        let current = chars[cursor];
        if escape_next {
            output.push(current);
            escape_next = false;
            cursor += 1;
            continue;
        }
        if in_single_quote {
            output.push(current);
            if current == '\\' {
                escape_next = true;
            } else if current == '\'' {
                in_single_quote = false;
            }
            cursor += 1;
            continue;
        }
        if in_double_quote {
            output.push(current);
            if current == '\\' {
                escape_next = true;
            } else if current == '"' {
                in_double_quote = false;
            }
            cursor += 1;
            continue;
        }
        if current == '/' && cursor + 1 < chars.len() && chars[cursor + 1] == '/' {
            cursor += 2;
            while cursor < chars.len() && chars[cursor] != '\n' {
                cursor += 1;
            }
            output.push(' ');
            continue;
        }
        if current == '/' && cursor + 1 < chars.len() && chars[cursor + 1] == '*' {
            cursor += 2;
            while cursor + 1 < chars.len() && !(chars[cursor] == '*' && chars[cursor + 1] == '/') {
                cursor += 1;
            }
            cursor = (cursor + 2).min(chars.len());
            output.push(' ');
            continue;
        }
        if current == '\'' {
            in_single_quote = true;
        } else if current == '"' {
            in_double_quote = true;
        }
        output.push(current);
        cursor += 1;
    }
    output
}

fn sanitize_relationship_type(raw_type: &str) -> String {
    let sanitized: String = raw_type
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    if sanitized.is_empty() {
        "PATH_TO".to_string()
    } else {
        sanitized
    }
}

fn project_point_onto_gps_polyline(
    point_lat: f64,
    point_lon: f64,
    polyline: &[[f64; 2]],
) -> Option<PolylineProjection> {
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

    let mut best_distance_sq = f64::INFINITY;
    let mut best_lat = polyline[0][0];
    let mut best_lon = polyline[0][1];
    let mut best_segment_index = 0usize;
    let mut best_arc_length_meters = 0.0_f64;
    let mut accumulated_arc_meters = 0.0_f64;

    for (segment_index, segment) in polyline.windows(2).enumerate() {
        let start_pt = segment[0];
        let end_pt = segment[1];
        let (start_east, start_north) = to_local_meters(start_pt[0], start_pt[1]);
        let (end_east, end_north) = to_local_meters(end_pt[0], end_pt[1]);
        let delta_east = end_east - start_east;
        let delta_north = end_north - start_north;
        let length_sq = delta_east * delta_east + delta_north * delta_north;
        let segment_meters = haversine((start_pt[0], start_pt[1]), (end_pt[0], end_pt[1]));
        let fraction = if length_sq < 1e-12 {
            0.0
        } else {
            (-(start_east * delta_east + start_north * delta_north) / length_sq).clamp(0.0, 1.0)
        };
        let proj_east = start_east + fraction * delta_east;
        let proj_north = start_north + fraction * delta_north;
        let distance_sq = proj_east * proj_east + proj_north * proj_north;
        if distance_sq < best_distance_sq {
            best_distance_sq = distance_sq;
            best_lat = start_pt[0] + fraction * (end_pt[0] - start_pt[0]);
            best_lon = start_pt[1] + fraction * (end_pt[1] - start_pt[1]);
            best_segment_index = segment_index;
            best_arc_length_meters = accumulated_arc_meters + fraction * segment_meters;
        }
        accumulated_arc_meters += segment_meters;
    }

    let distance_meters = haversine((point_lat, point_lon), (best_lat, best_lon));
    Some(PolylineProjection {
        projected_lat: best_lat,
        projected_lon: best_lon,
        distance_meters,
        segment_index: best_segment_index,
        arc_length_meters: best_arc_length_meters,
    })
}

fn polyline_distance_meters(polyline: &[[f64; 2]]) -> f64 {
    polyline
        .windows(2)
        .map(|pair| haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1])))
        .sum()
}

fn push_distinct_gps_point(points: &mut Vec<[f64; 2]>, candidate: [f64; 2]) {
    let should_push = points.last().is_none_or(|last| {
        haversine((last[0], last[1]), (candidate[0], candidate[1])) > 0.05
    });
    if should_push {
        points.push(candidate);
    }
}

fn polylines_match_reversed(forward: &[[f64; 2]], candidate: &[[f64; 2]]) -> bool {
    if forward.len() != candidate.len() {
        return false;
    }
    forward.iter().zip(candidate.iter().rev()).all(|(left, right)| {
        haversine((left[0], left[1]), (right[0], right[1])) <= 2.5
    })
}

fn group_logical_edges(raw_edges: Vec<RawEdgeRow>) -> Vec<LogicalEdge> {
    let mut consumed = vec![false; raw_edges.len()];
    let mut logical_edges = Vec::with_capacity(raw_edges.len());

    for index in 0..raw_edges.len() {
        if consumed[index] {
            continue;
        }
        consumed[index] = true;
        let primary = &raw_edges[index];
        let mut partner_index: Option<usize> = None;

        if primary.is_bidirectional {
            let expected_partner_id = if primary.edge_id.ends_with("-rev") {
                primary.edge_id.strip_suffix("-rev").map(str::to_string)
            } else if !primary.edge_id.is_empty() {
                Some(format!("{}-rev", primary.edge_id))
            } else {
                None
            };

            if let Some(partner_id) = expected_partner_id.as_deref() {
                partner_index = (0..raw_edges.len()).find(|candidate_idx| {
                    !consumed[*candidate_idx] && raw_edges[*candidate_idx].edge_id == partner_id
                });
            }
            if partner_index.is_none() {
                partner_index = (0..raw_edges.len()).find(|candidate_idx| {
                    if consumed[*candidate_idx] {
                        return false;
                    }
                    let candidate = &raw_edges[*candidate_idx];
                    candidate.is_bidirectional
                        && candidate.from_internal_id == primary.to_internal_id
                        && candidate.to_internal_id == primary.from_internal_id
                        && candidate.edge_type == primary.edge_type
                        && candidate.difficulty == primary.difficulty
                        && candidate.is_step_free == primary.is_step_free
                        && polylines_match_reversed(&primary.polyline_gps, &candidate.polyline_gps)
                });
            }
        }

        let canonical = if let Some(partner_idx) = partner_index {
            consumed[partner_idx] = true;
            let partner = &raw_edges[partner_idx];
            if primary.edge_id.ends_with("-rev") && !partner.edge_id.ends_with("-rev") {
                (partner, vec![partner.rel_internal_id, primary.rel_internal_id])
            } else {
                (primary, vec![primary.rel_internal_id, partner.rel_internal_id])
            }
        } else {
            (primary, vec![primary.rel_internal_id])
        };

        let edge_ref = canonical.0;
        let base_id = if edge_ref.edge_id.is_empty() {
            format!("edge-{}", edge_ref.rel_internal_id)
        } else {
            edge_ref.edge_id.trim_end_matches("-rev").to_string()
        };

        logical_edges.push(LogicalEdge {
            base_id,
            edge_type: sanitize_relationship_type(&edge_ref.edge_type),
            from_internal_id: edge_ref.from_internal_id,
            to_internal_id: edge_ref.to_internal_id,
            polyline_gps: edge_ref.polyline_gps.clone(),
            kind: edge_ref.kind.clone(),
            difficulty: edge_ref.difficulty.clone(),
            is_step_free: edge_ref.is_step_free,
            source: edge_ref.source.clone(),
            color: edge_ref.color.clone(),
            is_bridged: edge_ref.is_bridged,
            confidence: edge_ref.confidence,
            is_bidirectional: edge_ref.is_bidirectional,
            rel_internal_ids: canonical.1,
        });
    }

    logical_edges
}

fn create_relationship_segment(
    connection: &mut Connection,
    map_id: &str,
    edge: &LogicalEdge,
    edge_id: &str,
    from_internal_id: i64,
    to_internal_id: i64,
    polyline_gps: &[[f64; 2]],
) -> GraphResult<()> {
    let interior = if polyline_gps.len() > 2 {
        &polyline_gps[1..polyline_gps.len() - 1]
    } else {
        &[]
    };
    let mid_forward: Vec<Value> = interior
        .iter()
        .flat_map(|&[latitude, longitude]| [Value::Float(latitude), Value::Float(longitude)])
        .collect();
    let distance_meters = polyline_distance_meters(polyline_gps);
    let color_value = edge
        .color
        .as_deref()
        .map(str_param)
        .unwrap_or(Value::Null);

    let forward_cypher = format!(
        "MATCH (from_node), (to_node) WHERE id(from_node) = $from_internal_id AND id(to_node) = $to_internal_id \
         CREATE (from_node)-[:{} {{id: $id, mid: $mid, dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: $kind, path_type: $path_type, grade: $difficulty, line_style: $line_style, extraction: $extraction, difficulty: $difficulty, step_free: $step_free, source: $source, scn: $scn, map_id: $scn, color: $color, bridged: $bridged, confidence: $confidence, bidirectional: $bidirectional}}]->(to_node)",
        edge.edge_type
    );
    let mut params = BTreeMap::new();
    params.insert("from_internal_id".into(), Value::Int(from_internal_id));
    params.insert("to_internal_id".into(), Value::Int(to_internal_id));
    params.insert("id".into(), str_param(edge_id));
    params.insert("mid".into(), Value::List(Arc::new(mid_forward)));
    params.insert("dist_m".into(), Value::Float(distance_meters));
    params.insert("kind".into(), str_param(&edge.kind));
    params.insert(
        "path_type".into(),
        str_param(super::proximity::path_type_for(&edge.edge_type, &edge.kind)),
    );
    params.insert("line_style".into(), str_param(super::proximity::line_style_for(&edge.kind)));
    params.insert(
        "extraction".into(),
        str_param(if edge.is_bridged { "bridged" } else { "traced" }),
    );
    params.insert("difficulty".into(), str_param(&edge.difficulty));
    params.insert("step_free".into(), Value::Bool(edge.is_step_free));
    params.insert("source".into(), str_param(&edge.source));
    params.insert("scn".into(), str_param(map_id));
    params.insert("color".into(), color_value);
    params.insert("bridged".into(), Value::Bool(edge.is_bridged));
    params.insert("confidence".into(), Value::Float(edge.confidence));
    params.insert("bidirectional".into(), Value::Bool(edge.is_bidirectional));

    connection
        .query_with_params(&forward_cypher, params.clone())
        .map_err(to_error_string)?;

    if edge.is_bidirectional {
        let mid_reverse: Vec<Value> = interior
            .iter()
            .rev()
            .flat_map(|&[latitude, longitude]| [Value::Float(latitude), Value::Float(longitude)])
            .collect();
        let reverse_cypher = format!(
            "MATCH (from_node), (to_node) WHERE id(from_node) = $from_internal_id AND id(to_node) = $to_internal_id \
             CREATE (to_node)-[:{} {{id: $rev_id, mid: $mid, dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: $kind, path_type: $path_type, grade: $difficulty, line_style: $line_style, extraction: $extraction, difficulty: $difficulty, step_free: $step_free, source: $source, scn: $scn, map_id: $scn, color: $color, bridged: $bridged, confidence: $confidence, bidirectional: true}}]->(from_node)",
            edge.edge_type
        );
        params.insert("rev_id".into(), str_param(&format!("{edge_id}-rev")));
        params.insert("mid".into(), Value::List(Arc::new(mid_reverse)));
        connection
            .query_with_params(&reverse_cypher, params)
            .map_err(to_error_string)?;
    }

    Ok(())
}

/// Snap any unsnapped `:POI` nodes belonging to `map_id` (or newly created without `scn`/`map_id`)
/// onto the nearest routable edge or junction, splitting edges as needed so POIs are immediately routable.
pub(super) fn snap_unsnapped_pois_in_connection(
    connection: &mut Connection,
    map_id: &str,
    transform: Option<&AffineTransform>,
    snap_policy: PoiSnapPolicy,
    source: &str,
) -> GraphResult<PoiSnapSummary> {
    let max_snap_meters = snap_policy.max_snap_meters;
    let mut map_params = BTreeMap::new();
    map_params.insert("scn".into(), str_param(map_id));

    let poi_rows = query_to_row_maps(
        connection,
        "MATCH (p:POI) \
         WHERE p.scn = $scn OR p.map_id = $scn OR (p.scn IS NULL AND p.map_id IS NULL) \
         OPTIONAL MATCH (p)-[:SNAPPED_TO]->(j) \
         RETURN id(p) AS internal_id, p.id AS id, p.name AS name, p.category AS category, \
                p.kind AS kind, p.lat AS lat, p.lon AS lon, p.px_x AS px_x, p.px_y AS px_y, \
                p.scn AS scn, p.map_id AS map_id, p.goal AS goal, j.id AS snapped_junction_id",
        &map_params,
    )?;

    let mut snapped_internal_ids = std::collections::HashSet::new();
    let mut candidate_rows_by_id: BTreeMap<i64, HashMap<String, Value>> = BTreeMap::new();
    for row in poi_rows {
        let Some(internal_id) = row_i64(&row, "internal_id") else {
            continue;
        };
        if row_string(&row, "snapped_junction_id").is_some() {
            snapped_internal_ids.insert(internal_id);
        }
        candidate_rows_by_id.entry(internal_id).or_insert(row);
    }

    let mut pending_pois = Vec::new();
    for (internal_id, row) in candidate_rows_by_id {
        if snapped_internal_ids.contains(&internal_id) {
            continue;
        }
        let Some(latitude) = row_f64(&row, "lat") else {
            continue;
        };
        let Some(longitude) = row_f64(&row, "lon") else {
            continue;
        };
        if !latitude.is_finite() || !longitude.is_finite() {
            continue;
        }
        let poi_id = row_string(&row, "id")
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| format!("{map_id}-poi-manual-{internal_id}"));
        let poi_name = row_string(&row, "name")
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| poi_id.clone());
        let poi_category = row_string(&row, "category")
            .or_else(|| row_string(&row, "kind"))
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| "pin".to_string());
        let is_goal = row_bool(&row, "goal").unwrap_or(false);

        let (px_x, px_y) = match (row_f64(&row, "px_x"), row_f64(&row, "px_y"), transform) {
            (Some(pixel_x), Some(pixel_y), _) => (Some(pixel_x), Some(pixel_y)),
            (_, _, Some(active_transform)) => {
                let (pixel_x, pixel_y) = active_transform.inverse((latitude, longitude));
                (Some(pixel_x), Some(pixel_y))
            }
            _ => (None, None),
        };

        let mut normalize_params = BTreeMap::new();
        normalize_params.insert("internal_id".into(), Value::Int(internal_id));
        normalize_params.insert("id".into(), str_param(&poi_id));
        normalize_params.insert("name".into(), str_param(&poi_name));
        normalize_params.insert("category".into(), str_param(&poi_category));
        normalize_params.insert("scn".into(), str_param(map_id));
        normalize_params.insert("goal".into(), Value::Bool(is_goal));
        normalize_params.insert("px_x".into(), px_x.map(Value::Float).unwrap_or(Value::Null));
        normalize_params.insert("px_y".into(), px_y.map(Value::Float).unwrap_or(Value::Null));

        connection
            .query_with_params(
                "MATCH (p:POI) WHERE id(p) = $internal_id \
                 SET p.id = $id, p.name = $name, p.category = $category, p.kind = $category, \
                     p.scn = $scn, p.map_id = $scn, p.hidden = false, p.goal = $goal, \
                     p.px_x = $px_x, p.px_y = $px_y",
                normalize_params,
            )
            .map_err(to_error_string)?;

        pending_pois.push(PendingPoi {
            internal_id,
            id: poi_id,
            name: poi_name,
            latitude,
            longitude,
        });
    }

    if pending_pois.is_empty() {
        return Ok(PoiSnapSummary::default());
    }

    let vertex_rows = query_to_row_maps(
        connection,
        "MATCH (vertex) \
         WHERE (vertex.scn = $scn OR vertex.map_id = $scn) \
           AND NOT vertex:MapRecord AND NOT vertex:POI \
         RETURN id(vertex) AS internal_id, vertex.id AS id, vertex.lat AS lat, vertex.lon AS lon",
        &map_params,
    )?;

    let mut vertices_by_internal_id: HashMap<i64, VertexInfo> = HashMap::new();
    for row in vertex_rows {
        let Some(internal_id) = row_i64(&row, "internal_id") else {
            continue;
        };
        let Some(latitude) = row_f64(&row, "lat") else {
            continue;
        };
        let Some(longitude) = row_f64(&row, "lon") else {
            continue;
        };
        let id = row_string(&row, "id")
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| format!("{map_id}-j_{internal_id}"));
        vertices_by_internal_id.insert(
            internal_id,
            VertexInfo {
                internal_id,
                id,
                latitude,
                longitude,
            },
        );
    }

    if vertices_by_internal_id.is_empty() {
        return Ok(PoiSnapSummary::default());
    }

    let raw_edge_rows = query_to_row_maps(
        connection,
        "MATCH (from_node)-[rel]->(to_node) \
         WHERE (from_node.scn = $scn OR from_node.map_id = $scn) \
           AND (to_node.scn = $scn OR to_node.map_id = $scn) \
           AND NOT from_node:MapRecord AND NOT to_node:MapRecord \
           AND NOT from_node:POI AND NOT to_node:POI \
           AND type(rel) <> 'SNAPPED_TO' \
           AND coalesce(rel.kind, '') <> 'poi_snap' \
         RETURN id(rel) AS rel_internal_id, rel.id AS edge_id, type(rel) AS edge_type, \
                id(from_node) AS from_internal_id, id(to_node) AS to_internal_id, \
                from_node.id AS from_id, to_node.id AS to_id, \
                from_node.lat AS from_lat, from_node.lon AS from_lon, \
                to_node.lat AS to_lat, to_node.lon AS to_lon, \
                rel.mid AS mid, rel.kind AS kind, rel.difficulty AS difficulty, \
                rel.step_free AS step_free, rel.source AS source, rel.color AS color, \
                rel.bridged AS bridged, rel.confidence AS confidence, rel.bidirectional AS bidirectional",
        &map_params,
    )?;

    let mut raw_edges = Vec::with_capacity(raw_edge_rows.len());
    for row in raw_edge_rows {
        let Some(rel_internal_id) = row_i64(&row, "rel_internal_id") else {
            continue;
        };
        let Some(from_internal_id) = row_i64(&row, "from_internal_id") else {
            continue;
        };
        let Some(to_internal_id) = row_i64(&row, "to_internal_id") else {
            continue;
        };
        let Some(from_lat) = row_f64(&row, "from_lat") else {
            continue;
        };
        let Some(from_lon) = row_f64(&row, "from_lon") else {
            continue;
        };
        let Some(to_lat) = row_f64(&row, "to_lat") else {
            continue;
        };
        let Some(to_lon) = row_f64(&row, "to_lon") else {
            continue;
        };
        let mut polyline_gps = Vec::new();
        polyline_gps.push([from_lat, from_lon]);
        polyline_gps.extend(decode_midpoint_list(row.get("mid")));
        polyline_gps.push([to_lat, to_lon]);

        let edge_type = row_string(&row, "edge_type").unwrap_or_else(|| "PATH_TO".to_string());
        if !super::proximity::is_traversable_relationship(&edge_type) {
            continue;
        }
        raw_edges.push(RawEdgeRow {
            rel_internal_id,
            edge_id: row_string(&row, "edge_id").unwrap_or_default(),
            is_bidirectional: row_bool(&row, "bidirectional")
                .unwrap_or(edge_type != "LIFT_TO"),
            edge_type,
            from_internal_id,
            to_internal_id,
            polyline_gps,
            kind: row_string(&row, "kind").unwrap_or_else(|| "road".to_string()),
            difficulty: row_string(&row, "difficulty").unwrap_or_else(|| "easy".to_string()),
            is_step_free: row_bool(&row, "step_free").unwrap_or(true),
            source: row_string(&row, "source").unwrap_or_else(|| source.to_string()),
            color: row_string(&row, "color"),
            is_bridged: row_bool(&row, "bridged").unwrap_or(false),
            confidence: row_f64(&row, "confidence").unwrap_or(1.0),
        });
    }

    let logical_edges = group_logical_edges(raw_edges);
    let meters_per_pixel = transform
        .map(|active_transform| active_transform.meters_per_pixel())
        .filter(|value| value.is_finite() && *value > 0.0);
    let existing_junction_snap_m = meters_per_pixel
        .map(|mpp| (6.0 * mpp).clamp(2.0, 15.0))
        .unwrap_or(5.0);
    let merge_split_tolerance_m = meters_per_pixel
        .map(|mpp| (2.5 * mpp).clamp(1.0, 8.0))
        .unwrap_or(2.0);

    // Compute connected components across logical edges so POIs prefer major road networks.
    let mut uf_parent: HashMap<i64, i64> = vertices_by_internal_id
        .keys()
        .map(|&internal_id| (internal_id, internal_id))
        .collect();
    fn find_internal_root(parents: &mut HashMap<i64, i64>, mut node_id: i64) -> i64 {
        loop {
            let parent = parents.get(&node_id).copied().unwrap_or(node_id);
            if parent == node_id {
                return node_id;
            }
            let grandparent = parents.get(&parent).copied().unwrap_or(parent);
            parents.insert(node_id, grandparent);
            node_id = parent;
        }
    }
    for edge in &logical_edges {
        let root_a = find_internal_root(&mut uf_parent, edge.from_internal_id);
        let root_b = find_internal_root(&mut uf_parent, edge.to_internal_id);
        if root_a != root_b {
            uf_parent.insert(root_b, root_a);
        }
    }
    let mut component_edge_counts: HashMap<i64, usize> = HashMap::new();
    let mut component_total_meters: HashMap<i64, f64> = HashMap::new();
    let mut edge_component_roots: Vec<i64> = Vec::with_capacity(logical_edges.len());
    for edge in &logical_edges {
        let root = find_internal_root(&mut uf_parent, edge.from_internal_id);
        edge_component_roots.push(root);
        *component_edge_counts.entry(root).or_insert(0) += 1;
        *component_total_meters.entry(root).or_insert(0.0) +=
            polyline_distance_meters(&edge.polyline_gps);
    }
    let max_component_meters = component_total_meters
        .values()
        .copied()
        .fold(0.0_f64, f64::max);
    let edge_in_major_component: Vec<bool> = edge_component_roots
        .iter()
        .map(|root| {
            let count = component_edge_counts.get(root).copied().unwrap_or(0);
            let total_meters = component_total_meters.get(root).copied().unwrap_or(0.0);
            (max_component_meters > 0.0 && (total_meters - max_component_meters).abs() < 1e-6)
                || count >= 3
                || (max_component_meters > 0.0 && total_meters >= 0.12 * max_component_meters)
        })
        .collect();

    let mut splits_by_edge: HashMap<usize, Vec<PendingEdgeSplit>> = HashMap::new();
    let mut assignments: Vec<DirectSnapAssignment> = Vec::new();
    let mut unsnapped_internal_ids: Vec<i64> = Vec::new();
    let mut unsnapped_pois: Vec<UnsnappedPoiRecord> = Vec::new();

    for (poi_index, poi) in pending_pois.iter().enumerate() {
        if logical_edges.is_empty() {
            let Some(nearest_vertex) = vertices_by_internal_id.values().min_by(|left, right| {
                let left_dist = haversine((poi.latitude, poi.longitude), (left.latitude, left.longitude));
                let right_dist =
                    haversine((poi.latitude, poi.longitude), (right.latitude, right.longitude));
                left_dist.total_cmp(&right_dist)
            }) else {
                unsnapped_internal_ids.push(poi.internal_id);
                unsnapped_pois.push(UnsnappedPoiRecord {
                    poi_id: poi.id.clone(),
                    poi_name: poi.name.clone(),
                    nearest_edge_m: None,
                });
                continue;
            };
            let distance_meters = haversine(
                (poi.latitude, poi.longitude),
                (nearest_vertex.latitude, nearest_vertex.longitude),
            );
            if max_snap_meters.is_some_and(|limit| distance_meters > limit) {
                unsnapped_internal_ids.push(poi.internal_id);
                unsnapped_pois.push(UnsnappedPoiRecord {
                    poi_id: poi.id.clone(),
                    poi_name: poi.name.clone(),
                    nearest_edge_m: Some(distance_meters),
                });
                continue;
            }
            assignments.push(DirectSnapAssignment {
                poi_index,
                vertex_internal_id: nearest_vertex.internal_id,
                vertex_id: nearest_vertex.id.clone(),
                distance_meters,
                split_created: false,
                connector_edge_type: "PATH_TO".to_string(),
            });
            continue;
        }

        let mut best_major_match: Option<(usize, PolylineProjection)> = None;
        let mut best_any_match: Option<(usize, PolylineProjection)> = None;
        for (edge_index, edge) in logical_edges.iter().enumerate() {
            let Some(projection) =
                project_point_onto_gps_polyline(poi.latitude, poi.longitude, &edge.polyline_gps)
            else {
                continue;
            };
            if edge_in_major_component[edge_index]
                && best_major_match
                    .as_ref()
                    .is_none_or(|(_, best)| projection.distance_meters < best.distance_meters)
            {
                best_major_match = Some((edge_index, projection.clone()));
            }
            if best_any_match
                .as_ref()
                .is_none_or(|(_, best)| projection.distance_meters < best.distance_meters)
            {
                best_any_match = Some((edge_index, projection));
            }
        }

        let nearest_edge_meters = best_any_match
            .as_ref()
            .map(|(_, projection)| projection.distance_meters);
        let chosen_match = match (best_major_match, best_any_match) {
            (Some((major_idx, major_proj)), _)
                if max_snap_meters.is_none_or(|limit| major_proj.distance_meters <= limit)
                    && snap_policy.major_component_slack_meters.is_none_or(|slack| {
                        nearest_edge_meters
                            .is_none_or(|nearest| major_proj.distance_meters <= nearest + slack)
                    }) =>
            {
                Some((major_idx, major_proj))
            }
            (_, Some((any_idx, any_proj))) => Some((any_idx, any_proj)),
            _ => None,
        };

        let Some((best_edge_index, best_projection)) = chosen_match
            .filter(|(_, projection)| {
                max_snap_meters.is_none_or(|limit| projection.distance_meters <= limit)
            })
        else {
            unsnapped_internal_ids.push(poi.internal_id);
            unsnapped_pois.push(UnsnappedPoiRecord {
                poi_id: poi.id.clone(),
                poi_name: poi.name.clone(),
                nearest_edge_m: nearest_edge_meters.map(|meters| (meters * 100.0).round() / 100.0),
            });
            continue;
        };

        let target_edge = &logical_edges[best_edge_index];
        let connector_edge_type = if target_edge.edge_type == "PATH" {
            "PATH".to_string()
        } else {
            "PATH_TO".to_string()
        };
        let start_vertex = vertices_by_internal_id.get(&target_edge.from_internal_id);
        let end_vertex = vertices_by_internal_id.get(&target_edge.to_internal_id);
        let dist_to_start = start_vertex
            .map(|vertex| {
                haversine(
                    (best_projection.projected_lat, best_projection.projected_lon),
                    (vertex.latitude, vertex.longitude),
                )
            })
            .unwrap_or(f64::INFINITY);
        let dist_to_end = end_vertex
            .map(|vertex| {
                haversine(
                    (best_projection.projected_lat, best_projection.projected_lon),
                    (vertex.latitude, vertex.longitude),
                )
            })
            .unwrap_or(f64::INFINITY);

        if dist_to_start <= existing_junction_snap_m && dist_to_start <= dist_to_end {
            if let Some(vertex) = start_vertex {
                assignments.push(DirectSnapAssignment {
                    poi_index,
                    vertex_internal_id: vertex.internal_id,
                    vertex_id: vertex.id.clone(),
                    distance_meters: haversine(
                        (poi.latitude, poi.longitude),
                        (vertex.latitude, vertex.longitude),
                    ),
                    split_created: false,
                    connector_edge_type,
                });
                continue;
            }
        }
        if dist_to_end <= existing_junction_snap_m {
            if let Some(vertex) = end_vertex {
                assignments.push(DirectSnapAssignment {
                    poi_index,
                    vertex_internal_id: vertex.internal_id,
                    vertex_id: vertex.id.clone(),
                    distance_meters: haversine(
                        (poi.latitude, poi.longitude),
                        (vertex.latitude, vertex.longitude),
                    ),
                    split_created: false,
                    connector_edge_type,
                });
                continue;
            }
        }

        splits_by_edge
            .entry(best_edge_index)
            .or_default()
            .push(PendingEdgeSplit {
                poi_index,
                arc_length_meters: best_projection.arc_length_meters,
                segment_index: best_projection.segment_index,
                projected_lat: best_projection.projected_lat,
                projected_lon: best_projection.projected_lon,
                connector_edge_type,
            });
    }

    for poi_internal_id in unsnapped_internal_ids {
        let mut params = BTreeMap::new();
        params.insert("internal_id".into(), Value::Int(poi_internal_id));
        connection
            .query_with_params(
                "MATCH (p:POI) WHERE id(p) = $internal_id SET p.snapped = false",
                params,
            )
            .map_err(to_error_string)?;
    }

    let mut splits_created = 0usize;
    let split_batch_seq = SPLIT_SEQUENCE.fetch_add(1, Ordering::Relaxed);

    for (edge_index, mut edge_splits) in splits_by_edge {
        let edge = &logical_edges[edge_index];
        edge_splits.sort_by(|left, right| left.arc_length_meters.total_cmp(&right.arc_length_meters));

        struct ResolvedSplit {
            internal_id: i64,
            junction_id: String,
            latitude: f64,
            longitude: f64,
            segment_index: usize,
        }

        let mut resolved_splits: Vec<ResolvedSplit> = Vec::new();
        let mut last_arc_meters = f64::NEG_INFINITY;

        for split in edge_splits {
            let coalesce_with_previous = !resolved_splits.is_empty()
                && (split.arc_length_meters - last_arc_meters) <= merge_split_tolerance_m;
            let (junction_internal_id, junction_id, split_lat, split_lon) =
                if coalesce_with_previous {
                    let previous = resolved_splits.last().unwrap();
                    (
                        previous.internal_id,
                        previous.junction_id.clone(),
                        previous.latitude,
                        previous.longitude,
                    )
                } else {
                    let split_id = format!(
                        "{map_id}-j_split_{split_batch_seq}_{edge_index}_{}",
                        resolved_splits.len()
                    );
                    let (px_x, px_y) = transform
                        .map(|active_transform| {
                            let (pixel_x, pixel_y) = active_transform
                                .inverse((split.projected_lat, split.projected_lon));
                            (Value::Float(pixel_x), Value::Float(pixel_y))
                        })
                        .unwrap_or((Value::Null, Value::Null));

                    let mut junction_params = BTreeMap::new();
                    junction_params.insert("id".into(), str_param(&split_id));
                    junction_params.insert("lat".into(), Value::Float(split.projected_lat));
                    junction_params.insert("lon".into(), Value::Float(split.projected_lon));
                    junction_params.insert("px_x".into(), px_x);
                    junction_params.insert("px_y".into(), px_y);
                    junction_params.insert("scn".into(), str_param(map_id));

                    let created_rows = query_to_row_maps(
                        connection,
                        "CREATE (j:Junction {id: $id, name: $id, kind: 'junction', lat: $lat, lon: $lon, px_x: $px_x, px_y: $px_y, split: true, scn: $scn, map_id: $scn, hidden: true, goal: false}) \
                         RETURN id(j) AS internal_id",
                        &junction_params,
                    )?;
                    let created_internal_id = created_rows
                        .first()
                        .and_then(|row| row_i64(row, "internal_id"))
                        .ok_or_else(|| "failed to read created split junction internal id".to_string())?;

                    splits_created += 1;
                    resolved_splits.push(ResolvedSplit {
                        internal_id: created_internal_id,
                        junction_id: split_id.clone(),
                        latitude: split.projected_lat,
                        longitude: split.projected_lon,
                        segment_index: split.segment_index,
                    });
                    last_arc_meters = split.arc_length_meters;
                    (
                        created_internal_id,
                        split_id,
                        split.projected_lat,
                        split.projected_lon,
                    )
                };

            let poi = &pending_pois[split.poi_index];
            assignments.push(DirectSnapAssignment {
                poi_index: split.poi_index,
                vertex_internal_id: junction_internal_id,
                vertex_id: junction_id,
                distance_meters: haversine((poi.latitude, poi.longitude), (split_lat, split_lon)),
                split_created: true,
                connector_edge_type: split.connector_edge_type,
            });
        }

        for rel_internal_id in &edge.rel_internal_ids {
            let mut delete_params = BTreeMap::new();
            delete_params.insert("rel_internal_id".into(), Value::Int(*rel_internal_id));
            connection
                .query_with_params(
                    "MATCH ()-[rel]->() WHERE id(rel) = $rel_internal_id DELETE rel",
                    delete_params,
                )
                .map_err(to_error_string)?;
        }

        let base_polyline = &edge.polyline_gps;
        let mut current_from_internal_id = edge.from_internal_id;
        let mut current_points = vec![base_polyline[0]];
        let mut next_segment_cursor = 0usize;

        for (piece_index, resolved_split) in resolved_splits.iter().enumerate() {
            for segment_idx in next_segment_cursor..resolved_split.segment_index {
                push_distinct_gps_point(&mut current_points, base_polyline[segment_idx + 1]);
            }
            push_distinct_gps_point(
                &mut current_points,
                [resolved_split.latitude, resolved_split.longitude],
            );
            if current_points.len() < 2 {
                current_points.push([resolved_split.latitude, resolved_split.longitude]);
            }

            let segment_id = format!("{}_split_{split_batch_seq}_{piece_index}", edge.base_id);
            create_relationship_segment(
                connection,
                map_id,
                edge,
                &segment_id,
                current_from_internal_id,
                resolved_split.internal_id,
                &current_points,
            )?;

            current_from_internal_id = resolved_split.internal_id;
            current_points = vec![[resolved_split.latitude, resolved_split.longitude]];
            next_segment_cursor = resolved_split.segment_index;
        }

        for segment_idx in next_segment_cursor..base_polyline.len().saturating_sub(1) {
            push_distinct_gps_point(&mut current_points, base_polyline[segment_idx + 1]);
        }
        if current_points.len() < 2 {
            current_points.push(*base_polyline.last().unwrap());
        }
        let trailing_segment_id = format!(
            "{}_split_{split_batch_seq}_{}",
            edge.base_id,
            resolved_splits.len()
        );
        create_relationship_segment(
            connection,
            map_id,
            edge,
            &trailing_segment_id,
            current_from_internal_id,
            edge.to_internal_id,
            &current_points,
        )?;
    }

    let mut snapped_pois = Vec::with_capacity(assignments.len());
    for assignment in assignments {
        let poi = &pending_pois[assignment.poi_index];
        let snap_px = meters_per_pixel
            .map(|mpp| assignment.distance_meters / mpp)
            .unwrap_or(0.0);

        let mut snap_params = BTreeMap::new();
        snap_params.insert("poi_internal_id".into(), Value::Int(poi.internal_id));
        snap_params.insert("vertex_internal_id".into(), Value::Int(assignment.vertex_internal_id));
        snap_params.insert("dist_m".into(), Value::Float(assignment.distance_meters));
        snap_params.insert("snap_px".into(), Value::Float(snap_px));
        snap_params.insert("source".into(), str_param(source));
        snap_params.insert("scn".into(), str_param(map_id));

        let connector_type = sanitize_relationship_type(&assignment.connector_edge_type);
        let snap_cypher = format!(
            "MATCH (p:POI), (j) \
             WHERE id(p) = $poi_internal_id AND id(j) = $vertex_internal_id \
             SET p.snapped = true \
             CREATE (p)-[:SNAPPED_TO {{dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, snap_px: $snap_px, difficulty: 'easy', step_free: true, source: $source, scn: $scn, map_id: $scn}}]->(j) \
             CREATE (p)-[:{connector_type} {{id: $fwd_id, mid: [], dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: 'poi_snap', path_type: 'walkway', grade: 'easy', line_style: 'solid', extraction: 'poi_snap', difficulty: 'easy', step_free: true, source: $source, scn: $scn, map_id: $scn, color: null, bridged: false, confidence: 1.0, bidirectional: true}}]->(j) \
             CREATE (j)-[:{connector_type} {{id: $rev_id, mid: [], dist_m: $dist_m, distance_m: $dist_m, length_m: $dist_m, kind: 'poi_snap', path_type: 'walkway', grade: 'easy', line_style: 'solid', extraction: 'poi_snap', difficulty: 'easy', step_free: true, source: $source, scn: $scn, map_id: $scn, color: null, bridged: false, confidence: 1.0, bidirectional: true}}]->(p)"
        );
        snap_params.insert("fwd_id".into(), str_param(&format!("{}-path-snap", poi.id)));
        snap_params.insert("rev_id".into(), str_param(&format!("{}-path-snap-rev", poi.id)));

        connection
            .query_with_params(&snap_cypher, snap_params)
            .map_err(to_error_string)?;

        snapped_pois.push(AutoSnappedPoiRecord {
            poi_id: poi.id.clone(),
            poi_name: poi.name.clone(),
            junction_id: assignment.vertex_id,
            dist_m: (assignment.distance_meters * 100.0).round() / 100.0,
            split_created: assignment.split_created,
        });
    }

    Ok(PoiSnapSummary {
        snapped_pois,
        unsnapped_pois,
        splits_created,
    })
}

/// A `:POI` as stored, carried over unchanged when a map's path network is re-extracted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetainedPoi {
    pub id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub category: String,
    pub latitude: f64,
    pub longitude: f64,
    pub pixel_x: Option<f64>,
    pub pixel_y: Option<f64>,
    pub is_goal: bool,
    pub source: Option<String>,
}

impl RetainedPoi {
    /// POIs placed by the VLM or merge (`{map_id}-poi_N`) have approximate coordinates;
    /// all others were placed by hand at an exact spot.
    fn is_extracted(&self, map_id: &str) -> bool {
        self.id.starts_with(&format!("{map_id}-poi_"))
    }
}

/// Outcome of re-creating retained POIs on a new path network.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PoiRestoreSummary {
    pub restored: usize,
    pub snapped: Vec<AutoSnappedPoiRecord>,
    pub unsnapped: Vec<UnsnappedPoiRecord>,
}

/// Read every `:POI` of `map_id` with the properties needed to re-create it.
pub fn load_map_pois(database: &Database, map_id: &str) -> GraphResult<Vec<RetainedPoi>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut map_params = BTreeMap::new();
    map_params.insert("scn".into(), str_param(map_id));
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (p:POI) WHERE p.scn = $scn OR p.map_id = $scn \
         RETURN p.id AS id, p.name AS name, p.name_en AS name_en, p.category AS category, p.kind AS kind, \
                p.lat AS lat, p.lon AS lon, p.px_x AS px_x, p.px_y AS px_y, p.goal AS goal, p.source AS source",
        &map_params,
    )?;
    let mut seen_ids = std::collections::HashSet::new();
    Ok(rows
        .iter()
        .filter_map(|row| {
            let id = row_string(row, "id")?;
            if !seen_ids.insert(id.clone()) {
                return None;
            }
            Some(RetainedPoi {
                name: row_string(row, "name").unwrap_or_else(|| id.clone()),
                name_en: row_string(row, "name_en"),
                category: row_string(row, "category")
                    .or_else(|| row_string(row, "kind"))
                    .unwrap_or_else(|| "pin".into()),
                latitude: row_f64(row, "lat").filter(|value| value.is_finite())?,
                longitude: row_f64(row, "lon").filter(|value| value.is_finite())?,
                pixel_x: row_f64(row, "px_x"),
                pixel_y: row_f64(row, "px_y"),
                is_goal: row_bool(row, "goal").unwrap_or(false),
                source: row_string(row, "source"),
                id,
            })
        })
        .collect())
}

/// Re-create `pois` (ids, names, coordinates and goal flags unchanged) on `map_record`'s
/// current path network and snap them onto it: hand-placed POIs with the manual policy,
/// VLM-placed ones with the VLM policy. Rebuilds `:NEAR` links and the record counts.
pub fn restore_and_snap_map_pois(
    database: &Database,
    map_record: &MapRecord,
    pois: &[RetainedPoi],
) -> GraphResult<PoiRestoreSummary> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut summary = PoiRestoreSummary::default();
    let (extracted, hand_placed): (Vec<&RetainedPoi>, Vec<&RetainedPoi>) =
        pois.iter().partition(|poi| poi.is_extracted(&map_record.id));
    for (batch, policy, source) in [
        (hand_placed, PoiSnapPolicy::manual(DEFAULT_MANUAL_POI_SNAP_METERS), "reextract_manual"),
        (extracted, PoiSnapPolicy::vlm(None), "reextract_vlm"),
    ] {
        for poi in &batch {
            let (pixel_x, pixel_y) = match (poi.pixel_x, poi.pixel_y) {
                (Some(pixel_x), Some(pixel_y)) => (pixel_x, pixel_y),
                _ => map_record.transform.inverse((poi.latitude, poi.longitude)),
            };
            let mut poi_params = BTreeMap::new();
            poi_params.insert("id".into(), str_param(&poi.id));
            poi_params.insert("name".into(), str_param(&poi.name));
            poi_params.insert("name_en".into(), poi.name_en.as_deref().map(str_param).unwrap_or(Value::Null));
            poi_params.insert("category".into(), str_param(&poi.category));
            poi_params.insert("lat".into(), Value::Float(poi.latitude));
            poi_params.insert("lon".into(), Value::Float(poi.longitude));
            poi_params.insert("px_x".into(), Value::Float(pixel_x));
            poi_params.insert("px_y".into(), Value::Float(pixel_y));
            poi_params.insert("goal".into(), Value::Bool(poi.is_goal));
            poi_params.insert("source".into(), poi.source.as_deref().map(str_param).unwrap_or(Value::Null));
            poi_params.insert("scn".into(), str_param(&map_record.id));
            connection
                .query_with_params(
                    "CREATE (:POI {id: $id, name: $name, name_en: $name_en, kind: $category, category: $category, lat: $lat, lon: $lon, px_x: $px_x, px_y: $px_y, scn: $scn, map_id: $scn, hidden: false, goal: $goal, snapped: false, source: $source})",
                    poi_params,
                )
                .map_err(to_error_string)?;
        }
        summary.restored += batch.len();
        let snap_summary = snap_unsnapped_pois_in_connection(
            &mut connection,
            &map_record.id,
            Some(&map_record.transform),
            policy,
            source,
        )?;
        summary.snapped.extend(snap_summary.snapped_pois);
        summary.unsnapped.extend(snap_summary.unsnapped_pois);
    }
    super::proximity::rebuild_near_links_in_connection(
        &mut connection,
        &map_record.id,
        super::proximity::DEFAULT_NEAR_RADIUS_METERS,
    )?;
    sync_map_record_counts(&mut connection, &map_record.id)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(summary)
}

/// Replace all `:POI` nodes for `map_record.id` from a fresh VLM extraction, project coordinates
/// via the stored `AffineTransform`, split/snap each POI onto the nearest trail edge, and return
/// the updated POI list.
pub fn replace_and_snap_map_pois(
    database: &Database,
    map_record: &MapRecord,
    vlm_pois: &[VlmPoi],
    vlm_status: &str,
    snap_threshold_px: Option<f64>,
) -> GraphResult<PoiRefreshResult> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut clean_params = BTreeMap::new();
    clean_params.insert("scn".into(), str_param(&map_record.id));

    connection
        .query_with_params(
            "MATCH (existing:POI) WHERE existing.scn = $scn OR existing.map_id = $scn DETACH DELETE existing",
            clean_params.clone(),
        )
        .map_err(to_error_string)?;

    let width = map_record.image_width.max(1) as f64;
    let height = map_record.image_height.max(1) as f64;
    let normalized_pois = normalize_poi_coords_to_uv(vlm_pois, width, height);
    let poi_count = normalized_pois.len();

    for (poi_index, vlm_poi) in normalized_pois.iter().enumerate() {
        let pixel_x = vlm_poi.x * width;
        let pixel_y = vlm_poi.y * height;
        let (latitude, longitude) =
            map_record
                .transform
                .apply_uv((vlm_poi.x, vlm_poi.y), width, height);
        let poi_id = format!("{}-poi_{}", map_record.id, poi_index + 1);
        let poi_name = if vlm_poi.name.trim().is_empty() {
            poi_id.clone()
        } else {
            vlm_poi.name.clone()
        };
        let poi_name_en = vlm_poi
            .name_en
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str_param)
            .unwrap_or(Value::Null);
        let poi_category = if vlm_poi.category.trim().is_empty() {
            "waypoint".to_string()
        } else {
            vlm_poi.category.clone()
        };
        let is_goal = poi_index + 1 == poi_count;

        let mut poi_params = BTreeMap::new();
        poi_params.insert("id".into(), str_param(&poi_id));
        poi_params.insert("name".into(), str_param(&poi_name));
        poi_params.insert("name_en".into(), poi_name_en);
        poi_params.insert("category".into(), str_param(&poi_category));
        poi_params.insert("lat".into(), Value::Float(latitude));
        poi_params.insert("lon".into(), Value::Float(longitude));
        poi_params.insert("px_x".into(), Value::Float(pixel_x));
        poi_params.insert("px_y".into(), Value::Float(pixel_y));
        poi_params.insert("scn".into(), str_param(&map_record.id));
        poi_params.insert("goal".into(), Value::Bool(is_goal));

        connection
            .query_with_params(
                "CREATE (:POI {id: $id, name: $name, name_en: $name_en, kind: $category, category: $category, lat: $lat, lon: $lon, px_x: $px_x, px_y: $px_y, scn: $scn, map_id: $scn, hidden: false, goal: $goal, snapped: false, source: 'vlm_refresh'})",
                poi_params,
            )
            .map_err(to_error_string)?;
    }

    let max_snap_meters = snap_threshold_px
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|pixels| pixels * map_record.transform.meters_per_pixel());

    let snap_summary = snap_unsnapped_pois_in_connection(
        &mut connection,
        &map_record.id,
        Some(&map_record.transform),
        PoiSnapPolicy::vlm(max_snap_meters),
        "vlm_refresh",
    )?;

    let mut status_params = BTreeMap::new();
    status_params.insert("id".into(), str_param(&map_record.id));
    status_params.insert("vlm_status".into(), str_param(vlm_status));
    connection
        .query_with_params(
            "MATCH (m:MapRecord {id: $id}) SET m.vlm_status = $vlm_status",
            status_params,
        )
        .map_err(to_error_string)?;

    super::proximity::rebuild_near_links_in_connection(
        &mut connection,
        &map_record.id,
        super::proximity::DEFAULT_NEAR_RADIUS_METERS,
    )?;
    sync_map_record_counts(&mut connection, &map_record.id)?;
    database.checkpoint().map_err(to_error_string)?;

    let refreshed_rows = query_to_row_maps(
        &mut connection,
        "MATCH (p:POI) WHERE p.scn = $scn OR p.map_id = $scn \
         OPTIONAL MATCH (p)-[snap:SNAPPED_TO]->(j) \
         RETURN p.id AS id, p.name AS name, p.name_en AS name_en, p.category AS category, p.lat AS lat, p.lon AS lon, \
                p.px_x AS px_x, p.px_y AS px_y, p.snapped AS snapped, p.goal AS goal, \
                j.id AS junction_id, snap.dist_m AS snap_dist_m \
         ORDER BY p.id ASC",
        &clean_params,
    )?;

    let mut seen_ids = std::collections::HashSet::new();
    let mut pois = Vec::with_capacity(refreshed_rows.len());
    for row in refreshed_rows {
        let id = row_string(&row, "id").unwrap_or_default();
        if id.is_empty() || !seen_ids.insert(id.clone()) {
            continue;
        }
        let junction_id = row_string(&row, "junction_id");
        let snapped = row_bool(&row, "snapped").unwrap_or(junction_id.is_some());
        pois.push(RefreshedPoiRecord {
            id: id.clone(),
            name: row_string(&row, "name").unwrap_or(id),
            name_en: row_string(&row, "name_en"),
            category: row_string(&row, "category").unwrap_or_else(|| "waypoint".to_string()),
            lat: row_f64(&row, "lat").unwrap_or(0.0),
            lon: row_f64(&row, "lon").unwrap_or(0.0),
            px_x: row_f64(&row, "px_x"),
            px_y: row_f64(&row, "px_y"),
            snapped,
            snapped_junction_id: junction_id,
            snap_dist_m: row_f64(&row, "snap_dist_m"),
            goal: row_bool(&row, "goal").unwrap_or(false),
        });
    }

    let snapped_poi_count = pois.iter().filter(|poi| poi.snapped_junction_id.is_some()).count();

    Ok(PoiRefreshResult {
        pois,
        snapped_poi_count,
        splits_created: snap_summary.splits_created,
    })
}

/// Synchronize `:MapRecord` vertex/POI/edge counts after graph mutations.
pub(super) fn sync_map_record_counts(connection: &mut Connection, map_id: &str) -> GraphResult<()> {
    let mut params = BTreeMap::new();
    params.insert("scn".into(), str_param(map_id));

    let poi_rows = query_to_row_maps(
        connection,
        "MATCH (p:POI) WHERE p.scn = $scn OR p.map_id = $scn RETURN count(p) AS total",
        &params,
    )?;
    let junction_rows = query_to_row_maps(
        connection,
        "MATCH (j:Junction) WHERE j.scn = $scn OR j.map_id = $scn RETURN count(j) AS total",
        &params,
    )?;
    let edge_rows = query_to_row_maps(
        connection,
        "MATCH (a)-[r]->(b) WHERE (a.scn = $scn OR a.map_id = $scn) AND (b.scn = $scn OR b.map_id = $scn) AND type(r) <> 'SNAPPED_TO' AND type(r) <> 'NEAR' AND coalesce(r.kind, '') <> 'poi_snap' RETURN count(r) AS total",
        &params,
    )?;

    let poi_count = poi_rows
        .first()
        .and_then(|row| row_i64(row, "total"))
        .unwrap_or(0);
    let node_count = junction_rows
        .first()
        .and_then(|row| row_i64(row, "total"))
        .unwrap_or(0);
    let edge_count = edge_rows
        .first()
        .and_then(|row| row_i64(row, "total"))
        .unwrap_or(0);

    params.insert("poi_count".into(), Value::Int(poi_count));
    params.insert("node_count".into(), Value::Int(node_count));
    params.insert("edge_count".into(), Value::Int(edge_count));

    connection
        .query_with_params(
            "MATCH (m:MapRecord {id: $scn}) SET m.poi_count = $poi_count, m.node_count = $node_count, m.edge_count = $edge_count",
            params,
        )
        .map_err(to_error_string)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classical::{srgb_to_lab, ExtractionMode};
    use crate::graph::{
        execute_map_cypher, load_map_record, persist_merged_graph, pixel_to_gps,
    };
    use crate::merge::{merge_graph, MergeParams};
    use crate::plan::{VlmPlan, VlmPoi};
    use crate::solve::{EdgeProvenance, SolvedEdge, SolvedGraph};
    use crate::style::{ColorFamily, Difficulty, EdgeKind, EdgeStyle};
    use crate::trace::{Edge, Node};

    fn seed_test_map(database: &Database, map_id: &str) -> MapRecord {
        let transform = pixel_to_gps(
            (10.0, 50.0),
            (35.7200, 139.9730),
            (90.0, 50.0),
            (35.7200, 139.9830),
        )
        .expect("valid transform");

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
                    ink_lab: srgb_to_lab(90, 150, 220),
                    family: ColorFamily::Blue,
                    kind: EdgeKind::Plain,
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
            map_type: "town".into(),
            pois: vec![VlmPoi {
                id: "p_start".into(),
                name: "行田公園 (Gyoda Park)".into(),
                name_en: None,
                category: "park".into(),
                x: 0.15,
                y: 0.48,
            }],
            ..Default::default()
        };

        let merged = merge_graph(
            map_id,
            &solved,
            &plan,
            &transform,
            ExtractionMode::Town,
            None,
            &MergeParams::default(),
        );
        let bounds = transform.image_bounds(100.0, 100.0);
        let record = MapRecord {
            id: map_id.into(),
            name: "Gyoda Unit Test".into(),
            map_type: "town".into(),
            created_at: 1_700_000_000,
            image_width: 100,
            image_height: 100,
            bounds,
            transform,
            image_path: format!("maps/{map_id}.jpg"),
            vlm_status: "fixture".into(),
            source: "test".into(),
        };

        persist_merged_graph(database, &record, &merged).expect("persist test graph");
        record
    }

    #[test]
    fn detects_refresh_procedure_and_mutating_cypher_only_outside_strings() {
        assert!(is_refresh_pois_procedure_call("CALL trailgraph.refresh_pois()"));
        assert!(is_refresh_pois_procedure_call("  call  trailgraph.refresh_pois ( ) ; "));
        assert!(!is_refresh_pois_procedure_call("MATCH (n) RETURN n"));

        assert!(is_mutating_cypher(
            "CREATE (p:POI {id: 'poi-1', name: 'Pin', lat: 35.72, lon: 139.98}) RETURN p"
        ));
        assert!(is_mutating_cypher("MATCH (n) SET n.name = 'Updated'"));
        assert!(!is_mutating_cypher(
            "MATCH (n) WHERE n.name CONTAINS 'CREATE' RETURN n"
        ));
    }

    #[test]
    fn manual_poi_splits_nearest_minor_road_instead_of_distant_major_network() {
        let database = Database::open(":memory:").expect("open in-memory database");
        seed_test_map(&database, "gyoda_minor");
        // A short road fragment ~133 m north of the main road, disconnected from it.
        let mut connection = database.connect().expect("connect");
        for statement in [
            "CREATE (:Junction {id: 'k1', scn: 'gyoda_minor', map_id: 'gyoda_minor', lat: 35.7212, lon: 139.9790})",
            "CREATE (:Junction {id: 'k2', scn: 'gyoda_minor', map_id: 'gyoda_minor', lat: 35.7212, lon: 139.9800})",
            "MATCH (a {id: 'k1'}), (b {id: 'k2'}) CREATE (a)-[:PATH_TO {id: 'k-road', mid: [], dist_m: 90.3, kind: 'road', difficulty: 'easy', step_free: true, scn: 'gyoda_minor', map_id: 'gyoda_minor', bidirectional: true}]->(b)",
        ] {
            connection.query(statement).expect(statement);
        }
        drop(connection);

        let near_minor = execute_map_cypher(
            &database,
            "gyoda_minor",
            r#"CREATE (p:POI {id: "poi-near-minor", scn: "gyoda_minor", name: "Near Minor", category: "pin", lat: 35.72125, lon: 139.9795}) RETURN p"#,
            None,
        )
        .expect("create POI near minor road");
        let snapped = near_minor["auto_snapped"].as_array().unwrap();
        assert_eq!(snapped.len(), 1, "{near_minor}");
        assert_eq!(snapped[0]["split_created"], true);
        assert!(snapped[0]["dist_m"].as_f64().unwrap() < 7.0, "{near_minor}");
        let junction_rows = execute_map_cypher(
            &database,
            "gyoda_minor",
            r#"MATCH (:POI {id: "poi-near-minor"})-[:SNAPPED_TO]->(j) RETURN j.lat AS lat, j.lon AS lon"#,
            None,
        )
        .unwrap();
        let junction_lat = junction_rows["rows"][0]["lat"].as_f64().unwrap();
        let junction_lon = junction_rows["rows"][0]["lon"].as_f64().unwrap();
        assert!((junction_lat - 35.7212).abs() < 1e-6, "split lies on the minor road");
        assert!((junction_lon - 139.9795).abs() < 1e-6, "split at the POI's projection");
        let split_halves = execute_map_cypher(
            &database,
            "gyoda_minor",
            "MATCH (a {id: 'k1'})-[r:PATH_TO]-(j)-[s:PATH_TO]-(b {id: 'k2'}) WHERE j.split = true RETURN r.dist_m + s.dist_m AS total_m",
            None,
        )
        .unwrap();
        assert!(split_halves["row_count"].as_u64().unwrap() >= 1, "{split_halves}");

        let far_away = execute_map_cypher(
            &database,
            "gyoda_minor",
            r#"CREATE (p:POI {id: "poi-far", scn: "gyoda_minor", name: "Far", category: "pin", lat: 35.7240, lon: 139.9795}) RETURN p"#,
            Some(serde_json::json!({ "snap_threshold_m": 60.0 })),
        )
        .expect("create far POI");
        assert!(far_away["auto_snapped"].as_array().unwrap().is_empty());
        let unsnapped = far_away["unsnapped"].as_array().unwrap();
        assert_eq!(unsnapped.len(), 1);
        assert_eq!(unsnapped[0]["poi_id"], "poi-far");
        assert!(unsnapped[0]["nearest_edge_m"].as_f64().unwrap() > 60.0);
    }

    #[test]
    fn manual_create_poi_auto_snaps_and_supports_shortest_path_coords() {
        let database = Database::open(":memory:").expect("open in-memory database");
        let record = seed_test_map(&database, "gyoda_unit");
        let loaded = load_map_record(&database, "gyoda_unit")
            .expect("load map record")
            .expect("record exists");
        assert_eq!(loaded.id, record.id);

        let create_query = r#"
            CREATE (p:POI {id: "poi-custom-1", scn: "gyoda_unit", name: "ヨークフーズ (York Foods)", category: "pin", lat: 35.7201, lon: 139.9810})
            RETURN p
        "#;
        let create_response =
            execute_map_cypher(&database, "gyoda_unit", create_query, None).expect("create poi");
        assert_eq!(create_response["mutated"], true);
        let auto_snapped = create_response["auto_snapped"].as_array().unwrap();
        assert_eq!(auto_snapped.len(), 1);
        assert_eq!(auto_snapped[0]["poi_id"], "poi-custom-1");
        assert_eq!(auto_snapped[0]["split_created"], true);

        let route_query = r#"
            MATCH (a:POI {scn: "gyoda_unit"})-[:SNAPPED_TO]->(start),
                  (b:POI {scn: "gyoda_unit"})-[:SNAPPED_TO]->(goal)
            WHERE a.name CONTAINS "行田公園" AND b.name CONTAINS "ヨークフーズ"
            MATCH p = shortestPath((start)-[:PATH_TO|PATH|SKI_RUN|LIFT_TO|EXIT_TO*..40]-(goal))
            RETURN [n IN nodes(p) | [n.lat, n.lon]] AS route_coords,
                   reduce(m = 0.0, r IN relationships(p) | m + coalesce(r.dist_m, r.length_m, r.length_px, 0.0)) AS total_dist
        "#;
        let route_response =
            execute_map_cypher(&database, "gyoda_unit", route_query, None).expect("shortest path");
        assert_eq!(route_response["row_count"], 1);
        let route_coords = route_response["rows"][0]["route_coords"].as_array().unwrap();
        assert!(route_coords.len() >= 2);
        let total_dist = route_response["rows"][0]["total_dist"].as_f64().unwrap();
        assert!(total_dist > 100.0);
    }

    #[test]
    fn replace_and_snap_map_pois_replaces_existing_pois_and_splits_edges() {
        let database = Database::open(":memory:").expect("open in-memory database");
        let record = seed_test_map(&database, "refresh_unit");

        let new_pois = vec![
            VlmPoi {
                id: "v1".into(),
                name: "West Gate".into(),
                name_en: None,
                category: "exit".into(),
                x: 0.25,
                y: 0.49,
            },
            VlmPoi {
                id: "v2".into(),
                name: "East Shop".into(),
                name_en: None,
                category: "shop".into(),
                x: 0.75,
                y: 0.51,
            },
        ];

        let refresh_result =
            replace_and_snap_map_pois(&database, &record, &new_pois, "live", None)
                .expect("refresh pois");
        assert_eq!(refresh_result.pois.len(), 2);
        assert_eq!(refresh_result.snapped_poi_count, 2);
        assert_eq!(refresh_result.splits_created, 2);
        assert!(refresh_result
            .pois
            .iter()
            .all(|poi| poi.snapped && poi.snapped_junction_id.is_some()));

        let count_res = execute_map_cypher(
            &database,
            "refresh_unit",
            "MATCH (p:POI {scn: $scn}) RETURN count(p) AS total",
            None,
        )
        .expect("count pois");
        assert_eq!(count_res["rows"][0]["total"], 2);
    }
}
