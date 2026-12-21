# Build & Release Guide (Web Bundle & Android APK)

## Prerequisites
- **Web build & tests**: Node.js 20+ (`node`, `npm`), executed inside `toolbox-network` if host lacks Node:
  - `toolbox run -c toolbox-network npm install`
- **Android APK compilation**: JDK 21–25 + Android SDK (`ANDROID_HOME`). The `toolbox-network` container's OpenJDK 25 (`/usr/lib/jvm/java-25-openjdk`) builds both variants directly; no second JDK and no toolchain download is needed.
  - Toolchain in `android/`: Gradle **9.8.2** (wrapper), Android Gradle Plugin **9.5.3**, Kotlin Gradle plugin **2.3.21**; no Google services plugin and no dependency metadata block (`dependenciesInfo`), so F-Droid accepts the APK. Capacitor 7 shipped Gradle 8.11.1 + AGP 8.7.2, which cannot run on JDK 25 (`Unsupported class file major version 69`).
  - `android/gradle.properties` sets `android.builtInKotlin=false` and `android.newDsl=false`: Capacitor 7 plugins apply `kotlin-android` themselves and use the classic `android {}` DSL, which AGP 9 otherwise rejects.
  - `@capacitor/filesystem` asks for `kotlin { jvmToolchain(21) }`. A hook in `android/build.gradle` (root `subprojects { afterEvaluate { … } }`, registered before the module's own plugins read the toolchain) points that request at the running JDK and keeps Kotlin output at `jvmTarget` 21, so the APK still contains Java 21 bytecode (class file version 65). Without it the build fails with `Cannot find a Java installation … matching languageVersion=21`.
  - `app/build.gradle` uses `proguard-android-optimize.txt` (AGP 9 removed `proguard-android.txt`).
  - `npm run build:apk` checks the JDK first (`JAVA_HOME`'s `release` file, else `java -version`) and stops with a clear message below Java 21.
  - The native `GnssStatus` plugin lives in `android/app/src/main/java/app/trailgraph/`; `android/` is tracked in git, so a fresh clone builds after `npm install && npx cap sync android`.

CI builds the same APK on every push to `master` and attaches it, with the PDF guide `trailgraph-guide.pdf`, to the GitHub Release of each `v*` tag (`.github/workflows/deploy.yml`, see `DEPLOY.md`).

## 1. Web Validation & Production Bundle (`dist/`)
```bash
toolbox run -c toolbox-network npm run test:all   # Syntax check (31 modules) + 97 JS unit tests
toolbox run -c toolbox-network npm run build      # Generates clean dist/ bundle + dist/build-manifest.json
```

## 2. Capacitor Android Sync & APK Build
```bash
toolbox run -c toolbox-network npm install
toolbox run -c toolbox-network npx cap sync android
# JDK 21–25 on PATH / JAVA_HOME (the toolbox's JDK 25 works):
toolbox run -c toolbox-network npm run build:apk          # -> android/app/build/outputs/apk/debug/app-debug.apk
toolbox run -c toolbox-network npm run build:apk:release  # -> android/app/build/outputs/apk/release/app-release-unsigned.apk
```

Cleartext `http://` from the app is limited to local-network hosts (`android/app/src/main/res/xml/network_security_config.xml`). The build adds this machine's private IPv4 addresses and the hosts of `TRAILGRAPH_VLM_URL` / `TRAILGRAPH_BACKEND_URL` automatically and prints the list (`Cleartext http:// allowed to: …`); add other LAN hosts with:
```bash
TRAILGRAPH_LAN_HOSTS=192.168.8.176,nas.lan toolbox run -c toolbox-network npm run build:apk
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```
For the backend's self-signed HTTPS (`https://<lan-ip>:3443`), install `$DATA_DIR/tls/` certificate on the phone (Settings → Security → Install certificate → CA certificate); debug builds trust user CAs.

## 3. Endpoint Configuration (build-time environment variables)
There is no settings screen: external URLs are baked in when the web bundle or APK is built (`scripts/endpoint-env.mjs` writes `js/build-endpoints.js` into `dist/` or the APK's assets; defaults in `web/js/build-endpoints.js`).

| Variable | Default | Used by |
|---|---|---|
| `TRAILGRAPH_VLM_URL` | `http://192.168.8.176:9931/v1/chat/completions` (a LAN llama-server; set your own) | Android app: the llama-server its embedded TrailGraph server calls (server root, `/v1` or full chat URL accepted) |
| `TRAILGRAPH_VLM_MODEL` | `gemma-3-12b-it-Q4_K_M` | Model name sent with those requests |
| `TRAILGRAPH_BACKEND_URL` | empty: same origin in a browser, the server embedded in the app | An external TrailGraph server for the app instead of the embedded one |
| `TRAILGRAPH_ANDROID_ABIS` | `arm64-v8a` | ABIs the embedded server is compiled for (`arm64-v8a`, `x86_64`) |

```bash
TRAILGRAPH_VLM_URL=http://192.168.1.20:8080 toolbox run -c toolbox-network npm run build:apk
```
The build prints `Endpoints: backend … · VLM …` and allows cleartext `http://` to the hosts of these URLs automatically. In the browser served by the backend nothing needs to be set: the page talks to its own origin, and the backend uses its own `VLM_URL`.

The app contains the TrailGraph server itself: the build cross-compiles it with the Android NDK (newest under `$ANDROID_HOME/ndk`, or `ANDROID_NDK_HOME`; Rust target `rustup target add aarch64-linux-android`), and the app starts it on `127.0.0.1:39731` with its RelateDB in the app's private storage. History, map names, the Cypher drawer, Refresh VLM, Create POI and Export / Import therefore work with no computer involved; only POI reading needs the llama-server. The first build compiles the server (~10 min), later ones reuse `target/android/`. Server log: `adb logcat -s TrailGraphServer`.

All requests from the app to these endpoints go through native `CapacitorHttp`, so WebView Mixed Content, CORS and Private Network Access rules do not apply. Without any backend, on-device (standalone) scans and client-side affine math remain operational.

## 4. F-Droid build

F-Droid builds the release APK from source on its own server with the recipe in `fdroid/app.trailgraph.yml` (steps for submitting it and the open points: `fdroid/README.md`). Its build runs `npm run build:apk:fdroid`, which is `build:apk release --prepare-only`: everything up to Gradle (Capacitor sync, the embedded server, the endpoints module and `android/app/build/generated/trailgraph/cleartextHosts.txt`), after which F-Droid runs `assembleRelease` itself with `-PtrailgraphLanHostsAutodetect=false`, so the build machine's LAN addresses stay out of the APK. To reproduce it locally:
```bash
npm ci --ignore-scripts && npx cap sync android
TRAILGRAPH_VLM_URL=http://127.0.0.1:8080 TRAILGRAPH_LAN_HOSTS_AUTODETECT=false npm run build:apk:fdroid
(cd android && ./gradlew assembleRelease -PtrailgraphLanHostsAutodetect=false)
# -> android/app/build/outputs/apk/release/app-release-unsigned.apk
```
The embedded server is built with one codegen unit, remapped source paths, no linker build id and no `.comment` section, so builds from different machines and directories can match byte for byte. `.github/workflows/fdroid.yml` runs this build on pull requests and checks the result.

The page loads nothing from a CDN: Leaflet, leaflet-rotate and the fonts live in `web/vendor/` (`npm run vendor:web`), and the Tailwind utilities in `web/css/tailwind.css` (`npm run build:css`). After changing a class name in `web/index.html` or `web/js/`, run `npm run build:css` and commit the CSS.
