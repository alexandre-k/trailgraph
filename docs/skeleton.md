# `trailgraph` Centerline Extraction (`src/skeleton.rs`): Mathematical & Algorithmic Guide

`src/skeleton.rs` transforms an unstructured raster map image (a town stamp-rally board, park signboard, subway diagram, or ski trail map) plus a handful of Vision-Language Model (VLM) seed coordinates into a clean, planar topological graph $G = (V, E)$ of junctions and simplified polylines.

---

## End-to-End Pipeline Overview

| Stage | Input | Mathematical / Algorithmic Operation | Output |
| :--- | :--- | :--- | :--- |
| **1. Color Space Conversion** | sRGB image + VLM seeds | Nonlinear gamma expansion $\to$ CIE XYZ (D65) $\to$ CIE $L^*a^*b^*$ | Perceptually uniform 3D color space |
| **2. Seed Snapping & Guard** | VLM seed $(x_0, y_0)$ | Minimum-variance $3\times 3$ patch + area coverage ratio check | Verified path colors $\mathcal{S}$ |
| **3. Perceptual Masking** | Image + $\mathcal{S}$ | Chroma-weighted $\Delta E$ thresholding | Raw binary mask $M_0 \in \{0,1\}^{W \times H}$ |
| **4. Stroke-Width Filtering** | $M_0$ | 2-pass Chamfer Distance Transform (EDT) + morphological opening | Noise- & text-free mask $M_1$ |
| **5. Topological Thinning** | $M_1$ | Zhang-Suen parallel thinning + iterative spur pruning | 1-pixel medial axis skeleton $S$ |
| **6. Junction Clustering** | $S$ | 8-connected degree analysis + BFS centroid contraction | Graph vertices $V$ |
| **7. Polyline Vectorization** | $S$ and $V$ | Chain tracing + Ramer-Douglas-Peucker (RDP) simplification | Continuous edges $E$ |
| **8. Geodesic Gap-Bridging** | Endpoints in $V$ | Collinearity dot-product filter + cost-weighted grid A* | Bridged edges across icons/labels |

---

## 1. Perceptual Color Space: sRGB $\to$ CIE $L^*a^*b^*$

Standard RGB Euclidean distance $\sqrt{\Delta R^2 + \Delta G^2 + \Delta B^2}$ is **not perceptually uniform**: two shades of beige paper can have a large RGB distance while two distinct low-contrast park footpaths have a small RGB distance. Instead, `skeleton.rs` maps every pixel $(R, G, B) \in \{0,\dots,255\}^3$ into **CIE $L^*a^*b^*$**:

1. **Gamma Linearization:** Normalize $c = C/255 \in [0,1]$ and invert the sRGB transfer curve:
   $$c_{\text{lin}} = \begin{cases} c / 12.92 & \text{if } c \le 0.04045 \\ \left(\dfrac{c + 0.055}{1.055}\right)^{2.4} & \text{if } c > 0.04045 \end{cases}$$

2. **Linear RGB $\to$ CIE XYZ (D65 Reference White):**
   $$\begin{bmatrix} X \\ Y \\ Z \end{bmatrix} = \begin{bmatrix} 0.4124564 & 0.3575761 & 0.1804375 \\ 0.2126729 & 0.7151522 & 0.0721750 \\ 0.0193339 & 0.1191920 & 0.9503041 \end{bmatrix} \begin{bmatrix} R_{\text{lin}} \\ G_{\text{lin}} \\ B_{\text{lin}} \end{bmatrix}$$
   Normalize by the D65 white point $(X_n, Y_n, Z_n) = (0.95047, 1.00000, 1.08883)$: $(x, y, z) = (X/X_n, Y/Y_n, Z/Z_n)$.

3. **Cube-Root Compression to $(L^*, a^*, b^*)$:** Define the piecewise-smooth cube root:
   $$f(t) = \begin{cases} t^{1/3} & \text{if } t > 0.008856 \\ 7.787\,t + \dfrac{16}{116} & \text{if } t \le 0.008856 \end{cases}$$
   Then:
   $$L^* = 116 f(y) - 16, \qquad a^* = 500\bigl(f(x) - f(y)\bigr), \qquad b^* = 200\bigl(f(y) - f(z)\bigr)$$
   * $L^* \in [0, 100]$ measures **lightness** (black to white).
   * $a^*$ measures the **green–red** axis; $b^*$ measures the **blue–yellow** axis.
   * **Chroma** (saturation) is the cylindrical radius $C^* = \sqrt{(a^*)^2 + (b^*)^2}$.

