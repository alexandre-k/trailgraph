// npm run build:apk [debug|release] [--prepare-only]: add the Android platform once, keep the
// manifest to GPS / location + network permissions (Nearby devices, Bluetooth and camera stripped
// from merged libraries), sync web/ and the Capacitor plugins, run Gradle with the current JDK,
// then fail if the merged manifest asks for any permission outside that set or lost the network
// security config (cleartext http:// only to LAN hosts, see android/app/src/main/res/xml/
// network_security_config.xml; Gradle adds this machine's LAN IPv4 addresses and
// TRAILGRAPH_LAN_HOSTS to it, e.g. `TRAILGRAPH_LAN_HOSTS=192.168.8.176 npm run build:apk`).
//
// External endpoints are baked in from the environment (scripts/endpoint-env.mjs): the synced
// assets get a generated js/build-endpoints.js, and the http:// hosts of the URLs are added to
// TRAILGRAPH_LAN_HOSTS so cleartext to them is allowed, e.g.
// `TRAILGRAPH_VLM_URL=http://192.168.1.20:8080 npm run build:apk` (the app then needs no backend).
//
// Embedded server: unless the build names an external TRAILGRAPH_BACKEND_URL, the TrailGraph
// server itself (src/main.rs, features `server` without `https`) is cross-compiled with the
// Android NDK for TRAILGRAPH_ANDROID_ABIS (default arm64-v8a; e.g. `arm64-v8a,x86_64` for the
// emulator), stripped, and packaged as lib/<abi>/libtrailgraph_server.so with
// assets/trailgraph_embedded_server.json (port, VLM URL and model). MainActivity starts it on
// 127.0.0.1 (EmbeddedServer.java), so History, automatic names, RelateDB Cypher queries and
// every other server feature run inside the app. The NDK comes from ANDROID_NDK_HOME, else the
// newest one under $ANDROID_HOME/ndk; Rust needs `rustup target add aarch64-linux-android`.
//
// --prepare-only (`npm run build:apk:fdroid`) does everything up to Gradle and stops there: the
// F-Droid build server runs Gradle itself (fdroid/app.trailgraph.yml). The http:// hosts of the
// endpoints then reach Gradle through android/app/build/generated/trailgraph/cleartextHosts.txt,
// which this script writes in both modes.
//
// The embedded server is built the same way on every machine, so an upstream APK and F-Droid's
// rebuild can match byte for byte: one codegen unit, the checkout and CARGO_HOME paths remapped,
// no linker build id, and the .comment section (toolchain version strings) stripped.
//
// Toolchain (android/): Gradle 9.8.2, Android Gradle Plugin 9.5.3, Kotlin 2.3.21. Gradle 9
// runs on JDK 21–25, so the toolbox's JDK 25 builds directly; Capacitor modules emit Java 21
// bytecode, and android/build.gradle compiles the Kotlin plugins' `jvmToolchain(21)` request
// with the running JDK instead of requiring a second JDK.
import { execSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { EMBEDDED_BACKEND_PORT } from '../web/js/endpoint-config.js';
import {
  BUILD_ENDPOINTS_MODULE_PATH,
  describeBuildEndpoints,
  listCleartextHosts,
  renderBuildEndpointsModule,
  resolveBuildEndpoints,
} from './endpoint-env.mjs';

const MINIMUM_JAVA_MAJOR = 21;
const buildVariant = process.argv[2] === 'release' ? 'Release' : 'Debug';
const isPrepareOnly = process.argv.includes('--prepare-only');
const runCommand = (command, options = {}) => execSync(command, { stdio: 'inherit', ...options });

/** Major version of the JDK Gradle will use (JAVA_HOME, else `java` on PATH), or null. */
function detectJavaMajorVersion() {
  const javaHome = process.env.JAVA_HOME;
  if (javaHome && existsSync(join(javaHome, 'release'))) {
    const releaseMatch = /JAVA_VERSION="(\d+)/.exec(readFileSync(join(javaHome, 'release'), 'utf8'));
    if (releaseMatch) return Number(releaseMatch[1]);
  }
  try {
    const versionText = execSync('java -version 2>&1', { encoding: 'utf8' });
    const versionMatch = /version "(\d+)/.exec(versionText);
    return versionMatch ? Number(versionMatch[1]) : null;
  } catch {
    return null;
  }
}

const REQUIRED_PERMISSIONS = [
  'android.permission.INTERNET',
  'android.permission.ACCESS_FINE_LOCATION',
  'android.permission.ACCESS_COARSE_LOCATION',
];
// Removed from the merged manifest with tools:node="remove" (see ARCHITECTURE.md → Android →
// Permission model): sharing uses ACTION_SEND and GNSS uses LocationManager, neither needs them.
const FORBIDDEN_PERMISSIONS = [
  'android.permission.NEARBY_WIFI_DEVICES',
  'android.permission.BLUETOOTH',
  'android.permission.BLUETOOTH_ADMIN',
  'android.permission.BLUETOOTH_SCAN',
  'android.permission.BLUETOOTH_CONNECT',
  'android.permission.BLUETOOTH_ADVERTISE',
  'android.permission.CAMERA',
];
const TOOLS_NAMESPACE = 'xmlns:tools="http://schemas.android.com/tools"';
const GPS_FEATURE = '<uses-feature android:name="android.hardware.location.gps" android:required="false" />';
const NETWORK_SECURITY_ATTRIBUTE = 'android:networkSecurityConfig="@xml/network_security_config"';
// Android 11+ package visibility: without this query Capacitor's file chooser cannot resolve a
// camera app for capture="environment" and opens the gallery picker instead.
const IMAGE_CAPTURE_QUERY_ACTION = 'android.media.action.IMAGE_CAPTURE';
const IMAGE_CAPTURE_QUERIES =
  '<queries>\n        <intent>\n            <action android:name="' +
  IMAGE_CAPTURE_QUERY_ACTION +
  '" />\n        </intent>\n    </queries>\n\n    ';
const NETWORK_SECURITY_CONFIG_PATH = 'android/app/src/main/res/xml/network_security_config.xml';
const SYNCED_WEB_ASSETS_DIR = 'android/app/src/main/assets/public';
const GENERATED_NETWORK_SECURITY_CONFIG_PATH =
  'android/app/build/generated/trailgraph/lanNetworkSecurity/res/xml/network_security_config.xml';

function ensureManifestPermissions(manifestPath) {
  let manifestXml = readFileSync(manifestPath, 'utf8');
  if (!manifestXml.includes(TOOLS_NAMESPACE)) {
    manifestXml = manifestXml.replace(/<manifest\b/, `<manifest ${TOOLS_NAMESPACE}`);
  }
  for (const permission of FORBIDDEN_PERMISSIONS) {
    // Drop a plain declaration (e.g. CAMERA from older builds); the remove marker stays.
    const plainDeclaration = new RegExp(`\\s*<uses-permission android:name="${permission.replace(/\./g, '\\.')}"\\s*/>`, 'g');
    manifestXml = manifestXml.replace(plainDeclaration, '');
  }
  manifestXml = manifestXml.replace(/\s*<uses-feature android:name="android\.hardware\.camera"[^>]*\/>/g, '');
  const additions = [
    ...REQUIRED_PERMISSIONS.filter((permission) => !manifestXml.includes(`"${permission}"`)).map(
      (permission) => `<uses-permission android:name="${permission}" />`,
    ),
    ...(manifestXml.includes('android.hardware.location.gps') ? [] : [GPS_FEATURE]),
    ...FORBIDDEN_PERMISSIONS.filter((permission) => !manifestXml.includes(`"${permission}" tools:node="remove"`)).map(
      (permission) =>
        `<uses-permission android:name="${permission}" tools:node="remove"` +
        // Lint reads a camera removal marker as a camera request without a <uses-feature>.
        (permission === 'android.permission.CAMERA' ? ' tools:ignore="PermissionImpliesUnsupportedChromeOsHardware"' : '') +
        ' />',
    ),
  ];
  if (additions.length) {
    manifestXml = manifestXml.replace('</manifest>', additions.map((line) => `    ${line}\n`).join('') + '</manifest>');
  }
  if (!manifestXml.includes(IMAGE_CAPTURE_QUERY_ACTION)) {
    manifestXml = manifestXml.replace(/<application\b/, `${IMAGE_CAPTURE_QUERIES}<application`);
  }
  if (!manifestXml.includes(NETWORK_SECURITY_ATTRIBUTE)) {
    manifestXml = manifestXml
      .replace(/\s*android:usesCleartextTraffic="[^"]*"/, '')
      .replace(/<application\b/, `<application\n        ${NETWORK_SECURITY_ATTRIBUTE}`);
  }
  writeFileSync(manifestPath, manifestXml);
}

/** Fail the build when Gradle's merged manifest requests any Nearby devices / Bluetooth / camera permission. */
function verifyMergedManifestPermissions(variantName) {
  const mergedManifestPath = join(
    'android/app/build/intermediates/merged_manifests',
    variantName.toLowerCase(),
    `process${variantName}Manifest`,
    'AndroidManifest.xml',
  );
  if (!existsSync(mergedManifestPath)) {
    console.warn(`Merged manifest not found at ${mergedManifestPath}; permission check skipped.`);
    return;
  }
  const mergedXml = readFileSync(mergedManifestPath, 'utf8');
  const leakedPermissions = FORBIDDEN_PERMISSIONS.filter((permission) =>
    new RegExp(`<uses-permission[^>]*android:name="${permission.replace(/\./g, '\\.')}"`).test(mergedXml),
  );
  if (leakedPermissions.length) {
    console.error(`Merged manifest requests forbidden permissions: ${leakedPermissions.join(', ')}`);
    process.exit(1);
  }
  const requestedPermissions = [...mergedXml.matchAll(/<uses-permission[^>]*android:name="([^"]+)"/g)].map(
    (match) => match[1],
  );
  console.log(`Merged manifest permissions: ${requestedPermissions.join(', ')}`);
  if (!mergedXml.includes(NETWORK_SECURITY_ATTRIBUTE)) {
    console.error('Merged manifest lost android:networkSecurityConfig; LAN cleartext would be blocked.');
    process.exit(1);
  }
  if (!mergedXml.includes(IMAGE_CAPTURE_QUERY_ACTION)) {
    console.error('Merged manifest lost the IMAGE_CAPTURE <queries> entry; Take a Picture would open the gallery.');
    process.exit(1);
  }
  if (existsSync(GENERATED_NETWORK_SECURITY_CONFIG_PATH)) {
    const cleartextHosts = [
      ...readFileSync(GENERATED_NETWORK_SECURITY_CONFIG_PATH, 'utf8').matchAll(/<domain includeSubdomains="(true|false)">([^<]+)<\/domain>/g),
    ].map((match) => (match[1] === 'true' ? `*.${match[2]}` : match[2]));
    console.log(`Cleartext http:// allowed to: ${cleartextHosts.join(', ')} (other hosts: HTTPS only)`);
  }
}

