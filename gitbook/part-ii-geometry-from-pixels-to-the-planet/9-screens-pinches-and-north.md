# 9. Screens, pinches and North

### 9.1 The view as a similarity

Leaflet keeps a *layer* coordinate system (Web Mercator pixels at the current zoom, unrotated) and the *screen*. With the leaflet-rotate plugin the screen is the layer rotated by the bearing $\beta$ about the view centre. In complex screen coordinates (both $y$ down, so here no flip is needed), with $\ell$ a layer point, $s$ its screen point, $\ell_c$ the layer point at the screen centre $s_c$, and zoom factor $k = 2^{\Delta z}$ relative to the layer's zoom:

$$
s = s_c + k\,e^{i\beta}\,(\ell - \ell_c).
$$

That is a similarity again, the same algebra as Chapter 5.

### 9.2 Pinch and twist about the focal point

Two fingers move from $f_1, f_2$ to $f'_1, f'_2$. The gesture is the unique similarity of the screen that maps the old finger pair onto the new one, in one complex division:

$$
q = \frac{f'_2 - f'_1}{f_2 - f_1}, \qquad s' = f' + q\,(s - f), \qquad f = \tfrac{1}{2}(f_1 + f_2),\ f' = \tfrac{1}{2}(f'_1 + f'_2).
$$

$|q|$ is the ratio of finger distances (zoom by $\log_2|q|$ levels) and $\arg q$ the change of finger angle (rotate the bearing by $\arg q$). The map content under the fingers' midpoint must stay under it. Solve for the new centre: the layer point under $f$ before the gesture is $\ell_f = \ell_c + (s_c\text{-relative})$, i.e. $\ell_f = \ell_c + (f - s_c)/(k e^{i\beta})$; after it, with $k' = k|q|$ and $\beta' = \beta + \arg q$, we need $f' = s_c + k'e^{i\beta'}(\ell_f - \ell'_c)$, hence

$$
\ell'_c = \ell_f - \frac{f' - s_c}{k' e^{i\beta'}}.
$$

> **The Big Picture.** Pinching and twisting is the same trick as the two pins: two fingers before, two fingers after, and the map does the one stretch-turn-slide that keeps the spot under your fingers under your fingers.

