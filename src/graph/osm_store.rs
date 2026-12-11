//! OpenStreetMap merge state in RelateDB.
//!
//! - `:OsmSeed` nodes cache the OSM elements inside a map's bounds with their identity, version,
//!   full tags (`tags_json`), and for ways the member nodes as flat lists (`node_refs`,
//!   `node_ref_coords` = `[lat0, lon0, lat1, lon1, …]`, `node_ref_versions`).
//! - Each compared `:POI` and path edge carries `osm_status`, `osm_type`, `osm_id`,
//!   `osm_version`, `osm_diff_summary` (the proposal as JSON), `removal_action`, `osm_review` and
//!   `osm_review_json` (the user's decision). Both directions of a bidirectional edge are set.
//! - `:OsmRemovalCandidate` nodes hold OSM elements the map does not show, with the same fields.
//! - `:OsmChangeset` nodes record uploads; the latest id is also `osm_changeset_id` on the
//!   `:MapRecord`.
//!
//! The OSM nodes are scoped by `osm_map_id`, not `scn` / `map_id`: every map reader (routing,
//! the map detail, share bundles, `:NEAR` links) collects nodes by those two keys, and OSM's
//! data must never become part of the drawn, routed or shared map.

use super::poi_snap::{load_map_pois, restore_and_snap_map_pois, snap_unsnapped_pois_in_connection, RetainedPoi, sync_map_record_counts, PoiSnapPolicy, DEFAULT_MANUAL_POI_SNAP_METERS};
use super::proximity::{rebuild_near_links_in_connection, DEFAULT_NEAR_RADIUS_METERS};
use super::types_and_helpers::{
    decode_midpoint_list, json_to_relate_value, load_map_record_from_connection, query_to_row_maps, row_bool, row_f64,
    row_i64, row_string, str_param, to_error_string, GraphResult,
};
use crate::osm::{OsmElementType, OsmFeatureClass, OsmNodeRef, OsmSeedElement};
use crate::osm_diff::{
    merge_item_order, ItemReview, MergeItem, OsmReference, ReviewDecision, ReviewedItem, TrailGraphPath, TrailGraphPoi,
};
use crate::osm_export::{OsmChangeSet, OsmUploadOutcome};
use crate::osm_import::{plan_osm_poi_import, MapFootprint, OsmPoiImport, OSM_SOURCE};
use super::types_and_helpers::MapRecord;
use relate::{Connection, Database, Value};
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Rows per `UNWIND` write.
const WRITE_BATCH_SIZE: usize = 250;
const PATH_EDGE_TYPES: [&str; 4] = ["PATH_TO", "PATH", "SKI_RUN", "LIFT_TO"];

fn map_params(map_id: &str) -> BTreeMap<String, Value> {
    let mut params = BTreeMap::new();
    params.insert("osm_map_id".into(), str_param(map_id));
    params.insert("scn".into(), str_param(map_id));
    params
}

fn int_list(values: impl IntoIterator<Item = i64>) -> JsonValue {
    JsonValue::Array(values.into_iter().map(|value| json!(value)).collect())
}

