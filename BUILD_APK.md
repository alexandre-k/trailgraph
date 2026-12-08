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

## 3. Standalone Offline / Custom Server Configuration
Without an active Rust backend, the bundled `web/sample-graph.json` and client-side affine math remain operational for demo scenarios; set `localStorage.tg_api = 'http://<host>:3000'` to point the Capacitor WebView at a remote TrailGraph server.
