//! One-way OpenStreetMap merge over HTTP: a scan with `use_osm_merge` fetches OSM from a mock
//! Overpass server, adds the footway and the café the traced map lacks, joins the footway to the
//! traced network, and caches the elements; a Paths refresh with `osm_merge` merges again from
//! that cache without asking Overpass and without duplicating places.

use axum::extract::State;
use axum::routing::post;
use axum::Router;
use serde_json::{json, Value as JsonValue};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use trailgraph::server::{build_router, AppState};

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn spawn_test_server() -> (String, TempDirGuard) {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("trailgraph_osm_import_{nanos}"));
    fs::create_dir_all(&path).unwrap();
    let app_state = AppState::open_with_dirs(path.clone(), Path::new("web").to_path_buf()).expect("open AppState");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, build_router(app_state)).await.unwrap() });
    (format!("http://{address}"), TempDirGuard(path))
}

/// The reply the mock Overpass server gives, and how many queries it answered.
#[derive(Clone, Default)]
struct MockOverpass {
    reply: Arc<Mutex<String>>,
    query_count: Arc<Mutex<usize>>,
}

async fn spawn_mock_overpass() -> (String, MockOverpass) {
    let mock = MockOverpass::default();
    let router = Router::new()
        .route(
            "/api/interpreter",
            post(|State(mock): State<MockOverpass>, body: String| async move {
                assert!(body.starts_with("data="), "Overpass queries are form-encoded");
                *mock.query_count.lock().unwrap() += 1;
                mock.reply.lock().unwrap().clone()
            }),
        )
        .with_state(mock.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}/api/interpreter"), mock)
}

fn meters_between(from: [f64; 2], to: [f64; 2]) -> f64 {
    let north = (to[0] - from[0]) * 111_320.0;
    let east = (to[1] - from[1]) * 111_320.0 * from[0].to_radians().cos();
    north.hypot(east)
}

fn offset_by_meters(from: [f64; 2], north_m: f64, east_m: f64) -> [f64; 2] {
    [from[0] + north_m / 111_320.0, from[1] + east_m / (111_320.0 * from[0].to_radians().cos())]
}

