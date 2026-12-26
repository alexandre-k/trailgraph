# 21. Accuracy circles, satellites and the arrow

### 21.1 What "±6 m" means (it depends who says it)

{% hint style="success" %}
**History: Lord Rayleigh's Random Walks & The 2D Bullseye Trap (1880).**
In the late 19th century, British physicist Lord Rayleigh studied what happens when you add up many random, overlapping sound waves—or take random steps east and north on a flat field. He discovered that the resulting distance from the centre follows a skewed curve (now called the **Rayleigh distribution**) where a "1-sigma" circle holds far fewer darts than a 1D bell curve. Two centuries later, that exact 1880 math explains why Android's "$\pm 6\text{ m}$" circle and a web browser's "$\pm 6\text{ m}$" circle actually mean two different things!
{% endhint %}

{% hint style="info" %}
![Lord Rayleigh / John William Strutt (1842–1919)](../assets/portraits/rayleigh.png)

**Lord Rayleigh — John William Strutt (1842–1919)** — *Why the Sky Is Blue and Why GPS Circles Are Sneaky.*
Winner of the 1904 Nobel Prize in Physics (for discovering argon) and author of *The Theory of Sound*, Rayleigh explained why the daytime sky is blue (*Rayleigh scattering*) and derived the radial distribution of 2D random vectors. Every time your phone draws a blue GPS uncertainty ring around your location puck, it is plotting a slice of Lord Rayleigh's 1880 probability curve.
{% endhint %}

