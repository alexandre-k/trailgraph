//! Path-network vocabulary shared by every graph reader, and `:NEAR` proximity links.
//!
//! Only the relationship types in [`TRAVERSABLE_RELATIONSHIP_TYPES`] are walkable. `:NEAR`
//! relationships are spatial facts ("this POI is 34 m from that path node"), stored so
//! Cypher can relate points by proximity; routers and map readers must never treat them
//! as paths.
//!
//! `:NEAR` links are rebuilt for a whole map whenever its graph changes:
//! - every `:POI` → its nearest path nodes (`:Junction`) within the radius, and
//! - every dead-end path node → the nearest path nodes it is *not* already joined to,
//!   which exposes the remaining gaps in the extracted network to queries.

use super::types_and_helpers::{
    haversine, query_to_row_maps, row_f64, row_string, str_param, to_error_string, GraphResult,
};
use relate::{Connection, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Relationship types that represent a walkable/rideable connection.
pub const TRAVERSABLE_RELATIONSHIP_TYPES: [&str; 6] =
    ["PATH", "PATH_TO", "SNAPPED_TO", "LIFT_TO", "SKI_RUN", "EXIT_TO"];

/// Proximity relationship type (not traversable).
pub const NEAR_RELATIONSHIP_TYPE: &str = "NEAR";

/// Default reach of `:NEAR` links, meters.
pub const DEFAULT_NEAR_RADIUS_METERS: f64 = 120.0;

/// At most this many `:NEAR` links leave each POI or dead-end path node.
pub const NEAR_LINKS_PER_NODE: usize = 3;

pub fn is_traversable_relationship(relationship_type: &str) -> bool {
    TRAVERSABLE_RELATIONSHIP_TYPES.contains(&relationship_type)
}

/// Category of a path edge from its relationship type and `kind`:
/// `road`, `hiking_trail`, `ski_run`, `lift`, `walkway` (POI access links) or `exit`.
pub fn path_type_for(relationship_type: &str, kind: &str) -> &'static str {
    match (relationship_type, kind) {
        ("LIFT_TO", _) | (_, "lift") => "lift",
        ("SKI_RUN", _) | (_, "ski_run") => "ski_run",
        ("EXIT_TO", _) => "exit",
        (_, "trail") | (_, "hiking_trail") => "hiking_trail",
        (_, "poi_snap") | (_, "walkway") | (_, "path") => "walkway",
        _ => "road",
    }
}

/// How the path is drawn on the source map.
pub fn line_style_for(kind: &str) -> &'static str {
    if matches!(kind, "trail" | "hiking_trail" | "lift") {
        "dashed"
    } else {
        "solid"
    }
}

struct PathNode {
    id: String,
    latitude: f64,
    longitude: f64,
}

