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


def figure_math_procrustes() -> None:
    """Complex rotate-and-scale + 4-pin Procrustes centroid fit."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.8))

    # Left: z -> c*z as rotation + stretch
    z_vec = np.array([2.0, 1.0])
    angle = np.radians(32.0)
    scale = 1.45
    c_mat = scale * np.array([[np.cos(angle), -np.sin(angle)], [np.sin(angle), np.cos(angle)]])
    cz_vec = c_mat @ z_vec

    left.axhline(0, color=SLATE_LIGHT, lw=1)
    left.axvline(0, color=SLATE_LIGHT, lw=1)
    left.annotate("", xy=z_vec, xytext=(0, 0), arrowprops=dict(arrowstyle="->", lw=2.2, color=ACCENT_CYAN))
    left.annotate("", xy=cz_vec, xytext=(0, 0), arrowprops=dict(arrowstyle="->", lw=2.2, color=ORANGE_LIFT))
    arc_t = np.linspace(np.arctan2(1, 2), np.arctan2(1, 2) + angle, 30)
    left.plot(1.2 * np.cos(arc_t), 1.2 * np.sin(arc_t), color=SLATE_INK, lw=1.3)
    left.text(1.3, 1.05, "rotate θ", fontsize=8.5, color=SLATE_INK)
    left.text(z_vec[0] + 0.1, z_vec[1] - 0.25, "z = 2 + i", color=ACCENT_CYAN, weight="bold", fontsize=9)
    left.text(cz_vec[0] - 0.5, cz_vec[1] + 0.15, "c·z (stretched & spun!)", color=ORANGE_LIFT, weight="bold", fontsize=9)
    left.set_xlim(-0.8, 3.3)
    left.set_ylim(-0.6, 3.3)
    left.set_aspect("equal")
    left.set_title("Complex multiplication = rotate & stretch")
    left.set_xlabel("Real axis (x)")
    left.set_ylabel("Imaginary axis (y)")

    # Right: Procrustes least squares on 4 noisy pins
    rng = np.random.default_rng(7)
    z_pts = np.array([[-1.4, -0.8], [1.2, -1.0], [1.5, 1.1], [-1.1, 1.3]])
    true_w = (c_mat @ z_pts.T).T + np.array([0.4, 0.2])
    obs_w = true_w + rng.normal(0, 0.25, size=true_w.shape)

    z_bar = z_pts.mean(axis=0)
    w_bar = obs_w.mean(axis=0)
    zc = z_pts[:, 0] + 1j * z_pts[:, 1] - (z_bar[0] + 1j * z_bar[1])
    wc = obs_w[:, 0] + 1j * obs_w[:, 1] - (w_bar[0] + 1j * w_bar[1])
    c_fit = np.sum(np.conj(zc) * wc) / np.sum(np.abs(zc) ** 2)
    b_fit = (w_bar[0] + 1j * w_bar[1]) - c_fit * (z_bar[0] + 1j * z_bar[1])
    w_fit_c = c_fit * (z_pts[:, 0] + 1j * z_pts[:, 1]) + b_fit
    w_fit = np.column_stack([w_fit_c.real, w_fit_c.imag])

    for k in range(len(obs_w)):
        right.plot([obs_w[k, 0], w_fit[k, 0]], [obs_w[k, 1], w_fit[k, 1]], "--", color=CORAL_NORTH, lw=1.4)
    right.scatter(obs_w[:, 0], obs_w[:, 1], s=55, color=AMBER_PIN, edgecolor=SLATE_DEEP, zorder=4, label="Target pins w_k")
    right.scatter(w_fit[:, 0], w_fit[:, 1], s=45, marker="s", color=GPS_EMERALD, edgecolor=SLATE_DEEP, zorder=4, label="Fitted c·z_k + b")
    right.scatter([w_bar[0]], [w_bar[1]], s=90, marker="*", color=CORAL_NORTH, zorder=5, label="Centroid w_bar")
    right.set_aspect("equal")
    right.set_title("Procrustes: centroid-to-centroid + min springs")
    right.set_xlabel("East (scaled)")
    right.set_ylabel("North (scaled)")
    right.legend(loc="lower right", fontsize=7.5, framealpha=0.92)

    figure.tight_layout()
    save_figure(figure, "math_procrustes.png")


def figure_math_hartley_newton() -> None:
    """Hartley normalization to O(1) + 2D Newton iteration chasing a curved grid."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.8))

    rng = np.random.default_rng(11)
    raw = np.array([640.0, 480.0]) + rng.normal(0, [180.0, 120.0], size=(8, 2))
    centroid = raw.mean(axis=0)
    mean_dist = np.mean(np.linalg.norm(raw - centroid, axis=1))
    normed = (raw - centroid) * (math.sqrt(2.0) / mean_dist)

    left.scatter(raw[:, 0] / 300.0, raw[:, 1] / 300.0, s=45, color=SLATE_MUTED, label="Raw (÷300 to fit!)")
    left.scatter(normed[:, 0], normed[:, 1], s=55, color=ACCENT_CYAN, edgecolor=SLATE_DEEP, label="Hartley normalized")
    circle = Circle((0, 0), math.sqrt(2.0), fill=False, ls="--", color=ORANGE_LIFT, lw=1.5, label="Radius √2")
    left.add_patch(circle)
    left.axhline(0, color=SLATE_LIGHT, lw=1)
    left.axvline(0, color=SLATE_LIGHT, lw=1)
    left.set_aspect("equal")
    left.set_title("Hartley: tame wild pixel scales to O(1)")
    left.set_xlabel("u (normalized)")
    left.set_ylabel("v (normalized)")
    left.legend(loc="lower right", fontsize=7.5)

    # Right: Newton's method on a warped 2D map f(p) = (p_x + 0.18 p_y^2, p_y + 0.15 p_x^2)
    def warp(p):
        return np.array([p[0] + 0.18 * p[1] ** 2, p[1] + 0.15 * p[0] ** 2])

    def jac(p):
        return np.array([[1.0, 0.36 * p[1]], [0.30 * p[0], 1.0]])

    grid_vals = np.linspace(-1.5, 1.5, 13)
    for g in grid_vals:
        t = np.linspace(-1.5, 1.5, 40)
        pts_h = np.array([warp([ti, g]) for ti in t])
        pts_v = np.array([warp([g, ti]) for ti in t])
        right.plot(pts_h[:, 0], pts_h[:, 1], color=SLATE_LIGHT, lw=0.9)
        right.plot(pts_v[:, 0], pts_v[:, 1], color=SLATE_LIGHT, lw=0.9)

    target_x = np.array([1.25, 1.05])
    p_curr = np.array([0.2, 0.1])
    trail_f = [warp(p_curr)]
    for _ in range(5):
        err = warp(p_curr) - target_x
        p_curr = p_curr - np.linalg.solve(jac(p_curr), err)
        trail_f.append(warp(p_curr))
    trail_f = np.array(trail_f)

    right.plot(trail_f[:, 0], trail_f[:, 1], "o-", color=ORANGE_LIFT, lw=1.8, ms=5, label="Newton steps f(p_k)")
    right.scatter([target_x[0]], [target_x[1]], s=110, marker="*", color=GPS_EMERALD, edgecolor=SLATE_DEEP, zorder=5, label="Target pixel x")
    right.set_title("Newton's method inverting a warped sheet")
    right.set_xlabel("Photo x")
    right.set_ylabel("Photo y")
    right.legend(loc="upper left", fontsize=7.5)

    figure.tight_layout()
    save_figure(figure, "math_hartley_newton.png")


def figure_math_lab_transfer() -> None:
    """CIE Lab transfer function: cube root vs linear bridge at t0 = 0.008856."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    t_all = np.linspace(0, 1.0, 500)
    t0 = (6.0 / 29.0) ** 3
    f_all = np.where(t_all > t0, np.cbrt(t_all), (1.0 / 3.0) * (29.0 / 6.0) ** 2 * t_all + 4.0 / 29.0)

    left.plot(t_all, np.cbrt(t_all), "--", color=SLATE_MUTED, lw=1.5, label="Pure t^(1/3) (vertical at 0!)")
    left.plot(t_all, f_all, color=ACCENT_CYAN, lw=2.3, label="CIE Lab f(t)")
    left.scatter([t0], [6.0 / 29.0], color=CORAL_NORTH, zorder=5, s=45)
    left.set_title("Full Lab lightness curve (0 to 1)")
    left.set_xlabel("Relative luminance t = Y / Y_n")
    left.set_ylabel("f(t)")
    left.legend(loc="lower right", fontsize=8)

    t_zoom = np.linspace(0, 0.025, 400)
    f_zoom = np.where(t_zoom > t0, np.cbrt(t_zoom), 7.787 * t_zoom + 4.0 / 29.0)
    right.plot(t_zoom, np.cbrt(t_zoom), "--", color=CORAL_NORTH, lw=1.6, label="t^(1/3): infinite slope at 0!")
    right.plot(t_zoom, f_zoom, color=GPS_EMERALD, lw=2.4, label="Linear patch: 7.787t + 4/29")
    right.axvline(t0, color=SLATE_MUTED, ls=":", lw=1.2)
    right.scatter([t0], [6.0 / 29.0], color=SLATE_DEEP, zorder=5, s=50)
    right.annotate("Smooth C¹ join\n(t₀ = 0.008856)", xy=(t0, 6.0 / 29.0), xytext=(0.0115, 0.145),
                   arrowprops=dict(arrowstyle="->", color=SLATE_DEEP), fontsize=8, weight="bold")
    right.set_title("Zoom near black: taming shadow noise")
    right.set_xlabel("t (dark shadows)")
    right.set_ylabel("f(t)")
    right.legend(loc="upper left", fontsize=8)

    figure.tight_layout()
    save_figure(figure, "math_lab_transfer.png")


def figure_math_box_to_gauss() -> None:
    """1, 2, 3 box blurs converging to Gaussian + scale-normalized peak at sigma=a."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    r = 4
    box = np.ones(2 * r + 1) / (2 * r + 1)
    k1 = box
    k2 = np.convolve(k1, box)
    k3 = np.convolve(k2, box)
    sigma = math.sqrt(r * (r + 1))

    for kern, lbl, col, ls in [(k1, "1 box (brick)", SLATE_MUTED, ":"),
                                (k2, "2 boxes (tent)", AMBER_PIN, "--"),
                                (k3, "3 boxes (B-spline)", ACCENT_CYAN, "-")]:
        xs = np.arange(len(kern)) - (len(kern) - 1) / 2.0
        left.plot(xs, kern, ls=ls, lw=2.0, color=col, label=lbl)

    x_g = np.linspace(-13, 13, 200)
    g_true = (1.0 / (math.sqrt(2 * np.pi) * sigma)) * np.exp(-0.5 * (x_g / sigma) ** 2)
    left.plot(x_g, g_true, color=CORAL_NORTH, lw=1.4, ls="-.", label=f"True Gaussian (σ={sigma:.2f})")
    left.set_title("3 box passes ≈ Gaussian (Central Limit!)")
    left.set_xlabel("Pixel offset")
    left.set_ylabel("Kernel weight")
    left.legend(loc="upper right", fontsize=7.5)

    u = np.linspace(0.05, 3.0, 300)
    resp = 2.0 * u * (1.0 / math.sqrt(2 * np.pi)) * np.exp(-0.5 * u ** 2)
    right.plot(u, resp, color=ORANGE_LIFT, lw=2.3, label="σ²|I''(0)| = 2u·φ(u)")
    peak_y = 2.0 * (1.0 / math.sqrt(2 * np.pi)) * np.exp(-0.5)
    right.scatter([1.0], [peak_y], color=GPS_EMERALD, s=60, zorder=5)
    right.axvline(1.0, color=GPS_EMERALD, ls=":", lw=1.3)
    right.annotate("Peak at u = a/σ = 1\n(blur σ matches half-width a!)", xy=(1.0, peak_y), xytext=(1.35, 0.42),
                   arrowprops=dict(arrowstyle="->", color=SLATE_DEEP), fontsize=8, weight="bold")
    right.set_title("Scale selection: matching blur to trail width")
    right.set_xlabel("Ratio u = a / σ")
    right.set_ylabel("Normalized ridge response")
    right.legend(loc="lower right", fontsize=8)

    figure.tight_layout()
    save_figure(figure, "math_box_to_gauss.png")


