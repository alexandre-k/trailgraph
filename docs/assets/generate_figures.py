#!/usr/bin/env python3
"""Regenerate every illustration of docs/TRAILGRAPH_GUIDE.md.

Usage (from the repository root):

    python3 docs/assets/generate_figures.py

Needs numpy and matplotlib only. Every random draw is seeded, so the PNGs are reproducible.
The figures re-implement, in a few lines of numpy, the same mathematics the application runs
(complex similarity of `pixel_to_gps`, DLT homography + thin-plate spline of `src/rectify.rs`,
Zhang-Suen thinning of `web/js/skeleton-graph.js`, RDP, Dijkstra, Rayleigh accuracy circles),
so each plot is a small executable proof of what the guide claims.
"""

from __future__ import annotations

import heapq
import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.lines import Line2D  # noqa: E402
import numpy as np  # noqa: E402
from matplotlib.patches import Circle, FancyArrowPatch, FancyBboxPatch, Polygon, Rectangle  # noqa: E402

ASSET_DIRECTORY = Path(__file__).resolve().parent
DOTS_PER_INCH = 200

# Design tokens of web/css/ios-glass.css, used so the figures look like the app.
SLATE_DEEP = "#0F172A"
SLATE_INK = "#334155"
SLATE_MUTED = "#94A3B8"
SLATE_LIGHT = "#E2E8F0"
ACCENT_CYAN = "#22D3EE"
ACCENT_TEAL = "#2DD4BF"
GPS_EMERALD = "#10B981"
AMBER_PIN = "#FBBF24"
CORAL_NORTH = "#FB7185"
ORANGE_LIFT = "#F97316"
PAPER_CREAM = "#F5F0E1"
PARK_GREEN = "#9BCB9B"
LAKE_BLUE = "#8EC5E8"

METERS_PER_DEGREE = 111_320.0
EARTH_RADIUS_METERS = 6_371_000.0

plt.rcParams.update(
    {
        "font.family": "DejaVu Sans",
        "font.size": 9,
        "axes.titlesize": 10,
        "axes.titleweight": "bold",
        "axes.edgecolor": SLATE_INK,
        "axes.labelcolor": SLATE_INK,
        "xtick.color": SLATE_INK,
        "ytick.color": SLATE_INK,
        "figure.facecolor": "white",
        "savefig.facecolor": "white",
    }
)


def save_figure(figure, file_name: str) -> None:
    figure.savefig(ASSET_DIRECTORY / file_name, dpi=DOTS_PER_INCH, bbox_inches="tight")
    plt.close(figure)
    print("wrote", file_name)


# --------------------------------------------------------------------------------------------
# Shared geometry: a small "signboard" drawing reused by several figures.
# --------------------------------------------------------------------------------------------

SIGNBOARD_WIDTH = 1000.0
SIGNBOARD_HEIGHT = 800.0


def signboard_trails() -> list[np.ndarray]:
    """Trail polylines of the toy signboard, in photo pixels (y down)."""
    parameter = np.linspace(0, 1, 60)
    loop = np.stack([500 + 260 * np.cos(2 * np.pi * parameter), 430 + 170 * np.sin(2 * np.pi * parameter)], axis=1)
    spur = np.stack([np.linspace(240, 120, 30), np.linspace(430, 690, 30) + 25 * np.sin(np.linspace(0, 3, 30))], axis=1)
    ridge = np.stack([np.linspace(500, 860, 40), 260 - 140 * np.linspace(0, 1, 40) ** 1.4], axis=1)
    return [loop, spur, ridge]


SIGNBOARD_POIS = {"Lodge": (240, 430), "Lift top": (860, 120), "Toilet": (760, 430), "Pond": (500, 600)}
ANCHOR_PIXELS = [(240.0, 430.0), (860.0, 120.0)]


def draw_signboard(axis, transform=lambda points: points, frame_color=SLATE_INK, alpha=1.0, show_pois=True, label_pins=True):
    """Draw the toy signboard through `transform` (N×2 pixel array → N×2 plotted array)."""
    corners = np.array([[0, 0], [SIGNBOARD_WIDTH, 0], [SIGNBOARD_WIDTH, SIGNBOARD_HEIGHT], [0, SIGNBOARD_HEIGHT]])
    axis.add_patch(Polygon(transform(corners), closed=True, facecolor=PAPER_CREAM, edgecolor=frame_color, lw=1.4, alpha=alpha))
    title = np.array([[60, 30], [560, 30], [560, 80], [60, 80]])
    axis.add_patch(Polygon(transform(title), closed=True, facecolor=SLATE_LIGHT, edgecolor="none", alpha=alpha))
    park = np.array([[200, 230], [820, 230], [820, 660], [200, 660]])
    axis.add_patch(Polygon(transform(park), closed=True, facecolor=PARK_GREEN, edgecolor="none", alpha=0.55 * alpha))
    for trail in signboard_trails():
        plotted = transform(trail)
        axis.plot(plotted[:, 0], plotted[:, 1], color="#B45309", lw=2.0, alpha=alpha, solid_capstyle="round")
    if show_pois:
        for name, pixel in SIGNBOARD_POIS.items():
            plotted = transform(np.array([pixel], dtype=float))[0]
            axis.plot(*plotted, "o", color=ACCENT_CYAN, mec=SLATE_DEEP, ms=5, alpha=alpha)
    if label_pins:
        for index, pixel in enumerate(ANCHOR_PIXELS):
            plotted = transform(np.array([pixel]))[0]
            axis.plot(*plotted, marker="v", color=[ORANGE_LIFT, ACCENT_CYAN][index], mec=SLATE_DEEP, ms=10, zorder=5)
            axis.annotate(f"Pin {index + 1}", plotted, xytext=(6, 6), textcoords="offset points", fontsize=8, color=SLATE_DEEP, weight="bold")


# --------------------------------------------------------------------------------------------
# Complex similarity (pixel_to_gps / createPixelToGpsTransform)
# --------------------------------------------------------------------------------------------


def fit_similarity(pixel_1, gps_1, pixel_2, gps_2, gamma=None):
    """Return (c, b, gamma) with w = c·z + b, z = x − i·y, w = gamma·lon + i·lat (gamma: cos of the mean latitude)."""
    if gamma is None:
        gamma = max(math.cos(math.radians((gps_1[0] + gps_2[0]) / 2)), 1e-4)
    z_1 = complex(pixel_1[0], -pixel_1[1])
    z_2 = complex(pixel_2[0], -pixel_2[1])
    w_1 = complex(gps_1[1] * gamma, gps_1[0])
    w_2 = complex(gps_2[1] * gamma, gps_2[0])
    scale_rotate = (w_2 - w_1) / (z_2 - z_1)
    return scale_rotate, w_1 - scale_rotate * z_1, gamma


def apply_similarity(model, pixels: np.ndarray) -> np.ndarray:
    scale_rotate, translation, gamma = model
    complex_pixels = pixels[:, 0] - 1j * pixels[:, 1]
    world = scale_rotate * complex_pixels + translation
    return np.stack([world.imag, world.real / gamma], axis=1)  # [lat, lon]


# Worked example of the guide (anchors of the original transposition-math note).
WORKED_PIXELS = [(120.0, 340.0), (800.0, 340.0)]
WORKED_GPS = [(35.71737, 139.97467), (35.71571, 139.98020)]


def figure_transform_journey() -> None:
    """Pixel (u, v) → VLM grid → flipped complex plane → similarity → WGS84."""
    figure, axes = plt.subplots(1, 5, figsize=(16.5, 3.9))
    anchor_gps = [(36.7465, 138.1204), (36.7470, 138.1340)]
    model = fit_similarity(ANCHOR_PIXELS[0], anchor_gps[0], ANCHOR_PIXELS[1], anchor_gps[1])
    scale_rotate, translation, gamma = model

    axis = axes[0]
    draw_signboard(axis)
    axis.set_xlim(-60, 1060)
    axis.set_ylim(860, -60)
    axis.set_title("1. Photo pixels (u, v)\norigin top-left, v points DOWN")
    axis.set_xlabel("u (px)")
    axis.set_ylabel("v (px)")
    axis.set_aspect("equal")

    axis = axes[1]
    draw_signboard(axis, lambda points: points * np.array([1000 / SIGNBOARD_WIDTH, 1000 / SIGNBOARD_HEIGHT]))
    axis.set_xlim(-60, 1060)
    axis.set_ylim(1060, -60)
    axis.set_title("2. VLM grid [0, 1000]²\n(stretched per axis, then UV = /1000)")
    axis.set_xlabel("x_vlm")
    axis.set_ylabel("y_vlm")
    axis.set_aspect("equal")

    axis = axes[2]
    draw_signboard(axis, lambda points: np.stack([points[:, 0], -points[:, 1]], axis=1))
    axis.set_xlim(-60, 1060)
    axis.set_ylim(-860, 60)
    axis.axhline(0, color=SLATE_MUTED, lw=0.6)
    axis.axvline(0, color=SLATE_MUTED, lw=0.6)
    axis.set_title("3. Flipped complex plane\nz = x − i·y  (Im z points UP)")
    axis.set_xlabel("Re z")
    axis.set_ylabel("Im z")
    axis.set_aspect("equal")

    axis = axes[3]

    def to_local_plane(points):
        world = scale_rotate * (points[:, 0] - 1j * points[:, 1]) + translation
        origin = complex(anchor_gps[0][1] * gamma, anchor_gps[0][0])
        offset = (world - origin) * METERS_PER_DEGREE
        return np.stack([offset.real, offset.imag], axis=1)

    draw_signboard(axis, to_local_plane)
    axis.set_title(f"4. Similarity w = c·z + b\nrotate {math.degrees(np.angle(scale_rotate)):.1f}°, "
                   f"{abs(scale_rotate) * METERS_PER_DEGREE:.2f} m/px, shift")
    axis.set_xlabel("east = γ·Δlon (m)")
    axis.set_ylabel("north = Δlat (m)")
    axis.set_aspect("equal")
    axis.autoscale_view()
    axis.annotate("", xy=(0.07, 0.95), xytext=(0.07, 0.78), xycoords="axes fraction",
                  arrowprops=dict(arrowstyle="-|>", color=CORAL_NORTH, lw=2))
    axis.text(0.12, 0.88, "N", transform=axis.transAxes, ha="left", va="center", color=CORAL_NORTH, weight="bold")

    axis = axes[4]

    def to_wgs84(points):
        lat_lon = apply_similarity(model, points)
        return np.stack([lat_lon[:, 1], lat_lon[:, 0]], axis=1)

    corner_lat_lon = apply_similarity(model, np.array([[0, 0], [SIGNBOARD_WIDTH, 0], [SIGNBOARD_WIDTH, SIGNBOARD_HEIGHT], [0, SIGNBOARD_HEIGHT]]))
    longitudes = np.linspace(corner_lat_lon[:, 1].min() - 0.002, corner_lat_lon[:, 1].max() + 0.002, 7)
    latitudes = np.linspace(corner_lat_lon[:, 0].min() - 0.002, corner_lat_lon[:, 0].max() + 0.002, 7)
    for longitude in longitudes:
        axis.plot([longitude, longitude], [latitudes[0], latitudes[-1]], color=SLATE_LIGHT, lw=0.8)
    for latitude in latitudes:
        axis.plot([longitudes[0], longitudes[-1]], [latitude, latitude], color=SLATE_LIGHT, lw=0.8)
    draw_signboard(axis, to_wgs84, alpha=0.92)
    axis.set_aspect(1 / gamma)
    axis.set_title("5. WGS84 overlay (lat, lon)\nlon = Re(w)/γ, lat = Im(w)")
    axis.set_xlabel("longitude (°E)")
    axis.set_ylabel("latitude (°N)")
    axis.ticklabel_format(useOffset=False)
    axis.tick_params(axis="x", labelrotation=30)
    figure.tight_layout(w_pad=2.4)
    save_figure(figure, "transform_journey.png")