---

## 2. Seed Snapping, Background Rejection & Coverage Guard

A VLM seed $(x_0, y_0)$ may land near a dark road border or slightly off-center.

### Minimum-Variance $3 \times 3$ Patch Snapping
Within a search window $(dx, dy) \in [-r, r]^2$, for every $3\times 3$ neighborhood $P(cx, cy)$ of 9 pixels $\{\mathbf{c}_1, \dots, \mathbf{c}_9\} \subset \mathbb{R}^3$, we compute the sample mean $\boldsymbol{\mu} = \frac{1}{9}\sum_{i=1}^9 \mathbf{c}_i$ and trace of the covariance matrix (total variance):
$$\text{Var}(P) = \frac{1}{9} \sum_{i=1}^9 \|\mathbf{c}_i - \boldsymbol{\mu}\|_2^2$$
Picking $\arg\min_{(cx, cy)} \text{Var}(P)$ guarantees the eyedropper samples the **flat interior** of a road or ski trail rather than a high-variance edge or text glyph.

### Dominant-Background & Area-Coverage Guards
1. **Dominant Canvas Exclusion:** Quantizing Lab values into $4 \times 4 \times 4$ bins across a subsampled grid finds the mode $\mathbf{c}_{\text{dom}}$ (typically the paper/snow background). Candidate patches with $\|\boldsymbol{\mu} - \mathbf{c}_{\text{dom}}\|_2 < 9.0$ are discarded so a slightly misplaced seed never masks the entire background.
2. **Area Coverage Ratio (`is_valid_path_color`):** Even on park signboards where internal footpaths share the outer frame's grey color, no traversable network covers more than $45\%$ of a cropped map ROI, nor less than $0.1\%$. Let $\rho(\boldsymbol{\mu})$ be the fraction of ROI pixels matching $\boldsymbol{\mu}$. We require:
   $$0.001 \le \rho(\boldsymbol{\mu}) \le 0.45$$

---

## 3. Chroma-Adaptive Perceptual Distance ($\Delta E_{\text{adapt}}$)

On a shaded ski slope or creased signboard, a colored trail (e.g., green or red) shifts in lightness $L^*$ while its hue/chroma $(a^*, b^*)$ remains stable. Conversely, grey/white town roads have near-zero chroma ($C^* \approx 0$) and are distinguished from cream paper almost entirely by $L^*$.

We define a **chroma-adaptive distance** between pixel $\mathbf{p} = (L_1^*, a_1^*, b_1^*)$ and seed $\mathbf{s} = (L_2^*, a_2^*, b_2^*)$:
$$\Delta E_{\text{adapt}}(\mathbf{p}, \mathbf{s}) = \sqrt{w_L^2 (L_1^* - L_2^*)^2 + (a_1^* - a_2^*)^2 + (b_1^* - b_2^*)^2}, \qquad w_L = \begin{cases} 0.5 & \text{if } C^*(\mathbf{s}) > 18.0 \\ 1.0 & \text{if } C^*(\mathbf{s}) \le 18.0 \end{cases}$$

**Worked Example:**
* **Achromatic grey road:** $\mathbf{s} = (60, 1, 4) \implies C^* = \sqrt{1^2 + 4^2} = 4.12 \le 18 \implies w_L = 1.0$. Cream paper at $(78, 2, 12)$ has $\Delta E_{\text{adapt}} = \sqrt{18^2 + 1^2 + 8^2} = 19.7 > 9.5$ (rejected).
* **Shaded green ski run:** $\mathbf{s} = (68, -38, 42) \implies C^* = 56.6 > 18 \implies w_L = 0.5$. A sunlit snow patch on the same green trail at $(82, -36, 40)$ has $\Delta E_{\text{adapt}} = \sqrt{(0.5 \cdot 14)^2 + 2^2 + 2^2} = \sqrt{49 + 8} = 7.55 \le 9.5$ (preserved!).

