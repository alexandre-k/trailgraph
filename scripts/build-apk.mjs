// npm run build:apk [debug|release]: add the Android platform once, grant location + camera
// permissions, sync web/ and the Capacitor plugins, then run Gradle with the current JDK.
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

function ensureManifestPermissions(manifestPath) {
  let manifestXml = readFileSync(manifestPath, 'utf8');
  const missingPermissions = [
    'android.permission.ACCESS_FINE_LOCATION',
    'android.permission.ACCESS_COARSE_LOCATION',
    'android.permission.CAMERA',
    'android.permission.INTERNET',
  ]
    .filter((permission) => !manifestXml.includes(`"${permission}"`))
    .map((permission) => `    <uses-permission android:name="${permission}" />\n`)
    .join('');
  if (missingPermissions) manifestXml = manifestXml.replace('</manifest>', missingPermissions + '</manifest>');
  if (!manifestXml.includes('android.hardware.camera')) {
    manifestXml = manifestXml.replace(
      '</manifest>',
      '    <uses-feature android:name="android.hardware.camera" android:required="false" />\n</manifest>',
    );
  }
  writeFileSync(manifestPath, manifestXml);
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
console.log(`APK: android/app/build/outputs/apk/${buildVariant.toLowerCase()}/`);
