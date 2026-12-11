//! Rectification of oblique maps (ski panoramas, bird's-eye views) from three or more pins.
//!
//! Two calibration pins fix a similarity: one translation, one rotation and one scale, which is
//! right for a map drawn from above. A ski area panorama is painted in perspective over the
//! relief: the far slopes are compressed, the near ones stretched, and ridges bend the drawing
//! further. No similarity, affine map or single homography fits it (on the Togakushi panorama a
//! least-squares homography through 13 lift stations still misses them by 20–60 px).
//!
//! With three or more pins (`ControlPoint`: a work-image pixel and its GPS position), this module
//! fits a backward model from a local metric ground plane to the image:
//!
//! - 3 pins: the affine map through them;
//! - 4 or more: a homography (normalized DLT, least squares), the perspective part, plus a
//!   thin-plate spline through the remaining residuals, so the model passes exactly through every
//!   pin and bends smoothly between them. If the homography puts a pin behind its horizon, an
//!   affine map takes its place under the spline.
//!
//! The ground plane is `east = (lon − lon0) · cos(lat0) · 111 320 m`, `north = (lat − lat0) ·
//! 111 320 m`, the plane `AffineTransform` uses. `Rectification` covers the pins' bounding box
//! grown by `EXTENT_MARGIN_FRACTION` of its larger side, cropped to where the image is seen,
//! sampled north-up at one `meters_per_pixel`. `render` draws the rectified image (transparent
//! where the photo does not reach or where the model folds over), `source_to_rectified` maps an
//! extracted vertex (Newton iterations on the backward model, so vertices and image agree), and
//! `transform` is the exact north-up similarity of the rectified image, which every later stage
//! (merge, storage, overlay, export) uses unchanged.

use crate::classical::ExtractionMode;
use crate::graph::AffineTransform;
use crate::plan::{normalize_poi_coords_to_uv, VlmPlan};
use crate::solve::{SolvedEdge, SolvedGraph};
use crate::trace::{rdp, Node};
use image::{Rgba, RgbaImage, RgbImage};
use serde::{Deserialize, Serialize};

const METERS_PER_DEGREE: f64 = 111_320.0;
/// The models are fitted in kilometres, which keeps the spline kernel and DLT well conditioned.
const PLANE_UNIT_METERS: f64 = 1000.0;
/// The rectified extent is the pins' bounding box grown by this fraction of its larger side on
/// every side: enough for the base station and runs drawn just outside the outermost pins,
/// little enough that the model is not extrapolated far.
pub const EXTENT_MARGIN_FRACTION: f64 = 0.25;
/// Samples per side of the grid that crops the extent to where the image is seen.
const EXTENT_GRID_SAMPLES: usize = 160;
/// A homography point is behind the horizon when its projective weight falls below this
/// fraction of the smallest weight at a pin.
const HORIZON_WEIGHT_FRACTION: f64 = 0.2;
/// Pins whose spread across their main axis is below this fraction of the spread along it are
/// treated as collinear.
const MIN_PIN_SPREAD_RATIO: f64 = 0.02;
/// Newton iterations of `source_to_rectified` stop below this error, in source pixels.
const NEWTON_TOLERANCE_PX: f64 = 0.01;
const NEWTON_MAX_ITERATIONS: usize = 40;

/// One calibration pin: a pixel of the source (work) image and its `[latitude, longitude]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlPoint {
    pub pixel: [f64; 2],
    pub gps: [f64; 2],
}

/// The tangent plane every model is fitted in.
#[derive(Clone, Copy, Debug)]
struct LocalPlane {
    origin_latitude: f64,
    origin_longitude: f64,
    longitude_scale: f64,
}

impl LocalPlane {
    fn around(points: &[ControlPoint]) -> Self {
        let count = points.len().max(1) as f64;
        let origin_latitude = points.iter().map(|point| point.gps[0]).sum::<f64>() / count;
        let origin_longitude = points.iter().map(|point| point.gps[1]).sum::<f64>() / count;
        Self {
            origin_latitude,
            origin_longitude,
            longitude_scale: origin_latitude.to_radians().cos().max(1e-4),
        }
    }

    /// `[latitude, longitude]` → `[east, north]` in metres.
    fn to_plane(&self, gps: [f64; 2]) -> [f64; 2] {
        [
            (gps[1] - self.origin_longitude) * self.longitude_scale * METERS_PER_DEGREE,
            (gps[0] - self.origin_latitude) * METERS_PER_DEGREE,
        ]
    }
}

/// Plane (km) → source pixel: the perspective (or affine) part of the backward model.
#[derive(Clone, Debug)]
enum BaseModel {
    /// Row-major 2×3.
    Affine([f64; 6]),
    /// Row-major 3×3, scaled so the weight is positive at every pin; `min_weight` is a floor
    /// below which a plane point is behind the horizon.
    Homography { matrix: [f64; 9], min_weight: f64 },
}

impl BaseModel {
    fn apply(&self, plane_point: [f64; 2]) -> Option<[f64; 2]> {
        let [east, north] = plane_point;
        match self {
            BaseModel::Affine(matrix) => Some([
                matrix[0] * east + matrix[1] * north + matrix[2],
                matrix[3] * east + matrix[4] * north + matrix[5],
            ]),
            BaseModel::Homography { matrix, min_weight } => {
                let weight = matrix[6] * east + matrix[7] * north + matrix[8];
                if weight < *min_weight {
                    return None;
                }
                Some([
                    (matrix[0] * east + matrix[1] * north + matrix[2]) / weight,
                    (matrix[3] * east + matrix[4] * north + matrix[5]) / weight,
                ])
            }
        }
    }

    /// Source pixel → plane (km), the starting point of the Newton inversion.
    fn invert(&self, pixel: [f64; 2]) -> Option<[f64; 2]> {
        match self {
            BaseModel::Affine(matrix) => {
                let determinant = matrix[0] * matrix[4] - matrix[1] * matrix[3];
                if determinant.abs() < 1e-12 {
                    return None;
                }
                let (offset_x, offset_y) = (pixel[0] - matrix[2], pixel[1] - matrix[5]);
                Some([
                    (matrix[4] * offset_x - matrix[1] * offset_y) / determinant,
                    (-matrix[3] * offset_x + matrix[0] * offset_y) / determinant,
                ])
            }
            BaseModel::Homography { matrix, .. } => {
                let inverse = invert_3x3(matrix)?;
                let weight = inverse[6] * pixel[0] + inverse[7] * pixel[1] + inverse[8];
                if weight.abs() < 1e-12 {
                    return None;
                }
                Some([
                    (inverse[0] * pixel[0] + inverse[1] * pixel[1] + inverse[2]) / weight,
                    (inverse[3] * pixel[0] + inverse[4] * pixel[1] + inverse[5]) / weight,
                ])
            }
        }
    }

    fn describe(&self) -> &'static str {
        match self {
            BaseModel::Affine(_) => "affine",
            BaseModel::Homography { .. } => "homography",
        }
    }
}

/// Thin-plate spline in the plane (km) with a 2-D value (pixel offsets).
#[derive(Clone, Debug)]
struct ThinPlateSpline {
    centers: Vec<[f64; 2]>,
    weights: Vec<[f64; 2]>,
    /// `value = affine[0] + affine[1] · east + affine[2] · north` on top of the kernel sum.
    affine: [[f64; 2]; 3],
}

