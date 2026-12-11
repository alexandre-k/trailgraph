use serde_json::{json, Value as JsonValue};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use trailgraph::server::{build_router, AppState};

struct TempDirGuard {
    path: std::path::PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

async fn spawn_test_server() -> (String, TempDirGuard) {
    let temp_dir = TempDirGuard::new("trailgraph_api_test");
    let app_state = AppState::open_with_dirs(temp_dir.path.clone(), Path::new("web").to_path_buf())
        .expect("open test AppState");
    let router = build_router(app_state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (format!("http://{}", addr), temp_dir)
}

fn append_multipart_field(body: &mut Vec<u8>, boundary: &str, name: &str, value: &[u8], file_info: Option<(&str, &str)>) {
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    if let Some((filename, mime)) = file_info {
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
            )
            .as_bytes(),
        );
    } else {
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(value);
    body.extend_from_slice(b"\r\n");
}

#[tokio::test]
async fn maps_upload_history_cypher_and_routing_end_to_end() {
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");

    // 1. Health check
    let health = client
        .get(format!("{base_url}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
    assert_eq!(health.text().await.unwrap(), "ok");

    // 2. Multipart upload with cached ski image + VLM fixture
    let image_bytes = fs::read("tests/fixtures/hakuba_ski.png").unwrap();
    let fixture_bytes = fs::read("tests/fixtures/hakuba_ski_vlm.json").unwrap();
    let boundary = "----TrailGraphTestBoundary7357";
    let mut multipart_body = Vec::new();
    append_multipart_field(
        &mut multipart_body,
        boundary,
        "image",
        &image_bytes,
        Some(("hakuba_ski.png", "image/png")),
    );
    append_multipart_field(
        &mut multipart_body,
        boundary,
        "vlm_fixture",
        &fixture_bytes,
        Some(("hakuba_ski_vlm.json", "application/json")),
    );
    append_multipart_field(&mut multipart_body, boundary, "name", b"Hakuba Integration Ski", None);
    append_multipart_field(&mut multipart_body, boundary, "map_type", b"ski", None);
    append_multipart_field(&mut multipart_body, boundary, "pin1_px", b"190,490", None);
    append_multipart_field(&mut multipart_body, boundary, "pin1_gps", b"36.69800,137.83300", None);
    append_multipart_field(&mut multipart_body, boundary, "pin2_px", b"380,120", None);
    append_multipart_field(&mut multipart_body, boundary, "pin2_gps", b"36.70620,137.82350", None);
    multipart_body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let create_response = client
        .post(format!("{base_url}/api/maps"))
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(multipart_body)
        .send()
        .await
        .unwrap();
    assert_eq!(create_response.status(), 201);
    let created: JsonValue = create_response.json().await.unwrap();
    let map_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["name"], "Hakuba Integration Ski");
    assert_eq!(created["map_type"], "ski");
    assert_eq!(created["vlm_status"], "fixture");
    assert_eq!(created["geojson"]["type"], "FeatureCollection");
    assert!(created["stats"]["snapped_poi_count"].as_u64().unwrap() >= 2);

    // 3. List maps in History
    let list_response = client
        .get(format!("{base_url}/api/maps"))
        .send()
        .await
        .unwrap();
    assert_eq!(list_response.status(), 200);
    let listed: JsonValue = list_response.json().await.unwrap();
    let maps = listed["maps"].as_array().unwrap();
    assert!(maps.iter().any(|entry| entry["id"] == map_id));

    // 4. Load map detail + saved JPEG image
    let detail_response = client
        .get(format!("{base_url}/api/maps/{map_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(detail_response.status(), 200);
    let detail: JsonValue = detail_response.json().await.unwrap();
    assert_eq!(detail["id"], map_id);
    assert_eq!(detail["geojson"]["type"], "FeatureCollection");
    assert!(detail["bounds"]["min_lat"].as_f64().is_some());

    let image_response = client
        .get(format!("{base_url}/api/maps/{map_id}/image"))
        .send()
        .await
        .unwrap();
    assert_eq!(image_response.status(), 200);
    assert!(!image_response.bytes().await.unwrap().is_empty());

    // 5. Execute raw Cypher queries (SNAPPED_TO check + shortestPath filtered by ski difficulty)
    let snap_cypher = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) RETURN p.name AS poi_name, p.lat AS lat, p.lon AS lon, j.id AS junction_id"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(snap_cypher.status(), 200);
    let snap_json: JsonValue = snap_cypher.json().await.unwrap();
    assert!(snap_json["row_count"].as_u64().unwrap() >= 2);

    let shortest_cypher = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "MATCH (a:POI {map_id: $map_id}), (b:POI {map_id: $map_id}) WHERE a.id <> b.id MATCH p = shortestPath((a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO*1..30]-(b)) RETURN a.name AS from_poi, b.name AS to_poi, length(p) AS hops LIMIT 5"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(shortest_cypher.status(), 200);
    let shortest_json: JsonValue = shortest_cypher.json().await.unwrap();
    assert!(shortest_json["row_count"].as_u64().unwrap() >= 1);

    // 6. Routing endpoint against persisted map
    let route_response = client
        .get(format!(
            "{base_url}/api/route?scenario={map_id}&lat=36.69800&lon=137.83300"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(route_response.status(), 200);
    let route_json: JsonValue = route_response.json().await.unwrap();
    assert!(!route_json["network"].as_array().unwrap().is_empty());

    // 7. JSON upload with base64 gyoda town fixture (and graceful offline CV-only fallback when no fixture)
    let gyoda_bytes = fs::read("tests/fixtures/gyoda_town.png").unwrap();
    let gyoda_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(gyoda_bytes)
    };
    let json_create = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": gyoda_b64,
            "name": "Gyoda JSON Upload",
            "map_type": "town",
            "anchor1_px": [185.0, 300.0],
            "anchor1_gps": [35.7195830, 139.9730083],
            "anchor2_px": [1400.0, 265.0],
            "anchor2_gps": [35.7199986, 139.9950461],
            "vlm_url": "http://127.0.0.1:1/v1/chat/completions"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(json_create.status(), 201);
    let json_created: JsonValue = json_create.json().await.unwrap();
    assert_eq!(json_created["name"], "Gyoda JSON Upload");
    assert!(json_created["stats"]["edge_count"].as_u64().unwrap() >= 1);
    let gyoda_map_id = json_created["id"].as_str().unwrap().to_string();

    // 8. Delete a single map: record, scoped graph, and image disappear
    let delete_response = client
        .delete(format!("{base_url}/api/maps/{map_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(delete_response.status(), 200);
    let delete_json: JsonValue = delete_response.json().await.unwrap();
    assert_eq!(delete_json["deleted"], json!([map_id]));

    let deleted_detail = client
        .get(format!("{base_url}/api/maps/{map_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(deleted_detail.status(), 404);
    let deleted_image = client
        .get(format!("{base_url}/api/maps/{map_id}/image"))
        .send()
        .await
        .unwrap();
    assert_eq!(deleted_image.status(), 404);
    let deleted_route: JsonValue = client
        .get(format!(
            "{base_url}/api/route?scenario={map_id}&lat=36.69800&lon=137.83300"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap_or(JsonValue::Null);
    assert!(deleted_route["network"]
        .as_array()
        .map_or(true, |network| network.is_empty()));

    let repeat_delete = client
        .delete(format!("{base_url}/api/maps/{map_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(repeat_delete.status(), 404);
    let unknown_map_delete = client
        .delete(format!("{base_url}/api/maps/park"))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_map_delete.status(), 404);

    let listed_after_delete: JsonValue = client
        .get(format!("{base_url}/api/maps"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let remaining_ids: Vec<&str> = listed_after_delete["maps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    assert_eq!(remaining_ids, vec![gyoda_map_id.as_str()]);

    // 9. Clear all maps
    let clear_response = client
        .delete(format!("{base_url}/api/maps"))
        .send()
        .await
        .unwrap();
    assert_eq!(clear_response.status(), 200);
    let clear_json: JsonValue = clear_response.json().await.unwrap();
    assert_eq!(clear_json["deleted"], json!([gyoda_map_id]));
    let listed_after_clear: JsonValue = client
        .get(format!("{base_url}/api/maps"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(listed_after_clear["maps"].as_array().unwrap().is_empty());

    // A fresh database holds no built-in demo data: the default map is empty, not an error.
    let default_map_route = client
        .get(format!("{base_url}/api/route?scenario=park&lat=35.66905&lon=139.6985"))
        .send()
        .await
        .unwrap();
    assert_eq!(default_map_route.status(), 200);
    let default_map_route_json: JsonValue = default_map_route.json().await.unwrap();
    assert!(default_map_route_json["network"].as_array().unwrap().is_empty());
}

async fn spawn_mock_vlm_server(plan_json: JsonValue) -> String {
    let payload_text = plan_json.to_string();
    let router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move || {
            let content_text = payload_text.clone();
            async move {
                axum::Json(json!({
                    "choices": [{
                        "message": {
                            "content": content_text
                        }
                    }]
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock VLM listener");
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{address}/v1/chat/completions")
}

#[tokio::test]
async fn vlm_poi_refresh_cypher_hook_and_manual_poi_auto_snap_end_to_end() {
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");

    let gyoda_bytes = fs::read("tests/fixtures/gyoda_town.png").unwrap();
    let gyoda_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(gyoda_bytes)
    };
    let gyoda_fixture: JsonValue =
        serde_json::from_slice(&fs::read("tests/fixtures/gyoda_town_vlm.json").unwrap()).unwrap();

    let create_response = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": gyoda_b64,
            "name": "Gyoda Refresh E2E",
            "map_type": "town",
            "anchor1_px": [185.0, 300.0],
            "anchor1_gps": [35.7195830, 139.9730083],
            "anchor2_px": [1400.0, 265.0],
            "anchor2_gps": [35.7199986, 139.9950461],
            "vlm_fixture": gyoda_fixture
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_response.status(), 201);
    let created: JsonValue = create_response.json().await.unwrap();
    let map_id = created["id"].as_str().unwrap().to_string();

    let mock_vlm_url = spawn_mock_vlm_server(json!({
        "map_type": "town",
        "pois": [
            {"id": "vlm_1", "name": "行田公園 (Gyoda Park)", "category": "park", "x": 0.215, "y": 0.305},
            {"id": "vlm_2", "name": "ヨークフーズ (York Foods)", "category": "shop", "x": 0.565, "y": 0.625}
        ],
        "legend": []
    }))
    .await;

    // 1. Direct POST /api/maps/{id}/pois/refresh
    let refresh_response = client
        .post(format!("{base_url}/api/maps/{map_id}/pois/refresh"))
        .json(&json!({ "vlm_url": mock_vlm_url }))
        .send()
        .await
        .unwrap();
    assert_eq!(refresh_response.status(), 200);
    let refresh_json: JsonValue = refresh_response.json().await.unwrap();
    assert_eq!(refresh_json["vlm_status"], "live");
    assert_eq!(refresh_json["poi_count"], 2);
    assert_eq!(refresh_json["snapped_poi_count"], 2);
    let refreshed_pois = refresh_json["pois"].as_array().unwrap();
    assert!(refreshed_pois.iter().all(|poi| {
        poi["snapped"] == true && poi["snapped_junction_id"].as_str().is_some()
    }));

    // 2. Unreachable VLM endpoint returns 502 and preserves existing POIs
    let failed_refresh = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "CALL trailgraph.refresh_pois()",
            "params": { "vlm_url": "http://127.0.0.1:1/v1/chat/completions" }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(failed_refresh.status(), 502);

    // 3. Successful CALL trailgraph.refresh_pois() via Cypher endpoint
    let cypher_refresh = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "CALL trailgraph.refresh_pois()",
            "params": { "vlm_url": mock_vlm_url }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(cypher_refresh.status(), 200);
    let cypher_refresh_json: JsonValue = cypher_refresh.json().await.unwrap();
    assert_eq!(cypher_refresh_json["refreshed_pois"], true);
    assert_eq!(cypher_refresh_json["row_count"], 2);

    // Find a junction reachable from 行田公園 so the custom POI snaps onto the same connected component
    let reachable_res = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "MATCH (a:POI {scn: $scn})-[:SNAPPED_TO]->(start)-[:PATH_TO|PATH|SKI_RUN|LIFT_TO|EXIT_TO*1..8]-(other:Junction) WHERE a.name CONTAINS '行田公園' AND other.id <> start.id RETURN other.lat AS lat, other.lon AS lon LIMIT 1"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(reachable_res.status(), 200);
    let reachable_json: JsonValue = reachable_res.json().await.unwrap();
    let target_lat = reachable_json["rows"][0]["lat"].as_f64().unwrap_or(35.7200);
    let target_lon = reachable_json["rows"][0]["lon"].as_f64().unwrap_or(139.9800);

    // 4. Manual CREATE (p:POI ...) triggers auto-snap
    let create_poi_query = format!(
        "CREATE (p:POI {{id: \"poi-custom-1\", scn: \"{map_id}\", name: \"Custom Spot\", category: \"pin\", lat: {target_lat}, lon: {target_lon}}}) RETURN p"
    );
    let create_poi_res = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({ "query": create_poi_query }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_poi_res.status(), 200);
    let create_poi_json: JsonValue = create_poi_res.json().await.unwrap();
    assert_eq!(create_poi_json["mutated"], true);
    let auto_snapped = create_poi_json["auto_snapped"].as_array().unwrap();
    assert_eq!(auto_snapped.len(), 1);
    assert_eq!(auto_snapped[0]["poi_id"], "poi-custom-1");

    // 5. Immediately route between 行田公園 and Custom Spot using shortestPath
    let shortest_res = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": format!(
                "MATCH (a:POI {{scn: \"{map_id}\"}})-[:SNAPPED_TO]->(start), (b:POI {{scn: \"{map_id}\"}})-[:SNAPPED_TO]->(goal) WHERE a.name CONTAINS \"行田公園\" AND b.name CONTAINS \"Custom Spot\" MATCH p = shortestPath((start)-[:PATH_TO|PATH|SKI_RUN|LIFT_TO|EXIT_TO*..40]-(goal)) RETURN a.name AS from_poi, b.name AS to_poi, [n IN nodes(p) | [n.lat, n.lon]] AS route_coords, reduce(m = 0.0, r IN relationships(p) | m + coalesce(r.dist_m, r.length_m, r.length_px, 0.0)) AS total_dist, p AS path"
            )
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(shortest_res.status(), 200);
    let shortest_json: JsonValue = shortest_res.json().await.unwrap();
    assert!(shortest_json["row_count"].as_u64().unwrap() >= 1);
    let route_coords = shortest_json["rows"][0]["route_coords"].as_array().unwrap();
    assert!(route_coords.len() >= 2);
    assert!(shortest_json["rows"][0]["total_dist"].as_f64().unwrap() > 0.0);
    assert!(!shortest_json["rows"][0]["path"].as_array().unwrap().is_empty());
}

/// Togakushi panorama pins (photo pixel of the 1313 × 982 image, GPS), as in `oblique_ski_map.rs`.
const TOGAKUSHI_PINS: [([f64; 2], [f64; 2]); 13] = [
    ([403.0, 121.0], [36.74648, 138.12039]),
    ([520.0, 367.0], [36.74863, 138.1083]),
    ([318.0, 211.0], [36.75056, 138.11311]),
    ([420.0, 494.0], [36.75239, 138.1022]),
    ([446.0, 493.0], [36.752, 138.10247]),
    ([381.0, 717.0], [36.7548, 138.09556]),
    ([811.0, 390.0], [36.74689, 138.10022]),
    ([464.0, 713.0], [36.75447, 138.09497]),
    ([580.0, 767.0], [36.75355, 138.09331]),
    ([707.0, 665.0], [36.75162, 138.09424]),
    ([826.0, 393.0], [36.74665, 138.09999]),
    ([1170.0, 703.0], [36.74679, 138.09063]),
    ([1187.0, 620.0], [36.74464, 138.09238]),
];

#[tokio::test]
async fn rectified_map_keeps_its_original_photo_for_map_view_poi_refresh_and_sharing() {
    let (base_url, guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");
    let image_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(fs::read("maps/togakushi_ski.png").unwrap())
    };
    let extra_anchors: Vec<JsonValue> = TOGAKUSHI_PINS[2..]
        .iter()
        .map(|(pixel, gps)| json!({ "px": pixel, "gps": gps }))
        .collect();
    let create_response = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": image_b64,
            "name": "Togakushi Original",
            "map_type": "ski",
            "anchor1_px": TOGAKUSHI_PINS[0].0,
            "anchor1_gps": TOGAKUSHI_PINS[0].1,
            "anchor2_px": TOGAKUSHI_PINS[1].0,
            "anchor2_gps": TOGAKUSHI_PINS[1].1,
            "img_w": 1313.0,
            "img_h": 982.0,
            "use_vlm_pois": false,
            "use_vlm_paths": false,
            "extra_anchors": extra_anchors,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_response.status(), 201);
    let created: JsonValue = create_response.json().await.unwrap();
    let map_id = created["id"].as_str().unwrap().to_string();

    // The scan response and the map detail both describe the original photo and its model.
    let original = &created["original_image"];
    assert_eq!(original["image_url"], format!("/api/maps/{map_id}/original-image"));
    let (original_width, original_height) = (original["width"].as_f64().unwrap(), original["height"].as_f64().unwrap());
    assert_eq!((original_width, original_height), (1280.0, 957.0));
    assert_eq!(original["rectification"]["control_points"].as_array().unwrap().len(), 13);
    assert_eq!(original["rectification"]["base_model"], "homography");
    let detail: JsonValue = client.get(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(detail["original_image"], *original);
    let original_photo = client.get(format!("{base_url}/api/maps/{map_id}/original-image")).send().await.unwrap();
    assert_eq!(original_photo.status(), 200);
    assert_eq!(original_photo.headers()[reqwest::header::CONTENT_TYPE], "image/jpeg");
    assert!(guard.path.join(format!("maps/{map_id}-original.jpg")).exists());

    // Refresh VLM reads the original photo: a POI the VLM puts on a pin comes back at the pin's
    // GPS position, through the same model as the rectified image.
    let pin_uv = |index: usize| [TOGAKUSHI_PINS[index].0[0] / 1313.0, TOGAKUSHI_PINS[index].0[1] / 982.0];
    let mock_vlm_url = spawn_mock_vlm_server(json!({
        "map_type": "ski",
        "pois": [
            {"id": "vlm_1", "name": "Lift station", "category": "station", "x": pin_uv(5)[0], "y": pin_uv(5)[1]},
            {"id": "vlm_2", "name": "Lodge", "category": "landmark", "x": pin_uv(9)[0], "y": pin_uv(9)[1]}
        ],
        "legend": []
    }))
    .await;
    let refresh_response = client
        .post(format!("{base_url}/api/maps/{map_id}/pois/refresh"))
        .json(&json!({ "vlm_url": mock_vlm_url }))
        .send()
        .await
        .unwrap();
    assert_eq!(refresh_response.status(), 200);
    let refreshed: JsonValue = refresh_response.json().await.unwrap();
    assert!(refreshed["vlm_detail"].as_str().unwrap().contains("original photo"), "{}", refreshed["vlm_detail"]);
    let refreshed_pois = refreshed["pois"].as_array().unwrap();
    assert_eq!(refreshed_pois.len(), 2);
    for (poi, pin_index) in refreshed_pois.iter().zip([5usize, 9]) {
        let pin_gps = TOGAKUSHI_PINS[pin_index].1;
        let error_meters = trailgraph::haversine(
            (poi["lat"].as_f64().unwrap(), poi["lon"].as_f64().unwrap()),
            (pin_gps[0], pin_gps[1]),
        );
        assert!(error_meters < 5.0, "{} is {error_meters:.1} m from its pin", poi["name"]);
    }

    // Export carries the original photo; deleting removes its file; import restores it.
    let bundle: JsonValue = client.get(format!("{base_url}/api/maps/{map_id}/export")).send().await.unwrap().json().await.unwrap();
    assert_eq!(bundle["maps"][0]["original_image"]["mime"], "image/jpeg");
    assert!(bundle["maps"][0]["map"].get("original_image_path").is_none());
    let deleted = client.delete(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap();
    assert_eq!(deleted.status(), 200);
    assert!(!guard.path.join(format!("maps/{map_id}-original.jpg")).exists());
    let imported = client.post(format!("{base_url}/api/maps/import")).json(&bundle).send().await.unwrap();
    assert_eq!(imported.status(), 200);
    let reimported: JsonValue = client.get(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(reimported["original_image"]["rectification"], original["rectification"]);
    let restored_photo = client.get(format!("{base_url}/api/maps/{map_id}/original-image")).send().await.unwrap();
    assert_eq!(restored_photo.status(), 200);
}

/// A scan with `Prefer: respond-async` answers 202 at once and runs in the background; polling
/// its job returns exactly what the synchronous call would have (phone scans of ski boards take
/// minutes, longer than a client should hold one request open).
#[tokio::test]
async fn background_scan_job_is_polled_until_the_map_is_stored() {
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");
    let boundary = "----TrailGraphJobBoundary4242";
    let mut multipart_body = Vec::new();
    append_multipart_field(
        &mut multipart_body,
        boundary,
        "image",
        &fs::read("tests/fixtures/hakuba_ski.png").unwrap(),
        Some(("hakuba_ski.png", "image/png")),
    );
    append_multipart_field(
        &mut multipart_body,
        boundary,
        "vlm_fixture",
        &fs::read("tests/fixtures/hakuba_ski_vlm.json").unwrap(),
        Some(("hakuba_ski_vlm.json", "application/json")),
    );
    append_multipart_field(&mut multipart_body, boundary, "name", b"Hakuba Background Job", None);
    append_multipart_field(&mut multipart_body, boundary, "map_type", b"ski", None);
    append_multipart_field(&mut multipart_body, boundary, "pin1_px", b"190,490", None);
    append_multipart_field(&mut multipart_body, boundary, "pin1_gps", b"36.69800,137.83300", None);
    append_multipart_field(&mut multipart_body, boundary, "pin2_px", b"380,120", None);
    append_multipart_field(&mut multipart_body, boundary, "pin2_gps", b"36.70620,137.82350", None);
    multipart_body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let preflight = client
        .request(reqwest::Method::OPTIONS, format!("{base_url}/api/maps"))
        .header("Origin", "https://localhost")
        .send()
        .await
        .unwrap();
    let allowed_headers = preflight.headers()["access-control-allow-headers"].to_str().unwrap().to_string();
    assert!(allowed_headers.contains("prefer"), "{allowed_headers}");

    let accepted = client
        .post(format!("{base_url}/api/maps"))
        .header(reqwest::header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .header("Prefer", "respond-async, wait=0")
        .body(multipart_body)
        .send()
        .await
        .unwrap();
    assert_eq!(accepted.status(), 202);
    let location = accepted.headers()[reqwest::header::LOCATION].to_str().unwrap().to_string();
    let accepted_json: JsonValue = accepted.json().await.unwrap();
    assert_eq!(accepted_json["status"], "running");
    assert_eq!(accepted_json["status_url"], location.as_str());
    assert!(location.starts_with("/api/maps/jobs/job-"));

    let mut finished = JsonValue::Null;
    for _ in 0..600 {
        let polled: JsonValue = client.get(format!("{base_url}{location}")).send().await.unwrap().json().await.unwrap();
        if polled["status"] == "done" {
            finished = polled;
            break;
        }
        assert_eq!(polled["status"], "running");
        assert!(polled["elapsed_ms"].as_f64().unwrap() >= 0.0);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(finished["http_status"], 201, "{finished}");
    let created = &finished["result"];
    assert_eq!(created["name"], "Hakuba Background Job");
    assert_eq!(created["vlm_status"], "fixture");
    assert!(created["stats"]["snapped_poi_count"].as_u64().unwrap() >= 2);
    let map_id = created["id"].as_str().unwrap();

    let listed: JsonValue = client.get(format!("{base_url}/api/maps")).send().await.unwrap().json().await.unwrap();
    assert!(listed["maps"].as_array().unwrap().iter().any(|map| map["id"] == map_id));

    // The finished job stays readable; an unknown one (e.g. after a server restart) is a 404.
    let again: JsonValue = client.get(format!("{base_url}{location}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(again["result"]["id"], map_id);
    let unknown = client.get(format!("{base_url}/api/maps/jobs/job-0-0")).send().await.unwrap();
    assert_eq!(unknown.status(), 404);

    // A failing scan finishes its job with the synchronous error status.
    let rejected = client
        .post(format!("{base_url}/api/maps"))
        .header("Prefer", "respond-async")
        .json(&serde_json::json!({ "image_base64": "data:image/png;base64,AAAA", "anchor1_px": [1, 1], "anchor1_gps": [36.7, 137.8] }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), 202);
    let rejected_location = rejected.headers()[reqwest::header::LOCATION].to_str().unwrap().to_string();
    let mut rejected_job = JsonValue::Null;
    for _ in 0..100 {
        rejected_job = client.get(format!("{base_url}{rejected_location}")).send().await.unwrap().json().await.unwrap();
        if rejected_job["status"] == "done" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(rejected_job["status"], "done");
    assert!(rejected_job["http_status"].as_u64().unwrap() >= 400, "{rejected_job}");
    assert!(rejected_job["result"]["error"].is_string());
}

/// `GET /api/route` with `to_lat` / `to_lon` routes to a temporary destination (a dropped pin)
/// and stores nothing: the map detail, its export and its POIs are the same before and after.
#[tokio::test]
async fn temporary_destination_route_leaves_the_stored_map_untouched() {
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");
    let gyoda_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(fs::read("tests/fixtures/gyoda_town.png").unwrap())
    };
    let created: JsonValue = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": gyoda_b64,
            "name": "Gyoda Temporary Pin",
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
    let poi_count_query = json!({ "query": "MATCH (p:POI {map_id: $map_id}) RETURN count(p) AS total" });
    let fetch_snapshot = || async {
        let detail: JsonValue = client.get(format!("{base_url}/api/maps/{map_id}")).send().await.unwrap().json().await.unwrap();
        let bundle: JsonValue = client.get(format!("{base_url}/api/maps/{map_id}/export")).send().await.unwrap().json().await.unwrap();
        let poi_count: JsonValue = client
            .post(format!("{base_url}/api/maps/{map_id}/cypher"))
            .json(&poi_count_query)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        (detail, bundle["maps"].clone(), poi_count["rows"].clone())
    };
    let snapshot_before = fetch_snapshot().await;

    // Start on the longest extracted path and drop the pin beside another path's middle.
    let overview: JsonValue = client
        .get(format!("{base_url}/api/route?scenario={map_id}&lat=35.7197&lon=139.984"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut paths: Vec<Vec<[f64; 2]>> = overview["network"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| edge["type"] != "SNAPPED_TO")
        .map(|edge| {
            edge["polyline"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| [pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap()])
                .collect()
        })
        .collect();
    assert!(paths.len() >= 2, "the town scan has paths");
    paths.sort_by_key(|polyline| polyline.len());
    let start = paths.last().unwrap()[0];
    let pin_path = &paths[paths.len() / 2];
    let pin_vertex = pin_path[pin_path.len() / 2];
    let (pin_lat, pin_lon) = (pin_vertex[0] + 0.00003, pin_vertex[1]);

    let route_response = client
        .get(format!(
            "{base_url}/api/route?scenario={map_id}&lat={}&lon={}&to_lat={pin_lat}&to_lon={pin_lon}",
            start[0], start[1]
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(route_response.status(), 200);
    let route: JsonValue = route_response.json().await.unwrap();
    assert_eq!(route["goal_id"], "temp-dest");
    let route_edges = route["edges"].as_array().unwrap();
    assert!(!route_edges.is_empty(), "a route to the dropped pin was found");
    let last_edge = route_edges.last().unwrap();
    assert_eq!(last_edge["type"], "DESTINATION_CONNECTOR");
    assert_eq!(last_edge["polyline"][1][0].as_f64().unwrap(), pin_lat);
    assert_eq!(last_edge["polyline"][1][1].as_f64().unwrap(), pin_lon);
    assert!(route["total_m"].as_i64().unwrap() > 0);
    assert!(route["destination_snap"]["snap_dist_m"].as_f64().unwrap() < 10.0);

    let snapshot_after = fetch_snapshot().await;
    assert_eq!(snapshot_after, snapshot_before, "the temporary destination is never stored");
    let stored_text = serde_json::to_string(&snapshot_after).unwrap();
    assert!(!stored_text.contains("temp-dest") && !stored_text.contains("Dropped Pin"));

    for bad_query in ["to_lat=35.7", "to_lat=north&to_lon=139.98", "to=goal&to_lat=35.7&to_lon=139.98"] {
        let rejected = client
            .get(format!("{base_url}/api/route?scenario={map_id}&lat=35.7197&lon=139.984&{bad_query}"))
            .send()
            .await
            .unwrap();
        assert_eq!(rejected.status(), 400, "{bad_query}");
    }
}

/// `POST /api/database/import` merges every map of a `.rl` file (here the demo file with a
/// park and a ski map) with the merge-only rules of `.trailgraph.json` bundles: a second import
/// of the same file adds nothing, and a file that is not a RelateDB is refused.
#[tokio::test]
async fn an_uploaded_rl_file_merges_its_maps_once() {
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");
    let database_bytes = fs::read("tests/fixtures/trailgraph-20261211-0902.rl").expect("demo database");

    let first = client
        .post(format!("{base_url}/api/database/import"))
        .header("Content-Type", "application/octet-stream")
        .body(database_bytes.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(first.status(), 200);
    let first: JsonValue = first.json().await.unwrap();
    assert_eq!(first["totals"]["maps_added"], 2, "{first}");
    assert_eq!(first["totals"]["pois_added"], 23 + 184, "{first}");
    assert!(first["errors"].as_array().unwrap().is_empty(), "{first}");
    assert_eq!(first["notes"].as_array().unwrap().len(), 1, "no photos on this server: {first}");

    let maps: JsonValue = client.get(format!("{base_url}/api/maps")).send().await.unwrap().json().await.unwrap();
    let map_ids: Vec<&str> = maps["maps"]
        .as_array()
        .or_else(|| maps.as_array())
        .unwrap()
        .iter()
        .filter_map(|map| map["id"].as_str())
        .collect();
    assert!(map_ids.contains(&"map-1796904194-2") && map_ids.contains(&"map-1796945781-2"), "{maps}");
    let route: JsonValue = client
        .get(format!("{base_url}/api/route?scenario=map-1796904194-2&lat=35.7217&lon=139.9776&to=map-1796904194-2-poi_2"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(route["total_m"].as_f64().is_some_and(|meters| meters > 100.0), "{route}");

    let second: JsonValue = client
        .post(format!("{base_url}/api/database/import"))
        .body(database_bytes)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(second["totals"]["maps_merged"], 2, "{second}");
    assert_eq!(second["totals"]["pois_added"], 0, "{second}");
    assert_eq!(second["totals"]["relationships_added"], 0, "{second}");

    let refused = client
        .post(format!("{base_url}/api/database/import"))
        .body(b"{\"format\": \"trailgraph.share\", \"maps\": []}".to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 400);
    let refused: JsonValue = refused.json().await.unwrap();
    assert!(refused["error"].as_str().unwrap().starts_with("not a RelateDB .rl file"), "{refused}");
}

/// A `.rl` file from `GET /api/database/export` carries each map's photo, so another server that
/// imports it shows the map on the same photo, byte for byte.
#[tokio::test]
async fn an_exported_rl_file_carries_the_map_photos_to_another_server() {
    use base64::Engine as _;
    let client = trailgraph::http_client::default_client().expect("HTTP client");
    let photo_bytes = fs::read("maps/park.jpg").expect("sample photo");
    let photo_base64 = base64::engine::general_purpose::STANDARD.encode(&photo_bytes);

    // Source server: the demo park map, given a photo through a share bundle.
    let (source_url, _source_guard) = spawn_test_server().await;
    let demo_bytes = fs::read("tests/fixtures/trailgraph-20261210-2143.rl").expect("demo database");
    let demo_import = client.post(format!("{source_url}/api/database/import")).body(demo_bytes).send().await.unwrap();
    assert_eq!(demo_import.status(), 200);
    let mut bundle: JsonValue = client
        .get(format!("{source_url}/api/maps/map-1796904194-2/export"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    bundle["maps"][0]["image"] = json!({ "mime": "image/jpeg", "base64": photo_base64 });
    let (photo_server_url, _photo_server_guard) = spawn_test_server().await;
    let bundle_import = client.post(format!("{photo_server_url}/api/maps/import")).json(&bundle).send().await.unwrap();
    assert_eq!(bundle_import.status(), 200);
    let stored_photo = client.get(format!("{photo_server_url}/api/maps/map-1796904194-2/image")).send().await.unwrap();
    assert_eq!(stored_photo.bytes().await.unwrap().to_vec(), photo_bytes);

    let exported = client.get(format!("{photo_server_url}/api/database/export")).send().await.unwrap();
    assert_eq!(exported.status(), 200);
    let exported_bytes = exported.bytes().await.unwrap().to_vec();

    // Target server: a fresh one, which has never seen the photo.
    let (target_url, _target_guard) = spawn_test_server().await;
    let imported: JsonValue = client
        .post(format!("{target_url}/api/database/import"))
        .body(exported_bytes)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(imported["totals"]["maps_added"], 1, "{imported}");
    assert!(imported["notes"].as_array().unwrap().is_empty(), "every map has its photo: {imported}");
    let target_photo = client.get(format!("{target_url}/api/maps/map-1796904194-2/image")).send().await.unwrap();
    assert_eq!(target_photo.status(), 200);
    assert_eq!(target_photo.bytes().await.unwrap().to_vec(), photo_bytes);
}
