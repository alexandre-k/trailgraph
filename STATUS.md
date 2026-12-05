# TrailGraph status

## Done

### Step 1 — Graph module rename
- `src/graph_parts/{a,b,c,d}.rs` removed
- New modules: `types_and_helpers`, `seed_demo`, `routing`, `scan_insert`
- `N`/`E` → `GraphNode`/`GraphEdge` with expanded fields
- Cypher/JSON wire keys unchanged (`lat`, `lon`, `scn`, …)

### Step 2 — Server naming
- `main.rs`: `AppState`, `ScanRequest`, `error_response`, descriptive locals
- `vlm.rs`: `scan_request`, `image_width`/`image_height`, `JsonValue`, clearer Union-Find

### Step 3 — Format + JS + cargo check (partial)
- Installed rustc **1.100.1** (edition 2024 OK)
- `cargo check`: dependency download mostly OK; **sandbox blocks build-script execution** (`Permission denied` on `proc-macro2` build)
- Static review of Rust sources: symbol graph consistent (`ScanRequest`, `graph::route`, `AffineTransform`, …)
- JS: expanded `el` → `element`, complex-math params, `fetchJson` returns `.json`
- **CRITICAL:** `web/app.js` was truncated during a large push. Partial recovery files `web/app.part1.js` / `web/app.part2.js` exist but are incomplete vs full UI. **Restore `web/app.js` from commit `e475872` (or re-apply the small renames to that file) before relying on the frontend.**

## Recommended local fix for app.js

```bash
git show e475872:web/app.js > web/app.js
# then apply:
# el → element in readNumberField
# complexMultiply(left, right) / complexDivide(numerator, denominator)
# fetchJson return key j → json (and all .j usages)
```

## Cargo / fmt
- `edition = "2024"` in Cargo.toml (intentional)
- Full `cargo check` / `cargo fmt` needs a normal host (not this sandbox)
