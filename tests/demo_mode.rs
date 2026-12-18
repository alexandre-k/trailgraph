//! Demo mode (`trailgraph --demo`): the bundled maps are loaded into an empty store once.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use trailgraph::graph;
use trailgraph::server::demo::{seed_demo_maps, DemoSeed, DEMO_DATABASE_FILE};
use trailgraph::server::AppState;

#[tokio::test(flavor = "multi_thread")]
async fn demo_maps_load_into_an_empty_store_once() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let data_dir = std::env::temp_dir().join(format!("trailgraph_demo_test_{nanos}"));
    let app_state = AppState::open_with_dirs(data_dir.clone(), Path::new("web").to_path_buf()).expect("open AppState");

    let mut import_announced = false;
    let first = seed_demo_maps(&app_state, Path::new(DEMO_DATABASE_FILE), || import_announced = true).await;
    assert_eq!(first, Ok(DemoSeed::Imported(3)));
    assert!(import_announced);
    let maps = graph::list_map_records(&app_state.database).expect("list maps");
    let mut map_types: Vec<&str> = maps.iter().filter_map(|map| map["map_type"].as_str()).collect();
    map_types.sort_unstable();
    assert_eq!(map_types, ["park", "ski", "town"]);
    // Every demo map keeps its photo, so it opens on the photo like a scanned map.
    for map in &maps {
        let map_id = map["id"].as_str().expect("map id");
        assert!(data_dir.join("maps").read_dir().unwrap().any(|entry| {
            entry.unwrap().file_name().to_string_lossy().starts_with(map_id)
        }), "photo of {map_id}");
    }

    let second = seed_demo_maps(&app_state, Path::new(DEMO_DATABASE_FILE), || panic!("store already has maps")).await;
    assert_eq!(second, Ok(DemoSeed::StoreHadMaps(3)));
    assert_eq!(graph::list_map_records(&app_state.database).unwrap().len(), 3);

    let missing = seed_demo_maps(
        &AppState::open_with_dirs(data_dir.join("other"), Path::new("web").to_path_buf()).unwrap(),
        Path::new("demo/no-such-file.rl"),
        || {},
    )
    .await;
    assert!(missing.unwrap_err().contains("no-such-file.rl"));
    drop(app_state);
    let _ = std::fs::remove_dir_all(&data_dir);
}
