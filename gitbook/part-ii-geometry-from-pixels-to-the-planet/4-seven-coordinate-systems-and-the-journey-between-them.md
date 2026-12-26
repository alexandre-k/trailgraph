# 4. Seven coordinate systems and the journey between them

A point on the signboard is written down in up to seven different ways on its way to your screen. Most bugs in this kind of software are a point written in one system and read in another, so it is worth naming them all once.

| # | System | Units and orientation | Who uses it |
| :--- | :---------------------- | :---------------- | :----------------------- |
| 1 | **Photo pixels** $(x, y)$ | px; origin top-left, $y$ down | the uploaded photo, CV, pins |
| 2 | **VLM grid** $[0, 1000]^2$ | thousandths of width and height, $y$ down | what the VLM is asked to answer in |
| 3 | **UV** $[0, 1]^2$ | fractions of width and height | everything about POIs after parsing (`normalize_poi_coords_to_uv`) |
| 4 | **Flipped complex plane** $z = x - i\,y$ | px; imaginary axis up | the similarity fit |
| 5 | **Local tangent plane** $w = \gamma\lambda + i\,\phi$, or metres east/north | degrees (isotropic) or m | the similarity fit; rectification works in metres |
| 6 | **WGS84** $(\phi, \lambda)$ | degrees on the ellipsoid | RelateDB, GeoJSON (as `[lon, lat]`), GPS |
| 7 | **Web Mercator layer and screen pixels** | px; $y$ down; the screen also rotates | Leaflet, the drawing |

