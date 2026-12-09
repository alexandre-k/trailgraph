use relate::Database;
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use trailgraph::graph::{
    execute_map_cypher, open as open_database, persist_merged_graph, pixel_to_gps, route_with_options,
    GeoBounds, MapRecord,
};
use trailgraph::merge::{MergedEdge, MergedGraph, MergedJunction};
use trailgraph::plan::{
    build_poi_extraction_prompt, build_vlm_request_body, normalize_coord, normalize_plan_value,
    parse_json_payload, DEFAULT_VLM_MAX_TOKENS, DEFAULT_VLM_TEMPERATURE,
    DEFAULT_VLM_TIMEOUT_SECONDS, DEFAULT_VLM_URL,
};
use trailgraph::server::{build_router, AppState};
use trailgraph::{encode_image_for_vlm, haversine};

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
    let temp_dir = TempDirGuard::new("trailgraph_funabashi_test");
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
    (format!("http://{addr}"), temp_dir)
}

async fn spawn_mock_llama_server(payload_text: String) -> String {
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
        .expect("bind mock llama-server listener");
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{address}/v1/chat/completions")
}

#[test]
fn vlm_prompt_request_config_and_resilient_json_parsing_for_funabashi_25_pois() {
    assert_eq!(DEFAULT_VLM_URL, "http://127.0.0.1:9931/v1/chat/completions");
    assert!((DEFAULT_VLM_TEMPERATURE - 0.1).abs() < 1e-6);
    assert_eq!(DEFAULT_VLM_MAX_TOKENS, 2048);
    const { assert!(DEFAULT_VLM_TIMEOUT_SECONDS >= 180) };

    let prompt = build_poi_extraction_prompt();
    for required_token in [
        "top-left to bottom-right",
        "\"park\"",
        "\"mall\"",
        "\"store\"",
        "\"station\"",
        "\"hospital\"",
        "\"school\"",
        "\"shrine\"",
        "\"bath\"",
        "\"bus_stop\"",
        "\"landmark\"",
        "\"pin\"",
        "0..=1000",
        "営業時間",
        "行田公園",
        "イオンモール",
    ] {
        assert!(
            prompt.contains(required_token),
            "VLM prompt missing required instruction token: {required_token}"
        );
    }

    let request_body = build_vlm_request_body("gemma-3-12b-it-Q4_K_M", "data:image/jpeg;base64,AAAA");
    assert_eq!(request_body["temperature"], json!(0.1));
    assert_eq!(request_body["max_tokens"], json!(2048));
    assert_eq!(request_body["reasoning"], json!({ "effort": "none" }));
    assert_eq!(request_body["response_format"]["type"], json!("json_object"));

    let raw_fixture = fs::read_to_string("tests/fixtures/funabashi_25_pois_vlm.json")
        .expect("read 25-POI fixture");

    // 1. Plain JSON parsing
    let parsed_plain = parse_json_payload(&raw_fixture).expect("parse plain fixture JSON");
    let plan_plain = normalize_plan_value(&parsed_plain, 1580.0, 1030.0).expect("normalize plain");
    assert_eq!(plan_plain.pois.len(), 25);

    let names: HashSet<&str> = plan_plain.pois.iter().map(|poi| poi.name.as_str()).collect();
    for expected_name in [
        "行田公園",
        "長津川ふれあい広場",
        "イオンモール船橋",
        "DCM",
        "ベルク",
        "ヨークフーズ",
        "スギ薬局",
        "マツモトキヨシ",
        "生鮮市場TOP",
        "マックスバリュ",
        "新船橋駅",
        "塚田駅",
        "船橋総合病院",
        "塚田南小学校",
        "船橋中学校",
        "八栄小学校",
        "諏訪稲荷神社",
        "夏見日枝神社",
        "湯楽の里",
        "飛ノ台史跡公園博物館",
        "夏見台団地",
        "七軒家",
        "二軒家",
        "1",
        "4",
    ] {
        assert!(names.contains(expected_name), "missing POI: {expected_name}");
    }

    // 2. Markdown-fenced JSON parsing
    let fenced = format!("```json\n{raw_fixture}\n```");
    let parsed_fenced = parse_json_payload(&fenced).expect("parse fenced JSON");
    let plan_fenced =
        normalize_plan_value(&parsed_fenced, 1000.0, 652.0).expect("normalize fenced");
    assert_eq!(plan_fenced.pois.len(), 25);
    assert_eq!(plan_fenced.pois[0].name_en.as_deref(), Some("Gyoda Park"));

    // 3. Truncated JSON recovery (mid-string and mid-nested-array)
    let cutoff_index = raw_fixture
        .rfind("\"id\": \"p25\"")
        .expect("find p25 entry");
    let truncated_mid_object = &raw_fixture[..cutoff_index + 24];
    let parsed_truncated =
        parse_json_payload(truncated_mid_object).expect("recover truncated 24 POIs");
    let plan_truncated =
        normalize_plan_value(&parsed_truncated, 1280.0, 834.0).expect("normalize truncated");
    assert_eq!(plan_truncated.pois.len(), 24);
    assert!(plan_truncated
        .pois
        .iter()
        .any(|poi| poi.name == "イオンモール船橋"));
}