def figure_math_chamfer_error() -> None:
    """Chamfer 3-4 directional error curve + 2-px stripe thinning."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    deg = np.linspace(0, 45, 200)
    rad = np.radians(deg)
    ratio = np.cos(rad) + (1.0 / 3.0) * np.sin(rad)
    left.plot(deg, (ratio - 1.0) * 100.0, color=ACCENT_CYAN, lw=2.3)
    left.axhline(0, color=SLATE_MUTED, ls="--", lw=1)
    peak_deg = math.degrees(math.atan(1.0 / 3.0))
    peak_err = (math.sqrt(10.0) / 3.0 - 1.0) * 100.0
    left.scatter([0, peak_deg, 45], [0, peak_err, (4.0 / (3.0 * math.sqrt(2.0)) - 1.0) * 100.0], color=CORAL_NORTH, zorder=5)
    left.annotate(f"+{peak_err:.1f}% at 18.4°", xy=(peak_deg, peak_err), xytext=(22, 4.2),
                  arrowprops=dict(arrowstyle="->", color=SLATE_DEEP), fontsize=8)
    left.annotate("-5.7% at 45°", xy=(45, -5.72), xytext=(28, -5.0),
                  arrowprops=dict(arrowstyle="->", color=SLATE_DEEP), fontsize=8)
    left.set_title("Chamfer 3-4 error across angles (0° to 45°)")
    left.set_xlabel("Direction angle θ (degrees)")
    left.set_ylabel("Error vs Euclidean (%)")
    left.set_ylim(-7.5, 7.5)

    # Right: 2-px stripe illustration
    right.axis("off")
    right.set_xlim(0, 10)
    right.set_ylim(0, 6)
    right.set_title("Why Zhang-Suen splits into SE then NW passes")

    def draw_grid(ax, x0, y0, cols, title_txt):
        for r_idx in range(3):
            for c_idx in range(4):
                fill = cols[c_idx] if c_idx in (1, 2) else "#F8FAFC"
                ax.add_patch(Rectangle((x0 + c_idx * 0.7, y0 + (2 - r_idx) * 0.7), 0.65, 0.65, fc=fill, ec=SLATE_INK, lw=1))
        ax.text(x0 + 1.35, y0 - 0.55, title_txt, ha="center", fontsize=8, color=SLATE_DEEP, weight="bold")

    draw_grid(right, 0.3, 2.2, {1: ACCENT_CYAN, 2: ACCENT_CYAN}, "2-px road")
    right.text(3.35, 3.2, "1-pass:\nBOTH gone!", ha="center", fontsize=7.5, color=CORAL_NORTH, weight="bold")
    draw_grid(right, 4.1, 2.2, {1: CORAL_NORTH, 2: CORAL_NORTH}, "Erased!")
    right.text(7.05, 3.2, "SE pass:\nonly east!", ha="center", fontsize=7.5, color=GPS_EMERALD, weight="bold")
    draw_grid(right, 7.6, 2.2, {1: GPS_EMERALD, 2: SLATE_LIGHT}, "1-px spine!")

    figure.tight_layout()
    save_figure(figure, "math_chamfer_error.png")


def figure_math_clamp_rayleigh() -> None:
    """Convex quadratic clamping + 1D vs 2D Rayleigh confidence circles."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    t = np.linspace(-0.4, 1.6, 200)
    g_in = 4.0 * (t - 0.35) ** 2 + 0.8
    g_out = 4.0 * (t - 1.3) ** 2 + 0.5
    left.axvspan(0, 1, color=GPS_EMERALD, alpha=0.12, label="Valid segment t ∈ [0, 1]")
    left.plot(t, g_in, color=ACCENT_CYAN, lw=2.2, label="Minimum inside (t₀ = 0.35)")
    left.plot(t, g_out, color=ORANGE_LIFT, lw=2.2, label="Minimum outside (t₀ = 1.3)")
    left.scatter([0.35], [0.8], color=ACCENT_CYAN, s=55, zorder=5)
    left.scatter([1.0, 1.3], [4.0 * 0.3 ** 2 + 0.5, 0.5], color=[GPS_EMERALD, ORANGE_LIFT], s=55, zorder=5)
    left.annotate("Clamped to t* = 1", xy=(1.0, 0.86), xytext=(0.45, 2.5),
                  arrowprops=dict(arrowstyle="->", color=SLATE_DEEP), fontsize=8, weight="bold")
    left.set_title("Minimizing a bowl g(t) on [0, 1]")
    left.set_xlabel("Segment parameter t")
    left.set_ylabel("Squared distance g(t)")
    left.set_ylim(0, 4.5)
    left.legend(loc="upper left", fontsize=7.5)

    rho = np.linspace(0, 3.5, 300)
    cdf_2d = 1.0 - np.exp(-0.5 * rho ** 2)
    # 1D normal |x| <= rho: erf(rho / sqrt(2))
    cdf_1d = np.array([math.erf(v / math.sqrt(2.0)) for v in rho])
    right.plot(rho, cdf_1d * 100.0, "--", color=SLATE_MUTED, lw=1.8, label="1D Normal (68% at 1σ)")
    right.plot(rho, cdf_2d * 100.0, color=ACCENT_CYAN, lw=2.4, label="2D Rayleigh (39% at 1σ)")
    for rad, prob, lbl in [(1.0, 39.35, "1σ (39%)"), (1.5096, 68.0, "Android (68%)"), (2.4477, 95.0, "W3C (95%)")]:
        right.scatter([rad], [prob], color=CORAL_NORTH, s=45, zorder=5)
        right.annotate(lbl, xy=(rad, prob), xytext=(rad + 0.12, prob - 7), fontsize=7.5, weight="bold")
    right.set_title("1D vs 2D: why '1σ' only holds 39% in GPS")
    right.set_xlabel("Radius ρ / σ")
    right.set_ylabel("Probability inside circle (%)")
    right.legend(loc="lower right", fontsize=7.5)

    figure.tight_layout()
    save_figure(figure, "math_clamp_rayleigh.png")


def figure_math_graphs_coverage() -> None:
    """Kruskal cut property, Dijkstra contradiction, and Coverage vs Hausdorff."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    # Left: Dijkstra "first mistake" contradiction
    left.axis("off")
    left.set_xlim(0, 10)
    left.set_ylim(0, 6)
    left.set_title("Dijkstra: catching the 'first mistake' red-handed")
    left.add_patch(FancyBboxPatch((0.3, 0.7), 4.2, 4.4, boxstyle="round,pad=0.2", fc="#ECFDF5", ec=GPS_EMERALD, ls="--"))
    left.text(2.4, 4.75, "Settled set S (all exact!)", ha="center", fontsize=8.5, color=GPS_EMERALD, weight="bold")
    nodes = {"s": (1.0, 2.8), "x": (3.6, 3.3), "y": (6.3, 3.3), "u": (8.8, 2.3)}
    edges = [("s", "x", "exact"), ("x", "y", "w(x,y) ≥ 0"), ("y", "u", "rest ≥ 0")]
    for a, b, lbl in edges:
        pa, pb = nodes[a], nodes[b]
        left.annotate("", xy=pb, xytext=pa, arrowprops=dict(arrowstyle="->", lw=2.0, color=SLATE_INK))
        left.text((pa[0] + pb[0]) / 2, (pa[1] + pb[1]) / 2 + 0.3, lbl, ha="center", fontsize=7.5, color=SLATE_DEEP)
    for name, (nx, ny) in nodes.items():
        col = GPS_EMERALD if name in ("s", "x") else (AMBER_PIN if name == "y" else CORAL_NORTH)
        left.scatter([nx], [ny], s=260, color=col, edgecolor=SLATE_DEEP, zorder=5)
        left.text(nx, ny, name, ha="center", va="center", weight="bold", fontsize=9)
    left.text(5.0, 1.0, "d(y) ≤ δ(y) ≤ δ(u) < d(u) ⇒ heap pops y BEFORE u!", ha="center", fontsize=8.5, color=CORAL_NORTH, weight="bold")

    # Right: Coverage vs Hausdorff
    xs = np.linspace(0, 10, 22)
    osm_y = np.zeros_like(xs)
    traced_y = 0.25 * np.sin(xs)
    traced_y[11] = 3.2  # 1 bad detour over a label!
    right.axhspan(-0.8, 0.8, color=GPS_EMERALD, alpha=0.14, label="Tolerance ±τ")
    right.plot(xs, osm_y, color=SLATE_DEEP, lw=2.4, label="OSM way W")
    right.plot(xs, traced_y, "o-", color=ACCENT_CYAN, ms=4, lw=1.6, label="Traced trail P (1 jump)")
    right.annotate("Hausdorff = 3.2 (ruined!)\nCoverage = 21/22 = 95%", xy=(xs[11], 3.2), xytext=(3.8, 2.35),
                   arrowprops=dict(arrowstyle="->", color=CORAL_NORTH), fontsize=8, color=CORAL_NORTH, weight="bold")
    right.set_title("Coverage ignores 1 bad label-jump; Hausdorff doesn't")
    right.set_xlabel("Distance along trail")
    right.set_ylabel("Lateral offset")
    right.set_ylim(-1.2, 3.8)
    right.legend(loc="lower right", fontsize=7.5)

    figure.tight_layout()
    save_figure(figure, "math_graphs_coverage.png")


def figure_concept_anisotropy_rubberband() -> None:
    """Visual metaphor: conformal isotropic grid vs anisotropic rubber band stretched sideways."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 4.0))

    # Shared grid & perfect circle
    gx = np.linspace(-2, 2, 9)
    theta = np.linspace(0, 2 * np.pi, 120)
    cx, cy = 1.15 * np.cos(theta), 1.15 * np.sin(theta)

    for g in gx:
        left.plot([g, g], [-2, 2], color=SLATE_LIGHT, lw=1.0)
        left.plot([-2, 2], [g, g], color=SLATE_LIGHT, lw=1.0)
    left.add_patch(FancyBboxPatch((-2.05, -2.05), 4.1, 4.1, boxstyle="round,pad=0.06",
                                  fc=PAPER_CREAM, ec=SLATE_INK, lw=1.5, zorder=0))
    left.plot(cx, cy, color=GPS_EMERALD, lw=2.4, label="True circle on ground")
    left.plot([-1.15, 1.15], [0, 0], "--", color=ACCENT_CYAN, lw=1.4)
    left.plot([0, 0], [-1.15, 1.15], "--", color=ACCENT_CYAN, lw=1.4)
    left.text(0, -1.65, "East step = North step\n(isotropic / conformal!)",
              ha="center", fontsize=8.5, color=SLATE_DEEP, weight="bold")
    left.set_aspect("equal")
    left.set_xlim(-2.6, 2.6)
    left.set_ylim(-2.4, 2.4)
    left.set_title("Conformal / Isotropic: same stretch in all directions")
    left.axis("off")

    # Right: stretched sideways by 1.65x like a rubber band
    sx, sy = 1.65, 0.85
    for g in gx:
        right.plot([g * sx, g * sx], [-2 * sy, 2 * sy], color=SLATE_LIGHT, lw=1.0)
        right.plot([-2 * sx, 2 * sx], [g * sy, g * sy], color=SLATE_LIGHT, lw=1.0)
    right.add_patch(FancyBboxPatch((-2.05 * sx, -2.05 * sy), 4.1 * sx, 4.1 * sy,
                                   boxstyle="round,pad=0.06", fc="#FFF7ED", ec=ORANGE_LIFT, lw=1.6, zorder=0))
    right.plot(cx * sx, cy * sy, color=CORAL_NORTH, lw=2.4)
    right.annotate("", xy=(-4.05, 0), xytext=(-3.45, 0), arrowprops=dict(arrowstyle="->", lw=2.4, color=ORANGE_LIFT))
    right.annotate("", xy=(4.05, 0), xytext=(3.45, 0), arrowprops=dict(arrowstyle="->", lw=2.4, color=ORANGE_LIFT))
    right.text(-3.75, 0.35, "PULL", ha="center", fontsize=8, color=ORANGE_LIFT, weight="bold")
    right.text(3.75, 0.35, "PULL", ha="center", fontsize=8, color=ORANGE_LIFT, weight="bold")
    right.text(0, -1.48, "Circle squashed into an oval!\n(anisotropic: raw lon/lat degrees)",
               ha="center", fontsize=8.3, color=CORAL_NORTH, weight="bold")
    right.set_aspect("equal")
    right.set_xlim(-4.25, 4.25)
    right.set_ylim(-2.4, 2.4)
    right.set_title("Anisotropic: map printed on a rubber band pulled sideways")
    right.axis("off")

    figure.tight_layout()
    save_figure(figure, "concept_anisotropy_rubberband.png")


