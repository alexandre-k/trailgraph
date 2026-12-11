//! One-off `.rl` files from maps kept in a browser (the browser-storage site).
//!
//! On the public site every visitor's maps live in their own browser (IndexedDB) as the
//! plain graphs of `web/js/standalone-graph.js` (`serializeStandaloneGraph`). To hand a
//! visitor a single RelateDB file, `build_database_file_from_browser_maps` opens a brand-new
//! database in a private scratch directory, writes each map with the same schema as a server
//! scan (`persist_merged_graph`: `:MapRecord`, `:Junction`, `:POI`, `PATH_TO` / `SKI_RUN` /
//! `LIFT_TO`, `SNAPPED_TO`, `:NEAR`), returns the file's bytes and deletes the directory.
//! Nothing is kept and no two visitors ever share a database. Each map's photo, when the page
//! sends one, goes in as a `:MapImage` node (`map_images`).

use super::map_images::{image_mime_from_bytes, write_map_images, MapImage, MAP_IMAGE_ROLE_PHOTO};
use super::types_and_helpers::{persist_merged_graph, pixel_to_gps, AffineTransform, GraphResult, MapRecord};
use relate::Database;
use crate::merge::{MergedEdge, MergedGraph, MergedJunction, MergedPoi};
use base64::Engine;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Name of the file handed to the visitor.
pub const BROWSER_DATABASE_FILE_NAME: &str = "trailgraph.rl";
/// Format of the plain graph (`STANDALONE_GRAPH_FORMAT_VERSION` in standalone-graph.js).
pub const BROWSER_GRAPH_FORMAT_VERSION: i64 = 1;
/// Limits per request: a visitor's whole History, with room to spare.
pub const MAX_BROWSER_MAPS: usize = 200;
pub const MAX_BROWSER_GRAPH_ELEMENTS: usize = 400_000;

static EXPORT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// One map as the browser sends it (`buildBrowserDatabaseExport` in web/js/local-maps.js).
#[derive(Debug, Deserialize)]
pub struct BrowserMap {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub map_type: String,
    #[serde(default)]
    pub vlm_status: String,
    /// Milliseconds since the epoch.
    pub created_at_ms: i64,
    pub image_width: f64,
    pub image_height: f64,
    pub anchor1_px: [f64; 2],
    pub anchor1_gps: [f64; 2],
    pub anchor2_px: [f64; 2],
    pub anchor2_gps: [f64; 2],
    pub graph: BrowserGraph,
    /// The map's photo, when the page sends it (`photo` in `buildBrowserDatabaseExport`).
    #[serde(default)]
    pub photo: Option<BrowserPhoto>,
}

/// A map photo as the page sends and receives it: its MIME type and standard base64 bytes.
#[derive(Debug, Deserialize)]
pub struct BrowserPhoto {
    #[serde(default)]
    pub mime: String,
    pub base64: String,
}

impl BrowserPhoto {
    /// The photo's bytes; `Err` when `base64` is not valid base64.
    pub fn decode(&self) -> GraphResult<Vec<u8>> {
        base64::engine::general_purpose::STANDARD
            .decode(self.base64.trim())
            .map_err(|error| format!("photo is not valid base64: {error}"))
    }
}

#[derive(Debug, Deserialize)]
pub struct BrowserGraph {
    pub version: i64,
    pub nodes: Vec<BrowserNode>,
    pub edges: Vec<BrowserEdge>,
}

#[derive(Debug, Deserialize)]
pub struct BrowserNode {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub name_en: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub split: bool,
}

#[derive(Debug, Deserialize)]
pub struct BrowserEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(rename = "type", default)]
    pub edge_type: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub grade: String,
    #[serde(rename = "stepFree", default)]
    pub step_free: bool,
    #[serde(default)]
    pub bridged: bool,
    #[serde(default)]
    pub polyline: Vec<[f64; 2]>,
    #[serde(rename = "lengthM", default)]
    pub length_meters: f64,
}

/// Total nodes and edges of a request, checked against `MAX_BROWSER_GRAPH_ELEMENTS`.
pub fn browser_graph_element_count(maps: &[BrowserMap]) -> usize {
    maps.iter().map(|map| map.graph.nodes.len() + map.graph.edges.len()).sum()
}

