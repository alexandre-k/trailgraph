# Build & Release Guide (Web Bundle & Android APK)

## Prerequisites
- **Web build & tests**: Node.js 20+ (`node`, `npm`), executed inside `toolbox-network` if host lacks Node:
  - `toolbox run -c toolbox-network npm install`
- **Android APK compilation**: JDK 17 or JDK 21 + Android SDK (`ANDROID_HOME`).
  - Capacitor 7 (`@capacitor/android ^7.0.0`) generates `android/` configured with Gradle **8.11.1** and Android Gradle Plugin **8.7.2**, which require JDK 17–21.
  - **JDK 25 note**: The current `toolbox-network` container provides OpenJDK 25 (`/usr/lib/jvm/java-25-openjdk`), whose classfile major version `69` is rejected by Gradle 8.11.1 (`Unsupported class file major version 69`). On a machine with JDK 21 active, `./gradlew assembleDebug` / `assembleRelease` completes normally after `npx cap sync android`. Without a system JDK 21, unpack a Temurin 21 tarball anywhere and point `JAVA_HOME` and `PATH` at it for the build, e.g. `JAVA_HOME=/path/to/jdk-21 PATH=/path/to/jdk-21/bin:$PATH ./gradlew assembleDebug lintDebug testDebugUnitTest` (this is how the 2026-12-08 build, lint and unit tests were run).
  - The native `GnssStatus` plugin lives in `android/app/src/main/java/app/trailgraph/`; `android/` is tracked in git, so a fresh clone builds after `npm install && npx cap sync android`.

## 1. Web Validation & Production Bundle (`dist/`)
```bash
toolbox run -c toolbox-network npm run test:all   # Syntax check (8 modules) + 13 JS unit tests
toolbox run -c toolbox-network npm run build      # Generates clean dist/ bundle + dist/build-manifest.json
```

## 2. Capacitor Android Sync & APK Build
```bash
toolbox run -c toolbox-network npm install
toolbox run -c toolbox-network npx cap sync android
# With JDK 21 on PATH / JAVA_HOME:
toolbox run -c toolbox-network npm run build:apk          # -> android/app/build/outputs/apk/debug/app-debug.apk
toolbox run -c toolbox-network npm run build:apk:release  # -> android/app/build/outputs/apk/release/app-release-unsigned.apk
```

## 3. Standalone Offline / Custom Server Configuration
Without an active Rust backend, the bundled `web/sample-graph.json` and client-side affine math remain operational for demo scenarios; set `localStorage.tg_api = 'http://<host>:3000'` to point the Capacitor WebView at a remote TrailGraph server.
