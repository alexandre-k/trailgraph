// npm run build:apk [debug|release]: add the Android platform once, keep the manifest to GPS /
// location + network permissions (Nearby devices, Bluetooth and camera stripped from merged
// libraries), sync web/ and the Capacitor plugins, run Gradle with the current JDK, then fail if
// the merged manifest asks for any permission outside that set or lost the network security
// config (cleartext http:// only to LAN hosts, see android/app/src/main/res/xml/
// network_security_config.xml; Gradle adds this machine's LAN IPv4 addresses and
// TRAILGRAPH_LAN_HOSTS to it, e.g. `TRAILGRAPH_LAN_HOSTS=192.168.8.176 npm run build:apk`).
//
// External endpoints are baked in from the environment (scripts/endpoint-env.mjs): the synced
// assets get a generated js/build-endpoints.js, and the http:// hosts of the URLs are added to
// TRAILGRAPH_LAN_HOSTS so cleartext to them is allowed, e.g.
// `TRAILGRAPH_VLM_URL=http://192.168.1.20:8080 npm run build:apk` (the app then needs no backend).
//
// Toolchain (android/): Gradle 9.8.2, Android Gradle Plugin 9.5.3, Kotlin 2.3.21. Gradle 9
// runs on JDK 21–25, so the toolbox's JDK 25 builds directly; Capacitor modules emit Java 21
// bytecode, and android/build.gradle compiles the Kotlin plugins' `jvmToolchain(21)` request
// with the running JDK instead of requiring a second JDK.
import { execSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  BUILD_ENDPOINTS_MODULE_PATH,
  describeBuildEndpoints,
  listCleartextHosts,
  renderBuildEndpointsModule,
  resolveBuildEndpoints,
} from './endpoint-env.mjs';

const MINIMUM_JAVA_MAJOR = 21;
const buildVariant = process.argv[2] === 'release' ? 'Release' : 'Debug';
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
  if (existsSync(GENERATED_NETWORK_SECURITY_CONFIG_PATH)) {
    const cleartextHosts = [
      ...readFileSync(GENERATED_NETWORK_SECURITY_CONFIG_PATH, 'utf8').matchAll(/<domain includeSubdomains="(true|false)">([^<]+)<\/domain>/g),
    ].map((match) => (match[1] === 'true' ? `*.${match[2]}` : match[2]));
    console.log(`Cleartext http:// allowed to: ${cleartextHosts.join(', ')} (other hosts: HTTPS only)`);
  }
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
writeFileSync(join(SYNCED_WEB_ASSETS_DIR, BUILD_ENDPOINTS_MODULE_PATH), renderBuildEndpointsModule(buildEndpoints));
runCommand(`./gradlew assemble${buildVariant}`, {
  cwd: 'android',
  env: { ...process.env, TRAILGRAPH_LAN_HOSTS: lanHosts.join(',') },
});
verifyMergedManifestPermissions(buildVariant);
console.log(`APK: android/app/build/outputs/apk/${buildVariant.toLowerCase()}/`);