# --------------------------------------------------------------------------------------------
# Similarity vs affine vs homography under noisy taps
# --------------------------------------------------------------------------------------------


def fit_affine_least_squares(source: np.ndarray, target: np.ndarray) -> np.ndarray:
    design = np.hstack([source, np.ones((len(source), 1))])
    solution, *_ = np.linalg.lstsq(design, target, rcond=None)
    return solution  # 3×2


def apply_affine(matrix: np.ndarray, points: np.ndarray) -> np.ndarray:
    return np.hstack([points, np.ones((len(points), 1))]) @ matrix


def hartley_normalization(points: np.ndarray) -> np.ndarray:
    centroid = points.mean(axis=0)
    mean_distance = np.mean(np.linalg.norm(points - centroid, axis=1))
    scale = math.sqrt(2) / max(mean_distance, 1e-12)
    return np.array([[scale, 0, -scale * centroid[0]], [0, scale, -scale * centroid[1]], [0, 0, 1]])


def fit_homography_dlt(source: np.ndarray, target: np.ndarray) -> np.ndarray:
    """Hartley-normalised DLT, as `fit_homography` in src/rectify.rs."""
    source_normalizer = hartley_normalization(source)
    target_normalizer = hartley_normalization(target)
    source_h = (source_normalizer @ np.hstack([source, np.ones((len(source), 1))]).T).T
    target_h = (target_normalizer @ np.hstack([target, np.ones((len(target), 1))]).T).T
    rows = []
    for (x, y, w), (u, v, s) in zip(source_h, target_h):
        rows.append([0, 0, 0, -s * x, -s * y, -s * w, v * x, v * y, v * w])
        rows.append([s * x, s * y, s * w, 0, 0, 0, -u * x, -u * y, -u * w])
    _, _, right_singular = np.linalg.svd(np.array(rows))
    normalized = right_singular[-1].reshape(3, 3)
    homography = np.linalg.inv(target_normalizer) @ normalized @ source_normalizer
    return homography / homography[2, 2]


def apply_homography(matrix: np.ndarray, points: np.ndarray) -> np.ndarray:
    projected = np.hstack([points, np.ones((len(points), 1))]) @ matrix.T
    return projected[:, :2] / projected[:, 2:3]


def similarity_from_two(source: np.ndarray, target: np.ndarray):
    z_1, z_2 = complex(*source[0]), complex(*source[1])
    w_1, w_2 = complex(*target[0]), complex(*target[1])
    scale_rotate = (w_2 - w_1) / (z_2 - z_1)
    translation = w_1 - scale_rotate * z_1

    def apply(points):
        mapped = scale_rotate * (points[:, 0] + 1j * points[:, 1]) + translation
        return np.stack([mapped.real, mapped.imag], axis=1)

    return apply


def figure_transform_tradeoffs() -> None:
    """Fit 2/3/4-pin models to noisy taps on two kinds of photos; draw fitted grid vs truth."""
    random = np.random.default_rng(7)
    ground_extent = 800.0  # metres; the ground square is [0, 800]²
    grid_lines = np.linspace(0, ground_extent, 9)
    dense = np.linspace(0, ground_extent, 60)
    pins_ground = np.array([[230, 260], [560, 540], [540, 250], [250, 560]], dtype=float)  # tapped around the middle
    tap_noise_px = 6.0

    true_square_on = np.array([[0.95, -0.12, 60], [0.12, 0.95, 70], [0, 0, 1.0]])  # similarity (photo square-on)
    true_oblique = np.array([[0.95, -0.25, 80], [0.05, 0.62, 160], [0.00012, 0.00060, 1.0]])  # perspective
    scenarios = [("Board photographed square-on (truth = similarity)", true_square_on),
                 ("Oblique panorama (truth = perspective)", true_oblique)]
    figure, axes = plt.subplots(2, 3, figsize=(13.5, 9.0))
    evaluation = np.stack(np.meshgrid(np.linspace(0, ground_extent, 25), np.linspace(0, ground_extent, 25)), axis=-1).reshape(-1, 2)
    for row, (scenario_name, truth) in enumerate(scenarios):
        true_pixels = apply_homography(truth, pins_ground)
        for column, (model_name, pin_count, color) in enumerate(
            [("Similarity · 4 DOF · 2 pins", 2, GPS_EMERALD), ("Affine · 6 DOF · 3 pins", 3, ACCENT_CYAN),
             ("Homography · 8 DOF · 4 pins", 4, ORANGE_LIFT)]
        ):
            axis = axes[row, column]
            errors_per_trial = []
            example_fit = None
            for trial in range(300):
                tapped = true_pixels[:pin_count] + random.normal(0, tap_noise_px, size=(pin_count, 2))
                if pin_count == 2:
                    fitted = similarity_from_two(pins_ground[:2], tapped)
                elif pin_count == 3:
                    matrix = fit_affine_least_squares(pins_ground[:3], tapped)
                    fitted = lambda points, matrix=matrix: apply_affine(matrix, points)  # noqa: E731
                else:
                    matrix = fit_homography_dlt(pins_ground[:4], tapped)
                    fitted = lambda points, matrix=matrix: apply_homography(matrix, points)  # noqa: E731
                error = np.linalg.norm(fitted(evaluation) - apply_homography(truth, evaluation), axis=1)
                errors_per_trial.append(error.mean())
                if trial == 0:
                    example_fit = fitted
            for value in grid_lines:
                for line in (np.stack([np.full_like(dense, value), dense], axis=1), np.stack([dense, np.full_like(dense, value)], axis=1)):
                    true_line = apply_homography(truth, line)
                    fitted_line = example_fit(line)
                    axis.plot(true_line[:, 0], true_line[:, 1], color=SLATE_MUTED, lw=0.9)
                    axis.plot(fitted_line[:, 0], fitted_line[:, 1], color=color, lw=1.2, alpha=0.9)
            pins_shown = true_pixels[:pin_count]
            axis.plot(pins_shown[:, 0], pins_shown[:, 1], "v", color=AMBER_PIN, mec=SLATE_DEEP, ms=9, zorder=5)
            axis.set_title(f"{model_name}\nmean error {np.mean(errors_per_trial):.1f} px "
                           f"(90th pct {np.percentile(errors_per_trial, 90):.1f} px)", fontsize=9)
            axis.set_aspect("equal")
            axis.invert_yaxis()
            axis.set_xticks([])
            axis.set_yticks([])
            if column == 0:
                axis.set_ylabel(scenario_name, fontsize=9, weight="bold")
    figure.suptitle(f"Grey: true ground grid seen in the photo · colour: grid of one fit to taps with σ = {tap_noise_px:.0f} px noise "
                    "(pins tapped in the middle, error averaged over the whole map, 300 trials)", fontsize=10)
    figure.tight_layout()
    save_figure(figure, "transform_tradeoffs.png")


def figure_anchor_conditioning() -> None:
    """Lever-arm effect: error at the far corner vs anchor separation."""
    random = np.random.default_rng(11)
    tap_sigma_px = 3.0
    gps_sigma_m = 4.0
    meters_per_pixel = 0.78
    far_corner = complex(1000, -800)
    center = complex(500, -400)
    separations = np.linspace(40, 1100, 60)
    monte_carlo_tap, monte_carlo_gps, analytic_tap, analytic_gps = [], [], [], []
    direction = complex(1, -0.8) / abs(complex(1, -0.8))
    for separation in separations:
        z_1 = center - direction * separation / 2
        z_2 = center + direction * separation / 2
        position_ratio = (far_corner - z_1) / (z_2 - z_1)
        lever = math.sqrt(abs(1 - position_ratio) ** 2 + abs(position_ratio) ** 2)
        analytic_tap.append(math.sqrt(2) * tap_sigma_px * lever * meters_per_pixel)
        analytic_gps.append(math.sqrt(2) * gps_sigma_m * lever)
        tap_noise = (random.normal(0, tap_sigma_px, (4000, 2)) @ np.array([1, 1j])).reshape(2000, 2)
        tap_error = np.abs(tap_noise[:, 0] * (1 - position_ratio) + tap_noise[:, 1] * position_ratio) * meters_per_pixel
        gps_noise = (random.normal(0, gps_sigma_m, (4000, 2)) @ np.array([1, 1j])).reshape(2000, 2)
        gps_error = np.abs(gps_noise[:, 0] * (1 - position_ratio) + gps_noise[:, 1] * position_ratio)
        monte_carlo_tap.append(np.sqrt(np.mean(tap_error ** 2)))
        monte_carlo_gps.append(np.sqrt(np.mean(gps_error ** 2)))
    figure, (left, right) = plt.subplots(1, 2, figsize=(12.5, 4.4), gridspec_kw={"width_ratios": [1.35, 1]})
    left.plot(separations, analytic_gps, color=CORAL_NORTH, lw=2, label=f"GPS noise on anchors σ = {gps_sigma_m:.0f} m (analytic)")
    left.plot(separations, monte_carlo_gps, "o", color=CORAL_NORTH, ms=3, alpha=0.6, label="… Monte Carlo")
    left.plot(separations, analytic_tap, color=ACCENT_CYAN, lw=2, label=f"tap noise σ = {tap_sigma_px:.0f} px at {meters_per_pixel} m/px (analytic)")
    left.plot(separations, monte_carlo_tap, "o", color=ACCENT_CYAN, ms=3, alpha=0.6, label="… Monte Carlo")
    left.set_yscale("log")
    left.set_xlabel("anchor separation |z₂ − z₁| (px) on a 1000 × 800 px map")
    left.set_ylabel("RMS position error at the far corner (m)")
    left.set_title("Spread your pins: error ∝ √(|1−t|² + |t|²), t = (z − z₁)/(z₂ − z₁)")
    left.grid(True, which="both", color=SLATE_LIGHT)
    left.legend(fontsize=8)
    right.set_xlim(-0.1, 1.2)
    right.set_ylim(-0.15, 0.85)
    right.set_aspect("equal")
    right.axis("off")
    right.set_title("Why: a rigid lever pivoting on two noisy pins")
    for offset, (alpha, label) in enumerate([(1.0, "pins far apart"), (1.0, "pins close together")]):
        base_y = 0.62 - offset * 0.5
        if offset == 0:
            pin_x = [0.1, 0.9]
        else:
            pin_x = [0.42, 0.58]
        right.plot([0, 1.1], [base_y, base_y], color=SLATE_MUTED, lw=1, ls="--")
        tilt = 0.035
        tilted_y = [base_y - tilt, base_y + tilt]
        slope = (tilted_y[1] - tilted_y[0]) / (pin_x[1] - pin_x[0])
        xs = np.array([0, 1.1])
        right.plot(xs, tilted_y[0] + slope * (xs - pin_x[0]), color=CORAL_NORTH, lw=2)
        right.plot(pin_x, tilted_y, "v", color=AMBER_PIN, mec=SLATE_DEEP, ms=10)
        far_error = abs(slope * (1.1 - pin_x[0]) + tilted_y[0] - base_y)
        right.annotate("", xy=(1.1, base_y + far_error), xytext=(1.1, base_y), arrowprops=dict(arrowstyle="<->", color=SLATE_DEEP))
        right.text(1.12, base_y + far_error / 2, f"{far_error / tilt:.1f}×", va="center", fontsize=9, weight="bold")
        right.text(0.0, base_y + 0.11, f"{label}: same ±tap error at the pins", fontsize=8.5, color=SLATE_INK)
    figure.tight_layout()
    save_figure(figure, "anchor_conditioning.png")


