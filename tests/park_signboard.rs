//! Park signboard regression: the 県立行田公園 案内図 board photo
//! (`tests/fixtures/gyoda_park_board.jpg`, from `IMG_20261205_141941_181.jpg`) and a second,
//! wider shot of the same board with foliage around it (`gyoda_park_board_wide.jpg`).
//!
//! Checks that the map artwork is found, that the title banner and the 施設概要 facility
//! table are outside it, that the pale internal walkways are extracted as one connected
//! network spanning both park halves (including the 歩道橋 bridge between them), and that
//! VLM POIs over the title, the table or on a guessed grid are discarded.
//! Overlays are written to `target/park_signboard/` for visual inspection.

use image::{Rgb, RgbImage};
use std::path::Path;
use trailgraph::classical::{self, EvidenceParams, ExtractionMode};
use trailgraph::map_region::{detect_map_region_rgb, MapRegionParams};
use trailgraph::plan::{sanitize_plan_pois, VlmPlan, VlmPoi};
use trailgraph::solve::{solve, SolveParams, SolvedGraph};
use trailgraph::style;
use trailgraph::trace::{trace, TraceInput, TraceParams};

const BOARD_FIXTURE: &str = "tests/fixtures/gyoda_park_board.jpg";
const WIDE_BOARD_FIXTURE: &str = "tests/fixtures/gyoda_park_board_wide.jpg";

fn load_rgb(path: &str) -> RgbImage {
    image::open(path).expect("open fixture").to_rgb8()
}

fn run_cv_pipeline(rgb: &RgbImage) -> (classical::Evidence, SolvedGraph) {
    let (width, height) = (rgb.width() as usize, rgb.height() as usize);
    let outside = vec![false; width * height];
    let evidence = classical::compute(
        rgb.as_raw(),
        width,
        height,
        &outside,
        &EvidenceParams {
            mode: ExtractionMode::Auto,
            ..Default::default()
        },
    );
    let max_side = width.max(height) as f32;
    let traced = trace(
        &TraceInput {
            w: width,
            h: height,
            centerline: &evidence.centerline,
            road_like: &evidence.road_like,
            text: &evidence.text,
            outside: &evidence.excluded,
        },
        &TraceParams {
            min_component_px: 24,
            spur_len: (max_side / 60.0).max(8.0),
            min_island_len: (max_side / 28.0).max(12.0),
            ..Default::default()
        },
    );
    let styles = style::classify(&traced, &evidence, None);
    let solved = solve(&traced, &styles, &evidence, &SolveParams::for_evidence(&evidence));
    (evidence, solved)
}

/// Total polyline length (px) per connected component, largest first.
fn component_lengths(solved: &SolvedGraph) -> Vec<(f32, Vec<usize>)> {
    let node_count = solved.nodes.len();
    let mut parent: Vec<usize> = (0..node_count).collect();
    fn find(parent: &mut [usize], node: usize) -> usize {
        let mut root = node;
        while parent[root] != root {
            root = parent[root];
        }
        let mut current = node;
        while parent[current] != root {
            let next = parent[current];
            parent[current] = root;
            current = next;
        }
        root
    }
    for edge in &solved.edges {
        let (left, right) = (find(&mut parent, edge.edge.a as usize), find(&mut parent, edge.edge.b as usize));
        if left != right {
            parent[left] = right;
        }
    }
    let mut totals: std::collections::HashMap<usize, (f32, Vec<usize>)> = Default::default();
    for (edge_index, edge) in solved.edges.iter().enumerate() {
        let root = find(&mut parent, edge.edge.a as usize);
        let entry = totals.entry(root).or_default();
        entry.0 += trailgraph::trace::poly_len(&edge.edge.pts);
        entry.1.push(edge_index);
    }
    let mut lengths: Vec<(f32, Vec<usize>)> = totals.into_values().collect();
    lengths.sort_by(|left, right| right.0.total_cmp(&left.0));
    lengths
}