#[test]
fn vlm_uv_to_gps_transform_is_invariant_under_image_downscaling() {
    let raw_fixture = fs::read_to_string("tests/fixtures/funabashi_25_pois_vlm.json")
        .expect("read 25-POI fixture");
    let parsed_json = parse_json_payload(&raw_fixture).expect("parse fixture");

    let original_image = image::open("tests/fixtures/gyoda_town.png").expect("open gyoda_town.png");
    let (orig_width, orig_height) = (original_image.width() as f64, original_image.height() as f64);
    assert_eq!((orig_width as u32, orig_height as u32), (1580, 1030));

    let anchor1_orig = (185.0, 300.0);
    let anchor1_gps = (35.7195830, 139.9730083);
    let anchor2_orig = (1400.0, 265.0);
    let anchor2_gps = (35.7199986, 139.9950461);

    let baseline_transform =
        pixel_to_gps(anchor1_orig, anchor1_gps, anchor2_orig, anchor2_gps).unwrap();
    let baseline_plan = normalize_plan_value(&parsed_json, orig_width, orig_height).unwrap();

    // Verify [0, 1000], [0.0, 1.0], and raw pixel fallbacks all normalize identically
    assert_eq!(normalize_coord(305.0, 845.0, 1000.0, 652.0), Some([0.305, 0.845]));
    assert_eq!(normalize_coord(0.305, 0.845, 896.0, 584.0), Some([0.305, 0.845]));
    let raw_px_norm = normalize_coord(1200.0, 600.0, 1600.0, 1200.0).unwrap();
    assert!((raw_px_norm[0] - 0.75).abs() < 1e-6);

    for target_max_side in [1280_u32, 1024, 896, 640] {
        let (_data_url, downscaled_width, downscaled_height) =
            encode_image_for_vlm(&original_image, target_max_side).expect("encode resized VLM image");
        let scale_x = downscaled_width as f64 / orig_width;
        let scale_y = downscaled_height as f64 / orig_height;

        let scaled_transform = pixel_to_gps(
            (anchor1_orig.0 * scale_x, anchor1_orig.1 * scale_y),
            anchor1_gps,
            (anchor2_orig.0 * scale_x, anchor2_orig.1 * scale_y),
            anchor2_gps,
        )
        .unwrap();

        let downscaled_plan = normalize_plan_value(
            &parsed_json,
            downscaled_width as f64,
            downscaled_height as f64,
        )
        .unwrap();

        for (base_poi, scaled_poi) in baseline_plan.pois.iter().zip(downscaled_plan.pois.iter()) {
            let base_gps =
                baseline_transform.apply_uv((base_poi.x, base_poi.y), orig_width, orig_height);
            // 1. Invariant when VLM downscales independently of the calibrated transform
            let decoupled_gps =
                baseline_transform.apply_uv((scaled_poi.x, scaled_poi.y), orig_width, orig_height);
            assert!(
                haversine(base_gps, decoupled_gps) < 1e-4,
                "decoupled UV transform drifted for {}",
                base_poi.name
            );
            // 2. Sub-pixel integer resize rounding (< 1.5m) when the work raster itself is downscaled
            let downscaled_gps = scaled_transform.apply_uv(
                (scaled_poi.x, scaled_poi.y),
                downscaled_width as f64,
                downscaled_height as f64,
            );
            let drift_meters = haversine(base_gps, downscaled_gps);
            assert!(
                drift_meters < 1.5,
                "resize max_side={target_max_side} shifted {} by {drift_meters:.4}m",
                base_poi.name
            );
        }
    }
}

