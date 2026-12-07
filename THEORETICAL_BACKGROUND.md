# Theoretical background behind trailgraph

This document explains the ideas the implementation rests on, in the order the pipeline uses them. Each section ends with where it lives in the code.

---

## 1. Problem formulation: map photo → graph

A map is a drawing of a planar network. We want a graph **G = (V, E)** with `V ⊂ ℝ²` (junctions, dead ends, POIs) and each edge `e ∈ E` a **polyline** `γ_e : [0,1] → ℝ²` (a curve, not a straight chord) plus attributes (class, width, colour, confidence). Ground truth is geometric, so a good pipeline separates:

- **semantics** (what is a road / a river / a label?) — hard, needs learning or a language model;
- **geometry** (where is the centerline to the pixel?) — signal processing;
- **topology** (what is connected to what?) — graph algorithms with explicit evidence.

Keeping these separated is the central design principle: a language model is good at the first, bad at pixel accuracy; classical code is the opposite.

---

## 2. Geometry of the photo

### 2.1 Pinhole camera and the planar homography
A flat map seen from any viewpoint is related to its front-on view by a **homography** `H` (3×3, defined up to scale):

```
[u v w]ᵀ = H [x y 1]ᵀ,      (x', y') = (u/w, v/w)
```

Eight degrees of freedom, so **four point correspondences** determine it. Writing each correspondence as two linear equations in the unknown `h₁…h₈` (with `h₉ = 1`) gives the **Direct Linear Transform (DLT)**: an 8×8 linear system, solved by LU / Gaussian elimination (used in `rectify` sketch and in `photo.rs`). Rectifying the photo (inverse-mapping with bilinear sampling) removes perspective, so road widths, angles and curvature thresholds become consistent. The graph is later mapped back to the photo with `H`.

### 2.2 Finding the map frame: RANSAC line fitting
A VLM gives only a *coarse* quad. Exact corners come from geometry: collect edge points near each expected side, fit a line with **RANSAC** (repeat: sample 2 points, build a line, count inliers within a tolerance; keep the best), then intersect adjacent lines. RANSAC tolerates the outliers (text, shadows) that break least squares. Sanity checks (convexity, plausible aspect ratio, minimum area) reject degenerate quads.

*Code:* `photo.rs::homography` (DLT), RANSAC refine is Step 1 of the roadmap.

---

## 3. Colour science

### 3.1 CIE Lab and ΔE
RGB distances do not match perception and change with white balance. **CIE L\*a\*b\*** is approximately perceptually uniform: `L` is lightness, `a` green↔red, `b` blue↔yellow. Conversion: undo the sRGB gamma (`c ≤ 0.04045 ? c/12.92 : ((c+0.055)/1.055)^2.4`), multiply by the linear-sRGB→XYZ matrix, normalise by the D65 white point, apply the cube-root nonlinearity `f(t) = t^{1/3}` (linear near 0), then `L = 116 f(Y) − 16`, `a = 500 (f(X) − f(Y))`, `b = 200 (f(Y) − f(Z))`.

The Euclidean distance **ΔE\*ab** between two Lab colours approximates how different they look. Chroma `C = √(a²+b²)` measures colourfulness; hue angle `h = atan2(b, a)` names the colour.

### 3.2 Colour families without presets
`style.rs` classifies an edge's colour from `(L, C, h)`: low chroma → black / grey / white by `L`; otherwise hue bands (red ≈ 350°–48°, orange, yellow, green ≈ 105°–175°, blue, purple). The bands are physics of colour, not map-specific thresholds, but their **meaning** (green = beginner) is a *cultural convention*, so it is stored as data (`Legend`) that the map's own legend must override.

### 3.3 Why sample the "ink" colour this way
A thin line is anti-aliased with the background and often has a casing/halo. At each point along the polyline we take the neighbouring pixel with the **largest ΔE from the local background** (the local mean colour from a large box blur). That pixel is the purest ink sample. A **median** over the whole edge rejects occlusions by labels and icons.

*Code:* `classical.rs::srgb_to_lab`, `style.rs`.

---

## 4. Detecting thin strokes: scale-space ridge detection

