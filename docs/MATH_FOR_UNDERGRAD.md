# Mathematical Foundations of TrailGraph (Undergraduate Reference)

This document formalizes the geometry, colorimetry, differential geometry, discrete topology, and graph-theoretic algorithms implemented across `src/`.

---

## 1. Map-to-Earth Registration (`src/graph/types_and_helpers.rs`)

### 1.1 Complex-Plane Similarity Transform (`pixel_to_gps`)

Given a printed map photographed roughly fronto-parallel, a four-DOF **planar similarity transform** (uniform scale $s$, rotation angle $\theta$, and 2D translation $\mathbf{t}$) aligns image pixel coordinates $(x, y)$ to local ground coordinates without requiring four non-collinear anchors.

First, convert image coordinates (where $+y$ points downward) into a right-handed complex coordinate $z_k \in \mathbb{C}$, and linearize geodetic coordinates $(\phi_k, \lambda_k)$ (latitude, longitude in degrees) on a local equirectangular tangent plane scaled by the mid-latitude cosine $\gamma = \max\!\bigl(10^{-4}, \cos\frac{\phi_1 + \phi_2}{2}\bigr)$:

$$
z_k = x_k - i\,y_k, \qquad w_k = \gamma\,\lambda_k + i\,\phi_k, \qquad k \in \{1, 2\}.
$$

Solving $w_k = c\,z_k + b$ with $c = s e^{i\alpha} \in \mathbb{C}$ and $b = b_u + i\,b_v \in \mathbb{C}$ yields the closed-form solution (guarded by $|z_2 - z_1| \ge 10^{-3}$ px):

$$
c = \frac{w_2 - w_1}{z_2 - z_1}, \qquad b = w_1 - c\,z_1.
$$

In `AffineTransform` (`scale_rotate` $= c$, `translation` $= b$, `longitude_scale` $= \gamma$):

- **Forward map** `apply(x, y)`:
  $$
  w = c\,(x - i y) + b \implies \phi = \operatorname{Im}(w), \quad \lambda = \frac{\operatorname{Re}(w)}{\gamma}.
  $$
- **Closed-form inverse** `inverse(lat, lon)`:
  $$
  z = \frac{(\gamma\lambda - \operatorname{Re}(b)) + i(\phi - \operatorname{Im}(b))}{c} \implies x = \operatorname{Re}(z), \quad y = -\operatorname{Im}(z).
  $$
- **Ground sampling distance** (`meters_per_pixel`): since $1^\circ$ of latitude is $\approx 111{,}320\text{ m}$,
  $$
  \mathrm{GSD} = |c| \cdot 111{,}320\text{ m/px}.
  $$
- **Edge arc distances** (`haversine`) on Earth of radius $R_\oplus = 6{,}371{,}000\text{ m}$:
  $$
  h = \sin^2\!\left(\frac{\Delta\phi}{2}\right) + \cos\phi_1\cos\phi_2\sin^2\!\left(\frac{\Delta\lambda}{2}\right), \qquad d = 2 R_\oplus \arcsin(\sqrt{h}).
  $$

### 1.2 Generalization to Projective Homography

When an oblique camera view introduces perspective foreshortening, four or more non-collinear correspondences $(\tilde{\mathbf{x}}_k, \tilde{\mathbf{w}}_k) \in \mathbb{RP}^2$ replace the complex similarity with a $3\times 3$ homography $\mathbf{H} \in \mathbb{PGL}(3,\mathbb{R})$ solving $\tilde{\mathbf{w}}_k \sim \mathbf{H}\tilde{\mathbf{x}}_k$ via Direct Linear Transform (normalized 8-DOF SVD nullspace of $\mathbf{A}\mathbf{h} = \mathbf{0}$). The 2-anchor similarity above corresponds to restricting $\mathbf{H}$ to the affine similarity subgroup ($H_{31}=H_{32}=0$, $H_{11}=H_{22}$, $H_{12}=-H_{21}$), avoiding perspective blowup when users tap two landmarks quickly in the field.

---

