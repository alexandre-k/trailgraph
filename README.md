# TrailGraph

Photograph a park, ski or town signboard map, pin it to GPS, and get turn-by-turn routes over it from a [Relate](https://relatedb.ai) graph stored in one file.

## Table of contents

- [Demo](#demo)
- [Use case](#use-case)
- [How it uses Relate](#how-it-uses-relate)
- [Quick demo](#quick-demo)
- [Setup and run](#setup-and-run)
  - [Prerequisites](#prerequisites)
  - [Configure the VLM endpoint](#configure-the-vlm-endpoint)
  - [Install and run](#install-and-run)
  - [First result](#first-result)
  - [Inspect the graph with Relate](#inspect-the-graph-with-relate)
  - [Testing on a phone (HTTPS)](#testing-on-a-phone-https)
  - [Tests](#tests)
- [Where the data lives](#where-the-data-lives)
- [Sample Cypher queries](#sample-cypher-queries)
  - [List the maps in a file](#list-the-maps-in-a-file)
  - [Query the park map](#query-the-park-map)
  - [Query the town map](#query-the-town-map)
  - [Query the ski map](#query-the-ski-map)
  - [See where the data came from](#see-where-the-data-came-from)
  - [Fun queries](#fun-queries)
  - [Draw the results in the terminal](#draw-the-results-in-the-terminal)
  - [Show a map's photo in the terminal](#show-a-maps-photo-in-the-terminal)
- [License](#license)

## Demo

[![TrailGraph video demo on YouTube](demo/thumbnail.jpeg)](https://youtu.be/77fJivZhHsk)

▶️ [Watch the video demo on YouTube](https://youtu.be/77fJivZhHsk)

<table>
  <tr>
    <td><a href="demo/demo-route.jpg"><img src="demo/demo-route.jpg" alt="TrailGraph desktop: transposed map graph and active route" height="210" /></a></td>
    <td><a href="demo/demo-cypher.jpg"><img src="demo/demo-cypher.jpg" alt="TrailGraph Cypher drawer with route_from_gps results" height="210" /></a></td>
    <td><a href="demo/demo-mobile.jpg"><img src="demo/demo-mobile.jpg" alt="TrailGraph on a phone" height="210" /></a></td>
  </tr>
  <tr>
    <td>A transposed park map (338 graph nodes, 23 POIs) over satellite imagery, with a route from Live GPS to a POI.</td>
    <td>The RelateDB Cypher drawer runs <code>trailgraph.route_from_gps</code> against the same graph; Smart Search keywords come from the map's POIs.</td>
    <td>The same app on a phone.</td>
  </tr>
</table>

## Use case

Signboard maps at parks, ski resorts, temples and small towns show paths, lifts, runs and facilities that online maps often lack or get wrong. TrailGraph turns a photo of such a map into a routable graph: computer vision traces the drawn paths, an OpenAI-compatible vision-language model (VLM) reads the labels and pictograms, and two or more GPS pins georeference the result. You can then ask "how do I get from where I am to the accessible toilet, step-free?" or "which beginner runs lead from this lift to the base?".

The relationships that matter:

- **Connectivity**: which junction connects to which along a walkway, road, trail, ski run or lift, with its length, difficulty, step-free flag and direction (lifts only go up).
- **Attachment**: which point of interest (toilet, shrine, lift station, restaurant) sits on which path, so it can be reached by routing.
- **Proximity**: which POIs and dead ends are near which junctions, for queries and gap repair (never used as a walkable path).
- **Provenance**: which map a node or edge came from, and how it compares with OpenStreetMap (matched, new, candidate for removal).

A second tab, **Edge Mapper**, maps what is in front of you for OpenStreetMap: point the phone at a bench, sign or water tap, take photos, and it places the feature along the compass heading, suggests tags (offline, or with the VLM from the photos) and checks them against the OSM Wiki. It records routes from the phone's GPS or imports GPS logs (NMEA, APRS, GPX, KML, CSV), checks OpenStreetMap for duplicates, exports `.osm`, GPX or GeoJSON and uploads one changeset (the OSM sandbox unless you choose the live map). It is the edge-mapper app translated to Rust; its data lives in the same RelateDB (`:EdgeRecord`, `:EdgeTrail`) and its API under `/api/edge/` (see `ARCHITECTURE.md`).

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

## Quick demo

One command, no vision model, no API key and no server on your network:

```bash
git clone https://github.com/alexandre-k/trailgraph && cd trailgraph
cargo run --release -- --demo        # or: npm run demo
# TrailGraph on http://0.0.0.0:3000 (data_dir=demo-data)
```

Open http://localhost:3000. The first start loads the three maps of [`demo/trailgraph-20261211-1333.rl`](demo/trailgraph-20261211-1333.rl) (a park, a ski resort and a town, each scanned with a vision model) in the background; this takes a few minutes, then they are in **History** and later starts are instant. Route to a POI, try Smart Search, run Cypher in the drawer, or transpose your own photo: without a vision model, scans trace the paths on your machine and say that no labels were read.

- The demo keeps its own store in `demo-data/`, apart from your `./trailgraph.rl` (set `DATA_DIR` to choose another folder). Delete `demo-data/` to start over.
- To read labels in demo scans too, set a model as in [Configure the VLM endpoint](#configure-the-vlm-endpoint) (for example `VLM_URL` and `VLM_API_KEY`); the demo then uses it.
- With Docker: `docker run --rm -p 8080:8080 -e TRAILGRAPH_DEMO=1 ghcr.io/alexandre-k/trailgraph:master` (the image carries the demo file), then open http://localhost:8080.

## Setup and run

### Prerequisites

- Rust 1.99 or newer (Relate 1.5 needs it): `rustup update stable`.
- **An OpenAI-compatible chat completions endpoint with a vision model** for map scanning. TrailGraph sends the map image and a prompt to `POST /v1/chat/completions` (OpenAI format, image as a data URL) to read labels, pictograms and run badges. Any server that speaks that API works: llama.cpp `llama-server`, vLLM, Ollama, LM Studio, OpenRouter or OpenAI. Without a reachable endpoint, scans still trace paths with computer vision but get no named POIs.
- Optional: the `relate` CLI (v1.5) to inspect the database.

### Configure the VLM endpoint

| Variable | Meaning | Default |
| --- | --- | --- |
| `VLM_URL` (or `VLM_ENDPOINT`) | Chat completions URL: the full URL, its `/v1` base or the server root; `off` for no vision model (scans trace paths only) | `http://127.0.0.1:9931/v1/chat/completions` (a llama-server on this machine) |
| `VLM_PROVIDER` | Shortcut for a known provider's URL when `VLM_URL` is not set: `openrouter`, `openai`, `ollama`, `lmstudio`, `llamacpp` | none |
| `VLM_MODEL` | Vision model name | `gemma-3-12b-it-Q4_K_M` |
| `VLM_API_KEY` | Sent as `Authorization: Bearer …` when set | none |
| `VLM_FIXTURE_PATH` | Use a saved VLM JSON reply instead of calling the endpoint (offline tests) | none |

Examples:

```bash
# Local llama.cpp server with a vision model (model + its mmproj file)
llama-server -m <model>.gguf --mmproj <mmproj>.gguf --port 9931
export VLM_URL=http://localhost:9931/v1/chat/completions

# Or a hosted endpoint with your own key (OpenRouter)
export VLM_PROVIDER=openrouter
export VLM_MODEL=nvidia/nemotron-nano-12b-v2-vl:free
export VLM_API_KEY=sk-or-v1-...

# Or Ollama on this machine
export VLM_URL=http://localhost:11434/v1
export VLM_MODEL=<a vision model you pulled>
```

**Switch models from the app (bring your own key).** Transpose a Map → Step 3 → **Vision model** picks the model for your scans without restarting anything: keep **Built-in model** (the server's `VLM_*` settings above, the app build's model, or the public site's prepaid model), or choose OpenRouter, OpenAI, Ollama, LM Studio, llama.cpp or any other OpenAI-compatible URL, type or **Load models** to pick a model that reads images, and paste your key. Each provider keeps its own URL, model and key in your browser, so switching back is one tap. Scans and **Refresh VLM** then send `vlm_url`, `vlm_model` and `api_key` to the server, which uses them for that request only (they are not stored); scans that run on the device call the chosen model directly. `localhost` in a preset means the machine that runs the scan: the TrailGraph server, or the phone or browser when the scan runs on the device.

**What is sent to the model, and when.** Each map costs as few model calls and bytes as TrailGraph can manage:

- On park signboards only the printed labels go to the model, cut out and stacked six to a strip (JPEG, quality 90). The whole-map image, when it is needed, is cut to the map artwork (title banner, facility table and board left out) and is at most 1280 px on its longer side (`VLM_MAX_IMAGE_SIDE` to change that). With a stand-in model, a scan of `maps/park.jpg` sent 300 KB instead of 494 KB and `maps/ski.jpg` 424 KB instead of 730 KB.
- Replies are kept in `$DATA_DIR/vlm-cache/` (`VLM_CACHE_DIR` to move it, `VLM_CACHE=off` to switch it off). The same photo read the same way by the same model is answered from there: scanning a map again costs nothing, while a new model or a new prompt asks again. **Refresh VLM** always asks again and keeps the new reply. Scans that run on the device (the app without a server, the public browser site, your own model) keep their replies in the browser the same way.

Other settings: `PORT` (default 3000), `BIND_ADDRESS` (default `0.0.0.0`), `DATA_DIR` (default `.`), `STATIC_DIR` (default `web`), `CORS_ORIGINS`, `OVERPASS_API_URL`.

### Install and run

```bash
git clone https://github.com/alexandre-k/trailgraph
cd trailgraph
cargo run --release
# TrailGraph on http://0.0.0.0:3000 (data_dir=.)
```

On the first start the server creates an empty `trailgraph.rl`. New installs have no demo data: the graph fills up as you scan maps (or start with `--demo`, see [Quick demo](#quick-demo)).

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
- Next to it in `$DATA_DIR`: `maps/` (the stored map images, `maps/{id}.jpg` or `.png`, referenced from each `:MapRecord`), `edge-photos/` (Edge Mapper photos, one folder per record), `credits.txt` (scan credits), `vlm-cache/` (kept VLM replies, see below) and `tls/` (self-signed certificate when `HTTPS_PORT` is set).
- Code that opens it: `src/server.rs` (`AppState::open_with_dirs`) and `src/graph/types_and_helpers.rs` (`open`).

## Sample Cypher queries

[`demo/trailgraph-20261211-1333.rl`](demo/trailgraph-20261211-1333.rl) holds three scanned maps in one RelateDB file, and every query below runs on it with the `relate` CLI (v1.5) without starting TrailGraph. Each query is one shell command that pipes the Cypher into `relate query`, so you can paste and run them one at a time; the real output follows each one. The queries open the file read-only (`--read-only`), so it is never changed.

To explore the same maps in the app, import the file: **History → Import & Merge → Choose File** (or **History → Import .rl** on the browser-storage site), or from the command line:

```bash
curl -X POST localhost:3000/api/database/import --data-binary @demo/trailgraph-20261211-1333.rl
```

Imports merge into your own maps and never replace them, so importing a file twice adds nothing. A `.rl` file carries each map's photo, so imported maps open on their photo; a file from an older version has none, and those maps show on the satellite view.

### List the maps in a file

One `.rl` file can hold many maps. Each scanned map has one `:MapRecord`:

```bash
echo "MATCH (map:MapRecord)
RETURN map.id AS map_id, map.map_type AS type, map.node_count AS junctions, map.edge_count AS edges,
       map.poi_count AS pois, round(map.center_lat, 4) AS lat, round(map.center_lon, 4) AS lon,
       datetime({epochSeconds: map.created_at}) AS scanned
ORDER BY scanned" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"map_id":"map-1796959911-2","type":"park","junctions":254,"edges":652,"pois":61,"lat":35.7199,"lon":139.9719,"scanned":"2026-12-11T03:35:17Z"}
{"map_id":"map-1796960290-2","type":"ski","junctions":1597,"edges":3900,"pois":182,"lat":42.8689,"lon":140.674,"scanned":"2026-12-11T03:45:21Z"}
{"map_id":"map-1796963138-2","type":"town","junctions":1872,"edges":5348,"pois":181,"lat":35.7164,"lon":139.9848,"scanned":"2026-12-11T04:29:04Z"}
```

- `map-1796959911-2`: the signboard of Gyoda Park (行田公園), Funabashi.
- `map-1796960290-2`: a ski map of Niseko, Hokkaido.
- `map-1796963138-2`: a town map of Natsumi and Gyoda, Funabashi, the neighborhood around the park.

All three carry `:PATH_TO` edges (each segment stored in both directions), `:SNAPPED_TO` links from POIs onto the graph and `:NEAR` links; the ski map adds `:SKI_RUN` and `:LIFT_TO`.

### Query the park map

What is on Gyoda Park's signboard, grouped by category:

```bash
echo "MATCH (poi:POI {map_id: 'map-1796959911-2'}) WHERE poi.category <> 'pin'
RETURN poi.category AS category, count(*) AS pois, collect(poi.name) AS names
ORDER BY pois DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"category":"landmark","pois":28,"names":["東入口","駐車場","東区域","西入口","レストランコーナー","南入口","管理事務所","柱位置","展望台","歩道橋","四阿","C","北入口","駐車場","材料置場","船橋無線搭記念碑","行田天満宮","庚申塔","廿三夜","腹筋ベンチ","行田公園(1)","行田公園(2)","UR賃貸住宅 行田","北消防署行田分署","船橋行田郵便局","船橋警察署行田交番","つゆざき歯科","JAちば東葛"]}
{"category":"park","pois":9,"names":["送生広場","日本庭園","西メイン広場","東メイン広場","芝生広場","催物広場","バク広場","行田子供の広場","行田3丁目公園"]}
{"category":"bus_stop","pois":5,"names":["税務大学校入口","JAちば東葛","行田団地","行田団地","JAちば東葛"]}
...
```

How many meters of each kind of path were traced:

```bash
echo "MATCH ()-[segment:PATH_TO {map_id: 'map-1796959911-2'}]->()
RETURN segment.path_type AS path_type, count(*) AS edges, round(sum(segment.distance_m)) AS total_m
ORDER BY total_m DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"path_type":"road","edges":374,"total_m":15273.0}
{"path_type":"walkway","edges":206,"total_m":7606.0}
{"path_type":"hiking_trail","edges":194,"total_m":4158.0}
```

The five closest places to a GPS position in the middle of the park, as the crow flies:

```bash
echo "MATCH (poi:POI {map_id: 'map-1796959911-2'}) WHERE poi.category <> 'pin'
RETURN poi.name AS poi, poi.category AS category,
       round(point.distance(point({latitude: poi.lat, longitude: poi.lon}),
                            point({latitude: 35.7199, longitude: 139.9719}))) AS meters
ORDER BY meters LIMIT 5" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"poi":"東メイン広場","category":"park","meters":15.0}
{"poi":"WC便所","category":"bath","meters":42.0}
{"poi":"行田無線塔(船橋海軍無線電信所跡)","category":"information","meters":46.0}
{"poi":"県立行田公園　案内図","category":"information","meters":48.0}
{"poi":"歩道橋","category":"landmark","meters":52.0}
```

How each park gate is reached: segments that are step-free (road, walkway) and segments that are not (stairs, unpaved trail):

```bash
echo "MATCH (gate:POI {map_id: 'map-1796959911-2', category: 'landmark'})-[:SNAPPED_TO]->(:Junction)-[segment:PATH_TO]->()
WHERE gate.name ENDS WITH '入口'
WITH gate, collect(segment.step_free) AS step_free
RETURN gate.name AS gate,
       size([flag IN step_free WHERE flag = true]) AS step_free_ways,
       size([flag IN step_free WHERE flag = false]) AS trail_ways
ORDER BY gate" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"gate":"北入口","step_free_ways":1,"trail_ways":2}
{"gate":"南入口","step_free_ways":1,"trail_ways":2}
{"gate":"東入口","step_free_ways":2,"trail_ways":2}
{"gate":"西入口","step_free_ways":3,"trail_ways":0}
```

Only the west gate (西入口) is entered on step-free ground alone.

### Query the town map

The town map (`map-1796963138-2`) is the neighborhood from the screenshots. A walk from Natsumi's Hie shrine to the Yuraku-no-Sato hot spring bath over the graph (`shortestPath` finds the fewest segments; the app's router weighs them by distance):

```bash
echo "MATCH (shrine:POI {name: '夏見日枝神社'}), (bath:POI {name: '湯楽の里'})
MATCH walk = shortestPath((shrine)-[:SNAPPED_TO|PATH_TO*..80]-(bath))
RETURN length(walk) AS segments,
       round(reduce(total = 0.0, segment IN relationships(walk) | total + segment.distance_m)) AS meters" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"segments":37,"meters":2008.0}
```

What else sits within three path segments of each shrine, temple or church:

```bash
echo "MATCH (shrine:POI {map_id: 'map-1796963138-2', category: 'shrine'})-[:SNAPPED_TO]->(:Junction)
      -[:PATH_TO*1..3]->(:Junction)<-[:SNAPPED_TO]-(nearby:POI)
WHERE nearby <> shrine AND NOT nearby.category IN ['pin', 'parking']
RETURN shrine.name AS shrine, collect(DISTINCT nearby.name) AS nearby" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"shrine":"新船橋キリスト教会","nearby":["北本町西公園"]}
{"shrine":"山手キリスト教会","nearby":["船橋温泉;湯楽の里"]}
{"shrine":"エホバの証人の王国会館","nearby":["朝比奈内科クリニック"]}
{"shrine":"日枝神社","nearby":["夏見台東公園"]}
{"shrine":"八幡神社","nearby":["印内八幡公園"]}
{"shrine":"諏訪神社 稲荷神社","nearby":["廿三夜","便所","庚申塔","華表建設記念碑","塚田南小学校"]}
```

The distance-weighted router, `CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)`, is registered by the TrailGraph server, so it runs in the app's Cypher drawer but not in the standalone `relate` CLI.

### Query the ski map

The Niseko map (`map-1796960290-2`) has `:SKI_RUN` edges graded beginner, intermediate or expert, and one-way `:LIFT_TO` edges going uphill. Runs and lifts have no names or elevation, so the queries below use grades, lift direction and the POIs attached to the graph.

Kilometers of run per grade (each run segment is stored in both directions, hence the halving):

```bash
echo "MATCH ()-[run:SKI_RUN {map_id: 'map-1796960290-2'}]->()
RETURN run.difficulty AS difficulty, count(*) / 2 AS segments, round(sum(run.distance_m) / 2000.0, 1) AS km
ORDER BY km DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"difficulty":"beginner","segments":478,"km":77.6}
{"difficulty":"expert","segments":348,"km":61.8}
{"difficulty":"intermediate","segments":253,"km":43.2}
```

The longest lift rides and the station where you board them:

```bash
echo "MATCH (station:POI {map_id: 'map-1796960290-2'})-[:SNAPPED_TO]->(:Junction)-[lift:LIFT_TO]->(:Junction)
RETURN station.name AS boarding_station, round(lift.distance_m) AS ride_m
ORDER BY ride_m DESC LIMIT 5" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"boarding_station":"Lift station","ride_m":1573.0}
{"boarding_station":"Lift station","ride_m":1301.0}
{"boarding_station":"Lift station","ride_m":1192.0}
{"boarding_station":"Lift station","ride_m":1023.0}
{"boarding_station":"ACE-2B","ride_m":903.0}
```

From the gondola's middle station to the nearest restaurant, toilet or first aid post, on runs only, with the grade of each run on the way. This lets you check what level a route needs before you set off:

```bash
echo "MATCH (gondola:POI {name: 'ゴンドラ中間駅'}), (stop:POI {map_id: 'map-1796960290-2'})
WHERE stop.category IN ['restaurant', 'toilet', 'first_aid']
MATCH descent = shortestPath((gondola)-[:SNAPPED_TO|SKI_RUN*..60]-(stop))
RETURN stop.category AS category, length(descent) AS segments,
       round(reduce(total = 0.0, segment IN relationships(descent) | total + segment.distance_m)) AS meters,
       [segment IN relationships(descent) WHERE type(segment) = 'SKI_RUN' | segment.difficulty] AS runs
ORDER BY meters LIMIT 3" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"category":"restaurant","segments":5,"meters":357.0,"runs":["expert","expert","expert"]}
{"category":"toilet","segments":8,"meters":689.0,"runs":["expert","expert","beginner","expert","expert","expert"]}
{"category":"toilet","segments":11,"meters":1254.0,"runs":["expert","expert","beginner","expert","expert","beginner","beginner","beginner","expert"]}
```

`shortestPath` finds the fewest segments, and the graph stores no elevation, so it does not check that a run is ridden downhill. Adding a difficulty filter to `shortestPath` (for example `WHERE none(... = 'expert')`) makes Relate 1.5 search for minutes on this map, so the app's router is the place for grade-aware routing.

Where the ski patrol is, and the grade of the runs next to each post:

```bash
echo "MATCH (patrol:POI {map_id: 'map-1796960290-2', category: 'first_aid'})-[:SNAPPED_TO]->(:Junction)-[run:SKI_RUN]->()
RETURN patrol.id AS first_aid, round(patrol.lat, 4) AS lat, round(patrol.lon, 4) AS lon,
       collect(DISTINCT run.difficulty) AS on_runs" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"first_aid":"map-1796960290-2-poi_6","lat":42.8777,"lon":140.6643,"on_runs":["beginner"]}
{"first_aid":"map-1796960290-2-poi_21","lat":42.8355,"lon":140.6336,"on_runs":["beginner"]}
{"first_aid":"map-1796960290-2-poi_26","lat":42.8885,"lon":140.7001,"on_runs":["expert"]}
```

Ski-in, ski-out places to stay or soak (lodges and baths attached directly to a run):

```bash
echo "MATCH (stay:POI {map_id: 'map-1796960290-2'})-[:SNAPPED_TO]->(:Junction)-[:SKI_RUN]->()
WHERE stay.category IN ['landmark', 'bath']
RETURN DISTINCT stay.name AS ski_in_ski_out" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"ski_in_ski_out":"いこいの湯宿　いろは"}
{"ski_in_ski_out":"ニセコ羊蹄の宿 楽 水山"}
{"ski_in_ski_out":"Jazz Club"}
{"ski_in_ski_out":"Cotton farm"}
{"ski_in_ski_out":"いこいの湯宿いろは"}
{"ski_in_ski_out":"アンヌプリロッジ"}
{"ski_in_ski_out":"ペンション　べラリー"}
{"ski_in_ski_out":"ポムドテール"}
{"ski_in_ski_out":"あとりえニセコ"}
```

The inn いろは appears twice because OpenStreetMap has it as two features, a bath and a lodging, spelled with and without a full-width space.

### See where the data came from

TrailGraph combines three sources: paths traced from the photo by computer vision, labels and POIs read by the VLM, and OpenStreetMap data merged in for the same area. Every path, run and lift edge records its origin in `source` (who supplied it) and `extraction` (how its line was made):

```bash
echo "MATCH ()-[segment]->()
WHERE segment.map_id = 'map-1796960290-2' AND type(segment) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO']
RETURN segment.source AS source, segment.extraction AS extraction,
       count(*) AS edges, round(sum(segment.distance_m) / 1000.0, 1) AS km
ORDER BY edges DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"source":"osm","extraction":"osm","edges":2491,"km":419.2}
{"source":"unified-cv-vlm","extraction":"traced","edges":1024,"km":175.2}
{"source":"reextract_manual","extraction":"poi_snap","edges":298,"km":3.5}
{"source":"osm","extraction":"traced","edges":218,"km":17.9}
{"source":"unified-cv-vlm","extraction":"bridged","edges":167,"km":16.9}
{"source":"merge","extraction":"poi_snap","edges":64,"km":5.6}
{"source":"reextract_vlm","extraction":"poi_snap","edges":2,"km":0.2}
```

- `osm`: imported from OpenStreetMap.
- `unified-cv-vlm` + `traced`: a line traced on the photo by computer vision, typed and graded with the VLM's help.
- `unified-cv-vlm` + `bridged`: a short connector that closes a gap between traced lines.
- `poi_snap`: a connector from a POI onto the nearest path. Its `source` is `reextract_manual` for a hand-placed POI, `reextract_vlm` for a POI the VLM found, and `merge` for one attached during the OSM merge.

POIs from OpenStreetMap carry `source: 'osm'`, and those from the scan have no `source`:

```bash
echo "MATCH (poi:POI {map_id: 'map-1796960290-2'})
RETURN coalesce(poi.source, 'map scan') AS source, count(*) AS pois" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"source":"map scan","pois":32}
{"source":"osm","pois":150}
```

The raw OpenStreetMap features fetched for each map are kept as `:OsmSeed` nodes (with the OSM id, version and tags), so later merges can tell what changed:

```bash
echo "MATCH (seed:OsmSeed)
RETURN seed.osm_map_id AS map_id, seed.feature_class AS feature_class, count(*) AS osm_features
ORDER BY osm_features DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"map_id":"map-1796963138-2","feature_class":"path","osm_features":2168}
{"map_id":"map-1796960290-2","feature_class":"poi","osm_features":789}
{"map_id":"map-1796963138-2","feature_class":"poi","osm_features":645}
{"map_id":"map-1796960290-2","feature_class":"path","osm_features":613}
{"map_id":"map-1796959911-2","feature_class":"path","osm_features":258}
{"map_id":"map-1796960290-2","feature_class":"ski_run","osm_features":207}
{"map_id":"map-1796959911-2","feature_class":"poi","osm_features":156}
{"map_id":"map-1796960290-2","feature_class":"lift","osm_features":32}
```

### Fun queries

Questions nobody asks a trail map, which a graph answers in one query.

**Two signboards, one place.** The park map and the town map were scanned from two different signboards, an hour apart. Landmarks that appear on both, and how far apart the two scans put them:

```bash
echo "MATCH (park:POI {map_id: 'map-1796959911-2'}), (town:POI {map_id: 'map-1796963138-2'})
WHERE park.name = town.name AND NOT park.name IN ['Parking', 'Toilet']
WITH park.name AS landmark,
     min(point.distance(point({latitude: park.lat, longitude: park.lon}),
                        point({latitude: town.lat, longitude: town.lon}))) AS gap
WHERE gap < 100
RETURN landmark, round(gap) AS meters_apart ORDER BY meters_apart" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"landmark":"船橋無線搭記念碑","meters_apart":0.0}
{"landmark":"行田天満宮","meters_apart":0.0}
{"landmark":"庚申塔","meters_apart":0.0}
{"landmark":"廿三夜","meters_apart":0.0}
{"landmark":"展望台","meters_apart":1.0}
{"landmark":"日本庭園","meters_apart":13.0}
```

**The ghost of a radio station.** Gyoda Park sits where the Imperial Navy's Funabashi radio station stood, with its antennas on a big circle around a central tower, and the streets still follow it. Take the tower's POI from the park map, then find the town map's path segments that keep the same distance from it (the two ends no more than 15% of the segment apart), bucketed by radius:

```bash
echo "MATCH (tower:POI {name: '行田無線塔(船橋海軍無線電信所跡)'})
MATCH (from:Junction {map_id: 'map-1796963138-2'})-[segment:PATH_TO]->(to:Junction)
WITH segment,
     point.distance(point({latitude: tower.lat, longitude: tower.lon}), point({latitude: from.lat, longitude: from.lon})) AS from_m,
     point.distance(point({latitude: tower.lat, longitude: tower.lon}), point({latitude: to.lat, longitude: to.lon})) AS to_m
WHERE abs(from_m - to_m) < 0.15 * segment.distance_m AND from_m < 1000
WITH toInteger(from_m / 50) * 50 AS radius_m, round(sum(segment.distance_m) / 2) AS meters_circling
RETURN radius_m, meters_circling ORDER BY meters_circling DESC LIMIT 4" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"radius_m":350,"meters_circling":2029.0}
{"radius_m":400,"meters_circling":1352.0}
{"radius_m":250,"meters_circling":764.0}
{"radius_m":600,"meters_circling":478.0}
```

Over 3 km of path runs at a steady 350 to 450 m from the tower: the old antenna ring, rediscovered from a photo of a town map. A full circle at that radius is 2.2 to 2.8 km around.

**Can you walk to Niseko?** Not on this graph, yet. Every path and run in the file laid end to end, against the distance from Funabashi to Niseko:

```bash
echo "MATCH (ski:MapRecord {map_type: 'ski'}), (town:MapRecord {map_type: 'town'})
WITH point.distance(point({latitude: town.center_lat, longitude: town.center_lon}),
                    point({latitude: ski.center_lat, longitude: ski.center_lon})) / 1000.0 AS funabashi_to_niseko_km
MATCH ()-[segment]->() WHERE type(segment) IN ['PATH_TO', 'SKI_RUN']
WITH funabashi_to_niseko_km, sum(segment.distance_m) / 2000.0 AS mapped_km
RETURN round(funabashi_to_niseko_km) AS funabashi_to_niseko_km, round(mapped_km) AS mapped_km,
       round(mapped_km / 42.195, 1) AS marathons, round(100 * mapped_km / funabashi_to_niseko_km) AS percent_of_the_way" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"funabashi_to_niseko_km":798.0,"mapped_km":501.0,"marathons":11.9,"percent_of_the_way":63.0}
```

Three map photos gave about twelve marathons of walkable graph, 63% of the way to the slopes.

**Parking beats parks.** The town map has almost three parking lots for every park, and most of them are called just "Parking":

```bash
echo "MATCH (poi:POI {map_id: 'map-1796963138-2'})
RETURN count(CASE WHEN poi.category = 'parking' THEN 1 END) AS parking_lots,
       count(CASE WHEN poi.category = 'park' THEN 1 END) AS parks,
       count(CASE WHEN poi.name = 'Parking' THEN 1 END) AS literally_named_parking" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"parking_lots":81,"parks":29,"literally_named_parking":61}
```

**Experts get the toilets.** On the ski map, toilets attached directly to a run, by the run's grade:

```bash
echo "MATCH (toilet:POI {map_id: 'map-1796960290-2', category: 'toilet'})-[:SNAPPED_TO]->(:Junction)-[run:SKI_RUN]->()
RETURN run.difficulty AS on_a_run_graded, count(DISTINCT toilet) AS toilets
ORDER BY toilets DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"on_a_run_graded":"expert","toilets":9}
{"on_a_run_graded":"beginner","toilets":6}
{"on_a_run_graded":"intermediate","toilets":1}
```

That is one toilet every 6.9 km of expert run, every 12.9 km of beginner run, and one for all 43 km of intermediate run.

**Lunch, then straight to the onsen.** The one restaurant on the ski map from which you can ski to the hot spring without taking off your skis:

```bash
echo "MATCH (lunch:POI {map_id: 'map-1796960290-2', category: 'restaurant'}), (onsen:POI {map_id: 'map-1796960290-2', category: 'bath'})
MATCH apres = shortestPath((lunch)-[:SNAPPED_TO|SKI_RUN*..60]-(onsen))
RETURN lunch.id AS restaurant, onsen.name AS onsen,
       round(reduce(total = 0.0, segment IN relationships(apres) | total + segment.distance_m)) AS meters,
       [segment IN relationships(apres) WHERE type(segment) = 'SKI_RUN' | segment.difficulty] AS runs" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"restaurant":"map-1796960290-2-poi_17","onsen":"いこいの湯宿　いろは","meters":769.0,"runs":["expert","beginner","beginner"]}
```

**Where three kinds of path meet.** Junctions where a road, a walkway and a hiking trail all start, per map:

```bash
echo "MATCH (junction:Junction)-[segment:PATH_TO]->()
WITH junction, collect(DISTINCT segment.path_type) AS kinds
WHERE size(kinds) = 3
MATCH (map:MapRecord {id: junction.map_id})
RETURN map.map_type AS map, count(*) AS triple_points ORDER BY triple_points DESC" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"map":"town","triple_points":14}
{"map":"park","triple_points":7}
{"map":"ski","triple_points":3}
```

### Draw the results in the terminal

`trailgraph-plot` draws query results as a map in the terminal. Pipe `relate query --mode jsonl` output into it, and return paths, nodes or relationships (with their end nodes) instead of only numbers. It places every node at its `lat` / `lon` and follows each edge's traced bends (`mid`). Edges are colored by path type, ski run grade or lift. POIs and path ends get numbered markers. Each returned path is also listed step by step, with consecutive segments of one kind merged and a lift ridden downhill flagged. Rows that return `lat` and `lon` columns become markers too.

```bash
cargo build --release --bin trailgraph-plot   # needs no server or VLM
```

The three ski descents from above, now returning the paths:

```bash
echo "MATCH (gondola:POI {name: 'ゴンドラ中間駅'}), (stop:POI {map_id: 'map-1796960290-2'})
WHERE stop.category IN ['restaurant', 'toilet', 'first_aid']
MATCH descent = shortestPath((gondola)-[:SNAPPED_TO|SKI_RUN*..60]-(stop))
RETURN descent, round(reduce(total = 0.0, segment IN relationships(descent) | total + segment.distance_m)) AS meters
ORDER BY meters LIMIT 3" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl | target/release/trailgraph-plot
```

```text
3 rows · 16 nodes · 18 relationships · 3 paths
┌───────────────────────────────────────────────────────────────────────── N↑ ─┐
│                                    3⠂                                        │
│                                     ⠈⠂                                       │
│                       2               ⠃                                      │
│                   ⣀ ⠊                  ⠑                                ⢀⣀⠤⣤⠖│
│               ⢀ ⠔                     ⣀⠤⠓                  ⣀⡀   ⣀⣤⢤⡠⠤⠒⠒⠉⠁⡠⠊  │
│            ⢀⠤⠂⠁                   ⢀⡠⠒⢫ ⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⡠⠤⠤⠔⠒⠒⠉⠉⠉ ⢣⡠⣴⠾⠛⠊⠁   4⠔⠉    │
│          ⢀⠔⠁                   ⣀⠤⠊⠁   ⠉                                      │
│        ⡠⠊⠁                 ⣀⠤⠒⠉                                              │
│     ⢀⢔⠊                ⣀⠤⠒⠉                                                  │
│    ⡠⠃ ⠑⠒⠢⠤⠒⠒⠒⠉⠑⠴⠚⢳⡀⣀⠤⠒⠉                                                      │
│  ⡠⠊               ⠉                                                          │
│⠴1                                                                            │
└──────────────────────────────────────────────────────────────────────────────┘
 ├───────────────┤ 200 m

  ━━━ beginner run       5 segments     976 m
  ━━━ expert run         9 segments     714 m
  ⠒ ⠒ POI connector      4 segments     267 m

  1 ゴンドラ中間駅 (station)
  2 Restaurant (restaurant)
  3 Toilet (toilet)
  4 Toilet (toilet)

row 1 `descent` · 5 segments · 357 m
  1 ゴンドラ中間駅 ─POI connector 11 m→ ─expert run 216 m ×3→ ─POI connector 131 m→ 2 Restaurant

row 2 `descent` · 8 segments · 689 m
  1 ゴンドラ中間駅 ─POI connector 11 m→ ─expert run 97 m ×2→ ─beginner run 181 m→ ─expert run 290 m ×3→ ─POI connector 110 m→ 3 Toilet

row 3 `descent` · 11 segments · 1.3 km
  1 ゴンドラ中間駅 ─POI connector 11 m→ ─expert run 97 m ×2→ ─beginner run 181 m→ ─expert run 247 m ×2→ ─beginner run 613 m ×3→ ─expert run 89 m→ ─POI connector 16 m→ 4 Toilet
```

In a terminal the runs are green, blue and bold white by grade, lifts yellow, roads gray and walkways green, and POI connectors are dotted. `--width` and `--height` set the size (by default it fits the terminal), and `--no-color` or `NO_COLOR` turns colors off.

To see a path on the whole network, add a second statement that returns the network. Edges that are not on a returned path are drawn in gray as context. `--max-rows 0` lifts `relate`'s 100-row limit:

```bash
echo "MATCH (shrine:POI {name: '夏見日枝神社'}), (bath:POI {name: '湯楽の里'})
MATCH walk = shortestPath((shrine)-[:SNAPPED_TO|PATH_TO*..80]-(bath))
RETURN walk;
MATCH (from:Junction {map_id: 'map-1796963138-2'})-[segment:PATH_TO]->(to:Junction) RETURN from, segment, to" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl --max-rows 0 | target/release/trailgraph-plot
```

The same works for any subgraph. For example, every lift on the ski map:

```bash
echo "MATCH (from:Junction {map_id: 'map-1796960290-2'})-[lift:LIFT_TO]->(to:Junction)
RETURN from, lift, to" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl --max-rows 0 | target/release/trailgraph-plot
```

### Show a map's photo in the terminal

A `.rl` file exported by this version carries each map's photo as a `:MapImage` node: `image_of` is the map id, `role` is `photo` (the image the map is drawn on) or `original` (a rectified map's photo before rectification), and the bytes are stored as base64 text in `data_base64`:

```bash
echo "MATCH (image:MapImage)
RETURN image.image_of AS map_id, image.role AS role, image.mime AS mime, image.byte_count AS bytes" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl
```

```jsonl
{"map_id":"map-1796959911-2","role":"photo","mime":"image/jpeg","bytes":123733}
{"map_id":"map-1796960290-2","role":"photo","mime":"image/png","bytes":4462579}
{"map_id":"map-1796960290-2","role":"original","mime":"image/jpeg","bytes":602662}
{"map_id":"map-1796963138-2","role":"photo","mime":"image/jpeg","bytes":80294}
```

To see a photo, return its `data_base64`, extract it with `jq`, decode it, and pipe the image into a terminal image viewer such as [chafa](https://hpjansson.org/chafa/), which uses the Kitty, iTerm2 or Sixel graphics protocol when the terminal has one and character art otherwise. The park map's photo:

```bash
echo "MATCH (image:MapImage {image_of: 'map-1796959911-2', role: 'photo'})
RETURN image.data_base64 AS data_base64" | relate query --database demo/trailgraph-20261211-1333.rl --read-only --mode jsonl | jq -r .data_base64 | base64 -d | chafa -
```

In Kitty, `kitten icat` in place of `chafa -` shows the photo at full resolution. To keep the file instead, replace `chafa -` with `> park-map.jpg`; `mime` gives the extension.

## License

TrailGraph is released under the [MIT License](LICENSE).

The book is licensed separately: the text and the figures of [`docs/TRAILGRAPH_GUIDE.md`](docs/TRAILGRAPH_GUIDE.md), `docs/assets/`, the drawings of `book/`, and the PDF and website made from them are under [CC BY 4.0](book/LICENSE). Copy, share and adapt them, as long as you credit Alexandre Krispin with a link to <https://alexandre-k.github.io/trailgraph/>, link to the license and say what you changed. The code in the book and the scripts that build it are also under MIT.
