# TrailGraph status

## Naming refactor (complete)

- **`web/app.js`**: descriptive `camelCase` / `UPPER_SNAKE_CASE` (e.g. `activeScenario`, `userPosition`, `runMapScan`, `SCENARIO_STARTS`). API JSON and `localStorage` keys unchanged.
- **`AGENTS.md`**: Code Style & Naming Conventions section.
- **`src/graph.rs`**: full monolithic module restored from `aedeb1ef61edbee67995073430c20798ea94f99b` with preferred names:
  - `GraphResult` (was `R`)
  - `to_error_string` (was `s`)
  - `json_to_relate_value` / `relate_value_to_json` (were `jv` / `vj`)
  - `type GraphNode = N` / `type GraphEdge = E` aliases
  - Public API unchanged: `open`, `seed_demo`, `route`, `pixel_to_gps`, `insert_scanned_graph`, Cypher property keys stable
- **`src/main.rs`**: descriptive locals (`app`, `query`, `scan`, `error_response`, `refund_credit`, …); HTTP JSON shapes unchanged.
- **`src/vlm.rs`**: `call_vlm(scan_request, image_width, image_height)`, `fallback(..., image_width, image_height)`; extraction pipeline unchanged.
- Removed `src/graph_parts/` shim directory.

## Working features

- VLM topology extract (landmarks, junctions, paths)
- Truncation-aware JSON repair
- Network layer + route geometry
- Transpose Map modal, paste-anything GPS
- Fly.io Dockerfile / fly.toml (Rust multi-stage, nrt, volume)
