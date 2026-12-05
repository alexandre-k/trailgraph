# TrailGraph status

## Naming refactor (complete)

- **`web/app.js`**: descriptive `camelCase` / `UPPER_SNAKE_CASE` (e.g. `activeScenario`, `userPosition`, `runMapScan`, `SCENARIO_STARTS`). API JSON and `localStorage` keys unchanged.
- **`AGENTS.md`**: Code Style & Naming Conventions section.
- **`src/graph.rs`**: full monolithic module (no `graph_parts/` shims) with preferred names:
  - `GraphResult`
  - `to_error_string`
  - `json_to_relate_value` / `relate_value_to_json`
  - `type GraphNode = N` / `type GraphEdge = E` aliases
  - Public API: `open`, `seed_demo`, `route`, `pixel_to_gps`, `insert_scanned_graph`, `Extraction` (+ `Lm`/`Jn`/`Pa`)
  - Cypher property keys and JSON wire format unchanged
- **`src/main.rs`**: descriptive locals (`app`, `query`, `scan`, `error_response`, `refund_credit`, `image_width`, …); HTTP JSON shapes unchanged.
- **`src/vlm.rs`**: `call_vlm(scan_request, image_width, image_height)`, `fallback(..., image_width, image_height)`; extraction pipeline unchanged.
- Removed incomplete/partial `src/graph_parts/` directory.

## Working features

- VLM topology extract (landmarks, junctions, paths)
- Truncation-aware JSON repair
- Network layer + route geometry (BFS path search)
- Transpose Map modal, paste-anything GPS
- Demo seeds for park / ski / forest / subway
- Fly.io Dockerfile / fly.toml (Rust multi-stage, volume)
