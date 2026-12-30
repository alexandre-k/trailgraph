#!/usr/bin/env python3
"""Draw the cover and the part openers: a made-up mountain, its contour lines, and trails on it.

The trails are found the way the book finds them. Each one is a Dijkstra search over the terrain
in which climbing costs more than walking level, so they wind around the peaks like real paths;
the orange route is the shortest way through that trail graph. Everything is seeded and original.

    python3 book/artwork.py <output-directory> pdf|png
"""

from __future__ import annotations

import heapq
import sys
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from matplotlib.colors import LinearSegmentedColormap  # noqa: E402

PAGE_WIDTH, PAGE_HEIGHT = 7.5, 9.25  # inches
COLUMNS, ROWS = 150, 185
GROUND = LinearSegmentedColormap.from_list("ground", ["#10291F", "#17382F", "#1F4A3D", "#2A5C4B"])
CONTOUR, INDEX_CONTOUR, TRAIL, ROUTE, NODE = "#3F7561", "#5B9079", "#E9E0C8", "#E8702E", "#FFFFFF"


def terrain(seed: int) -> np.ndarray:
    random = np.random.default_rng(seed)
    x, y = np.meshgrid(np.linspace(0, PAGE_WIDTH, COLUMNS), np.linspace(0, PAGE_HEIGHT, ROWS))
    height = np.zeros_like(x)
    for scale, amplitude, count in [(2.3, 1.0, 5), (1.2, 0.55, 12), (0.6, 0.2, 26)]:
        for _ in range(count):
            center_x, center_y = random.uniform(-0.5, PAGE_WIDTH + 0.5), random.uniform(-0.5, PAGE_HEIGHT + 0.5)
            stretch, angle = random.uniform(0.6, 1.5), random.uniform(0, np.pi)
            along = (x - center_x) * np.cos(angle) + (y - center_y) * np.sin(angle)
            across = -(x - center_x) * np.sin(angle) + (y - center_y) * np.cos(angle)
            bump = np.exp(-((along / (scale * stretch)) ** 2 + (across * stretch / scale) ** 2))
            height += amplitude * random.choice([1, 1, -0.7]) * bump
    return (height - height.min()) / (height.max() - height.min())


def trail_costs(height: np.ndarray, start: tuple[int, int]) -> tuple[np.ndarray, dict]:
    """Dijkstra from one cell to every other; a step costs its length plus a price for climbing."""
    costs = np.full(height.shape, np.inf)
    costs[start] = 0.0
    previous: dict = {}
    queue = [(0.0, start)]
    steps = [(row, column, np.hypot(row, column)) for row in (-2, -1, 0, 1, 2) for column in (-2, -1, 0, 1, 2)
             if (row, column) != (0, 0) and np.gcd(abs(row), abs(column)) == 1]
    while queue:
        cost, cell = heapq.heappop(queue)
        if cost > costs[cell]:
            continue
        for row_step, column_step, length in steps:
            neighbour = (cell[0] + row_step, cell[1] + column_step)
            if not (0 <= neighbour[0] < height.shape[0] and 0 <= neighbour[1] < height.shape[1]):
                continue
            climb = abs(height[neighbour] - height[cell])
            next_cost = cost + length + 420.0 * climb**1.25
            if next_cost < costs[neighbour]:
                costs[neighbour] = next_cost
                previous[neighbour] = cell
                heapq.heappush(queue, (next_cost, neighbour))
    return costs, previous


def smooth_path(previous: dict, end: tuple[int, int]) -> np.ndarray:
    cells = [end]
    while cells[-1] in previous:
        cells.append(previous[cells[-1]])
    points = np.array([(column / (COLUMNS - 1) * PAGE_WIDTH, row / (ROWS - 1) * PAGE_HEIGHT) for row, column in cells])
    if len(points) > 6:
        padded = np.pad(points, ((3, 3), (0, 0)), mode="edge")
        kernel = np.array([1, 3, 6, 7, 6, 3, 1]) / 27
        smoothed = np.stack([np.convolve(padded[:, axis], kernel, mode="valid") for axis in (0, 1)], axis=1)
        smoothed[0], smoothed[-1] = points[0], points[-1]
        points = smoothed
    return points


