// npm run build:apk [debug|release]: add the Android platform once, keep the manifest to GPS /
// location + network permissions (Nearby devices, Bluetooth and camera stripped from merged
// libraries), sync web/ and the Capacitor plugins, run Gradle with the current JDK, then fail if
// the merged manifest asks for any permission outside that set.
//
// Toolchain (android/): Gradle 9.8.2, Android Gradle Plugin 9.5.3, Kotlin 2.3.21. Gradle 9
// runs on JDK 21–25, so the toolbox's JDK 25 builds directly; Capacitor modules emit Java 21
// bytecode, and android/build.gradle compiles the Kotlin plugins' `jvmToolchain(21)` request
// with the running JDK instead of requiring a second JDK.
import { execSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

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

if (!existsSync('android')) runCommand('npx cap add android');
ensureManifestPermissions('android/app/src/main/AndroidManifest.xml');
runCommand('npx cap sync android');
runCommand(`./gradlew assemble${buildVariant}`, { cwd: 'android' });
verifyMergedManifestPermissions(buildVariant);
console.log(`APK: android/app/build/outputs/apk/${buildVariant.toLowerCase()}/`);
