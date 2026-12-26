# 18. Snapping places onto paths

### 18.1 The perpendicular foot

For a place at $\mathbf{q}$ and a segment $\overline{\mathbf{p}_k\mathbf{p}_{k+1}}$, the nearest point of the segment is

$$
t^\star = \operatorname{clamp}\!\left(\frac{(\mathbf{q} - \mathbf{p}_k)\cdot(\mathbf{p}_{k+1} - \mathbf{p}_k)}{\|\mathbf{p}_{k+1} - \mathbf{p}_k\|^2},\ 0,\ 1\right), \qquad \mathbf{x}^\star = \mathbf{p}_k + t^\star(\mathbf{p}_{k+1} - \mathbf{p}_k).
$$

### Math Room: Proof that the clamp is right

Suppose you want to walk from a café at $\mathbf{q}$ to the nearest point on a straight trail segment running from $\mathbf{p}_k$ to $\mathbf{p}_{k+1}$. The standard recipe projects $\mathbf{q}$ onto the *infinite* line through the segment, and then clamps the parameter $t$ to $[0, 1]$. Why does clamping always give the exact closest point on the finite segment?

**Variables and notation:**

| Symbol | Meaning |
| :------------------- | :--------------------------------------------- |
| $\mathbf{p}_k,\ \mathbf{p}_{k+1} \in \mathbb{R}^2$ | start and end points of the $k$-th polyline segment |
| $\mathbf{d} = \mathbf{p}_{k+1} - \mathbf{p}_k$ | segment direction vector |
| $\mathbf{q} \in \mathbb{R}^2$ | query point (café or GPS position) |
| $t \in \mathbb{R}$ | position along the line: $\mathbf{x}(t) = \mathbf{p}_k + t\,\mathbf{d}$ |
| $t_0,\ t^\star$ | bottom of the bowl on the infinite line, and clamped winner on $[0, 1]$ |

![Left: squared distance g(t) is an upward-opening parabola (a bowl); if its bottom t_0 lies outside [0, 1], the lowest spot inside [0, 1] is the closer endpoint. Right: 1D Normal vs 2D Rayleigh confidence curves.](assets/math_clamp_rayleigh.png)