#[tokio::test]
async fn refresh_pois_persists_all_25_funabashi_pois_and_routes_from_live_gps() {
    let (base_url, _guard) = spawn_test_server().await;
    let client = trailgraph::http_client::default_client().expect("HTTP client");

    let raw_fixture = fs::read_to_string("tests/fixtures/funabashi_25_pois_vlm.json")
        .expect("read 25-POI fixture");
    let fenced_vlm_reply = format!("```json\n{raw_fixture}\n```");
    let mock_vlm_url = spawn_mock_llama_server(fenced_vlm_reply).await;

    // 1. Upload gyoda_town.png with initial calibration anchors (offline CV extraction first)
    let gyoda_bytes = fs::read("tests/fixtures/gyoda_town.png").unwrap();
    let gyoda_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(gyoda_bytes)
    };
    let create_response = client
        .post(format!("{base_url}/api/maps"))
        .json(&json!({
            "image_base64": gyoda_b64,
            "name": "Funabashi 25-POI Test",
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
    assert_eq!(create_response.status(), 201);
    let created: JsonValue = create_response.json().await.unwrap();
    let map_id = created["id"].as_str().unwrap().to_string();

    // 2. Execute CALL trailgraph.refresh_pois() against the mock llama-server
    let refresh_response = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "CALL trailgraph.refresh_pois()",
            "params": { "vlm_url": mock_vlm_url }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(refresh_response.status(), 200);
    let refresh_json: JsonValue = refresh_response.json().await.unwrap();
    assert_eq!(refresh_json["refreshed_pois"], true);
    assert_eq!(refresh_json["vlm_status"], "live");
    assert_eq!(refresh_json["row_count"], 25);

    let pois = refresh_json["pois"].as_array().unwrap();
    assert_eq!(pois.len(), 25);
    assert!(
        pois.iter()
            .all(|poi| poi["snapped"] == true && poi["snapped_junction_id"].as_str().is_some()),
        "all 25 POIs must be snapped onto the road graph"
    );

    // 3. Verify :POI nodes, name_en, :SNAPPED_TO, and bidirectional :PATH_TO with distance_m in RelateDB
    let db_check = client
        .post(format!("{base_url}/api/maps/{map_id}/cypher"))
        .json(&json!({
            "query": "MATCH (p:POI {map_id: $map_id})-[r:PATH_TO]->(j:Junction) WHERE r.kind = 'poi_snap' RETURN p.name AS name, p.name_en AS name_en, p.category AS category, p.lat AS lat, p.lon AS lon, r.distance_m AS distance_m"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(db_check.status(), 200);
    let db_check_json: JsonValue = db_check.json().await.unwrap();
    assert_eq!(db_check_json["row_count"], 25);

    // Verify specific target POIs exist via MATCH (dest:POI {name: ...})
    for target_name in ["イオンモール船橋", "行田公園"] {
        let dest_query = client
            .post(format!("{base_url}/api/maps/{map_id}/cypher"))
            .json(&json!({
                "query": "MATCH (dest:POI {name: $dest_name, map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) RETURN dest.name AS name, dest.name_en AS name_en, dest.lat AS lat, dest.lon AS lon, j.id AS junction_id",
                "params": { "dest_name": target_name }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(dest_query.status(), 200);
        let dest_json: JsonValue = dest_query.json().await.unwrap();
        assert_eq!(dest_json["row_count"], 1, "missing persisted POI {target_name}");
    }

    // 4. Verify live GPS routing via /api/route AND stateless Cypher CALL trailgraph.route_from_gps(...)
    for target_name in ["イオンモール船橋", "行田公園"] {
        let route_res = client
            .get(format!(
                "{base_url}/api/route?scenario={map_id}&lat=35.7175&lon=139.9760&to={}",
                target_name
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(route_res.status(), 200);
        let route_json: JsonValue = route_res.json().await.unwrap();
        let edges = route_json["edges"].as_array().unwrap();
        assert!(
            !edges.is_empty(),
            "expected navigable route from GPS (35.7175, 139.9760) to {target_name}, got: {route_json}"
        );
        assert!(route_json["total_m"].as_i64().unwrap() > 0);
        assert!(
            route_json["cypher"]
                .as_str()
                .unwrap()
                .starts_with("CALL trailgraph.route_from_gps($user_lat, $user_lon,"),
            "expected default route Cypher to use stateless trailgraph.route_from_gps: {}",
            route_json["cypher"]
        );

        let cypher_route_res = client
            .post(format!("{base_url}/api/maps/{map_id}/cypher"))
            .json(&json!({
                "query": "CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)",
                "params": {
                    "user_lat": 35.7175,
                    "user_lon": 139.9760,
                    "target_poi_name": target_name
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(cypher_route_res.status(), 200);
        let cypher_route_json: JsonValue = cypher_route_res.json().await.unwrap();
        assert_eq!(cypher_route_json["mutated"], false);
        assert_eq!(cypher_route_json["row_count"], 1);
        assert_eq!(cypher_route_json["rows"][0]["from_poi"], "Live GPS");
        assert_eq!(cypher_route_json["rows"][0]["to_poi"], target_name);
        assert!(
            cypher_route_json["rows"][0]["route_coords"]
                .as_array()
                .unwrap()
                .len()
                >= 2
        );
        assert!(cypher_route_json["rows"][0]["total_dist"].as_f64().unwrap() > 0.0);
    }
}

#[test]
fn path_edge_splitting_connects_all_25_pois_and_supports_gps_to_poi_cypher_routing() {
    let temp_dir = TempDirGuard::new("trailgraph_path_split_test");
    let db_path = temp_dir.path.join("trailgraph.rl");
    let database: std::sync::Arc<Database> =
        open_database(db_path.to_str().unwrap()).expect("open file-backed RelateDB");

    let transform = pixel_to_gps(
        (185.0, 300.0),
        (35.7195830, 139.9730083),
        (1400.0, 265.0),
        (35.7199986, 139.9950461),
    )
    .unwrap();
    let (width, height) = (1580.0_f64, 1030.0_f64);

    // Build a connected Funabashi :PATH road grid covering all 25 POIs
    let junction_uvs: Vec<(&str, [f64; 2])> = vec![
        ("j_nw", [0.16, 0.25]),
        ("j_n_tsukada", [0.49, 0.16]),
        ("j_n_nagatsu", [0.71, 0.22]),
        ("j_ne", [0.85, 0.22]),
        ("j_w_mid", [0.24, 0.54]),
        ("j_c_mid", [0.44, 0.45]),
        ("j_e_mid", [0.73, 0.50]),
        ("j_se_mid", [0.89, 0.80]),
        ("j_sw", [0.22, 0.92]),
        ("j_s_shin", [0.42, 0.84]),
        ("j_s_hosp", [0.65, 0.88]),
        ("j_se", [0.92, 0.92]),
    ];

    let junctions: Vec<MergedJunction> = junction_uvs
        .iter()
        .map(|(id, uv)| {
            let px = [uv[0] * width, uv[1] * height];
            let (lat, lon) = transform.apply_uv((uv[0], uv[1]), width, height);
            MergedJunction {
                id: format!("funabashi-{id}"),
                pixel_coord: px,
                latitude: lat,
                longitude: lon,
                is_split_node: false,
            }
        })
        .collect();

    let junction_lookup: BTreeMap<String, &MergedJunction> = junctions
        .iter()
        .map(|junction| (junction.id.clone(), junction))
        .collect();

    let road_pairs = [
        ("j_nw", "j_n_tsukada"),
        ("j_n_tsukada", "j_n_nagatsu"),
        ("j_n_nagatsu", "j_ne"),
        ("j_nw", "j_w_mid"),
        ("j_n_tsukada", "j_c_mid"),
        ("j_n_nagatsu", "j_e_mid"),
        ("j_ne", "j_e_mid"),
        ("j_w_mid", "j_c_mid"),
        ("j_c_mid", "j_e_mid"),
        ("j_e_mid", "j_se_mid"),
        ("j_w_mid", "j_sw"),
        ("j_c_mid", "j_s_shin"),
        ("j_e_mid", "j_s_hosp"),
        ("j_sw", "j_s_shin"),
        ("j_s_shin", "j_s_hosp"),
        ("j_s_hosp", "j_se_mid"),
        ("j_se_mid", "j_se"),
        ("j_s_hosp", "j_se"),
    ];

    let mut original_total_meters = 0.0;
    let edges: Vec<MergedEdge> = road_pairs
        .iter()
        .enumerate()
        .map(|(edge_index, (from_key, to_key))| {
            let from_j = junction_lookup[&format!("funabashi-{from_key}")];
            let to_j = junction_lookup[&format!("funabashi-{to_key}")];
            let mid_px = [
                0.5 * (from_j.pixel_coord[0] + to_j.pixel_coord[0]),
                0.5 * (from_j.pixel_coord[1] + to_j.pixel_coord[1]),
            ];
            let mid_gps = transform.apply((mid_px[0], mid_px[1]));
            let dist_m = haversine((from_j.latitude, from_j.longitude), mid_gps)
                + haversine(mid_gps, (to_j.latitude, to_j.longitude));
            original_total_meters += dist_m;
            MergedEdge {
                id: format!("funabashi-path-{edge_index}"),
                from_id: from_j.id.clone(),
                to_id: to_j.id.clone(),
                edge_type: "PATH".into(),
                kind: "road".into(),
                difficulty: "easy".into(),
                color: Some("#00f5ff".into()),
                is_step_free: true,
                is_bridged: false,
                confidence: 1.0,
                is_bidirectional: true,
                polyline_px: vec![from_j.pixel_coord, mid_px, to_j.pixel_coord],
                polyline_gps: vec![
                    [from_j.latitude, from_j.longitude],
                    [mid_gps.0, mid_gps.1],
                    [to_j.latitude, to_j.longitude],
                ],
                distance_meters: dist_m,
                source: None,
            }
        })
        .collect();

    let bounds: GeoBounds = transform.image_bounds(width, height);
    let record = MapRecord {
        id: "funabashi".into(),
        name: "Funabashi Area Map".into(),
        map_type: "town".into(),
        created_at: 1_700_000_000,
        image_width: width as usize,
        image_height: height as usize,
        bounds,
        transform: transform.clone(),
        image_path: "maps/funabashi.jpg".into(),
        vlm_status: "fixture".into(),
        source: "test".into(),
    };

    let empty_pois_merged = MergedGraph {
        map_id: "funabashi".into(),
        width: width as usize,
        height: height as usize,
        junctions,
        pois: Vec::new(),
        edges,
        unsnapped_poi_ids: Vec::new(),
    };

    persist_merged_graph(&database, &record, &empty_pois_merged).expect("persist road grid");

    let raw_fixture = fs::read_to_string("tests/fixtures/funabashi_25_pois_vlm.json")
        .expect("read 25-POI fixture");
    let fenced_fixture = format!("```json\n{raw_fixture}\n```");
    let parsed_json = parse_json_payload(&fenced_fixture).expect("parse fenced 25-POI fixture");
    let plan = normalize_plan_value(&parsed_json, width, height).expect("normalize fixture");
    assert_eq!(plan.pois.len(), 25);

    let downscaled_plan =
        normalize_plan_value(&parsed_json, 896.0, 584.0).expect("normalize downscaled");
    for (orig_poi, scaled_poi) in plan.pois.iter().zip(downscaled_plan.pois.iter()) {
        assert!((0.0..=1.0).contains(&orig_poi.x) && (0.0..=1.0).contains(&orig_poi.y));
        let orig_gps = transform.apply_uv((orig_poi.x, orig_poi.y), width, height);
        let scaled_gps = transform.apply_uv((scaled_poi.x, scaled_poi.y), width, height);
        assert!(
            haversine(orig_gps, scaled_gps) < 1e-4,
            "UV-to-GPS scaling drifted for {}",
            orig_poi.name
        );
        assert!(
            orig_gps.0 >= bounds.min_lat - 1e-6 && orig_gps.0 <= bounds.max_lat + 1e-6,
            "POI {} latitude outside Funabashi bounds",
            orig_poi.name
        );
        assert!(
            orig_gps.1 >= bounds.min_lon - 1e-6 && orig_gps.1 <= bounds.max_lon + 1e-6,
            "POI {} longitude outside Funabashi bounds",
            orig_poi.name
        );
    }

    let refresh_result = trailgraph::graph::replace_and_snap_map_pois(
        &database,
        &record,
        &plan.pois,
        "live",
        None,
    )
    .expect("snap all 25 POIs into :PATH graph");

    assert_eq!(refresh_result.pois.len(), 25);
    assert_eq!(refresh_result.snapped_poi_count, 25);
    assert!(refresh_result.splits_created >= 10);

    // Verify all 25 :POI nodes persisted in RelateDB with valid GPS coordinates and categories
    let persisted_pois_res = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) \
         RETURN p.name AS name, p.name_en AS name_en, p.category AS category, p.lat AS lat, p.lon AS lon",
        None,
    )
    .expect("query persisted Funabashi POIs");
    assert_eq!(persisted_pois_res["row_count"], 25);
    let mut poi_coords_by_name: BTreeMap<String, [f64; 2]> = BTreeMap::new();
    for row in persisted_pois_res["rows"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap().to_string();
        let category = row["category"].as_str().unwrap();
        let lat = row["lat"].as_f64().unwrap();
        let lon = row["lon"].as_f64().unwrap();
        assert!(!category.is_empty());
        assert!(lat >= bounds.min_lat - 1e-6 && lat <= bounds.max_lat + 1e-6);
        assert!(lon >= bounds.min_lon - 1e-6 && lon <= bounds.max_lon + 1e-6);
        poi_coords_by_name.insert(name, [lat, lon]);
    }
    assert!(poi_coords_by_name.contains_key("イオンモール船橋"));
    assert!(poi_coords_by_name.contains_key("行田公園"));

    // Verify Haversine total road network weight is conserved after splitting (:PATH road edges only)
    let sum_res = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH (a:Junction {map_id: $map_id})-[r:PATH]->(b:Junction {map_id: $map_id}) WHERE r.bidirectional = true RETURN sum(r.distance_m) / 2.0 AS road_total_m",
        None,
    )
    .expect("sum split :PATH distances");
    let split_total_m = sum_res["rows"][0]["road_total_m"].as_f64().unwrap();
    assert!(
        (split_total_m - original_total_meters).abs() < 0.5,
        "edge split changed total road length: before={original_total_meters:.2}m, after={split_total_m:.2}m"
    );

    // Arbitrary live GPS coordinate near Shin-Funabashi / Aeon Mall (not on a junction node)
    let live_gps = (35.7165, 139.9780);

    // Verify every single one of the 25 POIs is reachable via Cypher :PATH from the nearest road node
    // and via route_with_options from live GPS (lat, lon)
    for poi in &refresh_result.pois {
        let cypher_reach = execute_map_cypher(
            &database,
            "funabashi",
            "MATCH (road:Junction {map_id: $map_id}) \
             WITH road, ((road.lat - $gps_lat)*(road.lat - $gps_lat) + (road.lon - $gps_lon)*(road.lon - $gps_lon)) AS dist2 \
             ORDER BY dist2 ASC LIMIT 1 \
             MATCH (dest:POI {name: $dest_name, map_id: $map_id}) \
             MATCH p = shortestPath((road)-[:PATH*1..40]->(dest)) \
             RETURN dest.name AS target, length(p) AS hops, reduce(m = 0.0, r IN relationships(p) | m + r.distance_m) AS total_m",
            Some(json!({
                "gps_lat": live_gps.0,
                "gps_lon": live_gps.1,
                "dest_name": poi.name,
            })),
        )
        .expect("run GPS-to-POI Cypher shortestPath");

        assert_eq!(
            cypher_reach["row_count"], 1,
            "POI '{}' was not reachable via :PATH Cypher shortestPath",
            poi.name
        );
        assert!(cypher_reach["rows"][0]["total_m"].as_f64().unwrap() > 0.0);

        let route_res = route_with_options(
            &database,
            "funabashi",
            live_gps.0,
            live_gps.1,
            None,
            None,
            Some(&poi.name),
            None,
        )
        .expect("route_with_options to POI");
        assert!(
            !route_res["edges"].as_array().unwrap().is_empty(),
            "route_with_options returned empty route to '{}'",
            poi.name
        );
    }

    // Explicitly verify Aeon Mall Funabashi and Gyoda Park by exact Japanese and English names
    for target in ["イオンモール船橋", "Aeon Mall Funabashi", "行田公園", "Gyoda Park"] {
        let route_res = route_with_options(
            &database,
            "funabashi",
            live_gps.0,
            live_gps.1,
            None,
            None,
            Some(target),
            None,
        )
        .unwrap();
        assert!(!route_res["edges"].as_array().unwrap().is_empty());
        assert!(route_res["total_m"].as_i64().unwrap() > 0);
    }

    // Verify stateless Cypher routing via CALL trailgraph.route_from_gps(...) matching extractCypherRouteFromResult
    // while keeping RelateDB strictly read-only (zero persisted UserLocation / gps-snap nodes).
    let nodes_before = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH (n) RETURN count(n) AS total_nodes",
        None,
    )
    .unwrap();
    let rels_before = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH ()-[r]->() RETURN count(r) AS total_rels",
        None,
    )
    .unwrap();

    for target_name in ["イオンモール船橋", "行田公園"] {
        let expected_poi_coord = poi_coords_by_name[target_name];
        let queries = [
            (
                "CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)".to_string(),
                json!({
                    "user_lat": live_gps.0,
                    "user_lon": live_gps.1,
                    "target_poi_name": target_name
                }),
            ),
            (
                format!("CALL trailgraph.route_from_gps($user_lat, $user_lon, \"{target_name}\")"),
                json!({
                    "user_lat": live_gps.0,
                    "user_lon": live_gps.1
                }),
            ),
        ];

        for (query_text, params_json) in queries {
            let cypher_route =
                execute_map_cypher(&database, "funabashi", &query_text, Some(params_json))
                    .expect("stateless route_from_gps query");
            assert_eq!(cypher_route["mutated"], false);
            assert_eq!(cypher_route["row_count"], 1);
            assert_eq!(cypher_route["stats"]["nodes_created"], 0);
            assert_eq!(cypher_route["stats"]["nodes_deleted"], 0);
            assert_eq!(cypher_route["stats"]["relationships_created"], 0);
            assert_eq!(cypher_route["stats"]["relationships_deleted"], 0);
            assert_eq!(cypher_route["stats"]["properties_written"], 0);

            let columns = cypher_route["columns"].as_array().unwrap();
            for required_col in ["from_poi", "to_poi", "total_dist", "route_coords"] {
                assert!(
                    columns.iter().any(|col| col.as_str() == Some(required_col)),
                    "missing column {required_col} in {columns:?}"
                );
            }

            let row = &cypher_route["rows"][0];
            assert_eq!(row["from_poi"], "Live GPS");
            assert_eq!(row["to_poi"], target_name);
            let snap_dist_m = row["snap_dist_m"].as_f64().unwrap();
            let total_dist = row["total_dist"].as_f64().unwrap();
            assert!(total_dist.is_finite() && total_dist > snap_dist_m);

            let route_coords = row["route_coords"].as_array().unwrap();
            assert!(route_coords.len() >= 3);
            for coord in route_coords {
                let lat = coord[0].as_f64().unwrap();
                let lon = coord[1].as_f64().unwrap();
                assert!(lat.is_finite() && (-90.0..=90.0).contains(&lat));
                assert!(lon.is_finite() && (-180.0..=180.0).contains(&lon));
            }
            assert!((route_coords[0][0].as_f64().unwrap() - live_gps.0).abs() < 1e-6);
            assert!((route_coords[0][1].as_f64().unwrap() - live_gps.1).abs() < 1e-6);
            let last_coord = route_coords.last().unwrap();
            assert!((last_coord[0].as_f64().unwrap() - expected_poi_coord[0]).abs() < 1e-6);
            assert!((last_coord[1].as_f64().unwrap() - expected_poi_coord[1]).abs() < 1e-6);
        }
    }

    let nodes_after = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH (n) RETURN count(n) AS total_nodes",
        None,
    )
    .unwrap();
    let rels_after = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH ()-[r]->() RETURN count(r) AS total_rels",
        None,
    )
    .unwrap();
    assert_eq!(
        nodes_before["rows"][0]["total_nodes"],
        nodes_after["rows"][0]["total_nodes"]
    );
    assert_eq!(
        rels_before["rows"][0]["total_rels"],
        rels_after["rows"][0]["total_rels"]
    );
    let leaked_ephemeral = execute_map_cypher(
        &database,
        "funabashi",
        "MATCH (n) WHERE n.id = 'gps-snap' OR n:UserLocation RETURN count(n) AS leaked",
        None,
    )
    .unwrap();
    assert_eq!(leaked_ephemeral["rows"][0]["leaked"], 0);
}

#[test]
fn stateless_route_from_gps_cypher_projects_in_memory_and_keeps_db_read_only() {
    let temp_dir = TempDirGuard::new("trailgraph_stateless_gps_cypher");
    let db_path = temp_dir.path.join("trailgraph.rl");
    let database: std::sync::Arc<Database> =
        open_database(db_path.to_str().unwrap()).expect("open file-backed RelateDB");

    let transform = pixel_to_gps(
        (10.0, 50.0),
        (36.7000, 137.8300),
        (90.0, 50.0),
        (36.7000, 137.8310),
    )
    .unwrap();
    let (width, height) = (100.0_f64, 100.0_f64);

    let p0 = transform.apply((10.0, 50.0));
    let p1 = transform.apply((50.0, 50.0));
    let p2 = transform.apply((90.0, 50.0));
    let poi_gps = transform.apply((88.0, 42.0));

    let merged = MergedGraph {
        map_id: "ski_stateless".into(),
        width: 100,
        height: 100,
        junctions: vec![
            MergedJunction {
                id: "ski_stateless-j_0".into(),
                pixel_coord: [10.0, 50.0],
                latitude: p0.0,
                longitude: p0.1,
                is_split_node: false,
            },
            MergedJunction {
                id: "ski_stateless-j_1".into(),
                pixel_coord: [50.0, 50.0],
                latitude: p1.0,
                longitude: p1.1,
                is_split_node: false,
            },
            MergedJunction {
                id: "ski_stateless-j_2".into(),
                pixel_coord: [90.0, 50.0],
                latitude: p2.0,
                longitude: p2.1,
                is_split_node: false,
            },
        ],
        pois: vec![trailgraph::merge::MergedPoi {
            id: "ski_stateless-poi_1".into(),
            name: "Summit Lodge".into(),
            name_en: Some("Summit Lodge".into()),
            category: "landmark".into(),
            pixel_coord: [88.0, 42.0],
            latitude: poi_gps.0,
            longitude: poi_gps.1,
            snapped_junction_id: Some("ski_stateless-j_2".into()),
            snap_distance_px: Some(8.2),
            snap_distance_meters: Some(haversine(poi_gps, p2)),
            is_goal: true,
        }],
        edges: vec![
            MergedEdge {
                id: "ski_stateless-e0".into(),
                from_id: "ski_stateless-j_0".into(),
                to_id: "ski_stateless-j_1".into(),
                edge_type: "PATH".into(),
                kind: "road".into(),
                difficulty: "easy".into(),
                color: Some("#00f5ff".into()),
                is_step_free: true,
                is_bridged: false,
                confidence: 1.0,
                is_bidirectional: true,
                polyline_px: vec![[10.0, 50.0], [50.0, 50.0]],
                polyline_gps: vec![[p0.0, p0.1], [p1.0, p1.1]],
                distance_meters: haversine(p0, p1),
                source: None,
            },
            // Unidirectional LIFT_TO edge directed from j_2 -> j_1; stateless routing traverses undirected
            MergedEdge {
                id: "ski_stateless-lift".into(),
                from_id: "ski_stateless-j_2".into(),
                to_id: "ski_stateless-j_1".into(),
                edge_type: "LIFT_TO".into(),
                kind: "lift".into(),
                difficulty: "easy".into(),
                color: Some("#F97316".into()),
                is_step_free: false,
                is_bridged: false,
                confidence: 1.0,
                is_bidirectional: false,
                polyline_px: vec![[90.0, 50.0], [50.0, 50.0]],
                polyline_gps: vec![[p2.0, p2.1], [p1.0, p1.1]],
                distance_meters: haversine(p2, p1),
                source: None,
            },
        ],
        unsnapped_poi_ids: Vec::new(),
    };

    let record = MapRecord {
        id: "ski_stateless".into(),
        name: "Stateless Ski Test".into(),
        map_type: "ski".into(),
        created_at: 1_700_000_000,
        image_width: width as usize,
        image_height: height as usize,
        bounds: transform.image_bounds(width, height),
        transform: transform.clone(),
        image_path: "maps/ski_stateless.jpg".into(),
        vlm_status: "fixture".into(),
        source: "test".into(),
    };
    persist_merged_graph(&database, &record, &merged).expect("persist graph");

    let count_nodes_before = execute_map_cypher(
        &database,
        "ski_stateless",
        "MATCH (n) RETURN count(n) AS total_nodes",
        None,
    )
    .unwrap();
    let count_rels_before = execute_map_cypher(
        &database,
        "ski_stateless",
        "MATCH ()-[r]->() RETURN count(r) AS total_rels",
        None,
    )
    .unwrap();

    // Live GPS mid-segment near (30, 44) — not on any stored junction
    let gps_point = transform.apply((30.0, 44.0));
    let route_res = execute_map_cypher(
        &database,
        "ski_stateless",
        "CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)",
        Some(json!({
            "user_lat": gps_point.0,
            "user_lon": gps_point.1,
            "target_poi_name": "Summit Lodge"
        })),
    )
    .expect("stateless route_from_gps");

    assert_eq!(route_res["mutated"], false);
    assert_eq!(route_res["row_count"], 1);
    assert_eq!(route_res["stats"]["nodes_created"], 0);
    assert_eq!(route_res["stats"]["relationships_created"], 0);
    assert_eq!(route_res["columns"], json!(["from_poi", "to_poi", "snap_dist_m", "total_dist", "hops", "route_coords"]));

    let row = &route_res["rows"][0];
    assert_eq!(row["from_poi"], "Live GPS");
    assert_eq!(row["to_poi"], "Summit Lodge");
    assert!(row["snap_dist_m"].as_f64().unwrap() > 0.0);
    assert!(row["total_dist"].as_f64().unwrap() > row["snap_dist_m"].as_f64().unwrap());
    assert!(row["hops"].as_u64().unwrap() >= 3);
    let coords = row["route_coords"].as_array().unwrap();
    assert!(coords.len() >= 4);
    assert!((coords[0][0].as_f64().unwrap() - gps_point.0).abs() < 1e-6);
    assert!((coords[0][1].as_f64().unwrap() - gps_point.1).abs() < 1e-6);
    assert!((coords.last().unwrap()[0].as_f64().unwrap() - poi_gps.0).abs() < 1e-6);
    assert!((coords.last().unwrap()[1].as_f64().unwrap() - poi_gps.1).abs() < 1e-6);

    // Literal target name syntax must also work identically
    let literal_res = execute_map_cypher(
        &database,
        "ski_stateless",
        "CALL trailgraph.route_from_gps($user_lat, $user_lon, \"Summit Lodge\")",
        Some(json!({
            "user_lat": gps_point.0,
            "user_lon": gps_point.1
        })),
    )
    .expect("literal target route_from_gps");
    assert_eq!(literal_res["row_count"], 1);
    assert_eq!(literal_res["rows"][0]["to_poi"], "Summit Lodge");

    // Verify RelateDB remained strictly read-only (zero UserLocation / gps-snap nodes persisted)
    let count_nodes_after = execute_map_cypher(
        &database,
        "ski_stateless",
        "MATCH (n) RETURN count(n) AS total_nodes",
        None,
    )
    .unwrap();
    let count_rels_after = execute_map_cypher(
        &database,
        "ski_stateless",
        "MATCH ()-[r]->() RETURN count(r) AS total_rels",
        None,
    )
    .unwrap();
    assert_eq!(
        count_nodes_before["rows"][0]["total_nodes"],
        count_nodes_after["rows"][0]["total_nodes"]
    );
    assert_eq!(
        count_rels_before["rows"][0]["total_rels"],
        count_rels_after["rows"][0]["total_rels"]
    );

    let ephemeral_check = execute_map_cypher(
        &database,
        "ski_stateless",
        "MATCH (n) WHERE n.id = 'gps-snap' OR n:UserLocation RETURN count(n) AS leaked",
        None,
    )
    .unwrap();
    assert_eq!(ephemeral_check["rows"][0]["leaked"], 0);
}