fn decode_int_list(value: Option<&Value>) -> Vec<i64> {
    match value {
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::Int(integer) => Some(*integer),
                Value::Float(float) => Some(*float as i64),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn run_batched(connection: &mut Connection, cypher: &str, map_id: &str, rows: Vec<JsonValue>) -> GraphResult<()> {
    for chunk in rows.chunks(WRITE_BATCH_SIZE) {
        let mut params = map_params(map_id);
        params.insert("rows".into(), json_to_relate_value(&JsonValue::Array(chunk.to_vec())));
        connection.query_with_params(cypher, params).map_err(to_error_string)?;
    }
    Ok(())
}

/// Apply one row per id in a single pass over the matched entities: `match_clause` binds
/// `alias` and must end where `AND <alias>.id IN $ids` can follow; `set_clause` reads the row as
/// `$by_id[<alias>.id]`. One `UNWIND … MATCH` per row would rescan every relationship of the map
/// per row (29 s against 0.1 s for 400 edges of a town map).
fn write_by_id(
    connection: &mut Connection,
    map_id: &str,
    match_clause: &str,
    alias: &str,
    action: &str,
    rows_by_id: Vec<(String, JsonValue)>,
) -> GraphResult<()> {
    const IDS_PER_QUERY: usize = 2000;
    for chunk in rows_by_id.chunks(IDS_PER_QUERY) {
        let mut params = map_params(map_id);
        let ids: Vec<JsonValue> = chunk.iter().map(|(id, _)| json!(id)).collect();
        let by_id: serde_json::Map<String, JsonValue> = chunk.iter().cloned().collect();
        params.insert("ids".into(), json_to_relate_value(&JsonValue::Array(ids)));
        params.insert("by_id".into(), json_to_relate_value(&JsonValue::Object(by_id)));
        connection
            .query_with_params(&format!("{match_clause} AND {alias}.id IN $ids {action}"), params)
            .map_err(to_error_string)?;
    }
    Ok(())
}

/// Replace the cached OSM elements of `map_id`. Returns how many were stored.
pub fn store_osm_seed(
    database: &Database,
    map_id: &str,
    elements: &[OsmSeedElement],
    fetched_at: i64,
    source_url: &str,
) -> GraphResult<usize> {
    let mut connection = database.connect().map_err(to_error_string)?;
    connection
        .query_with_params("MATCH (s:OsmSeed {osm_map_id: $osm_map_id}) DETACH DELETE s", map_params(map_id))
        .map_err(to_error_string)?;
    let rows: Vec<JsonValue> = elements
        .iter()
        .map(|element| {
            let tagged_nodes: BTreeMap<String, &BTreeMap<String, String>> = element
                .node_refs
                .iter()
                .filter(|node| !node.tags.is_empty())
                .map(|node| (node.id.to_string(), &node.tags))
                .collect();
            json!({
                "id": format!("osm-seed:{map_id}:{}", element.key()),
                "osm_key": element.key(),
                "osm_type": element.osm_type.as_str(),
                "osm_id": element.osm_id,
                "version": element.version,
                "changeset": element.changeset,
                "feature_class": element.feature_class.as_str(),
                "name": element.name(),
                "tags_json": serde_json::to_string(&element.tags).unwrap_or_default(),
                "lat": element.latitude,
                "lon": element.longitude,
                "is_area": element.is_area,
                "node_refs": int_list(element.node_refs.iter().map(|node| node.id)),
                "node_ref_coords": JsonValue::Array(
                    element.node_refs.iter().flat_map(|node| [json!(node.latitude), json!(node.longitude)]).collect()
                ),
                "node_ref_versions": int_list(element.node_refs.iter().map(|node| i64::from(node.version))),
                "node_ref_tags_json": serde_json::to_string(&tagged_nodes).unwrap_or_default(),
                "protected_node_ids": int_list(element.protected_node_ids.iter().copied()),
                "relation_ids": int_list(element.relation_ids.iter().copied()),
                "fetched_at": fetched_at,
                "source_url": source_url,
            })
        })
        .collect();
    run_batched(
        &mut connection,
        "UNWIND $rows AS row CREATE (:OsmSeed {id: row.id, osm_map_id: $osm_map_id, osm_key: row.osm_key, \
         osm_type: row.osm_type, osm_id: row.osm_id, version: row.version, changeset: row.changeset, \
         feature_class: row.feature_class, name: row.name, tags_json: row.tags_json, lat: row.lat, lon: row.lon, \
         is_area: row.is_area, node_refs: row.node_refs, node_ref_coords: row.node_ref_coords, \
         node_ref_versions: row.node_ref_versions, node_ref_tags_json: row.node_ref_tags_json, \
         protected_node_ids: row.protected_node_ids, relation_ids: row.relation_ids, fetched_at: row.fetched_at, \
         source_url: row.source_url})",
        map_id,
        rows,
    )?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(elements.len())
}

/// The cached OSM elements of `map_id`, ordered by (type, id).
pub fn load_osm_seed(database: &Database, map_id: &str) -> GraphResult<Vec<OsmSeedElement>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (s:OsmSeed {osm_map_id: $osm_map_id}) \
         RETURN s.osm_type AS osm_type, s.osm_id AS osm_id, s.version AS version, s.changeset AS changeset, \
                s.feature_class AS feature_class, s.tags_json AS tags_json, s.lat AS lat, s.lon AS lon, \
                s.is_area AS is_area, s.node_refs AS node_refs, s.node_ref_coords AS node_ref_coords, \
                s.node_ref_versions AS node_ref_versions, s.node_ref_tags_json AS node_ref_tags_json, \
                s.protected_node_ids AS protected_node_ids, s.relation_ids AS relation_ids",
        &map_params(map_id),
    )?;
    let mut elements: Vec<OsmSeedElement> = rows
        .iter()
        .filter_map(|row| {
            let osm_type = OsmElementType::parse(&row_string(row, "osm_type")?)?;
            let feature_class = OsmFeatureClass::parse(&row_string(row, "feature_class")?)?;
            let tags: BTreeMap<String, String> =
                serde_json::from_str(&row_string(row, "tags_json").unwrap_or_default()).unwrap_or_default();
            let node_tags: BTreeMap<String, BTreeMap<String, String>> =
                serde_json::from_str(&row_string(row, "node_ref_tags_json").unwrap_or_default()).unwrap_or_default();
            let node_ids = decode_int_list(row.get("node_refs"));
            let coordinates = decode_midpoint_list(row.get("node_ref_coords"));
            let versions = decode_int_list(row.get("node_ref_versions"));
            if node_ids.len() != coordinates.len() || node_ids.len() != versions.len() {
                return None;
            }
            let node_refs = node_ids
                .iter()
                .zip(coordinates.iter().zip(versions.iter()))
                .map(|(node_id, (coordinate, version))| OsmNodeRef {
                    id: *node_id,
                    latitude: coordinate[0],
                    longitude: coordinate[1],
                    version: (*version).max(0) as u32,
                    tags: node_tags.get(&node_id.to_string()).cloned().unwrap_or_default(),
                })
                .collect();
            Some(OsmSeedElement {
                osm_type,
                osm_id: row_i64(row, "osm_id")?,
                version: row_i64(row, "version").unwrap_or(0).max(0) as u32,
                changeset: row_i64(row, "changeset").unwrap_or(0),
                tags,
                feature_class,
                latitude: row_f64(row, "lat")?,
                longitude: row_f64(row, "lon")?,
                node_refs,
                protected_node_ids: decode_int_list(row.get("protected_node_ids")),
                relation_ids: decode_int_list(row.get("relation_ids")),
                is_area: row_bool(row, "is_area").unwrap_or(false),
            })
        })
        .collect();
    elements.sort_by_key(|element| (element.osm_type, element.osm_id));
    Ok(elements)
}

