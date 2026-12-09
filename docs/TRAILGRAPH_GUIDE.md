---
title: "TrailGraph: The Complete Guide"
subtitle: "From a photo of a signboard to turn-by-turn directions: geometry, vision, graphs and GNSS, with every derivation shown"
header-includes: |
  ```{=latex}
  \directlua{
    luaotfload.add_fallback("notosansfallback", {
      "Noto Sans CJK JP:mode=harf;",
      "Noto Sans Math:mode=harf;",
      "Noto Sans Symbols:mode=harf;",
      "Noto Sans Symbols 2:mode=harf;"
    })
    luaotfload.add_fallback("notomonofallback", {
      "Noto Sans Mono CJK JP:mode=harf;",
      "Noto Sans Math:mode=harf;",
      "Noto Sans Symbols:mode=harf;",
      "Noto Sans Symbols 2:mode=harf;"
    })
  }
  \setmainfont[RawFeature={fallback=notosansfallback}]{Noto Sans}
  \setsansfont[RawFeature={fallback=notosansfallback}]{Noto Sans}
  \setmonofont[RawFeature={fallback=notomonofallback}]{Noto Sans Mono}
  ```
---

# TrailGraph: The Complete Guide

*From a photo of a signboard to turn-by-turn directions: geometry, vision, graphs and GNSS, with every derivation shown.*

