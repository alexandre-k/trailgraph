//! TrailGraph core library: Classical CV + VLM map extraction, geodesic
//! connectivity solving, POI edge-splitting merge, pixel-to-GPS transposition,
//! and RelateDB persistence + Axum HTTP server.

pub mod band;
pub mod classical;
pub mod edge_mapper;
pub mod graph;
pub mod http_client;
#[cfg(feature = "https")]
pub mod https;
pub mod map_labels;
pub mod map_region;
pub mod merge;
pub mod osm;
pub mod osm_diff;
pub mod osm_export;
pub mod osm_import;
pub mod osm_similarity;
pub mod park_paths;
pub mod plan;
pub mod rectify;
#[cfg(feature = "server")]
pub mod server;
pub mod ski_runs;
pub mod solve;
pub mod style;
pub mod terminal_plot;
pub mod trace;
pub mod vlm;
pub mod vlm_cache;

pub use graph::{haversine, pixel_to_gps, AffineTransform, GeoBounds};
pub use image;

use base64::Engine;
use classical::{EvidenceParams, ExtractionMode};
use image::{imageops::FilterType, DynamicImage};
use merge::{merge_graph, MergeParams, MergedGraph};
use map_region::{detect_map_region_rgb, MapRegion, MapRegionParams};
use plan::{
    apply_vlm_stages, plan_map_with_fallback, resolve_fixture_plan, sanitize_plan_pois, vlm_disabled_outcome,
    PlanOptions, PlanOutcome, PlanSource, PoiSanitizeReport, VlmPlan, VlmPoi,
};
pub use plan::VlmStages;
use serde::{Deserialize, Serialize};
use solve::{solve, SolveParams, SolvedGraph};
use style::Legend;
use trace::{trace_evidence, TraceParams};

#[derive(Clone, Debug)]
pub struct ProcessMapRequest {
    pub map_id: String,
    pub name: String,
    pub image_bytes: Vec<u8>,
    pub anchor1_px: Option<[f64; 2]>,
    pub anchor1_gps: [f64; 2],
    pub anchor2_px: Option<[f64; 2]>,
    pub anchor2_gps: Option<[f64; 2]>,
    pub scale_m_per_px: Option<f64>,
    pub requested_map_type: Option<String>,
    pub goal: Option<String>,
    pub api_key: Option<String>,
    pub vlm_url_override: Option<String>,
    /// Model to ask instead of `VLM_MODEL` (the person's own model, `vlm_model` on the wire).
    pub vlm_model_override: Option<String>,
    /// Where VLM replies are kept and reused (`vlm_cache.rs`); `None` asks every time.
    pub vlm_reply_cache_dir: Option<std::path::PathBuf>,
    pub fixture_plan: Option<VlmPlan>,
    pub snap_threshold_px: Option<f64>,
    pub client_image_width: Option<f64>,
    pub client_image_height: Option<f64>,
    pub max_processing_side: u32,
    /// VLM stages the caller allows (`use_vlm_pois` / `use_vlm_paths`).
    pub vlm_stages: VlmStages,
    /// Pins beyond the two anchors (pixels in the client image, like the anchors). With both
    /// anchors placed, three or more pins in all rectify an oblique map (`rectify`).
    pub extra_anchors: Vec<rectify::ControlPoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcessedMap {
    pub map_id: String,
    pub name: String,
    pub map_type: String,
    pub work_width: usize,
    pub work_height: usize,
    pub bounds: GeoBounds,
    pub transform: AffineTransform,
    pub plan_outcome: PlanOutcome,
    pub merged: MergedGraph,
    pub bridges_added: usize,
    pub bridged_length_px: f32,
    pub component_count: usize,
    /// The stored map image: the work image as JPEG, or for a rectified map the north-up
    /// rectified image as PNG (transparent where the photo does not reach).
    pub work_image_bytes: Vec<u8>,
    /// File extension of `work_image_bytes`: `jpg` or `png`.
    pub work_image_extension: String,
    /// Set when three or more pins rectified an oblique map.
    pub rectification: Option<rectify::RectificationSummary>,
    /// For a rectified map: the original (unwarped) photo and the model that maps GPS onto it,
    /// stored with the map for the client's Map view and for later POI refreshes.
    pub original_image: Option<OriginalImage>,
}

/// The original photo of a rectified map and its georeferencing model.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OriginalImage {
    /// JPEG bytes, at most `ORIGINAL_IMAGE_MAX_SIDE` on the longer side.
    #[serde(skip)]
    pub jpeg_bytes: Vec<u8>,
    /// Pixel size of the model's source (work) image; the stored JPEG has the same aspect ratio
    /// and is drawn at this size, so its extra resolution only sharpens it when zoomed in.
    pub width: usize,
    pub height: usize,
    pub model: rectify::RectificationModel,
}

/// Longest side of a rectified map's stored original photo.
pub const ORIGINAL_IMAGE_MAX_SIDE: u32 = 2560;

/// Longest side of a rectified map image: 1.5 × the work image, within these bounds.
const RECTIFIED_MIN_SIDE: usize = 1024;
const RECTIFIED_MAX_SIDE: usize = 2048;

fn encode_png_bytes(rgba_image: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    rgba_image
        .write_to(&mut buffer, image::ImageFormat::Png)
        .map_err(|error| format!("encode png: {error}"))?;
    Ok(buffer.into_inner())
}

pub fn decode_base64_payload(input: &str) -> Result<Vec<u8>, String> {
    let payload = match input.split_once(',') {
        Some((_, body)) if input.starts_with("data:") => body,
        _ => input,
    };
    let clean: String = payload.chars().filter(|character| !character.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(clean.as_bytes())
        .map_err(|error| format!("decode base64: {error}"))
}

fn encode_jpeg_bytes(dynamic_image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    dynamic_image
        .to_rgb8()
        .write_to(&mut buffer, image::ImageFormat::Jpeg)
        .map_err(|error| format!("encode jpeg: {error}"))?;
    Ok(buffer.into_inner())
}

/// Stored map images are JPEG, or PNG for rectified maps: the format from the file's magic bytes.
pub fn stored_image_format(image_bytes: &[u8]) -> (&'static str, &'static str) {
    if image_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("png", "image/png")
    } else {
        ("jpg", "image/jpeg")
    }
}

