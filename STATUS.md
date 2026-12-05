# STATUS (handoff)

## Topology upgrade (2026-12-04 → 2026-12-05)

### Done
- [x] **VLM full network extraction** (`src/main.rs`): landmarks + junctions + multi-vertex paths (kind/color/difficulty/points); compact schema; `max_tokens: 8192`
- [x] **Truncation-aware JSON repair**: rewind to last complete element, close brackets; keep partial graphs instead of discarding the scan
- [x] **No silent park fallback** on real photos — `422` + Retry message; park/trail samples only use demo fallback
- [x] **Union-Find** bridges disconnected components; orphan POIs snap to nearest network node
- [x] **Graph storage** (`src/graph.rs`): hidden junction nodes; bidirectional `PATH_TO`; polyline arc-length distances; GPS snaps to nearest networked node
- [x] **Route API**: optional `from=` / `to=`; always returns `all_nodes` + `network` even when path search fails; path hops `*1..10`; DB work on `spawn_blocking`
- [x] **Frontend** (`web/app.js`): 1024px JPEG scan; network base layer; Start/Destination selectors; paste-anything GPS; scan progress ticker; longer API timeouts; always hit live `/api/route` after scan
- [x] **Docs**: `ARCHITECTURE.md` refreshed; `AGENTS.md` added (no stubs / atomic complete changes)

### Verified
- VLM returns complete topology (e.g. 14 landmarks, 13 junctions, 28 paths) and insert succeeds
- `GET /api/route?scenario=scan&lat=...&lon=...` returns Japanese POIs, full `network`, and a real path (e.g. You → 行田公園 → イオンモール)

### Known UI pitfall
If the chip shows repeated `OFFLINE` while curl returns good JSON:
1. Clear `localStorage.tg_api`
2. Use one origin only (`http://127.0.0.1:3000`)
3. Hard-refresh, click **Scan** tab (no need to re-run VLM if insert already succeeded)

### Next (optional)
- Streamlined map-first UI (slim Start/Destination bar, calibration drawer) — not shipped yet
- Server-side POI snap onto nearest edge geometry for tighter road following
- Prefer denser intermediate polyline points when the model has token headroom
