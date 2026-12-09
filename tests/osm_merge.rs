//! Two-way OpenStreetMap merge over HTTP: an Overpass reply is cached as `:OsmSeed`, compared
//! with a scanned town map, reviewed, exported as `.osc` / JOSM / GeoJSON, and uploaded as one
//! changeset to a mock OSM API v0.6 server.

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{post, put};
use axum::Router;
use serde_json::{json, Value as JsonValue};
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
    let path = std::env::temp_dir().join(format!("trailgraph_osm_merge_{nanos}"));
    fs::create_dir_all(&path).unwrap();
    let app_state = AppState::open_with_dirs(path.clone(), Path::new("web").to_path_buf()).expect("open AppState");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, build_router(app_state)).await.unwrap() });
    (format!("http://{address}"), TempDirGuard(path))
}

/// What the mock OSM API saw, in order: `(method and path, authorization, body)`.
type CallLog = Arc<Mutex<Vec<(String, String, String)>>>;

const MOCK_CHANGESET_ID: i64 = 4321;

async fn spawn_mock_osm_api() -> (String, CallLog) {
    let calls: CallLog = Arc::new(Mutex::new(Vec::new()));
    let record = |calls: &CallLog, label: String, headers: &HeaderMap, body: &Bytes| {
        let authorization = headers.get("authorization").and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
        calls.lock().unwrap().push((label, authorization, String::from_utf8_lossy(body).to_string()));
    };
    let router = Router::new()
        .route(
            "/api/0.6/changeset/create",
            put(move |State(calls): State<CallLog>, headers: HeaderMap, body: Bytes| async move {
                record(&calls, "PUT create".into(), &headers, &body);
                if headers.get("authorization").and_then(|value| value.to_str().ok()) != Some("Bearer test-token") {
                    return (StatusCode::UNAUTHORIZED, "Couldn't authenticate you".to_string());
                }
                (StatusCode::OK, MOCK_CHANGESET_ID.to_string())
            }),
        )
        .route(
            "/api/0.6/changeset/{changeset_id}/upload",
            post(move |State(calls): State<CallLog>, AxumPath(changeset_id): AxumPath<i64>, headers: HeaderMap, body: Bytes| async move {
                record(&calls, format!("POST upload {changeset_id}"), &headers, &body);
                let text = String::from_utf8_lossy(&body).to_string();
                let mut lines = vec!["<diffResult version=\"0.6\" generator=\"mock\">".to_string()];
                let mut next_id = 900_000;
                for tag in text.split('<').skip(1) {
                    let name = tag.split_whitespace().next().unwrap_or_default();
                    if name != "node" && name != "way" {
                        continue;
                    }
                    let Some(id) = tag.split("id=\"").nth(1).and_then(|rest| rest.split('"').next()) else {
                        continue;
                    };
                    let id: i64 = id.parse().unwrap();
                    let version: u32 = tag.split("version=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap().parse().unwrap();
                    let section_start = text.find(&format!("<{name} id=\"{id}\"")).unwrap();
                    let in_delete = text[..section_start].rfind("<delete>") > text[..section_start].rfind("<modify>")
                        && text[..section_start].rfind("<delete>") > text[..section_start].rfind("<create>");
                    if in_delete {
                        lines.push(format!("<{name} old_id=\"{id}\"/>"));
                    } else if id < 0 {
                        next_id += 1;
                        lines.push(format!("<{name} old_id=\"{id}\" new_id=\"{next_id}\" new_version=\"1\"/>"));
                    } else {
                        lines.push(format!("<{name} old_id=\"{id}\" new_id=\"{id}\" new_version=\"{}\"/>", version + 1));
                    }
                }
                lines.push("</diffResult>".into());
                (StatusCode::OK, lines.join("\n"))
            }),
        )
        .route(
            "/api/0.6/changeset/{changeset_id}/close",
            put(move |State(calls): State<CallLog>, AxumPath(changeset_id): AxumPath<i64>, headers: HeaderMap, body: Bytes| async move {
                record(&calls, format!("PUT close {changeset_id}"), &headers, &body);
                StatusCode::OK
            }),
        )
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}"), calls)
}

fn item<'a>(review: &'a JsonValue, item_id: &str) -> &'a JsonValue {
    review["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["item_id"] == item_id)
        .unwrap_or_else(|| panic!("no item {item_id}"))
}

