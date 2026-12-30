#!/usr/bin/env python3
"""Redraw the guide's figures for the printed page.

`docs/assets/generate_figures.py` draws wide PNGs for a screen. Shrunk to a book page their
labels end up around three points tall. This script runs the same drawing functions, so the
mathematics and the data stay in one place, and changes only the presentation: the size and
panel grid of each figure, the typeface, and the output format (vector PDF, or SVG for the web).

    python3 book/figures.py <output-directory> [--format pdf|svg] [--only name,name]
"""

from __future__ import annotations

import argparse
import inspect
import sys
from pathlib import Path

REPOSITORY_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPOSITORY_ROOT / "docs" / "assets"))

import matplotlib  # noqa: E402

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from matplotlib import font_manager  # noqa: E402
from matplotlib.lines import Line2D  # noqa: E402
from matplotlib.patches import FancyArrowPatch, Patch  # noqa: E402
from matplotlib.text import Annotation, Text  # noqa: E402
from matplotlib.transforms import ScaledTranslation  # noqa: E402

import generate_figures as guide_figures  # noqa: E402

TEXT_WIDTH_INCHES = 5.4
LANDSCAPE_WIDTH_INCHES = 7.35

FONT_DIRECTORIES = [
    Path("/usr/share/texlive/texmf-dist/fonts/opentype/adobe/sourcesanspro"),
    Path("/usr/share/texlive/texmf-dist/fonts/opentype/public/inconsolata"),
]
FONT_FILES = [
    "SourceSansPro-Regular.otf",
    "SourceSansPro-Bold.otf",
    "SourceSansPro-RegularIt.otf",
    "InconsolataN-Regular.otf",
    "InconsolataN-Bold.otf",
]

# The app's neon accents are made for a dark phone screen; on paper they need more ink.
PRINT_PALETTE = {
    "ACCENT_CYAN": "#0B8FAC",
    "ACCENT_TEAL": "#159A86",
    "GPS_EMERALD": "#0E8F66",
    "AMBER_PIN": "#F0A81C",
    "CORAL_NORTH": "#D6485F",
    "ORANGE_LIFT": "#DB6413",
    "SLATE_MUTED": "#8493A8",
}

# Drawing function -> `size` on the page in inches, `scale` from the drawing to the page (a 9 pt
# label prints at 9 x scale), `rows`, the panels per row where one long row must be folded, and
# `smallest`, the least size in points that a label may have on the page.
LAYOUTS: dict[str, dict] = {
    "figure_architecture": {"size": (LANDSCAPE_WIDTH_INCHES, 4.75), "scale": 0.66, "smallest": 5.4},
    "figure_graph_schema_visual_map": {"size": (LANDSCAPE_WIDTH_INCHES, 4.6), "scale": 0.68, "smallest": 5.3},
    "figure_cypher_execution_pipeline": {"size": (LANDSCAPE_WIDTH_INCHES, 4.3), "scale": 0.68, "smallest": 5.8},
    "figure_transform_journey": {"size": (5.4, 3.7), "scale": 0.66, "rows": [3, 2]},
    "figure_transform_tradeoffs": {"size": (5.4, 3.9), "scale": 0.60},
    "figure_tangent_plane_error": {"size": (5.4, 2.5), "scale": 0.64},
    "figure_pinch_rotation": {"size": (5.4, 5.0), "scale": 0.60},
    "figure_cv_pipeline": {"size": (5.4, 3.2), "scale": 0.66, "rows": [3, 2]},
    "figure_morphology": {"size": (5.4, 2.5), "scale": 0.64, "rows": [3, 2]},
    "figure_ridge_scale_space": {"size": (5.4, 3.0), "scale": 0.70},
    "figure_rectification": {"size": (5.4, 4.4), "scale": 0.70, "rows": [2, 1]},
    "figure_routing": {"size": (5.4, 5.0), "scale": 0.68, "rows": [2, 1]},
    "figure_gnss": {"size": (5.4, 4.4), "scale": 0.70, "rows": [2, 1], "wide_last_row": True},
    "figure_share_merge": {"size": (5.4, 1.95), "scale": 0.56, "smallest": 4.35},
    "figure_vlm_sanitize": {"size": (5.4, 2.5), "scale": 0.60},
    "figure_math_cypher_explosion": {"size": (LANDSCAPE_WIDTH_INCHES, 4.2), "scale": 0.68, "smallest": 5.0},
    "figure_concept_distance_metrics": {"size": (4.6, 4.3), "scale": 0.76, "rows": [2, 2]},
    "figure_concept_transform_ladder": {"size": (4.6, 4.0), "scale": 0.76, "rows": [2, 2]},
    "figure_concept_hessian_speedbump": {"size": (5.4, 1.9), "scale": 0.62},
    "figure_concept_morphology_visual": {"size": (5.4, 3.0), "scale": 0.68},
}
DEFAULT_LAYOUT = {"size": (TEXT_WIDTH_INCHES, 2.3), "scale": 0.68}

