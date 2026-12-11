# TrailGraph Interactive Julia Notebooks

Hands-on interactive [Pluto.jl](https://plutojl.org/) notebooks mirroring Parts II–VI of [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md). Every mathematical derivation, computer-vision filter, RelateDB/Cypher pattern, and GNSS uncertainty circle in the guide is implemented live in Julia against real repository assets (`maps/`, `demo/trailgraph-20261211-1333.rl`) with reactive sliders, plots, and *Head First*-style **"Try This!"** mini-experiments.

## Curriculum Overview

| Notebook | Guide Coverage | Interactive Explorers & Live Data |
| :--------------------------------------------------------------- | :--------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`01_geometry_and_rectification.jl`](01_geometry_and_rectification.jl) | **Part II** (Chapters 4–9) | Complex similarity $w = cz + b$, pin lever multiplier $M(t)$ (analytic vs. Monte Carlo), 4-rung transform ladder (Similarity, Affine, Hartley-DLT Homography, Thin-Plate Spline) on real `maps/togakushi_ski.png` (13 pins), 2D Newton inversion steps, $\det J_f(p)$ fold-over & horizon guard, WGS84 $\gamma$ vs. $\cos\bar\phi\cdot(N/M)$, Haversine vs. Vincenty bias, and two-finger pinch-rotate similarity. |
| [`02_computer_vision_pipeline.jl`](02_computer_vision_pipeline.jl) | **Part III** (Chapters 10–16) | sRGB $\to$ CIE $L^*a^*b^*$ explorer with shadow invariance and $t_0 = (6/29)^3$ ramp, Otsu between-class variance sweep on local $\Delta E$, live Tokyo White-Road Rule ($W = L^* - kC^*$) on `maps/tokyo.jpg` / `maps/park.jpg` / `maps/ski.jpg`, 6-scale Hessian ridge pyramid ($\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$) with 3-pass box blur vs. Gaussian, line-ness blob suppression, CFAR, orientation coherence, Chamfer 3-4 vs. Euclidean EDT, Zhang–Suen & priority-ordered thinning, RDP ($\epsilon$ slider), and Dijkstra + Kruskal gap bridging. |
| [`03_graphs_cypher_and_routing.jl`](03_graphs_cypher_and_routing.jl) | **Part IV & VI** (Chapters 17–20, 24–26) | Live RelateDB Cypher sandbox on a temporary `/tmp/` copy of `demo/trailgraph-20261211-1333.rl` (via `relate` CLI or optional local TrailGraph HTTP server), combinatorial explosion $b^d$ vs. `shortestPath` vs. weighted Dijkstra (including real Funabashi & Gyoda hop-vs-metre counterexamples), per-row `UNWIND` ($O(R\cdot E)$) vs. chunked `WHERE r.id IN $ids` ($O(E + R)$) benchmark, perpendicular POI snapping $t^\star = \operatorname{clamp}(t_0, 0, 1)$ & $\times 2$ connectors, Kleene 3-valued `NULL` logic tester for `buildPoiSearchCypher`, and OSM conflation ($\operatorname{cov}(P,W)$ vs. Hausdorff $d_H$, `SegmentIndex` grid cells, Bayes' rule $P(\text{gone}\mid\text{missed})$). |
| [`04_gnss_and_uncertainty.jl`](04_gnss_and_uncertainty.jl) | **Part V** (Chapter 21) | 2D dartboard & Rayleigh distribution simulator ($1\sigma$ 39.35%, CEP 50%, Android 68% $1.5096\sigma$, W3C 95% $2.4477\sigma$) + `classifyGpsSignal`, HDOP satellite geometry & cliff occlusion skyplot + error ellipse, and simulated walking trajectory testing `HEADING_MIN_SPEED_METERS_PER_SECOND` ($0.5\text{ m/s}$) and `HEADING_HOLD_MILLISECONDS` ($20\text{ s}$). |

---

## Prerequisites

- **Julia 1.10+** (tested on Julia 1.13.4).
- **Optional for Notebook 03 live Cypher execution:**
  - The [`relate`](https://relatedb.ai) CLI (`v1.5+`) on your `PATH`, **or**
  - A running TrailGraph server (`cargo run --release`, listening on `http://localhost:3000`).
  - Notebook 03 **always copies** `demo/trailgraph-20261211-1333.rl` into `/tmp/` before opening it read-only (`--read-only`), so the repository's `.rl` file is never locked or modified.

---

## Quick Start

### Option 1: Launch in Pluto.jl (Recommended — Live Reactive UI)

From the repository root:

```bash
# First time only: install dependencies pinned in notebooks/Project.toml
julia --project=notebooks -e 'using Pkg; Pkg.instantiate()'

# Start Pluto and open notebooks/01_geometry_and_rectification.jl … 04_gnss_and_uncertainty.jl
julia --project=notebooks -e 'using Pluto; Pluto.run()'
```

Then open any notebook file from Pluto's browser UI (`http://localhost:1234`). Every slider, dropdown, and checkbox updates its dependent plots and formulas reactively.

### Option 2: Run in Jupyter / IJulia or Standalone Julia

Every notebook includes Pluto's standard `@bind` fallback macro, so every cell also evaluates cleanly top-to-bottom outside Pluto:

```bash
# Run a single notebook headlessly in plain Julia
GKSwstype=100 julia --project=notebooks notebooks/01_geometry_and_rectification.jl

# Or start JupyterLab / Notebook with IJulia (install IJulia in your global env)
julia -e 'using IJulia; jupyterlab(dir="notebooks")'
```

### Headless Verification Suite

To verify that every notebook (`01_*.jl` through `04_*.jl`) parses, evaluates top-to-bottom with zero errors, exercises real repository maps and the `/tmp/` RelateDB demo copy, and leaves `demo/trailgraph-20261211-1333.rl` byte-for-byte untouched:

```bash
GKSwstype=100 julia --project=notebooks notebooks/verify_notebooks.jl
```

---

## Directory Layout

- `Project.toml` — pinned Julia environment (`Pluto`, `PlutoUI`, `Plots`, `Images`, `FileIO`, `ImageIO`, `Colors`, `JSON`, `HTTP`, `DataStructures`, and stdlibs).
- `01_geometry_and_rectification.jl` — Part II interactive lab.
- `02_computer_vision_pipeline.jl` — Part III interactive lab.
- `03_graphs_cypher_and_routing.jl` — Part IV & VI interactive lab.
- `04_gnss_and_uncertainty.jl` — Part V interactive lab.
- `verify_notebooks.jl` — headless end-to-end test suite across all four notebooks.
