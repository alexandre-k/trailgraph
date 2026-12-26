# 5. The similarity transform

### 5.1 The model

A **similarity** is a uniform scale, a rotation and a translation: four numbers. Two pins give four equations (two coordinates each), so two pins determine a similarity exactly. That is why TrailGraph asks for two pins and not three.

{% hint style="success" %}
**History: Caspar Wessel & How "Imaginary" Numbers Became Map Arrows (1797).**
For two hundred years, mathematicians treated $\sqrt{-1}$ like a bad joke—Descartes literally coined the word *imaginary* as an insult. Then in the 1790s, a Norwegian-Danish land surveyor named Caspar Wessel was busy mapping Denmark. He noticed that if you draw a 2D map on the complex plane, multiplying any arrow by $i$ just **turns it $90^\circ$ counter-clockwise**! That turned messy 2D map rotations and scaling into plain-old multiplication and division—and TrailGraph uses his surveyor's trick on every single scan.
{% endhint %}

{% hint style="info" %}
![Caspar Wessel (1745–1818), engraved cameo medallion (no contemporary painting survives)](../assets/portraits/wessel.png)

**Caspar Wessel (1745–1818)** — *The Surveyor Who Taught Complex Numbers to Read a Compass.*
Working for the Royal Danish Academy of Sciences, Wessel spent forty years triangulating the coastlines of Denmark and Schleswig-Holstein. In 1797 he presented a paper (*Om Direktionens analytiske Betegning*) showing that complex numbers are simply 2D map vectors whose multiplication stretches and rotates. Written in Danish, his paper sat unread for nearly a century until 1897—long after Argand and Gauss rediscovered the same idea! Today every complex division in `pixel_to_gps` pays homage to Wessel's surveying notebook.
{% endhint %}

In complex numbers a similarity is a single multiplication and addition. Write a pixel with the $y$ axis flipped and a position on the tangent plane as

$$
z = x - i\,y, \qquad w = \gamma\,\lambda + i\,\phi, \qquad \gamma = \max\!\left(10^{-4},\ \cos\bar\phi\right),\quad \bar\phi = \tfrac{1}{2}(\phi_1 + \phi_2).
$$

Then the model is

$$
\boxed{\,w = c\,z + b\,}, \qquad c = s\,e^{i\alpha} \in \mathbb{C},\quad b \in \mathbb{C},
$$

where $|c| = s$ is the scale (degrees of latitude per pixel), $\arg c = \alpha$ the rotation and $b$ the translation.

{% hint style="info" %}
**Symbol Decoder:**
- $\phi,\ \lambda$: Greek *phi* (latitude, north–south) and *lambda* (longitude, east–west) in degrees.
- $\bar\phi$ (**bar on top**): here, the *average* latitude of the two pins, $\tfrac{1}{2}(\phi_1 + \phi_2)$. (Watch out: in complex-number formulas later, a bar like $\bar z$ means the *complex conjugate*—flipping the sign of $y$!)
- $\gamma$ (Greek *gamma*): the east–west longitude squeeze factor $\cos\bar\phi$ that accounts for meridians narrowing toward the poles.
- $|c|$ and $\arg c$: for a complex number $c = s\,e^{i\alpha}$, single bars $|c|$ mean its **zoom/stretch factor** $s$, and $\arg c$ ("argument") means its **compass twist angle** $\alpha$.
- $\in \mathbb{C}$: "is a member of ($\in$) the complex numbers ($\mathbb{C}$)."
{% endhint %}

**Why the flip?** Image $y$ points down, so pixel axes $(x, y)$ form a *left-handed* frame when north is up. Multiplying by $c$ can rotate and scale but never mirror. Writing $z = x - iy$ makes the pixel frame right-handed, matching (east, north); without the flip the fit would need a reflection that a complex multiplication cannot express.

