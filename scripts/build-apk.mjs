// npm run build:apk [debug|release]: add Android platform once, grant ACCESS_FINE_LOCATION + CAMERA, sync web/, run gradle.
import { execSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
const mode = process.argv[2] === 'release' ? 'Release' : 'Debug';
const sh = (c, o = {}) => execSync(c, { stdio: 'inherit', ...o });
if (!existsSync('android')) sh('npx cap add android');
const mf = 'android/app/src/main/AndroidManifest.xml';
let x = readFileSync(mf, 'utf8');
const perms = ['android.permission.ACCESS_FINE_LOCATION', 'android.permission.ACCESS_COARSE_LOCATION', 'android.permission.CAMERA', 'android.permission.INTERNET']
  .filter((p) => !x.includes(`"${p}"`)).map((p) => `    <uses-permission android:name="${p}" />\n`).join('');
if (perms) x = x.replace('</manifest>', perms + '</manifest>');
if (!x.includes('android.hardware.camera')) x = x.replace('</manifest>', '    <uses-feature android:name="android.hardware.camera" android:required="false" />\n</manifest>');
writeFileSync(mf, x);
sh('npx cap sync android');
sh(`./gradlew assemble${mode}`, { cwd: 'android' });
console.log(`APK: android/app/build/outputs/apk/${mode.toLowerCase()}/`);