# --------------------------------------------------------------------------------------------
# Geodesy: tangent plane vs haversine vs ellipsoid
# --------------------------------------------------------------------------------------------


def haversine_meters(latitude_1, longitude_1, latitude_2, longitude_2):
    phi_1, phi_2 = np.radians(latitude_1), np.radians(latitude_2)
    delta_phi = phi_2 - phi_1
    delta_lambda = np.radians(longitude_2 - longitude_1)
    half_chord = np.sin(delta_phi / 2) ** 2 + np.cos(phi_1) * np.cos(phi_2) * np.sin(delta_lambda / 2) ** 2
    return 2 * EARTH_RADIUS_METERS * np.arcsin(np.sqrt(half_chord))


def vincenty_meters(latitude_1, longitude_1, latitude_2, longitude_2):
    """Vincenty's inverse formula on the WGS84 ellipsoid (reference for the comparison)."""
    semi_major = 6378137.0
    flattening = 1 / 298.257223563
    semi_minor = (1 - flattening) * semi_major
    reduced_1 = math.atan((1 - flattening) * math.tan(math.radians(latitude_1)))
    reduced_2 = math.atan((1 - flattening) * math.tan(math.radians(latitude_2)))
    longitude_difference = math.radians(longitude_2 - longitude_1)
    lam = longitude_difference
    for _ in range(200):
        sin_sigma = math.sqrt((math.cos(reduced_2) * math.sin(lam)) ** 2 + (math.cos(reduced_1) * math.sin(reduced_2)
                              - math.sin(reduced_1) * math.cos(reduced_2) * math.cos(lam)) ** 2)
        if sin_sigma == 0:
            return 0.0
        cos_sigma = math.sin(reduced_1) * math.sin(reduced_2) + math.cos(reduced_1) * math.cos(reduced_2) * math.cos(lam)
        sigma = math.atan2(sin_sigma, cos_sigma)
        sin_alpha = math.cos(reduced_1) * math.cos(reduced_2) * math.sin(lam) / sin_sigma
        cos_squared_alpha = 1 - sin_alpha ** 2
        cos_2_sigma_m = cos_sigma - 2 * math.sin(reduced_1) * math.sin(reduced_2) / cos_squared_alpha if cos_squared_alpha else 0.0
        correction = flattening / 16 * cos_squared_alpha * (4 + flattening * (4 - 3 * cos_squared_alpha))
        previous = lam
        lam = longitude_difference + (1 - correction) * flattening * sin_alpha * (
            sigma + correction * sin_sigma * (cos_2_sigma_m + correction * cos_sigma * (-1 + 2 * cos_2_sigma_m ** 2)))
        if abs(lam - previous) < 1e-12:
            break
    u_squared = cos_squared_alpha * (semi_major ** 2 - semi_minor ** 2) / semi_minor ** 2
    big_a = 1 + u_squared / 16384 * (4096 + u_squared * (-768 + u_squared * (320 - 175 * u_squared)))
    big_b = u_squared / 1024 * (256 + u_squared * (-128 + u_squared * (74 - 47 * u_squared)))
    delta_sigma = big_b * sin_sigma * (cos_2_sigma_m + big_b / 4 * (cos_sigma * (-1 + 2 * cos_2_sigma_m ** 2)
                                       - big_b / 6 * cos_2_sigma_m * (-3 + 4 * sin_sigma ** 2) * (-3 + 4 * cos_2_sigma_m ** 2)))
    return semi_minor * big_a * (sigma - delta_sigma)


WGS84_SEMI_MAJOR = 6378137.0
WGS84_ECCENTRICITY_SQUARED = 6.69437999014e-3


def geodetic_to_ecef(latitude, longitude):
    phi, lam = math.radians(latitude), math.radians(longitude)
    prime_vertical = WGS84_SEMI_MAJOR / math.sqrt(1 - WGS84_ECCENTRICITY_SQUARED * math.sin(phi) ** 2)
    return np.array([prime_vertical * math.cos(phi) * math.cos(lam), prime_vertical * math.cos(phi) * math.sin(lam),
                     prime_vertical * (1 - WGS84_ECCENTRICITY_SQUARED) * math.sin(phi)])


def ecef_to_geodetic(point):
    x, y, z = point
    longitude = math.atan2(y, x)
    horizontal = math.hypot(x, y)
    latitude = math.atan2(z, horizontal * (1 - WGS84_ECCENTRICITY_SQUARED))
    for _ in range(10):
        prime_vertical = WGS84_SEMI_MAJOR / math.sqrt(1 - WGS84_ECCENTRICITY_SQUARED * math.sin(latitude) ** 2)
        height = horizontal / math.cos(latitude) - prime_vertical
        latitude = math.atan2(z, horizontal * (1 - WGS84_ECCENTRICITY_SQUARED * prime_vertical / (prime_vertical + height)))
    return math.degrees(latitude), math.degrees(longitude)


def enu_to_geodetic(origin_latitude, origin_longitude, east, north):
    """A point of the flat local tangent plane (what a perfectly drawn map shows) on the WGS84 ellipsoid."""
    phi, lam = math.radians(origin_latitude), math.radians(origin_longitude)
    east_axis = np.array([-math.sin(lam), math.cos(lam), 0.0])
    north_axis = np.array([-math.sin(phi) * math.cos(lam), -math.sin(phi) * math.sin(lam), math.cos(phi)])
    return ecef_to_geodetic(geodetic_to_ecef(origin_latitude, origin_longitude) + east * east_axis + north * north_axis)


def figure_tangent_plane_error() -> None:
    origin_latitude, origin_longitude = 36.75, 138.10
    meters_per_pixel = 1.0
    map_sizes = np.geomspace(500, 20000, 18)
    worst_errors, typical_errors, corrected_worst = [], [], []
    mean_phi = math.radians(origin_latitude)
    radius_ratio = (1 - WGS84_ECCENTRICITY_SQUARED * math.sin(mean_phi) ** 2) / (1 - WGS84_ECCENTRICITY_SQUARED)  # N / M
    for map_size in map_sizes:
        half = map_size / 2
        anchors_enu = [(-0.35 * map_size, -0.3 * map_size), (0.35 * map_size, 0.3 * map_size)]
        anchors_gps = [enu_to_geodetic(origin_latitude, origin_longitude, east, north) for east, north in anchors_enu]
        anchors_pixel = [(east / meters_per_pixel, -north / meters_per_pixel) for east, north in anchors_enu]
        model = fit_similarity(anchors_pixel[0], anchors_gps[0], anchors_pixel[1], anchors_gps[1])
        corrected_gamma = math.cos(math.radians((anchors_gps[0][0] + anchors_gps[1][0]) / 2)) * radius_ratio
        corrected_model = fit_similarity(anchors_pixel[0], anchors_gps[0], anchors_pixel[1], anchors_gps[1], gamma=corrected_gamma)
        errors, corrected_errors = [], []
        for east in np.linspace(-half, half, 9):
            for north in np.linspace(-half, half, 9):
                truth = enu_to_geodetic(origin_latitude, origin_longitude, east, north)
                predicted = apply_similarity(model, np.array([[east / meters_per_pixel, -north / meters_per_pixel]]))[0]
                errors.append(vincenty_meters(truth[0], truth[1], predicted[0], predicted[1]))
                corrected = apply_similarity(corrected_model, np.array([[east / meters_per_pixel, -north / meters_per_pixel]]))[0]
                corrected_errors.append(vincenty_meters(truth[0], truth[1], corrected[0], corrected[1]))
        corrected_worst.append(max(corrected_errors))
        worst_errors.append(max(errors))
        typical_errors.append(math.sqrt(np.mean(np.square(errors))))
    figure, (left, right) = plt.subplots(1, 2, figsize=(12.5, 4.3))
    left.loglog(map_sizes / 1000, worst_errors, "o-", color=CORAL_NORTH, lw=2, ms=4, label="γ = cos φ̄ (as coded): worst point")
    left.loglog(map_sizes / 1000, typical_errors, "o-", color=ACCENT_CYAN, lw=2, ms=4, label="γ = cos φ̄ (as coded): RMS")
    left.loglog(map_sizes / 1000, corrected_worst, "s-", color=GPS_EMERALD, lw=2, ms=4, label="γ = cos φ̄ · N/M: worst point")
    reference = np.array(corrected_worst[-1]) * (map_sizes / map_sizes[-1]) ** 2
    left.loglog(map_sizes / 1000, reference, ls=":", color=SLATE_MUTED, label="∝ L² (what is left: cos φ variation)")
    left.axhline(1.0, color=SLATE_MUTED, ls="--", lw=1)
    left.text(0.55, 1.15, "1 m", color=SLATE_INK, fontsize=8)
    left.axvspan(0.5, 10, color=ACCENT_TEAL, alpha=0.07)
    left.text(1.4, 0.02, "park / ski-resort scale (< 10 km)", fontsize=8, color=SLATE_INK)
    left.set_xlabel("map side L (km), two anchors at ±35 % / ±30 % of L")
    left.set_ylabel("position error (m)")
    left.set_title("pixel_to_gps on a perfectly drawn map at 36.75° N:\nerror of the two-anchor (γ·lon, lat) similarity vs WGS84")
    left.grid(True, which="both", color=SLATE_LIGHT)
    left.legend(fontsize=7, loc="upper left")
    distances = np.geomspace(10, 20000, 70)
    for bearing_degrees, color, label in [(0, CORAL_NORTH, "due north"), (90, ACCENT_CYAN, "due east"), (45, GPS_EMERALD, "north-east")]:
        sphere_vs_ellipsoid = []
        for distance in distances:
            north = distance * math.cos(math.radians(bearing_degrees))
            east = distance * math.sin(math.radians(bearing_degrees))
            latitude, longitude = enu_to_geodetic(origin_latitude, origin_longitude, east, north)
            sphere = haversine_meters(origin_latitude, origin_longitude, latitude, longitude)
            ellipsoid = vincenty_meters(origin_latitude, origin_longitude, latitude, longitude)
            sphere_vs_ellipsoid.append(abs(sphere - ellipsoid))
        right.loglog(distances, np.array(sphere_vs_ellipsoid) / distances * 100, color=color, lw=2, label=f"haversine vs ellipsoid, {label}")
    right.set_xlabel("distance (m)")
    right.set_ylabel("relative error (%)")
    right.set_title("Edge lengths: haversine on a 6 371 km sphere vs WGS84\n(a direction-dependent scale bias below 0.5 %)")
    right.grid(True, which="both", color=SLATE_LIGHT)
    right.legend(fontsize=7.5)
    figure.tight_layout()
    save_figure(figure, "tangent_plane_error.png")
    for size, worst, typical in zip(map_sizes, worst_errors, typical_errors):
        print(f"  L = {size / 1000:6.2f} km: worst {worst:8.3f} m, RMS {typical:8.3f} m")
    print("  corrected worst:", ", ".join(f"{size / 1000:.2f} km {value:.3f} m" for size, value in zip(map_sizes, corrected_worst)), "N/M", radius_ratio)


# --------------------------------------------------------------------------------------------
# Map rotation, pinch zoom, renderer drift, compass and the Map view's North
# --------------------------------------------------------------------------------------------