const EMBEDDED_SERVER_DIR = 'android/app/build/generated/trailgraph/embeddedServer';
// Read by generateLanNetworkSecurityConfig in android/app/build.gradle.
const CLEARTEXT_HOSTS_FILE_PATH = 'android/app/build/generated/trailgraph/cleartextHosts.txt';
const EMBEDDED_SERVER_CONFIG_NAME = 'trailgraph_embedded_server.json';
const EMBEDDED_SERVER_LIBRARY_NAME = 'libtrailgraph_server.so';
// Android ABI → Rust target. API level = the app's minSdkVersion (android/variables.gradle).
const RUST_TARGETS_BY_ABI = { 'arm64-v8a': 'aarch64-linux-android', 'x86_64': 'x86_64-linux-android' };
const NDK_API_LEVEL = 23;

/** NDK LLVM `bin/` directory: ANDROID_NDK_HOME, else the newest NDK under the Android SDK. */
function findNdkToolchainBin() {
  let ndkHome = process.env.ANDROID_NDK_HOME;
  if (!ndkHome) {
    const sdkHome = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || join(homedir(), 'Android/Sdk');
    const ndkRoot = join(sdkHome, 'ndk');
    const versions = existsSync(ndkRoot)
      ? readdirSync(ndkRoot).sort((left, right) => left.localeCompare(right, undefined, { numeric: true }))
      : [];
    if (!versions.length) throw new Error(`no Android NDK under ${ndkRoot}; install one (sdkmanager "ndk;28.2.13676358") or set ANDROID_NDK_HOME`);
    ndkHome = join(ndkRoot, versions[versions.length - 1]);
  }
  const toolchainBin = join(ndkHome, 'toolchains/llvm/prebuilt/linux-x86_64/bin');
  if (!existsSync(toolchainBin)) throw new Error(`NDK toolchain not found at ${toolchainBin}`);
  return toolchainBin;
}

