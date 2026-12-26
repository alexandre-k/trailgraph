# 13. Ridges: the Hessian at six scales

For thin lines, and for maps none of the band extractors claims, the general detector is a multi-scale **ridge** detector (`src/classical.rs`, `compute`).

### 13.1 The Hessian and its eigenvalues

{% hint style="info" %}
**Core Concept: The Hessian Matrix & Eigenvalues (Speed-Bump Curvature).**
Imagine walking blindfolded over a brightness landscape where white trails are raised speed bumps. At any spot, the **Hessian matrix** $\mathbf{H}_\sigma$ collects all the second derivatives (how sharply the ground bends). Its two **eigenvalues** ($\lambda_1, \lambda_2$) simply tell you the steepest curvature and the flattest curvature:
- On a **trail** (a speed bump): stepping *across* the trail drops off sharply (huge $|\lambda_1|$), while walking *along* the top is flat ($\lambda_2 \approx 0$).
- On a **dot/badge** (a round hill): it drops off equally in every direction ($|\lambda_1| \approx |\lambda_2|$).
- On **flat snow**: both are near zero.
{% endhint %}

![Hessian curvature as a bump map: (Left) A trail ridge curves steeply across (huge |λ₁|) and stays flat along (λ₂ ≈ 0). (Middle) A round badge curves equally in every direction (|λ₁| ≈ |λ₂|), so the line-ness factor suppresses it. (Right) Flat snow has zero curvature everywhere.](../assets/concept_hessian_speedbump.png)

{% hint style="info" %}
![Otto Hesse (1811–1874)](../assets/portraits/hesse.png)

**Ludwig Otto Hesse (1811–1874)** — *The Man Who Mapped How Surfaces Bend.*
A student of Carl Jacobi in Königsberg and later professor in Heidelberg and Munich, Hesse introduced the $2\times 2$ (and $n\times n$) matrix of second partial derivatives now known as the **Hessian**. While 19th-century geometers used it to classify inflection points on algebraic curves, computer vision engineers realized Hesse's matrix is the ultimate ridge-and-vessel detector—telling a ski trail apart from a round trail badge at a glance.
{% endhint %}

Blur a channel $I$ at scale $\sigma$ and take second derivatives by central differences. At each pixel the **Hessian**

$$
\mathbf{H}_\sigma = \begin{bmatrix} I_{xx} & I_{xy}\\ I_{xy} & I_{yy} \end{bmatrix}, \qquad
\lambda_{1,2} = \frac{I_{xx} + I_{yy}}{2} \pm \sqrt{\left(\frac{I_{xx} - I_{yy}}{2}\right)^2 + I_{xy}^2},
$$

describes the local curvature: ordered so that $|\lambda_1| \ge |\lambda_2|$, the eigenvector $\mathbf{v}_1 = (\cos\theta, \sin\theta)$ of $\lambda_1$ points **across** the line (strong curvature) and the other along it (flat). A line has $|\lambda_1| \gg |\lambda_2|$; a blob has $|\lambda_1| \approx |\lambda_2|$; flat paper has both near 0.

The ridge strength of one channel at one scale is

$$
s_\sigma = \sigma^2\,|\lambda_1|\cdot\max\!\left(0,\ 1 - \frac{|\lambda_2|}{|\lambda_1|}\right).
$$

The $\sigma^2$ factor is **scale normalization** (Lindeberg): second derivatives of a blurred image shrink like $\sigma^{-2}$, so without it wide bands would always lose to thin lines. The last factor is a *line-ness* weight that suppresses blobs (badges, icons, dots). Taking $|\lambda_1|$ responds to both polarities: dark ink on light paper and light trails on dark fills. The three Lab channels are combined by root-sum-of-squares, $s = \sqrt{s_{L^*}^2 + s_{a^*}^2 + s_{b^*}^2}$, so a colour edge counts even with no lightness edge; the strongest channel sets $\theta$. Finally the strength is maximized over the six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ px.