/// Resize `dynamic_image` so its longest side does not exceed `max_side`, encode as
/// a JPEG data URL for the VLM, and return `(data_url, vlm_width, vlm_height)`.
pub fn encode_image_for_vlm(
    dynamic_image: &DynamicImage,
    max_side: u32,
) -> Result<(String, usize, usize), String> {
    let limit = max_side.max(128);
    let resized = if dynamic_image.width().max(dynamic_image.height()) > limit {
        dynamic_image.resize(limit, limit, FilterType::Triangle)
    } else {
        dynamic_image.clone()
    };
    let (vlm_width, vlm_height) = (resized.width() as usize, resized.height() as usize);
    let jpeg_bytes = encode_jpeg_bytes(&resized)?;
    let data_url = format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes)
    );
    Ok((data_url, vlm_width, vlm_height))
}

/// Longest side of the image labels are detected and cropped from: large enough for the
/// VLM to read small map labels, independent of the CV working resolution.
pub const LABEL_IMAGE_MAX_SIDE: u32 = 2048;

/// Longest side of a whole-map image sent to the VLM (`VLM_MAX_IMAGE_SIDE` changes it): the size
/// a scan's work image already has, so a POI refresh of a large stored photo sends no more.
pub const DEFAULT_VLM_IMAGE_MAX_SIDE: u32 = 1280;
/// JPEG quality of whole-map VLM images: the `image` crate's default, which these images were
/// always sent at.
pub const VLM_JPEG_QUALITY: u8 = 75;
/// Context kept around the map artwork when the VLM image is cropped to it (of the longer side).
const VLM_CROP_MARGIN_FRACTION: f64 = 0.02;
/// Crop only when it removes at least this share of the image.
const VLM_CROP_MIN_SAVING: f64 = 0.1;

/// The whole-map image as sent to the VLM: cropped to the map artwork (title banner, facility
/// table, board and margins left out) and scaled down to [`DEFAULT_VLM_IMAGE_MAX_SIDE`].
/// Coordinates the VLM gives in this image go back to the full image with [`VlmImageView::uncrop_plan`].
#[derive(Clone, Debug)]
pub struct VlmImageView {
    pub data_url: String,
    pub width: usize,
    pub height: usize,
    /// The crop in `[0, 1]` UV of the full image: `[u_min, v_min, u_max, v_max]`.
    pub crop_uv: [f64; 4],
    /// Size of the JPEG sent, in bytes.
    pub jpeg_bytes: usize,
}

impl VlmImageView {
    /// A point in `[0, 1]` UV of the sent image → UV of the full image.
    pub fn to_full_uv(&self, [u, v]: [f64; 2]) -> [f64; 2] {
        let [u_min, v_min, u_max, v_max] = self.crop_uv;
        [u_min + u * (u_max - u_min), v_min + v * (v_max - v_min)]
    }

    /// Move a plan the VLM gave for this image (POIs, you-are-here, map frame) to the full image.
    pub fn uncrop_plan(&self, plan: &mut VlmPlan) {
        for poi in &mut plan.pois {
            [poi.x, poi.y] = self.to_full_uv([poi.x, poi.y]);
        }
        plan.you_are_here = plan.you_are_here.map(|point| self.to_full_uv(point));
        plan.map_bbox = plan.map_bbox.map(|[x_min, y_min, x_max, y_max]| {
            let [full_x_min, full_y_min] = self.to_full_uv([x_min, y_min]);
            let [full_x_max, full_y_max] = self.to_full_uv([x_max, y_max]);
            [full_x_min, full_y_min, full_x_max, full_y_max]
        });
    }

    /// True when the image was cropped (not the whole frame).
    pub fn is_cropped(&self) -> bool {
        self.crop_uv != [0.0, 0.0, 1.0, 1.0]
    }
}

/// `VLM_MAX_IMAGE_SIDE` when it is a number of at least 256, else [`DEFAULT_VLM_IMAGE_MAX_SIDE`].
pub fn vlm_image_max_side_from_env() -> u32 {
    std::env::var("VLM_MAX_IMAGE_SIDE")
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|side| *side >= 256)
        .unwrap_or(DEFAULT_VLM_IMAGE_MAX_SIDE)
}

/// Crop `work_image` to the map artwork of `map_region` (when that saves at least 10 % of the
/// image) with a small margin, scale it to `max_side`, and encode it as a JPEG data URL.
pub fn prepare_vlm_image(work_image: &image::RgbImage, map_region: Option<&MapRegion>, max_side: u32) -> Result<VlmImageView, String> {
    let (width, height) = (work_image.width().max(1) as f64, work_image.height().max(1) as f64);
    let mut crop_uv = [0.0, 0.0, 1.0, 1.0];
    if let Some(region) = map_region.filter(|region| region.width > 0 && region.height > 0) {
        let [x_min, y_min, x_max, y_max] = region.label_bounds;
        let (region_width, region_height) = (region.width as f64, region.height as f64);
        let margin_u = VLM_CROP_MARGIN_FRACTION * width.max(height) / width;
        let margin_v = VLM_CROP_MARGIN_FRACTION * width.max(height) / height;
        let candidate = [
            (x_min as f64 / region_width - margin_u).max(0.0),
            (y_min as f64 / region_height - margin_v).max(0.0),
            (x_max as f64 / region_width + margin_u).min(1.0),
            (y_max as f64 / region_height + margin_v).min(1.0),
        ];
        let kept_share = (candidate[2] - candidate[0]) * (candidate[3] - candidate[1]);
        if candidate[2] > candidate[0] && candidate[3] > candidate[1] && kept_share <= 1.0 - VLM_CROP_MIN_SAVING {
            crop_uv = candidate;
        }
    }
    // Whole pixels around the UV box (a hair of tolerance so 0.82 × 1000 stays 820, not 821).
    let floor_pixel = |value: f64| (value + 1e-6).floor().max(0.0) as u32;
    let ceil_pixel = |value: f64| (value - 1e-6).ceil().max(0.0) as u32;
    let crop_x = floor_pixel(crop_uv[0] * width);
    let crop_y = floor_pixel(crop_uv[1] * height);
    let crop_width = ceil_pixel(crop_uv[2] * width).min(work_image.width()).saturating_sub(crop_x).max(1);
    let crop_height = ceil_pixel(crop_uv[3] * height).min(work_image.height()).saturating_sub(crop_y).max(1);
    // The UV box of the pixels actually kept, so coordinates map back exactly.
    let crop_uv = [
        crop_x as f64 / width,
        crop_y as f64 / height,
        (crop_x + crop_width) as f64 / width,
        (crop_y + crop_height) as f64 / height,
    ];
    let cropped = DynamicImage::ImageRgb8(image::imageops::crop_imm(work_image, crop_x, crop_y, crop_width, crop_height).to_image());
    let limit = max_side.max(128);
    let sent = if cropped.width().max(cropped.height()) > limit {
        cropped.resize(limit, limit, FilterType::Triangle)
    } else {
        cropped
    };
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, VLM_JPEG_QUALITY)
        .encode_image(&sent.to_rgb8())
        .map_err(|error| format!("encode VLM image: {error}"))?;
    let jpeg_bytes = jpeg.into_inner();
    Ok(VlmImageView {
        data_url: format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes)),
        width: sent.width() as usize,
        height: sent.height() as usize,
        crop_uv,
        jpeg_bytes: jpeg_bytes.len(),
    })
}

