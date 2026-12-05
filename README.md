# TrailGraph

GPS-anchored trail/park/ski/subway routing on an embedded [Relate](https://relatedb.ai) graph (`trailgraph.rl`), served by one Rust binary (axum) with a Leaflet satellite UI.

## Run
```bash
# needs a C linker (gcc/cc) + network for first build
cargo run            # seeds ./trailgraph.rl on first start, serves http://127.0.0.1:3000
```
Optional VLM: run `llama-server` on `127.0.0.1:8080` (model Qwen3-VL-8B-Instruct). If offline, `/api/scan-map` uses a deterministic sample extraction automatically.

## Try it
```bash
curl 'localhost:3000/api/route?scenario=park'
curl 'localhost:3000/api/route?scenario=subway&lat=35.68925&lon=139.7001'
curl localhost:3000/api/billing/credits
curl -X POST localhost:3000/api/billing/topup -H 'content-type: application/json' -d '{"credits":5}'
```
Scan: in the UI click **Scan Map Photo** → sample map → **Scan board**. (5 free scans.)

## Inspect with Relate (stop the server first: `.rl` has a single writer)
```bash
relate query --database trailgraph.rl   # interactive shell on a TTY (no `relate shell` verb in v1.5.0)
relate query --database trailgraph.rl --read-only --mode jsonl -c "MATCH (n) RETURN n.scn AS scn, labels(n)[0] AS label, count(*) AS c ORDER BY scn"
relate serve --help                   # HTTP / MCP surface over the same file
```

## Cypher for judges
```cypher
-- step-free park route (stairs shortcut is excluded)
MATCH p=(:UserLocation {id:'park-gate'})-[r:PATH_TO*1..6]->(:Amenity {kind:'toilet'})
WHERE ALL(x IN r WHERE x.step_free) RETURN reduce(t=0,x IN r|t+x.dist_m) AS metres;
-- ski: lift + green runs only
MATCH p=(a {id:'ski-base'})-[r:LIFT_TO|SKI_RUN*1..4]->(b {id:'ski-return'})
WHERE ALL(x IN r WHERE x.difficulty='easy') RETURN [n IN nodes(p)|n.name] AS stops;
-- all edges not step-free
MATCH (a)-[r]->(b) WHERE r.step_free = false RETURN a.name, type(r), b.name, r.dist_m;
-- scanned graph
MATCH (n {scn:'scan'}) RETURN labels(n)[0], n.name, n.lat, n.lon;
```

## Library crate & Jupyter notebook

The project is both a binary and a library (`src/lib.rs`). High-level entry point:

```rust
pub async fn transpose_map_from_file(
    image_path: &str,
    anchor1_px: [f64; 2],
    anchor1_gps: [f64; 2],
    anchor2_px: [f64; 2],
    anchor2_gps: [f64; 2],
    db_path: Option<&str>,
) -> Result<TransposeResult, String>
```

Open the evcxr notebook (requires the [evcxr_jupyter](https://github.com/evcxr/evcxr) Rust kernel):

```bash
jupyter notebook notebooks/test_transpose.ipynb
```

Math of the transform: [docs/transposition-math.md](docs/transposition-math.md).

## Scan map via curl (multipart)

`POST /api/scan-map` accepts JSON (UI) **or** `multipart/form-data`:

```bash
curl -X POST http://localhost:3000/api/scan-map \
  -F "image=@web/samples/park-map.svg" \
  -F "pin1_gps=35.71737,139.97467" \
  -F "pin2_gps=35.71571,139.98020" \
  -F "name=Test Map"
```

Optional: `pin1_px`, `pin2_px` as `x,y`. Each scan is stored as `scan-<unix_ts>`.

```bash
curl http://localhost:3000/api/maps
curl "http://localhost:3000/api/route?scenario=scan-1730000000"
```

## Layout
- `src/graph/`: Relate graph layer (`types_and_helpers`, `seed_demo`, `routing`, `scan_insert`)
- `web/js/`: frontend ES modules (`main.js` entry, `state`, `map-view`, `graph-api`, `calibration-ui`, `map-scanner`)
- See `ARCHITECTURE.md` for the full context map and `STATUS.md` for current progress.
