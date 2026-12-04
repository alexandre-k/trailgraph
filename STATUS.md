# STATUS (handoff)

## Topology upgrade (2026-12-04)

### Done
- [x] `src/main.rs`: VLM extracts landmarks + junctions + multi-vertex paths (kind/difficulty/color/points); Union-Find connectivity; max_tokens 8192; `from=` route param
- [x] `src/graph.rs`: junctions as hidden Waypoints; bidirectional PATH_TO; network layer in route response; color on edges; `route(..., from_id)`
- [x] `web/app.js`: 1024px / JPEG 0.85 scan; subtle network base layer; selectable Start + Destination (popup buttons); hide junction labels; junctions count in scan message

### How to verify
1. `cargo run`
2. Open http://127.0.0.1:3000 → Scan Map Photo → upload the Funabashi map
3. Expect: roads follow drawn lines (not crow-flies), network layer visible under route, Set as Start / Route here on POIs

### Next
- Live VLM quality depends on model (qwen2.5-vl / openrouter); fallback still uses simple sample graphs
- Optional: snap POIs onto nearest edge geometry (server-side projection) for even tighter road following
