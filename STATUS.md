# TrailGraph Unified Implementation Status

## Completed Components

- **Unified Rust Core (`src/`)**:
  - Consolidated `trace.rs`, `classical.rs`, `style.rs`, and `solve.rs` into the primary root crate (`trailgraph`), retiring duplicate `src/skeleton.rs` and `trailgraph/crates/trailgraph/` while preserving `src-bk/` and `src/skeleton.bk.rs` untouched as backups.
  - Updated `trailgraph/Cargo.toml` and `trailgraph/crates/trailgraph-synth` to depend directly on the unified root crate (`cargo check --manifest-path trailgraph/Cargo.toml --examples` passes).
  - Ski-map extraction separates wide green/blue slope ribbons (medial axis injection + outer border suppression), thin red/black courses, and dashed orange lifts (`lift_mask`) while suppressing snowy pine clutter and dark legend banners.
  - Geodesic connectivity solver (`src/solve.rs`) bridges gaps across text labels, dashed lifts, and slope interiors (`ribbon_mask`) without crossing parallel incompatible styles.

- **VLM Planner, POI Edge Splitting & RelateDB Persistence (`src/plan.rs`, `src/merge.rs`, `src/graph/`, `src/server.rs`)**:
  - OpenAI-compatible VLM HTTP client (`VLM_URL` / `VLM_ENDPOINT`, default `http://127.0.0.1:9931/v1/chat/completions`, `gemma-3-12b-it-Q4_K_M`, `temperature: 0.1`, `max_tokens: 2048`, `240s` timeout) with exhaustive 11-category POI extraction prompt (`park`, `mall`, `store`, `station`, `hospital`, `school`, `shrine`, `bath`, `bus_stop`, `landmark`, `pin`), markdown fence stripping, LIFO stack-based truncated JSON repair, fixture support, and graceful offline CV-only fallback.
  - Resize-decoupled `[0, 1000]` -> `[0.0, 1.0]` UV coordinate normalization (`CoordSpace`, `normalize_poi_coords_to_uv`, `AffineTransform::apply_uv` / `inverse_uv`) so downscaling images for the VLM does not shift `(lat, lon)`.
  - Major-component-aware arc-length POI projection, small skeleton gap bridging (`MergeParams::max_component_gap_px`), coalesced edge splits at new `:Junction` nodes (conserving Haversine `distance_m`), dual `-[:SNAPPED_TO]->` and bidirectional `:PATH_TO`/`:PATH` attachment, uphill-directed `:LIFT_TO`, complex-plane pixel-to-GPS transposition, and RFC 7946 GeoJSON export.
  - RelateDB (`trailgraph.rl`) persists `:MapRecord`, `:Junction`, `:POI` (with `name`, `name_en`, `category`, `lat`, `lon`), and edges, powering History (`GET /api/maps`), map loading (`GET /api/maps/{id}`, `GET /api/maps/{id}/image`), VLM POI refresh (`POST /api/maps/{id}/pois/refresh` and `CALL trailgraph.refresh_pois()`), raw parameterized Cypher (`POST /api/maps/{id}/cypher`) with post-mutation auto-snapping of new `:POI` nodes, stateless read-only live GPS routing (`CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)` with auto-injected `$user_lat`/`$user_lon` from `executeMapCypher`), and distance-weighted Dijkstra routing (`GET /api/route`) with live GPS edge-snapping and POI `name` / `name_en` destination resolution.

