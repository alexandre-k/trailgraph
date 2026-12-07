# trailgraph — what was done, what the numbers say, and every step to improve it

Status date: 2026-12-07. Everything below is in the `trailgraph/` Cargo workspace (`edition = 2024`, pure Rust).

---

## 1. Goal and the core design decision

Turn a smartphone photo of any physical map (town flyer, park board, ski map, station map) into a routable graph (junction nodes, curved polylines, POIs) with **no user seeds, no colour thresholds, no map-type presets**.

Your three failed attempts were all *bottom-up appearance heuristics* ("which pixels look like a path?"). Text, dotted rails, borders and trees satisfy every such cue. The design split I proposed, and that the code follows:

| Question | Owner | Status |
|---|---|---|
| **What** is on the map (frame, legend, POIs, which line styles are routable)? | VLM (coarse, semantic) | designed, **not implemented** (no VLM server in my sandbox) |
| **Where** exactly are centerlines and junctions? | Pixel evidence: trained net (target) / classical ridge filter (baseline) | classical **implemented**, net **not trained** |
| **How** is it connected? | Deterministic Rust graph code | `trace.rs` **implemented and tested**; `solve.rs` bridging **sketched in chat only** |

---

## 2. What was built

```
trailgraph/
  Cargo.toml                       workspace
  crates/trailgraph/               the library
    src/trace.rs                   evidence heatmaps -> topological graph
    src/classical.rs               model-free evidence (baseline / fallback)
    src/style.rs                   per-edge ink colour -> family -> difficulty / lift
  crates/trailgraph-synth/         synthetic training/eval data generator (binary)
    src/{net,render,photo,text,rng,main}.rs
    examples/check_trace.rs        trace on GT labels vs GT graph
    examples/run_photo.rs          full baseline on a real or synthetic photo
  docs/                            these documents
```

### 2.1 `trace.rs` — heatmaps to graph (tested)
Input: centerline probability, "road-like" probability, text mask, outside mask (all `w*h`). Output: nodes, polylines, per-edge width / mean evidence / text fraction, endpoints with outward tangents, a component-label raster for the bridging step.

Pipeline: `prob = centerline * road_like` → hysteresis (hi 0.5 / lo 0.25) → drop components that are ≥80 % inside the text mask and not road-like → chamfer EDT → priority-ordered topology-preserving thinning → exact pixel-graph degrees → node clustering → edge walking (incl. pure loops) → spur / island pruning → degree-2 merge → moving-average smoothing + RDP simplification → dead ends extended by half a stroke width.

Results on the generator's *label* planes (6 synthetic photos): traced length within **1–3 %** of ground truth, **1 connected component** each. 11 unit tests pass (cross, T, spur, loop, loop+tail, arc accuracy < 1.6 px, diagonal band, text blob dropped but road under label kept, hysteresis, outside mask, endpoint tangents).

**Bug found and fixed during testing:** my first junction test counted 8-connected neighbour *groups*; at a T whose branch pixels touch diagonally, the junction looked like an ordinary path pixel and 16–42 % of edges were silently lost. Fix: `skel_nbrs()` drops diagonal links made redundant by a shared 4-neighbour, so pixel degree equals true graph degree.

### 2.2 `trailgraph-synth` — pure-Rust synthetic data
Procedural town / park / ski networks with exact curved ground truth; `tiny-skia` rendering with real CJK glyphs (`fontdue` + Noto CJK), legends, dotted rails, trees, building clutter, borders, margins; photographic simulation (random perspective homography, wood table, drop shadow, lighting gradients, glare, colour cast, gamma, blur, noise, JPEG). Per photo: JPEG, centerline / junction heatmaps, class plane (road, trail, dashed, lift, ski run, rail), flags plane (text, border, inside-frame, distractor, POI icon), GT JSON (graph, POIs, text quads, homography, edge colours). I verified label alignment visually after warping.

### 2.3 `classical.rs` — model-free evidence (baseline)
1. sRGB → CIE Lab.
2. Multi-scale (σ = 1.2…12 px), two-polarity, colour-aware **Hessian ridge filter** on L, a, b with scale normalisation and a line-ness factor.
3. **Relative strength** `ridge / (local mean ridge + floor)` — a CFAR-style adaptive threshold (this replaced global Otsu, which collapsed on paper grain).
4. Non-maximum suppression across the line normal → thin centerline candidates; strong/weak thresholds `1.6 / strong_scale` and `0.75 ×` that (hysteresis).
5. Text mask = glyph-sized components that sit in a *cluster* (≥ 5 within a window), dilated.
6. Optional tree/texture mask (ridge density high + orientation coherence low over a large area) — **off by default, see §4**.