/// `{element_count, fetched_at, source_url}` of the cached OSM data, or `None` before a fetch.
pub fn osm_seed_summary(database: &Database, map_id: &str) -> GraphResult<Option<JsonValue>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (s:OsmSeed {osm_map_id: $osm_map_id}) \
         RETURN count(s) AS total, max(s.fetched_at) AS fetched_at, max(s.source_url) AS source_url",
        &map_params(map_id),
    )?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let total = row_i64(row, "total").unwrap_or(0);
    let fetched_at = row_i64(row, "fetched_at");
    if total == 0 && fetched_at.is_none() {
        return Ok(None);
    }
    Ok(Some(json!({
        "element_count": total,
        "fetched_at": fetched_at,
        "source_url": row_string(row, "source_url"),
    })))
}

/// The map's POIs and drawn path edges, as the comparison sees them.
pub fn load_conflation_features(database: &Database, map_id: &str) -> GraphResult<(Vec<TrailGraphPoi>, Vec<TrailGraphPath>)> {
    let pois = load_map_pois(database, map_id)?
        .into_iter()
        .map(|poi| TrailGraphPoi {
            id: poi.id,
            name: poi.name,
            name_en: poi.name_en,
            category: poi.category,
            latitude: poi.latitude,
            longitude: poi.longitude,
            source: poi.source,
        })
        .collect();

    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (a)-[r]->(b) \
         WHERE (a.scn = $scn OR a.map_id = $scn) AND (b.scn = $scn OR b.map_id = $scn) \
           AND type(r) IN ['PATH_TO', 'PATH', 'SKI_RUN', 'LIFT_TO'] \
         RETURN r.id AS id, type(r) AS edge_type, r.kind AS kind, r.difficulty AS difficulty, \
                r.step_free AS step_free, r.bridged AS bridged, r.source AS source, \
                a.id AS from_id, b.id AS to_id, a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, \
                r.mid AS mid",
        &map_params(map_id),
    )?;
    let all_ids: HashSet<String> = rows.iter().filter_map(|row| row_string(row, "id")).collect();
    let mut paths = Vec::new();
    for row in &rows {
        let Some(id) = row_string(row, "id") else {
            continue;
        };
        // One direction of each bidirectional pair.
        if id.strip_suffix("-rev").is_some_and(|forward| all_ids.contains(forward)) {
            continue;
        }
        let (Some(from_lat), Some(from_lon), Some(to_lat), Some(to_lon)) =
            (row_f64(row, "a_lat"), row_f64(row, "a_lon"), row_f64(row, "b_lat"), row_f64(row, "b_lon"))
        else {
            continue;
        };
        let edge_type = row_string(row, "edge_type").unwrap_or_default();
        if !PATH_EDGE_TYPES.contains(&edge_type.as_str()) {
            continue;
        }
        let mut polyline = vec![(from_lat, from_lon)];
        polyline.extend(decode_midpoint_list(row.get("mid")).into_iter().map(|pair| (pair[0], pair[1])));
        polyline.push((to_lat, to_lon));
        paths.push(TrailGraphPath {
            id,
            edge_type,
            kind: row_string(row, "kind").unwrap_or_default(),
            difficulty: row_string(row, "difficulty").unwrap_or_default(),
            is_step_free: row_bool(row, "step_free"),
            is_bridged: row_bool(row, "bridged").unwrap_or(false),
            from_id: row_string(row, "from_id").unwrap_or_default(),
            to_id: row_string(row, "to_id").unwrap_or_default(),
            polyline,
            source: row_string(row, "source"),
        });
    }
    paths.sort_by(|left, right| left.id.cmp(&right.id));
    Ok((pois, paths))
}