#[tokio::test]
async fn osm_merge_review_export_and_changeset_upload() {
    let (base_url, _guard) = spawn_test_server().await;
    let (mock_api_url, calls) = spawn_mock_osm_api().await;
    // SAFETY: this test binary has one test; nothing else reads the environment concurrently.
    unsafe { std::env::set_var("OSM_SANDBOX_API_URL", &mock_api_url) };
    let client = trailgraph::http_client::default_client().expect("HTTP client");

    use base64::Engine as _;
    let created: JsonValue = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": base64::engine::general_purpose::STANDARD.encode(fs::read("tests/fixtures/gyoda_town.png").unwrap()),
            "name": "Gyoda OSM merge",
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

    // Before any fetch there is nothing to compare.
    let early = client.post(format!("{base_url}/api/maps/{map_id}/osm-diff")).send().await.unwrap();
    assert_eq!(early.status(), 409);

    // The map's drawn paths, for placing OSM features beside and away from them.
    let overview: JsonValue = client
        .get(format!("{base_url}/api/route?scenario={map_id}&lat=35.7197&lon=139.984"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let vertices: Vec<[f64; 2]> = overview["network"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| edge["type"] != "SNAPPED_TO")
        .flat_map(|edge| edge["polyline"].as_array().unwrap().clone())
        .map(|pair| [pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap()])
        .collect();
    let center = [
        vertices.iter().map(|vertex| vertex[0]).sum::<f64>() / vertices.len() as f64,
        vertices.iter().map(|vertex| vertex[1]).sum::<f64>() / vertices.len() as f64,
    ];
    let meters = |from: [f64; 2], to: [f64; 2]| {
        let north = (to[0] - from[0]) * 111_320.0;
        let east = (to[1] - from[1]) * 111_320.0 * from[0].to_radians().cos();
        north.hypot(east)
    };
    let toilet_spot = *vertices
        .iter()
        .find(|vertex| (250.0..450.0).contains(&meters(**vertex, center)))
        .expect("a path vertex 250–450 m from the centre");

    // A surveyed-by-signboard toilet the map shows, with a name OSM lacks.
    let poi_create: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "CREATE (p:POI {id: 'osm-test-toilet', name: '第1トイレ', name_en: 'Toilet No.1', category: 'landmark', lat: $lat, lon: $lon, scn: $map_id, map_id: $map_id, hidden: false, goal: false})",
            "params": {"lat": toilet_spot[0], "lon": toilet_spot[1]},
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(poi_create["mutated"], true, "{poi_create}");

    let overpass_reply = json!({
        "version": 0.6,
        "elements": [
            {"type": "node", "id": 2001, "lat": toilet_spot[0] + 0.00003, "lon": toilet_spot[1], "version": 5, "changeset": 70,
             "tags": {"amenity": "toilets", "opening_hours": "24/7", "fee": "no"}},
            {"type": "node", "id": 2002, "lat": center[0], "lon": center[1], "version": 2, "changeset": 71,
             "tags": {"amenity": "toilets", "name": "旧公衆トイレ"}},
            {"type": "node", "id": 2003, "lat": center[0] + 0.0004, "lon": center[1], "version": 1, "changeset": 72,
             "tags": {"amenity": "restaurant", "name": "Not on a town signboard"}}
        ]
    });
    let review: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-seed"))
        .json(&json!({"overpass_json": overpass_reply}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(review["seed"]["element_count"], 3, "{review}");
    let toilet = item(&review, "poi:osm-test-toilet");
    assert_eq!(toilet["status"], "modified");
    assert_eq!(toilet["osm"]["osm_id"], 2001);
    assert_eq!(toilet["proposed_tags"]["name"], "第1トイレ");
    assert_eq!(toilet["proposed_tags"]["opening_hours"], "24/7");
    let missing = item(&review, "osm:node/2002");
    assert_eq!(missing["status"], "candidate_removed");
    assert_eq!(missing["exportable"], false);
    assert!(review["items"].as_array().unwrap().iter().all(|entry| entry["item_id"] != "osm:node/2003"));

    // Nothing is approved yet: the files change nothing, and nothing is uploaded.
    let pending_osc = client.get(format!("{base_url}/api/maps/{map_id}/export-osc")).send().await.unwrap().text().await.unwrap();
    assert!(pending_osc.contains("<osmChange version=\"0.6\" generator=\"TrailGraph\">"));
    for section in ["<create>", "<modify>", "<delete>"] {
        assert!(!pending_osc.contains(section), "{pending_osc}");
    }
    let nothing = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-upload"))
        .json(&json!({"access_token": "test-token", "changeset_comment": "Add toilet names from the Gyoda signboard"}))
        .send()
        .await
        .unwrap();
    assert_eq!(nothing.status(), 409);
    assert!(calls.lock().unwrap().is_empty());

    // Approve the name with one more tag, and confirm the missing toilet as gone.
    let approve = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-review"))
        .json(&json!({"item_id": "poi:osm-test-toilet", "decision": "approve", "tag_overrides": {"wheelchair": "no"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(approve.status(), 200);
    let refused = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-review"))
        .json(&json!({"item_id": "osm:node/2002", "decision": "approve"}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 422, "a missing feature needs deprecate or delete");
    let confirmed: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-review"))
        .json(&json!({"item_id": "osm:node/2002", "decision": "delete"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(item(&confirmed, "osm:node/2002")["effective_status"], "confirmed_removed");
    assert_eq!(confirmed["approved"], 2);

    // A fresh comparison keeps the decisions.
    let compared: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-diff"))
        .json(&json!({"tolerance_m": 25.0}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(item(&compared, "osm:node/2002")["review"]["removal_action"], "delete");
    assert_eq!(item(&compared, "poi:osm-test-toilet")["review"]["tag_overrides"]["wheelchair"], "no");

    let osc = client.get(format!("{base_url}/api/maps/{map_id}/export-osc")).send().await.unwrap().text().await.unwrap();
    assert!(osc.contains("<modify>\n    <node id=\"2001\" version=\"5\""), "{osc}");
    for tag in ["k=\"name\" v=\"第1トイレ\"", "k=\"name:en\" v=\"Toilet No.1\"", "k=\"opening_hours\" v=\"24/7\"", "k=\"fee\" v=\"no\"", "k=\"wheelchair\" v=\"no\"", "k=\"amenity\" v=\"toilets\""] {
        assert!(osc.contains(tag), "missing {tag}: {osc}");
    }
    assert!(osc.contains("<delete>\n    <node id=\"2002\" version=\"2\""), "{osc}");
    assert!(!osc.contains("<create>"), "pending new paths are not exported: {osc}");
    let josm = client.get(format!("{base_url}/api/maps/{map_id}/export-osm?format=josm")).send().await.unwrap().text().await.unwrap();
    assert!(josm.contains("<osm version=\"0.6\" generator=\"TrailGraph\" upload=\"true\">"));
    assert!(josm.contains("id=\"2001\" visible=\"true\" version=\"5\" action=\"modify\""), "{josm}");
    assert!(josm.contains("id=\"2002\" visible=\"true\" version=\"2\" action=\"delete\""), "{josm}");
    let geojson: JsonValue = client
        .get(format!("{base_url}/api/maps/{map_id}/export-osm?format=geojson"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let toilet_feature = geojson["features"].as_array().unwrap().iter().find(|feature| feature["id"] == "poi:osm-test-toilet").unwrap();
    assert_eq!(toilet_feature["properties"]["osm_status"], "modified");
    let coordinates = toilet_feature["geometry"]["coordinates"].as_array().unwrap();
    assert!((coordinates[0].as_f64().unwrap() - toilet_spot[1]).abs() < 1e-9, "[lon, lat] order, OSM's position kept");
    let bad_format = client.get(format!("{base_url}/api/maps/{map_id}/export-osm?format=pbf")).send().await.unwrap();
    assert_eq!(bad_format.status(), 400);

    // OSM data never joins the map: not in its detail, its share bundle, or as map-scoped nodes.
    let detail = client.get(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap().text().await.unwrap();
    let bundle = client.get(format!("{base_url}/api/maps/{map_id}/export?image=false")).send().await.unwrap().text().await.unwrap();
    for text in [&detail, &bundle] {
        assert!(!text.contains("旧公衆トイレ") && !text.contains("OsmSeed") && !text.contains("OsmRemovalCandidate"));
        assert!(!text.contains("opening_hours") && !text.contains("osm_review"), "the review stays on this device");
    }

    // Upload guards: a short comment, an unconfirmed production upload, a refused token.
    for (body, expected_status) in [
        (json!({"access_token": "test-token", "changeset_comment": "fix"}), 422),
        (json!({"access_token": "test-token", "target": "production", "changeset_comment": "Add toilet names from the signboard"}), 422),
        (json!({"access_token": "", "changeset_comment": "Add toilet names from the signboard"}), 422),
    ] {
        let response = client.post(format!("{base_url}/api/maps/{map_id}/osm-upload")).json(&body).send().await.unwrap();
        assert_eq!(response.status(), expected_status, "{body}");
    }
    let wrong_token = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-upload"))
        .json(&json!({"access_token": "stale", "changeset_comment": "Add toilet names from the Gyoda signboard"}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_token.status(), 502);
    assert!(wrong_token.text().await.unwrap().contains("HTTP 401"));
    calls.lock().unwrap().clear();

    let uploaded: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-upload"))
        .json(&json!({"access_token": "test-token", "target": "sandbox", "changeset_comment": "Add toilet names from the Gyoda signboard; remove a demolished toilet (survey)"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(uploaded["changeset_id"], MOCK_CHANGESET_ID, "{uploaded}");
    assert_eq!(uploaded["counts"]["modify"], 1);
    assert_eq!(uploaded["counts"]["delete"], 1);
    {
        let log = calls.lock().unwrap();
        let labels: Vec<&str> = log.iter().map(|(label, _, _)| label.as_str()).collect();
        assert_eq!(labels, ["PUT create", "POST upload 4321", "PUT close 4321"]);
        assert!(log.iter().all(|(_, authorization, _)| authorization == "Bearer test-token"));
        let changeset_body = &log[0].2;
        assert!(changeset_body.contains("<tag k=\"created_by\" v=\"TrailGraph/"));
        assert!(changeset_body.contains("<tag k=\"source\" v=\"survey;signboard\"/>"));
        assert!(changeset_body.contains("remove a demolished toilet"));
        let upload_body = &log[1].2;
        assert!(upload_body.contains("<node id=\"2001\" version=\"5\" changeset=\"4321\""), "{upload_body}");
        assert!(upload_body.contains("<node id=\"2002\" version=\"2\" changeset=\"4321\""), "{upload_body}");
    }
    let after = &uploaded["review"];
    assert_eq!(item(after, "poi:osm-test-toilet")["effective_status"], "uploaded");
    assert_eq!(item(after, "poi:osm-test-toilet")["osm"]["version"], 6);
    assert_eq!(after["changesets"][0]["changeset_id"], MOCK_CHANGESET_ID);
    // The changed OSM elements are dropped from the cache: their versions are stale now.
    assert_eq!(after["seed"]["element_count"], 1);

    let map_record: JsonValue = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({"query": "MATCH (m:MapRecord {id: $map_id}) RETURN m.osm_changeset_id AS changeset_id"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(map_record["rows"][0]["changeset_id"], MOCK_CHANGESET_ID, "{map_record}");

    // Uploaded items cannot be re-decided or sent twice.
    let again = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-upload"))
        .json(&json!({"access_token": "test-token", "changeset_comment": "Add toilet names from the Gyoda signboard"}))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 409);
    let redecide = client
        .post(format!("{base_url}/api/maps/{map_id}/osm-review"))
        .json(&json!({"item_id": "poi:osm-test-toilet", "decision": "ignore"}))
        .send()
        .await
        .unwrap();
    assert_eq!(redecide.status(), 409);

    // Deleting the map deletes its OSM records (counted through a second map, imported from the
    // light share bundle under another id; the bundle carries none of them).
    let imported: JsonValue = client
        .post(format!("{base_url}/api/maps/import"))
        .body(bundle.replace(&map_id, "osm-merge-witness"))
        .header("content-type", "application/json")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let other_map_id = imported["imported"][0]["map_id"].as_str().unwrap_or_else(|| panic!("{imported}")).to_string();
    assert_ne!(other_map_id, map_id);
    let seed_count_query = json!({"query": "MATCH (s:OsmSeed) RETURN count(s) AS total"});
    let count_seed = || async {
        let reply: JsonValue = client
            .post(format!("{base_url}/api/maps/{other_map_id}/cypher"))
            .json(&seed_count_query)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        reply["rows"][0]["total"].as_i64().unwrap_or_else(|| panic!("{reply}"))
    };
    assert_eq!(count_seed().await, 1);
    assert_eq!(client.delete(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap().status(), 200);
    assert_eq!(count_seed().await, 0);
}
