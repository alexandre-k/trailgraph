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
- `src/vlm.rs`: VLM proxy, truncation-aware JSON repair, Union-Find connectivity, deterministic sample fallback

### Frontend (`web/`)
- `web/index.html`: shell, Leaflet CDN, `<script type="module" src="js/main.js">`
- `web/js/main.js`: entry — DOM bindings, GPS/scenarios/toolbar, boot
- `web/js/state.js`: shared `appState`, constants, `$` / `byId`, `setScanMessage`
- `web/js/map-view.js`: Leaflet map, base layers, user puck, photo overlay, affine helpers
- `web/js/graph-api.js`: `fetchJson` / `postJson`, `loadRoute`, credits, offline `sample-graph.json`
- `web/js/calibration-ui.js`: pin placement, coord paste/parse, calibration map, restore/save
- `web/js/map-scanner.js`: canvas downscale, base64 JPEG, `runMapScan`, sample load
- `web/sample-graph.json`: offline demo routes (park / ski / forest / subway)
- `web/samples/park-map.svg`, `trail-map.svg`: sample boards for fallback demos

### Packaging / ops
- `capacitor.config.json`, `package.json`, `scripts/build-apk.mjs`, `BUILD_APK.md`: Capacitor Android wrapper
- `Dockerfile`, `fly.toml`, `DEPLOY.md`: deploy notes
- `trailgraph.rl` (generated), `credits.txt` (generated)
- `AGENTS.md`: agent coding guidelines (no stubs; atomic complete changes; naming rules)

## (b) Graph (Relate; ids unique per `scn`)

Cypher **property keys** on the wire stay short and stable (`lat`, `lon`, `scn`, `mid`, …). Rust field names use full domain words (`latitude`, `longitude`, `scenario`, `intermediate_points`, …).

- **Node props**: `id`, `name`, `kind`, `lat`, `lon`, `goal:bool`, `scn`, `hidden:bool`
- **Labels**: `Waypoint` | `Amenity` | `TransitDoor` | `UserLocation` | `Platform` | `Exit`
- **Edges**: `PATH_TO` | `LIFT_TO` | `SKI_RUN` | `EXIT_TO`
- **Edge props**: `mid` (list of `{lat,lon}`), `difficulty`, `step_free`, `source`, `color`, `scn`, `bidirectional`
- **Scenarios**: `park` | `ski` | `forest` | `subway` | `scan` (`scan` replaced on each successful scan)
- **Starts**: `park-gate`, `ski-base`, `for-head`, `sub-car` (`UserLocation`)
- **Goals**: nodes with `goal=true`
- **Scan topology**:
  - Named POIs → visible landmarks (`scan-p1`, …)
  - Network junctions → hidden Waypoints (`scan-j1`, …, `hidden=true`, `kind=junction`)
  - Paths → multi-vertex polylines with `kind` / `color` / `difficulty`; `PATH_TO` is bidirectional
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
| `calibration-ui.js` | Pin fields, GPS paste parser, calibration satellite map |
| `map-scanner.js` | Image → JPEG base64, `runMapScan`, demo samples |

Naming in JS matches the camelCase style used on the map UI (`activeScenario`, `userPosition`, `runMapScan`, …).

## (e) Naming rules (summary)
- Rust: full domain identifiers (`GraphNode`, `GraphEdge`, `latitude`, `is_step_free`); keep Cypher/JSON keys stable
- Prefer descriptive locals in `main.rs` / `vlm.rs` (no single-letter locals except tiny pure math)
- Frontend: ES modules under `web/js/`; no `app.part*.js` shims
- See `AGENTS.md` for agent constraints (no stubs, no incomplete `graph.rs` pushes)