/**
 * Cross-compile the TrailGraph server for each ABI and stage it with its config for Gradle
 * (android/app/build.gradle adds EMBEDDED_SERVER_DIR to the jniLibs and assets source sets).
 */
function stageEmbeddedServer({ backendUrl, vlmUrl, vlmModel }) {
  rmSync(EMBEDDED_SERVER_DIR, { recursive: true, force: true });
  const assetsDir = join(EMBEDDED_SERVER_DIR, 'assets');
  mkdirSync(assetsDir, { recursive: true });
  const isEnabled = !backendUrl;
  writeFileSync(
    join(assetsDir, EMBEDDED_SERVER_CONFIG_NAME),
    JSON.stringify({ enabled: isEnabled, port: EMBEDDED_BACKEND_PORT, vlmUrl, vlmModel }, null, 2) + '\n',
  );
  if (!isEnabled) {
    console.log(`Embedded server: off (the app uses ${backendUrl})`);
    return;
  }
  const abis = (process.env.TRAILGRAPH_ANDROID_ABIS || 'arm64-v8a').split(/[\s,]+/).filter(Boolean);
  const toolchainBin = findNdkToolchainBin();
  // Reproducible output: build paths and the linker build id would otherwise differ per machine.
  const checkoutDir = process.cwd();
  const cargoHome = process.env.CARGO_HOME || join(homedir(), '.cargo');
  const reproducibleRustFlags = [
    `--remap-path-prefix=${checkoutDir}=/trailgraph`,
    `--remap-path-prefix=${cargoHome}=/cargo`,
    '-C link-arg=-Wl,--build-id=none',
  ].join(' ');
  for (const abi of abis) {
    const rustTarget = RUST_TARGETS_BY_ABI[abi];
    if (!rustTarget) throw new Error(`TRAILGRAPH_ANDROID_ABIS: unsupported ABI ${abi} (use ${Object.keys(RUST_TARGETS_BY_ABI).join(', ')})`);
    const clang = join(toolchainBin, `${rustTarget}${NDK_API_LEVEL}-clang`);
    const targetVariable = rustTarget.toUpperCase().replace(/-/g, '_');
    const ccSuffix = rustTarget.replace(/-/g, '_');
    console.log(`Embedded server: cargo build for ${rustTarget} (${abi})`);
    runCommand(`cargo build --release --target ${rustTarget} --no-default-features --features server --bin trailgraph`, {
      env: {
        ...process.env,
        CARGO_TARGET_DIR: 'target/android',
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '1',
        [`CARGO_TARGET_${targetVariable}_LINKER`]: clang,
        [`CARGO_TARGET_${targetVariable}_RUSTFLAGS`]: reproducibleRustFlags,
        [`CC_${ccSuffix}`]: clang,
        [`AR_${ccSuffix}`]: join(toolchainBin, 'llvm-ar'),
      },
    });
    const abiDir = join(EMBEDDED_SERVER_DIR, 'jniLibs', abi);
    mkdirSync(abiDir, { recursive: true });
    const libraryPath = join(abiDir, EMBEDDED_SERVER_LIBRARY_NAME);
    copyFileSync(join('target/android', rustTarget, 'release/trailgraph'), libraryPath);
    runCommand(`"${join(toolchainBin, 'llvm-strip')}" --strip-all --remove-section=.comment "${libraryPath}"`);
  }
  console.log(`Embedded server: ${abis.join(', ')} on 127.0.0.1:${EMBEDDED_BACKEND_PORT}, VLM ${vlmUrl || 'server default'}`);
}