- **Verification & Regression Tests (`tests/funabashi_poi_routing.rs`, `tests/api_integration.rs`, `tests/map_harness.rs`, `web/`)**:
  - Added 25-POI Funabashi fixture (`tests/fixtures/funabashi_25_pois_vlm.json`) and offline/end-to-end regression suite (`tests/funabashi_poi_routing.rs`) covering prompt/request config, fenced & truncated JSON recovery, resize-invariant `[0, 1000]` -> `[0.0, 1.0]` UV-to-GPS transforms (`1280` / `1024` / `896` / `640`), `CALL trailgraph.refresh_pois()` persistence, `:PATH` edge splitting Haversine conservation, RelateDB `:POI` persistence, `/api/route`, and stateless read-only Cypher routing (`CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)`) matching `extractCypherRouteFromResult` for all 25 POIs (including `イオンモール船橋` and `行田公園`).
  - Renamed `examples/test_transpose.rs` (Jupyter notebook JSON) to `examples/test_transpose.ipynb` so bare `cargo test` builds all targets cleanly.
  - `toolbox run -c toolbox-network cargo test`: **37 passed, 0 failed** (`29` lib unit tests, `2` `api_integration` tests, `5` `funabashi_poi_routing` tests, `1` `map_harness` visual regression test, `0` doc-tests).
  - `toolbox run -c toolbox-network node scripts/check-js.mjs`: all 10 JS modules passed.
  - `toolbox run -c toolbox-network node --test web/js/test/cypher-helpers.test.js web/js/test/coord-math.test.js`: **27 passed, 0 failed** across 9 suites.

- **Next Steps**:
  - Smoke-test `CALL trailgraph.refresh_pois()` against a live `llama-server` running `gemma-3-12b-it-Q4_K_M.gguf` on `http://127.0.0.1:9931/v1/chat/completions` using the Funabashi board image.

- **Frontend (`web/`) & Packaging (`dist/`, Capacitor)**:
  - `web/index.html` and ES modules under `web/js/` support map upload with name/type, off-screen `<canvas>` North-up image rotation (`↺ 90°`, `↻ 90°`, `-180°..+180°` slider, `Reset`, auto-clearing stale control pins), two-pin GPS transposition, difficulty/step-free route filtering, bounds-based photo overlays, History reload from RelateDB, mobile `100dvh` flex layout with safe-area-aware bottom Cypher bar (`#bottom-cypher-bar`), interactive Cypher query execution with auto-injected `$user_lat`/`$user_lon`, quick-action presets (`GPS → POI`, `Refresh VLM POIs`, `Create POI` with map-click coordinate picking, `Shortest Path` A-to-B), and two-layer glowing Leaflet route highlighting with pulse markers.
  - Non-secure HTTP origin handling & manual GPS placement (`web/js/main.js`, `web/js/graph-api.js`): `window.isSecureContext` is checked before `navigator.geolocation` calls (`setLiveGps`, `boot`, `btn-resync-gps`), automatically keeping Live GPS off with a non-blocking status prompt on plain HTTP; tapping the map while Live GPS is off moves `appState.userPosition` and the `puck` marker, clears stale Cypher highlights, and recalculates `loadRoute()`.
  - Cypher route & preset exclusivity (`web/js/main.js`, `web/js/graph-api.js`): clicking Run Query marks `appState.cypherInputDirty = true` so `loadRoute()` never overwrites `#cypher-input`; `renderGlowingCypherRoute()` clears `appState.selectedGoalId` and `loadRoute()` suppresses orange `dijkstraRouteLayer` edges while `activeCypherRouteLayer` is active, while POI clicks, GPS pin moves, and route filter changes clear `activeCypherRouteLayer` first.
  - `scripts/build-web.mjs` builds `dist/` cleanly (`npm run build`).
  - `npx cap add android` and `npx cap sync android` succeed and populate `android/`; Gradle APK compilation requires JDK 17/21 rather than the container's OpenJDK 25 (`Unsupported class file major version 69`).

- **Documentation & Reproducible Walkthrough**:
  - Architecture & Theory: `ARCHITECTURE.md`, `THEORETICAL_BACKGROUND.md`, `BUILD_APK.md`.
  - Tiered Math Guides: `docs/MATH_FOR_10YO.md`, `docs/MATH_FOR_UNDERGRAD.md`, `docs/MATH_FOR_DEVELOPERS.md`.
  - Executed Jupyter Walkthrough: `notebooks/trailgraph_walkthrough.ipynb`.
