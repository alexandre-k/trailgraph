//! Portable map bundles (`.trailgraph.json`) for sharing maps between devices.
//!
//! `export_map_bundle_entry` copies a saved map's `:MapRecord` and its whole scoped
//! subgraph (`:POI`, `:Junction`, every path relationship) with all properties, so the
//! format follows the schema without a hand-kept field list. `:NEAR` links are left out:
//! they are derived data and are rebuilt after an import.
//!
//! `import_map_bundle_entry` merges one exported map into the local database and never
//! deletes or overwrites local data:
//! - an unknown map id is created as is;
//! - the same map (same id, `created_at` and name) is merged: local nodes and
//!   relationships are kept unchanged, only missing ones are added;
//! - a different map that happens to use the same id is imported under a fresh id
//!   (`{id}-import-N`), with node and edge ids rewritten into that namespace;
//! - a node id that already belongs to another map is renamed instead of reused.

use super::poi_snap::sync_map_record_counts;
use super::proximity::{rebuild_near_links_in_connection, DEFAULT_NEAR_RADIUS_METERS, NEAR_RELATIONSHIP_TYPE};
use super::types_and_helpers::{
    json_to_relate_value, query_to_row_maps, relate_value_to_json, row_i64, row_string, str_param,
    to_error_string, GraphResult,
};
use relate::{Connection, Database, Value};
use serde::Serialize;
use serde_json::{json, Map as JsonMap, Value as JsonValue};
use std::collections::{BTreeMap, HashMap, HashSet};

/// `format` field of a share bundle.
pub const SHARE_BUNDLE_FORMAT: &str = "trailgraph.share";
/// Version of the share bundle layout.
pub const SHARE_BUNDLE_VERSION: i64 = 1;

const MAP_RECORD_LABEL: &str = "MapRecord";

/// One exported map before its image is attached.
pub struct MapExport {
    /// `:MapRecord` id of the exported map in the database it was read from.
    pub map_id: String,
    /// Bundle entry: `map`, `nodes`, `relationships`, `counts`.
    pub entry: JsonValue,
    /// Stored image path relative to `$DATA_DIR`, if the map has one.
    pub image_path: Option<String>,
    /// A rectified map's original photo, relative to `$DATA_DIR`, if stored.
    pub original_image_path: Option<String>,
}

/// What importing one bundle entry changed.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ImportedMapSummary {
    /// Local id the map was imported as.
    pub map_id: String,
    /// Id the map had in the bundle.
    pub source_map_id: String,
    pub name: String,
    /// The bundle's map was already present and was merged into it.
    pub merged_into_existing: bool,
    /// The bundle's id was taken by a different local map, so a new id was used.
    pub renamed: bool,
    pub pois_added: usize,
    pub junctions_added: usize,
    pub other_nodes_added: usize,
    /// Nodes already present locally, kept unchanged.
    pub nodes_kept: usize,
    pub relationships_added: usize,
    /// Relationships between two nodes that were already present, kept as they are locally.
    pub relationships_kept: usize,
    /// Entries that could not be imported (bad label, missing endpoint, …).
    pub skipped: usize,
    /// Where the caller should write the bundle's image (relative to `$DATA_DIR`), when the
    /// imported map has no image yet.
    #[serde(skip)]
    pub image_path_to_write: Option<String>,
    /// Where the caller should write the bundle's `original_image` (a rectified map's original
    /// photo), when the map is imported as a new record.
    #[serde(skip)]
    pub original_image_path_to_write: Option<String>,
}

fn is_cypher_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    matches!(characters.next(), Some(first) if first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// Map ids become file names (`maps/{id}.jpg`), so only a safe character set is kept.
fn sanitize_map_id(raw_id: &str) -> String {
    let cleaned: String = raw_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "imported-map".to_string()
    } else {
        trimmed.chars().take(96).collect()
    }
}

