# Publishing TrailGraph on F-Droid

F-Droid builds every app from source on its own server, from a recipe kept in the
[fdroiddata](https://gitlab.com/fdroid/fdroiddata) repository. This folder holds the draft recipe,
`app.trailgraph.yml`; the store texts and pictures are in `fastlane/metadata/android/en-US/`, where
F-Droid reads them from this repository.

Rules this follows: the [Inclusion Policy](https://f-droid.org/en/docs/Inclusion_Policy/), the
[Anti-Features](https://f-droid.org/en/docs/Anti-Features/) list, the
[Build Metadata Reference](https://f-droid.org/en/docs/Build_Metadata_Reference/) and
[Reproducible Builds](https://f-droid.org/en/docs/Reproducible_Builds/).

## What the app already does for F-Droid

- **Free software only.** The app's own code is MIT. Every Rust crate in `Cargo.lock` and every npm
  package the app ships is under a free licence (checked crate by crate against crates.io in
  December 2026). There is no Google Play Services, Firebase, Crashlytics, analytics or advertising
  code; the Google services Gradle plugin that the Capacitor template added is removed, and
  `.github/workflows/fdroid.yml` fails a pull request whose APK contains such classes.
- **Nothing downloaded at run time.** Leaflet, leaflet-rotate, the fonts and the Tailwind styles
  ship inside the APK (`web/vendor/`, `web/css/tailwind.css`) instead of loading from unpkg,
  cdn.tailwindcss.com and Google Fonts.
- **No dependency metadata block.** `dependenciesInfo` in `android/app/build.gradle` keeps the
  block that Android Gradle Plugin encrypts for Google Play out of the APK; F-Droid rejects APKs
  that carry it.
- **Built from source.** The embedded TrailGraph server is compiled from `src/` with a pinned Rust
  toolchain (1.100.1) and NDK (r28c); `npm run build:apk:fdroid` prepares everything and F-Droid
  runs Gradle itself.
- **Reproducible.** The build no longer depends on the machine it runs on: LAN-address detection is
  off (`-PtrailgraphLanHostsAutodetect=false`), and the server binary is built with remapped paths,
  one codegen unit, no build id and no `.comment` section. That makes it possible for F-Droid to
  publish an APK signed with your key (see "Signing" below).
- **Versions.** `versionName` 0.3.2 and `versionCode` 302 in `android/app/build.gradle`, matching
  `package.json` and `Cargo.toml`. The rule is versionCode = major × 10000 + minor × 100 + patch.

## Anti-features

- **NonFreeNet**: the satellite base map comes from Esri World Imagery, a proprietary tile service,
  and the app has no other base map. Offering an OpenStreetMap-based layer (and making it the
  default) would remove this label.
- Not declared, and worth a sentence in the merge request if a reviewer asks:
  - The vision-language model is reached through an OpenAI-compatible endpoint that the user runs
    themselves (llama.cpp's llama-server is free software), so it is neither proprietary nor tied to
    one service. The F-Droid build points it at `http://127.0.0.1:8080`, llama-server's default
    port, for example llama.cpp in Termux on the same phone. The default model name,
    `gemma-3-12b-it-Q4_K_M`, is only a name sent with each request; no model ships with the app.
  - OpenStreetMap data comes from the Overpass API and api.openstreetmap.org, both free services.

## Licence

The app bundles leaflet-rotate, which is GPL-3.0. A combined APK that includes GPL-3.0 code is
distributed under GPL-3.0, so the recipe declares `License: GPL-3.0-only`, while the repository's
own code stays MIT. If you would rather keep the app MIT, leaflet-rotate would have to be replaced
with a permissively licensed way to rotate the map.

## Releasing the first version

1. Merge the pull request that sets version 0.3.2, then tag its merge commit and push the tag:
   `git tag v0.3.2 && git push origin v0.3.2`. The tag must point at a commit whose
   `android/app/build.gradle` says versionName 0.3.2 and versionCode 302.
2. In `app.trailgraph.yml`, replace `commit: v0.3.2` with that commit's full hash
   (`git rev-parse v0.3.2`).
3. Fork fdroiddata on GitLab, copy `app.trailgraph.yml` to `metadata/app.trailgraph.yml` on a
   new branch, and check it locally if you have fdroidserver:
   `fdroid readmeta && fdroid lint app.trailgraph && fdroid build -v -l app.trailgraph`.
4. Open a merge request on fdroiddata using its "App inclusion" template. Mention that the app
   embeds a Rust server built from `src/` during the build, and the NonFreeNet reason above.

## Releasing later versions

Bump the version in `android/app/build.gradle` (versionName and versionCode), `package.json`,
`package-lock.json` and `Cargo.toml`/`Cargo.lock` together, add
`fastlane/metadata/android/en-US/changelogs/<versionCode>.txt` (500 characters at most), and tag
`v<versionName>`. `AutoUpdateMode: Version` with `UpdateCheckMode: Tags` lets F-Droid pick up the
tag and add the build by itself. `.github/workflows/fdroid.yml` checks that the versions agree.

## Signing

By default F-Droid signs the APK with its own key, so users cannot update between F-Droid's build
and one you publish elsewhere (GitHub Releases). Because the build is reproducible you can instead
have F-Droid ship your signed APK: sign the release APK with `apksigner` (build-tools 34, see the
Reproducible Builds page), upload it to the GitHub release as `trailgraph-<version>.apk`, and add
to the recipe:

```yaml
Binaries: https://github.com/alexandre-k/trailgraph/releases/download/v%v/trailgraph-%v.apk
AllowedAPKSigningKeys: <sha-256 of your signing certificate, lowercase hex>
```

F-Droid then publishes your APK only when its own build matches it byte for byte. Run
`.github/workflows/fdroid.yml` by hand with "reproducible" ticked to compare two builds first.