![Pinch, rotation and North. (1) Pinch + twist is a similarity about the focal point. (2) Everything that must stay glued sits in one rotating frame. (3) The 320-pixel drift war story. (4) In the Map view, the photo's own North at the view centre.](../assets/pinch_rotation.png)

### 9.3 One rotating frame for everything that must stay glued

Tiles (`tilePane`), path and POI vectors (`overlayPane`), the photo (`photo` pane) and Cypher hit highlights all live in leaflet-rotate's single `rotatePane`. They share one projection (`map.latLngToLayerPoint`, which the plugin leaves unrotated) and one CSS rotation about one pivot, so they cannot drift relative to each other. DOM markers (the user puck, the B badge) sit in the non-rotating `norotatePane` and are re-projected by the plugin, because a puck should not spin with the map: its *arrow* turns by itself (§21.4). `AffineImageOverlay` needs no rotate handler for that reason. `scripts/verify-rotated-map.mjs` checks it in Firefox at bearings 0°, 17.5°, 45°, …, 315°: the worst photo ↔ path offset is 0.83 px at every bearing (the same sub-pixel residual as North-up, so rotation adds no drift), vector ↔ DOM marker ≤ 0.02 px.

### 9.4 War story: the 320-pixel drift

During a two-finger pinch *with* rotation, POI dots and route lines slid off the photo, up to about 320 px at zoom 16 with bearings between 9° and 54°, and snapped back only when the fingers lifted.

The cause was two clocks. Leaflet draws SVG paths once per zoom level, in layer pixels for the pixel origin at that time, and during a zoom animation moves the path container with a translate + scale on every frame (`_updateTransform`) until `zoomend` re-projects them. leaflet-rotate additionally calls the renderer's `_update()` on every `rotate` event. Mid-pinch that **re-based** the container (`_topLeft`, `_zoom`, position, viewBox) on the *current fractional zoom* while the paths were still projected for the *old* one. The photo, positioned by its own CSS transform, stayed right; the paths were drawn at the wrong scale about the wrong origin.

The fix, `web/js/rotation-render-sync.js` (`installRotationRenderSync`), makes the rotate handler re-base only when the path geometry matches the current zoom and pixel origin (`isRendererGeometryCurrent`); otherwise it applies the same transform a zoom frame would, on the same animation frame as the photo and markers. `scripts/verify-map-interactions.mjs` now reads the photo's *in-flight* computed CSS transform on every sampled frame of a scripted pinch and compares it with the drawn SVG POI dots.

### 9.5 War story: tile seams under rotation

North-up, Leaflet hides the anti-aliased edges between 256 px tiles with `mix-blend-mode: plus-lighter`: two complementary half-transparent edge pixels add up to one opaque pixel. Rotated by leaflet-rotate, the edges are no longer complementary, and the dark map background shows through as a fine grid of lines: 3 152–3 345 background pixels on a 390 × 844 phone viewport at DPR 2, at 45°, 135°, 225° and 315°.

The fix is deliberately low-tech. While the bearing is off North, the map container gets the class `map-rotated`, and `ios-glass.css` makes each tile 257 px so that it overlaps its right and bottom neighbours by 1 CSS px (it is placed by its top-left corner); normal blending keeps the overlap from drawing a brighter line. Measured seam pixels: 0 at every bearing.

The fix had a sequel. `syncRotatedTileClass` first toggled the class on every `rotate` event. During a pinch near North, the finger twist moved the bearing back and forth across 0°, so every tile was resized and the tile container's GPU layer created and destroyed frame by frame: the map *blinked*. Three pinch-out/in pairs with ±1.2° of finger wobble flipped the class 7 times. Now `shouldMarkMapRotated` (`web/js/map-orientation.js`) adds the class as soon as the map is off North but removes it only once the gesture is over, a hysteresis of exactly one gesture. A related constant is the SVG renderer's padding: a 390 × 844 viewport has half-diagonal $\tfrac{1}{2}\sqrt{390^2 + 844^2} = 465$ px, and padding $(0.5 + 0.7)\times 390 = 468$ px still covers it after any rotation without a redraw.

### 9.6 North-lock, the compass, and the photo's own North

The round compass above the zoom buttons follows `map.getBearing()` on every `rotate` event (coral North needle). A tap eases the map back to 0° (`easeOutCubic`, shortest rotation by `shortestRotationDegrees`); a second tap within 320 ms and 30 px is a double tap (`classifyCompassTap`) and toggles **North lock** (`setNorthLocked`): the map snaps to 0° and two-finger rotation is switched off until the next double tap.

The **Map view** draws everything on the *original* photo instead of satellite tiles: a custom Leaflet CRS (`createOriginalImageCrs`, `web/js/original-map-crs.js`) projects real GPS positions onto the photo's pixels with the stored model (`T⁻¹`: GPS → original pixel), so paths, POIs, route, the B badge, the user puck, Cypher hits and taps are drawn on the painting without any change to the code that draws them. Beyond a panorama's horizon a pixel has no exact GPS position; each `LatLng` the CRS creates therefore carries the pixel it came from, and `project` returns that pixel unchanged, so pan and zoom round trips are exact everywhere.

On an oblique panorama, North on the painting is different at every pixel. `northBearingOnImage(projection, x, y)` (`web/js/original-image-projection.js`) measures it: it maps a short step north and south of the pixel's GPS position ($\pm 10^{-5}$ degrees of latitude) back into the photo and takes the angle of that step, $\operatorname{atan2}(\Delta x, -\Delta y)$, clockwise from the photo's up. The compass in the Map view shows that angle at the view centre, and "North-up" in the Map view means turning the painting so that *its* North at the centre points up. Togakushi, painted looking south, opens at bearing 111.8° with North 0.04° off screen-up and the whole turned painting on screen.

**In the codebase (JavaScript): placing the signboard with a CSS `matrix()`.** To glue the signboard photo onto Leaflet's map layer without redrawing pixels on every pan, [`computeImageLayerMatrix`](file:///home/alex/Documents/trailgraph/web/js/coord-math.js#L298-L307) computes the 6 numbers of an affine CSS transform from three projected corners:

```javascript
// web/js/coord-math.js — 3 corners → CSS matrix(a, b, c, d, e, f)
export function computeImageLayerMatrix(
  topLeft, topRight, bottomLeft, imageWidth, imageHeight,
) {
  return {
    a: (topRight.x - topLeft.x) / imageWidth,
    b: (topRight.y - topLeft.y) / imageWidth,
    c: (bottomLeft.x - topLeft.x) / imageHeight,
    d: (bottomLeft.y - topLeft.y) / imageHeight,
    e: topLeft.x,
    f: topLeft.y,
  };
}
```

{% hint style="warning" %}
**Chapter 9 Workshop — Pinches, Bearings & Rotating Tiles! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A phone screen is `390 × 844` CSS pixels. Compute its half-diagonal $\tfrac{1}{2}\sqrt{390^2 + 844^2}$ and verify why Leaflet's SVG renderer padding of `468` px covers the entire screen even when the map is rotated $45^\circ$!
- **Level 2 — Field Practice (Intermediate):** Two fingers rest on the screen at $f_1 = (100, 300)$ and $f_2 = (200, 300)$ ($100\text{ px}$ apart horizontally). You spread and twist them $90^\circ$ counter-clockwise to $f'_1 = (150, 400)$ and $f'_2 = (150, 200)$ ($y$ points **down**!). Compute $q = (f'_2 - f'_1)/(f_2 - f_1)$, the zoom change $\log_2|q|$, and the rotation angle $\arg q$.
- **Level 3 — Deep Dive (Difficult):** Using `computeImageLayerMatrix` (`web/js/coord-math.js`), suppose a `1000 × 500` photo's three projected layer corners are `topLeft = (100, 200)`, `topRight = (600, 200)`, and `bottomLeft = (100, 450)`. Compute all 6 CSS matrix coefficients `(a, b, c, d, e, f)` and verify where pixel `(500, 250)` (the photo's exact centre) lands on the layer!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  $$\tfrac{1}{2}\sqrt{390^2 + 844^2} = \tfrac{1}{2}\sqrt{152\,100 + 712\,336} = \tfrac{1}{2}\sqrt{864\,436} \approx \mathbf{464.9\text{ px}}.$$
  Because $468 > 464.9$, the padded SVG canvas covers every corner of the rotating phone screen at *any* angle from $0^\circ$ to $360^\circ$ without clipping trails!
  *Why it matters in TrailGraph:* Prevents disappearing trail lines near screen corners while spinning the map.

