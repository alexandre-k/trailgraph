# 10. Colour that matches the eye

### 10.1 From sRGB to CIE Lab

{% hint style="info" %}
**Core Concept: CIE $L^*a^*b^*$ Colour Space.**
Cameras record Red, Green, and Blue (RGB) light, which mixes brightness and colour together—so a cloud's shadow over white snow makes all three RGB numbers plummet at once. **CIE $L^*a^*b^*$** splits every colour into three eye-friendly knobs:
- $L^*$ (**lightness**): how bright it is, from $0$ (pitch black) to $100$ (bright snow).
- $a^*$: how **green** (negative) vs. **red** (positive) it is.
- $b^*$: how **blue** (negative) vs. **yellow** (positive) it is.
Shadows change $L^*$, leaving $a^*$ and $b^*$ almost untouched!
{% endhint %}

![Why TrailGraph switches from RGB to CIE Lab: (Left) Under a cloud shadow, a green ski run's RGB numbers drop together so far that it ends up closer in RGB to grey rock (84) than to sunlit green (115)! (Right) In CIE Lab, shadow only drops lightness L* while keeping (a*, b*) in the exact same green cluster, miles away from neutral rock and snow near (0, 0).](../assets/concept_lab_vs_rgb.png)

A camera's sRGB triple $(R, G, B) \in \{0,\dots,255\}^3$ is gamma-encoded and perceptually uneven: equal RGB distances do not look equally different, and a white-balance cast shifts all three numbers at once. Every colour decision in TrailGraph is made in **CIE $L^*a^*b^*$** instead (`srgb_to_lab` in `src/classical.rs`, `rgbaToLabPlanes` in `web/js/raster-ops.js`):

1. **Linearize** each channel $v = C/255$ (IEC 61966-2-1):
$$ v_{\mathrm{lin}} = \begin{cases} v/12.92, & v \le 0.04045,\\ \left(\dfrac{v + 0.055}{1.055}\right)^{2.4}, & v > 0.04045. \end{cases} $$
2. **To CIE XYZ** (D65 white):
$$ \begin{bmatrix} X\\ Y\\ Z \end{bmatrix} = \begin{bmatrix} 0.4124564 & 0.3575761 & 0.1804375\\ 0.2126729 & 0.7151522 & 0.0721750\\ 0.0193339 & 0.1191920 & 0.9503041 \end{bmatrix} \begin{bmatrix} R_{\mathrm{lin}}\\ G_{\mathrm{lin}}\\ B_{\mathrm{lin}} \end{bmatrix}, $$
normalized by the D65 white point $(X_n, Y_n, Z_n) = (0.95047,\ 1.00000,\ 1.08883)$ to $(x, y, z) = (X/X_n, Y/Y_n, Z/Z_n)$.
3. **Compress** with the piecewise cube root
$$ f(t) = \begin{cases} t^{1/3}, & t > 0.008856,\\ 7.787\,t + \tfrac{16}{116}, & t \le 0.008856, \end{cases} $$
$$ L^* = 116 f(y) - 16, \qquad a^* = 500\,\bigl(f(x) - f(y)\bigr), \qquad b^* = 200\,\bigl(f(y) - f(z)\bigr). $$

$L^* \in [0, 100]$ is lightness, $a^*$ the green–red axis, $b^*$ the blue–yellow axis. Three derived quantities are used everywhere:

- **Colour difference** (CIE76): $\Delta E_{76}(\mathbf{c}_1, \mathbf{c}_2) = \|\mathbf{c}_1 - \mathbf{c}_2\|_2$ (`lab_delta_e`).
- **Chroma** (colourfulness): $C^* = \sqrt{a^{*2} + b^{*2}}$ (`lab_chroma`). Blacks, whites and greys have $C^* < 14$; paper and snow are below 5.
- **Hue angle**: $h = \operatorname{atan2}(b^*, a^*) \bmod 360°$ (`lab_hue_deg`), partitioned by `style::family_of` into red, orange, yellow, green, blue and purple.

{% hint style="info" %}
**Symbol Decoder:**
- **Single bars** $|x|$: the plain size of a single number, ignoring minus signs ($|-5| = 5$).
- **Double bars** $\|\mathbf{c}_1 - \mathbf{c}_2\|_2$: a 2D/3D **ruler** measuring the straight-line length of an arrow/vector via Pythagoras ($\sqrt{\Delta L^{*2} + \Delta a^{*2} + \Delta b^{*2}}$). The little subscript `2` means ordinary crow-flies *Euclidean* distance (whereas $\|\mathbf{q}\|_\infty = \max(|x|, |y|)$ is the "king's move on a chessboard" distance).
- $\Delta$ (capital Greek *Delta*): "change in" or "difference between two points" ($\Delta E$ = difference in colour).
{% endhint %}

### Math Room: Why the cube root, and why $0.008856$

Turn on a dim lamp in a dark room and it feels *much* brighter; turn on a second identical lamp and it barely feels twice as bright. Our eyes compress brightness like a **cube root** ($t^{1/3}$), which is why CIE Lab uses $t^{1/3}$ to measure lightness $L^*$.

There is just one catch from first-year calculus: what is the derivative of $f(t) = t^{1/3}$? It is $f'(t) = \tfrac{1}{3}t^{-2/3}$, which **shoots off to $+\infty$ as $t \to 0$**! On a real camera sensor, dark shadows always have tiny random noise ($t \approx 0.001 \pm 0.0005$). Multiplying that tiny noise by a nearly vertical slope would blow it up into giant blotches of fake lightness! So near zero, the CIE committee snipped off the vertical tip of $t^{1/3}$ and glued on a gentle straight-line ramp instead.

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $t \in [0, 1]$ | normalized light intensity ($X/X_n$, $Y/Y_n$, or $Z/Z_n$) |
| $f(t)$ | Lab perceptual transfer function |
| $t_0 = (6/29)^3$ | join point ($0.00885645\dots$) between straight ramp and cube root |
| $L^*$ | perceptual lightness $116\,f(Y/Y_n) - 16 \in [0, 100]$ |

![Left: the full Lab lightness curve. Right: zooming into dark shadows shows the straight ramp 7.787t + 4/29 meeting t^(1/3) smoothly with the exact same slope at t_0 = 0.008856.](../assets/math_lab_transfer.png)

**Step-by-step derivation (a classic calculus tangent-line puzzle!).** We want a straight line $f(t) = m t + c$ that starts at $c = 4/29$ (chosen so pure black $t=0$ gives $L^* = 116(4/29) - 16 = 0$) and **kisses** the curve $t^{1/3}$ tangentially at some join point $t_0$:
1. **Same height at $t_0$**: $m t_0 + \frac{4}{29} = t_0^{1/3}$.
2. **Same slope at $t_0$**: $m = \frac{1}{3}\,t_0^{-2/3}$.

Plug the slope $m$ into the height equation:
$$\left(\frac{1}{3} t_0^{-2/3}\right) t_0 + \frac{4}{29} = t_0^{1/3} \implies \frac{1}{3} t_0^{1/3} + \frac{4}{29} = t_0^{1/3}.$$
Subtract $\tfrac{1}{3}t_0^{1/3}$ from both sides:
$$\frac{2}{3} t_0^{1/3} = \frac{4}{29} \implies t_0^{1/3} = \frac{6}{29} \implies t_0 = \left(\frac{6}{29}\right)^3 \approx \mathbf{0.008856}.$$
And the slope is $m = \frac{1}{3}\left(\frac{29}{6}\right)^2 = \frac{841}{108} \approx \mathbf{7.787}$! That is where those mysterious magic numbers `0.008856`, `7.787`, and `16.0 / 116.0` ($= 4/29$) in every colour library on Earth come from.

**Worked example.** For a very dark shadow pixel with $t = 0.004 < 0.008856$, the linear branch gives $f(0.004) = 7.787(0.004) + 4/29 \approx 0.03115 + 0.13793 = 0.16908$, so $L^* = 116(0.16908) - 16 \approx 3.61$. At the join $t_0 = 0.008856$, both branches give $f(t_0) = 6/29 \approx 0.20690$ and $L^* = 8.00$.

**In the codebase (Rust).** [`rgb_to_lab`](file:///home/alex/Documents/trailgraph/src/classical.rs#L141-L150) in `src/classical.rs` implements the exact piecewise transfer function:

```rust
// src/classical.rs
let transfer = |t: f32| {
    if t > 0.008856 {
        t.cbrt()
    } else {
        7.787 * t + 16.0 / 116.0
    }
};
let (fx, fy, fz) = (transfer(x), transfer(y), transfer(z));
[116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
```

{% hint style="warning" %}
**Pattern-Interrupt Challenge #12 — Check the Pure-Black & Pure-White Endpoints!**
1. Plug pure black ($t = 0$) and pure white ($t = 1$) into CIE Lab's formula $L^* = 116\,f(t) - 16$ using $f(t) = 7.787\,t + 16/116$ for $t \le 0.008856$ and $f(t) = t^{1/3}$ for $t > 0.008856$. Verify that they land cleanly on $L^* = 0$ and $L^* = 100$.
2. Show that the fraction `16.0 / 116.0` in `src/classical.rs` reduces to `4 / 29`—the exact intercept from our calculus derivation!
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. Check both endpoints:
   - **Pure black ($t = 0 \le 0.008856$)**: use the linear branch:
     $$f(0) = 7.787(0) + \frac{16}{116} = \frac{16}{116} \implies L^* = 116 \cdot \frac{16}{116} - 16 = 16 - 16 = \mathbf{0}.$$
   - **Pure white ($t = 1 > 0.008856$)**: use the cube-root branch:
     $$f(1) = 1^{1/3} = 1 \implies L^* = 116(1) - 16 = \mathbf{100}.$$
2. Divide numerator and denominator of $\frac{16}{116}$ by $4$:
   $$\frac{16 \div 4}{116 \div 4} = \mathbf{\frac{4}{29}} \approx 0.13793.$$
   Exact match!
{% endhint %}

**Going further / potential improvements.**
- *Perceptual uniformity ($\Delta E_{2000}$ vs. $\Delta E_{76}$)*: CIE76 Euclidean distance in Lab is fast, but saturated blues and greens are stretched differently than reds; for subtle colour-coded ski runs under yellow glare, $\Delta E_{94}$ or CIEDE2000 would weight chroma and hue differences more accurately.

### 10.2 Why Lab: shade, cast and the ski map

On a shaded slope a green run keeps its hue and chroma while its lightness drops. On a city map a grey road and cream paper differ almost only in lightness and chroma. Lab separates exactly these: brightness on one axis, colour on the other two. Several extractors therefore weigh the axes differently (§10.4, §12, and the legacy chroma-adaptive $\Delta E$ of the History chapter).

### 10.3 Ink against the local paper

{% hint style="success" %}
**History: Nobuyuki Otsu's Automatic Ink-Finder (1979).**
In 1979, Japanese engineer Nobuyuki Otsu got tired of humans having to twiddle a brightness slider by hand every time they scanned a page of text. He asked: *"if a histogram has two humps—dark ink and bright paper—where is the single cut that makes each hump as tight and well-separated as possible?"* His variance-maximizing formula needs zero magic constants and still powers document scanners and TrailGraph's ink detector today.
{% endhint %}

A photographed board is lit unevenly: glare on one side, shadow on the other. A global "paper colour" does not exist. `band.rs` estimates the **local paper colour** as a masked box mean that ignores inked pixels (window `background_radius_frac` of the longer side), and every pixel is judged by its $\Delta E$ to *its own* local paper. Ink darker than the paper and lighter near-neutral ink (white roads) are thresholded separately, each with **Otsu's method** on the $\Delta E$ histogram (the threshold that maximizes the between-class variance), clamped to $[10, 22]$ so that a nearly blank board or a nearly all-ink board cannot drive it to absurd values.

![Left: Nobuyuki Otsu's 1979 method automatically finds the cut between the paper hump and the ink hump by maximizing between-class variance. Right: Cold War CFAR radar detection adapts its threshold to local background clutter, catching faint trails hiding inside dark shadows.](../assets/concept_otsu_cfar.png)

**In the codebase (Rust).** [`otsu_threshold`](file:///home/alex/Documents/trailgraph/src/band.rs#L326-L358) in `src/band.rs` sweeps all 256 histogram bins in a single linear loop, maximizing $w_{\text{low}} \cdot w_{\text{high}} \cdot (\mu_{\text{low}} - \mu_{\text{high}})^2$:

```rust
// src/band.rs — Otsu's automatic two-hump threshold in 14 lines
for (bin, &count) in histogram.iter().enumerate() {
    lower_count += count;
    lower_moment += bin as f64 * count;
    let upper_count = total - lower_count;
    if lower_count == 0.0 || upper_count == 0.0 {
        continue;
    }
    let mean_gap = lower_moment / lower_count
        - (total_moment - lower_moment) / upper_count;
    let variance = lower_count * upper_count * mean_gap * mean_gap;
    if variance > best_variance {
        best_variance = variance;
        best_bin = bin;
    }
}
```

### 10.4 The white-road rule (the Tokyo station board)

The Monzen-nakachō station board (`maps/tokyo.jpg`) is a photo in dim light. Its roads are white, $L^* \approx 82$, $C^* \approx 2$; its building blocks are cream, $L^* \approx 78$, $C^* \approx 8$. The roads are only 4 L* lighter than the blocks, below the 6 L* that `band.rs` demanded of light ink, so almost every road was skipped (65 edges for a whole district). But the roads are clearly *less coloured*. Define **whiteness**

$$ W = L^* - k\,C^*, \qquad k = 1.5 \ (\texttt{whiteness\_chroma\_weight}). $$

Roads score $82 - 3 = 79$, blocks $78 - 12.5 = 65.5$: a contrast of 13.5 where lightness alone gave 4. A pixel counts as white-road ink when all of the following hold, with the *reference* being the local box mean (same window) over light, low-chroma pixels only ($C^* < 12$ and $L^* >$ paper $L^* - 8$, so that text, buildings and coloured fills do not pull it down):

1. its whiteness stands more than 4 above the reference whiteness (`min_whiteness_contrast`);
2. the reference is tinted, chroma $> 5.5$ (`min_white_road_reference_chroma`): cream blocks, not white paper;
3. the pixel is at least 2 less chromatic than the reference (`min_white_road_chroma_drop`);
4. the pixel itself is near-neutral, $C^* < 8$ (`max_white_road_chroma`).

Condition 2 is what keeps the rule safe: on near-neutral paper (chroma about 3.5, the Gyoda town flyers) the reference is never tinted, so plain paper next to text is never mistaken for a road. The thresholds came from measurement: the reference chroma median is 6.5 on Tokyo against 3.5–3.7 on the Gyoda and café photos.

| Map | band pixels added by the rule |
| :------------------------------------- | :--------------------------- |
| Monzen-nakachō station board | +64 622 (65 → 1 162 edges) |
| Monzen photo (second crop) | +83 208 |
| Gyoda town flyer | +631 (0.4 %) |
| Gyoda flyer, rotated photo; café photo; Hakuba | 0 |
| Park signboard | +668 |

> **Under the Hood.** `local_whiteness_contrast` in `src/band.rs` returns the per-pixel whiteness contrast and chroma drop from weighted `box_blur` means; `extract_ink_bands` ORs the rule into the light-ink mask. The phone has the same rule with the same numbers (`findWhiteRoadInk` in `web/js/path-extract.js`; each ink kind filtered at its own dominant stroke width), so a standalone scan of the board finds 38 838 band pixels instead of 7 493. `tests/town_white_roads.rs` scans the board with the VLM off and requires ≥ 600 edges, ≥ 10 000 px of roads inside the map and ≥ 10 edges in every ninth of it (actual: 1 162 edges, every ninth ≥ 17); it fails without the change. `web/js/test/white-road-ink.test.js` checks the rule on synthetic cream blocks and white paper.

{% hint style="info" %}
**There are No Dumb Questions (Chapter 10)**

**Q: Wait—if my phone's camera captures RGB and my screen displays RGB, why bother converting every pixel into CIE $L^*a^*b^*$?**
**A:** RGB describes how *LED bulbs* mix light, not how *eyes* judge colour! Under a cloud shadow, RGB drops all three numbers simultaneously so a green ski run looks mathematically closer to grey rock than to sunlit green. Converting to $L^*a^*b^*$ separates brightness ($L^*$) from colour ($a^*, b^*$), so TrailGraph can see straight through shadows and fluorescent-lamp casts!
{% endhint %}

{% hint style="warning" %}
**Chapter 10 Workshop — CIE Lab, Otsu & Tokyo White Roads! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Plug pure black ($t = 0$) and pure white ($t = 1$) into CIE Lab's transfer formula $L^* = 116\,f(t) - 16$ (linear branch $7.787t + 16/116$ below $0.008856$; cube root $t^{1/3}$ above) to verify they land on $L^* = 0$ and $L^* = 100$. Also show that `16 / 116 = 4 / 29`.
- **Level 2 — Field Practice (Intermediate):** On the Monzen-nakachō station board, the local cream block reference has $L^*_{\text{ref}} = 78, C^*_{\text{ref}} = 8.0$. Using $W = L^* - 1.5\,C^*$ and the four rules of §10.4, test **Pixel A** ($L^* = 81, C^* = 2.0$, white street) and **Pixel B** ($L^* = 80, C^* = 7.0$, sunlit cream wall). Which passes, and which fails?
- **Level 3 — Deep Dive (Difficult):** Suppose a pixel sits on *plain white paper* ($L^*_{\text{ref}} = 92, C^*_{\text{ref}} = 3.5$) next to black text, and a bright glare spot has $L^* = 97, C^* = 1.0$. Compute its whiteness contrast $W - W_{\text{ref}}$ and chroma drop $C^*_{\text{ref}} - C^*$. Why does Rule 2 (`min_white_road_reference_chroma = 5.5`) save the Gyoda town flyer from flooding white paper with fake white roads?
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - $t = 0$: $f(0) = 16/116 \implies L^* = 116(16/116) - 16 = \mathbf{0}$.
  - $t = 1$: $f(1) = 1^{1/3} = 1 \implies L^* = 116(1) - 16 = \mathbf{100}$.
  - Divide top & bottom of $16/116$ by $4$: $\mathbf{4/29}$.
  *Why it matters in TrailGraph:* Keeps lightness cleanly bounded on $[0, 100]$ with zero shadow-noise explosion near $t = 0$.

- **Level 2 (Field Practice):**
  - Reference whiteness: $W_{\text{ref}} = 78 - 1.5(8.0) = \mathbf{66.0}$; $C^*_{\text{ref}} = 8.0 > 5.5$ ✓.
  - **Pixel A**: $W_A = 81 - 3.0 = 78.0$ (contrast $+12.0 > 4$ ✓); chroma drop $8.0 - 2.0 = 6.0 \ge 2$ ✓; $C^*_A = 2.0 < 8$ ✓ $\implies$ **ACCEPTED as white road!**
  - **Pixel B**: $W_B = 80 - 10.5 = 69.5$ (contrast $+3.5 \le 4$ ✗); chroma drop $1.0 < 2$ ✗ $\implies$ **REJECTED!**
  *Why it matters in TrailGraph:* Turned the Monzen-nakachō station scan from 65 broken fragments into 1,162 clean city roads.

- **Level 3 (Deep Dive):**
  1. $W_{\text{ref}} = 92 - 1.5(3.5) = 86.75$; $W_{\text{glare}} = 97 - 1.5(1.0) = 95.5$ (contrast $+8.75 > 4$!), and chroma drop $= 3.5 - 1.0 = 2.5 \ge 2$!
  2. Glare on plain white paper would pass Rules 1, 3, and 4—**only Rule 2** ($C^*_{\text{ref}} = 3.5 \not> 5.5$) blocks it! Because plain paper isn't tinted cream, Rule 2 safely switches the white-road detector off on white-paper maps.
  *Why it matters in TrailGraph:* Gives $+64\,622$ real road pixels on Tokyo while adding $0$ false pixels on Gyoda's rotated flyer and Hakuba!
{% endhint %}