/// Edge ids an item's properties are written to: each forward id and its `-rev` twin.
fn edge_ids_with_reverse(item: &MergeItem) -> Vec<String> {
    item.trailgraph_ids
        .iter()
        .flat_map(|id| [id.clone(), format!("{id}-rev")])
        .collect()
}

fn property_row(reviewed: &ReviewedItem) -> JsonValue {
    let item = &reviewed.item;
    json!({
        "status": reviewed.effective_status().as_str(),
        "osm_type": item.osm.as_ref().map(|reference| reference.osm_type.as_str()),
        "osm_id": item.osm.as_ref().map(|reference| reference.osm_id),
        "osm_version": item.osm.as_ref().map(|reference| reference.version),
        "summary": serde_json::to_string(item).unwrap_or_default(),
        "removal_action": reviewed.review.removal_action.as_str(),
        "review": reviewed.review.decision.as_str(),
        "review_json": serde_json::to_string(&reviewed.review).unwrap_or_default(),
    })
}

/// `SET` of the merge properties of `target` from `$by_id[target.id]`.
fn set_clause(target: &str) -> String {
    let assignments: Vec<String> = [
        ("osm_status", "status"),
        ("osm_type", "osm_type"),
        ("osm_id", "osm_id"),
        ("osm_version", "osm_version"),
        ("osm_diff_summary", "summary"),
        ("removal_action", "removal_action"),
        ("osm_review", "review"),
        ("osm_review_json", "review_json"),
    ]
    .iter()
    .map(|(property, field)| format!("{target}.{property} = $by_id[{target}.id].{field}"))
    .collect();
    format!("SET {}", assignments.join(", "))
}

/// Write `items` to their POIs, edges and removal candidates, after clearing the map's earlier
/// comparison. `tolerance_m` is kept on the `:MapRecord` for later comparisons.
pub fn save_merge_review(database: &Database, map_id: &str, items: &[ReviewedItem], tolerance_m: f64) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let clear_properties = "osm_status, {target}.osm_type, {target}.osm_id, {target}.osm_version, {target}.osm_diff_summary, \
         {target}.removal_action, {target}.osm_review, {target}.osm_review_json";
    connection
        .query_with_params(
            &format!(
                "MATCH (p:POI) WHERE (p.scn = $scn OR p.map_id = $scn) AND p.osm_status IS NOT NULL REMOVE p.{}",
                clear_properties.replace("{target}", "p")
            ),
            map_params(map_id),
        )
        .map_err(to_error_string)?;
    connection
        .query_with_params(
            &format!(
                "MATCH (a)-[r]->(b) WHERE (a.scn = $scn OR a.map_id = $scn) AND r.osm_status IS NOT NULL REMOVE r.{}",
                clear_properties.replace("{target}", "r")
            ),
            map_params(map_id),
        )
        .map_err(to_error_string)?;
    connection
        .query_with_params(
            "MATCH (c:OsmRemovalCandidate {osm_map_id: $osm_map_id}) DETACH DELETE c",
            map_params(map_id),
        )
        .map_err(to_error_string)?;
    write_items(&mut connection, map_id, items)?;

    let mut record_params = map_params(map_id);
    record_params.insert("tolerance_m".into(), Value::Float(tolerance_m));
    connection
        .query_with_params("MATCH (m:MapRecord {id: $scn}) SET m.osm_tolerance_m = $tolerance_m", record_params)
        .map_err(to_error_string)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(())
}