fn thin_plate_kernel(distance: f64) -> f64 {
    if distance <= 1e-12 {
        0.0
    } else {
        distance * distance * distance.ln()
    }
}

impl ThinPlateSpline {
    /// Interpolating spline (no smoothing) through `values` at `centers`.
    fn fit(centers: &[[f64; 2]], values: &[[f64; 2]]) -> Option<Self> {
        let count = centers.len();
        let size = count + 3;
        let mut system = vec![0.0; size * size];
        for row in 0..count {
            for column in 0..count {
                let distance = (centers[row][0] - centers[column][0]).hypot(centers[row][1] - centers[column][1]);
                system[row * size + column] = thin_plate_kernel(distance);
            }
            let polynomial = [1.0, centers[row][0], centers[row][1]];
            for (term, value) in polynomial.iter().enumerate() {
                system[row * size + count + term] = *value;
                system[(count + term) * size + row] = *value;
            }
        }
        let mut right_hand_sides = vec![[0.0; 2]; size];
        right_hand_sides[..count].copy_from_slice(values);
        let solution = solve_linear_system(system, right_hand_sides, size)?;
        Some(Self {
            centers: centers.to_vec(),
            weights: solution[..count].to_vec(),
            affine: [solution[count], solution[count + 1], solution[count + 2]],
        })
    }

    fn evaluate(&self, point: [f64; 2]) -> [f64; 2] {
        let mut value = [
            self.affine[0][0] + self.affine[1][0] * point[0] + self.affine[2][0] * point[1],
            self.affine[0][1] + self.affine[1][1] * point[0] + self.affine[2][1] * point[1],
        ];
        for (center, weight) in self.centers.iter().zip(&self.weights) {
            let kernel = thin_plate_kernel((point[0] - center[0]).hypot(point[1] - center[1]));
            value[0] += weight[0] * kernel;
            value[1] += weight[1] * kernel;
        }
        value
    }
}

/// Gaussian elimination with partial pivoting for `size` unknowns and two right-hand sides.
fn solve_linear_system(mut matrix: Vec<f64>, mut right_hand_sides: Vec<[f64; 2]>, size: usize) -> Option<Vec<[f64; 2]>> {
    for pivot_index in 0..size {
        let pivot_row = (pivot_index..size)
            .max_by(|&first, &second| matrix[first * size + pivot_index].abs().total_cmp(&matrix[second * size + pivot_index].abs()))?;
        if matrix[pivot_row * size + pivot_index].abs() < 1e-12 {
            return None;
        }
        if pivot_row != pivot_index {
            for column in 0..size {
                matrix.swap(pivot_row * size + column, pivot_index * size + column);
            }
            right_hand_sides.swap(pivot_row, pivot_index);
        }
        let pivot = matrix[pivot_index * size + pivot_index];
        for row in pivot_index + 1..size {
            let factor = matrix[row * size + pivot_index] / pivot;
            if factor == 0.0 {
                continue;
            }
            for column in pivot_index..size {
                matrix[row * size + column] -= factor * matrix[pivot_index * size + column];
            }
            let pivot_values = right_hand_sides[pivot_index];
            right_hand_sides[row][0] -= factor * pivot_values[0];
            right_hand_sides[row][1] -= factor * pivot_values[1];
        }
    }
    let mut solution = vec![[0.0; 2]; size];
    for row in (0..size).rev() {
        let mut value = right_hand_sides[row];
        for column in row + 1..size {
            value[0] -= matrix[row * size + column] * solution[column][0];
            value[1] -= matrix[row * size + column] * solution[column][1];
        }
        let diagonal = matrix[row * size + row];
        solution[row] = [value[0] / diagonal, value[1] / diagonal];
    }
    Some(solution)
}

fn invert_3x3(matrix: &[f64; 9]) -> Option<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = *matrix;
    let cofactor_a = e * i - f * h;
    let cofactor_b = f * g - d * i;
    let cofactor_c = d * h - e * g;
    let determinant = a * cofactor_a + b * cofactor_b + c * cofactor_c;
    if determinant.abs() < 1e-18 {
        return None;
    }
    Some([
        cofactor_a / determinant,
        (c * h - b * i) / determinant,
        (b * f - c * e) / determinant,
        cofactor_b / determinant,
        (a * i - c * g) / determinant,
        (c * d - a * f) / determinant,
        cofactor_c / determinant,
        (b * g - a * h) / determinant,
        (a * e - b * d) / determinant,
    ])
}

/// Eigenvector of the smallest eigenvalue of a symmetric 9×9 matrix (cyclic Jacobi).
fn smallest_eigenvector_9(mut matrix: [[f64; 9]; 9]) -> [f64; 9] {
    let mut vectors = [[0.0; 9]; 9];
    for (index, row) in vectors.iter_mut().enumerate() {
        row[index] = 1.0;
    }
    for _sweep in 0..100 {
        let off_diagonal: f64 = (0..9)
            .flat_map(|row| (0..9).filter(move |&column| column != row).map(move |column| (row, column)))
            .map(|(row, column)| matrix[row][column] * matrix[row][column])
            .sum();
        if off_diagonal < 1e-22 {
            break;
        }
        for first in 0..9 {
            for second in first + 1..9 {
                if matrix[first][second].abs() < 1e-30 {
                    continue;
                }
                let theta = (matrix[second][second] - matrix[first][first]) / (2.0 * matrix[first][second]);
                let tangent = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let tangent = if theta == 0.0 { 1.0 } else { tangent };
                let cosine = 1.0 / (tangent * tangent + 1.0).sqrt();
                let sine = tangent * cosine;
                for index in 0..9 {
                    let (value_first, value_second) = (matrix[index][first], matrix[index][second]);
                    matrix[index][first] = cosine * value_first - sine * value_second;
                    matrix[index][second] = sine * value_first + cosine * value_second;
                }
                for index in 0..9 {
                    let (value_first, value_second) = (matrix[first][index], matrix[second][index]);
                    matrix[first][index] = cosine * value_first - sine * value_second;
                    matrix[second][index] = sine * value_first + cosine * value_second;
                }
                for row in vectors.iter_mut() {
                    let (value_first, value_second) = (row[first], row[second]);
                    row[first] = cosine * value_first - sine * value_second;
                    row[second] = sine * value_first + cosine * value_second;
                }
            }
        }
    }
    let smallest = (0..9).min_by(|&first, &second| matrix[first][first].total_cmp(&matrix[second][second])).unwrap_or(8);
    let mut eigenvector = [0.0; 9];
    for (index, value) in eigenvector.iter_mut().enumerate() {
        *value = vectors[index][smallest];
    }
    eigenvector
}

/// Hartley normalization: centroid to the origin, mean distance √2. Returns the 3×3 matrix and
/// the normalized points.
fn hartley_normalize(points: &[[f64; 2]]) -> ([f64; 9], Vec<[f64; 2]>) {
    let count = points.len().max(1) as f64;
    let mean_x = points.iter().map(|point| point[0]).sum::<f64>() / count;
    let mean_y = points.iter().map(|point| point[1]).sum::<f64>() / count;
    let mean_distance = points.iter().map(|point| (point[0] - mean_x).hypot(point[1] - mean_y)).sum::<f64>() / count;
    let scale = if mean_distance > 1e-12 { std::f64::consts::SQRT_2 / mean_distance } else { 1.0 };
    let matrix = [scale, 0.0, -scale * mean_x, 0.0, scale, -scale * mean_y, 0.0, 0.0, 1.0];
    let normalized = points.iter().map(|point| [scale * (point[0] - mean_x), scale * (point[1] - mean_y)]).collect();
    (matrix, normalized)
}

