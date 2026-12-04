# Build the Android APK (Capacitor, wraps web/)
1. Needs Node 20+, JDK 21, Android SDK (`ANDROID_HOME`) inside the toolbox/container.
2. `toolbox run -c toolbox-network npm install`
3. Debug: `toolbox run -c toolbox-network npm run build:apk` → `android/app/build/outputs/apk/debug/app-debug.apk`
4. Release (unsigned; sign with apksigner): `toolbox run -c toolbox-network npm run build:apk:release`
5. Without `cargo run` the app uses bundled `web/sample-graph.json` + JS affine math; set `localStorage.tg_api='http://<host>:3000'` to reach a server.
