# 7. Beyond similarity: affine, homography and the thin-plate spline

### 7.1 A ladder of models

{% hint style="info" %}
**Core Concept: The 4-Rung Transform Ladder.**
Think of four everyday ways to place a printed map onto a table:
1. **Similarity** (2 pins): a rigid **sticker**—you can slide it, spin it, and zoom it evenly, but you cannot squish it.
2. **Affine** (3 pins): a **parallelogram**—you can now stretch sideways differently from up-and-down, and tilt it (shear), while parallel lines stay parallel.
3. **Homography** (4+ pins): a **tilted window pane**—what a camera actually sees when you photograph a flat signboard from the side. Rectangles turn into trapezoids, straight lines stay straight, and parallel trail edges meet at a vanishing horizon.
4. **Thin-plate spline** (4+ pins): a **flexible rubber sheet** pinned down with thumbtacks—it bends smoothly between pins so every single pin lands *exactly* on its target.
{% endhint %}

![The four-rung transform ladder: (1) Similarity spins, slides, and zooms evenly; (2) Affine adds shear and unequal axis stretch; (3) Homography introduces perspective convergence toward a horizon; (4) Thin-plate spline bends a rubber sheet smoothly through every thumbtack pin.](../assets/concept_transform_ladder.png)

| Pins | Model | Degrees of freedom | What it can express |
| :---- | :------------------- | :------------- | :--------------------------- |
| 2 | similarity | 4 | translate, rotate, uniform scale |
| 3 | affine | 6 | + shear and different scales per axis |
| ≥ 4 | homography (least squares) | 8 | + perspective (parallel lines meet at a horizon) |
| ≥ 4 | homography + thin-plate spline | 8 + $n$ | + smooth bending, exact at every pin |

Each rung fits more, and each costs more pins and more risk: a richer model chases tap noise (much like trying to connect three shaky coffee stains with a roller-coaster track instead of a ruler). The figure below runs the experiment: a true ground grid seen in a photo, taps with $\sigma = 6$ px, and the grid each model reconstructs.

![The trade-off. Grey: the true ground grid in the photo; colour: the grid one fit reconstructs from noisy taps. On a square-on board (top) the similarity wins (mean error 9.2 px, affine 12.5 px, homography 14.5 px): the extra freedom only fits the noise. On an oblique panorama (bottom) it loses badly (101 px, against 25.2 px affine and 19.5 px homography).](../assets/transform_tradeoffs.png)

> **The Big Picture.** More pins let the app bend the photo more, which is what a tilted panorama needs and exactly what a flat town map does *not* need. On a flat map, extra flexibility just follows your shaky taps. That is why two pins stay the default, and more pins are offered for oblique maps.

{% hint style="info" %}
**There are No Dumb Questions (Chapter 7)**

**Q: If a thin-plate spline hits EVERY pin with zero error, why shouldn't TrailGraph always use a thin-plate spline even on a flat city map?**
**A:** Because your finger taps aren't perfect! On a flat map photographed straight-on, the true map has *zero* bending. If you give a rubber sheet 12 extra degrees of freedom, it dutifully twists and ripples the city blocks just to hit every 4-pixel finger wobble—making the streets *between* your pins worse (overfitting!). Simple models beat flexible models whenever reality is simple.

**Q: Wait—what does a "horizon" mean on a flat photo of a signboard?**
**A:** Imagine tilting a flat checkerboard so far back that its parallel lines converge to a line across the sky. Mathematically, that line is where the homography's denominator $h_3(x, y) = H_{31}x + H_{32}y + H_{33} = 0$! Cross past it and the formula divides by a negative number, flipping the universe upside down behind the camera—which is why `src/rectify.rs` guards every pin against falling near the horizon!
{% endhint %}

### 7.2 Three pins: the affine map

Three non-collinear pins determine the six parameters of $\mathbf{x}' = A\mathbf{x} + \mathbf{t}$ exactly (two linear equations per pin). Collinear pins do not; `Rectification::fit` treats pins whose spread across their main axis is below 2 % of the spread along it (`MIN_PIN_SPREAD_RATIO`) as collinear and refuses (`"one line"`).

### 7.3 Four or more pins: the homography

