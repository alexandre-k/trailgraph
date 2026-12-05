//! Render a rotated map photo over Esri World Imagery tiles.
//!
//! The output is a single PNG that can be displayed inline by the evcxr
//! notebook. Roads, junctions, landmarks, and calibration anchors are drawn on
//! top so alignment can be checked by eye.

use crate::graph::{Extraction, GeoAnchor, GeoTransform};
use image::{Rgba, RgbaImage};
use serde::Serialize;
use std::collections::HashMap;
use std::f64::consts::PI;

const TILE_SIZE: f64 = 256.0;
const DEFAULT_TILE_URL: &str =
    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}";
const ROAD_COLOR: Rgba<u8> = Rgba([0, 255, 255, 235]);
const LANDMARK_COLOR: Rgba<u8> = Rgba([255, 80, 80, 255]);
const JUNCTION_COLOR: Rgba<u8> = Rgba([255, 220, 0, 255]);
const PREDICTED_ANCHOR_COLOR: Rgba<u8> = Rgba([0, 255, 0, 255]);
const ACTUAL_ANCHOR_COLOR: Rgba<u8> = Rgba([0, 160, 255, 255]);

#[derive(Debug, Clone)]
pub struct OverlayOptions<'a> {
    pub map_image_path: &'a str,
    pub output_path: &'a str,
    pub zoom: u8,
    pub map_opacity: f32,
    pub padding_pixels: f64,
    pub tile_url_template: &'a str,
}

