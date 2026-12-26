# 12. Bands: roads, walkways and ski runs as ink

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

{% hint style="warning" %}
**Chapters 11–12 Workshop — Park Borders, Hysteresis & Ski Badges! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A park signboard's green fill averages chroma $C^* = 16$, while the Monzen-nakachō city map averages chroma $C^* = 8.5$. Against `min_mean_fill_chroma = 12`, which map is accepted as a park signboard and which is handed to the town-road extractor?
- **Level 2 — Field Practice (Intermediate):** A trail on a ski map fades from probability `0.65` in sunlight to `0.35` under a pine shadow, while an isolated snowflake speck in open snow scores `0.40`. With hysteresis thresholds `hi = 0.50` and `lo = 0.25`, trace which of the three regions survive!
- **Level 3 — Deep Dive (Difficult):** On a Japanese ski panorama (like Togakushi), why does `trace_map_evidence` trace `LIFT_TO` chairlifts on a **separate mask** from ski runs instead of combining them into one binary mask before thinning? What disastrous routing bug would happen at every point where a chairlift passes *over* a black-diamond ski run?
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Park board: $16 \ge 12 \implies$ **ACCEPTED** as a park board (`park_paths.rs`, looking for unpainted pale walkways inside the green fill).
  - Tokyo station board: $8.5 < 12 \implies$ **REJECTED** as a park board and routed to `band.rs` (town roads!).
  *Why it matters in TrailGraph:* Stops city maps with scattered parks from mis-triggering the park-walkway extractor.

- **Level 2 (Field Practice):**
  - Sunlit trail (`0.65 >= 0.50`): **STRONG SEED** — lights up immediately!
  - Shaded trail (`0.35 >= 0.25`): touches the burning sunlit seed, so hysteresis grows right across the shadow — **SURVIVES!**
  - Isolated snowflake (`0.40 >= 0.25`, `< 0.50`): not touching any strong seed, so the fuse never reaches it — **DROPPED!**
  *Why it matters in TrailGraph:* Keeps faint shaded walkways unbroken while leaving open snow spotless.

- **Level 3 (Deep Dive):**
  - If chairlifts and ski runs shared one binary mask before thinning, every spot where an overhead lift cable crosses a ski slope would merge into a **4-way intersection junction**!
  - Dijkstra's router would then cheerfully instruct a beginner skier to *"jump off the chairlift mid-air 15 metres above the ground onto the expert slope below!"* Tracing lifts on their own mask keeps crossings strictly grade-separated (only joining at lift stations!).
  *Why it matters in TrailGraph:* Keeps skiers safely on the snow until the top station.
{% endhint %}