fn multiply_3x3(left: &[f64; 9], right: &[f64; 9]) -> [f64; 9] {
    let mut product = [0.0; 9];
    for row in 0..3 {
        for column in 0..3 {
            product[row * 3 + column] = (0..3).map(|inner| left[row * 3 + inner] * right[inner * 3 + column]).sum();
        }
    }
    product
}

/// Least-squares homography `source → target` (normalized DLT), or `None` when degenerate.
fn fit_homography(source: &[[f64; 2]], target: &[[f64; 2]]) -> Option<[f64; 9]> {
    let (source_normalization, source_normalized) = hartley_normalize(source);
    let (target_normalization, target_normalized) = hartley_normalize(target);
    let mut normal_matrix = [[0.0; 9]; 9];
    for (from, to) in source_normalized.iter().zip(&target_normalized) {
        let (x, y, u, v) = (from[0], from[1], to[0], to[1]);
        let rows = [
            [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, -u],
            [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, -v],
        ];
        for row in &rows {
            for first in 0..9 {
                for second in 0..9 {
                    normal_matrix[first][second] += row[first] * row[second];
                }
            }
        }
    }
    let normalized_homography = smallest_eigenvector_9(normal_matrix);
    let target_denormalization = invert_3x3(&target_normalization)?;
    let homography = multiply_3x3(&multiply_3x3(&target_denormalization, &normalized_homography), &source_normalization);
    homography.iter().all(|value| value.is_finite()).then_some(homography)
}

/// Least-squares affine map `source → target` (row-major 2×3).
fn fit_affine(source: &[[f64; 2]], target: &[[f64; 2]]) -> Option<[f64; 6]> {
    let mut normal = vec![0.0; 9];
    let mut right_hand_sides = vec![[0.0; 2]; 3];
    for (from, to) in source.iter().zip(target) {
        let terms = [from[0], from[1], 1.0];
        for first in 0..3 {
            for second in 0..3 {
                normal[first * 3 + second] += terms[first] * terms[second];
            }
            right_hand_sides[first][0] += terms[first] * to[0];
            right_hand_sides[first][1] += terms[first] * to[1];
        }
    }
    let solution = solve_linear_system(normal, right_hand_sides, 3)?;
    Some([
        solution[0][0],
        solution[1][0],
        solution[2][0],
        solution[0][1],
        solution[1][1],
        solution[2][1],
    ])
}

/// Spread of points across their main axis relative to along it (0 for collinear points).
fn spread_ratio(points: &[[f64; 2]]) -> f64 {
    let count = points.len().max(1) as f64;
    let mean_x = points.iter().map(|point| point[0]).sum::<f64>() / count;
    let mean_y = points.iter().map(|point| point[1]).sum::<f64>() / count;
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for point in points {
        let (delta_x, delta_y) = (point[0] - mean_x, point[1] - mean_y);
        xx += delta_x * delta_x;
        yy += delta_y * delta_y;
        xy += delta_x * delta_y;
    }
    let trace = xx + yy;
    let discriminant = ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt();
    let (largest, smallest) = ((trace + discriminant) / 2.0, (trace - discriminant) / 2.0);
    if largest <= 1e-18 {
        0.0
    } else {
        (smallest.max(0.0) / largest).sqrt()
    }
}

/// Plane (km) → source pixel: base model plus spline, with the orientation the pins give.
#[derive(Clone, Debug)]
struct BackwardModel {
    base: BaseModel,
    spline: Option<ThinPlateSpline>,
    /// Sign of the Jacobian determinant at the pins' centroid; points where it flips are folds.
    orientation_sign: f64,
}

impl BackwardModel {
    fn apply(&self, plane_point: [f64; 2]) -> Option<[f64; 2]> {
        let base = self.base.apply(plane_point)?;
        Some(match &self.spline {
            Some(spline) => {
                let offset = spline.evaluate(plane_point);
                [base[0] + offset[0], base[1] + offset[1]]
            }
            None => base,
        })
    }

    /// Numerical Jacobian `d pixel / d plane` (pixels per km).
    fn jacobian(&self, plane_point: [f64; 2]) -> Option<[f64; 4]> {
        const STEP_KM: f64 = 1e-4;
        let east_plus = self.apply([plane_point[0] + STEP_KM, plane_point[1]])?;
        let east_minus = self.apply([plane_point[0] - STEP_KM, plane_point[1]])?;
        let north_plus = self.apply([plane_point[0], plane_point[1] + STEP_KM])?;
        let north_minus = self.apply([plane_point[0], plane_point[1] - STEP_KM])?;
        Some([
            (east_plus[0] - east_minus[0]) / (2.0 * STEP_KM),
            (north_plus[0] - north_minus[0]) / (2.0 * STEP_KM),
            (east_plus[1] - east_minus[1]) / (2.0 * STEP_KM),
            (north_plus[1] - north_minus[1]) / (2.0 * STEP_KM),
        ])
    }

    /// The source pixel of a plane point, when it is in front of the horizon and not folded.
    fn apply_unfolded(&self, plane_point: [f64; 2]) -> Option<[f64; 2]> {
        let jacobian = self.jacobian(plane_point)?;
        let determinant = jacobian[0] * jacobian[3] - jacobian[1] * jacobian[2];
        if determinant * self.orientation_sign <= 0.0 {
            return None;
        }
        self.apply(plane_point)
    }
}

/// Pin count, model and fit quality of a rectification, for responses and logs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectificationSummary {
    pub control_points: usize,
    /// `affine`, `homography+spline` or `affine+spline`.
    pub model: String,
    /// RMS distance (source px) between the pins and the base model alone: how far the drawing
    /// is from a single perspective (the spline absorbs it).
    pub base_rms_px: f64,
    pub meters_per_pixel: f64,
    pub width: usize,
    pub height: usize,
}

/// A fitted rectification of one source image (see the module docs).
#[derive(Clone, Debug)]
pub struct Rectification {
    plane: LocalPlane,
    backward: BackwardModel,
    source_width: f64,
    source_height: f64,
    /// West edge and north edge of the rectified image in plane metres.
    east_min: f64,
    north_max: f64,
    pub meters_per_pixel: f64,
    pub width: usize,
    pub height: usize,
    pub summary: RectificationSummary,
    /// The pins the model passes through (source pixels of the work image).
    pub control_points: Vec<ControlPoint>,
}