def figure_concept_distance_metrics() -> None:
    """Compare Manhattan (L1), Euclidean (L2), and Chebyshev (L_inf) distances & unit circles."""
    figure, axes = plt.subplots(1, 4, figsize=(11.2, 3.2))

    # Panels 1-3: path from (0,0) to (4,3)
    titles = [
        "Manhattan ||p-q||₁\nCity blocks = |4|+|3| = 7",
        "Euclidean ||p-q||₂\nCrow flies = √(4²+3²) = 5",
        "Chebyshev ||p-q||∞\nChess king = max(4,3) = 4",
    ]
    colors = [AMBER_PIN, ACCENT_CYAN, CORAL_NORTH]
    paths = [
        [(0, 0), (4, 0), (4, 3)],
        [(0, 0), (4, 3)],
        [(0, 0), (1, 1), (2, 2), (3, 3), (4, 3)],
    ]
    for ax, title, col, path in zip(axes[:3], titles, colors, paths):
        for i in range(6):
            ax.plot([i, i], [0, 4], color=SLATE_LIGHT, lw=0.8)
        for j in range(5):
            ax.plot([0, 5], [j, j], color=SLATE_LIGHT, lw=0.8)
        px, py = zip(*path)
        ax.plot(px, py, "o-", color=col, lw=2.4, ms=5, zorder=4)
        ax.scatter([0, 4], [0, 3], s=70, color=[GPS_EMERALD, SLATE_DEEP], zorder=5)
        ax.text(0.1, -0.45, "p=(0,0)", fontsize=7.5, color=GPS_EMERALD, weight="bold")
        ax.text(3.6, 3.25, "q=(4,3)", fontsize=7.5, color=SLATE_DEEP, weight="bold")
        ax.set_xlim(-0.5, 5.2)
        ax.set_ylim(-0.7, 4.2)
        ax.set_aspect("equal")
        ax.set_title(title, fontsize=8.5)
        ax.set_xticks([])
        ax.set_yticks([])

    # Panel 4: Unit circles (distance = 1)
    uax = axes[3]
    t = np.linspace(0, 2 * np.pi, 200)
    uax.plot([1, 0, -1, 0, 1], [0, 1, 0, -1, 0], color=AMBER_PIN, lw=2.2, label="L₁ diamond")
    uax.plot(np.cos(t), np.sin(t), color=ACCENT_CYAN, lw=2.2, label="L₂ circle")
    uax.plot([1, 1, -1, -1, 1], [1, -1, -1, 1, 1], color=CORAL_NORTH, lw=2.2, label="L∞ square")
    uax.axhline(0, color=SLATE_LIGHT, lw=0.8)
    uax.axvline(0, color=SLATE_LIGHT, lw=0.8)
    uax.set_xlim(-1.35, 1.35)
    uax.set_ylim(-1.35, 1.35)
    uax.set_aspect("equal")
    uax.set_title("All points at distance 1\n('unit circles')", fontsize=8.5)
    uax.legend(loc="lower right", fontsize=7)
    uax.set_xticks([])
    uax.set_yticks([])

    figure.tight_layout()
    save_figure(figure, "concept_distance_metrics.png")


def figure_concept_transform_ladder() -> None:
    """4-panel metaphor of the Transform Ladder: Sticker, Parallelogram, Window Pane, Rubber Sheet."""
    figure, axes = plt.subplots(1, 4, figsize=(11.2, 3.2))
    u = np.linspace(-1, 1, 7)

    def plot_warped(ax, warp_fn, title, subtitle, col):
        for val in u:
            pts_h = np.array([warp_fn(t, val) for t in np.linspace(-1, 1, 30)])
            pts_v = np.array([warp_fn(val, t) for t in np.linspace(-1, 1, 30)])
            ax.plot(pts_h[:, 0], pts_h[:, 1], color=col, lw=1.2, alpha=0.85)
            ax.plot(pts_v[:, 0], pts_v[:, 1], color=col, lw=1.2, alpha=0.85)
        ax.set_title(title, fontsize=8.8)
        ax.text(0, -1.55, subtitle, ha="center", fontsize=7.5, color=SLATE_INK)
        ax.set_aspect("equal")
        ax.set_xlim(-1.7, 1.7)
        ax.set_ylim(-1.8, 1.6)
        ax.axis("off")

    ang = np.radians(22)
    plot_warped(axes[0], lambda x, y: (0.85 * (x * np.cos(ang) - y * np.sin(ang)),
                                       0.85 * (x * np.sin(ang) + y * np.cos(ang))),
                "1. Similarity (2 pins)", "Rigid sticker:\nspin, slide, uniform zoom", GPS_EMERALD)
    plot_warped(axes[1], lambda x, y: (1.05 * x + 0.38 * y, 0.72 * y),
                "2. Affine (3 pins)", "Parallelogram:\nadds shear & axis stretch", ACCENT_CYAN)
    plot_warped(axes[2], lambda x, y: (x / (1.0 + 0.38 * y), (0.85 * y - 0.1) / (1.0 + 0.38 * y)),
                "3. Homography (4+ pins)", "Tilted window pane:\nparallel lines converge!", ORANGE_LIFT)
    plot_warped(axes[3], lambda x, y: (x + 0.22 * np.sin(2.0 * y), y + 0.25 * np.exp(-1.8 * (x ** 2 + y ** 2))),
                "4. Thin-Plate Spline", "Thumbtacked rubber sheet:\nsmooth local mountain bulge", CORAL_NORTH)
    axes[3].scatter([0, -0.8, 0.8, 0.0], [0.25, -0.6, 0.6, -0.8], s=35, color=SLATE_DEEP, zorder=5)

    figure.tight_layout()
    save_figure(figure, "concept_transform_ladder.png")


def figure_concept_homogeneous_projection() -> None:
    """Visual explanation of homogeneous coordinates (x, y, 1) and perspective division."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.8))

    # Left: pinhole ray slicing z=1 plane
    left.axis("off")
    left.set_xlim(0, 10)
    left.set_ylim(0, 7)
    left.set_title("Pinhole camera: dividing by depth w₃")
    eye = (1.0, 3.5)
    left.scatter(*eye, s=90, color=SLATE_DEEP, zorder=5)
    left.text(0.6, 2.7, "Camera\n(0,0,0)", fontsize=8, weight="bold", color=SLATE_DEEP)
    # Image plane at x = 4.2 (representing z = 1)
    left.plot([4.2, 4.2], [1.0, 6.0], color=ACCENT_CYAN, lw=3.0)
    left.text(4.2, 6.25, "Image plane\nz = 1", ha="center", fontsize=8.5, color=ACCENT_CYAN, weight="bold")
    # 3D rays: put (x, y, 1) and (2x, 2y, 2) on the EXACT SAME ray!
    pts_3d = [(8.6, 5.78, "(2x, 2y, 2)"), (4.8, 4.64, "(x, y, 1)"), (8.5, 1.8, "(w₁, w₂, w₃)")]
    for px, py, lbl in pts_3d:
        left.plot([eye[0], px], [eye[1], py], "--", color=SLATE_MUTED, lw=1.3)
        left.scatter([px], [py], s=50, color=ORANGE_LIFT, zorder=5)
        dy_off = -0.35 if "(x, y, 1)" in lbl else 0.0
        left.text(px + 0.15, py + dy_off, lbl, fontsize=8, va="center", color=SLATE_DEEP)
        t = (4.2 - eye[0]) / (px - eye[0])
        iy = eye[1] + t * (py - eye[1])
        left.scatter([4.2], [iy], s=55, color=GPS_EMERALD, edgecolor=SLATE_DEEP, zorder=6)
    left.text(5.2, 0.5, "Every point along a ray hits the SAME photo pixel!\nDivide by the 3rd number: (w₁/w₃, w₂/w₃, 1).",
              ha="center", fontsize=8, color=SLATE_INK, weight="bold")

    # Right: why adding '1' unlocks translation inside a matrix
    right.axis("off")
    right.set_xlim(0, 10)
    right.set_ylim(0, 7)
    right.set_title("Why tack a '1' onto (x, y) → (x, y, 1)?")
    right.add_patch(FancyBboxPatch((0.4, 4.0), 9.2, 2.3, boxstyle="round,pad=0.15", fc="#FEF2F2", ec=CORAL_NORTH))
    right.text(5.0, 5.75, "2×2 matrix trap:", ha="center", fontsize=8.5, weight="bold", color=CORAL_NORTH)
    right.text(5.0, 4.75, "[ a  b ] [ 0 ]   [ 0 ]   Origin (0,0) is GLUED!\n[ c  d ] [ 0 ] = [ 0 ]   Cannot slide (translate)!",
               ha="center", va="center", fontsize=8.5, family="DejaVu Sans Mono", color=SLATE_DEEP)
    right.add_patch(FancyBboxPatch((0.4, 0.6), 9.2, 2.8, boxstyle="round,pad=0.15", fc="#ECFDF5", ec=GPS_EMERALD))
    right.text(5.0, 2.95, "3×3 homogeneous rescue (tilde x̃ = (x, y, 1)ᵀ):", ha="center", fontsize=8.5, weight="bold", color=GPS_EMERALD)
    right.text(5.0, 1.65, "[ a  b  tx ] [ x ]   [ ax + by + tx ]\n[ c  d  ty ] [ y ] = [ cx + dy + ty ]\n[ g  h   1 ] [ 1 ]   [ gx + hy +  1 ] ← divide!",
               ha="center", va="center", fontsize=8.2, family="DejaVu Sans Mono", color=SLATE_DEEP)

    figure.tight_layout()
    save_figure(figure, "concept_homogeneous_projection.png")


def figure_concept_lab_vs_rgb() -> None:
    """Visual contrast: shadow crashes diagonally in RGB vs straight down L* in CIE Lab."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.8))

    # Left: RGB channels for sunlit green run vs shaded green run vs grey rock
    labels = ["Sunlit green\nrun", "Shaded green\nrun", "Grey rock"]
    r_vals = [145, 78, 128]
    g_vals = [215, 132, 130]
    b_vals = [105, 62, 125]
    x = np.arange(len(labels))
    w = 0.24
    left.bar(x - w, r_vals, w, color="#EF4444", label="Red")
    left.bar(x, g_vals, w, color="#22C55E", label="Green")
    left.bar(x + w, b_vals, w, color="#3B82F6", label="Blue")
    left.set_xticks(x)
    left.set_xticklabels(labels, fontsize=8.5)
    left.set_ylabel("RGB value (0–255)")
    left.set_title("RGB trap: shadow shifts ALL 3 numbers at once")
    left.annotate("RGB distance to rock (84)\nis SMALLER than to sunlit green (115)!",
                  xy=(1, 135), xytext=(0.45, 200),
                  arrowprops=dict(arrowstyle="->", color=CORAL_NORTH), fontsize=7.8, color=CORAL_NORTH, weight="bold")
    left.set_ylim(0, 255)
    left.legend(loc="upper right", fontsize=7.5)

    # Right: CIE Lab (a*, b*) chroma plane + L* note
    right.axhline(0, color=SLATE_LIGHT, lw=1)
    right.axvline(0, color=SLATE_LIGHT, lw=1)
    right.add_patch(Circle((0, 0), 14, fc=SLATE_LIGHT, ec=SLATE_MUTED, ls="--", alpha=0.45, label="Neutral zone (C* < 14)"))
    right.scatter([-36, -33], [42, 38], s=[120, 90], color=["#84CC16", "#4D7C0F"], edgecolor=SLATE_DEEP, zorder=5)
    right.scatter([0.5, 1.5], [2.5, 1.0], s=[95, 85], color=["#94A3B8", "#F8FAFC"], edgecolor=SLATE_DEEP, zorder=5)
    right.annotate("Sunlit green (L*=81)", xy=(-36, 42), xytext=(-58, 49), fontsize=8, weight="bold", color="#3F6212")
    right.annotate("Shaded green (L*=52)\nSAME (a*, b*)!", xy=(-33, 38), xytext=(-58, 16),
                   arrowprops=dict(arrowstyle="->", color=GPS_EMERALD), fontsize=8, weight="bold", color=GPS_EMERALD)
    right.annotate("Rock & snow\n(near origin!)", xy=(1, 2), xytext=(14, -18),
                   arrowprops=dict(arrowstyle="->", color=SLATE_INK), fontsize=8, color=SLATE_INK)
    right.set_xlim(-62, 48)
    right.set_ylim(-35, 60)
    right.set_xlabel("a* (green ← 0 → red)")
    right.set_ylabel("b* (blue ← 0 → yellow)")
    right.set_title("CIE Lab rescue: shadow drops L*, keeps (a*, b*)")
    right.legend(loc="upper right", fontsize=7.5)

    figure.tight_layout()
    save_figure(figure, "concept_lab_vs_rgb.png")