---

## 4. Distance-Transform Stroke-Width Filtering & Closing

Japanese text characters (such as margin instructions or station names) often share the exact same grey color as roads. However, text strokes are thin ($1\text{–}3\text{ px}$ wide), whereas arterial roads are wide ($12\text{–}28\text{ px}$ wide).

### 2-Pass Chamfer $(3, 4)$ Distance Transform (EDT)
For every foreground pixel $(x, y)$ in the binary mask $M_0$, we approximate the Euclidean distance $D(x, y)$ to the nearest background pixel ($M_0 = 0$) in $O(WH)$ time using two raster scans:
1. **Forward pass** (top-to-bottom, left-to-right):
   $$D(x, y) = \min\Bigl(D(x, y),\; D(x-1,y)+1,\; D(x,y-1)+1,\; D(x-1,y-1)+\sqrt{2},\; D(x+1,y-1)+\sqrt{2}\Bigr)$$
2. **Backward pass** (bottom-to-top, right-to-left):
   $$D(x, y) = \min\Bigl(D(x, y),\; D(x+1,y)+1,\; D(x,y+1)+1,\; D(x-1,y+1)+\sqrt{2},\; D(x+1,y+1)+\sqrt{2}\Bigr)$$

At a seed location $(s_x, s_y)$, $r_{\text{seed}} = D(s_x, s_y)$ equals the **inscribed half-width (radius)** of the road ribbon.
* When $r_{\text{seed}} \ge 3.2\text{ px}$ (wide roads/walkways), we set $r_{\min} = \max(1.8, 0.42\,r_{\text{seed}})$ and perform a **morphological opening by disk of radius $r_{\min}$**: keep only pixels within Euclidean distance $r_{\min}$ of a core pixel satisfying $D(x, y) \ge r_{\min}$.
* **Result:** A $2\text{ px}$-thick kanji stroke has $\max D \approx 1.0 < r_{\min}$ and disappears completely, while a $16\text{ px}$-wide road has $D = 8.0 \ge r_{\min}$ and survives intact.
* Finally, disconnected blobs with bounding-box span $< 36\text{ px}$ are dropped, and a $5 \times 5$ **morphological closing** $(M \oplus B_2) \ominus B_2$ seals small pinholes.

---

## 5. Zhang-Suen Thinning & Spur Pruning

To reduce thick road ribbons into a 1-pixel topological centerline while preserving homotopy (connectivity and loops), we apply **Zhang-Suen iterative thinning**.

For each foreground pixel $p_1$ with 8-neighbors ordered clockwise starting from North:
$$\begin{bmatrix} p_9 & p_2 & p_3 \\ p_8 & p_1 & p_4 \\ p_7 & p_6 & p_5 \end{bmatrix}$$
Let:
* $B(p_1) = \sum_{k=2}^9 p_k$ be the number of foreground neighbors, and
* $A(p_1)$ be the number of $0 \to 1$ transitions in the cyclic sequence $(p_2, p_3, p_4, p_5, p_6, p_7, p_8, p_9, p_2)$.

A pixel $p_1$ is deleted if $2 \le B(p_1) \le 6$, $A(p_1) = 1$, and:
* **Sub-iteration 1 (South-East boundary):** $p_2 \cdot p_4 \cdot p_6 = 0 \;\land\; p_4 \cdot p_6 \cdot p_8 = 0$
* **Sub-iteration 2 (North-West boundary):** $p_2 \cdot p_4 \cdot p_8 = 0 \;\land\; p_2 \cdot p_6 \cdot p_8 = 0$

**Spur Pruning:** Thick corners produce tiny $3\text{–}10\text{ px}$ dead-end whiskers. We iteratively peel all degree-1 endpoints ($B(p_1) = 1$) for $K = \text{round}(\text{min\_spur\_px})$ iterations.

---

## 6. Junction Clustering & Ramer-Douglas-Peucker Simplification