/// A `Rectification` in a serializable form: stored with the map (`original_model_json`) so the
/// server can map later VLM answers on the original photo the same way as the scan did, and so
/// the client can draw GPS positions on the original photo (`web/js/original-image-projection.js`
/// evaluates `gps → plane → base + spline` exactly as `BackwardModel::apply`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectificationModel {
    /// Size of the original (work) image the model maps into.
    pub source_width: f64,
    pub source_height: f64,
    /// Tangent plane: `east = (lon − origin_longitude) · longitude_scale · meters_per_degree`,
    /// `north = (lat − origin_latitude) · meters_per_degree`, both divided by `plane_unit_meters`.
    pub origin_latitude: f64,
    pub origin_longitude: f64,
    pub longitude_scale: f64,
    pub meters_per_degree: f64,
    pub plane_unit_meters: f64,
    /// `affine` (row-major 2×3) or `homography` (row-major 3×3) from plane km to source pixels.
    pub base_model: String,
    pub base_matrix: Vec<f64>,
    /// Homography weight below which a plane point is behind the horizon (0 for affine).
    pub min_weight: f64,
    /// Thin-plate spline on top of the base model (empty without a spline): pixel offset
    /// `= affine[0] + affine[1] · east + affine[2] · north + Σ weight · r² ln r`.
    pub spline_centers: Vec<[f64; 2]>,
    pub spline_weights: Vec<[f64; 2]>,
    pub spline_affine: Vec<[f64; 2]>,
    pub orientation_sign: f64,
    /// The rectified (stored) image: west and north edges in plane metres, its scale and size.
    pub east_min: f64,
    pub north_max: f64,
    pub meters_per_pixel: f64,
    pub width: usize,
    pub height: usize,
    pub summary: RectificationSummary,
    pub control_points: Vec<ControlPoint>,
}