/// Map id safe for the server schema: the browser's `local-…` id, other characters replaced.
fn sanitized_map_id(raw_id: &str) -> String {
    let cleaned: String = raw_id
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() || character == '-' || character == '_' { character } else { '-' })
        .take(80)
        .collect();
    if cleaned.is_empty() { "local-map".into() } else { cleaned }
}

/// Server relationship type of a browser path kind (`persist_merged_graph` maps the rest to `PATH_TO`).
fn edge_type_for_kind(kind: &str) -> &'static str {
    match kind {
        "lift" => "LIFT_TO",
        "ski_run" => "SKI_RUN",
        _ => "PATH",
    }
}

/// Convert one browser map to the server's map record and merged graph, with node and edge
/// ids scoped to the map (`{map id}-{id}`), as a database of several maps needs.
pub fn browser_map_to_merged(map: &BrowserMap) -> GraphResult<(MapRecord, MergedGraph)> {
    browser_map_to_merged_with_ids(map, BrowserIdScope::ScopedToMap)
}

/// How `browser_map_to_merged_with_ids` names the nodes and edges it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserIdScope {
    /// `{map id}-{browser id}`: unique in a database holding several maps.
    ScopedToMap,
    /// The browser's own ids, for a database holding this one map only, so query results name
    /// the same nodes and edges the page draws.
    AsInBrowser,
}