### 2.4 `style.rs` — difficulty from colour
For each traced edge, sample the **ink colour** (at each point, the pixel within 2 px that differs most from the local background; per-channel median over the edge), classify into a colour family by Lab chroma/hue, then map family → (course/lift, difficulty) through a `Legend`. `Legend::ski_convention()` = green→beginner, red or blue→intermediate, black→expert, orange→lift. It is **data**, meant to be overridden by the legend the VLM reads from the map itself.

---

## 3. Measured results (read these with the caveats in §3.3)

### 3.1 Synthetic photos with exact ground truth (12 photos: 4 town, 4 park, 4 ski)
Tolerance 4 px; frame/border mask supplied; tree mask off. `SCALE` divides the thresholds (higher = more sensitive).

| Setting | town R / P | park R / P | ski R / P | ski colour family correct |
|---|---|---|---|---|
| SCALE 1.0 | 10 % / 48 % | 20 % / 28 % | **92 % / 78 %** | 316 / 424 edges |
| SCALE 1.2 | 37 % / 48 % | 60 % / 38 % | 96 % / 60 % | 1361 / 1830 |
| SCALE 1.4 | 69 % / 46 % | 83 % / 36 % | 98 % / 53 % | 2377 / 3570 |
| SCALE 1.8 | 87 % / 33 % | 90 % / 26 % | 98 % / 41 % | 2849 / 5189 |
| SCALE 3.2 | 93 % / 26 % | 96 % / 16 % | 99 % / 28 % | 3168 / 6420 |
| SCALE 1.4, weak ratio 0.55 | 89 % / 32 % | 97 % / 28 % | 99 % / 39 % | 3118 / 5872 |

R = recall, P = precision (share of traced length within 4 px of a GT edge). Earlier in the sweep, recall was ≤ 59 % until I fixed two post-processing bugs (text mask flagging almost everything; border band left inside the map).

### 3.2 Your three real photos (visual inspection only — there is no ground truth)
- **Town flyer:** earlier ("v1") run was good on main roads; the ridge version is not better there and produces more clutter at high sensitivity.
- **Ski map:** difficulty colouring works where edges are clean (green / red / black course lines and orange lifts get the right class), but the graph is far too noisy to route on (≈ 600–3000 nodes depending on setting). **Trees are not ignored** — my tree mask flagged < 1 % of pixels on your Hakuba photo.
- **Station map:** the ridge response clearly shows the white streets, and the more sensitive setting picks up several long ones, but it also traces river banks, park outlines, the frame band and the legend strip.

### 3.3 Caveats (important)
- Synthetic maps are cleaner than real ones; the numbers are for **calibration and regression**, not a promise about real photos.
- Frame boxes on the real photos were **hand-set** (stand-in for the VLM quad + RANSAC refine). Each real photo got a handful of runs, no per-image tuning, **no ground-truth graph**.
- The synthetic ski set has small blob/triangle trees; it does not reproduce dense photographic forest, so it cannot validate tree suppression.
- "Colour correct" counts edges, and the baseline fragments heavily, so those counts are inflated by tiny edges.

---

## 4. Diagnosis: why the baseline stops where it does

1. **A ridge filter finds *every* thin structure.** It cannot know a road from a river bank, a park outline, a frame, a label underline, or a road casing. At any single threshold, recall and precision trade off steeply (table §3.1). This is the same wall your three earlier attempts hit.
2. **Wide roads with casings produce two parallel ridges** (the casing lines) plus the centre — a large share of the measured false positives.
3. **Tree texture is structurally different but not separable by two statistics.** My density + coherence rule also fires on dense road/label areas (it flagged the main road in the town photo), so I disabled it.
4. **No semantics anywhere in the pipeline** — and semantics (is this blue band a river? is this white strip a legend?) is exactly what the VLM and a trained net supply.

---

## 5. Improvement plan — all steps, in order

Each step lists **what**, **why**, **how**, and an **acceptance gate**. Do them in this order; earlier steps are cheap and unblock measurement of later ones.