**Why $\gamma$?** One degree of latitude is about 111 km everywhere, but one degree of longitude is $111\,\mathrm{km}\cdot\cos\phi$: 90 km at Tokyo. Raw $(\lambda, \phi)$ degrees are therefore *anisotropic*, and a similarity, which scales both axes equally, would distort shapes. Multiplying longitude by $\cos\bar\phi$ makes one unit east the same length as one unit north. Then the plane is locally conformal and the similarity is metric. The clamp at $10^{-4}$ keeps the division $\lambda = \operatorname{Re}(w)/\gamma$ finite near the poles. Nobody photographs a ski map at the pole, but division by zero has a way of finding a test case.

{% hint style="info" %}
**There are No Dumb Questions (Chapter 5)**

**Q: Wait—why on earth does $i^2 = -1$ have anything to do with rotating a trail map?**
**A:** Think of $i$ as a **90° left-turn instruction**! Start facing East (`+1`). Turn left 90° once: you face North (`+i`). Turn left 90° a *second* time (`i × i = i²`): you now face West (`-1`)! That's why $i^2 = -1$ isn't mystical at all—it is literally the geometry of turning left twice to face backwards!

**Q: Why can't we just use plain `(longitude, latitude)` as `(x, y)` without that $\gamma = \cos\bar\phi$ factor?**
**A:** Because lines of longitude pinch together as you walk north toward the North Pole! At Tokyo's latitude ($35.7^\circ$ N), $1^\circ$ of longitude is only $90.4\text{ km}$ wide while $1^\circ$ of latitude is still $111\text{ km}$ tall. Without $\gamma$, your map behaves like the stretched rubber band in Chapter 4—tilted signboards would shear every $90^\circ$ street corner into a crooked diamond!

**Q: What actually happens if a user accidentally drops both pins on the exact same pixel?**
**A:** Our formula computes $c = (w_2 - w_1) / (z_2 - z_1)$, which tries to divide by $z_2 - z_1 = 0$! That's why both Rust (`pixel_to_gps`) and JavaScript (`createPixelToGpsTransform`) refuse pins closer than `1e-3` px (`"anchors must be distinct pixels"`).
{% endhint %}

### 5.2 Solving with two pins

Subtract the two equations $w_k = c\,z_k + b$:

$$
w_2 - w_1 = c\,(z_2 - z_1) \quad\Longrightarrow\quad c = \frac{w_2 - w_1}{z_2 - z_1}, \qquad b = w_1 - c\,z_1.
$$

That is the whole fit: one complex division and one multiply-add. The division requires $z_2 \ne z_1$; `pixel_to_gps` rejects pins closer than $10^{-3}$ px (`"anchors must be distinct pixels"`). In code:

```text
scale_rotate = complex_divide(world_2 - world_1, pixel_2 - pixel_1)
translation  = world_1 - complex_multiply(scale_rotate, pixel_1)
```

with `pixel_*` already flipped ($z = x - iy$) and `world_*` already scaled ($w = \gamma\lambda + i\phi$). The struct is `AffineTransform { scale_rotate: c, translation: b, longitude_scale: γ }`.

**Forward** (`apply(x, y)`): form $z = x - iy$, compute $w = cz + b$, and read

$$
\phi = \operatorname{Im} w, \qquad \lambda = \operatorname{Re} w / \gamma.
$$

**Inverse** (`inverse(lat, lon)`), closed form:

$$
z = \frac{(\gamma\lambda - \operatorname{Re} b) + i\,(\phi - \operatorname{Im} b)}{c}, \qquad x = \operatorname{Re} z,\quad y = -\operatorname{Im} z.
$$

**Ground sampling distance** (`meters_per_pixel`): $|c|$ is in degrees of latitude per pixel, so

$$
\mathrm{GSD} = |c| \cdot 111\,320\ \mathrm{m/px}.
$$

(Chapter 8 shows 111 320 m is the *equatorial* degree; at 36° N a meridian degree is 110 973 m, so this GSD reads 0.31 % high. Distances along edges use haversine, not GSD, so routing is unaffected.)

**The same thing as a matrix.** Write $c = p + i\,q$. Then $w = cz + b$ with $z = x - iy$ reads, in real coordinates $(E, N) = (\operatorname{Re} w, \operatorname{Im} w)$:

$$
\begin{bmatrix} E \\ N \end{bmatrix}
=
\begin{bmatrix} p & q \\ q & -p \end{bmatrix}
\begin{bmatrix} x \\ y \end{bmatrix}
+
\begin{bmatrix} \operatorname{Re} b \\ \operatorname{Im} b \end{bmatrix}.
$$