fn write_overlay(rgb: &RgbImage, evidence: &classical::Evidence, solved: &SolvedGraph, name: &str) {
    let mut canvas = rgb.clone();
    let width = rgb.width() as usize;
    if let Some(region) = &evidence.map_region {
        for (index, pixel) in canvas.pixels_mut().enumerate() {
            if !region.label_area[index] {
                pixel.0 = pixel.0.map(|channel| channel / 3);
            }
        }
    }
    let largest = component_lengths(solved).into_iter().next().map(|(_, edges)| edges).unwrap_or_default();
    for (edge_index, edge) in solved.edges.iter().enumerate() {
        let color = if largest.contains(&edge_index) { Rgb([255, 40, 160]) } else { Rgb([255, 200, 0]) };
        for segment in edge.edge.pts.windows(2) {
            let steps = ((segment[1][0] - segment[0][0]).abs().max((segment[1][1] - segment[0][1]).abs()) as usize).max(1);
            for step in 0..=steps {
                let fraction = step as f32 / steps as f32;
                let x = segment[0][0] + (segment[1][0] - segment[0][0]) * fraction;
                let y = segment[0][1] + (segment[1][1] - segment[0][1]) * fraction;
                for offset_y in -1i32..=1 {
                    for offset_x in -1i32..=1 {
                        let (pixel_x, pixel_y) = (x as i32 + offset_x, y as i32 + offset_y);
                        if pixel_x >= 0 && pixel_y >= 0 && (pixel_x as usize) < width && (pixel_y as u32) < rgb.height() {
                            canvas.put_pixel(pixel_x as u32, pixel_y as u32, color);
                        }
                    }
                }
            }
        }
    }
    let output_dir = Path::new("target/park_signboard");
    std::fs::create_dir_all(output_dir).expect("create overlay dir");
    canvas.save(output_dir.join(name)).expect("write overlay");
    let mut mask_image = RgbImage::new(rgb.width(), rgb.height());
    for (index, pixel) in mask_image.pixels_mut().enumerate() {
        let in_region = evidence.map_region.as_ref().is_some_and(|region| region.artwork[index]);
        pixel.0 = if evidence.park_path_mask[index] {
            [255, 255, 255]
        } else if evidence.text[index] {
            [200, 60, 60]
        } else if in_region {
            [30, 70, 60]
        } else {
            [0, 0, 0]
        };
    }
    mask_image.save(output_dir.join(format!("mask_{name}"))).expect("write mask");
}

/// Pixel points of the board photo (1024×768), measured on the fixture.
const TITLE_BANNER_POINTS: [[f64; 2]; 3] = [[330.0, 85.0], [520.0, 80.0], [870.0, 75.0]];
const FACILITY_TABLE_POINTS: [[f64; 2]; 3] = [[480.0, 475.0], [600.0, 560.0], [720.0, 640.0]];
const COMPASS_POINT: [f64; 2] = [495.0, 205.0];
/// Label centres inside the map: 芝生広場 (east), 催物広場, 東メイン広場, 西メイン広場, 駐車場 (west), 日本庭園.
const MAP_LABEL_POINTS: [[f64; 2]; 6] = [
    [210.0, 325.0],
    [158.0, 448.0],
    [503.0, 371.0],
    [640.0, 362.0],
    [962.0, 444.0],
    [933.0, 325.0],
];

#[test]
fn board_region_excludes_title_compass_and_facility_table() {
    for fixture in [BOARD_FIXTURE, WIDE_BOARD_FIXTURE] {
        let rgb = load_rgb(fixture);
        let (width, height) = (rgb.width() as usize, rgb.height() as usize);
        let region = detect_map_region_rgb(rgb.as_raw(), width, height, &MapRegionParams::default())
            .unwrap_or_else(|| panic!("{fixture}: park map region detected"));
        let fraction = region.artwork_fraction();
        assert!((0.15..0.45).contains(&fraction), "{fixture}: artwork fraction {fraction}");
        if fixture != BOARD_FIXTURE {
            continue;
        }
        let to_uv = |point: [f64; 2]| [point[0] / width as f64, point[1] / height as f64];
        for point in TITLE_BANNER_POINTS.iter().chain(&FACILITY_TABLE_POINTS).chain([&COMPASS_POINT]) {
            assert!(!region.contains_uv(to_uv(*point)), "{point:?} must be outside the map region");
        }
        for point in MAP_LABEL_POINTS {
            assert!(region.contains_uv(to_uv(point)), "{point:?} must be inside the map region");
        }
    }
}

