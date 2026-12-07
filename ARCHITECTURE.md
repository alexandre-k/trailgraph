# TrailGraph Architecture

Unified Rust + Web + Capacitor application for turning illustrated trail/ski/station/town maps into GPS-referenced topological property graphs persisted in **RelateDB**.

```text
  Photo / Flyer / Signboard + 2 Pixel<->GPS Anchors
        |
        +---> [src/plan.rs]  OpenAI-compatible VLM (`VLM_URL` / `http://127.0.0.1:9931/v1/chat/completions`,
        |                        fixture, or CV-only fallback; `temperature=0.1`, `max_tokens=2048`, `240s` timeout)
        |                        -> POIs (`[0, 1000]` -> `[0.0, 1.0]` UV, `name`, `name_en`, 11 categories), `map_bbox`, legend
        v
  [src/classical.rs]  CIE Lab + 6-scale Hessian ridges + CFAR NMS + Ski priors + pine suppression
        |
        v
  [src/trace.rs]      Hysteresis + chamfer EDT + topology-preserving thinning + RDP polylines
        |
        v
  [src/style.rs]      Per-edge Lab ink sampling + hue family + dashed lift/trail classification
        |
        v
  [src/solve.rs]      Geodesic Dijkstra bridging + style compatibility / T-junction snaps + Kruskal UF
        |
        v
  [src/merge.rs]      POI-to-segment projection -> coalesced edge splits -> `:SNAPPED_TO` -> GPS GeoJSON
        |
        v
  [src/graph/*]       RelateDB (`trailgraph.rl`) persistence (`:MapRecord`, `:Junction`, `:POI`, edges)
        |             + Cypher (`POST /api/maps/{id}/cypher`) + Dijkstra routing (`GET /api/route`)
        v
  [web/]              Leaflet map, bounds image overlay, History sheet, interactive Cypher drawer
```

## Module Map

### Rust Core & Server (`src/`)
- **`src/lib.rs`**: Orchestrates `process_map_image` (`ProcessMapRequest` -> `ProcessedMap`) and re-exports `pixel_to_gps`, `AffineTransform`, `GeoBounds`, and `haversine`.
- **`src/main.rs`**: CLI/daemon entry point opening `$DATA_DIR` (`trailgraph.rl`, seeding demo scenarios if empty) and serving the Axum router on `0.0.0.0:$PORT` (`3000` default).
- **`src/classical.rs`**: Multi-scale CIE Lab Hessian ridge detector (`ExtractionMode`: `Auto`, `General`, `Ski`, `Town`, `Station`), wide-ribbon EDT spine extraction + outer border suppression, dashed-orange lift closing, legend banner masking, and snowy pine forest texture suppression.
- **`src/trace.rs`**: Hysteresis thresholding, chamfer 3-4 Euclidean Distance Transform (`chamfer_edt`), simple-pixel thinning, degree-based junction splitting, spur pruning, smoothing, RDP simplification, and `TraceGraph::edge_label_raster`.
- **`src/style.rs`**: Samples ink Lab colors around each edge, identifies `ColorFamily` & `is_dashed`, maps legend entries to `(EdgeKind, Difficulty)`, and emits RelateDB/GeoJSON wire attributes (`to_wire_attributes`).
- **`src/solve.rs`**: Runs bounded 8-connected geodesic Dijkstra from dead-end endpoints, checks tangent cones, crossing guards, and style compatibility (plus short transverse T-junction snaps over colored slope interiors), and commits non-cyclic bridges via Kruskal Union-Find.
- **`src/plan.rs`**: Async VLM client (`VLM_URL` / `VLM_ENDPOINT`, default `http://127.0.0.1:9931/v1/chat/completions`, `gemma-3-12b-it-Q4_K_M`, `temperature: 0.1`, `max_tokens: 2048`, `240s` timeout) with exhaustive top-left-to-bottom-right 11-category POI prompt (`park`, `mall`, `store`, `station`, `hospital`, `school`, `shrine`, `bath`, `bus_stop`, `landmark`, `pin`), `[0, 1000]` -> `[0.0, 1.0]` UV coordinate normalization (`CoordSpace` / `normalize_poi_coords_to_uv`, decoupled from image downscaling), markdown fence stripping, LIFO stack-based truncated JSON repair, fixture loader (`load_plan_fixture`), and offline CV-only fallback (`plan_map_with_fallback`).
- **`src/merge.rs`**: Bridges small residual skeleton component gaps (`MergeParams::max_component_gap_px`), projects UV-normalized VLM POIs onto nearest major-component solved edges via `AffineTransform::apply_uv`, coalesces close splits, subdivides polylines at new `:Junction` split nodes, orients `LIFT_TO` edges uphill, transforms pixel geometry into WGS84 GPS coordinates, and exports RFC 7946 GeoJSON (`MergedGraph::to_geojson`).
- **`src/vlm.rs`**: Re-exports the active planner API (`PlanOutcome`, `PlanSource`, `VlmLegendEntry`, `VlmPlan`, `VlmPoi`, `plan_map_with_fallback`, `normalize_plan_value`).
- **`src/graph.rs` & `src/graph/*`**:
  - `types_and_helpers.rs`: `AffineTransform` (including `apply_uv` / `inverse_uv`), `GeoBounds`, `haversine`, `MapRecord`, `load_map_record`, `persist_merged_graph` (persisting `:POI` nodes with `name`, `name_en`, `category`, `lat`, `lon`, `px_x`, `px_y`, `scn`, `map_id`, `snapped`, `goal`, plus dual `:SNAPPED_TO` and bidirectional `:PATH_TO`/`:PATH` connector edges with `dist_m` / `distance_m` / `length_m`), `list_map_records`, `load_map_record_and_graph`, `delete_map_record` / `delete_all_map_records` (removing the `:MapRecord` plus all `scn`/`map_id`-scoped nodes, never demo scenarios), `get_map_image_path`, `execute_map_cypher` (with post-mutation POI auto-snapping: manual POIs are split onto the nearest road edge within `$snap_threshold_m`, default 80 m, and prefer the major network only when it is at most 15 m farther; POIs out of reach are left unconnected and listed in the response's `unsnapped`), plus legacy `seed_graph`.
  - `poi_snap.rs`: `replace_and_snap_map_pois`, `snap_unsnapped_pois_in_connection`, `is_refresh_pois_procedure_call`, `is_mutating_cypher`, major-component-aware edge splitting along GPS polylines (conserving Haversine `distance_m`), dual `:SNAPPED_TO` + bidirectional `:PATH_TO`/`:PATH` attachment, and `:MapRecord` count synchronization.
  - `routing.rs`: Distance-weighted Dijkstra (`route_with_options`) supporting `from`, `to` (resolved by node ID, exact `name`/`name_en`, or substring), `step_free`, and `max_difficulty`, multi-candidate origin snapping (the user's exact `(lat, lon)` becomes a virtual `user` node joined by straight `GPS_CONNECTOR` edges, weighted 2× as off-network walking, to `gps-snap-N` projections on the 6 nearest goal-reachable road polylines, so Dijkstra picks the entry point and `origin_snap.nearest_road_m` reports when the nearest road is disconnected from the goal; shared by `route_with_options` and `route_from_gps_cypher`), bidirectional `SNAPPED_TO`, directed `LIFT_TO`, plus stateless read-only Cypher routing `CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)` (`route_from_gps_cypher`, honoring optional `$max_difficulty` / `$step_free` params) returning `route_coords` and `total_dist` over undirected `-[:PATH|PATH_TO|SNAPPED_TO|LIFT_TO|SKI_RUN|EXIT_TO*]-` edges.
  - `seed_demo.rs`: Built-in demo scenarios (`park`, `ski`, `forest`, `subway`).
  - `scan_insert.rs`: Standalone synthetic path/POI insertion helper.
- **`src/server.rs`**: Axum HTTP server exposing `/health`, `POST /api/maps`, `GET /api/maps`, `DELETE /api/maps` (clear all), `GET /api/maps/{id}`, `DELETE /api/maps/{id}` (also removes the stored image), `GET /api/maps/{id}/image`, `POST /api/maps/{id}/pois/refresh`, `POST /api/maps/{id}/cypher` (including `CALL trailgraph.refresh_pois()` interception and post-mutation auto-snap), legacy `POST /api/scan-map`, `GET /api/route`, and static assets from `web/`.
- **Bench/Synthetic Crates (`trailgraph/`)**: `trailgraph/crates/trailgraph-synth` depends on root `trailgraph` (`path = "../../.."`) for synthetic benchmarks/examples. Legacy backups remain untouched in `src-bk/` and `src/skeleton.bk.rs`.

### Frontend & Build Scripts (`web/`, `scripts/`)
- `web/index.html`: Tailwind dark-slate UI, Leaflet map viewport, transposition modal, History sheet, and interactive Cypher drawer.
- `web/js/state.js`: Shared `appState`, `API_BASE` (`localStorage.tg_api`), and `HISTORY_STORAGE_KEY` (`"trailgraph_map_history_v2"`).
- `web/js/coord-math.js`: Coordinate/URL parser, crosshair projection math, pixel→GPS similarity transform (`createPixelToGpsTransform`, `applyPixelToGpsTransform`, `computeImageCornerLatLngs`, `computeImageLayerMatrix`), `normalizeHistoryTimestamp`, `mergeMapHistory`.
- `web/js/cypher-helpers.js`: Pure Cypher preset builders (`isRefreshPoisCypher`, `isRouteFromGpsCypher`, `injectUserGpsParams`, `buildCreatePoiCypher`, `updateCreatePoiCoordinatesInQuery`, `buildRouteFromGpsCypher`, `buildShortestPathCypher`) and path/route coordinate extraction (`extractCypherRouteFromResult`).
- `web/js/route-sync.js`: Reactive destination routing. `setRouteDestination` (POI marker tap or the `GPS → POI` preset) runs `CALL trailgraph.route_from_gps($user_lat, $user_lon, ...)` immediately with the current position and the active filters (`$max_difficulty`, `$step_free`). `refreshDestinationRoute` re-runs it, debounced by 250 ms, on GPS fixes, manual pin moves, and filter changes. A request-sequence guard drops stale responses. Tapping any blue POI replaces the destination (tapping the current one again recomputes it). GPS-origin routes have no separate "A" marker: the green user dot is the origin, and the dashed connector to the road entry (`appState.originConnectorLine`) is drawn from the dot and follows it on every `setUserPosition` until the next refresh. Node-to-node routes such as Shortest Path keep their "A"/"B" pins.
- `web/js/location-mode.js`: Pure user-position state machine (`LOCATION_MODES`: `live_gps` | `manual_unlocked` | `manual_locked`) with `nextModeForLocationPill`, `nextModeForLockToggle`, `shouldMapTapMoveUser`, `shouldAcceptGpsFix`.
- `web/js/affine-image-overlay.js`: `AffineImageOverlay` Leaflet layer (rotated, uniformly scaled photo placed by three projected corners).
- `web/js/map-view.js`: Leaflet satellite/street layers, live puck with dashed placement ring (`setPlacementIndicator`), `showTransformedPhotoOverlay` (exact affine overlay), `showPhotoOverlay`, legacy `showBoundsPhotoOverlay`.
- `web/js/calibration-ui.js`: Two-pin pan/zoom calibration viewer and smart GPS paste controls.
- `web/js/map-scanner.js`: Encodes photo + anchors + map name/type and submits `POST /api/maps`.
- `web/js/graph-api.js`: Route fetching/rendering (dashed lifts/bridges, POI popups, difficulty/step-free filters), `fetchMapDetail`, `executeMapCypher` (auto-injecting `user_lat`/`user_lon` from `appState.userPosition`), `refreshMapPois`, `renderCypherResults`, and two-layer glowing route polyline rendering (`renderGlowingCypherRoute`).
- `web/js/main.js`: Bootloader wiring views, History sync from RelateDB (`refreshHistoryFromServer`), `selectHistoryItem`, Cypher presets (`Snapped POIs`, `GPS → POI`, `Shortest Path`, `Trail Edges`, `Node Counts`, `Refresh VLM POIs`, `Create POI`), map-click coordinate picking, History delete/clear with offline retry queue, and the location-mode controls (`setLocationMode`: live GPS watch vs. manual tap-to-place pin with lock/unlock).
- `scripts/`: `check-js.mjs`, `build-web.mjs` (`dist/` bundle), `build-apk.mjs` (Capacitor Android build).

## HTTP API & `curl` Smoke Examples

```bash
# 1. Health check
curl -fsS http://127.0.0.1:3033/health

# 2. Upload map photo + GPS calibration anchors (+ optional fixture)
curl -fsS -X POST http://127.0.0.1:3033/api/maps \
  -F "image=@tests/fixtures/hakuba_ski.png" \
  -F "vlm_fixture=@tests/fixtures/hakuba_ski_vlm.json" \
  -F "name=Hakuba Smoke Test" \
  -F "map_type=ski" \
  -F "pin1_px=190,490" -F "pin1_gps=36.69800,137.83300" \
  -F "pin2_px=380,120" -F "pin2_gps=36.70620,137.82350"

# 3. List History / Load saved map detail
curl -fsS http://127.0.0.1:3033/api/maps
curl -fsS http://127.0.0.1:3033/api/maps/<map_id>

# 3b. Delete one saved map (404 if unknown) / clear all saved maps -> {"deleted": [<map_id>, ...]}
curl -fsS -X DELETE http://127.0.0.1:3033/api/maps/<map_id>
curl -fsS -X DELETE http://127.0.0.1:3033/api/maps

# 4. Run raw Cypher shortestPath query against RelateDB
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher \
  -H "Content-Type: application/json" \
  -d '{"query":"MATCH (a:POI {map_id: $map_id}), (b:POI {map_id: $map_id}) WHERE a.id <> b.id MATCH p = shortestPath((a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO|PATH*1..30]-(b)) RETURN a.name AS from_poi, b.name AS to_poi, length(p) AS hops LIMIT 5"}'

# 5. Re-extract & snap VLM POIs on an existing map
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/pois/refresh \
  -H "Content-Type: application/json" \
  -d '{}'

# 6. Distance-weighted Dijkstra route query from live GPS (lat, lon) to a named POI
curl -fsS "http://127.0.0.1:3033/api/route?scenario=<map_id>&lat=35.7175&lon=139.9760&to=%E3%82%A4%E3%82%AA%E3%83%B3%E3%83%A2%E3%83%BC%E3%83%AB%E8%88%B9%E6%A9%8B"

# 6b. Create a POI; it is split onto the nearest road within $snap_threshold_m (default 80 m)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher \
  -H "Content-Type: application/json" \
  -d '{"query":"CREATE (p:POI {id: \"poi-custom-1-abc\", scn: $map_id, name: \"Custom Spot 1\", category: \"pin\", lat: 35.7154, lon: 139.9747}) RETURN p","params":{"snap_threshold_m":80}}'

# 7. Stateless read-only GPS-to-POI Cypher routing (no persistent user nodes)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher \
  -H "Content-Type: application/json" \
  -d '{"query":"CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)","params":{"user_lat":35.7175,"user_lon":139.9760,"target_poi_name":"イオンモール船橋"}}'
```

## Overlay & Transform Alignment Audit

- **Similarity transform (`pixel_to_gps` in `src/graph/types_and_helpers.rs`, `createPixelToGpsTransform` in `web/js/coord-math.js`)**: the complex-plane fit runs in a locally conformal plane, `east = lon · cos(mean anchor lat)` and `north = lat`, so one pixel covers the same distance east and south, and rotation and scale are metric rather than raw degrees. It maps both anchors exactly. Over a ~4 km town map, `cos(lat)` varies by about 0.02% and Web Mercator departs from linear latitude by under 0.1 m, which is negligible. This is pinned by `similarity_transform_is_metric_isotropic_and_exact_at_anchors` and the `pixel → GPS similarity transform` JS tests.
- **Overlay bug (fixed)**: saved and freshly transposed photos used to be drawn with `L.imageOverlay(url, bounds)` over the north-aligned bounding box of the four transformed corners. Any calibration rotation was dropped, and the image was stretched to fill the larger box. On `map-1796617019-2` (2.86° rotation, 3.7 m/px), that misplaced imagery by up to 189 m (78 m on average) against the extracted nodes. Overlays now use `AffineImageOverlay` (`web/js/affine-image-overlay.js`). It projects the top-left, top-right, and bottom-left corners through the stored `transform` (`GET /api/maps/{id}` → `transform`, `image_width`, `image_height`) and positions the `<img>` with a CSS `matrix()` in Leaflet layer pixels, recomputed on zoom, view reset, and zoom animation. `showBoundsPhotoOverlay` remains only as a fallback for records without a transform.
- **Remaining discrepancy**: a two-point similarity can only fix translation, rotation, and one uniform scale. Once the overlay is exact, any remaining offset between drawn roads or arcs and satellite imagery comes from the brochure itself: hand-drawn, non-uniform, perspective-distorted artwork. It grows with distance from the two anchors, so put the anchors far apart, ideally on opposite sides of the area you care about.

## Mathematical Guides
- [MATH_FOR_10YO.md](docs/MATH_FOR_10YO.md) — Intuitive visual analogies.
- [MATH_FOR_UNDERGRAD.md](docs/MATH_FOR_UNDERGRAD.md) — Complex similarity, CIE Lab, 2D Hessian, chamfer EDT, and graph theory.
- [MATH_FOR_DEVELOPERS.md](docs/MATH_FOR_DEVELOPERS.md) — Data structures, complexity, stability guards, RelateDB schema, and REST contracts.
