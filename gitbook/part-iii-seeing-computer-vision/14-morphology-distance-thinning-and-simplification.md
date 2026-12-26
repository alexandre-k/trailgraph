# 14. Morphology: distance, thinning and simplification

{% hint style="info" %}
**Core Concept: Mathematical Morphology (Paintbrushes & Onions).**
**Morphology** is just geometry with shapes—think of painting or peeling:
- **Erosion**: shave $r$ pixels off the outside edge of a shape (thin text vanishes!).
- **Dilation**: puff a shape outward by $r$ pixels, like dipping a wet brush in paint.
- **Opening** (erode, then dilate): erases skinny whiskers like text while keeping thick roads the same width.
- **Closing** (dilate, then erode): seals tiny pinholes and dashed gaps without fattening the road.
- **Thinning**: peel a thick road like an onion, one outer layer at a time, *never* deleting a pixel that would snap a loop or cut a road in two, until only a 1-pixel string remains.
{% endhint %}

![Mathematical morphology in action: (Top row) Opening = Erode then Dilate—shaving 1 pixel wipes out skinny text whiskers and stray dots, then puffing back restores the clean road. (Bottom row) Closing = Dilate then Erode—puffing 1 pixel fuses dashed ski-lift strokes into one continuous line, then shaving back restores its original width.](../assets/concept_morphology_visual.png)

### 14.1 Distance transforms

The **distance transform** gives every foreground pixel its distance to the nearest background pixel. It answers three questions at once: how wide is this stroke (twice the value on its medial axis), where is its centre (the ridge of the distance map), and is a pixel near something thick (dilate the "thick" set by the distance).

`trace.rs` uses the **chamfer 3-4** approximation (`chamfer_edt`): two raster passes, forward then backward, each pixel taking the minimum over its already-visited neighbours of their distance plus 3 (orthogonal step) or 4 (diagonal step), divided by 3 at the end. `band.rs`, `map_region.rs` and the phone's extractors use an exact Euclidean distance transform where the stroke width must be precise.

### Math Room: How far off is chamfer 3-4?

Imagine walking on a chessboard where straight steps (up/down/left/right) cost $3$ units and diagonal steps cost $4$ units (and at the end, you divide your total by $3$). Notice that $4/3 = 1.333\dots$, which is a surprisingly good integer approximation to $\sqrt{2} \approx 1.4142$! How close does this fast integer trick get to true Euclidean distance across *every* angle?

**Variables and notation:**

| Symbol | Meaning |
| :-------------- | :-------------------------------------------------- |
| $(\Delta x, \Delta y)$ | grid offset from a foreground pixel to the nearest background pixel |
| $\theta \in [0, 45°]$ | direction angle, with $\tan\theta = |\Delta y|/|\Delta x|$ |
| $d_{\text{chamfer}}$ | chamfer 3-4 distance $(3\cdot\text{orth} + 4\cdot\text{diag})/3$ |
| $d_{\text{Euc}}$ | true Euclidean distance $\sqrt{\Delta x^2 + \Delta y^2}$ |

![Left: the chamfer 3-4 relative error across angles 0° to 45° stays between -5.7% and +5.4%. Right: why Zhang-Suen splits into SE and NW passes to save a 2-pixel road from disappearing.](../assets/math_chamfer_error.png)

**Step-by-step derivation.** By symmetry of the square grid, every direction looks like one in the first octant where $|\Delta x| \ge |\Delta y| \ge 0$ ($\theta \in [0, 45°]$). To walk from $(0, 0)$ to $(\Delta x, \Delta y)$ as cheaply as possible, take $|\Delta y|$ diagonal steps (each covering 1 in $x$ and 1 in $y$, costing $4$) and then $|\Delta x| - |\Delta y|$ straight steps (costing $3$):
$$d_{\text{chamfer}} = \frac{3(|\Delta x| - |\Delta y|) + 4|\Delta y|}{3} = |\Delta x| + \frac{1}{3}|\Delta y|.$$
Divide by the true crow-flies distance $d_{\text{Euc}} = \sqrt{\Delta x^2 + \Delta y^2}$ and use basic trigonometry ($\cos\theta = |\Delta x|/d_{\text{Euc}}$, $\sin\theta = |\Delta y|/d_{\text{Euc}}$):
$$R(\theta) = \frac{d_{\text{chamfer}}}{d_{\text{Euc}}} = \cos\theta + \frac{1}{3}\sin\theta, \qquad \theta \in [0, 45°].$$
Where is $R(\theta)$ biggest and smallest?
- At $\theta = 0°$ (straight): $R(0°) = 1.0000$ (**exact!**).
- At $\theta = 45°$ (diagonal): $R(45°) = \frac{4}{3\sqrt{2}} \approx \mathbf{0.9428}$ ($-5.7\,\%$, because $4/3$ is slightly less than $\sqrt{2}$).
- Peak in between: set $R'(\theta) = -\sin\theta + \tfrac{1}{3}\cos\theta = 0 \implies \tan\theta = \tfrac{1}{3}$ ($\theta \approx 18.43°$). Drawing a $3$-$1$-$\sqrt{10}$ right triangle gives $\cos\theta = 3/\sqrt{10}$ and $\sin\theta = 1/\sqrt{10}$, so:
$$R_{\max} = \frac{3}{\sqrt{10}} + \frac{1}{3\sqrt{10}} = \frac{10}{3\sqrt{10}} = \frac{\sqrt{10}}{3} \approx \mathbf{1.0541} \quad (+5.4\,\%).$$
So chamfer 3-4 is always within $[-5.7\,\%, +5.4\,\%]$ of the true Euclidean distance in every direction—plenty good for deciding which pixels to peel first!