fn write_items(connection: &mut Connection, map_id: &str, items: &[ReviewedItem]) -> GraphResult<()> {
    let mut poi_rows = Vec::new();
    let mut edge_rows = Vec::new();
    let mut candidate_rows = Vec::new();
    for reviewed in items {
        let item = &reviewed.item;
        let mut row = property_row(reviewed);
        if item.item_id.starts_with("poi:") {
            if let Some(poi_id) = item.trailgraph_ids.first() {
                poi_rows.push((poi_id.clone(), row));
            }
        } else if item.item_id.starts_with("osm:") {
            row["id"] = json!(format!("osm-removal:{map_id}:{}", &item.item_id["osm:".len()..]));
            row["name"] = json!(item.name);
            row["lat"] = json!(item.latitude);
            row["lon"] = json!(item.longitude);
            candidate_rows.push(row);
        } else {
            for edge_id in edge_ids_with_reverse(item) {
                edge_rows.push((edge_id, row.clone()));
            }
        }
    }
    write_by_id(
        connection,
        map_id,
        "MATCH (p:POI) WHERE (p.scn = $scn OR p.map_id = $scn)",
        "p",
        &set_clause("p"),
        poi_rows,
    )?;
    write_by_id(
        connection,
        map_id,
        "MATCH (a)-[r]->(b) WHERE (a.scn = $scn OR a.map_id = $scn)",
        "r",
        &set_clause("r"),
        edge_rows,
    )?;
    let existing_candidates: Vec<(String, JsonValue)> = candidate_rows
        .iter()
        .filter_map(|row| row["id"].as_str().map(|id| (id.to_string(), JsonValue::Null)))
        .collect();
    write_by_id(
        connection,
        map_id,
        "MATCH (c:OsmRemovalCandidate) WHERE c.osm_map_id = $osm_map_id",
        "c",
        "DETACH DELETE c",
        existing_candidates,
    )?;
    run_batched(
        connection,
        "UNWIND $rows AS row CREATE (:OsmRemovalCandidate {id: row.id, osm_map_id: $osm_map_id, name: row.name, \
         lat: row.lat, lon: row.lon, osm_status: row.status, osm_type: row.osm_type, osm_id: row.osm_id, \
         osm_version: row.osm_version, osm_diff_summary: row.summary, removal_action: row.removal_action, \
         osm_review: row.review, osm_review_json: row.review_json})",
        map_id,
        candidate_rows,
    )?;
    Ok(())
}

/// Write one reviewed item back (its decision, and its proposal if it changed).
pub fn save_reviewed_items(database: &Database, map_id: &str, items: &[ReviewedItem]) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    write_items(&mut connection, map_id, items)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(())
}

/// The stored comparison of `map_id`, in review order.
pub fn load_merge_review(database: &Database, map_id: &str) -> GraphResult<Vec<ReviewedItem>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let params = map_params(map_id);
    let mut rows = query_to_row_maps(
        &mut connection,
        "MATCH (p:POI) WHERE (p.scn = $scn OR p.map_id = $scn) AND p.osm_status IS NOT NULL \
         RETURN p.osm_diff_summary AS summary, p.osm_review_json AS review_json",
        &params,
    )?;
    rows.extend(query_to_row_maps(
        &mut connection,
        "MATCH (a)-[r]->(b) WHERE (a.scn = $scn OR a.map_id = $scn) AND r.osm_status IS NOT NULL \
         RETURN r.osm_diff_summary AS summary, r.osm_review_json AS review_json",
        &params,
    )?);
    rows.extend(query_to_row_maps(
        &mut connection,
        "MATCH (c:OsmRemovalCandidate {osm_map_id: $osm_map_id}) \
         RETURN c.osm_diff_summary AS summary, c.osm_review_json AS review_json",
        &params,
    )?);
    let mut seen = HashSet::new();
    let mut items: Vec<ReviewedItem> = rows
        .iter()
        .filter_map(|row| {
            let item: MergeItem = serde_json::from_str(&row_string(row, "summary")?).ok()?;
            let review: ItemReview = row_string(row, "review_json")
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            seen.insert(item.item_id.clone()).then_some(ReviewedItem { item, review })
        })
        .collect();
    items.sort_by(|left, right| merge_item_order(&left.item, &right.item));
    Ok(items)
}

/// The match distance of the last comparison, if any.
pub fn stored_osm_tolerance(database: &Database, map_id: &str) -> GraphResult<Option<f64>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord {id: $scn}) RETURN m.osm_tolerance_m AS tolerance_m",
        &map_params(map_id),
    )?;
    Ok(rows.first().and_then(|row| row_f64(row, "tolerance_m")))
}