/// Properties of the OpenStreetMap review (`osm_store.rs`): they belong to the device whose
/// `:OsmSeed` cache they were compared with, so share bundles never carry them.
const OSM_MERGE_PROPERTY_KEYS: [&str; 10] = [
    "osm_status",
    "osm_type",
    "osm_id",
    "osm_version",
    "osm_diff_summary",
    "removal_action",
    "osm_review",
    "osm_review_json",
    "osm_tolerance_m",
    "osm_changeset_id",
];

fn strip_osm_merge_properties(properties: &mut JsonMap<String, JsonValue>) {
    for key in OSM_MERGE_PROPERTY_KEYS {
        properties.remove(key);
    }
}

fn node_properties_json(value: &Value) -> Option<(Vec<String>, JsonMap<String, JsonValue>)> {
    let node_json = relate_value_to_json(value);
    let labels = node_json
        .get("labels")?
        .as_array()?
        .iter()
        .filter_map(|label| label.as_str().map(str::to_string))
        .collect();
    let properties = node_json.get("properties")?.as_object()?.clone();
    Some((labels, properties))
}

fn relationship_properties_json(value: &Value) -> JsonMap<String, JsonValue> {
    relate_value_to_json(value)
        .get("properties")
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default()
}

/// Export a saved map as a share-bundle entry. `None` when no `:MapRecord` has that id.
pub fn export_map_bundle_entry(database: &Database, map_id: &str) -> GraphResult<Option<MapExport>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));

    let record_rows = query_to_row_maps(
        &mut connection,
        "MATCH (m:MapRecord {id: $id}) RETURN m AS record",
        &params,
    )?;
    let Some((_, mut record_properties)) = record_rows
        .first()
        .and_then(|row| row.get("record"))
        .and_then(node_properties_json)
    else {
        return Ok(None);
    };
    strip_osm_merge_properties(&mut record_properties);
    let image_path = record_properties
        .remove("image_path")
        .and_then(|path| path.as_str().map(str::to_string))
        .filter(|path| !path.trim().is_empty());
    let original_image_path = record_properties
        .remove("original_image_path")
        .and_then(|path| path.as_str().map(str::to_string))
        .filter(|path| !path.trim().is_empty());

    let node_rows = query_to_row_maps(
        &mut connection,
        "MATCH (n) WHERE n.scn = $id OR n.map_id = $id RETURN n AS node",
        &params,
    )?;
    let mut nodes = Vec::new();
    let mut poi_count = 0usize;
    let mut junction_count = 0usize;
    for row in &node_rows {
        let Some((labels, mut properties)) = row.get("node").and_then(node_properties_json) else {
            continue;
        };
        strip_osm_merge_properties(&mut properties);
        if labels.iter().any(|label| label == MAP_RECORD_LABEL) {
            continue;
        }
        if labels.iter().any(|label| label == "POI") {
            poi_count += 1;
        } else if labels.iter().any(|label| label == "Junction") {
            junction_count += 1;
        }
        nodes.push(json!({ "labels": labels, "properties": properties }));
    }

    let relationship_rows = query_to_row_maps(
        &mut connection,
        "MATCH (a)-[r]->(b) WHERE a.scn = $id OR a.map_id = $id \
         RETURN a.id AS from_id, b.id AS to_id, type(r) AS relationship_type, r AS relationship",
        &params,
    )?;
    let mut relationships = Vec::new();
    for row in &relationship_rows {
        let (Some(from_id), Some(to_id), Some(relationship_type)) = (
            row_string(row, "from_id"),
            row_string(row, "to_id"),
            row_string(row, "relationship_type"),
        ) else {
            continue;
        };
        if relationship_type == NEAR_RELATIONSHIP_TYPE {
            continue;
        }
        let mut properties = row
            .get("relationship")
            .map(relationship_properties_json)
            .unwrap_or_default();
        strip_osm_merge_properties(&mut properties);
        relationships.push(json!({
            "type": relationship_type,
            "from": from_id,
            "to": to_id,
            "properties": properties,
        }));
    }

    let entry = json!({
        "map": record_properties,
        "counts": {
            "pois": poi_count,
            "junctions": junction_count,
            "nodes": nodes.len(),
            "relationships": relationships.len(),
        },
        "nodes": nodes,
        "relationships": relationships,
    });
    Ok(Some(MapExport { map_id: map_id.to_string(), entry, image_path, original_image_path }))
}