pub fn browser_map_to_merged_with_ids(map: &BrowserMap, id_scope: BrowserIdScope) -> GraphResult<(MapRecord, MergedGraph)> {
    if map.graph.version != BROWSER_GRAPH_FORMAT_VERSION {
        return Err(format!("map {}: unsupported graph format {}", map.id, map.graph.version));
    }
    if !(map.image_width > 0.0 && map.image_height > 0.0) {
        return Err(format!("map {}: missing image size", map.id));
    }
    let transform: AffineTransform = pixel_to_gps(
        (map.anchor1_px[0], map.anchor1_px[1]),
        (map.anchor1_gps[0], map.anchor1_gps[1]),
        (map.anchor2_px[0], map.anchor2_px[1]),
        (map.anchor2_gps[0], map.anchor2_gps[1]),
    )
    .map_err(|error| format!("map {}: {error}", map.id))?;
    let map_id = sanitized_map_id(&map.id);
    // Node ids are global in the server schema: scope every browser id to its map.
    let scoped = |browser_id: &str| match id_scope {
        BrowserIdScope::ScopedToMap => format!("{map_id}-{browser_id}"),
        BrowserIdScope::AsInBrowser => browser_id.to_string(),
    };
    let pixel_of = |lat: f64, lon: f64| {
        let (pixel_x, pixel_y) = transform.inverse((lat, lon));
        [pixel_x, pixel_y]
    };

    let mut junctions = Vec::new();
    let mut pois = Vec::new();
    let mut node_kinds: HashMap<&str, bool> = HashMap::new(); // id -> is POI
    for node in &map.graph.nodes {
        if !(node.lat.is_finite() && node.lon.is_finite()) {
            return Err(format!("map {}: node {} has no position", map.id, node.id));
        }
        if node.label == "POI" {
            node_kinds.insert(node.id.as_str(), true);
            pois.push(MergedPoi {
                id: scoped(&node.id),
                name: if node.name.trim().is_empty() { node.id.clone() } else { node.name.clone() },
                name_en: Some(node.name_en.clone()).filter(|name| !name.trim().is_empty()),
                category: if node.category.trim().is_empty() { "landmark".into() } else { node.category.clone() },
                pixel_coord: pixel_of(node.lat, node.lon),
                latitude: node.lat,
                longitude: node.lon,
                snapped_junction_id: None,
                snap_distance_px: None,
                snap_distance_meters: None,
                is_goal: false,
            });
        } else {
            node_kinds.insert(node.id.as_str(), false);
            junctions.push(MergedJunction {
                id: scoped(&node.id),
                pixel_coord: pixel_of(node.lat, node.lon),
                latitude: node.lat,
                longitude: node.lon,
                is_split_node: node.split,
            });
        }
    }

    let meters_per_pixel = transform.meters_per_pixel().max(1e-9);
    let mut edges = Vec::new();
    let mut poi_index: HashMap<String, usize> = pois.iter().enumerate().map(|(index, poi)| (poi.id.clone(), index)).collect();
    for edge in &map.graph.edges {
        let from_is_poi = node_kinds.get(edge.from.as_str()).copied();
        let to_is_poi = node_kinds.get(edge.to.as_str()).copied();
        let (Some(from_is_poi), Some(to_is_poi)) = (from_is_poi, to_is_poi) else {
            return Err(format!("map {}: edge {} joins an unknown node", map.id, edge.id));
        };
        if edge.edge_type == "SNAPPED_TO" {
            // persist_merged_graph writes the POI connector (SNAPPED_TO + PATH_TO both ways).
            let (poi_id, junction_id) = if from_is_poi { (&edge.from, &edge.to) } else { (&edge.to, &edge.from) };
            if let Some(&index) = poi_index.get(&scoped(poi_id)) {
                if !to_is_poi || !from_is_poi {
                    pois[index].snapped_junction_id = Some(scoped(junction_id));
                    pois[index].snap_distance_meters = Some(edge.length_meters);
                    pois[index].snap_distance_px = Some(edge.length_meters / meters_per_pixel);
                }
            }
            continue;
        }
        if edge.polyline.len() < 2 {
            continue;
        }
        let kind = if edge.kind.trim().is_empty() { "walkway".to_string() } else { edge.kind.clone() };
        edges.push(MergedEdge {
            id: scoped(&edge.id),
            from_id: scoped(&edge.from),
            to_id: scoped(&edge.to),
            edge_type: edge_type_for_kind(&kind).to_string(),
            is_bidirectional: kind != "lift",
            kind,
            difficulty: if edge.grade.trim().is_empty() { "easy".into() } else { edge.grade.clone() },
            color: None,
            is_step_free: edge.step_free,
            is_bridged: edge.bridged,
            confidence: 1.0,
            polyline_px: edge.polyline.iter().map(|point| pixel_of(point[0], point[1])).collect(),
            polyline_gps: edge.polyline.clone(),
            distance_meters: edge.length_meters,
            source: None,
        });
    }
    poi_index.clear();

    let image_width = map.image_width.round() as usize;
    let image_height = map.image_height.round() as usize;
    let record = MapRecord {
        id: map_id.clone(),
        name: if map.name.trim().is_empty() { map_id.clone() } else { map.name.trim().to_string() },
        map_type: if map.map_type.trim().is_empty() { "auto".into() } else { map.map_type.clone() },
        created_at: map.created_at_ms.div_euclid(1000),
        image_width,
        image_height,
        bounds: transform.image_bounds(map.image_width, map.image_height),
        transform,
        image_path: String::new(),
        vlm_status: if map.vlm_status.trim().is_empty() { "on-device".into() } else { map.vlm_status.clone() },
        source: "browser".into(),
    };
    let merged = MergedGraph {
        map_id,
        width: image_width,
        height: image_height,
        junctions,
        pois,
        edges,
        unsnapped_poi_ids: Vec::new(),
    };
    Ok((record, merged))
}

/// Indexes on the node ids that `persist_merged_graph` looks up for every relationship it
/// writes. Without them each lookup scans every node, and a large map takes half a minute.
pub(super) fn create_node_id_indexes(database: &Database) -> GraphResult<()> {
    let mut connection = database.connect().map_err(super::types_and_helpers::to_error_string)?;
    for (index_name, label) in [("junction_id", "Junction"), ("poi_id", "POI")] {
        connection
            .query(&format!("CREATE INDEX {index_name} IF NOT EXISTS FOR (node:{label}) ON (node.id)"))
            .map_err(super::types_and_helpers::to_error_string)?;
    }
    Ok(())
}

