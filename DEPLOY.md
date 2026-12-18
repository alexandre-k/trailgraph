# Deploy TrailGraph

## GitHub Actions: APK + web container (`.github/workflows/deploy.yml`)

Every push to `master` (and **Run workflow** in the Actions tab) runs:

1. **Tests**: `npm run test:all` and `cargo test --lib`.
2. **APK**: `npm run build:apk` on JDK 21, with the embedded server cross-compiled for `arm64-v8a` with the runner's NDK. The debug-signed APK is uploaded as the run artifact `trailgraph-apk`, named `trailgraph-<ref>-<sha>.apk`.
3. **Container**: the `Dockerfile` image, pushed to `ghcr.io/alexandre-k/trailgraph` with the tags `master`, `sha-<short sha>` and the versioned `<Cargo.toml version>-<8-char sha>` (for example `0.1.0-3994578d`), which deployments pin.

The image runs as the unprivileged user `trailgraph` (uid/gid `10001`), never as root. Only `$DATA_DIR` (`/data`) is written, so a volume mounted there must be writable by uid or gid 10001 (in Kubernetes: `runAsUser: 10001`, `fsGroup: 10001`). An existing Docker volume created by an older, root-run image needs a one-time `chown`:

```bash
docker run --rm -u 0 -v trailgraph-data:/data --entrypoint chown ghcr.io/alexandre-k/trailgraph:master -R 10001:10001 /data
```

Pushing a version tag also tags the image with the version and `latest`, builds the PDF guide (`.github/workflows/build-guide.yml`, called from `deploy.yml`) and publishes a **GitHub Release** with two downloadable files: the APK (`trailgraph-<tag>-<sha>.apk`) and `trailgraph-guide.pdf`. The release is published only when the tests, the APK, the container and the PDF all build:

```bash
git tag v0.2.0 && git push origin v0.2.0
docker run --rm -p 8080:8080 -v trailgraph-data:/data ghcr.io/alexandre-k/trailgraph:0.2.0
```

Endpoints baked into the APK come from the repository variables `TRAILGRAPH_VLM_URL`, `TRAILGRAPH_VLM_MODEL`, `TRAILGRAPH_BACKEND_URL` and `TRAILGRAPH_LAN_HOSTS` (Settings → Secrets and variables → Actions → Variables). They are optional; without them the defaults in `BUILD_APK.md` apply. The GHCR package starts private: make it public under the package's settings to pull it without logging in. Each CI run signs the APK with a fresh debug key, so installing a newer build over an older one needs an uninstall first.

## Demo container (`TRAILGRAPH_DEMO=1`)

The image carries `demo/trailgraph-20261211-1333.rl`. With `TRAILGRAPH_DEMO=1` an empty `/data` store is filled with its three maps on the first start (in the background, a few minutes), and without `VLM_URL` no vision model is called, so the demo costs nothing to run:

```bash
docker run --rm -p 8080:8080 -e TRAILGRAPH_DEMO=1 ghcr.io/alexandre-k/trailgraph:master
```

A store that already has maps is left alone, so a demo on a volume keeps what visitors scanned. Add `-e VLM_URL=… -e VLM_API_KEY=…` to read labels in new scans.

## Public web version (`TRAILGRAPH_MODE=browser`)

For a public site, run the same image with `TRAILGRAPH_MODE=browser`. Every visitor's maps are then kept in their own browser (IndexedDB), and scans, graphs and routing run on their device. The server keeps nothing and opens no RelateDB, so there is no shared graph to write to and no credit counter to top up. Only the UI, `/health`, `/js/runtime-config.js` and a VLM proxy are served:

```bash
docker run --rm -p 8080:8080 \
  -e TRAILGRAPH_MODE=browser \
  -e VLM_URL=https://llm.example/v1/chat/completions \
  -e VLM_MODEL=gemma-3-12b-it-Q4_K_M \
  -e BILLING_PORTAL_URL=https://pay.example \
  ghcr.io/alexandre-k/trailgraph:master
```

