# H.1 The seed-driven extractor (`src/skeleton.rs`)

The first extractor was *seed-driven*: a vision-language model pointed at a few places on each path ("seeds"), and the extractor grew the path's colour from there. The module no longer exists. The VLM's seeds were too often on the wrong thing (a road's border, a label), and the current pipeline (Part III) needs no seeds at all. Its eight stages were:

| Stage | Input | Operation | Output |
| :------------- | :----------- | :------------------------- | :--------------- |
| 1. colour space | sRGB image + VLM seeds | gamma expansion → CIE XYZ (D65) → CIE Lab (§10.1, unchanged today) | perceptually uniform colours |
| 2. seed snapping and guard | VLM seed $(x_0, y_0)$ | minimum-variance 3×3 patch + area coverage check | verified path colours $\mathcal{S}$ |
| 3. perceptual masking | image + $\mathcal{S}$ | chroma-weighted $\Delta E$ threshold | binary mask $M_0$ |
| 4. stroke-width filtering | $M_0$ | two-pass chamfer distance transform + opening | text-free mask $M_1$ |
| 5. thinning | $M_1$ | Zhang–Suen + iterative spur pruning | one-pixel skeleton $S$ |
| 6. junction clustering | $S$ | 8-connected degree analysis + BFS centroid contraction | vertices $V$ |
| 7. vectorization | $S$, $V$ | chain tracing + RDP | edges $E$ |
| 8. gap bridging | end points | collinearity filter + cost-weighted grid A\* | bridges across icons and labels |

**Seed snapping.** A seed might land on a road's dark border. Within a window $[-r, r]^2$ around it, every 3×3 patch $P$ of colours $\mathbf{c}_1, \dots, \mathbf{c}_9$ was scored by its total variance (the trace of its covariance)

$$ \operatorname{Var}(P) = \frac{1}{9}\sum_{i=1}^{9}\|\mathbf{c}_i - \boldsymbol{\mu}\|_2^2, \qquad \boldsymbol{\mu} = \frac{1}{9}\sum_{i=1}^9 \mathbf{c}_i, $$

and the patch of minimum variance was taken: the flat interior of a road, not an edge or a glyph.

**Background and coverage guards.** Lab values on a subsampled grid were quantized into $4\times4\times4$ bins; the mode $\mathbf{c}_{\mathrm{dom}}$ was the paper or snow. Seeds whose colour lay within $\Delta E < 9.0$ of it were discarded, so a misplaced seed could not mask the whole background. And no traversable network covers more than 45 % or less than 0.1 % of a cropped map: a colour was accepted only if the fraction $\rho$ of pixels matching it satisfied $0.001 \le \rho \le 0.45$ (`is_valid_path_color`).

**Chroma-adaptive distance.** A shaded coloured trail changes lightness but keeps its hue; a grey road differs from cream paper almost only in lightness. So the distance to a seed $\mathbf{s}$ weighted lightness by the seed's chroma:

$$ \Delta E_{\mathrm{adapt}}(\mathbf{p}, \mathbf{s}) = \sqrt{w_L^2(L_1^* - L_2^*)^2 + (a_1^* - a_2^*)^2 + (b_1^* - b_2^*)^2}, \qquad w_L = \begin{cases} 0.5, & C^*(\mathbf{s}) > 18,\\ 1.0, & C^*(\mathbf{s}) \le 18, \end{cases} $$

with acceptance at $\Delta E_{\mathrm{adapt}} \le 9.5$. Worked examples: a grey road seed $(60, 1, 4)$ has $C^* = 4.12$, so $w_L = 1$, and cream paper $(78, 2, 12)$ is at $\sqrt{18^2 + 1^2 + 8^2} = 19.7 > 9.5$: rejected. A shaded green run seed $(68, -38, 42)$ has $C^* = 56.6$, so $w_L = 0.5$, and a sunlit patch of the same run $(82, -36, 40)$ is at $\sqrt{(0.5\cdot14)^2 + 2^2 + 2^2} = \sqrt{57} = 7.55 \le 9.5$: kept. (Today's whiteness $W = L^* - 1.5\,C^*$ of §10.4 is the same idea turned around: weight *chroma* to separate near-neutral roads from tinted blocks.)

**Stroke-width filtering.** The chamfer transform was then written with weights 1 and $\sqrt{2}$:

$$ D(x, y) = \min\bigl(D(x, y),\ D(x{-}1, y) + 1,\ D(x, y{-}1) + 1,\ D(x{-}1, y{-}1) + \sqrt2,\ D(x{+}1, y{-}1) + \sqrt2\bigr) $$

forward (top to bottom, left to right), and the mirror-image update backward. At a seed, $r_{\mathrm{seed}} = D(s_x, s_y)$ is the road's inscribed half-width. When $r_{\mathrm{seed}} \ge 3.2$ px, the mask was opened by a disk of radius $r_{\min} = \max(1.8,\ 0.42\,r_{\mathrm{seed}})$: a 2 px kanji stroke ($\max D \approx 1.0$) vanished, a 16 px road ($D = 8$) survived. Blobs with a bounding-box span under 36 px were dropped and a 5×5 closing $(M \oplus B_2) \ominus B_2$ sealed pinholes. Text and roads were separated by width: text strokes are 1–3 px, arterial roads 12–28 px.

**Thinning and pruning.** Zhang–Suen exactly as in §14.3 (it lives on in the phone's `thinMask`), then spurs were peeled by removing all degree-1 pixels for $K = \operatorname{round}(\texttt{min\_spur\_px})$ iterations, which trims 3–10 px whiskers at thick corners (and, as a side effect, shortens every genuine dead end by $K$; today's tracer removes whole short branches instead and re-extends dead ends by half the stroke width).

**Junctions and RDP.** Pixels of degree $\ne 2$ within Chebyshev distance $\|p - q\|_\infty \le 2$ were grouped by BFS and each cluster $C_k$ contracted to its centroid $v_k = \frac{1}{|C_k|}\sum_{(x,y)\in C_k}(x, y)$. Chains were simplified with RDP (§14.5) at $\varepsilon = 2.5$ px.

**Collinear A\* bridging.** Traffic-light icons, station boxes and lift badges punch 15–45 px gaps into routes. For each dead end $u$, walking back $k \le 8$ px to $\mathbf{q}_{\mathrm{ref}}$ gave the outward direction $\hat{\mathbf{d}}_u = (u - \mathbf{q}_{\mathrm{ref}})/\|u - \mathbf{q}_{\mathrm{ref}}\|$. Two dead ends at distance $L = \|v - u\| \in [4, L_{\max}]$ with chord $\hat{\mathbf{u}}_{uv} = (v - u)/L$ were paired when they faced each other within $\arccos 0.78 = 38.7°$:

$$ \hat{\mathbf{d}}_u\cdot\hat{\mathbf{u}}_{uv} > 0.78 \quad\text{and}\quad -\hat{\mathbf{d}}_v\cdot\hat{\mathbf{u}}_{uv} > 0.78. $$

A grid A\* with the Euclidean heuristic $h(\mathbf{x}) = \|v - \mathbf{x}\|$ then searched for the cheapest 8-connected path, each step of length $\ell \in \{1, \sqrt2\}$ costing $\ell\cdot w(\mathbf{x})$ with $w = 1.0$ on path pixels (dashed trails), $2.2$ on icons and labels ($\Delta E \ge 9$ from the canvas colour) and $10.0$ on open canvas ($\Delta E < 9$), within a budget of $3.2L$. A 24 px traffic-light icon across a road: $24 \times 2.2 = 52.8 \le 3.2 \times 24 = 76.8$, bridged. Two cul-de-sacs 24 px apart across cream background: $24 \times 10 = 240 > 76.8$, refused. The 38° cone and the cost-per-length budget survive in `solve.rs` (§15.2); the pairwise A\* became a Dijkstra search from each dead end, because a gap's other side is not always a dead end (T-junctions).