def draw(target: Path, seed: int, places: list[tuple[float, float]], links: list[tuple[int, int]], ends: tuple[int, int]) -> None:
    height = terrain(seed)
    figure = plt.figure(figsize=(PAGE_WIDTH, PAGE_HEIGHT))
    axis = figure.add_axes((0, 0, 1, 1))
    axis.set_axis_off()
    axis.set(xlim=(0, PAGE_WIDTH), ylim=(0, PAGE_HEIGHT))
    x, y = np.linspace(0, PAGE_WIDTH, COLUMNS), np.linspace(0, PAGE_HEIGHT, ROWS)
    levels = np.linspace(0, 1, 31)
    axis.contourf(x, y, height, levels=levels[::3], cmap=GROUND, extend="both")
    axis.contour(x, y, height, levels=levels, colors=CONTOUR, linewidths=0.45)
    axis.contour(x, y, height, levels=levels[::5], colors=INDEX_CONTOUR, linewidths=0.85)

    cells = [(round(place_y / PAGE_HEIGHT * (ROWS - 1)), round(place_x / PAGE_WIDTH * (COLUMNS - 1))) for place_x, place_y in places]
    trails, network = {}, {index: [] for index in range(len(places))}
    for start in {link[0] for link in links}:
        costs, previous = trail_costs(height, cells[start])
        for link in (link for link in links if link[0] == start):
            trails[link] = smooth_path(previous, cells[link[1]])
            network[link[0]].append((costs[cells[link[1]]], link[1], link))
            network[link[1]].append((costs[cells[link[1]]], link[0], link))
    best, queue = {}, [(0.0, ends[0], [])]
    while queue:
        cost, place, taken = heapq.heappop(queue)
        if place not in best:
            best[place] = taken
            for step, neighbour, link in network[place]:
                heapq.heappush(queue, (cost + step, neighbour, taken + [link]))
    route = best[ends[1]]
    for link, points in trails.items():
        if link not in route:
            axis.plot(*points.T, color=TRAIL, linewidth=1.15, alpha=0.8, solid_capstyle="round", solid_joinstyle="round")
    for link in route:
        axis.plot(*trails[link].T, color="#10291F", linewidth=5.2, solid_capstyle="round", solid_joinstyle="round")
        axis.plot(*trails[link].T, color=ROUTE, linewidth=2.7, solid_capstyle="round", solid_joinstyle="round")
    on_route = {place for link in route for place in link}
    for index, (place_x, place_y) in enumerate(places):
        highlighted = index in on_route
        axis.plot(place_x, place_y, "o", markersize=6.6 if highlighted else 4.6, markerfacecolor=NODE if highlighted else "#17382F",
                  markeredgecolor=ROUTE if highlighted else TRAIL, markeredgewidth=1.9 if highlighted else 1.1)
    pin_x, pin_y = places[ends[1]]
    axis.plot(pin_x, pin_y, "o", markersize=15, markerfacecolor="none", markeredgecolor=ROUTE, markeredgewidth=1.5)
    figure.savefig(target, dpi=190, metadata={"CreationDate": None} if target.suffix == ".pdf" else None)
    plt.close(figure)


PLACES = [(0.9, 0.9), (2.5, 1.5), (4.3, 0.8), (6.5, 1.3), (1.2, 2.7), (3.4, 2.7), (5.4, 2.5), (6.8, 3.5), (2.2, 4.0),
          (4.4, 4.0), (0.8, 4.6), (5.9, 4.7), (3.2, 5.1)]
LINKS = [(0, 1), (0, 4), (1, 2), (1, 5), (2, 3), (2, 6), (3, 6), (3, 7), (4, 8), (4, 1), (5, 6), (5, 8), (5, 9), (6, 7),
         (6, 9), (7, 11), (8, 10), (8, 12), (9, 11), (9, 12), (10, 12)]


def main() -> None:
    output_directory, image_format = Path(sys.argv[1]), sys.argv[2]
    output_directory.mkdir(parents=True, exist_ok=True)
    draw(output_directory / f"cover.{image_format}", 7, PLACES, LINKS, (0, 11))
    ends = [(0, 9), (4, 7), (3, 8), (10, 3), (1, 11), (2, 12)]
    for part, (numeral, seed) in enumerate(zip(["I", "II", "III", "IV", "V", "VI"], [21, 34, 55, 8, 13, 29])):
        random = np.random.default_rng(seed)
        places = [(x + random.uniform(-0.35, 0.35), y * 0.93 + random.uniform(-0.3, 0.3)) for x, y in PLACES]
        draw(output_directory / f"part-{numeral}.{image_format}", seed, places, LINKS, ends[part])


if __name__ == "__main__":
    main()