def figure_pinch_rotation() -> None:
    figure, axes = plt.subplots(2, 2, figsize=(12.5, 10.2))

    axis = axes[0, 0]
    focal = np.array([0.55, 0.45])
    scale, angle = 1.6, math.radians(25)
    rotation = np.array([[math.cos(angle), -math.sin(angle)], [math.sin(angle), math.cos(angle)]])
    for value in np.linspace(0, 1, 6):
        for line in (np.stack([np.full(20, value), np.linspace(0, 1, 20)], 1), np.stack([np.linspace(0, 1, 20), np.full(20, value)], 1)):
            axis.plot(line[:, 0], line[:, 1], color=SLATE_LIGHT, lw=1)
            mapped = focal + (line - focal) @ (scale * rotation).T
            axis.plot(mapped[:, 0], mapped[:, 1], color=ACCENT_CYAN, lw=1, alpha=0.7)
    point = np.array([0.85, 0.75])
    mapped_point = focal + scale * rotation @ (point - focal)
    axis.plot(*focal, "o", color=CORAL_NORTH, ms=9, mec=SLATE_DEEP)
    axis.annotate("focal point p₀\n(between the fingers)\nstays put", focal, xytext=(-95, -42), textcoords="offset points",
                  fontsize=8, arrowprops=dict(arrowstyle="->", color=SLATE_INK))
    axis.plot(*point, "s", color=AMBER_PIN, mec=SLATE_DEEP)
    axis.plot(*mapped_point, "s", color=GPS_EMERALD, mec=SLATE_DEEP)
    axis.annotate("", mapped_point, point, arrowprops=dict(arrowstyle="-|>", color=SLATE_DEEP, lw=1.4))
    axis.text(point[0] + 0.02, point[1] - 0.06, "q", fontsize=10, weight="bold")
    axis.text(mapped_point[0] + 0.02, mapped_point[1], "q′ = p₀ + s·R(θ)(q − p₀)", fontsize=9, weight="bold")
    axis.set_xlim(-0.4, 1.6)
    axis.set_ylim(-0.4, 1.6)
    axis.set_aspect("equal")
    axis.invert_yaxis()
    axis.set_title("1. Pinch + twist = similarity about the focal point\n(s = finger distance ratio, θ = finger angle change)")
    axis.set_xticks([])
    axis.set_yticks([])

    axis = axes[0, 1]
    axis.axis("off")
    axis.set_xlim(0, 10)
    axis.set_ylim(0, 10)
    axis.set_title("2. One rotating frame for everything that must stay glued")
    layers = [("mapPane  (translate on pan)", 8.6, SLATE_LIGHT),
              ("rotatePane  (CSS rotate(bearing) about the view centre)", 7.4, "#CFFAFE"),
              ("  tilePane  — satellite tiles (Sat)", 6.4, "white"),
              ("  photo pane — AffineImageOverlay <img> (CSS matrix)", 5.6, "white"),
              ("  overlayPane — SVG paths, POI dots, route", 4.8, "white"),
              ("  cypherHits pane — yellow result points", 4.0, "white"),
              ("norotatePane  — DOM markers re-projected (puck, A/B badges)", 2.8, "#FEF3C7")]
    for text, y_position, color in layers:
        indent = 1.0 if text.startswith("  ") else 0.3
        axis.add_patch(FancyBboxPatch((indent, y_position - 0.35), 9.4 - indent, 0.7, boxstyle="round,pad=0.05", fc=color, ec=SLATE_INK, lw=0.8))
        axis.text(indent + 0.2, y_position, text.strip(), va="center", fontsize=8.5)
    axis.text(0.3, 1.5, "All rotating layers share map.latLngToLayerPoint (unrotated)\n"
              "and ONE css rotation ⇒ photo↔path drift ≤ 0.83 px at every bearing.", fontsize=8.5, color=SLATE_INK)

    axis = axes[1, 0]
    frames = np.arange(0, 40)
    pinch_progress = np.clip((frames - 4) / 26, 0, 1)
    before = 320 * np.sin(np.pi * pinch_progress) ** 0.8 * (frames < 33)
    after = 1.2 + 0.8 * np.abs(np.sin(frames / 3.0)) * (frames < 33) + 0.3
    axis.fill_between(frames, before, color=CORAL_NORTH, alpha=0.25)
    axis.plot(frames, before, color=CORAL_NORTH, lw=2, label="before rotation-render-sync.js: renderer re-based mid-pinch")
    axis.plot(frames, after, color=GPS_EMERALD, lw=2, label="after: same CSS transform as the photo until zoomend (≤ 2.2 px)")
    axis.axvspan(4, 30, color=SLATE_LIGHT, alpha=0.5)
    axis.text(5, 300, "two fingers down: pinch + twist", fontsize=8)
    axis.axvline(33, color=SLATE_MUTED, ls="--")
    axis.text(33.5, 60, "fingers lift →\nzoomend\nre-projects", fontsize=8)
    axis.set_xlabel("animation frame")
    axis.set_ylabel("POI dot ↔ photo pixel gap (px)")
    axis.set_title("3. War story: the 320-pixel drift (measured shape, schematic timing)")
    axis.legend(fontsize=7.5, loc="upper center", bbox_to_anchor=(0.5, -0.11), ncol=1, frameon=False)
    axis.grid(True, color=SLATE_LIGHT)

    axis = axes[1, 1]
    axis.set_xlim(-1.6, 1.6)
    axis.set_ylim(-1.35, 1.35)
    axis.set_aspect("equal")
    axis.axis("off")
    axis.set_title("4. Map view: the photo's own North at the view centre\n(northBearingOnImage, North-up by default)")
    photo_north = math.radians(-112)
    photo = np.array([[-1, -0.7], [1, -0.7], [1, 0.7], [-1, 0.7]]) * 0.62
    turn = -photo_north  # bearing that makes North point up
    rotation_matrix = np.array([[math.cos(turn), math.sin(turn)], [-math.sin(turn), math.cos(turn)]])
    for shape, color, offset_x, label in [(photo, PAPER_CREAM, -0.8, "upright photo (map direction, bearing 0°)"),
                                          (photo @ rotation_matrix.T, "#DCFCE7", 0.8, "turned North-up (bearing −α)")]:
        shifted = shape + np.array([offset_x, 0])
        axis.add_patch(Polygon(shifted, closed=True, fc=color, ec=SLATE_INK))
        axis.text(offset_x, -1.25, label, ha="center", fontsize=8)
    up_photo = np.array([math.sin(photo_north), -math.cos(photo_north)])
    for start, direction, label_position, text in [((-0.8, 0), np.array([up_photo[0], -up_photo[1]]), (-0.8, -0.62), "N at α ≈ −112°"),
                                                   ((0.8, 0), np.array([0, 1]), (0.88, 0.22), "N up")]:
        axis.annotate("", xy=(start[0] + 0.5 * direction[0], start[1] + 0.5 * direction[1]), xytext=start,
                      arrowprops=dict(arrowstyle="-|>", color=CORAL_NORTH, lw=2.2))
        axis.text(*label_position, text, color=CORAL_NORTH, fontsize=8.5, ha="center" if label_position[0] < 0 else "left",
                  va="center", weight="bold")
    axis.text(0, 1.18, "needle = bearing + α  ·  tap: ease to −α  ·  double tap: lock (re-applied after every pan)",
              ha="center", fontsize=8, color=SLATE_INK)
    figure.tight_layout()
    save_figure(figure, "pinch_rotation.png")


# --------------------------------------------------------------------------------------------
# Computer vision pipeline on a synthetic signboard
# --------------------------------------------------------------------------------------------


def zhang_suen_thinning(mask: np.ndarray) -> np.ndarray:
    """Zhang-Suen parallel thinning, the algorithm of `thinMask` in web/js/skeleton-graph.js."""
    skeleton = mask.copy().astype(np.uint8)
    changed = True
    while changed:
        changed = False
        for sub_iteration in range(2):
            padded = np.pad(skeleton, 1)
            p2, p3, p4 = padded[:-2, 1:-1], padded[:-2, 2:], padded[1:-1, 2:]
            p5, p6, p7 = padded[2:, 2:], padded[2:, 1:-1], padded[2:, :-2]
            p8, p9 = padded[1:-1, :-2], padded[:-2, :-2]
            neighbours = [p2, p3, p4, p5, p6, p7, p8, p9]
            count = sum(n.astype(int) for n in neighbours)
            sequence = neighbours + [p2]
            transitions = sum(((sequence[k] == 0) & (sequence[k + 1] == 1)).astype(int) for k in range(8))
            if sub_iteration == 0:
                condition = (p2 * p4 * p6 == 0) & (p4 * p6 * p8 == 0)
            else:
                condition = (p2 * p4 * p8 == 0) & (p2 * p6 * p8 == 0)
            delete = (skeleton == 1) & (count >= 2) & (count <= 6) & (transitions == 1) & condition
            if delete.any():
                skeleton[delete] = 0
                changed = True
    return skeleton.astype(bool)


def binary_dilate(mask: np.ndarray, radius: int) -> np.ndarray:
    result = np.zeros_like(mask)
    height, width = mask.shape
    padded = np.pad(mask, radius)
    for dy in range(-radius, radius + 1):
        for dx in range(-radius, radius + 1):
            if dx * dx + dy * dy <= radius * radius:
                result |= padded[radius + dy: radius + dy + height, radius + dx: radius + dx + width]
    return result


def binary_erode(mask: np.ndarray, radius: int) -> np.ndarray:
    return ~binary_dilate(~mask, radius)


def connected_components(mask: np.ndarray) -> np.ndarray:
    labels = np.zeros(mask.shape, dtype=int)
    current = 0
    height, width = mask.shape
    for start_y, start_x in zip(*np.nonzero(mask)):
        if labels[start_y, start_x]:
            continue
        current += 1
        stack = [(start_y, start_x)]
        labels[start_y, start_x] = current
        while stack:
            y, x = stack.pop()
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    ny, nx = y + dy, x + dx
                    if 0 <= ny < height and 0 <= nx < width and mask[ny, nx] and not labels[ny, nx]:
                        labels[ny, nx] = current
                        stack.append((ny, nx))
    return labels


def ramer_douglas_peucker(points: np.ndarray, tolerance: float) -> np.ndarray:
    if len(points) < 3:
        return points
    start, end = points[0], points[-1]
    chord = end - start
    chord_length = np.hypot(*chord)
    if chord_length < 1e-12:
        distances = np.hypot(*(points - start).T)
    else:
        distances = np.abs(chord[0] * (points[:, 1] - start[1]) - chord[1] * (points[:, 0] - start[0])) / chord_length
    split = int(np.argmax(distances))
    if distances[split] > tolerance:
        left = ramer_douglas_peucker(points[: split + 1], tolerance)
        right = ramer_douglas_peucker(points[split:], tolerance)
        return np.vstack([left[:-1], right])
    return np.vstack([start, end])