- **Level 2 (Field Practice):**
  1. Before: $f_2 - f_1 = 100$. After: $f'_2 - f'_1 = (150 - 150) + i(200 - 400) = -200i$.
  2. Divide: $q = -200i / 100 = \mathbf{-2i}$.
  3. Scale $|q| = 2 \implies \log_2(2) = \mathbf{+1.0}$ full Leaflet zoom level; $\arg(-2i) = \mathbf{-90^\circ}$ ($90^\circ$ counter-clockwise in $y$-down screen space).
  *Why it matters in TrailGraph:* Keeps the exact trail junction under your fingers glued to your fingertips during simultaneous pinch + rotate!

- **Level 3 (Deep Dive):**
  1. Plug into `computeImageLayerMatrix`:
     - $a = (600 - 100)/1000 = \mathbf{0.5}$, $b = (200 - 200)/1000 = \mathbf{0}$,
     - $c = (100 - 100)/500 = \mathbf{0}$, $d = (450 - 200)/500 = \mathbf{0.5}$,
     - $e = \mathbf{100}$, $f = \mathbf{200}$.
  2. Apply the CSS matrix to photo centre $(x, y) = (500, 250)$:
     $$X = a x + c y + e = 0.5(500) + 0 + 100 = \mathbf{350}, \qquad Y = b x + d y + f = 0 + 0.5(250) + 200 = \mathbf{325}.$$
     Check: $(350, 325)$ is the exact midpoint between `(100, 200)` and `(600, 450)`! ✓
  *Why it matters in TrailGraph:* Lets the browser's GPU draw the signboard at 60 FPS inside `rotatePane` with zero drift (`≤ 0.83 px`) at every bearing.
{% endhint %}

{% hint style="info" %}
**Try It Live in Julia — `notebooks/01_geometry_and_rectification.jl` (Part II Lab):**
Want to feel the seesaw lever $M(t)$ blow up when two pins sit too close, compare all four rungs of the transform ladder on the real 13-pin Togakushi ski panorama (`maps/togakushi_ski.png`) with live 2D Newton inversion steps and $\det J_f(\mathbf{p})$ fold-over heatmaps, measure flat $\gamma = \cos\bar\phi$ against ellipsoidal $\cos\bar\phi\cdot(N/M)$ and Vincenty geodesics, or twist a signboard with two fingertips via $q = (f'_2 - f'_1)/(f_2 - f_1)$? Open `notebooks/01_geometry_and_rectification.jl` in Pluto (`julia --project=notebooks -e 'using Pluto; Pluto.run()'`)!
{% endhint %}