### Step 0 — Build the benchmark first (1–2 days)
- **What:** a fixed set of ~30 real photos (your 3 + ≥ 27 more across the three styles and several cameras/lighting conditions) with **hand-corrected golden graphs** and POI lists.
- **How:** use the current pipeline's output as a draft and correct it in a minimal editor (or QGIS / any polyline tool); store as the same JSON schema as `*_gt.json`.
- **Gate:** `cargo run -p trailgraph-synth --example score` (to write) prints, per photo and per style: recall, precision (4 px), **POI-pair routability**, spurious length inside the text mask, spurious length in the border band, bridged-length fraction. Everything below must move these numbers.

### Step 1 — Real map-frame detection (2–3 days)
- **What:** replace the hand-set frame.
- **How:** implement `plan.rs` (VLM returns a coarse quad + legend/inset/title boxes, see main chat message) → refine each side with a RANSAC line fit on gradient edges in a ±3 % band → intersect lines → sanity checks (convex, aspect, area) → homography to a rectified ~1024–1280 px canvas; keep the inverse for un-warping the final graph. Add a **border-band rule**: drop any component that touches the frame and runs parallel to it within a few px.
- **Gate:** corner error < 1 % of the image side on the benchmark; zero edges in the border band.

### Step 2 — Text detection that does not cut roads (2–3 days)
- **What:** real text polygons instead of "glyph-like small components".
- **How:** PaddleOCR mobile text *detector* exported to ONNX, run with `tract` (pure Rust) or `ort`. Keep the existing contract: text pixels are "unknown, mildly traversable", components ≥ 80 % inside text and not road-like are dropped, bridging endpoints must have road-class evidence. Recognition (OCR) only if you want POI names.
- **Gate:** spurious length inside the text mask = 0 on the benchmark; recall of roads under labels does not drop.

### Step 3 — Train the segmentation net (the main step; 2–4 weeks)
- **What:** replace `classical.rs` as the evidence source. The output contract stays identical, so `trace.rs` does not change.
- **Heads:** centerline heatmap, junction heatmap, class map with **explicit negative classes** — `text, border, legend, tree, water, building, park-outline, rail, other` — and positive classes `road, trail, dashed, ski-run, lift`. This is what finally "ignores trees" and "ignores rivers and park outlines" by *learning* them, not by hand rules.
- **Model:** MobileNetV3-small encoder + light U-Net decoder (~3 M parameters), 512² tiles with overlap, plus optional ridge/colour channels from `classical.rs` as extra input planes.
- **Loss:** BCE + Dice (thin structures), class-balanced; optional clDice for connectivity.
- **Data:** (a) large synthetic set from `trailgraph-synth` — **first extend it** (§Step 3a); (b) real fine-tuning on the Step 0 benchmark photos using a train/val split by *map*, not by photo.
- **Training code:** the synthetic generator is Rust; train in whatever stack you prefer (PyTorch, or `burn` to stay pure Rust). Export ONNX → `tract`/`ort`.
- **Gate:** on the real validation maps, precision ≥ 85 % at recall ≥ 85 %; zero tree/river/legend edges.

#### Step 3a — Make the synthetic data harder and more faithful
- Photographic **dense forest textures** (procedural noise-textured blue-grey stands, shaded relief) for ski maps, with runs cut through them and trees hugging the runs.
- **Road casings and double-line roads**, bridges/overpasses, one-way arrows.
- **Rivers, lakes, park outlines, contour lines, railway variants**, label underlines.
- **Dashed and dotted course/lift lines**, lift stations, numbered circle badges in difficulty colours (they appear on the Hakuba map).
- **Station-map style**: white streets between beige building blocks, grid labels (A–D, 1–4), coloured metro lines.
- Cast/lighting extremes, motion blur, partial occlusion by fingers/glare, 12 MP resolution.
- Use **OSM extracts** (Gyoda, Hakuba, park trail networks, Tokyo wards) for realistic geometry instead of random graphs.
- **Gate:** synthetic-trained net, evaluated *zero-shot* on the real benchmark, beats the classical baseline on every style; each added synthetic effect shows a measurable gain in an ablation.

### Step 4 — The connectivity solver `solve.rs` (1–2 weeks)
- **What:** implement the design sketched in the main chat message: per-edge style (median Lab + width), tangent-aware, style-gated, evidence-priced bounded geodesic bridging; global selection by union-find (Kruskal-style); POI snapping by geodesic distance; relaxed second pass restricted to POI-bearing components; every bridge carries `provenance` + confidence.
- **Inputs it needs from `trace`:** `endpoints()` (done), `label_raster()` (done), per-edge style (`style.rs`, done).
- **Gate:** all benchmark POIs connected or **explicitly reported unreachable**; bridged length < 5 % of total; no bridge crosses a different-styled stroke.