#[test]
fn board_walkways_form_one_network_across_both_park_halves() {
    for (fixture, overlay_name) in [(BOARD_FIXTURE, "board.png"), (WIDE_BOARD_FIXTURE, "board_wide.png")] {
        let rgb = load_rgb(fixture);
        let (evidence, solved) = run_cv_pipeline(&rgb);
        write_overlay(&rgb, &evidence, &solved, overlay_name);
        let region = evidence.map_region.as_ref().expect("park region detected");
        assert!(evidence.park_path_mask.iter().any(|&inside| inside));

        // No path vertex outside the map artwork (title glyphs, table rules).
        for edge in &solved.edges {
            for point in &edge.edge.pts {
                let index = (point[1] as usize).min(region.height - 1) * region.width + (point[0] as usize).min(region.width - 1);
                assert!(region.label_area[index], "{fixture}: path vertex {point:?} outside the map");
            }
        }

        let lengths = component_lengths(&solved);
        let total: f32 = lengths.iter().map(|(length, _)| length).sum();
        let (largest_length, largest_edges) = &lengths[0];
        let share = largest_length / total;
        println!(
            "{fixture}: {} edges, {} components, total {total:.0} px, largest {largest_length:.0} px ({:.0}%)",
            solved.edges.len(),
            lengths.len(),
            share * 100.0
        );
        // Before the park extractor: one 754 px fragment on the outer edge plus title glyphs.
        assert!(*largest_length > region.width as f32 * 3.0, "{fixture}: internal walkways extracted ({largest_length:.0} px)");
        assert!(share > 0.7, "{fixture}: largest network holds {share:.2} of the traced length");

        // The largest network crosses the gap between the two park halves (the 歩道橋
        // footbridge, ~0.55–0.62 of the artwork width) and reaches into the west half.
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        for &edge_index in largest_edges {
            for point in &solved.edges[edge_index].edge.pts {
                min_x = min_x.min(point[0]);
                max_x = max_x.max(point[0]);
            }
        }
        let artwork_columns: Vec<usize> = (0..region.artwork.len())
            .filter(|&index| region.artwork[index])
            .map(|index| index % region.width)
            .collect();
        let artwork_left = *artwork_columns.iter().min().unwrap() as f32;
        let artwork_right = *artwork_columns.iter().max().unwrap() as f32;
        let to_artwork_fraction = |x: f32| (x - artwork_left) / (artwork_right - artwork_left);
        let (west_end, east_end) = (to_artwork_fraction(min_x), to_artwork_fraction(max_x));
        assert!(
            west_end < 0.1 && east_end > 0.65,
            "{fixture}: largest network spans {west_end:.2}..{east_end:.2} of the artwork width"
        );
    }
}

fn poi(name: &str, x: f64, y: f64) -> VlmPoi {
    VlmPoi {
        id: name.to_string(),
        name: name.to_string(),
        name_en: None,
        category: "park".to_string(),
        x,
        y,
    }
}

#[test]
fn board_pois_over_title_table_and_guessed_grid_are_discarded() {
    let rgb = load_rgb(BOARD_FIXTURE);
    let (width, height) = (rgb.width() as f64, rgb.height() as f64);
    let region = detect_map_region_rgb(rgb.as_raw(), rgb.width() as usize, rgb.height() as usize, &MapRegionParams::default())
        .expect("park region detected");
    let mut pois = vec![
        poi("県立行田公園", 520.0 / width, 80.0 / height),
        poi("施設概要", 480.0 / width, 475.0 / height),
        poi("サイクリング道路", 690.0 / width, 615.0 / height),
        poi("芝生広場", 210.0 / width, 325.0 / height),
        poi("催物広場", 158.0 / width, 448.0 / height),
        poi("東メイン広場", 503.0 / width, 371.0 / height),
        poi("駐車場", 962.0 / width, 444.0 / height),
        poi("芝生広場", 212.0 / width, 327.0 / height),
    ];
    // The hallucinated 6×4 lattice of numbered pins seen on map-1796687933-2.
    for row in 0..4 {
        for column in 0..6 {
            let mut pin = poi(&(row * 6 + column + 1).to_string(), 0.30 + 0.05 * column as f64, 0.20 + 0.10 * row as f64);
            pin.category = "pin".to_string();
            pois.push(pin);
        }
    }
    let mut plan = VlmPlan {
        pois,
        ..Default::default()
    };
    let report = sanitize_plan_pois(&mut plan, Some(&region));
    let kept: Vec<&str> = plan.pois.iter().map(|poi| poi.name.as_str()).collect();
    assert_eq!(kept, ["芝生広場", "催物広場", "東メイン広場", "駐車場"], "{report:?}");
    assert_eq!(report.outside_map, 3);
    assert_eq!(report.grid_pattern, 24);
    assert_eq!(report.duplicates, 1);
}

#[test]
fn town_ski_and_station_maps_are_not_park_signboards() {
    for fixture in [
        "tests/fixtures/gyoda_town.png",
        "tests/fixtures/gyoda_rotated_cw90.png",
        "tests/fixtures/hakuba_ski.png",
        "tests/fixtures/monzen_station.png",
    ] {
        // Stored map images are JPEG work copies; JPEG noise shifts the chroma statistics.
        let original = load_rgb(fixture);
        let mut jpeg_bytes = std::io::Cursor::new(Vec::new());
        original.write_to(&mut jpeg_bytes, image::ImageFormat::Jpeg).expect("encode jpeg");
        let recompressed = image::load_from_memory(jpeg_bytes.get_ref()).expect("decode jpeg").to_rgb8();
        for (variant, rgb) in [("original", original), ("jpeg", recompressed)] {
            let region = detect_map_region_rgb(rgb.as_raw(), rgb.width() as usize, rgb.height() as usize, &MapRegionParams::default());
            assert!(
                region.is_none(),
                "{fixture} ({variant}): detected as a park signboard ({:.2} of the image)",
                region.map(|region| region.artwork_fraction()).unwrap_or(0.0)
            );
        }
    }
}