{% hint style="success" %}
**History: Renaissance Painters & Alberti's Veil (1435).**
In 1435, the Florentine architect Leon Battista Alberti stretched a grid of threads inside a wooden frame ("Alberti's veil") so painters could trace 3D scenes onto a flat canvas in true perspective. Five centuries later, that exact projective geometry—a $3\times 3$ **homography**—is what your phone uses when you stand off to the side of a crowded ski signboard to dodge a tour group.
{% endhint %}

{% hint style="info" %}
![Leon Battista Alberti (1404–1472)](../assets/portraits/alberti.png)

**Leon Battista Alberti (1404–1472)** — *The Renaissance Polymath Who Codified Perspective.*
Architect, cryptographer, linguist, and author of *De Pictura* (1435), Alberti wrote the first mathematical recipe for perspective drawing: place a flat transparent veil between your eye and the world, and trace where each straight light ray pierces the glass. That ray-piercing geometry is literally a $3\times 3$ homography! Every time TrailGraph un-tilts an oblique signboard photo, it runs Alberti's 1435 veil in reverse.
{% endhint %}

![How homogeneous coordinates work: (Left) Every 3D point on the same pinhole light ray—like (x, y, 1) and (2x, 2y, 2)—hits the exact same pixel on the z = 1 image plane after dividing by the third coordinate. (Right) Adding that third coordinate '1' unlocks sliding (translation) and perspective inside one single 3×3 matrix multiply.](../assets/concept_homogeneous_projection.png)

A **homography** maps the plane through a projective transformation: in homogeneous coordinates $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$, $H \in \mathbb{R}^{3\times3}$ defined up to scale (8 degrees of freedom). It is exactly what a pinhole camera does to a flat ground plane. Each correspondence $(x, y) \mapsto (u, v)$ gives two linear equations in the nine entries $\mathbf{h}$ of $H$:

{% hint style="info" %}
**Symbol Decoder:**
- $\tilde{\mathbf{x}}, \tilde{\mathbf{w}}$ (**wave / tilde hat**): *homogeneous coordinates*—we tack an extra `1` onto a 2D point `(x, y)` to make `(x, y, 1)`, so sliding and perspective division fit inside a single $3\times 3$ matrix multiply.
- $\sim$ (**wave**): "equal up to an overall scale factor" (because dividing `(w_1, w_2, w_3)` by `w_3` gives the exact same 2D point even if you multiply all entries of $H$ by 10).
- $\mapsto$ (**arrow with bar**): "gets mapped/sent to" (point `(x, y)` lands at `(u, v)`).
- $\mathbb{R}^{3\times 3}$: a $3$-by-$3$ grid of ordinary real numbers.
{% endhint %}

$$
\begin{bmatrix}
-x & -y & -1 & 0 & 0 & 0 & u x & u y & u \\
0 & 0 & 0 & -x & -y & -1 & v x & v y & v
\end{bmatrix} \mathbf{h} = \mathbf{0}.
$$

Stacking $n \ge 4$ pins gives $A\mathbf{h} = 0$ with $A \in \mathbb{R}^{2n \times 9}$; the least-squares solution with $\|\mathbf{h}\| = 1$ is the right singular vector of $A$ for its smallest singular value, equivalently the eigenvector of $A^\top A$ for its smallest eigenvalue. That is the **Direct Linear Transform** (DLT).

### Math Room: Why normalize first (Hartley normalization)

First, a quick detour into **homogeneous coordinates**—one of the neatest tricks in 2D geometry. A regular 2D point $(x, y)$ can't be *translated* by a $2\times 2$ matrix, because any $2\times 2$ matrix sends $(0, 0)$ to $(0, 0)$. Adding a third coordinate `1` to make $\tilde{\mathbf{x}} = (x, y, 1)^\top$ fixes translation, *and* lets a $3\times 3$ matrix $H$ do perspective division: compute $(w_1, w_2, w_3)^\top = H \tilde{\mathbf{x}}$, then divide by $w_3$ to get $(u, v) = (w_1/w_3,\; w_2/w_3)$.

Now comes the numerical trap. In the Direct Linear Transform (DLT), we stack each pin's equations into a matrix $A$ and find the vector $\mathbf{h}$ (the 9 entries of $H$) that minimizes $\|A\mathbf{h}\|^2$ by finding the smallest eigenvector of $A^\top A$. Why does feeding raw pixel coordinates into $A^\top A$ blow up?

**Variables and notation:**