![The journey of one point: photo pixels, the VLM's 0–1000 grid, the flipped complex plane, the similarity, and the WGS84 overlay. The same five panels are the five steps of `pixel_to_gps`.](../assets/transform_journey.png)

> **The Big Picture.** A photo counts its rows from the top down; a map counts north upwards. A sloppy program forgets to flip, and your map comes out upside down and mirror-imaged, which is surprisingly easy to miss on a symmetric park (until you try to walk to the café and end up in a parallel-universe parking lot). TrailGraph flips once, at a single, well-tested place.

{% hint style="info" %}
**Core Concept: Tangent Plane, Conformal, and Anisotropic.**
Imagine pressing a stiff sheet of cardboard against the side of an orange at one spot. Right where it touches, the curved orange looks flat—that flat sheet is the **tangent plane**.

A map is **conformal** (from *con-form*, "same shape") if tiny squares and circles on the ground stay true squares and circles on the map, without getting squished in one direction. If east–west distances get stretched differently from north–south distances, the map is **anisotropic** (*an-* "not", *iso-* "equal", *tropic* "direction")—like printing a photo on a rubber band and pulling only sideways.
{% endhint %}

![Visualizing isotropy vs. anisotropy: on a conformal grid (left), circles stay true circles. On an anisotropic grid (right)—like a map printed on a rubber band pulled sideways, or raw unscaled longitude/latitude degrees—circles squash into ovals.](../assets/concept_anisotropy_rubberband.png)

**In the codebase (Rust): how `detect_coord_space` stops coordinate mix-ups.** When a vision-language model (VLM) returns POI coordinates, [`detect_coord_space`](file:///home/alex/Documents/trailgraph/src/plan.rs#L307-L336) inspects the *entire batch* once before picking a single coordinate space:

```rust
// src/plan.rs — pick ONE coordinate space for the whole reply
let all_unit = finite_points.iter().all(|point| {
    (0.0..=1.0).contains(&point[0])
        && (0.0..=1.0).contains(&point[1])
});
if all_unit {
    return CoordSpace::UnitFloat;
}
let exceeds_thousand = finite_points
    .iter()
    .any(|point| point[0] > 1000.0 || point[1] > 1000.0);
if exceeds_thousand && image_width > 1.0 && image_height > 1.0 {
    return CoordSpace::RawPixels {
        width: image_width,
        height: image_height,
    };
}
CoordSpace::NormalizedThousand
```

{% hint style="warning" %}
**Chapter 4 Workshop — Coordinate Systems & Teleporting Toilets! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A pixel sits at `(x = 300, y = 200)` in photo coordinates (where $y$ points **down**). Write its flipped complex coordinate $z = x - iy$. If you forget the minus sign on $y$, which way does the map flip?
- **Level 2 — Field Practice (Intermediate):** A VLM inspects a `1280 × 960` station board and returns `Toilet` at `[0.8, 0.9]` and `Exit A` at `[450, 620]`. Which `CoordSpace` does `detect_coord_space` select for the batch, and what pixel coordinate `(x, y)` does `Exit A` land on?
- **Level 3 — Deep Dive (Difficult):** Suppose a VLM returns 10 places in `[0, 1000]` coordinates, including a genuinely top-left entrance at `[1, 1]` and a central station at `[500, 500]`. Explain what happens if a naive parser classifies *each point individually* instead of choosing one space per reply—and calculate how many pixels `[1, 1]` teleports on a `1000 × 1000` photo!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. Plug $x = 300, y = 200$ into $z = x - iy$: **$z = 300 - 200i$**.
  2. Forgetting the minus sign keeps $y$ pointing downward while north points upward—so the map comes out **mirror-imaged upside down** (east and west swapped or north and south flipped)!
  *Why it matters in TrailGraph:* Complex multiplication can spin and zoom, never mirror—so flipping $y$ once up front makes photo space right-handed, matching Earth's `(east, north)`.

- **Level 2 (Field Practice):**
  1. `all_unit` is `false` because `Exit A` has `450 > 1.0`.
  2. `exceeds_thousand` is `false` because no value exceeds `1000.0`.
  3. Therefore `detect_coord_space` picks **`CoordSpace::NormalizedThousand`** (`[0, 1000]` grid) for the entire batch.
  4. Convert `Exit A`: UV $= (450/1000,\; 620/1000) = (0.45, 0.62)$. Multiply by `(1280, 960)`:
     $$x = 0.45 \times 1280 = \mathbf{576\text{ px}}, \qquad y = 0.62 \times 960 = \mathbf{595.2\text{ px}}.$$
  *Why it matters in TrailGraph:* Normalizing everything into `[0, 1]` UV means downscaling the photo for the VLM never shifts a single POI!

- **Level 3 (Deep Dive):**
  1. A point-by-point parser sees `[1, 1]` has both values in `[0.0, 1.0]`, so it misclassifies `[1, 1]` as `UnitFloat` (`UV = (1.0, 1.0)` $\to$ pixel **`(1000, 1000)`**, bottom-right corner!) instead of `[0, 1000]` (`UV = (0.001, 0.001)` $\to$ pixel **`(1, 1)`**, top-left corner!).
  2. Teleport distance: $\sqrt{(1000 - 1)^2 + (1000 - 1)^2} = 999\sqrt{2} \approx \mathbf{1\,413\text{ px}}$—literally across the entire diagonal of the map!
  *Why it matters in TrailGraph:* One coordinate-space decision per payload (`src/plan.rs`) eliminates split-brain POI teleportation forever.
{% endhint %}

> **Under the Hood.** Steps 2 → 3 happen in `src/plan.rs`: a VLM may answer in $[0, 1]$ floats, $[0, 1000]$ integers or raw pixels, and it does not always say which. `detect_coord_space` decides **one space for the whole reply** (all values in $[0,1]$ → unit floats; any value above 1000 with known image size → raw pixels; otherwise the $[0, 1000]$ grid), so a reply never mixes interpretations point by point (otherwise half the toilets in Tokyo would quietly teleport into the top-left corner of the map); out-of-range, `NaN` and infinite values are dropped. Steps 4 → 6 are `pixel_to_gps` and `AffineTransform::apply` in `src/graph/types_and_helpers.rs` (mirrored by `createPixelToGpsTransform` / `applyPixelToGpsTransform` in `web/js/coord-math.js`). Step 7 is Leaflet's job; Chapter 9 explains how the rotated screen relates to it.