/// Move a POI to a position logged in the field: `source = 'survey'`, re-snapped onto the paths.
pub fn move_poi_to_survey_position(
    database: &Database,
    map_id: &str,
    poi_id: &str,
    latitude: f64,
    longitude: f64,
    accuracy_m: Option<f64>,
) -> GraphResult<()> {
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return Err("survey position out of range".into());
    }
    let mut connection = database.connect().map_err(to_error_string)?;
    let record = load_map_record_from_connection(&mut connection, map_id)?
        .ok_or_else(|| format!("map '{map_id}' not found"))?;
    let mut params = map_params(map_id);
    params.insert("poi_id".into(), str_param(poi_id));
    let found = query_to_row_maps(
        &mut connection,
        "MATCH (p:POI {id: $poi_id}) WHERE p.scn = $scn OR p.map_id = $scn RETURN count(p) AS total",
        &params,
    )?;
    if found.first().and_then(|row| row_i64(row, "total")).unwrap_or(0) == 0 {
        return Err(format!("POI '{poi_id}' not found on map '{map_id}'"));
    }
    for cypher in [
        "MATCH (p:POI {id: $poi_id})-[r:SNAPPED_TO]->() DELETE r",
        "MATCH (p:POI {id: $poi_id})-[r:PATH_TO]->() WHERE r.kind = 'poi_snap' DELETE r",
        "MATCH ()-[r:PATH_TO]->(p:POI {id: $poi_id}) WHERE r.kind = 'poi_snap' DELETE r",
    ] {
        connection.query_with_params(cypher, params.clone()).map_err(to_error_string)?;
    }
    let (pixel_x, pixel_y) = record.transform.inverse((latitude, longitude));
    params.insert("lat".into(), Value::Float(latitude));
    params.insert("lon".into(), Value::Float(longitude));
    params.insert("px_x".into(), Value::Float(pixel_x));
    params.insert("px_y".into(), Value::Float(pixel_y));
    params.insert(
        "accuracy_m".into(),
        accuracy_m.filter(|value| value.is_finite() && *value >= 0.0).map(Value::Float).unwrap_or(Value::Null),
    );
    connection
        .query_with_params(
            "MATCH (p:POI {id: $poi_id}) SET p.lat = $lat, p.lon = $lon, p.px_x = $px_x, p.px_y = $px_y, \
             p.source = 'survey', p.survey_accuracy_m = $accuracy_m, p.snapped = false",
            params,
        )
        .map_err(to_error_string)?;
    snap_unsnapped_pois_in_connection(
        &mut connection,
        map_id,
        Some(&record.transform),
        PoiSnapPolicy::manual(DEFAULT_MANUAL_POI_SNAP_METERS),
        "survey",
    )?;
    rebuild_near_links_in_connection(&mut connection, map_id, DEFAULT_NEAR_RADIUS_METERS)?;
    sync_map_record_counts(&mut connection, map_id)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(())
}