const javaMajorVersion = detectJavaMajorVersion();
if (javaMajorVersion == null || javaMajorVersion < MINIMUM_JAVA_MAJOR) {
  console.error(
    `Android builds need JDK ${MINIMUM_JAVA_MAJOR} or newer (found ${javaMajorVersion ?? 'none'}); ` +
      'set JAVA_HOME to a JDK 21–25.',
  );
  process.exit(1);
}
console.log(`Java ${javaMajorVersion}: ${process.env.JAVA_HOME || 'java on PATH'}`);

let buildEndpoints;
try {
  buildEndpoints = resolveBuildEndpoints();
} catch (endpointError) {
  console.error(endpointError.message);
  process.exit(1);
}
console.log(describeBuildEndpoints(buildEndpoints));
const lanHosts = [
  ...new Set([
    ...(process.env.TRAILGRAPH_LAN_HOSTS || '').split(/[\s,]+/).filter(Boolean),
    ...listCleartextHosts(buildEndpoints),
  ]),
];

if (!existsSync('android')) runCommand('npx cap add android');
if (!existsSync(NETWORK_SECURITY_CONFIG_PATH)) {
  console.error(`${NETWORK_SECURITY_CONFIG_PATH} is missing; restore it from git (the manifest references it).`);
  process.exit(1);
}
ensureManifestPermissions('android/app/src/main/AndroidManifest.xml');
runCommand('npx cap sync android');
try {
  stageEmbeddedServer(buildEndpoints);
} catch (embeddedServerError) {
  console.error(`Embedded server: ${embeddedServerError.message}`);
  process.exit(1);
}
writeFileSync(join(SYNCED_WEB_ASSETS_DIR, BUILD_ENDPOINTS_MODULE_PATH), renderBuildEndpointsModule(buildEndpoints));
writeFileSync(CLEARTEXT_HOSTS_FILE_PATH, lanHosts.map((hostName) => hostName + '\n').join(''));
if (isPrepareOnly) {
  console.log(`Prepared for Gradle (--prepare-only): run assemble${buildVariant} in android/ to build the APK.`);
  process.exit(0);
}
runCommand(`./gradlew assemble${buildVariant}`, {
  cwd: 'android',
  env: { ...process.env, TRAILGRAPH_LAN_HOSTS: lanHosts.join(',') },
});
verifyMergedManifestPermissions(buildVariant);
console.log(`APK: android/app/build/outputs/apk/${buildVariant.toLowerCase()}/`);