{% hint style="info" %}
**Core Concept: Why 2D GPS Circles Hold 39%, Not 68%.**
In 1D (a number line), $68\%$ of random errors land within $\pm 1\sigma$. In 2D (throwing darts at a bullseye), you can miss *either* east–west *or* north–south, so only **$39.35\%$** of darts land inside a $1\sigma$ circle! To catch $68\%$ of darts (Android's `getAccuracy()`), the circle must grow to $1.51\sigma$; to catch $95\%$ (the W3C web standard), it grows to $2.45\sigma$.
{% endhint %}

A phone reports each fix with an **accuracy** in metres. The number is the radius of a circle around the reported position that should contain the true position with some probability. Which probability is the trap:

- The **W3C Geolocation API** says `accuracy` "should correspond to a 95 % confidence level" (W3C Geolocation; MDN, `GeolocationCoordinates.accuracy`).
- **Android** documents `Location.getAccuracy()` as the radius of **68 %** confidence. An Android WebView, and therefore TrailGraph in the app, passes Android's number through.

So the same "±6 m" is a 68 % circle on Android and, by the spec, a 95 % circle elsewhere. `web/js/gps-signal.js` treats the value as Android's 68 % radius (`GPS_SIGNAL_THRESHOLDS`: *Strong* ≤ 10 m, *Moderate* ≤ 30 m, *Weak* beyond; a fix older than 15 s is *stale*).

### Math Room: From $\sigma$ to circles — the Rayleigh distribution

Every statistics class teaches the "68–95–99.7 rule": $68\,\%$ of a 1D bell curve lands within $\pm 1\sigma$. So why does a "$1\sigma$ circle" around your GPS dot hold only **$39.35\,\%$** of fixes—and why is Android's $68\,\%$ accuracy radius $1.5096\,\sigma$ while W3C's $95\,\%$ radius is $2.4477\,\sigma$? Because throwing darts at a 2D board is *not* the same as throwing them on a 1D line!

**Variables and notation:**

| Symbol | Meaning |
| :------------------- | :--------------------------------------------- |
| $e,\ n \sim \mathcal{N}(0, \sigma^2)$ | independent east and north horizontal position errors (m) |
| $\sigma$ | per-axis standard deviation (m) |
| $r = \sqrt{e^2 + n^2}$ | radial distance from the true position (m) |
| $\rho_p$ | circle radius containing probability $p \in (0, 1)$ |

**Step-by-step derivation (polar coordinates + $u$-substitution!).** Model your GPS error as two independent 1D bell curves: $e$ (east–west) and $n$ (north–south), each with standard deviation $\sigma$. Multiplying their two bell-curve densities gives the 2D dartboard density:
$$f(e, n) = \frac{1}{\sqrt{2\pi}\sigma} e^{-e^2/(2\sigma^2)} \cdot \frac{1}{\sqrt{2\pi}\sigma} e^{-n^2/(2\sigma^2)} = \frac{1}{2\pi\sigma^2} e^{-(e^2 + n^2)/(2\sigma^2)}.$$
To find the chance of landing inside a circle of radius $\rho$, switch from $(e, n)$ to polar coordinates $(r, \theta)$ where $e^2 + n^2 = r^2$ and the tiny area patch $de\,dn$ becomes $r\,dr\,d\theta$ (remember that extra factor of $r$—outer rings have more area than the bullseye!):
$$P(r \le \rho) = \int_0^{2\pi} \int_0^{\rho} \frac{1}{2\pi\sigma^2} e^{-r^2/(2\sigma^2)} r\,dr\,d\theta = \int_0^{\rho} \frac{r}{\sigma^2} e^{-r^2/(2\sigma^2)}\,dr.$$
That extra $r$ from polar coordinates is a gift—it makes **$u$-substitution** effortless! Set $u = \frac{r^2}{2\sigma^2}$, so $du = \frac{r}{\sigma^2}\,dr$:
$$P(r \le \rho) = \int_0^{\rho^2/(2\sigma^2)} e^{-u}\,du = 1 - e^{-\rho^2/(2\sigma^2)}.$$
This is the **Rayleigh distribution** (plotted against the 1D Normal curve in the right panel of `math_clamp_rayleigh.png` above!). Now solve $1 - e^{-\rho_p^2/(2\sigma^2)} = p$ for $\rho_p$ using natural logs:
$$e^{-\rho_p^2/(2\sigma^2)} = 1 - p \implies \rho_p = \sigma\sqrt{-2\ln(1 - p)}.$$

Plugging in standard confidence levels gives the conversion table:

| Circle | Probability $p$ | Formula $\sqrt{-2\ln(1-p)}$ | Radius |
| :------------------------ | :------------- | :---------------- | :---------- |
| "1$\sigma$ circle" | $39.35\,\%$ | $\sqrt{-2\ln(1 - 0.3935)}$ | $1.0000\,\sigma$ |
| CEP (circular error probable) | $50\,\%$ | $\sqrt{2\ln 2}$ | $1.1774\,\sigma$ |
| Android accuracy | $68\,\%$ | $\sqrt{-2\ln 0.32}$ | $1.5096\,\sigma$ |
| W3C accuracy | $95\,\%$ | $\sqrt{-2\ln 0.05}$ | $2.4477\,\sigma$ |

Notice the trap: to get from Android's $68\,\%$ circle to W3C's $95\,\%$ circle, you multiply by $2.4477 / 1.5096 \approx \mathbf{1.6214}$. Android's "$\pm 6$ m" means "$\pm 9.7$ m" at $95\,\%$ confidence!

**Worked example.** Suppose a phone has per-axis noise $\sigma = 4.0$ m. What does Android report, and what is the $95\,\%$ circle?
- Android $68\,\%$ radius: $\rho_{0.68} = 1.5096 \times 4.0 \approx 6.04$ m.
- W3C $95\,\%$ radius: $\rho_{0.95} = 2.4477 \times 4.0 \approx 9.79$ m (which equals $6.04 \times 1.6214$).

**In the codebase (JavaScript).** [`classifyGpsSignal`](file:///home/alex/Documents/trailgraph/web/js/gps-signal.js#L33-L45) in `web/js/gps-signal.js` turns Android's $68\,\%$ `accuracyMeters` into the 3-bar signal indicator shown in the UI:

```javascript
// web/js/gps-signal.js — classifying Android's 68% accuracy radius
export function classifyGpsSignal(accuracyMeters) {
  let level = GPS_SIGNAL_LEVELS.NONE;
  if (Number.isFinite(accuracyMeters) && accuracyMeters >= 0) {
    if (accuracyMeters <= GPS_SIGNAL_THRESHOLDS.STRONG_MAX_METERS) {
      level = GPS_SIGNAL_LEVELS.STRONG;       // <= 10 m (3 green bars)
    } else if (
      accuracyMeters <= GPS_SIGNAL_THRESHOLDS.MODERATE_MAX_METERS
    ) {
      level = GPS_SIGNAL_LEVELS.MODERATE;     // <= 30 m (2 amber bars)
    } else {
      level = GPS_SIGNAL_LEVELS.WEAK;         // > 30 m  (1 coral bar)
    }
  }
  return { level, ...SIGNAL_PRESENTATION[level] };
}
```

Meanwhile, the simulation in [`docs/assets/generate_figures.py`](file:///home/alex/Documents/trailgraph/docs/assets/generate_figures.py) draws 1,500 independent $(\mathcal{N}(0, \sigma^2), \mathcal{N}(0, \sigma^2))$ samples to verify the Rayleigh circles empirically in Figure `gnss_accuracy.png`.

{% hint style="info" %}
**There are No Dumb Questions (Chapter 21)**

**Q: If my phone says `±5 m`, does that guarantee I am somewhere inside that 5-metre circle?**
**A:** Not at all! On Android, `±5 m` is a **68% confidence circle**—meaning roughly **1 in every 3 fixes** lies *outside* the circle even under an open sky! And beside a skyscraper or steep cliff, reflected radio waves (*multipath*) can fool the chip into drawing a confident tiny circle 25 metres away from your real boots.

**Q: Why does my directional arrow turn back into a plain round dot when I stand still at a trail fork?**
**A:** Your phone's GPS heading comes from *how your position changed over the last second* (Doppler shift), not a magnetic compass needle! Standing still makes your movement smaller than GPS wobble, so the heading spins like a roulette wheel. Holding the last good heading for 20 seconds (`HEADING_HOLD_MILLISECONDS`) keeps the arrow calm while you pause, then honestly switches to a dot.
{% endhint %}

{% hint style="warning" %}
**Chapter 21 Workshop — The 2D Dartboard & Android vs. W3C Circles! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Plug $\rho = \sigma$ into the Rayleigh CDF $P(r \le \rho) = 1 - e^{-\rho^2/(2\sigma^2)}$ to prove that a "$1\sigma$ circle" in 2D holds only **$39.35\%$** of GPS fixes—not the $68\%$ you learned for 1D bell curves!
- **Level 2 — Field Practice (Intermediate):** Your Android phone reports `accuracy = 8.0 m` (a $68\%$ circle, $\rho_{0.68} = 1.5096\,\sigma$). Compute (a) the underlying per-axis standard deviation $\sigma$, (b) the equivalent W3C $95\%$ radius ($\rho_{0.95} = 2.4477\,\sigma$), and (c) which signal level (`Strong`, `Moderate`, or `Weak`) `classifyGpsSignal` displays!
- **Level 3 — Deep Dive (Difficult):** Using $\rho_p = \sigma\sqrt{-2\ln(1 - p)}$, compute the exact multiplier to convert Android's $68\%$ radius to a **$99\%$ confidence circle**, and calculate the probability that an Android fix lands *outside* **twice** its reported Android accuracy radius ($r > 2\rho_{0.68}$)!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  $$P(r \le \sigma) = 1 - e^{-\sigma^2/(2\sigma^2)} = 1 - e^{-0.5} = 1 - 0.60653 = \mathbf{39.35\%}.$$
  *Why it matters in TrailGraph:* Reminds developers never to confuse 1D $\sigma$ with 2D GPS circles!

- **Level 2 (Field Practice):**
  1. Underlying per-axis noise: $\sigma = 8.0 / 1.5096 \approx \mathbf{5.30\text{ m}}$.
  2. W3C $95\%$ circle: $\rho_{0.95} = 2.4477 \times 5.30 \approx \mathbf{12.97\text{ m}}$ (equivalently $8.0 \times 1.6214 = 12.97\text{ m}$).
  3. Signal level: $8.0 \le 10.0\text{ m} \implies$ **`Strong` (3 green bars)**!
  *Why it matters in TrailGraph:* Explains why Android's `±8 m` corresponds to `±13 m` in a desktop browser's W3C spec.

- **Level 3 (Deep Dive):**
  1. For $p = 0.99$: $\rho_{0.99} = \sigma\sqrt{-2\ln(0.01)} = \sigma\sqrt{9.21034} \approx \mathbf{3.0349\,\sigma}$. Ratio to Android's $68\%$ radius: $3.0349 / 1.5096 \approx \mathbf{2.010}$ (twice as wide!).
  2. For $r > 2\rho_{0.68} = 3.0192\,\sigma$:
     $$P(r > 2\rho_{0.68}) = e^{-(3.0192)^2 / 2} = e^{-4.5578} \approx \mathbf{0.0105\ (1.05\%)}.$$
     (Roughly 1 in every 95 fixes lands even outside *double* the Android circle!)
  *Why it matters in TrailGraph:* Shows why TrailGraph draws the explicit dashed `GPS_CONNECTOR` line from your puck to the snapped path rather than pretending GPS fixes sit right on the trail.
{% endhint %}

**Going further / potential improvements.**
- *Elliptical (anisotropic) error*: near tall cliffs or urban canyons, satellites are blocked in one direction, making $\sigma_{\text{east}} \ne \sigma_{\text{north}}$ (horizontal dilution of precision, HDOP, becomes an ellipse rather than a circle). Using a Kalman filter with $2\times 2$ covariance $\Sigma$ and snapping onto the trail network's direction can reduce cross-trail jitter.

![1500 simulated fixes with σ = 5 m per axis, the Rayleigh radii (CEP, 68 %, 95 %), and an illustrative GnssStatus payload: satellites used / in view and mean C/N₀ per constellation.](../assets/gnss_accuracy.png)

### 21.2 Satellites: used, in view, and C/N₀

In the app, a small native plugin (`GnssStatusPlugin.java`) forwards Android's `GnssStatus` to the web layer; `normalizeGnssStatus` turns it into `{satellitesUsed, satellitesInView, meanSnr, constellations: [{name, used, inView, meanSnr}]}`, and the GPS info sheet shows "Sats: 14/27" and a bar per constellation (GPS, GLONASS, Galileo, BeiDou, QZSS).

- **In view** is every satellite the receiver is tracking. **Used in fix** (`usedInFix`) are those it actually trusted for the position. The gap between the two is a quality signal: under trees or between buildings many satellites are seen but few are good enough to use.
- **C/N₀** (carrier-to-noise density, dB-Hz) measures each satellite's signal strength relative to the noise in a 1 Hz bandwidth. Open sky gives about 35–50 dB-Hz; values in the low 20s are weak signals that are often reflected (multipath) and pull the position sideways. A high mean C/N₀ with many satellites used is the best predictor that the next fixes will be good.

### 21.3 Why accuracy is not the error

The accuracy circle is the receiver's *estimate* of its own error. In a forest or a street canyon, reflected signals produce errors the receiver does not know about, and the true position can sit outside a confident small circle. TrailGraph therefore routes from the *reported* position and draws the connector to the network explicitly (the dashed line from the puck to the path, `snap_m`), so a jump in the fix is visible as a jump in the connector, not hidden in the route.

### 21.4 The direction of travel

The GNSS chip computes a **course over ground** from the Doppler shift of the satellite signals and reports it as `GeolocationCoordinates.heading` (degrees clockwise from true north), but only while the phone moves: at rest it is `null` or `NaN`, and below walking pace it swings at random because the position noise is as large as a step. `web/js/gps-heading.js` therefore:

- updates the heading only from fixes with a finite heading and a speed of at least 0.5 m/s (`HEADING_MIN_SPEED_METERS_PER_SECOND`; a fix with a heading but no speed is trusted, as some chips report one without the other);
- holds the last good heading for 20 s (`HEADING_HOLD_MILLISECONDS`), so a stop at a crossing keeps the arrow, then falls back to the plain dot;
- turns the arrow by heading **plus where north is on screen**: $\text{rotation} = \text{heading} + \text{northOnScreen}$ (`puckArrowRotationDegrees`), where north on screen is the map bearing, plus in the Map view the photo's own North offset (§9.6). The puck lives in the non-rotating marker pane, so it must be turned explicitly.

> **The Big Picture.** Your phone knows which way you're *going* only when you're actually going. Stand still and it forgets, so TrailGraph keeps showing the last direction for 20 seconds, then switches back to a dot. The arrow shows where you are heading, not where the phone points: walk backwards and it will cheerfully point behind you.

{% hint style="info" %}
**Try It Live in Julia — `notebooks/04_gnss_and_uncertainty.jl` (Part V Lab):**
Throw 1,500 simulated 2D GPS darts to verify why $1\sigma$ holds only **39.35%** while Android's 68% ($1.5096\sigma$) and W3C's 95% ($2.4477\sigma$) circles sit $1.62\times$ apart, place a virtual cliff wall on the skyplot to watch HDOP stretch circular error into an oval, and test TrailGraph's $0.5\text{ m/s}$ speed gate and $20\text{ s}$ `HEADING_HOLD_MILLISECONDS` on a live walk–pause–turn hike!
{% endhint %}
