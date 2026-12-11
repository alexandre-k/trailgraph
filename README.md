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
- [Sample Cypher queries](#sample-cypher-queries)
  - [Query the park map](#query-the-park-map)
  - [List the maps in a file](#list-the-maps-in-a-file)
  - [Query the ski map](#query-the-ski-map)
  - [See where the data came from](#see-where-the-data-came-from)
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

## Sample Cypher queries

The two demo files in `demo/` can be queried with the `relate` CLI (v1.5) without starting TrailGraph. Each query below is one shell command that pipes the Cypher into `relate query`, so you can paste and run them one at a time; the real output follows each one.

To explore the same maps in the app, import a file: **History → Import & Merge → Choose File** (or **History → Import .rl** on the browser-storage site), or from the command line:

```bash
curl -X POST localhost:3000/api/database/import --data-binary @demo/trailgraph-20261211-0902.rl
```

Imports merge into your own maps and never replace them, so importing a file twice adds nothing. A `.rl` file carries each map's photo, so imported maps open on their photo; a file from an older version has none, and those maps show on the satellite view.

### Query the park map

[`demo/trailgraph-20261210-2143.rl`](demo/trailgraph-20261210-2143.rl) is the graph from the screenshots: a scanned neighborhood map of Natsumi, Funabashi (map id `map-1796904194-2`) with 338 junctions, 23 POIs, 936 `:PATH_TO` edges (each segment stored in both directions), 23 `:SNAPPED_TO` and 130 `:NEAR` links. The queries open it read-only (`--read-only`), so the file is never changed.

What is on the map, grouped by category:

```bash
echo "MATCH (poi:POI) WHERE poi.category <> 'pin'
RETURN poi.category AS category, count(*) AS pois, collect(poi.name) AS names
ORDER BY pois DESC" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl
```

```jsonl
{"category":"bus_stop","pois":6,"names":["夏見台団地","夏見台","七軒家","夏見","夏見台団地","塚田"]}
{"category":"store","pois":4,"names":["ニシナマサキ ストア","ベルク","DCM","マツモトキヨシ"]}
{"category":"shrine","pois":2,"names":["夏見日枝神社","塚田稲荷神社"]}
...
```

How many meters of each kind of path were traced:

```bash
echo "MATCH ()-[segment:PATH_TO]->()
RETURN segment.path_type AS path_type, count(*) AS edges, round(sum(segment.distance_m)) AS total_m
ORDER BY total_m DESC" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl
```

```jsonl
{"path_type":"road","edges":558,"total_m":46620.0}
{"path_type":"hiking_trail","edges":332,"total_m":19108.0}
{"path_type":"walkway","edges":46,"total_m":2200.0}
```

The five closest places to a GPS position, as the crow flies:

```bash
echo "MATCH (poi:POI) WHERE poi.category <> 'pin'
RETURN poi.name AS poi, poi.category AS category,
       round(point.distance(point({latitude: poi.lat, longitude: poi.lon}),
                            point({latitude: 35.7160, longitude: 139.9850}))) AS meters
ORDER BY meters LIMIT 5" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl
```

```jsonl
{"poi":"マツモトキヨシ","category":"store","meters":290.0}
{"poi":"船橋総合病院","category":"hospital","meters":355.0}
{"poi":"船橋中学校","category":"school","meters":408.0}
...
```

A walk from the shrine to the hot spring bath over the graph (`shortestPath` finds the fewest segments; the app's router weighs them by distance):

```bash
echo "MATCH (shrine:POI {name: '夏見日枝神社'}), (bath:POI {name: '湯楽の里'})
MATCH walk = shortestPath((shrine)-[:SNAPPED_TO|PATH_TO*..80]-(bath))
RETURN length(walk) AS segments,
       round(reduce(total = 0.0, segment IN relationships(walk) | total + segment.distance_m)) AS meters" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl
```

```jsonl
{"segments":9,"meters":328.0}
```

Which places can only be reached over a segment that is not step-free (stairs, unpaved trail):

```bash
echo "MATCH (poi:POI)-[:SNAPPED_TO]->(:Junction)-[segment:PATH_TO]->()
WHERE segment.step_free = false AND poi.category <> 'pin'
RETURN DISTINCT poi.name AS poi, poi.category AS category" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl
```

```jsonl
{"poi":"ベルク","category":"store"}
{"poi":"塚田南小学校","category":"school"}
{"poi":"湯楽の里","category":"bath"}
{"poi":"夏見台","category":"bus_stop"}
```

What else sits within three path segments of each shrine:

```bash
echo "MATCH (shrine:POI {category: 'shrine'})-[:SNAPPED_TO]->(:Junction)
      -[:PATH_TO*1..3]->(:Junction)<-[:SNAPPED_TO]-(nearby:POI)
WHERE nearby <> shrine AND nearby.category <> 'pin'
RETURN shrine.name AS shrine, collect(DISTINCT nearby.name) AS nearby" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl
```

```jsonl
{"shrine":"塚田稲荷神社","nearby":["マツモトキヨシ","船橋総合病院"]}
```

The distance-weighted router, `CALL trailgraph.route_from_gps($user_lat, $user_lon, $target_poi_name)`, is registered by the TrailGraph server, so it runs in the app's Cypher drawer but not in the standalone `relate` CLI.

### List the maps in a file

One `.rl` file can hold many maps. [`demo/trailgraph-20261211-0902.rl`](demo/trailgraph-20261211-0902.rl) has the park map above plus a ski map of Niseko, Hokkaido. Each scanned map has one `:MapRecord`; the queries from here on use this file:

```bash
echo "MATCH (map:MapRecord)
RETURN map.id AS map_id, map.map_type AS type, map.node_count AS junctions, map.edge_count AS edges,
       map.poi_count AS pois, round(map.center_lat, 4) AS lat, round(map.center_lon, 4) AS lon,
       datetime({epochSeconds: map.created_at}) AS scanned
ORDER BY scanned" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"map_id":"map-1796904194-2","type":"park","junctions":338,"edges":445,"pois":23,"lat":35.7156,"lon":139.9841,"scanned":"2026-12-10T12:05:53Z"}
{"map_id":"map-1796945781-2","type":"ski","junctions":1732,"edges":4216,"pois":184,"lat":42.8689,"lon":140.6743,"scanned":"2026-12-10T23:44:10Z"}
```

### Query the ski map

The Niseko map (`map-1796945781-2`, in the same file) has `:SKI_RUN` edges graded beginner, intermediate or expert, and one-way `:LIFT_TO` edges going uphill. Runs and lifts have no names or elevation, so the queries below use grades, lift direction and the POIs attached to the graph.

Kilometers of run per grade (each run segment is stored in both directions, hence the halving):

```bash
echo "MATCH ()-[run:SKI_RUN {map_id: 'map-1796945781-2'}]->()
RETURN run.difficulty AS difficulty, count(*) / 2 AS segments, round(sum(run.distance_m) / 2000.0, 1) AS km
ORDER BY km DESC" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"difficulty":"beginner","segments":481,"km":77.9}
{"difficulty":"expert","segments":339,"km":66.0}
{"difficulty":"intermediate","segments":277,"km":45.8}
```

The longest lift rides and the station where you board them:

```bash
echo "MATCH (station:POI {map_id: 'map-1796945781-2'})-[:SNAPPED_TO]->(:Junction)-[lift:LIFT_TO]->(:Junction)
RETURN station.name AS boarding_station, round(lift.distance_m) AS ride_m
ORDER BY ride_m DESC LIMIT 5" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"boarding_station":"Lift station","ride_m":1603.0}
{"boarding_station":"Lift station","ride_m":1321.0}
{"boarding_station":"Lift station","ride_m":1194.0}
{"boarding_station":"Lift station","ride_m":1023.0}
{"boarding_station":"ACE-2B","ride_m":908.0}
```

From the gondola summit to the nearest restaurant, toilet or first aid post, on runs only, with the grade of each run on the way. This lets you check what level a route needs before you set off:

```bash
echo "MATCH (summit:POI {name: 'ゴンドラ山頂駅'}), (stop:POI {map_id: 'map-1796945781-2'})
WHERE stop.category IN ['restaurant', 'toilet', 'first_aid']
MATCH descent = shortestPath((summit)-[:SNAPPED_TO|SKI_RUN*..60]-(stop))
RETURN stop.category AS category, length(descent) AS segments,
       round(reduce(total = 0.0, segment IN relationships(descent) | total + segment.distance_m)) AS meters,
       [segment IN relationships(descent) WHERE type(segment) = 'SKI_RUN' | segment.difficulty] AS runs
ORDER BY meters LIMIT 3" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"category":"restaurant","segments":7,"meters":1758.0,"runs":["intermediate","expert","expert","expert","expert"]}
{"category":"restaurant","segments":12,"meters":2229.0,"runs":["intermediate","expert","expert","intermediate","beginner","intermediate","expert","expert","expert","expert"]}
{"category":"toilet","segments":19,"meters":2943.0,"runs":["intermediate","expert","expert","intermediate","intermediate","intermediate","intermediate","intermediate","intermediate","beginner","beginner","beginner","expert","expert","beginner","beginner","beginner"]}
```

`shortestPath` finds the fewest segments, and the graph stores no elevation, so it does not check that a run is ridden downhill. Adding a difficulty filter to `shortestPath` (for example `WHERE none(... = 'expert')`) makes Relate 1.5 search for over two minutes on this map, so the app's router is the place for grade-aware routing.

Where the ski patrol is, and the grade of the runs next to each post:

```bash
echo "MATCH (patrol:POI {map_id: 'map-1796945781-2', category: 'first_aid'})-[:SNAPPED_TO]->(:Junction)-[run:SKI_RUN]->()
RETURN patrol.id AS first_aid, round(patrol.lat, 4) AS lat, round(patrol.lon, 4) AS lon,
       collect(DISTINCT run.difficulty) AS on_runs" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"first_aid":"map-1796945781-2-poi_6","lat":42.8778,"lon":140.6645,"on_runs":["beginner"]}
{"first_aid":"map-1796945781-2-poi_21","lat":42.836,"lon":140.6342,"on_runs":["beginner"]}
{"first_aid":"map-1796945781-2-poi_27","lat":42.8889,"lon":140.7015,"on_runs":["expert"]}
```

Ski-in, ski-out places to stay or soak (lodges and baths attached directly to a run):

```bash
echo "MATCH (stay:POI {map_id: 'map-1796945781-2'})-[:SNAPPED_TO]->(:Junction)-[:SKI_RUN]->()
WHERE stay.category IN ['landmark', 'bath']
RETURN DISTINCT stay.name AS ski_in_ski_out" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"ski_in_ski_out":"いこいの湯宿　いろは"}
{"ski_in_ski_out":"Cotton farm"}
{"ski_in_ski_out":"いこいの湯宿いろは"}
{"ski_in_ski_out":"ポムドテール"}
```

The inn いろは appears twice because OpenStreetMap has it as two features, a bath and a lodging, spelled with and without a full-width space.

### See where the data came from

TrailGraph combines three sources: paths traced from the photo by computer vision, labels and POIs read by the VLM, and OpenStreetMap data merged in for the same area. Every path, run and lift edge records its origin in `source` (who supplied it) and `extraction` (how its line was made):

```bash
echo "MATCH ()-[segment]->()
WHERE segment.map_id = 'map-1796945781-2' AND type(segment) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO']
RETURN segment.source AS source, segment.extraction AS extraction,
       count(*) AS edges, round(sum(segment.distance_m) / 1000.0, 1) AS km
ORDER BY edges DESC" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"source":"osm","extraction":"osm","edges":2765,"km":517.9}
{"source":"unified-cv-vlm","extraction":"traced","edges":1036,"km":180.4}
{"source":"reextract_manual","extraction":"poi_snap","edges":298,"km":3.5}
{"source":"osm","extraction":"traced","edges":236,"km":19.3}
{"source":"unified-cv-vlm","extraction":"bridged","edges":179,"km":19.0}
{"source":"merge","extraction":"poi_snap","edges":68,"km":5.9}
{"source":"reextract_vlm","extraction":"poi_snap","edges":2,"km":0.2}
```

- `osm`: imported from OpenStreetMap.
- `unified-cv-vlm` + `traced`: a line traced on the photo by computer vision, typed and graded with the VLM's help.
- `unified-cv-vlm` + `bridged`: a short connector that closes a gap between traced lines.
- `poi_snap`: a connector from a POI onto the nearest path. Its `source` is `reextract_manual` for a hand-placed POI, `reextract_vlm` for a POI the VLM found, and `merge` for one attached during the OSM merge.

POIs from OpenStreetMap carry `source: 'osm'`, and those from the scan have no `source`:

```bash
echo "MATCH (poi:POI {map_id: 'map-1796945781-2'})
RETURN coalesce(poi.source, 'map scan') AS source, count(*) AS pois" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"source":"map scan","pois":34}
{"source":"osm","pois":150}
```

The raw OpenStreetMap features fetched for a map are kept as `:OsmSeed` nodes (with the OSM id, version and tags), so later merges can tell what changed:

```bash
echo "MATCH (seed:OsmSeed)
RETURN seed.osm_map_id AS map_id, seed.feature_class AS feature_class, count(*) AS osm_features
ORDER BY osm_features DESC" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl
```

```jsonl
{"map_id":"map-1796945781-2","feature_class":"poi","osm_features":788}
{"map_id":"map-1796945781-2","feature_class":"path","osm_features":611}
{"map_id":"map-1796945781-2","feature_class":"ski_run","osm_features":206}
{"map_id":"map-1796945781-2","feature_class":"lift","osm_features":31}
```

### Draw the results in the terminal

`trailgraph-plot` draws query results as a map in the terminal. Pipe `relate query --mode jsonl` output into it, and return paths, nodes or relationships (with their end nodes) instead of only numbers. It places every node at its `lat` / `lon` and follows each edge's traced bends (`mid`). Edges are colored by path type, ski run grade or lift. POIs and path ends get numbered markers. Each returned path is also listed step by step, with consecutive segments of one kind merged and a lift ridden downhill flagged. Rows that return `lat` and `lon` columns become markers too.

```bash
cargo build --release --bin trailgraph-plot   # needs no server or VLM
```

The three ski descents from above, now returning the paths:

```bash
echo "MATCH (summit:POI {name: 'ゴンドラ山頂駅'}), (stop:POI {map_id: 'map-1796945781-2'})
WHERE stop.category IN ['restaurant', 'toilet', 'first_aid']
MATCH descent = shortestPath((summit)-[:SNAPPED_TO|SKI_RUN*..60]-(stop))
RETURN descent, round(reduce(total = 0.0, segment IN relationships(descent) | total + segment.distance_m)) AS meters
ORDER BY meters LIMIT 3" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl | target/release/trailgraph-plot
```

```text
3 rows · 32 nodes · 31 relationships · 3 paths
┌───────────────────────────────────────────────────────────────────────── N↑ ─┐
│                                                     ⢀2  3⠂                   │
│                                                 ⢀⠤⠒⠂   ⢀⠤⠊                   │
│                                             ⢀⡠⠔⠊⠁ ⢀⣀⡠⠔⠊⠁                     │
│                                          ⢀⠤⠊⠁ ⢠⠤⠒⠉⠁                          │
│                                  ⢀⣀⠤⠤⠒⠒⣪⠟⠊  ⢀⡠⠊                              │
│                                   1  ⢠⡴⠋    ⡎                                │
│                                      ⣾⠁    ⠈⡆                                │
│                                      ⢇   ⣀⠤⠒⠁                                │
│                                      ⠸⡤⠒⠉                                    │
│                                      ⢀⠇                                      │
│                                    ⠰⡺⠋                                       │
│                                    ⢠⠃                                        │
│                                    ⡇                                         │
│                                   ⠘⡄                                         │
│                                    ⠈⢆⡀                                       │
│                     4            ⣀⠤⠒⠊⠁                                       │
│                   ⣠⣚⣀⣀⣀     ⣀⣀⠤⠒⠉                                            │
│                      ⣰⣁⡠⠔⠒⠉⠉                                                 │
└──────────────────────────────────────────────────────────────────────────────┘
 ├─────────┤ 500 m

  ━━━ expert run           11 segments    2.4 km
  ━━━ intermediate run      9 segments    1.7 km
  ━━━ beginner run          7 segments     988 m
  ⠒ ⠒ POI connector         4 segments     285 m

  1 ゴンドラ山頂駅 (station)
  2 Restaurant (restaurant)
  3 Restaurant (restaurant)
  4 Toilet (toilet)

row 1 `descent` · 7 segments · 1.8 km
  1 ゴンドラ山頂駅 ─POI connector 0 m→ ─intermediate run 349 m→ ─expert run 1.3 km ×4→ ─POI connector 136 m→ 2 Restaurant

row 2 `descent` · 12 segments · 2.2 km
  1 ゴンドラ山頂駅 ─POI connector 0 m→ ─intermediate run 349 m→ ─expert run 493 m ×2→ ─intermediate run 428 m→ ─beginner run 26 m→ ─intermediate run 265 m→ ─expert run 554 m ×4→ ─POI connector 114 m→ 3 Restaurant

row 3 `descent` · 19 segments · 2.9 km
  1 ゴンドラ山頂駅 ─POI connector 0 m→ ─intermediate run 349 m→ ─expert run 493 m ×2→ ─intermediate run 647 m ×6→ ─beginner run 551 m ×3→ ─expert run 457 m ×2→ ─beginner run 411 m ×3→ ─POI connector 35 m→ 4 Toilet
```

In a terminal the runs are green, blue and bold white by grade, lifts yellow, roads gray and walkways green, and POI connectors are dotted. `--width` and `--height` set the size (by default it fits the terminal), and `--no-color` or `NO_COLOR` turns colors off.

To see a path on the whole network, add a second statement that returns the network. Edges that are not on a returned path are drawn in gray as context. `--max-rows 0` lifts `relate`'s 100-row limit:

```bash
echo "MATCH (shrine:POI {name: '夏見日枝神社'}), (bath:POI {name: '湯楽の里'})
MATCH walk = shortestPath((shrine)-[:SNAPPED_TO|PATH_TO*..80]-(bath))
RETURN walk;
MATCH (from:Junction)-[segment:PATH_TO]->(to:Junction) RETURN from, segment, to" | relate query --database demo/trailgraph-20261210-2143.rl --read-only --mode jsonl --max-rows 0 | target/release/trailgraph-plot
```

The same works for any subgraph. For example, every lift on the ski map:

```bash
echo "MATCH (from:Junction {map_id: 'map-1796945781-2'})-[lift:LIFT_TO]->(to:Junction)
RETURN from, lift, to" | relate query --database demo/trailgraph-20261211-0902.rl --read-only --mode jsonl --max-rows 0 | target/release/trailgraph-plot
```

### Show a map's photo in the terminal

A `.rl` file exported by this version carries each map's photo as a `:MapImage` node: `image_of` is the map id, `role` is `photo` (the image the map is drawn on) or `original` (a rectified map's photo before rectification), and the bytes are stored as base64 text in `data_base64`. [`demo/trailgraph-20261211-1215.rl`](demo/trailgraph-20261211-1215.rl) holds the same two maps as above, with their photos:

```bash
echo "MATCH (image:MapImage)
RETURN image.image_of AS map_id, image.role AS role, image.mime AS mime, image.byte_count AS bytes" | relate query --database demo/trailgraph-20261211-1215.rl --read-only --mode jsonl
```

```jsonl
{"map_id":"map-1796904194-2","role":"photo","mime":"image/jpeg","bytes":113966}
{"map_id":"map-1796945781-2","role":"photo","mime":"image/png","bytes":4489350}
{"map_id":"map-1796945781-2","role":"original","mime":"image/jpeg","bytes":602662}
```

To see a photo, return its `data_base64`, extract it with `jq`, decode it, and pipe the image into a terminal image viewer such as [chafa](https://hpjansson.org/chafa/), which uses the Kitty, iTerm2 or Sixel graphics protocol when the terminal has one and character art otherwise. The park map's photo:

```bash
echo "MATCH (image:MapImage {image_of: 'map-1796904194-2', role: 'photo'})
RETURN image.data_base64 AS data_base64" | relate query --database demo/trailgraph-20261211-1215.rl --read-only --mode jsonl | jq -r .data_base64 | base64 -d | chafa -
```

In Kitty, `kitten icat` in place of `chafa -` shows the photo at full resolution. To keep the file instead, replace `chafa -` with `> park-map.jpg`; `mime` gives the extension.

## License

TrailGraph is released under the [MIT License](LICENSE).
