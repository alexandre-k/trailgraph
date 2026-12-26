# 6. Conditioning: where to put your pins

Taps are not perfect. On a phone a pin lands a few pixels from where you meant it; call the error $\sigma$ per axis (3 px is realistic). How much does that move a place far from the pins?

{% hint style="info" %}
**Core Concept: Conditioning, Standard Deviation ($\sigma$), and RMS.**
Three everyday statistics words, unpacked from zero:
- **Conditioning**: how touchy a formula is to tiny input jitters. A *well-conditioned* setup (two pins far apart) barely budges if your thumb slips by 3 px; an *ill-conditioned* setup (two pins 1 cm apart) swings the far edge of the map by 30 metres!
- **Standard deviation ($\sigma$)**: the typical size of a random wobble around the bullseye. Saying "your finger tap has $\sigma = 3$ px per axis" means your tap typically misses left/right by around 3 px and up/down by around 3 px.
- **RMS (Root-Mean-Square)**: square every error (so pluses and minuses don't cancel out), take the average (*Mean*), and take the square *Root* to get back into metres or pixels.
{% endhint %}

### Math Room: The lever formula and pin conditioning

Imagine balancing a long wooden plank on two fingers placed near the middle. Even a tiny 1-millimetre wobble of your fingers makes the far ends of the plank swing wildly up and down! Placing two pins close together on a trail map does the exact same thing—and complex numbers let us calculate the exact "swing factor" in three lines of calculus.

**Variables and notation:**

| Symbol | Meaning |
| :------------------ | :---------------------------------------------- |
| $z_1,\ z_2$ | true pixel coordinates of pins 1 and 2 |
| $\delta_1,\ \delta_2 \in \mathbb{C}$ | small random tap errors on pins 1 and 2 (px) |
| $\sigma$ | per-axis standard deviation of tap error (e.g. $3$ px) |
| $t \in \mathbb{C}$ | dimensionless complex coordinate $(z - z_1)/(z_2 - z_1)$ |
| $\mathrm{GSD}$ | ground sample distance in m/px (scaled by $\lvert c\rvert$) |

```text
  Rigid lever analogy:
        z_1 (wobble d_1)     z_2 (wobble d_2)
             ^                    ^
     ========o====================o================* z (far end)
     t = 0                t = 1                    |t| >> 1
                                                   swings |t|x further!
```

**Step-by-step derivation.** Because $w(z) = c z + b$ is affine in $z$ and passes through $w(z_1) = w_1$ and $w(z_2) = w_2$, we can rewrite it as a weighted combination of the two pin GPS coordinates:
$$w(z) = (1 - t)\,w_1 + t\,w_2, \qquad t = \frac{z - z_1}{z_2 - z_1} \in \mathbb{C}.$$
Notice the geometry of $t$: $t = 0$ at pin 1, $t = 1$ at pin 2, $t = \tfrac{1}{2}$ at their midpoint, and $\operatorname{Im} t \ne 0$ whenever $z$ lies off the straight line connecting the pins.

Now suppose the user's finger misses the true pixels by small amounts $\delta_1$ and $\delta_2$ (while the GPS pins $w_1, w_2$ are exact). Perturbing $z_1$ and $z_2$ changes $t$:
$$\frac{\partial t}{\partial z_1} = \frac{-(z_2 - z_1) + (z - z_1)}{(z_2 - z_1)^2} = \frac{t - 1}{z_2 - z_1}, \qquad \frac{\partial t}{\partial z_2} = \frac{-(z - z_1)}{(z_2 - z_1)^2} = \frac{-t}{z_2 - z_1}.$$
By the chain rule, $\delta t = \frac{(t - 1)\delta_1 - t\,\delta_2}{z_2 - z_1}$. Since $w_2 - w_1 = c\,(z_2 - z_1)$, the resulting ground error $\delta w = (w_2 - w_1)\,\delta t$ simplifies cleanly:
$$\delta w = c\,\bigl[(t - 1)\,\delta_1 - t\,\delta_2\bigr].$$
Assume $\delta_1$ and $\delta_2$ are independent and isotropic with variance $\sigma^2$ in $x$ and $\sigma^2$ in $y$, so $\mathbb{E}|\delta_k|^2 = \sigma^2 + \sigma^2 = 2\sigma^2$ and $\mathbb{E}[\overline{\delta_1}\delta_2] = 0$. Taking the expected squared magnitude:
$$\mathbb{E}|\delta w|^2 = |c|^2 \cdot 2\sigma^2 \cdot \bigl(|1 - t|^2 + |t|^2\bigr).$$
Converting $|c|$ from degrees/px to metres/px ($\mathrm{GSD}$) gives the **RMS ground error**:
$$\text{RMS ground error} = \sqrt{2}\;\sigma \cdot \mathrm{GSD} \cdot \sqrt{|1 - t|^2 + |t|^2}.$$
The multiplier $M(t) = \sqrt{|1 - t|^2 + |t|^2}$ reaches its minimum $1/\sqrt{2} \approx 0.707$ at $t = \tfrac{1}{2}$ (the midpoint between the pins), equals $1$ at each pin ($t = 0$ or $t = 1$), and grows linearly with $|t|$ as you move away from the pins—just like a rigid plank resting on two noisy supports.

**Worked example.** With $\mathrm{GSD} = 0.78$ m/px and $\sigma = 3$ px, consider a point $600$ px perpendicular to the midpoint between the two pins:
- If the pins are **100 px apart**, $t = 0.5 + \frac{600}{100}i = 0.5 + 6i$. Then $|1 - t|^2 + |t|^2 = (0.25 + 36) + (0.25 + 36) = 72.5$, so $\sqrt{72.5} \approx 8.51$, giving an RMS error of $\sqrt{2}\cdot 3\cdot 0.78\cdot 8.51 \approx 28.2$ m.
- If the pins are **800 px apart**, $t = 0.5 + \frac{600}{800}i = 0.5 + 0.75i$, so $\sqrt{0.25 + 0.5625 + 0.25 + 0.5625} = 1.275$, cutting the RMS error to $4.2$ m.

**In the codebase (Rust).** The same sensitivity exists whenever [`pixel_to_gps`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L194-L220) divides by `(pixel_2 - pixel_1)`. It rejects near-coincident pins below $10^{-3}$ px:

```rust
// src/graph/types_and_helpers.rs
if (pixel_2.0 - pixel_1.0).hypot(pixel_2.1 - pixel_1.1) < 1e-3 {
    return Err("anchors must be distinct pixels".into());
}
```

{% hint style="warning" %}
**Chapter 6 Workshop — Mastering the Pin Lever! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Using the lever multiplier $M(t) = \sqrt{|1 - t|^2 + |t|^2}$, evaluate $M(t)$ at three landmarks: Pin 1 ($t = 0$), Pin 2 ($t = 1$), and their exact midpoint ($t = \tfrac{1}{2}$). Why is the midpoint *more* accurate than either pin itself?!
- **Level 2 — Field Practice (Intermediate):** Suppose $\mathrm{GSD} = 1.0\text{ m/px}$ and your tap jitter is $\sigma = 3\text{ px}$ per axis. Compute the lever multiplier $M(t)$ and the RMS ground error $\sqrt{2}\,\sigma\,\mathrm{GSD}\,M(t)$ at a lodge standing collinear with the pins, one full pin-spacing past Pin 2 ($t = 2$).
- **Level 3 — Deep Dive (Difficult):** Expand $|1 - t|^2 + |t|^2$ algebraically (for any complex number $t \in \mathbb{C}$) to prove it equals $2|t - \tfrac{1}{2}|^2 + \tfrac{1}{2}$. Explain why this proves the error contours in `anchor_conditioning.png` are **exact concentric circles** centred at the midpoint—and derive the maximum distance $|z - \bar z|$ from the midpoint where RMS error stays under $5\text{ m}$ when pins are $500\text{ px}$ apart ($\mathrm{GSD} = 0.5\text{ m/px}$, $\sigma = 3\text{ px}$).
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Pin 1 ($t = 0$): $M(0) = \sqrt{1^2 + 0^2} = \mathbf{1.000}$.
  - Pin 2 ($t = 1$): $M(1) = \sqrt{0^2 + 1^2} = \mathbf{1.000}$.
  - Midpoint ($t = \tfrac{1}{2}$): $M(\tfrac{1}{2}) = \sqrt{0.25 + 0.25} = \sqrt{0.5} = \mathbf{1/\sqrt{2} \approx 0.707}$!
  Because the midpoint *averages* two independent shaky taps, opposite wobbles partially cancel out—giving $29\%$ less error than either pin alone!
  *Why it matters in TrailGraph:* Placing your two pins on opposite edges of the trail network puts the heart of your hike right in the $0.707\times$ sweet spot.

- **Level 2 (Field Practice):**
  1. At $t = 2$: $M(2) = \sqrt{|1 - 2|^2 + |2|^2} = \sqrt{1 + 4} = \sqrt{5} \approx \mathbf{2.236}$.
  2. Multiply out RMS ground error:
     $$\sqrt{2} \times 3\text{ px} \times 1.0\text{ m/px} \times 2.236 \approx 1.4142 \times 6.708 \approx \mathbf{9.49\text{ m}}.$$
  *Why it matters in TrailGraph:* Extrapolating even one pin-spacing outside your pins more than triples the error compared to staying between them ($9.49\text{ m}$ vs. $3.00\text{ m}$ at the midpoint!).

- **Level 3 (Deep Dive):**
  1. Let $u = t - \tfrac{1}{2}$, so $t = \tfrac{1}{2} + u$ and $1 - t = \tfrac{1}{2} - u$. Using $|A \pm B|^2 = |A|^2 \pm 2\operatorname{Re}(\bar A B) + |B|^2$:
     $$|1 - t|^2 + |t|^2 = \left(\tfrac{1}{4} - \operatorname{Re}(u) + |u|^2\right) + \left(\tfrac{1}{4} + \operatorname{Re}(u) + |u|^2\right) = 2\left|t - \tfrac{1}{2}\right|^2 + \tfrac{1}{2}.$$
     Because this depends *only* on the radius $|t - \tfrac{1}{2}|$, every equal-error contour is a perfect circle around the midpoint!
  2. Solve $\sqrt{2}(3)(0.5)\sqrt{2|u|^2 + 0.5} \le 5$:
     $$\sqrt{2|u|^2 + 0.5} \le \frac{5}{2.1213} = 2.357 \implies 2|u|^2 + 0.5 \le 5.556 \implies |u| \le 1.590.$$
     Since $|u| = |z - \bar z| / 500\text{ px}$, error stays under $5\text{ m}$ anywhere within $1.590 \times 500 = \mathbf{795\text{ px}}$ of the midpoint!
  *Why it matters in TrailGraph:* Gives an exact geometric radius inside which two pins stay rock-solid.
{% endhint %}

**Going further / potential improvements.**
- *Live conditioning warning in the UI*: `web/` could compute $\mathrm{GSD} \cdot \sqrt{|1-t|^2 + |t|^2}$ at the photo corners as soon as two pins are placed, and warn the user ("Pins are close together; corner error may exceed 20 m") before they run a scan.

**Numbers.** Take the worked example's 0.78 m/px, $\sigma = 3$ px and a place 600 px to the side of the pins' midpoint.

- Pins **100 px apart**: $t = 0.5 + 6i$, factor $\sqrt{0.25 + 36 + 0.25 + 36} = 8.51$, RMS error $\sqrt{2}\cdot 3\cdot 0.78\cdot 8.51 = 28.2$ m. You could miss the trailhead.
- Pins **800 px apart**: $t = 0.5 + 0.75i$, factor $1.275$, RMS error 4.2 m.

![Spread your pins. Left: the error multiplier √(|1−t|² + |t|²) over a board for two pin placements. Right: why — a rigid lever pivoting on two noisy pins swings far at its ends.](../assets/anchor_conditioning.png)

> **The Big Picture.** Put your two pins far apart, on opposite sides of the area you care about, and on things you can identify precisely on the satellite view (a building corner, a bridge, a lift station). Two pins close together are like holding a long plank by two fingers in the middle: a tiny wobble of your fingers swings the ends wildly.
