//! TrailGraph core library: Classical CV + VLM map extraction, geodesic
//! connectivity solving, POI edge-splitting merge, pixel-to-GPS transposition,
//! and RelateDB persistence + Axum HTTP server.

pub mod band;
pub mod classical;
pub mod graph;
#[cfg(feature = "https")]
pub mod https;
pub mod map_labels;
pub mod map_region;
pub mod merge;
pub mod park_paths;
pub mod plan;
#[cfg(feature = "server")]
pub mod server;
pub mod ski_runs;
pub mod solve;
pub mod style;
pub mod trace;
pub mod vlm;

pub use graph::{haversine, pixel_to_gps, AffineTransform, GeoBounds};
pub use image;

use base64::Engine;
use classical::{EvidenceParams, ExtractionMode};
use image::{imageops::FilterType, DynamicImage};
use merge::{merge_graph, MergeParams, MergedGraph};
use map_region::{detect_map_region_rgb, MapRegion, MapRegionParams};
use plan::{
    apply_vlm_stages, plan_map_with_fallback, resolve_fixture_plan, sanitize_plan_pois, vlm_disabled_outcome,
    PlanOptions, PlanOutcome, PlanSource, PoiSanitizeReport, VlmPlan,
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
    pub fixture_plan: Option<VlmPlan>,
    pub snap_threshold_px: Option<f64>,
    pub client_image_width: Option<f64>,
    pub client_image_height: Option<f64>,
    pub max_processing_side: u32,
    /// VLM stages the caller allows (`use_vlm_pois` / `use_vlm_paths`).
    pub vlm_stages: VlmStages,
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
    pub work_jpeg_bytes: Vec<u8>,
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

    let image_data_url = match encode_jpeg_bytes(&DynamicImage::ImageRgb8(work_image.clone())) {
        Ok(jpeg_bytes) => format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes)
        ),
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
    let mut outcome = plan_map_with_fallback(
        &image_data_url,
        work_image.width() as f64,
        work_image.height() as f64,
        options,
    )
    .await;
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
        model_override: None,
        api_key: request.api_key.clone(),
        fixture_plan: request.fixture_plan.clone(),
        requested_map_type: request.requested_map_type.clone(),
        timeout_seconds: Some(crate::plan::DEFAULT_VLM_TIMEOUT_SECONDS),
        vlm_stages: request.vlm_stages,
    };
    let poi_planning = plan_map_pois(&rgb_image, &decoded_image, &plan_options).await;
    drop(decoded_image);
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
    let bounds = transform.image_bounds(work_width as f64, work_height as f64);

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
        let ski_badges = evidence.ski_runs.map(|runs| runs.badges).unwrap_or_default();
        (solved, evidence.resolved_mode, ski_badges, rgb_image)
    })
    .await
    .map_err(|error| format!("CV pipeline task failed: {error}"))?;

    let (solved, resolved_mode, ski_badges, rgb_image) = solved_and_mode;
    if !ski_badges.is_empty() {
        add_ski_badge_pois(&mut plan_outcome, &ski_badges, &rgb_image, &plan_options).await;
    }
    drop(rgb_image);
    let mut merge_params = MergeParams::for_image_dimensions(work_width, work_height);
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
        work_width,
        work_height,
        bounds,
        transform,
        plan_outcome,
        merged,
        bridges_added: solved.bridges_added,
        bridged_length_px: solved.bridged_length_px,
        component_count: solved.component_count,
        work_jpeg_bytes,
    })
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
        fixture_plan: Some(empty_plan),
        snap_threshold_px: None,
        client_image_width: Some(width),
        client_image_height: Some(height),
        max_processing_side: (map_record.image_width.max(map_record.image_height) as u32).max(128),
        // The empty fixture plan stands in for the VLM, so no request is made; ALL keeps
        // its stored map type steering the extractor.
        vlm_stages: VlmStages::ALL,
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
