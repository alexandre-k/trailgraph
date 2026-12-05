# TrailGraph status

## Naming refactor (complete)

- **`web/app.js`**: descriptive `camelCase` / `UPPER_SNAKE_CASE` (e.g. `activeScenario`, `userPosition`, `runMapScan`, `SCENARIO_STARTS`). API JSON and `localStorage` keys unchanged.
- **`AGENTS.md`**: Code Style & Naming Conventions section.
- **`src/graph.rs`**: includes complete units from `graph_parts/{a,b,c,d}.rs` (not stubs):
  - `GraphResult`, `to_error_string`, `json_to_relate_value` / `relate_value_to_json`
  - `type GraphNode = N` / `type GraphEdge = E` aliases
  - Public API: `open`, `seed_demo`, `route`, `pixel_to_gps`, `insert_scanned_graph`, `Extraction`
  - Cypher property keys and JSON wire format unchanged
- **`src/main.rs` / `src/vlm.rs`**: descriptive locals preferred (`app`, `query`, `scan`, `error_response`, `refund_credit`, `image_width`, `scan_request`, …); HTTP JSON shapes unchanged.

## Working features

- VLM topology extract (landmarks, junctions, paths)
- Truncation-aware JSON repair
- Network layer + route geometry (BFS path search)
- Transpose Map modal, paste-anything GPS
- Demo seeds for park / ski / forest / subway
- Fly.io Dockerfile / fly.toml (Rust multi-stage, volume)

## Note on graph layout

`src/graph.rs` is a thin `include!` of four complete part files so the full module can be pushed atomically without intermediate broken states. Prefer inlining into a single `graph.rs` in a follow-up if tool/size limits allow; do not reintroduce partial stubs.