def figure_concept_otsu_cfar() -> None:
    """Panel A: Otsu two-hump histogram cut. Panel B: CFAR radar window finding trails in shadow."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    # Left: bimodal histogram (paper near DeltaE=3, ink near DeltaE=26)
    bins = np.linspace(0, 40, 200)
    paper_hump = 1.0 * np.exp(-0.5 * ((bins - 4.0) / 2.2) ** 2)
    ink_hump = 0.55 * np.exp(-0.5 * ((bins - 25.0) / 4.2) ** 2)
    hist = paper_hump + ink_hump
    left.fill_between(bins, hist, color=ACCENT_CYAN, alpha=0.28)
    left.plot(bins, hist, color=SLATE_DEEP, lw=1.8)
    left.axvline(14.5, color=CORAL_NORTH, ls="--", lw=2.2, label="Otsu cut (max separation)")
    left.text(4.0, 1.06, "Paper\npixels", ha="center", fontsize=8, weight="bold", color=SLATE_INK)
    left.text(25.0, 0.62, "Ink\npixels", ha="center", fontsize=8, weight="bold", color=SLATE_INK)
    left.set_ylim(0, 1.25)
    left.set_xlabel("Colour difference ΔE from local paper")
    left.set_ylabel("Pixel count")
    left.set_title("Otsu (1979): automatic cut between two humps")
    left.legend(loc="upper right", fontsize=8)

    # Right: CFAR radar slice across sunlit side and deep shadow side
    x = np.linspace(0, 100, 300)
    bg = 18.0 * (1.0 / (1.0 + np.exp((x - 50) / 5.0))) + 3.0
    # Two ridges: one in bright sun (x=25), one in deep shadow (x=78)
    signal = bg + 14.0 * np.exp(-0.5 * ((x - 25) / 2.2) ** 2) + 6.5 * np.exp(-0.5 * ((x - 78) / 2.2) ** 2)
    cfar_thresh = 1.6 * (bg + 2.0)
    right.plot(x, signal, color=SLATE_DEEP, lw=2.0, label="Ridge strength s(x)")
    right.axhline(24.0, color=CORAL_NORTH, ls=":", lw=1.8, label="Fixed global cut (misses shadow!)")
    right.plot(x, cfar_thresh, color=GPS_EMERALD, ls="--", lw=2.0, label="Local CFAR threshold")
    right.scatter([25, 78], [signal[75], signal[234]], color=ORANGE_LIFT, s=55, zorder=5)
    right.annotate("Found by both", xy=(25, 34), xytext=(5, 36.5), fontsize=7.8, color=SLATE_DEEP, weight="bold")
    right.annotate("Shadow trail:\nCFAR catches it!", xy=(78, 9.6), xytext=(58, 28),
                   arrowprops=dict(arrowstyle="->", color=GPS_EMERALD), fontsize=8, color=GPS_EMERALD, weight="bold")
    right.set_ylim(0, 42)
    right.set_xlabel("Position across photo (sunlit → deep shadow)")
    right.set_ylabel("Strength")
    right.set_title("CFAR radar trick: adapt threshold to local clutter")
    right.legend(loc="lower left", fontsize=7.2)

    figure.tight_layout()
    save_figure(figure, "concept_otsu_cfar.png")


def figure_concept_hessian_speedbump() -> None:
    """3-panel contour/curvature view of Trail Ridge, Badge Dome, and Flat Snow."""
    figure, axes = plt.subplots(1, 3, figsize=(10.2, 3.3))
    xg, yg = np.meshgrid(np.linspace(-2, 2, 80), np.linspace(-2, 2, 80))

    surfaces = [
        (np.exp(-1.8 * xg ** 2), "Trail (speed bump)\n|λ₁| ≫ |λ₂| → LINE!", True),
        (np.exp(-1.5 * (xg ** 2 + yg ** 2)), "Badge / dot (round hill)\n|λ₁| ≈ |λ₂| → BLOB!", False),
        (0.05 * xg + 0.5, "Flat snow\nλ₁ ≈ λ₂ ≈ 0 → NOTHING", None),
    ]
    for ax, (z, title, kind) in zip(axes, surfaces):
        ax.contourf(xg, yg, z, levels=12, cmap="YlGnBu", alpha=0.8)
        ax.contour(xg, yg, z, levels=8, colors=SLATE_DEEP, linewidths=0.5, alpha=0.45)
        if kind is True:
            ax.annotate("", xy=(1.2, 0), xytext=(-1.2, 0), arrowprops=dict(arrowstyle="<->", lw=2.3, color=CORAL_NORTH))
            ax.text(0, -0.45, "λ₁ steep across", ha="center", fontsize=8, color=CORAL_NORTH, weight="bold",
                    bbox=dict(fc="white", ec="none", alpha=0.75, pad=1))
            ax.annotate("", xy=(0, 1.3), xytext=(0, 0.35), arrowprops=dict(arrowstyle="->", lw=1.8, color=GPS_EMERALD))
            ax.text(0.18, 1.05, "λ₂ ≈ 0\nalong", fontsize=7.5, color=GPS_EMERALD, weight="bold",
                    bbox=dict(fc="white", ec="none", alpha=0.75, pad=1))
        elif kind is False:
            ax.annotate("", xy=(1.1, 0), xytext=(-1.1, 0), arrowprops=dict(arrowstyle="<->", lw=2.0, color=CORAL_NORTH))
            ax.annotate("", xy=(0, 1.1), xytext=(0, -1.1), arrowprops=dict(arrowstyle="<->", lw=2.0, color=CORAL_NORTH))
            ax.text(0, -1.55, "Steep in ALL directions", ha="center", fontsize=8, color=SLATE_DEEP, weight="bold",
                    bbox=dict(fc="white", ec="none", alpha=0.8, pad=1))
        else:
            ax.text(0, 0, "Zero curvature\neverywhere", ha="center", va="center", fontsize=8.5, color=SLATE_DEEP, weight="bold",
                    bbox=dict(fc="white", ec="none", alpha=0.8, pad=2))
        ax.set_aspect("equal")
        ax.set_title(title, fontsize=8.8)
        ax.set_xticks([])
        ax.set_yticks([])

    figure.tight_layout()
    save_figure(figure, "concept_hessian_speedbump.png")


def figure_concept_morphology_visual() -> None:
    """Visual grid of Opening (removes text whiskers) and Closing (fuses dashed lift)."""
    figure, axes = plt.subplots(2, 3, figsize=(9.6, 5.2))

    # Row 1: Opening = Erode then Dilate (thick road + thin text whisker)
    road_text = np.zeros((13, 18), dtype=int)
    road_text[4:9, 1:17] = 1        # thick 5-px road
    road_text[1:4, 6] = 1           # thin 1-px text stroke sticking out
    road_text[10:12, 11:13] = 1     # tiny 2x2 dot

    def erode(m):
        out = np.zeros_like(m)
        for r in range(1, m.shape[0] - 1):
            for c in range(1, m.shape[1] - 1):
                if m[r - 1:r + 2, c - 1:c + 2].all():
                    out[r, c] = 1
        return out

    def dilate(m):
        out = np.zeros_like(m)
        for r in range(1, m.shape[0] - 1):
            for c in range(1, m.shape[1] - 1):
                if m[r - 1:r + 2, c - 1:c + 2].any():
                    out[r, c] = 1
        return out

    eroded = erode(road_text)
    opened = dilate(eroded)

    # Row 2: Closing = Dilate then Erode (dashed lift line)
    dashed = np.zeros((13, 18), dtype=int)
    dashed[5:8, 1:5] = 1
    dashed[5:8, 7:11] = 1
    dashed[5:8, 13:17] = 1
    dilated = dilate(dashed)
    closed = erode(dilated)

    panels = [
        (axes[0, 0], road_text, "Road + thin text stroke", ACCENT_CYAN),
        (axes[0, 1], eroded, "1. Erode (shave 1 px):\ntext & dot VANISH!", ORANGE_LIFT),
        (axes[0, 2], opened, "2. Dilate back (Opening):\nclean road restored!", GPS_EMERALD),
        (axes[1, 0], dashed, "Dashed orange ski lift\n(2-px gaps)", ORANGE_LIFT),
        (axes[1, 1], dilated, "1. Dilate (puff 1 px):\ndashes fuse together!", AMBER_PIN),
        (axes[1, 2], closed, "2. Erode back (Closing):\none continuous lift line!", GPS_EMERALD),
    ]
    for ax, grid, title, col in panels:
        ax.set_xlim(0, grid.shape[1])
        ax.set_ylim(0, grid.shape[0])
        for r in range(grid.shape[0]):
            for c in range(grid.shape[1]):
                fc = col if grid[r, c] else "#F8FAFC"
                ax.add_patch(Rectangle((c, grid.shape[0] - 1 - r), 0.94, 0.94, fc=fc, ec=SLATE_LIGHT, lw=0.6))
        ax.set_aspect("equal")
        ax.set_title(title, fontsize=8.5)
        ax.axis("off")

    figure.tight_layout()
    save_figure(figure, "concept_morphology_visual.png")


def figure_concept_kruskal_swap() -> None:
    """Visual proof of Kruskal's Cut Property & edge swap on disconnected trail islands."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.6))

    for ax in (left, right):
        ax.axis("off")
        ax.set_xlim(0, 10)
        ax.set_ylim(0, 6)
        ax.add_patch(FancyBboxPatch((0.3, 0.7), 3.9, 4.6, boxstyle="round,pad=0.2", fc="#EFF6FF", ec=ACCENT_CYAN, ls="--"))
        ax.add_patch(FancyBboxPatch((5.8, 0.7), 3.9, 4.6, boxstyle="round,pad=0.2", fc="#ECFDF5", ec=GPS_EMERALD, ls="--"))
        ax.text(2.25, 5.05, "Island Group S", ha="center", fontsize=8.5, color=SLATE_DEEP, weight="bold")
        ax.text(7.75, 5.05, "Rest of Map (V \\ S)", ha="center", fontsize=8.5, color=SLATE_DEEP, weight="bold")
        ax.axvline(5.0, color=SLATE_MUTED, ls=":", lw=1.4)
        ax.text(5.0, 5.6, "THE CUT", ha="center", fontsize=7.5, color=SLATE_MUTED, weight="bold")

    pts = {"A": (1.4, 3.8), "B": (3.1, 1.8), "C": (6.9, 3.8), "D": (8.5, 1.8)}
    for ax in (left, right):
        ax.plot([pts["A"][0], pts["B"][0]], [pts["A"][1], pts["B"][1]], color=SLATE_INK, lw=2.2)
        ax.plot([pts["C"][0], pts["D"][0]], [pts["C"][1], pts["D"][1]], color=SLATE_INK, lw=2.2)
        for name, (x, y) in pts.items():
            ax.scatter([x], [y], s=210, color=PAPER_CREAM, edgecolor=SLATE_DEEP, lw=1.5, zorder=5)
            ax.text(x, y, name, ha="center", va="center", weight="bold", fontsize=8.5, zorder=6)

    # Left: rival forest uses expensive bridge e' (cost 3.9); adding cheapest e_k (cost 1.8) makes a cycle
    left.plot([pts["B"][0], pts["D"][0]], [pts["B"][1], pts["D"][1]], color=CORAL_NORTH, lw=2.6)
    left.text(5.8, 1.4, "Rival bridge e' (3.9)", ha="center", fontsize=8, color=CORAL_NORTH, weight="bold")
    left.plot([pts["A"][0], pts["C"][0]], [pts["A"][1], pts["C"][1]], "--", color=GPS_EMERALD, lw=2.4)
    left.text(4.2, 4.15, "Add cheapest e_k (1.8)\n→ forms a cycle!", ha="center", fontsize=8, color=GPS_EMERALD, weight="bold")
    left.set_title("1. Add Kruskal's cheapest bridge e_k to rival T*")

    # Right: drop e', keep e_k -> cheaper and cycle-free!
    right.plot([pts["B"][0], pts["D"][0]], [pts["B"][1], pts["D"][1]], ":", color=SLATE_MUTED, lw=1.4)
    right.text(5.8, 1.4, "Drop e' (save 3.9!)", ha="center", fontsize=8, color=SLATE_MUTED)
    right.plot([pts["A"][0], pts["C"][0]], [pts["A"][1], pts["C"][1]], color=GPS_EMERALD, lw=2.8)
    right.text(4.2, 4.15, "Keep e_k (cost 1.8)\nTotal saves 2.1!", ha="center", fontsize=8, color=GPS_EMERALD, weight="bold")
    right.set_title("2. Swap out e' → always cheaper & cycle-free!")

    figure.tight_layout()
    save_figure(figure, "concept_kruskal_swap.png")