![A 3 px trail and a 24 px slope band, and which scale sees what: the scale-normalized response of each scale across both. The thin trail peaks at small σ, the band at large σ; the maximum over scales finds both.](../assets/ridge_scale_space.png)

### Math Room: Three box blurs make a Gaussian

Blurring an image with a true Gaussian bell curve at $\sigma = 12$ px means taking a weighted average over a $73\times 73$ window at every pixel—thousands of multiplications per pixel! Instead, TrailGraph blurs by running a simple flat **box average** (add up $2r+1$ neighbours and divide by $2r+1$) just **three times** in a row. How does a flat brick turn into a smooth bell curve, and how do we pick the box radius $r$?

**Variables and notation:**

| Symbol | Meaning |
| :--------------- | :------------------------------------------------- |
| $r \in \mathbb{Z}_{\ge 1}$ | box-filter half-width (full window width $k = 2r + 1$ px) |
| $\sigma$ | target Gaussian standard deviation (px) |
| $\mathrm{Var}_{\text{box}}$ | variance of one uniform box step |
| $W, H$ | image width and height (px) |

![Left: 1 box pass is a flat brick, 2 passes make a tent, and 3 passes already hug the Gaussian bell curve. Right: the scale-normalized ridge response 2u*phi(u) peaks right at u = a/sigma = 1.](../assets/math_box_to_gauss.png)

**Step-by-step derivation.** Think of a 1D box blur as rolling a fair $(2r+1)$-sided die whose faces are numbered $\{-r, \dots, 0, \dots, +r\}$. The average of three blurs is like **rolling that die three times and adding the results**! By the Central Limit Theorem (the same reason rolling 3 six-sided dice gives a bell-shaped histogram instead of a flat line), 3 box passes already look remarkably like a Gaussian.

What is the variance of one roll of our die? Since every offset $j \in \{-r, \dots, r\}$ has probability $\frac{1}{2r+1}$ and mean $0$, we just sum $j^2$ using the classic sum-of-squares formula $\sum_{j=1}^r j^2 = \frac{r(r+1)(2r+1)}{6}$:
$$\mathrm{Var}_{\text{box}} = \frac{1}{2r + 1} \sum_{j=-r}^{r} j^2 = \frac{2}{2r + 1} \cdot \frac{r(r+1)(2r+1)}{6} = \frac{r(r+1)}{3}.$$
When you add three independent random steps, **variances add**:
$$\mathrm{Var}_{3\text{ boxes}} = 3 \cdot \frac{r(r+1)}{3} = r(r+1).$$
To match a Gaussian of variance $\sigma^2$, set $r(r + 1) = \sigma^2$, i.e. $r^2 + r - \sigma^2 = 0$. The quadratic formula gives:
$$r = \frac{\sqrt{1 + 4\sigma^2} - 1}{2},$$
rounded to the nearest integer $\ge 1$. Best of all, a box blur uses a **sliding sum** (add the new pixel entering on the right, subtract the old pixel leaving on the left), so it costs only 2 additions per pixel whether $r = 1$ or $r = 100$!

**Worked example.** For the largest scale $\sigma = 12.0$ px:
$$r = \frac{\sqrt{1 + 4(144)} - 1}{2} = \frac{\sqrt{577} - 1}{2} \approx \frac{24.02 - 1}{2} = 11.51 \xrightarrow{\text{round}} 12\text{ px}.$$
The actual variance of three $r = 12$ box passes is $12 \times 13 = 156$, giving an effective $\sigma_{\text{eff}} = \sqrt{156} \approx 12.49$ px.