/// Record a finished upload: the uploaded items become `uploaded` (created ones learn their
/// new OSM ids), the changeset is logged, and the cached OSM elements it changed are dropped,
/// since their versions are stale (fetch OSM again to compare against the new state).
#[allow(clippy::too_many_arguments)]
pub fn record_osm_upload(
    database: &Database,
    map_id: &str,
    items: &[ReviewedItem],
    change_set: &OsmChangeSet,
    outcome: &OsmUploadOutcome,
    target: &str,
    changeset_comment: &str,
    uploaded_at: i64,
) -> GraphResult<Vec<ReviewedItem>> {
    let new_ids: HashMap<(OsmElementType, i64), (Option<i64>, Option<u32>)> = outcome
        .diff_result
        .iter()
        .map(|entry| ((entry.osm_type, entry.old_id), (entry.new_id, entry.new_version)))
        .collect();
    let uploaded_ids: HashSet<&str> = change_set.item_ids.iter().map(String::as_str).collect();
    let mut updated = Vec::new();
    for reviewed in items {
        if !uploaded_ids.contains(reviewed.item.item_id.as_str()) {
            continue;
        }
        let mut reviewed = reviewed.clone();
        if let Some(&(osm_type, placeholder_id)) = change_set.created_elements.get(&reviewed.item.item_id) {
            if let Some(&(Some(new_id), new_version)) = new_ids.get(&(osm_type, placeholder_id)) {
                reviewed.item.osm = Some(OsmReference {
                    osm_type,
                    osm_id: new_id,
                    version: new_version.unwrap_or(1),
                });
            }
        } else if let Some(reference) = reviewed.item.osm.as_mut()
            && let Some(&(_, Some(new_version))) = new_ids.get(&(reference.osm_type, reference.osm_id))
        {
            reference.version = new_version;
        }
        reviewed.review.decision = ReviewDecision::Uploaded;
        updated.push(reviewed);
    }

    let mut connection = database.connect().map_err(to_error_string)?;
    write_items(&mut connection, map_id, &updated)?;

    let touched_nodes: HashSet<i64> = change_set
        .modified_nodes
        .iter()
        .chain(change_set.deleted_nodes.iter())
        .map(|node| node.id)
        .collect();
    let touched_ways: HashSet<i64> = change_set
        .modified_ways
        .iter()
        .chain(change_set.deleted_ways.iter())
        .map(|way| way.id)
        .collect();
    let stale_keys: Vec<(String, JsonValue)> = load_osm_seed(database, map_id)?
        .into_iter()
        .filter(|element| match element.osm_type {
            OsmElementType::Node => touched_nodes.contains(&element.osm_id),
            OsmElementType::Way => {
                touched_ways.contains(&element.osm_id) || element.node_refs.iter().any(|node| touched_nodes.contains(&node.id))
            }
        })
        .map(|element| (format!("osm-seed:{map_id}:{}", element.key()), JsonValue::Null))
        .collect();
    write_by_id(
        &mut connection,
        map_id,
        "MATCH (s:OsmSeed) WHERE s.osm_map_id = $osm_map_id",
        "s",
        "DETACH DELETE s",
        stale_keys,
    )?;

    let counts = change_set.counts();
    let mut params = map_params(map_id);
    params.insert("changeset_id".into(), Value::Int(outcome.changeset_id));
    params.insert("record_id".into(), str_param(&format!("osm-changeset:{map_id}:{}", outcome.changeset_id)));
    params.insert("target".into(), str_param(target));
    params.insert("api_base_url".into(), str_param(&outcome.api_base_url));
    params.insert("comment".into(), str_param(changeset_comment));
    params.insert("uploaded_at".into(), Value::Int(uploaded_at));
    params.insert("created".into(), Value::Int(counts["create"].as_i64().unwrap_or(0)));
    params.insert("modified".into(), Value::Int(counts["modify"].as_i64().unwrap_or(0)));
    params.insert("deleted".into(), Value::Int(counts["delete"].as_i64().unwrap_or(0)));
    connection
        .query_with_params(
            "CREATE (:OsmChangeset {id: $record_id, osm_map_id: $osm_map_id, changeset_id: $changeset_id, \
             target: $target, api_base_url: $api_base_url, comment: $comment, uploaded_at: $uploaded_at, \
             created: $created, modified: $modified, deleted: $deleted})",
            params.clone(),
        )
        .map_err(to_error_string)?;
    connection
        .query_with_params("MATCH (m:MapRecord {id: $scn}) SET m.osm_changeset_id = $changeset_id", params)
        .map_err(to_error_string)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(updated)
}

/// Uploads of `map_id`, newest first.
pub fn list_osm_changesets(database: &Database, map_id: &str) -> GraphResult<Vec<JsonValue>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (c:OsmChangeset {osm_map_id: $osm_map_id}) \
         RETURN c.changeset_id AS changeset_id, c.target AS target, c.api_base_url AS api_base_url, \
                c.comment AS comment, c.uploaded_at AS uploaded_at, c.created AS created, \
                c.modified AS modified, c.deleted AS deleted \
         ORDER BY c.uploaded_at DESC",
        &map_params(map_id),
    )?;
    Ok(rows
        .iter()
        .map(|row| {
            let changeset_id = row_i64(row, "changeset_id");
            let api_base_url = row_string(row, "api_base_url").unwrap_or_default();
            json!({
                "changeset_id": changeset_id,
                "target": row_string(row, "target"),
                "url": changeset_id.map(|id| format!("{api_base_url}/changeset/{id}").replace("://api.", "://www.")),
                "comment": row_string(row, "comment"),
                "uploaded_at": row_i64(row, "uploaded_at"),
                "created": row_i64(row, "created"),
                "modified": row_i64(row, "modified"),
                "deleted": row_i64(row, "deleted"),
            })
        })
        .collect())
}

/// Delete every OSM record of `map_id` (with the map).
pub(super) fn delete_osm_records_in_connection(connection: &mut Connection, map_id: &str) -> GraphResult<()> {
    for label in ["OsmSeed", "OsmRemovalCandidate", "OsmChangeset"] {
        connection
            .query_with_params(
                &format!("MATCH (record:{label} {{osm_map_id: $osm_map_id}}) DETACH DELETE record"),
                map_params(map_id),
            )
            .map_err(to_error_string)?;
    }
    Ok(())
}