async fn scan_gyoda(client: &reqwest::Client, base_url: &str, use_osm_merge: bool) -> JsonValue {
    use base64::Engine as _;
    client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": base64::engine::general_purpose::STANDARD.encode(fs::read("tests/fixtures/gyoda_town.png").unwrap()),
            "name": "Gyoda OSM import",
            "map_type": "town",
            "anchor1_px": [185.0, 300.0],
            "anchor1_gps": [35.7195830, 139.9730083],
            "anchor2_px": [1400.0, 265.0],
            "anchor2_gps": [35.7199986, 139.9950461],
            "use_vlm_pois": false,
            "use_vlm_paths": false,
            "use_osm_merge": use_osm_merge,
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn route_overview(client: &reqwest::Client, base_url: &str, map_id: &str, center: [f64; 2]) -> JsonValue {
    client
        .get(format!("{base_url}/api/route?scenario={map_id}&lat={}&lon={}", center[0], center[1]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

/// Drawn path edges of a route overview (no POI snaps).
fn drawn_edges(overview: &JsonValue) -> Vec<&JsonValue> {
    overview["network"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| edge["type"] != "SNAPPED_TO" && edge["kind"] != "poi_snap")
        .collect()
}

fn polyline_of(edge: &JsonValue) -> Vec<[f64; 2]> {
    edge["polyline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| [pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap()])
        .collect()
}

/// Every imported edge has an end on a junction that a traced edge also uses.
fn assert_imported_edges_join_the_network(overview: &JsonValue) {
    let edges = drawn_edges(overview);
    let imported: Vec<&&JsonValue> = edges.iter().filter(|edge| edge["id"].as_str().unwrap().contains("-osm-w")).collect();
    assert!(!imported.is_empty(), "no imported edge in {}", edges.len());
    let mut traced_ends: HashMap<String, usize> = HashMap::new();
    for edge in edges.iter().filter(|edge| !edge["id"].as_str().unwrap().contains("-osm-w")) {
        for end in ["from", "to"] {
            *traced_ends.entry(edge[end].as_str().unwrap().to_string()).or_default() += 1;
        }
    }
    let joined = imported
        .iter()
        .filter(|edge| ["from", "to"].iter().any(|end| traced_ends.contains_key(edge[*end].as_str().unwrap())))
        .count();
    assert!(joined >= 1, "imported edges do not touch the traced network: {imported:?}");
}

#[tokio::test]
async fn scan_and_path_refresh_merge_openstreetmap_into_the_map() {
    let (base_url, _guard) = spawn_test_server().await;
    let (overpass_url, overpass) = spawn_mock_overpass().await;
    // SAFETY: this test binary has one test; nothing else reads the environment concurrently.
    unsafe { std::env::set_var("OVERPASS_API_URL", &overpass_url) };
    let client = trailgraph::http_client::default_client().expect("HTTP client");

    // The traced map alone, to place OSM features against it (the CV extraction is
    // deterministic, so the merged scan below traces the same network).
    let traced = scan_gyoda(&client, &base_url, false).await;
    assert!(traced["osm_merge"].is_null(), "no merge unless asked: {}", traced["osm_merge"]);
    assert_eq!(*overpass.query_count.lock().unwrap(), 0);
    let traced_id = traced["id"].as_str().unwrap();
    let bounds = &traced["bounds"];
    let center = [bounds["center_lat"].as_f64().unwrap(), bounds["center_lon"].as_f64().unwrap()];
    let traced_overview = route_overview(&client, &base_url, traced_id, center).await;
    let vertices: Vec<[f64; 2]> = drawn_edges(&traced_overview).iter().flat_map(|edge| polyline_of(edge)).collect();
    let distance_to_network = |point: [f64; 2]| {
        vertices.iter().map(|vertex| meters_between(*vertex, point)).fold(f64::INFINITY, f64::min)
    };

    // An empty spot well inside the map, and the traced vertex nearest it.
    let inner = |point: [f64; 2]| {
        let (latitude_span, longitude_span) = (
            bounds["max_lat"].as_f64().unwrap() - bounds["min_lat"].as_f64().unwrap(),
            bounds["max_lon"].as_f64().unwrap() - bounds["min_lon"].as_f64().unwrap(),
        );
        (point[0] - center[0]).abs() < latitude_span * 0.3 && (point[1] - center[1]).abs() < longitude_span * 0.3
    };
    let empty_spot = (-40..=40)
        .flat_map(|north_step| (-80..=80).map(move |east_step| (north_step, east_step)))
        .map(|(north_step, east_step)| offset_by_meters(center, north_step as f64 * 10.0, east_step as f64 * 10.0))
        .filter(|point| inner(*point))
        .map(|point| (distance_to_network(point), point))
        .filter(|(distance_m, _)| *distance_m >= 90.0 && *distance_m <= 250.0)
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, point)| point)
        .expect("a spot 90–250 m from every traced path");
    let nearest_vertex = *vertices
        .iter()
        .min_by(|left, right| meters_between(**left, empty_spot).total_cmp(&meters_between(**right, empty_spot)))
        .unwrap();
    // A traced edge for a way OSM has where the map has it too.
    let shown_edge = drawn_edges(&traced_overview)
        .into_iter()
        .map(polyline_of)
        .max_by(|left, right| {
            let length = |line: &Vec<[f64; 2]>| line.windows(2).map(|pair| meters_between(pair[0], pair[1])).sum::<f64>();
            length(left).total_cmp(&length(right))
        })
        .unwrap();

    let middle = [(nearest_vertex[0] + empty_spot[0]) / 2.0, (nearest_vertex[1] + empty_spot[1]) / 2.0];
    let mut elements = vec![
        json!({"type": "node", "id": 101, "lat": nearest_vertex[0], "lon": nearest_vertex[1], "version": 1, "changeset": 1}),
        json!({"type": "node", "id": 102, "lat": middle[0], "lon": middle[1], "version": 1, "changeset": 1}),
        json!({"type": "node", "id": 103, "lat": empty_spot[0], "lon": empty_spot[1], "version": 1, "changeset": 1}),
        json!({"type": "way", "id": 501, "nodes": [101, 102, 103], "version": 3, "changeset": 2,
               "tags": {"highway": "footway", "name": "森の小径"}}),
        json!({"type": "node", "id": 104, "lat": empty_spot[0] + 0.00002, "lon": empty_spot[1], "version": 2, "changeset": 3,
               "tags": {"amenity": "cafe", "name": "森のカフェ", "name:en": "Forest Cafe"}}),
        json!({"type": "node", "id": 105, "lat": empty_spot[0], "lon": empty_spot[1] + 0.0003, "version": 1, "changeset": 3,
               "tags": {"amenity": "bench"}}),
    ];
    let shown_node_ids: Vec<i64> = (0..shown_edge.len()).map(|index| 200 + index as i64).collect();
    for (node_id, vertex) in shown_node_ids.iter().zip(&shown_edge) {
        elements.push(json!({"type": "node", "id": node_id, "lat": vertex[0], "lon": vertex[1], "version": 1, "changeset": 1}));
    }
    elements.push(json!({"type": "way", "id": 502, "nodes": shown_node_ids, "version": 1, "changeset": 1,
                         "tags": {"highway": "residential"}}));
    *overpass.reply.lock().unwrap() = json!({"version": 0.6, "elements": elements}).to_string();

    // A scan with the merge: Overpass is asked once, the footway and the café are added.
    let merged = scan_gyoda(&client, &base_url, true).await;
    let report = &merged["osm_merge"];
    assert_eq!(report["status"], "merged", "{report}");
    assert_eq!(report["source"], "overpass");
    assert_eq!(report["element_count"], 4);
    assert_eq!(report["paths_added"], 1, "only the footway is missing: {report}");
    assert!(report["path_length_m"].as_f64().unwrap() > 60.0, "{report}");
    assert_eq!(report["pois_added"], 1, "the café, not the bench: {report}");
    assert_eq!(*overpass.query_count.lock().unwrap(), 1);
    let map_id = merged["id"].as_str().unwrap().to_string();
    assert_eq!(merged["stats"]["poi_count"], 1);

    let overview = route_overview(&client, &base_url, &map_id, center).await;
    assert_imported_edges_join_the_network(&overview);
    let imported_edge = drawn_edges(&overview)
        .into_iter()
        .find(|edge| edge["id"].as_str().unwrap().contains("-osm-w501-"))
        .expect("the footway is on the map")
        .clone();
    assert_eq!(imported_edge["kind"], "walkway");
    let detail: JsonValue = client.get(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap().json().await.unwrap();
    let detail_text = detail.to_string();
    assert!(detail_text.contains("森のカフェ"), "the café is a POI of the map");
    assert!(detail_text.contains("Forest Cafe"));

    // The cached elements feed the two-way review: what came from OSM matches OSM.
    let review: JsonValue = client.post(format!("{base_url}/api/maps/{map_id}/osm-diff")).send().await.unwrap().json().await.unwrap();
    assert_eq!(review["seed"]["element_count"], 4, "{review}");
    let items = review["items"].as_array().unwrap();
    let footway = items.iter().find(|item| item["item_id"] == "way:501").expect("the footway is compared");
    assert_eq!(footway["status"], "matched", "{footway}");
    let cafe = items
        .iter()
        .find(|item| item["osm"]["osm_id"] == 104)
        .expect("the café is compared");
    assert_eq!(cafe["status"], "matched", "{cafe}");
    assert!(items.iter().all(|item| item["status"] != "new" || !item["item_id"].as_str().unwrap().contains("-osm-")));

    // Refreshing the paths merges again from the cache: same footway, no second café.
    let refreshed: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/reextract"))
        .json(&json!({"osm_merge": true}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let refresh_report = &refreshed["osm_merge"];
    assert_eq!(refresh_report["status"], "merged", "{refreshed}");
    assert_eq!(refresh_report["source"], "cache");
    assert_eq!(refresh_report["paths_added"], 1, "{refresh_report}");
    assert_eq!(refresh_report["pois_added"], 0, "{refresh_report}");
    assert_eq!(refreshed["pois_restored"], 1);
    assert_eq!(*overpass.query_count.lock().unwrap(), 1, "the refresh used the cached elements");
    let refreshed_overview = route_overview(&client, &base_url, &map_id, center).await;
    assert_imported_edges_join_the_network(&refreshed_overview);
    let cafe_rows: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({"query": "MATCH (p:POI) WHERE p.scn = $map_id AND p.name = '森のカフェ' RETURN p.id AS id, p.source AS source"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cafe_rows["row_count"], 1, "one café after the refresh: {cafe_rows}");
    assert_eq!(cafe_rows["rows"][0]["source"], "osm");

    // Without the merge a refresh leaves OSM out.
    let plain: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/reextract"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(plain["osm_merge"].is_null());
    let plain_overview = route_overview(&client, &base_url, &map_id, center).await;
    assert!(drawn_edges(&plain_overview).iter().all(|edge| !edge["id"].as_str().unwrap().contains("-osm-w")));
}
