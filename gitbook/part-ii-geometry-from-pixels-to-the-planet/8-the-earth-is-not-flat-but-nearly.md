# 8. The Earth is not flat (but nearly)

{% hint style="success" %}
**History: Gerardus Mercator's 1569 Sailor's Cheat.**
In 1569, Flemish cartographer Gerardus Mercator published a world map that famously blew Greenland up to look as big as Africa. He didn't do it out of vanity—he did it so 16th-century sailors could lay a straight wooden ruler on a chart and steer **one constant compass heading** across the ocean without doing spherical trigonometry in a storm. Four hundred years later, Google Maps accidentally revived Mercator's 1569 sailor's cheat for the web (Web Mercator, §8.4), which is why TrailGraph's Leaflet tiles also live on a stretched sphere!
{% endhint %}

{% hint style="info" %}
![Gerardus Mercator (1512–1594)](../assets/portraits/mercator.png)

**Gerardus Mercator (1512–1594)** — *The Cartographer Whose 1569 Cheat Still Runs Your Browser.*
Born Geert de Kremer in Flanders (he Latinized his name to *Mercator*, "merchant"), he was an engraver, globe-maker, and mathematician who also coined the word *Atlas*. By stretching latitude spacing proportional to $\sec\phi = 1/\cos\phi$ to match the east–west squeeze, he made angles everywhere locally **conformal**—a decision that still determines how Leaflet places every tile on your phone screen.
{% endhint %}

{% hint style="info" %}
**Core Concept: Ellipsoid & Taylor Series (From Zero!).**
- **Ellipsoid**: a sphere slightly squished at the North and South Poles because the Earth spins once every 24 hours. Earth's equator bulges outward by about $21.4$ km relative to the poles (flattening $f = 1/298.257$).
- **Taylor series**: a universal zoom-in recipe invented by Brook Taylor in 1715. Zoom in close enough on *any* smooth curved surface and it looks first like a flat line (linear term), then a gentle parabola (quadratic term), then a cubic, and so on:
  $$f(x + h) = f(x) + f'(x)\,h + \frac{1}{2}f''(x)\,h^2 + \dots$$
  Below, Taylor's second-order formula exposes the exact origin of our $1.53$ m flat-plane error!
{% endhint %}

### 8.1 WGS84 in two radii

GPS positions are on the WGS84 ellipsoid: semi-major axis $a = 6\,378\,137$ m, flattening $f = 1/298.257223563$, eccentricity $e^2 = f(2 - f)$. At latitude $\phi$ the surface has two principal radii of curvature:

$$
M(\phi) = \frac{a(1 - e^2)}{(1 - e^2\sin^2\phi)^{3/2}} \ \ (\text{north–south}), \qquad
N(\phi) = \frac{a}{(1 - e^2\sin^2\phi)^{1/2}} \ \ (\text{east–west}).
$$

A degree of latitude is $M\pi/180$ and a degree of longitude $N\cos\phi\,\pi/180$. At 36.75° N (Hakuba, Togakushi): $N/M = 1.0043268$, and a meridian degree is 110 972.96 m, so the constant 111 320 m (the *equatorial* degree, $a\pi/180$) overstates north–south distances by 0.3127 %. At 35.7° N (Tokyo): $N/M = 1.00444$, meridian degree 110 953.75 m.

### 8.2 How wrong is the tangent plane?

`pixel_to_gps` treats $(\gamma\lambda, \phi)$ as a flat, isotropic plane. On the ellipsoid it is neither exactly flat nor exactly isotropic: east–west distances are $N\cos\phi\,\Delta\lambda$ and north–south $M\Delta\phi$, and $\gamma = \cos\bar\phi$ ignores the factor $N/M$. The figure measures the consequence for a perfectly drawn map whose two pins are placed by the formulas above, compared against exact WGS84 positions.

![Left: the error of the two-anchor (γ·lon, lat) similarity against WGS84 on a perfectly drawn map at 36.75° N, as a function of map size. Right: edge lengths by haversine on a 6 371 km sphere against WGS84 (Vincenty): a direction-dependent scale bias below 0.5 %.](../assets/tangent_plane_error.png)

| Map half-size | worst error, $\gamma = \cos\bar\phi$ | worst error, $\gamma = \cos\bar\phi\cdot N/M$ |
| :---------------- | :---------------------- | :-------------------------- |
| 0.5 km | 1.53 m | 0.011 m |
| 4.4 km | 13.96 m | 0.81 m |
| 10.4 km | 35.4 m | 4.6 m |