/// Decode image bytes and apply their EXIF orientation, so every stage (calibration
/// pins, VLM, CV) works on the photo upright, as a browser displays it, with the same
/// `(width, height)` and a top-left origin. Re-encoded images carry no orientation tag,
/// so this is applied exactly once.
pub fn decode_oriented_image(image_bytes: &[u8]) -> Result<DynamicImage, String> {
    use image::{ImageDecoder, ImageReader};
    let mut decoder = ImageReader::new(std::io::Cursor::new(image_bytes))
        .with_guessed_format()
        .map_err(|error| format!("decode image bytes: {error}"))?
        .into_decoder()
        .map_err(|error| format!("decode image bytes: {error}"))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded =
        DynamicImage::from_decoder(decoder).map_err(|error| format!("decode image bytes: {error}"))?;
    decoded.apply_orientation(orientation);
    Ok(decoded)
}

/// POIs planned for a map, with the artwork region they were checked against.
pub struct PoiPlanning {
    pub outcome: PlanOutcome,
    pub map_region: Option<MapRegion>,
    pub sanitize_report: Option<PoiSanitizeReport>,
}

/// Plan a map's POIs in `[0, 1]` UV space of the (upright) image.
///
/// - A fixture (`PlanOptions::fixture_plan` / `VLM_FIXTURE_PATH`) is used as is.
/// - On a park signboard (`map_region` finds coloured artwork on a neutral board), the
///   printed labels inside the map are located by CV in `label_source` (≤ 2048 px) and
///   only read by the VLM (`map_labels`), so every POI sits on its label and nothing
///   outside the artwork (title, compass, facility table) is ever read.
/// - Otherwise, or when no label could be read, the whole image goes to the VLM.
///
/// Live answers are sanitized: POIs outside the artwork, on a guessed grid, or repeated
/// at the same place are dropped (`plan::sanitize_plan_pois`).
///
/// `PlanOptions::vlm_stages` decides which VLM requests may be made: label strips and
/// POI prompts only with `pois`, the frame/legend prompt only with `paths`, and none at
/// all when both are off (`PlanSource::VlmDisabled`).
pub async fn plan_map_pois(
    work_image: &image::RgbImage,
    label_source: &DynamicImage,
    options: &PlanOptions,
) -> PoiPlanning {
    let detect_region = options.requested_map_type.as_deref() != Some("ski");
    let work_for_region = work_image.clone();
    let map_region = if detect_region {
        tokio::task::spawn_blocking(move || {
            detect_map_region_rgb(
                work_for_region.as_raw(),
                work_for_region.width() as usize,
                work_for_region.height() as usize,
                &MapRegionParams::default(),
            )
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };

    if let Some(mut fixture_outcome) = resolve_fixture_plan(options) {
        apply_vlm_stages(&mut fixture_outcome.plan, options);
        return PoiPlanning {
            outcome: fixture_outcome,
            map_region,
            sanitize_report: None,
        };
    }

    let stages = options.vlm_stages;
    eprintln!(
        "[vlm] map plan stages: {} (POI requests {}, path requests {})",
        stages.describe(),
        if stages.pois { "on" } else { "skipped" },
        if stages.paths { "on" } else { "skipped" },
    );
    if !stages.any() {
        return PoiPlanning {
            outcome: vlm_disabled_outcome(options),
            map_region,
            sanitize_report: None,
        };
    }
    if plan::vlm_is_off(options) {
        return PoiPlanning {
            outcome: PlanOutcome {
                plan: plan::offline_plan(options),
                status: PlanSource::OfflineCvOnly,
                detail: plan::VLM_OFF_DETAIL.to_string(),
            },
            map_region,
            sanitize_report: None,
        };
    }

    let mut label_failure = None;
    if let Some(region) = map_region.as_ref().filter(|_| stages.pois) {
        let region_for_labels = region.clone();
        let source_for_labels = label_source.clone();
        let prepared = tokio::task::spawn_blocking(move || {
            let longest_side = source_for_labels.width().max(source_for_labels.height());
            let label_image = if longest_side > LABEL_IMAGE_MAX_SIDE {
                source_for_labels.resize(LABEL_IMAGE_MAX_SIDE, LABEL_IMAGE_MAX_SIDE, FilterType::Lanczos3)
            } else {
                source_for_labels
            }
            .to_rgb8();
            let label_area = resample_mask(
                &region_for_labels.label_area,
                region_for_labels.width,
                region_for_labels.height,
                label_image.width() as usize,
                label_image.height() as usize,
            );
            map_labels::prepare_map_labels(&label_image, &label_area, &map_labels::LabelParams::default())
        })
        .await
        .map_err(|error| format!("label detection task failed: {error}"));
        let read = match prepared {
            Ok(prepared) => map_labels::read_prepared_labels(&prepared, options).await,
            Err(error) => Err(error),
        };
        match read {
            Ok(labels) if !labels.pois.is_empty() => {
                let [x_min, y_min, x_max, y_max] = region.label_bounds;
                let (width, height) = (region.width as f64, region.height as f64);
                let you_are_here = labels
                    .pois
                    .iter()
                    .find(|poi| poi.category == "pin" && poi.name.contains("現在"))
                    .map(|poi| [poi.x, poi.y]);
                let mut plan = VlmPlan {
                    map_type: "park".to_string(),
                    map_bbox: Some([x_min as f64 / width, y_min as f64 / height, x_max as f64 / width, y_max as f64 / height]),
                    you_are_here,
                    pois: labels.pois,
                    legend: Vec::new(),
                };
                let read_count = plan.pois.len();
                let report = sanitize_plan_pois(&mut plan, Some(region));
                let mut detail = format!(
                    "VLM read {read_count} of {} map labels in {} strips from {}",
                    labels.boxes_detected,
                    labels.strips_sent,
                    plan::resolve_vlm_url(options.endpoint_override.as_deref())
                );
                if labels.strips_failed > 0 {
                    detail.push_str(&format!(
                        "; {} strips failed ({})",
                        labels.strips_failed,
                        labels.first_error.as_deref().unwrap_or("unknown error")
                    ));
                }
                return PoiPlanning {
                    outcome: PlanOutcome {
                        plan,
                        status: PlanSource::Live,
                        detail: detail + &describe_sanitize_report(&report),
                    },
                    map_region,
                    sanitize_report: Some(report),
                };
            }
            Ok(_) => label_failure = Some("no legible labels".to_string()),
            Err(error) => label_failure = Some(error),
        }
    }

    let vlm_image = match prepare_vlm_image(work_image, map_region.as_ref(), vlm_image_max_side_from_env()) {
        Ok(vlm_image) => vlm_image,
        Err(error) => {
            return PoiPlanning {
                outcome: PlanOutcome {
                    plan: plan::offline_plan(options),
                    status: PlanSource::OfflineCvOnly,
                    detail: error,
                },
                map_region,
                sanitize_report: None,
            };
        }
    };
    let mut outcome = plan_map_with_fallback(&vlm_image.data_url, vlm_image.width as f64, vlm_image.height as f64, options).await;
    if outcome.status == PlanSource::Live {
        vlm_image.uncrop_plan(&mut outcome.plan);
        outcome.detail.push_str(&format!(
            "; sent {}×{} px ({} KB){}",
            vlm_image.width,
            vlm_image.height,
            vlm_image.jpeg_bytes / 1024,
            if vlm_image.is_cropped() { ", cropped to the map" } else { "" }
        ));
    }
    let mut sanitize_report = None;
    if outcome.status == PlanSource::Live && stages.pois {
        let report = sanitize_plan_pois(&mut outcome.plan, map_region.as_ref());
        outcome.detail.push_str(&describe_sanitize_report(&report));
        sanitize_report = Some(report);
    }
    if let Some(reason) = label_failure {
        outcome.detail.push_str(&format!("; map label reading skipped: {reason}"));
    }
    PoiPlanning {
        outcome,
        map_region,
        sanitize_report,
    }
}

fn describe_sanitize_report(report: &PoiSanitizeReport) -> String {
    if *report == PoiSanitizeReport::default() {
        return String::new();
    }
    format!(
        "; dropped {} outside the map, {} on a guessed grid, {} duplicates",
        report.outside_map, report.grid_pattern, report.duplicates
    )
}

/// Nearest-neighbour resample of a row-major mask to another size of the same image.
fn resample_mask(mask: &[bool], width: usize, height: usize, target_width: usize, target_height: usize) -> Vec<bool> {
    let mut resampled = vec![false; target_width * target_height];
    for target_y in 0..target_height {
        let source_y = ((target_y as f64 + 0.5) * height as f64 / target_height as f64) as usize;
        for target_x in 0..target_width {
            let source_x = ((target_x as f64 + 0.5) * width as f64 / target_width as f64) as usize;
            resampled[target_y * target_width + target_x] =
                mask[source_y.min(height - 1) * width + source_x.min(width - 1)];
        }
    }
    resampled
}

/// Run the full unified TrailGraph pipeline on an uploaded image:
/// decode -> optional resize -> VLM plan (or fixture/offline fallback) ->
/// classical evidence -> trace -> style -> geodesic solve -> GPS calibration ->
/// POI edge-splitting merge.
pub async fn process_map_image(request: ProcessMapRequest) -> Result<ProcessedMap, String> {
    let decoded_image = decode_oriented_image(&request.image_bytes)?;
    let (original_width, original_height) = (decoded_image.width(), decoded_image.height());
    let max_side_limit = request.max_processing_side.max(128);
    let longest_side = original_width.max(original_height);
    let work_image = if longest_side > max_side_limit {
        decoded_image.resize(max_side_limit, max_side_limit, FilterType::Triangle)
    } else {
        decoded_image.clone()
    };
    let rgb_image = work_image.to_rgb8();
    let (work_width, work_height) = (rgb_image.width() as usize, rgb_image.height() as usize);

    // Map client anchor coordinates into working-image pixel coordinates.
    let ref_width = request
        .client_image_width
        .filter(|value| value.is_finite() && *value > 1.0)
        .unwrap_or(original_width as f64);
    let ref_height = request
        .client_image_height
        .filter(|value| value.is_finite() && *value > 1.0)
        .unwrap_or(original_height as f64);
    let scale_x = work_width as f64 / ref_width;
    let scale_y = work_height as f64 / ref_height;

    let work_jpeg_bytes = encode_jpeg_bytes(&work_image)?;

    let plan_options = PlanOptions {
        endpoint_override: request.vlm_url_override.clone(),
        model_override: request.vlm_model_override.clone(),
        api_key: request.api_key.clone(),
        fixture_plan: request.fixture_plan.clone(),
        requested_map_type: request.requested_map_type.clone(),
        timeout_seconds: Some(crate::plan::DEFAULT_VLM_TIMEOUT_SECONDS),
        vlm_stages: request.vlm_stages,
        reply_cache_dir: request.vlm_reply_cache_dir.clone(),
        skip_cached_replies: false,
    };
    let poi_planning = plan_map_pois(&rgb_image, &decoded_image, &plan_options).await;
    let mut plan_outcome = poi_planning.outcome;

    let requested_mode = plan_outcome
        .plan
        .resolved_extraction_mode(request.requested_map_type.as_deref());

    let anchor1_work_px = request
        .anchor1_px
        .map(|[px, py]| [px * scale_x, py * scale_y])
        .or_else(|| {
            plan_outcome
                .plan
                .you_are_here
                .map(|[nx, ny]| [nx * work_width as f64, ny * work_height as f64])
        })
        .unwrap_or([0.25 * work_width as f64, 0.5 * work_height as f64]);
    let anchor1_gps = (request.anchor1_gps[0], request.anchor1_gps[1]);

    let (anchor2_work_px, anchor2_gps) = match (
        request.anchor2_px,
        request.anchor2_gps,
        request
            .scale_m_per_px
            .filter(|meters| meters.is_finite() && *meters > 0.0),
    ) {
        (Some([px, py]), Some(gps), _) => ([px * scale_x, py * scale_y], (gps[0], gps[1])),
        (None, Some(gps), _) => ([0.75 * work_width as f64, 0.5 * work_height as f64], (gps[0], gps[1])),
        (_, _, Some(meters_per_pixel)) => {
            let adjusted_mpp = meters_per_pixel / scale_x.max(1e-6);
            let delta_x = 100.0;
            let delta_lon = delta_x * adjusted_mpp
                / (111_320.0 * anchor1_gps.0.to_radians().cos().max(1e-4));
            (
                [anchor1_work_px[0] + delta_x, anchor1_work_px[1]],
                (anchor1_gps.0, anchor1_gps.1 + delta_lon),
            )
        }
        _ => {
            return Err("needs_pin2: provide anchor2_px + anchor2_gps or scale_m_per_px".to_string());
        }
    };

    let transform = pixel_to_gps(
        (anchor1_work_px[0], anchor1_work_px[1]),
        anchor1_gps,
        (anchor2_work_px[0], anchor2_work_px[1]),
        anchor2_gps,
    )?;

    // Three or more pins: rectify the (oblique) map instead of using the two-pin similarity.
    let rectification = if request.extra_anchors.is_empty() {
        None
    } else {
        let (Some(_), Some(_)) = (request.anchor1_px, request.anchor2_px.zip(request.anchor2_gps)) else {
            return Err("extra pins need both anchors placed on the photo with their GPS positions".to_string());
        };
        let mut control_points = vec![
            rectify::ControlPoint { pixel: anchor1_work_px, gps: [anchor1_gps.0, anchor1_gps.1] },
            rectify::ControlPoint { pixel: anchor2_work_px, gps: [anchor2_gps.0, anchor2_gps.1] },
        ];
        control_points.extend(request.extra_anchors.iter().map(|pin| rectify::ControlPoint {
            pixel: [pin.pixel[0] * scale_x, pin.pixel[1] * scale_y],
            gps: pin.gps,
        }));
        let output_side = ((work_width.max(work_height) as f64 * 1.5).round() as usize).clamp(RECTIFIED_MIN_SIDE, RECTIFIED_MAX_SIDE);
        let fitted = rectify::Rectification::fit(&control_points, work_width, work_height, output_side)
            .map_err(|error| format!("rectification: {error}"))?;
        eprintln!(
            "[rectify] {} pins: {} model, base RMS {:.1} px, {}x{} at {:.2} m/px",
            fitted.summary.control_points,
            fitted.summary.model,
            fitted.summary.base_rms_px,
            fitted.width,
            fitted.height,
            fitted.meters_per_pixel
        );
        Some(fitted)
    };
    let rectified_image = rectification.as_ref().map(|rectification| rectification.render(&decoded_image.to_rgb8()));
    let original_image = match rectification.as_ref() {
        Some(rectification) => {
            let original_side = decoded_image.width().max(decoded_image.height());
            let original = if original_side > ORIGINAL_IMAGE_MAX_SIDE {
                decoded_image.resize(ORIGINAL_IMAGE_MAX_SIDE, ORIGINAL_IMAGE_MAX_SIDE, FilterType::Triangle)
            } else {
                decoded_image.clone()
            };
            Some(OriginalImage {
                jpeg_bytes: encode_jpeg_bytes(&original)?,
                width: work_width,
                height: work_height,
                model: rectification.to_model(),
            })
        }
        None => None,
    };
    drop(decoded_image);

    // Run classical evidence + trace + style + solve on a blocking worker thread.
    let map_bbox = plan_outcome.plan.map_bbox;
    let plan_legend = plan_outcome.plan.to_style_legend();
    let solved_and_mode = tokio::task::spawn_blocking(move || {
        let rgb_image = rgb_image;
        let mut outside = vec![false; work_width * work_height];
        if let Some([xmin, ymin, xmax, ymax]) = map_bbox {
            let bx0 = (xmin * work_width as f64).floor().max(0.0) as usize;
            let by0 = (ymin * work_height as f64).floor().max(0.0) as usize;
            let bx1 = (xmax * work_width as f64).ceil().min(work_width as f64) as usize;
            let by1 = (ymax * work_height as f64).ceil().min(work_height as f64) as usize;
            for y in 0..work_height {
                for x in 0..work_width {
                    if x < bx0 + 3 || x + 3 >= bx1 || y < by0 + 3 || y + 3 >= by1 {
                        outside[y * work_width + x] = true;
                    }
                }
            }
        }

        let evidence_params = EvidenceParams {
            mode: requested_mode,
            ..Default::default()
        };
        let evidence = classical::compute(
            rgb_image.as_raw(),
            work_width,
            work_height,
            &outside,
            &evidence_params,
        );
        let traced = trace_evidence(&evidence, &TraceParams::for_work_image(work_width, work_height));
        let active_legend = plan_legend.or_else(|| {
            (evidence.resolved_mode == ExtractionMode::Ski).then(Legend::ski_convention)
        });
        let styles = style::classify(&traced, &evidence, active_legend.as_ref());
        let solved: SolvedGraph = solve(&traced, &styles, &evidence, &SolveParams::for_evidence(&evidence));
        let (ski_badges, ski_icons, ski_label_mask) = evidence
            .ski_runs
            .map(|runs| (runs.badges, runs.icons, runs.label_mask))
            .unwrap_or_default();
        (solved, evidence.resolved_mode, ski_badges, ski_icons, ski_label_mask, rgb_image)
    })
    .await
    .map_err(|error| format!("CV pipeline task failed: {error}"))?;

    let (solved, resolved_mode, ski_badges, ski_icons, ski_label_mask, rgb_image) = solved_and_mode;
    if !ski_icons.is_empty() {
        add_ski_icon_pois(&mut plan_outcome, &ski_icons, &ski_label_mask, &rgb_image, &plan_options).await;
    }
    if !ski_badges.is_empty() {
        add_ski_badge_pois(&mut plan_outcome, &ski_badges, &rgb_image, &plan_options).await;
    }
    drop(rgb_image);

    // A rectified map is stored, drawn and routed in its north-up rectified pixels.
    let (solved, transform, stored_width, stored_height, work_image_bytes, work_image_extension) =
        match (rectification.as_ref(), rectified_image) {
            (Some(rectification), Some(rectified_image)) => {
                let rectified = rectify::rectify_extraction(&solved, &mut plan_outcome.plan, resolved_mode, rectification);
                plan_outcome.detail.push_str(&format!(
                    "; rectified from {} pins ({}, {:.2} m/px)",
                    rectification.summary.control_points, rectification.summary.model, rectification.meters_per_pixel
                ));
                if rectified.dropped_edges > 0 || rectified.dropped_pois > 0 {
                    plan_outcome.detail.push_str(&format!(
                        ", {} paths and {} POIs outside the pinned area left out",
                        rectified.dropped_edges, rectified.dropped_pois
                    ));
                }
                (
                    rectified.solved,
                    rectification.transform(),
                    rectification.width,
                    rectification.height,
                    encode_png_bytes(&rectified_image)?,
                    "png".to_string(),
                )
            }
            _ => (solved, transform, work_width, work_height, work_jpeg_bytes, "jpg".to_string()),
        };
    let bounds = transform.image_bounds(stored_width as f64, stored_height as f64);
    let mut merge_params = MergeParams::for_image_dimensions(stored_width, stored_height);
    merge_params.orient_lifts_by_image_y = rectification.is_none();
    if let Some(custom_snap) = request.snap_threshold_px.filter(|val| *val > 0.0) {
        merge_params.snap_threshold_px = custom_snap;
    }

    let merged = merge_graph(
        &request.map_id,
        &solved,
        &plan_outcome.plan,
        &transform,
        resolved_mode,
        request.goal.as_deref(),
        &merge_params,
    );

    let resolved_map_type = match resolved_mode {
        ExtractionMode::Ski => "ski",
        ExtractionMode::Town => "town",
        ExtractionMode::Station => "station",
        ExtractionMode::General | ExtractionMode::Auto => {
            if plan_outcome.plan.map_type.is_empty() {
                "general"
            } else {
                plan_outcome.plan.map_type.as_str()
            }
        }
    }
    .to_string();

    Ok(ProcessedMap {
        map_id: request.map_id,
        name: request.name,
        map_type: resolved_map_type,
        work_width: stored_width,
        work_height: stored_height,
        bounds,
        transform,
        plan_outcome,
        merged,
        bridges_added: solved.bridges_added,
        bridged_length_px: solved.bridged_length_px,
        component_count: solved.component_count,
        work_image_bytes,
        work_image_extension,
        rectification: rectification.map(|rectification| rectification.summary),
        original_image,
    })
}

/// Whole-image VLM POIs on a ski map with at least this many pictograms must sit near a
/// pictogram or a printed label: small VLMs invent places on panorama paintings.
const ICON_MAP_MIN_ICONS: usize = 3;

/// Facility POIs for the ski map's pictograms (WC, restaurant, first aid, parking, …), named
/// by the VLM through label strips. Whole-image VLM POIs on a pictogram are replaced by it, and
/// on a map with `ICON_MAP_MIN_ICONS` pictograms those far (2.5 % of the side) from any
/// pictogram or printed label are dropped. Without a live VLM no pictogram POI is added (an
/// unnamed symbol is no place).
async fn add_ski_icon_pois(
    plan_outcome: &mut PlanOutcome,
    icons: &[ski_runs::SkiIcon],
    label_mask: &[bool],
    work_image: &image::RgbImage,
    plan_options: &PlanOptions,
) {
    let (width, height) = (work_image.width() as usize, work_image.height() as usize);
    let can_read = plan_outcome.status == PlanSource::Live && plan_options.vlm_stages.pois;
    if !can_read {
        plan_outcome
            .detail
            .push_str(&format!("; {} map pictograms found, not named without the VLM", icons.len()));
        return;
    }
    let boxes: Vec<map_labels::LabelBox> = icons.iter().map(ski_runs::SkiIcon::label_box).collect();
    let readings = match map_labels::read_pictograms(work_image, &boxes, plan_options).await {
        Ok(readings) => readings,
        Err(error) => {
            plan_outcome.detail.push_str(&format!("; map pictograms not read: {error}"));
            return;
        }
    };
    let pois = ski_runs::icon_pois(icons, &readings, width, height);
    let longer_side = width.max(height) as f32;
    let near_label_radius = (longer_side * 0.025) as i64;
    let uv_pois = plan::normalize_poi_coords_to_uv(&plan_outcome.plan.pois, width as f64, height as f64);
    let before = uv_pois.len();
    let kept: Vec<VlmPoi> = uv_pois
        .into_iter()
        .filter(|poi| {
            let (x, y) = ((poi.x * width as f64) as f32, (poi.y * height as f64) as f32);
            let on_icon = icons.iter().any(|icon| {
                let [center_x, center_y] = icon.center();
                (x - center_x).hypot(y - center_y) <= span_of_icon(icon) * 1.2
            });
            if on_icon {
                return false;
            }
            if icons.len() < ICON_MAP_MIN_ICONS {
                return true;
            }
            let near_icon = icons.iter().any(|icon| {
                let [center_x, center_y] = icon.center();
                (x - center_x).hypot(y - center_y) <= longer_side * 0.025
            });
            let (pixel_x, pixel_y) = (x as i64, y as i64);
            let near_label = (-near_label_radius..=near_label_radius).step_by(2).any(|offset_y| {
                (-near_label_radius..=near_label_radius).step_by(2).any(|offset_x| {
                    let (sample_x, sample_y) = (pixel_x + offset_x, pixel_y + offset_y);
                    sample_x >= 0
                        && sample_y >= 0
                        && (sample_x as usize) < width
                        && (sample_y as usize) < height
                        && label_mask[sample_y as usize * width + sample_x as usize]
                })
            });
            near_icon || near_label
        })
        .collect();
    let dropped = before - kept.len();
    plan_outcome.plan.pois = kept;
    plan_outcome.detail.push_str(&format!(
        "; named {} of {} map pictograms{}",
        pois.len(),
        icons.len(),
        if dropped > 0 { format!(", {dropped} VLM POIs on or away from them dropped") } else { String::new() }
    ));
    plan_outcome.plan.pois.extend(pois);
}

fn span_of_icon(icon: &ski_runs::SkiIcon) -> f32 {
    (icon.bounds[2] - icon.bounds[0]).max(icon.bounds[3] - icon.bounds[1]) as f32
}

/// Add a POI for every ski badge (course numbers and lift stations), replacing whole-image
/// VLM POIs at the same place. Badge texts are read through label strips when the VLM
/// answered the planning request; otherwise the POIs are named by level.
async fn add_ski_badge_pois(
    plan_outcome: &mut PlanOutcome,
    badges: &[ski_runs::SkiBadge],
    work_image: &image::RgbImage,
    plan_options: &PlanOptions,
) {
    let (width, height) = (work_image.width() as usize, work_image.height() as usize);
    let can_read = plan_outcome.status == PlanSource::Live && plan_options.vlm_stages.pois;
    let readings = if can_read {
        let boxes: Vec<map_labels::LabelBox> = badges.iter().map(ski_runs::SkiBadge::label_box).collect();
        match map_labels::read_ski_badges(work_image, &boxes, plan_options).await {
            Ok(readings) => {
                let read_count = readings.iter().filter(|reading| reading.is_some()).count();
                plan_outcome.detail.push_str(&format!("; read {read_count} of {} ski badges", badges.len()));
                readings
            }
            Err(error) => {
                plan_outcome.detail.push_str(&format!("; ski badges not read: {error}"));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    ski_runs::drop_pois_on_badges(&mut plan_outcome.plan.pois, badges, &readings, width, height);
    let course_count = badges.iter().filter(|badge| matches!(badge.kind, ski_runs::SkiBadgeKind::Course(_))).count();
    plan_outcome.plan.pois.extend(ski_runs::badge_pois(badges, &readings, width, height));
    plan_outcome.detail.push_str(&format!(
        "; {course_count} ski course badges and {} lift stations",
        badges.len() - course_count
    ));
}

/// Re-run the CV path pipeline (evidence -> trace -> style -> solve -> merge) on a saved
/// map's stored work image with its stored calibration, without calling the VLM: the plan
/// is empty, so the merged graph holds only the path network. Callers persist it and then
/// re-create the map's existing POIs on it (`graph::restore_and_snap_map_pois`).
pub async fn reextract_map_network(
    map_record: &graph::MapRecord,
    image_bytes: Vec<u8>,
) -> Result<ProcessedMap, String> {
    let width = map_record.image_width.max(1) as f64;
    let height = map_record.image_height.max(1) as f64;
    let top_left_gps = map_record.transform.apply((0.0, 0.0));
    let bottom_right_gps = map_record.transform.apply((width, height));
    let empty_plan = VlmPlan {
        map_type: map_record.map_type.clone(),
        ..Default::default()
    };
    process_map_image(ProcessMapRequest {
        map_id: map_record.id.clone(),
        name: map_record.name.clone(),
        image_bytes,
        anchor1_px: Some([0.0, 0.0]),
        anchor1_gps: [top_left_gps.0, top_left_gps.1],
        anchor2_px: Some([width, height]),
        anchor2_gps: Some([bottom_right_gps.0, bottom_right_gps.1]),
        scale_m_per_px: None,
        requested_map_type: Some(map_record.map_type.clone()),
        goal: None,
        api_key: None,
        vlm_url_override: None,
        vlm_model_override: None,
        vlm_reply_cache_dir: None,
        fixture_plan: Some(empty_plan),
        snap_threshold_px: None,
        client_image_width: Some(width),
        client_image_height: Some(height),
        max_processing_side: (map_record.image_width.max(map_record.image_height) as u32).max(128),
        // The empty fixture plan stands in for the VLM, so no request is made; ALL keeps
        // its stored map type steering the extractor.
        vlm_stages: VlmStages::ALL,
        // A rectified map's stored image is already north-up under its stored transform.
        extra_anchors: Vec::new(),
    })
    .await
}

/// Encode an image file as a base64 JPEG resized to `max_dim` on its longest side,
/// returning `(base64_jpeg, original_width, original_height)`.
pub fn encode_vlm_image<P: AsRef<std::path::Path>>(
    path: P,
    max_dim: u32,
) -> Result<(String, u32, u32), String> {
    let file_bytes = std::fs::read(&path).map_err(|error| format!("open image: {error}"))?;
    let loaded_image = decode_oriented_image(&file_bytes)?;
    let (orig_width, orig_height) = (loaded_image.width(), loaded_image.height());
    let resized = if orig_width.max(orig_height) > max_dim {
        loaded_image.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        loaded_image
    };
    let bytes = encode_jpeg_bytes(&resized)?;
    let encoded_base64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok((encoded_base64, orig_width, orig_height))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranspositionResult {
    pub extraction: graph::Extraction,
    pub nodes: Vec<GeoNode>,
    pub cypher: Vec<String>,
}

/// Legacy compatibility helper: extract traversable graph from a map image file,
/// project to GPS, and emit Cypher statements.
pub async fn transpose_map_from_file<P: AsRef<std::path::Path>>(
    path: P,
    anchor1_px: [f64; 2],
    anchor1_gps: [f64; 2],
    anchor2_px: [f64; 2],
    anchor2_gps: [f64; 2],
    goal: Option<String>,
) -> Result<TranspositionResult, String> {
    let path_ref = path.as_ref();
    let (image_base64, orig_width, orig_height) =
        if path_ref.extension().is_some_and(|ext| ext == "svg") {
            let raw = std::fs::read(path_ref).map_err(|error| format!("read svg: {error}"))?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(raw);
            (format!("data:image/svg+xml;base64,{encoded}"), 1000, 1000)
        } else {
            encode_vlm_image(path_ref, 896)?
        };

    let scan_request = vlm::ScanRequest {
        image_base64,
        anchor1_px: Some(anchor1_px),
        anchor1_gps,
        anchor2_px: Some(anchor2_px),
        anchor2_gps: Some(anchor2_gps),
        scale_m_per_px: None,
        goal,
        api_key: None,
        img_w: Some(orig_width as f64),
        img_h: Some(orig_height as f64),
        sample: None,
    };

    let extraction = vlm::call_vlm(&scan_request, orig_width as f64, orig_height as f64).await?;
    let transform = pixel_to_gps(
        (anchor1_px[0], anchor1_px[1]),
        (anchor1_gps[0], anchor1_gps[1]),
        (anchor2_px[0], anchor2_px[1]),
        (anchor2_gps[0], anchor2_gps[1]),
    )?;

    let mut nodes = Vec::new();
    let mut cypher = Vec::new();

    for landmark in &extraction.landmarks {
        let (latitude, longitude) = transform.apply((landmark.x, landmark.y));
        let landmark_name = landmark.name.clone().unwrap_or_else(|| landmark.id.clone());
        let landmark_kind = landmark.kind.as_deref().unwrap_or("waypoint");
        nodes.push(GeoNode {
            id: landmark.id.clone(),
            name: landmark_name.clone(),
            kind: landmark_kind.to_string(),
            lat: latitude,
            lon: longitude,
        });
        let escaped_name = landmark_name.replace('\'', "\\'");
        cypher.push(format!(
            "MERGE (n:Landmark {{id: '{}'}}) SET n.name = '{}', n.type = '{}', n.lat = {:.7}, n.lon = {:.7};",
            landmark.id, escaped_name, landmark_kind, latitude, longitude
        ));
    }

    for junction in &extraction.junctions {
        let (latitude, longitude) = transform.apply((junction.x, junction.y));
        nodes.push(GeoNode {
            id: junction.id.clone(),
            name: junction.id.clone(),
            kind: "junction".into(),
            lat: latitude,
            lon: longitude,
        });
        cypher.push(format!(
            "MERGE (j:Junction {{id: '{}'}}) SET j.lat = {:.7}, j.lon = {:.7};",
            junction.id, latitude, longitude
        ));
    }

    for path_segment in &extraction.paths {
        let gps_waypoints: Vec<f64> = path_segment
            .points
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .flat_map(|&[pixel_x, pixel_y]| {
                let (latitude, longitude) = transform.apply((pixel_x, pixel_y));
                [latitude, longitude]
            })
            .collect();
        let points_json = serde_json::to_string(&gps_waypoints).unwrap_or_else(|_| "[]".into());
        let kind = path_segment.kind.as_deref().unwrap_or("path");
        let difficulty = path_segment.difficulty.as_deref().unwrap_or("easy");
        let step_free = path_segment.step_free.unwrap_or(true);
        cypher.push(format!(
            "MATCH (a {{id: '{}'}}), (b {{id: '{}'}}) MERGE (a)-[r:PATH {{kind: '{}'}}]->(b) SET r.difficulty = '{}', r.step_free = {}, r.mid = {};",
            path_segment.from, path_segment.to, kind, difficulty, step_free, points_json
        ));
    }

    Ok(TranspositionResult {
        extraction,
        nodes,
        cypher,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region_with_label_bounds(width: usize, height: usize, label_bounds: [usize; 4]) -> MapRegion {
        MapRegion {
            width,
            height,
            artwork: vec![false; width * height],
            label_area: vec![false; width * height],
            label_bounds,
            fill_lab: [80.0, -20.0, 10.0],
            fill_chroma_threshold: 12.0,
        }
    }

    #[test]
    fn vlm_image_is_cropped_to_the_map_and_answers_map_back() {
        let work_image = image::RgbImage::from_pixel(1000, 500, image::Rgb([200, 210, 190]));
        let region = region_with_label_bounds(1000, 500, [200, 100, 800, 400]);
        let view = prepare_vlm_image(&work_image, Some(&region), 1280).expect("encode");
        // 2 % of the longer side as margin: 20 px on each side.
        assert_eq!(view.crop_uv, [0.18, 0.16, 0.82, 0.84]);
        assert_eq!((view.width, view.height), (640, 340));
        assert!(view.is_cropped());
        assert!(view.data_url.starts_with("data:image/jpeg;base64,"));

        let mut plan = VlmPlan {
            map_bbox: Some([0.0, 0.0, 1.0, 1.0]),
            you_are_here: Some([0.5, 0.5]),
            pois: vec![VlmPoi {
                id: "p1".into(),
                name: "Gate".into(),
                name_en: None,
                category: "landmark".into(),
                x: 0.25,
                y: 1.0,
            }],
            ..Default::default()
        };
        view.uncrop_plan(&mut plan);
        let close = |left: [f64; 2], right: [f64; 2]| (left[0] - right[0]).abs() < 1e-9 && (left[1] - right[1]).abs() < 1e-9;
        assert!(close([plan.pois[0].x, plan.pois[0].y], [0.34, 0.84]));
        assert!(close(plan.you_are_here.unwrap(), [0.5, 0.5]));
        let bbox = plan.map_bbox.unwrap();
        assert!(close([bbox[0], bbox[1]], [0.18, 0.16]) && close([bbox[2], bbox[3]], [0.82, 0.84]));
    }

    #[test]
    fn vlm_image_keeps_the_frame_when_cropping_saves_little_and_shrinks_large_images() {
        let work_image = image::RgbImage::from_pixel(2000, 1000, image::Rgb([200, 210, 190]));
        let almost_everything = region_with_label_bounds(2000, 1000, [20, 10, 1990, 995]);
        let view = prepare_vlm_image(&work_image, Some(&almost_everything), 1280).expect("encode");
        assert_eq!(view.crop_uv, [0.0, 0.0, 1.0, 1.0]);
        assert!(!view.is_cropped());
        assert_eq!((view.width, view.height), (1280, 640));
        let no_region = prepare_vlm_image(&work_image, None, 1280).expect("encode");
        assert_eq!((no_region.width, no_region.height), (1280, 640));
    }

    #[test]
    fn pixel_to_gps_inverse_and_bounds_round_trip() {
        let anchor1_px = (185.0, 300.0);
        let anchor1_gps = (35.7195830, 139.9730083);
        let anchor2_px = (1400.0, 265.0);
        let anchor2_gps = (35.7199986, 139.9950461);

        let transform = pixel_to_gps(anchor1_px, anchor1_gps, anchor2_px, anchor2_gps)
            .expect("distinct anchors");
        let recovered_1 = transform.apply(anchor1_px);
        let recovered_2 = transform.apply(anchor2_px);
        assert!(haversine(recovered_1, anchor1_gps) < 0.01);
        assert!(haversine(recovered_2, anchor2_gps) < 0.01);

        let back_pixel = transform.inverse(recovered_2);
        assert!((back_pixel.0 - anchor2_px.0).abs() < 1e-4);
        assert!((back_pixel.1 - anchor2_px.1).abs() < 1e-4);

        let mpp = transform.meters_per_pixel();
        assert!(mpp > 0.5 && mpp < 5.0, "unexpected meters/pixel: {mpp}");

        let bounds = transform.image_bounds(1580.0, 1030.0);
        assert!(bounds.min_lat < bounds.center_lat && bounds.center_lat < bounds.max_lat);
        assert!(bounds.min_lon < bounds.center_lon && bounds.center_lon < bounds.max_lon);
    }
}
