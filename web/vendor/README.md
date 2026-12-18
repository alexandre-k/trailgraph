# web/vendor — third-party files served with the page

The web version and the Android app load every library and font from here, never from a CDN, so
the APK ships every file it runs (an F-Droid requirement) and the page makes no request to
unpkg.com or Google Fonts. `scripts/vendor-web.mjs` copies these files from the pinned
`devDependencies` in `package.json`; `npm run vendor:web -- --check` fails when they drift.

| Path | Package | Licence |
|---|---|---|
| `leaflet/` | `leaflet` 1.9.4 (`dist/`) | BSD-2-Clause (`leaflet/LICENSE`) |
| `leaflet-rotate/` | `leaflet-rotate` 0.2.8 (`dist/leaflet-rotate-src.js`) | GPL-3.0 (`leaflet-rotate/LICENSE`; the npm package ships no licence file, so this copy of the GPL-3.0 text is kept in git) |
| `fonts/inter/` | `@fontsource/inter` 5.3.2, weights 400–700, WOFF2 | OFL-1.1 (`fonts/inter/LICENSE`) |
| `fonts/jetbrains-mono/` | `@fontsource/jetbrains-mono` 5.3.1, weights 400–600, WOFF2 | OFL-1.1 (`fonts/jetbrains-mono/LICENSE`) |
| `fonts/material-symbols/` | `material-symbols` 0.51.0, Outlined variable font | Apache-2.0 (`fonts/material-symbols/LICENSE`) |
| `fonts/fonts.css` | generated from the three font packages' stylesheets | — |

`web/css/tailwind.css` is generated too (`npm run build:css`, configuration in
`tailwind.config.js`); it replaces the Tailwind Play CDN script.

To update a library: change its version in `package.json`, run `npm install`, then
`npm run vendor:web` and `npm run build:css`, and commit the result with this table updated.
