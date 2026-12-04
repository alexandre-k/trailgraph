# STATUS (handoff)

## [x] Completed & Verified
- [x] Files written: src/graph.rs, src/main.rs, web/index.html, web/app.js, web/samples/{park,trail}-map.svg, README.md, ARCHITECTURE.md
- [x] relate crate resolves & fetches (v1.2.0; 1.5.0 needs rustc 1.99, installed 1.96.1)
- [x] `toolbox run -c toolbox-network cargo check --message-format=short`: PASS, 0 errors/warnings (needed `cargo update relate-model relate-parser --precise 1.2.0`; crates.io resolved them to 1.5.0, which broke relate-core 1.2.0)
- [x] Route Cypher (ROUTE_CYPHER) verified via `relate` CLI v1.5.0 on a toy graph (returns nodes/edges/types/total_m/snap_m)

## [x] Round 2 (GPS override, 現在地, dual deploy)
- [x] `toolbox run -c toolbox-network cargo check --message-format=short`: PASS after src edits
- [x] `cargo run` + curl: /api/route OK; /api/scan-map (fallback engine): no pin2 -> needs_pin2 + you_are_here_px (credit refunded); scale_m_per_px + goal=exit -> graph written; full 2-anchor -> OK
- [x] web/sample-graph.json generated from live /api/route; JS parseGps + client affine/route unit-checked in node (not browser)
- [ ] UNTESTED: browser UI (GPS paste, split calibration, Quick Subway buttons, offline fallback via `npx serve web/`), real Qwen3-VL yha output, APK build (Capacitor 7 needs Node 20+, JDK 21, Android SDK; see BUILD_APK.md)
- Pin 1 px in on-site mode comes from 現在地 auto-pin or first photo tap (GPS locks only Pin 1's coordinate)

## [x] Round 3 (SmolVLM2 + photo overlay)
- [x] src/main.rs: VLM model smolvlm2-500m-instruct (env VLM_MODEL, VLM_ENDPOINT), 60s timeout, `[VLM error]` logged before fallback, concise prompt {landmarks[{name,type,px}],you_are_here_px}; edges generated in Rust (nearest-connected spanning tree)
- [x] web: photo downscaled to max 800px wide (JPEG 0.82); calibrated photo placed via L.imageOverlay.rotated (CDN plugin; falls back to axis-aligned imageOverlay); [Photo]|[Satellite]|[Map] switcher + opacity slider
- [x] `toolbox run -c toolbox-network cargo check --message-format=short`: PASS (needed to run outside the agent sandbox)
- [ ] UNTESTED: live smolvlm2 output, browser UI of overlay/switcher (app.js not syntax-checked: no node installed)

## [ ] NOT yet verified
- [ ] relate 1.2.0 crate API (Database::open/connect/begin/commit/query_with_params/checkpoint) assumed from crate source; seed Cypher untested on 1.2.0

## [ ] Remaining / Stubbed
- [ ] Real Stripe webhook (/api/billing/topup is a free stub)
- [ ] Live llama-server test (only fallback path designed; untested)
- [ ] api_key is accepted, not validated
- [ ] UI needs internet (unpkg Leaflet, Esri/OpenTopo tiles)

## Next Command
`toolbox run -c toolbox-network cargo run` (then curl localhost:3000/api/route?scenario=park)
