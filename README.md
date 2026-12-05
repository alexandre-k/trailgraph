# TrailGraph

GPS-anchored trail/park/ski/subway routing on an embedded [Relate](https://relatedb.ai) graph (`trailgraph.rl`), served by one Rust binary (axum) with a Leaflet satellite UI.

## Quick start

```bash
cargo run
# open http://localhost:3000
```

```bash
curl 'localhost:3000/api/route?scenario=park&lat=35.6605&lon=139.729'
curl 'localhost:3000/api/route?scenario=subway&lat=35.68925&lon=139.7001'
curl localhost:3000/api/billing/credits
curl -X POST localhost:3000/api/billing/topup -H 'content-type: application/json' -d '{"credits":5}'
```
Scan: in the UI click **Transpose a Map** → upload/photo → set Pin 1 & Pin 2 on the map photo (GPS via paste or Live GPS) → **Transpose Map**. (5 free scans.)

## Inspect with Relate (stop the server first: `.rl` has a single writer)
```bash
relate query --database trailgraph.rl   # interactive shell on a TTY (no `relate shell` verb in v1.5.0)
relate query --database trailgraph.rl --read-only --mode jsonl -c "MATCH (n) RETURN n.scn AS scn, labels(n)[0] AS label, count(*) AS c ORDER BY scn"
relate serve --help                   # HTTP / MCP surface over the same file
```

## Cypher for judges
```cypher
-- step-free park route (stairs shortcut is excluded)
```

```bash
curl http://localhost:3000/api/maps
curl "http://localhost:3000/api/route?scenario=scan-1730000000"
```

## Layout
- `src/graph/`: Relate graph layer (`types_and_helpers`, `seed_demo`, `routing`, `scan_insert`, `query`)
- `src/map_image.rs`, `src/satellite_overlay.rs`: photo rotation/cropping and Esri satellite overlay rendering
- `web/js/`: frontend ES modules (`main.js` entry, `state`, `map-view`, `graph-api`, `calibration-ui`, `map-scanner`, `coord-math`)
- Frontend checks: `npm run check:js` (syntax) · `npm test` (unit) · `npm run test:all` (both)
- See `ARCHITECTURE.md` for the full context map and `STATUS.md` for current progress.

## Gyoda Park notebook
`notebooks/test_transpose.ipynb` is an evcxr Rust notebook. It rotates the bundled Gyoda Park screenshot clockwise 90°, crops the board, calibrates a pixel→GPS affine transform, runs the VLM (or deterministic reference fallback), writes the roads to RelateDB scenario `gyoda`, and renders the result over Esri satellite imagery. Install `evcxr_jupyter`, set `VLM_ENDPOINT` / `VLM_MODEL` / `VLM_API_KEY` for live vision extraction, then run the notebook from the `notebooks/` directory.

## Multipart scan example
`POST /api/scan-map` accepts JSON (UI) **or** `multipart/form-data`:

```bash
curl -X POST localhost:3000/api/scan-map \
  -F "image=@web/samples/park-map.svg" \
  -F 'anchor1_px=[10,20]' \
  -F 'anchor1_gps=[35.66,139.73]'
```
