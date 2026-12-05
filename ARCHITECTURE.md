# ARCHITECTURE (context map)

## (a) Files
- `Cargo.toml`: relate=1.2.0, axum 0.8, tokio, serde, serde_json, reqwest 0.13 (json)
- `src/main.rs`: axum on `:3000`, static `web/`, credits (`credits.txt`), VLM proxy, truncation-aware JSON repair, Union-Find connectivity, deterministic sample fallback (samples only)
- `src/graph.rs`: `open()`, `seed_demo()`, `commit()` (1 txn), `route()`, `pixel_to_gps()` / Affine, `insert_scanned_graph()`
- `web/index.html` + `web/app.js` + `web/style.css`: Leaflet UI, network layer, Start/Destination selectors, paste-anything GPS parser, scan progress ticker
- `web/sample-graph.json`: offline demo routes (park/ski/forest/subway)
- `capacitor.config.json`, `package.json`, `scripts/build-apk.mjs`, `BUILD_APK.md`: Capacitor Android wrapper
- `web/samples/park-map.svg`, `trail-map.svg`: sample boards for fallback demos
- `trailgraph.rl` (generated), `credits.txt` (generated)
- `AGENTS.md`: agent coding guidelines (no stubs; atomic complete changes)

## (b) Graph (Relate; ids unique per `scn`)
- **Node props**: `id`, `name`, `kind`, `lat`, `lon`, `goal:bool`, `scn`, `hidden:bool`
- **Labels**: `Waypoint` | `Amenity` | `TransitDoor` | `UserLocation`
- **Edges**: `PATH_TO` | `LIFT_TO` | `SKI_RUN` | `EXIT_TO`
- **Edge props**: `dist_m` (haversine arc-length of polyline), `difficulty`, `step_free`, `source`, `polyline` (JSON `[[lat,lon],...]`), `color`, `scn`
- **Scenarios**: `park` | `ski` | `forest` | `subway` | `scan` (`scan` replaced on each successful scan)
- **Starts**: `park-gate`, `ski-base`, `for-head`, `sub-car`, `scan-you` (`UserLocation`)
- **Goals**: nodes with `goal=true`
- **Scan topology**:
  - Named POIs → visible landmarks (`scan-p1`, …)
  - Network junctions → hidden Waypoints (`scan-j1`, …, `hidden=true`, `kind=junction`)
  - Paths → multi-vertex polylines with `kind` / `color` / `difficulty`; `PATH_TO` is bidirectional
  - GPS attaches to nearest networked node (prefers nodes that appear in extracted paths, including junctions)
- **Route Cypher**: variable-length `PATH_TO|LIFT_TO|SKI_RUN|EXIT_TO*1..10` (path search is non-fatal; failures still return `all_nodes` + `network`)

## (c) HTTP

### `GET /api/route`
Query: `scenario`, `lat`, `lon`, optional `from=<node_id>`, `to=<node_id>`, `step_free`

Response:
```json
{
  "scenario": "scan",
  "nodes": [...],
  "all_nodes": [...],
  "edges": [...],
  "network": [{ "from", "to", "type", "dist_m", "difficulty", "color", "polyline" }],
  "polyline": [[lat, lon], ...],
  "total_m": 0,
  "snap_m": 0,
  "route_found": true,
  "cypher": "...",
  "cypher_executed": "..."
}
```

DB work runs on `tokio::task::spawn_blocking` so slow path queries cannot freeze static file serving.

### `POST /api/scan-map`
Body: `image_base64`, `anchor1_gps`, optional `anchor1_px` / `anchor2_px` / `anchor2_gps` / `scale_m_per_px`, `goal`, `api_key`, `img_w`, `img_h`, `sample`

VLM extraction:
- Compact JSON schema: `landmarks`, `junctions`, `paths` (object form or compact tuples)
- Coordinates normalized 0..1000 → image pixels
- `max_tokens: 8192`; OpenRouter uses `reasoning.effort=low` + `response_format=json_object`
- Truncation-aware `repair_json`: rewind to last complete element, close brackets, parse partial graph
- Union-Find bridges disconnected components; orphan landmarks snap to nearest network node
- **No silent park fallback** for real photos — only when `sample` is `park`/`trail`; otherwise `422` with retry message

Success: `{ engine, scenario:"scan", landmarks, junctions, paths, cypher_diff, credits_left, ... }`

### Billing
- `GET /api/billing/credits` → `{ credits }`
- `POST /api/billing/topup` → `{ credits, added, stub: true }`

### Static
- `/` and other paths → `web/` files
- Offline: if API unreachable, park/ski/forest/subway use `sample-graph.json`; scan requires a live server after insert

## (d) Frontend (`web/app.js`)
- Scan image downscale: max width 1024px, JPEG quality 0.85
- Paste-anything GPS parser: decimal pairs, DMS, `geo:`, Google/OSM URLs
- After successful scan: force `offline=false`, load `/api/route?scenario=scan`
- Map layers: subtle `network` polylines (color by kind/color) under bright active route
- POI markers from `all_nodes` (hide `hidden` / junctions); popups: Set as Start / Route here
- Scan progress ticker while VLM runs (30–120s typical on free models)
- API base override: `window.TG_API` or `localStorage.tg_api` (clear if stuck offline against a live server)

## (e) UI tokens
- Stone/ink palette; safety-orange PATH_TO; cobalt LIFT_TO; emerald SKI_RUN
- Fonts: IBM Plex Sans / JetBrains Mono