`POST /api/vlm/v1/chat/completions` forwards the visitor's own `Authorization: Bearer <key>` (typed in Transpose → VLM API key) to `VLM_URL`, so put a gateway that checks and bills that key behind it. Without a key, scans still trace paths on the device. History → **Download trailgraph.rl** gives the visitor one RelateDB file with all of their maps and their photos: `POST /api/rl-export` builds it from the graphs and photos the page sends (each photo is a `:MapImage` node), in a private temporary directory that is deleted before the reply, so nothing is kept and no two visitors share a database. History → **Import .rl** adds the maps of such a file (or of a server's `trailgraph.rl`) back to the browser: `POST /api/rl-import` reads the upload in memory, deletes it at once and returns the maps for the page to store; maps the browser already has are left as they are, and photos in the file come back with their maps. Memory: RelateDB keeps a whole graph in memory, so `/api/rl-import`, `/api/rl-export` and `/api/rl-cypher` need about 20 times the `.rl` file's size while they run (one at a time). A 9.5 MB file with three maps and their photos peaks near 170 MB, so give the container at least 512 MiB (`resources.limits.memory: 512Mi`); at 128 MiB the container is OOM-killed and Cloudflare answers 502. Inspect it with `relate query --database trailgraph.rl`, or open it with a default-mode server (`DATA_DIR` containing it). The Cypher drawer queries the open map: `POST /api/rl-cypher` takes the map with the query, builds an in-memory RelateDB for that request only and answers like a server's `/api/maps/{id}/cypher`; queries that would change the map are refused, since the map stays as the browser keeps it. Server-only features (Cypher writes such as Create POI, OSM review/upload, Paths/POI refresh, the `.trailgraph.json` Export/Import sheet, 3+ pin rectification) are hidden. They stay available with the default mode on a private server or in the Android app.

## Fly.io

### Prerequisites
- [flyctl](https://fly.io/docs/hands-on/install-flyctl/) installed and logged in (`fly auth login`)
- OpenRouter (or other) VLM API key

### One-time setup

```bash
cd trailgraph

# Create app (pick a unique name if "trailgraph" is taken — edit fly.toml app = "...")
fly launch --no-deploy --copy-config --name trailgraph

# Persistent volume for RelateDB + credits (region should match primary_region)
fly volumes create trailgraph_data --size 1 --region nrt

# Secrets (never commit these)
fly secrets set \
  VLM_API_KEY="sk-or-v1-..." \
  VLM_ENDPOINT="https://openrouter.ai/api/v1/chat/completions" \
  VLM_MODEL="nvidia/nemotron-nano-12b-v2-vl:free"
```

### Deploy

```bash
fly deploy
fly status
fly open
```

App URL: `https://<app-name>.fly.dev`

### CORS / GitHub Pages / Capacitor

The server allows browser origins from:
- `localhost` / `127.0.0.1` (any port)
- `*.github.io`
- Capacitor (`capacitor://`, `http://localhost`)
- Optional extra origins via env `CORS_ORIGINS` (comma-separated)

Point a static frontend at the API:

```js
window.TG_API = 'https://<app-name>.fly.dev';
```

### Local check of production image

```bash
docker build -t trailgraph .
docker run --rm -p 8080:8080 \
  -e VLM_API_KEY -e VLM_ENDPOINT -e VLM_MODEL \
  -v $(pwd)/data:/data trailgraph
curl -s http://127.0.0.1:8080/health
curl -s http://127.0.0.1:8080/api/billing/credits
```

### Notes
- Machine auto-stops when idle (`min_machines_running = 0`); first request may take a few seconds to wake.
- VLM scans can take 30–120s; Fly proxy is usually fine with that.
- DB lives on the volume at `/data/trailgraph.rl`.
- Health check: `GET /health`
