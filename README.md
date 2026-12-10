# TrailGraph

Photograph a park, ski or town signboard map, pin it to GPS, and get turn-by-turn routes over it from a [Relate](https://relatedb.ai) graph stored in one file.

## Table of contents

- [Demo](#demo)
- [Use case](#use-case)
- [How it uses Relate](#how-it-uses-relate)
- [Setup and run](#setup-and-run)
  - [Prerequisites](#prerequisites)
  - [Configure the VLM endpoint](#configure-the-vlm-endpoint)
  - [Install and run](#install-and-run)
  - [First result](#first-result)
  - [Inspect the graph with Relate](#inspect-the-graph-with-relate)
  - [Testing on a phone (HTTPS)](#testing-on-a-phone-https)
  - [Tests](#tests)
- [Where the data lives](#where-the-data-lives)
- [License](#license)

## Demo

A transposed park map (338 graph nodes, 23 POIs) over satellite imagery, with a route from Live GPS to a POI:

![TrailGraph desktop: transposed map graph and active route](demo/demo-route.jpg)

The RelateDB Cypher drawer runs `trailgraph.route_from_gps` against the same graph, and Smart Search keywords come from the map's POIs:

![TrailGraph Cypher drawer with route_from_gps results](demo/demo-cypher.jpg)

<p align="center">
  <img src="demo/demo-mobile.jpg" alt="TrailGraph on a phone" width="300" />
</p>

## Use case

Signboard maps at parks, ski resorts, temples and small towns show paths, lifts, runs and facilities that online maps often lack or get wrong. TrailGraph turns a photo of such a map into a routable graph: computer vision traces the drawn paths, an OpenAI-compatible vision-language model (VLM) reads the labels and pictograms, and two or more GPS pins georeference the result. You can then ask "how do I get from where I am to the accessible toilet, step-free?" or "which beginner runs lead from this lift to the base?".

The relationships that matter:

- **Connectivity**: which junction connects to which along a walkway, road, trail, ski run or lift, with its length, difficulty, step-free flag and direction (lifts only go up).
- **Attachment**: which point of interest (toilet, shrine, lift station, restaurant) sits on which path, so it can be reached by routing.
- **Proximity**: which POIs and dead ends are near which junctions, for queries and gap repair (never used as a walkable path).
- **Provenance**: which map a node or edge came from, and how it compares with OpenStreetMap (matched, new, candidate for removal).

## How it uses Relate

- **Mode:** single file (`trailgraph.rl`, opened with `relate::Database::open(path)` in `src/graph/types_and_helpers.rs`; the in-memory mode, `Database::open(":memory:")`, is used only by unit tests; the directory mode is not used).
- **Why this mode:**
  - TrailGraph runs as one Rust binary, both on a server and embedded inside the Android app (`android/app/src/main/java/app/trailgraph/EmbeddedServer.java`). A single file inside the app's data folder is the simplest thing to create, back up, move and delete, with no separate database process.
  - Scanned maps must survive restarts, so in-memory is not an option outside tests.
  - On a server (Docker, Fly.io) the whole store is one file on one mounted volume (`/data/trailgraph.rl`).
  - The same file can be inspected or queried with the `relate` CLI when the server is stopped (a `.rl` file has a single writer, and the server binds its port before opening the file so a second copy exits instead of opening it twice).
- **What the graph models:**
  - Nodes: `:MapRecord` (one per scanned map: name, type, calibration, image path, counts), `:Junction` (path endpoints and crossings), `:POI` (named places with category, GPS and pixel position), and OSM merge state (`:OsmSeed`, `:OsmRemovalCandidate`, `:OsmChangeset`).
  - Walkable relationships: `:PATH_TO` / `:PATH` (walkways, roads, trails), `:SKI_RUN`, `:LIFT_TO` (directed uphill), `:EXIT_TO` and `:SNAPPED_TO` (POI onto its path), each with `distance_m`, `difficulty`, step-free flag, path type and the GPS polyline.
  - `:NEAR {distance_m, near_kind, radius_m}`: spatial links rebuilt after every change.
  - Every node and edge carries `scn` / `map_id`, so one file holds many maps and a map is deleted or exported as one subgraph.
  - Routing is distance-weighted Dijkstra over the walkable types, and is also exposed as the Cypher procedure `CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)`.

## Setup and run

### Prerequisites

- Rust 1.99 or newer (Relate 1.5 needs it): `rustup update stable`.
- **An OpenAI-compatible chat completions endpoint with a vision model** for map scanning. TrailGraph sends the map image and a prompt to `POST /v1/chat/completions` (OpenAI format, image as a data URL) to read labels, pictograms and run badges. Any server that speaks that API works: llama.cpp `llama-server`, vLLM, Ollama, LM Studio, OpenRouter or OpenAI. Without a reachable endpoint, scans still trace paths with computer vision but get no named POIs.
- Optional: the `relate` CLI (v1.5) to inspect the database.

### Configure the VLM endpoint

| Variable | Meaning | Default |
| --- | --- | --- |
| `VLM_URL` (or `VLM_ENDPOINT`) | Full chat completions URL | `http://192.168.8.176:9931/v1/chat/completions` (a LAN llama-server; set your own) |
| `VLM_MODEL` | Vision model name | `gemma-3-12b-it-Q4_K_M` |
| `VLM_API_KEY` | Sent as `Authorization: Bearer …` when set | none |
| `VLM_FIXTURE_PATH` | Use a saved VLM JSON reply instead of calling the endpoint (offline tests) | none |

Examples:

```bash
# Local llama.cpp server with a vision model (model + its mmproj file)
llama-server -m <model>.gguf --mmproj <mmproj>.gguf --port 9931
export VLM_URL=http://localhost:9931/v1/chat/completions

# Or a hosted endpoint (OpenRouter)
export VLM_ENDPOINT=https://openrouter.ai/api/v1/chat/completions
export VLM_MODEL=nvidia/nemotron-nano-12b-v2-vl:free
export VLM_API_KEY=sk-or-v1-...
```

Other settings: `PORT` (default 3000), `BIND_ADDRESS` (default `0.0.0.0`), `DATA_DIR` (default `.`), `STATIC_DIR` (default `web`), `CORS_ORIGINS`, `OVERPASS_API_URL`.

### Install and run

```bash
git clone https://github.com/alexandre-k/trailgraph
cd trailgraph
cargo run --release
# TrailGraph on http://0.0.0.0:3000 (data_dir=.)
```

On the first start the server creates an empty `trailgraph.rl`. New installs have no demo data: the graph fills up as you scan maps.

### First result

Open http://localhost:3000, click **Transpose a Map**, upload or photograph a map, set Pin 1 and Pin 2 on the photo and on the map (paste GPS or use Live GPS), and press **Transpose Map**. The paths, POIs and junctions are written to `trailgraph.rl`.

The same from the command line, with the bundled sample map:

```bash
# Scan a map (needs the VLM endpoint above for named POIs)
curl -X POST localhost:3000/api/scan-map \
  -F "image=@web/samples/park-map.svg" \
  -F 'anchor1_px=[10,20]' \
  -F 'anchor1_gps=[35.66,139.73]'

# List saved maps and their ids (map-<seconds>-<n>)
curl localhost:3000/api/maps

# Route on that map from a GPS position; add &step_free=true or &to=<POI name>
curl 'localhost:3000/api/route?scenario=<map id>&lat=35.66&lon=139.73'
```

### Inspect the graph with Relate

Stop the server first (one writer per `.rl` file):

```bash
relate query --database trailgraph.rl --read-only --mode jsonl \
  -c "MATCH (n) RETURN n.scn AS scn, labels(n)[0] AS label, count(*) AS c ORDER BY scn"
relate query --database trailgraph.rl   # interactive shell on a TTY
```

### Testing on a phone (HTTPS)

Phone browsers allow geolocation and clipboard paste only on `https://` pages (or `localhost`), so serve HTTPS next to HTTP:

```bash
HTTPS_PORT=3443 cargo run
# TrailGraph on https://192.168.x.y:3443 (HTTPS)
```

A self-signed certificate is written to `$DATA_DIR/tls/` on first start (extra names with `TLS_SAN=myhost.lan,10.0.0.5`, or your own with `TLS_CERT_PATH` + `TLS_KEY_PATH`). Open the printed URL on the phone (same Wi-Fi) and accept the warning. On Fedora, open the port with `sudo firewall-cmd --add-port=3443/tcp`. Build without HTTPS: `cargo build --no-default-features --features server`.

### Tests

- Rust: `cargo test`
- Frontend: `npm run check:js` (syntax), `npm test` (unit), `npm run test:all` (both)

Deployment (Docker, Fly.io, GHCR) is in `DEPLOY.md`, the Android APK in `BUILD_APK.md`, and the full module map in `ARCHITECTURE.md`.

## Where the data lives

- **Graph store:** `trailgraph.rl` in `$DATA_DIR`. With the default `DATA_DIR=.`, that is `./trailgraph.rl` at the root of this repo, created on first run and ignored by git (`.gitignore`). In the Docker image and on Fly.io it is `/data/trailgraph.rl` on the mounted volume.
- Next to it in `$DATA_DIR`: `maps/` (the stored map images, `maps/{id}.jpg` or `.png`, referenced from each `:MapRecord`), `credits.txt` (scan credits) and `tls/` (self-signed certificate when `HTTPS_PORT` is set).
- Code that opens it: `src/server.rs` (`AppState::open_with_dirs`) and `src/graph/types_and_helpers.rs` (`open`).

## License

TrailGraph is released under the [MIT License](LICENSE).