impl Rectification {
    /// Fit the model through `points` (source pixels of a `source_width` × `source_height`
    /// image) and size the rectified image to `max_output_side` on its longer side.
    pub fn fit(points: &[ControlPoint], source_width: usize, source_height: usize, max_output_side: usize) -> Result<Self, String> {
        if points.len() < 3 {
            return Err(format!("rectification needs at least 3 pins, got {}", points.len()));
        }
        if points.iter().any(|point| !point.pixel.iter().chain(&point.gps).all(|value| value.is_finite())) {
            return Err("a rectification pin has a non-numeric pixel or GPS value".to_string());
        }
        let plane = LocalPlane::around(points);
        let plane_meters: Vec<[f64; 2]> = points.iter().map(|point| plane.to_plane(point.gps)).collect();
        let plane_km: Vec<[f64; 2]> = plane_meters
            .iter()
            .map(|point| [point[0] / PLANE_UNIT_METERS, point[1] / PLANE_UNIT_METERS])
            .collect();
        let pixels: Vec<[f64; 2]> = points.iter().map(|point| point.pixel).collect();
        if spread_ratio(&plane_meters) < MIN_PIN_SPREAD_RATIO || spread_ratio(&pixels) < MIN_PIN_SPREAD_RATIO {
            return Err("the pins lie almost on one line: spread them over the map".to_string());
        }
        for first in 0..points.len() {
            for second in first + 1..points.len() {
                let pixel_gap = (pixels[first][0] - pixels[second][0]).hypot(pixels[first][1] - pixels[second][1]);
                let ground_gap = (plane_meters[first][0] - plane_meters[second][0]).hypot(plane_meters[first][1] - plane_meters[second][1]);
                if pixel_gap < 1.0 || ground_gap < 0.5 {
                    return Err(format!("pins {} and {} are at the same place", first + 1, second + 1));
                }
            }
        }

        let affine = fit_affine(&plane_km, &pixels).ok_or("the pins do not determine an affine map")?;
        let homography = (points.len() >= 4)
            .then(|| fit_homography(&plane_km, &pixels))
            .flatten()
            .and_then(|matrix| {
                let weights: Vec<f64> = plane_km.iter().map(|point| matrix[6] * point[0] + matrix[7] * point[1] + matrix[8]).collect();
                let sign = weights[0].signum();
                if sign == 0.0 || weights.iter().any(|weight| weight.signum() != sign) {
                    return None;
                }
                let matrix = matrix.map(|value| value * sign);
                let smallest_weight = weights.iter().map(|weight| weight * sign).fold(f64::INFINITY, f64::min);
                Some(BaseModel::Homography { matrix, min_weight: smallest_weight * HORIZON_WEIGHT_FRACTION })
            });
        let base = homography.unwrap_or(BaseModel::Affine(affine));
        let base_predictions: Vec<[f64; 2]> = plane_km
            .iter()
            .map(|point| base.apply(*point).ok_or("a pin is behind the fitted horizon"))
            .collect::<Result<_, _>>()?;
        let residuals: Vec<[f64; 2]> = pixels
            .iter()
            .zip(&base_predictions)
            .map(|(pixel, predicted)| [pixel[0] - predicted[0], pixel[1] - predicted[1]])
            .collect();
        let base_rms_px = (residuals.iter().map(|residual| residual[0] * residual[0] + residual[1] * residual[1]).sum::<f64>()
            / residuals.len() as f64)
            .sqrt();
        let spline = if points.len() >= 4 {
            Some(ThinPlateSpline::fit(&plane_km, &residuals).ok_or("the pins do not determine a smooth warp")?)
        } else {
            None
        };
        let model = match (&base, &spline) {
            (_, None) => base.describe().to_string(),
            (base, Some(_)) => format!("{}+spline", base.describe()),
        };

        let mut backward = BackwardModel { base, spline, orientation_sign: 1.0 };
        let count = plane_km.len() as f64;
        let centroid = [
            plane_km.iter().map(|point| point[0]).sum::<f64>() / count,
            plane_km.iter().map(|point| point[1]).sum::<f64>() / count,
        ];
        let jacobian = backward.jacobian(centroid).ok_or("the pins' centre is behind the fitted horizon")?;
        let determinant = jacobian[0] * jacobian[3] - jacobian[1] * jacobian[2];
        if determinant.abs() < 1e-9 {
            return Err("the pins do not determine an invertible map".to_string());
        }
        backward.orientation_sign = determinant.signum();
        for (index, point) in plane_km.iter().enumerate() {
            let pin_jacobian = backward.jacobian(*point).ok_or("a pin is behind the fitted horizon")?;
            let pin_determinant = pin_jacobian[0] * pin_jacobian[3] - pin_jacobian[1] * pin_jacobian[2];
            if pin_determinant * backward.orientation_sign <= 0.0 {
                return Err(format!(
                    "pin {} folds the map over: check that its photo position and GPS position are the same place",
                    index + 1
                ));
            }
        }

        // Extent: the pins' bounding box with a margin, cropped to where the image is seen.
        let east_range = plane_meters.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |range, point| [range[0].min(point[0]), range[1].max(point[0])]);
        let north_range = plane_meters.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |range, point| [range[0].min(point[1]), range[1].max(point[1])]);
        let margin = EXTENT_MARGIN_FRACTION * (east_range[1] - east_range[0]).max(north_range[1] - north_range[0]);
        let grown = [east_range[0] - margin, north_range[0] - margin, east_range[1] + margin, north_range[1] + margin];
        let mut seen = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let cell_east = (grown[2] - grown[0]) / EXTENT_GRID_SAMPLES as f64;
        let cell_north = (grown[3] - grown[1]) / EXTENT_GRID_SAMPLES as f64;
        for row in 0..=EXTENT_GRID_SAMPLES {
            for column in 0..=EXTENT_GRID_SAMPLES {
                let east = grown[0] + column as f64 * cell_east;
                let north = grown[1] + row as f64 * cell_north;
                let Some(pixel) = backward.apply_unfolded([east / PLANE_UNIT_METERS, north / PLANE_UNIT_METERS]) else {
                    continue;
                };
                if pixel[0] < 0.0 || pixel[1] < 0.0 || pixel[0] > source_width as f64 || pixel[1] > source_height as f64 {
                    continue;
                }
                seen = [seen[0].min(east), seen[1].min(north), seen[2].max(east), seen[3].max(north)];
            }
        }
        if !(seen[2] > seen[0] && seen[3] > seen[1]) {
            return Err("the pins place the photo nowhere on the ground".to_string());
        }
        let extent = [
            (seen[0] - cell_east).max(grown[0]),
            (seen[1] - cell_north).max(grown[1]),
            (seen[2] + cell_east).min(grown[2]),
            (seen[3] + cell_north).min(grown[3]),
        ];
        let max_output_side = max_output_side.max(64) as f64;
        let meters_per_pixel = (extent[2] - extent[0]).max(extent[3] - extent[1]) / max_output_side;
        let width = ((extent[2] - extent[0]) / meters_per_pixel).round().max(1.0) as usize;
        let height = ((extent[3] - extent[1]) / meters_per_pixel).round().max(1.0) as usize;
        let summary = RectificationSummary {
            control_points: points.len(),
            model,
            base_rms_px,
            meters_per_pixel,
            width,
            height,
        };
        Ok(Self {
            plane,
            backward,
            source_width: source_width as f64,
            source_height: source_height as f64,
            east_min: extent[0],
            north_max: extent[3],
            meters_per_pixel,
            width,
            height,
            summary,
            control_points: points.to_vec(),
        })
    }

    /// The serializable form of this rectification (see `RectificationModel`).
    pub fn to_model(&self) -> RectificationModel {
        let (base_model, base_matrix, min_weight) = match &self.backward.base {
            BaseModel::Affine(matrix) => ("affine".to_string(), matrix.to_vec(), 0.0),
            BaseModel::Homography { matrix, min_weight } => ("homography".to_string(), matrix.to_vec(), *min_weight),
        };
        let (spline_centers, spline_weights, spline_affine) = match &self.backward.spline {
            Some(spline) => (spline.centers.clone(), spline.weights.clone(), spline.affine.to_vec()),
            None => (Vec::new(), Vec::new(), Vec::new()),
        };
        RectificationModel {
            source_width: self.source_width,
            source_height: self.source_height,
            origin_latitude: self.plane.origin_latitude,
            origin_longitude: self.plane.origin_longitude,
            longitude_scale: self.plane.longitude_scale,
            meters_per_degree: METERS_PER_DEGREE,
            plane_unit_meters: PLANE_UNIT_METERS,
            base_model,
            base_matrix,
            min_weight,
            spline_centers,
            spline_weights,
            spline_affine,
            orientation_sign: self.backward.orientation_sign,
            east_min: self.east_min,
            north_max: self.north_max,
            meters_per_pixel: self.meters_per_pixel,
            width: self.width,
            height: self.height,
            summary: self.summary.clone(),
            control_points: self.control_points.clone(),
        }
    }

    /// Rebuild a rectification from its stored model, exactly as fitted.
    pub fn from_model(model: &RectificationModel) -> Result<Self, String> {
        let finite = |values: &[f64]| values.iter().all(|value| value.is_finite());
        if !finite(&[
            model.source_width,
            model.source_height,
            model.origin_latitude,
            model.origin_longitude,
            model.longitude_scale,
            model.min_weight,
            model.orientation_sign,
            model.east_min,
            model.north_max,
            model.meters_per_pixel,
        ]) || !finite(&model.base_matrix)
            || model.meters_per_pixel <= 0.0
            || model.width == 0
            || model.height == 0
        {
            return Err("stored rectification has non-numeric or empty values".to_string());
        }
        if (model.meters_per_degree - METERS_PER_DEGREE).abs() > 1e-9 || (model.plane_unit_meters - PLANE_UNIT_METERS).abs() > 1e-9 {
            return Err("stored rectification uses a different ground plane".to_string());
        }
        let base = match (model.base_model.as_str(), model.base_matrix.len()) {
            ("affine", 6) => BaseModel::Affine(model.base_matrix.clone().try_into().map_err(|_| "affine matrix")?),
            ("homography", 9) => BaseModel::Homography {
                matrix: model.base_matrix.clone().try_into().map_err(|_| "homography matrix")?,
                min_weight: model.min_weight,
            },
            (other, length) => return Err(format!("stored rectification has an unknown base model '{other}' with {length} values")),
        };
        let spline = if model.spline_centers.is_empty() {
            None
        } else {
            if model.spline_weights.len() != model.spline_centers.len() || model.spline_affine.len() != 3 {
                return Err("stored rectification spline is incomplete".to_string());
            }
            Some(ThinPlateSpline {
                centers: model.spline_centers.clone(),
                weights: model.spline_weights.clone(),
                affine: [model.spline_affine[0], model.spline_affine[1], model.spline_affine[2]],
            })
        };
        Ok(Self {
            plane: LocalPlane {
                origin_latitude: model.origin_latitude,
                origin_longitude: model.origin_longitude,
                longitude_scale: model.longitude_scale,
            },
            backward: BackwardModel { base, spline, orientation_sign: model.orientation_sign },
            source_width: model.source_width,
            source_height: model.source_height,
            east_min: model.east_min,
            north_max: model.north_max,
            meters_per_pixel: model.meters_per_pixel,
            width: model.width,
            height: model.height,
            summary: model.summary.clone(),
            control_points: model.control_points.clone(),
        })
    }

    /// Original-photo pixel of a GPS `[latitude, longitude]` (the inverse georeferencing the
    /// client's Map view uses), `None` beyond the horizon or where the model folds.
    pub fn gps_to_source(&self, gps: [f64; 2]) -> Option<[f64; 2]> {
        let plane_meters = self.plane.to_plane(gps);
        self.backward.apply_unfolded([plane_meters[0] / PLANE_UNIT_METERS, plane_meters[1] / PLANE_UNIT_METERS])
    }

    fn rectified_to_plane_km(&self, rectified: [f64; 2]) -> [f64; 2] {
        [
            (self.east_min + rectified[0] * self.meters_per_pixel) / PLANE_UNIT_METERS,
            (self.north_max - rectified[1] * self.meters_per_pixel) / PLANE_UNIT_METERS,
        ]
    }

    fn plane_km_to_rectified(&self, plane_km: [f64; 2]) -> [f64; 2] {
        [
            (plane_km[0] * PLANE_UNIT_METERS - self.east_min) / self.meters_per_pixel,
            (self.north_max - plane_km[1] * PLANE_UNIT_METERS) / self.meters_per_pixel,
        ]
    }

    /// Source pixel shown at rectified pixel coordinate `rectified` (`None` beyond the horizon
    /// or where the model folds).
    pub fn rectified_to_source(&self, rectified: [f64; 2]) -> Option<[f64; 2]> {
        self.backward.apply_unfolded(self.rectified_to_plane_km(rectified))
    }

    /// True when the original photo shows a GPS `[latitude, longitude]`: in front of the horizon,
    /// unfolded, and inside the photo's `[0, width] × [0, height]`. The north-up rectified image
    /// is a rectangle around what the photo sees; this is the part of it the photo really covers.
    pub fn shows_gps(&self, gps: [f64; 2]) -> bool {
        self.gps_to_source(gps).is_some_and(|source| {
            source.iter().all(|value| value.is_finite())
                && (0.0..=self.source_width).contains(&source[0])
                && (0.0..=self.source_height).contains(&source[1])
        })
    }

    /// Rectified coordinate of a source pixel: the exact inverse of `rectified_to_source`
    /// (Newton iterations from the inverted base model), or `None` when it does not converge
    /// to an unfolded point.
    pub fn source_to_rectified(&self, source: [f64; 2]) -> Option<[f64; 2]> {
        let mut plane_point = self.backward.base.invert(source)?;
        if !plane_point.iter().all(|value| value.is_finite()) {
            return None;
        }
        let error_at = |point: [f64; 2]| -> Option<([f64; 2], f64)> {
            let pixel = self.backward.apply(point)?;
            let error = [pixel[0] - source[0], pixel[1] - source[1]];
            Some((error, error[0].hypot(error[1])))
        };
        let (mut error, mut error_length) = error_at(plane_point)?;
        for _iteration in 0..NEWTON_MAX_ITERATIONS {
            if error_length < NEWTON_TOLERANCE_PX {
                break;
            }
            let jacobian = self.backward.jacobian(plane_point)?;
            let determinant = jacobian[0] * jacobian[3] - jacobian[1] * jacobian[2];
            if determinant.abs() < 1e-12 {
                return None;
            }
            let step = [
                (jacobian[3] * error[0] - jacobian[1] * error[1]) / determinant,
                (-jacobian[2] * error[0] + jacobian[0] * error[1]) / determinant,
            ];
            // Halve the step until the error shrinks (the spline can bend the model sharply).
            let mut step_scale = 1.0;
            loop {
                let candidate = [plane_point[0] - step[0] * step_scale, plane_point[1] - step[1] * step_scale];
                if let Some((candidate_error, candidate_length)) = error_at(candidate) {
                    if candidate_length < error_length {
                        plane_point = candidate;
                        error = candidate_error;
                        error_length = candidate_length;
                        break;
                    }
                }
                step_scale *= 0.5;
                if step_scale < 1e-4 {
                    return None;
                }
            }
        }
        if error_length >= NEWTON_TOLERANCE_PX * 10.0 {
            return None;
        }
        self.backward.apply_unfolded(plane_point)?;
        Some(self.plane_km_to_rectified(plane_point))
    }

    /// True when a rectified coordinate lies inside the rectified image.
    pub fn contains(&self, rectified: [f64; 2]) -> bool {
        rectified[0] >= 0.0 && rectified[1] >= 0.0 && rectified[0] <= self.width as f64 && rectified[1] <= self.height as f64
    }

    /// Map a source pixel to rectified pixel coordinates, keeping it only inside the image.
    pub fn source_to_rectified_inside(&self, source: [f64; 2]) -> Option<[f64; 2]> {
        self.source_to_rectified(source).filter(|rectified| self.contains(*rectified))
    }

    /// Ground-plane length of one source pixel near `source`, in rectified pixels (the local
    /// scale factor, e.g. for line widths).
    pub fn local_scale(&self, source: [f64; 2]) -> Option<f64> {
        let center = self.source_to_rectified(source)?;
        let right = self.source_to_rectified([source[0] + 1.0, source[1]])?;
        let down = self.source_to_rectified([source[0], source[1] + 1.0])?;
        Some(0.5 * ((right[0] - center[0]).hypot(right[1] - center[1]) + (down[0] - center[0]).hypot(down[1] - center[1])))
    }

    /// The rectified image, sampled bilinearly from `source`, which may be a larger version of
    /// the image the pins were set on (`source.width() / source_width` pixels per pin pixel).
    /// Pixels the photo does not reach, beyond the horizon or on a fold are transparent.
    pub fn render(&self, source: &RgbImage) -> RgbaImage {
        let scale_x = source.width() as f64 / self.source_width.max(1.0);
        let scale_y = source.height() as f64 / self.source_height.max(1.0);
        let (source_width, source_height) = (source.width() as i64, source.height() as i64);
        let mut rectified = RgbaImage::new(self.width as u32, self.height as u32);
        for row in 0..self.height {
            for column in 0..self.width {
                let Some(pixel) = self.rectified_to_source([column as f64 + 0.5, row as f64 + 0.5]) else {
                    continue;
                };
                // Pixel centres sit at +0.5 in both images.
                let (sample_x, sample_y) = (pixel[0] * scale_x - 0.5, pixel[1] * scale_y - 0.5);
                if sample_x < -0.5 || sample_y < -0.5 || sample_x > source_width as f64 - 0.5 || sample_y > source_height as f64 - 0.5 {
                    continue;
                }
                let (left, top) = (sample_x.floor(), sample_y.floor());
                let (fraction_x, fraction_y) = (sample_x - left, sample_y - top);
                let fetch = |x: i64, y: i64| source.get_pixel(x.clamp(0, source_width - 1) as u32, y.clamp(0, source_height - 1) as u32).0;
                let (left, top) = (left as i64, top as i64);
                let corners = [fetch(left, top), fetch(left + 1, top), fetch(left, top + 1), fetch(left + 1, top + 1)];
                let mut color = [0u8; 4];
                for channel in 0..3 {
                    let upper = corners[0][channel] as f64 * (1.0 - fraction_x) + corners[1][channel] as f64 * fraction_x;
                    let lower = corners[2][channel] as f64 * (1.0 - fraction_x) + corners[3][channel] as f64 * fraction_x;
                    color[channel] = (upper * (1.0 - fraction_y) + lower * fraction_y).round().clamp(0.0, 255.0) as u8;
                }
                color[3] = 255;
                rectified.put_pixel(column as u32, row as u32, Rgba(color));
            }
        }
        rectified
    }

    /// The exact north-up similarity from rectified pixels to GPS.
    pub fn transform(&self) -> AffineTransform {
        let degrees_per_pixel = self.meters_per_pixel / METERS_PER_DEGREE;
        AffineTransform {
            scale_rotate: (degrees_per_pixel, 0.0),
            translation: (
                self.east_min / METERS_PER_DEGREE + self.plane.origin_longitude * self.plane.longitude_scale,
                self.north_max / METERS_PER_DEGREE + self.plane.origin_latitude,
            ),
            longitude_scale: self.plane.longitude_scale,
        }
    }

    /// Rectified pixel coordinate of a GPS position.
    pub fn gps_to_rectified(&self, gps: [f64; 2]) -> [f64; 2] {
        let plane_meters = self.plane.to_plane(gps);
        self.plane_km_to_rectified([plane_meters[0] / PLANE_UNIT_METERS, plane_meters[1] / PLANE_UNIT_METERS])
    }
}