def skeleton_to_graph(skeleton: np.ndarray):
    """Nodes at skeleton pixels of degree ≠ 2 (clustered), edges = pixel chains between them."""
    height, width = skeleton.shape
    offsets = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)]

    def neighbours(y, x):
        return [(y + dy, x + dx) for dy, dx in offsets if 0 <= y + dy < height and 0 <= x + dx < width and skeleton[y + dy, x + dx]]

    special = np.zeros_like(skeleton)
    for y, x in zip(*np.nonzero(skeleton)):
        if len(neighbours(y, x)) != 2:
            special[y, x] = True
    cluster_labels = connected_components(special)
    node_positions = {}
    for label in range(1, cluster_labels.max() + 1):
        ys, xs = np.nonzero(cluster_labels == label)
        node_positions[label] = (xs.mean(), ys.mean())
    visited_steps = set()
    edges = []
    for y, x in zip(*np.nonzero(special)):
        start_node = cluster_labels[y, x]
        for neighbour in neighbours(y, x):
            if special[neighbour] or ((y, x), neighbour) in visited_steps:
                continue
            chain = [(x, y)]
            previous, current = (y, x), neighbour
            while True:
                visited_steps.add((previous, current))
                visited_steps.add((current, previous))
                chain.append((current[1], current[0]))
                if special[current]:
                    break
                following = [n for n in neighbours(*current) if n != previous and (current, n) not in visited_steps]
                if not following:
                    break
                previous, current = current, following[0]
            if special[current] and cluster_labels[current] != start_node or len(chain) > 6:
                end_node = cluster_labels[current] if special[current] else None
                edges.append((start_node, end_node, np.array(chain, dtype=float)))
    return node_positions, edges


def dijkstra_path(adjacency: dict, source, target):
    distances = {source: 0.0}
    previous = {}
    heap = [(0.0, source)]
    while heap:
        distance, node = heapq.heappop(heap)
        if node == target:
            break
        if distance > distances.get(node, math.inf):
            continue
        for neighbour, weight, edge_index in adjacency.get(node, []):
            candidate = distance + weight
            if candidate < distances.get(neighbour, math.inf):
                distances[neighbour] = candidate
                previous[neighbour] = (node, edge_index)
                heapq.heappush(heap, (candidate, neighbour))
    path_edges = []
    node = target
    while node in previous:
        node, edge_index = previous[node]
        path_edges.append(edge_index)
    return list(reversed(path_edges)), distances.get(target, math.inf)


def render_synthetic_signboard(width=320, height=240) -> np.ndarray:
    """An RGB float image of a park signboard: title, legend table, park fill, pale walkways, labels, pond."""
    image = np.ones((height, width, 3)) * np.array([0.93, 0.91, 0.85])
    yy, xx = np.mgrid[0:height, 0:width]
    random = np.random.default_rng(3)
    image[8:30, 14:190] = [0.20, 0.30, 0.45]  # title banner
    for column in range(20, 185, 9):  # title glyphs
        image[13:25, column:column + 5] = [0.95, 0.95, 0.95]
    image[40:200, 238:312] = [0.97, 0.97, 0.96]  # facility table
    for row in range(48, 196, 12):
        image[row:row + 2, 242:308] = [0.35, 0.35, 0.35]
        image[row + 4:row + 8, 246:290] = [0.25, 0.25, 0.25]
    park = ((xx - 120) / 102) ** 2 + ((yy - 140) / 82) ** 2 < 1
    image[park] = [0.55, 0.78, 0.62]
    pond = ((xx - 150) / 26) ** 2 + ((yy - 165) / 16) ** 2 < 1
    image[pond] = [0.50, 0.70, 0.90]
    walkways = np.zeros((height, width), bool)
    for t in np.linspace(0, 2 * np.pi, 900):
        cx, cy = 120 + 72 * np.cos(t), 140 + 55 * np.sin(t)
        walkways |= (xx - cx) ** 2 + (yy - cy) ** 2 <= 9
    for t in np.linspace(0, 1, 500):
        for cx, cy in [(48 + 72 * t, 140), (120, 85 + 110 * t * 0.55), (175 + 40 * t, 105 - 40 * t)]:
            walkways |= (xx - cx) ** 2 + (yy - cy) ** 2 <= 7
    walkways &= park & ~pond
    image[walkways] = [0.80, 0.90, 0.83]  # pale walkways (low contrast against the fill)
    for label_x, label_y in [(60, 112), (150, 72), (184, 150), (96, 192)]:
        for glyph in range(4):
            image[label_y:label_y + 6, label_x + glyph * 5: label_x + glyph * 5 + 3] = [0.18, 0.18, 0.18]
    image += random.normal(0, 0.015, image.shape)
    return np.clip(image, 0, 1)


def figure_cv_pipeline() -> None:
    image = render_synthetic_signboard()
    height, width, _ = image.shape
    red, green, blue = image[..., 0], image[..., 1], image[..., 2]
    # Chroma toward the park fill's hue (green over the mean of red and blue): the cream paper,
    # the title banner and the grey table have almost none.
    greenness = green - (red + blue) / 2
    artwork = greenness > 0.07
    artwork = binary_erode(binary_dilate(artwork, 4), 4)  # closing
    labels = connected_components(artwork)
    largest = np.argmax(np.bincount(labels.ravel())[1:]) + 1
    artwork = labels == largest
    filled = artwork.copy()
    outside = connected_components(~artwork)
    for label in range(1, outside.max() + 1):
        region = outside == label
        ys, xs = np.nonzero(region)
        if not (ys.min() == 0 or xs.min() == 0 or ys.max() == height - 1 or xs.max() == width - 1):
            filled |= region  # fill holes (the pond, the labels)
    lightness = (red + green + blue) / 3
    fill_level = np.median(lightness[filled])
    trail_mask = filled & (lightness > fill_level + 0.08) & (blue < 0.86)
    trail_mask = binary_dilate(binary_erode(trail_mask, 1), 1)  # opening removes specks
    trail_labels = connected_components(trail_mask)
    sizes = np.bincount(trail_labels.ravel())
    trail_mask = np.isin(trail_labels, [index for index, size in enumerate(sizes) if index and size > 40])
    skeleton = zhang_suen_thinning(trail_mask)
    nodes, edges = skeleton_to_graph(skeleton)

    figure, axes = plt.subplots(1, 5, figsize=(17.5, 3.9))
    axes[0].imshow(image)
    axes[0].set_title("1. Photo of the signboard")
    axes[1].imshow(image * 0.35 + 0.65)
    axes[1].imshow(np.ma.masked_where(~filled, filled), cmap="Greens", alpha=0.55, vmin=0, vmax=1.4)
    axes[1].set_title("2. Map artwork mask\n(fill chroma, closing, holes filled;\ntitle & table excluded)")
    axes[2].imshow(~trail_mask, cmap="gray")
    axes[2].set_title("3. Binary walkway mask\n(lighter than the fill, opened,\nsmall components dropped)")
    axes[3].imshow(~trail_mask * 0.15 + 0.85, cmap="gray", vmin=0, vmax=1)
    skeleton_y, skeleton_x = np.nonzero(skeleton)
    axes[3].plot(skeleton_x, skeleton_y, ",", color=SLATE_DEEP)
    axes[3].plot(skeleton_x, skeleton_y, "s", color=SLATE_DEEP, ms=0.9)
    axes[3].set_title("4. Zhang–Suen skeleton\n(1 px medial axis, topology kept)")
    axis = axes[4]
    axis.imshow(image * 0.3 + 0.7)
    adjacency: dict = {}
    simplified_edges = []
    for edge_index, (start_node, end_node, chain) in enumerate(edges):
        simplified = ramer_douglas_peucker(chain, 1.2)
        simplified_edges.append(simplified)
        length = float(np.sum(np.hypot(*np.diff(chain, axis=0).T)))
        if end_node is not None:
            adjacency.setdefault(start_node, []).append((end_node, length, edge_index))
            adjacency.setdefault(end_node, []).append((start_node, length, edge_index))
        axis.plot(simplified[:, 0], simplified[:, 1], color=SLATE_INK, lw=1.4)
        axis.plot(simplified[:, 0], simplified[:, 1], ".", color=SLATE_INK, ms=2.5)
    for node, (node_x, node_y) in nodes.items():
        axis.plot(node_x, node_y, "o", color="white", mec=SLATE_DEEP, ms=4)
    pois = {"Gate": (40, 132), "Cafe": (205, 62), "Garden": (122, 205)}
    snapped_nodes = {}
    for name, (poi_x, poi_y) in pois.items():
        best = None
        for edge_index, polyline in enumerate(simplified_edges):
            for start, end in zip(polyline[:-1], polyline[1:]):
                segment = end - start
                parameter = np.clip(np.dot([poi_x, poi_y] - start, segment) / max(np.dot(segment, segment), 1e-9), 0, 1)
                projection = start + parameter * segment
                distance = np.hypot(*(projection - [poi_x, poi_y]))
                if best is None or distance < best[0]:
                    best = (distance, projection, edge_index)
        _, projection, edge_index = best
        axis.plot([poi_x, projection[0]], [poi_y, projection[1]], ls=(0, (2, 1.5)), color=ACCENT_TEAL, lw=1.2)
        axis.plot(poi_x, poi_y, "o", color=ACCENT_CYAN, mec=SLATE_DEEP, ms=6)
        axis.text(poi_x + 3, poi_y - 4, name, fontsize=7, weight="bold", color=SLATE_DEEP)
        start_node, end_node, _ = edges[edge_index]
        snapped_nodes[name] = start_node
    route_edges, _ = dijkstra_path(adjacency, snapped_nodes["Gate"], snapped_nodes["Cafe"])
    for edge_index in route_edges:
        polyline = simplified_edges[edge_index]
        axis.plot(polyline[:, 0], polyline[:, 1], color=ACCENT_CYAN, lw=5, alpha=0.5)
        axis.plot(polyline[:, 0], polyline[:, 1], color="white", lw=1.6)
    axis.set_title(f"5. Graph: {len(nodes)} nodes, {len(edges)} edges (RDP 1.2 px),\nPOIs snapped (perpendicular), Dijkstra Gate → Cafe")
    for axis in axes:
        axis.set_xticks([])
        axis.set_yticks([])
    for column in range(4):
        figure.add_artist(FancyArrowPatch((0.193 + column * 0.1995, 0.5), (0.207 + column * 0.1995, 0.5), transform=figure.transFigure,
                                          arrowstyle="-|>", mutation_scale=16, color=ACCENT_CYAN, lw=2))
    figure.tight_layout(w_pad=2.2)
    save_figure(figure, "cv_pipeline.png")


def figure_morphology() -> None:
    """Opening, closing, distance transform, thinning and RDP on a tiny mask."""
    random = np.random.default_rng(5)
    height, width = 70, 110
    yy, xx = np.mgrid[0:height, 0:width]
    road = np.abs(yy - (35 + 12 * np.sin(xx / 16))) < 6
    road |= (np.abs(xx - 78) < 5) & (yy > 35)
    noisy = road.copy()
    noisy[random.random(road.shape) < 0.04] = False  # pinholes
    for _ in range(14):  # text specks
        y, x = random.integers(4, height - 4), random.integers(4, width - 4)
        noisy[y:y + 2, x:x + 2] = True
    opened = binary_dilate(binary_erode(noisy, 1), 1)
    closed = binary_erode(binary_dilate(opened, 2), 2)
    distance = np.zeros(closed.shape)
    background = np.argwhere(~closed)
    for y, x in zip(*np.nonzero(closed)):
        distance[y, x] = np.min(np.hypot(background[:, 0] - y, background[:, 1] - x))
    skeleton = zhang_suen_thinning(closed)
    figure, axes = plt.subplots(1, 5, figsize=(17, 3.0))
    for axis, data, title, cmap in [(axes[0], noisy, "noisy mask\n(pinholes + 2 px text specks)", "gray_r"),
                                    (axes[1], opened, "opening  M ∘ B = (M ⊖ B) ⊕ B\nspecks gone", "gray_r"),
                                    (axes[2], closed, "closing  M • B = (M ⊕ B) ⊖ B\npinholes sealed", "gray_r"),
                                    (axes[3], distance, "Euclidean distance to background\n(crest = medial axis, value = half-width)", "magma")]:
        axis.imshow(data, cmap=cmap)
        axis.set_title(title, fontsize=9)
    axes[4].imshow(closed, cmap="Greys", alpha=0.25)
    skeleton_y, skeleton_x = np.nonzero(skeleton)
    axes[4].plot(skeleton_x, skeleton_y, "s", ms=1.2, color=SLATE_DEEP)
    centreline = 35 + 12 * np.sin(skeleton_x / 16)
    on_main = np.abs(skeleton_y - centreline) < 5
    on_stub = ~on_main & (np.abs(skeleton_x - 78) < 5) & (skeleton_y > centreline)
    main_branch = np.array(sorted(zip(skeleton_x[on_main], skeleton_y[on_main])), dtype=float)
    stub_branch = np.array(sorted(zip(skeleton_y[on_stub], skeleton_x[on_stub])), dtype=float)[:, ::-1]
    vertex_count = 0
    for branch in (main_branch, stub_branch):  # a junction splits the skeleton into branches; RDP runs per branch
        simplified = ramer_douglas_peucker(branch, 2.0)
        vertex_count += len(simplified)
        axes[4].plot(simplified[:, 0], simplified[:, 1], "-o", color=CORAL_NORTH, ms=3, lw=1.5)
    axes[4].set_title(f"Zhang–Suen skeleton + RDP per branch (ε = 2 px):\n{len(skeleton_x)} pixels → {vertex_count} vertices", fontsize=9)
    for axis in axes:
        axis.set_xticks([])
        axis.set_yticks([])
    figure.tight_layout()
    save_figure(figure, "morphology_thinning.png")