The matrix has determinant $-(p^2 + q^2) < 0$: it maps the left-handed pixel frame onto the right-handed ground frame, with equal scale $\sqrt{p^2+q^2} = |c|$ on both axes. In homogeneous form it is a $3\times3$ matrix with last row $(0, 0, 1)$, the special case of the homography in Chapter 7 with $H_{31} = H_{32} = 0$ and the upper-left block a scaled reflection-rotation.

### 5.3 A worked example, every digit

Two pins on a park board near Chiba:

| | pixel $(x, y)$ | GPS $(\phi, \lambda)$ |
| :----------- | :--------------------- | :-------------------------------- |
| Pin 1 | $(120, 340)$ | $(35.71737, 139.97467)$ |
| Pin 2 | $(800, 340)$ | $(35.71571, 139.98020)$ |

1. Mean latitude $\bar\phi = 35.71654°$, so $\gamma = \cos 35.71654° = 0.8119150$.
2. Flipped pixels: $z_1 = 120 - 340i$, $z_2 = 800 - 340i$, so $z_2 - z_1 = 680$ (the pins are level on the photo).
3. Plane positions: $w_1 = 113.6475395 + 35.71737i$, $w_2 = 113.6520294 + 35.71571i$, so $w_2 - w_1 = 0.0044899 - 0.0016600i$.
4. $c = (w_2 - w_1)/680 = 6.6027796\times10^{-6} - 2.4411765\times10^{-6}\,i$. Its modulus is $7.03961\times10^{-6}$ degrees per pixel, its argument $-20.29°$: the board is turned about 20° clockwise from north.
5. GSD $= 7.03961\times10^{-6}\times 111\,320 = 0.78365$ m/px. Check: the pins are 680 px apart and $|w_2 - w_1|\times 111\,320 = 532.9$ m apart, and $532.9/680 = 0.7837$. ✓
6. $b = w_1 - c\,z_1 = 113.6475772 + 35.7199079i$.
7. **Forward**, the board's centre pixel $(460, 340)$: $z = 460 - 340i$, $w = cz + b$, giving $\phi = 35.71654$, $\lambda = 139.977435$, exactly halfway between the pins, as it must be for the midpoint of a similarity.
8. **Inverse**, a tap at $(35.7165, 139.977)$: $x = 414.913$, $y = 362.728$.

Applying the transform to the pins themselves returns their GPS positions to machine precision (pinned by the Rust test `similarity_transform_is_metric_isotropic_and_exact_at_anchors` and the JS tests of `createPixelToGpsTransform`).

### Math Room: Least squares with $n$ pins (Procrustes in one line)

Imagine trying to pin a slightly stretchy rubber poster onto a wall. With **two** pins, a rigid-plus-zoom transform (a *similarity*: slide, spin, and uniform stretch) has just enough freedom to hit both pins on the nose. Drop **four** pins on a slightly warped trail map, though, and no single spin-and-stretch can hit all four at once. Instead, we imagine attaching little springs from each fitted point to its target pin and letting the poster settle where the **total spring energy** is smallest!

In linear algebra, this is called *least squares*, and in shape matching it is playfully named the **Procrustes problem** (after the Greek myth of Procrustes, who stretched or trimmed guests to fit his bed—except here we stretch the map gently to fit the Earth!).

**First, why complex numbers?** A 2D point $(x, y)$ can be written as $z = x + i y$. Why bother? Because multiplying by a single complex number $c = s(\cos\theta + i\sin\theta)$ **simultaneously stretches by $s$ and rotates by $\theta$**! No $2\times 2$ rotation matrices needed—one number $c$ does both jobs.

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $z_k = x_k - i y_k$ | $k$-th pin in flipped pixel coordinates (px) |
| $w_k = \gamma\lambda_k + i\phi_k$ | $k$-th pin on the local tangent plane (isotropic deg) |
| $c \in \mathbb{C}$ | complex scale-and-rotation factor ($\lvert c\rvert$ = scale, $\arg c$ = rotation) |
| $b \in \mathbb{C}$ | complex translation (where pixel $(0,0)$ lands) |
| $\bar z,\ \bar w$ | average (centroid) of the photo pins and GPS pins |
| $z'_k,\ w'_k$ | shifted coordinates relative to the centroid: $z_k - \bar z$ and $w_k - \bar w$ |