### Step 5 — Graph clean-up the baseline exposed (2–3 days)
- **Merge node clusters** closer than ~1 stroke width (the doubled nodes where two edges nearly touch, seen on the synthetic ski maps).
- **Merge parallel casing lines** into one centerline: when two edges run within ~1.2 × local width for most of their length, replace them by their mean polyline.
- **Gate:** node count within ±10 % of GT on synthetic data; no regression in precision/recall.

### Step 6 — Difficulty / lift semantics from the map's own legend (3–4 days)
- **What:** stop relying on the colour convention.
- **How:** the VLM reads the legend → fills `Legend` (colour family ↔ meaning, including localised names like 初級 / 中級 / 上級). Add a **dashed-line flag** (`coverage` is already computed in `EdgeStyle`) to separate lift lines and boundary dashes from courses. Read the **numbered difficulty badges** (coloured circles) as a second, independent vote for the colour of the course they sit on.
- **Gate:** ≥ 95 % of course length correctly classified on the ski benchmark; lifts separated from courses.

### Step 7 — POIs and the end-to-end API (1 week)
- Snap VLM POIs (name, category, approximate point) to the graph by geodesic distance; refine the point to the nearest icon blob; output `ConnectivityReport`.
- Un-warp nodes/polylines to original photo coordinates with the inverse homography; export GeoJSON-like JSON; expose a router (Dijkstra with edge costs; bridged edges penalised/flagged).
- **VLM as verifier:** render the overlay + unreachable POI list and ask targeted questions ("is edge 17 a road or an artifact?"); repair only, never primary extraction.

### Step 8 — Performance and mobile (1–2 weeks)
- Measure net latency on the target phone (tract vs ort with NNAPI/CoreML); tile size, FP16/INT8 quantisation; `trace` already runs in tens of ms at ~1 MP.
- Avoid the multi-scale box-blur ridge stage in the shipping path (the net replaces it), keep it only as a debug fallback.

### Step 9 — Continuous evaluation and data flywheel (ongoing)
- Regression gates in CI: zero edges inside text mask, zero in border band, all labelled POIs connected or reported.
- Log failures from users (with consent), correct them, feed them back as fine-tuning data; keep per-style quality tiers (ski maps may stay lower than town/park — say so in the product).

---

## 6. Known risks and honest limits
- **Ski maps are the hardest case.** Illustrated terrain, overlapping runs, trees over runs. Expect real-photo fine-tuning to be essential; consider scoping ski as a quality tier.
- **VLM grounding varies a lot** between local models (coordinate conventions, box accuracy). Calibrate once; if corner grounding is weak, fall back to a classical largest-quadrilateral detector + VLM verification.
- **`tract` operator coverage / speed** must be checked for your exported net; `ort` is the fallback (adds a C++ dependency).
- **Bridging can hide a bad extraction.** Keep confidence on every bridged edge and surface it.
- **Colour conventions differ by country/resort** (blue = intermediate vs easy, orange lifts vs dashed black). Always prefer the legend over the default table.

---

## 7. How to reproduce everything here

```bash
# unit tests (trace)
cargo test -p trailgraph

# generate synthetic photos with exact labels (+ debug overlays)
cargo run -p trailgraph-synth --release -- --out data --count 200 --seed 1 \
  --font /usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc --debug

# trace on the *label* planes vs ground truth (upper bound for trace)
cargo run -p trailgraph-synth --release --example check_trace -- data

# full classical baseline on a photo: <in> <out_prefix> <fx0> <fy0> <fx1> <fy1> [max_side]
SKI=1 SCALE=1.2 cargo run -p trailgraph-synth --release --example run_photo -- \
  photo.jpg out/ski 0 0 574 542 1000

# score against synthetic ground truth
GT=data/00002_gt.json FLAGS=data/00002_flags.png SKI=1 \
  cargo run -p trailgraph-synth --release --example run_photo -- \
  data/00002_img.jpg out/s2 0 0 768 768 768
```

`run_photo` environment knobs: `SKI=1` (apply ski convention), `SCALE` (sensitivity), `WEAKR` (link threshold ratio), `ISL` (island length divisor), `TREE=1` (enable experimental tree mask), `STATS=1` (print ridge percentiles), `GT` / `FLAGS` (synthetic scoring).

Not yet written, but referenced above: `score` example (Step 0), `plan.rs`, `solve.rs`, ONNX inference wrapper, training code.