/// Removes the private scratch directory however the export ends.
struct ScratchDirectory(PathBuf);

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Build a fresh single-file RelateDB holding exactly `maps` and return its bytes. The
/// database is created in its own directory under `scratch_root` and deleted before returning.
pub fn build_database_file_from_browser_maps(maps: &[BrowserMap], scratch_root: &Path) -> GraphResult<Vec<u8>> {
    if maps.is_empty() {
        return Err("no maps to export".into());
    }
    if maps.len() > MAX_BROWSER_MAPS {
        return Err(format!("at most {MAX_BROWSER_MAPS} maps per file"));
    }
    if browser_graph_element_count(maps) > MAX_BROWSER_GRAPH_ELEMENTS {
        return Err(format!("the maps are too large (more than {MAX_BROWSER_GRAPH_ELEMENTS} nodes and edges)"));
    }
    let converted: Vec<(MapRecord, MergedGraph)> = maps.iter().map(browser_map_to_merged).collect::<GraphResult<_>>()?;
    let mut photos = Vec::new();
    for (map, (record, _)) in maps.iter().zip(&converted) {
        let Some(photo) = &map.photo else { continue };
        let bytes = photo.decode().map_err(|error| format!("map {}: {error}", map.id))?;
        if bytes.is_empty() {
            continue;
        }
        let mime = if photo.mime.starts_with("image/") { photo.mime.clone() } else { image_mime_from_bytes(&bytes).to_string() };
        photos.push(MapImage { map_id: record.id.clone(), role: MAP_IMAGE_ROLE_PHOTO.into(), mime, bytes });
    }

    let unique_suffix = format!(
        "{}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_nanos()).unwrap_or(0),
        EXPORT_SEQUENCE.fetch_add(1, Ordering::Relaxed),
    );
    let work_dir = scratch_root.join(format!("trailgraph-browser-export-{unique_suffix}"));
    std::fs::create_dir_all(&work_dir).map_err(|error| format!("create export directory: {error}"))?;
    let _cleanup = ScratchDirectory(work_dir.clone());
    let database_file = work_dir.join(BROWSER_DATABASE_FILE_NAME);
    let database_path = database_file
        .to_str()
        .ok_or_else(|| "export path is not UTF-8".to_string())?
        .to_string();

    let database = super::types_and_helpers::open(&database_path)?;
    create_node_id_indexes(&database)?;
    let mut used_ids: HashMap<String, usize> = HashMap::new();
    for (record, mut merged) in converted {
        // Browser map ids are unique per browser; refuse a repeated one rather than mix two maps.
        let seen = used_ids.entry(record.id.clone()).or_insert(0);
        *seen += 1;
        if *seen > 1 {
            return Err(format!("map id {} appears twice", record.id));
        }
        merged.map_id = record.id.clone();
        persist_merged_graph(&database, &record, &merged)?;
    }
    write_map_images(&database, &photos)?;
    let bytes = super::database_export::export_database_bundle(&database, &database_file, &work_dir.join("export"))?;
    drop(database);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::types_and_helpers::{query_to_row_maps, row_i64};
    use serde_json::json;
    use std::collections::BTreeMap;

    /// A browser map: a 2-edge walkway with a junction in the middle and one snapped POI.
    fn sample_map(id: &str) -> BrowserMap {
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
                "planeOrigin": [35.72, 139.99],
                "nodes": [
                    {"id": "sa-j0", "label": "Junction", "lat": 35.72, "lon": 139.99},
                    {"id": "sa-j1", "label": "Junction", "lat": 35.72, "lon": 139.995},
                    {"id": "sa-j2", "label": "Junction", "lat": 35.72, "lon": 140.0},
                    {"id": "sa-poi-0", "label": "POI", "name": "東入口", "name_en": "East Gate", "category": "landmark", "lat": 35.7201, "lon": 139.995, "snapped": true}
                ],
                "edges": [
                    {"id": "sa-e0", "from": "sa-j0", "to": "sa-j1", "type": "PATH", "kind": "walkway", "grade": "easy", "stepFree": true, "bridged": false, "polyline": [[35.72, 139.99], [35.72, 139.995]], "lengthM": 452.0},
                    {"id": "sa-e1", "from": "sa-j1", "to": "sa-j2", "type": "PATH", "kind": "trail", "grade": "intermediate", "stepFree": false, "bridged": false, "polyline": [[35.72, 139.995], [35.72, 139.9975], [35.72, 140.0]], "lengthM": 452.0},
                    {"id": "sa-snap-0", "from": "sa-poi-0", "to": "sa-j1", "type": "SNAPPED_TO", "kind": "poi_snap", "polyline": [[35.7201, 139.995], [35.72, 139.995]], "lengthM": 11.1}
                ]
            }
        }))
        .unwrap()
    }

    #[test]
    fn converts_a_browser_map_to_the_server_schema() {
        let (record, merged) = browser_map_to_merged(&sample_map("local-abc")).unwrap();
        assert_eq!(record.id, "local-abc");
        assert_eq!(record.created_at, 1_765_000_000);
        assert_eq!(record.source, "browser");
        assert_eq!(merged.junctions.len(), 3);
        assert_eq!(merged.pois.len(), 1);
        assert_eq!(merged.pois[0].id, "local-abc-sa-poi-0");
        assert_eq!(merged.pois[0].snapped_junction_id.as_deref(), Some("local-abc-sa-j1"));
        assert_eq!(merged.edges[0].from_id, "local-abc-sa-j0");
        assert_eq!(merged.pois[0].name_en.as_deref(), Some("East Gate"));
        assert_eq!(merged.edges.len(), 2, "the POI connector is written by persist_merged_graph");
        let first_pixel = merged.junctions[0].pixel_coord;
        assert!(first_pixel[0].abs() < 0.5 && (first_pixel[1] - 400.0).abs() < 0.5, "{first_pixel:?}");
        let mut unsupported = sample_map("x");
        unsupported.graph.version = 2;
        assert!(browser_map_to_merged(&unsupported).is_err());
    }

    #[test]
    fn builds_a_fresh_single_file_database_and_leaves_nothing_behind() {
        let scratch_root = std::env::temp_dir().join(format!("trailgraph-browser-export-test-{}", std::process::id()));
        std::fs::create_dir_all(&scratch_root).unwrap();
        let maps = vec![sample_map("local-one"), sample_map("local-two")];
        let bytes = build_database_file_from_browser_maps(&maps, &scratch_root).unwrap();
        assert!(!bytes.is_empty());
        assert_eq!(std::fs::read_dir(&scratch_root).unwrap().count(), 0, "scratch directory removed");

        // The bytes are a complete RelateDB file with both maps.
        let check_file = scratch_root.join("check.rl");
        std::fs::write(&check_file, &bytes).unwrap();
        let database = super::super::types_and_helpers::open(check_file.to_str().unwrap()).unwrap();
        let mut connection = database.connect().unwrap();
        let count = |connection: &mut relate::Connection, cypher: &str| {
            let rows = query_to_row_maps(connection, cypher, &BTreeMap::new()).unwrap();
            rows.first().and_then(|row| row_i64(row, "total")).unwrap_or(-1)
        };
        assert_eq!(count(&mut connection, "MATCH (m:MapRecord) RETURN count(m) AS total"), 2);
        assert_eq!(count(&mut connection, "MATCH (p:POI) RETURN count(p) AS total"), 2);
        assert_eq!(count(&mut connection, "MATCH (j:Junction) RETURN count(j) AS total"), 6);
        assert_eq!(count(&mut connection, "MATCH ()-[s:SNAPPED_TO]->() RETURN count(s) AS total"), 2);
        drop(connection);
        drop(database);
        let reopened = super::super::types_and_helpers::open(check_file.to_str().unwrap()).unwrap();
        let route = crate::graph::route(&reopened, "local-one", 35.72, 139.99, None, Some("local-one-sa-poi-0"), None).unwrap();
        assert!(route["total_m"].as_f64().is_some_and(|meters| meters > 400.0), "{route}");
        drop(reopened);
        let _ = std::fs::remove_dir_all(&scratch_root);
    }

    #[test]
    fn refuses_empty_and_oversized_requests() {
        let scratch_root = std::env::temp_dir();
        assert!(build_database_file_from_browser_maps(&[], &scratch_root).is_err());
        let too_many: Vec<BrowserMap> = (0..=MAX_BROWSER_MAPS).map(|index| sample_map(&format!("local-{index}"))).collect();
        assert!(build_database_file_from_browser_maps(&too_many, &scratch_root).unwrap_err().contains("at most"));
    }
}
