# TrailGraph Engineering & Systems Reference (For Developers)

This guide documents algorithms, complexity bounds, numerical stability guards, Rust/JS data structures, RelateDB property-graph schema, and HTTP API contracts across the unified `trailgraph` codebase.

---

## 1. End-to-End Architecture & Complexity

| Stage | Module / Entry Point | Algorithm | Time Complexity | Space |
|---|---|---|---|---|
| Image decode + resize | `src/lib.rs::process_map_image` | Triangle downscale if $\max(W,H) > 1280$ | $O(W_0 H_0)$ | $O(WH)$ |
| VLM planning | `src/plan.rs::plan_map_with_fallback` | HTTP JSON chat completion (`VLM_URL`), truncated JSON repair, fixture/offline fallback | Network-bound ($\le 90\text{ s}$) | $O(P)$ POIs |
| Pixel evidence | `src/classical.rs::compute` | sRGB $\to$ Lab, 6-scale 3-pass `box_blur` Hessian, CFAR norm, NMS, ski priors, pine texture mask | $O(K \cdot W H)$ ($K=6$ scales, separable $O(1)$ per pixel/blur) | $\sim 12 \cdot 4WH$ bytes |
| Skeleton tracing | `src/trace.rs::trace` | Hysteresis, component filtering, 2-pass `chamfer_edt`, simple-pixel thinning, degree graph + smooth + `rdp` | $O(WH \log(WH))$ worst-case thinning; practically $O(WH)$ | $O(WH)$ |
| Style classification | `src/style.rs::classify` | Nearest-background $\Delta E_{76}$ / high-chroma sampling every $2\text{ px}$, median ink Lab, dashed & legend mapping | $O(\sum_e L_e)$ | $O(E)$ |
| Connectivity solver | `src/solve.rs::solve` | Bounded 8-neighbor Dijkstra per degree-1 endpoint + Kruskal Union-Find + edge splitting | $O(N_{\mathrm{ep}} \cdot E_{\mathrm{cap}} \log E_{\mathrm{cap}})$, $E_{\mathrm{cap}} \le 32{,}768$ | $O(WH + E_{\mathrm{cap}})$ |
| POI edge-split & GPS | `src/merge.rs::merge_graph` | Segment projection, arc-sorted coalesced splitting, complex similarity projection + Haversine | $O(P \cdot S_{\mathrm{total}})$ segments | $O(V + E + S_{\mathrm{total}})$ |
| Graph persistence | `src/graph/types_and_helpers.rs` | Parameterized RelateDB Cypher inserts (`:MapRecord`, `:Junction`, `:POI`, edges) + checkpoint | $O(V + E)$ statements | `.rl` B-tree pages |
| Query & routing | `src/graph/routing.rs`, `src/server.rs` | Cypher `query_with_params` / distance-weighted Dijkstra `BinaryHeap` | $O((V+E)\log V)$ | $O(V + E)$ |

Here $W, H$ are working image dimensions ($\le 1280$), $P$ is POI count, $V$ vertex count, $E$ edge count, and $S_{\mathrm{total}}$ total polyline vertices.

---

## 2. Core Data Structures

### 2.1 Rust Backend (`src/`)

