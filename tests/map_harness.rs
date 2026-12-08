use image::{imageops, Rgb, RgbImage};
use relate::Database;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;
use trailgraph::classical::{self, EvidenceParams, ExtractionMode};
use trailgraph::graph::{
    execute_map_cypher, list_map_records, persist_merged_graph, route_with_options, MapRecord,
};
use trailgraph::merge::{merge_graph, MergeParams, MergedGraph};
use trailgraph::plan::{load_plan_fixture, VlmPlan};
use trailgraph::solve::{solve, EdgeProvenance, SolveParams, SolvedGraph};
use trailgraph::style::{self, Difficulty, EdgeKind, Legend};
use trailgraph::ski_runs::SkiBadgeKind;
use trailgraph::trace::{trace_evidence, TraceParams};
use trailgraph::{haversine, pixel_to_gps};

const FIXTURE_DIR: &str = "tests/fixtures";

#[derive(Deserialize)]
struct CalibrationEntry {
    image: String,
    vlm: String,
    anchor1_px: [f64; 2],
    anchor1_gps: [f64; 2],
    anchor2_px: [f64; 2],
    anchor2_gps: [f64; 2],
}

fn render_pipeline_overlay(
    base: &RgbImage,
    solved: &SolvedGraph,
    merged: &MergedGraph,
    mode: ExtractionMode,
) -> RgbImage {
    let mut canvas = base.clone();
    for pixel in canvas.pixels_mut() {
        pixel.0 = [
            (pixel.0[0] as u16 * 3 / 4) as u8,
            (pixel.0[1] as u16 * 3 / 4) as u8,
            (pixel.0[2] as u16 * 3 / 4) as u8,
        ];
    }

    for (edge_index, edge) in merged.edges.iter().enumerate() {
        let color = if edge.is_bridged {
            Rgb([250, 204, 21]) // Yellow for bridged gaps
        } else if edge.edge_type == "LIFT_TO" {
            Rgb([249, 115, 22]) // Orange for ski lifts
        } else if mode == ExtractionMode::Ski {
            match edge.difficulty.as_str() {
                "beginner" => Rgb([16, 220, 120]),
                "intermediate" => {
                    if edge.color.as_deref() == Some("#3B82F6") {
                        Rgb([59, 130, 246])
                    } else {
                        Rgb([239, 68, 68])
                    }
                }
                "expert" => Rgb([20, 20, 28]),
                _ => Rgb([0, 245, 255]),
            }
        } else {
            let _ = edge_index;
            Rgb([0, 245, 255])
        };

        let is_dashed_vis = edge.edge_type == "LIFT_TO" || edge.is_bridged;
        for segment in edge.polyline_px.windows(2) {
            if is_dashed_vis {
                draw_dashed_thick_line(
                    &mut canvas,
                    segment[0][0] as i32,
                    segment[0][1] as i32,
                    segment[1][0] as i32,
                    segment[1][1] as i32,
                    color,
                );
            } else {
                draw_thick_line(
                    &mut canvas,
                    segment[0][0] as i32,
                    segment[0][1] as i32,
                    segment[1][0] as i32,
                    segment[1][1] as i32,
                    color,
                );
            }
        }
    }

    let junction_map: HashMap<&str, [f64; 2]> = merged
        .junctions
        .iter()
        .map(|junction| (junction.id.as_str(), junction.pixel_coord))
        .collect();

    // Draw snap connectors (POI -> split Junction) in white
    for poi in &merged.pois {
        if let Some(junction_id) = &poi.snapped_junction_id {
            if let Some(junction_px) = junction_map.get(junction_id.as_str()) {
                draw_thick_line(
                    &mut canvas,
                    poi.pixel_coord[0] as i32,
                    poi.pixel_coord[1] as i32,
                    junction_px[0] as i32,
                    junction_px[1] as i32,
                    Rgb([255, 255, 255]),
                );
            }
        }
    }

    // Draw junctions and split nodes
    for junction in &merged.junctions {
        if junction.is_split_node {
            draw_dot(
                &mut canvas,
                junction.pixel_coord[0] as i32,
                junction.pixel_coord[1] as i32,
                5,
                Rgb([255, 255, 255]),
            );
            draw_dot(
                &mut canvas,
                junction.pixel_coord[0] as i32,
                junction.pixel_coord[1] as i32,
                3,
                Rgb([6, 182, 212]),
            );
        } else {
            draw_dot(
                &mut canvas,
                junction.pixel_coord[0] as i32,
                junction.pixel_coord[1] as i32,
                2,
                Rgb([255, 230, 0]),
            );
        }
    }

    // Draw snapped vs unsnapped POIs
    for poi in &merged.pois {
        let ring_color = if poi.snapped_junction_id.is_some() {
            Rgb([255, 60, 220])
        } else {
            Rgb([255, 80, 80])
        };
        draw_dot(
            &mut canvas,
            poi.pixel_coord[0] as i32,
            poi.pixel_coord[1] as i32,
            6,
            Rgb([255, 255, 255]),
        );
        draw_dot(
            &mut canvas,
            poi.pixel_coord[0] as i32,
            poi.pixel_coord[1] as i32,
            4,
            ring_color,
        );
    }

    let _ = solved;
    canvas
}

