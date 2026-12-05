# STATUS

## Done (current master)

### Graph / Rust
- `src/graph/` split into descriptive modules (`types_and_helpers`, `seed_demo`, `routing`, `scan_insert`); `src/graph.rs` is the module root
- Legacy `src/graph_parts/{a,b,c,d}.rs` removed
- Full domain naming: `GraphNode`, `GraphEdge`, `latitude` / `longitude` / `scenario` / `intermediate_points` / `is_step_free`, etc.
- Cypher property keys and JSON wire fields unchanged (`lat`, `lon`, `scn`, `mid`, …)
- Relate 1.2 query API: all `Connection::run` call sites replaced with `Connection::query` (+ `query_rows` helper in routing)
- `cargo check` clean (zero errors, zero warnings) on rustc 1.100 / edition 2024
- `main.rs`: `AppState`, `ScanRequest`, `error_response`, descriptive locals
- `vlm.rs`: `scan_request`, image dimensions, `JsonValue`, clearer Union-Find

### Frontend
- ES modules under `web/js/`:
  - `main.js` (entry)
  - `state.js`
  - `map-view.js`
  - `graph-api.js`
  - `calibration-ui.js`
  - `map-scanner.js`
- `web/index.html` loads `<script type="module" src="js/main.js">`
- Removed obsolete `web/app.js` and `web/app.part{1,2,3}.js`
- Prettier applied to JS modules and `index.html`

### Tooling
- `edition = "2024"` in `Cargo.toml` (intentional)
- Installed rustc **1.100.1** (edition 2024 OK)

## Open / local notes
- Optional VLM: `llama-server` on `127.0.0.1:8080` for live scan; without it, deterministic sample extraction is used
- APK path: see `BUILD_APK.md` (Capacitor wraps `web/`; offline uses `sample-graph.json`)

## Agent constraints (see AGENTS.md)
- No placeholder / stub / TODO code in pushed trees
- Never push incomplete `graph.rs` or partial module sets
- Prefer full-file restores over shim includes
- Keep JSON / Cypher wire format stable across renames