### 4.1 Gaussian scale-space
Blurring an image `I` with a Gaussian of standard deviation σ gives `L(x, y; σ)`. Structures of width ≈ 2σ are most visible at scale σ. Because a wide Gaussian is expensive, three successive **box blurs** approximate it (central limit theorem); a box of radius `r` has variance `r² + r`, so choose `r = (√(1+4σ²) − 1)/2`. A running-sum box blur costs O(pixels) independent of radius.

### 4.2 The Hessian and ridges
The second derivatives form the **Hessian**

```
H = [ Lxx  Lxy ]
    [ Lxy  Lyy ]
```

with eigenvalues `λ₁ ≥ λ₂` and eigenvectors giving the principal curvature directions. Across a **bright line** the intensity has a sharp peak, so the curvature across it is strongly negative (`λ₂ ≪ 0`); across a **dark line** it is strongly positive (`λ₁ ≫ 0`); along the line the curvature is ≈ 0. A blob has both eigenvalues large, a flat region both small, a step edge a small second derivative at its centre. Hence:

- main curvature `m` = eigenvalue of larger magnitude, `o` = the other;
- **line-ness** `1 − |o|/|m|` (≈ 1 for a line, ≈ 0 for a blob);
- **scale-normalised strength** `s(σ) = σ² · |m| · line-ness` — the `σ²` factor makes responses comparable across scales (Lindeberg's γ-normalisation for second derivatives).

Both polarities are handled automatically by `|m|`. The filter is applied to `L`, `a` and `b` separately and combined as `S = √Σ s_c²`, so a lime road on white snow (chroma only) or a white road on beige (lightness only) both respond. The maximum over six scales (1.2…12 px) picks up both hairlines and wide bands. The ridge **normal direction** is the eigenvector of the main eigenvalue.

### 4.3 Non-maximum suppression (NMS)
A ridge response is a band a few pixels wide. **NMS** keeps a pixel only if its strength is ≥ both neighbours along the normal, leaving a 1-px centerline candidate (as in Canny edge detection, adapted to ridges).

### 4.4 Adaptive (relative) thresholding — CFAR idea
A global threshold fails when background texture varies (paper grain, tree forests, JPEG noise). **Constant False Alarm Rate (CFAR)** detectors, from radar, compare a cell to the *local background level*. Here: `rel = S / (localMean(S) + floor)`. A thin line on plain snow stands out; the same absolute strength inside dense texture does not. The absolute `floor` stops flat areas from amplifying noise. Otsu's method (maximise between-class variance of a histogram) was tried first, but when noise pixels dominate the histogram it picks a threshold inside the noise — the observed collapse.

### 4.5 Hysteresis thresholding
Two thresholds: *strong* pixels seed, *weak* pixels are kept only if connected (8-neighbourhood) to a strong one. This keeps faint segments of a real road while rejecting isolated weak noise. Lowering the weak/strong ratio links more broken strokes but admits more clutter (measured in the sweep).

*Code:* `classical.rs` (`gauss`, ridge loop, NMS, `rel`), `trace.rs::hysteresis`.

---

## 5. Texture, trees and text: statistics of local orientation

### 5.1 Structure-tensor coherence
For a window `W`, define the doubled-angle vector sum `Σ S·e^{2iθ}`. Its magnitude divided by `Σ S` is the **coherence** ∈ [0, 1]: ≈ 1 when all ridges in the window share an orientation (a road or parallel lines), ≈ 0 when orientations are random (foliage, noise, text). Doubling the angle makes θ and θ+π equivalent, as they should be for undirected lines. Combined with **ridge density** (fraction of pixels carrying a ridge) it flags forests: *high density, low coherence, over a large region*.

Honest limit: dense road/label areas have the same two statistics, so this rule is not reliable; a trained model with a `tree` class is the robust solution.

### 5.2 Text as clustered small components
Glyph strokes form many small connected components of similar size close together. Detecting a *cluster* (≥ k small components in a window) rather than a single small component avoids labelling broken road fragments as text. Real text detectors (DBNet-style, via ONNX) do this learned and far better. Key design principle: **text pixels are "unknown", not "background"** — erasing text would cut roads that run under labels.

---

## 6. From mask to skeleton: digital topology

### 6.1 Distance transform
The **Euclidean distance transform (EDT)** gives each foreground pixel its distance to the nearest background pixel. The local stroke **width** is ≈ 2 × EDT at the medial axis. The **chamfer** approximation (forward/backward 3-4 mask: cost 3 for axial steps, 4 for diagonal) is fast and within a few percent of Euclidean.

### 6.2 Thinning that preserves topology
The **medial axis / skeleton** reduces a thick stroke to a centerline. Naïve thinning can break or merge components. A foreground pixel is a **simple point** if deleting it changes neither the number of foreground components (in its 8-neighbourhood) nor the background connectivity (4-connectivity for the background when the foreground is 8-connected — the (8,4) pair). Deleting only simple points that are not line ends preserves topology exactly. Processing candidates in **order of increasing distance** (priority queue keyed by EDT) removes outer layers first, so the result lies on the medial axis rather than being biased towards one side.

### 6.3 Skeleton pixels as a graph
With an 8-connected skeleton, staircase corners create *redundant diagonal* neighbours (a pixel and its diagonal neighbour that are also linked through a shared 4-neighbour). Dropping those links makes **pixel degree equal true graph degree**: degree 1 = end, 2 = path, ≥ 3 = junction. This was the bug fix that restored 16–42 % of lost edges. Junction pixels are clustered (connected pixels of degree ≠ 2) and replaced by their centroid; edges are traced between clusters; closed loops with no junction need one pixel promoted to a node.

### 6.4 Pruning and cleaning
- **Spurs:** thinning leaves short side branches; remove dead-end edges shorter than `max(spur_len, 1.2·width)`.
- **Islands:** remove isolated short segments.
- **Degree-2 merge:** a node with exactly two incident edges carries no topology; merge the edges.
- **Dead-end extension:** a medial axis ends one radius short of a stroke's rounded end; extend by half the local width along the end tangent.

### 6.5 Polyline simplification: Ramer–Douglas–Peucker
Recursively keep the point farthest from the chord between endpoints if its distance exceeds ε; otherwise replace the span by the chord. With a small ε (≈ 0.8 px) it removes pixel staircase noise but preserves curvature. Preceded by a short moving-average to smooth quantisation.

*Code:* `trace.rs` (`chamfer_edt`, `is_simple`, `thin`, `skel_nbrs`, `skeleton_to_graph`, `finalize`, `rdp`).

---

## 7. Connectivity: geodesics, bridging and spanning forests

Real photos break roads where labels, icons and bridges overlap. Bridging must be **evidence-priced**, not "any collinear gap":

1. **Cost field:** `cost(p) = 1 / (ε + P(road|p))` — cheap on strong evidence, expensive elsewhere; text pixels get a bounded moderate cost so paths can cross labels without preferring them.
2. **Geodesic search:** **Dijkstra** on the 8-connected pixel grid (step cost × 1 or √2) from an endpoint, bounded by `max_cost`, stopping on landing in a *different* component.
3. **Gates:** tangent alignment (landing direction within ≈ 35° of the endpoint tangent), length ≲ 8 × local width (unless the path crosses text/icon masks), **style compatibility** (median Lab and width similar) so a red run never bridges to a parallel green run, and endpoint **road-class evidence** (a glyph stroke never qualifies).
4. **Global selection:** sort candidates by cost per length and accept with **union-find** (disjoint sets) — a Kruskal-style *minimum spanning forest* over components. This prevents the "bridge everything" blow-up and joins only as much as needed.
5. **POI anchoring:** snap POIs by geodesic, not Euclidean, distance; if a POI's component is isolated, run a relaxed pass restricted to POI-bearing components; if still unreachable, **report it** — never fabricate silently.
6. **Provenance:** every bridged edge keeps `Bridged{cost}` so a router can penalise it.

---

## 8. Learning the evidence: segmentation networks

### 8.1 Why a net
The ridge stage proves that thin-stroke detection alone has a hard precision/recall trade-off (measured). What distinguishes a road from a river bank, a tree, a label or a frame is **context and semantics**, which a convolutional network learns from examples.

### 8.2 Architecture and outputs
A **U-Net**: an encoder (e.g. MobileNetV3-small — depthwise-separable convolutions, inverted residuals, squeeze-excite) compresses the image to semantic features; a decoder with **skip connections** restores resolution so thin structures survive. Heads: centerline heatmap, junction heatmap, class map (positive: road, trail, dashed, ski-run, lift; **negative**: text, border, legend, tree, water, building, rail, other). Negative classes make "ignore trees" a *learned* property.

### 8.3 Losses for thin structures
Thin lines are < 5 % of pixels, so plain cross-entropy predicts "nothing". Use **binary cross-entropy + Dice** (`1 − 2|P∩G| / (|P|+|G|)`, overlap-based, class-imbalance-robust); **clDice** (Dice on skeletons) additionally rewards connectivity.

### 8.4 Synthetic data and domain randomisation
Real labelled maps are expensive; rendered maps have *exact* labels for free. **Domain randomisation** (Tobin et al.) trains on a wide random distribution of styles — palettes, widths, casings, dashes, text, clutter, camera, lighting, JPEG — so the real world looks like one more sample. Residual **sim-to-real gap** is closed by fine-tuning on a small set of real, hand-corrected photos. Splits must be by *map* (not by photo) to avoid leakage. Real map geometry from **OpenStreetMap** makes the synthetic networks realistic.

### 8.5 Inference
Tile (e.g. 512² with overlap, blend with a window), run via ONNX (`tract` pure-Rust or `ort`), feed the heatmaps to `trace` unchanged.

---

## 9. The role of the vision-language model

A VLM maps a photo to *semantic* structured output: map type, a coarse frame quad, legend entries (symbol → meaning → routable?), POIs with approximate positions, areas to mask, expected connections. Constrain it with **JSON-schema grammar** (llama.cpp `response_format`) for valid output and temperature 0. Its spatial grounding error is a few percent of the image side, which is *far* more than the pixel accuracy needed for curved paths — so it never outputs polylines. Calibrate coordinate conventions once (absolute pixels vs 0–1000 grid). Use it as a **verifier** after solving ("is this edge a road or an artifact?") and as the source of the **legend** that defines which colours mean what.

---

## 10. Evaluation theory

- **Pixel-tolerance precision/recall:** rasterise GT and prediction, dilate by a tolerance `τ` (4 px here); recall = share of GT within `τ` of prediction, precision = converse.
- **Routability:** for sampled POI pairs, does a path exist and is its length within a factor of the true path? This is the number users feel.
- **APLS (Average Path Length Similarity)** and **TOPO** compare shortest-path lengths / local topology between predicted and GT graphs; they penalise a missing junction far more than a few misplaced pixels.
- **Regression gates:** zero edges in the text mask, zero in the border band, all POIs connected or explicitly reported.
- **Calibration vs generalisation:** tuning thresholds on the same synthetic set that you report is calibration, not generalisation; the real, hand-labelled benchmark is the authority.

---

## 11. Quick glossary

| Term | Meaning |
|---|---|
| Homography | 3×3 projective map between two views of a plane |
| DLT | Linear method to estimate a homography from ≥ 4 point pairs |
| RANSAC | Robust model fitting by random minimal samples and inlier counting |
| Lab / ΔE | Perceptual colour space / perceptual colour distance |
| Hessian ridge filter | Line detector from second derivatives at a given scale |
| NMS | Keep only local maxima across the line to get thin centerlines |
| CFAR | Threshold relative to local background level |
| Hysteresis | Strong seeds + connected weak pixels |
| Coherence | Agreement of local orientations (1 = parallel, 0 = random) |
| EDT / chamfer | Distance to background; fast approximation |
| Simple point | Pixel whose removal preserves digital topology |
| RDP | Polyline simplification by maximum deviation |
| Dijkstra / geodesic | Shortest path on a cost field |
| Union-find / Kruskal | Disjoint sets / spanning-forest selection |
| U-Net | Encoder–decoder with skip connections for dense prediction |
| Dice / clDice | Overlap loss / skeleton-overlap loss for thin structures |
| Domain randomisation | Training on a wide random distribution to transfer to real data |
| APLS / TOPO | Graph-similarity metrics for road networks |