## 2. Perceptual Color Space (`src/classical.rs::srgb_to_lab`, `src/style.rs`)

Raw sRGB triples $(R,G,B) \in \{0,\dots,255\}^3$ are non-uniform: equal Euclidean RGB distances do not match perceived contrast, and white-balance casts shift $(R,G,B)$ strongly. `srgb_to_lab` maps sRGB through the standard IEC 61966-2-1 gamma linearization, CIE D65 XYZ matrix, and cube-root CIE $L^*a^*b^*$ compression:

$$
u_{\mathrm{lin}}(v) = \begin{cases}
v / 12.92, & v \le 0.04045, \\
\left(\frac{v + 0.055}{1.055}\right)^{2.4}, & v > 0.04045,
\end{cases}
\qquad
\begin{bmatrix} X / X_n \\ Y / Y_n \\ Z / Z_n \end{bmatrix}
=
\mathbf{D}_{65}^{-1} \mathbf{M}_{\mathrm{sRGB}\to\mathrm{XYZ}}
\begin{bmatrix} r \\ g \\ b \end{bmatrix},
$$

with $X_n = 0.95047$, $Y_n = 1.00000$, $Z_n = 1.08883$, transfer $f(t) = t^{1/3}$ for $t > 0.008856$ (else $7.787t + \frac{16}{116}$), and

$$
L^* = 116 f(y) - 16, \qquad a^* = 500\bigl(f(x) - f(y)\bigr), \qquad b^* = 200\bigl(f(y) - f(z)\bigr).
$$

From $(L^*, a^*, b^*)$ we define three metric quantities used throughout extraction, styling, and bridging:
- **CIE76 Color Difference** (`lab_delta_e`): $\Delta E_{76}(\mathbf{c}_1, \mathbf{c}_2) = \|\mathbf{c}_1 - \mathbf{c}_2\|_2$.
- **Chroma** (`lab_chroma`): $C^* = \sqrt{(a^*)^2 + (b^*)^2}$ (neutral blacks/whites/greys satisfy $C^* < 14$).
- **Hue Angle** (`lab_hue_deg`): $h^\circ = \operatorname{atan2}(b^*, a^*) \bmod 360^\circ$ (partitioned in `style::family_of` into Red, Orange, Yellow, Green, Blue, Purple).

---

## 3. Multi-Scale Differential Geometry & Ridge Detection (`src/classical.rs`)

### 3.1 Scale-Space Derivatives & 2D Hessian Eigensystem

Each Lab channel $I_k \in \{L^*, a^*, b^*\}$ is smoothed at six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ via 3-pass separable `box_blur` (by the central limit theorem converging to a Gaussian $G_\sigma$). At every pixel, second-order finite differences define the Hessian matrix:

$$
\mathbf{H}_\sigma(x,y) =
\begin{bmatrix}
I_{xx} & I_{xy} \\
I_{xy} & I_{yy}
\end{bmatrix},
\qquad
\lambda_{1,2} = \frac{I_{xx}+I_{yy}}{2} \pm \sqrt{\left(\frac{I_{xx}-I_{yy}}{2}\right)^2 + I_{xy}^2},
$$

ordered by magnitude $|\lambda_1| \ge |\lambda_2|$ so that $\lambda_1$ measures principal cross-stroke curvature along unit eigenvector $\mathbf{v}_1 = (\cos\theta, \sin\theta)$.

To compare dark ink strokes (`L*` valleys) and bright/chromatic trails across both wide ribbons and hairline trails, we take the **scale-normalized positive definite ridge magnitude** $\sigma^2 \max(0, \pm \lambda_1)$ (signed appropriately on dark vs light polarity, zeroing negative noise lobes), maximized over channels $\{L^*, a^*, b^*\}$ and scales $\sigma$.

### 3.2 CFAR Local Normalization & Non-Maximum Suppression

Global thresholds fail when part of a photo sits in shadow. We normalize by a blurred local ridge background $\mu_R = G_{r_{\mathrm{loc}}} * R$ floored at $\text{abs\_floor} = 2.0$:

$$
R_{\mathrm{rel}}(x,y) = \frac{R(x,y)}{\max(\mu_R(x,y),\; \text{abs\_floor})}.
$$

**Non-Maximum Suppression (NMS)** preserves only local peaks along the principal curvature normal $\mathbf{v}_1 = (\cos\theta, \sin\theta)$ via bilinear interpolation of $R_{\mathrm{rel}}(\mathbf{x} \pm \mathbf{v}_1)$, compressing blurred band responses onto a 1-pixel ridge crest.

### 3.3 Orientation Tensor Coherence & Snowy Pine Suppression

In ski maps, textured snow-covered pine forests exhibit strong multi-scale ridges at random orientations, whereas ski runs have coherent tangents. Using the **double-angle structure vector** $(w \cos 2\theta, w \sin 2\theta)$ (so $\theta$ and $\theta + \pi$ reinforce rather than cancel), smoothed locally over radius $r$, the orientation coherence is:

$$
\mathrm{coh}(x,y) = \frac{\left\|\sum_{q \in \mathcal{N}(x,y)} w_q \begin{bmatrix} \cos 2\theta_q \\ \sin 2\theta_q \end{bmatrix}\right\|_2}{\sum_{q \in \mathcal{N}(x,y)} w_q} \in [0, 1].
$$

`detect_snowy_pine_trees` flags protected-free regions satisfying simultaneously high lightness standard deviation ($\sigma_{L^*} \ge 8.0$), cool blue shadow bias ($\bar{b}^* < -2.0$), snow-plus-shadow texture mix, dilated weak ridge density $\ge 0.025$, and low coherence ($\mathrm{coh} < 0.72$).

---

## 4. Metric Distance Transform & Medial Skeletonization (`src/trace.rs`)

### 4.1 Chamfer 3-4 Euclidean Distance Transform

Given a binary foreground mask $M$ (e.g., wide green/blue ski slope bands in `classical::compute_ski_priors`, or hysteresis path components in `trace::trace`), exact Euclidean distance $d(\mathbf{x}, M^c)$ is tightly approximated in $O(WH)$ time using two raster scans (`chamfer_edt`) with local step weights $3$ (orthogonal) and $4$ (diagonal), dividing by $3$ to yield pixels ($\approx 3 \times$ scaling, $\frac{4}{3} = 1.333 \approx \sqrt{2}$).

- On wide colored ski ribbons (half-width $\ge 4$ px, chamfer EDT $\ge 12$), suppressing boundary pixels ($\mathrm{EDT} \le 6$) removes spurious double-edge ridges while injecting a synthetic ridge spine where $\mathrm{EDT} / \mathrm{local\_max\_EDT} \ge 0.72$.

### 4.2 Topology-Preserving Thinning & Ramer-Douglas-Peucker Simplification

1. **Hysteresis thresholding** seeds at $p \ge \mathrm{hi}$ (`0.5`) and grows through 8-neighbors with $p \ge \mathrm{lo}$ (`0.25`).
2. **Simple-pixel thinning** iterates outward in EDT order, peeling boundary pixels only when removal preserves local 8-connected component count ($\chi_{\mathrm{local}} = 1$, Euler/crossing number check) and at least two 8-neighbors remain, preventing endpoint erosion.
3. **Graph construction & pruning** partitions pixels by 8-degree: nodes sit at degree $\ne 2$, polylines trace degree-2 chains, dead-end spurs shorter than $\max(\text{spur\_len}, 1.2 w)$ are pruned, degree-2 nodes merge, and polylines simplify via Ramer-Douglas-Peucker (`rdp`, $\varepsilon = 0.8$ px).

---

## 5. Geodesic Bridging, Edge-Splitting & Graph Routing (`src/solve.rs`, `src/merge.rs`, `src/graph/`)

### 5.1 Geodesic Gap Bridging & Union-Find Spanning Forest

Each degree-1 endpoint $e_i$ with unit outward tangent $\hat{\mathbf{u}}_i$ launches an 8-connected Dijkstra search bounded by length budget $L_{\max}$ on a pixel cost field $c(\mathbf{x})$:

$$
\mathrm{cost}(P) = \sum_{k=1}^{|P|-1} c(\mathbf{x}_k)\,\|\mathbf{x}_k - \mathbf{x}_{k-1}\|_2, \qquad
c(\mathbf{x}) = \begin{cases}
1.3, & \mathbf{x} \in \mathrm{lift\_mask}, \\
\min\!\bigl(3.5,\, \frac{1}{0.15 + p(\mathbf{x})}\bigr), & p(\mathbf{x}) \ge 0.25, \\
1.6, & \mathbf{x} \in \mathrm{ribbon\_mask}, \\
2.2, & \mathbf{x} \in \mathrm{text}, \\
8.5, & \text{background}, \\
\infty, & \mathbf{x} \in \mathrm{excluded}.
\end{cases}
$$

A bridge landing on another component passes four geometric and semantic gates:
1. **Directional cone**: $(\hat{\mathbf{d}} \cdot \hat{\mathbf{u}}_i) \ge \cos(\Delta\theta_{\max})$ where $\hat{\mathbf{d}} = \frac{\mathbf{x}_{\mathrm{land}} - \mathbf{x}_i}{\|\mathbf{x}_{\mathrm{land}} - \mathbf{x}_i\|_2}$.
2. **Normalized geodesic efficiency**: $\mathrm{cost}(P) / L(P) \le \tau_{\mathrm{cost}}$.
3. **Style compatibility** (`styles_are_compatible`): matching `EdgeKind::Lift`, compatible `Difficulty`, color difference $\Delta E_{76} \le 26.0$, width ratio $\le 2.8$, *or* a bounded **transverse T-junction snap** (`cross_sin` $= |\hat{\mathbf{d}} \times \hat{\mathbf{t}}_{\mathrm{target}}| \ge 0.35$) across a wide slope ribbon.
4. **Crossing guard**: rejects paths running parallel (`alignment > 0.707`) along an incompatible-style stroke.

Valid candidates are sorted by ascending cost per pixel and selected via **Kruskal's union-find algorithm** so each gap joins distinct connected components without cycles; interior landings split the target edge at its nearest arc-length projection.

### 5.2 Orthogonal Projection, Edge Splitting, and Metric Routing

For each VLM POI $\mathbf{q}_m \in \mathbb{R}^2$, `merge_graph` finds the minimum Euclidean distance $d(\mathbf{q}_m, \overline{\mathbf{p}_k\mathbf{p}_{k+1}})$ across every segment of every solved edge polyline by clamping the orthogonal parameter:

$$
t = \operatorname{clamp}\!\left(\frac{(\mathbf{q}_m - \mathbf{p}_k)\cdot(\mathbf{p}_{k+1}-\mathbf{p}_k)}{\|\mathbf{p}_{k+1}-\mathbf{p}_k\|_2^2},\; 0,\; 1\right),
\qquad
\mathbf{x}_{\mathrm{proj}} = \mathbf{p}_k + t(\mathbf{p}_{k+1}-\mathbf{p}_k).
$$

If $d \le d_{\mathrm{snap}}$:
- Near an endpoint ($\le 6$ px), the `:POI` attaches directly via `-[:SNAPPED_TO]->`.
- Otherwise, pending splits on the same edge are sorted by cumulative arc length $s$, coalesced within $2.5$ px, materialized as new `:Junction` vertices (`split: true`), and used to subdivide the polyline into contiguous sub-edges whose geodesic Haversine lengths sum identically to the original edge.

In RelateDB, navigation queries run either declarative unweighted/bounded `shortestPath((a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO*1..30]-(b))` in Cypher or distance-weighted Dijkstra (`route_with_options`) minimizing $\sum_{e} \mathrm{dist\_m}(e)$ subject to `difficulty` and `step_free` predicates, where `LIFT_TO` edges are oriented strictly uphill (`start_y >= end_y` in image space) as directed relationships while trails and runs are stored bidirectionally.