/// Fold the OSM places of `seed` into `map_record`'s POIs (`osm_import::plan_osm_poi_import`):
/// fill the names OSM gives matched POIs, then create the unmatched places as `source = 'osm'`
/// POIs and snap them onto the paths like hand-placed ones (OSM positions are surveyed).
pub fn merge_osm_pois_into_map(
    database: &Database,
    map_record: &MapRecord,
    seed: &[OsmSeedElement],
    tolerance_m: f64,
) -> GraphResult<OsmPoiImport> {
    let existing: Vec<TrailGraphPoi> = load_map_pois(database, &map_record.id)?
        .into_iter()
        .map(|poi| TrailGraphPoi {
            id: poi.id,
            name: poi.name,
            name_en: poi.name_en,
            category: poi.category,
            latitude: poi.latitude,
            longitude: poi.longitude,
            source: poi.source,
        })
        .collect();
    let rectification = super::types_and_helpers::load_map_rectification(database, &map_record.id)?;
    let footprint = MapFootprint {
        transform: &map_record.transform,
        width: map_record.image_width.max(1) as f64,
        height: map_record.image_height.max(1) as f64,
        rectification: rectification.as_ref(),
    };
    let import = plan_osm_poi_import(&map_record.id, &existing, seed, &footprint, tolerance_m);
    if !import.name_fills.is_empty() {
        let mut connection = database.connect().map_err(to_error_string)?;
        let rows: Vec<(String, JsonValue)> = import
            .name_fills
            .iter()
            .map(|fill| (fill.poi_id.clone(), json!({"name": fill.name, "name_en": fill.name_en})))
            .collect();
        write_by_id(
            &mut connection,
            &map_record.id,
            "MATCH (p:POI) WHERE (p.scn = $scn OR p.map_id = $scn)",
            "p",
            "SET p.name = coalesce($by_id[p.id].name, p.name), p.name_en = coalesce($by_id[p.id].name_en, p.name_en)",
            rows,
        )?;
    }
    if !import.new_pois.is_empty() {
        let new_pois: Vec<RetainedPoi> = import
            .new_pois
            .iter()
            .map(|poi| RetainedPoi {
                id: poi.id.clone(),
                name: poi.name.clone(),
                name_en: poi.name_en.clone(),
                category: poi.category.clone(),
                latitude: poi.latitude,
                longitude: poi.longitude,
                pixel_x: None,
                pixel_y: None,
                is_goal: false,
                source: Some(OSM_SOURCE.to_string()),
            })
            .collect();
        restore_and_snap_map_pois(database, map_record, &new_pois)?;
    } else {
        database.checkpoint().map_err(to_error_string)?;
    }
    Ok(import)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::parse_overpass_json;

    #[test]
    fn seed_round_trips_through_relatedb_and_stays_out_of_the_map() {
        let database = Database::open(":memory:").expect("open in-memory RelateDB");
        let reply = r#"{"elements": [
            {"type": "node", "id": 11, "lat": 36.75, "lon": 138.10, "version": 2, "changeset": 5},
            {"type": "node", "id": 12, "lat": 36.76, "lon": 138.10, "version": 4, "changeset": 5, "tags": {"aerialway": "pylon"}},
            {"type": "node", "id": 20, "lat": 36.751, "lon": 138.101, "version": 3, "changeset": 6, "tags": {"amenity": "toilets", "name": "北トイレ"}},
            {"type": "way", "id": 60, "nodes": [11, 12], "version": 9, "changeset": 7, "tags": {"aerialway": "chair_lift", "name": "第5リフト"}},
            {"type": "way", "id": 61, "nodes": [12, 11], "version": 1, "changeset": 8, "tags": {"highway": "track"}},
            {"type": "relation", "id": 900, "members": [{"type": "way", "ref": 60, "role": ""}]}
        ]}"#;
        let elements = parse_overpass_json(reply).expect("parse");
        assert_eq!(store_osm_seed(&database, "map-x", &elements, 1_765_000_000, "https://overpass.test").unwrap(), 3);
        let loaded = load_osm_seed(&database, "map-x").unwrap();
        assert_eq!(loaded, elements);
        let summary = osm_seed_summary(&database, "map-x").unwrap().expect("summary");
        assert_eq!(summary["element_count"], 3);
        assert!(osm_seed_summary(&database, "other").unwrap().is_none());

        let mut connection = database.connect().unwrap();
        let map_scoped = query_to_row_maps(
            &mut connection,
            "MATCH (n) WHERE n.scn = 'map-x' OR n.map_id = 'map-x' RETURN count(n) AS total",
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(row_i64(&map_scoped[0], "total"), Some(0), "OSM data is never part of the map");
        delete_osm_records_in_connection(&mut connection, "map-x").unwrap();
        assert!(load_osm_seed(&database, "map-x").unwrap().is_empty());
    }
}