/// Source segments are sampled this often (source px) before mapping, so a straight segment of
/// the drawing becomes the curve it is on the ground.
const EDGE_SAMPLE_SPACING_PX: f32 = 3.0;
/// Rectified polylines are simplified again with this tolerance (rectified px).
const RECTIFIED_SIMPLIFY_TOLERANCE_PX: f32 = 0.35;

/// The extraction moved into rectified pixels, with what had to be left out.
pub struct RectifiedExtraction {
    pub solved: SolvedGraph,
    /// Edges with a vertex outside the rectified image or beyond the model's horizon.
    pub dropped_edges: usize,
    /// POIs outside the rectified image.
    pub dropped_pois: usize,
}

/// Move a graph solved on the source image, and the plan's POIs (UV of the source image), into
/// the rectified image.
///
/// Lifts are first turned to run from their lower end in the drawing to the upper one, the rule
/// `merge_graph` applies to unrectified maps: in a panorama the bottom station is drawn below the
/// top, while north-up rectification can put it on either side, so merge must not re-orient them
/// (`MergeParams::orient_lifts_by_image_y` off).
pub fn rectify_extraction(
    solved: &SolvedGraph,
    plan: &mut VlmPlan,
    extraction_mode: ExtractionMode,
    rectification: &Rectification,
) -> RectifiedExtraction {
    let mapped_nodes: Vec<Option<[f32; 2]>> = solved
        .nodes
        .iter()
        .map(|node| {
            rectification
                .source_to_rectified_inside([node.pos[0] as f64, node.pos[1] as f64])
                .map(|rectified| [rectified[0] as f32, rectified[1] as f32])
        })
        .collect();
    let mut new_index = vec![u32::MAX; solved.nodes.len()];
    let mut nodes = Vec::new();
    for (index, mapped) in mapped_nodes.iter().enumerate() {
        if let Some(position) = mapped {
            new_index[index] = nodes.len() as u32;
            nodes.push(Node { pos: *position });
        }
    }

    let mut edges = Vec::new();
    let mut dropped_edges = 0usize;
    for solved_edge in &solved.edges {
        let mut edge = solved_edge.edge.clone();
        let (edge_type, _, _, _) = solved_edge.style.to_wire_attributes(extraction_mode);
        if edge_type == "LIFT_TO" && edge.pts.len() >= 2 && edge.pts[0][1] < edge.pts[edge.pts.len() - 1][1] {
            std::mem::swap(&mut edge.a, &mut edge.b);
            edge.pts.reverse();
        }
        let (start, end) = (new_index[edge.a as usize], new_index[edge.b as usize]);
        let rectified_points = (start != u32::MAX && end != u32::MAX)
            .then(|| rectify_polyline(&edge.pts, rectification))
            .flatten();
        let Some(rectified_points) = rectified_points else {
            dropped_edges += 1;
            continue;
        };
        let middle = edge.pts[edge.pts.len() / 2];
        let width_scale = rectification.local_scale([middle[0] as f64, middle[1] as f64]).unwrap_or(1.0) as f32;
        edge.a = start;
        edge.b = end;
        edge.length = rectified_points.windows(2).map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])).sum();
        edge.width *= width_scale;
        edge.pts = rectified_points;
        edges.push(SolvedEdge { edge, ..solved_edge.clone() });
    }

    let dropped_pois = rectify_plan_pois(plan, solved.width, solved.height, rectification);

    RectifiedExtraction {
        solved: SolvedGraph {
            width: rectification.width,
            height: rectification.height,
            nodes,
            edges,
            bridges_added: solved.bridges_added,
            bridged_length_px: solved.bridged_length_px,
            component_count: solved.component_count,
        },
        dropped_edges,
        dropped_pois,
    }
}