# Drawings that name the screen fonts get the book's own, with the screen font as a fallback for symbols.
BOOK_FAMILIES = {
    "DejaVu Sans": ["Source Sans Pro", "DejaVu Sans"],
    "DejaVu Sans Mono": ["InconsolataN", "DejaVu Sans Mono"],
}

original_subplots = plt.subplots

# ---- Labels that collide at book size -----------------------------------------------------------


def nudge(figure, start: str, right: float = 0, up: float = 0, halo: bool = False, **properties) -> None:
    """Move the labels that begin with `start` by points on the drawing, or clear what is behind."""
    for label in figure.findobj(Text):
        if not label.get_text().startswith(start):
            continue
        if isinstance(label, Annotation):
            to_page = label.axes.transData
            label.xyann = to_page.inverted().transform(to_page.transform(label.xyann) + np.array([right, up]) * figure.dpi / 72)
        else:
            shift = ScaledTranslation(right / 72, up / 72, figure.dpi_scale_trans)
            label.set_transform(label.get_transform() + shift)
        if halo:
            label.set_bbox({"fc": "white", "ec": "none", "pad": 1.0, "alpha": 0.92})
            label.set_zorder(20)
        label.set(**properties)


def legend_below(axes, columns: int = 1, drop: float = -0.17) -> None:
    handles, labels = axes.get_legend_handles_labels()
    if not handles:
        handles = axes.get_legend().legend_handles
        labels = [text.get_text() for text in axes.get_legend().get_texts()]
    axes.legend(handles, labels, loc="upper center", bbox_to_anchor=(0.5, drop), ncol=columns, fontsize=8, frameon=False)


def drop_overall_title(figure) -> None:
    """The caption already says what this one-line title says, at a size that can be read."""
    figure.suptitle("")


def arrange_anchor_conditioning(figure) -> None:
    nudge(figure, "pins close together", up=13)


def arrange_architecture(figure) -> None:
    nudge(figure, "events", rotation=90)
    nudge(figure, "Permissions:", fontsize=8.2)


def arrange_gnss(figure) -> None:
    fixes, radii, constellations = figure.axes[:3]
    legend_below(fixes)
    nudge(figure, "1.1774", right=-2, halo=True)
    constellations.set_ylim(0, 17)
    constellations.legend(loc="upper right", ncol=2, fontsize=8)


def arrange_vlm_sanitize(figure) -> None:
    nudge(figure, "Deciding per point", up=-7)


def arrange_routing(figure) -> None:
    nudge(figure, "x = p_k", right=-44, up=-16)


def arrange_pinch_rotation(figure) -> None:
    nudge(figure, "two fingers down", up=-60, right=6)
    nudge(figure, "q′ =", right=7)


def arrange_chamfer(figure) -> None:
    error_curve, stripes = figure.axes
    stripes.set_xlim(0.1, 10.7)
    nudge(figure, "1-pass", up=52)
    nudge(figure, "SE pass", up=52)


def arrange_clamp_rayleigh(figure) -> None:
    figure.axes[0].set_ylim(0, 6.2)
    nudge(figure, "Clamped to", halo=True)


def arrange_coverage(figure) -> None:
    nudge(figure, "d(y)", halo=True)
    nudge(figure, "Hausdorff", right=62)


def arrange_cypher_explosion(figure) -> None:
    for axes in (figure.axes[0], figure.axes[2]):
        legend_below(axes)


def arrange_anisotropy(figure) -> None:
    nudge(figure, "Circle squashed", up=-9)


def arrange_distance_metrics(figure) -> None:
    legend_below(figure.axes[3], columns=3, drop=0.0)


def arrange_transform_ladder(figure) -> None:
    nudge(figure, "Tilted window", up=-26)
    nudge(figure, "Thumbtacked", up=-26)


def arrange_lab_vs_rgb(figure) -> None:
    figure.axes[0].set_ylim(0, 295)
    figure.axes[0].legend(loc="upper center", ncol=3, fontsize=8)


def arrange_otsu_cfar(figure) -> None:
    figure.axes[1].set_ylim(0, 47)
    nudge(figure, "Found by both", up=10)


def arrange_kruskal_swap(figure) -> None:
    for start in ("Add cheapest", "Rival bridge", "Keep e_k", "Drop e'"):
        nudge(figure, start, halo=True)


def arrange_trilateration(figure) -> None:
    nudge(figure, "Range bands", up=-19)


ARRANGEMENTS = {
    "figure_anchor_conditioning": arrange_anchor_conditioning,
    "figure_architecture": arrange_architecture,
    "figure_concept_anisotropy_rubberband": arrange_anisotropy,
    "figure_concept_distance_metrics": arrange_distance_metrics,
    "figure_concept_gnss_trilateration": arrange_trilateration,
    "figure_concept_kruskal_swap": arrange_kruskal_swap,
    "figure_concept_lab_vs_rgb": arrange_lab_vs_rgb,
    "figure_concept_otsu_cfar": arrange_otsu_cfar,
    "figure_concept_transform_ladder": arrange_transform_ladder,
    "figure_gnss": arrange_gnss,
    "figure_math_chamfer_error": arrange_chamfer,
    "figure_math_clamp_rayleigh": arrange_clamp_rayleigh,
    "figure_math_cypher_explosion": arrange_cypher_explosion,
    "figure_math_graphs_coverage": arrange_coverage,
    "figure_pinch_rotation": arrange_pinch_rotation,
    "figure_rectification": drop_overall_title,
    "figure_routing": arrange_routing,
    "figure_transform_tradeoffs": drop_overall_title,
    "figure_vlm_sanitize": arrange_vlm_sanitize,
}

