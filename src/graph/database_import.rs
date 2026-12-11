//! Whole-database import: read the maps of an uploaded `.rl` file.
//!
//! The upload is written to a scratch file and loaded with `Database::open_ephemeral`, which
//! reads the snapshot and WAL into memory and releases the file, so the scratch file is deleted
//! right away and the uploaded database is never written to. Two readers use it:
//!
//! - the server (`POST /api/database/import`): `read_database_map_exports` turns every
//!   `:MapRecord` into a share-bundle entry (`export_map_bundle_entry`), which the server merges
//!   with `import_map_bundle_entry`, so a `.rl` import follows the same merge-only rules as a
//!   `.trailgraph.json` bundle;
//! - the browser-storage site (`POST /api/rl-import`): `database_maps_to_browser_maps` turns
//!   every map into the plain graph the page keeps in IndexedDB, the inverse of
//!   `browser_export::browser_map_to_merged`, so a `.rl` downloaded from the site comes back
//!   unchanged.
//!
//! Both also return the photos the file carries (`:MapImage`, see `map_images`).

use super::browser_export::BROWSER_GRAPH_FORMAT_VERSION;
use super::database_export::{path_text, unique_scratch_suffix, ScratchFiles};
use super::map_images::{read_map_image_base64, read_map_images, MapImage, MAP_IMAGE_ROLE_ORIGINAL, MAP_IMAGE_ROLE_PHOTO};
use super::share::{export_map_bundle_entry, MapExport};
use super::types_and_helpers::{
    decode_midpoint_list, haversine, query_to_row_maps, row_bool, row_f64, row_i64, row_string, str_param,
    to_error_string, AffineTransform, GraphResult,
};
use relate::{Connection, Database};
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Prefix of the map ids the browser-storage site uses (`LOCAL_MAP_ID_PREFIX` in local-maps.js).
const LOCAL_MAP_ID_PREFIX: &str = "local-";
/// Suffix of the reverse copy the server stores for each two-way relationship.
const REVERSE_RELATIONSHIP_ID_SUFFIX: &str = "-rev";
/// Relationship types the browser graph keeps as paths (`SNAPPED_TO` is handled on its own).
const BROWSER_PATH_RELATIONSHIP_TYPES: [&str; 5] = ["PATH", "PATH_TO", "SKI_RUN", "LIFT_TO", "EXIT_TO"];

/// Load uploaded `.rl` bytes into an in-memory, read-only database. The bytes go to a scratch
/// file under `scratch_dir`, which is removed before returning, whatever the outcome.
pub fn open_uploaded_database(bundle_bytes: &[u8], scratch_dir: &Path) -> GraphResult<Database> {
    if bundle_bytes.is_empty() {
        return Err("the file is empty".into());
    }
    std::fs::create_dir_all(scratch_dir).map_err(|error| format!("create import scratch dir: {error}"))?;
    let uploaded_file = scratch_dir.join(format!("import-{}.rl", unique_scratch_suffix()));
    let _scratch_files = ScratchFiles { paths: vec![uploaded_file.clone()] };
    std::fs::write(&uploaded_file, bundle_bytes).map_err(|error| format!("save the uploaded file: {error}"))?;
    Database::open_ephemeral(path_text(&uploaded_file)?)
        .map_err(|error| format!("not a RelateDB .rl file ({error})"))
}

/// Ids of every `:MapRecord` in `database`, oldest first.
fn map_record_ids(connection: &mut Connection) -> GraphResult<Vec<String>> {
    let rows = query_to_row_maps(
        connection,
        "MATCH (map:MapRecord) RETURN map.id AS id, map.created_at AS created_at ORDER BY created_at, id",
        &BTreeMap::new(),
    )?;
    Ok(rows.iter().filter_map(|row| row_string(row, "id")).filter(|id| !id.trim().is_empty()).collect())
}

/// One map of an uploaded `.rl` file for the server: its share-bundle entry and the photos the
/// file carries for it (`:MapImage`), if any.
pub struct DatabaseMapExport {
    pub export: MapExport,
    pub photo: Option<MapImage>,
    pub original_photo: Option<MapImage>,
}

