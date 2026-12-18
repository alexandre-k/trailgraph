//! Town map photographed on a station board (`maps/tokyo.jpg`, Monzen-nakachō, Kōtō, Tokyo):
//! white roads between cream blocks, a few small green parks and blue canals. In the dim photo
//! the roads are only ~4 L* lighter than the blocks (L* 82 vs 78) but neutral (chroma ~2) where
//! the blocks are cream (b* ~8). The map must not be mistaken for a park signboard, and the
//! white road grid must be extracted across the whole map. No VLM call is made.

use trailgraph::map_region::{detect_map_region_rgb, MapRegionParams};
use trailgraph::{process_map_image, ProcessMapRequest, VlmStages};

const MAP_IMAGE: &str = "maps/tokyo.jpg";
/// The drawn map inside the 960 × 1280 work image (the board's legend strips excluded).
const MAP_AREA: [f64; 4] = [40.0, 320.0, 900.0, 1140.0];

#[tokio::test]
async fn white_town_roads_on_a_board_photo_are_extracted_across_the_map() {
    let image_bytes = std::fs::read(MAP_IMAGE).expect("read tokyo.jpg");
    let processed = process_map_image(ProcessMapRequest {
        map_id: "tokyo-white-roads".into(),
        name: "Monzen-nakacho board".into(),
        image_bytes,
        anchor1_px: Some([1843.0, 2390.0]),
        anchor1_gps: [35.6717, 139.7963],
        anchor2_px: Some([2016.0, 979.0]),
        anchor2_gps: Some([35.6760, 139.7958]),
        scale_m_per_px: None,
        requested_map_type: None,
        goal: None,
        api_key: None,
        vlm_url_override: None,
        vlm_model_override: None,
        vlm_reply_cache_dir: None,
        fixture_plan: None,
        snap_threshold_px: None,
        client_image_width: Some(3024.0),
        client_image_height: Some(4032.0),
        max_processing_side: 1280,
        vlm_stages: VlmStages::NONE,
        extra_anchors: Vec::new(),
    })
    .await
    .expect("process tokyo.jpg");
    assert_eq!((processed.work_width, processed.work_height), (960, 1280));

    let work_image = image::load_from_memory(&processed.work_image_bytes).expect("decode work image").to_rgb8();
    let region = detect_map_region_rgb(work_image.as_raw(), 960, 1280, &MapRegionParams::default());
    assert!(
        region.is_none(),
        "a town map is not a park signboard ({:.2} of the image taken as park artwork)",
        region.map(|region| region.artwork_fraction()).unwrap_or(0.0)
    );

    // Edges per cell of a 3 × 3 grid over the drawn map, and their length inside it. Before the
    // white-road ink rule: 65 edges, 2 524 px inside the map, three cells empty.
    let [left, top, right, bottom] = MAP_AREA;
    let mut edges_per_cell = [[0usize; 3]; 3];
    let mut length_inside_px = 0.0;
    for edge in &processed.merged.edges {
        let points = &edge.polyline_px;
        if points.len() < 2 {
            continue;
        }
        let middle_x = points.iter().map(|point| point[0]).sum::<f64>() / points.len() as f64;
        let middle_y = points.iter().map(|point| point[1]).sum::<f64>() / points.len() as f64;
        if !(left..right).contains(&middle_x) || !(top..bottom).contains(&middle_y) {
            continue;
        }
        let column = (((middle_x - left) / (right - left)) * 3.0) as usize;
        let row = (((middle_y - top) / (bottom - top)) * 3.0) as usize;
        edges_per_cell[row.min(2)][column.min(2)] += 1;
        length_inside_px += points.windows(2).map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])).sum::<f64>();
    }
    println!("edges {} · per cell {edges_per_cell:?} · {length_inside_px:.0} px inside the map", processed.merged.edges.len());
    assert!(processed.merged.edges.len() >= 600, "only {} edges", processed.merged.edges.len());
    assert!(length_inside_px >= 10_000.0, "only {length_inside_px:.0} px of roads inside the map");
    for (row, cells) in edges_per_cell.iter().enumerate() {
        for (column, &count) in cells.iter().enumerate() {
            assert!(count >= 10, "map cell (row {row}, column {column}) has only {count} road edges: {edges_per_cell:?}");
        }
    }
}