![Left: multiplying a 2D vector by a complex number c rotates and stretches it in one shot. Right: Procrustes maps the centroid z_bar to w_bar and minimizes the red spring residuals.](../assets/math_procrustes.png)

**Step-by-step derivation (using only basic calculus!).** We want to choose $c$ and $b$ to minimize the total squared distance ("spring energy"):
$$F(c, b) = \sum_{k=1}^{n} |c z_k + b - w_k|^2.$$
Let's first find the best shift $b$ for any fixed $c$. Write $b = b_x + i b_y$ and let $r_k = c z_k - w_k = u_k + i v_k$. Then $|b + r_k|^2 = (b_x + u_k)^2 + (b_y + v_k)^2$. Taking the ordinary partial derivatives $\partial F / \partial b_x = 0$ and $\partial F / \partial b_y = 0$:
$$2\sum_{k=1}^n (b_x + u_k) = 0 \implies b_x = -\frac{1}{n}\sum_{k=1}^n u_k, \qquad b_y = -\frac{1}{n}\sum_{k=1}^n v_k.$$
Putting $b_x$ and $b_y$ back together as $b = b_x + i b_y$ gives:
$$b = -\frac{1}{n}\sum_{k=1}^n (c z_k - w_k) = \bar w - c\,\bar z.$$
Look how intuitive that is: **the best-fit map always sends the average photo pin $\bar z$ straight to the average GPS pin $\bar w$!**