/// Cypher property map literal `{key: $prefix0, …}` and its parameters. Keys that are not
/// plain identifiers and null values are dropped.
fn property_literal(
    properties: &JsonMap<String, JsonValue>,
    parameter_prefix: &str,
    parameters: &mut BTreeMap<String, Value>,
) -> String {
    let mut assignments = Vec::new();
    for (property_index, (key, value)) in properties.iter().enumerate() {
        if value.is_null() || !is_cypher_identifier(key) {
            continue;
        }
        let parameter_name = format!("{parameter_prefix}{property_index}");
        parameters.insert(parameter_name.clone(), json_to_relate_value(value));
        assignments.push(format!("{key}: ${parameter_name}"));
    }
    format!("{{{}}}", assignments.join(", "))
}

struct ExistingRecord {
    created_at: Option<i64>,
    name: Option<String>,
    image_path: Option<String>,
}

fn load_existing_record(connection: &mut Connection, map_id: &str) -> GraphResult<Option<ExistingRecord>> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(map_id));
    let rows = query_to_row_maps(
        connection,
        "MATCH (m:MapRecord {id: $id}) RETURN m.created_at AS created_at, m.name AS name, m.image_path AS image_path",
        &params,
    )?;
    Ok(rows.first().map(|row| ExistingRecord {
        created_at: row_i64(row, "created_at"),
        name: row_string(row, "name"),
        image_path: row_string(row, "image_path").filter(|path| !path.trim().is_empty()),
    }))
}

/// Map id owning node `node_id`, if such a node exists (`""` for unscoped nodes).
fn node_owner(connection: &mut Connection, node_id: &str) -> GraphResult<Option<String>> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(node_id));
    let rows = query_to_row_maps(
        connection,
        "MATCH (n {id: $id}) RETURN n.scn AS scn, n.map_id AS map_id LIMIT 1",
        &params,
    )?;
    Ok(rows.first().map(|row| {
        row_string(row, "scn")
            .or_else(|| row_string(row, "map_id"))
            .unwrap_or_default()
    }))
}

fn relationship_id_exists(connection: &mut Connection, relationship_id: &str) -> GraphResult<bool> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(relationship_id));
    let rows = query_to_row_maps(
        connection,
        "MATCH ()-[r {id: $id}]->() RETURN count(r) AS total",
        &params,
    )?;
    Ok(rows.first().and_then(|row| row_i64(row, "total")).unwrap_or(0) > 0)
}

/// Rewrite an id from the bundle's map namespace into `target_map_id`'s.
fn rewrite_id(original_id: &str, source_map_id: &str, target_map_id: &str) -> String {
    if source_map_id == target_map_id {
        return original_id.to_string();
    }
    match original_id.strip_prefix(source_map_id) {
        Some(rest) if rest.starts_with('-') || rest.starts_with('_') => format!("{target_map_id}{rest}"),
        _ => format!("{target_map_id}-{original_id}"),
    }
}