/// A source polyline sampled densely, mapped, and simplified again; `None` when any sample
/// falls outside the rectified image.
/// Move a plan's POIs (and you-are-here) from the original photo's UV space into the rectified
/// image's UV space through the same model the image and the paths use; POIs that fall outside
/// the rectified image are dropped. Returns how many were dropped.
pub fn rectify_plan_pois(plan: &mut VlmPlan, source_width: usize, source_height: usize, rectification: &Rectification) -> usize {
    let (source_width, source_height) = (source_width.max(1) as f64, source_height.max(1) as f64);
    let (rectified_width, rectified_height) = (rectification.width.max(1) as f64, rectification.height.max(1) as f64);
    let to_rectified_uv = |uv: [f64; 2]| {
        rectification
            .source_to_rectified_inside([uv[0] * source_width, uv[1] * source_height])
            .map(|rectified| [rectified[0] / rectified_width, rectified[1] / rectified_height])
    };
    let uv_pois = normalize_poi_coords_to_uv(&plan.pois, source_width, source_height);
    let poi_count = uv_pois.len();
    plan.pois = uv_pois
        .into_iter()
        .filter_map(|mut poi| {
            let [x, y] = to_rectified_uv([poi.x, poi.y])?;
            poi.x = x;
            poi.y = y;
            Some(poi)
        })
        .collect();
    plan.you_are_here = plan.you_are_here.and_then(to_rectified_uv);
    plan.map_bbox = None;
    poi_count - plan.pois.len()
}

