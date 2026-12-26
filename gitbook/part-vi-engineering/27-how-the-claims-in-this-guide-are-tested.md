# 27. How the claims in this guide are tested

Every number in this guide comes from code that runs. The main checks:

| Claim | Test |
| :------------------------------- | :--------------------------------- |
| the similarity is exact at the pins and metric | `similarity_transform_is_metric_isotropic_and_exact_at_anchors` (Rust); `coord-math` tests (JS) |
| homography + spline passes through all pins; the Togakushi runs lie on OSM pistes | `src/rectify.rs` unit tests; `tests/oblique_ski_map.rs` |
| park boards are detected, town and ski maps are not | `tests/park_signboard.rs` |
| white roads are found on the station board, and nowhere else | `tests/town_white_roads.rs`; `web/js/test/white-road-ink.test.js` |
| ski runs, lifts and badges on Hakuba | `tests/ski_map.rs` |
| upload, History, Cypher, routing, background jobs, sharing end to end | `tests/api_integration.rs` |
| VLM JSON repair and 25-POI routing on a real board | `tests/funabashi_poi_routing.rs` |
| a dropped pin is reached along the user's own road, leaves from a reachable road, and is never stored | `temporary_destination_*` in `src/graph/routing.rs`; `temporary_destination_route_leaves_the_stored_map_untouched` (`tests/api_integration.rs`); `web/js/test/temporary-destination.test.js`, `web/js/test/long-press.test.js` |
| the OSM Data Merge adds only what the traced map lacks, joins it to the network, matches its own POIs on a second merge, and reads the cache on a Paths refresh | `src/osm_import.rs` unit tests; `tests/osm_import.rs` (Gyoda scan against a mock Overpass server); `web/js/test/osm-merge-setting.test.js` |
| a missing feature is never exported until confirmed; a modify keeps id, version and other tags; a deprecated lift becomes `disused:aerialway`; delete emits `<delete>`; the upload runs create → upload → close | `src/osm_diff.rs`, `src/osm_export.rs` unit tests; `tests/osm_merge.rs` (Gyoda scan against a mock OSM API); `web/js/test/osm-merge.test.js` |
| photo, paths and markers stay aligned at every bearing and mid-gesture | `scripts/verify-rotated-map.mjs`, `scripts/verify-map-interactions.mjs` (Firefox over WebDriver BiDi) |
| the standalone pipeline on the phone matches the server | `web/js/test/standalone-map.test.js`, `scripts/verify-standalone-scan.mjs` |
| POI keywords, scan jobs, GPS heading, path filters, … | `npm test` (`web/js/test/*.test.js`) |
| Part IV Cypher counts, `[*1..9]` explosion (3,946 paths / 825 ms vs. `shortestPath` 18.9 ms), hop-vs-metre counterexamples (Funabashi 515.5 m, Niseko 959.2 m, Gyoda 103.1 m), Kleene `NULL` drops (37/61 Gyoda POIs), `:NEAR` island diagnostics (21.8 ms), and `UNWIND` vs. `WHERE IN` write speedup (463× at 1,000 rows) | Verified live with Relate v1.5.0 (`relate query --read-only --mode jsonl --timings` and scratch copy in `/tmp/`) against `demo/trailgraph-20261211-1333.rl`; unit/integration tests in `src/graph/*.rs`, `tests/api_integration.rs`, `tests/browser_site.rs`, and `web/js/test/poi-keywords.test.js` |
| Interactive Julia notebooks (`notebooks/01_*.jl` – `04_*.jl`) execute cleanly on real repository maps and `/tmp/` RelateDB copy without modifying `demo/trailgraph-20261211-1333.rl` | `GKSwstype=100 julia --project=notebooks notebooks/verify_notebooks.jl` (Pluto DAG topology checks, end-to-end execution, numerical invariants, and SHA-256 immutability check) |
| every figure | `docs/assets/generate_figures.py` re-implements the mathematics it plots |

Run `cargo test --release` and `npm test`; the browser checks need Firefox and are run with `npm run verify:rotated` and friends.