/// Merge one bundle entry (`map`, `nodes`, `relationships`) into the local database.
/// `has_image` says whether the bundle carries the map image.
pub fn import_map_bundle_entry(
    database: &Database,
    entry: &JsonValue,
    image_extension: Option<&str>,
) -> GraphResult<ImportedMapSummary> {
    let has_image = image_extension.is_some();
    let image_file = |map_id: &str| format!("maps/{map_id}.{}", image_extension.unwrap_or("jpg"));
    let map_properties = entry
        .get("map")
        .and_then(JsonValue::as_object)
        .ok_or_else(|| "bundle entry has no `map` object".to_string())?;
    let raw_source_id = map_properties
        .get("id")
        .or_else(|| map_properties.get("map_id"))
        .and_then(JsonValue::as_str)
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| "bundle map has no id".to_string())?;
    if map_properties.get("transform_json").and_then(JsonValue::as_str).is_none() {
        return Err(format!("bundle map {raw_source_id} has no calibration transform"));
    }
    let source_map_id = raw_source_id.to_string();
    let safe_source_id = sanitize_map_id(raw_source_id);
    let incoming_created_at = map_properties.get("created_at").and_then(JsonValue::as_i64);
    let incoming_name = map_properties
        .get("name")
        .and_then(JsonValue::as_str)
        .unwrap_or(raw_source_id)
        .to_string();

    let mut connection = database.connect().map_err(to_error_string)?;

    // Decide where the map goes: new, merged into the same map, or under a fresh id.
    let existing = load_existing_record(&mut connection, &safe_source_id)?;
    let (target_map_id, merged_into_existing, renamed) = match &existing {
        None => (safe_source_id.clone(), false, false),
        Some(record)
            if record.created_at == incoming_created_at
                && record.name.as_deref() == Some(incoming_name.as_str()) =>
        {
            (safe_source_id.clone(), true, false)
        }
        Some(_) => {
            let mut suffix = 1usize;
            loop {
                let candidate = format!("{safe_source_id}-import-{suffix}");
                if load_existing_record(&mut connection, &candidate)?.is_none() {
                    break (candidate, false, true);
                }
                suffix += 1;
            }
        }
    };
    // Node and edge ids are written in the bundle's own namespace.
    let id_source = if renamed { source_map_id.as_str() } else { target_map_id.as_str() };

    let mut summary = ImportedMapSummary {
        map_id: target_map_id.clone(),
        source_map_id: source_map_id.clone(),
        name: incoming_name.clone(),
        merged_into_existing,
        renamed,
        ..Default::default()
    };

    if !merged_into_existing {
        let mut record_properties = map_properties.clone();
        record_properties.insert("id".into(), json!(target_map_id));
        record_properties.insert("map_id".into(), json!(target_map_id));
        record_properties.insert(
            "image_path".into(),
            json!(if has_image { image_file(&target_map_id) } else { String::new() }),
        );
        // The original photo travels as `original_image`; without it the stored path would dangle.
        let has_original_image = entry
            .get("original_image")
            .and_then(|image| image.get("base64"))
            .and_then(JsonValue::as_str)
            .is_some_and(|encoded| !encoded.trim().is_empty());
        if has_original_image {
            let original_path = format!("maps/{target_map_id}-original.jpg");
            record_properties.insert("original_image_path".into(), json!(original_path));
            summary.original_image_path_to_write = Some(original_path);
        } else {
            record_properties.remove("original_image_path");
        }
        if renamed {
            record_properties.insert("name".into(), json!(format!("{incoming_name} (imported)")));
            summary.name = format!("{incoming_name} (imported)");
        }
        let mut record_params = BTreeMap::new();
        let literal = property_literal(&record_properties, "record_", &mut record_params);
        connection
            .query_with_params(&format!("CREATE (:MapRecord {literal})"), record_params)
            .map_err(to_error_string)?;
        if has_image {
            summary.image_path_to_write = Some(image_file(&target_map_id));
        }
    } else if has_image && existing.as_ref().is_some_and(|record| record.image_path.is_none()) {
        let image_path = image_file(&target_map_id);
        let mut params = BTreeMap::new();
        params.insert("id".into(), str_param(&target_map_id));
        params.insert("image_path".into(), str_param(&image_path));
        connection
            .query_with_params("MATCH (m:MapRecord {id: $id}) SET m.image_path = $image_path", params)
            .map_err(to_error_string)?;
        summary.image_path_to_write = Some(image_path);
    }

    // Nodes: bundle id -> local id, and which local ids existed before the import.
    let mut local_node_ids: HashMap<String, String> = HashMap::new();
    let mut preexisting_node_ids: HashSet<String> = HashSet::new();
    let empty_list = Vec::new();
    let nodes = entry.get("nodes").and_then(JsonValue::as_array).unwrap_or(&empty_list);
    for node in nodes {
        let labels: Vec<&str> = node
            .get("labels")
            .and_then(JsonValue::as_array)
            .map(|labels| labels.iter().filter_map(JsonValue::as_str).collect())
            .unwrap_or_default();
        let properties = node.get("properties").and_then(JsonValue::as_object);
        let bundle_node_id = properties
            .and_then(|props| props.get("id"))
            .and_then(JsonValue::as_str);
        let (Some(properties), Some(bundle_node_id)) = (properties, bundle_node_id) else {
            summary.skipped += 1;
            continue;
        };
        if labels.is_empty()
            || labels.contains(&MAP_RECORD_LABEL)
            || !labels.iter().all(|label| is_cypher_identifier(label))
        {
            summary.skipped += 1;
            continue;
        }

        let mut local_id = rewrite_id(bundle_node_id, id_source, &target_map_id);
        match node_owner(&mut connection, &local_id)? {
            Some(owner) if owner == target_map_id => {
                // Already here (merging the same map): keep the local node untouched.
                local_node_ids.insert(bundle_node_id.to_string(), local_id.clone());
                preexisting_node_ids.insert(local_id);
                summary.nodes_kept += 1;
                continue;
            }
            Some(_) => {
                // The id belongs to another map: never reuse it.
                let base_id = format!("{target_map_id}-import-{bundle_node_id}");
                local_id = base_id.clone();
                let mut suffix = 2usize;
                while node_owner(&mut connection, &local_id)?.is_some() {
                    local_id = format!("{base_id}-{suffix}");
                    suffix += 1;
                }
            }
            None => {}
        }

        let mut node_properties = properties.clone();
        node_properties.insert("id".into(), json!(local_id));
        node_properties.insert("scn".into(), json!(target_map_id));
        node_properties.insert("map_id".into(), json!(target_map_id));
        let mut node_params = BTreeMap::new();
        let literal = property_literal(&node_properties, "node_", &mut node_params);
        connection
            .query_with_params(&format!("CREATE (:{} {literal})", labels.join(":")), node_params)
            .map_err(to_error_string)?;
        if labels.contains(&"POI") {
            summary.pois_added += 1;
        } else if labels.contains(&"Junction") {
            summary.junctions_added += 1;
        } else {
            summary.other_nodes_added += 1;
        }
        local_node_ids.insert(bundle_node_id.to_string(), local_id);
    }

    let relationships = entry
        .get("relationships")
        .and_then(JsonValue::as_array)
        .unwrap_or(&empty_list);
    for relationship in relationships {
        let relationship_type = relationship.get("type").and_then(JsonValue::as_str).unwrap_or("");
        let from_local = relationship
            .get("from")
            .and_then(JsonValue::as_str)
            .and_then(|from_id| local_node_ids.get(from_id));
        let to_local = relationship
            .get("to")
            .and_then(JsonValue::as_str)
            .and_then(|to_id| local_node_ids.get(to_id));
        let (Some(from_local), Some(to_local)) = (from_local, to_local) else {
            summary.skipped += 1;
            continue;
        };
        if relationship_type == NEAR_RELATIONSHIP_TYPE || !is_cypher_identifier(relationship_type) {
            summary.skipped += 1;
            continue;
        }
        if preexisting_node_ids.contains(from_local) && preexisting_node_ids.contains(to_local) {
            // Both ends were already local: the local wiring between them stays as it is.
            summary.relationships_kept += 1;
            continue;
        }
        let mut relationship_properties = relationship
            .get("properties")
            .and_then(JsonValue::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(bundle_relationship_id) = relationship_properties
            .get("id")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
        {
            let local_relationship_id = rewrite_id(&bundle_relationship_id, id_source, &target_map_id);
            if relationship_id_exists(&mut connection, &local_relationship_id)? {
                summary.relationships_kept += 1;
                continue;
            }
            relationship_properties.insert("id".into(), json!(local_relationship_id));
        }
        if relationship_properties.contains_key("scn") {
            relationship_properties.insert("scn".into(), json!(target_map_id));
        }
        if relationship_properties.contains_key("map_id") {
            relationship_properties.insert("map_id".into(), json!(target_map_id));
        }
        let mut relationship_params = BTreeMap::new();
        relationship_params.insert("from_id".into(), str_param(from_local));
        relationship_params.insert("to_id".into(), str_param(to_local));
        relationship_params.insert("scope".into(), str_param(&target_map_id));
        let literal = property_literal(&relationship_properties, "rel_", &mut relationship_params);
        connection
            .query_with_params(
                &format!(
                    "MATCH (a {{id: $from_id}}), (b {{id: $to_id}}) \
                     WHERE (a.scn = $scope OR a.map_id = $scope) AND (b.scn = $scope OR b.map_id = $scope) \
                     CREATE (a)-[:{relationship_type} {literal}]->(b)"
                ),
                relationship_params,
            )
            .map_err(to_error_string)?;
        summary.relationships_added += 1;
    }

    let added_anything = summary.pois_added
        + summary.junctions_added
        + summary.other_nodes_added
        + summary.relationships_added
        > 0;
    if merged_into_existing && added_anything {
        // A fresh import keeps the exported counts; a merge that added data recounts.
        sync_map_record_counts(&mut connection, &target_map_id)?;
    }
    if !merged_into_existing || added_anything {
        rebuild_near_links_in_connection(&mut connection, &target_map_id, DEFAULT_NEAR_RADIUS_METERS)?;
    }
    database.checkpoint().map_err(to_error_string)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_map(database: &Database, map_id: &str, created_at: i64, name: &str) {
        let mut connection = database.connect().unwrap();
        let statements = [
            format!(
                "CREATE (:MapRecord {{id: '{map_id}', map_id: '{map_id}', name: '{name}', map_type: 'park', created_at: {created_at}, image_width: 100, image_height: 100, center_lat: 36.7, center_lon: 137.83, min_lat: 36.69, max_lat: 36.71, min_lon: 137.82, max_lon: 137.84, transform_json: '{{}}', image_path: 'maps/{map_id}.jpg', vlm_status: 'live', source: 'test', node_count: 2, poi_count: 1, edge_count: 1}})"
            ),
            format!("CREATE (:Junction {{id: '{map_id}-j_0', name: '{map_id}-j_0', kind: 'junction', lat: 36.70, lon: 137.830, scn: '{map_id}', map_id: '{map_id}', hidden: true}})"),
            format!("CREATE (:Junction {{id: '{map_id}-j_1', name: '{map_id}-j_1', kind: 'junction', lat: 36.70, lon: 137.831, scn: '{map_id}', map_id: '{map_id}', hidden: true}})"),
            format!("CREATE (:POI {{id: '{map_id}-poi_1', name: 'Gate', category: 'landmark', lat: 36.7001, lon: 137.8301, scn: '{map_id}', map_id: '{map_id}', hidden: false}})"),
            format!("MATCH (a {{id: '{map_id}-j_0'}}), (b {{id: '{map_id}-j_1'}}) CREATE (a)-[:PATH_TO {{id: '{map_id}-e_0', mid: [36.70, 137.8305], length_m: 89.3, scn: '{map_id}', map_id: '{map_id}'}}]->(b)"),
            format!("MATCH (p {{id: '{map_id}-poi_1'}}), (j {{id: '{map_id}-j_0'}}) CREATE (p)-[:SNAPPED_TO {{dist_m: 12.0, scn: '{map_id}', map_id: '{map_id}'}}]->(j)"),
        ];
        for statement in statements {
            connection.query(&statement).unwrap();
        }
    }

    fn count(database: &Database, cypher: &str) -> i64 {
        let mut connection = database.connect().unwrap();
        let rows = query_to_row_maps(&mut connection, cypher, &BTreeMap::new()).unwrap();
        rows.first().and_then(|row| row_i64(row, "total")).unwrap_or(0)
    }

    #[test]
    fn exports_and_imports_into_an_empty_database() {
        let source = Database::open(":memory:").unwrap();
        seed_map(&source, "map-1", 1000, "Park");
        let export = export_map_bundle_entry(&source, "map-1").unwrap().expect("map exists");
        assert_eq!(export.image_path.as_deref(), Some("maps/map-1.jpg"));
        assert_eq!(export.entry["counts"]["pois"], 1);
        assert_eq!(export.entry["counts"]["junctions"], 2);
        assert_eq!(export.entry["relationships"].as_array().unwrap().len(), 2);
        assert!(export.entry["map"].get("image_path").is_none());

        let target = Database::open(":memory:").unwrap();
        let summary = import_map_bundle_entry(&target, &export.entry, Some("jpg")).unwrap();
        assert_eq!(summary.map_id, "map-1");
        assert!(!summary.renamed && !summary.merged_into_existing);
        assert_eq!((summary.pois_added, summary.junctions_added, summary.relationships_added), (1, 2, 2));
        assert_eq!(summary.image_path_to_write.as_deref(), Some("maps/map-1.jpg"));
        assert_eq!(count(&target, "MATCH ()-[r:PATH_TO {id: 'map-1-e_0'}]->() RETURN count(r) AS total"), 1);
        assert_eq!(count(&target, "MATCH (m:MapRecord {id: 'map-1'}) RETURN m.poi_count AS total"), 1);
        assert_eq!(count(&target, "MATCH (m:MapRecord {id: 'map-1'}) RETURN m.edge_count AS total"), 1);
    }

    #[test]
    fn reimporting_the_same_map_merges_without_duplicates_or_overwrites() {
        let database = Database::open(":memory:").unwrap();
        seed_map(&database, "map-1", 1000, "Park");
        let mut export = export_map_bundle_entry(&database, "map-1").unwrap().unwrap().entry;
        // A local edit that the import must not overwrite.
        database
            .connect()
            .unwrap()
            .query("MATCH (p:POI {id: 'map-1-poi_1'}) SET p.name = 'Local Gate'")
            .unwrap();
        // The remote copy gained one POI.
        export["nodes"].as_array_mut().unwrap().push(json!({
            "labels": ["POI"],
            "properties": {"id": "poi-custom-1-abc", "name": "Remote Cafe", "lat": 36.7002, "lon": 137.8302, "scn": "map-1"}
        }));

        let summary = import_map_bundle_entry(&database, &export, None).unwrap();
        assert!(summary.merged_into_existing);
        assert_eq!(summary.nodes_kept, 3);
        assert_eq!(summary.pois_added, 1);
        assert_eq!(summary.relationships_added, 0);
        assert_eq!(count(&database, "MATCH (p:POI) WHERE p.scn = 'map-1' RETURN count(p) AS total"), 2);
        assert_eq!(count(&database, "MATCH (m:MapRecord) RETURN count(m) AS total"), 1);
        let mut connection = database.connect().unwrap();
        let rows = query_to_row_maps(
            &mut connection,
            "MATCH (p:POI {id: 'map-1-poi_1'}) RETURN p.name AS name",
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(row_string(&rows[0], "name").as_deref(), Some("Local Gate"));
    }

    #[test]
    fn a_different_map_with_the_same_id_is_imported_under_a_new_id() {
        let source = Database::open(":memory:").unwrap();
        seed_map(&source, "map-1", 2000, "Ski");
        let export = export_map_bundle_entry(&source, "map-1").unwrap().unwrap().entry;

        let local = Database::open(":memory:").unwrap();
        seed_map(&local, "map-1", 1000, "Park");
        let summary = import_map_bundle_entry(&local, &export, None).unwrap();
        assert!(summary.renamed);
        assert_eq!(summary.map_id, "map-1-import-1");
        assert_eq!(summary.name, "Ski (imported)");
        assert_eq!((summary.pois_added, summary.junctions_added, summary.relationships_added), (1, 2, 2));
        assert_eq!(count(&local, "MATCH (m:MapRecord) RETURN count(m) AS total"), 2);
        assert_eq!(count(&local, "MATCH (p:POI) WHERE p.scn = 'map-1' RETURN count(p) AS total"), 1);
        assert_eq!(count(&local, "MATCH (j:Junction {id: 'map-1-import-1-j_0'}) RETURN count(j) AS total"), 1);
        assert_eq!(
            count(&local, "MATCH (a {id: 'map-1-import-1-j_0'})-[r:PATH_TO]->(b {id: 'map-1-import-1-j_1'}) RETURN count(r) AS total"),
            1
        );
    }
}