fn rectify_polyline(points: &[[f32; 2]], rectification: &Rectification) -> Option<Vec<[f32; 2]>> {
    let mut dense = Vec::new();
    for (index, pair) in points.windows(2).enumerate() {
        let length = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
        let steps = (length / EDGE_SAMPLE_SPACING_PX).ceil().max(1.0) as usize;
        let first_step = if index == 0 { 0 } else { 1 };
        for step in first_step..=steps {
            let fraction = step as f32 / steps as f32;
            let source = [
                (pair[0][0] + (pair[1][0] - pair[0][0]) * fraction) as f64,
                (pair[0][1] + (pair[1][1] - pair[0][1]) * fraction) as f64,
            ];
            let rectified = rectification.source_to_rectified_inside(source)?;
            dense.push([rectified[0] as f32, rectified[1] as f32]);
        }
    }
    if points.len() == 1 {
        let rectified = rectification.source_to_rectified_inside([points[0][0] as f64, points[0][1] as f64])?;
        dense.push([rectified[0] as f32, rectified[1] as f32]);
    }
    Some(rdp(&dense, RECTIFIED_SIMPLIFY_TOLERANCE_PX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A perspective view of the ground with a smooth bulge (relief) added.
    fn synthetic_view(plane_km: [f64; 2]) -> [f64; 2] {
        let [east, north] = plane_km;
        let weight = 1.0 + 0.35 * north;
        let base = [(600.0 + 420.0 * east) / weight, (500.0 - 260.0 * north) / weight];
        let bulge = 18.0 * (-(east * east + (north - 0.2) * (north - 0.2)) / 0.3).exp();
        [base[0], base[1] - bulge]
    }

    /// GPS of a point of the test's own ground plane (km east / north of 36.75 N, 138.10 E).
    fn test_plane_to_gps(plane_km: [f64; 2]) -> [f64; 2] {
        let (origin_latitude, origin_longitude) = (36.75_f64, 138.10_f64);
        let longitude_scale = origin_latitude.to_radians().cos();
        [
            origin_latitude + plane_km[1] * PLANE_UNIT_METERS / METERS_PER_DEGREE,
            origin_longitude + plane_km[0] * PLANE_UNIT_METERS / (METERS_PER_DEGREE * longitude_scale),
        ]
    }

    fn pins_from_view(view: impl Fn([f64; 2]) -> [f64; 2], plane_points: &[[f64; 2]]) -> Vec<ControlPoint> {
        plane_points
            .iter()
            .map(|&plane_point| ControlPoint { pixel: view(plane_point), gps: test_plane_to_gps(plane_point) })
            .collect()
    }

    const PLANE_PINS: [[f64; 2]; 9] = [
        [-0.9, -0.6],
        [0.0, -0.7],
        [0.9, -0.5],
        [-0.8, 0.1],
        [0.1, 0.2],
        [0.85, 0.15],
        [-0.7, 0.8],
        [0.05, 0.9],
        [0.8, 0.75],
    ];

    #[test]
    fn spline_rectification_passes_through_every_pin_and_inverts_exactly() {
        let pins = pins_from_view(synthetic_view, &PLANE_PINS);
        let rectification = Rectification::fit(&pins, 1200, 900, 1600).expect("fit");
        assert_eq!(rectification.summary.model, "homography+spline");
        let transform = rectification.transform();
        for pin in &pins {
            let rectified = rectification.source_to_rectified(pin.pixel).expect("pin maps");
            let (latitude, longitude) = transform.apply((rectified[0], rectified[1]));
            let error_meters = crate::graph::haversine((latitude, longitude), (pin.gps[0], pin.gps[1]));
            assert!(error_meters < 0.05, "pin off by {error_meters} m");
            let back = rectification.rectified_to_source(rectified).expect("back to source");
            assert!((back[0] - pin.pixel[0]).hypot(back[1] - pin.pixel[1]) < 0.02);
        }
        // Between the pins the model follows the synthetic view closely, and a source pixel
        // round-trips through the rectified image.
        for &plane_point in &[[0.4, -0.2], [-0.4, 0.5], [0.3, 0.6]] {
            let source = synthetic_view(plane_point);
            let rectified = rectification.source_to_rectified(source).expect("maps");
            let expected = rectification.gps_to_rectified(test_plane_to_gps(plane_point));
            let error_meters = (rectified[0] - expected[0]).hypot(rectified[1] - expected[1]) * rectification.meters_per_pixel;
            assert!(error_meters < 25.0, "interpolated point off by {error_meters} m");
            let back = rectification.rectified_to_source(rectified).expect("back");
            assert!((back[0] - source[0]).hypot(back[1] - source[1]) < 0.05);
        }
    }

    #[test]
    fn stored_model_rebuilds_the_same_rectification_and_maps_gps_onto_the_original_photo() {
        let pins = pins_from_view(synthetic_view, &PLANE_PINS);
        let fitted = Rectification::fit(&pins, 1200, 900, 1600).expect("fit");
        let model_json = serde_json::to_string(&fitted.to_model()).expect("serialize");
        let rebuilt = Rectification::from_model(&serde_json::from_str(&model_json).expect("parse")).expect("rebuild");
        assert_eq!(rebuilt.control_points, pins);
        assert_eq!((rebuilt.width, rebuilt.height), (fitted.width, fitted.height));
        for source in [[310.0, 420.0], [640.0, 380.0], [900.0, 560.0], [520.0, 610.0]] {
            let original = fitted.source_to_rectified(source).expect("fitted maps");
            let again = rebuilt.source_to_rectified(source).expect("rebuilt maps");
            assert!((original[0] - again[0]).hypot(original[1] - again[1]) < 1e-9);
            // GPS of the rectified pixel, then back onto the original photo.
            let (latitude, longitude) = rebuilt.transform().apply((again[0], again[1]));
            let back = rebuilt.gps_to_source([latitude, longitude]).expect("in front of the horizon");
            assert!((back[0] - source[0]).hypot(back[1] - source[1]) < 0.05, "{back:?} vs {source:?}");
        }
        for pin in &pins {
            let on_photo = rebuilt.gps_to_source(pin.gps).expect("pin maps");
            assert!((on_photo[0] - pin.pixel[0]).hypot(on_photo[1] - pin.pixel[1]) < 1e-6);
        }
        let mut broken = fitted.to_model();
        broken.base_matrix.pop();
        assert!(Rectification::from_model(&broken).is_err());
    }

    #[test]
    fn three_pins_fit_an_exact_affine_map() {
        let affine_view = |plane_km: [f64; 2]| [300.0 + 200.0 * plane_km[0] + 40.0 * plane_km[1], 400.0 + 30.0 * plane_km[0] - 180.0 * plane_km[1]];
        let pins = pins_from_view(affine_view, &[[-1.0, -1.0], [1.0, -0.8], [0.0, 1.0]]);
        let rectification = Rectification::fit(&pins, 800, 800, 1024).expect("fit");
        assert_eq!(rectification.summary.model, "affine");
        assert!(rectification.summary.base_rms_px < 1e-6);
        let source = affine_view([0.3, 0.2]);
        let rectified = rectification.source_to_rectified(source).expect("maps");
        let expected = rectification.gps_to_rectified(test_plane_to_gps([0.3, 0.2]));
        assert!((rectified[0] - expected[0]).hypot(rectified[1] - expected[1]) < 1e-3);
    }

    #[test]
    fn rectified_image_is_north_up_and_transparent_outside_the_photo() {
        let pins = pins_from_view(synthetic_view, &PLANE_PINS);
        let rectification = Rectification::fit(&pins, 1200, 900, 400).expect("fit");
        let mut source = RgbImage::new(1200, 900);
        for (x, y, pixel) in source.enumerate_pixels_mut() {
            pixel.0 = [(x / 5) as u8, (y / 4) as u8, 128];
        }
        let rectified = rectification.render(&source);
        assert_eq!((rectified.width() as usize, rectified.height() as usize), (rectification.width, rectification.height));
        assert!(rectification.width.max(rectification.height) == 400);
        let opaque = rectified.pixels().filter(|pixel| pixel.0[3] == 255).count();
        assert!(opaque > rectified.pixels().len() / 3, "{opaque} opaque pixels");
        // North is up: a pin further north sits higher in the rectified image.
        let southern = rectification.gps_to_rectified(pins[1].gps);
        let northern = rectification.gps_to_rectified(pins[7].gps);
        assert!(northern[1] < southern[1]);
        // The colour at a pin's rectified position is the colour at its source pixel.
        let rectified_pin = rectification.gps_to_rectified(pins[4].gps);
        let sampled = rectified.get_pixel(rectified_pin[0] as u32, rectified_pin[1] as u32).0;
        let expected = source.get_pixel(pins[4].pixel[0] as u32, pins[4].pixel[1] as u32).0;
        assert!((sampled[0] as i32 - expected[0] as i32).abs() <= 2 && (sampled[1] as i32 - expected[1] as i32).abs() <= 2);
    }

    #[test]
    fn collinear_or_duplicate_pins_are_refused() {
        let line = pins_from_view(synthetic_view, &[[-1.0, 0.0], [0.0, 0.0], [1.0, 0.0], [0.5, 0.0]]);
        assert!(Rectification::fit(&line, 1200, 900, 1024).unwrap_err().contains("one line"));
        let mut duplicate = pins_from_view(synthetic_view, &PLANE_PINS[..4]);
        duplicate[3] = duplicate[0];
        assert!(Rectification::fit(&duplicate, 1200, 900, 1024).unwrap_err().contains("same place"));
        assert!(Rectification::fit(&duplicate[..2], 1200, 900, 1024).is_err());
    }
}
