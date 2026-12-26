# 23. Data structures, complexity and numerical guards

### 23.1 The pipeline at a glance

$W, H \le 1280$ are the work image's dimensions, $P$ the number of POIs, $V$ and $E$ vertices and edges, $S$ the total number of polyline vertices.

| Stage | Entry point | Algorithm | Time | Space |
| :------- | :---------------- | :-------------------- | :------------- | :-------- |
| decode and shrink | `lib.rs::process_map_image` | triangle-filter downscale if $\max(W_0, H_0) > 1280$ | $O(W_0H_0)$ | $O(WH)$ |
| map region | `map_region::detect_map_region` | chroma Otsu, EDT closing, hole filling | $O(WH)$ | $O(WH)$ |
| VLM | `plan::plan_map_with_fallback`, `map_labels` | HTTP chat completions; JSON repair; one request per label strip | network-bound, ≤ 240 s per request | $O(P)$ |
| evidence | `classical::compute` (+ `band`, `park_paths`, `ski_runs`) | Lab, 6-scale Hessian via 3-pass box blurs, CFAR, NMS; bands by Otsu + EDT | $O(K\,WH)$, $K = 6$ | about $12 \times 4WH$ bytes |
| tracing | `trace::trace` | hysteresis, chamfer EDT, priority-ordered thinning, graph walk, RDP | $O(WH\log WH)$ worst case, $O(WH)$ in practice | $O(WH)$ |
| style | `style::classify` | ink sampled every 2 px along each edge, median Lab, dashed detection, legend | $O(S)$ | $O(E)$ |
| bridging | `solve::solve` | bounded 8-neighbour Dijkstra per dead end, Kruskal union–find, edge splitting | $O(N_{\mathrm{ends}}\cdot X\log X)$, $X \le 32\,768$ | $O(WH + X)$ |
| rectification | `rectify::Rectification` | normalized DLT, thin-plate spline, Newton per vertex | $O(n^3 + WH)$ | $O(WH)$ |
| merge | `merge::merge_graph` | perpendicular projection, arc-sorted coalesced splits, similarity + haversine | $O(P\cdot S)$ | $O(V + E + S)$ |
| persistence | `graph::persist_merged_graph` | parameterized Cypher `CREATE`s (label-indexed `Junction(id)` / `POI(id)`), `:NEAR` rebuild | $O(V + E)$ indexed statements (~2 s for Niseko) | file pages + WAL |
| OSM batch diff write | `graph::osm_store::write_by_id` | single-scan chunked `WHERE x.id IN $ids` (2,000 IDs/chunk, `$by_id[x.id]`) | $O(E + R)$ (~46 ms/2,000 edges vs. ~28 s with `UNWIND`) | $O(R)$ params |
| routing | `graph::routing::route_with_options` | Dijkstra with a binary heap over pruned in-memory adjacency list | $O((V + E)\log V)$ (~1 ms) | $O(V + E)$ |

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
6. **Storage & RelateDB guards.**
   - **Flat `mid` & `node_ref_coords` lists:** RelateDB 1.5 rejects lists of maps on relationship properties (`InvalidPropertyValueType`, §17.4), so polylines serialize as flat `[lat0, lon0, …]` `f64` arrays while `decode_midpoint_list` still decodes legacy `[{lat, lon}, …]` maps.
   - **Exclusive writer lock & safe export/import:** one `DATA_DIR` per process/test suite, TCP port bound *before* opening `trailgraph.rl`, whole-database exports flush via `checkpoint_if_pending` → scratch copy → `Database::clone` (`src/graph/database_export.rs`, §17.6), and `.rl` uploads load via `Database::open_ephemeral` (`src/graph/database_import.rs`) with RAII `ScratchFiles` cleanup.
   - **Subgraph namespace isolation:** `:MapImage` nodes carry `image_of` (no `scn` / `map_id`), and `:OsmSeed` / `:OsmRemovalCandidate` nodes carry `osm_map_id` (no `scn` / `map_id`), so routers, share bundles, and map deletes never mix non-routable metadata into the trail network.
   - **Label-indexed writes & chunked batch updates:** `create_node_id_indexes` (`src/graph/browser_export.rs`) creates `Junction(id)` and `POI(id)` indexes (cutting Niseko write time from 31 s to 2 s), and `write_by_id` (`src/graph/osm_store.rs`) chunks `WHERE x.id IN $ids` at 2,000 rows to avoid RelateDB's $O(R \cdot E)$ `UNWIND` full-scan cliff (§17.5).