Now plug $b = \bar w - c\,\bar z$ back into $c z_k + b - w_k$. It simplifies to $c(z_k - \bar z) - (w_k - \bar w) = c z'_k - w'_k$. So we only have one variable left to pick: $c = c_x + i c_y$, minimizing
$$F(c) = \sum_{k=1}^{n} |c z'_k - w'_k|^2.$$
Using the complex identity $|A - B|^2 = |A|^2 + |B|^2 - 2\operatorname{Re}(\overline{A} B)$:
$$F(c) = |c|^2 \sum_{k=1}^n |z'_k|^2 - 2\operatorname{Re}\!\left(\overline{c}\sum_{k=1}^n z'_k \overline{w'_k}\right) + \sum_{k=1}^n |w'_k|^2.$$
Notice that $(c_x^2 + c_y^2) S - 2(c_x P_x + c_y P_y) + \text{const}$ is just an upward-opening parabola in $c_x$ and $c_y$, where $S = \sum |z'_k|^2$ and $P = \sum \overline{z'_k} w'_k$! Setting $\partial F / \partial c_x = 0$ and $\partial F / \partial c_y = 0$ gives $c_x = P_x / S$ and $c_y = P_y / S$, or in one crisp line:
$$c = \frac{\sum_{k=1}^{n} \overline{z'_k}\, w'_k}{\sum_{k=1}^{n} |z'_k|^2}.$$
No matrices, no eigenvalues, no SVD—just one complex fraction! And when $n = 2$, $z'_{1,2} = \mp \Delta z / 2$ and $w'_{1,2} = \mp \Delta w / 2$, so the $\tfrac{1}{2}\overline{\Delta z}$ cancels top and bottom, leaving $c = \Delta w / \Delta z$.

**Worked example.** Suppose three pins have centred pixel coordinates $z'_1 = -100$, $z'_2 = 100$, $z'_3 = 0 + 100i$, and centred plane coordinates $w'_1 = -200$, $w'_2 = 200$, $w'_3 = 0 + 210i$ (say, in metres for simplicity). Then $\sum |z'_k|^2 = 100^2 + 100^2 + 100^2 = 30\,000$. The numerator is $(-100)(-200) + (100)(200) + (-100i)(210i) = 20\,000 + 20\,000 + 21\,000 = 61\,000$. Thus $c = 61\,000 / 30\,000 \approx 2.033$ m/px with zero rotation, splitting the difference between the $2.0$ horizontal scale and $2.1$ vertical scale.

**In the codebase (Rust).** For two pins, [`pixel_to_gps`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L194-L220) computes $c = (w_2 - w_1)/(z_2 - z_1)$ directly via complex division:

```rust
// src/graph/types_and_helpers.rs
let scale_rotate = complex_divide(
    (world_2.0 - world_1.0, world_2.1 - world_1.1),
    (pixel_2.0 - pixel_1.0, pixel_2.1 - pixel_1.1),
);
let scaled_pixel_1 = complex_multiply(scale_rotate, pixel_1);
Ok(AffineTransform {
    scale_rotate,
    translation: (
        world_1.0 - scaled_pixel_1.0,
        world_1.1 - scaled_pixel_1.1,
    ),
    longitude_scale,
})
```

TrailGraph does not use the $n$-pin similarity: when a user places three or more pins, the photo is usually oblique or hand-drawn, so Chapter 7's affine, homography and thin-plate spline models fit better.

**And on the phone (JavaScript).** [`createPixelToGpsTransform`](file:///home/alex/Documents/trailgraph/web/js/coord-math.js#L249-L269) mirrors the Rust code line for line so standalone phone scans produce identical coordinates to machine precision:

```javascript
// web/js/coord-math.js — identical complex similarity on the phone
export function createPixelToGpsTransform(px1, gps1, px2, gps2) {
  const meanLatRad = (((gps1[0] + gps2[0]) / 2) * Math.PI) / 180;
  const longitudeScale = Math.max(Math.cos(meanLatRad), 1e-4);
  const pixel1 = [px1[0], -px1[1]];
  const pixel2 = [px2[0], -px2[1]];
  if (Math.hypot(pixel2[0] - pixel1[0], pixel2[1] - pixel1[1]) < 1e-3)
    return null;
  const world1 = [gps1[1] * longitudeScale, gps1[0]];
  const world2 = [gps2[1] * longitudeScale, gps2[0]];
  const scaleRotate = complexDivide(
    [world2[0] - world1[0], world2[1] - world1[1]],
    [pixel2[0] - pixel1[0], pixel2[1] - pixel1[1]],
  );
  const scaled1 = complexMultiply(scaleRotate, pixel1);
  return {
    scale_rotate: scaleRotate,
    translation: [world1[0] - scaled1[0], world1[1] - scaled1[1]],
    longitude_scale: longitudeScale,
  };
}
```

{% hint style="warning" %}
**Chapter 5 Workshop — Complex Similarities & Procrustes! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Two pins sit at pixels `(0, 0)` and `(100, 0)` on a flat map aligned with true north, corresponding to local plane positions $w_1 = 0$ and $w_2 = 200$ (metres east). Compute $c = (w_2 - w_1)/(z_2 - z_1)$ and the Ground Sample Distance ($\mathrm{GSD}$) in metres per pixel.
- **Level 2 — Field Practice (Intermediate):** Now rotate the signboard $90^\circ$ clockwise so Pin 1 is at `(0, 0)` ($z_1 = 0$) and Pin 2 is at `(0, 100)` ($z_2 = -100i$), while the ground positions are still $w_1 = 0$ and $w_2 = 200$ (metres east). Compute $c = (w_2 - w_1)/(z_2 - z_1)$, its zoom $|c|$, and its rotation angle $\arg c$. Then predict where pixel `(50, 50)` lands!
- **Level 3 — Deep Dive (Difficult):** Using the $n$-pin Procrustes formula $c = \frac{\sum_k \overline{z'_k}\,w'_k}{\sum_k |z'_k|^2}$, prove that rotating every photo pin $z'_k$ by any angle $\theta$ (multiplying each $z'_k$ by $e^{i\theta}$) while keeping $w'_k$ fixed multiplies $c$ by $e^{-i\theta}$, keeping every mapped ground position $c\,z'_k$ completely unchanged! Also explain how `pixel_to_gps` guards against coincident pins.
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. $z_1 = 0$, $z_2 = 100$.
  2. $c = (200 - 0)/(100 - 0) = \mathbf{2.0\text{ m/px}}$ with $0^\circ$ rotation ($\mathrm{GSD} = 2.0\text{ m/px}$).
  *Why it matters in TrailGraph:* One complex division recovers scale and compass bearing simultaneously.

- **Level 2 (Field Practice):**
  1. Compute $c$:
     $$c = \frac{200 - 0}{-100i - 0} = \frac{2}{-i} = \frac{2 \cdot i}{(-i)(i)} = \frac{2i}{+1} = \mathbf{2i}.$$
  2. Read zoom and angle: $|c| = |2i| = \mathbf{2.0\text{ m/px}}$; $\arg(2i) = \mathbf{+90^\circ}$ (rotating photo pixels $90^\circ$ counter-clockwise undoes the signboard's $90^\circ$ clockwise tilt!).
  3. Map pixel `(50, 50)`: first flip $y$ to get $z = 50 - 50i$. Then:
     $$w = c\,z + 0 = (2i)(50 - 50i) = 100i - 100i^2 = \mathbf{100 + 100i}$$
     ($100\text{ m}$ east, $100\text{ m}$ north!).
  *Why it matters in TrailGraph:* Even a sideways signboard becomes perfectly north-up with zero trigonometric `if/else` quadrant bugs.

- **Level 3 (Deep Dive):**
  1. Replace each $z'_k$ by $z^{\text{new}}_k = e^{i\theta} z'_k$. Its conjugate is $\overline{e^{i\theta} z'_k} = e^{-i\theta}\overline{z'_k}$, and its squared length is $|e^{i\theta} z'_k|^2 = |z'_k|^2$ (rotation preserves length!).
  2. Substitute into the Procrustes fraction:
     $$c_{\text{new}} = \frac{\sum_k (e^{-i\theta}\overline{z'_k})\,w'_k}{\sum_k |z'_k|^2} = e^{-i\theta} c.$$
  3. Check the mapped spot: $c_{\text{new}}\,z^{\text{new}}_k = (e^{-i\theta} c)(e^{i\theta} z'_k) = c\,z'_k$!
  4. If all pins share the exact same pixel, $\sum |z'_k|^2 = 0$ (`0 / 0 = NaN`). For $n = 2$, `pixel_to_gps` guards with `(pixel_2.0 - pixel_1.0).hypot(pixel_2.1 - pixel_1.1) < 1e-3`, returning an explicit error instead of dividing by zero.
  *Why it matters in TrailGraph:* Rotational invariance guarantees that how you hold your phone camera never changes the least-squares fit.
{% endhint %}

**Going further / potential improvements.**
- *Weighted Procrustes*: if some pins are known more accurately (e.g., sharp building corners vs. vague trailheads), weighting each term by $1/\sigma_k^2$ replaces $\bar z, \bar w$ with weighted means and multiplies each term in the numerator and denominator by $1/\sigma_k^2$.
- *Huber or RANSAC similarity*: if a user accidentally mis-clicks one of $n \ge 4$ pins, ordinary least squares pulls the entire map toward the outlier; iteratively reweighted least squares (IRLS) would down-weight it automatically.

> **Under the Hood.** Rust and JavaScript implement the same arithmetic and are tested against the same anchors: `pixel_to_gps` (`src/graph/types_and_helpers.rs`) on the server, `createPixelToGpsTransform` (`web/js/coord-math.js`) on the phone. Both clamp $\gamma$ at $10^{-4}$. The stored map carries the transform as `transform_json` on its `:MapRecord`, so every later reader (overlay, export, routing, the Map view) uses exactly the numbers the scan used.

### 5.4 What the similarity cannot do

- **Perspective.** A photo taken at an angle foreshortens the far side. A similarity scales uniformly, so a strongly oblique photo is wrong at its edges. Use more pins (Chapter 7) or photograph the board square-on.
- **Hand-drawn artwork.** Brochures exaggerate the paths near the entrance and squeeze the far car park. No transform fixes the artist; the error grows with distance from the pins (Chapter 6 says how fast).
- **The curved Earth.** The tangent plane is flat. For boards covering a few kilometres the error is metres at most, and Chapter 8 measures it exactly.
