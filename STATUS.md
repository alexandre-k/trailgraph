# TrailGraph status

## Naming refactor (in progress)

- **`web/app.js`**: descriptive `camelCase` / `UPPER_SNAKE_CASE` (e.g. `activeScenario`, `userPosition`, `runMapScan`, `SCENARIO_STARTS`). API JSON and `localStorage` keys unchanged.
- **`AGENTS.md`**: Code Style & Naming Conventions section added.
- **`src/graph.rs`**: **must be restored** from commit `aedeb1ef61edbee67995073430c20798ea94f99b` if the working tree still has a truncated or `graph_parts` shim. Prefer a single complete `src/graph.rs` with:
  - `GraphResult` (was `R`)
  - `to_error_string` (was `s`)
  - `json_to_relate_value` / `relate_value_to_json` (were `jv` / `vj`)
  - `type GraphNode = N` / `type GraphEdge = E` aliases
- Remove any broken `src/graph_parts/` includes if restoring the monolithic file.

## Restore command

```bash
cd ~/Documents/trailgraph
git fetch origin
git show aedeb1ef61edbee67995073430c20798ea94f99b:src/graph.rs > src/graph.rs
rm -rf src/graph_parts
# optional: apply GraphResult / to_error_string renames, then:
cargo check
git add src/graph.rs && git commit -m "Restore complete graph.rs" && git push
```

## Working features (when graph.rs is complete)

- VLM topology extract (landmarks, junctions, paths)
- Truncation-aware JSON repair
- Network layer + route geometry
- Transpose Map modal, paste-anything GPS
- Fly.io Dockerfile / fly.toml (Rust multi-stage, nrt, volume)