**Worked example.** For a pixel at offset $(6, 6)$ from the boundary ($\theta = 45°$): true distance is $\sqrt{72} \approx 8.485$ px, while chamfer 3-4 takes $6$ diagonal steps of weight $4$, giving $24/3 = 8.000$ px ($8.000 / 8.485 = 0.9428$).

**In the codebase (Rust).** [`chamfer_edt`](file:///home/alex/Documents/trailgraph/src/trace.rs#L414-L451) in `src/trace.rs` computes the two-pass transform in integer arithmetic:

```rust
// src/trace.rs
// Forward pass (top-left to bottom-right):
let v = (get(&d, x - 1, y) + 3)
    .min(get(&d, x - 1, y - 1) + 4)
    .min(get(&d, x, y - 1) + 3)
    .min(get(&d, x + 1, y - 1) + 4);
d[i] = d[i].min(v);
```

{% hint style="warning" %}
**Pattern-Interrupt Challenge #16 — Chessboard vs. Chamfer 3-4 & Integer Overflow!**
1. If you used "chamfer 1-1" (straight step $= 1$, diagonal step $= 1$—which is just **Chebyshev distance**!), what would the relative error be along a $45^\circ$ diagonal? Compare that with chamfer 3-4's $-5.7\%$!
2. Look at `src/trace.rs`: why does `chamfer_edt` initialize foreground pixels to `const INF: u32 = u32::MAX / 4;` instead of `u32::MAX`?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. Along a $45^\circ$ diagonal of offset $(k, k)$, the true Euclidean distance is $k\sqrt{2} \approx 1.4142\,k$, while chamfer 1-1 (Chebyshev) counts just $k$ diagonal steps! Its ratio is $1 / \sqrt{2} \approx 0.7071$, a huge **$-29.3\%$ underestimate**—more than $5\times$ worse than chamfer 3-4's $-5.7\%$!
2. Inside the forward/backward loops, the code writes `get(&d, x - 1, y - 1) + 4`. If an unvisited neighbour still held `u32::MAX`, adding `+ 4` would **overflow** a 32-bit unsigned integer (panicking in debug builds or wrapping around to `3` in release builds, corrupting the entire distance map!). Using `u32::MAX / 4` ($\approx 1.07\times 10^9$) leaves plenty of headroom for `+ 3` and `+ 4` while still being far larger than any image diagonal.
{% endhint %}

**Going further / potential improvements.**
- *Exact 1D separable EDT (Felzenszwalb & Huttenlocher)*: computes exact squared Euclidean distance in $O(WH)$ using two 1D lower-envelope passes, eliminating the $5.7\,\%$ bias completely if `trace.rs` ever needs exact local radii.

![Morphology on a small mask: the mask, its distance transform, an opening that removes thin text strokes, a closing that seals pinholes, and the Zhang–Suen skeleton with RDP per branch (ε = 2 px).](../assets/morphology_thinning.png)

### 14.2 Opening and closing

With a disk $B_r$ of radius $r$, **opening** $M \circ B_r = (M \ominus B_r) \oplus B_r$ keeps exactly the parts of $M$ that a disk of radius $r$ fits inside: strokes thinner than $2r$ disappear, thicker ones are unchanged. **Closing** $M \bullet B_r = (M \oplus B_r) \ominus B_r$ fills holes and gaps narrower than $2r$. With a distance transform both are two thresholds: erosion by $r$ is "distance to background $> r$", dilation by $r$ is "distance to the set $\le r$". That is how `band.rs` drops text at the road width and how `map_region.rs` joins fills at 3 % of the side.

### 14.3 Thinning to a one-pixel skeleton

Thinning peels pixels off a mask until it is one pixel wide, without changing its **topology**: no component may split or vanish, no hole may open or close.

**On the server** (`trace.rs`), the peeling is *priority-ordered*: boundary pixels are removed in order of increasing distance-transform value, and only if they are **simple points** (removing them keeps the number of 8-connected foreground components and 4-connected background components in the $3\times3$ neighbourhood unchanged) and not line ends. Because the thinnest parts go first, the skeleton ends up on the medial axis, and because only simple points go, connectivity is kept exactly.

**On the phone** (`thinMask` in `web/js/skeleton-graph.js`), the classic **Zhang–Suen** parallel algorithm (1984). Number the 8 neighbours of $p_1$ clockwise from north:

$$
\begin{bmatrix} p_9 & p_2 & p_3\\ p_8 & p_1 & p_4\\ p_7 & p_6 & p_5 \end{bmatrix}
$$

Let $B(p_1) = \sum_{k=2}^{9} p_k$ (foreground neighbours) and $A(p_1)$ the number of $0 \to 1$ transitions in the cyclic sequence $p_2, p_3, \dots, p_9, p_2$. A foreground pixel is deleted when $2 \le B(p_1) \le 6$, $A(p_1) = 1$, and

- in the first sub-iteration (south-east boundary): $p_2 p_4 p_6 = 0$ and $p_4 p_6 p_8 = 0$;
- in the second (north-west boundary): $p_2 p_4 p_8 = 0$ and $p_2 p_6 p_8 = 0$.

The sub-iterations alternate until nothing changes. $A = 1$ means the neighbours form a single run, so removing $p_1$ cannot disconnect them; $B \ge 2$ protects line ends; $B \le 6$ protects pixels inside the shape.

### Math Room: Why Zhang–Suen splits its sub-iterations

Imagine trying to peel a 2-pixel-wide noodle down to a 1-pixel string by checking every pixel **at the same time** (in parallel). Each pixel on the left edge looks right and says *"I have plenty of support on my right, I can be deleted!"* Meanwhile, each pixel on the right edge looks left and says *"I have plenty of support on my left, I can be deleted!"* If both sides delete themselves at once, **the entire road evaporates!** (See the right panel of `math_chamfer_error.png` above.)

**Variables and notation:**

| Symbol | Meaning |
| :--------------- | :------------------------------------------------- |
| $p_1$ | centre foreground pixel under test |
| $p_2, \dots, p_9$ | 8-neighbours of $p_1$ ordered clockwise from north ($p_2$) |
| $B(p_1)$ | count of foreground neighbours $\sum_{k=2}^9 p_k$ |
| $A(p_1)$ | count of $0 \to 1$ transitions around the 8-ring |

**How the two-pass split saves the road.** Zhang–Suen breaks the symmetry by taking turns:
- **Pass 1 (south-east bite)**: requires $p_2 p_4 p_6 = 0$ and $p_4 p_6 p_8 = 0$, which only lets a pixel go if its **east** ($p_4$) or **south** ($p_6$) neighbour is empty. On our 2-pixel vertical road, the right column has empty east ($p_4 = 0$), so it gets peeled off—while the left column has $p_2 = p_4 = p_6 = 1$ and stays **safe**!
- **Pass 2 (north-west bite)**: requires $p_2 p_4 p_8 = 0$ and $p_2 p_6 p_8 = 0$, peeling only from the **north-west** side. By the time Pass 2 runs, the right column is already gone, so the surviving 1-pixel spine now has north ($p_2 = 1$) and south ($p_6 = 1$) separated by empty east and west ($p_4 = p_8 = 0$). That gives **$A(p_1) = 2$** separate runs, which protects the 1-pixel spine forever!

**Worked example.** Check a 1-pixel vertical line pixel $p_1$ with $p_2 = 1$, $p_6 = 1$, and all other neighbours $0$. The cyclic ring $(p_2, p_3, p_4, p_5, p_6, p_7, p_8, p_9, p_2)$ is $(1, 0, 0, 0, 1, 0, 0, 0, 1)$, which has $B(p_1) = 2$ and **$A(p_1) = 2$** transitions ($0 \to 1$ at $p_6$ and $p_2$). Since $A \ne 1$, $p_1$ can never be deleted in either sub-iteration.

**In the codebase (Rust).** On the server, [`thin`](file:///home/alex/Documents/trailgraph/src/trace.rs#L520-L551) in `src/trace.rs` avoids parallel-pass ambiguity altogether by peeling sequentially in priority order of `chamfer_edt` using a min-heap (`BinaryHeap<Reverse<...>>`) and checking `is_simple(&nb)`:

```rust
// src/trace.rs
while let Some(Reverse((_, i))) = heap.pop() {
    let i = i as usize;
    if !mask[i] { continue; }
    let nb = ring_of(mask, w, h, (i % w) as i32, (i / w) as i32);
    if nb.iter().filter(|&&b| b).count() <= 1 {
        continue; // line end or isolated pixel: keep
    }
    if is_simple(&nb) {
        mask[i] = false;
        // push foreground neighbours onto heap...
    }
}
```

Zhang–Suen runs on the phone in `thinMask` (`web/js/skeleton-graph.js`), where a simple two-pass loop over typed arrays is fast in JavaScript.

{% hint style="warning" %}
**Pattern-Interrupt Challenge #17 — Be the Thinning Algorithm!**
1. Sketch two $3\times 3$ neighbourhoods around a centre pixel $p_1$ that both have $B(p_1) = 3$ foreground neighbours: one with $A(p_1) = 1$ (one connected clump) and one with $A(p_1) = 2$ (two disconnected clumps). Which centre pixel is safe to peel, and which one acts as a bridge?
2. Why does `thin` in `src/trace.rs` skip pixels with `count <= 1` foreground neighbours?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. Compare the two $3\times 3$ patterns (`X` = foreground, `.` = background):
   ```text
   Safe to peel (B=3, A=1):        Bridge! DO NOT peel (B=3, A=2):
     X X X  <-- 1 clump on north     X X .  <-- clump 1 (NW)
     . p .                           . p .
     . . .                           . . X  <-- clump 2 (SE)
   ```
   Deleting $p$ on the left leaves the top three `X` pixels untouched and still connected. Deleting $p$ on the right **snaps the trail in two**, disconnecting NW from SE! That is why $A(p_1) = 1$ is the golden topology rule.
2. A pixel with **1** neighbour is the **tip of a dead-end trail** (like a trailhead leading to a lookout!). If you peeled pixels with 1 neighbour, every dead-end trail would shrink inward from its tip like a burning fuse until the entire trail vanished into thin air!
{% endhint %}

**Going further / potential improvements.**
- *Guo–Hall thinning on the phone*: Guo–Hall (1989) uses a 4-connected transition count $C(p)$ instead of $A(p)$, producing cleaner 1-pixel diagonal skeletons without losing corner pixels on 2-pixel diagonals.

### 14.4 From skeleton to graph

1. **Classify** skeleton pixels by their neighbours: end points (one neighbour), path pixels (two), junction pixels (three or more, judged by neighbour components rather than raw counts).
2. **Cluster junctions**: a crossing typically forms a small cluster of 2–5 junction pixels; each cluster becomes one node at its centroid.
3. **Walk** from node to node along path pixels to get each edge's polyline (pure cycles without any junction are walked too).
4. **Prune spurs**: dead-end stubs shorter than $\max(\text{spur\_len}, 1.2\,w)$ (10 px, or 1.2 × the stroke width $w$) are artefacts of thick corners and are removed; tiny islands (under 12 px) are dropped; nodes left with degree 2 are merged away.
5. **Smooth** (window 5) and **simplify** with Ramer–Douglas–Peucker, $\varepsilon = 0.8$ px; then **extend** each dead end by half the stroke width, because a medial axis stops one radius short of the true end.

Hysteresis comes first: the tracer keeps pixels whose centerline probability (times the road-like probability) reaches 0.5, and grows from them through 8-neighbours down to 0.25 (`hi`, `lo`); components under 20 px, and components lying mostly in the text mask without being road-like, are dropped. On the phone, `vectorizePathMask` does the same with RDP $\varepsilon = 1.2$ px and spurs under $\max(8, 4w)$ px.

### 14.5 Ramer–Douglas–Peucker

{% hint style="success" %}
**History: Invented Twice in Twelve Months (1972–1973).**
In the early 1970s, computer pen plotters were physically slow—tracing a coastline with 50,000 tiny zigzags could grind a plotter for hours. In 1972, electrical engineer Urs Ramer published a neat recursive rule to keep only the corners that actually bend the line. Twelve months later, cartographers David Douglas and Thomas Peucker independently published the *exact same algorithm* for digital maps—so both names stuck together as **RDP**.
{% endhint %}

A traced edge is hundreds of pixel steps. RDP keeps only the points that matter: for a chain $\mathbf{q}_0, \dots, \mathbf{q}_n$, find the interior point farthest from the chord $\overline{\mathbf{q}_0\mathbf{q}_n}$,

$$
d_{\max} = \max_{1 \le i < n} \frac{\bigl|(y_n - y_0)\,x_i - (x_n - x_0)\,y_i + x_n y_0 - y_n x_0\bigr|}{\|\mathbf{q}_n - \mathbf{q}_0\|_2}.
$$

If $d_{\max} > \varepsilon$, split there and recurse on both halves; otherwise replace the chain by its chord. The result is within $\varepsilon$ of every original point (by induction: each kept chord is within $\varepsilon$ of the points it replaced). Worst case $O(n^2)$, typically $O(n\log n)$. With $\varepsilon = 0.8$ px a 300-pixel curved run becomes a few dozen vertices without visible change.

{% hint style="warning" %}
**Chapter 14 Workshop — Chamfer Error, Onion Thinning & RDP! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A traced bend has three points: $\mathbf{q}_0 = (0, 0)$, $\mathbf{q}_1 = (5, 1.5)$, and $\mathbf{q}_2 = (10, 0)$. Compute the perpendicular distance $d_{\max}$ of $\mathbf{q}_1$ from the chord $\overline{\mathbf{q}_0\mathbf{q}_2}$. Does the server (`ε = 0.8` px) keep or drop $\mathbf{q}_1$? What about the phone (`ε = 1.2` px) and legacy extractor (`ε = 2.5` px)?
- **Level 2 — Field Practice (Intermediate):** Sketch two $3\times 3$ pixel neighbourhoods that both have $B(p_1) = 3$ foreground neighbours: one with $A(p_1) = 1$ (safe to peel) and one with $A(p_1) = 2$ (bridge—do NOT peel!). Also explain why `thin` (`src/trace.rs`) skips any pixel with `count <= 1`.
- **Level 3 — Deep Dive (Difficult):** Along a $45^\circ$ diagonal, chamfer 3-4 underestimates Euclidean distance by $-5.7\%$ ($4/(3\sqrt{2}) = 0.9428$). Compare that with chamfer 1-1 (Chebyshev distance!) along $45^\circ$, and explain why `chamfer_edt` initializes foreground pixels to `u32::MAX / 4` instead of `u32::MAX`.
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. Chord $\overline{\mathbf{q}_0\mathbf{q}_2}$ lies along the $x$-axis, so $d_{\max} = \mathbf{1.5\text{ px}}$.
  2. Server ($1.5 > 0.8$): **KEEP**. Phone ($1.5 > 1.2$): **KEEP**. Legacy ($1.5 \le 2.5$): **DROP**.
  *Why it matters in TrailGraph:* Shrinks 300-pixel zigzags into clean polylines without rounding off real switchbacks.

- **Level 2 (Field Practice):**
  ```text
  Safe to peel (B=3, A=1):        Bridge! DO NOT peel (B=3, A=2):
    X X X  <-- 1 clump on north     X X .  <-- clump 1 (NW)
    . p .                           . p .
    . . .                           . . X  <-- clump 2 (SE)
  ```
  Pixels with `count <= 1` are **dead-end tips**; deleting them would burn every cul-de-sac inward like a lit fuse until the entire trail disappeared!
  *Why it matters in TrailGraph:* Preserves exact trail connectivity and dead-end trailheads during skeletonization.

- **Level 3 (Deep Dive):**
  1. Chamfer 1-1 (Chebyshev) along $(k, k)$ returns $k$ vs. true $k\sqrt{2}$: ratio $1/\sqrt{2} = 0.7071$, a huge **$-29.3\%$ error**—over $5\times$ worse than chamfer 3-4!
  2. Inside the raster loops, `get(&d, x - 1, y - 1) + 4` adds `4` to neighbour values. If an unvisited pixel held `u32::MAX`, adding `+ 4` would **overflow** 32-bit unsigned arithmetic (panicking in debug or wrapping to `3` in release!). `u32::MAX / 4` leaves huge safe headroom.
  *Why it matters in TrailGraph:* Fast, overflow-proof integer peeling order on every server scan.
{% endhint %}