### Junction Clustering
In a 1-pixel digital skeleton, a 4-way intersection typically forms a cluster of 2 to 5 adjacent pixels with degree $\deg(p) \neq 2$.
1. Mark all skeleton pixels with $\deg(p) \neq 2$ (endpoints have $\deg = 1$; branch points have $\deg \ge 3$).
2. Group marked pixels within Chebyshev distance $\|p - q\|_\infty \le 2$ via Breadth-First Search into connected clusters $C_1, \dots, C_m$.
3. Collapse each cluster $C_k$ into a single graph vertex $v_k \in V$ at its arithmetic centroid:
   $$v_k = \frac{1}{|C_k|} \sum_{(x, y) \in C_k} (x, y)$$

### Ramer-Douglas-Peucker (RDP) Polyline Simplification
Tracing degree-2 chains between vertices yields dense pixel sequences $\langle \mathbf{q}_0, \mathbf{q}_1, \dots, \mathbf{q}_n \rangle$. Given tolerance $\varepsilon$ (e.g., $2.5\text{ px}$), RDP recursively finds the interior point maximizing perpendicular distance to the chord $\overline{\mathbf{q}_0 \mathbf{q}_n}$:
$$d_{\max} = \max_{1 \le i \le n-1} \frac{\left|(y_n - y_0)x_i - (x_n - x_0)y_i + x_n y_0 - y_n x_0\right|}{\|\mathbf{q}_n - \mathbf{q}_0\|_2}$$
If $d_{\max} > \varepsilon$, split at $\arg\max_i$ and recurse; otherwise replace the entire sub-chain with the single segment $\overline{\mathbf{q}_0 \mathbf{q}_n}$.

---

## 7. Collinear Geodesic A* Gap-Bridging

Traffic-light icons (`ooo`), station boxes, and circular ski-lift badges punch $15\text{–}45\text{ px}$ gaps into otherwise continuous routes.

1. **Outward Endpoint Tangents:** For each degree-1 endpoint vertex $u$, walk back $k \le 8$ pixels along its incident chain to $\mathbf{q}_{\text{ref}}$ and compute the unit outward direction vector:
   $$\hat{\mathbf{d}}_u = \frac{u - \mathbf{q}_{\text{ref}}}{\|u - \mathbf{q}_{\text{ref}}\|_2}$$

2. **Collinearity Pairing:** Two endpoints $u, v$ at distance $L = \|v - u\|_2 \in [4, L_{\max}]$ with unit chord $\hat{\mathbf{u}}_{uv} = (v - u)/L$ are paired if they point toward each other within $\theta < \arccos(0.78) \approx 38.7^\circ$:
   $$\hat{\mathbf{d}}_u \cdot \hat{\mathbf{u}}_{uv} > 0.78 \qquad \text{and} \qquad -\hat{\mathbf{d}}_v \cdot \hat{\mathbf{u}}_{uv} > 0.78$$

3. **Cost-Weighted Grid A\*:** We search for the minimum-cost 8-connected path from $u$ to $v$ minimizing $f(\mathbf{x}) = g(\mathbf{x}) + h(\mathbf{x})$, where $h(\mathbf{x}) = \|v - \mathbf{x}\|_2$ is the admissible Euclidean heuristic and each step of length $\ell \in \{1, \sqrt{2}\}$ incurs cost $\ell \cdot w(\mathbf{x})$:
   $$w(\mathbf{x}) = \begin{cases} 1.0 & \text{if } \mathbf{x} \in M_{\text{raw}} \text{ (dashed trail/road pixel)} \\ 2.2 & \text{if } \|\mathbf{c}(\mathbf{x}) - \mathbf{c}_{\text{dom}}\|_2 \ge 9.0 \text{ (icon or label box)} \\ 10.0 & \text{if } \|\mathbf{c}(\mathbf{x}) - \mathbf{c}_{\text{dom}}\|_2 < 9.0 \text{ (open background canvas)} \end{cases}$$

**Worked Example:**
Suppose a $24\text{ px}$-wide traffic-light icon (`ooo`) interrupts a road ($L = 24$).
* Stepping straight across the icon costs $24 \times 2.2 = 52.8 \le 3.2 \times 24 = 76.8$ (budget), so A* bridges the road cleanly.
* Conversely, two dead-end cul-de-sacs separated by $24\text{ px}$ of open cream background cost $24 \times 10.0 = 240.0 > 76.8$, so A* refuses to jump across empty blocks.