Two lessons. First, for park and town boards (≤ 1 km) the error is below typical GPS noise; for a 4 km ski area it is comparable to GPS noise, and well below the artist's distortion. Second, almost all of it is the missing factor $N/M$: an *anisotropy* of 0.43 % that no similarity can absorb. Using $\gamma = \cos\bar\phi\cdot N(\bar\phi)/M(\bar\phi)$ would cut it by more than ten. That is a one-line improvement left for the future, deliberately: it would change stored transforms, and the stored `transform_json` must stay readable by older clients.

### Math Room: Where the tangent-plane residual comes from

Because the Earth spins, it bulges slightly at the equator like a squished grapefruit: its north–south curvature radius $M(\bar\phi)$ is about $0.43\,\%$ smaller than its east–west curvature radius $N(\bar\phi)$ at mid-latitudes. Using a 2D **Taylor expansion** (just the multivariable version of $f(x + h) \approx f(x) + f'(x)h + \tfrac{1}{2}f''(x)h^2$), we can see *exactly* where our $1.53$ m error on a $0.5$ km map comes from—and how one multiplication shrinks it by $100\times$!

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $\bar\phi,\ \bar\lambda$ | centre latitude and longitude of the map (radians) |
| $\Delta\phi,\ \Delta\lambda$ | small offsets from the centre (radians) |
| $M(\bar\phi),\ N(\bar\phi)$ | north–south and east–west radii of curvature (m) |
| $E,\ N_{\text{orth}}$ | true local east and north distances on the ellipsoid (m) |
| $r$ | distance from the map centre (m) |

```text
  Ellipsoid surface near (phi_bar, lambda_bar):
     N-S radius M < E-W radius N  (by ~0.43% at mid-latitudes)
     
     Pure gamma = cos(phi_bar) assumes M = N --> stretch error ~0.0043 r
     Corrected gamma = cos(phi_bar) * N/M    --> only r^2/R error left!
```

**Step-by-step derivation.** Expanding the true east and north distances $(E, N_{\text{orth}})$ in $(\Delta\lambda, \Delta\phi)$ up to second-order (quadratic) terms:
$$E \approx \underbrace{N\cos\bar\phi\,\Delta\lambda}_{\text{linear}} - \underbrace{N\sin\bar\phi\,\Delta\phi\,\Delta\lambda}_{\text{quadratic}} + \dots$$
$$N_{\text{orth}} \approx \underbrace{M\,\Delta\phi}_{\text{linear}} + \underbrace{\tfrac{1}{2}N\sin\bar\phi\cos\bar\phi\,\Delta\lambda^2}_{\text{quadratic}} + \dots$$
Look at the **linear part** first: $E_{\text{lin}} = N(\cos\bar\phi\,\Delta\lambda)$ and $N_{\text{lin}} = M\,\Delta\phi$.
In `pixel_to_gps`, we flatten the Earth by plotting $(\gamma\,\Delta\lambda,\; \Delta\phi)$ with $\gamma = \cos\bar\phi$. That turns $(\gamma\,\Delta\lambda,\; \Delta\phi)$ into $(N\cdot(\gamma\,\Delta\lambda),\; M\cdot\Delta\phi)$: **east–west is stretched by $N$, while north–south is stretched by $M$!** Because $N/M \approx 1.0043$, a circle on the photo becomes a slightly squished $0.43\,\%$ oval on the Earth. A rigid similarity can't fix an oval, leaving a linear error of roughly $(N/M - 1)\,r \approx 0.0043\,r$.

Now watch the magic trick: if we set $\gamma = \cos\bar\phi \cdot \frac{N(\bar\phi)}{M(\bar\phi)}$, then $N\cos\bar\phi\,\Delta\lambda = M \cdot (\gamma\,\Delta\lambda)$! Both axes are stretched by the *exact same* factor $M$, so the linear part becomes a **100 % exact similarity**! All that remains are the tiny **quadratic terms** (caused by meridians converging toward the poles), which scale like $r^2 / R$ and stay tiny until $r$ exceeds $10$ km (as shown in Figure `tangent_plane_error.png`).

**Worked example.** At $\bar\phi = 36.75°$ N and $r = 500$ m:
- With $\gamma = \cos\bar\phi$: linear anisotropy $\approx 0.00433 \times 500\text{ m} \approx 2.16$ m (reduced to $1.53$ m depending on pin orientation).
- With $\gamma = \cos\bar\phi \cdot N/M$: linear error is $0$, and the quadratic term $\sim \frac{500^2}{6.37\times 10^6}\sin(36.75°) \approx 0.023$ m (actually $0.011$ m after two pins absorb part of it).

**In the codebase (Rust).** [`pixel_to_gps`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L194-L202) uses the simple $\gamma = \cos\bar\phi$ (clamped at $10^{-4}$ for polar safety), while [`haversine`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L149-L158) computes edge lengths on a $6\,371\,000$ m sphere:

```rust
// src/graph/types_and_helpers.rs
let longitude_scale = (((gps_anchor_1.0 + gps_anchor_2.0) / 2.0)
    .to_radians())
    .cos()
    .max(1e-4);
```

{% hint style="info" %}
![Brook Taylor (1685–1731)](../assets/portraits/taylor.png)

**Brook Taylor (1685–1731)** — *Approximating Any Curve with Simple Polynomials.*
An English mathematician, harpsichordist, and painter who published *Methodus Incrementorum* in 1715, Taylor showed how any smooth curve can be peeled apart into a constant, a straight slope, a quadratic bend, and smaller higher-order ripples. Whenever engineers ask *"how big is the error of treating a curved Earth as flat over 500 metres?"*, Taylor's quadratic term gives the answer on the back of an envelope.
{% endhint %}

{% hint style="warning" %}
**Chapter 8 Workshop — Flat Maps on a Squished Planet! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** At Tokyo's latitude ($\phi = 35.7^\circ$ N, $\cos 35.7^\circ \approx 0.812$), how many kilometres wide is $1^\circ$ of latitude vs. $1^\circ$ of longitude? (Use $111.32\text{ km}$ per equatorial degree.)
- **Level 2 — Field Practice (Intermediate):** Look at the Taylor expansion of the ellipsoid in §8.2. At the equator ($\bar\phi = 0^\circ$), what is $\sin\bar\phi$, and which quadratic error terms vanish completely? Next, compute the map half-size $r$ (in km) where the spherical curvature error $r^2 / (2R)$ first reaches $1\text{ metre}$ (take $R = 6\,371\,000\text{ m}$).
- **Level 3 — Deep Dive (Difficult):** Two ski-lift towers lie directly north–south of each other at $(36.750^\circ\text{ N}, 137.850^\circ\text{ E})$ and $(36.760^\circ\text{ N}, 137.850^\circ\text{ E})$ ($\Delta\phi = 0.010^\circ$, $\Delta\lambda = 0$). Compute their exact haversine distance $d$ using $R = 6\,371\,000\text{ m}$, and compare it to the WGS84 meridian length ($110\,972.96\text{ m/deg}$ at $36.75^\circ$ N). What is the percentage difference—and why does it never change which route Dijkstra picks?
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - $1^\circ$ of latitude (north–south): $\approx \mathbf{111.3\text{ km}}$ (or $110.95\text{ km}$ on the WGS84 ellipsoid).
  - $1^\circ$ of longitude (east–west): $111.32 \times 0.812 \approx \mathbf{90.4\text{ km}}$.
  *Why it matters in TrailGraph:* That $111\text{ vs. }90$ ratio is exactly why `pixel_to_gps` multiplies longitude by $\gamma = \cos\bar\phi$!

- **Level 2 (Field Practice):**
  1. At $\bar\phi = 0^\circ$, $\sin 0^\circ = \mathbf{0}$, so **both** quadratic terms ($-N\sin\bar\phi\,\Delta\phi\,\Delta\lambda$ and $\tfrac{1}{2}N\sin\bar\phi\cos\bar\phi\,\Delta\lambda^2$) disappear completely! Geometrically, meridians cross the equator parallel to each other.
  2. Solve $r^2 / (2R) = 1\text{ m}$:
     $$r = \sqrt{2 \times 6\,371\,000} = \sqrt{12\,742\,000} \approx 3\,570\text{ m} \approx \mathbf{3.57\text{ km}}.$$
  *Why it matters in TrailGraph:* You can map an entire $7\text{ km} \times 7\text{ km}$ ski area before Earth's spherical curvature reaches even $1$ metre!

- **Level 3 (Deep Dive):**
  1. Since $\Delta\lambda = 0$, the haversine simplifies to $h = \sin^2(\Delta\phi / 2)$, so $2R\arcsin\sqrt{h} = R\cdot\Delta\phi_{\text{rad}}$!
  2. Convert $\Delta\phi = 0.010^\circ$ to radians: $0.010 \times \pi / 180 = 1.74533 \times 10^{-4}\text{ rad}$.
  3. Multiply by $R = 6\,371\,000\text{ m}$:
     $$d_{\text{haversine}} = 6\,371\,000 \times 1.74533 \times 10^{-4} \approx \mathbf{1\,111.95\text{ m}}.$$
  4. True WGS84 meridian length: $0.010 \times 110\,972.96 = \mathbf{1\,109.73\text{ m}}$ — a tiny **$+0.20\%$** bias ($2.2\text{ m}$ over $1.1\text{ km}$).
  5. Because that $0.2\%$ scale factor multiplies *every* edge on a local map almost uniformly, scaling every trail length by $1.002$ never changes which route has the shortest total length!
  *Why it matters in TrailGraph:* Lets both Rust and JavaScript use fast spherical haversine with zero routing regressions.
{% endhint %}

**Going further / potential improvements.**
- *Backwards-compatible $N/M$ correction*: as noted in §8.2, multiplying `longitude_scale` by $N(\bar\phi)/M(\bar\phi)$ would cut sub-kilometre projection error by $>100\times$. Adding a `version` field to `transform_json` would let new clients use $N/M$ while still reading legacy maps.

### 8.3 Haversine and the radius question

{% hint style="info" %}
**Core Concept: Haversine (Crow-Flies Distance on a Ball).**
On a flat sheet of paper, Pythagoras gives distance as $\sqrt{\Delta x^2 + \Delta y^2}$. On a round planet, straight lines curve over the horizon, so **haversine** ("half-versed-sine", an old navigation trig shortcut) measures the shortest *great-circle* arc along the surface of a sphere.
{% endhint %}

Edge lengths (`dist_m`, the routing weight) use the haversine formula on a sphere:

$$
h = \sin^2\!\frac{\Delta\phi}{2} + \cos\phi_1\cos\phi_2\sin^2\!\frac{\Delta\lambda}{2}, \qquad d = 2R\arcsin\sqrt{h}.
$$

The server uses $R = 6\,371\,000$ m (`haversine` in Rust), the standalone phone code $R = 6\,371\,008.8$ m (the IUGG mean radius, `haversineMeters` in `web/js/standalone-graph.js`, and the same in `poi-keywords.js`). The 8.8 m difference is a relative 1.4 ppm: 1.4 mm per kilometre. Both are within the sphere's own error against the ellipsoid, a direction-dependent bias below 0.5 % (right panel above), which affects all edges of a small map almost equally and therefore never changes which route is shortest.

**In the codebase (Rust).** Here is [`haversine`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L149-L158) in full—notice how every degree is converted to radians (`.to_radians()`) before calling `.sin()` or `.cos()`:

```rust
// src/graph/types_and_helpers.rs
pub fn haversine(from: (f64, f64), to: (f64, f64)) -> f64 {
    let earth_radius_meters = 6_371_000.0_f64;
    let from_lat_rad = from.0.to_radians();
    let to_lat_rad = to.0.to_radians();
    let delta_lat = (to.0 - from.0).to_radians();
    let delta_lon = (to.1 - from.1).to_radians();
    let half_chord = (delta_lat / 2.0).sin().powi(2)
        + from_lat_rad.cos() * to_lat_rad.cos()
            * (delta_lon / 2.0).sin().powi(2);
    2.0 * earth_radius_meters * half_chord.sqrt().asin()
}
```

### 8.4 Web Mercator, and a correction

Leaflet draws in **Web Mercator** (EPSG:3857): $X = R\lambda$, $Y = R\ln\tan(\pi/4 + \phi/2)$ on a sphere of $R = 6\,378\,137$ m, with $2^{z}$ scaling per zoom level $z$ and 156 543.03392 m per pixel at zoom 0 (`MERCATOR_METERS_PER_PIXEL_AT_ZOOM_0`). The photo overlay is placed by an affine CSS matrix through three projected corners (`AffineImageOverlay`, `web/js/affine-image-overlay.js`), so *inside* the photo, positions are interpolated linearly in Mercator $Y$, whereas paths and POIs are projected exactly. The two disagree by Mercator's curvature in latitude. At 35.7° N, measured as the midpoint deviation of a north–south span, in ground metres:

| Span | 1 km | 2 km | 4 km | 10 km |
| :--------------- | :------------- | :------------- | :------------- | :----------- |
| deviation | 0.014 m | 0.056 m | 0.226 m | 1.41 m |

Across a 4 km map $\cos\phi$ itself varies by 0.045 % from one edge to the other. (Earlier versions of `ARCHITECTURE.md` said "under 0.1 m over ~4 km" and "0.02 %"; the 0.02 % is the variation about the mean, half the span, and the Mercator figure was low by about a factor of two. Both are fixed there now.) A quarter of a metre over a whole ski area is still invisible next to GPS noise.