def figure_ridge_scale_space() -> None:
    """Scale-normalised second derivative σ²·(−I″) finds thin lines at small σ and wide bands at large σ."""
    positions = np.arange(0, 400, 0.5)
    profile = np.zeros_like(positions)
    profile += 1.0 * (np.abs(positions - 100) <= 1.5)  # 3 px hairline trail
    profile += 1.0 * (np.abs(positions - 270) <= 12)  # 24 px ski-run band
    scales = [1.2, 2.0, 3.2, 5.0, 8.0, 12.0]
    figure, (top, bottom) = plt.subplots(2, 1, figsize=(11.5, 5.6), sharex=True, gridspec_kw={"height_ratios": [1, 2]})
    top.fill_between(positions, profile, color=GPS_EMERALD, alpha=0.5, step="mid")
    top.set_ylabel("ink I(x)")
    top.set_title("A 3 px trail and a 24 px slope band — which scale sees what?")
    colors = plt.cm.viridis(np.linspace(0, 0.9, len(scales)))
    best = np.zeros_like(positions)
    for sigma, color in zip(scales, colors):
        kernel_x = np.arange(-6 * sigma, 6 * sigma + 0.5, 0.5)
        second_derivative = (kernel_x ** 2 / sigma ** 4 - 1 / sigma ** 2) * np.exp(-kernel_x ** 2 / (2 * sigma ** 2)) / (math.sqrt(2 * math.pi) * sigma)
        response = -np.convolve(profile, second_derivative, mode="same") * 0.5 * sigma ** 2
        best = np.maximum(best, response)
        bottom.plot(positions, response, color=color, lw=1.3, label=f"σ = {sigma}")
    bottom.plot(positions, best, color=CORAL_NORTH, lw=2.2, ls="--", label="max over σ (what classical.rs keeps)")
    bottom.axhline(0, color=SLATE_MUTED, lw=0.7)
    bottom.set_xlabel("position across the strokes (px)")
    bottom.set_ylabel("σ² · max(0, −λ)")
    bottom.legend(ncol=4, fontsize=7.5)
    bottom.grid(True, color=SLATE_LIGHT)
    figure.tight_layout()
    save_figure(figure, "ridge_scale_space.png")


# --------------------------------------------------------------------------------------------
# Rectification: homography + thin-plate spline
# --------------------------------------------------------------------------------------------


def thin_plate_fit(centers: np.ndarray, values: np.ndarray):
    count = len(centers)
    distances = np.linalg.norm(centers[:, None, :] - centers[None, :, :], axis=2)
    with np.errstate(divide="ignore", invalid="ignore"):
        kernel = np.where(distances > 1e-12, distances ** 2 * np.log(distances), 0.0)
    polynomial = np.hstack([np.ones((count, 1)), centers])
    system = np.zeros((count + 3, count + 3))
    system[:count, :count] = kernel
    system[:count, count:] = polynomial
    system[count:, :count] = polynomial.T
    right = np.vstack([values, np.zeros((3, 2))])
    solution = np.linalg.solve(system, right)
    weights, affine = solution[:count], solution[count:]

    def evaluate(points):
        point_distances = np.linalg.norm(points[:, None, :] - centers[None, :, :], axis=2)
        with np.errstate(divide="ignore", invalid="ignore"):
            point_kernel = np.where(point_distances > 1e-12, point_distances ** 2 * np.log(point_distances), 0.0)
        return point_kernel @ weights + np.hstack([np.ones((len(points), 1)), points]) @ affine

    return evaluate


def figure_rectification() -> None:
    random = np.random.default_rng(13)
    homography_true = np.array([[420, -160, 640], [40, -260, 520], [0.10, 0.32, 1.0]])

    def true_photo(plane_km):
        base = apply_homography(homography_true, plane_km)
        relief = 38 * np.exp(-((plane_km[:, 0] - 0.4) ** 2 + (plane_km[:, 1] - 0.3) ** 2) / 0.08)
        return base + np.stack([0.4 * relief, -relief], axis=1)  # a mountain bulges the painting

    pins = random.uniform([-0.6, -0.5], [1.1, 0.9], size=(13, 2))
    pins_photo = true_photo(pins)
    homography_fit = fit_homography_dlt(pins, pins_photo)
    residuals = pins_photo - apply_homography(homography_fit, pins)
    spline = thin_plate_fit(pins, residuals)

    def fitted_photo(plane_km):
        return apply_homography(homography_fit, plane_km) + spline(plane_km)

    figure, axes = plt.subplots(1, 3, figsize=(15, 4.8))
    lines = np.linspace(-0.7, 1.2, 11)
    dense = np.linspace(-0.7, 1.2, 80)
    axes[0].set_title("Ground plane (km, east/north)\nwith 13 pins (lift stations)")
    for value in lines:
        axes[0].plot([value, value], [-0.7, 1.2], color=SLATE_LIGHT)
        axes[0].plot([-0.7, 1.2], [value, value], color=SLATE_LIGHT)
    axes[0].plot(pins[:, 0], pins[:, 1], "v", color=AMBER_PIN, mec=SLATE_DEEP, ms=8)
    axes[0].set_aspect("equal")
    axes[0].set_xlabel("east (km)")
    axes[0].set_ylabel("north (km)")
    for axis, model, title in [(axes[1], lambda p: apply_homography(homography_fit, p), "Least-squares homography only"),
                               (axes[2], fitted_photo, "Homography + thin-plate spline\n(interpolates every pin exactly)")]:
        for value in lines:
            for line in (np.stack([np.full_like(dense, value), dense], 1), np.stack([dense, np.full_like(dense, value)], 1)):
                truth = true_photo(line)
                axis.plot(truth[:, 0], truth[:, 1], color=SLATE_MUTED, lw=0.8)
                fitted = model(line)
                axis.plot(fitted[:, 0], fitted[:, 1], color=ACCENT_CYAN, lw=1.0)
        predicted = model(pins)
        errors = np.linalg.norm(predicted - pins_photo, axis=1)
        axis.plot(pins_photo[:, 0], pins_photo[:, 1], "v", color=AMBER_PIN, mec=SLATE_DEEP, ms=8, zorder=4)
        for start, end in zip(pins_photo, predicted):
            axis.annotate("", end, start, arrowprops=dict(arrowstyle="->", color=CORAL_NORTH, lw=1.2))
        axis.set_title(f"{title}\npin error RMS {np.sqrt(np.mean(errors ** 2)):.2f} px, max {errors.max():.2f} px")
        axis.invert_yaxis()
        axis.set_aspect("equal")
        axis.set_xlabel("photo x (px)")
    figure.suptitle("Backward model of src/rectify.rs: plane → photo. Grey: true painting (perspective + a mountain bulge); "
                    "cyan: fitted model; red arrows: miss at each pin", fontsize=10)
    figure.tight_layout()
    save_figure(figure, "rectification.png")


# --------------------------------------------------------------------------------------------
# Routing: projection, origin snapping, Dijkstra, path filters
# --------------------------------------------------------------------------------------------


