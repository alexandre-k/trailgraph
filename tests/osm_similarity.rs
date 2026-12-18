//! Similarity check over HTTP: a scanned town map is compared with a mock Overpass reply made
//! from its own traced paths minus one. The missing path comes back as a trail to check, the
//! reply is fetched once and then read from the cache, and nothing is proposed for upload.

use axum::extract::State;
use axum::routing::post;
use axum::Router;
use serde_json::{json, Value as JsonValue};
use std::collections::{HashMap, HashSet};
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
    let path = std::env::temp_dir().join(format!("trailgraph_osm_similarity_{nanos}"));
    fs::create_dir_all(&path).unwrap();
    let app_state = AppState::open_with_dirs(path.clone(), Path::new("web").to_path_buf()).expect("open AppState");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, build_router(app_state)).await.unwrap() });
    (format!("http://{address}"), TempDirGuard(path))
}

/// The Overpass reply to serve, and how many queries arrived.
#[derive(Clone, Default)]
struct MockOverpass {
    reply: Arc<Mutex<String>>,
    query_count: Arc<Mutex<usize>>,
}

async fn spawn_mock_overpass(mock: MockOverpass) -> String {
    let router = Router::new()
        .route(
            "/api/interpreter",
            post(|State(mock): State<MockOverpass>| async move {
                *mock.query_count.lock().unwrap() += 1;
                mock.reply.lock().unwrap().clone()
            }),
        )
        .with_state(mock);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}/api/interpreter")
}

fn polyline_length_m(polyline: &[[f64; 2]]) -> f64 {
    polyline
        .windows(2)
        .map(|pair| {
            let north = (pair[1][0] - pair[0][0]) * 111_320.0;
            let east = (pair[1][1] - pair[0][1]) * 111_320.0 * pair[0][0].to_radians().cos();
            north.hypot(east)
        })
        .sum()
}

fn osm_highway_for(kind: &str) -> &'static str {
    match kind {
        "road" => "residential",
        "walkway" => "footway",
        "steps" => "steps",
        _ => "path",
    }
}

struct TracedEdge {
    id: String,
    from: String,
    to: String,
    kind: String,
    polyline: Vec<[f64; 2]>,
}