def figure_concept_gnss_trilateration() -> None:
    """Visual explanation of GNSS trilateration & why cliff geometry smears HDOP."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.8))

    def draw_sats(ax, sat_positions, title, note):
        hiker = np.array([0.0, 0.0])
        for sx, sy in sat_positions:
            r = math.hypot(sx, sy)
            # Noisy band r +/- 0.25
            ax.add_patch(Circle((sx, sy), r + 0.22, fc="none", ec=ACCENT_CYAN, lw=1.1, ls="--", alpha=0.8))
            ax.add_patch(Circle((sx, sy), max(0.1, r - 0.22), fc="none", ec=ACCENT_CYAN, lw=1.1, ls="--", alpha=0.8))
            ax.scatter([sx], [sy], marker="s", s=70, color=AMBER_PIN, edgecolor=SLATE_DEEP, zorder=5)
        ax.scatter([0], [0], s=75, color=GPS_EMERALD, edgecolor=SLATE_DEEP, zorder=6)
        ax.set_aspect("equal")
        ax.set_xlim(-3.2, 3.2)
        ax.set_ylim(-2.6, 3.2)
        ax.set_title(title, fontsize=9)
        ax.text(0, -2.35, note, ha="center", fontsize=8, color=SLATE_DEEP, weight="bold")
        ax.set_xticks([])
        ax.set_yticks([])

    # Left: well-spread satellites around hiker -> tight intersection
    draw_sats(left, [(-2.4, 2.2), (2.5, 2.0), (0.2, -2.1)],
              "Open sky: satellites spread wide (low HDOP)",
              "Range bands cross near 90° → tight position fix!")
    left.add_patch(Circle((0, 0), 0.30, fc=GPS_EMERALD, alpha=0.35, ec=GPS_EMERALD, lw=1.5, zorder=4))

    # Right: bunched satellites on one side (blocked by mountain cliff) -> smeared oval
    draw_sats(right, [(-1.0, 2.4), (0.0, 2.5), (1.0, 2.4)],
              "Beside a cliff: satellites bunched on one side",
              "Range bands cross at shallow angles → wide sideways smear!")
    right.add_patch(Rectangle((-3.1, -2.0), 6.2, 0.85, fc=SLATE_MUTED, alpha=0.35, ec=SLATE_INK, lw=1))
    right.text(0, -1.58, "CLIFF / BUILDINGS BLOCKING SOUTHERN SKY", ha="center", fontsize=7.2, color=SLATE_DEEP, weight="bold")
    from matplotlib.patches import Ellipse
    right.add_patch(Ellipse((0, 0), 1.7, 0.45, fc=CORAL_NORTH, alpha=0.35, ec=CORAL_NORTH, lw=1.5, zorder=4))

    figure.tight_layout()
    save_figure(figure, "concept_gnss_trilateration.png")


def figure_concept_bayes_osm() -> None:
    """100-tile waffle grid showing visually why 9 out of 10 'missing' OSM features are still real."""
    figure, (left, right) = plt.subplots(1, 2, figsize=(9.6, 3.8))

    # Left: 10x10 grid of 100 OSM trails
    # 1 truly obsolete (coral), 10 real trails missed by CV (amber), 89 real trails found (emerald)
    left.set_xlim(0, 10)
    left.set_ylim(0, 10)
    for idx in range(100):
        r, c = divmod(idx, 10)
        if idx == 0:
            fc = CORAL_NORTH
        elif idx < 11:
            fc = AMBER_PIN
        else:
            fc = GPS_EMERALD
        left.add_patch(Rectangle((c + 0.08, 9 - r + 0.08), 0.84, 0.84, fc=fc, ec="white", lw=1.0))
    left.set_aspect("equal")
    left.axis("off")
    left.set_title("100 trails in OpenStreetMap")
    legend_handles = [
        Rectangle((0, 0), 1, 1, fc=GPS_EMERALD, label="89 real & found by CV"),
        Rectangle((0, 0), 1, 1, fc=AMBER_PIN, label="10 real, missed by CV (10% miss)"),
        Rectangle((0, 0), 1, 1, fc=CORAL_NORTH, label="1 actually gone (1% obsolete)"),
    ]
    left.legend(handles=legend_handles, loc="lower center", bbox_to_anchor=(0.5, -0.24), fontsize=7.8, frameon=True)

    # Right: zoom into the 11 "missing" tiles -> Bayes' rule!
    right.axis("off")
    right.set_xlim(0, 10)
    right.set_ylim(0, 10)
    right.set_title("Bayes' Rule: zoom into the 11 'missing' trails")
    for k in range(11):
        fc = CORAL_NORTH if k == 0 else AMBER_PIN
        right.add_patch(Rectangle((0.6 + k * 0.8, 6.2), 0.72, 1.4, fc=fc, ec=SLATE_DEEP, lw=0.9))
    right.text(1.0, 8.0, "1 gone", ha="center", fontsize=8, color=CORAL_NORTH, weight="bold")
    right.text(5.4, 8.0, "10 still really there (CV just missed them!)", ha="center", fontsize=8, color="#B45309", weight="bold")
    right.add_patch(FancyBboxPatch((0.6, 1.2), 8.8, 3.8, boxstyle="round,pad=0.2", fc="#FFFBEB", ec=AMBER_PIN, lw=1.4))
    right.text(5.0, 3.8, "P(actually gone | missed by scan) = 1 / 11 ≈ 9%",
               ha="center", fontsize=9.5, weight="bold", color=SLATE_DEEP)
    right.text(5.0, 2.25, "91% of 'missing' features are FALSE ALARMS!\nAuto-deleting them would vandalize OpenStreetMap.\nThat is why TrailGraph asks a human first.",
               ha="center", va="center", fontsize=8.3, color=SLATE_INK)

    figure.tight_layout()
    save_figure(figure, "concept_bayes_osm.png")


def figure_math_cypher_explosion() -> None:
    """Three-panel Part IV Math Room chart calibrated to demo/trailgraph-20261211-1333.rl:
    (Left) Combinatorial path explosion [*1..d] vs linear BFS node settling on Gyoda park;
    (Center) Relational B-tree index joins O(k log E) vs RelateDB index-free adjacency O(k * d_avg);
    (Right) Measured RelateDB 1.5 write times for UNWIND MATCH vs chunked WHERE id IN $ids on Funabashi town.
    """
    figure, (left_axis, center_axis, right_axis) = plt.subplots(1, 3, figsize=(13.6, 4.3))
    indigo_accent = "#4F46E5"

    # --- Panel 1 (Left): Exact measured path explosion from 北入口 on Gyoda park (254 junctions) ---
    hop_depths = np.arange(1, 11)
    distinct_nodes_bfs = np.array([2, 5, 8, 12, 19, 31, 47, 59, 69, 76])
    simple_paths_cum = np.array([2, 5, 8, 12, 21, 46, 99, 187, 341, 616])
    opencypher_trails_cum = np.array([2, 7, 15, 32, 61, 133, 316, 939, 3009, 10741])
    relate_measured_hops = np.arange(1, 10)
    relate_measured_paths = np.array([2, 8, 19, 46, 93, 213, 477, 1328, 3946])

    # Extrapolation guide b^d with effective branching factor b = 2.65
    extrap_hops = np.arange(8, 15)
    extrap_curve = 1328.0 * (2.65 ** (extrap_hops - 8))

    left_axis.semilogy(hop_depths, opencypher_trails_cum, "s-", color=CORAL_NORTH, lw=2.0, ms=4.5,
                       label="Junction trails (no repeat edge)")
    left_axis.semilogy(relate_measured_hops, relate_measured_paths, "o-", color=ORANGE_LIFT, lw=2.2, ms=5.0,
                       label="RelateDB [*1..d] (incl. poi_snap)")
    left_axis.semilogy(extrap_hops, extrap_curve, ":", color=CORAL_NORTH, lw=1.6,
                       label="~2.65^d blowup (>2 min by d≈14)")
    left_axis.semilogy(hop_depths, simple_paths_cum, "^--", color=indigo_accent, lw=1.7, ms=4.5,
                       label="Simple paths (no repeat node)")
    left_axis.semilogy(hop_depths, distinct_nodes_bfs, "D-", color=GPS_EMERALD, lw=2.3, ms=5.0,
                       label="shortestPath BFS nodes settled")
    left_axis.axhline(241, color=GPS_EMERALD, ls="--", lw=1.0, alpha=0.65)
    left_axis.text(1.2, 290, "Main component cap: 241 junctions", fontsize=7.0, color=GPS_EMERALD, weight="bold")
    left_axis.annotate("d=9: 3,946 paths\n(825 ms in RelateDB)", xy=(9, 3946), xytext=(4.2, 22000),
                       arrowprops=dict(arrowstyle="->", color=SLATE_DEEP, lw=1.1),
                       fontsize=7.3, color=SLATE_DEEP, weight="bold",
                       bbox=dict(fc="#FFF7ED", ec=ORANGE_LIFT, pad=2.2, lw=0.8))
    left_axis.annotate("shortestPath to ALL\n60 POIs: 18.9 ms!", xy=(10, 76), xytext=(5.0, 6.5),
                       arrowprops=dict(arrowstyle="->", color=GPS_EMERALD, lw=1.2),
                       fontsize=7.3, color="#065F46", weight="bold",
                       bbox=dict(fc="#ECFDF5", ec=GPS_EMERALD, pad=2.2, lw=0.8))
    left_axis.set_xlim(0.7, 14.3)
    left_axis.set_ylim(1.2, 2.5e6)
    left_axis.set_xlabel("Max hop limit d (Gyoda park, from North Entrance)")
    left_axis.set_ylabel("Paths / nodes explored (log scale)")
    left_axis.set_title("1. Combinatorial explosion vs. shortestPath")
    left_axis.grid(True, which="major", color=SLATE_LIGHT, lw=0.7)
    left_axis.legend(loc="upper left", fontsize=6.6, framealpha=0.94)

    # --- Panel 2 (Center): B-tree joins O(k log E) vs Index-Free Adjacency O(k * d_avg) ---
    center_axis.axis("off")
    center_axis.set_xlim(0, 10)
    center_axis.set_ylim(0, 10)
    center_axis.set_title("2. B-tree join vs. index-free adjacency")

    # Top half: Relational B-tree index search per hop
    center_axis.add_patch(FancyBboxPatch((0.25, 5.25), 9.5, 4.35, boxstyle="round,pad=0.18",
                                         fc="#FFF1F2", ec=CORAL_NORTH, lw=1.3))
    center_axis.text(5.0, 9.22, "Relational SQL JOIN: O(k · log₂ E) per k-hop path",
                     ha="center", fontsize=8.1, weight="bold", color="#9F1239")
    center_axis.text(5.0, 8.70, "Every hop climbs down a global B-tree over all E = 14,219 edges",
                     ha="center", fontsize=7.0, color=SLATE_INK)
    # Mini B-tree boxes
    for level_idx, (box_x, box_y, box_w, label) in enumerate([
        (3.8, 7.65, 2.4, "B-tree Root"),
        (2.1, 6.65, 2.3, "Internal Page"),
        (5.6, 6.65, 2.3, "Internal Page"),
        (0.7, 5.60, 2.8, "Leaf: edges[from=j1]"),
        (6.3, 5.60, 2.9, "Repeat log₂(E)≈14\ncomparisons/hop!"),
    ]):
        facecolor = "#FFE4E6" if level_idx < 4 else "#FFFFFF"
        edgecolor = CORAL_NORTH if level_idx < 4 else "#9F1239"
        center_axis.add_patch(FancyBboxPatch((box_x, box_y), box_w, 0.65, boxstyle="round,pad=0.08",
                                             fc=facecolor, ec=edgecolor, lw=0.9))
        center_axis.text(box_x + box_w / 2, box_y + 0.32, label, ha="center", va="center",
                         fontsize=6.7, color=SLATE_DEEP, weight="bold" if level_idx == 4 else "normal")
    center_axis.annotate("", xy=(3.25, 7.35), xytext=(4.6, 7.65), arrowprops=dict(arrowstyle="->", color=CORAL_NORTH, lw=1.2))
    center_axis.annotate("", xy=(6.75, 7.35), xytext=(5.4, 7.65), arrowprops=dict(arrowstyle="->", color=SLATE_MUTED, lw=1.0))
    center_axis.annotate("", xy=(2.1, 6.32), xytext=(3.1, 6.65), arrowprops=dict(arrowstyle="->", color=CORAL_NORTH, lw=1.2))
    center_axis.annotate("", xy=(6.25, 5.95), xytext=(3.60, 5.95),
                         arrowprops=dict(arrowstyle="->", color=CORAL_NORTH, lw=1.3, ls="--"))

    # Bottom half: RelateDB Index-Free Adjacency pointer hopping
    center_axis.add_patch(FancyBboxPatch((0.25, 0.35), 9.5, 4.35, boxstyle="round,pad=0.18",
                                         fc="#ECFDF5", ec=GPS_EMERALD, lw=1.3))
    center_axis.text(5.0, 4.32, "RelateDB Adjacency: O(k · d_avg) — independent of E!",
                     ha="center", fontsize=8.1, weight="bold", color="#065F46")
    center_axis.text(5.0, 3.80, "Each node holds direct pointers to its ~2.8 neighbours (Gyoda park)",
                     ha="center", fontsize=7.0, color=SLATE_INK)
    node_boxes = [
        (0.55, 1.50, 2.25, "j_split_149\nptr → [e1, e2]"),
        (3.85, 1.50, 2.30, "j_15\nptr → [e3, e4, e5]"),
        (7.20, 1.50, 2.25, "j_44\nptr → [e6, e7]"),
    ]
    for box_x, box_y, box_w, label in node_boxes:
        center_axis.add_patch(FancyBboxPatch((box_x, box_y), box_w, 1.25, boxstyle="round,pad=0.08",
                                             fc="white", ec=GPS_EMERALD, lw=1.3))
        center_axis.text(box_x + box_w / 2, box_y + 0.625, label, ha="center", va="center",
                         fontsize=6.8, color=SLATE_DEEP, weight="bold")
    center_axis.annotate("", xy=(3.78, 2.12), xytext=(2.88, 2.12),
                         arrowprops=dict(arrowstyle="-|>", color=GPS_EMERALD, lw=2.2))
    center_axis.annotate("", xy=(7.12, 2.12), xytext=(6.22, 2.12),
                         arrowprops=dict(arrowstyle="-|>", color=GPS_EMERALD, lw=2.2))
    center_axis.text(3.33, 3.08, "O(1) ptr", ha="center", fontsize=6.7, color="#065F46", weight="bold")
    center_axis.text(6.67, 3.08, "O(1) ptr", ha="center", fontsize=6.7, color="#065F46", weight="bold")
    center_axis.text(5.0, 0.78, "10× more maps in trailgraph.rl → 0% slower per hop!",
                     ha="center", fontsize=7.2, color="#065F46", weight="bold")

    # --- Panel 3 (Right): Measured UNWIND vs Chunked WHERE IN on Funabashi town (5,698 PATH_TO edges) ---
    batch_sizes_unwind = np.array([50, 200, 400, 1000])
    unwind_ms = np.array([1685.5, 5771.9, 6501.6, 14215.7])
    batch_sizes_in = np.array([50, 200, 400, 1000, 2000])
    where_in_ms = np.array([29.0, 19.5, 23.9, 30.7, 45.9])

    # Linear O(R * E) fit extrapolated from R=1000 to R=2000
    extrap_batch = np.array([1000, 2000])
    extrap_unwind_ms = np.array([14215.7, 28431.4])

    right_axis.plot(batch_sizes_unwind, unwind_ms / 1000.0, "o-", color=CORAL_NORTH, lw=2.2, ms=5.5,
                    label="UNWIND ... MATCH: O(R · E)")
    right_axis.plot(extrap_batch, extrap_unwind_ms / 1000.0, ":", color=CORAL_NORTH, lw=1.6,
                    label="Linear O(R · E) trend (~28.4 s)")
    right_axis.plot(batch_sizes_in, where_in_ms / 1000.0, "s-", color=ACCENT_CYAN, lw=2.4, ms=5.5,
                    markeredgecolor=SLATE_DEEP, label="WHERE r.id IN $ids: O(E + R)")
    right_axis.annotate("R=1,000 rows:\n14.22 s vs 0.031 s\n(463× speedup!)",
                        xy=(1000, 14.22), xytext=(380, 19.5),
                        arrowprops=dict(arrowstyle="->", color=SLATE_DEEP, lw=1.2),
                        fontsize=7.4, weight="bold", color=SLATE_DEEP,
                        bbox=dict(fc="#FEF2F2", ec=CORAL_NORTH, pad=2.5, lw=0.9))
    right_axis.annotate("R=2,000 chunk:\n45.9 ms flat!", xy=(2000, 0.046), xytext=(1200, 5.2),
                        arrowprops=dict(arrowstyle="->", color="#0E7490", lw=1.2),
                        fontsize=7.4, weight="bold", color="#0E7490",
                        bbox=dict(fc="#ECFEFF", ec=ACCENT_CYAN, pad=2.5, lw=0.9))
    right_axis.set_xlim(0, 2150)
    right_axis.set_ylim(-0.8, 30.5)
    right_axis.set_xlabel("Rows updated R (Funabashi town, 5,698 PATH_TO)")
    right_axis.set_ylabel("RelateDB 1.5 execute_ms (seconds)")
    right_axis.set_title("3. Planner cliff: UNWIND vs. chunked IN")
    right_axis.grid(True, color=SLATE_LIGHT, lw=0.7)
    right_axis.legend(loc="upper left", fontsize=6.9, framealpha=0.94)

    figure.tight_layout(w_pad=1.6)
    save_figure(figure, "math_cypher_explosion.png")


def figure_cypher_execution_pipeline() -> None:
    """Two-lane visual anatomy of TrailGraph's RelateDB query pipelines on demo/trailgraph-20261211-1333.rl:
    Top lane: Declarative Cypher (buildPoiSearchCypher) with Kleene 3-valued NULL guard & DISTINCT;
    Bottom lane: Procedure escape hatch (CALL trailgraph.route_from_gps) with PathFilter + BinaryHeap Dijkstra.
    """
    figure, axis = plt.subplots(figsize=(13.2, 6.2))
    axis.axis("off")
    axis.set_xlim(0, 14.0)
    axis.set_ylim(0, 8.2)
    indigo_accent = "#4F46E5"

    axis.text(7.0, 7.92, "Inside TrailGraph's Dual Query Engine (Measured on demo/trailgraph-20261211-1333.rl)",
              ha="center", va="center", fontsize=11.0, weight="bold", color=SLATE_DEEP, parse_math=False)

    # --- Top Lane Background: Declarative Cypher (Smart Search / buildPoiSearchCypher) ---
    axis.add_patch(FancyBboxPatch((0.2, 4.25), 13.6, 3.35, boxstyle="round,pad=0.14",
                                  fc="#F0F9FF", ec="#0284C7", lw=1.3))
    axis.text(0.45, 7.36, "LANE A — Declarative RelateDB Cypher: buildPoiSearchCypher (Gyoda park · map-1796959911-2 · 2.24 ms)",
              ha="left", va="center", fontsize=8.6, weight="bold", color="#0369A1", parse_math=False)

    lane_a_boxes = [
        (0.45, 4.55, 2.95, 2.45, "#1E1E1E", "#38BDF8", "white",
         "1. ASCII Pattern & Params",
         "MATCH (p:POI {map_id:$map_id})\n  -[:SNAPPED_TO]->()\nWHERE (toLower(coalesce(\n  p.category,'')) IN ['park']\n  OR ...)\nRETURN DISTINCT ...\n$map_id = 'map-1796959911-2'"),
        (3.85, 4.55, 2.65, 2.45, "#FFFFFF", "#0284C7", SLATE_DEEP,
         "2. MorselPipeline Expand",
         "Scans :POI nodes of map,\nfollows :SNAPPED_TO edges\ninto :Junction.\n\n61 snapped POIs matched\n(37 have name_en = NULL!)"),
        (6.95, 4.55, 3.35, 2.45, "#FFFBEB", "#D97706", SLATE_DEEP,
         "3. Kleene 3-Valued Gate",
         "Without coalesce():\n  NULL CONTAINS 'park' → NULL\n  NOT NULL → NULL (DROPPED!)\n\nWith coalesce(p.name_en, ''):\n  '' → FALSE; category/name\n  rescues all 37 JP-only POIs!"),
        (10.75, 4.55, 2.80, 2.45, "#ECFDF5", GPS_EMERALD, SLATE_DEEP,
         "4. DISTINCT & Wire Rows",
         "Deduplicates multi-snap POIs\n& sorts ORDER BY name.\n\nResult for 'park' / Koen:\n14 rows (Turf Plaza, Higashi\nPlaza, Japanese Garden...)\nin 2.24 ms"),
    ]
    for box_x, box_y, box_w, box_h, facecolor, edgecolor, text_color, heading, body in lane_a_boxes:
        axis.add_patch(FancyBboxPatch((box_x, box_y), box_w, box_h, boxstyle="round,pad=0.10",
                                      fc=facecolor, ec=edgecolor, lw=1.3))
        header_color = "#7DD3FC" if facecolor == "#1E1E1E" else edgecolor
        axis.text(box_x + box_w / 2, box_y + box_h - 0.28, heading, ha="center", va="center",
                  fontsize=7.9, weight="bold", color=header_color, parse_math=False)
        axis.text(box_x + 0.14, box_y + box_h - 0.54, body, ha="left", va="top",
                  fontsize=6.8, color=text_color, parse_math=False,
                  family="DejaVu Sans Mono" if facecolor == "#1E1E1E" else "DejaVu Sans",
                  linespacing=1.30)

    for arrow_start_x in (3.44, 6.54, 10.34):
        axis.annotate("", xy=(arrow_start_x + 0.37, 5.77), xytext=(arrow_start_x, 5.77),
                      arrowprops=dict(arrowstyle="-|>", color="#0284C7", lw=2.0))

    # --- Bottom Lane Background: Procedure Escape Hatch (CALL trailgraph.route_from_gps) ---
    axis.add_patch(FancyBboxPatch((0.2, 0.35), 13.6, 3.55, boxstyle="round,pad=0.14",
                                  fc="#F5F3FF", ec=indigo_accent, lw=1.3))
    axis.text(0.45, 3.66, "LANE B — Rust Procedure Escape Hatch: CALL trailgraph.route_from_gps (Funabashi town · map-1796963138-2)",
              ha="left", va="center", fontsize=8.6, weight="bold", color="#3730A3", parse_math=False)

    lane_b_boxes = [
        (0.45, 0.65, 2.95, 2.65, "#1E1E1E", "#A78BFA", "white",
         "1. Procedure Intercept",
         "CALL trailgraph.route_from_gps(\n  $user_lat, $user_lon,\n  \"Natsumi Hie Shrine\"\n)\n\nCaught in execute_map_cypher\n(trailgraph.rl stays READ-ONLY)"),
        (3.85, 0.65, 2.65, 2.65, "#FFFFFF", indigo_accent, SLATE_DEEP,
         "2. Edge-Predicate Prune",
         "Loads map edges into Rust\nHashMap adjacency list:\n• Drops :NEAR (non-walkable)\n• Enforces PathFilter / grade\n• Keeps :LIFT_TO uphill-only\n• Adds 6× GPS_CONNECTOR (×2)"),
        (6.95, 0.65, 3.35, 2.65, "#FFF7ED", ORANGE_LIFT, SLATE_DEEP,
         "3. BinaryHeap Dijkstra",
         "Minimises true metres:\n  2·snap + Σ dist_m(u, v)\nO((V + E) log V) in ~1 ms\n\nStale heap tickets skipped:\n  if cost > dist[u] + 1e-6\n  { continue; }"),
        (10.75, 0.65, 2.80, 2.65, "#ECFDF5", GPS_EMERALD, SLATE_DEEP,
         "4. Metric Optimal Route",
         "Matsumoto Kiyoshi → Shrine:\n• Dijkstra: 10 hops · 432.3 m\n• Cypher BFS: 9 hops · 947.8 m\n\nSaves 515.5 m over hop-count\nshortestPath!"),
    ]
    for box_x, box_y, box_w, box_h, facecolor, edgecolor, text_color, heading, body in lane_b_boxes:
        axis.add_patch(FancyBboxPatch((box_x, box_y), box_w, box_h, boxstyle="round,pad=0.10",
                                      fc=facecolor, ec=edgecolor, lw=1.3))
        header_color = "#C4B5FD" if facecolor == "#1E1E1E" else edgecolor
        axis.text(box_x + box_w / 2, box_y + box_h - 0.28, heading, ha="center", va="center",
                  fontsize=7.9, weight="bold", color=header_color, parse_math=False)
        axis.text(box_x + 0.14, box_y + box_h - 0.58, body, ha="left", va="top",
                  fontsize=6.8, color=text_color, parse_math=False,
                  family="DejaVu Sans Mono" if facecolor == "#1E1E1E" else "DejaVu Sans",
                  linespacing=1.30)

    for arrow_start_x in (3.44, 6.54, 10.34):
        axis.annotate("", xy=(arrow_start_x + 0.37, 1.97), xytext=(arrow_start_x, 1.97),
                      arrowprops=dict(arrowstyle="-|>", color=indigo_accent, lw=2.0))

    figure.tight_layout()
    save_figure(figure, "cypher_execution_pipeline.png")


def figure_graph_schema_visual_map() -> None:
    """Illustrated property-graph topology map of TrailGraph populated with real nodes and edges
    from Niseko ski resort (map-1796960290-2) in demo/trailgraph-20261211-1333.rl.
    """
    figure, axis = plt.subplots(figsize=(13.6, 7.0))
    axis.axis("off")
    axis.set_xlim(0, 14.4)
    axis.set_ylim(0, 8.8)
    indigo_accent = "#4F46E5"

    axis.text(7.2, 8.52, "TrailGraph Property Graph Schema — Populated with Real Niseko Nodes (map-1796960290-2)",
              ha="center", va="center", fontsize=10.8, weight="bold", color=SLATE_DEEP, parse_math=False)

    # --- Top Metadata Strip: :MapRecord, :MapImage, and Isolated :OsmSeed ---
    axis.add_patch(FancyBboxPatch((0.3, 6.65), 4.75, 1.50, boxstyle="round,pad=0.12",
                                  fc="#EFF6FF", ec="#2563EB", lw=1.4))
    axis.text(2.675, 7.88, ":MapRecord  (1 per map)", ha="center", fontsize=8.4, weight="bold", color="#1D4ED8")
    axis.text(0.48, 7.58, "id: 'map-1796960290-2'   map_type: 'ski'\nnode_count: 1597 · edge_count: 3900 · poi_count: 182\ntransform_json + original_model_json (rectified)",
              ha="left", va="top", fontsize=6.9, color=SLATE_DEEP, family="DejaVu Sans Mono", linespacing=1.35)

    axis.add_patch(FancyBboxPatch((5.50, 6.65), 4.00, 1.50, boxstyle="round,pad=0.12",
                                  fc="#F0FDFA", ec="#0F766E", lw=1.4))
    axis.text(7.50, 7.88, ":MapImage  (no scn/map_id!)", ha="center", fontsize=8.4, weight="bold", color="#0F766E")
    axis.text(5.68, 7.58, "image_of: 'map-1796960290-2'\n• role:'photo'    4.46 MB PNG\n• role:'original' 603 KB JPEG",
              ha="left", va="top", fontsize=6.9, color=SLATE_DEEP, family="DejaVu Sans Mono", linespacing=1.35)

    axis.add_patch(FancyBboxPatch((9.95, 6.65), 4.15, 1.50, boxstyle="round,pad=0.12",
                                  fc="#FEFCE8", ec="#CA8A04", lw=1.4, ls="--"))
    axis.text(12.025, 7.88, ":OsmSeed  (osm_map_id isolated)", ha="center", fontsize=8.4, weight="bold", color="#A16207")
    axis.text(10.13, 7.58, "1,641 cached Overpass elements\nScoped by osm_map_id ONLY →\ninvisible to routers & exports!",
              ha="left", va="top", fontsize=6.9, color=SLATE_DEEP, linespacing=1.35)

    axis.annotate("", xy=(5.44, 7.40), xytext=(5.10, 7.40),
                  arrowprops=dict(arrowstyle="<->", color="#0F766E", lw=1.2, ls=":"))
    axis.annotate("", xy=(9.89, 7.40), xytext=(9.55, 7.40),
                  arrowprops=dict(arrowstyle="<->", color="#CA8A04", lw=1.2, ls=":"))

    # --- Main Routable Subgraph Canvas ---
    axis.add_patch(FancyBboxPatch((0.3, 1.25), 13.8, 5.05, boxstyle="round,pad=0.14",
                                  fc="#F8FAFC", ec=SLATE_MUTED, lw=1.1))
    axis.text(0.55, 6.02, "Live Subgraph Around Ace Family Pair Chairlift (Niseko · 1,597 Junctions · 182 POIs · 2,158 SKI_RUN · 62 LIFT_TO · 1,300 NEAR)",
              ha="left", va="center", fontsize=8.0, weight="bold", color=SLATE_INK)

    # Spaciously separated node coordinates
    coords = {
        "poi_ace": (1.65, 2.45),
        "poi_top": (1.65, 5.00),
        "j_bot": (4.95, 2.45),
        "j_top": (4.95, 5.00),
        "j_527": (8.90, 5.00),
        "j_531": (8.90, 2.45),
        "j_439": (12.85, 5.25),
        "j_528": (12.85, 3.70),
        "j_near": (12.85, 2.05),
    }

    # 1. Non-walkable :NEAR dashed halo (clean bottom arc from poi_ace to j_near)
    axis.add_patch(FancyArrowPatch((1.65, 1.98), (12.10, 1.88), connectionstyle="arc3,rad=0.11",
                                   arrowstyle="-|>", mutation_scale=13, lw=1.7, ls=(0, (4, 3)),
                                   color=CORAL_NORTH, zorder=2))
    axis.text(6.85, 1.48, ":NEAR {near_kind: 'poi_to_path', distance_m: 61.1 m → osm-j664}  — NEVER WALKABLE!",
              ha="center", va="center", fontsize=7.2, color="#BE123C", weight="bold",
              bbox=dict(fc="#FFF1F2", ec=CORAL_NORTH, pad=2.2, lw=0.8), zorder=6)

    axis.add_patch(FancyArrowPatch((9.65, 2.38), (12.10, 2.12), connectionstyle="arc3,rad=0.0",
                                   arrowstyle="-|>", mutation_scale=13, lw=1.6, ls=(0, (4, 3)),
                                   color=CORAL_NORTH, zorder=2))
    axis.text(10.88, 2.66, ":NEAR {dead_end_to_path}\n(gap diagnostic only)",
              ha="center", va="center", fontsize=6.7, color="#BE123C", weight="bold",
              bbox=dict(fc="#FFF1F2", ec=CORAL_NORTH, pad=1.6, lw=0.6))

    # 2. :SNAPPED_TO + poi_snap :PATH_TO (with generous gap between POI and Junction!)
    axis.annotate("", xy=(coords["j_bot"][0] - 0.78, coords["j_bot"][1]),
                  xytext=(coords["poi_ace"][0] + 1.18, coords["poi_ace"][1]),
                  arrowprops=dict(arrowstyle="-|>", color="#0D9488", lw=2.3))
    axis.text(3.50, 2.90, ":SNAPPED_TO\ndist_m: 0.0\n(+2× PATH_TO)", ha="center", va="center",
              fontsize=6.7, color="#0F766E", weight="bold",
              bbox=dict(fc="#F0FDFA", ec="#0D9488", pad=1.6, lw=0.6))

    axis.annotate("", xy=(coords["j_top"][0] - 0.78, coords["j_top"][1]),
                  xytext=(coords["poi_top"][0] + 1.18, coords["poi_top"][1]),
                  arrowprops=dict(arrowstyle="-|>", color="#0D9488", lw=2.3))
    axis.text(3.50, 5.40, ":SNAPPED_TO\ndist_m: 0.0", ha="center", va="center",
              fontsize=6.7, color="#0F766E", weight="bold",
              bbox=dict(fc="#F0FDFA", ec="#0D9488", pad=1.6, lw=0.6))

    # 3. ONE-WAY UPHILL :LIFT_TO arrow (osm-j1 -> osm-j2)
    axis.annotate("", xy=(coords["j_top"][0], coords["j_top"][1] - 0.50),
                  xytext=(coords["j_bot"][0], coords["j_bot"][1] + 0.50),
                  arrowprops=dict(arrowstyle="-|>", color=ORANGE_LIFT, lw=3.4))
    axis.text(6.60, 3.74, ":LIFT_TO (ONE-WAY UPHILL!)\ndistance_m: 839.2 m\nbidirectional: false\n✕ no -rev edge stored",
              ha="center", va="center", fontsize=7.1, color="#C2410C", weight="bold",
              bbox=dict(fc="#FFF7ED", ec=ORANGE_LIFT, pad=2.8, lw=1.0), zorder=5)

    # 4. Bidirectional :SKI_RUN pairs (forward + -rev)
    def draw_bidir_edge(start_key: str, end_key: str, color: str, label: str, label_pos, rad=0.14):
        start_pt = coords[start_key]
        end_pt = coords[end_key]
        axis.add_patch(FancyArrowPatch(start_pt, end_pt, connectionstyle=f"arc3,rad={rad}",
                                       arrowstyle="-|>", mutation_scale=12, lw=1.9, color=color,
                                       shrinkA=30, shrinkB=30, zorder=2))
        axis.add_patch(FancyArrowPatch(end_pt, start_pt, connectionstyle=f"arc3,rad={rad}",
                                       arrowstyle="-|>", mutation_scale=12, lw=1.5, ls="--", color=color,
                                       shrinkA=30, shrinkB=30, zorder=2))
        axis.text(label_pos[0], label_pos[1], label, ha="center", va="center", fontsize=6.7, color=SLATE_DEEP,
                  weight="bold", bbox=dict(fc="white", ec=color, pad=1.8, lw=0.75, alpha=0.96), zorder=5)

    draw_bidir_edge("j_top", "j_527", GPS_EMERALD, ":SKI_RUN (beginner)\n33.1 m (fwd + -rev)", (6.92, 5.56))
    draw_bidir_edge("j_527", "j_439", GPS_EMERALD, ":SKI_RUN (beginner)\n103.7 m", (10.88, 5.62))
    draw_bidir_edge("j_527", "j_528", "#2563EB", ":SKI_RUN (parallel)\n61.1 m & 100.4 m", (10.88, 3.85), rad=0.16)
    draw_bidir_edge("j_bot", "j_531", indigo_accent, ":SKI_RUN (beginner)\n355.4 m · flat mid[...]", (6.92, 2.02))

    # Draw POI pill boxes (compact width so plenty of breathing room before Junctions!)
    for key, title, subtitle in [
        ("poi_ace", ":POI  Ace family pair", "cat:'station' · osm-242920053"),
        ("poi_top", ":POI  Lift station", "cat:'station' · osm-242920052"),
    ]:
        px, py = coords[key]
        axis.add_patch(FancyBboxPatch((px - 1.15, py - 0.44), 2.30, 0.88, boxstyle="round,pad=0.07",
                                      fc="#ECFEFF", ec="#0891B2", lw=1.6, zorder=4))
        axis.text(px, py + 0.14, title, ha="center", va="center", fontsize=7.3, weight="bold", color="#0E7490", zorder=5)
        axis.text(px, py - 0.18, subtitle, ha="center", va="center", fontsize=6.1, color=SLATE_INK, zorder=5)

    # Draw Junction badges
    for key, short_id, role_note, facecolor, edgecolor in [
        ("j_bot", "osm-j1", "lift base", "#FFFFFF", SLATE_DEEP),
        ("j_top", "osm-j2", "lift summit", "#FFFFFF", SLATE_DEEP),
        ("j_527", "osm-j527", "run fork", "#FFFFFF", SLATE_DEEP),
        ("j_439", "osm-j439", "slope A", "#FFFFFF", SLATE_DEEP),
        ("j_528", "osm-j528", "slope B", "#FFFFFF", SLATE_DEEP),
        ("j_531", "osm-j531", "lower run", "#FFFFFF", SLATE_DEEP),
        ("j_near", "osm-j664", "nearby node", "#FFF1F2", CORAL_NORTH),
    ]:
        jx, jy = coords[key]
        axis.add_patch(FancyBboxPatch((jx - 0.72, jy - 0.40), 1.44, 0.80, boxstyle="round,pad=0.12",
                                      fc=facecolor, ec=edgecolor, lw=1.5, zorder=4))
        axis.text(jx, jy + 0.14, ":Junction", ha="center", va="center", fontsize=6.5, color=SLATE_MUTED, weight="bold", zorder=5)
        axis.text(jx, jy - 0.14, f"{short_id}\n({role_note})", ha="center", va="center", fontsize=6.4, color=SLATE_DEEP, weight="bold", zorder=5)

    # --- Legend Footer Bar ---
    legend_handles = [
        Line2D([0], [0], color=ORANGE_LIFT, lw=3.0, label=":LIFT_TO (one-way uphill only)"),
        Line2D([0], [0], color=GPS_EMERALD, lw=2.0, label=":SKI_RUN / :PATH_TO (forward + -rev pair)"),
        Line2D([0], [0], color="#0D9488", lw=2.2, label=":SNAPPED_TO (POI → Junction attachment)"),
        Line2D([0], [0], color=CORAL_NORTH, lw=1.8, ls="--", label=":NEAR (spatial hint — excluded from routers)"),
    ]
    axis.legend(handles=legend_handles, loc="lower center", bbox_to_anchor=(0.5, 0.01),
                ncol=4, fontsize=7.6, frameon=True, facecolor="white", edgecolor=SLATE_LIGHT)

    figure.tight_layout()
    save_figure(figure, "graph_schema_visual_map.png")


def figure_portrait_wessel() -> None:
    """Engraved cameo plate for Caspar Wessel (no authentic contemporary portrait survives)."""
    out_dir = ASSET_DIRECTORY / "portraits"
    out_dir.mkdir(exist_ok=True)
    figure, ax = plt.subplots(figsize=(3.6, 3.6))
    figure.patch.set_facecolor("#FAF7F0")
    ax.set_facecolor("#FAF7F0")
    ax.set_xlim(-1.2, 1.2)
    ax.set_ylim(-1.2, 1.2)
    ax.set_aspect("equal")
    ax.axis("off")

    # Fine engraving concentric hatch rings and border
    t = np.linspace(0, 2 * np.pi, 360)
    for r, lw, alpha in [(1.12, 1.6, 0.75), (1.06, 0.7, 0.55), (0.94, 1.1, 0.65)]:
        ax.plot(r * np.cos(t), r * np.sin(t), color="#4A3F35", lw=lw, alpha=alpha)

    # Subtle background compass rose & complex rotation rays (+1, +i, -1, -i)
    for ang in np.linspace(0, 2 * np.pi, 16, endpoint=False):
        r0 = 0.28 if int(round(ang / (np.pi / 4))) % 2 == 0 else 0.52
        ax.plot([r0 * np.cos(ang), 0.90 * np.cos(ang)], [r0 * np.sin(ang), 0.90 * np.sin(ang)],
                color="#8B7B6B", lw=0.7, alpha=0.45)
    # 90-degree rotation arc (× i)
    arc = np.linspace(0, np.pi / 2, 40)
    ax.plot(0.68 * np.cos(arc), 0.68 * np.sin(arc), color="#5C4D3C", lw=1.4, ls="--", alpha=0.8)
    ax.annotate("", xy=(0.0, 0.68), xytext=(0.08, 0.675),
                arrowprops=dict(arrowstyle="->", lw=1.4, color="#5C4D3C"))

    # Classical 18th-century profile silhouette cameo (refined sepia-slate engraving)
    from matplotlib.path import Path as MplPath
    from matplotlib.patches import PathPatch
    profile_pts = [
        (0.32, -0.82), (0.28, -0.58), (0.14, -0.44),     # front lapel & cravat
        (0.04, -0.34), (0.04, -0.24),                    # throat & jaw
        (0.14, -0.20), (0.20, -0.14), (0.17, -0.06),     # chin, lower lip
        (0.20, -0.02), (0.17, 0.04), (0.25, 0.09),       # upper lip, nose
        (0.17, 0.22), (0.19, 0.34), (0.12, 0.46),        # brow & forehead
        (-0.04, 0.56), (-0.24, 0.54), (-0.36, 0.40),     # crown & tied hair
        (-0.40, 0.22), (-0.38, 0.02), (-0.46, -0.12),    # hair ribbon
        (-0.34, -0.26), (-0.48, -0.46), (-0.60, -0.68),  # broad coat shoulder
        (-0.62, -0.82), (0.32, -0.82),
    ]
    ax.add_patch(Polygon(profile_pts, closed=True, facecolor="#3D352E", edgecolor="#241E19", lw=1.0, zorder=4))
    # Subtle engraved cross-hatch lines over background medallion
    for y_h in np.linspace(-0.90, 0.90, 34):
        half = math.sqrt(max(0.0, 0.92 ** 2 - y_h ** 2))
        ax.plot([-half, half], [y_h, y_h], color="#9C8D7E", lw=0.35, alpha=0.28, zorder=1)

    figure.savefig(out_dir / "wessel.png", dpi=180, bbox_inches="tight", facecolor="#FAF7F0", pad_inches=0.05)
    plt.close(figure)
    print("wrote portraits/wessel.png")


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
    figure_math_procrustes()
    figure_math_hartley_newton()
    figure_math_lab_transfer()
    figure_math_box_to_gauss()
    figure_math_chamfer_error()
    figure_math_clamp_rayleigh()
    figure_math_graphs_coverage()
    figure_concept_anisotropy_rubberband()
    figure_concept_distance_metrics()
    figure_concept_transform_ladder()
    figure_concept_homogeneous_projection()
    figure_concept_lab_vs_rgb()
    figure_concept_otsu_cfar()
    figure_concept_hessian_speedbump()
    figure_concept_morphology_visual()
    figure_concept_kruskal_swap()
    figure_concept_gnss_trilateration()
    figure_concept_bayes_osm()
    figure_math_cypher_explosion()
    figure_cypher_execution_pipeline()
    figure_graph_schema_visual_map()
    figure_portrait_wessel()


if __name__ == "__main__":
    main()