This is the one document about how TrailGraph works. It replaces the five earlier notes: `transposition-math.md`, `MATH_FOR_10YO.md`, `MATH_FOR_DEVELOPERS.md`, `MATH_FOR_UNDERGRAD.md` and `skeleton.md`. Everything they said is here. Where the code has moved on since they were written, the guide describes the code as it is today and records what changed in the [History](#history-the-roads-not-taken) chapter, so nothing is silently lost. [`ARCHITECTURE.md`](../ARCHITECTURE.md) remains the module-by-module reference and [`STATUS.md`](../STATUS.md) the dated change log; this guide explains *why* the modules do what they do.

## How to read this guide

You can read straight through or jump around. The material comes at three depths, and each is marked by a callout:

> **The Big Picture.** Plain words, no formulas. If you have ever stretched a sticker over a globe, you can follow these. Read only these boxes and you will still know how a photo turns into directions.

> **Under the Hood.** For developers: the function that does it, the file it lives in, the constant that tunes it, and the bug that taught us why.

> **The Math Room.** Dedicated `### Math Room` subsections for an undergraduate with linear algebra, a little complex analysis and some probability: every variable defined gently, step-by-step derivations, diagrams, worked examples, Rust code from the repo, exercises, and ideas to explore further. Skip them freely; nothing outside a Math Room depends on reading it.

Between the callouts the main text keeps one level: precise, with formulas where they are shorter than words.

Four **war stories** recount bugs that shaped the design: the pinch-zoom drift (§9.4), tile seams under rotation (§9.5), `<think>` blocks inside JSON (§16.5) and the offline Android phone (§22.3). A fifth, newer one (the 330-second scan, §22.4) shows that the phone, not the maths, is often the hard part.

### Conventions

| Symbol | Meaning |
|---|---|
| $(x, y)$ or $(u, v)$ | image pixel coordinates: origin top-left, $x$ right, $y$ **down** |
| $z = x - i\,y$ | the same pixel as a complex number with the imaginary axis pointing **up** |
| $\phi,\ \lambda$ | latitude and longitude in degrees (WGS84), positive north and east |
| $\gamma$ | longitude scale, $\cos\bar\phi$ of the anchors' mean latitude |
| $w = \gamma\lambda + i\,\phi$ | a GPS position on the local tangent plane, as a complex number |
| $c,\ b$ | the similarity's complex factor (scale·rotation) and translation |
| $L^*, a^*, b^*$ | CIE Lab lightness and colour axes; $C^* = \sqrt{a^{*2} + b^{*2}}$ is chroma |
| $\sigma$ | a standard deviation (per axis unless said otherwise), or a blur scale in Chapter 13 |

Distances on the ground are in metres, on the image in pixels (px). "Work image" means the photo after it is shrunk to at most 1280 px on its longer side (`max_processing_side`; `ANALYSIS_MAX_SIDE` on the phone). File references such as `src/rectify.rs` or `web/js/coord-math.js` are relative to the repository root; a function is named as `module::function` in Rust and plainly in JavaScript.

## Contents

- **Part I. The Big Picture**
  - 1. What TrailGraph does
  - 2. Six tricks, explained with stickers and LEGO
  - 3. A day on the mountain: one scan, end to end
- **Part II. Geometry: from pixels to the planet**
  - 4. Seven coordinate systems and the journey between them
  - 5. The similarity transform
  - 6. Conditioning: where to put your pins
  - 7. Beyond similarity: affine, homography and the thin-plate spline
  - 8. The Earth is not flat (but nearly)
  - 9. Screens, pinches and North
- **Part III. Seeing: computer vision**
  - 10. Colour that matches the eye
  - 11. Where is the map? Finding the artwork
  - 12. Bands: roads, walkways and ski runs as ink
  - 13. Ridges: the Hessian at six scales
  - 14. Morphology: distance, thinning and simplification
  - 15. Bridging the gaps
  - 16. CV, VLM, or both
- **Part IV. Graphs and routing**
  - 17. A property graph in RelateDB
  - 18. Snapping places onto paths
  - 19. Shortest paths with rules
  - 20. Smart Search and the results table
- **Part V. GNSS: knowing where you are**
  - 21. Accuracy circles, satellites and the arrow
- **Part VI. Engineering**
  - 22. One server, everywhere
  - 23. Data structures, complexity and numerical guards
  - 24. The HTTP and Cypher API
  - 25. Sharing maps offline
  - 26. Giving back: the two-way OpenStreetMap merge
  - 27. How the claims in this guide are tested
- **History: the roads not taken**
- **Annotated bibliography**
- **Appendix: regenerating figures and building a PDF**

\newpage

# Part I. The Big Picture

## 1. What TrailGraph does

You are standing at a trailhead in front of a wooden signboard. It shows the trails, the lifts, the lodge, the toilets. Your phone knows where *you* are, within a few metres, from satellites. The signboard knows where *everything else* is, but only as paint. Neither knows about the other.

TrailGraph introduces them. You photograph the board and drop two pins: "this lodge on the photo is *here* on Earth" and "this lift top is *there*". From then on, every pixel of the photo has a latitude and longitude. The app finds the trails in the photo, turns them into a network of junctions and segments, reads the place names, and plugs each place into the network. Tap "Toilet" and it draws the shortest walk from your blue arrow to the nearest one, over the paths painted on the board.

![TrailGraph's topology: one Rust backend that runs embedded in the Android app or on a machine on the local network; the web front end talks to it over HTTP; a vision-language model (VLM) is optional.](assets/architecture.png)

> **The Big Picture.** Four jobs, in order. (1) *Pin*: two taps tie the photo to the planet. (2) *See*: find the painted paths and turn them into a network of dots and lines. (3) *Read*: find the place names and put each place on the nearest path. (4) *Route*: from where you stand, follow the network to where you want to go. Everything else in this guide is a detail of one of those four.

> **Under the Hood.** The same Rust program (`src/main.rs` → `server::build_router`) is the backend everywhere. On Android it is cross-compiled and packaged inside the APK as `libtrailgraph_server.so`, started by `EmbeddedServer.java` on `127.0.0.1`; on a desktop it serves `web/` to any browser on the network. The front end is plain ES modules under `web/js/` with `main.js` as the entry point; Leaflet draws the map. Maps, junctions, places and paths live in **RelateDB**, an embedded property-graph database queried in Cypher, in one file, `trailgraph.rl`. When no server answers, the phone can still do steps 1–4 on its own in JavaScript (the *standalone scan*, §22.3).

## 2. Six tricks, explained with stickers and LEGO

This chapter is the friendly tour: the same six ideas the rest of the guide proves, told without a single formula. (It was once a separate note "for 10-year-olds". Grown-ups read it too.)

### Trick 1: pinning and stretching the photo like a rubber sticker

Have you ever stretched a sticker so that two dots on it land on two spots on a globe?

```text
  Photo sticker (pixels)              Real Earth (GPS)
  +-------------------+               +----------------------+
  |   * Pin 1         |   stretch,    |     * GPS 1          |
  |        \          |   rotate,     |        \             |
  |         \         |   & slide!    |         \            |
  |          * Pin 2  |  ==========>  |          * GPS 2     |
  +-------------------+               +----------------------+
```

Drop **Pin 1** on the lodge in the photo and tell TrailGraph "that lodge is *here* in real life"; drop **Pin 2** on a lift top and give its real position. TrailGraph draws an imaginary arrow from Pin 1 to Pin 2 on the photo, and another arrow between the two real positions. Comparing the two arrows gives three things at once:

1. **how much to stretch or shrink** the photo (the arrows' lengths),
2. **which way to turn** it so the photo's North matches real North (the arrows' directions),
3. **where to slide** the whole sheet over the Earth (where the arrows start).

Once those three are fixed, *every* pixel on the photo has its own latitude and longitude. (Chapter 5 shows this is one division of complex numbers. Chapter 6 shows why the two pins should be far apart.)

Some maps are painted at an angle, like a mountain panorama seen from a helicopter: far slopes squeezed, near ones stretched. A sticker can't fix that by stretching evenly, so for those maps you add more pins (up to 12), and TrailGraph bends the sticker like a rubber sheet so that every pin lands exactly on its spot (Chapter 7).

### Trick 2: seeing colours like human eyes, not like red-green-blue lamps

Screens mix red, green and blue light (RGB). That confuses a computer: a cloud's shadow turns white snow bluish, and a green ski run next to grey rock can have RGB numbers closer to the rock than to another green run in the sun. So TrailGraph switches to a colour system called **CIE Lab**, which sorts colours the way eyes do, into three labelled bins:

```text
  L*  -->  How BRIGHT is it?     (0 = pitch black ... 100 = bright snow)
  a*  -->  GREEN  <--- 0 --->  RED
  b*  -->  BLUE   <--- 0 --->  YELLOW
```

On a ski map, white snow has high brightness ($L^*$ near 90) and almost no colour ($a^*$, $b^*$ near 0); winter pine forest is dark, a little blue, and stripy; beginner slopes (lime green), intermediate runs (red or blue) and orange lifts pop out clearly from snow and rock. In a city, white roads are hardly brighter than the cream blocks between them, but they are *less coloured*, and Lab measures exactly that (§10.4, the white-road rule that made the Tokyo station board work).

### Trick 3: finding ridges by running a finger over a bump map

Trace a trail on a wooden board with your eyes closed. Open snow feels **smooth in every direction**. A trail feels like a **long, narrow speed bump**: step sideways off it and the brightness drops sharply, but walk *along* it and nothing changes.

```text
   Cross-section across a trail:

   Bright trail ->    /\     <-- peak: curved across, flat along line
   Snow / field  -> __/  \__
```

TrailGraph runs a magnifying glass over the image at **six sizes**, from 1-pixel pencil lines to 12-pixel highway ribbons, so both skinny dashed paths and wide slopes light up as ridges (Chapter 13). Forests feel like sandpaper, with tiny bumps pointing every which way, while real trails point steadily in one direction; that difference can be used to ignore forest patches. (On today's ski maps a more direct trick, sorting pixels by the run colours, does that job, §12.3.)

### Trick 4: shrinking fat painted slopes down to a single string

Wide beginner runs are often painted as **thick green ribbons**, 20 pixels across. A naive edge tracer would find **two rails**, the left bank and the right bank, instead of one trail down the middle. TrailGraph plays a **distance game** instead:

```text
  Green slope blob       Distance to snow edge       Centre string!
  ################              1 1 1 1 1 1 1 1
  ################  ===>    1 2 2 2 2 2 2 1   ===>   ================
  ################              1 1 1 1 1 1 1 1
```

1. Every pixel inside the blob counts how many steps away the nearest snow pixel is (1, 2, 3, …).
2. The pixels with the **biggest numbers** sit on the **spine** (the *medial axis*) down the middle.
3. TrailGraph then peels the blob like an onion, outside layers first, checking at every pixel that peeling it never breaks a loop or cuts a road in two, until every road, slope and lift is a neat **one-pixel-wide string** (Chapter 14).
4. Zigzag strings are straightened into clean segments joined at **junction dots**.

### Trick 5: jumping over labels, without jumping onto the wrong trail

Printed maps stamp words and number badges like "21" or "Park Blvd" right across the trails, cutting one trail into two pieces. Dashed orange ski lifts (`- - - - -`) start out as separate little dashes. TrailGraph fixes broken trails like a careful bridge builder:

1. Orange dashes are inflated a little, like warm candle wax dripping between them, until neighbours fuse into one lift line.
2. For the remaining gaps, each loose end sends out **ripples**, paying a toll per step: crossing a **letter or badge** is cheap, walking inside a **coloured slope** is cheap, crossing **empty snow** is expensive, so ripples only cross gaps that a real trail would cross.
3. **Rule of thumb:** a green beginner piece may only join another green piece heading the same way, never a parallel red run across the snow, *unless* a side trail runs straight into a wide slope at a **T-junction** (Chapter 15).

### Trick 6: snapping places onto paths and finding the shortest walk

Finally TrailGraph reads the places (*POIs*, points of interest, like "Gondola Base" or "Upper Bowl 13"), puts each on the GPS grid, and connects it to the network:

```text
  Before snapping:  =====[ edge 0 ]=====   (POI floating 8 m off trail)

  Drop a line and split edge 0 at the closest spot:
                      =====[a]====(split junction)=====[b]=====
                                        ^
                                        |  [:SNAPPED_TO]
                                      (POI)
```

Why split the trail in two halves? Because now the place isn't floating beside the road: it is **plugged into the network**. From there, **Dijkstra's algorithm** does the rest: "starting at the lodge, keep visiting whichever nearby junction has the smallest total distance so far, until you reach the ski run" (Chapter 19).

And that's how a folded paper sign becomes turn-by-turn directions on your phone.

## 3. A day on the mountain: one scan, end to end

The rest of the guide follows one realistic scene; here it is in full, so the later chapters have something to point at.

**08:40, Togakushi ski area, Nagano.** At the base station a large painted panorama shows the whole resort looking south: north at the *bottom*, far slopes compressed near the top, the summit ridge bending the drawing. Mai photographs it with her phone (4032 × 3024 px) and opens *Transpose a Map*.

1. **Pins (Chapter 7).** A flat town map needs two pins. A panorama does not fit any flat stretch: a single best homography through the 13 lift stations still misses them by up to 64 px (RMS 32 px). Mai taps four lift stations she can identify on the satellite view: two at the base, one halfway, one at the top (later she will add more). With four pins the server fits a homography plus a thin-plate spline that passes exactly through every pin.

2. **Upload (§22.4).** The app shrinks the photo to fit 2048 px, sends it with the pins to the TrailGraph server running inside the phone, and gets back a job number at once. Every 2 seconds it asks "done yet?". On the phone a ski board takes minutes: the CV alone about three, plus one VLM request per strip of labels, pictograms and run badges if the VLM is on. That is why this is a job, not one long request; the first version of the app gave up after 330 s.

3. **Rectification (Chapter 7).** The server warps the photo north-up onto a metric ground plane: 1920 × 1087 px at 2.07 m/px for these four pins. From here on the map behaves like a flat, north-up map with an exact similarity transform.

4. **Seeing (Chapters 10–15).** Runs are classified by colour into beginner (blue and green on this Japanese map), intermediate (red) and advanced (black); the magenta management-area band is recognised as a boundary, never a run; the black dotted lifts between white station rings are traced on their own so a lift crossing a run is not joined to it. Thinning reduces every run to a string, and the bridging solver joins pieces cut by course-name banners. Result: a little over a hundred graph edges (runs are stored in both directions, so about 220 drawn, tappable segments).

5. **Reading (Chapter 16).** Course badges and pictograms are found by shape in the image; only their *reading* is asked of the VLM, in numbered strips: "toilet", "restaurant", "first aid", "parking", lift letters.

6. **Snapping (Chapter 18).** Each place is projected perpendicularly onto the nearest path and plugged in with a `SNAPPED_TO` link, splitting the path at the foot of the perpendicular.

7. **Where am I? (Chapter 21).** The phone reports Mai's position with an accuracy of ±6 m (Android means: a 68 % circle). The puck becomes an arrow once she walks faster than 0.5 m/s, showing her direction of travel.

8. **Search and route (Chapters 19–20).** In the Cypher drawer the keyword chips are *this* map's places: `toilet`, `restaurant`, `Lift 5 bottom`, `Lodge`. She taps `toilet`: the results table lists two, the nearer one is selected, and the route is drawn from her arrow, on top of the runs but under the place markers. She types `beginner`: only beginner runs stay drawn and routable.

9. **Map view (§9.6).** Switching from *Sat* to *Map* shows the original painted panorama with her position and the route drawn *on the painting*, its own North marked by the compass at the centre of the view; at the top of the ridge, North on the painting points a different way than at the base, and the compass follows.

10. **Sharing (Chapter 25).** At the lodge she exports the map as a `.trailgraph.json` bundle and sends it to a friend, whose phone imports it without any network.

> **The Big Picture.** Every step above is either *geometry* (pins, warping, North), *vision* (finding runs and labels), *graphs* (snapping and routing) or *radio* (GPS). Parts II–V take them in that order; Part VI is about the engineering that keeps it all running on a phone in the cold.

\newpage

# Part II. Geometry: from pixels to the planet

## 4. Seven coordinate systems and the journey between them

A point on the signboard is written down in up to seven different ways on its way to your screen. Most bugs in this kind of software are a point written in one system and read in another, so it is worth naming them all once.

| # | System | Units and orientation | Who uses it |
|---|---|---|---|
| 1 | **Photo pixels** $(x, y)$ | px; origin top-left, $y$ down | the uploaded photo, CV, pins |
| 2 | **VLM grid** $[0, 1000]^2$ | thousandths of width and height, $y$ down | what the VLM is asked to answer in |
| 3 | **UV** $[0, 1]^2$ | fractions of width and height | everything about POIs after parsing (`normalize_poi_coords_to_uv`) |
| 4 | **Flipped complex plane** $z = x - i\,y$ | px; imaginary axis up | the similarity fit |
| 5 | **Local tangent plane** $w = \gamma\lambda + i\,\phi$, or metres east/north | degrees (isotropic) or m | the similarity fit; rectification works in metres |
| 6 | **WGS84** $(\phi, \lambda)$ | degrees on the ellipsoid | RelateDB, GeoJSON (as `[lon, lat]`), GPS |
| 7 | **Web Mercator layer and screen pixels** | px; $y$ down; the screen also rotates | Leaflet, the drawing |

![The journey of one point: photo pixels, the VLM's 0–1000 grid, the flipped complex plane, the similarity, and the WGS84 overlay. The same five panels are the five steps of `pixel_to_gps`.](assets/transform_journey.png)

> **The Big Picture.** A photo counts its rows from the top down; a map counts north upwards. A sloppy program forgets to flip, and your map comes out upside down and mirror-imaged, which is surprisingly easy to miss on a symmetric park. TrailGraph flips once, at a single, well-tested place.

> **Under the Hood.** Steps 2 → 3 happen in `src/plan.rs`: a VLM may answer in $[0, 1]$ floats, $[0, 1000]$ integers or raw pixels, and it does not always say which. `detect_coord_space` decides **one space for the whole reply** (all values in $[0,1]$ → unit floats; any value above 1000 with known image size → raw pixels; otherwise the $[0, 1000]$ grid), so a reply never mixes interpretations point by point; out-of-range, `NaN` and infinite values are dropped. Steps 4 → 6 are `pixel_to_gps` and `AffineTransform::apply` in `src/graph/types_and_helpers.rs` (mirrored by `createPixelToGpsTransform` / `applyPixelToGpsTransform` in `web/js/coord-math.js`). Step 7 is Leaflet's job; Chapter 9 explains how the rotated screen relates to it.

## 5. The similarity transform

### 5.1 The model

A **similarity** is a uniform scale, a rotation and a translation: four numbers. Two pins give four equations (two coordinates each), so two pins determine a similarity exactly. That is why TrailGraph asks for two pins and not three.

In complex numbers a similarity is a single multiplication and addition. Write a pixel with the $y$ axis flipped and a position on the tangent plane as

$$
z = x - i\,y, \qquad w = \gamma\,\lambda + i\,\phi, \qquad \gamma = \max\!\left(10^{-4},\ \cos\bar\phi\right),\quad \bar\phi = \tfrac{1}{2}(\phi_1 + \phi_2).
$$

Then the model is

$$
\boxed{\,w = c\,z + b\,}, \qquad c = s\,e^{i\alpha} \in \mathbb{C},\quad b \in \mathbb{C},
$$

where $|c| = s$ is the scale (degrees of latitude per pixel), $\arg c = \alpha$ the rotation and $b$ the translation.

**Why the flip?** Image $y$ points down, so pixel axes $(x, y)$ form a *left-handed* frame when north is up. Multiplying by $c$ can rotate and scale but never mirror. Writing $z = x - iy$ makes the pixel frame right-handed, matching (east, north); without the flip the fit would need a reflection that a complex multiplication cannot express.

**Why $\gamma$?** One degree of latitude is about 111 km everywhere, but one degree of longitude is $111\,\mathrm{km}\cdot\cos\phi$: 90 km at Tokyo. Raw $(\lambda, \phi)$ degrees are therefore *anisotropic*, and a similarity, which scales both axes equally, would distort shapes. Multiplying longitude by $\cos\bar\phi$ makes one unit east the same length as one unit north. Then the plane is locally conformal and the similarity is metric. The clamp at $10^{-4}$ keeps the division $\lambda = \operatorname{Re}(w)/\gamma$ finite near the poles. Nobody photographs a ski map at the pole, but division by zero has a way of finding a test case.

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
|---|---|---|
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

When you drop **two** pins, a similarity transform has four real degrees of freedom (two for translation, one for scale, one for rotation) and four real constraints (two pins $\times$ two coordinates), so it fits both pins *exactly*. When you drop $n \ge 3$ pins, you have $2n$ equations for only 4 unknowns: the system is overdetermined, and no similarity can pass through every pin unless the photo is completely distortion-free. Instead, we find the similarity that minimizes the sum of squared residuals.

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $z_k = x_k - i y_k$ | $k$-th pin in flipped pixel coordinates (px) |
| $w_k = \gamma\lambda_k + i\phi_k$ | $k$-th pin on the local tangent plane (isotropic deg) |
| $c \in \mathbb{C}$ | complex scale-and-rotation factor ($\lvert c\rvert$ = scale, $\arg c$ = rotation) |
| $b \in \mathbb{C}$ | complex translation (where pixel $(0,0)$ lands) |
| $\bar z,\ \bar w$ | arithmetic means (centroids) $\frac{1}{n}\sum_k z_k$ and $\frac{1}{n}\sum_k w_k$ |
| $z'_k,\ w'_k$ | centred coordinates $z_k - \bar z$ and $w_k - \bar w$ |

```text
  Photo (z_k)                     Tangent plane (w_k)
    * z_1                             * w_1   (small residual)
       \      centre at z_bar            \
        o -------------------->           o w_bar
       /      scale & rotate by c        /
    * z_2   * z_3                     * w_2     * w_3
```

**Step-by-step derivation.** We want to minimize the total squared error
$$F(c, b) = \sum_{k=1}^{n} |c z_k + b - w_k|^2 = \sum_{k=1}^{n} (c z_k + b - w_k)(\overline{c}\overline{z_k} + \overline{b} - \overline{w_k}).$$
Treating $b$ and $\overline{b}$ as independent (Wirtinger calculus), set $\partial F / \partial \overline{b} = 0$:
$$\sum_{k=1}^{n} (c z_k + b - w_k) = 0 \implies n b = \sum_{k=1}^{n} w_k - c \sum_{k=1}^{n} z_k \implies b = \bar w - c\,\bar z.$$
This says something geometrically obvious: the best-fit similarity **maps the centroid of the photo pins to the centroid of the GPS pins**. Substituting $b = \bar w - c\,\bar z$ back into $c z_k + b - w_k$ gives $c(z_k - \bar z) - (w_k - \bar w) = c z'_k - w'_k$. Now $F$ depends only on $c$:
$$F(c) = \sum_{k=1}^{n} |c z'_k - w'_k|^2 = \sum_{k=1}^{n} (c z'_k - w'_k)(\overline{c}\overline{z'_k} - \overline{w'_k}).$$
Differentiating with respect to $\overline{c}$ and setting $\partial F / \partial \overline{c} = 0$:
$$\sum_{k=1}^{n} \overline{z'_k}(c z'_k - w'_k) = 0 \implies c \sum_{k=1}^{n} |z'_k|^2 = \sum_{k=1}^{n} \overline{z'_k}\,w'_k \implies c = \frac{\sum_{k=1}^{n} \overline{z'_k}\, w'_k}{\sum_{k=1}^{n} |z'_k|^2}.$$
That single fraction is the 2D complex form of the **orthogonal Procrustes problem** (Umeyama's similarity estimator) without needing any $2\times 2$ SVD. Notice that for $n = 2$, $z'_{1,2} = \mp \Delta z / 2$ and $w'_{1,2} = \mp \Delta w / 2$, so the numerator is $\tfrac{1}{2}\overline{\Delta z}\,\Delta w$ and the denominator is $\tfrac{1}{2}|\Delta z|^2 = \tfrac{1}{2}\overline{\Delta z}\,\Delta z$, which cancels to $c = \Delta w / \Delta z$.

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

**Exercises:**
1. Verify that if all $z'_k$ are rotated by angle $\theta$ (multiplied by $e^{i\theta}$) while $w'_k$ stay fixed, $c$ is multiplied by $e^{-i\theta}$, keeping $c z'_k$ unchanged.
2. What happens to the denominator $\sum_k |z'_k|^2$ if all pins are placed at the exact same pixel? How does `pixel_to_gps` guard against this for $n = 2$?

**Going further / potential improvements.**
- *Weighted Procrustes*: if some pins are known more accurately (e.g., sharp building corners vs. vague trailheads), weighting each term by $1/\sigma_k^2$ replaces $\bar z, \bar w$ with weighted means and multiplies each term in the numerator and denominator by $1/\sigma_k^2$.
- *Huber or RANSAC similarity*: if a user accidentally mis-clicks one of $n \ge 4$ pins, ordinary least squares pulls the entire map toward the outlier; iteratively reweighted least squares (IRLS) would down-weight it automatically.

> **Under the Hood.** Rust and JavaScript implement the same arithmetic and are tested against the same anchors: `pixel_to_gps` (`src/graph/types_and_helpers.rs`) on the server, `createPixelToGpsTransform` (`web/js/coord-math.js`) on the phone. Both clamp $\gamma$ at $10^{-4}$. The stored map carries the transform as `transform_json` on its `:MapRecord`, so every later reader (overlay, export, routing, the Map view) uses exactly the numbers the scan used.

### 5.4 What the similarity cannot do

- **Perspective.** A photo taken at an angle foreshortens the far side. A similarity scales uniformly, so a strongly oblique photo is wrong at its edges. Use more pins (Chapter 7) or photograph the board square-on.
- **Hand-drawn artwork.** Brochures exaggerate the paths near the entrance and squeeze the far car park. No transform fixes the artist; the error grows with distance from the pins (Chapter 6 says how fast).
- **The curved Earth.** The tangent plane is flat. For boards covering a few kilometres the error is metres at most, and Chapter 8 measures it exactly.

## 6. Conditioning: where to put your pins

Taps are not perfect. On a phone a pin lands a few pixels from where you meant it; call the error $\sigma$ per axis (3 px is realistic). How much does that move a place far from the pins?

### Math Room: The lever formula and pin conditioning

How sensitive is a map's GPS accuracy at a distant trailhead $z$ to tiny, unavoidable finger-tap errors at the two pins $z_1$ and $z_2$? Complex arithmetic gives an exact, closed-form answer.

**Variables and notation:**

| Symbol | Meaning |
|---|---|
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

**Exercises:**
1. Show algebraically that $|1 - t|^2 + |t|^2 = 2|t - \tfrac{1}{2}|^2 + \tfrac{1}{2}$, proving that the error contours in Figure `anchor_conditioning.png` are exact concentric circles around the pins' midpoint!
2. What is the RMS error multiplier $M(t)$ at a point collinear with the pins, one pin-spacing past pin 2 ($t = 2$)?

**Going further / potential improvements.**
- *Live conditioning warning in the UI*: `web/` could compute $\mathrm{GSD} \cdot \sqrt{|1-t|^2 + |t|^2}$ at the photo corners as soon as two pins are placed, and warn the user ("Pins are close together; corner error may exceed 20 m") before they run a scan.

**Numbers.** Take the worked example's 0.78 m/px, $\sigma = 3$ px and a place 600 px to the side of the pins' midpoint.

- Pins **100 px apart**: $t = 0.5 + 6i$, factor $\sqrt{0.25 + 36 + 0.25 + 36} = 8.51$, RMS error $\sqrt{2}\cdot 3\cdot 0.78\cdot 8.51 = 28.2$ m. You could miss the trailhead.
- Pins **800 px apart**: $t = 0.5 + 0.75i$, factor $1.275$, RMS error 4.2 m.

![Spread your pins. Left: the error multiplier √(|1−t|² + |t|²) over a board for two pin placements. Right: why — a rigid lever pivoting on two noisy pins swings far at its ends.](assets/anchor_conditioning.png)

> **The Big Picture.** Put your two pins far apart, on opposite sides of the area you care about, and on things you can identify precisely on the satellite view (a building corner, a bridge, a lift station). Two pins close together are like holding a long plank by two fingers in the middle: a tiny wobble of your fingers swings the ends wildly.

## 7. Beyond similarity: affine, homography and the thin-plate spline

### 7.1 A ladder of models

| Pins | Model | Degrees of freedom | What it can express |
|---|---|---|---|
| 2 | similarity | 4 | translate, rotate, uniform scale |
| 3 | affine | 6 | + shear and different scales per axis |
| ≥ 4 | homography (least squares) | 8 | + perspective (parallel lines meet at a horizon) |
| ≥ 4 | homography + thin-plate spline | 8 + $n$ | + smooth bending, exact at every pin |

Each rung fits more, and each costs more pins and more risk: a richer model chases tap noise. The figure below runs the experiment: a true ground grid seen in a photo, taps with $\sigma = 6$ px, and the grid each model reconstructs.

![The trade-off. Grey: the true ground grid in the photo; colour: the grid one fit reconstructs from noisy taps. On a square-on board (top) the similarity wins (mean error 9.2 px, affine 12.5 px, homography 14.5 px): the extra freedom only fits the noise. On an oblique panorama (bottom) it loses badly (101 px, against 25.2 px affine and 19.5 px homography).](assets/transform_tradeoffs.png)

> **The Big Picture.** More pins let the app bend the photo more, which is what a tilted panorama needs and exactly what a flat town map does *not* need. On a flat map, extra flexibility just follows your shaky taps. That is why two pins stay the default, and more pins are offered for oblique maps.

### 7.2 Three pins: the affine map

Three non-collinear pins determine the six parameters of $\mathbf{x}' = A\mathbf{x} + \mathbf{t}$ exactly (two linear equations per pin). Collinear pins do not; `Rectification::fit` treats pins whose spread across their main axis is below 2 % of the spread along it (`MIN_PIN_SPREAD_RATIO`) as collinear and refuses (`"one line"`).

### 7.3 Four or more pins: the homography

A **homography** maps the plane through a projective transformation: in homogeneous coordinates $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$, $H \in \mathbb{R}^{3\times3}$ defined up to scale (8 degrees of freedom). It is exactly what a pinhole camera does to a flat ground plane. Each correspondence $(x, y) \mapsto (u, v)$ gives two linear equations in the nine entries $\mathbf{h}$ of $H$:

$$
\begin{bmatrix}
-x & -y & -1 & 0 & 0 & 0 & u x & u y & u \\
0 & 0 & 0 & -x & -y & -1 & v x & v y & v
\end{bmatrix} \mathbf{h} = \mathbf{0}.
$$

Stacking $n \ge 4$ pins gives $A\mathbf{h} = 0$ with $A \in \mathbb{R}^{2n \times 9}$; the least-squares solution with $\|\mathbf{h}\| = 1$ is the right singular vector of $A$ for its smallest singular value, equivalently the eigenvector of $A^\top A$ for its smallest eigenvalue. That is the **Direct Linear Transform** (DLT).

### Math Room: Why normalize first (Hartley normalization)

In the Direct Linear Transform (DLT), each pin pair $(x, y) \mapsto (u, v)$ contributes two rows to $A\mathbf{h} = \mathbf{0}$. Why can't we just feed raw pixel coordinates and raw kilometre coordinates straight into $A^\top A$ and ask for its smallest eigenvector?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $(x, y)$ | source coordinate on the ground plane (km, $\sim 1$) |
| $(u, v)$ | target coordinate in the photo (pixels, $\sim 1000$) |
| $A \in \mathbb{R}^{2n \times 9}$ | stacked DLT design matrix |
| $\kappa(M)$ | condition number $\sigma_{\max}(M) / \sigma_{\min}(M)$ |
| $T,\ T'$ | $3\times 3$ similarity matrices normalizing source and target |
| $\hat H$ | homography solved on normalized points |

```text
  Raw coordinates:              Hartley-normalized:
    u ~ 1000, x ~ 1               u_hat ~ 1, x_hat ~ 1
    A^T A entries span 10^5       A^T A entries all ~ 1
    kappa(A^T A) ~ 10^10          kappa(A^T A) ~ 10^2
         |                              |
         v                              v
    Rounding destroys h_min       Clean, unit-invariant H
```

**Why raw coordinates fail.** Look at a single row of $A$:
$$[-x,\ -y,\ -1,\ 0,\ 0,\ 0,\ u x,\ u y,\ u].$$
If $(u, v) \approx (1000, 800)$ px and $(x, y) \approx (1, 1)$ km, then the entries of $A$ range from $1$ to $1000$. When we form the normal matrix $A^\top A$, we square those entries: products like $(ux)^2 \approx 10^6$ sit in the same matrix as $1 \cdot 1 = 1$. Worse, if we change units from kilometres to metres ($x \approx 1000$), the spread in $A^\top A$ jumps to $10^{12}$! A condition number $\kappa(A^\top A) \ge 10^{10}$ leaves almost no floating-point precision for the smallest eigenvalue, and the resulting homography becomes sensitive to the arbitrary choice of origin and units.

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

**Exercises:**
1. Why is the target mean distance chosen to be $\sqrt{2}$ rather than $1$? (*Hint*: what is the distance of $(1, 1)$ from the origin?)
2. Show that if $H$ satisfies $\tilde{\mathbf{w}} \sim H \tilde{\mathbf{x}}$, then multiplying $H$ by any nonzero scalar $\alpha$ produces the exact same 2D mapping $(u, v)$.

**Going further / potential improvements.**
- *Direct SVD vs. normal equations*: forming $A^\top A$ squares the condition number ($\kappa(A^\top A) = \kappa(A)^2$). With Hartley normalization $\kappa(A)$ is small enough that $A^\top A$ is accurate, though a direct thin SVD of $A$ (e.g., via Jacobi SVD) avoids squaring the condition number altogether.
- *Non-linear Sampson error refinement*: DLT minimizes algebraic error $\|A\mathbf{h}\|$, not geometric pixel reprojection error $\sum \|\mathbf{w}_k - \pi(H\mathbf{x}_k)\|^2$; a few Levenberg–Marquardt steps after DLT would minimize true pixel error.

**The horizon guard.** A homography divides by its third coordinate $h_3(\mathbf{x}) = H_{31}x + H_{32}y + H_{33}$. Where $h_3 \to 0$ lies the horizon line; beyond it points come back from infinity on the other side, mirrored. Noisy pins can put the fitted horizon *between* pins. `src/rectify.rs` calls a point "behind the horizon" when its projective weight falls below `HORIZON_WEIGHT_FRACTION` = 0.2 of the smallest weight at a pin; if any pin is behind it, the homography is discarded and an affine map is used under the spline instead.

### 7.4 The thin-plate spline: exact at every pin

A painted ski panorama is not even a photograph: the artist bends ridges and exaggerates the slopes skiers care about. On Togakushi, a least-squares homography through the 13 lift stations (positions from OpenStreetMap) misses them by 2–64 px (RMS 32 px; leave-one-out up to 78 px), a single affine map by up to 89 px. So, after the homography, TrailGraph fits the **residuals** with a thin-plate spline:

$$
f(\mathbf{p}) = \underbrace{\mathbf{a}_0 + A\,\mathbf{p}}_{\text{affine part}} + \sum_{k=1}^{n} \mathbf{c}_k\, U\bigl(\|\mathbf{p} - \mathbf{p}_k\|\bigr), \qquad U(r) = r^2 \ln r,
$$

with the side conditions $\sum_k \mathbf{c}_k = 0$ and $\sum_k \mathbf{c}_k\,\mathbf{p}_k^\top = 0$, solved as one $(n+3)\times(n+3)$ linear system per output coordinate. The spline passes exactly through every pin and, among all interpolants, minimizes the bending energy $\iint (f_{xx}^2 + 2f_{xy}^2 + f_{yy}^2)\,dx\,dy$, the energy of a thin steel plate pinned at the control points (Bookstein 1989). Its kernel is `thin_plate_kernel` in `src/rectify.rs` ($r^2\ln r$, with $U(0) = 0$).

![The backward model of `src/rectify.rs` on a synthetic panorama (perspective plus a mountain bulge), 13 pins. A homography alone leaves pin errors of tens of pixels; homography + thin-plate spline passes through every pin and bends smoothly between them.](assets/rectification.png)

### Math Room: Backward models and Newton's method

`Rectification` fits the map **plane $\to$ photo** (kilometres east/north $\mathbf{p}$ to source photo pixels $\mathbf{x}$), rather than photo $\to$ plane. Why fit "backwards", and how do we go the other way when we need to?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $\mathbf{p} \in \mathbb{R}^2$ | position on the local ground plane (km east, north) |
| $\mathbf{x} \in \mathbb{R}^2$ | pixel coordinate in the original photo (px) |
| $f(\mathbf{p})$ | backward model: homography + thin-plate spline |
| $J_f(\mathbf{p}) \in \mathbb{R}^{2\times 2}$ | Jacobian matrix of partial derivatives $\partial f / \partial \mathbf{p}$ |
| $\det J_f(\mathbf{p})$ | local area scale factor; sign flip means a fold-over |

```text
  Rendering (backward):                 Mapping vertices (forward):
  Rectified pixel p                     Photo vertex x
        |                                     |
        |  evaluate f(p) directly             |  solve f(p) = x
        v  (no holes, 1 call/px)              v  via Newton's method
  Sample photo at x                   Place vertex at p in rectified map
```

**Why backward for rendering.** To draw the north-up rectified PNG, we loop over every output pixel $\mathbf{p}$ and ask: *"which pixel of the original photo lands here?"* Evaluating $\mathbf{x} = f(\mathbf{p})$ directly gives that coordinate, so we sample the original photo (bilinearly) once per output pixel with **zero holes** and **zero matrix inversions**. If we had fitted photo $\to$ plane instead, forward-splatting source pixels onto the output grid would leave gaps wherever the photo is stretched.

**Why Newton for the forward direction.** Later, computer vision traces trail vertices $\mathbf{x}$ in the photo (or the user taps a pixel in Map view), and we need the ground position $\mathbf{p}$ such that $f(\mathbf{p}) = \mathbf{x}$. Because $f$ includes the nonlinear thin-plate spline $\sum \mathbf{c}_k r^2 \ln r$, there is no closed-form inverse. Instead, we start from the inverse of the base homography/affine $\mathbf{p}_0 = f_{\text{base}}^{-1}(\mathbf{x})$ and refine by **Newton's method**:
$$\mathbf{p}_{m+1} = \mathbf{p}_m - \alpha\, J_f(\mathbf{p}_m)^{-1}\bigl(f(\mathbf{p}_m) - \mathbf{x}\bigr),$$
where $J_f$ is computed by central finite differences (step $h = 10^{-4}$ km $= 10$ cm) and $\alpha \in \{1, \tfrac{1}{2}, \tfrac{1}{4}, \dots\}$ is a backtracking line-search factor that halves the step if the residual $\|f(\mathbf{p}) - \mathbf{x}\|$ does not shrink. Iteration stops once the pixel residual drops below `NEWTON_TOLERANCE_PX` ($0.01$ px) or after 40 iterations. Because both the rectified image and the extracted vertices pass through the *same* model $f$, traced paths sit on the warped artwork to within $0.01$ px.

**Fold-over detection.** If two pins are placed inconsistently, the spline can bend the sheet back onto itself, creating a fold where $\det J_f(\mathbf{p})$ changes sign relative to the base model. Any output pixel where $\det J_f$ flips sign is left transparent, and any pin that causes a fold is rejected at fit time (`"pin N folds the map over..."`).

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

**Exercises:**
1. Why is `NEWTON_TOLERANCE_PX = 0.01` px more than enough when the photo itself is quantized to $1$ px?
2. What happens to Newton's step if $\det J_f(\mathbf{p}) = 0$? Why does the code check `det.abs() < 1e-12`?

**Going further / potential improvements.**
- *Analytic Jacobian*: computing $J_f$ analytically from $\nabla (r^2 \ln r) = (2\ln r + 1)\,\mathbf{r}$ would avoid 4 extra evaluations of $f$ per Newton step and eliminate finite-difference step-size tuning.
- *Smoothing spline (TPS with $\lambda > 0$)*: adding a regularization term $\lambda I$ to the TPS kernel matrix $K$ lets the spline smooth out minor pin-tap noise instead of fitting every pixel of jitter exactly.

**The extent.** The rectified image covers the pins' bounding box grown by 25 % of its larger side (`EXTENT_MARGIN_FRACTION`), cropped to where the photo is actually seen (a 160 × 160 probe grid), and sampled north-up at one `meters_per_pixel` so that its longer side is 1.5 × the work image's (clamped to the server's minimum and maximum). The result has an exact north-up similarity (`Rectification::transform`), so storage, overlay, export and routing never know a panorama was involved.

> **Under the Hood.** Pins arrive as `extra_anchors: [{"px": [x, y], "gps": [lat, lon]}]` next to the two classic anchors (`POST /api/maps`). `process_map_image` (`src/lib.rs`) fits `Rectification::fit`, renders the rectified PNG (transparent outside the photo), maps traced edges and POIs with `rectify_extraction` / `rectify_plan_pois`, keeps the **original** photo (`maps/{id}-original.jpg`, longest side ≤ 2560 px) and stores the model as `original_model_json`. The Map view (§9.6) and *Refresh VLM* use that original: asking a VLM to read the stretched, half-transparent rectified PNG made it invent a grid of park words on the Niseko map (§16.4). The reply's `rectification` object reports `{control_points, model, base_rms_px, meters_per_pixel, width, height}`, `model` being `affine`, `homography+spline` or `affine+spline`.

## 8. The Earth is not flat (but nearly)

### 8.1 WGS84 in two radii

GPS positions are on the WGS84 ellipsoid: semi-major axis $a = 6\,378\,137$ m, flattening $f = 1/298.257223563$, eccentricity $e^2 = f(2 - f)$. At latitude $\phi$ the surface has two principal radii of curvature:

$$
M(\phi) = \frac{a(1 - e^2)}{(1 - e^2\sin^2\phi)^{3/2}} \ \ (\text{north–south}), \qquad
N(\phi) = \frac{a}{(1 - e^2\sin^2\phi)^{1/2}} \ \ (\text{east–west}).
$$

A degree of latitude is $M\pi/180$ and a degree of longitude $N\cos\phi\,\pi/180$. At 36.75° N (Hakuba, Togakushi): $N/M = 1.0043268$, and a meridian degree is 110 972.96 m, so the constant 111 320 m (the *equatorial* degree, $a\pi/180$) overstates north–south distances by 0.3127 %. At 35.7° N (Tokyo): $N/M = 1.00444$, meridian degree 110 953.75 m.

### 8.2 How wrong is the tangent plane?

`pixel_to_gps` treats $(\gamma\lambda, \phi)$ as a flat, isotropic plane. On the ellipsoid it is neither exactly flat nor exactly isotropic: east–west distances are $N\cos\phi\,\Delta\lambda$ and north–south $M\Delta\phi$, and $\gamma = \cos\bar\phi$ ignores the factor $N/M$. The figure measures the consequence for a perfectly drawn map whose two pins are placed by the formulas above, compared against exact WGS84 positions.

![Left: the error of the two-anchor (γ·lon, lat) similarity against WGS84 on a perfectly drawn map at 36.75° N, as a function of map size. Right: edge lengths by haversine on a 6 371 km sphere against WGS84 (Vincenty): a direction-dependent scale bias below 0.5 %.](assets/tangent_plane_error.png)

| Map half-size | worst error, $\gamma = \cos\bar\phi$ | worst error, $\gamma = \cos\bar\phi\cdot N/M$ |
|---|---|---|
| 0.5 km | 1.53 m | 0.011 m |
| 4.4 km | 13.96 m | 0.81 m |
| 10.4 km | 35.4 m | 4.6 m |

Two lessons. First, for park and town boards (≤ 1 km) the error is below typical GPS noise; for a 4 km ski area it is comparable to GPS noise, and well below the artist's distortion. Second, almost all of it is the missing factor $N/M$: an *anisotropy* of 0.43 % that no similarity can absorb. Using $\gamma = \cos\bar\phi\cdot N(\bar\phi)/M(\bar\phi)$ would cut it by more than ten. That is a one-line improvement left for the future, deliberately: it would change stored transforms, and the stored `transform_json` must stay readable by older clients.

### Math Room: Where the tangent-plane residual comes from

Why does `pixel_to_gps`'s flat $(\gamma\lambda, \phi)$ plane have a $1.53$ m error on a $0.5$ km map, and why does multiplying $\gamma$ by $N/M$ shrink it by more than $100\times$ to $0.011$ m? A second-order Taylor expansion of the ellipsoid tells the whole story.

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $\bar\phi,\ \bar\lambda$ | centre latitude and longitude of the map (radians) |
| $\Delta\phi,\ \Delta\lambda$ | offsets from the centre (radians) |
| $M(\bar\phi),\ N(\bar\phi)$ | meridional (N–S) and prime-vertical (E–W) radii of curvature (m) |
| $E,\ N_{\text{orth}}$ | true local east and north distances on the ellipsoid (m) |
| $r$ | distance from the map centre (m) |

```text
  Ellipsoid surface near (phi_bar, lambda_bar):
     N-S radius M < E-W radius N  (by ~0.43% at mid-latitudes)
     
     Pure gamma = cos(phi_bar) assumes M = N --> stretch error ~0.0043 r
     Corrected gamma = cos(phi_bar) * N/M    --> only r^2/R error left!
```

**Step-by-step derivation.** Expanding the exact ellipsoidal arc lengths in $(\Delta\lambda, \Delta\phi)$ about $(\bar\phi, \bar\lambda)$ up to second order:
$$E \approx N\cos\bar\phi\,\Delta\lambda - N\sin\bar\phi\,\Delta\phi\,\Delta\lambda + \dots$$
$$N_{\text{orth}} \approx M\,\Delta\phi + \tfrac{1}{2}N\sin\bar\phi\cos\bar\phi\,\Delta\lambda^2 + \dots$$
Look first at the **linear part**:
$$\begin{bmatrix} E \\ N_{\text{orth}} \end{bmatrix}_{\text{lin}} = \begin{bmatrix} N\cos\bar\phi & 0 \\ 0 & M \end{bmatrix} \begin{bmatrix} \Delta\lambda \\ \Delta\phi \end{bmatrix}.$$
In `pixel_to_gps`, we plot $(\gamma\,\Delta\lambda,\; \Delta\phi)$ with $\gamma = \cos\bar\phi$, so the linear map from $(\gamma\,\Delta\lambda,\; \Delta\phi)$ to $(E, N_{\text{orth}})$ is $\operatorname{diag}(N,\; M)$. Because $N \ne M$ on an ellipsoid ($N/M \approx 1.0043$ at $36.75°$ N), this linear map stretches east–west by $0.43\,\%$ more than north–south—it is slightly *anisotropic*, not a true similarity! A similarity fitted to two pins can absorb the stretch along the line between the pins, leaving a worst-case residual of $(N/M - 1)\,r \approx 0.0043\,r$ in the perpendicular direction.

If instead we set $\gamma = \cos\bar\phi \cdot \frac{N(\bar\phi)}{M(\bar\phi)}$, the linear matrix becomes $\operatorname{diag}(M,\; M) = M\,I$, which is an **exact** similarity! Only the **quadratic terms** remain: meridian convergence ($-N\sin\bar\phi\,\Delta\phi\,\Delta\lambda$) and parallel curvature ($\tfrac{1}{2}N\sin\bar\phi\cos\bar\phi\,\Delta\lambda^2$), both of size $\sim r^2 / R$, which stay tiny until $r$ exceeds $10$ km.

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

**Exercises:**
1. At the equator ($\bar\phi = 0°$), what is $\sin\bar\phi$? Which quadratic error terms vanish at the equator?
2. At what map half-size $r$ does the quadratic error $r^2 / (2R)$ reach $1$ m (take $R = 6\,371\,000$ m)?

**Going further / potential improvements.**
- *Backwards-compatible $N/M$ correction*: as noted in §8.2, multiplying `longitude_scale` by $N(\bar\phi)/M(\bar\phi)$ would cut sub-kilometre projection error by $>100\times$. Adding a `version` field to `transform_json` would let new clients use $N/M$ while still reading legacy maps.

### 8.3 Haversine and the radius question

Edge lengths (`dist_m`, the routing weight) use the haversine formula on a sphere:

$$
h = \sin^2\!\frac{\Delta\phi}{2} + \cos\phi_1\cos\phi_2\sin^2\!\frac{\Delta\lambda}{2}, \qquad d = 2R\arcsin\sqrt{h}.
$$

The server uses $R = 6\,371\,000$ m (`haversine` in Rust), the standalone phone code $R = 6\,371\,008.8$ m (the IUGG mean radius, `haversineMeters` in `web/js/standalone-graph.js`, and the same in `poi-keywords.js`). The 8.8 m difference is a relative 1.4 ppm: 1.4 mm per kilometre. Both are within the sphere's own error against the ellipsoid, a direction-dependent bias below 0.5 % (right panel above), which affects all edges of a small map almost equally and therefore never changes which route is shortest.

### 8.4 Web Mercator, and a correction

Leaflet draws in **Web Mercator** (EPSG:3857): $X = R\lambda$, $Y = R\ln\tan(\pi/4 + \phi/2)$ on a sphere of $R = 6\,378\,137$ m, with $2^{z}$ scaling per zoom level $z$ and 156 543.03392 m per pixel at zoom 0 (`MERCATOR_METERS_PER_PIXEL_AT_ZOOM_0`). The photo overlay is placed by an affine CSS matrix through three projected corners (`AffineImageOverlay`, `web/js/affine-image-overlay.js`), so *inside* the photo, positions are interpolated linearly in Mercator $Y$, whereas paths and POIs are projected exactly. The two disagree by Mercator's curvature in latitude. At 35.7° N, measured as the midpoint deviation of a north–south span, in ground metres:

| Span | 1 km | 2 km | 4 km | 10 km |
|---|---|---|---|---|
| deviation | 0.014 m | 0.056 m | 0.226 m | 1.41 m |

Across a 4 km map $\cos\phi$ itself varies by 0.045 % from one edge to the other. (Earlier versions of `ARCHITECTURE.md` said "under 0.1 m over ~4 km" and "0.02 %"; the 0.02 % is the variation about the mean, half the span, and the Mercator figure was low by about a factor of two. Both are fixed there now.) A quarter of a metre over a whole ski area is still invisible next to GPS noise.

## 9. Screens, pinches and North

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

![Pinch, rotation and North. (1) Pinch + twist is a similarity about the focal point. (2) Everything that must stay glued sits in one rotating frame. (3) The 320-pixel drift war story. (4) In the Map view, the photo's own North at the view centre.](assets/pinch_rotation.png)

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

\newpage

# Part III. Seeing: computer vision

The vision pipeline turns pixels into a graph. On the server it is `process_map_image` in `src/lib.rs`: decode and shrink to the work image, find the map artwork, compute *evidence* (where are the paths?), trace it into a skeleton graph, classify each edge's style, bridge gaps, then merge POIs and transpose to GPS. On the phone without a server, `web/js/map-analysis.js` and `skeleton-graph.js` run a reduced copy of the same steps.

![The CV pipeline on a synthetic park signboard: (1) the photo; (2) the map artwork mask (fill chroma, closing, holes filled; title and table excluded); (3) the binary walkway mask; (4) the Zhang–Suen skeleton; (5) the graph after RDP simplification, with POIs snapped perpendicularly and a Dijkstra route from Gate to Cafe.](assets/cv_pipeline.png)

## 10. Colour that matches the eye

### 10.1 From sRGB to CIE Lab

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

### Math Room: Why the cube root, and why $0.008856$

CIE Lab maps physical light intensity (linear luminance $Y/Y_n$) to perceptual lightness $L^*$ using a cube root, *except* near zero where it switches to a straight line at $t_0 = 0.008856$. Where do those exact numbers come from?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $t \in [0, 1]$ | normalized CIE XYZ coordinate ($X/X_n$, $Y/Y_n$, or $Z/Z_n$) |
| $f(t)$ | Lab perceptual transfer function |
| $t_0 = (6/29)^3$ | threshold ($0.00885645\dots$) separating linear and cube-root |
| $L^*$ | perceptual lightness $116\,f(Y/Y_n) - 16 \in [0, 100]$ |

```text
  f(t) ^
   1.0 |                                    .--- t^(1/3)
       |                              .----'
       |                        .----'
       |                  .----'
  6/29 |............-----* (t_0 = 0.008856, 6/29)
       |          /      :  <-- C^1 smooth join (same slope!)
  4/29 +---------/-------+-----------------------------> t
       0                 t_0                           1.0
```

**Step-by-step derivation.** Human vision is nonlinear: Stevens' power law says perceived brightness scales roughly as intensity to the $1/3$ power, so $f(t) = t^{1/3}$ makes equal steps of $L^*$ look equally spaced. However, the derivative of $t^{1/3}$ is $\tfrac{1}{3}t^{-2/3}$, which **blows up to $+\infty$ as $t \to 0^+$**! Any tiny camera noise in dark shadows ($t \approx 0.001$) would be multiplied by $\sim 33$, turning black pixels into noisy speckles.

To prevent this, CIE replaces $t^{1/3}$ below a small threshold $t_0$ with a straight line $f(t) = m t + c$ that joins $t^{1/3}$ smoothly ($C^1$ continuous: same value and same slope at $t_0$). The CIE standard fixes the intercept at $c = 4/29$ (so $L^*(0) = 116(4/29) - 16 = 0$, exact black). Requiring value and slope continuity at $t_0$:
$$\text{Value: } m t_0 + \frac{4}{29} = t_0^{1/3}, \qquad \text{Slope: } m = \frac{1}{3}\,t_0^{-2/3}.$$
Substitute $m$ into the value equation:
$$\frac{1}{3}t_0^{1/3} + \frac{4}{29} = t_0^{1/3} \implies \frac{2}{3}t_0^{1/3} = \frac{4}{29} \implies t_0^{1/3} = \frac{6}{29} \implies t_0 = \left(\frac{6}{29}\right)^3 \approx 0.008856.$$
Plugging $t_0^{1/3} = 6/29$ back into the slope gives $m = \frac{1}{3}\left(\frac{29}{6}\right)^2 = \frac{841}{108} \approx 7.787$, and $L^*$ becomes $116(7.787\,t + 16/116) - 16 = 903.3\,t$.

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

**Exercises:**
1. Verify that $116 \cdot (4/29) - 16 = 0$ (pure black) and $116 \cdot 1^{1/3} - 16 = 100$ (pure white).
2. Why is `16.0 / 116.0` equal to `4.0 / 29.0`?

**Going further / potential improvements.**
- *Perceptual uniformity ($\Delta E_{2000}$ vs. $\Delta E_{76}$)*: CIE76 Euclidean distance in Lab is fast, but saturated blues and greens are stretched differently than reds; for subtle colour-coded ski runs under yellow glare, $\Delta E_{94}$ or CIEDE2000 would weight chroma and hue differences more accurately.

### 10.2 Why Lab: shade, cast and the ski map

On a shaded slope a green run keeps its hue and chroma while its lightness drops. On a city map a grey road and cream paper differ almost only in lightness and chroma. Lab separates exactly these: brightness on one axis, colour on the other two. Several extractors therefore weigh the axes differently (§10.4, §12, and the legacy chroma-adaptive $\Delta E$ of the History chapter).

### 10.3 Ink against the local paper

A photographed board is lit unevenly: glare on one side, shadow on the other. A global "paper colour" does not exist. `band.rs` estimates the **local paper colour** as a masked box mean that ignores inked pixels (window `background_radius_frac` of the longer side), and every pixel is judged by its $\Delta E$ to *its own* local paper. Ink darker than the paper and lighter near-neutral ink (white roads) are thresholded separately, each with **Otsu's method** on the $\Delta E$ histogram (the threshold that maximizes the between-class variance), clamped to $[10, 22]$ so that a nearly blank board or a nearly all-ink board cannot drive it to absurd values.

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
|---|---|
| Monzen-nakachō station board | +64 622 (65 → 1 162 edges) |
| Monzen photo (second crop) | +83 208 |
| Gyoda town flyer | +631 (0.4 %) |
| Gyoda flyer, rotated photo; café photo; Hakuba | 0 |
| Park signboard | +668 |

> **Under the Hood.** `local_whiteness_contrast` in `src/band.rs` returns the per-pixel whiteness contrast and chroma drop from weighted `box_blur` means; `extract_ink_bands` ORs the rule into the light-ink mask. The phone has the same rule with the same numbers (`findWhiteRoadInk` in `web/js/path-extract.js`; each ink kind filtered at its own dominant stroke width), so a standalone scan of the board finds 38 838 band pixels instead of 7 493. `tests/town_white_roads.rs` scans the board with the VLM off and requires ≥ 600 edges, ≥ 10 000 px of roads inside the map and ≥ 10 edges in every ninth of it (actual: 1 162 edges, every ninth ≥ 17); it fails without the change. `web/js/test/white-road-ink.test.js` checks the rule on synthetic cream blocks and white paper.

## 11. Where is the map? Finding the artwork

A park signboard is a coloured map on a grey or white board, next to a title banner, a compass, notes and facility tables printed in the same dark ink as the map's labels. Anything that reads the photo must stay inside the artwork, or the title's glyphs become roads and the table rows become places. `src/map_region.rs` (`detect_map_region`, ported to `web/js/map-region.js` as `detectMapRegion` with the same parameters) finds it:

1. **Fill pixels** are clearly chromatic (chroma above an Otsu threshold, floored) and not dark.
2. A **morphological closing** with a Euclidean distance transform, radius about 3 % of the longer side, joins fills separated by paths, plazas and narrow gaps; enclosed holes (lawns, plazas, labels) are filled; components under 1 % of the image or under a quarter of the largest are dropped.
3. **Acceptance**, all required: the region covers 15–85 % of the image; it is mostly fill; the **mean fill is clearly coloured**, chroma $\ge 12$ (`min_mean_fill_chroma`); its hue is green or teal (100–235°); and its surround is near-neutral (chroma < 6).
4. `label_area` widens the artwork by a margin, so labels printed just outside the fill (area names, entrances) still count as inside, while the title and tables further away do not.

**Why the chroma test exists (a war story in miniature).** The Monzen-nakachō board has small green parks, blue canals and cream blocks scattered over it. Averaged, they make a near-grey "fill" of chroma 8.5 with a green-ish hue, and the board passed every other test: the town map was accepted as a park signboard, and the park walkway extractor (which looks for *unpainted* pixels in a coloured fill) replaced the road extractor. Real park fills average chroma 15–17. Requiring 12 rejects the town map and keeps every park board (`tests/park_signboard.rs`: park boards detected; town, ski and station maps rejected).

## 12. Bands: roads, walkways and ski runs as ink

A road on a map is a *band*: a stroke of roughly constant width in an ink that differs from the paper. Three extractors find bands, chosen by the kind of map; their output masks feed the same tracer.

### 12.1 Town maps: `band.rs`

1. Local paper colour and $\Delta E$ thresholds (§10.3), plus the white-road rule (§10.4). Water-blue and park-green fills are excluded.
2. **The map's own road width.** The dominant stroke half-width is read from the distance-transform values on the *medial axis* of the ink (the ridge of the distance map), so the filter adapts to the map's scale, not the photo's resolution.
3. A **morphological opening** at that width removes strokes thinner than a road (text, hairlines); pixels within reach of anything much thicker than a road (area fills) are removed; small components (glyph clusters, symbols) are dropped.

Crossing roads share one blob and therefore one junction after thinning: the topology comes for free.

### 12.2 Park boards: `park_paths.rs`

On park boards the walkways are left *unpainted*: pale grey bands through a green or teal fill, the same colour as the board around the map. `band.rs`, which looks for ink that differs from the paper, cannot see them. Inside the artwork the problem flips: a walkway is any pixel that **lacks the fill colour**.

1. Project each pixel's $(a^*, b^*)$ onto the mean fill direction: fill pixels score high, neutral walkways near zero, pale lawns in between.
2. Normalize by the *local* fill strength (masked box mean over about 5 % of the longer side), because a lighting gradient scales the fill score. A pixel is pale when its score is below a fixed fraction of the local fill, **with hysteresis**: certainly pale pixels seed, less pale pixels connected to them grow the walkway (thin walkways blend with the fill in downscaled JPEGs). CLAHE followed by a global Otsu cut was tried and rejected: equalizing each tile pushes walkways in mostly-fill tiles into the middle of the range and floods the lawns.
3. Dark, glyph-sized label ink sitting *in* a walkway counts as walkway, so labels printed across paths do not cut them; long ink lines (bridge and plaza outlines) stay barriers. An opening at the walkway's own half-width removes glyph strokes standing in the fill.
4. Areas far thicker than a walkway (lawns, gaps between map parts) are removed; plazas a few walkway-widths wide stay and are skeletonized with the paths, so routes cross them.

On the phone the same steps are `extractParkPaths` in `web/js/path-extract.js`.

### 12.3 Ski maps: `ski_runs.rs`

On a ski map, runs are coloured lines and translucent bands whose colour is their level; lifts are orange dashed lines with lettered station boxes; the area boundary is a red dashed line; every run carries a round badge with its number. Ridge evidence on such maps picks up forest texture, boundary dashes and badges, so `ski_runs.rs` replaces it:

1. Classify pixels into green, red, orange, blue and dark ink by Lab chroma, hue and lightness.
2. **Erode** each class by about 1 % of the side: thin lines vanish, compact blobs survive. A compact, round or square, well-filled blob is a **badge**: a course badge (its colour is the course's level) or, in orange, a lift station's letter box. Other dark or red blobs are banners and icon boxes. Badges and banners are cut out of the line masks.
3. Short red pieces are **boundary dashes** (runs are continuous), so they are dropped.
4. Orange dashes are **closed** into lift lines, kept when long enough.
5. **The level colours in use are those of the badges found.** A colour without any badge (the blue forest shading on a map whose courses are green, red and black) is not a run. A map needs `min_course_badges_for_colors` badges for this; with fewer, every colour counts.

Japanese panoramas such as Togakushi add course-name banners instead of badges, black dotted lifts between white station rings, a magenta management-area band with hatching, four levels (blue 初心者 and green 初級者 beginner, red 中級者 intermediate, black 上級者 advanced) and painted forest with dark grey shadows. So: magenta ink (hue 300–345°) is a boundary, never a run, and red fringes along it are dropped; blue is a beginner colour when the map also has red runs (European and Japanese conventions) and intermediate otherwise (North American); when the dark pixels are mostly mid-grey texture, only ink close to the map's darkest tone counts as black; and small dark dots in a straight row are a dotted lift.

`run_class` stores the level of every run pixel; `style::classify` gives each traced edge the majority level along it, and lifts are traced separately (`trace_map_evidence` in `src/lib.rs`) so a lift crossing a run is never joined to it. On Togakushi with 13 pins and no VLM, against OpenStreetMap (`tests/oblique_ski_map.rs`, 60 m tolerance): 77 % of beginner run length lies on a mapped piste, 86 % of intermediate, 50 % of advanced (the advanced runs fan out on the west face, where the painting departs most from the ground between pins).

## 13. Ridges: the Hessian at six scales

For thin lines, and for maps none of the band extractors claims, the general detector is a multi-scale **ridge** detector (`src/classical.rs`, `compute`).

### 13.1 The Hessian and its eigenvalues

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

![A 3 px trail and a 24 px slope band, and which scale sees what: the scale-normalized response of each scale across both. The thin trail peaks at small σ, the band at large σ; the maximum over scales finds both.](assets/ridge_scale_space.png)

### Math Room: Three box blurs make a Gaussian

True 2D Gaussian convolution with kernel radius $\sim 3\sigma$ costs $O(W H \sigma)$ per axis, which gets slow at $\sigma = 12$ px. Instead, TrailGraph runs three fast 1D box blurs of radius $r$ in $O(1)$ per pixel. Why three passes, and how do we choose $r$?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $r \in \mathbb{Z}_{\ge 1}$ | box-filter half-width (full window width $k = 2r + 1$ px) |
| $\sigma$ | target Gaussian standard deviation (px) |
| $\mathrm{Var}_{\text{box}}$ | variance of a single discrete uniform box kernel |
| $W, H$ | image width and height (px) |

```text
  1 box (flat):       2 passes (triangle):   3 passes (B-spline):
     +-----+                 /\                     .-.
     |     |               /    \                 .'   '.
  ---+     +---         --/------\--           --'-------'--
  Var = r(r+1)/3      Var = 2r(r+1)/3        Var = r(r+1) ~ sigma^2
```

**Step-by-step derivation.** A discrete 1D box filter of radius $r$ averages $2r + 1$ equally weighted offsets $\{-r, \dots, 0, \dots, +r\}$, each with probability $p_j = \frac{1}{2r+1}$. Its mean is $0$, and its variance is:
$$\mathrm{Var}_{\text{box}} = \frac{1}{2r + 1} \sum_{j=-r}^{r} j^2 = \frac{2}{2r + 1} \cdot \frac{r(r+1)(2r+1)}{6} = \frac{r(r+1)}{3}.$$
When we convolve three independent kernels (i.e. sum three independent random offsets), **variances add**:
$$\mathrm{Var}_{3\text{ boxes}} = 3 \cdot \frac{r(r+1)}{3} = r(r+1).$$
By the Central Limit Theorem, the three-fold convolution of a uniform box (a piecewise quadratic B-spline) already approximates a Gaussian curve closely, with zero negative ringing. Setting its variance equal to $\sigma^2$:
$$r(r + 1) = \sigma^2 \implies r^2 + r - \sigma^2 = 0 \implies r = \frac{\sqrt{1 + 4\sigma^2} - 1}{2},$$
taking the positive root and rounding to the nearest integer $\ge 1$. Because a box filter is computed with a sliding-window running sum (add the entering pixel, subtract the leaving pixel), each pass takes $O(WH)$ regardless of $r$.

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

**Exercises:**
1. Compute the integer radius $r$ and effective $\sigma_{\text{eff}} = \sqrt{r(r+1)}$ for each of the six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$.
2. Why does `gauss` clamp `r` with `.max(1.0)`? What would happen if `r == 0`?

**Going further / potential improvements.**
- *Exact-variance fractional box blur (Kovesi)*: when $\sigma = 1.2$, $r = 1$ gives $\sigma_{\text{eff}} = \sqrt{2} = 1.414$, an $18\,\%$ mismatch; mixing passes of radius $r_{\text{lo}}$ and $r_{\text{hi}}$ (e.g. two passes of $1$ and one of $0$, or a $1$-D `[a, 1-2a, a]` kernel) matches arbitrary fractional $\sigma$ exactly.

### Math Room: Why the scale-normalized peak finds the width

Why do we multiply the Hessian curvature $|\lambda_1|$ by $\sigma^2$, and why does that cause a trail of half-width $a$ to peak right at $\sigma = a$?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $a$ | half-width of the trail stroke (full width $= 2a$ px) |
| $\sigma$ | Gaussian blur scale (px) |
| $\varphi(u),\ \Phi(u)$ | standard normal PDF $\frac{1}{\sqrt{2\pi}}e^{-u^2/2}$ and CDF $\int_{-\infty}^u \varphi(t)\,dt$ |
| $I(x)$ | cross-sectional intensity profile after blurring by $\sigma$ |
| $s_\sigma(0)$ | scale-normalized ridge response $\sigma^2 |I''(0)|$ at the trail centre |

```text
  Cross-section of a 2a-wide trail blurred by sigma:
     I(x) ^         _______          After Gaussian blur:
          |        |       |            .---.
          |        |       |          .'     '.   <-- curvature |I''(0)|
        0 +--------+-------+---> x  -'---------'-   peaks at sigma = a!
                  -a   0   +a
```

**Step-by-step derivation.** Model a bright trail of unit height and width $2a$ as a boxcar function $\mathbf{1}_{[-a, a]}(x)$. Convolving it with a Gaussian of standard deviation $\sigma$ gives the difference of two normal CDFs:
$$I(x) = \int_{-a}^{a} \frac{1}{\sigma}\,\varphi\!\left(\frac{x - t}{\sigma}\right) dt = \Phi\!\left(\frac{x + a}{\sigma}\right) - \Phi\!\left(\frac{x - a}{\sigma}\right).$$
Differentiate twice with respect to $x$ (using $\Phi'(u) = \varphi(u)$ and $\varphi'(u) = -u\,\varphi(u)$):
$$I'(x) = \frac{1}{\sigma}\varphi\!\left(\frac{x + a}{\sigma}\right) - \frac{1}{\sigma}\varphi\!\left(\frac{x - a}{\sigma}\right),$$
$$I''(x) = -\frac{x + a}{\sigma^3}\varphi\!\left(\frac{x + a}{\sigma}\right) + \frac{x - a}{\sigma^3}\varphi\!\left(\frac{x - a}{\sigma}\right).$$
At the centre of the trail ($x = 0$), since $\varphi(-u) = \varphi(u)$:
$$I''(0) = -\frac{2a}{\sigma^3}\,\varphi\!\left(\frac{a}{\sigma}\right).$$
Notice that without normalization, $|I''(0)|$ shrinks like $\sigma^{-3}$ as $\sigma$ grows, so small $\sigma$ would always dominate. Multiplying by $\sigma^2$ (Lindeberg's scale normalization) gives:
$$s_\sigma(0) = \sigma^2 |I''(0)| = \frac{2a}{\sigma}\,\varphi\!\left(\frac{a}{\sigma}\right) = 2 u\,\varphi(u), \qquad \text{where } u = \frac{a}{\sigma}.$$
To find where $s_\sigma(0)$ peaks as a function of $\sigma$, differentiate $g(u) = 2u\,\varphi(u)$ with respect to $u$:
$$g'(u) = 2\varphi(u) + 2u\,\varphi'(u) = 2\varphi(u) - 2u^2\varphi(u) = 2\varphi(u)(1 - u^2).$$
Setting $g'(u) = 0$ for $u > 0$ gives $u = 1$, i.e. **$\sigma = a$**! Thus the six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ px are tuned to half-widths from $1$ to $12$ px (strokes $2$ to $24$ px wide).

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

**Exercises:**
1. Verify that $g''(1) < 0$ for $g(u) = 2u\,\varphi(u)$, confirming that $u = 1$ is indeed a maximum and not a minimum.
2. Why does the ratio $1 - |\lambda_2|/|\lambda_1|$ equal $0$ at the centre of a perfectly circular dot?

**Going further / potential improvements.**
- *$\gamma$-normalized derivatives ($\sigma^{2\gamma}$)*: Lindeberg showed that for ridges vs. edges, choosing $\gamma = 3/4$ ($\sigma^{1.5}|I''|$) rather than $\gamma = 1$ ($\sigma^2|I''|$) avoids favouring overly wide blurs on noisy ramps; testing $\gamma \in [0.75, 1.0]$ on textured ski maps could sharpen thin dashed trails.

### 13.2 CFAR normalization and non-maximum suppression

A global threshold fails when half the photo is in shadow. Borrowing the radar idea of a **constant false-alarm rate** (CFAR), the strength is divided by its own local level:

$$
R_{\mathrm{rel}}(x, y) = \frac{s(x, y)}{\mu_s(x, y) + \text{abs\_floor}}, \qquad \text{abs\_floor} = 2.0,
$$

where $\mu_s$ is a box mean of $s$ over a radius of 1/30 of the longer side (`local_radius_frac`). The floor keeps flat regions, where $\mu_s \approx 0$, from turning noise into ridges.

**Non-maximum suppression** then keeps only the crest: a pixel survives if its raw strength is at least that of its two neighbours across the line, the neighbours one step along $\pm(\operatorname{round}\cos\theta, \operatorname{round}\sin\theta)$; the stored value is the relative strength. The strong threshold is $R_{\mathrm{rel}} \ge 1.6$ (`rel_strong`), the weak (linking) threshold 0.75 of it (`weak_ratio`).

### 13.3 Forest texture and the orientation coherence

Painted forests are a field of short ridges in every direction, whereas trails are long and consistently oriented. With $\theta_q$ the ridge normal at pixel $q$ and $w_q$ its strength, the **coherence** of a neighbourhood is

$$
\mathrm{coh} = \frac{\left\| \sum_q w_q\,(\cos 2\theta_q,\ \sin 2\theta_q) \right\|}{\sum_q w_q} \in [0, 1].
$$

The angle is *doubled* because a line's normal is defined only up to sign: $\theta$ and $\theta + \pi$ describe the same line and must reinforce, not cancel (that is the structure tensor in disguise). `compute` can mask regions with ridge density above 0.13, coherence below 0.58 and a thickness of at least 2.8 % of the side as "tree" (`tree_density`, `tree_coherence`, `tree_min_dim`), but **this mask is off by default** (`enable_tree_mask: false`) and is never applied to ski maps, where the colour classes of §12.3 replace ridge evidence altogether. (An earlier ski-specific detector with its own thresholds is described in the History chapter.)

## 14. Morphology: distance, thinning and simplification

### 14.1 Distance transforms

The **distance transform** gives every foreground pixel its distance to the nearest background pixel. It answers three questions at once: how wide is this stroke (twice the value on its medial axis), where is its centre (the ridge of the distance map), and is a pixel near something thick (dilate the "thick" set by the distance).

`trace.rs` uses the **chamfer 3-4** approximation (`chamfer_edt`): two raster passes, forward then backward, each pixel taking the minimum over its already-visited neighbours of their distance plus 3 (orthogonal step) or 4 (diagonal step), divided by 3 at the end. `band.rs`, `map_region.rs` and the phone's extractors use an exact Euclidean distance transform where the stroke width must be precise.

### Math Room: How far off is chamfer 3-4?

The chamfer 3-4 distance transform approximates Euclidean distance on a grid using only integer weights: $3$ for an orthogonal step, $4$ for a diagonal step, divided by $3$ at the end. How accurate is it across all directions?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $(\Delta x, \Delta y)$ | grid offset from a foreground pixel to the nearest background pixel |
| $\theta \in [0, 45°]$ | angle of the offset, with $\tan\theta = |\Delta y|/|\Delta x|$ |
| $d_{\text{chamfer}}$ | chamfer 3-4 distance $(3\cdot\text{orth} + 4\cdot\text{diag})/3$ |
| $d_{\text{Euc}}$ | true Euclidean distance $\sqrt{\Delta x^2 + \Delta y^2}$ |

```text
  Grid steps for (dx, dy) = (3, 1):
    (0,0) ---> (1,0) ---> (2,0) ---> (3,1)
           +3         +3         +4         total = 10, /3 = 3.333
    True Euclidean = sqrt(3^2 + 1^2) = sqrt(10) = 3.162  (+5.41%!)
```

**Step-by-step derivation.** By 8-fold symmetry of the square grid, we only need to check the first octant $|\Delta x| \ge |\Delta y| \ge 0$, so $\theta \in [0, 45°]$. To reach $(\Delta x, \Delta y)$ from $(0, 0)$ using only orthogonal steps (cost $3$) and diagonal steps (cost $4$), the cheapest path takes $|\Delta y|$ diagonal steps and $|\Delta x| - |\Delta y|$ orthogonal steps:
$$d_{\text{chamfer}} = \frac{3(|\Delta x| - |\Delta y|) + 4|\Delta y|}{3} = |\Delta x| + \frac{1}{3}|\Delta y|.$$
Divide by the true Euclidean length $d_{\text{Euc}} = \sqrt{\Delta x^2 + \Delta y^2}$ and substitute $\cos\theta = |\Delta x|/d_{\text{Euc}}$ and $\sin\theta = |\Delta y|/d_{\text{Euc}}$:
$$R(\theta) = \frac{d_{\text{chamfer}}}{d_{\text{Euc}}} = \cos\theta + \frac{1}{3}\sin\theta, \qquad \theta \in [0, 45°].$$
Let's find the extrema of $R(\theta)$:
- At $\theta = 0°$ (purely horizontal/vertical): $R(0°) = 1.0000$ (exact).
- At $\theta = 45°$ (purely diagonal): $R(45°) = \frac{1}{\sqrt{2}} + \frac{1}{3\sqrt{2}} = \frac{4}{3\sqrt{2}} \approx \mathbf{0.9428}$ ($-5.7\,\%$ underestimate).
- Interior extremum: $R'(\theta) = -\sin\theta + \tfrac{1}{3}\cos\theta = 0 \implies \tan\theta = \tfrac{1}{3}$ ($\theta \approx 18.43°$). There $\cos\theta = 3/\sqrt{10}$ and $\sin\theta = 1/\sqrt{10}$, so:
$$R_{\max} = \frac{3}{\sqrt{10}} + \frac{1}{3\sqrt{10}} = \frac{10}{3\sqrt{10}} = \sqrt{1 + \frac{1}{9}} \approx \mathbf{1.0541} \quad (+5.4\,\%\text{ overestimate}).$$
So chamfer 3-4 is guaranteed to stay within $[-5.7\,\%, +5.4\,\%]$ of the true Euclidean distance in every direction. That is plenty accurate for ordering pixels during thinning, though `band.rs` and `map_region.rs` use an exact Euclidean distance transform when measuring stroke widths.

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

**Exercises:**
1. Check the maximum relative error of chamfer 1-1 (chessboard distance, weights $1$ and $1$) and chamfer 5-7-11 (which adds knight's-move steps of weight $11$).
2. Why does `chamfer_edt` initialize `INF = u32::MAX / 4` instead of `u32::MAX`?

**Going further / potential improvements.**
- *Exact 1D separable EDT (Felzenszwalb & Huttenlocher)*: computes exact squared Euclidean distance in $O(WH)$ using two 1D lower-envelope passes, eliminating the $5.7\,\%$ bias completely if `trace.rs` ever needs exact local radii.

![Morphology on a small mask: the mask, its distance transform, an opening that removes thin text strokes, a closing that seals pinholes, and the Zhang–Suen skeleton with RDP per branch (ε = 2 px).](assets/morphology_thinning.png)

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

Why can't a parallel thinning algorithm delete every eligible boundary pixel in one single pass? And how does splitting into two half-passes (south-east, then north-west) save a two-pixel-thick line from vanishing?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $p_1$ | centre foreground pixel under test |
| $p_2, \dots, p_9$ | 8-neighbours of $p_1$ ordered clockwise from north ($p_2$) |
| $B(p_1)$ | count of foreground neighbours $\sum_{k=2}^9 p_k$ |
| $A(p_1)$ | count of $0 \to 1$ transitions around the 8-ring |

```text
  2-pixel vertical line (all X's are foreground):
    Pass 1 (all at once):   Split Pass 1 (SE: p2*p4*p6=0 & p4*p6*p8=0):
      . X X .                 . X X .  Left: p4=1, p6=1, p2=1 -> KEPT
      . X X . -> ALL GONE!    . X X .  Right: p4=0 (east) -> DELETED
      . X X .                   . X X .      Result: clean 1-px line!
```

**Why one parallel pass fails.** Consider a vertical stripe two pixels wide. Every pixel in the left column has $B = 5$, $A = 1$, and an empty west neighbour ($p_8 = 0$). By symmetry, every pixel in the right column also has $B = 5$, $A = 1$, and an empty east neighbour ($p_4 = 0$). If a parallel algorithm evaluates both columns simultaneously and deletes every pixel with $A = 1$ and $2 \le B \le 6$, **both columns vanish at once**, erasing the entire road!

**How the split fixes it.** Zhang–Suen splits each iteration into two directional sub-iterations:
- **Sub-iteration 1** requires $p_2 p_4 p_6 = 0$ and $p_4 p_6 p_8 = 0$, which means *at least one* of the east ($p_4$) or south ($p_6$) neighbours must be background (or both north and west are, i.e. a south-east boundary). On our 2-pixel vertical stripe, the **right** column has $p_4 = 0$ and is deleted, while the **left** column has $p_2 = p_4 = p_6 = 1$ (interior on N, E, S) and is **protected**.
- **Sub-iteration 2** requires $p_2 p_4 p_8 = 0$ and $p_2 p_6 p_8 = 0$, peeling only from the **north-west** side. By the time sub-iteration 2 runs, the right column is already gone, so the left column now sees $B = 3$ and $p_4 = 0$, but wait: $p_2 = p_6 = 1$, wait—on a vertical 1-px line, $p_2=1, p_6=1, p_4=0, p_8=0$, so $A(p_1) = 2$ (two separate runs: north and south), which **protects** the 1-px spine forever!

Its one known quirk is that a 2-pixel-thick diagonal staircase can lose a corner pixel; the tracer tolerates this because junction clustering groups nearby branch pixels anyway.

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

**Exercises:**
1. Construct a $3\times 3$ neighbourhood where $B(p_1) = 3$ and $A(p_1) = 1$, and another where $B(p_1) = 3$ and $A(p_1) = 2$. Which one is safe to delete?
2. Why does `thin` in `src/trace.rs` skip pixels with $\le 1$ foreground neighbours?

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

A traced edge is hundreds of pixel steps. RDP keeps only the points that matter: for a chain $\mathbf{q}_0, \dots, \mathbf{q}_n$, find the interior point farthest from the chord $\overline{\mathbf{q}_0\mathbf{q}_n}$,

$$
d_{\max} = \max_{1 \le i < n} \frac{\bigl|(y_n - y_0)\,x_i - (x_n - x_0)\,y_i + x_n y_0 - y_n x_0\bigr|}{\|\mathbf{q}_n - \mathbf{q}_0\|_2}.
$$

If $d_{\max} > \varepsilon$, split there and recurse on both halves; otherwise replace the chain by its chord. The result is within $\varepsilon$ of every original point (by induction: each kept chord is within $\varepsilon$ of the points it replaced). Worst case $O(n^2)$, typically $O(n\log n)$. With $\varepsilon = 0.8$ px a 300-pixel curved run becomes a few dozen vertices without visible change.

## 15. Bridging the gaps

Labels, badges and icons punch holes in trails; a thinned skeleton is therefore a forest of fragments. `src/solve.rs` reconnects them, carefully: a bridge must look like a trail that was *hidden*, not invent a trail that never existed.

### 15.1 A cost field

Every pixel gets a walking cost:

$$
c(\mathbf{x}) = \begin{cases}
1.3, & \text{on a lift line},\\
\min\!\bigl(3.5,\ \tfrac{1}{0.15 + p(\mathbf{x})}\bigr), & \text{where the path probability } p(\mathbf{x}) \ge 0.25,\\
1.6, & \text{inside a ski run ribbon},\\
2.0, & \text{in an open area (plaza, lawn on a park map)},\\
2.2, & \text{on text or a badge},\\
8.5, & \text{on background},\\
\infty, & \text{excluded (outside the map, tree mask)}.
\end{cases}
$$

### 15.2 Searching from every loose end

Each dead end $e$, with outward unit tangent $\hat{\mathbf{u}}$, runs a Dijkstra search over 8-connected pixels, path cost $\sum_k c(\mathbf{x}_k)\,\|\mathbf{x}_k - \mathbf{x}_{k-1}\|$, bounded by a length budget of 8 stroke widths, at least 32 px and at most 95 px (135 px when the gap is text: `max_bridge_width_factor`, `min_bridge_length_px`, `max_bridge_length_px`, `text_bridge_length_px`), and by 32 768 expansions. A landing on another fragment becomes a candidate bridge if it passes four gates:

1. **Direction cone**: the landing lies within 38° of $\hat{\mathbf{u}}$ (`max_angle_deviation_deg`).
2. **Efficiency**: cost per pixel of length at most 4.8 (`max_cost_per_px`): bridges over empty background fail.
3. **Style compatibility**: both sides are lifts or both are not, with compatible levels, ink $\Delta E_{76} \le 26$ and width ratio $\le 2.8$; or a short **T-junction** snap where the bridge crosses into a wide ski ribbon roughly perpendicularly ($|\sin| \ge 0.35$ between bridge and target, cost per pixel $\le 3.5$).
4. **No riding alongside**: a bridge that runs parallel (alignment $> 0.707$) along a stroke of incompatible style is rejected; crossing it nearly perpendicularly is allowed.

On park maps every walkway is the same unpainted class, so the style gates are relaxed ($\Delta E \le 60$, width ratio $\le 6$), bridges may reach 40 widths or 14 % of the longer side, and dead ends may snap up to 2.5 % of it.

### 15.3 Kruskal on the candidates

Candidates are sorted by cost per pixel and accepted greedily with a **union–find** structure, exactly as in Kruskal's minimum spanning tree algorithm: a bridge is taken only if it joins two *different* components. The result adds no cycles, so bridging can never create a phantom loop that shortcuts a route, and the cheapest plausible connection wins whenever two would join the same pair. A landing in the interior of an edge splits that edge at the nearest arc-length point.

### Math Room: Why Kruskal's greedy forest is optimal here

After the geometric and style gates filter out implausible bridges, `src/solve.rs` sorts all surviving candidate bridges by cost per pixel and accepts them greedily whenever they connect two different components. Why is this simple greedy loop guaranteed to find the globally cheapest cycle-free reconnection?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $G = (V, E)$ | candidate graph: vertices $V$ = trail components, edges $E$ = valid bridges |
| $w(e) > 0$ | cost per pixel of candidate bridge $e \in E$ |
| $F \subseteq E$ | spanning forest of $G$ (cycle-free set of bridges) |
| $(S, V \setminus S)$ | a *cut*: partition of components into two non-empty subsets |

```text
  Component A          Component B
  [ dead end ]--e1(2.1)-->[ trail ]  <-- cheapest across cut: in MSF!
  [ dead end ]--e2(3.8)-->[ trail ]  <-- rejected (same component now)
```

**Step-by-step proof (the Cut Property).** Suppose we sort candidate bridges $e_1, e_2, \dots, e_m$ in non-decreasing order of cost $w(e_1) \le w(e_2) \le \dots \le w(e_m)$, and accept $e_k$ iff its endpoints lie in different union–find components.

Claim: **every edge $e_k$ accepted by Kruskal's algorithm belongs to some Minimum Spanning Forest (MSF)** of the candidate graph $G$.
1. At the moment $e_k = (u, v)$ is considered, let $S$ be the set of components currently in $u$'s union–find tree. Since $e_k$ is accepted, $v \notin S$, so $e_k$ crosses the cut $(S, V \setminus S)$.
2. No earlier edge $e_j$ ($j < k$) crossed this cut (otherwise $u$ and $v$ would already be connected, or $e_j$ would have been in $S$'s tree). Therefore, $e_k$ is a **minimum-weight edge crossing the cut $(S, V \setminus S)$**.
3. Now take *any* MSF $T^\star$ that does not contain $e_k$. Because $T^\star$ spans the same connected components as $G$, adding $e_k$ to $T^\star$ creates a cycle containing at least one other edge $e'$ that also crosses the cut $(S, V \setminus S)$. Since $e_k$ is minimum across the cut, $w(e_k) \le w(e')$. Swapping $e'$ out for $e_k$ gives a new spanning forest $T^\star - e' + e_k$ with total cost $\le w(T^\star)$, so it is also an MSF!

By induction, the final forest $F$ has the **minimum possible total cost** among all cycle-free sets of bridges joining the same components. Note the subtle boundary: the geometric gates (direction cone $\le 38°$, length budget, style compatibility) are applied *before* sorting, so optimality holds over the *candidate graph* that the gates allow.

**Worked example.** Suppose components $\{1, 2, 3\}$ have four valid bridges: $(1,2)$ cost $1.8$, $(2,3)$ cost $2.2$, $(1,3)$ cost $2.9$, and another $(1,2)$ cost $3.4$. Sorting gives $1.8, 2.2, 2.9, 3.4$. Kruskal accepts $(1,2)$ ($1.8$) and $(2,3)$ ($2.2$), then skips $(1,3)$ ($2.9$) and $(1,2)$ ($3.4$) because `find(1) == find(3) == find(2)`. Total cost: $4.0$, cycle-free.

**In the codebase (Rust).** [`DisjointSet`](file:///home/alex/Documents/trailgraph/src/solve.rs#L586-L616) in `src/solve.rs` implements union–find with path compression:

```rust
// src/solve.rs
fn union(&mut self, left: u32, right: u32) -> bool {
    let root_left = self.find(left);
    let root_right = self.find(right);
    if root_left == root_right {
        return false;
    }
    self.parent[root_left as usize] = root_right;
    true
}
```

**Exercises:**
1. Why is it critical that bridging produces a *forest* (no cycles) rather than accepting every bridge under cost $4.8$?
2. What happens to the time complexity of `find` if path compression (the second `while` loop in `DisjointSet::find`) is removed?

**Going further / potential improvements.**
- *Union by rank*: adding a small `rank: Vec<u8>` array to `DisjointSet` alongside path compression guarantees $O(\alpha(V))$ amortized time per operation even in adversarial merge orders.
- *Controlled cycle closure*: real trail networks *do* have loops broken by labels; allowing a second pass of very high-confidence bridges (e.g. cost/px $< 2.5$ across text masks) between vertices whose current graph distance is $> 3\times$ the bridge length could restore genuine loops without inventing shortcuts.

### 15.4 On the phone

`snapDeadEnds` and `bridgeComponents` in `web/js/skeleton-graph.js` are the same two passes in simplified form: a dead end snaps onto a road just across a gap ($\max(12, 2.5w)$ px), then components are joined by bounded bridges, shortest first, Kruskal-style, up to 5 % of the longer side (park boards: snaps 2.5 %, bridges 14 %, but bridges longer than 5 % must face along the walkway within 38°).

## 16. CV, VLM, or both

### 16.1 What each is good at

| | classical CV | vision-language model (VLM) |
|---|---|---|
| finds paths | yes, pixel-accurate | badly: coarse polylines, invented shortcuts |
| finds places | as *boxes*: labels, badges, pictograms | yes, but positions tens to hundreds of px off, often on a guessed grid |
| reads text | no | yes, Japanese included, when the text is large |
| runs offline | always | only with a reachable model server |
| cost | milliseconds to seconds | 20–60 s per request on a local GPU |

TrailGraph's answer is a **hybrid**: positions from the image, reading from the VLM. A small local model (the default is `gemma-3-12b-it-Q4_K_M`, served by llama-server at the address in `DEFAULT_VLM_URL`, `src/plan.rs`) reads Japanese labels well when it sees them large, but cannot localize them: asked for `[x, y]` over a whole signboard, it returns coarse, often grid-shaped guesses and invents labels it cannot read.

### 16.2 Label strips (`src/map_labels.rs`)

1. **Label boxes.** Inside the map's label area, label ink is dark and near-neutral relative to its surroundings. Glyph-sized ink components are grouped into words by a dilation of about one glyph gap; each word's bounding box is a candidate label. Sizes scale with the image (reference: 1024 px longer side).
2. **Strips.** Candidates are cropped with context, enlarged, and stacked into strips of six numbered rows, 896 px wide: one VLM image tile. One row per crop keeps the answers aligned with the rows; a free-form contact sheet did not (Gemma renumbered and skipped cells).
3. **Reading.** Each strip is one request returning `{"rows": [{"row", "text", "name_en", "category"}]}`; rows without legible text come back empty and are dropped. Each POI is placed at the centre of its label box: exactly where the text is.

Ski maps add two more strip passes: **pictograms** (`read_pictograms`, one word from a fixed list per row: toilet, restaurant, first aid, parking, lift station…) and **run badges** (`read_ski_badges`, the number on each badge). On a park board the label-first approach gave 25 routable POIs where the whole-image prompt gave 8–10. Every strip is one request, which is why a ski board on a phone takes minutes, and why scans run as background jobs (§22.4).

### 16.3 One coordinate space per reply

When the VLM *is* asked for positions (the whole-image plan, Refresh VLM), `detect_coord_space` picks one space for all points of the reply (§4), never mixing $[0, 1]$ floats and $[0, 1000]$ integers point by point; ambiguous single values are the classic way to get half the places in the top-left corner.

![VLM sanitizing. Left: `sanitize_plan_pois` drops POIs on a regular lattice of guessed positions, POIs outside the map artwork and duplicate labels. Right: `detect_coord_space` decides one coordinate space per reply.](assets/vlm_sanitize.png)

### 16.4 Sanitizing what comes back

`sanitize_plan_pois` (`src/plan.rs`) removes three kinds of fabrication from POIs in UV space:

- **Lattices.** A model that cannot localize often places POIs on a regular grid. POIs whose coordinates fall on a few shared lattice lines (within 0.002 UV), with a regular step that may skip up to 4 steps between occupied columns or rows, are dropped (`grid_pattern`). The skip tolerance came from Niseko, where Refresh VLM read the stretched rectified PNG and produced a grid of park words with one column missing, which escaped the first detector.
- **Outside the map.** POIs outside the detected artwork (title banner, tables, margins) are dropped when a map region was found (`outside_map`).
- **Duplicates.** Same-name POIs closer than 0.03 UV are one place; fragmentary labels are merged (`duplicates`).

The counts come back in the scan reply, and the scan sheet shows them ("10 VLM POIs dropped (1 outside the map, 8 on a guessed grid, 1 duplicates)").

### 16.5 War story: `<think>` blocks inside JSON

Modern open-weight models often "think out loud" before answering: a `<think> … </think>` section, then the JSON. Worse, the thinking frequently *drafts* the answer, braces and all: `<think>The first label might be {"name": "Lodge"... no, that is the toilet</think>{"pois": [...]}`. Any parser that takes "the first `{`" now parses the draft.

TrailGraph's defence is layered, and honest about its limits:

1. **Don't let it think.** Every request carries `"reasoning": {"effort": "none"}` (`VLM_REASONING_EFFORT` in `src/plan.rs`), and the temperature is 0.1. With llama-server and Gemma 3 this produces bare JSON.
2. **Take the first *balanced* object.** `parse_json_payload` strips Markdown code fences, then `extract_first_json_object` scans from the first `{` counting brace depth while respecting strings and escapes, and parses the first complete object. Prose before or after the JSON is ignored.
3. **Repair truncation.** Replies are capped at 2048 tokens; a long POI list can stop mid-object. `repair_truncated_json` walks the text with an explicit **LIFO stack** of open delimiters and string state, remembers the last safe checkpoint after a complete value, cuts there, and closes the open delimiters in reverse order.
4. **Salvage complete objects.** If that still fails, `recover_complete_poi_objects` collects every complete `{…}` POI object it can find and returns `{"pois": [...]}`.

What is *not* there is a `<think>` stripper: if a model ignores `effort: none` and drafts braces in its thinking, step 2 parses the draft (and it usually fails validation, after which steps 3–4 salvage what they can). Stripping `<think>…</think>` before step 2 is the obvious hardening if a reasoning model becomes the default.

> **Under the Hood.** Coordinate parsing accepts `x`/`y` keys or `coords` / `xy` / `position` arrays (`extract_raw_xy_from_entry`). A VLM failure never passes silently: a reply whose stages were on but whose `vlm_status` is not `live` or `fixture` (for example `offline_cv_only`) is reported in the scan sheet and status line as "saved CV-only · … VLM failed on the backend" and logged with `console.error`; History cards mark it "VLM failed · CV only". The standalone scan names the endpoint in its errors ("VLM endpoint unreachable at …", "returned HTTP 500", "replied without usable JSON").

\newpage

# Part IV. Graphs and routing

## 17. A property graph in RelateDB

### 17.1 The model

A **property graph** has nodes and directed relationships, each with a label (type) and arbitrary key–value properties. A trail network is one almost by definition: junctions are nodes, path segments are relationships, and a place is a node linked to the junction where it meets the paths. TrailGraph stores every map in **RelateDB**, an embedded graph database (one file, `trailgraph.rl`, no server process) queried in **Cypher**.

Each uploaded map gets a unique `map_id` (for example `map-1796604890-1`), stamped on its nodes and relationships as both `map_id` and the older `scn` ("scenario"), so maps are isolated from each other and from the built-in demo scenarios (`park`, `ski`, `forest`, `subway`).

**Node labels.**

- `:MapRecord {id, map_id, name, map_type, created_at, image_width, image_height, center_lat, center_lon, min_lat, max_lat, min_lon, max_lon, transform_json, image_path, vlm_status, source, node_count, poi_count, edge_count}`, plus, for a rectified map, `original_image_path, original_width, original_height, original_model_json`.
- `:Junction {id, name, kind: 'junction', lat, lon, px_x, px_y, split, scn, map_id, hidden: true, goal: false}`; `split: true` marks junctions created by snapping a POI onto an edge.
- `:POI {id, name, name_en, kind, category, lat, lon, px_x, px_y, scn, map_id, hidden: false, goal, snapped}`.
- The demo scenarios also use `:GPS` (`id: 'user'`) and `:Exit`.

**Relationship types.** Walkable ones (`TRAVERSABLE_RELATIONSHIP_TYPES` in `src/graph/proximity.rs`) are `PATH`, `PATH_TO`, `SNAPPED_TO`, `LIFT_TO`, `SKI_RUN` and `EXIT_TO`. Every path edge carries `{id, mid, dist_m, distance_m, length_m, kind, path_type, grade, line_style, extraction, difficulty, step_free, source, scn, map_id, color, bridged, confidence, bidirectional}`.

- `(:Junction)-[:PATH_TO]->(:Junction)`: roads, walkways, trails (`path_type` `road`, `walkway`, `hiking_trail`; dashed strokes become trails), stored **in both directions** (a forward edge and a `-rev` edge with the `mid` vertex list reversed).
- `(:Junction)-[:SKI_RUN]->(:Junction)`: runs, both directions, `difficulty` `beginner` / `intermediate` / `expert`.
- `(:Junction)-[:LIFT_TO]->(:Junction)`: lifts, **one direction only**, uphill. On the image "up" is assumed to be uphill: `merge.rs` swaps a lift's ends so that it runs from the larger image $y$ to the smaller (`orient_lifts_by_image_y`). Lifts are `difficulty: 'easy'`, `color: '#F97316'`, `bidirectional: false`.
- `(:POI)-[:SNAPPED_TO]->(:Junction)`: `{dist_m, snap_px, difficulty: 'easy', step_free: true, source: 'merge', …}`, plus a pair of `PATH_TO` edges of kind `poi_snap` so that routers that only follow `PATH_TO` still reach the place. Routing and Cypher patterns traverse `SNAPPED_TO` in both directions.
- `:NEAR {distance_m, near_kind, radius_m}`: **not walkable**. A spatial fact ("this POI is 34 m from that junction"), rebuilt for the whole map whenever its graph changes: each POI to its nearest path nodes within 120 m, and each dead end to up to 3 nearest path nodes it is *not* already joined to, which exposes remaining gaps in the extracted network to queries. Every router and map reader excludes `:NEAR`.

> **Under the Hood.** RelateDB 1.5 rejects nested lists of maps in relationship properties (`InvalidPropertyValueType`), so intermediate polyline vertices (`mid`) are stored as a flat float list `[lat0, lon0, lat1, lon1, …]`; the decoders in `graph/types_and_helpers.rs` and `graph/routing.rs` read both that and the legacy `[{lat, lon}, …]` form. `Database::open` holds a file lock on `trailgraph.rl`, so each test suite and server instance uses its own `DATA_DIR`. Queries go through relate 1.2's `Connection::query` / `query_with_params` (not `.run`).

### 17.2 Cypher vs SQL vs adjacency lists

The same question three ways: *for every pair of places on this map, how many walkable hops apart are they?*

**Cypher** (the drawer's `Shortest Path` preset, verbatim):

```sql
MATCH (a:POI {map_id: $map_id}), (b:POI {map_id: $map_id})
WHERE a.id <> b.id
MATCH p = shortestPath(
  (a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO|PATH*1..30]-(b)
)
RETURN a.name AS from_poi, b.name AS to_poi, length(p) AS hops
LIMIT 5
```

On the Togakushi scratch map it answers in milliseconds: Lodge → Toilet 16 hops, Lift 5 bottom → Toilet 21. Written without `shortestPath`, as `MATCH p = (a)-[…*1..30]-(b)`, the same pattern asks for *every* path of up to 30 hops, and their number grows exponentially with the hop limit on a network with loops: on the same map that query did not finish in two minutes. Variable-length patterns are a convenience, not an algorithm.

**SQL** (nodes and edges as tables, a recursive common table expression; one start node at a time):

```sql
WITH RECURSIVE reach(node_id, hops) AS (
  SELECT e.to_id, 1 FROM edges e
   WHERE e.from_id = :start
     AND e.type IN ('PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO')
  UNION
  SELECT e.to_id, r.hops + 1 FROM reach r
    JOIN edges e ON e.from_id = r.node_id
   WHERE r.hops < 30
     AND e.type IN ('PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO')
)
SELECT n.name, MIN(r.hops) AS hops FROM reach r
  JOIN nodes n ON n.id = r.node_id
 WHERE n.label = 'POI' GROUP BY n.name;
```

(`UNION` without `ALL` stops re-visiting identical `(node, hops)` rows, but the recursion still explores by hop count rather than settling each node once; a production version would keep a visited table.)

**Adjacency lists** (what the router builds in memory): `HashMap<NodeId, Vec<(NodeId, EdgeId, f64)>>`, filled once per request from the graph rows, then a breadth-first or Dijkstra loop.

| | Cypher | SQL | in-memory adjacency |
|---|---|---|---|
| expresses paths | natively (`*1..30`, `shortestPath`) | recursive CTE, verbose | in code |
| variable-length patterns | one line | one CTE per pattern | a loop |
| weights and rules | `CALL` a procedure, or post-filter | possible, slow | trivial: any predicate |
| ad-hoc questions by a user | yes: the drawer | yes, but no graph vocabulary | no |
| speed for routing | fine for hops | poor | best |

TrailGraph uses each where it is strongest: Cypher for storage, for ad-hoc questions and for the drawer's presets; in-memory adjacency lists with Dijkstra for weighted routing with rules (§19), also reachable from Cypher as `CALL trailgraph.route_from_gps(...)`. Note that Cypher's `shortestPath` counts **hops**, not metres: two long segments beat three short ones. The weighted route is the procedure's job.

## 18. Snapping places onto paths

### 18.1 The perpendicular foot

For a place at $\mathbf{q}$ and a segment $\overline{\mathbf{p}_k\mathbf{p}_{k+1}}$, the nearest point of the segment is

$$
t^\star = \operatorname{clamp}\!\left(\frac{(\mathbf{q} - \mathbf{p}_k)\cdot(\mathbf{p}_{k+1} - \mathbf{p}_k)}{\|\mathbf{p}_{k+1} - \mathbf{p}_k\|^2},\ 0,\ 1\right), \qquad \mathbf{x}^\star = \mathbf{p}_k + t^\star(\mathbf{p}_{k+1} - \mathbf{p}_k).
$$

### Math Room: Proof that the clamp is right

Given a place $\mathbf{q}$ and a line segment from $\mathbf{p}_k$ to $\mathbf{p}_{k+1}$, we project $\mathbf{q}$ onto the infinite line through the segment and then clamp the parameter $t$ to $[0, 1]$. Why does clamping always give the exact closest point on the finite segment?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $\mathbf{p}_k,\ \mathbf{p}_{k+1} \in \mathbb{R}^2$ | start and end points of the $k$-th polyline segment |
| $\mathbf{d} = \mathbf{p}_{k+1} - \mathbf{p}_k$ | segment direction vector |
| $\mathbf{q} \in \mathbb{R}^2$ | query point (POI or GPS position) |
| $t \in \mathbb{R}$ | position along the line: $\mathbf{x}(t) = \mathbf{p}_k + t\,\mathbf{d}$ |
| $t_0,\ t^\star$ | unconstrained minimizer on the line, and clamped minimizer on $[0, 1]$ |

```text
  Case 1: 0 <= t_0 <= 1         Case 2: t_0 > 1 (past endpoint)
        q                             q
        | (perpendicular)              \
        v                               \  closest on segment is p_{k+1}
  p_k---*-------p_{k+1}         p_k------p_{k+1} - - - o (t_0 > 1)
       t*=t_0                          t*=1
```

**Step-by-step derivation.** Minimizing the Euclidean distance $\|\mathbf{x}(t) - \mathbf{q}\|$ is equivalent to minimizing its square:
$$g(t) = \|\mathbf{p}_k + t\mathbf{d} - \mathbf{q}\|^2 = \bigl(t\mathbf{d} - (\mathbf{q} - \mathbf{p}_k)\bigr) \cdot \bigl(t\mathbf{d} - (\mathbf{q} - \mathbf{p}_k)\bigr).$$
Expanding the dot product gives a **convex quadratic** in $t$ (provided $\|\mathbf{d}\|^2 > 0$):
$$g(t) = \|\mathbf{d}\|^2 t^2 - 2\bigl(\mathbf{d} \cdot (\mathbf{q} - \mathbf{p}_k)\bigr)\,t + \|\mathbf{q} - \mathbf{p}_k\|^2.$$
Differentiate and set $g'(t) = 0$ to find the unconstrained minimum on the infinite line:
$$g'(t) = 2\|\mathbf{d}\|^2 t - 2\,\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_k) = 0 \implies t_0 = \frac{\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_k)}{\|\mathbf{d}\|^2}.$$
At $t_0$, $g'(t_0) = 2\mathbf{d}\cdot(\mathbf{x}(t_0) - \mathbf{q}) = 0$, which says the residual vector $\mathbf{q} - \mathbf{x}(t_0)$ is **perpendicular** to the segment $\mathbf{d}$—hence "perpendicular snapping".

Now restrict $t$ to the closed interval $[0, 1]$. Because $g''(t) = 2\|\mathbf{d}\|^2 > 0$, $g(t)$ is strictly decreasing on $(-\infty, t_0]$ and strictly increasing on $[t_0, +\infty)$. Therefore:
- if $t_0 \in [0, 1]$, the global minimum $t_0$ is already in $[0, 1]$;
- if $t_0 < 0$, $g(t)$ increases across all of $[0, 1]$, so its minimum on $[0, 1]$ is at $t^\star = 0$ ($\mathbf{p}_k$);
- if $t_0 > 1$, $g(t)$ decreases across all of $[0, 1]$, so its minimum on $[0, 1]$ is at $t^\star = 1$ ($\mathbf{p}_{k+1}$).

In all three cases, $t^\star = \operatorname{clamp}(t_0, 0, 1)$. If the segment is degenerate ($\|\mathbf{d}\|^2 < 10^{-9}$), we take $t^\star = 0$.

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

**Exercises:**
1. Show that if $t_0 = 0.4$, the vector $\mathbf{q} - \mathbf{x}^\star$ has zero dot product with $\mathbf{d}$, whereas if $t_0 = 1.3$ ($t^\star = 1$), $(\mathbf{q} - \mathbf{x}^\star)\cdot \mathbf{d} > 0$.
2. Why does the code check `len_sq < 1e-9` before dividing?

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

## 19. Shortest paths with rules

### 19.1 Dijkstra

The weight of an edge is its length in metres (`dist_m`). Dijkstra's algorithm keeps a priority queue of tentative distances, repeatedly settles the closest unsettled node, and relaxes its outgoing edges: $d(v) \leftarrow \min(d(v),\ d(u) + w(u, v))$. With a binary heap it runs in $O((V + E)\log V)$; on a map of a few thousand junctions that is a millisecond.

### Math Room: Why Dijkstra is correct (non-negative weights)

Dijkstra's algorithm is greedy: once it pops a node $u$ from the priority queue, it **never revisits** $u$. Why can't a cheaper path to $u$ show up later? And why does a single negative edge weight break everything?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $s$ | start node |
| $\delta(v)$ | true shortest-path distance from $s$ to $v$ |
| $d(v)$ | current tentative distance stored by Dijkstra |
| $w(x, y) \ge 0$ | edge weight (length in metres) from $x$ to $y$ |

```text
  Settled set S             Unsettled
  [ s ] ----> ... ----> [ x ] ======> [ y ] ----> ... ----> [ u ]
                           ^            ^                     ^
                     d(x) = delta(x)  first unsettled     popped next,
                                      on true path     d(y) <= delta(u)!
```

**Step-by-step proof (by contradiction).**
*Claim*: whenever Dijkstra pops and settles a node $u$, its tentative distance equals its true shortest distance: $d(u) = \delta(u)$.

Suppose the claim is false, and let $u$ be the **very first** node settled with $d(u) > \delta(u)$ (clearly $u \ne s$, since $d(s) = 0 = \delta(s)$).
1. Take any true shortest path $P$ from $s$ to $u$. Since $s$ is settled and $u$ is not yet settled, walk along $P$ from $s$ until you hit the **first unsettled node** $y$ on $P$, and let $x$ be its immediate predecessor on $P$.
2. Because $x$ was settled *before* $u$, and $u$ was the *first* mistake, $x$ was settled with its true distance: $d(x) = \delta(x)$.
3. When $x$ was settled, Dijkstra relaxed edge $(x, y)$, updating $d(y) \le d(x) + w(x, y) = \delta(x) + w(x, y) = \delta(y)$ (since subpaths of shortest paths are shortest paths).
4. Because all edge weights are **non-negative** ($w \ge 0$), the remaining suffix of $P$ from $y$ to $u$ has total cost $\ge 0$, so $\delta(y) \le \delta(u)$.
5. Chaining these inequalities together:
   $$d(y) \le \delta(y) \le \delta(u) < d(u).$$
So at the moment Dijkstra chose to pop $u$, $y$ was sitting in the priority queue with a **strictly smaller** key $d(y) < d(u)$! A min-heap cannot pop $u$ before $y$: contradiction. Therefore no first mistake can exist.

Notice where $w \ge 0$ is essential: in step 4, if a "bonus" edge had negative weight, $\delta(y)$ could be *larger* than $\delta(u)$, so $u$ could legitimately be popped before $y$ and then later be undercut through $y$. That is why TrailGraph uses non-negative lengths (and positive multipliers like $\times 2$ for off-network connectors), never negative bonuses.

**Worked example.** Try $s \to u$ with weight $2$, and $s \to y \to u$ with weights $5$ and $-4$. Dijkstra pops $s$, sees $d(u)=2, d(y)=5$, pops $u$ with $d(u)=2$ and stops—missing the true shortest path $5 + (-4) = 1$!

**In the codebase (Rust).** [`route_with_options`](file:///home/alex/Documents/trailgraph/src/graph/routing.rs#L1047-L1082) in `src/graph/routing.rs` runs Dijkstra with a `BinaryHeap` (`DijkstraState` orders by reversed `cost_meters` so the smallest cost pops first):

```rust
// src/graph/routing.rs
if cost_meters > distances.get(&node_id)
    .copied().unwrap_or(f64::INFINITY) + 1e-6 {
    continue; // stale heap entry
}
for (next_id, edge_index, step_weight) in
    adjacency.get(&node_id).cloned().unwrap_or_default()
{
    let next_cost = cost_meters + step_weight;
    if next_cost < distances.get(&next_id)
        .copied().unwrap_or(f64::INFINITY)
    {
        distances.insert(next_id.clone(), next_cost);
        previous.insert(next_id.clone(), (node_id.clone(), edge_index));
        heap.push(DijkstraState {
            cost_meters: next_cost,
            node_id: next_id,
        });
    }
}
```

**Exercises:**
1. Why does the loop include `if cost_meters > distances[node_id] + 1e-6 { continue; }`? (*Hint*: Rust's `BinaryHeap` has no `decrease_key` operation.)
2. If you want to prefer paved paths over dirt trails by $20\,\%$, should you subtract $20\,\%$ from paved weights or multiply dirt weights by $1.25$? Why?

**Going further / potential improvements.**
- *A\* with haversine heuristic*: for large city-wide graphs, replacing key `cost_meters` with `cost_meters + haversine(next_id, goal_id)` is admissible and consistent (by the triangle inequality), visiting far fewer nodes while guaranteeing the exact same optimal path.

**A\*** is Dijkstra with the key $d(v) + h(v)$, where $h$ is an *admissible* heuristic ($h(v) \le \delta(v, \text{goal})$). The straight-line haversine distance to the goal is admissible for metric edge lengths, and also *consistent* ($h(u) \le w(u, v) + h(v)$ by the triangle inequality), so A\* settles each node once and returns the same route while exploring fewer nodes. The maps are small enough that the server's router stays with plain Dijkstra; the legacy extractor used A\* on the pixel grid (History).

### 19.2 Rules as predicates on edges

Every rule is a predicate that removes edges *before* the search, which keeps Dijkstra's correctness argument intact:

- **Path filter** (Smart Search): `PathFilter { difficulties, path_types, step_free_only }` (`src/graph/path_filter.rs`, parsed from `{"difficulty": [...], "path_type": [...], "step_free": bool}`; mirrored by `edgeMatchesPathFilter` in `web/js/path-filter.js`). Values of one field are alternatives, fields combine with AND; connectors (`SNAPPED_TO`, POI snaps, the GPS connector) always stay.
- **Step-free**: only `step_free: true` edges.
- **Lifts are one-way**: `LIFT_TO` is directed uphill; everything else is traversed both ways.
- `max_difficulty` (older API parameter, still accepted): runs harder than the given level are removed.

### 19.3 Starting from where you are

Your GPS position is almost never on a path. `route_with_options` (`src/graph/routing.rs`) projects it perpendicularly onto the polylines that can actually reach the goal, keeps the **6 nearest** (`ORIGIN_ENTRY_CANDIDATE_LIMIT`), and among those only roads at most **12 m** farther than the nearest (`ORIGIN_ENTRY_SLACK_METERS`), so a route starts on the road beside you, or an equally close one at a corner, never on a farther road reached by a long diagonal. The walk from you to each entry is a temporary `GPS_CONNECTOR` edge weighted **×2** (`OFF_NETWORK_WEIGHT_FACTOR`), so the route prefers joining the network early over cutting across blocks. Dijkstra then picks the best entry by itself. On the Gyoda photo, routes joining more than 25 m beyond the nearest road fell from 88 % to 6 % with the slack rule. The reply carries `total_m`, `snap_m` (the connector) and `nearest_road_m`. The phone's router (`routeStandaloneFromPosition`) applies the same 12 m slack and ×2 weight.

> **Under the Hood.** The weighted route is available three ways: `GET /api/route?scenario=…&lat=…&lon=…&to=…`, the Cypher procedure `CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")` (which keeps `trailgraph.rl` strictly read-only), and on the phone `routeStandaloneFromPosition`. `to` resolves by node id, exact `name` / `name_en`, or substring. `web/js/route-sync.js` re-runs the route as the user moves (debounced), so the line always starts at the puck.

### 19.4 Going anywhere: dropped pins and Stop Route

Not every destination is a saved place. A **long-press** on an empty spot of the map (a right-click with a mouse) drops a **temporary destination pin**, "Dropped Pin", and routes to it at once. Routing to it is the origin problem of §19.3 run at the other end. The pin is projected perpendicularly (§18.1) onto the roads that the origin's own nearby roads can reach, the same rules choose its exits (the nearest one plus any within 12 m of it, at most 6), and the leg from each exit point to the pin is a temporary `DESTINATION_CONNECTOR` edge weighted ×2. With $\mathbf{u}$ the user, $\mathbf{e}_o$ the road entry, $\mathbf{e}_d$ the road exit and $\mathbf{q}$ the pin, Dijkstra minimises

$$
C = 2\,\|\mathbf{u} - \mathbf{e}_o\| + L_{\text{network}}(\mathbf{e}_o \to \mathbf{e}_d) + 2\,\|\mathbf{e}_d - \mathbf{q}\|,
$$

while the distance shown is the unweighted walk, $\|\mathbf{u} - \mathbf{e}_o\| + L + \|\mathbf{e}_d - \mathbf{q}\|$. The weight only decides where to join and leave the paths. Restricting the exits to roads reachable from the origin mirrors §19.3: a pin beside a stray fragment leaves from the nearest road you can actually walk to, and the reply's `nearest_road_m` still says how close the stray road was.

One case needs care. When you and the pin are on the same road, the plain construction would walk to the road's end and back. The pieces of the road leading up to each exit point are therefore themselves offered to the origin as entries, so a pin 90 m along your own road is 90 m away (tested in `routing.rs`).

Nothing about the pin is stored. On the server it is the virtual node `temp-dest`, living for one `GET /api/route?…&to_lat=…&to_lon=…` request: no `:POI` node, no `:SNAPPED_TO` edge, nothing in the export (`tests/api_integration.rs` compares the map detail, the export and the POI count before and after). On the phone, `routeStandaloneToPoint` builds the same graph pieces in a copy of the graph, and the pin is never added to the map's nodes, so it never becomes a POI dot or a Smart Search keyword.

In the **Map** view (§9) a tap lands on a pixel of the original photo, not on the ground. The pin takes the GPS position of that pixel through the scan's own model, inverted exactly (`pixelToModelledGps`). A pixel off the photo, or one where the model has no ground (beyond the base homography's horizon, or where the Newton inversion fails), is refused with a short notice. The affine fallback that lets the view draw past the horizon is deliberately not used for a pin.

The lifecycle is deliberately simple: **there is one route target at a time**. A new pin replaces the old one. Choosing a saved place, a Smart Search hit, a Cypher row or a path's *Route* replaces the pin. **Stop Route**, the red button on the route card shown whenever a route is drawn, ends whatever route is on screen: the destination is forgotten, the queued refresh is cancelled, and a reply already in flight is dropped when it arrives (each request carries an id that must still be the latest). The pin goes with it. Opening another map does the same (`MAP_CHANGING_EVENT`). To keep a spot, *Save POI* on the route card hands the pin to the Create POI card; only *Create* writes it to RelateDB, and the route then continues to the new, permanent place.

> **Under the Hood.** The target and its lifecycle are a small pure module (`web/js/route-target.js`, `createRouteSession`), unit-tested with fake timers; `route-sync.js` draws it. The finger's long-press is detected from pointer events (`web/js/long-press.js`: one finger held 550 ms within 10 px), because browsers disagree on whether a held touch is a `contextmenu`. A long-press within a POI's 22 px hit circle or 6 px of a drawn path line drops nothing. The 22 px radius that selects a path by *tap* would leave almost no free spot on a dense town map at overview zoom, and a pin dropped just beside a path snaps onto it anyway.

## 20. Smart Search and the results table

### 20.1 Keywords from the map's own places

The Cypher drawer opens with a search bar and keyword chips. The chips are **the places of the map on screen**: the categories of its *snapped* POIs with counts, most places first, then their names. A city map offers `restaurant 3, park, shop, station, マクドナルド 門前仲町店, …`; the Togakushi ski map offers `landmark, Lift 5 bottom, Lodge, Toilet`. Each map keeps its own set, and nothing of one map is ever shown on another.

The set comes from RelateDB:

```text
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en,
       p.category AS category, p.lat AS lat, p.lon AS lon ORDER BY name
```

or, on standalone and offline maps, from the graph drawn on the device (POI nodes marked `snapped` or joined by a `SNAPPED_TO` edge). Categories that say nothing about a place (`pin`, `you_are_here`) give no chip; such places are found by name.

A chip or a typed query becomes search terms that must all hold. A term matches a place whose category it names, synonyms included (`food` → restaurant, `train` → station, `wc` → toilet), or whose name or English name contains it, Japanese included. The whole query is one term when something matches it, otherwise each word is a term. The same criteria run on the device (`findMatchingPois`) and in RelateDB (`buildPoiSearchCypher`, with quotes escaped), so the results table and the route always agree:

```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
WHERE (toLower(coalesce(p.category, '')) IN ['restaurant']
       OR toLower(p.name) CONTAINS 'food'
       OR toLower(coalesce(p.name_en, '')) CONTAINS 'food')
RETURN DISTINCT p.id AS poi_id, p.name AS name,
       p.category AS category, p.lat AS lat, p.lon AS lon
ORDER BY name
```

The matches fill the results table, and the app routes to the nearest one from your position: "3 places match “restaurant” · route to the nearest: O'Neill's Pub (307 m)". A word that matches nothing says what the map has instead. A typed **grade or path type of this map's own paths** (`beginner` on a ski map, `trail` on a park) still works as a path filter (§19.2): only matching paths are drawn and routed until *Clear*. Those grade words are checked against the map's own edges (`RECURRING_KEYWORDS_CYPHER`) but are not shown as chips: "easy", "trail" and "step-free" made no sense as suggestions on a city map.

> **Under the Hood.** `web/js/poi-keywords.js` is pure (keyword building, search criteria, Cypher, nearest place) and unit-tested; `web/js/smart-search.js` wires it to the drawer. Keyword sets live per map in `keywordSetsByMap`, keyed by map id or `standalone:<serial>`; a map opened again shows its stored set at once while it is refreshed, and a reply for a map that is no longer on screen only fills that map's own set. Opening another map clears the chips, the filter and the results table *before* the new map is drawn (`MAP_CHANGING_EVENT`), because a stale row could otherwise select a place of the previous map.

### 20.2 Rows that point at the map

Every results row that names something on the map can be touched (`resolveCypherRowTarget` in `web/js/cypher-row-targets.js`): a row naming an edge selects that path as a tap on it would (amber core, cyan glow, the edge information pill), a POI row selects the place, a junction row marks the node, and a row with only coordinates or a polyline marks that point or line. Smart Search selects the row of the place it routes to.

### 20.3 What is drawn on top of what

Vector layers sit in their own panes inside the rotating pane, bottom to top: the trail network (z 400) < the selected path (410) < the route to the destination (420) < POI dots and their tap targets (430) < Cypher result points (450) < markers (600: A / B badges, the dropped pin, the puck). A route to a dropped pin ends in a dashed fuchsia leg from the path to the pin, and the pin itself (a dashed, slowly turning fuchsia ring around a B) stands in for the orange B badge. The route therefore always lies *on* the paths it follows, even after they are redrawn, and never hides a place.

\newpage

# Part V. GNSS: knowing where you are

## 21. Accuracy circles, satellites and the arrow

### 21.1 What "±6 m" means (it depends who says it)

A phone reports each fix with an **accuracy** in metres. The number is the radius of a circle around the reported position that should contain the true position with some probability. Which probability is the trap:

- The **W3C Geolocation API** says `accuracy` "should correspond to a 95 % confidence level" (W3C Geolocation; MDN, `GeolocationCoordinates.accuracy`).
- **Android** documents `Location.getAccuracy()` as the radius of **68 %** confidence. An Android WebView, and therefore TrailGraph in the app, passes Android's number through.

So the same "±6 m" is a 68 % circle on Android and, by the spec, a 95 % circle elsewhere. `web/js/gps-signal.js` treats the value as Android's 68 % radius (`GPS_SIGNAL_THRESHOLDS`: *Strong* ≤ 10 m, *Moderate* ≤ 30 m, *Weak* beyond; a fix older than 15 s is *stale*).

### Math Room: From $\sigma$ to circles — the Rayleigh distribution

In 1D, "within $\pm 1\sigma$" holds $68.3\,\%$ of a normal distribution. Why does a "1$\sigma$ circle" in 2D GPS coordinates hold only $39.35\,\%$, and why is Android's $68\,\%$ accuracy radius $1.5096\,\sigma$ while W3C's $95\,\%$ radius is $2.4477\,\sigma$?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $e,\ n \sim \mathcal{N}(0, \sigma^2)$ | independent east and north horizontal position errors (m) |
| $\sigma$ | per-axis standard deviation (m) |
| $r = \sqrt{e^2 + n^2}$ | radial horizontal distance from the true position (m) |
| $\rho_p$ | circle radius containing probability $p \in (0, 1)$ |

```text
  2D Normal (e, n)          Polar (r, theta)
       n ^                       rho_95% = 2.45 sigma (W3C)
         |   . . .             .- - - - - - - -.
       . | .       .         /   rho_68% = 1.51  \  (Android)
  -----.-+-.-----------> e  |   (  (  +  )  )     |
       . | .       .         \   rho_50% = 1.18  /  (CEP)
         |   . . .             '- - - - - - - -'
```

**Step-by-step derivation.** Assume the east error $e$ and north error $n$ are independent zero-mean Gaussians with variance $\sigma^2$. Their joint probability density is:
$$f(e, n) = \frac{1}{2\pi\sigma^2} \exp\!\left(-\frac{e^2 + n^2}{2\sigma^2}\right).$$
To find the probability that a fix lands inside a circle of radius $\rho$, convert to polar coordinates ($e = r\cos\theta$, $n = r\sin\theta$, $de\,dn = r\,dr\,d\theta$):
$$P(r \le \rho) = \int_0^{2\pi} \int_0^{\rho} \frac{1}{2\pi\sigma^2} e^{-r^2/(2\sigma^2)} r\,dr\,d\theta = \int_0^{\rho} \frac{r}{\sigma^2} e^{-r^2/(2\sigma^2)}\,dr.$$
This is the **Rayleigh distribution**! Substituting $u = r^2 / (2\sigma^2)$ ($du = r\,dr / \sigma^2$) makes the integral immediate:
$$P(r \le \rho) = \int_0^{\rho^2/(2\sigma^2)} e^{-u}\,du = 1 - e^{-\rho^2/(2\sigma^2)}.$$
Now solve $1 - e^{-\rho_p^2/(2\sigma^2)} = p$ for $\rho_p$:
$$e^{-\rho_p^2/(2\sigma^2)} = 1 - p \implies -\frac{\rho_p^2}{2\sigma^2} = \ln(1 - p) \implies \rho_p = \sigma\sqrt{-2\ln(1 - p)}.$$

Plugging in standard confidence levels gives the conversion table:

| Circle | Probability $p$ | Formula $\sqrt{-2\ln(1-p)}$ | Radius |
|---|---|---|---|
| "1$\sigma$ circle" | $39.35\,\%$ | $\sqrt{-2\ln(1 - 0.3935)}$ | $1.0000\,\sigma$ |
| CEP (circular error probable) | $50\,\%$ | $\sqrt{2\ln 2}$ | $1.1774\,\sigma$ |
| Android accuracy | $68\,\%$ | $\sqrt{-2\ln 0.32}$ | $1.5096\,\sigma$ |
| W3C accuracy | $95\,\%$ | $\sqrt{-2\ln 0.05}$ | $2.4477\,\sigma$ |

Two practical consequences follow:
1. A "$1\sigma$" circle in 2D contains only $1 - e^{-1/2} \approx 39.35\,\%$ of fixes, not the familiar $68\,\%$ from 1D bell curves.
2. Converting Android's $68\,\%$ `Location.getAccuracy()` to a $95\,\%$ W3C circle multiplies by $2.4477 / 1.5096 \approx \mathbf{1.6214}$: Android's "$\pm 6$ m" corresponds to "$\pm 9.7$ m" at $95\,\%$ confidence.

**Worked example.** Suppose a phone has per-axis noise $\sigma = 4.0$ m. What does Android report, and what is the $95\,\%$ circle?
- Android $68\,\%$ radius: $\rho_{0.68} = 1.5096 \times 4.0 \approx 6.04$ m.
- W3C $95\,\%$ radius: $\rho_{0.95} = 2.4477 \times 4.0 \approx 9.79$ m (which equals $6.04 \times 1.6214$).

**In the codebase.** On the server, TrailGraph does not generate GPS fixes; instead, the browser/WebView layer classifies Android's $68\,\%$ `accuracy` in `web/js/gps-signal.js` (`GPS_SIGNAL_THRESHOLDS`: Strong $\le 10$ m, Moderate $\le 30$ m, Weak $> 30$ m). Meanwhile, the simulation in [`docs/assets/generate_figures.py`](file:///home/alex/Documents/trailgraph/docs/assets/generate_figures.py) draws 1,500 independent $(\mathcal{N}(0, \sigma^2), \mathcal{N}(0, \sigma^2))$ samples to verify the Rayleigh circles empirically in Figure `gnss_accuracy.png`.

**Exercises:**
1. Verify that $P(r \le \sigma) = 1 - e^{-1/2} \approx 0.3935$.
2. What is the ratio between the $99\,\%$ circle radius and Android's $68\,\%$ radius?

**Going further / potential improvements.**
- *Elliptical (anisotropic) error*: near tall cliffs or urban canyons, satellites are blocked in one direction, making $\sigma_{\text{east}} \ne \sigma_{\text{north}}$ (horizontal dilution of precision, HDOP, becomes an ellipse rather than a circle). Using a Kalman filter with $2\times 2$ covariance $\Sigma$ and snapping onto the trail network's direction can reduce cross-trail jitter.

![1500 simulated fixes with σ = 5 m per axis, the Rayleigh radii (CEP, 68 %, 95 %), and an illustrative GnssStatus payload: satellites used / in view and mean C/N₀ per constellation.](assets/gnss_accuracy.png)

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

\newpage

# Part VI. Engineering

## 22. One server, everywhere

### 22.1 Three ways to run

1. **Inside the phone.** The Rust backend is cross-compiled for Android (`aarch64-linux-android`, release build, `--no-default-features --features server`) and packaged in the APK as `lib/arm64-v8a/libtrailgraph_server.so` (about 31 MB), because native libraries are the only files an Android app may execute. `EmbeddedServer.java` starts it on `127.0.0.1`, with RelateDB and images in the app's private storage (kept across updates, removed on uninstall), and forwards its output to logcat (tag `TrailGraphServer`). The web app waits for `/health` before its first request (`embedded-backend.js`).
2. **On a machine on the local network.** `cargo run --release` serves the API and `web/` to any browser; `HTTPS_PORT` adds HTTPS with a self-signed certificate for phone testing (`src/https.rs`).
3. **With no server at all.** The standalone scan (§22.3).

The VLM is separate in all three: an OpenAI-compatible endpoint (llama-server with Gemma 3 12B by default, the address in `DEFAULT_VLM_URL`), optional, used only for reading places.

### 22.2 Transport on a phone

Inside the app the WebView's origin is `https://localhost`. Requests to the embedded server or a LAN machine go through **CapacitorHttp** (native HTTP), not the WebView's `fetch`: a pre-serialized JSON body carries multi-megabyte base64 photos, and failures are classified (cleartext blocked, TLS, timeout, unreachable) with the URL in the message (`web/js/http-client.js`). Cleartext HTTP is allowed only to `localhost`, `127.0.0.1`, the emulator host and LAN hosts named at build time (`network_security_config.xml`).

### 22.3 War story: the offline Android phone

The first Android build had no server. Its scans broke in instructive ways, one after another:

- **Relative URLs went nowhere.** The WebView runs on `https://localhost`, so a relative `fetch("/api/maps")` reached Capacitor's local asset handler, never a backend. Direct `fetch` to a LAN address was then blocked three times over: by Mixed Content (an `https` page calling `http`), by Android's cleartext policy, and by Private Network Access preflights. Fix: native HTTP and build-time endpoints.
- **Nothing was saved.** Scans ran in the WebView, and History, automatic names, the Cypher drawer, Refresh VLM, Create POI and export all said "Server unreachable", because they need RelateDB.
- **The on-device scan was a toy.** With only a VLM, places sat in straight rows over the title banner and paths were a few straight VLM lines.

The answers came in two steps. First, the **standalone pipeline**: the backend's stages ported to JavaScript and run in a module worker (`map-region.js`, `path-extract.js`, `skeleton-graph.js`, `map-analysis.js`, `standalone-pois.js`, `standalone-graph.js`), producing a routable GPS graph on the phone with no server and, if needed, no VLM. Second, the **embedded server**: the real backend inside the APK, so History, Cypher and everything else work offline exactly as on a desktop. The standalone pipeline stays as the fallback when the embedded server does not answer, which is why the phone has its own copies of the white-road rule, the map-region test and the thinning (and why those copies are tested against the same fixtures as the server).

One limit remains: rectifying from three or more pins needs the server. The phone refuses such a scan with a clear message rather than silently using two pins.

### 22.4 War story: the 330-second scan

Adding a ski map on the phone with four pins failed with *"no response from http://127.0.0.1:39731/api/maps after 330 s"*. The pins were innocent: rectification takes well under a second. The phone was not. The client waited 330 s, the VLM budget (240 s) plus 90 s for everything else, assuming one VLM call. But a ski board makes one request for the plan and then **one per strip** of six labels, pictograms and run badges (§16.2), and on the phone the CV alone took 191 s for a ski board that a desktop processes in 4 s. Recent scans on the phone took 168–327 s; the failing one finished on the server after 327 s, by which time the client, which had also spent time uploading, had given up.

Raising the timeout would only move the cliff. Instead the scan became a **background job**: `POST /api/maps` with the standard header `Prefer: respond-async` (RFC 7240) reads the upload, answers `202 Accepted` with a `status_url`, and runs the unchanged scan in a task. `GET /api/maps/jobs/{job_id}` reports `running` with the elapsed time, then `done` with the HTTP status and body the synchronous call would have returned. The client polls every 2 s with 15 s requests (`waitForScanJob` in `web/js/scan-job.js`), so no fixed wait can run out; a 404 means the server lost the job, 15 unanswered polls in a row mean it stopped answering. Requests without the header behave exactly as before.

The phone log held one more lesson. When the app goes to the background during a long scan, Android's phantom-process killer stops the embedded server for excessive CPU use (`Killing … libtrailgraph_server.so: excessive cpu … limit=25`). The job then disappears with the restarted server, and the app now says so ("keep the app open") instead of waiting forever. Keeping the server alive in the background would need an Android foreground service.

## 23. Data structures, complexity and numerical guards

### 23.1 The pipeline at a glance

$W, H \le 1280$ are the work image's dimensions, $P$ the number of POIs, $V$ and $E$ vertices and edges, $S$ the total number of polyline vertices.

| Stage | Entry point | Algorithm | Time | Space |
|---|---|---|---|---|
| decode and shrink | `lib.rs::process_map_image` | triangle-filter downscale if $\max(W_0, H_0) > 1280$ | $O(W_0H_0)$ | $O(WH)$ |
| map region | `map_region::detect_map_region` | chroma Otsu, EDT closing, hole filling | $O(WH)$ | $O(WH)$ |
| VLM | `plan::plan_map_with_fallback`, `map_labels` | HTTP chat completions; JSON repair; one request per label strip | network-bound, ≤ 240 s per request | $O(P)$ |
| evidence | `classical::compute` (+ `band`, `park_paths`, `ski_runs`) | Lab, 6-scale Hessian via 3-pass box blurs, CFAR, NMS; bands by Otsu + EDT | $O(K\,WH)$, $K = 6$ | about $12 \times 4WH$ bytes |
| tracing | `trace::trace` | hysteresis, chamfer EDT, priority-ordered thinning, graph walk, RDP | $O(WH\log WH)$ worst case, $O(WH)$ in practice | $O(WH)$ |
| style | `style::classify` | ink sampled every 2 px along each edge, median Lab, dashed detection, legend | $O(S)$ | $O(E)$ |
| bridging | `solve::solve` | bounded 8-neighbour Dijkstra per dead end, Kruskal union–find, edge splitting | $O(N_{\mathrm{ends}}\cdot X\log X)$, $X \le 32\,768$ | $O(WH + X)$ |
| rectification | `rectify::Rectification` | normalized DLT, thin-plate spline, Newton per vertex | $O(n^3 + WH)$ | $O(WH)$ |
| merge | `merge::merge_graph` | perpendicular projection, arc-sorted coalesced splits, similarity + haversine | $O(P\cdot S)$ | $O(V + E + S)$ |
| persistence | `graph::persist_merged_graph` | parameterized Cypher `CREATE`s, `:NEAR` rebuild | $O(V + E)$ statements | file pages |
| routing | `graph::routing::route_with_options` | Dijkstra with a binary heap | $O((V + E)\log V)$ | $O(V + E)$ |

### 23.2 Core data structures

- **`classical::Evidence`**: `w`, `h`; probability maps `centerline`, `road_like`; masks `text`, `tree`, `excluded` (outside the map or tree), `lift_mask`, `ribbon_mask`, `band_mask`, `park_path_mask`, `open_area_mask`; `ski_runs: Option<SkiRuns>` (run levels per pixel, lifts, labels, course badges) and `map_region: Option<MapRegion>`; `resolved_mode: ExtractionMode`; the raw `ridge`, `lab` and local background `bg` planes; and `strong_thr`.
- **`trace::TraceGraph`**: `nodes` (`pos: [f32; 2]`) and `edges` (`a`, `b`, `pts`, `length`, `width`, `mean_p`, `text_frac`). `endpoints(tangent_len)` returns outward unit tangents of degree-1 nodes; `edge_label_raster()` rasterizes component and edge ids (Bresenham) in $O(S)$.
- **`style::EdgeStyle`**: `ink_lab`, `family`, `kind`, `difficulty`, `coverage`, `is_dashed`; `to_wire_attributes(mode)` maps it deterministically to the stored `(edge_type, kind, difficulty, color)`.
- **`solve::SolvedGraph`**: compacted nodes and `SolvedEdge`s with `provenance: Traced | Bridged { geodesic_cost, crosses_text }`, plus `bridges_added`, `bridged_length_px`, `component_count`.
- **`merge::MergedGraph`**: `junctions`, `pois`, `edges`, `unsnapped_poi_ids`; every vertex and edge keeps both pixel (`pixel_coord`, `polyline_px`) and WGS84 (`latitude`, `longitude`, `polyline_gps`) coordinates and the haversine `distance_meters`; `to_geojson()` writes RFC 7946 (`[longitude, latitude]`).
- **`graph::AffineTransform`** and **`GeoBounds`**: the complex similarity (`scale_rotate`, `translation`, `longitude_scale`) with `apply`, `inverse`, `meters_per_pixel`, `image_bounds`.
- **`rectify::Rectification`**: the backward model (base homography or affine, optional spline, orientation sign), the extent, `meters_per_pixel`, and the exact north-up `transform()`; serializable as `RectificationModel`.

### 23.3 Numerical guards

1. **Degenerate pins.** `pixel_to_gps` rejects pins closer than $10^{-3}$ px (`"anchors must be distinct pixels"`); $\gamma$ is clamped at $10^{-4}$ in Rust and in `createPixelToGpsTransform` (`web/js/coord-math.js`); `Rectification::fit` rejects collinear pins (spread ratio < 2 %), pins behind a fitted horizon and folding pins.
2. **Coordinate spaces.** VLM coordinates are classified once per reply (`detect_coord_space`) and converted by `plan::normalize_coord` ($[0, 1]$, $[0, 1000]$ or raw pixels); out-of-range, `NaN` and infinite values are dropped.
3. **NaN-safe sorting.** Every float comparison (`style::median`, `solve`, `merge`, the router's `BinaryHeap` keys) uses `.total_cmp(…)`, never `partial_cmp(…).unwrap()`.
4. **Zero-length segments.** Projection guards $\|\mathbf{d}\|^2 < 10^{-9}$ ($t = 0$); splits within 2.5 px coalesce; vertices closer than 0.05 px are dropped.
5. **Newton.** `source_to_rectified` stops at 0.01 px or 40 iterations and returns `None` beyond the horizon rather than a wrong point.
6. **Storage.** Flat `mid` lists for RelateDB 1.5; one `DATA_DIR` per process because of the database file lock.

## 24. The HTTP and Cypher API

The complete, current reference with every field is `ARCHITECTURE.md` (`src/server.rs` section and the curl walkthrough). The essentials:

- **`GET /health`** → `"ok"`.
- **`POST /api/maps`** (legacy alias `POST /api/scan-map`): multipart (`image`, `pin1_px`, `pin1_gps`, `pin2_px`, `pin2_gps`, optional `name`, `map_type`, `scale_m_per_px`, `vlm_fixture`, `vlm_url`, `api_key`, `snap_threshold_px`, `use_vlm_pois`, `use_vlm_paths`, `extra_anchors` as JSON text) or JSON (`image_base64`, `anchor1_px`, `anchor1_gps`, …, `extra_anchors: [{"px": [x, y], "gps": [lat, lon]}]`). Replies `201` with `{id, map_id, scenario, name, map_type, engine, vlm_status, created_at, image_width, image_height, image_url, bounds, transform, rectification, original_image, stats, geojson, graph: {all_nodes, network}, network, cypher_diff, vlm_stages, credits_left}`. An anchors-only scan (both VLM stages off) costs no credit.
- **With `Prefer: respond-async`**: `202 Accepted`, `Location` and `{job_id, status: "running", status_url}`; then **`GET /api/maps/jobs/{job_id}`** → `{status: "running", elapsed_ms}` or `{status: "done", elapsed_ms, http_status, result}` (finished jobs kept for an hour; unknown job → 404).
- **`GET /api/maps`** → `{maps: [...]}`, newest first. **`GET /api/maps/{id}`** → the map with `graph`, `transform`, `original_image`, `suggested_cypher`. **`DELETE /api/maps/{id}`**, **`DELETE /api/maps`**.
- **`GET /api/maps/{id}/image`**: the work image stored as `$DATA_DIR/maps/{id}.jpg` (`.png` for a rectified map; the content type is detected from the bytes). **`GET /api/maps/{id}/original-image`**: the original photo of a rectified map, `maps/{id}-original.jpg`.
- **`POST /api/maps/{id}/cypher`** with `{"query": "...", "params": {...}}`: `$map_id` and `$scn` are bound to `{id}` unless given; runs through `Connection::query_with_params` and returns `{map_id, query, columns, column_types, rows, row_count, stats, elapsed_ms}`. `CALL trailgraph.refresh_pois()` re-reads the places with the VLM; POIs created by a query are auto-snapped.
- **`POST /api/maps/{id}/pois/refresh`**, **`POST /api/maps/{id}/reextract`** (rebuild the paths from the stored photo with the current extractor, keep the POIs; no VLM, no credit).
- **`GET /api/maps/{id}/export`**, **`POST /api/maps/import`** (Chapter 25).
- **`POST /api/maps/{id}/osm-seed`**, **`POST …/osm-diff`**, **`GET`/`POST …/osm-review`**, **`GET …/export-osc`**, **`GET …/export-osm?format=josm|geojson`**, **`POST …/osm-upload`** (Chapter 26).
- **`GET /api/route?scenario=…&lat=…&lon=…&from=…&to=…&step_free=…&path_filter=…`**: weighted Dijkstra (§19), returning `edges`, `nodes`, `network`, `all_nodes`, `total_m`, `snap_m` and a display `cypher` string.

## 25. Sharing maps offline

A map can be exported as a **`.trailgraph.json` bundle** (`GET /api/maps/{id}/export`, or all maps at once): the `:MapRecord` with its bounds and `transform_json`, every junction, POI and edge, the stored image as base64 (unless `?image=false`) and, for a rectified map, the original photo and its model. The bundle is plain JSON, so it travels by any means: LocalSend, a messaging app, a USB stick.

**Import is merge-only** (`POST /api/maps/import`, 160 MiB body limit): a map whose id already exists is skipped, a new one is inserted with its nodes and edges, and an image is written only where none exists. Importing the same bundle twice therefore adds nothing the second time; import is **idempotent**, so a group can pass bundles around freely without creating duplicates. The reply lists per-map summaries and totals.

![Offline map sharing: `.trailgraph.json` bundles and the merge-only import. A second import of the same bundle adds nothing.](assets/share_merge.png)

## 26. Giving back: the two-way OpenStreetMap merge

A scan often knows something OpenStreetMap does not: a toilet's name on the park board, a new trail, a lift that was dismantled. The OSM merge turns those differences into proposed edits, and a person decides every one of them before anything leaves the phone.

> **The Big Picture.** Think of two maps laid on top of each other: the one TrailGraph read from the signboard, and OSM's. Wherever they disagree, a coloured mark appears. Green: the board shows something OSM lacks. Amber: both have it, but the details differ. Dashed coral: OSM has it, the board does not *seem* to. Only you can turn a dashed coral mark into a crimson "really gone".

### 26.1 Four states

`POST /api/maps/{id}/osm-seed` fetches OSM inside the map's bounds from the Overpass API and stores it as `:OsmSeed` nodes. They are scoped by their own `osm_map_id` property, so routing, the map detail and share bundles never see them. Each element keeps its `version`, all its tags, and for a way its node ids, coordinates and versions. The comparison (`src/osm_diff.rs`, `conflate`) then sorts every feature into one of four states:

| State | Meaning | Exported? |
|---|---|---|
| `new` (emerald `#24A148`) | on the map, not in OSM | after *Approve* |
| `modified` (amber `#FF9500`) | in both, tags or a surveyed position differ | after *Approve* |
| `candidate_removed` (dashed coral) | in OSM, not found on the map | **never** |
| `confirmed_removed` (crimson `#FF3B30`) | a candidate the user deprecated or deleted | yes |

Places pair one-to-one within a match distance $\tau$ (25 m by default, 3–200 m), nearest first, and a name that agrees wins over a slightly nearer stranger. Paths are compared by **coverage**. Sample the map's path every 5 m, giving points $\mathbf{p}_1, \dots, \mathbf{p}_n$, and let $d(\mathbf{p}, W)$ be the perpendicular distance to an OSM way $W$ (§18.1):

$$
\operatorname{cov}(P, W) = \frac{1}{n}\,\bigl|\{\, i : d(\mathbf{p}_i, W) \le \tau \,\}\bigr| .
$$

A path with coverage $\ge 0.6$ against some way is the same path. One below $0.2$ against every way, and at least 25 m long, is `new`. The same measure run the other way round, OSM's way sampled against the map's paths, finds removal candidates: below $0.25$, and at least 30 m long.

### Math Room: Why coverage and not Hausdorff distance?

When matching a traced trail $P$ against an OpenStreetMap way $W$, why does `src/osm_diff.rs` use the **coverage fraction** $\operatorname{cov}(P, W)$ rather than the classic **Hausdorff distance** $d_H(P, W)$? And how does `SegmentIndex` compute it in $O(n)$ instead of $O(n \cdot m)$?

**Variables and notation:**

| Symbol | Meaning |
|---|---|
| $\mathbf{p}_1, \dots, \mathbf{p}_n$ | points sampled every $5$ m along the traced trail $P$ |
| $W$ | an OpenStreetMap way (polyline of $m$ segments) |
| $d(\mathbf{p}_i, W)$ | perpendicular distance from sample $\mathbf{p}_i$ to $W$ (m) |
| $\tau$ | match tolerance (default $25$ m) |
| $\operatorname{cov}(P, W)$ | fraction of samples $\mathbf{p}_i$ with $d(\mathbf{p}_i, W) \le \tau$ |

```text
  Traced P:  o---o---o---o---/^\---o---o---o  (1 bad jump over a label!)
  OSM way W:        ===============================
  
  Hausdorff max_i d(p_i, W) = 45 m  --> REJECTED! (ruled by 1 outlier)
  Coverage fraction         = 7/8 = 0.875 >= 0.6  --> MATCHED!
```

**Why Hausdorff fails on CV trails.** The directed Hausdorff distance from $P$ to $W$ is
$$d_H(P \to W) = \max_{1 \le i \le n} d(\mathbf{p}_i, W).$$
Because it is a $\max$ over all samples, it is **100 % brittle to a single outlier**. A traced trail from a signboard almost always has one brief detour—for instance, jumping around a text label (§15) or a hand-drawn bend—where one sample lands $40$ m off the true OSM way. Hausdorff would throw away a $95\,\%$ match because of that one point.

By contrast, **coverage** counts the *fraction* of samples within $\tau$:
$$\operatorname{cov}(P, W) = \frac{1}{n}\,\bigl|\{\, i : d(\mathbf{p}_i, W) \le \tau \,\}\bigr| \in [0, 1].$$
One bad sample out of $40$ ($200$ m of trail) changes $\operatorname{cov}(P, W)$ by only $1/40 = 0.025$.

**Why `SegmentIndex` makes it $O(n)$.** Testing every sample $\mathbf{p}_i$ against every OSM segment in the map would cost $O(n \cdot m)$. Instead, `SegmentIndex` partitions the local ground plane into square grid cells of side $\ge \tau$ (`cell_size_m`). Each OSM segment is inserted into every cell overlapped by its bounding box. To find all ways within $\tau$ of $\mathbf{p}_i$, `lines_within` only inspects the $3 \times 3$ (or few) grid cells around $\mathbf{p}_i$. Since each cell holds $O(1)$ segments on average, every sample lookup is $O(1)$, making the entire comparison **$O(n)$** in the number of samples.

**Worked example.** Suppose a $200$ m trail is sampled every $5$ m ($n = 40$ points). Thirty-seven points lie within $8$ m of an OSM way $W$, and $3$ points around a badge detour lie $35$ m away. With $\tau = 25$ m:
- Hausdorff distance: $35\text{ m} > 25\text{ m}$ (fails).
- Coverage: $37 / 40 = 0.925 \ge 0.6$ (clean match!).

**In the codebase (Rust).** [`SegmentIndex::lines_within`](file:///home/alex/Documents/trailgraph/src/osm_diff.rs#L388-L395) in `src/osm_diff.rs` queries only the bounding cells within `radius_m`:

```rust
// src/osm_diff.rs
let min_cell = Self::cell_of(
    (point.0 - radius_m, point.1 - radius_m), self.cell_size_m,
);
let max_cell = Self::cell_of(
    (point.0 + radius_m, point.1 + radius_m), self.cell_size_m,
);
for cell_x in min_cell.0..=max_cell.0 {
    for cell_y in min_cell.1..=max_cell.1 {
        // check segments in self.cells.get(&(cell_x, cell_y))...
    }
}
```

**Exercises:**
1. Why must `cell_size_m` be at least $\tau$ (or if smaller, why must the loop still span `point +/- radius_m`)?
2. What is the maximum number of grid cells visited per `lines_within` call when `cell_size_m == radius_m`?

**Going further / potential improvements.**
- *Direction-aware (oriented) coverage*: at a tight switchback or parallel road, a sample might lie within $\tau$ of the *wrong* way running perpendicularly. Requiring the local tangent of $P$ and $W$ to agree within e.g. $45°$ (`|\cos\Delta\theta| \ge 0.707`) would prevent false matches at crossings without losing tolerance to curved bends.

### 26.2 Why a missing feature is only a candidate

An unconfirmed miss never deletes anything. Computer vision misses things far more often than the world loses them. A trail hidden under a label, a pale walkway below the band threshold, a toilet icon the VLM read as decoration: each of these makes an OSM feature "missing from the map". Its real-world probability of being gone is small. Suppose a scan finds 90 % of the real features and 1 % of OSM's features are truly obsolete. Then among OSM features the scan did not find, Bayes' rule gives

$$
P(\text{gone} \mid \text{missed}) = \frac{0.01 \cdot 1}{0.01 \cdot 1 + 0.99 \cdot 0.10} \approx 0.09 .
$$

So nine in ten "missing" features are still there. Automatic deletion would vandalise OSM at that rate. So a candidate is drawn dashed, kept out of every export and upload, and the server refuses to *approve* one as it is (422). It becomes `confirmed_removed` only through a person's *Deprecate* or *Delete*. Candidates are also only raised where they can mean something:

- inside the map's inner area, at least max(30 m, 5 % of the shorter side) from its edge, where the artwork usually ends;
- for kinds of features the map draws at all: no ski-lift candidates on a town map, no restaurant candidates on a map that shows no restaurants.

**Deprecate is the default** for removals. It keeps the element and moves its main tags behind OSM's lifecycle prefixes: `aerialway=chair_lift` becomes `disused:aerialway=chair_lift`, `highway=path` becomes `abandoned:highway=path`, with the user's note. History, relations and other mappers' work stay intact. *Delete* is offered only when nothing else depends on the element; it is greyed out, with the reason, for a member of a relation or a way whose nodes other ways share.

### 26.3 Geometry is not moved on a hunch

A signboard is a drawing, so its positions are not measurements. A place on the map that is 14 m from OSM's node is reported ("the map's position is 14 m from OSM's but comes from the signboard"), but OSM's geometry is moved only in two cases. The position may be a **survey**: *I am here* on the inspection card takes a fresh GPS fix of ±15 m or better, moves the TrailGraph POI there and marks it `source='survey'`. Or the user ticks *Move OSM's geometry*. A moved way only shifts its interior nodes that are untagged and unshared, by 0.5–60 m. Areas are never moved.

### 26.4 From decisions to a changeset

Only approved items reach `build_change_set` (`src/osm_export.rs`):

- A **modify** keeps the element's id, its seed `version`, and every tag the user did not touch.
- A **create** gets a negative placeholder id; a new path reuses an existing OSM node within 3 m at its ends.
- A **delete** removes a way before its unshared, untagged nodes.

If OSM changed an element since the seed (a version mismatch), the item is skipped, not forced. The result can be saved as an OsmChange `.osc`, a JOSM `.osm`, or a GeoJSON review layer. It can also be uploaded as one changeset: `create` → `upload` → `close` over the OSM API 0.6 with an OAuth2 token. The upload goes to the OSM **sandbox** unless the user picks *Live OSM* and confirms. The changeset comment (at least 10 characters) and the source `survey;signboard` say where the knowledge came from. The changeset id is stored on the map (`osm_changeset_id`). The review itself stays on the device that made it: share bundles strip it (Chapter 25).

> **Under the Hood.** Overpass and the OSM API speak HTTPS through a small hyper + rustls client on the `ring` provider (`OsmHttpClient`). It needs no OpenSSL and no extra C toolchain, so it builds for the Android server too. The review state lives on the compared `:POI` nodes and path edges (`osm_status`, `osm_review_json`, …) and on `:OsmRemovalCandidate` nodes. Decisions carry over a re-comparison as long as OSM's version of the element is unchanged. They are written with one `MATCH … WHERE x.id IN $ids SET …` per 2 000 rows, because RelateDB runs a per-row `UNWIND … MATCH` as a separate scan for every row.

### 26.5 Taking from OSM: the merge on scan and Paths refresh

The comparison above only proposes edits *to* OSM. The **OSM Data Merge** switch on the Transpose a Map screen (Step 3, below *VLM Path Extraction*, on by default) works the other way: it folds OSM's paths and places into the map itself, so the routed map shows both what the board drew and what OSM knows. With the switch on, a scan fetches OSM for the map (Overpass) and the **Paths** refresh on the main screen merges again, from the map's cached OSM data when it has some. The rules (`src/osm_import.rs`):

- **OSM only adds.** Nothing the scan traced or read is moved, renamed or removed. A failed fetch leaves the map as traced, and the reply says why.
- **Paths fill gaps.** Every OSM footway, path, track, steps or road way (and on a ski map every run and lift) is cut at the nodes it shares with other OSM ways. Each piece is sampled every 5 m, and the samples within $	au$ of a traced path count as *covered*, exactly as in §26.1. A run of uncovered samples at least 20 m long, on the map image, becomes a new edge with `source='osm'`. A run is extended to the covered samples just before and after it, so it starts within $	au$ of the traced path it continues.
- **New paths join the network.** An end on an OSM node that another imported piece also uses becomes one junction, so OSM's crossings stay crossings. Any other end attaches to the nearest traced junction within $	au$. Failing that, it cuts the nearest traced edge of its own family there into two (a footway never cuts a ski run), and failing that it is a dead end, as it is in OSM.
- **Places are matched first.** An OSM place within $	au$ of a map POI with an agreeing name or a compatible kind is the same place. It keeps the board's position. OSM only fills its English name, or its name when the board's is a generic label like トイレ. An unmatched place becomes a POI with `source='osm'` and is snapped onto the paths like a hand-placed one. Unnamed places become pins only for a few useful kinds (toilets, parking, shelters, viewpoints, information offices, trailheads, lift stations), and street furniture never does (benches, vending machines, waste baskets). A map takes at most 150 places, most useful kinds first.
- **The review stays honest.** A feature taken from OSM matches its own OSM element in §26.1's comparison, so it is `matched`, never `new`, and proposes no tag change back to OSM.

Merging again is idempotent for places: an imported POI's id carries its OSM type and id (`{map}-osm-node-104`), so a second merge finds it and adds nothing. Imported paths are rebuilt with the traced network on every Paths refresh.

## 27. How the claims in this guide are tested

Every number in this guide comes from code that runs. The main checks:

| Claim | Test |
|---|---|
| the similarity is exact at the pins and metric | `similarity_transform_is_metric_isotropic_and_exact_at_anchors` (Rust); `coord-math` tests (JS) |
| homography + spline passes through all pins; the Togakushi runs lie on OSM pistes | `src/rectify.rs` unit tests; `tests/oblique_ski_map.rs` |
| park boards are detected, town and ski maps are not | `tests/park_signboard.rs` |
| white roads are found on the station board, and nowhere else | `tests/town_white_roads.rs`; `web/js/test/white-road-ink.test.js` |
| ski runs, lifts and badges on Hakuba | `tests/ski_map.rs` |
| upload, History, Cypher, routing, background jobs, sharing end to end | `tests/api_integration.rs` |
| VLM JSON repair and 25-POI routing on a real board | `tests/funabashi_poi_routing.rs` |
| a dropped pin is reached along the user's own road, leaves from a reachable road, and is never stored | `temporary_destination_*` in `src/graph/routing.rs`; `temporary_destination_route_leaves_the_stored_map_untouched` (`tests/api_integration.rs`); `web/js/test/temporary-destination.test.js`, `web/js/test/long-press.test.js` |
| the OSM Data Merge adds only what the traced map lacks, joins it to the network, matches its own POIs on a second merge, and reads the cache on a Paths refresh | `src/osm_import.rs` unit tests; `tests/osm_import.rs` (Gyoda scan against a mock Overpass server); `web/js/test/osm-merge-setting.test.js` |
| a missing feature is never exported until confirmed; a modify keeps id, version and other tags; a deprecated lift becomes `disused:aerialway`; delete emits `<delete>`; the upload runs create → upload → close | `src/osm_diff.rs`, `src/osm_export.rs` unit tests; `tests/osm_merge.rs` (Gyoda scan against a mock OSM API); `web/js/test/osm-merge.test.js` |
| photo, paths and markers stay aligned at every bearing and mid-gesture | `scripts/verify-rotated-map.mjs`, `scripts/verify-map-interactions.mjs` (Firefox over WebDriver BiDi) |
| the standalone pipeline on the phone matches the server | `web/js/test/standalone-map.test.js`, `scripts/verify-standalone-scan.mjs` |
| POI keywords, scan jobs, GPS heading, path filters, … | `npm test` (`web/js/test/*.test.js`) |
| every figure | `docs/assets/generate_figures.py` re-implements the mathematics it plots |

Run `cargo test --release` and `npm test`; the browser checks need Firefox and are run with `npm run verify:rotated` and friends.

\newpage

# History: the roads not taken

Code evolves faster than prose. This chapter keeps the designs and numbers that earlier versions of TrailGraph and of its documentation described but the current code no longer uses. They are worth knowing for two reasons: each was replaced for a reason that teaches something, and anyone reading an old commit, issue or screenshot will meet them.

## H.1 The seed-driven extractor (`src/skeleton.rs`)

The first extractor was *seed-driven*: a vision-language model pointed at a few places on each path ("seeds"), and the extractor grew the path's colour from there. The module no longer exists. The VLM's seeds were too often on the wrong thing (a road's border, a label), and the current pipeline (Part III) needs no seeds at all. Its eight stages were:

| Stage | Input | Operation | Output |
|---|---|---|---|
| 1. colour space | sRGB image + VLM seeds | gamma expansion → CIE XYZ (D65) → CIE Lab (§10.1, unchanged today) | perceptually uniform colours |
| 2. seed snapping and guard | VLM seed $(x_0, y_0)$ | minimum-variance 3×3 patch + area coverage check | verified path colours $\mathcal{S}$ |
| 3. perceptual masking | image + $\mathcal{S}$ | chroma-weighted $\Delta E$ threshold | binary mask $M_0$ |
| 4. stroke-width filtering | $M_0$ | two-pass chamfer distance transform + opening | text-free mask $M_1$ |
| 5. thinning | $M_1$ | Zhang–Suen + iterative spur pruning | one-pixel skeleton $S$ |
| 6. junction clustering | $S$ | 8-connected degree analysis + BFS centroid contraction | vertices $V$ |
| 7. vectorization | $S$, $V$ | chain tracing + RDP | edges $E$ |
| 8. gap bridging | end points | collinearity filter + cost-weighted grid A\* | bridges across icons and labels |

**Seed snapping.** A seed might land on a road's dark border. Within a window $[-r, r]^2$ around it, every 3×3 patch $P$ of colours $\mathbf{c}_1, \dots, \mathbf{c}_9$ was scored by its total variance (the trace of its covariance)

$$ \operatorname{Var}(P) = \frac{1}{9}\sum_{i=1}^{9}\|\mathbf{c}_i - \boldsymbol{\mu}\|_2^2, \qquad \boldsymbol{\mu} = \frac{1}{9}\sum_{i=1}^9 \mathbf{c}_i, $$

and the patch of minimum variance was taken: the flat interior of a road, not an edge or a glyph.

**Background and coverage guards.** Lab values on a subsampled grid were quantized into $4\times4\times4$ bins; the mode $\mathbf{c}_{\mathrm{dom}}$ was the paper or snow. Seeds whose colour lay within $\Delta E < 9.0$ of it were discarded, so a misplaced seed could not mask the whole background. And no traversable network covers more than 45 % or less than 0.1 % of a cropped map: a colour was accepted only if the fraction $\rho$ of pixels matching it satisfied $0.001 \le \rho \le 0.45$ (`is_valid_path_color`).

**Chroma-adaptive distance.** A shaded coloured trail changes lightness but keeps its hue; a grey road differs from cream paper almost only in lightness. So the distance to a seed $\mathbf{s}$ weighted lightness by the seed's chroma:

$$ \Delta E_{\mathrm{adapt}}(\mathbf{p}, \mathbf{s}) = \sqrt{w_L^2(L_1^* - L_2^*)^2 + (a_1^* - a_2^*)^2 + (b_1^* - b_2^*)^2}, \qquad w_L = \begin{cases} 0.5, & C^*(\mathbf{s}) > 18,\\ 1.0, & C^*(\mathbf{s}) \le 18, \end{cases} $$

with acceptance at $\Delta E_{\mathrm{adapt}} \le 9.5$. Worked examples: a grey road seed $(60, 1, 4)$ has $C^* = 4.12$, so $w_L = 1$, and cream paper $(78, 2, 12)$ is at $\sqrt{18^2 + 1^2 + 8^2} = 19.7 > 9.5$: rejected. A shaded green run seed $(68, -38, 42)$ has $C^* = 56.6$, so $w_L = 0.5$, and a sunlit patch of the same run $(82, -36, 40)$ is at $\sqrt{(0.5\cdot14)^2 + 2^2 + 2^2} = \sqrt{57} = 7.55 \le 9.5$: kept. (Today's whiteness $W = L^* - 1.5\,C^*$ of §10.4 is the same idea turned around: weight *chroma* to separate near-neutral roads from tinted blocks.)

**Stroke-width filtering.** The chamfer transform was then written with weights 1 and $\sqrt{2}$:

$$ D(x, y) = \min\bigl(D(x, y),\ D(x{-}1, y) + 1,\ D(x, y{-}1) + 1,\ D(x{-}1, y{-}1) + \sqrt2,\ D(x{+}1, y{-}1) + \sqrt2\bigr) $$

forward (top to bottom, left to right), and the mirror-image update backward. At a seed, $r_{\mathrm{seed}} = D(s_x, s_y)$ is the road's inscribed half-width. When $r_{\mathrm{seed}} \ge 3.2$ px, the mask was opened by a disk of radius $r_{\min} = \max(1.8,\ 0.42\,r_{\mathrm{seed}})$: a 2 px kanji stroke ($\max D \approx 1.0$) vanished, a 16 px road ($D = 8$) survived. Blobs with a bounding-box span under 36 px were dropped and a 5×5 closing $(M \oplus B_2) \ominus B_2$ sealed pinholes. Text and roads were separated by width: text strokes are 1–3 px, arterial roads 12–28 px.

**Thinning and pruning.** Zhang–Suen exactly as in §14.3 (it lives on in the phone's `thinMask`), then spurs were peeled by removing all degree-1 pixels for $K = \operatorname{round}(\texttt{min\_spur\_px})$ iterations, which trims 3–10 px whiskers at thick corners (and, as a side effect, shortens every genuine dead end by $K$; today's tracer removes whole short branches instead and re-extends dead ends by half the stroke width).

**Junctions and RDP.** Pixels of degree $\ne 2$ within Chebyshev distance $\|p - q\|_\infty \le 2$ were grouped by BFS and each cluster $C_k$ contracted to its centroid $v_k = \frac{1}{|C_k|}\sum_{(x,y)\in C_k}(x, y)$. Chains were simplified with RDP (§14.5) at $\varepsilon = 2.5$ px.

**Collinear A\* bridging.** Traffic-light icons, station boxes and lift badges punch 15–45 px gaps into routes. For each dead end $u$, walking back $k \le 8$ px to $\mathbf{q}_{\mathrm{ref}}$ gave the outward direction $\hat{\mathbf{d}}_u = (u - \mathbf{q}_{\mathrm{ref}})/\|u - \mathbf{q}_{\mathrm{ref}}\|$. Two dead ends at distance $L = \|v - u\| \in [4, L_{\max}]$ with chord $\hat{\mathbf{u}}_{uv} = (v - u)/L$ were paired when they faced each other within $\arccos 0.78 = 38.7°$:

$$ \hat{\mathbf{d}}_u\cdot\hat{\mathbf{u}}_{uv} > 0.78 \quad\text{and}\quad -\hat{\mathbf{d}}_v\cdot\hat{\mathbf{u}}_{uv} > 0.78. $$

A grid A\* with the Euclidean heuristic $h(\mathbf{x}) = \|v - \mathbf{x}\|$ then searched for the cheapest 8-connected path, each step of length $\ell \in \{1, \sqrt2\}$ costing $\ell\cdot w(\mathbf{x})$ with $w = 1.0$ on path pixels (dashed trails), $2.2$ on icons and labels ($\Delta E \ge 9$ from the canvas colour) and $10.0$ on open canvas ($\Delta E < 9$), within a budget of $3.2L$. A 24 px traffic-light icon across a road: $24 \times 2.2 = 52.8 \le 3.2 \times 24 = 76.8$, bridged. Two cul-de-sacs 24 px apart across cream background: $24 \times 10 = 240 > 76.8$, refused. The 38° cone and the cost-per-length budget survive in `solve.rs` (§15.2); the pairwise A\* became a Dijkstra search from each dead end, because a gap's other side is not always a dead end (T-junctions).

## H.2 Retired detectors and parameters

| Then | Now | Why it changed |
|---|---|---|
| **`detect_snowy_pine_trees`**: forest flagged where lightness standard deviation $\sigma_{L^*} \ge 8$, blue shadow bias $\bar b^* < -2$, a snow-plus-shadow texture mix, dilated weak-ridge density $\ge 0.025$ and coherence $< 0.72$; its box-blur variance $E[L^2] - E[L]^2$ was clamped at 0 before the square root (a guard against `-0.0` and `NaN` from cancellation) | removed; a generic tree mask (density > 0.13, coherence < 0.58, §13.3) exists but is **off by default** | ski maps now use colour classes (§12.3), not ridges; the snowy-pine rule was tuned to one panorama |
| **`compute_ski_priors`**: on wide coloured ribbons (half-width ≥ 4 px, chamfer EDT ≥ 12), boundary pixels with EDT ≤ 6 were suppressed (against double-edge ridges) and a synthetic spine injected where EDT / local max EDT ≥ 0.72 | removed; `ribbon_mask` comes from `ski_runs` | the ribbon's medial axis now comes from thinning the run mask itself |
| ridge magnitude $\sigma^2\max(0, \pm\lambda_1)$ with sign by polarity, **maximum over channels** | $\sigma^2|\lambda_1|\max(0, 1 - |\lambda_2|/|\lambda_1|)$, **root-sum-of-squares** over channels (§13.1) | the anisotropy factor rejects blobs; RSS counts weak edges present in two channels |
| CFAR $R/\max(\mu_R, \text{floor})$ | $s/(\mu_s + \text{floor})$, floor 2.0 (§13.2) | the sum is smooth where $\mu \approx$ floor; the max had a kink |
| NMS by **bilinear interpolation** of the neighbours along $\mathbf{v}_1$ | the neighbours at the **rounded** normal direction, on the raw strength | cheaper and equally stable at one-pixel crest width |
| VLM budget ≤ 90 s per request | 240 s (`DEFAULT_VLM_TIMEOUT_SECONDS`) | label strips and a 12B model on a laptop GPU |
| the phone waits 330 s for a scan | background scan jobs (§22.4) | ski boards on a phone take up to 327 s |
| Smart Search chips: grades and path types (`easy`, `trail`, `step-free`) | the map's own places (§20.1) | grade words meant nothing on a city map |
| a `Step-free` toggle in the top row | the GPS information button; step-free is a Smart Search filter | the toggle was rarely used and crowded the row |

## H.3 Corrections to the earlier documents

- The worked transposition example gave $\cos\bar\phi \approx 0.8115$ for $\bar\phi = 35.71654°$; the correct value is $0.8119150$ (used in §5).
- The old architecture notes said $\cos\varphi$ varies "by about 0.02 %" across a map and Web Mercator departs "under 0.1 m". Across 4 km of latitude at 36° it varies by 0.045 % (±0.023 % about the mean), and the departure reaches 0.226 m (§8).
- The undergraduate notes described thinning in `trace.rs` as Zhang–Suen. The server thins by priority-ordered simple-point removal (§14.3); Zhang–Suen is the phone's algorithm.
- `gps-signal.js` calls the reported accuracy "68 % radius as reported by the Geolocation API"; that is Android's definition, the W3C specification asks for 95 % (§21.1).

\newpage

# Annotated bibliography

**Projections and geodesy**

- Snyder, J. P. (1987). *Map Projections: A Working Manual.* USGS Professional Paper 1395. The reference for every projection formula used here: the equirectangular, the Mercator and its scale factor $\sec\varphi$, the radii of curvature. Readable, with worked numbers.
- National Imagery and Mapping Agency (2000). *Department of Defense World Geodetic System 1984.* TR8350.2, 3rd ed. The defining parameters of WGS84 ($a$, $1/f$) behind the $N/M$ ratios of §8.
- EPSG:3857, *WGS 84 / Pseudo-Mercator.* The spherical Web Mercator used by every web map tile, and why it is "pseudo".

**Geometry and vision**

- Hartley, R. & Zisserman, A. (2004). *Multiple View Geometry in Computer Vision*, 2nd ed. Cambridge. Homographies, the DLT, Hartley normalization and conditioning (§6); the standard text.
- Szeliski, R. (2022). *Computer Vision: Algorithms and Applications*, 2nd ed. Springer (free online). Image formation, filtering, morphology, feature detection; the broad map of the territory of Part III.
- Umeyama, S. (1991). "Least-squares estimation of transformation parameters between two point patterns." *IEEE TPAMI* 13(4). The closed-form similarity from $n$ point pairs (§5).
- Bookstein, F. L. (1989). "Principal warps: thin-plate splines and the decomposition of deformations." *IEEE TPAMI* 11(6). The spline that bends the homography through every pin (§7).
- Lindeberg, T. (1998). "Edge detection and ridge detection with automatic scale selection." *IJCV* 30(2). Scale-normalized derivatives and why the $\sigma^2$ factor finds a line's width (§13).
- Frangi, A. F. et al. (1998). "Multiscale vessel enhancement filtering." *MICCAI*. Hessian eigenvalue ratios as a "line-ness" measure, the ancestor of the anisotropy factor.
- Otsu, N. (1979). "A threshold selection method from gray-level histograms." *IEEE Trans. SMC* 9(1). The between-class-variance threshold of §10.3 and §11.
- Borgefors, G. (1986). "Distance transformations in digital images." *CVGIP* 34(3). Chamfer distances and the 3-4 weights (§14.1).
- Zhang, T. Y. & Suen, C. Y. (1984). "A fast parallel algorithm for thinning digital patterns." *CACM* 27(3). The two-sub-iteration thinning of §14.3.
- Ramer, U. (1972). "An iterative procedure for the polygonal approximation of plane curves." *CGIP* 1(3); Douglas, D. H. & Peucker, T. K. (1973). "Algorithms for the reduction of the number of points required to represent a digitized line or its caricature." *The Canadian Cartographer* 10(2). The same simplification, found twice (§14.5).
- Sharma, G., Wu, W. & Dalal, E. N. (2005). "The CIEDE2000 color-difference formula." *Color Research & Application* 30(1); and IEC 61966-2-1 (sRGB). Lab, $\Delta E$ and the sRGB transfer curve (§10.1); a reminder that $\Delta E_{76}$ is the simplest of several colour differences.

**Graphs and queries**

- Dijkstra, E. W. (1959). "A note on two problems in connexion with graphs." *Numerische Mathematik* 1. Two pages; still the best introduction to §19.
- Hart, P. E., Nilsson, N. J. & Raphael, B. (1968). "A formal basis for the heuristic determination of minimum cost paths." *IEEE Trans. SSC* 4(2). A\* and admissibility.
- Cormen, T. H., Leiserson, C. E., Rivest, R. L. & Stein, C. (2022). *Introduction to Algorithms*, 4th ed. MIT Press. Proofs for Dijkstra, Kruskal and union–find (§15.3, §19).
- Robinson, I., Webber, J. & Eifrem, E. (2015). *Graph Databases*, 2nd ed. O'Reilly (free online); and the openCypher project, *Cypher Query Language Reference*. The property-graph model and the Cypher of Part IV.

**GNSS**

- Kaplan, E. D. & Hegarty, C. J. (eds.) (2017). *Understanding GPS/GNSS: Principles and Applications*, 3rd ed. Artech House. Error budgets, C/N₀, multipath.
- Misra, P. & Enge, P. (2011). *Global Positioning System: Signals, Measurements, and Performance*, revised 2nd ed. Ganga-Jamuna. Accuracy measures (CEP, 2DRMS) derived carefully.
- W3C, *Geolocation API* (Recommendation), `GeolocationCoordinates.accuracy`: the 95 % confidence wording; and MDN Web Docs, `GeolocationCoordinates.accuracy`.
- Android Developers, `android.location.Location#getAccuracy()` (68 % confidence) and `android.location.GnssStatus` (`usedInFix`, `getCn0DbHz`).
- RFC 7240, *Prefer Header for HTTP* (`respond-async`, §22.4); RFC 7946, *The GeoJSON Format* (`[longitude, latitude]`).

\newpage

# Appendix: regenerating figures and building a PDF

## A.1 Regenerating the figures

Every figure in this guide is drawn by one script from the mathematics it illustrates (no screenshots, no hand-drawn diagrams):

```text
python3 docs/assets/generate_figures.py
```

It needs Python 3 with NumPy and Matplotlib, writes the PNGs next to itself in `docs/assets/`, and produces the same images on every run (every random draw is seeded).

## A.2 Building a PDF

The guide is Markdown with LaTeX mathematics. With pandoc and a XeLaTeX installation:

```bash
pandoc docs/TRAILGRAPH_GUIDE.md -o trailgraph-guide.pdf \
  --pdf-engine=xelatex -V CJKmainfont="Noto Sans CJK JP" \
  --highlight-style=tango --resource-path=docs
```

The CJK font is needed for the Japanese map labels quoted in the text. Without LaTeX, `pandoc docs/TRAILGRAPH_GUIDE.md -s --mathml --resource-path=docs -o guide.html` gives a standalone HTML page that any browser prints to PDF.

## A.3 Notation

| Symbol | Meaning |
|---|---|
| $(x, y)$ | image pixel, $x$ right, $y$ down |
| $z = x - iy$ | pixel as a complex number with the $y$ axis flipped up |
| $\varphi, \lambda$ | latitude, longitude (degrees in code, radians in formulas) |
| $\gamma = \cos\bar\varphi$ | longitude compression at the map's mean latitude |
| $w = \gamma\lambda + i\varphi$ | ground position as a complex number (isotropic degrees) |
| $c, b$ | complex scale-rotation and translation of the similarity, $w = cz + b$ |
| $\mathbf{H}$ | $3\times3$ homography (§6) or Hessian (§13), by context |
| $\sigma$ | blur scale (Part III) or per-axis GNSS error (Part V) |
| $L^*, a^*, b^*, C^*, h$ | CIE Lab lightness, axes, chroma, hue |
| $\Delta E_{76}$ | Euclidean Lab distance |
| $W = L^* - 1.5\,C^*$ | whiteness (§10.4) |
| $R_{\mathrm{rel}}$ | CFAR-normalized ridge strength |
| $t^\star$ | clamped projection parameter on a segment |
| $\delta(u, v)$ | true shortest-path distance |

## A.4 Glossary

- **Anchor / pin**: a pixel on the photo paired with its GPS position.
- **Band**: a stroke of roughly constant width; a road on a town map.
- **Bearing**: the map's rotation on screen, degrees clockwise.
- **CEP**: circular error probable, the 50 % circle.
- **CFAR**: constant false-alarm rate; dividing a detector's output by its local level.
- **C/N₀**: carrier-to-noise density of a satellite signal, dB-Hz.
- **Dead end**: a path node with one edge.
- **GSD**: ground sample distance, metres per pixel.
- **Junction**: a path node where three or more edges meet, or a split point.
- **Medial axis**: the centre line of a shape, the ridge of its distance transform.
- **Map view**: the original photo shown north-up on the map with paths and places aligned.
- **POI**: point of interest, a place with a name.
- **Rectification**: warping an oblique photo onto the ground plane.
- **Snap**: attach a place or a position to the nearest point of a path.
- **Standalone scan**: the on-device pipeline that runs without any server.
- **VLM**: vision-language model; reads labels.