**In the codebase (Rust).** [`gauss`](file:///home/alex/Documents/trailgraph/src/classical.rs#L194-L201) in `src/classical.rs` computes `r` and applies [`box_blur`](file:///home/alex/Documents/trailgraph/src/classical.rs#L169-L191) three times:

```rust
// src/classical.rs
fn gauss(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    let r = (((1.0 + 4.0 * sigma * sigma).sqrt() - 1.0) * 0.5)
        .round()
        .max(1.0) as usize;
    for _ in 0..3 {
        box_blur(buf, w, h, r);
    }
}
```

{% hint style="info" %}
![Carl Friedrich Gauss (1777–1855)](../assets/portraits/gauss.png)

**Carl Friedrich Gauss (1777–1855)** — *The Prince of Mathematicians (and Reluctant Land Surveyor!).*
From the Gaussian bell curve to least-squares fitting and the geometry of curved surfaces, Gauss's fingerprints are on almost every chapter of this book. Few people know he spent a decade outdoors in the 1820s personally lugging surveying instruments across the Kingdom of Hanover—inventing the *heliotrope* mirror to bounce sunlight across mountain peaks so he could triangulate maps! TrailGraph's 3-box Gaussian pyramid is a fast digital descendant of Gauss's bell curve.
{% endhint %}

{% hint style="warning" %}
**Pattern-Interrupt Challenge #14 — Build TrailGraph's Six-Scale Blur Pyramid!**
Using $r = \operatorname{round}\!\left(\frac{\sqrt{1 + 4\sigma^2} - 1}{2}\right)$ (clamped to $\ge 1$) and effective standard deviation $\sigma_{\text{eff}} = \sqrt{r(r+1)}$:
1. Compute the integer box radius $r$ and $\sigma_{\text{eff}}$ for $\sigma = 1.2$, $\sigma = 5.0$, and $\sigma = 12.0$ px.
2. Why does `gauss` in `src/classical.rs` clamp `r` with `.max(1.0)`? What would happen if `r` rounded down to `0`?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. Plug each $\sigma$ into $r_{\text{raw}} = \frac{\sqrt{1 + 4\sigma^2} - 1}{2}$:
   - $\sigma = 1.2$: $\frac{\sqrt{1 + 5.76} - 1}{2} = \frac{2.60 - 1}{2} = 0.80 \xrightarrow{\text{round}} \mathbf{r = 1}$, giving $\sigma_{\text{eff}} = \sqrt{1 \times 2} = \mathbf{1.414}$ px.
   - $\sigma = 5.0$: $\frac{\sqrt{1 + 100} - 1}{2} = \frac{10.05 - 1}{2} = 4.525 \xrightarrow{\text{round}} \mathbf{r = 5}$, giving $\sigma_{\text{eff}} = \sqrt{5 \times 6} = \mathbf{5.477}$ px.
   - $\sigma = 12.0$: $\frac{\sqrt{1 + 576} - 1}{2} = \frac{24.02 - 1}{2} = 11.51 \xrightarrow{\text{round}} \mathbf{r = 12}$, giving $\sigma_{\text{eff}} = \sqrt{12 \times 13} = \mathbf{12.49}$ px.
2. A box filter of radius `r = 0` has window width $2(0) + 1 = 1$ pixel—it averages each pixel only with *itself* (doing literally zero blurring!), so `box_blur` immediately returns early on `if r == 0`. Clamping to `.max(1.0)` guarantees the image is always smoothed before taking noisy second derivatives.
{% endhint %}

**Going further / potential improvements.**
- *Exact-variance fractional box blur (Kovesi)*: when $\sigma = 1.2$, $r = 1$ gives $\sigma_{\text{eff}} = \sqrt{2} = 1.414$, an $18\,\%$ mismatch; mixing passes of radius $r_{\text{lo}}$ and $r_{\text{hi}}$ (e.g. two passes of $1$ and one of $0$, or a $1$-D `[a, 1-2a, a]` kernel) matches arbitrary fractional $\sigma$ exactly.

### Math Room: Why the scale-normalized peak finds the width

Suppose we blur a trail of half-width $a$ (total width $2a$) at six different blur sizes $\sigma$. If we just measure how sharply the blurred trail curves at its centre ($|I''(0)|$), skinny blurs always win because heavy blurring flattens everything out! Multiplying by $\sigma^2$ fixes that—and even better, it makes the response peak right when **$\sigma = a$**!

**Variables and notation:**

| Symbol | Meaning |
| :------------- | :--------------------------------------------------- |
| $a$ | half-width of the trail stroke (full width $= 2a$ px) |
| $\sigma$ | Gaussian blur scale (px) |
| $\varphi(u),\ \Phi(u)$ | standard normal bell curve $\frac{1}{\sqrt{2\pi}}e^{-u^2/2}$ and its area $\int_{-\infty}^u \varphi(t)\,dt$ |
| $I(x)$ | cross-section profile of the trail after blurring by $\sigma$ |
| $s_\sigma(0)$ | scale-normalized ridge strength $\sigma^2 |I''(0)|$ at the centre |

**Step-by-step derivation.** Imagine walking across a bright trail of width $2a$ (from $-a$ to $+a$) after blurring it with a Gaussian of width $\sigma$. By the Fundamental Theorem of Calculus, integrating the Gaussian bell curve from $-a$ to $+a$ gives the difference of two normal CDFs:
$$I(x) = \Phi\!\left(\frac{x + a}{\sigma}\right) - \Phi\!\left(\frac{x - a}{\sigma}\right).$$
Using $\Phi'(u) = \varphi(u)$ and $\varphi'(u) = -u\,\varphi(u)$, differentiate twice by the chain rule:
$$I'(x) = \frac{1}{\sigma}\varphi\!\left(\frac{x + a}{\sigma}\right) - \frac{1}{\sigma}\varphi\!\left(\frac{x - a}{\sigma}\right),$$
$$I''(x) = -\frac{x + a}{\sigma^3}\varphi\!\left(\frac{x + a}{\sigma}\right) + \frac{x - a}{\sigma^3}\varphi\!\left(\frac{x - a}{\sigma}\right).$$
At the centre of the trail ($x = 0$), since the bell curve is symmetric ($\varphi(-u) = \varphi(u)$), the two halves combine into:
$$I''(0) = -\frac{2a}{\sigma^3}\,\varphi\!\left(\frac{a}{\sigma}\right).$$
Now multiply by $\sigma^2$ to cancel the $\sigma^{-2}$ decay, and let $u = a/\sigma$ (the ratio of trail half-width to blur size):
$$s_\sigma(0) = \sigma^2 |I''(0)| = \frac{2a}{\sigma}\,\varphi\!\left(\frac{a}{\sigma}\right) = 2 u\,\varphi(u).$$
To find where $g(u) = 2u\,\varphi(u)$ reaches its peak, use the product rule:
$$g'(u) = 2\varphi(u) + 2u\,\varphi'(u) = 2\varphi(u) - 2u^2\varphi(u) = 2\varphi(u)(1 - u^2).$$
Setting $g'(u) = 0$ for $u > 0$ gives $u = 1$, which means **$\sigma = a$** (look at the right panel of `math_box_to_gauss.png` above!). That is why our six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ px act like a set of six tuned stethoscopes, each lighting up loudest on trails whose half-width matches its $\sigma$!

**Worked example.** A $10$ px wide trail has half-width $a = 5$ px. Evaluating $2u\,\varphi(u)$ at $\sigma = 2.0$ ($u = 2.5$), $\sigma = 5.0$ ($u = 1.0$), and $\sigma = 12.0$ ($u = 0.417$):
- At $\sigma = 2.0$: $5\,\varphi(2.5) = 5 \times 0.0175 = 0.088$.
- At $\sigma = 5.0$: $2\,\varphi(1.0) = 2 \times 0.2420 = \mathbf{0.484}$ (the peak!).
- At $\sigma = 12.0$: $0.833\,\varphi(0.417) = 0.833 \times 0.3657 = 0.305$.

**In the codebase (Rust).** [`compute`](file:///home/alex/Documents/trailgraph/src/classical.rs#L398-L412) in `src/classical.rs` computes the $2\times 2$ Hessian eigenvalues `l1, l2` and multiplies the dominant curvature by `sg * sg`:

```rust
// src/classical.rs
let m = 0.5 * (xx + yy);
let d = (0.25 * (xx - yy) * (xx - yy) + xy * xy).sqrt();
let (l1, l2) = (m + d, m - d);
let (main, other) = if l1.abs() >= l2.abs() {
    (l1, l2)
} else {
    (l2, l1)
};
let line = (1.0 - other.abs() / main.abs().max(1e-6)).max(0.0);
let s = sg * sg * main.abs() * line;
```

{% hint style="info" %}
**There are No Dumb Questions (Chapter 13)**

**Q: Wait—why on earth do we BLUR the photo before looking for trails?! Doesn't blurring ruin sharp details?**
**A:** Great question! Two reasons: (1) Real photos have pixel-level camera static; taking second derivatives of unblurred static explodes into confetti. (2) A wide 20-pixel green highway looks *completely flat* at its centre if you only look 1 pixel left and right! Blurring at scale $\sigma = 10$ px turns that wide flat ribbon into a single smooth hill whose curvature peaks right down the dead centre of the highway!
{% endhint %}

{% hint style="warning" %}
**Chapter 13 Workshop — Box Pyramids, Peaks & Blob Killing! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Using $r = \operatorname{round}\!\left(\frac{\sqrt{1 + 4\sigma^2} - 1}{2}\right)$ (clamped to $\ge 1$) and $\sigma_{\text{eff}} = \sqrt{r(r+1)}$, compute the integer box radius $r$ and $\sigma_{\text{eff}}$ for $\sigma = 1.2$, $\sigma = 5.0$, and $\sigma = 12.0$ px. Why does `gauss` clamp `r` at `.max(1.0)`?
- **Level 2 — Field Practice (Intermediate):** At a pixel on a trail ridge, the Hessian eigenvalues are $\lambda_1 = -12.0$ and $\lambda_2 = -0.6$. At a pixel on a circular course badge, $\lambda_1 = -12.0$ and $\lambda_2 = -11.4$. Compute the line-ness factor $\max(0,\; 1 - |\lambda_2|/|\lambda_1|)$ for both! How many times stronger is the trail than the badge?
- **Level 3 — Deep Dive (Difficult):** Differentiate $g'(u) = 2\varphi(u)(1 - u^2)$ once more (using $\varphi'(u) = -u\varphi(u)$) and plug in $u = 1$ to prove $g''(1) < 0$ (confirming $\sigma = a$ is a genuine maximum!). Then check why orientation coherence (§13.3) doubles every normal angle $\theta \to 2\theta$ inside $(\cos 2\theta, \sin 2\theta)$—what happens if two adjacent ridge pixels on the exact same vertical trail report normals $0^\circ$ and $180^\circ$ *without* doubling?
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - $\sigma = 1.2$: $\frac{\sqrt{6.76}-1}{2} = 0.80 \to \mathbf{r = 1}$, $\sigma_{\text{eff}} = \sqrt{2} = \mathbf{1.414}$ px.
  - $\sigma = 5.0$: $\frac{\sqrt{101}-1}{2} = 4.525 \to \mathbf{r = 5}$, $\sigma_{\text{eff}} = \sqrt{30} = \mathbf{5.477}$ px.
  - $\sigma = 12.0$: $\frac{\sqrt{577}-1}{2} = 11.51 \to \mathbf{r = 12}$, $\sigma_{\text{eff}} = \sqrt{156} = \mathbf{12.49}$ px.
  - Clamping `.max(1.0)` avoids `r = 0` (window width $1$, zero smoothing before noisy second derivatives!).
  *Why it matters in TrailGraph:* Lets six scales cover strokes from $2$ px to $24$ px wide in $O(1)$ per pixel.

- **Level 2 (Field Practice):**
  - Trail ridge: $1 - |-0.6| / |-12.0| = 1 - 0.05 = \mathbf{0.95}$.
  - Round badge: $1 - |-11.4| / |-12.0| = 1 - 0.95 = \mathbf{0.05}$.
  - Ratio: $0.95 / 0.05 = \mathbf{19\times}$ stronger on the trail than on the badge!
  *Why it matters in TrailGraph:* Stops numbered circles and icons from spawning phantom stub trails.

- **Level 3 (Deep Dive):**
  1. Product rule: $g''(u) = 2\varphi'(u)(1 - u^2) + 2\varphi(u)(-2u) = 2\varphi(u)[-u(1-u^2) - 2u]$. At $u = 1$: $g''(1) = -4\varphi(1) \approx \mathbf{-0.968 < 0}$ (concave down $\implies$ strict peak!).
  2. Without doubling, $\theta = 0^\circ$ gives $(+1, 0)$ and $\theta = 180^\circ$ gives $(-1, 0)$—summing to **$(0, 0)$** so a perfectly straight trail cancels itself out to zero coherence! Doubling sends both $0^\circ \to 0^\circ$ and $180^\circ \to 360^\circ \equiv 0^\circ$, giving $(+1, 0) + (+1, 0) = (+2, 0)$ (coherence $= \mathbf{1.0}$!).
  *Why it matters in TrailGraph:* Makes orientation coherence invariant to the arbitrary $\pm$ sign of an eigenvector.
{% endhint %}

**Going further / potential improvements.**
- *$\gamma$-normalized derivatives ($\sigma^{2\gamma}$)*: Lindeberg showed that for ridges vs. edges, choosing $\gamma = 3/4$ ($\sigma^{1.5}|I''|$) rather than $\gamma = 1$ ($\sigma^2|I''|$) avoids favouring overly wide blurs on noisy ramps; testing $\gamma \in [0.75, 1.0]$ on textured ski maps could sharpen thin dashed trails.

### 13.2 CFAR normalization and non-maximum suppression

{% hint style="success" %}
**History: Cold War Radar Operators & CFAR.**
During the Cold War, radar operators staring at green CRT screens had a constant headache: a storm cloud or choppy ocean waves raised the background static so high that either real planes vanished or the screen lit up with false alarms. Radar engineers invented **Constant False-Alarm Rate (CFAR)** detection: instead of comparing a blip to one fixed volume knob, divide every blip by the *average noise in its own neighbourhood*. TrailGraph borrows that exact Cold War radar trick to spot faint trails hiding under dappled pine-tree shadows.
{% endhint %}

A global threshold fails when half the photo is in shadow. Borrowing the radar idea of a **constant false-alarm rate** (CFAR), the strength is divided by its own local level:

$$
R_{\mathrm{rel}}(x, y) = \frac{s(x, y)}{\mu_s(x, y) + \text{abs\_floor}}, \qquad \text{abs\_floor} = 2.0,
$$

where $\mu_s$ is a box mean of $s$ over a radius of 1/30 of the longer side (`local_radius_frac`). The floor keeps flat regions, where $\mu_s \approx 0$ ($\approx$ means "approximately equal to"), from turning noise into ridges.

**Non-maximum suppression** then keeps only the crest: a pixel survives if its raw strength is at least that of its two neighbours across the line, the neighbours one step along $\pm(\operatorname{round}\cos\theta, \operatorname{round}\sin\theta)$; the stored value is the relative strength. The strong threshold is $R_{\mathrm{rel}} \ge 1.6$ (`rel_strong`), the weak (linking) threshold 0.75 of it (`weak_ratio`).

### 13.3 Forest texture and the orientation coherence

Painted forests are a field of short ridges in every direction, whereas trails are long and consistently oriented. With $\theta_q$ the ridge normal at pixel $q$ and $w_q$ its strength, the **coherence** of a neighbourhood is

$$
\mathrm{coh} = \frac{\left\| \sum_q w_q\,(\cos 2\theta_q,\ \sin 2\theta_q) \right\|}{\sum_q w_q} \in [0, 1].
$$

The angle is *doubled* because a line's normal is defined only up to sign: $\theta$ and $\theta + \pi$ describe the same line and must reinforce, not cancel (that is the structure tensor in disguise). `compute` can mask regions with ridge density above 0.13, coherence below 0.58 and a thickness of at least 2.8 % of the side as "tree" (`tree_density`, `tree_coherence`, `tree_min_dim`), but **this mask is off by default** (`enable_tree_mask: false`) and is never applied to ski maps, where the colour classes of §12.3 replace ridge evidence altogether. (An earlier ski-specific detector with its own thresholds is described in the History chapter.)