| Symbol | Meaning |
| :-------------- | :-------------------------------------------------- |
| $(x, y)$ | source coordinate on the ground plane (km, around $1$) |
| $(u, v)$ | target coordinate in the photo (pixels, around $1000$) |
| $A \in \mathbb{R}^{2n \times 9}$ | stacked DLT matrix |
| $\kappa(M)$ | **condition number**: ratio of biggest stretch to smallest stretch of matrix $M$ |
| $T,\ T'$ | $3\times 3$ shift-and-scale matrices normalizing source and target |
| $\hat H$ | homography solved on the nicely scaled points |

![Left: Hartley normalization shifts the centroid to (0, 0) and scales the cloud so its average distance is sqrt(2). Right: Newton's method inverting a curved 2D map.](../assets/math_hartley_newton.png)

**Why raw numbers break floating-point math.** Look at one row of $A$:
$$[-x,\ -y,\ -1,\ 0,\ 0,\ 0,\ u x,\ u y,\ u].$$
If $(u, v) \approx (1000, 800)$ px and $(x, y) \approx (1, 1)$ km, the entries in that single row range from $1$ up to $1000$. When we compute $A^\top A$, we multiply entries together: $(ux)^2 \approx 10^6$ sits in the same matrix as $1 \cdot 1 = 1$! Think of trying to weigh a feather while standing on a scale with an elephant: in 64-bit floating-point arithmetic, a condition number $\kappa(A^\top A) \ge 10^{10}$ means the tiny "feather" direction (the smallest eigenvector we actually want!) gets swamped by rounding noise from the elephant. Even worse, changing units from km to m changes the answer!

**Hartley's fix (1997).** Before building $A$, apply a translation and uniform scale $T$ to the source points and $T'$ to the target points so that:
1. the centroid of each point set is at the origin $(0, 0)$, and
2. the mean Euclidean distance from the origin is $\sqrt{2}$ (so a typical point is near $(\pm 1, \pm 1)$).

Solve the DLT on the normalized points to obtain $\hat H$, then undo the normalizations:
$$\tilde{\mathbf{w}}_{\text{norm}} \sim \hat H \tilde{\mathbf{x}}_{\text{norm}} \implies T'\tilde{\mathbf{w}} \sim \hat H T \tilde{\mathbf{x}} \implies H = T'^{-1} \hat H T.$$
Because every coordinate is now $O(1)$, $A^\top A$ is well-conditioned and the solution is completely invariant to translations, rotations, or unit changes in either coordinate system.

**Worked example.** Suppose four photo pins have $(u, v)$ around $(640, 480)$ with average distance $300$ px from their centroid. Then $s = \sqrt{2} / 300 \approx 0.004714$, and the normalization matrix is
$$T' = \begin{bmatrix} s & 0 & -640 s \\ 0 & s & -480 s \\ 0 & 0 & 1 \end{bmatrix}.$$
Every normalized pin now has coordinates near $[-1.5, 1.5]$, matching the normalized ground pins.

**In the codebase (Rust).** [`fit_homography`](file:///home/alex/Documents/trailgraph/src/rectify.rs#L352-L374) in `src/rectify.rs` calls `hartley_normalize` on both point sets, builds the $9\times 9$ normal matrix, extracts `smallest_eigenvector_9`, and conjugates back:

```rust
// src/rectify.rs
let (source_norm, source_pts) = hartley_normalize(source);
let (target_norm, target_pts) = hartley_normalize(target);
// ... accumulate normal_matrix from source_pts, target_pts ...
let norm_h = smallest_eigenvector_9(normal_matrix);
let target_denorm = invert_3x3(&target_norm)?;
let h = multiply_3x3(
    &multiply_3x3(&target_denorm, &norm_h),
    &source_norm,
);
```

The figure generator in `docs/assets/generate_figures.py` re-implements the exact same algorithm in NumPy (`hartley_normalization`, `fit_homography_dlt`).

{% hint style="warning" %}
**Pattern-Interrupt Challenge #8 — Homogeneous Coordinates by Hand!**
1. Why did Hartley pick $\sqrt{2}$ as the target average distance from the origin instead of $1$? (*Hint*: where does the typical corner point $(1, 1)$ sit?)
2. Show that if $H$ maps $\tilde{\mathbf{x}} = (x, y, 1)^\top$ to $\tilde{\mathbf{w}} = (w_1, w_2, w_3)^\top$, multiplying every entry of $H$ by any nonzero number $\alpha$ (say $\alpha = 7$) produces the *exact same* 2D output pixel $(u, v)$.
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. A "typical" normalized point whose $x$ and $y$ coordinates are both around $1$ sits at $(1, 1)$. By Pythagoras, its Euclidean distance from $(0, 0)$ is:
   $$\sqrt{1^2 + 1^2} = \mathbf{\sqrt{2}} \approx 1.414.$$
   Scaling the cloud so its average radius is $\sqrt{2}$ makes the typical $x$, $y$, and homogeneous `1` coordinate all live around magnitude $1$, keeping every column of the DLT matrix balanced!
2. Replace $H$ with $\alpha H$. Then the homogeneous output becomes:
   $$(\alpha H)\tilde{\mathbf{x}} = \alpha(H\tilde{\mathbf{x}}) = (\alpha w_1,\; \alpha w_2,\; \alpha w_3)^\top.$$
   Now divide the first two entries by the third entry to recover ordinary 2D coordinates:
   $$u = \frac{\alpha w_1}{\alpha w_3} = \frac{w_1}{w_3}, \qquad v = \frac{\alpha w_2}{\alpha w_3} = \frac{w_2}{w_3}.$$
   The $\alpha$ cancels top and bottom completely! That is why a $3\times 3$ homography matrix has 9 numbers but only **8 degrees of freedom**, and why we write $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$ ("equal up to scale").
{% endhint %}

**Going further / potential improvements.**
- *Direct SVD vs. normal equations*: forming $A^\top A$ squares the condition number ($\kappa(A^\top A) = \kappa(A)^2$). With Hartley normalization $\kappa(A)$ is small enough that $A^\top A$ is accurate, though a direct thin SVD of $A$ (e.g., via Jacobi SVD) avoids squaring the condition number altogether.
- *Non-linear Sampson error refinement*: DLT minimizes algebraic error $\|A\mathbf{h}\|$, not geometric pixel reprojection error $\sum \|\mathbf{w}_k - \pi(H\mathbf{x}_k)\|^2$; a few Levenberg–Marquardt steps after DLT would minimize true pixel error.

**The horizon guard.** A homography divides by its third coordinate $h_3(\mathbf{x}) = H_{31}x + H_{32}y + H_{33}$. Where $h_3 \to 0$ lies the horizon line; beyond it points come back from infinity on the other side, mirrored. Noisy pins can put the fitted horizon *between* pins. `src/rectify.rs` calls a point "behind the horizon" when its projective weight falls below `HORIZON_WEIGHT_FRACTION` = 0.2 of the smallest weight at a pin; if any pin is behind it, the homography is discarded and an affine map is used under the spline instead.

### 7.4 The thin-plate spline: exact at every pin

{% hint style="success" %}
**History: Shipbuilders' Wooden Splines & Lead "Ducks" (1700s → 1989).**
Before CAD software, 18th-century shipwrights drew smooth boat hulls by bending thin, springy strips of wood—called **splines**—around heavy lead weights shaped like little **ducks** sitting on the drafting floor. In 1989, biostatistician Fred Bookstein generalized that bent-strip physics into 2D *thin-plate splines* to compare biological shapes and skulls—and TrailGraph uses Bookstein's exact steel-plate formula to un-bend artistic mountain panoramas.
{% endhint %}

A painted ski panorama is not even a photograph: the artist bends ridges and exaggerates the slopes skiers care about. On Togakushi, a least-squares homography through the 13 lift stations (positions from OpenStreetMap) misses them by 2–64 px (RMS 32 px; leave-one-out up to 78 px), a single affine map by up to 89 px. So, after the homography, TrailGraph fits the **residuals** with a thin-plate spline:

$$
f(\mathbf{p}) = \underbrace{\mathbf{a}_0 + A\,\mathbf{p}}_{\text{affine part}} + \sum_{k=1}^{n} \mathbf{c}_k\, U\bigl(\|\mathbf{p} - \mathbf{p}_k\|\bigr), \qquad U(r) = r^2 \ln r,
$$

with the side conditions $\sum_k \mathbf{c}_k = 0$ and $\sum_k \mathbf{c}_k\,\mathbf{p}_k^\top = 0$, solved as one $(n+3)\times(n+3)$ linear system per output coordinate. The spline passes exactly through every pin and, among all interpolants, minimizes the bending energy $\iint (f_{xx}^2 + 2f_{xy}^2 + f_{yy}^2)\,dx\,dy$, the energy of a thin steel plate pinned at the control points (Bookstein 1989). Its kernel is `thin_plate_kernel` in `src/rectify.rs` ($r^2\ln r$, with $U(0) = 0$).

![The backward model of `src/rectify.rs` on a synthetic panorama (perspective plus a mountain bulge), 13 pins. A homography alone leaves pin errors of tens of pixels; homography + thin-plate spline passes through every pin and bends smoothly between them.](../assets/rectification.png)

### Math Room: Backward models and Newton's method

`Rectification` fits the map **plane $\to$ photo** (kilometres east/north $\mathbf{p}$ to photo pixels $\mathbf{x}$), which feels backwards! Why fit backwards, and how do we invert a rubber-sheet thin-plate spline when we need to go the other way?

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $\mathbf{p} \in \mathbb{R}^2$ | position on the flat ground plane (km east, north) |
| $\mathbf{x} \in \mathbb{R}^2$ | pixel coordinate in the original photo (px) |
| $f(\mathbf{p})$ | backward model: homography + thin-plate spline |
| $J_f(\mathbf{p}) \in \mathbb{R}^{2\times 2}$ | **Jacobian**: the 2D matrix of partial derivatives $\partial f / \partial \mathbf{p}$ |
| $\det J_f(\mathbf{p})$ | local area stretch factor; a negative sign means the sheet folded over! |

```text
  Rendering (backward):               Mapping vertices (forward):
  Rectified pixel p                   Photo vertex x
        |                                   |
        |  evaluate f(p) directly           |  solve f(p) = x
        v  (no holes, 1 call/px)            v  via 2D Newton's method
  Sample photo at x                   Place vertex at p in rectified map
```

**Why backward for rendering.** To draw a north-up rectified PNG, we visit every output pixel $\mathbf{p}$ on a neat grid and ask: *"which pixel of the original photo should I copy here?"* Evaluating $\mathbf{x} = f(\mathbf{p})$ gives that exact spot, so every single output pixel gets filled cleanly with **zero holes**. (If we had fitted photo $\to$ plane instead, throwing photo pixels forward onto the grid would leave ugly blank gaps wherever the photo is stretched!)

**Why 2D Newton for the forward direction.** Later, when our computer-vision code traces a trail vertex $\mathbf{x}$ in the photo, we need the ground coordinate $\mathbf{p}$ that lands at $\mathbf{x}$, i.e. we must solve $f(\mathbf{p}) = \mathbf{x}$. Because $f$ contains the nonlinear rubber-sheet term $\sum \mathbf{c}_k r^2 \ln r$, we can't solve it with algebra alone.

Remember **Newton's method** from first-year calculus for finding a root $g(p) = 0$? You approximate the curve by its tangent line and jump to where the tangent hits zero: $p_{\text{new}} = p - g(p)/g'(p)$. In 2D, the derivative $g'(p)$ becomes the $2\times 2$ **Jacobian matrix** $J_f(\mathbf{p})$ of partial derivatives, and dividing by $g'$ becomes multiplying by $J_f(\mathbf{p})^{-1}$:
$$\mathbf{p}_{m+1} = \mathbf{p}_m - \alpha\, J_f(\mathbf{p}_m)^{-1}\bigl(f(\mathbf{p}_m) - \mathbf{x}\bigr).$$
Starting from the base homography's inverse $\mathbf{p}_0$, each step replaces the curved spline with a flat tangent plane (see the right panel of `math_hartley_newton.png` above!). If a full step ($\alpha = 1$) accidentally overshoots, we halve $\alpha \to \tfrac{1}{2}, \tfrac{1}{4}, \dots$ until the pixel error shrinks. We stop as soon as the error is below $0.01$ px (`NEWTON_TOLERANCE_PX`), usually in 3–5 steps!

**Watch out for fold-overs!** What does $\det J_f(\mathbf{p})$ mean geometrically? A tiny $1\times 1$ square on the ground gets mapped to a parallelogram of area $|\det J_f|$ in the photo. If two pins are placed backwards, the rubber sheet creases and **folds over itself**, flipping the sign of $\det J_f$. Any pixel where $\det J_f$ flips sign is left transparent, and any pin causing a fold is rejected immediately.

**Worked example.** Suppose $f(p_x, p_y) = (100 p_x + 2 p_y^2,\; 100 p_y)$ and we want $f(\mathbf{p}) = (102, 100)$. Starting from the base guess $\mathbf{p}_0 = (1.02, 1.00)$ gives $f(\mathbf{p}_0) = (104, 100)$, an error of $(2, 0)$ px. The Jacobian at $\mathbf{p}_0$ is $\begin{bmatrix} 100 & 4 \\ 0 & 100 \end{bmatrix}$. One Newton step subtracts $J_f^{-1}(2, 0)^\top = (0.02, 0)^\top$, landing at $\mathbf{p}_1 = (1.00, 1.00)$, where $f(\mathbf{p}_1) = (102, 100)$ with zero error!

**In the codebase (Rust).** [`source_to_rectified`](file:///home/alex/Documents/trailgraph/src/rectify.rs#L814-L861) implements Newton with backtracking:

```rust
// src/rectify.rs
let jacobian = self.backward.jacobian(plane_point)?;
let det = jacobian[0] * jacobian[3] - jacobian[1] * jacobian[2];
if det.abs() < 1e-12 {
    return None;
}
let step = [
    (jacobian[3] * error[0] - jacobian[1] * error[1]) / det,
    (-jacobian[2] * error[0] + jacobian[0] * error[1]) / det,
];
```

{% hint style="info" %}
![Sir Isaac Newton (1643–1727)](../assets/portraits/newton.png)

**Sir Isaac Newton (1643–1727)** — *Chasing Roots Down Tangent Lines.*
While locked away at his family farm in Woolsthorpe during the Great Plague of 1665–1666, Newton co-invented calculus and devised an iterative recipe to solve polynomial equations by approximating curves with straight tangent lines. Three and a half centuries later, TrailGraph's `source_to_rectified` uses the 2D version of Newton's tangent-hopping method to invert warped mountain panoramas to within $0.01$ pixels!
{% endhint %}

{% hint style="info" %}
![Carl Gustav Jacob Jacobi (1804–1851)](../assets/portraits/jacobi.png)

**Carl Gustav Jacob Jacobi (1804–1851)** — *The Architect of Local Stretch & Fold Detection.*
A relentlessly energetic Prussian mathematician who famously urged students *"Invert, always invert!"*, Jacobi formalized the matrix of partial derivatives now called the **Jacobian** ($J_f$). Its determinant $\det J_f$ measures how much a curved map stretches or compresses a tiny square of ground—and flips sign the exact instant a warped ski panorama tries to fold over itself!
{% endhint %}

{% hint style="warning" %}
**Chapter 7 Workshop — Homographies, Newton & Fold-Over Detection! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Why did Hartley pick $\sqrt{2}$ (not $1$) as the target average radius from the origin when normalizing pixel coordinates? And why is `NEWTON_TOLERANCE_PX = 0.01` px more than accurate enough on a signboard with $\mathrm{GSD} = 2\text{ m/px}$?
- **Level 2 — Field Practice (Intermediate):** Prove that multiplying every entry of a $3\times 3$ homography matrix $H$ by any nonzero scalar $\alpha$ (say $\alpha = 7$) produces the *exact same* 2D mapped pixel $(u, v)$ after homogeneous division. Then check how a single 1D Newton step $p_1 = p_0 - g(p_0)/g'(p_0)$ solves $g(p) = p^2 - 9 = 0$ starting from $p_0 = 4$!
- **Level 3 — Deep Dive (Difficult):** Suppose a user accidentally swaps the GPS coordinates of Pin 3 and Pin 4 on an oblique ski panorama, causing the fitted thin-plate spline to crease and fold back over itself. Explain (a) what happens to the sign of $\det J_f(\mathbf{p})$ across the crease, (b) what goes wrong in `source_to_rectified`'s $2\times 2$ inverse formula when $\det J_f(\mathbf{p}) = 0$, and (c) why `src/rectify.rs` rejects both `det.abs() < 1e-12` and wrong-sign determinants at fit time!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. A "typical" normalized point with $x \approx 1$ and $y \approx 1$ sits at $(1, 1)$, whose distance from $(0, 0)$ is $\sqrt{1^2 + 1^2} = \mathbf{\sqrt{2}} \approx 1.414$. Scaling the cloud to mean radius $\sqrt{2}$ puts $x$, $y$, and the homogeneous `1` on the exact same $O(1)$ footing!
  2. At $\mathrm{GSD} = 2\text{ m/px}$, $0.01\text{ px}$ is just **$2\text{ centimetres}$** on the mountain—$300\times$ tighter than phone GPS noise!
  *Why it matters in TrailGraph:* Hartley normalization prevents $10^{10}$ condition numbers, and $0.01\text{ px}$ Newton stops cleanly in 3–5 steps.

- **Level 2 (Field Practice):**
  1. Let $H\tilde{\mathbf{x}} = (w_1, w_2, w_3)^\top$. Multiplying $H$ by $\alpha \ne 0$ gives $(\alpha H)\tilde{\mathbf{x}} = (\alpha w_1, \alpha w_2, \alpha w_3)^\top$. Dividing by the third entry cancels $\alpha$:
     $$u = \frac{\alpha w_1}{\alpha w_3} = \frac{w_1}{w_3}, \qquad v = \frac{\alpha w_2}{\alpha w_3} = \frac{w_2}{w_3}.$$
  2. For $g(p) = p^2 - 9$, $g'(p) = 2p$. Starting from $p_0 = 4$: $g(4) = 7$, $g'(4) = 8$, so $p_1 = 4 - 7/8 = \mathbf{3.125}$ (already within $0.125$ of the exact root $3$ in one step; one more step hits $3.0025$!).
  *Why it matters in TrailGraph:* Quadratic convergence lets Newton invert a curved thin-plate spline for thousands of trail vertices in milliseconds.

- **Level 3 (Deep Dive):**
  1. On an unfolded map, $\det J_f(\mathbf{p})$ keeps one consistent sign everywhere (preserving handedness). Across a crease where the sheet folds back over itself, $\det J_f(\mathbf{p})$ crosses **$0$** and **flips sign**!
  2. Inside `source_to_rectified`, the $2\times 2$ inverse step divides by `det`: at `det == 0` the tangent plane collapses onto a 1D line and the Newton step explodes to `Infinity` / `NaN`.
  3. Checking `det.abs() < 1e-12` prevents division-by-zero blowups, and rejecting wrong-sign determinants at fit time catches swapped pins immediately with an actionable message (*"pin N folds the map over"*).
  *Why it matters in TrailGraph:* Protects hikers from corrupted, inverted ski runs caused by a single mis-clicked pin.
{% endhint %}

**Going further / potential improvements.**
- *Analytic Jacobian*: computing $J_f$ analytically from $\nabla (r^2 \ln r) = (2\ln r + 1)\,\mathbf{r}$ would avoid 4 extra evaluations of $f$ per Newton step and eliminate finite-difference step-size tuning.
- *Smoothing spline (TPS with $\lambda > 0$)*: adding a regularization term $\lambda I$ to the TPS kernel matrix $K$ lets the spline smooth out minor pin-tap noise instead of fitting every pixel of jitter exactly.

**The extent.** The rectified image covers the pins' bounding box grown by 25 % of its larger side (`EXTENT_MARGIN_FRACTION`), cropped to where the photo is actually seen (a 160 × 160 probe grid), and sampled north-up at one `meters_per_pixel` so that its longer side is 1.5 × the work image's (clamped to the server's minimum and maximum). The result has an exact north-up similarity (`Rectification::transform`), so storage, overlay, export and routing never know a panorama was involved.

> **Under the Hood.** Pins arrive as `extra_anchors: [{"px": [x, y], "gps": [lat, lon]}]` next to the two classic anchors (`POST /api/maps`). `process_map_image` (`src/lib.rs`) fits `Rectification::fit`, renders the rectified PNG (transparent outside the photo), maps traced edges and POIs with `rectify_extraction` / `rectify_plan_pois`, keeps the **original** photo (`maps/{id}-original.jpg`, longest side ≤ 2560 px) and stores the model as `original_model_json`. The Map view (§9.6) and *Refresh VLM* use that original: asking a VLM to read the stretched, half-transparent rectified PNG made it invent a grid of park words on the Niseko map (§16.4). The reply's `rectification` object reports `{control_points, model, base_rms_px, meters_per_pixel, width, height}`, `model` being `affine`, `homography+spline` or `affine+spline`.