/// One share-bundle entry per map of `database` (see `export_map_bundle_entry`), oldest first,
/// with the photos stored in the file.
pub fn read_database_map_exports(database: &Database) -> GraphResult<Vec<DatabaseMapExport>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let map_ids = map_record_ids(&mut connection)?;
    drop(connection);
    let mut images = read_map_images(database)?;
    let mut exports = Vec::new();
    for map_id in map_ids {
        if let Some(export) = export_map_bundle_entry(database, &map_id)? {
            let photo = images.remove(&(map_id.clone(), MAP_IMAGE_ROLE_PHOTO.to_string()));
            let original_photo = images.remove(&(map_id.clone(), MAP_IMAGE_ROLE_ORIGINAL.to_string()));
            exports.push(DatabaseMapExport { export, photo, original_photo });
        }
    }
    Ok(exports)
}

/// What `database_maps_to_browser_maps` found: maps in the `POST /api/rl-export` request shape,
/// and one reason per map that could not be converted.
pub struct BrowserMapsImport {
    /// Each map as JSON text, in the order read.
    pub maps_json: Vec<String>,
    /// Nodes and edges of every map together.
    pub element_count: usize,
    pub skipped: Vec<String>,
}

impl BrowserMapsImport {
    /// `{ "maps": [...], "skipped": [...] }`, the reply of `POST /api/rl-import`.
    pub fn reply_json(&self) -> String {
        format!(
            "{{\"maps\":[{}],\"skipped\":{}}}",
            self.maps_json.join(","),
            JsonValue::from(self.skipped.clone())
        )
    }

    /// The maps as JSON values.
    pub fn parsed_maps(&self) -> Vec<JsonValue> {
        self.maps_json.iter().filter_map(|map_json| serde_json::from_str(map_json).ok()).collect()
    }
}

/// Browser-site id of an imported map: `local-…` ids are kept, others get the prefix.
fn browser_map_id(source_map_id: &str) -> String {
    if source_map_id.starts_with(LOCAL_MAP_ID_PREFIX) {
        source_map_id.to_string()
    } else {
        format!("{LOCAL_MAP_ID_PREFIX}{source_map_id}")
    }
}