**Step-by-step derivation (it's just a parabola!).** Minimizing the Euclidean distance $\|\mathbf{x}(t) - \mathbf{q}\|$ is the exact same thing as minimizing its square (without the square root, calculus is much nicer!):
$$g(t) = \|\mathbf{p}_k + t\mathbf{d} - \mathbf{q}\|^2 = \bigl(t\mathbf{d} - (\mathbf{q} - \mathbf{p}_k)\bigr) \cdot \bigl(t\mathbf{d} - (\mathbf{q} - \mathbf{p}_k)\bigr).$$
Multiply out the dot product just like $(a - b)^2 = a^2 - 2ab + b^2$:
$$g(t) = \|\mathbf{d}\|^2 t^2 - 2\bigl(\mathbf{d} \cdot (\mathbf{q} - \mathbf{p}_k)\bigr)\,t + \|\mathbf{q} - \mathbf{p}_k\|^2.$$
Look at that: as long as $\|\mathbf{d}\|^2 > 0$, $g(t)$ is just an **upward-opening parabola** $A t^2 + B t + C$—shaped like a smooth symmetric bowl! Its single bottom sits where $g'(t) = 0$:
$$g'(t) = 2\|\mathbf{d}\|^2 t - 2\,\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_k) = 0 \implies t_0 = \frac{\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_k)}{\|\mathbf{d}\|^2}.$$
At $t_0$, the derivative $g'(t_0) = 2\mathbf{d}\cdot(\mathbf{x}(t_0) - \mathbf{q}) = 0$, which says the dot product is zero—the dashed line from $\mathbf{q}$ to $\mathbf{x}(t_0)$ meets the trail at a **$90°$ right angle**!

Now imagine you are only allowed to stand on the interval $t \in [0, 1]$ (see the green band in the left panel of `math_clamp_rayleigh.png`):
- If the bottom of the bowl $t_0$ is inside $[0, 1]$, you stand right at $t^\star = t_0$.
- If $t_0 < 0$, the bowl slopes uphill across all of $[0, 1]$, so the lowest spot is $t^\star = 0$ ($\mathbf{p}_k$).
- If $t_0 > 1$, the bowl slopes downhill across all of $[0, 1]$, so the lowest spot is $t^\star = 1$ ($\mathbf{p}_{k+1}$).

In every case, $t^\star = \operatorname{clamp}(t_0, 0, 1)$! (And if $\|\mathbf{d}\|^2 < 10^{-9}$, the segment has collapsed to a single dot, so we return $t^\star = 0$.)

**Worked example.** Let $\mathbf{p}_k = (0, 0)$, $\mathbf{p}_{k+1} = (10, 0)$ (so $\mathbf{d} = (10, 0)$, $\|\mathbf{d}\|^2 = 100$), and $\mathbf{q} = (13, 4)$. Then $\mathbf{q} - \mathbf{p}_k = (13, 4)$, so $t_0 = \frac{10\cdot 13 + 0\cdot 4}{100} = 1.3 > 1$. Clamping gives $t^\star = 1$, so the nearest point on the segment is $\mathbf{p}_{k+1} = (10, 0)$ at distance $\sqrt{(13-10)^2 + 4^2} = 5$.

**In the codebase (Rust).** [`project_point_onto_polyline`](file:///home/alex/Documents/trailgraph/src/merge.rs#L245-L265) in `src/merge.rs` (and identically in `src/graph/poi_snap.rs` and `src/graph/routing.rs`) computes `fraction` with `.clamp(0.0, 1.0)`:

```rust
// src/merge.rs
let len_sq = delta_x * delta_x + delta_y * delta_y;
let seg_len = len_sq.sqrt();
let fraction = if len_sq < 1e-9 {
    0.0
} else {
    (((point[0] - start_x) * delta_x
        + (point[1] - start_y) * delta_y) / len_sq)
        .clamp(0.0, 1.0)
};
```

{% hint style="warning" %}
**Chapter 18 Workshop — Perpendicular Projection, Clamping & Splitting! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A straight trail segment runs from $\mathbf{p}_0 = (0, 0)$ to $\mathbf{p}_1 = (10, 0)$ ($\mathbf{d} = (10, 0)$, $\|\mathbf{d}\|^2 = 100$). A café sits at $\mathbf{q} = (4, 5)$. Compute the unconstrained projection $t_0 = \frac{\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_0)}{\|\mathbf{d}\|^2}$, the snapped point $\mathbf{x}^\star$, and the dot product $(\mathbf{q} - \mathbf{x}^\star)\cdot\mathbf{d}$.
- **Level 2 — Field Practice (Intermediate):** Now test a toilet sitting past the end of that exact same segment at $\mathbf{q}_B = (13, 4)$. Compute $t_0$, the clamped parameter $t^\star$, the snapped point $\mathbf{x}^\star$, the perpendicular distance $\|\mathbf{q}_B - \mathbf{x}^\star\|_2$, and check the sign of $(\mathbf{q}_B - \mathbf{x}^\star)\cdot\mathbf{d}$!
- **Level 3 — Deep Dive (Difficult):** Two POIs project onto the exact same 100 px edge at arc lengths $s_1 = 42.0$ px and $s_2 = 43.8$ px, and a degenerate zero-length segment ($\|\mathbf{d}\|^2 < 10^{-9}$) sits at the start of the polyline. Explain (a) why `merge.rs` **coalesces** $s_1$ and $s_2$ into a single `split: true` junction (`merge_split_tolerance_px = 2.5` px), (b) why splitting preserves exact total route length, and (c) what `len_sq < 1e-9` prevents!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. $t_0 = \frac{10(4) + 0(5)}{100} = \mathbf{0.4} \in [0, 1]$, so $t^\star = 0.4$ and $\mathbf{x}^\star = \mathbf{(4, 0)}$.
  2. Residual $\mathbf{q} - \mathbf{x}^\star = (0, 5)$; dot product $(0)(10) + (5)(0) = \mathbf{0}$ (an exact **$90^\circ$ right angle**!).
  *Why it matters in TrailGraph:* Confirms the shortest path from a café onto a straight trail always meets the trail perpendicularly.

- **Level 2 (Field Practice):**
  1. $t_0 = \frac{10(13) + 0(4)}{100} = \mathbf{1.3} > 1$, clamped to $t^\star = \mathbf{1.0}$, so $\mathbf{x}^\star = \mathbf{(10, 0)}$.
  2. Distance: $\sqrt{(13 - 10)^2 + (4 - 0)^2} = \sqrt{9 + 16} = \mathbf{5.0}$.
  3. Residual $\mathbf{q}_B - \mathbf{x}^\star = (3, 4)$; dot product $(3)(10) + (4)(0) = \mathbf{+30 > 0}$ (pointing past the far endpoint!).
  *Why it matters in TrailGraph:* Guarantees a POI never snaps onto thin air beyond the end of a trail segment.

- **Level 3 (Deep Dive):**
  1. Since $|43.8 - 42.0| = 1.8\text{ px} \le 2.5\text{ px}$, coalescing attaches both POIs to **one shared split junction** instead of creating a microscopic $1.8$ px micro-edge between two nearly identical junctions.
  2. Each sub-edge carries an exact contiguous slice of the original polyline's vertices, so $\sum \text{haversine}(\text{piece}_i) = \text{haversine}(\text{original})$ identically!
  3. Guarding `len_sq < 1e-9` prevents `0.0 / 0.0 = NaN` on coincident vertices from poisoning every downstream distance comparison.
  *Why it matters in TrailGraph:* Keeps snapped graphs numerically spotless and length-invariant.
{% endhint %}

**Going further / potential improvements.**
- *Shared projection helper*: currently the 8-line clamped projection appears in `merge.rs`, `poi_snap.rs`, and `routing.rs`; extracting one shared `project_onto_segment` helper in `src/graph/types_and_helpers.rs` would keep all three callers identical by construction.

Over a polyline the nearest segment wins, and its arc-length position $s = \sum_{j<k}\|\mathbf{p}_{j+1} - \mathbf{p}_j\| + t^\star\|\mathbf{d}\|$ is recorded. The same projection, in pixels or in metres on the tangent plane, is used by `merge.rs` (places after a scan), `poi_snap.rs` (places created later with Cypher), `routing.rs` (the user's position) and `projectOntoPolyline` on the phone.

![(1) Perpendicular projection onto a segment. (2) Origin snapping: candidate entries on the 6 nearest goal-reachable roads, Dijkstra picks one. (3) A path filter {difficulty: [beginner, intermediate]}: expert runs and the lift are pruned before Dijkstra runs.](assets/routing_snapping.png)

### 18.2 Splitting, coalescing, invariance

If the distance is within the snap threshold ($0.18\times$ the longer side, clamped to 48–260 px, `snap_threshold_px`):

- near an existing junction (within 6 px, `existing_junction_snap_px`), the place attaches to it directly;
- otherwise the edge is split at $\mathbf{x}^\star$. All pending splits of one edge are sorted by arc length $s$ and **coalesced** within 2.5 px (`merge_split_tolerance_px`): two places projecting to almost the same spot share one new junction (`split: true`) instead of creating a zero-length edge between two;
- the sub-edges are contiguous pieces of the original polyline, so their haversine lengths **sum exactly** to the original length: splitting never changes a route's length. Vertices closer than 0.05 px are dropped (`push_distinct_point`).

Places farther than the threshold stay unsnapped (`unsnapped_poi_ids`) and cannot be routed to. On the phone (`buildStandaloneGraph`) the threshold is 120 m on the ground (`POI_SNAP_MAX_M`), and a place prefers the main network over a nearer fragment when the main network is at most 15 m farther.

> **Under the Hood.** POIs added later (Create POI, Cypher `CREATE (p:POI …)`) are snapped by the server after the mutation (`poi_snap.rs`, threshold `snap_threshold_m` in the request), and `CALL trailgraph.refresh_pois()` re-reads the photo with the VLM; on a rectified map it reads the *original* photo and maps the places through the stored model (§7.4).