- **`classical::Evidence`** (`src/classical.rs`): Holds `w`, `h`, normalized ridge probabilities `centerline: Vec<f32>`, `road_like: Vec<f32>`, masks `text`, `tree`, `excluded` (`outside || tree`), `lift_mask`, `ribbon_mask`, `resolved_mode: ExtractionMode`, `ridge`, `lab: Vec<[f32; 3]>`, `bg: Vec<[f32; 3]>`, and `strong_thr`.
- **`trace::TraceGraph`** (`src/trace.rs`): Topology graph with `w`, `h`, `nodes: Vec<Node>` (`pos: [f32; 2]`), and `edges: Vec<Edge>` (`a`, `b`, `pts`, `length`, `width`, `mean_p`, `text_frac`). `endpoints(tangent_len)` returns outward unit tangents for every degree-1 node; `edge_label_raster()` builds component + edge ID rasters in $O(S_{\mathrm{total}})$ via Bresenham rasterization.
- **`style::EdgeStyle`** (`src/style.rs`): Per-edge `ink_lab`, `family: ColorFamily`, `kind: EdgeKind`, `difficulty: Difficulty`, `coverage: f32`, `is_dashed: bool`. `to_wire_attributes(extraction_mode)` deterministically maps `(kind, family, difficulty, is_dashed)` to RelateDB `(edge_type, kind, difficulty, hex_color)`.
- **`solve::SolvedGraph`** (`src/solve.rs`): Compacted `nodes`, `edges: Vec<SolvedEdge>` (with `provenance: EdgeProvenance::Traced | EdgeProvenance::Bridged { geodesic_cost, crosses_text }`), `bridges_added`, `bridged_length_px`, `component_count`.
- **`merge::MergedGraph`** (`src/merge.rs`): Map-scoped `junctions: Vec<MergedJunction>`, `pois: Vec<MergedPoi>`, `edges: Vec<MergedEdge>`, and `unsnapped_poi_ids`. Each vertex/edge stores both pixel coordinates (`pixel_coord`, `polyline_px`) and transposed WGS84 coordinates (`latitude`, `longitude`, `polyline_gps`) plus Haversine `distance_meters`. `to_geojson()` outputs RFC 7946 `[longitude, latitude]` coordinates.
- **`graph::AffineTransform` & `GeoBounds`** (`src/graph/types_and_helpers.rs`): Complex-plane similarity transform (`scale_rotate`, `translation`, `longitude_scale`) with exact `apply`, `inverse`, `meters_per_pixel`, and `image_bounds`.

---

## 3. Numerical Stability & Implementation Guards

1. **Degenerate Anchor Protection (`pixel_to_gps`)**:
   - Rejects pixel anchor pairs with Euclidean separation $< 10^{-3}\text{ px}$ (`Err("anchors must be distinct pixels")`).
   - Clamps $\cos(\bar{\phi})$ at `1e-4` in both Rust (`pixel_to_gps`) and JS (`createAffineTransform`) to prevent division by zero near the poles.
2. **Coordinate Normalization (`plan::normalize_coord`)**:
   - Automatically disambiguates VLM outputs in normalized `[0, 1]`, `[0, 1000]`, or raw pixel coordinates `[0, W] x [0, H]` (`raw > 1000` or near exact image dimensions), discarding out-of-range / NaN / `Inf` coordinates.
3. **NaN-Safe Floating Point Sorting (`style::median`, `solve`, `merge`)**:
   - All float comparisons use `.total_cmp(...)` instead of partial ordering unwraps.
4. **Zero-Length Segment & Coalesced Split Safety (`solve`, `merge`)**:
   - Orthogonal segment projection guards `len_sq < 1e-9` (returning parameter $t = 0.0$).
   - Multiple POIs projecting within `merge_split_tolerance_px` (`2.5 px`) on the same edge coalesce onto a shared `:Junction` instead of creating degenerate zero-length sub-edges.
   - `push_distinct_point` drops redundant intermediate polyline vertices closer than `0.05 px`.
5. **RelateDB 1.5.0 Type Constraints**:
   - RelateDB 1.5.0 rejects nested lists-of-maps in relationship properties (`InvalidPropertyValueType`). Intermediate GPS polyline vertices (`mid`) are persisted as flat float lists `[lat0, lon0, lat1, lon1, ...]`; decoders in `graph/types_and_helpers.rs` and `graph/routing.rs` read both flat float arrays and legacy `[{lat, lon}, ...]` maps transparently.
   - `Database::open` holds a file lock on `trailgraph.rl`; each test suite and server instance uses an isolated `DATA_DIR` directory.
6. **Box-Blur Variance Floor**:
   - `detect_snowy_pine_trees` clamps `(lum_sq_mean - lum_mean * lum_mean).max(0.0)` before `.sqrt()` to guard against floating-point cancellation producing `-0.0` / `NaN`.

---

## 4. RelateDB Property-Graph Schema

Every uploaded map receives a unique `map_id` (e.g., `map-1796604890-1`), also stamped onto vertices/edges as `scn` and `map_id` for isolation alongside demo scenarios (`park`, `ski`, `forest`, `subway`).