impl<'a> OverlayOptions<'a> {
    pub fn new(map_image_path: &'a str, output_path: &'a str) -> Self {
        Self {
            map_image_path,
            output_path,
            zoom: 16,
            map_opacity: 0.55,
            padding_pixels: 48.0,
            tile_url_template: DEFAULT_TILE_URL,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct OverlayInfo {
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub tile_count: usize,
    pub zoom: u8,
    pub bounds: [f64; 4],
}

pub async fn render_satellite_overlay(
    transform: &GeoTransform,
    anchors: &[GeoAnchor],
    extraction: &Extraction,
    options: &OverlayOptions<'_>,
) -> Result<OverlayInfo, String> {
    let map_image = image::open(options.map_image_path)
        .map_err(|error| format!("open map image {}: {error}", options.map_image_path))?;
    let map_rgba = map_image.to_rgba8();
    let map_width = map_rgba.width() as f64;
    let map_height = map_rgba.height() as f64;

    let corners = [
        (0.0, 0.0),
        (map_width, 0.0),
        (map_width, map_height),
        (0.0, map_height),
    ];
    let mut min_world_x = f64::MAX;
    let mut max_world_x = f64::MIN;
    let mut min_world_y = f64::MAX;
    let mut max_world_y = f64::MIN;
    for corner in corners {
        let (latitude, longitude) = transform.apply(corner);
        let (world_x, world_y) =
            latitude_longitude_to_world_pixel(latitude, longitude, options.zoom);
        min_world_x = min_world_x.min(world_x);
        max_world_x = max_world_x.max(world_x);
        min_world_y = min_world_y.min(world_y);
        max_world_y = max_world_y.max(world_y);
    }
    min_world_x -= options.padding_pixels;
    max_world_x += options.padding_pixels;
    min_world_y -= options.padding_pixels;
    max_world_y += options.padding_pixels;

    let min_tile_x = (min_world_x / TILE_SIZE).floor() as i64;
    let max_tile_x = (max_world_x / TILE_SIZE).floor() as i64;
    let min_tile_y = (min_world_y / TILE_SIZE).floor() as i64;
    let max_tile_y = (max_world_y / TILE_SIZE).floor() as i64;
    let tile_columns = (max_tile_x - min_tile_x + 1) as u32;
    let tile_rows = (max_tile_y - min_tile_y + 1) as u32;
    let origin_world_x = (min_tile_x as f64) * TILE_SIZE;
    let origin_world_y = (min_tile_y as f64) * TILE_SIZE;
    let canvas_width = tile_columns * TILE_SIZE as u32;
    let canvas_height = tile_rows * TILE_SIZE as u32;
    let mut canvas = RgbaImage::from_pixel(canvas_width, canvas_height, Rgba([40, 40, 40, 255]));

    let client = reqwest::Client::builder()
        .user_agent("trailgraph-notebook/0.1")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|error| format!("http client: {error}"))?;

    let mut tile_count = 0usize;
    for tile_x in min_tile_x..=max_tile_x {
        for tile_y in min_tile_y..=max_tile_y {
            let url = options
                .tile_url_template
                .replace("{z}", &options.zoom.to_string())
                .replace("{y}", &tile_y.to_string())
                .replace("{x}", &tile_x.to_string());
            let response = client.get(&url).send().await;
            let Ok(response) = response else {
                eprintln!("[overlay] tile request failed {tile_x}/{tile_y}");
                continue;
            };
            if !response.status().is_success() {
                eprintln!(
                    "[overlay] tile {tile_x}/{tile_y} returned {}",
                    response.status()
                );
                continue;
            }
            let bytes = match response.bytes().await {
                Ok(bytes) => bytes,
                Err(error) => {
                    eprintln!("[overlay] tile body {tile_x}/{tile_y}: {error}");
                    continue;
                }
            };
            let Ok(tile) = image::load_from_memory(&bytes) else {
                eprintln!("[overlay] tile decode failed {tile_x}/{tile_y}");
                continue;
            };
            let tile = tile.to_rgba8();
            let offset_x = (tile_x as f64 * TILE_SIZE - origin_world_x) as i64;
            let offset_y = (tile_y as f64 * TILE_SIZE - origin_world_y) as i64;
            image::imageops::overlay(&mut canvas, &tile, offset_x, offset_y);
            tile_count += 1;
        }
    }

    let output_left = min_world_x.floor();
    let output_top = min_world_y.floor();
    let output_width = (max_world_x.ceil() - output_left) as u32;
    let output_height = (max_world_y.ceil() - output_top) as u32;
    let crop_left = (output_left - origin_world_x) as u32;
    let crop_top = (output_top - origin_world_y) as u32;
    let mut output =
        image::imageops::crop_imm(&canvas, crop_left, crop_top, output_width, output_height)
            .to_image();

    let opacity = options.map_opacity.clamp(0.0, 1.0);
    for output_y in 0..output_height {
        for output_x in 0..output_width {
            let world_x = output_left + output_x as f64;
            let world_y = output_top + output_y as f64;
            let (latitude, longitude) =
                world_pixel_to_latitude_longitude(world_x, world_y, options.zoom);
            let Some((source_x, source_y)) = transform.inverse_apply((latitude, longitude)) else {
                continue;
            };
            if source_x < 0.0 || source_y < 0.0 || source_x >= map_width || source_y >= map_height {
                continue;
            }
            let source_pixel = *map_rgba.get_pixel(source_x as u32, source_y as u32);
            let destination_pixel = output.get_pixel_mut(output_x, output_y);
            blend_pixel(destination_pixel, source_pixel, opacity);
        }
    }

    let node_pixels = collect_node_pixels(extraction);
    for path in &extraction.paths {
        let mut pixel_points: Vec<[f64; 2]> = Vec::new();
        if let Some(from_pixel) = node_pixels.get(&path.from) {
            pixel_points.push(*from_pixel);
        }
        if let Some(points) = &path.points {
            pixel_points.extend(points.iter().copied());
        }
        if let Some(to_pixel) = node_pixels.get(&path.to) {
            pixel_points.push(*to_pixel);
        }
        draw_pixel_polyline(
            &mut output,
            &pixel_points,
            transform,
            output_left,
            output_top,
            options.zoom,
            ROAD_COLOR,
        );
    }

    for landmark in &extraction.landmarks {
        let output_point = map_pixel_to_output(
            transform,
            [landmark.x, landmark.y],
            output_left,
            output_top,
            options.zoom,
        );
        draw_circle(
            &mut output,
            output_point.0,
            output_point.1,
            4,
            LANDMARK_COLOR,
        );
    }
    for junction in &extraction.junctions {
        let output_point = map_pixel_to_output(
            transform,
            [junction.x, junction.y],
            output_left,
            output_top,
            options.zoom,
        );
        draw_circle(
            &mut output,
            output_point.0,
            output_point.1,
            3,
            JUNCTION_COLOR,
        );
    }

    for anchor in anchors {
        let predicted = transform.apply((anchor.pixel[0], anchor.pixel[1]));
        let predicted_world =
            latitude_longitude_to_world_pixel(predicted.0, predicted.1, options.zoom);
        draw_circle(
            &mut output,
            (predicted_world.0 - output_left) as i32,
            (predicted_world.1 - output_top) as i32,
            7,
            PREDICTED_ANCHOR_COLOR,
        );
        let actual_world =
            latitude_longitude_to_world_pixel(anchor.gps[0], anchor.gps[1], options.zoom);
        draw_circle(
            &mut output,
            (actual_world.0 - output_left) as i32,
            (actual_world.1 - output_top) as i32,
            8,
            ACTUAL_ANCHOR_COLOR,
        );
    }

    output
        .save(options.output_path)
        .map_err(|error| format!("save overlay {}: {error}", options.output_path))?;

    Ok(OverlayInfo {
        output_path: options.output_path.to_string(),
        width: output_width,
        height: output_height,
        tile_count,
        zoom: options.zoom,
        bounds: [output_left, output_top, max_world_x, max_world_y],
    })
}

fn collect_node_pixels(extraction: &Extraction) -> HashMap<String, [f64; 2]> {
    let mut node_pixels = HashMap::new();
    for landmark in &extraction.landmarks {
        node_pixels.insert(landmark.id.clone(), [landmark.x, landmark.y]);
    }
    for junction in &extraction.junctions {
        node_pixels.insert(junction.id.clone(), [junction.x, junction.y]);
    }
    node_pixels
}

fn draw_pixel_polyline(
    output: &mut RgbaImage,
    pixel_points: &[[f64; 2]],
    transform: &GeoTransform,
    output_left: f64,
    output_top: f64,
    zoom: u8,
    color: Rgba<u8>,
) {
    for pair in pixel_points.windows(2) {
        let start = map_pixel_to_output(transform, pair[0], output_left, output_top, zoom);
        let end = map_pixel_to_output(transform, pair[1], output_left, output_top, zoom);
        draw_thick_line(output, start, end, color);
    }
}

fn map_pixel_to_output(
    transform: &GeoTransform,
    pixel: [f64; 2],
    output_left: f64,
    output_top: f64,
    zoom: u8,
) -> (i32, i32) {
    let (latitude, longitude) = transform.apply((pixel[0], pixel[1]));
    let (world_x, world_y) = latitude_longitude_to_world_pixel(latitude, longitude, zoom);
    (
        (world_x - output_left) as i32,
        (world_y - output_top) as i32,
    )
}

fn blend_pixel(destination: &mut Rgba<u8>, source: Rgba<u8>, opacity: f32) {
    let alpha = (source[3] as f32 / 255.0) * opacity;
    if alpha <= 0.0 {
        return;
    }
    for channel in 0..3 {
        destination[channel] = (source[channel] as f32 * alpha
            + destination[channel] as f32 * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    destination[3] = 255;
}

fn draw_thick_line(image: &mut RgbaImage, start: (i32, i32), end: (i32, i32), color: Rgba<u8>) {
    for offset_y in -1..=1 {
        for offset_x in -1..=1 {
            draw_line(
                image,
                start.0 + offset_x,
                start.1 + offset_y,
                end.0 + offset_x,
                end.1 + offset_y,
                color,
            );
        }
    }
}

fn draw_line(
    image: &mut RgbaImage,
    start_x: i32,
    start_y: i32,
    end_x: i32,
    end_y: i32,
    color: Rgba<u8>,
) {
    let delta_x = (end_x - start_x).abs();
    let step_x = if start_x < end_x { 1 } else { -1 };
    let delta_y = -(end_y - start_y).abs();
    let step_y = if start_y < end_y { 1 } else { -1 };
    let mut error = delta_x + delta_y;
    let mut x = start_x;
    let mut y = start_y;
    loop {
        if x >= 0 && y >= 0 && x < image.width() as i32 && y < image.height() as i32 {
            image.put_pixel(x as u32, y as u32, color);
        }
        if x == end_x && y == end_y {
            break;
        }
        let doubled_error = 2 * error;
        if doubled_error >= delta_y {
            error += delta_y;
            x += step_x;
        }
        if doubled_error <= delta_x {
            error += delta_x;
            y += step_y;
        }
    }
}

fn draw_circle(image: &mut RgbaImage, center_x: i32, center_y: i32, radius: i32, color: Rgba<u8>) {
    for offset_y in -radius..=radius {
        for offset_x in -radius..=radius {
            if offset_x * offset_x + offset_y * offset_y > radius * radius {
                continue;
            }
            let x = center_x + offset_x;
            let y = center_y + offset_y;
            if x >= 0 && y >= 0 && x < image.width() as i32 && y < image.height() as i32 {
                image.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn latitude_longitude_to_world_pixel(latitude: f64, longitude: f64, zoom: u8) -> (f64, f64) {
    let scale = TILE_SIZE * 2_f64.powi(zoom as i32);
    let world_x = (longitude + 180.0) / 360.0 * scale;
    let latitude_radians = latitude.to_radians();
    let world_y =
        (1.0 - (latitude_radians.tan() + 1.0 / latitude_radians.cos()).ln() / PI) / 2.0 * scale;
    (world_x, world_y)
}

fn world_pixel_to_latitude_longitude(world_x: f64, world_y: f64, zoom: u8) -> (f64, f64) {
    let scale = TILE_SIZE * 2_f64.powi(zoom as i32);
    let longitude = world_x / scale * 360.0 - 180.0;
    let mercator = PI - 2.0 * PI * world_y / scale;
    let latitude = mercator.sinh().atan().to_degrees();
    (latitude, longitude)
}
