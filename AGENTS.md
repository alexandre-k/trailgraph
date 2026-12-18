# Agent & contributor guidelines

- Never write placeholder, stub, TODO, or skeleton code.
- Make complete, working changes in a single step whenever possible.
- Prefer one atomic commit (or one PR) that contains the finished change.
- Do not push intermediate versions. Work on a feature branch and only push when the change is complete and tested.
- If a change is large, plan it first, then implement the full solution without partial file writes that get committed.

## Code Style & Naming Conventions

Single-letter or cryptic abbreviations are **forbidden** in new or refactored code (except idiomatic loop indices in tiny pure numeric snippets when truly clearer).

### JavaScript / TypeScript (`web/`)
- Variables, parameters, and object keys in application logic: **`camelCase`** descriptive names  
  (e.g. `activeScenario`, `userPosition`, `anchorGps1`, `routeJson`, `metersPerPixel`).
- Module-level constants: **`UPPER_SNAKE_CASE`** (e.g. `SCENARIO_STARTS`, `EDGE_TYPE_COLORS`, `API_BASE`).
- Prefer verbs for functions: `loadRoute`, `parseCoordinateText`, `runMapScan`.
- DOM ids in HTML may stay short for compactness; JS that reads them should still use clear local names.
- **Do not** change `localStorage` key strings or JSON field names on the wire without a migration plan.
- Do not reintroduce monolithic `app.js` or numbered `app.part*.js` shims.
- Tailwind is compiled ahead of time: after adding or renaming a utility class in `web/index.html` or `web/js/`, run `npm run build:css` and commit `web/css/tailwind.css`. Load no script, stylesheet or font from a CDN; add it to `web/vendor/` through `scripts/vendor-web.mjs` instead (F-Droid, `fdroid/README.md`).

### Rust (`src/`)
- Graph code goes under `src/graph/`; `src/graph.rs` only re-exports.
- Prefer domain words: `pixel_coord`, `geo_coordinate`, `meters_per_pixel`, `http_response`, `scan_request`.
- Avoid `cfg`, `ctx`, `buf`, `req`, `res`, `pos`, `idx` unless the scope is a one-line closure where the type is obvious.
- When renaming serde fields, keep the **JSON wire format** stable with `#[serde(rename = "...")]` or `rename_all`.
- Cypher execution uses relate 1.2 `Connection::query` / `query_with_params` (not `.run`).
- Never push incomplete `graph.rs` or partial module trees; prefer full-file restores.

### Documentation
- Code samples in Markdown must use the same naming style as the live code.
- After renames, update `ARCHITECTURE.md`, `STATUS.md`, and API examples in the same change set.