### Node Labels & Key Properties

- **`:MapRecord`**: `{ id, map_id, name, map_type, created_at, image_width, image_height, center_lat, center_lon, min_lat, max_lat, min_lon, max_lon, transform_json, image_path, vlm_status, source, node_count, poi_count, edge_count }`
- **`:Junction`**: `{ id, name, kind: 'junction', lat, lon, px_x, px_y, split, scn, map_id, hidden: true, goal: false }`
- **`:POI`**: `{ id, name, kind, category, lat, lon, px_x, px_y, scn, map_id, hidden: false, goal, snapped }`
- Legacy demo vertices also include `:GPS` (`id: 'user'`) and `:Exit` alongside `:POI` / `:Junction`.

### Relationship Types & Directionality

- **`(:POI)-[:SNAPPED_TO]->(:Junction)`**: `{ dist_m, snap_px, difficulty: 'easy', step_free: true, source: 'merge', scn, map_id }` (traversed bidirectionally in routing and Cypher `- [:SNAPPED_TO|...] -(...)`).
- **`(:Junction)-[:SKI_RUN]->(:Junction)`**: Bidirectional (`forward` + `-rev` with reversed `mid` array); `{ id, mid, dist_m, kind: 'ski_run', difficulty: 'beginner'|'intermediate'|'expert', step_free, source, scn, map_id, color, bridged, confidence, bidirectional: true }`.
- **`(:Junction)-[:LIFT_TO]->(:Junction)`**: Directed uphill (`start_y >= end_y` in image space); `{ id, mid, dist_m, kind: 'lift', difficulty: 'easy', color: '#F97316', bidirectional: false, ... }`.
- **`(:Junction)-[:PATH_TO]->(:Junction)`** / **`:EXIT_TO`**: Bidirectional trail/road/walkway links (`is_dashed` -> `kind: 'trail'`, solid -> `kind: 'road'`).

---

## 5. HTTP REST & Cypher API (`src/server.rs`)

- **`GET /health`** -> `200 OK` (`"ok"`).
- **`POST /api/maps`** (also aliased at `/api/scan-map` for legacy clients):
  - Accepts either `multipart/form-data` (`image`, `pin1_px`, `pin1_gps`, `pin2_px`, `pin2_gps`, optional `name`, `map_type`, `scale_m_per_px`, `vlm_fixture`, `vlm_url`, `api_key`, `snap_threshold_px`) or JSON (`image_base64`, `anchor1_px`, `anchor1_gps`, ...).
  - Returns `201 Created`: `{ id, map_id, scenario, name, map_type, engine, vlm_status, created_at, image_width, image_height, image_url, bounds, transform, stats, geojson, graph: { all_nodes, network }, network, cypher_diff, credits_left }`.
- **`GET /api/maps`** -> `200 OK` `{ maps: [...] }` sorted newest first.
- **`GET /api/maps/{id}`** -> `200 OK` `{ id, scenario, name, map_type, image_url, bounds, transform, geojson, graph, suggested_cypher }`.
- **`GET /api/maps/{id}/image`** -> `200 OK` JPEG bytes of the working image saved under `$DATA_DIR/maps/{id}.jpg`.
- **`POST /api/maps/{id}/cypher`** (`{ "query": "...", "params": { ... } }`):
  - Automatically injects `$map_id` and `$scn` bound to `{id}` unless overridden in `params`.
  - Executes via `Connection::query_with_params` and `relate::query_result_to_wire`, returning `{ map_id, query, columns, column_types, rows, row_count, stats, elapsed_ms }`.
- **`GET /api/route?scenario=...&lat=...&lon=...&from=...&to=...&step_free=...&max_difficulty=...`**:
  - Runs distance-weighted Dijkstra avoiding `:MapRecord` nodes, traversing `:SNAPPED_TO` bidirectionally, respecting directed `:LIFT_TO` uphill constraints, and returning active route `edges`, `nodes`, `network`, `all_nodes`, `total_m`, `snap_m`, and a display `cypher` string.
