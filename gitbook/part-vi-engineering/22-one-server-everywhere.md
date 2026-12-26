# 22. One server, everywhere

### 22.1 Three ways to run

1. **Inside the phone.** The Rust backend is cross-compiled for Android (`aarch64-linux-android`, release build, `--no-default-features --features server`) and packaged in the APK as `lib/arm64-v8a/libtrailgraph_server.so` (about 31 MB), because native libraries are the only files an Android app may execute. `EmbeddedServer.java` starts it on `127.0.0.1`, with RelateDB and images in the app's private storage (kept across updates, removed on uninstall), and forwards its output to logcat (tag `TrailGraphServer`). The web app waits for `/health` before its first request (`embedded-backend.js`).
2. **On a machine on the local network.** `cargo run --release` serves the API and `web/` to any browser; `HTTPS_PORT` adds HTTPS with a self-signed certificate for phone testing (`src/https.rs`).
3. **With no server at all.** The standalone scan (§22.3).

The VLM is separate in all three: an OpenAI-compatible endpoint (llama-server with Gemma 3 12B by default, the address in `DEFAULT_VLM_URL`), optional, used only for reading places.

### 22.2 Transport on a phone

Inside the app the WebView's origin is `https://localhost`. Requests to the embedded server or a LAN machine go through **CapacitorHttp** (native HTTP), not the WebView's `fetch`: a pre-serialized JSON body carries multi-megabyte base64 photos, and failures are classified (cleartext blocked, TLS, timeout, unreachable) with the URL in the message (`web/js/http-client.js`). Cleartext HTTP is allowed only to `localhost`, `127.0.0.1`, the emulator host and LAN hosts named at build time (`network_security_config.xml`).

### 22.3 War story: the offline Android phone

The first Android build had no server. Its scans broke in instructive ways, one after another:

- **Relative URLs went nowhere.** The WebView runs on `https://localhost`, so a relative `fetch("/api/maps")` reached Capacitor's local asset handler, never a backend. Direct `fetch` to a LAN address was then blocked three times over: by Mixed Content (an `https` page calling `http`), by Android's cleartext policy, and by Private Network Access preflights. Fix: native HTTP and build-time endpoints.
- **Nothing was saved.** Scans ran in the WebView, and History, automatic names, the Cypher drawer, Refresh VLM, Create POI and export all said "Server unreachable", because they need RelateDB.
- **The on-device scan was a toy.** With only a VLM, places sat in straight rows over the title banner and paths were a few straight VLM lines.

The answers came in two steps. First, the **standalone pipeline**: the backend's stages ported to JavaScript and run in a module worker (`map-region.js`, `path-extract.js`, `skeleton-graph.js`, `map-analysis.js`, `standalone-pois.js`, `standalone-graph.js`), producing a routable GPS graph on the phone with no server and, if needed, no VLM. Second, the **embedded server**: the real backend inside the APK, so History, Cypher and everything else work offline exactly as on a desktop. The standalone pipeline stays as the fallback when the embedded server does not answer, which is why the phone has its own copies of the white-road rule, the map-region test and the thinning (and why those copies are tested against the same fixtures as the server).

One limit remains: rectifying from three or more pins needs the server. The phone refuses such a scan with a clear message rather than silently using two pins.

### 22.4 War story: the 330-second scan

Adding a ski map on the phone with four pins failed with *"no response from http://127.0.0.1:39731/api/maps after 330 s"*. The pins were innocent: rectification takes well under a second. The phone was not. The client waited 330 s, the VLM budget (240 s) plus 90 s for everything else, assuming one VLM call. But a ski board makes one request for the plan and then **one per strip** of six labels, pictograms and run badges (§16.2), and on the phone the CV alone took 191 s for a ski board that a desktop processes in 4 s. Recent scans on the phone took 168–327 s; the failing one finished on the server after 327 s, by which time the client, which had also spent time uploading, had given up.

Raising the timeout would only move the cliff. Instead the scan became a **background job**: `POST /api/maps` with the standard header `Prefer: respond-async` (RFC 7240) reads the upload, answers `202 Accepted` with a `status_url`, and runs the unchanged scan in a task. `GET /api/maps/jobs/{job_id}` reports `running` with the elapsed time, then `done` with the HTTP status and body the synchronous call would have returned. The client polls every 2 s with 15 s requests (`waitForScanJob` in `web/js/scan-job.js`), so no fixed wait can run out; a 404 means the server lost the job, 15 unanswered polls in a row mean it stopped answering. Requests without the header behave exactly as before.

The phone log held one more lesson. When the app goes to the background during a long scan, Android's phantom-process killer stops the embedded server for excessive CPU use (`Killing … libtrailgraph_server.so: excessive cpu … limit=25`). The job then disappears with the restarted server, and the app now says so ("keep the app open") instead of waiting forever. Keeping the server alive in the background would need an Android foreground service.
