//! Cypher queries on a map kept in a browser (the browser-storage site).
//!
//! The public site keeps no database: a visitor's maps live in their browser. To query the map
//! on screen, the page sends it (graph, pins and size, as for a `.rl` export) with the query;
//! `run_browser_map_cypher` writes it into an in-memory RelateDB with the schema of a server
//! scan, runs the query exactly as `POST /api/maps/{id}/cypher` does (`execute_map_cypher`,
//! `$map_id` / `$scn` bound to the map) and drops the database. Node and edge ids are the
//! browser's own, so result rows name what the page draws.
//!
//! Only reading is offered: a query that would change the map is refused, since nothing here
//! could keep the change (the map stays as the browser stores it).

use super::browser_export::{browser_map_to_merged_with_ids, BrowserIdScope, BrowserMap, MAX_BROWSER_GRAPH_ELEMENTS};
use super::poi_snap::{is_mutating_cypher, is_refresh_pois_procedure_call};
use super::types_and_helpers::{execute_map_cypher, persist_merged_graph, GraphResult};
use serde_json::Value as JsonValue;

/// Refusal of a query that would change the map.
pub const BROWSER_QUERY_READ_ONLY_MESSAGE: &str =
    "maps kept in this browser can be queried but not changed by Cypher on this site";

/// Run `cypher` (with `params`) on `map` and answer like `execute_map_cypher`.
pub fn run_browser_map_cypher(map: &BrowserMap, cypher: &str, params: Option<JsonValue>) -> GraphResult<JsonValue> {
    if cypher.trim().is_empty() {
        return Err("query cannot be empty".into());
    }
    if is_refresh_pois_procedure_call(cypher) || is_mutating_cypher(cypher) {
        return Err(BROWSER_QUERY_READ_ONLY_MESSAGE.into());
    }
    if map.graph.nodes.len() + map.graph.edges.len() > MAX_BROWSER_GRAPH_ELEMENTS {
        return Err(format!("the map is too large (more than {MAX_BROWSER_GRAPH_ELEMENTS} nodes and edges)"));
    }
    let (record, mut merged) = browser_map_to_merged_with_ids(map, BrowserIdScope::AsInBrowser)?;
    merged.map_id = record.id.clone();
    let database = super::types_and_helpers::open(":memory:")?;
    super::browser_export::create_node_id_indexes(&database)?;
    persist_merged_graph(&database, &record, &merged)?;
    let reply = execute_map_cypher(&database, &record.id, cypher, params)?;
    if reply["mutated"].as_bool() == Some(true) {
        return Err(BROWSER_QUERY_READ_ONLY_MESSAGE.into());
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_map() -> BrowserMap {
        serde_json::from_value(json!({
            "id": "local-park",
            "name": "Gyoda park",
            "created_at_ms": 1_765_000_000_000i64,
            "image_width": 1000.0,
            "image_height": 800.0,
            "anchor1_px": [0.0, 400.0],
            "anchor1_gps": [35.72, 139.99],
            "anchor2_px": [1000.0, 400.0],
            "anchor2_gps": [35.72, 140.001],
            "graph": {
                "version": 1,
                "nodes": [
                    {"id": "sa-j0", "label": "Junction", "lat": 35.72, "lon": 139.99},
                    {"id": "sa-j1", "label": "Junction", "lat": 35.72, "lon": 139.995},
                    {"id": "sa-poi-0", "label": "POI", "name": "東入口", "name_en": "East Gate", "category": "landmark", "lat": 35.7201, "lon": 139.995}
                ],
                "edges": [
                    {"id": "sa-e0", "from": "sa-j0", "to": "sa-j1", "type": "PATH", "kind": "trail", "grade": "easy", "stepFree": true, "polyline": [[35.72, 139.99], [35.72, 139.995]], "lengthM": 452.0},
                    {"id": "sa-snap-0", "from": "sa-poi-0", "to": "sa-j1", "type": "SNAPPED_TO", "kind": "poi_snap", "polyline": [[35.7201, 139.995], [35.72, 139.995]], "lengthM": 11.1}
                ]
            }
        }))
        .unwrap()
    }

    #[test]
    fn reads_the_map_with_the_browsers_own_ids() {
        let reply = run_browser_map_cypher(
            &sample_map(),
            "MATCH (poi:POI) WHERE poi.scn = $scn RETURN poi.id AS id, poi.name_en AS name_en",
            None,
        )
        .unwrap();
        assert_eq!(reply["row_count"], 1, "{reply}");
        assert_eq!(reply["map_id"], "local-park");
        assert_eq!(reply["mutated"], false);
        let reply_text = reply["rows"].to_string();
        assert!(reply_text.contains("sa-poi-0") && reply_text.contains("East Gate"), "{reply_text}");

        let paths = run_browser_map_cypher(
            &sample_map(),
            "MATCH (from_node:Junction)-[path]->(to_node:Junction) WHERE path.kind = 'trail' RETURN path.id AS edge_id",
            None,
        )
        .unwrap();
        assert!(paths["rows"].to_string().contains("sa-e0"), "{paths}");
    }

    #[test]
    fn refuses_queries_that_would_change_the_map() {
        for query in [
            "CREATE (:POI {id: 'new', name: 'Bench', lat: 35.72, lon: 139.99, scn: $scn})",
            "MATCH (poi:POI) SET poi.name = 'Renamed'",
            "MATCH (poi:POI) DETACH DELETE poi",
            "CALL trailgraph.refresh_pois()",
        ] {
            assert_eq!(run_browser_map_cypher(&sample_map(), query, None).err().as_deref(), Some(BROWSER_QUERY_READ_ONLY_MESSAGE), "{query}");
        }
        assert!(run_browser_map_cypher(&sample_map(), "  ", None).is_err());
    }
}