#[tokio::test]
async fn similarity_check_finds_the_trail_osm_lacks_and_caches_overpass() {
    let mock = MockOverpass::default();
    let overpass_url = spawn_mock_overpass(mock.clone()).await;
    // SAFETY: this test binary has one test; nothing else reads the environment concurrently.
    unsafe { std::env::set_var("OVERPASS_API_URL", &overpass_url) };
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");

    let unknown = client.post(format!("{base_url}/api/maps/no-such-map/osm-similarity")).send().await.unwrap();
    assert_eq!(unknown.status(), 404);

    use base64::Engine as _;
    let created: JsonValue = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": base64::engine::general_purpose::STANDARD.encode(fs::read("tests/fixtures/gyoda_town.png").unwrap()),
            "name": "Gyoda similarity",
            "map_type": "town",
            "anchor1_px": [185.0, 300.0],
            "anchor1_gps": [35.7195830, 139.9730083],
            "anchor2_px": [1400.0, 265.0],
            "anchor2_gps": [35.7199986, 139.9950461],
            "use_vlm_pois": false,
            "use_vlm_paths": false,
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let map_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(*mock.query_count.lock().unwrap(), 0, "the scan did not ask for an OSM merge");

    // The traced network, one direction of each edge.
    let overview: JsonValue = client
        .get(format!("{base_url}/api/route?scenario={map_id}&lat=35.7197&lon=139.984"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let network = overview["network"].as_array().unwrap();
    let all_ids: HashSet<&str> = network.iter().filter_map(|edge| edge["id"].as_str()).collect();
    let edges: Vec<TracedEdge> = network
        .iter()
        .filter(|edge| edge["type"] == "PATH_TO")
        .filter(|edge| {
            let id = edge["id"].as_str().unwrap();
            !id.strip_suffix("-rev").is_some_and(|forward| all_ids.contains(forward))
        })
        .map(|edge| TracedEdge {
            id: edge["id"].as_str().unwrap().to_string(),
            from: edge["from"].as_str().unwrap().to_string(),
            to: edge["to"].as_str().unwrap().to_string(),
            kind: edge["kind"].as_str().unwrap_or("trail").to_string(),
            polyline: edge["polyline"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| [pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap()])
                .collect(),
        })
        .filter(|edge| edge.polyline.len() >= 2)
        .collect();
    let mut degree: HashMap<&str, usize> = HashMap::new();
    for edge in &edges {
        *degree.entry(edge.from.as_str()).or_default() += 1;
        *degree.entry(edge.to.as_str()).or_default() += 1;
    }
    // OSM lacks the longest path that meets other paths at both ends.
    let hidden = edges
        .iter()
        .filter(|edge| edge.from != edge.to && degree[edge.from.as_str()] >= 2 && degree[edge.to.as_str()] >= 2)
        .max_by(|left, right| polyline_length_m(&left.polyline).total_cmp(&polyline_length_m(&right.polyline)))
        .expect("a path between two junctions");
    assert!(polyline_length_m(&hidden.polyline) > 120.0, "the hidden path is long enough to report");

    // OSM: every other traced path, with junctions as shared nodes.
    let mut node_ids: HashMap<String, i64> = HashMap::new();
    let mut elements: Vec<JsonValue> = Vec::new();
    let mut next_id = 1_000_000_i64;
    let mut node_for = |key: String, point: [f64; 2], elements: &mut Vec<JsonValue>| -> i64 {
        if let Some(&id) = node_ids.get(&key) {
            return id;
        }
        next_id += 1;
        node_ids.insert(key, next_id);
        elements.push(json!({"type": "node", "id": next_id, "lat": point[0], "lon": point[1], "version": 1, "changeset": 1}));
        next_id
    };
    let mut ways = Vec::new();
    for (way_number, edge) in edges.iter().filter(|edge| edge.id != hidden.id).enumerate() {
        let last = edge.polyline.len() - 1;
        let nodes: Vec<i64> = edge
            .polyline
            .iter()
            .enumerate()
            .map(|(index, &point)| {
                let key = match index {
                    0 => edge.from.clone(),
                    index if index == last => edge.to.clone(),
                    index => format!("{}#{index}", edge.id),
                };
                node_for(key, point, &mut elements)
            })
            .collect();
        ways.push(json!({
            "type": "way", "id": 5_000 + way_number as i64, "version": 1, "changeset": 1, "nodes": nodes,
            "tags": {"highway": osm_highway_for(&edge.kind)},
        }));
    }
    elements.extend(ways);
    *mock.reply.lock().unwrap() = json!({"version": 0.6, "elements": elements}).to_string();

    // First check: no OSM cached yet, so Overpass is asked once.
    let report: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-similarity"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(report["osm_source"], "overpass", "{report}");
    assert_eq!(*mock.query_count.lock().unwrap(), 1);
    assert_eq!(report["map_id"], map_id.as_str());
    assert_eq!(report["georeference_error_source"], "estimated");
    assert_eq!(report["georeference_error_m"], trailgraph::osm_similarity::MIN_GEOREFERENCE_ERROR_METERS);
    let precision = report["precision"].as_f64().unwrap();
    let recall = report["recall"].as_f64().unwrap();
    assert!(precision > 0.8 && precision < 1.0, "{precision}");
    assert!(recall > 0.95, "{recall}");
    let trails = report["trails_to_check"].as_array().unwrap();
    let found = trails
        .iter()
        .find(|trail| trail["path_ids"].as_array().unwrap().iter().any(|id| id == hidden.id.as_str()))
        .unwrap_or_else(|| panic!("the path OSM lacks is a trail to check: {report}"));
    assert!(found["joins"].as_u64().unwrap() >= 2);
    assert!(found["length_m"].as_f64().unwrap() > 0.5 * polyline_length_m(&hidden.polyline));
    let check = &report["detection_check"];
    assert!(check["hidden"].as_u64().unwrap() >= 1, "{check}");
    assert!(check["recall"].as_f64().unwrap() >= 0.5, "{check}");

    // Again: read from the cache, and a given georeference error sets the tolerance.
    let given: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-similarity"))
        .json(&json!({"georeference_error_m": 7.5}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(given["osm_source"], "cache");
    assert_eq!(*mock.query_count.lock().unwrap(), 1, "Overpass is asked once per map");
    assert_eq!(given["georeference_error_source"], "given");
    assert_eq!(given["tolerance_m"], 15.0);

    // The check only reads: the review it set up has nothing approved for export or upload.
    let review: JsonValue = client
        .get(format!("{base_url}/api/maps/{map_id}/osm-review"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(review["seed"]["source_url"], overpass_url.as_str(), "{review}");
    assert_eq!(review["approved"], 0);
    let osc = client.get(format!("{base_url}/api/maps/{map_id}/export-osc")).send().await.unwrap().text().await.unwrap();
    assert!(!osc.contains("<create>") && !osc.contains("<modify>") && !osc.contains("<delete>"), "{osc}");
}