/// Replace all `:NEAR` links of `map_id`. Returns how many were created.
pub(super) fn rebuild_near_links_in_connection(
    connection: &mut Connection,
    map_id: &str,
    radius_meters: f64,
) -> GraphResult<usize> {
    let mut map_params = BTreeMap::new();
    map_params.insert("scn".into(), str_param(map_id));
    connection
        .query_with_params(
            "MATCH (a)-[near:NEAR]->(b) WHERE a.scn = $scn OR a.map_id = $scn DELETE near",
            map_params.clone(),
        )
        .map_err(to_error_string)?;

    let read_nodes = |connection: &mut Connection, label: &str| -> GraphResult<Vec<PathNode>> {
        let rows = query_to_row_maps(
            connection,
            &format!(
                "MATCH (n:{label}) WHERE n.scn = $scn OR n.map_id = $scn RETURN n.id AS id, n.lat AS lat, n.lon AS lon"
            ),
            &map_params,
        )?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                Some(PathNode {
                    id: row_string(row, "id")?,
                    latitude: row_f64(row, "lat").filter(|value| value.is_finite())?,
                    longitude: row_f64(row, "lon").filter(|value| value.is_finite())?,
                })
            })
            .collect())
    };
    let junctions = read_nodes(connection, "Junction")?;
    let pois = read_nodes(connection, "POI")?;
    if junctions.is_empty() {
        return Ok(0);
    }

    let edge_rows = query_to_row_maps(
        connection,
        "MATCH (a:Junction)-[r]->(b:Junction) WHERE a.scn = $scn OR a.map_id = $scn RETURN a.id AS from_id, b.id AS to_id, type(r) AS edge_type",
        &map_params,
    )?;
    let mut path_neighbors: HashMap<String, HashSet<String>> = HashMap::new();
    for row in &edge_rows {
        let (Some(from_id), Some(to_id), Some(edge_type)) =
            (row_string(row, "from_id"), row_string(row, "to_id"), row_string(row, "edge_type"))
        else {
            continue;
        };
        if !is_traversable_relationship(&edge_type) || from_id == to_id {
            continue;
        }
        path_neighbors.entry(from_id.clone()).or_default().insert(to_id.clone());
        path_neighbors.entry(to_id).or_default().insert(from_id);
    }

    let nearest_junctions = |origin: &PathNode, excluded: &HashSet<String>| -> Vec<(usize, f64)> {
        let mut candidates: Vec<(usize, f64)> = junctions
            .iter()
            .enumerate()
            .filter(|(_, junction)| junction.id != origin.id && !excluded.contains(&junction.id))
            .map(|(index, junction)| {
                (
                    index,
                    haversine((origin.latitude, origin.longitude), (junction.latitude, junction.longitude)),
                )
            })
            .filter(|(_, distance)| *distance <= radius_meters)
            .collect();
        candidates.sort_by(|left, right| left.1.total_cmp(&right.1));
        candidates.truncate(NEAR_LINKS_PER_NODE);
        candidates
    };

    let mut links: Vec<(String, String, f64, &'static str)> = Vec::new();
    let no_exclusions = HashSet::new();
    for poi in &pois {
        for (junction_index, distance) in nearest_junctions(poi, &no_exclusions) {
            links.push((poi.id.clone(), junctions[junction_index].id.clone(), distance, "poi_to_path"));
        }
    }
    let mut linked_pairs: HashSet<(String, String)> = HashSet::new();
    for junction in &junctions {
        let Some(neighbors) = path_neighbors.get(&junction.id) else {
            continue;
        };
        if neighbors.len() != 1 {
            continue;
        }
        for (other_index, distance) in nearest_junctions(junction, neighbors) {
            let other_id = &junctions[other_index].id;
            let pair = if junction.id < *other_id {
                (junction.id.clone(), other_id.clone())
            } else {
                (other_id.clone(), junction.id.clone())
            };
            if linked_pairs.insert(pair) {
                links.push((junction.id.clone(), other_id.clone(), distance, "dead_end_to_path"));
            }
        }
    }

    for (from_id, to_id, distance_meters, near_kind) in &links {
        let mut link_params = BTreeMap::new();
        link_params.insert("from_id".into(), str_param(from_id));
        link_params.insert("to_id".into(), str_param(to_id));
        link_params.insert("distance_m".into(), Value::Float((distance_meters * 100.0).round() / 100.0));
        link_params.insert("near_kind".into(), str_param(near_kind));
        link_params.insert("radius_m".into(), Value::Float(radius_meters));
        link_params.insert("scn".into(), str_param(map_id));
        // A labelled start node lets the lookup use a node id index where the database has one.
        let from_label = if *near_kind == "poi_to_path" { "POI" } else { "Junction" };
        connection
            .query_with_params(
                &format!(
                    "MATCH (a:{from_label} {{id: $from_id, scn: $scn}}), (b:Junction {{id: $to_id, scn: $scn}}) \
                     CREATE (a)-[:NEAR {{distance_m: $distance_m, near_kind: $near_kind, radius_m: $radius_m, scn: $scn, map_id: $scn}}]->(b)"
                ),
                link_params,
            )
            .map_err(to_error_string)?;
    }
    Ok(links.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_path_types_and_line_styles() {
        assert_eq!(path_type_for("PATH_TO", "road"), "road");
        assert_eq!(path_type_for("PATH_TO", "trail"), "hiking_trail");
        assert_eq!(path_type_for("SKI_RUN", "ski_run"), "ski_run");
        assert_eq!(path_type_for("LIFT_TO", "lift"), "lift");
        assert_eq!(path_type_for("PATH_TO", "poi_snap"), "walkway");
        assert_eq!(path_type_for("EXIT_TO", "road"), "exit");
        assert_eq!(line_style_for("trail"), "dashed");
        assert_eq!(line_style_for("road"), "solid");
        assert!(is_traversable_relationship("PATH_TO"));
        assert!(!is_traversable_relationship(NEAR_RELATIONSHIP_TYPE));
    }
}