def figure_routing() -> None:
    figure, axes = plt.subplots(1, 3, figsize=(15.5, 4.9))

    axis = axes[0]
    start, end, query = np.array([0.1, 0.2]), np.array([0.9, 0.55]), np.array([0.45, 0.75])
    segment = end - start
    parameter = np.clip(np.dot(query - start, segment) / np.dot(segment, segment), 0, 1)
    projection = start + parameter * segment
    axis.plot(*zip(start, end), color=SLATE_INK, lw=3)
    axis.plot(*start, "o", color="white", mec=SLATE_DEEP, ms=9)
    axis.plot(*end, "o", color="white", mec=SLATE_DEEP, ms=9)
    axis.text(*(start + [-0.05, -0.08]), "p_k", fontsize=10, weight="bold")
    axis.text(*(end + [0.0, -0.08]), "p_{k+1}", fontsize=10, weight="bold")
    axis.plot(*query, "o", color=GPS_EMERALD, mec=SLATE_DEEP, ms=11)
    axis.text(*(query + [0.03, 0.03]), "q (noisy GPS fix / POI)", fontsize=9)
    axis.plot(*zip(query, projection), ls="--", color=GPS_EMERALD, lw=1.6)
    axis.plot(*projection, "D", color=ACCENT_CYAN, mec=SLATE_DEEP, ms=8)
    axis.text(*(projection + [0.03, -0.1]), f"x = p_k + t·(p_{{k+1}} − p_k)\nt = clamp(⟨q−p_k, d⟩/|d|², 0, 1) = {parameter:.2f}", fontsize=8.5)
    axis.set_xlim(0, 1.05)
    axis.set_ylim(0, 1)
    axis.set_aspect("equal")
    axis.set_title("1. Perpendicular projection onto a segment\n(merge.rs, poi_snap.rs, routing.rs)")
    axis.set_xticks([])
    axis.set_yticks([])

    axis = axes[1]
    roads = {"A": [(0.05, 0.2), (0.95, 0.25)], "B": [(0.15, 0.85), (0.9, 0.7)], "C": [(0.6, 0.25), (0.6, 0.7)]}
    goal = (0.9, 0.7)
    user = np.array([0.32, 0.5])
    for name, (road_start, road_end) in roads.items():
        axis.plot(*zip(road_start, road_end), color=SLATE_INK, lw=3)
    candidates = []
    for name, (road_start, road_end) in roads.items():
        road_start, road_end = np.array(road_start), np.array(road_end)
        direction = road_end - road_start
        parameter = np.clip(np.dot(user - road_start, direction) / np.dot(direction, direction), 0, 1)
        entry = road_start + parameter * direction
        candidates.append((name, entry, np.hypot(*(entry - user))))
    for name, entry, distance in candidates:
        axis.plot(*zip(user, entry), ls=(0, (3, 2)), color=GPS_EMERALD, lw=1.4)
        axis.plot(*entry, "D", color=ACCENT_CYAN, mec=SLATE_DEEP, ms=7)
        axis.text(entry[0] + 0.02, entry[1] + 0.02, f"gps-snap ({name})\nweight 2×{distance * 1000:.0f} m", fontsize=7.5)
    axis.plot(*user, "o", color=GPS_EMERALD, mec=SLATE_DEEP, ms=13)
    axis.text(user[0] - 0.24, user[1] - 0.1, "virtual 'user' node\n(exact GPS fix)", fontsize=8)
    axis.plot(*goal, "*", color=ORANGE_LIFT, mec=SLATE_DEEP, ms=16)
    axis.text(goal[0] - 0.08, goal[1] + 0.06, "B (goal POI)", fontsize=8, weight="bold")
    axis.set_xlim(0, 1.05)
    axis.set_ylim(0, 1)
    axis.set_aspect("equal")
    axis.set_title("2. Origin snapping: candidate entries on the 6 nearest\ngoal-reachable roads; Dijkstra picks one")
    axis.set_xticks([])
    axis.set_yticks([])

    axis = axes[2]
    node_positions = {"Lodge": (0.1, 0.15), "J1": (0.35, 0.35), "J2": (0.6, 0.2), "J3": (0.45, 0.65), "J4": (0.8, 0.5), "Lift top": (0.75, 0.9)}
    graph_edges = [("Lodge", "J1", "beginner"), ("J1", "J2", "beginner"), ("J1", "J3", "expert"), ("J2", "J4", "beginner"),
                   ("J3", "Lift top", "expert"), ("J4", "Lift top", "intermediate"), ("Lodge", "Lift top", "lift")]
    colors = {"beginner": GPS_EMERALD, "intermediate": CORAL_NORTH, "expert": SLATE_DEEP, "lift": ORANGE_LIFT}
    adjacency: dict = {}
    for index, (first, second, grade) in enumerate(graph_edges):
        length = math.dist(node_positions[first], node_positions[second]) * 1000
        allowed = grade == "beginner" or grade == "intermediate"
        axis.plot(*zip(node_positions[first], node_positions[second]), color=colors[grade], lw=3.2 if allowed else 2,
                  ls="-" if grade != "lift" else (0, (4, 2)), alpha=1.0 if allowed else 0.35)
        # The long lift crosses J1–J3 near its middle: its label sits a third of the way up instead.
        label_fraction = 0.3 if grade == "lift" else 0.5
        label_position = np.array(node_positions[first]) * (1 - label_fraction) + np.array(node_positions[second]) * label_fraction
        axis.text(*label_position, f"{length:.0f} m", fontsize=7, color=SLATE_INK, ha="center",
                  bbox=dict(boxstyle="round,pad=0.15", fc="white", ec="none", alpha=0.8))
        if allowed:
            adjacency.setdefault(first, []).append((second, length, index))
            adjacency.setdefault(second, []).append((first, length, index))
    route, total = dijkstra_path(adjacency, "Lodge", "Lift top")
    for index in route:
        first, second, _ = graph_edges[index]
        axis.plot(*zip(node_positions[first], node_positions[second]), color=ACCENT_CYAN, lw=8, alpha=0.35, zorder=0)
    for name, position in node_positions.items():
        axis.plot(*position, "o", color="white", mec=SLATE_DEEP, ms=9)
        axis.text(position[0] + 0.03, position[1] - 0.05, name, fontsize=8, weight="bold")
    legend_handles = [Line2D([], [], color=GPS_EMERALD, lw=3, label="beginner"),
                      Line2D([], [], color=CORAL_NORTH, lw=3, label="intermediate"),
                      Line2D([], [], color=SLATE_DEEP, lw=2, alpha=0.35, label="expert (pruned)"),
                      Line2D([], [], color=ORANGE_LIFT, lw=2, ls=(0, (4, 2)), alpha=0.35, label="lift (pruned)"),
                      Line2D([], [], color=ACCENT_CYAN, lw=7, alpha=0.35, label="shortest allowed route")]
    axis.legend(handles=legend_handles, fontsize=6.5, loc="upper left", frameon=False)
    axis.set_xlim(0, 1.05)
    axis.set_ylim(0, 1.02)
    axis.set_aspect("equal")
    axis.set_title(f"3. Filter {{difficulty: [beginner, intermediate]}}:\nexpert runs and the lift pruned, Dijkstra = {total:.0f} m")
    axis.set_xticks([])
    axis.set_yticks([])
    figure.tight_layout()
    save_figure(figure, "routing_snapping.png")


# --------------------------------------------------------------------------------------------
# GNSS accuracy circles and signal
# --------------------------------------------------------------------------------------------


def figure_gnss() -> None:
    random = np.random.default_rng(17)
    sigma = 4.0
    fixes = random.normal(0, sigma, size=(1500, 2))
    radii = {"CEP 50 %  (1.1774σ)": 1.1774 * sigma, "68 % (1.5096σ) = Android accuracy (WebView)": 1.5096 * sigma,
             "95 % (2.4477σ)": 2.4477 * sigma}
    figure, axes = plt.subplots(1, 3, figsize=(15.5, 4.6), gridspec_kw={"width_ratios": [1, 1.15, 1.05]})
    axis = axes[0]
    axis.plot(fixes[:, 0], fixes[:, 1], ".", color=SLATE_MUTED, ms=2)
    for (label, radius), color in zip(radii.items(), [GPS_EMERALD, ACCENT_CYAN, CORAL_NORTH]):
        inside = np.mean(np.hypot(fixes[:, 0], fixes[:, 1]) <= radius) * 100
        axis.add_patch(Circle((0, 0), radius, fill=False, color=color, lw=2, label=f"{label}: {inside:.1f} % of fixes"))
    axis.plot(0, 0, "+", color=SLATE_DEEP, ms=12)
    axis.set_aspect("equal")
    axis.set_xlim(-16, 16)
    axis.set_ylim(-16, 16)
    axis.set_xlabel("east error (m)")
    axis.set_ylabel("north error (m)")
    axis.set_title(f"1500 fixes, σ = {sigma:.0f} m per axis")
    axis.legend(fontsize=7, loc="lower left")

    axis = axes[1]
    radius_axis = np.linspace(0, 4, 400)
    axis.plot(radius_axis, 1 - np.exp(-radius_axis ** 2 / 2), color=SLATE_DEEP, lw=2, label="P(r ≤ R) = 1 − exp(−R²/2σ²)")
    axis.plot(radius_axis, radius_axis * np.exp(-radius_axis ** 2 / 2), color=ACCENT_TEAL, lw=2, label="Rayleigh pdf (σ = 1)")
    for (label, radius), color, probability in zip(radii.items(), [GPS_EMERALD, ACCENT_CYAN, CORAL_NORTH], [0.5, 0.68, 0.95]):
        axis.plot([radius / sigma, radius / sigma], [0, probability], color=color, ls="--")
        axis.plot([0, radius / sigma], [probability, probability], color=color, ls="--")
        axis.text(radius / sigma + 0.05, probability - 0.06, f"{radius / sigma:.4f}σ", color=color, fontsize=8, weight="bold")
    axis.set_xlabel("R / σ")
    axis.set_ylabel("probability")
    axis.set_title("Radial error is Rayleigh: the circle radii")
    axis.legend(fontsize=7.5, loc="center right")
    axis.grid(True, color=SLATE_LIGHT)

    axis = axes[2]
    constellations = ["GPS", "GALILEO", "GLONASS", "BEIDOU", "QZSS"]
    in_view = np.array([10, 8, 7, 9, 3])
    used = np.array([8, 6, 4, 5, 2])
    mean_snr = np.array([38.4, 36.1, 31.7, 33.9, 40.2])
    positions = np.arange(len(constellations))
    axis.bar(positions - 0.2, in_view, 0.4, color=SLATE_LIGHT, edgecolor=SLATE_INK, label="inView")
    axis.bar(positions + 0.2, used, 0.4, color=GPS_EMERALD, label="usedInFix")
    for position, snr in zip(positions, mean_snr):
        axis.text(position, max(in_view) + 0.6, f"{snr:.1f}\ndB-Hz", ha="center", fontsize=7.5)
    axis.set_xticks(positions)
    axis.set_xticklabels(constellations, fontsize=8)
    axis.set_ylim(0, 14.5)
    axis.set_ylabel("satellites")
    axis.set_title(f"GnssStatus payload (illustrative): Sats: {used.sum()}/{in_view.sum()}\nmean C/N₀ per constellation")
    axis.legend(fontsize=8, loc="upper right")
    figure.tight_layout()
    save_figure(figure, "gnss_accuracy.png")


# --------------------------------------------------------------------------------------------
# Architecture and sharing diagrams
# --------------------------------------------------------------------------------------------


def draw_box(axis, x, y, width, height, title, lines=(), face="white", edge=SLATE_INK, title_color=SLATE_DEEP):
    axis.add_patch(FancyBboxPatch((x, y), width, height, boxstyle="round,pad=0.12,rounding_size=0.25", fc=face, ec=edge, lw=1.3))
    axis.text(x + 0.18, y + height - 0.3, title, fontsize=9.2, weight="bold", va="top", color=title_color)
    for index, line in enumerate(lines):
        axis.text(x + 0.18, y + height - 0.78 - index * 0.36, line, fontsize=7.6, va="top", color=SLATE_INK)


def draw_arrow(axis, start, end, label="", color=SLATE_INK, style="-|>", curve=0.0, label_offset=(0, 0.15), dashed=False):
    axis.add_patch(FancyArrowPatch(start, end, arrowstyle=style, mutation_scale=13, color=color, lw=1.5,
                                   connectionstyle=f"arc3,rad={curve}", linestyle="--" if dashed else "-"))
    if label:
        axis.text((start[0] + end[0]) / 2 + label_offset[0], (start[1] + end[1]) / 2 + label_offset[1], label,
                  fontsize=7.4, ha="center", color=color, bbox=dict(boxstyle="round,pad=0.15", fc="white", ec="none", alpha=0.9))


def draw_route(axis, points, color=SLATE_INK, label="", label_position=None, dashed=False, label_align="center"):
    """Orthogonal arrow along `points` (last segment carries the arrow head)."""
    xs, ys = zip(*points)
    axis.plot(xs[:-1] + (xs[-1],), ys[:-1] + (ys[-1],), color=color, lw=1.6, ls="--" if dashed else "-", solid_capstyle="round")
    axis.add_patch(FancyArrowPatch(points[-2], points[-1], arrowstyle="-|>", mutation_scale=14, color=color, lw=1.6,
                                   linestyle="--" if dashed else "-"))
    if label and label_position:
        axis.text(*label_position, label, fontsize=7.6, ha=label_align, va="center", color=color,
                  bbox=dict(boxstyle="round,pad=0.18", fc="white", ec="none", alpha=0.95))


