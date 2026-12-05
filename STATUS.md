# STATUS

## Done (current master)

### Graph / Rust
- `src/graph/` modules, Relate 1.2 query API, domain naming
- `GET /api/maps`, `POST /api/scan-map` (JSON + multipart)

### Frontend — v2 UI overhaul
- Design system from Stitch prototypes (dark-slate, cyan/orange/emerald, Inter + JetBrains Mono)
- **Main Map & History**: full-viewport Leaflet (Sat/Map), History sheet, Live GPS, Recenter, Cypher drawer + Copy
- **Transpose a Map**: upload/camera, center-crosshair + 1.8× loupe, sat mini-map pins, GPS smart paste, `POST /api/scan-map`
- ES modules: `main`, `state`, `map-view`, `graph-api`, `calibration-ui`, `map-scanner`, `coord-math`
- Unit tests: `npm test` / `node --test web/js/test/*.test.js`

## Open
- Playwright E2E against live Axum server
- Capacitor APK packaging
- VLM optional endpoint

See `AGENTS.md` for constraints.
