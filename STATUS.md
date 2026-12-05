# STATUS

## Done (current master)

### Graph / Rust
- `src/graph/` modules, Relate 1.2 query API, domain naming
- `GET /api/maps`, `POST /api/scan-map` (JSON + multipart)

### Frontend — v2 UI overhaul
- Design system from Stitch prototypes (dark-slate, cyan/orange/emerald, Inter + JetBrains Mono)
- **Main Map & History**: full-viewport Leaflet (Sat/Map), History sheet, Live GPS, Recenter, Cypher drawer + Copy
- **Transpose a Map** (simplified calibration):
  - Upload / camera only for map photo
  - Center-crosshair pin placement on the **Map Photo** (Pin 1 & Pin 2)
  - 1.8× loupe samples the **exact pixel under the crosshair** (object-contain aware)
  - Two unified GPS cards (Pin 1 / Pin 2): text input, Paste, Clear; Pin 1 also has Live GPS
  - **Edit photo** selects that pin and pans the viewer toward its pixel
  - Satellite mini-map pin picker removed (main map remains the post-scan overlay surface)
  - `POST /api/scan-map` with anchors
- ES modules: `main`, `state`, `map-view`, `graph-api`, `calibration-ui`, `map-scanner`, `coord-math`
- Unit tests: `npm test` / `node --test web/js/test/*.test.js`
- **Regression guard**: `npm run check:js` (`scripts/check-js.mjs`) syntax-checks every `web/js/**/*.js` and flags common entity-corruption patterns; prefer `npm run test:all` before push

### Recent fix
- Restored `escapeHtml` in `main.js` after a push path corrupted `&amp;` / `&quot;` escapes into invalid JS (`"""`), which broke the module and disabled all UI controls
- Relate 1.2 rejects list-of-map edge properties: `mid` is now written as a flat `[lat, lon, …]` list (routing/read-back still accept the old shape), so `seed_demo` and scanned graphs insert successfully
- Gyoda Park Rust notebook: screenshot rotation/crop, ten-anchor affine calibration, VLM + `gyoda_reference` fallback, RelateDB read-back, Esri satellite overlay

## Open
- Playwright E2E against live Axum server
- Capacitor APK packaging
- VLM optional endpoint

See `AGENTS.md` for constraints.