fn draw_thick_line(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb<u8>) {
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1)] {
        draw_line(img, x0 + dx, y0 + dy, x1 + dx, y1 + dy, c);
    }
}

fn draw_dashed_thick_line(
    img: &mut RgbImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    c: Rgb<u8>,
) {
    let (dx, sx) = ((x1 - x0).abs(), if x0 < x1 { 1 } else { -1 });
    let (dy, sy) = (-(y1 - y0).abs(), if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let mut step = 0i32;
    loop {
        if (step / 6) % 2 == 0 {
            for (ox, oy) in [(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1)] {
                let (px, py) = (x0 + ox, y0 + oy);
                if px >= 0 && px < w && py >= 0 && py < h {
                    img.put_pixel(px as u32, py as u32, c);
                }
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
        step += 1;
    }
}

fn draw_line(img: &mut RgbImage, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: Rgb<u8>) {
    let (dx, sx) = ((x1 - x0).abs(), if x0 < x1 { 1 } else { -1 });
    let (dy, sy) = (-(y1 - y0).abs(), if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    let (w, h) = (img.width() as i32, img.height() as i32);
    loop {
        if x0 >= 0 && x0 < w && y0 >= 0 && y0 < h {
            img.put_pixel(x0 as u32, y0 as u32, c);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn draw_dot(img: &mut RgbImage, cx: i32, cy: i32, r: i32, c: Rgb<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r
                && cx + dx >= 0
                && cx + dx < w
                && cy + dy >= 0
                && cy + dy < h
            {
                img.put_pixel((cx + dx) as u32, (cy + dy) as u32, c);
            }
        }
    }
}

fn stitch_grid(rows: &[Vec<RgbImage>], cell_h: u32, gap: u32) -> RgbImage {
    let mut scaled_rows = Vec::with_capacity(rows.len());
    let mut max_row_w = 1u32;
    for row in rows {
        let scaled: Vec<RgbImage> = row
            .iter()
            .map(|img| {
                let nw = ((img.width() as f64 / img.height().max(1) as f64) * cell_h as f64)
                    .round()
                    .max(1.0) as u32;
                imageops::resize(img, nw, cell_h, imageops::FilterType::Triangle)
            })
            .collect();
        let row_w = scaled.iter().map(|i| i.width()).sum::<u32>()
            + gap * scaled.len().saturating_sub(1) as u32;
        max_row_w = max_row_w.max(row_w);
        scaled_rows.push(scaled);
    }

    let total_h =
        (cell_h * scaled_rows.len() as u32) + gap * scaled_rows.len().saturating_sub(1) as u32;
    let mut canvas = RgbImage::from_pixel(max_row_w, total_h.max(1), Rgb([20, 20, 24]));

    for (r_idx, row) in scaled_rows.iter().enumerate() {
        let y = r_idx as u32 * (cell_h + gap);
        let mut x = 0u32;
        for cell in row {
            imageops::overlay(&mut canvas, cell, x as i64, y as i64);
            x += cell.width() + gap;
        }
    }
    canvas
}

fn build_outside_mask(width: usize, height: usize, plan: &VlmPlan) -> Vec<bool> {
    let mut outside = vec![false; width * height];
    if let Some([xmin, ymin, xmax, ymax]) = plan.map_bbox {
        let bx0 = (xmin * width as f64).floor().max(0.0) as usize;
        let by0 = (ymin * height as f64).floor().max(0.0) as usize;
        let bx1 = (xmax * width as f64).ceil().min(width as f64) as usize;
        let by1 = (ymax * height as f64).ceil().min(height as f64) as usize;
        for y in 0..height {
            for x in 0..width {
                if x < bx0 + 3 || x + 3 >= bx1 || y < by0 + 3 || y + 3 >= by1 {
                    outside[y * width + x] = true;
                }
            }
        }
    }
    outside
}

#[test]
fn run_visual_path_and_fixture_harness() {
    let cal_raw = fs::read(Path::new(FIXTURE_DIR).join("calibrations.json"))
        .expect("read tests/fixtures/calibrations.json");
    let calibrations: HashMap<String, CalibrationEntry> =
        serde_json::from_slice(&cal_raw).expect("parse calibrations.json");

    fs::create_dir_all("target").ok();

    let database = Database::open(":memory:").expect("open in-memory RelateDB");
    let mut grid_rows = Vec::new();
    let mut ordered_keys: Vec<String> = calibrations.keys().cloned().collect();
    ordered_keys.sort();

    println!("\n=== TRAILGRAPH UNIFIED REGRESSION HARNESS ===");
    println!(
        "{:<16} | {:>6} | {:>5} | {:>5} | {:>7} | {:>7} | {:>5} | {:>5}",
        "Fixture", "Time", "Nodes", "Edges", "Bridges", "Snapped", "Tree%", "Comps"
    );
    println!("{}", "-".repeat(78));

    for key in &ordered_keys {
        let entry = &calibrations[key];
        let image_path = Path::new(FIXTURE_DIR).join(&entry.image);
        let fixture_path = Path::new(FIXTURE_DIR).join(&entry.vlm);

        let raw_img = image::open(&image_path)
            .unwrap_or_else(|e| panic!("open {}: {e}", image_path.display()))
            .to_rgb8();
        let (orig_w, orig_h) = (raw_img.width() as f64, raw_img.height() as f64);
        let work_img = if raw_img.width().max(raw_img.height()) > 1280 {
            let scale = 1280.0 / raw_img.width().max(raw_img.height()) as f64;
            let nw = (orig_w * scale).round() as u32;
            let nh = (orig_h * scale).round() as u32;
            imageops::resize(&raw_img, nw, nh, imageops::FilterType::Triangle)
        } else {
            raw_img
        };
        let (w, h) = (work_img.width() as usize, work_img.height() as usize);
        let sx = w as f64 / orig_w;
        let sy = h as f64 / orig_h;

        let plan = load_plan_fixture(&fixture_path).expect("load VLM fixture");
        let requested_mode = plan.resolved_extraction_mode(None);
        let outside = build_outside_mask(w, h, &plan);

        let started = Instant::now();
        let evidence = classical::compute(
            work_img.as_raw(),
            w,
            h,
            &outside,
            &EvidenceParams {
                mode: requested_mode,
                ..Default::default()
            },
        );
        let traced = trace_evidence(&evidence, &TraceParams::for_work_image(w, h));
        let legend = plan.to_style_legend().or_else(|| {
            (evidence.resolved_mode == ExtractionMode::Ski).then(Legend::ski_convention)
        });
        let styles = style::classify(&traced, &evidence, legend.as_ref());
        let solved = solve(&traced, &styles, &evidence, &SolveParams::for_evidence(&evidence));

        let anchor1_work = (entry.anchor1_px[0] * sx, entry.anchor1_px[1] * sy);
        let anchor2_work = (entry.anchor2_px[0] * sx, entry.anchor2_px[1] * sy);
        let transform = pixel_to_gps(
            anchor1_work,
            (entry.anchor1_gps[0], entry.anchor1_gps[1]),
            anchor2_work,
            (entry.anchor2_gps[0], entry.anchor2_gps[1]),
        )
        .expect("calibrate pixel_to_gps");

        // Verify GPS anchor round-trip accuracy < 0.5 meters
        let check1 = transform.apply(anchor1_work);
        let check2 = transform.apply(anchor2_work);
        assert!(
            haversine(check1, (entry.anchor1_gps[0], entry.anchor1_gps[1])) < 0.5,
            "{key} anchor1 GPS mismatch"
        );
        assert!(
            haversine(check2, (entry.anchor2_gps[0], entry.anchor2_gps[1])) < 0.5,
            "{key} anchor2 GPS mismatch"
        );

        let merged = merge_graph(
            key,
            &solved,
            &plan,
            &transform,
            evidence.resolved_mode,
            None,
            &MergeParams::for_image_dimensions(w, h),
        );
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

        let snapped_count = merged
            .pois
            .iter()
            .filter(|poi| poi.snapped_junction_id.is_some())
            .count();
        let tree_pct = evidence.tree.iter().filter(|&&t| t).count() as f64
            / (w * h) as f64
            * 100.0;

        println!(
            "{:<16} | {:>4.0}ms | {:>5} | {:>5} | {:>7} | {:>3}/{:<3} | {:>4.1}% | {:>5}",
            key,
            elapsed_ms,
            merged.junctions.len(),
            merged.edges.len(),
            solved.bridges_added,
            snapped_count,
            merged.pois.len(),
            tree_pct,
            solved.component_count
        );

        assert!(
            !merged.junctions.is_empty() && !merged.edges.is_empty(),
            "{key} produced empty graph"
        );
        assert!(
            snapped_count >= 2,
            "{key} snapped only {snapped_count} POIs (expected >= 2)"
        );

        // Verify GPS coordinates of every snapped POI lie inside calibrated image bounds
        let bounds = transform.image_bounds(w as f64, h as f64);
        for poi in merged
            .pois
            .iter()
            .filter(|poi| poi.snapped_junction_id.is_some())
        {
            assert!(
                poi.latitude >= bounds.min_lat - 1e-6 && poi.latitude <= bounds.max_lat + 1e-6,
                "{key} POI {} latitude out of bounds",
                poi.name
            );
            assert!(
                poi.longitude >= bounds.min_lon - 1e-6 && poi.longitude <= bounds.max_lon + 1e-6,
                "{key} POI {} longitude out of bounds",
                poi.name
            );
        }

        if key == "hakuba_ski" {
            assert_eq!(evidence.resolved_mode, ExtractionMode::Ski);
            let lift_edges = styles.iter().filter(|s| s.kind == EdgeKind::Lift).count();
            let beginner_edges = styles
                .iter()
                .filter(|s| s.kind == EdgeKind::Course && s.difficulty == Difficulty::Beginner)
                .count();
            let intermediate_edges = styles
                .iter()
                .filter(|s| s.kind == EdgeKind::Course && s.difficulty == Difficulty::Intermediate)
                .count();
            let expert_edges = styles
                .iter()
                .filter(|s| s.kind == EdgeKind::Course && s.difficulty == Difficulty::Expert)
                .count();
            let badges = evidence.ski_runs.as_ref().map(|runs| runs.badges.clone()).unwrap_or_default();
            let station_badges = badges.iter().filter(|badge| badge.kind == SkiBadgeKind::LiftStation).count();
            let course_badges = badges.len() - station_badges;
            println!(
                "   hakuba_ski breakdown: lifts={lift_edges}, beginner={beginner_edges}, intermediate={intermediate_edges}, expert={expert_edges}, course_badges={course_badges}, lift_stations={station_badges}"
            );
            // `ski_runs` levels by colour: green / red / black runs, orange dashed lifts.
            assert!(lift_edges >= 6, "expected the dashed orange lifts E–K on hakuba_ski");
            assert!(beginner_edges >= 10, "expected green beginner runs on hakuba_ski");
            assert!(intermediate_edges >= 4, "expected red intermediate runs on hakuba_ski");
            assert!(expert_edges >= 8, "expected black advanced runs on hakuba_ski");
            assert!(course_badges >= 10, "expected numbered course badges on hakuba_ski, found {course_badges}");
            assert!(station_badges >= 5, "expected lettered lift station boxes on hakuba_ski, found {station_badges}");
        }

        // Persist to RelateDB & verify Cypher SNAPPED_TO + route lookup
        let record = MapRecord {
            id: key.clone(),
            name: key.clone(),
            map_type: plan.map_type.clone(),
            created_at: 1_700_000_000,
            image_width: w,
            image_height: h,
            bounds,
            transform,
            image_path: format!("maps/{key}.jpg"),
            vlm_status: "fixture".into(),
            source: "harness".into(),
        };
        persist_merged_graph(&database, &record, &merged).expect("persist fixture graph");

        let snapped_res = execute_map_cypher(
            &database,
            key,
            "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) RETURN p.name AS name, j.id AS junction",
            None,
        )
        .expect("query SNAPPED_TO");
        assert_eq!(
            snapped_res["row_count"].as_u64().unwrap() as usize,
            snapped_count
        );

        let route_res = route_with_options(
            &database,
            key,
            bounds.center_lat,
            bounds.center_lon,
            None,
            None,
            None,
            None,
        )
        .expect("route_with_options");
        assert!(!route_res["network"].as_array().unwrap().is_empty());

        // Render debug frames + overlay PNG
        let mut evidence_vis = RgbImage::new(w as u32, h as u32);
        let mut mask_vis = RgbImage::from_pixel(w as u32, h as u32, Rgb([18, 18, 22]));
        for i in 0..(w * h) {
            let x = (i % w) as u32;
            let y = (i / w) as u32;
            let r_val = ((evidence.ridge[i] / (evidence.strong_thr * 2.0)).clamp(0.0, 1.0)
                * 255.0) as u8;
            let mut color = [r_val, r_val, r_val];
            if evidence.tree[i] {
                color = [color[0] / 2, color[1].saturating_add(110), color[2] / 2];
            }
            if evidence.text[i] {
                color[2] = color[2].saturating_add(110);
            }
            if outside[i] {
                color = [45, 0, 0];
            }
            evidence_vis.put_pixel(x, y, Rgb(color));

            let cl = (evidence.centerline[i] * 255.0) as u8;
            if evidence.lift_mask[i] {
                mask_vis.put_pixel(x, y, Rgb([255, 140, 20]));
            } else if cl > 64 {
                mask_vis.put_pixel(x, y, Rgb([0, cl, cl]));
            }
        }
        let overlay = render_pipeline_overlay(&work_img, &solved, &merged, evidence.resolved_mode);
        let overlay_path = format!("target/overlay_{key}.png");
        overlay
            .save(&overlay_path)
            .unwrap_or_else(|e| panic!("save {overlay_path}: {e}"));
        grid_rows.push(vec![evidence_vis, mask_vis, overlay]);
        let _ = EdgeProvenance::Traced;
    }

    let maps = list_map_records(&database).expect("list maps");
    assert_eq!(maps.len(), ordered_keys.len());

    let montage = stitch_grid(&grid_rows, 480, 10);
    montage
        .save("target/map_harness_montage.png")
        .expect("Failed to write target/map_harness_montage.png");
}
