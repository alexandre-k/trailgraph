# 24. The HTTP and Cypher API

The complete, current reference with every field is `ARCHITECTURE.md` (`src/server.rs` section and the curl walkthrough). The essentials:

- **`GET /health`** → `"ok"`.
- **`POST /api/maps`** (legacy alias `POST /api/scan-map`): multipart (`image`, `pin1_px`, `pin1_gps`, `pin2_px`, `pin2_gps`, optional `name`, `map_type`, `scale_m_per_px`, `vlm_fixture`, `vlm_url`, `api_key`, `snap_threshold_px`, `use_vlm_pois`, `use_vlm_paths`, `extra_anchors` as JSON text) or JSON (`image_base64`, `anchor1_px`, `anchor1_gps`, …, `extra_anchors: [{"px": [x, y], "gps": [lat, lon]}]`). Replies `201` with `{id, map_id, scenario, name, map_type, engine, vlm_status, created_at, image_width, image_height, image_url, bounds, transform, rectification, original_image, stats, geojson, graph: {all_nodes, network}, network, cypher_diff, vlm_stages, credits_left}`. An anchors-only scan (both VLM stages off) costs no credit.
- **With `Prefer: respond-async`**: `202 Accepted`, `Location` and `{job_id, status: "running", status_url}`; then **`GET /api/maps/jobs/{job_id}`** → `{status: "running", elapsed_ms}` or `{status: "done", elapsed_ms, http_status, result}` (finished jobs kept for an hour; unknown job → 404).
- **`GET /api/maps`** → `{maps: [...]}`, newest first. **`GET /api/maps/{id}`** → the map with `graph`, `transform`, `original_image`, `suggested_cypher`. **`DELETE /api/maps/{id}`**, **`DELETE /api/maps`**.
- **`GET /api/maps/{id}/image`**: the work image stored as `$DATA_DIR/maps/{id}.jpg` (`.png` for a rectified map; the content type is detected from the bytes). **`GET /api/maps/{id}/original-image`**: the original photo of a rectified map, `maps/{id}-original.jpg`.
- **`POST /api/maps/{id}/cypher`** with `{"query": "...", "params": {...}}`: `$map_id` and `$scn` are bound to `{id}` unless given; runs through `Connection::query_with_params` and returns `{map_id, query, columns, column_types, rows, row_count, stats, elapsed_ms, mutated, auto_snapped, unsnapped}`. Three special paths sit inside `execute_map_cypher` (`src/graph/types_and_helpers.rs`):
  1. `CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")` intercepts to Rust's weighted Dijkstra (§19) without touching disk.
  2. `CALL trailgraph.refresh_pois()` re-reads the map's photo with the VLM.
  3. Any **mutating** Cypher statement (`CREATE`, `SET`, `DELETE`, or positive write stats) automatically snaps newly created `:POI` nodes (`snap_unsnapped_pois_in_connection`), rebuilds `:NEAR` links (`rebuild_near_links_in_connection`), syncs `:MapRecord` counts, and calls `database.checkpoint()`.
- **`POST /api/rl-cypher`** (browser-storage public site, `src/graph/browser_query.rs`): accepts the visitor's IndexedDB map JSON alongside a read-only Cypher query, loads it into a per-request `:memory:` RelateDB with `Junction(id)` / `POI(id)` indexes (preserving the browser's own node/edge IDs so clicked result rows highlight right on the map!), executes `execute_map_cypher`, and drops the database. Any mutating statement (`CREATE`, `SET`, `DETACH DELETE`, `refresh_pois`) is refused before or after execution.
- **`POST /api/maps/{id}/pois/refresh`**, **`POST /api/maps/{id}/reextract`** (rebuild the paths from the stored photo with the current extractor, keep the POIs; no VLM, no credit).
- **`GET /api/maps/{id}/export`**, **`POST /api/maps/import`**, **`GET /api/database/export`**, **`POST /api/database/import`** (Chapter 25).
- **`POST /api/maps/{id}/osm-seed`**, **`POST …/osm-diff`**, **`GET`/`POST …/osm-review`**, **`GET …/export-osc`**, **`GET …/export-osm?format=josm|geojson`**, **`POST …/osm-upload`** (Chapter 26).
- **`GET /api/route?scenario=…&lat=…&lon=…&from=…&to=…&step_free=…&path_filter=…`**: weighted Dijkstra (§19), returning `edges`, `nodes`, `network`, `all_nodes`, `total_m`, `snap_m` and a display `cypher` string.

**Inspecting `.rl` bundles directly from the terminal (`relate` CLI & `trailgraph-plot`).**
Because `trailgraph.rl` is a standard RelateDB v1.5.0 file, you can run read-only Cypher diagnostics—and even render coloured Unicode Braille trail maps directly in your terminal with `src/terminal_plot.rs` (`cargo build --release --bin trailgraph-plot`)—without starting the TrailGraph server (always copy a live `.rl` to `/tmp/` or stop the server first):

```bash
# Inspect all embedded photos inside demo/trailgraph-20261211-1333.rl (4 rows)
cp demo/trailgraph-20261211-1333.rl /tmp/trailgraph-demo.rl
echo "MATCH (image:MapImage)
RETURN image.image_of AS map_id, image.role AS role,
       image.mime AS mime, image.byte_count AS bytes
ORDER BY map_id, role" \
  | relate query --database /tmp/trailgraph-demo.rl --read-only --mode jsonl --timings

# Plot every uphill lift on Niseko directly in the terminal as coloured Braille
echo "MATCH (from:Junction {map_id: 'map-1796960290-2'})-[lift:LIFT_TO]->(to:Junction)
RETURN from, lift, to" \
  | relate query --database /tmp/trailgraph-demo.rl --read-only --mode jsonl --max-rows 0 \
  | target/release/trailgraph-plot
```

```json
{"map_id": "map-1796959911-2", "role": "photo",    "mime": "image/jpeg", "bytes": 123733}
{"map_id": "map-1796960290-2", "role": "original", "mime": "image/jpeg", "bytes": 602662}
{"map_id": "map-1796960290-2", "role": "photo",    "mime": "image/png",  "bytes": 4462579}
{"map_id": "map-1796963138-2", "role": "photo",    "mime": "image/jpeg", "bytes": 80294}
```