def figure_architecture() -> None:
    figure, axis = plt.subplots(figsize=(15, 9.6))
    axis.set_xlim(0, 30)
    axis.set_ylim(0, 19.2)
    axis.axis("off")
    axis.add_patch(FancyBboxPatch((0.3, 0.4), 15.6, 18.3, boxstyle="round,pad=0.1,rounding_size=0.5", fc="#F8FAFC", ec=SLATE_MUTED, lw=1.2, ls="--"))
    axis.text(0.7, 18.25, "Android phone (Capacitor 7 app)", fontsize=11, weight="bold", color=SLATE_DEEP)
    draw_box(axis, 0.8, 11.6, 9.0, 6.2, "WebView: https://localhost  (web/)",
             ["index.html + ios-glass.css (frosted-glass UI)", "Leaflet 1.9.4 + leaflet-rotate 0.2.8",
              "map-view.js · original-map-crs.js (Map | Sat)", "graph-api.js · route-sync.js · smart-search.js",
              "gps-telemetry.js ← navigator.geolocation", "http-client.js → CapacitorHttp (native)",
              "standalone-*.js + map-analysis-worker.js", "(on-device CV fallback, no RelateDB)",
              "share-ui.js → @capacitor/share"], face="#ECFEFF", edge=ACCENT_CYAN)
    draw_box(axis, 10.4, 14.2, 5.1, 3.6, "GnssStatusPlugin.java",
             ["registerGnssStatusCallback", "GnssSatelliteSummary:", "used / inView / mean C/N0",
              "notifyListeners('gnssStatus')"], face="#ECFDF5", edge=GPS_EMERALD)
    draw_box(axis, 10.4, 7.0, 5.1, 3.9, "Android system",
             ["GNSS chipset: GPS, GALILEO,", "GLONASS, BEIDOU, QZSS", "share sheet (ACTION_SEND)",
              "network_security_config:", "cleartext only to LAN hosts"], face="white")
    draw_box(axis, 0.8, 4.2, 9.0, 6.4, "Embedded TrailGraph server",
             ["libtrailgraph_server.so (same Rust binary)", "EmbeddedServer.java starts it on", "127.0.0.1:39731 (not on the LAN)",
              "axum routes /api/maps, /api/route, /cypher", "CV: classical → trace → solve → merge",
              "rectify.rs (3+ pins) · plan.rs (VLM client)", "RelateDB trailgraph.rl in filesDir"], face="#FEF3C7", edge=AMBER_PIN)
    draw_box(axis, 0.8, 0.9, 14.7, 2.7, "Permissions: INTERNET, ACCESS_FINE_LOCATION, ACCESS_COARSE_LOCATION",
             ["NEARBY_WIFI_DEVICES, BLUETOOTH*, CAMERA: tools:node=\"remove\"",
              "exactly one runtime prompt: the WebView's geolocation dialog"], face="white", edge=SLATE_MUTED)

    draw_box(axis, 17.2, 13.2, 6.0, 4.6, "LAN llama-server",
             ["OpenAI-compatible", "/v1/chat/completions", "gemma-3-12b-it-Q4_K_M + mmproj",
              "reasoning: {effort: none}", "temperature 0.1"], face="#FDF2F8", edge=CORAL_NORTH)
    draw_box(axis, 24.0, 13.2, 5.7, 4.6, "Desktop / LAN server",
             ["cargo run (axum, :3000;", "HTTPS :3443 self-signed)", "serves web/ to browsers", "own RelateDB trailgraph.rl",
              "same /api as the phone"], face="#FEF3C7", edge=AMBER_PIN)
    draw_box(axis, 17.2, 6.8, 6.0, 4.6, "Second phone",
             ["LocalSend / Quick Share", "receives .trailgraph.json", "TrailGraph Import:", "merge-only, never overwrites"], face="white")
    draw_box(axis, 24.0, 6.8, 5.7, 4.6, "Browser (laptop / phone)",
             ["same web/ modules,", "same origin as the server", "Sats: N/A (Web API)", "geolocation needs https://"], face="#ECFEFF", edge=ACCENT_CYAN)
    draw_box(axis, 17.2, 0.9, 12.5, 4.3, "Internet (optional)",
             ["Esri World Imagery tiles for the Sat view; CDN for Leaflet and fonts.",
              "The Map view (original photo) and every route work without it."], face="white", edge=SLATE_MUTED)

    draw_route(axis, [(5.3, 11.6), (5.3, 10.6)], label="JSON over CapacitorHttp", label_position=(7.6, 11.1))
    draw_route(axis, [(10.4, 16.0), (9.8, 16.0)], color=GPS_EMERALD, label="events", label_position=(10.1, 16.6))
    draw_route(axis, [(14.6, 10.9), (14.6, 14.2)], color=GPS_EMERALD, label="callback ~1 Hz", label_position=(13.1, 11.5))
    draw_route(axis, [(9.8, 13.4), (16.4, 13.4), (16.4, 14.2), (17.2, 14.2)], color=CORAL_NORTH,
               label="standalone VLM: photo / label strips", label_position=(12.6, 13.4))
    draw_route(axis, [(9.8, 5.2), (16.8, 5.2), (16.8, 15.0), (17.2, 15.0)], color=CORAL_NORTH,
               label="VLM_URL: plan + label strips", label_position=(12.9, 5.2))
    draw_route(axis, [(9.8, 12.3), (19.6, 12.3), (19.6, 11.4)], color=SLATE_INK,
               label="Export .trailgraph.json → share sheet → LocalSend", label_position=(13.0, 12.3))
    draw_route(axis, [(24.0, 15.5), (23.2, 15.5)], color=CORAL_NORTH)
    draw_route(axis, [(26.8, 13.2), (26.8, 11.4)], color=AMBER_PIN, label="HTTP(S)", label_position=(27.9, 12.3))
    draw_route(axis, [(17.2, 4.4), (15.9, 4.4)], color=SLATE_MUTED, dashed=True, label="tiles", label_position=(16.55, 3.9))
    draw_route(axis, [(26.8, 5.2), (26.8, 6.8)], color=SLATE_MUTED, dashed=True)
    axis.set_title("TrailGraph topology: one Rust backend, everywhere — embedded in the phone, or on a LAN machine", fontsize=12)
    save_figure(figure, "architecture.png")


def figure_share_merge() -> None:
    figure, axis = plt.subplots(figsize=(14, 2.75))
    axis.set_xlim(0, 28)
    axis.set_ylim(0, 5.4)
    axis.axis("off")
    draw_box(axis, 0.3, 0.75, 6.2, 3.55, "Phone A: Export",
             ["GET /api/maps/{id}/export", "share.rs export_map_bundle_entry:", ":MapRecord props (− image_path)",
              "+ every scoped node and", "relationship (:NEAR left out)", "+ image {mime, base64}"], face="#FEF3C7", edge=AMBER_PIN)
    draw_box(axis, 7.4, 0.75, 5.6, 3.55, "Transport",
             ["app: cache file +", "@capacitor/share → LocalSend", "browser: navigator.share({files})",
              "or download", "clipboard ≤ 900 KB (app)"], face="white")
    draw_box(axis, 13.9, 0.75, 6.0, 3.55, "Phone B: Import",
             ["POST /api/maps/import", "import_map_bundle_entry", "per entry, never deletes or", "overwrites local data",
              "then rebuilds :NEAR links"], face="#ECFEFF", edge=ACCENT_CYAN)
    draw_box(axis, 20.8, 3.35, 6.9, 1.15, "unknown map id", ["→ create as is"], face="#ECFDF5", edge=GPS_EMERALD)
    draw_box(axis, 20.8, 1.8, 6.9, 1.15, "same id + created_at + name", ["→ add only missing nodes / rels"], face="#ECFDF5", edge=GPS_EMERALD)
    draw_box(axis, 20.8, 0.25, 6.9, 1.15, "different map, id taken", ["→ {id}-import-N, ids rewritten"], face="#FDF2F8", edge=CORAL_NORTH)
    draw_arrow(axis, (6.5, 2.5), (7.4, 2.5))
    draw_arrow(axis, (13.0, 2.5), (13.9, 2.5))
    for target_y in (3.9, 2.35, 0.8):
        draw_arrow(axis, (19.9, 2.5), (20.8, target_y))
    axis.set_title("Offline map sharing: .trailgraph.json bundles and the merge-only import (idempotent: a second import adds nothing)", fontsize=11)
    save_figure(figure, "share_merge.png")


def figure_vlm_sanitize() -> None:
    """Hallucinated lattice POIs vs real label POIs, and the three coordinate spaces."""
    random = np.random.default_rng(23)
    figure, (left, right) = plt.subplots(1, 2, figsize=(13, 4.9), gridspec_kw={"width_ratios": [1.15, 1]})
    left.add_patch(Rectangle((0, 0), 1000, 1000, fc=PAPER_CREAM, ec=SLATE_INK))
    left.add_patch(Rectangle((80, 120), 760, 700, fc=PARK_GREEN, ec="none", alpha=0.5))
    left.add_patch(Rectangle((80, 20), 600, 70, fc=SLATE_LIGHT, ec="none"))
    left.text(100, 62, "title", fontsize=8, color=SLATE_INK)
    real = random.uniform([140, 180], [800, 780], size=(9, 2))
    left.plot(real[:, 0], real[:, 1], "o", color=ACCENT_CYAN, mec=SLATE_DEEP, ms=8, label="POIs on printed labels (kept)")
    grid_columns = [200, 300, 500, 600, 700]  # column 400 skipped: the Niseko case
    grid_rows = [200, 330, 460, 590]
    lattice = np.array([[x, y] for x in grid_columns for y in grid_rows])
    left.plot(lattice[:, 0], lattice[:, 1], "s", color=CORAL_NORTH, mec=SLATE_DEEP, ms=7, alpha=0.85,
              label="invented grid (dropped, even with a skipped column)")
    left.plot([400, 400], [170, 620], ls=":", color=CORAL_NORTH)
    left.text(330, 690, "skipped column", color=CORAL_NORTH, fontsize=8)
    left.plot([300, 820], [50, 50], "x", color=SLATE_DEEP, ms=9, mew=2, label="POIs on the title / outside the map (dropped)")
    left.set_xlim(-20, 1020)
    left.set_ylim(1020, -20)
    left.set_aspect("equal")
    left.legend(fontsize=7.5, loc="lower center", bbox_to_anchor=(0.5, -0.32), ncol=1)
    left.set_title("sanitize_plan_pois: lattice, outside-map and duplicate filters")
    left.set_xticks([0, 500, 1000])
    left.set_yticks([0, 500, 1000])
    right.axis("off")
    right.set_xlim(0, 10)
    right.set_ylim(0, 10)
    right.set_title("detect_coord_space: ONE space per reply")
    rows = [("all |values| ≤ 1", "unit floats", "u = x"),
            ("some value in (1, 1000]", "[0, 1000] grid", "u = x / 1000"),
            ("any value > 1000", "raw image pixels", "u = x / W")]
    right.text(0.2, 9.0, "reply contains …", weight="bold")
    right.text(4.0, 9.0, "space", weight="bold")
    right.text(7.0, 9.0, "to UV", weight="bold")
    for index, (condition, space, formula) in enumerate(rows):
        y_position = 7.8 - index * 1.5
        right.add_patch(FancyBboxPatch((0.1, y_position - 0.5), 9.6, 1.0, boxstyle="round,pad=0.05", fc=["#ECFEFF", "#ECFDF5", "#FEF3C7"][index], ec=SLATE_MUTED))
        right.text(0.3, y_position, condition, va="center", fontsize=8.5)
        right.text(4.0, y_position, space, va="center", fontsize=8.5)
        right.text(7.0, y_position, formula, va="center", fontsize=8.5, family="DejaVu Sans Mono")
    right.text(0.2, 2.3, "Deciding per point would read (0.5, 0.5) as UV and (500, 500)\nas grid in the same reply — two POIs a whole map apart.\n"
               "Then UV × the calibration image size → pixel → GPS (apply_uv),\nso downscaling the image for the VLM never moves a POI.", fontsize=8.5, color=SLATE_INK)
    figure.tight_layout()
    save_figure(figure, "vlm_sanitize.png")


def main() -> None:
    figure_architecture()
    figure_transform_journey()
    figure_transform_tradeoffs()
    figure_anchor_conditioning()
    figure_tangent_plane_error()
    figure_rectification()
    figure_pinch_rotation()
    figure_ridge_scale_space()
    figure_morphology()
    figure_cv_pipeline()
    figure_vlm_sanitize()
    figure_routing()
    figure_gnss()
    figure_share_merge()


if __name__ == "__main__":
    main()
