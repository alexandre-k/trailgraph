# Build & Release Guide (Web Bundle & Android APK)

## Prerequisites
- **Web build & tests**: Node.js 20+ (`node`, `npm`), executed inside `toolbox-network` if host lacks Node:
  - `toolbox run -c toolbox-network npm install`
- **Android APK compilation**: JDK 21–25 + Android SDK (`ANDROID_HOME`). The `toolbox-network` container's OpenJDK 25 (`/usr/lib/jvm/java-25-openjdk`) builds both variants directly; no second JDK and no toolchain download is needed.
  - Toolchain in `android/`: Gradle **9.8.2** (wrapper), Android Gradle Plugin **9.5.3**, Kotlin Gradle plugin **2.3.21**, `com.google.gms:google-services` 4.4.2. Capacitor 7 shipped Gradle 8.11.1 + AGP 8.7.2, which cannot run on JDK 25 (`Unsupported class file major version 69`).
  - `android/gradle.properties` sets `android.builtInKotlin=false` and `android.newDsl=false`: Capacitor 7 plugins apply `kotlin-android` themselves and use the classic `android {}` DSL, which AGP 9 otherwise rejects.
  - `@capacitor/filesystem` asks for `kotlin { jvmToolchain(21) }`. A hook in `android/build.gradle` (root `subprojects { afterEvaluate { … } }`, registered before the module's own plugins read the toolchain) points that request at the running JDK and keeps Kotlin output at `jvmTarget` 21, so the APK still contains Java 21 bytecode (class file version 65). Without it the build fails with `Cannot find a Java installation … matching languageVersion=21`.
  - `app/build.gradle` uses `proguard-android-optimize.txt` (AGP 9 removed `proguard-android.txt`).
  - `npm run build:apk` checks the JDK first (`JAVA_HOME`'s `release` file, else `java -version`) and stops with a clear message below Java 21.
  - The native `GnssStatus` plugin lives in `android/app/src/main/java/app/trailgraph/`; `android/` is tracked in git, so a fresh clone builds after `npm install && npx cap sync android`.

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

Cleartext `http://` from the app is limited to local-network hosts (`android/app/src/main/res/xml/network_security_config.xml`). The build adds this machine's private IPv4 addresses automatically and prints the list (`Cleartext http:// allowed to: …`); add other LAN hosts with:
```bash
TRAILGRAPH_LAN_HOSTS=192.168.8.176,nas.lan toolbox run -c toolbox-network npm run build:apk
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```
For the backend's self-signed HTTPS (`https://<lan-ip>:3443`), install `$DATA_DIR/tls/` certificate on the phone (Settings → Security → Install certificate → CA certificate); debug builds trust user CAs.

## 3. Server / VLM Endpoint Configuration (Android app)
Open **Transpose a Map → Server / VLM Endpoint**:
- **TrailGraph Backend URL** (e.g. `http://192.168.8.176:3000`): full scans (CV extraction, RelateDB, the backend's VLM). Stored in `localStorage.tg_api`.
- **Direct llama-server VLM URL** (optional, e.g. `http://192.168.8.176:8080/v1/chat/completions`) and model: used only when no backend answers; the app sends the photo to llama-server itself and draws the POIs and path traces it returns (not saved).
- **Test Connection** checks `GET /health` and `GET /v1/models` and shows `Connected · HTTP 200 · <ms>` or the exact error (cleartext blocked, TLS, timeout, unreachable).

All requests from the app to these endpoints go through native `CapacitorHttp`, so WebView Mixed Content, CORS and Private Network Access rules do not apply. Without any backend, the bundled `web/sample-graph.json` and client-side affine math remain operational for demo scenarios.
