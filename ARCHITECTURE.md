# TrailGraph Architecture

Unified Rust + Web + Capacitor application for turning illustrated trail/ski/station/town maps into GPS-referenced topological property graphs persisted in **RelateDB**.

```text
  Photo / Flyer / Signboard + 2 Pixel<->GPS Anchors
        |
        +---> [src/plan.rs]  OpenAI-compatible VLM (`VLM_URL` / `http://127.0.0.1:9931/v1/chat/completions`,
        |                        fixture, or CV-only fallback; `temperature=0.1`, `max_tokens=2048`, `240s` timeout)
        |                        -> POIs (`[0, 1000]` -> `[0.0, 1.0]` UV, `name`, `name_en`, 11 categories), `map_bbox`, legend
        |                        gated per scan by `VlmStages` (`use_vlm_pois` / `use_vlm_paths`): disabled stages are
        |                        never requested; with both off no VLM call is made (`vlm_status = "vlm_disabled"`)
        |
        +---> [src/lib.rs] `decode_oriented_image`: EXIF orientation applied once, before anything
        |                  reads pixels; the 1280 px work image, the 2048 px label image, anchors and
        |                  stored image all share that upright pixel space
        +---> [src/map_region.rs] park signboards: map artwork mask (title, 施設概要 table, compass excluded)
        |       +---> [src/map_labels.rs] dark-text word boxes -> 6-row numbered crop strips -> VLM reads
        |             each label -> POI at the box centre (replaces whole-image VLM placement)
        |       +---> [src/plan.rs] `sanitize_plan_pois`: drop lattice grids, POIs outside the map, duplicates
        v
  [src/classical.rs]  CIE Lab + 6-scale Hessian ridges + CFAR NMS + Ski priors + pine suppression
        |             + [src/band.rs] colour-agnostic road bands (non-ski maps)
        |             + [src/park_paths.rs] pale walkways inside the park fill (park signboards)
        |
        v
  [src/trace.rs]      Hysteresis + chamfer EDT + topology-preserving thinning + RDP polylines
        |
        v
  [src/style.rs]      Per-edge Lab ink sampling + hue family + dashed lift/trail classification
        |
        v
  [src/solve.rs]      Geodesic Dijkstra bridging + style compatibility / T-junction snaps + Kruskal UF
        |             + crossing splits + dead-end gap joins (planar topology pass)
        |
        v
  [src/merge.rs]      POI-to-segment projection -> coalesced edge splits -> `:SNAPPED_TO` -> GPS GeoJSON
        |
        v
  [src/graph/*]       RelateDB (`trailgraph.rl`) persistence (`:MapRecord`, `:Junction`, `:POI`, typed path edges, `:NEAR`)
        |             + Cypher (`POST /api/maps/{id}/cypher`) + Dijkstra routing (`GET /api/route`)
        |             + `.trailgraph.json` share bundles (`GET /api/maps/{id}/export`, merge-only `POST /api/maps/import`)
        v
  [web/]              iOS frosted-glass UI: rotatable Leaflet map + compass, GPS telemetry pill, POI actions pill,
                      Transpose sheet with VLM stage switches, History + Export/Import sheets, RelateDB Cypher drawer
```

## Module Map

### Rust Core & Server (`src/`)
- **`src/band.rs`**: Colour-agnostic road/trail band extraction (`extract_ink_bands`, `BandParams`). Estimates the local paper colour with a masked mean, thresholds Lab ΔE adaptively (Otsu, clamped 10–22) for ink darker than the paper and for lighter near-neutral ink (white roads), excludes water-blue and park-green fills, measures the dominant stroke half-width from the exact Euclidean distance transform on the ink's medial axis, then keeps strokes of road width: an opening removes text and hairlines, pixels near cores thicker than ~2.2× the road are removed as area fills, and small components are dropped. `classical::compute` writes the mask into `centerline` at full strength (and clears `text` there) on non-ski maps (`EvidenceParams::enable_band_extraction`), so `trace` skeletonizes wide grey/beige/white roads; crossing roads share one blob and therefore one junction. Thin lines (dashed trails, rails) stay with the Hessian ridge detector; ski maps keep their ribbon/lift priors.
- **`src/lib.rs`**: Orchestrates `process_map_image` (`ProcessMapRequest` -> `ProcessedMap`; `ProcessMapRequest::vlm_stages` gates `plan_map_pois`: park label strips only with `pois`, the whole-image prompt per enabled stage, nothing with neither) and `reextract_map_network` (re-runs the CV pipeline on a saved map's stored work image and calibration with an empty inline plan, so no VLM call) and re-exports `pixel_to_gps`, `AffineTransform`, `GeoBounds`, and `haversine`.
- **`src/main.rs`**: CLI/daemon entry point opening `$DATA_DIR` (`trailgraph.rl`, seeding demo scenarios if empty) and serving the Axum router on `0.0.0.0:$PORT` (`3000` default), plus HTTPS on `0.0.0.0:$HTTPS_PORT` when set.
- **`src/https.rs`** (feature `https`, on by default): TLS listener (`axum-server` + rustls/ring) for testing on phones, whose browsers only allow geolocation and clipboard on secure origins. Uses `TLS_CERT_PATH` + `TLS_KEY_PATH`, or creates a self-signed certificate (`rcgen`) in `$DATA_DIR/tls/` for `localhost`, `127.0.0.1`, the host name, the primary LAN address (`primary_lan_address`) and `TLS_SAN`; it is reused until that name set changes.
- **`src/map_region.rs`**: Park signboard detection (`detect_map_region_rgb`, `MapRegionParams`, `MapRegion`). Pixels with Lab chroma above an Otsu threshold (L ≥ 35) are closed (radius 3% of the side), hole-filled and filtered to large components. The result is accepted only when it covers 15–85% of the image, is mostly fill, has a green/teal fill hue (100–235°) and sits on a near-neutral board (surround chroma < 6). `artwork` is the map, `label_area` the artwork dilated by 3% of the side (labels printed just outside the fill). Town, station and ski maps, including JPEG-recompressed copies, are rejected (`tests/park_signboard.rs`). Also hosts shared mask morphology (`dilate_mask`, `erode_mask`, `close_mask`, `fill_holes`, `connected_components`).
- **`src/park_paths.rs`**: Low-contrast walkway extraction for park signboards (`extract_park_paths`, `ParkPathParams`). Each pixel is projected onto the fill's (a, b) direction and compared with the local fill level, with hysteresis (strong < 0.32, weak < 0.5 of the fill level). Dark ink is split into long faint outlines (barriers) and glyphs (walkways under labels). Opening, thick-area removal and component filters keep thin connected walkways. Outputs the walkway mask (used as the centerline evidence), per-pixel half width, label ink and `open_area` (pale plazas the solver may bridge across at cost 2.0). CLAHE was evaluated and rejected (it amplified paper texture into false walkways).
- **`src/map_labels.rs`**: Label-first POI placement. `detect_label_boxes` finds dark low-chroma glyph clusters (≥ 2 glyphs) inside `label_area` on the 2048 px label image. `build_label_strips` stacks 6 enlarged crops per image with large red row numbers. `build_label_strip_prompt` asks the VLM to describe, then read, each row. `parse_label_strip_reply` strips vertical-text separators and aligns readings to rows by expected character count, because Gemma skips empty rows and renumbers the rest. Each read label becomes a POI at its box centre; 現在位置 becomes `you_are_here`.
- **`src/classical.rs`**: Multi-scale CIE Lab Hessian ridge detector (`ExtractionMode`: `Auto`, `General`, `Ski`, `Town`, `Station`), wide-ribbon EDT spine extraction + outer border suppression, dashed-orange lift closing, legend banner masking, and snowy pine forest texture suppression.
- **`src/trace.rs`**: Hysteresis thresholding, chamfer 3-4 Euclidean Distance Transform (`chamfer_edt`), simple-pixel thinning, degree-based junction splitting, spur pruning, smoothing, RDP simplification, and `TraceGraph::edge_label_raster`.
- **`src/style.rs`**: Samples ink Lab colors around each edge, identifies `ColorFamily` & `is_dashed`, maps legend entries to `(EdgeKind, Difficulty)`, and emits RelateDB/GeoJSON wire attributes (`to_wire_attributes`).
- **`src/solve.rs`**: Runs bounded 8-connected geodesic Dijkstra from dead-end endpoints, checks tangent cones, crossing guards, and style compatibility (plus short transverse T-junction snaps over colored slope interiors), and commits non-cyclic bridges via Kruskal Union-Find. After bridging, a planar topology pass splits polylines that cross without a shared node into a junction (`split_crossings`; lifts excluded, they pass over runs) and joins each dead end to a road just across a small gap (`endpoint_snap_px` 12 px or `endpoint_snap_width_factor` 2.5× its stroke width), only when the way around through the network is much longer than the gap, the dead end faces the landing point, and the styles are compatible beyond 4 px.
- **`src/plan.rs`**: VLM stage selection (`VlmStages { pois, paths }` in `PlanOptions::vlm_stages`, from the scan's `use_vlm_pois` / `use_vlm_paths`, both default on). `build_plan_prompt` picks the full prompt, `build_poi_only_prompt` (no frame/legend) or `build_path_only_prompt` (map type, `map_bbox`, legend; no places); `apply_vlm_stages` drops a disabled stage's output from live and fixture plans; both off returns `vlm_disabled_outcome` without any request (`PlanSource::VlmDisabled`, wire `vlm_disabled`; `PlanSource::as_wire_str`). Every VLM request is logged as `[vlm] POST …` and every scan's stage decision as `[vlm] map plan stages: …`. Async VLM client (`VLM_URL` / `VLM_ENDPOINT`, default `http://127.0.0.1:9931/v1/chat/completions`, `gemma-3-12b-it-Q4_K_M`, `temperature: 0.1`, `max_tokens: 2048`, `240s` timeout) with exhaustive top-left-to-bottom-right 11-category POI prompt (`park`, `mall`, `store`, `station`, `hospital`, `school`, `shrine`, `bath`, `bus_stop`, `landmark`, `pin`), `[0, 1000]` -> `[0.0, 1.0]` UV coordinate normalization (`CoordSpace` / `normalize_poi_coords_to_uv`, decoupled from image downscaling), markdown fence stripping, LIFO stack-based truncated JSON repair, fixture loader (`load_plan_fixture`), and offline CV-only fallback (`plan_map_with_fallback`).
- **`src/merge.rs`**: Bridges small residual skeleton component gaps (`MergeParams::max_component_gap_px`), projects UV-normalized VLM POIs onto nearest major-component solved edges via `AffineTransform::apply_uv`, coalesces close splits, subdivides polylines at new `:Junction` split nodes, orients `LIFT_TO` edges uphill, transforms pixel geometry into WGS84 GPS coordinates, and exports RFC 7946 GeoJSON (`MergedGraph::to_geojson`).
- **`src/vlm.rs`**: Re-exports the active planner API (`PlanOutcome`, `PlanSource`, `VlmLegendEntry`, `VlmPlan`, `VlmPoi`, `plan_map_with_fallback`, `normalize_plan_value`).
- **`src/graph.rs` & `src/graph/*`**:
  - `types_and_helpers.rs`: `AffineTransform` (including `apply_uv` / `inverse_uv`), `GeoBounds`, `haversine`, `MapRecord`, `load_map_record`, `persist_merged_graph` (persisting `:POI` nodes with `name`, `name_en`, `category`, `lat`, `lon`, `px_x`, `px_y`, `scn`, `map_id`, `snapped`, `goal`, plus dual `:SNAPPED_TO` and bidirectional `:PATH_TO`/`:PATH` connector edges with `dist_m` / `distance_m` / `length_m`), `list_map_records`, `load_map_record_and_graph`, `delete_map_record` / `delete_all_map_records` (removing the `:MapRecord` plus all `scn`/`map_id`-scoped nodes, never demo scenarios), `get_map_image_path`, `execute_map_cypher` (with post-mutation POI auto-snapping: manual POIs are split onto the nearest road edge within `$snap_threshold_m`, default 80 m, and prefer the major network only when it is at most 15 m farther; POIs out of reach are left unconnected and listed in the response's `unsnapped`), plus legacy `seed_graph`.
  - `proximity.rs`: Path vocabulary shared by every graph reader: `TRAVERSABLE_RELATIONSHIP_TYPES` (`PATH`, `PATH_TO`, `SNAPPED_TO`, `LIFT_TO`, `SKI_RUN`, `EXIT_TO`; the only walkable types, enforced in `route_with_options`, `route_from_gps`, the map-detail loader and the POI edge splitter), `path_type_for` (`road`, `hiking_trail`, `ski_run`, `lift`, `walkway`, `exit`), `line_style_for` (`solid` / `dashed`), and `rebuild_near_links_in_connection`, which replaces a map's `:NEAR {distance_m, near_kind, radius_m}` links after every persist, Cypher mutation, VLM refresh and re-extraction: each `:POI` → its 3 nearest `:Junction`s within 120 m (`poi_to_path`), each dead-end junction → its 3 nearest junctions it is not already joined to (`dead_end_to_path`). `:NEAR` is a spatial fact for queries, never a path.
  - `poi_snap.rs`: `load_map_pois` / `restore_and_snap_map_pois` (re-create a map's POIs unchanged on a re-extracted network: hand-placed POIs with the manual snap policy, `{map_id}-poi_N` VLM POIs with the VLM policy), `replace_and_snap_map_pois`, `snap_unsnapped_pois_in_connection`, `is_refresh_pois_procedure_call`, `is_mutating_cypher`, major-component-aware edge splitting along GPS polylines (conserving Haversine `distance_m`), dual `:SNAPPED_TO` + bidirectional `:PATH_TO`/`:PATH` attachment, and `:MapRecord` count synchronization.
  - `routing.rs`: Distance-weighted Dijkstra (`route_with_options`) supporting `from`, `to` (resolved by node ID, exact `name`/`name_en`, or substring), `step_free`, and `max_difficulty`, multi-candidate origin snapping (the user's exact `(lat, lon)` becomes a virtual `user` node joined by straight `GPS_CONNECTOR` edges, weighted 2× as off-network walking, to `gps-snap-N` projections on the 6 nearest goal-reachable road polylines, so Dijkstra picks the entry point and `origin_snap.nearest_road_m` reports when the nearest road is disconnected from the goal; shared by `route_with_options` and `route_from_gps_cypher`), bidirectional `SNAPPED_TO`, directed `LIFT_TO`, plus stateless read-only Cypher routing `CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)` (`route_from_gps_cypher`, honoring optional `$max_difficulty` / `$step_free` params) returning `route_coords` and `total_dist` over undirected `-[:PATH|PATH_TO|SNAPPED_TO|LIFT_TO|SKI_RUN|EXIT_TO*]-` edges.
  - `seed_demo.rs`: Built-in demo scenarios (`park`, `ski`, `forest`, `subway`).
  - `share.rs`: Portable map bundles. `export_map_bundle_entry` copies a saved map's `:MapRecord` properties (minus `image_path`) and its whole scoped subgraph (every node and relationship with all properties; `:NEAR` left out, it is rebuilt). `import_map_bundle_entry` merges one entry and never deletes or overwrites: an unknown id is created as is; the same map (same id, `created_at` and name) only gains missing nodes and relationships (local ones kept unchanged, relationships between two pre-existing nodes kept as they are locally, no recount when nothing was added); a different map with a taken id is imported as `{id}-import-N` ("… (imported)") with node and edge ids rewritten into that namespace; a node id owned by another map is renamed. Labels, relationship types and property keys must be plain identifiers; map ids are sanitized because they name `maps/{id}.jpg`.
  - `scan_insert.rs`: Standalone synthetic path/POI insertion helper.
- **`src/server.rs`**: Axum HTTP server exposing `/health`, `POST /api/maps` (`use_vlm_pois` / `use_vlm_paths` JSON booleans or multipart `true`/`false`; an anchors-only scan with both off costs no credit; the response echoes `vlm_stages`), `GET /api/maps/{id}/export` (`.trailgraph.json` bundle, stored JPEG embedded as base64 unless `?image=false`), `POST /api/maps/import` (merge a bundle or a single entry; 160 MiB body limit; writes an image only where none exists; returns per-map summaries and `totals`), `GET /api/maps`, `DELETE /api/maps` (clear all), `GET /api/maps/{id}`, `DELETE /api/maps/{id}` (also removes the stored image), `GET /api/maps/{id}/image`, `POST /api/maps/{id}/pois/refresh`, `POST /api/maps/{id}/reextract` (rebuild the path network of a saved map with the current CV pipeline, keep its POIs; no VLM call, no credit), `POST /api/maps/{id}/cypher` (including `CALL trailgraph.refresh_pois()` interception and post-mutation auto-snap), legacy `POST /api/scan-map`, `GET /api/route`, and static assets from `web/`.
- **Bench/Synthetic Crates (`trailgraph/`)**: `trailgraph/crates/trailgraph-synth` depends on root `trailgraph` (`path = "../../.."`) for synthetic benchmarks/examples. Legacy backups remain untouched in `src-bk/` and `src/skeleton.bk.rs`.

### Frontend & Build Scripts (`web/`, `scripts/`)
- `web/index.html` + `web/css/ios-glass.css`: iOS frosted-glass design system. Tokens: `slate-deep #0F172A`, text `#FFFFFF` / `#E2E8F0` / `#CBD5E1`, `accent-cyan #22D3EE`, `accent-teal #2DD4BF`, `gps-emerald #10B981`, `amber-pin #FBBF24`, `coral-north #FB7185`, `coral-muted #FCA5A5`, destructive `#EF4444` / `#DC2626`; Inter (`-apple-system`) for UI text, JetBrains Mono with `tabular-nums` (`.ios-metric`) for coordinates, accuracy, satellites, counts, distances and Cypher. Surfaces: `.ios-glass` (floating capsules and round controls, `blur(22px) saturate(210%) brightness(1.08)`), `.ios-glass-strong` (Cypher drawer, POI card, telemetry detail, toast, `blur(26px)`), `.ios-glass-sheet` + `.ios-sheet-grabber` (History and Export/Import bottom sheets, `rounded-t-3xl`, `blur(28px)`), `.ios-glass-card` (`rounded-2xl` items), `.ios-glass-btn` / `.ios-glass-pill-active` (rounded-full buttons and segments), `.ios-switch` (On/Off switch wrapping a real checkbox), `.ios-glass-input` (element-qualified so the Tailwind forms reset does not win). Layout: the map fills the screen; the header capsules, the right-edge compass + zoom capsule and the bottom bar float over it (`--bottom-overlay-height` keeps Leaflet's attribution above the bar). The top filter row holds only `Map | Sat`, `All Grades` and `Step-free`; the bottom pin toggle next to `Recenter` is the only pin control. Leaflet 1.9.4 plus leaflet-rotate 0.2.8 (CDN).
- `web/js/state.js`: Shared `appState`, `API_BASE` (`localStorage.tg_api`), and `HISTORY_STORAGE_KEY` (`"trailgraph_map_history_v2"`).
- `web/js/coord-math.js`: Coordinate/URL parser, crosshair projection math, pixel→GPS similarity transform (`createPixelToGpsTransform`, `applyPixelToGpsTransform`, `computeImageCornerLatLngs`, `computeImageLayerMatrix`), `normalizeHistoryTimestamp`, `mergeMapHistory`.
- `web/js/cypher-helpers.js`: Pure Cypher preset builders (`isRefreshPoisCypher`, `isRouteFromGpsCypher`, `injectUserGpsParams`, `buildCreatePoiCypher`, `updateCreatePoiCoordinatesInQuery`, `buildRouteFromGpsCypher`, `buildShortestPathCypher`) and path/route coordinate extraction (`extractCypherRouteFromResult`).
- `web/js/route-sync.js`: Reactive destination routing. `setRouteDestination` (POI marker tap or the `GPS → POI` preset) runs `CALL trailgraph.route_from_gps($user_lat, $user_lon, ...)` immediately with the current position and the active filters (`$max_difficulty`, `$step_free`). `refreshDestinationRoute` re-runs it, debounced by 250 ms, on GPS fixes, manual pin moves, and filter changes. A request-sequence guard drops stale responses. Tapping any blue POI replaces the destination (tapping the current one again recomputes it). GPS-origin routes have no separate "A" marker: the green user dot is the origin, and the dashed connector to the road entry (`appState.originConnectorLine`) is drawn from the dot and follows it on every `setUserPosition` until the next refresh. Node-to-node routes such as Shortest Path keep their "A"/"B" pins.
- Cypher result rows (`renderCypherResults` / `wireCypherRowSelection` in `web/js/graph-api.js`): a row with coordinates (e.g. `Snapped POIs`) is selectable. Tapping the row or its yellow point (drawn in the `cypherHits` pane, above the graph's POI dots) highlights the point in orange, centers the map on it, and, when `findPoiNodeForPoint` (`web/js/cypher-helpers.js`) matches it to a routable POI, makes it the destination via `trailgraph:destination-selected` with `fromCypherHit`. Such destinations pass `{ fromCypherHit: true }` to `setRouteDestination`. Route refreshes then use `executeMapCypher(..., { keepResultsPanel: true })`, which draws only the route, so the results table, its highlights and `#cypher-input` stay as they were, and the map is not refit to the route. Tapping a blue POI dot that the table lists selects its row as well (`selectCypherHitForNode`).
- `web/js/location-mode.js`: Pure user-position state machine (`LOCATION_MODES`: `live_gps` | `manual_unlocked` | `manual_locked`) with `nextModeForPinToggle` (bottom pin toggle: Live GPS → place pin → lock ↔ unlock), `shouldMapTapMoveUser`, `shouldAcceptGpsFix`.
- `web/js/gps-signal.js` (pure) + `web/js/gps-telemetry.js`: live GPS telemetry pill shown only in `live_gps`. Every `watchPosition` fix (`enableHighAccuracy: true`) updates `±X.X m`, Strong (≤ 10 m, `#10B981`) / Moderate (≤ 30 m, `#FBBF24`) / Weak (`#FB7185`) bars and a fix pulse; fixes older than 15 s show `Stale`. Tapping the pill opens position, altitude, speed/heading, fix age, satellites and per-constellation SNR. Satellites come only from a native bridge: the Android `GnssStatus` Capacitor plugin (below; `startUpdates` on Live GPS, `stopUpdates` when it ends, `gnssStatus` events) or `trailgraph:gnss-status` window events (summary counts or an Android-style per-satellite list, `normalizeGnssStatus`). The pill shows `Sats: used/inView` (e.g. `Sats: 14/22`, JetBrains Mono `tabular-nums`); in a browser it reads `Sats: N/A (Web API)`, in the app `Sats: waiting for GNSS…` until the first report, or `Sats: N/A (no permission)` / `(no GNSS)` / `(GNSS error)` when the plugin rejects (`describeNativeGnssFailure`). Counts are never invented. Turning Live GPS off hides the pill and clears all readings.
- `web/js/map-orientation.js` (pure) + `web/js/map-compass.js`: round `.ios-glass` compass above the zoom capsule; the coral North / slate South needle follows `map.getBearing()` on every `rotate` event (two-finger rotate, Shift + wheel), and a tap eases the map back to 0° along the shorter direction (380 ms, cubic ease-out). `map-view.js` enables `rotate`/`touchRotate` only when leaflet-rotate loaded (`supportsMapRotation`, `getMapBearing`, `setMapBearing`) and creates the `photo` and `cypherHits` panes inside leaflet-rotate's `rotatePane` so overlays turn with the tiles. While the bearing is off North, `syncRotatedTileClass` sets `map-rotated` on the container and `ios-glass.css` overlaps every tile 1 CSS px onto its right/bottom neighbours with normal blending (Leaflet's `plus-lighter` seam trick only works North-up); North-up tiles keep their exact 256 px. The map background is `#0F172A`.
- `web/js/poi-actions.js`: floating POI pill outside the Cypher drawer. `Refresh VLM` runs `CALL trailgraph.refresh_pois()` on the open saved map (spinner, toast with the refreshed count). `Create` enters placement mode (map taps go to `handlePoiPlacementTap` first): a draggable teal draft pin, a name field and one of `POI_CATEGORIES`, then `Create & Snap` runs `buildCreatePoiCypher(…, { name, category })`; the new POI is snapped within `$snap_threshold_m` and becomes the route destination.
- `web/js/share-bundle.js` (pure) + `web/js/share-ui.js`: Export / Import sheet (opened from History). Export fetches `GET /api/maps/{id}/export` for `This map` or `All maps` as soon as the sheet opens (so `navigator.share` runs inside the tap), combines them (`combineShareBundles`), and offers `Share / Save .trailgraph.json` and `Copy to Clipboard`. Share / Save, best path first: in the Capacitor app the bundle is written to the cache (`@capacitor/filesystem`, `exports/<name>.trailgraph.json`) and handed to Android's share sheet (`@capacitor/share`, FileProvider `${applicationId}.fileprovider`), where LocalSend accepts any type; in browsers `pickShareableFile(buildShareFileCandidates(name), …, navigator.canShare)` picks the first file the browser will share — `.trailgraph.json` as `application/json` (Safari, Firefox), the same name as `text/plain`, then `.trailgraph.json.txt` as `text/plain` (Chrome on Android only shares allowlisted types and extensions) — and `navigator.share({ files })` sends only the file (no title/text, which LocalSend would receive as a second item); otherwise, or on `NotAllowedError`, the file is downloaded. Copy to Clipboard (`prepareClipboardPayload`) copies image-free light JSON when images are off or the text exceeds 512 KB; in the app it refuses copies above `ANDROID_CLIPBOARD_MAX_BYTES` (900 KB, Android's ~1 MB clipboard Binder limit) and points to Share / Save. The import file picker also accepts `.txt`. Import takes a file, the clipboard or pasted text (`parseShareBundleText`), posts it to `POST /api/maps/import`, toasts `describeImportResult`, refreshes History and opens the first imported map (`trailgraph:maps-imported`).
- `web/js/vlm-stages.js`: Transpose-sheet VLM switches (`VLM POI Detection`, `VLM Path Extraction`), stored under `trailgraph_vlm_stages_v1`, sent as `use_vlm_pois` / `use_vlm_paths` (`buildVlmStageFlags`), summarized by `describeVlmStages`.
- `web/js/clipboard.js`: clipboard read/write via the Capacitor Clipboard plugin, the async Clipboard API, or an `execCommand("copy")` fallback on plain HTTP.
- `web/js/affine-image-overlay.js`: `AffineImageOverlay` Leaflet layer (rotated, uniformly scaled photo placed by three projected corners).
- `web/js/map-view.js`: Leaflet satellite/street layers, live puck with dashed placement ring (`setPlacementIndicator`), `showTransformedPhotoOverlay` (exact affine overlay), `showPhotoOverlay`, legacy `showBoundsPhotoOverlay`.
- `web/js/calibration-ui.js`: Two-pin pan/zoom calibration viewer and smart GPS paste controls.
- `web/js/map-scanner.js`: Encodes photo + anchors + map name/type and submits `POST /api/maps`.
- `web/js/graph-api.js`: Route fetching/rendering (dashed lifts/bridges, POI popups, difficulty/step-free filters; `loadRoute` resolves to `{ edgeCount, nodeCount, poiCount }`), `fetchMapDetail`, `syncGraphFromRelateDb` (the Cypher drawer's `Sync`: reloads every path polyline, junction, edge and POI plus the map detail, then fires `trailgraph:map-graph-synced` so History counts and the active destination route refresh), `executeMapCypher` (auto-injecting `user_lat`/`user_lon` from `appState.userPosition`; errors also go to the status line), `refreshMapPois`, `renderCypherResults`, and two-layer glowing route polyline rendering (`renderGlowingCypherRoute`).
- `web/js/main.js`: Bootloader wiring views, History sync from RelateDB (`refreshHistoryFromServer`), `selectHistoryItem`, the RelateDB-only Cypher drawer (`Sync`, `Run`, `Copy`, presets `Snapped POIs`, `GPS → POI`, `Shortest Path`, `Trail Edges`, `Node Counts`; tapping the map still fills lat/lon into a hand-written `CREATE (:POI …)` query), History delete/clear with offline retry queue, Export/Import entry points, zoom buttons, VLM switch wiring, and the location-mode controls (`setLocationMode`: live GPS watch + telemetry vs. manual tap-to-place pin with lock/unlock).
- `web/js/rotation-render-sync.js` (installed by `map-view.js` before `L.map` when leaflet-rotate loaded): keeps the SVG renderer locked to the photo and tiles while a gesture is in progress. leaflet-rotate redraws vector paths on every `rotate` event (`Renderer._update`), re-basing the SVG at the map's *current* zoom, but paths are only re-projected on `zoomend`. During a two-finger pinch + rotate (`setBearing` then `_move(..., { pinch: true })` on each touch move) that drew paths projected at the old zoom into a frame sized for the new one, so POI dots and route lines drifted up to ~320 px off the photo until the fingers lifted. The patch records the zoom and pixel origin the paths were projected for (`onAdd`, `_onZoomEnd`, `_reset`); on `rotate` it calls `_update()` only while those still match (`isRendererGeometryCurrent`) and otherwise applies the same CSS transform the `zoom` event uses (`_updateTransform(center, zoom)`), so paths move frame-for-frame with the photo and tiles. The map's SVG renderer gets `padding: 0.7` (`ROTATION_SAFE_RENDERER_PADDING`) when rotation is available, so the drawn area still covers a phone viewport's diagonal when it is turned and nothing is clipped mid-gesture.
- `web/js/poi-tap.js` (pure) + `graph-api.js` + `main.js`: POI selection by touch.
  - Each POI is a compact visible dot (`interactive: false`, radius 5–8 px) plus an invisible `poi-hit-target` circle of radius 22 px (`POI_HIT_TARGET_RADIUS_PX`, a 44×44 px target). Positions are kept in `appState.poiTapTargets` (`{ nodeId, name, latLng, dotMarker }`, reset in `loadRoute`).
  - Any tap resolves to the *nearest* dot within 28 px (`POI_NEAREST_TAP_RADIUS_PX`, `findNearestPoiTarget` / `selectPoiNearContainerPoint`), not the topmost hit circle, so of two close POIs the one nearer the finger wins.
  - `wirePoiTapGestures` detects taps from pointer events (capture phase on the map container, touch and pen only): one finger, at most 10 px of travel (`TAP_SLOP_PX`) and at most 600 ms (`isTapGesture`). Browsers drop the `click` after a few px of finger roll; this path does not. Taps on markers, popups and controls are left to them; while a new POI is being placed the tap belongs to the placement.
  - The browser's trailing `click` (within 500 ms and 24 px, `isTrailingClickOfTap`) is ignored by the hit circle and by the map `click` handler (`wasPoiJustTapped`), so a selection never routes twice and never moves an unlocked user pin. The hit circle calls `L.DomEvent.stopPropagation`; the map `click` handler also checks the nearest-POI radius before moving the pin. Taps farther than 28 px from every POI still move the pin in manual-unlocked mode.
  - The map's `clickTolerance` is 8 px on coarse pointers (`chooseClickTolerancePx`, Leaflet's default 3 px for mice), so a slightly rolling tap is not turned into a drag.
  - The route's A and B badges are `interactive: false`: the B badge sits on its POI's dot and would otherwise swallow taps there.
  - Feedback on selection (`selectPoiDestination`): the dot takes the cyan goal style at once, a `poi-tap-pulse` ring expands and fades (0.65 s, skipped with `prefers-reduced-motion`), a `B · <name>` toast appears, the device vibrates 12 ms where supported, and `trailgraph:destination-selected` starts the route calculation and draws the B badge. A toast is used rather than the dot's popup, because the popup covered neighbouring dots and swallowed the next tap.
- `scripts/`: `check-js.mjs`, `build-web.mjs` (`dist/` bundle), `build-apk.mjs` (Capacitor Android build, see Android below), `verify-rotated-map.mjs` (`npm run verify:rotated -- --url … --map-id …`: real-browser rotated-map alignment and tile-seam check over WebDriver BiDi, see the alignment audit below), `verify-map-interactions.mjs` (`npm run verify:interactions -- --url … --map-id …`: mid-gesture alignment during zoom animations and real two-finger pinch/rotate with the fingers still down, and touch POI taps in Live GPS and manual-unlocked modes; Firefox with a coarse pointer, see the audit below).

### Android (`android/`, Capacitor 7)
- `android/` is tracked; `android/.gitignore` excludes builds, `capacitor-cordova-android-plugins` and the synced `app/src/main/assets/public`. `npx cap sync android` copies `web/` and the npm plugins (`@capacitor/clipboard`, `@capacitor/filesystem`, `@capacitor/share`).
- `MainActivity` registers the app-local `GnssStatusPlugin` before `super.onCreate`.
- `GnssStatusPlugin.java` (plugin id `GnssStatus`), the contract `gps-telemetry.js` uses:
  - `startUpdates()`: requests `ACCESS_FINE_LOCATION` through Capacitor's permission alias `location` if needed (rejects `PERMISSION_DENIED`), re-checks it with `ContextCompat.checkSelfPermission`, then `LocationManager.registerGnssStatusCallback` (main executor on API 30+, main-looper `Handler` on 24–29). Rejects `UNAVAILABLE` below Android 7.0 or without a location service.
  - `stopUpdates()`: unregisters the callback. `getStatus()`: the latest payload, `{}` before the first report.
  - event `gnssStatus`, about 1 Hz: `{ satellitesUsed, satellitesInView, meanCn0, constellations: [{ name, used, inView, meanSnr }], timestampMs }`. `satellitesInView = GnssStatus.getSatelliteCount()`, `satellitesUsed` = satellites with `usedInFix(i)`, `meanCn0` / `meanSnr` = mean `getCn0DbHz(i)` over satellites with a signal (dB-Hz, one decimal), constellations GPS / GLONASS / GALILEO / BEIDOU / QZSS / SBAS / IRNSS, most-used first.
  - Lifecycle: the callback is dropped in `handleOnPause` and `handleOnDestroy` and restored in `handleOnResume` only if JS still wants updates, so a backgrounded app does not keep GNSS status running.
- `GnssSatelliteSummary.java`: the Android-free counting behind that payload, unit-tested by `GnssSatelliteSummaryTest` (`./gradlew testDebugUnitTest`).
- Build toolchain (both `assembleDebug` and `assembleRelease` build on JDK 21–25; verified on the toolbox's OpenJDK 25):
  - Gradle 9.8.2 (`gradle/wrapper/gradle-wrapper.properties`), Android Gradle Plugin 9.5.3, Kotlin Gradle plugin 2.3.21 (`ext.kotlin_version` in `android/build.gradle`), `com.google.gms:google-services` 4.4.2. SDK levels stay in `variables.gradle` (compile/target 35, min 23). Capacitor 7's own Gradle 8.11.1 + AGP 8.7.2 cannot run on JDK 25.
  - `gradle.properties`: `android.builtInKotlin=false` and `android.newDsl=false`, AGP 9's opt-outs for Capacitor 7 plugins that apply `kotlin-android` themselves and use the classic `android {}` DSL.
  - `android/build.gradle` registers, in the root `subprojects {}` block, an `afterEvaluate` hook for modules with `kotlin-android` / `org.jetbrains.kotlin.android`. Because it is registered before the module's build script runs, it runs before AGP and the Kotlin plugin read and freeze the Java toolchain. `@capacitor/filesystem` declares `kotlin { jvmToolchain(21) }`. Gradle would look for an installed JDK 21 and fail on a JDK 25-only machine (`Cannot find a Java installation … matching languageVersion=21`). The hook sets the toolchain to the running JDK and keeps `KotlinJvmCompile.jvmTarget` at `JVM_21`. Java sources already target 21 through `compileOptions`, so the APK contains Java 21 bytecode (class file version 65) whichever JDK builds it.
  - `app/build.gradle` uses `proguard-android-optimize.txt`; AGP 9 removed the non-optimizing default file.
  - `scripts/build-apk.mjs` (`npm run build:apk [release]`) reads the JDK version (`JAVA_HOME/release`, else `java -version`) and stops below 21. It then runs `npx cap add android` if `android/` is missing, ensures the location and camera permissions in the manifest, runs `npx cap sync android` and `./gradlew assembleDebug|assembleRelease`. Outputs: `app/build/outputs/apk/debug/app-debug.apk`, `app/build/outputs/apk/release/app-release-unsigned.apk`.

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

# 5b. Rebuild a saved map's path network with the current extractor (POIs kept, no VLM call)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/reextract
# -> {"map_id": ..., "junction_count": 181, "edge_count": 241, "component_count": 9, "bridges_added": 6, "pois_restored": 26, "pois_snapped": 26, "unsnapped": [], ...}

# 5c. Path edges carry path_type / grade / length_m / step_free / line_style / extraction / color
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher -H "Content-Type: application/json" \
  -d '{"query":"MATCH (a:Junction {map_id: $map_id})-[r:PATH_TO]->(b) WHERE r.path_type = \"road\" AND r.step_free RETURN r.length_m AS length_m, r.grade AS grade LIMIT 5"}'

# 5d. Nearby path nodes of every POI (proximity, not walkable)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher -H "Content-Type: application/json" \
  -d '{"query":"MATCH (p:POI {map_id: $map_id})-[n:NEAR]->(j:Junction) WHERE n.distance_m <= $radius RETURN p.name AS poi, j.id AS node, n.distance_m AS distance_m ORDER BY distance_m","params":{"radius":60}}'

# 5e. Nodes reachable from a POI within a walking distance and grade threshold
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher -H "Content-Type: application/json" \
  -d '{"query":"MATCH (p:POI {map_id: $map_id, name: $name})-[:SNAPPED_TO]->(start) MATCH path = (start)-[:PATH_TO|PATH*1..8]->(node) WHERE all(r IN relationships(path) WHERE r.grade IN $grades) WITH node, reduce(total = 0.0, r IN relationships(path) | total + r.length_m) AS walked_m WHERE walked_m <= $max_m RETURN node.id AS node_id, min(walked_m) AS distance_m","params":{"name":"DCM","grades":["easy"],"max_m":400}}'

# 6. Distance-weighted Dijkstra route query from live GPS (lat, lon) to a named POI
curl -fsS "http://127.0.0.1:3033/api/route?scenario=<map_id>&lat=35.7175&lon=139.9760&to=%E3%82%A4%E3%82%AA%E3%83%B3%E3%83%A2%E3%83%BC%E3%83%AB%E8%88%B9%E6%A9%8B"

# 5f. Choose VLM stages per scan (both default true). Both false: no VLM call, no credit,
#     anchors + CV only -> "vlm_status": "vlm_disabled"; the server logs "[vlm] map plan stages: none ..."
curl -fsS -X POST http://127.0.0.1:3033/api/maps \
  -F "image=@tests/fixtures/hakuba_ski.png" -F "name=Anchors only" -F "map_type=ski" \
  -F "pin1_px=190,490" -F "pin1_gps=36.69800,137.83300" \
  -F "pin2_px=380,120" -F "pin2_gps=36.70620,137.82350" \
  -F "use_vlm_pois=false" -F "use_vlm_paths=false"

# 5g. Export a map as a .trailgraph.json share bundle (?image=false for a light copy)
curl -fsS "http://127.0.0.1:3033/api/maps/<map_id>/export" -o map.trailgraph.json
# -> {"format": "trailgraph.share", "version": 1, "exported_at": ..., "maps": [{"map": {...MapRecord incl. transform_json},
#     "counts": {"pois": 9, "junctions": 289, ...}, "nodes": [...], "relationships": [...], "image": {"mime": "image/jpeg", "base64": "..."}}]}

# 5h. Merge a bundle into this device's RelateDB (never replaces local data)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/import -H "Content-Type: application/json" --data-binary @map.trailgraph.json
# -> {"imported": [{"map_id": ..., "merged_into_existing": false, "renamed": false, "pois_added": 9, ...}],
#     "totals": {"maps": 1, "maps_added": 1, "maps_merged": 0, "pois_added": 9, "junctions_added": 289, "relationships_added": 621, "nodes_kept": 0}, "errors": []}

# 6b. Create a POI; it is split onto the nearest road within $snap_threshold_m (default 80 m)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher \
  -H "Content-Type: application/json" \
  -d '{"query":"CREATE (p:POI {id: \"poi-custom-1-abc\", scn: $map_id, name: \"Custom Spot 1\", category: \"pin\", lat: 35.7154, lon: 139.9747}) RETURN p","params":{"snap_threshold_m":80}}'

# 7. Stateless read-only GPS-to-POI Cypher routing (no persistent user nodes)
curl -fsS -X POST http://127.0.0.1:3033/api/maps/<map_id>/cypher \
  -H "Content-Type: application/json" \
  -d '{"query":"CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)","params":{"user_lat":35.7175,"user_lon":139.9760,"target_poi_name":"イオンモール船橋"}}'
```

## Path Extraction & Origin Snapping Audit (Gyoda photo `map-1796617019-2`)

The old extractor traced the Gyoda flyer photo into 15 road components whose nearest neighbours were 129–500 m apart: most beige roads were never extracted (the Hessian detector found text, badges and road borders instead), so a user 30 m from a road was routed from an entry point hundreds of meters away. Measured with `route_from_gps` from a 48-point grid over the paper to every other POI (624 routes):

| | Old graph | Re-extracted (`band.rs` + topology pass) | + nearest-road origin rule |
|---|---|---|---|
| Routes joining > 25 m beyond the nearest road | 88% | 25% | 6% |
| Median distance to the joined road | 903 m | 67 m | 55 m |

The origin now joins the nearest goal-reachable road; roads at most `ORIGIN_ENTRY_SLACK_METERS` (12 m) farther are also offered so corners pick the right side, but a farther road reached by a diagonal across a block is not. The remaining 6% start next to the 行田公園 arc, which is still a separate fragment. Saved maps keep their old graph until `POST /api/maps/{id}/reextract` is called.

## Park Signboard Audit (県立行田公園 案内図, `pictures/IMG_20261205_141941_181.jpg`)

Before: the whole-image VLM pass returned POIs on an invented 5×5 grid, on the title and on the 施設概要 table, and roughly placed real names. The photo's EXIF rotation was applied in some decoders and not others. The pale teal-on-teal walkways were not extracted (title glyphs were traced instead).

| Check | Result |
|---|---|
| EXIF orientation | `decode_oriented_image` everywhere (`process_map_image`, refresh, `transpose_map_from_file`, `vlm.rs`); one upright pixel space for anchors, UV and storage |
| POIs over title / 施設概要 / compass | 0 (region filter + label-first placement; whole-image replies sanitized: 24 grid, 3 outside, 1 duplicate dropped on the fixture reply) |
| Live scan (gemma-3-12b, 2026-12-08) | 20 of 24 label boxes read, each POI on its label centre; ~2.5 min |
| Walkways (fixture `gyoda_park_board.jpg`) | 83% of walkway length in one network, including the 歩道橋 bridge between the two areas |
| Walkways (`maps/map-1796687095-1.jpg`) | 100% in one network |

Known errors in the live scan: one box holds two labels (西メイン広場 + 歩道橋 read as one name), a 現在位置 fragment was read as 置場, レストコーナー was read as レストランコーナー, and some small labels (ワンパク広場, 四阿) are missed in some runs. The west lawn loop on the board fixture is still a separate walkway component.

## Overlay & Transform Alignment Audit

- **Similarity transform (`pixel_to_gps` in `src/graph/types_and_helpers.rs`, `createPixelToGpsTransform` in `web/js/coord-math.js`)**: the complex-plane fit runs in a locally conformal plane, `east = lon · cos(mean anchor lat)` and `north = lat`, so one pixel covers the same distance east and south, and rotation and scale are metric rather than raw degrees. It maps both anchors exactly. Over a ~4 km town map, `cos(lat)` varies by about 0.02% and Web Mercator departs from linear latitude by under 0.1 m, which is negligible. This is pinned by `similarity_transform_is_metric_isotropic_and_exact_at_anchors` and the `pixel → GPS similarity transform` JS tests.
- **Overlay bug (fixed)**: saved and freshly transposed photos used to be drawn with `L.imageOverlay(url, bounds)` over the north-aligned bounding box of the four transformed corners. Any calibration rotation was dropped, and the image was stretched to fill the larger box. On `map-1796617019-2` (2.86° rotation, 3.7 m/px), that misplaced imagery by up to 189 m (78 m on average) against the extracted nodes. Overlays now use `AffineImageOverlay` (`web/js/affine-image-overlay.js`). It projects the top-left, top-right, and bottom-left corners through the stored `transform` (`GET /api/maps/{id}` → `transform`, `image_width`, `image_height`) and positions the `<img>` with a CSS `matrix()` in Leaflet layer pixels, recomputed on zoom, view reset, and zoom animation. `showBoundsPhotoOverlay` remains only as a fallback for records without a transform.
- **Rotation (leaflet-rotate)**: tiles (`tilePane`), path and POI vectors (`overlayPane`), the photo (`photo` pane) and Cypher hits all sit in the single `rotatePane`, so they share one projection (`map.latLngToLayerPoint`, which leaflet-rotate leaves unrotated) and one CSS rotation about one pivot; DOM markers (`markerPane`, in `norotatePane`) are re-projected by the plugin. `AffineImageOverlay` needs no `rotate` handler for that reason. `scripts/verify-rotated-map.mjs` proves it in Firefox: it opens a saved map from History with the photo visible, and at each bearing measures on screen where photo pixel (`px_x`, `px_y`) of every POI and ~40 junctions is drawn (a probe carrying the photo's exact CSS transform in the photo pane) against the app's SVG POI markers / probe vector markers and DOM markers in the non-rotating pane. On `map-1796707367-1` (a ~70° calibration rotation): worst photo↔path 0.83 px and photo↔DOM marker 0.82 px at 0°, 17.5°, 45°, 90°, 135°, 180°, 225°, 270° and 315° alike (the same sub-pixel residual North-up, so rotation adds no drift), vector↔DOM marker ≤ 0.02 px.
- **Remaining discrepancy**: a two-point similarity can only fix translation, rotation, and one uniform scale. Once the overlay is exact, any remaining offset between drawn roads or arcs and satellite imagery comes from the brochure itself: hand-drawn, non-uniform, perspective-distorted artwork. It grows with distance from the two anchors, so put the anchors far apart, ideally on opposite sides of the area you care about.

- **Mid-gesture alignment** (`scripts/verify-map-interactions.mjs`, Firefox over WebDriver BiDi, 390×844 viewport, DPR 2, `map-1796707367-1`): the photo position is read from its computed, in-flight CSS transform on every sampled frame and compared with the drawn SVG POI dots, the live-GPS puck and the B badge. Before `rotation-render-sync.js`: pinch only 1.5 px, but two-finger rotate 320 px and pinch-in + rotate 286 px while the fingers were down (correct again only after release). After: zoom-animation frames ≤ 1.4 px; with the fingers still down, pinch-out ≤ 2.2 px, rotate ≤ 1.9 px, pinch-in + rotate ≤ 1.8 px; after release ≤ 0.7 px (puck and B badge ≤ 0.9 px throughout). This is the same sub-pixel-to-2 px residual as the settled map: dots are drawn at their graph coordinates, the photo at the calibration transform. The settled rotated check (`verify-rotated-map.mjs`, bearings 0°/45°/135°/270°) is unchanged at 0.83 px photo↔path, 0.82 px photo↔marker, 0 seam pixels.
- **POI taps** (same script, coarse-pointer Firefox, touch input): before, 5 of 24 touch taps selected the intended POI. After, in Live GPS and in manual-unlocked mode: taps on the dot, 12, 20 and 26 px off, and with 6 and 10 px of finger roll select the POI on the first tap (24/24 per mode). A 15 px drag selects nothing. Between two POIs 27 px apart, taps at 35% and 65% of the way select the nearer one. No POI tap moves the user pin. A tap on empty map moves the pin only in manual-unlocked mode.

## Mathematical Guides
- [MATH_FOR_10YO.md](docs/MATH_FOR_10YO.md) — Intuitive visual analogies.
- [MATH_FOR_UNDERGRAD.md](docs/MATH_FOR_UNDERGRAD.md) — Complex similarity, CIE Lab, 2D Hessian, chamfer EDT, and graph theory.
- [MATH_FOR_DEVELOPERS.md](docs/MATH_FOR_DEVELOPERS.md) — Data structures, complexity, stability guards, RelateDB schema, and REST contracts.