output_directory = Path(".")
output_format = "pdf"


def calling_figure() -> str:
    for frame in inspect.stack():
        if frame.function.startswith("figure_"):
            return frame.function
    return ""


def book_subplots(nrows=1, ncols=1, **options):
    """`plt.subplots` with the size and the rows of the book page."""
    layout = LAYOUTS.get(calling_figure(), DEFAULT_LAYOUT)
    figure_size = tuple(length / layout["scale"] for length in layout["size"])
    rows = layout.get("rows")
    if rows is None:
        return original_subplots(nrows, ncols, **{**options, "figsize": figure_size})
    figure = plt.figure(figsize=figure_size)
    grid = figure.add_gridspec(len(rows), 2 * max(rows))
    panels = []
    for row_index, panels_in_row in enumerate(rows):
        last_row = row_index == len(rows) - 1
        panel_span = 2 * max(rows) // panels_in_row if last_row and layout.get("wide_last_row") else 2
        first_column = max(rows) - panels_in_row * panel_span // 2
        for panel_index in range(panels_in_row):
            start = first_column + panel_index * panel_span
            panels.append(figure.add_subplot(grid[row_index, start : start + panel_span]))
    return figure, np.array(panels)


def restyle(figure, layout: dict) -> None:
    smallest = layout.get("smallest", 0) / layout["scale"]
    for label in figure.findobj(Text):
        family = BOOK_FAMILIES.get(label.get_fontfamily()[0])
        label.set_linespacing(1.12 if family else 0.95)
        if family:
            label.set_fontfamily(family)
        label.set_fontsize(max(label.get_fontsize(), smallest))
    for shape in figure.findobj(Line2D) + figure.findobj(Patch):
        shape.set_linewidth(shape.get_linewidth() * 0.85)
    if "rows" in layout:  # arrows between the panels of one long row point nowhere once it is folded
        for artist in list(figure.artists):
            if isinstance(artist, FancyArrowPatch):
                artist.remove()


def save_book_figure(figure, file_name: str) -> None:
    layout = LAYOUTS.get(calling_figure(), DEFAULT_LAYOUT)
    restyle(figure, layout)
    ARRANGEMENTS.get(calling_figure(), lambda _: None)(figure)
    if len(figure.axes) > 1:
        figure.tight_layout(pad=0.3, w_pad=1.2, h_pad=1.2)
    target = output_directory / Path(file_name).with_suffix("." + output_format).name
    undated = {"svg": {"Date": None}, "pdf": {"CreationDate": None}}.get(output_format)
    figure.savefig(target, bbox_inches="tight", pad_inches=0.02, dpi=300, metadata=undated)
    plt.close(figure)


def main() -> int:
    global output_directory, output_format
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output_directory", type=Path)
    parser.add_argument("--format", choices=["pdf", "svg", "png"], default="pdf")
    parser.add_argument("--only", default="")
    arguments = parser.parse_args()
    output_directory, output_format = arguments.output_directory, arguments.format
    output_directory.mkdir(parents=True, exist_ok=True)

    for directory in FONT_DIRECTORIES:
        for font_file in FONT_FILES:
            if (directory / font_file).exists():
                font_manager.fontManager.addfont(str(directory / font_file))
    plt.rcParams.update(
        {
            "font.family": ["Source Sans Pro", "DejaVu Sans"],
            "font.monospace": ["InconsolataN", "DejaVu Sans Mono"],
            "legend.handlelength": 1.5,
            "legend.labelspacing": 0.3,
            "legend.borderpad": 0.35,
            "legend.handletextpad": 0.5,
            "axes.titlepad": 5,
            "mathtext.fontset": "stixsans",
            "pdf.fonttype": 3,  # OpenType outlines; type 42 would mislabel them as TrueType
            "svg.fonttype": "path",
            "svg.hashsalt": "trailgraph",
            "axes.linewidth": 0.8,
            "xtick.major.width": 0.6,
            "ytick.major.width": 0.6,
        }
    )
    for name, color in PRINT_PALETTE.items():
        setattr(guide_figures, name, color)
    guide_figures.plt.subplots = book_subplots
    guide_figures.save_figure = save_book_figure

    wanted = {name for name in arguments.only.split(",") if name}
    drawing_functions = [
        function
        for name, function in inspect.getmembers(guide_figures, inspect.isfunction)
        if name.startswith("figure_") and name != "figure_portrait_wessel" and (not wanted or name in wanted)
    ]
    for function in drawing_functions:
        function()
    print(f"{len(drawing_functions)} figures in {output_directory}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