/// Node ids are stored as `{map id}-{id}` (`browser_map_to_merged` scopes them); drop that scope.
fn browser_node_id(stored_id: &str, source_map_id: &str) -> String {
    stored_id
        .strip_prefix(source_map_id)
        .and_then(|rest| rest.strip_prefix('-'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(stored_id)
        .to_string()
}

/// Every map of `database` as a browser-site map: `{ id, name, map_type, vlm_status,
/// created_at_ms, image_width, image_height, anchor1_px, anchor1_gps, anchor2_px, anchor2_gps,
/// graph, photo }`, with `graph` in the plain form of `serializeStandaloneGraph` and `photo`
/// (`{ mime, base64 }`) only when the file carries the map's photo.
///
/// Each map is turned into JSON text as soon as it is read, and its photo is read on its own, so
/// only one map's values are in memory at a time: the public site runs in a small container.
pub fn database_maps_to_browser_maps(database: &Database) -> GraphResult<BrowserMapsImport> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut import = BrowserMapsImport { maps_json: Vec::new(), element_count: 0, skipped: Vec::new() };
    for map_id in map_record_ids(&mut connection)? {
        match browser_map_from_database(&mut connection, &map_id) {
            Ok(mut browser_map) => {
                let graph = &browser_map["graph"];
                import.element_count +=
                    graph["nodes"].as_array().map_or(0, Vec::len) + graph["edges"].as_array().map_or(0, Vec::len);
                if let Some((mime, encoded)) = read_map_image_base64(&mut connection, &map_id, MAP_IMAGE_ROLE_PHOTO)? {
                    browser_map["photo"] = json!({ "mime": mime, "base64": encoded });
                }
                import.maps_json.push(browser_map.to_string());
            }
            Err(reason) => import.skipped.push(format!("{map_id}: {reason}")),
        }
    }
    Ok(import)
}

fn browser_map_from_database(connection: &mut Connection, source_map_id: &str) -> GraphResult<JsonValue> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(source_map_id));
    let record_rows = query_to_row_maps(
        connection,
        "MATCH (map:MapRecord {id: $id}) RETURN map.name AS name, map.map_type AS map_type, \
         map.vlm_status AS vlm_status, map.created_at AS created_at, map.image_width AS image_width, \
         map.image_height AS image_height, map.transform_json AS transform_json",
        &params,
    )?;
    let record = record_rows.first().ok_or("map record not found")?;
    let image_width = row_f64(record, "image_width").unwrap_or(0.0);
    let image_height = row_f64(record, "image_height").unwrap_or(0.0);
    if !(image_width > 0.0 && image_height > 0.0) {
        return Err("no image size".into());
    }
    let transform: AffineTransform = row_string(record, "transform_json")
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .ok_or("no calibration")?;
    // Two pins at opposite image corners give back the same similarity transform.
    let anchor1_px = [0.0, 0.0];
    let anchor2_px = [image_width, image_height];
    let (anchor1_lat, anchor1_lon) = transform.apply((anchor1_px[0], anchor1_px[1]));
    let (anchor2_lat, anchor2_lon) = transform.apply((anchor2_px[0], anchor2_px[1]));

    let node_rows = query_to_row_maps(
        connection,
        "MATCH (node) WHERE node.scn = $id AND (node:Junction OR node:POI) \
         RETURN node.id AS id, labels(node)[0] AS label, node.lat AS lat, node.lon AS lon, node.name AS name, \
         node.name_en AS name_en, node.category AS category, node.kind AS kind, node.split AS split, \
         node.px_x AS px_x, node.px_y AS px_y",
        &params,
    )?;
    let relationship_rows = query_to_row_maps(
        connection,
        "MATCH (from_node)-[link]->(to_node) WHERE from_node.scn = $id AND to_node.scn = $id \
         RETURN link.id AS id, type(link) AS relationship_type, from_node.id AS from_id, to_node.id AS to_id, \
         from_node.lat AS from_lat, from_node.lon AS from_lon, to_node.lat AS to_lat, to_node.lon AS to_lon, \
         link.mid AS mid, coalesce(link.distance_m, link.dist_m, link.length_m) AS distance_m, link.kind AS kind, \
         link.path_type AS path_type, link.difficulty AS difficulty, link.step_free AS step_free, \
         link.bridged AS bridged, link.extraction AS extraction, link.bidirectional AS bidirectional",
        &params,
    )?;

    let browser_id = |stored_id: &str| browser_node_id(stored_id, source_map_id);
    let mut node_positions: HashMap<String, [f64; 2]> = HashMap::new();
    let mut poi_ids: HashSet<String> = HashSet::new();
    let mut node_index_by_stored_id: HashMap<String, usize> = HashMap::new();
    let mut nodes = Vec::new();
    for row in &node_rows {
        let (Some(stored_id), Some(latitude), Some(longitude)) =
            (row_string(row, "id"), row_f64(row, "lat"), row_f64(row, "lon"))
        else {
            continue;
        };
        if !(latitude.is_finite() && longitude.is_finite()) {
            continue;
        }
        let node_id = browser_id(&stored_id);
        node_positions.insert(stored_id.clone(), [latitude, longitude]);
        node_index_by_stored_id.insert(stored_id.clone(), nodes.len());
        if row_string(row, "label").as_deref() == Some("POI") {
            poi_ids.insert(stored_id.clone());
            let kind = row_string(row, "kind").unwrap_or_default();
            let category = row_string(row, "category").filter(|text| !text.trim().is_empty()).unwrap_or(kind);
            let mut poi = json!({
                "id": node_id,
                "label": "POI",
                "name": row_string(row, "name").unwrap_or_else(|| node_id.clone()),
                "name_en": row_string(row, "name_en").unwrap_or_default(),
                "category": if category.trim().is_empty() { "landmark".to_string() } else { category },
                "placement": "import",
                "lat": latitude,
                "lon": longitude,
                "snapped": false,
            });
            if let (Some(pixel_x), Some(pixel_y)) = (row_f64(row, "px_x"), row_f64(row, "px_y")) {
                poi["px_x"] = json!(pixel_x);
                poi["px_y"] = json!(pixel_y);
            }
            nodes.push(poi);
        } else {
            nodes.push(json!({
                "id": node_id,
                "label": "Junction",
                "lat": latitude,
                "lon": longitude,
                "split": row_bool(row, "split").unwrap_or(false),
            }));
        }
    }

    let mut edges = Vec::new();
    let mut snapped_poi_ids: HashSet<String> = HashSet::new();
    let mut seen_unnamed_links: HashSet<(String, String, String)> = HashSet::new();
    for row in &relationship_rows {
        let (Some(relationship_type), Some(from_id), Some(to_id)) =
            (row_string(row, "relationship_type"), row_string(row, "from_id"), row_string(row, "to_id"))
        else {
            continue;
        };
        let (Some(from_position), Some(to_position)) = (node_positions.get(&from_id), node_positions.get(&to_id))
        else {
            continue;
        };
        let stored_link_id = row_string(row, "id");
        if stored_link_id.as_deref().is_some_and(|id| id.ends_with(REVERSE_RELATIONSHIP_ID_SUFFIX)) {
            continue;
        }
        let kind = row_string(row, "kind").unwrap_or_default();

        if relationship_type == "SNAPPED_TO" {
            // POI → junction; the connector `PATH_TO`s around it are rebuilt by `persist_merged_graph`.
            let (poi_id, junction_id) = if poi_ids.contains(&from_id) { (from_id, to_id) } else { (to_id, from_id) };
            if !poi_ids.contains(&poi_id) || poi_ids.contains(&junction_id) || !snapped_poi_ids.insert(poi_id.clone()) {
                continue;
            }
            let poi_position = node_positions[&poi_id];
            let junction_position = node_positions[&junction_id];
            let length_meters = row_f64(row, "distance_m")
                .filter(|meters| *meters > 0.0)
                .unwrap_or_else(|| haversine((poi_position[0], poi_position[1]), (junction_position[0], junction_position[1])));
            edges.push(json!({
                "id": format!("snap-{}", browser_id(&poi_id)),
                "from": browser_id(&poi_id),
                "to": browser_id(&junction_id),
                "type": "SNAPPED_TO",
                "kind": "poi_snap",
                "pathType": "walkway",
                "grade": "easy",
                "stepFree": true,
                "bridged": false,
                "extraction": "poi_snap",
                "polyline": [poi_position, junction_position],
                "lengthM": length_meters,
            }));
            continue;
        }
        if !BROWSER_PATH_RELATIONSHIP_TYPES.contains(&relationship_type.as_str()) || kind == "poi_snap" {
            continue;
        }
        let is_bidirectional = row_bool(row, "bidirectional").unwrap_or(relationship_type != "LIFT_TO");
        if stored_link_id.is_none() && is_bidirectional {
            // Older rows have no id: keep one of the two copies of a two-way link.
            let (first_end, second_end) = if from_id <= to_id { (&from_id, &to_id) } else { (&to_id, &from_id) };
            if !seen_unnamed_links.insert((relationship_type.clone(), first_end.clone(), second_end.clone())) {
                continue;
            }
        }
        let mut polyline = vec![*from_position];
        polyline.extend(decode_midpoint_list(row.get("mid")));
        polyline.push(*to_position);
        let length_meters = row_f64(row, "distance_m").filter(|meters| *meters > 0.0).unwrap_or_else(|| {
            polyline.windows(2).map(|pair| haversine((pair[0][0], pair[0][1]), (pair[1][0], pair[1][1]))).sum()
        });
        let kind = if kind.trim().is_empty() {
            match relationship_type.as_str() {
                "LIFT_TO" => "lift".to_string(),
                "SKI_RUN" => "ski_run".to_string(),
                _ => "walkway".to_string(),
            }
        } else {
            kind
        };
        let edge_id = stored_link_id
            .map(|id| browser_id(&id))
            .unwrap_or_else(|| format!("e{}", edges.len()));
        edges.push(json!({
            "id": edge_id,
            "from": browser_id(&from_id),
            "to": browser_id(&to_id),
            "type": "PATH",
            "pathType": row_string(row, "path_type").unwrap_or_else(|| kind.clone()),
            "kind": kind,
            "grade": row_string(row, "difficulty").unwrap_or_else(|| "easy".into()),
            "stepFree": row_bool(row, "step_free").unwrap_or(false),
            "bridged": row_bool(row, "bridged").unwrap_or(false),
            "extraction": row_string(row, "extraction").unwrap_or_else(|| "import".into()),
            "polyline": polyline,
            "lengthM": length_meters,
        }));
    }
    for stored_poi_id in &snapped_poi_ids {
        if let Some(&node_index) = node_index_by_stored_id.get(stored_poi_id) {
            nodes[node_index]["snapped"] = json!(true);
        }
    }

    let plane_origin = nodes.first().map(|node| json!([node["lat"], node["lon"]])).unwrap_or(JsonValue::Null);
    let created_at_seconds = row_i64(record, "created_at").unwrap_or(0);
    let name = row_string(record, "name").filter(|name| !name.trim().is_empty()).unwrap_or_else(|| source_map_id.to_string());
    Ok(json!({
        "id": browser_map_id(source_map_id),
        "source_map_id": source_map_id,
        "name": name,
        "map_type": row_string(record, "map_type").unwrap_or_else(|| "auto".into()),
        "vlm_status": row_string(record, "vlm_status").unwrap_or_default(),
        "created_at_ms": created_at_seconds.saturating_mul(1000),
        "image_width": image_width,
        "image_height": image_height,
        "anchor1_px": anchor1_px,
        "anchor1_gps": [anchor1_lat, anchor1_lon],
        "anchor2_px": anchor2_px,
        "anchor2_gps": [anchor2_lat, anchor2_lon],
        "graph": {
            "version": BROWSER_GRAPH_FORMAT_VERSION,
            "planeOrigin": plane_origin,
            "nodes": nodes,
            "edges": edges,
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use crate::graph::browser_export::{browser_map_to_merged, build_database_file_from_browser_maps, BrowserMap};
    use crate::graph::share::import_map_bundle_entry;

    fn unique_test_dir(label: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!("trailgraph-{label}-{}", unique_scratch_suffix()));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    /// A browser map with a junction in the middle of a walkway, a one-way lift and a snapped POI.
    fn sample_browser_map(id: &str) -> BrowserMap {
        serde_json::from_value(json!({
            "id": id,
            "name": "Gyoda park",
            "map_type": "park",
            "vlm_status": "on-device+vlm",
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
                    {"id": "sa-j2", "label": "Junction", "lat": 35.72, "lon": 140.0},
                    {"id": "sa-j3", "label": "Junction", "lat": 35.721, "lon": 140.0},
                    {"id": "sa-poi-0", "label": "POI", "name": "東入口", "name_en": "East Gate", "category": "landmark", "lat": 35.7201, "lon": 139.995, "snapped": true}
                ],
                "edges": [
                    {"id": "sa-e0", "from": "sa-j0", "to": "sa-j1", "type": "PATH", "kind": "walkway", "grade": "easy", "stepFree": true, "polyline": [[35.72, 139.99], [35.72, 139.995]], "lengthM": 452.0},
                    {"id": "sa-e1", "from": "sa-j1", "to": "sa-j2", "type": "PATH", "kind": "trail", "grade": "intermediate", "stepFree": false, "polyline": [[35.72, 139.995], [35.72, 139.9975], [35.72, 140.0]], "lengthM": 452.0},
                    {"id": "sa-e2", "from": "sa-j2", "to": "sa-j3", "type": "PATH", "kind": "lift", "grade": "easy", "stepFree": false, "polyline": [[35.72, 140.0], [35.721, 140.0]], "lengthM": 111.0},
                    {"id": "sa-snap-0", "from": "sa-poi-0", "to": "sa-j1", "type": "SNAPPED_TO", "kind": "poi_snap", "polyline": [[35.7201, 139.995], [35.72, 139.995]], "lengthM": 11.1}
                ]
            }
        }))
        .unwrap()
    }

    fn database_from_browser_maps(maps: &[BrowserMap], scratch_dir: &Path) -> Database {
        let bundle_bytes = build_database_file_from_browser_maps(maps, scratch_dir).unwrap();
        open_uploaded_database(&bundle_bytes, &scratch_dir.join("uploads")).unwrap()
    }

    #[test]
    fn a_browser_map_survives_a_round_trip_through_a_rl_file() {
        let scratch_dir = unique_test_dir("rl-import-round-trip");
        let database = database_from_browser_maps(&[sample_browser_map("local-one")], &scratch_dir);
        assert_eq!(std::fs::read_dir(scratch_dir.join("uploads")).unwrap().count(), 0, "upload removed");

        let import = database_maps_to_browser_maps(&database).unwrap();
        assert!(import.skipped.is_empty(), "{:?}", import.skipped);
        let maps = import.parsed_maps();
        assert_eq!(maps.len(), 1);
        let browser_map = &maps[0];
        assert_eq!(browser_map["id"], "local-one");
        assert_eq!(browser_map["name"], "Gyoda park");
        assert_eq!(browser_map["created_at_ms"], 1_765_000_000_000i64);
        let nodes = browser_map["graph"]["nodes"].as_array().unwrap();
        let edges = browser_map["graph"]["edges"].as_array().unwrap();
        assert_eq!(nodes.len(), 5);
        let node_ids: HashSet<&str> = nodes.iter().filter_map(|node| node["id"].as_str()).collect();
        assert!(node_ids.contains("sa-j0") && node_ids.contains("sa-poi-0"), "{node_ids:?}");
        let poi = nodes.iter().find(|node| node["label"] == "POI").unwrap();
        assert_eq!((poi["name"].as_str(), poi["name_en"].as_str(), poi["snapped"].as_bool()), (Some("東入口"), Some("East Gate"), Some(true)));
        let path_edges: Vec<&JsonValue> = edges.iter().filter(|edge| edge["type"] == "PATH").collect();
        assert_eq!(path_edges.len(), 3, "one edge per segment, reverse copies dropped: {edges:?}");
        let lift = path_edges.iter().find(|edge| edge["kind"] == "lift").unwrap();
        assert_eq!((lift["from"].as_str(), lift["to"].as_str()), (Some("sa-j2"), Some("sa-j3")));
        let trail = path_edges.iter().find(|edge| edge["kind"] == "trail").unwrap();
        assert_eq!(trail["polyline"].as_array().unwrap().len(), 3, "intermediate points kept");
        assert_eq!(trail["grade"], "intermediate");
        let snap_edges: Vec<&JsonValue> = edges.iter().filter(|edge| edge["type"] == "SNAPPED_TO").collect();
        assert_eq!(snap_edges.len(), 1);
        assert_eq!((snap_edges[0]["from"].as_str(), snap_edges[0]["to"].as_str()), (Some("sa-poi-0"), Some("sa-j1")));

        // The imported map is accepted by the export again and keeps its calibration.
        let reparsed: BrowserMap = serde_json::from_value(browser_map.clone()).unwrap();
        let (record, merged) = browser_map_to_merged(&reparsed).unwrap();
        let (original_record, _) = browser_map_to_merged(&sample_browser_map("local-one")).unwrap();
        let probe = (500.0, 400.0);
        let (latitude, longitude) = record.transform.apply(probe);
        let (original_latitude, original_longitude) = original_record.transform.apply(probe);
        assert!((latitude - original_latitude).abs() < 1e-9 && (longitude - original_longitude).abs() < 1e-9);
        assert_eq!((merged.junctions.len(), merged.pois.len(), merged.edges.len()), (4, 1, 3));
        assert_eq!(merged.pois[0].snapped_junction_id.as_deref(), Some("local-one-sa-j1"));
        drop(database);
        let _ = std::fs::remove_dir_all(&scratch_dir);
    }

    #[test]
    fn a_browser_photo_comes_back_with_its_map() {
        let scratch_dir = unique_test_dir("rl-import-photo");
        let photo_bytes: Vec<u8> = (0..200_000u32).map(|index| (index % 251) as u8).collect();
        let mut with_photo = sample_browser_map("local-one");
        with_photo.photo = Some(crate::graph::browser_export::BrowserPhoto {
            mime: "image/webp".into(),
            base64: base64::engine::general_purpose::STANDARD.encode(&photo_bytes),
        });
        let database = database_from_browser_maps(&[with_photo, sample_browser_map("local-two")], &scratch_dir);

        let import = database_maps_to_browser_maps(&database).unwrap();
        let maps = import.parsed_maps();
        let photo_of = |id: &str| maps.iter().find(|browser_map| browser_map["id"] == id).unwrap()["photo"].clone();
        let photo = photo_of("local-one");
        assert_eq!(photo["mime"], "image/webp");
        let decoded = base64::engine::general_purpose::STANDARD.decode(photo["base64"].as_str().unwrap()).unwrap();
        assert_eq!(decoded, photo_bytes);
        assert!(photo_of("local-two").is_null(), "a map without a photo gets none");

        // The server's import sees the same photo, and no :MapImage inside a map's entry.
        let exports = read_database_map_exports(&database).unwrap();
        let first = exports.iter().find(|map_export| map_export.export.map_id == "local-one").unwrap();
        assert_eq!(first.photo.as_ref().map(|photo| photo.bytes.clone()), Some(photo_bytes));
        assert!(first.original_photo.is_none());
        assert!(!first.export.entry.to_string().contains("MapImage"));
        drop(database);
        let _ = std::fs::remove_dir_all(&scratch_dir);
    }

    #[test]
    fn server_maps_get_a_local_id_and_merge_only_once() {
        let scratch_dir = unique_test_dir("rl-import-merge");
        let database = database_from_browser_maps(&[sample_browser_map("local-one"), sample_browser_map("local-two")], &scratch_dir);
        let exports = read_database_map_exports(&database).unwrap();
        assert_eq!(exports.len(), 2);

        let live = Database::open(":memory:").unwrap();
        let first = import_map_bundle_entry(&live, &exports[0].export.entry, None).unwrap();
        assert!(!first.merged_into_existing);
        assert_eq!((first.pois_added, first.junctions_added), (1, 4));
        let again = import_map_bundle_entry(&live, &exports[0].export.entry, None).unwrap();
        assert!(again.merged_into_existing);
        assert_eq!(again.pois_added + again.junctions_added + again.relationships_added, 0);

        assert_eq!(browser_map_id("map-1796945781-2"), "local-map-1796945781-2");
        assert_eq!(browser_map_id("local-abc"), "local-abc");
        assert_eq!(browser_node_id("map-1-j_0", "map-1"), "j_0");
        assert_eq!(browser_node_id("other-j_0", "map-1"), "other-j_0");
        drop(database);
        let _ = std::fs::remove_dir_all(&scratch_dir);
    }

    #[test]
    fn refuses_empty_and_foreign_files_and_leaves_nothing_behind() {
        let scratch_dir = unique_test_dir("rl-import-refuse");
        assert_eq!(open_uploaded_database(&[], &scratch_dir).err().as_deref(), Some("the file is empty"));
        let refusal = open_uploaded_database(b"{\"format\": \"trailgraph.share\"}", &scratch_dir).err().unwrap();
        assert!(refusal.starts_with("not a RelateDB .rl file"), "{refusal}");
        assert_eq!(std::fs::read_dir(&scratch_dir).unwrap().count(), 0, "scratch files removed");
        let _ = std::fs::remove_dir_all(&scratch_dir);
    }
}
