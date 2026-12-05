# ARCHITECTURE (context map)

## (a) Files

### Rust
- `Cargo.toml`: `edition = "2024"`, relate 1.2.0, axum 0.8, tokio, serde, serde_json, reqwest (json, rustls-tls)
- `src/main.rs`: axum HTTP server, static `web/`, credits (`credits.txt`), CORS, route + scan-map APIs
- `src/graph.rs`: module root re-exporting the graph API
- `src/graph/types_and_helpers.rs`: `GraphNode`, `GraphEdge`, `AffineTransform`, `pixel_to_gps`, `haversine`, value converters, `commit_graph`, `open`
- `src/graph/seed_demo.rs`: `seed_demo()` demo graph
- `src/graph/routing.rs`: BFS `route()` over a scenario network (`Connection::query`)
- `src/graph/scan_insert.rs`: `Extraction`, `Landmark` / `Junction` / `PathSegment`, `insert_scanned_graph`
- `src/graph/query.rs`: `StoredNode` / `StoredEdge` / `StoredGraph`, read-back helper for scanned scenarios
- `src/map_image.rs`: image dimension probe, clockwise rotation, board cropping
- `src/satellite_overlay.rs`: Esri tile fetch, map-photo overlay, road/anchor rendering to PNG
- `src/vlm.rs`: VLM proxy, truncation-aware JSON repair, Union-Find connectivity, deterministic `gyoda_reference` / sample fallbacks

### Frontend (`web/`)
- `web/index.html`: shell, Leaflet CDN, `<script type="module" src="js/main.js">`
- `web/js/main.js`: entry — DOM bindings, GPS/scenarios/toolbar, boot
- `web/js/state.js`: shared `appState`, constants, `$` / `byId`, `setScanMessage`
- `web/js/map-view.js`: Leaflet map, base layers, user puck, photo overlay, affine helpers
- `web/js/graph-api.js`: `fetchJson` / `postJson`, `loadRoute`, credits, offline `sample-graph.json`
- `web/js/calibration-ui.js`: Map Photo crosshair + loupe, Pin 1/2 GPS cards, coord paste/parse
- `web/js/map-scanner.js`: canvas downscale, base64 JPEG, `runMapScan`, sample load
- `web/sample-graph.json`: offline demo routes (park / ski / forest / subway)
- `web/samples/park-map.svg`, `trail-map.svg`: sample boards for fallback demos

### Packaging / ops
- `capacitor.config.json`, `package.json`, `scripts/build-apk.mjs`, `scripts/check-js.mjs`, `BUILD_APK.md`: Capacitor Android wrapper + JS syntax regression check (`npm run check:js`)
- `Dockerfile`, `fly.toml`, `DEPLOY.md`: deploy notes
- `trailgraph.rl` (generated), `credits.txt` (generated)
- `AGENTS.md`: agent coding guidelines (no stubs; atomic complete changes; naming rules)

## (b) Graph (Relate; ids unique per `scn`)

Cypher **property keys** on the wire stay short and stable (`lat`, `lon`, `scn`, `mid`, …). Rust field names use full domain words (`latitude`, `longitude`, `scenario`, `intermediate_points`, …).

- **Node props**: `id`, `name`, `kind`, `lat`, `lon`, `goal:bool`, `scn`, `hidden:bool`
- **Labels**: `Waypoint` | `Amenity` | `TransitDoor` | `UserLocation` | `Platform` | `Exit`
- **Edges**: `PATH_TO` | `LIFT_TO` | `SKI_RUN` | `EXIT_TO`
- **Edge props**: `mid` (flat `[lat, lon, lat, lon, …]` list; Relate 1.2 rejects lists of maps), `difficulty`, `step_free`, `source`, `color`, `bidirectional`

### Scan pipeline
- VLM (or sample fallback) → landmarks / junctions / path segments
- Junctions become hidden network nodes; paths become multi-vertex polylines
- `notebooks/test_transpose.ipynb` (evcxr Rust): rotates the Gyoda Park screenshot clockwise 90°, crops the board, fits a multi-anchor affine transform, runs VLM/reference extraction, writes scenario `gyoda`, reads the RelateDB objects back, and renders an Esri satellite overlay
- GPS attaches to nearest networked node (prefers visible nodes)
- **Route search**: in-memory BFS over the network graph (step-free filter optional); path search is non-fatal — failures still return `all_nodes` + `network`

### Relate driver API
- Open: `Database::open(path)` → `database.connect()` → `Connection`
- Execute Cypher: `connection.query(cypher)` / `query_with_params` (relate 1.2; not `.run`)
- Results: `QueryResult { header.columns, rows: Vec<Vec<Value>> }`

## (c) HTTP

### `GET /api/route`
Query: `scenario`, `lat`, `lon`, optional `from=<node_id>`, `to=<node_id>`, `step_free`

Response includes `scenario`, `nodes`, `all_nodes`, `edges`, `network` (polylines + `dist_m`), `total_m`, `snap_m`, `cypher`.

### `POST /api/scan-map`
Body: base64 image + anchors / scale; returns engine metadata, cypher_diff, landmark counts. Writes scenario `scan` via `insert_scanned_graph`.

### Billing
- `GET /api/billing/credits`
- `POST /api/billing/topup` `{ "credits": N }`

### Static
- `/` and other paths → files under `web/`

## (d) Frontend modules (`web/js/`)

| Module | Responsibility |
|--------|----------------|
| `main.js` | Entry, event listeners, scenario tabs, Live GPS, boot |
| `state.js` | `appState`, scenario starts, edge colors, `$` |
| `map-view.js` | Leaflet map, sat/street layers, puck, rotated photo overlay |
| `graph-api.js` | Backend fetch, route drawing, offline sample-graph fallback |
| `calibration-ui.js` | Map Photo crosshair/loupe, Pin 1/2 GPS cards, paste/parse |
| `map-scanner.js` | Photo encode, `POST /api/scan-map`, history write |
| `coord-math.js` | Pure GPS parse, crosshair→pixel math, history merge |

## (e) Regression checks

- `npm run check:js` — `node --check` on every `web/js/**/*.js` plus corruption heuristics
- `npm test` — unit tests under `web/js/test/`
- `npm run test:all` — both
