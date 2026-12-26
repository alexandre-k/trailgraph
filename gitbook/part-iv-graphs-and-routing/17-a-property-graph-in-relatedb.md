# 17. A property graph in RelateDB

{% hint style="success" %}
**History: Leonhard Euler and the Seven Bridges of Königsberg (1736).**
In the 1730s, citizens of the Prussian city of Königsberg (now Kaliningrad) loved strolling across the Pregel River, whose two islands were joined to the north and south banks by **seven bridges**. A favourite Sunday puzzle haunted the town: *can you take a single walk that crosses every bridge **exactly once**?* Nobody could find a route, yet nobody could prove it impossible either. In 1736, the 29-year-old Swiss mathematician **Leonhard Euler** solved the riddle with a stroke of radical minimalism: he **threw away the map's geometry**—the river's width, the island shapes, the bridge lengths in metres—and reduced the entire city to **4 dots** (landmasses) and **7 lines** (bridges). Counting how many lines touched each dot (its **degree**: 3, 3, 3, and 5—all odd!), Euler observed that every time you pass *through* an intermediate landmass you must enter by one bridge and leave by another, consuming bridges in pairs. At most two dots (start and finish) can have odd degree; with four odd dots, the walk is **mathematically impossible**. By discarding metric geometry to study pure **incidence topology**, Euler invented **graph theory**—and every modern property graph (`(:Junction)-[:PATH_TO]->(:Junction)`) is a direct descendant of his 1736 sketch!
{% endhint %}

{% hint style="info" %}
![Leonhard Euler (1707–1783)](../assets/portraits/euler.png)

**Leonhard Euler (1707–1783)** — *The Inventor of Graph Theory and Master of Mathematical Abstraction.*
Working in St. Petersburg and Berlin—and producing nearly half of his monumental output *after going completely blind*—Euler founded graph theory, topology, and much of modern notation ($e$, $i$, $f(x)$, $\Sigma$). His 1736 Königsberg paper (*Solutio problematis ad geometriam situs pertinentis*) gave us the exact abstraction behind TrailGraph's nodes, edges, vertex degrees, and **Eulerian trails** (walks that never repeat an edge—the very rule openCypher enforces nearly three centuries later!).
{% endhint %}

### 17.1 The model

A **property graph** has nodes and directed relationships, each with a label (or type) and key–value properties. A trail network is one almost by definition: junctions are nodes, path segments are relationships, and a place is a node linked to the junction where it meets the paths. TrailGraph stores every map in **RelateDB**, an embedded graph database (one file, `trailgraph.rl`, no separate database daemon) queried in **Cypher**.

Each uploaded map gets a unique `map_id` (for example `map-1796959911-2` for Gyoda park or `map-1796960290-2` for Niseko), stamped on its routable nodes and relationships as both `map_id` and the older `scn` ("scenario"), so maps stay cleanly isolated inside one `.rl` file. A fresh install starts with an empty database: there are no built-in demo maps.

![TrailGraph's property-graph topology populated with real nodes and edges around the Ace family pair chairlift on Niseko (`map-1796960290-2`) in `demo/trailgraph-20261211-1333.rl`: metadata (`:MapRecord`, `:MapImage`, isolated `:OsmSeed`), attached `:POI` nodes, one-way uphill `:LIFT_TO`, bidirectional `:SKI_RUN` pairs, and the non-walkable dashed `:NEAR` halo.](../assets/graph_schema_visual_map.png)

**Node labels.**

- `:MapRecord {id, map_id, name, map_type, created_at, image_width, image_height, center_lat, center_lon, min_lat, max_lat, min_lon, max_lon, transform_json, image_path, vlm_status, source, node_count, poi_count, edge_count}`, plus, for a rectified map, `original_image_path, original_width, original_height, original_model_json` (and `osm_tolerance_m, osm_changeset_id` when OSM merge runs).
- `:Junction {id, name, kind: 'junction', lat, lon, px_x, px_y, split, scn, map_id, hidden: true, goal: false}`; `split: true` marks junctions created by snapping a POI onto an edge.
- `:POI {id, name, name_en, kind, category, lat, lon, px_x, px_y, scn, map_id, hidden: false, goal, snapped}`; POIs merged from OpenStreetMap also carry `source: 'osm'`, whereas scanned POIs omit `source` (and **325 of 424** POIs in `demo/trailgraph-20261211-1333.rl` have `name_en: null`!).
- `:MapImage {image_of, role, mime, byte_count, data_base64}` (`src/graph/map_images.rs`): carries each map's work `photo` (and rectified `original`) inside exported `.rl` bundles. Notice it deliberately has **no `scn` or `map_id`** property, so routing, map readers, and deletes never accidentally touch megabyte base64 blobs!
- `:OsmSeed`, `:OsmRemovalCandidate`, `:OsmChangeset` (`src/graph/osm_store.rs`): OpenStreetMap conflation cache and audit state, isolated behind `osm_map_id` (not `scn` / `map_id`), so routing and share exports stay completely blind to them.

**Relationship types.** Walkable ones (`TRAVERSABLE_RELATIONSHIP_TYPES` in `src/graph/proximity.rs`) are `PATH`, `PATH_TO`, `SNAPPED_TO`, `LIFT_TO`, `SKI_RUN` and `EXIT_TO`. Every path edge carries `{id, mid, dist_m, distance_m, length_m, kind, path_type, grade, line_style, extraction, difficulty, step_free, source, scn, map_id, color, bridged, confidence, bidirectional}`.

- `(:Junction)-[:PATH_TO]->(:Junction)`: roads, walkways, trails (`path_type` `road`, `walkway`, `hiking_trail`; dashed strokes become trails), stored **in both directions** (a forward edge like `map-1796959911-2-e_0` and a `-rev` twin `map-1796959911-2-e_0-rev` with the flat `mid` vertex list reversed).
- `(:Junction)-[:SKI_RUN]->(:Junction)`: runs, stored in both directions, `difficulty` `beginner` / `intermediate` / `expert`. On Niseko (`map-1796960290-2`), that is 956 beginner edges (478 segments, 77.6 km), 696 expert edges (348 segments, 61.8 km), and 506 intermediate edges (253 segments, 43.2 km).
- `(:Junction)-[:LIFT_TO]->(:Junction)`: lifts, **one direction only**, uphill (`bidirectional: false`). On the image "up" is assumed to be uphill: `merge.rs` swaps a lift's ends so that it runs from the larger image $y$ to the smaller (`orient_lifts_by_image_y`). On Niseko (`map-1796960290-2`), `Ace family pair` (`osm-j1`) rides **839.2 m uphill** to `osm-j2` (`1` `:LIFT_TO` edge), while querying the reverse direction `osm-j2 -> osm-j1` returns **0**!
- `(:POI)-[:SNAPPED_TO]->(:Junction)`: `{dist_m, snap_px, difficulty: 'easy', step_free: true, source: 'merge', …}`, plus a pair of `PATH_TO` edges of `extraction: 'poi_snap'` so routers that only follow `PATH_TO` still reach the place. Routing and Cypher patterns traverse `SNAPPED_TO` in both directions.
- `:NEAR {distance_m, near_kind, radius_m}`: **never walkable**. A pre-materialized spatial fact (*"this POI is 61.1 m from `osm-j664`"* or *"dead end `osm-j36` sits 25.9 m from `osm-j13`"*), rebuilt for the whole map whenever its graph changes (`rebuild_near_links_in_connection` in `src/graph/proximity.rs`): up to `NEAR_LINKS_PER_NODE = 3` nearest junctions within `DEFAULT_NEAR_RADIUS_METERS = 120.0 m` for each POI (`poi_to_path`) and for each degree-1 dead end (`dead_end_to_path`, excluding its already-connected neighbour). Every router and map reader explicitly excludes `:NEAR`.

Here are three real `README.md`-style exploration queries verified directly against `demo/trailgraph-20261211-1333.rl`:

```sql
-- 1. Kilometres of Niseko ski run by grade (halved because runs are stored fwd + -rev)
MATCH ()-[run:SKI_RUN {map_id: 'map-1796960290-2'}]->()
RETURN run.difficulty AS difficulty,
       count(*) / 2 AS segments,
       round(sum(run.distance_m) / 2000.0, 2) AS km
ORDER BY km DESC
```

```text
{"difficulty":"beginner","segments":478,"km":77.61}
{"difficulty":"expert","segments":348,"km":61.82}
{"difficulty":"intermediate","segments":253,"km":43.16}
```

```sql
-- 2. Verify one-way uphill LIFT_TO on Ace family pair (Niseko: 839.2 m up, 0 down!)
MATCH (station:POI {id: 'map-1796960290-2-osm-node-242920053'})
      -[:SNAPPED_TO]->(bot:Junction)-[lift:LIFT_TO]->(top:Junction)
RETURN station.name AS station, bot.id AS bottom, top.id AS top,
       round(lift.distance_m, 1) AS ride_m
```

```json
{"station": "Ace family pair", "bottom": "map-1796960290-2-osm-j1",
 "top": "map-1796960290-2-osm-j2", "ride_m": 839.2}
```

```sql
-- 3. Provenance audit on Funabashi town (CV traced vs bridged vs OSM merged — 62.6 ms)
MATCH ()-[segment]->()
WHERE segment.map_id = 'map-1796963138-2'
  AND type(segment) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO']
RETURN segment.source AS source, segment.extraction AS extraction,
       count(*) AS edges, round(sum(segment.distance_m) / 1000.0, 1) AS km
ORDER BY edges DESC
```

```text
{"source":"osm","extraction":"osm","edges":3726,"km":265.3}
{"source":"unified-cv-vlm","extraction":"traced","edges":1326,"km":70.9}
{"source":"reextract_manual","extraction":"poi_snap","edges":300,"km":4.1}
{"source":"osm","extraction":"traced","edges":230,"km":11.3}
{"source":"unified-cv-vlm","extraction":"bridged","edges":66,"km":2.9}
{"source":"merge","extraction":"poi_snap","edges":62,"km":5.7}
```

{% hint style="info" %}
**There are No Dumb Questions (Chapter 17 — Schema Design)**

**Q: Wait—if a footpath lets you walk both ways, why does TrailGraph store TWO directed `:PATH_TO` relationships (`e_0` and `e_0-rev`) instead of one undirected edge?**
**A:** Two very practical reasons! First, openCypher and RelateDB require every stored relationship to have a **direction** (`->`)—there is no undirected edge primitive on disk. Second, a curved trail segment stores its intermediate bends in `mid: [lat0, lon0, lat1, lon1, …]` **ordered from start junction to end junction**! Storing a forward edge (`e_0`) and its reversed twin (`e_0-rev`, with `mid` flipped) means *any* directed query `(a)-[:PATH_TO|SKI_RUN|LIFT_TO]->(b)` can obey one-way uphill lifts (`LIFT_TO` has no `-rev` twin!) **and** draw every curved path in exact travel order without ever guessing whether to reverse `mid`!

**Q: Why bother pre-materializing 3,047 `:NEAR` relationships in RelateDB when Cypher already has `point.distance(...)`?**
**A:** Try asking *"find every dead end sitting within 40 m of another trail it isn't connected to"* using `point.distance(...)` on Funabashi town (`1,872` junctions, `312` dead ends): without a spatial R-tree index, Cypher would compute $312 \times 1,872 = \mathbf{584\,064}$ Haversine distances on every query! Pre-computing at most `3` `:NEAR` edges per POI and dead end inside Rust (`rebuild_near_links_in_connection`) turns spatial gap-hunting into an instant **$O(d_{\text{near}})$ pointer hop**—returning Gyoda park's top 11 unbridged gaps in **7.07 ms**!
{% endhint %}

### Math Room: Index-Free Adjacency vs. Relational Joins & RelateDB Page Layout

Why did TrailGraph choose an embedded property-graph database (**RelateDB**) instead of dropping two tables (`nodes` and `edges`) into SQLite? Let's compare what happens inside the CPU and disk cache when you walk a $k$-hop trail path!

**Variables and notation:**

| Symbol | Meaning | Value in `demo/trailgraph-20261211-1333.rl` |
| :--------------- | :----------------------------------------------------- | :------------------------------------------- |
| $V,\ E$ | Total nodes and total relationships in the database | $V = 9\,022$ nodes; $E = 14\,219$ relationships |
| $d_{\text{avg}}$ | Average outgoing walkable edges per `:Junction` | $2.807$ (Gyoda), $2.556$ (Niseko), $2.954$ (Funabashi) |
| $k$ | Number of hops along a queried trail path | e.g. $k = 15$ hops (Gyoda park average POI–POI path) |
| $B$ | B-tree branching factor (keys per 4 KiB disk page) | typically $B \approx 64\text{--}256$ |

**1. Relational SQL (`edges` table with a B-tree index on `from_id`).**
To step from junction $u_0$ to its neighbours, a relational engine searches a **global B-tree** indexing every edge in the entire `edges` table. A balanced binary/B-tree holding $E$ entries has height $\log_B E$ pages and requires $\approx \log_2 E$ key comparisons per lookup. Walking a $k$-hop chain performs $k$ independent index probes (a $k$-way self-join):
$$T_{\text{SQL}}(k, E) = O\!\left(k \cdot (\log_2 E + d_{\text{avg}})\right).$$
Notice the hidden villain: **$\log_2 E$ depends on the TOTAL size of the database!** Even if you only care about tiny 254-junction Gyoda park, stuffing 100 other scanned maps into `edges` grows $E$ from $14\,219$ ($\log_2 E \approx 13.8$) to $1\,400\,000$ ($\log_2 E \approx 20.4$), forcing deeper B-tree traversals and colder cache lines on *every single hop*.

**2. Native Graph Storage (Index-Free Adjacency in RelateDB).**
Inside a native property graph store, each node record holds a direct fixed-offset pointer (an adjacency slot / page ID) to the head of its outgoing and incoming relationship lists—like a hotel room with the exact room numbers of its neighbouring rooms written inside the door! Once you land on the starting node (one entry lookup), **zero global indexes are consulted for the next $k$ hops**:
$$T_{\text{graph}}(k) = O(k \cdot d_{\text{avg}}).$$
Look at the astonishing consequence: **$E$ disappeared from the formula!** Traversing $k = 15$ hops on Gyoda park inspects roughly $15 \times 2.807 \approx \mathbf{42}$ direct adjacency pointers—whether `trailgraph.rl` holds 3 maps ($E = 14\,219$) or 3,000 maps ($E = 14\,000\,000$)! (Look at Panel 2 of `math_cypher_explosion.png` below.)

**Worked numerical comparison on `demo/trailgraph-20261211-1333.rl`.**
Take a typical $k = 15$-hop walk on Gyoda park inside the 3-map bundle ($E = 14\,219$, $d_{\text{avg}} = 2.807$):
- **Relational B-tree self-join**: $15 \times (\lceil\log_2 14\,219\rceil + 2.81) \approx 15 \times (14 + 2.81) \approx \mathbf{252}$ index-key comparisons + page lookups across the global edge table.
- **Index-free adjacency**: $15 \times 2.81 \approx \mathbf{42}$ direct pointer dereferences—**$6\times$ fewer operations** even at just 3 maps, and completely immune to database growth!

**3. Wait—what about finding the *very first* node? (Where indexes DO matter!)**
Index-free adjacency accelerates *hopping* once you are already standing on a node, **not** finding the starting node by string `id`! If you run `EXPLAIN MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->(j:Junction) RETURN p.name LIMIT 5` in RelateDB 1.5, the planner's `MorselPipeline` emits a polite performance hint:
```text
Relate.Notification.Statement.MissingIndex:
  the equality predicate on map_id filters :POI without a range index on (:POI {map_id})
  remedy: CREATE INDEX relate_POI__map_5fid FOR (n:POI) ON (n.map_id)
```
TrailGraph felt this firsthand when persisting a 4,240-element Niseko map edge-by-edge (`MATCH (a:Junction {id: $from_id}), (b:Junction {id: $to_id}) CREATE (a)-[:SKI_RUN]->(b)`): without `id` indexes, every edge write scanned all 1,597 junctions! Adding explicit label-scoped node-ID indexes in `src/graph/browser_export.rs` (and matching endpoints by label in `persist_merged_graph` and `rebuild_near_links_in_connection`) collapsed writing Niseko from **31 seconds to 2 seconds**—a **$15.5\times$ speedup**:

```rust
// src/graph/browser_export.rs — index entry points for fast edge creation
pub fn create_node_id_indexes(database: &Database) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    for (index_name, label) in [
        ("trailgraph_junction_id", "Junction"),
        ("trailgraph_poi_id", "POI"),
    ] {
        connection
            .query(&format!(
                "CREATE INDEX {index_name} IF NOT EXISTS FOR (node:{label}) ON (node.id)"
            ))
            .map_err(to_error_string)?;
    }
    Ok(())
}
```

**RelateDB single-file page layout & embedded WAL.** Everything lives inside one binary file (`trailgraph.rl`): fixed-size storage pages hold node/relationship records and property blocks, paired with an embedded **Write-Ahead Log (WAL)** so every committed transaction is atomic and crash-safe (ACID). Calling `database.checkpoint()` folds WAL entries cleanly back into the main pages; calling `Database::open(":memory:")` runs the identical engine in RAM for unit tests and public-site read-only Cypher (`src/graph/browser_query.rs`).

### 17.2 Cypher vs SQL vs adjacency lists

{% hint style="success" %}
**History: Edgar F. Codd's 1970 Relational Revolution—and Why Graph Queries Went Back to the Chalkboard.**
In 1970, British-born IBM researcher **Edgar F. Codd** published a 12-page paper (*A Relational Model of Data for Large Shared Data Banks*) that overthrew messy, brittle mainframe pointer-chasing databases (IMS, CODASYL) by proving that *all* business data could live in simple mathematical **tables** (relations) queried declaratively with set algebra—the blueprint that gave birth to **SQL**. Codd won the 1981 Turing Award and transformed computing. Yet half a century later, when your data is a dense web of trails, lifts, and social links, forcing variable-length paths into flat tables makes SQL write tangled `WITH RECURSIVE` self-joins. In 2011, engineers at Neo4j (and later the **openCypher** community) asked a disarmingly simple question: *what if a declarative query language kept Codd's clean separation of "what I want" from "how to execute it," while letting you draw the graph right inside the text—`(a:POI)-[:SNAPPED_TO]->(j:Junction)`—just like on a chalkboard?* RelateDB speaks that exact openCypher dialect!
{% endhint %}

{% hint style="info" %}
![Edgar F. Codd (1923–2003)](../assets/portraits/codd.png)

**Edgar F. Codd (1923–2003)** — *Father of the Relational Model and Declarative Querying.*
An RAF coastal-command pilot in World War II before joining IBM Research in San Jose, Codd gave databases their mathematical spine: physical data independence, declarative set-based queries, and three-valued `NULL` logic (which we will meet face-to-face in Chapter 20!). Cypher doesn't reject Codd—it generalizes his declarative insight from flat tables to connected graphs.
{% endhint %}

Here is the exact same question asked three ways on `demo/trailgraph-20261211-1333.rl`: *for pairs of places on Gyoda park (`map-1796959911-2`), how many walkable hops apart are they?*

**1. Cypher** (the drawer's `Shortest Path` preset, verbatim):

```sql
MATCH (a:POI {map_id: $map_id}), (b:POI {map_id: $map_id})
WHERE a.id <> b.id
MATCH p = shortestPath(
  (a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO|PATH*1..30]-(b)
)
RETURN a.name AS from_poi, b.name AS to_poi, length(p) AS hops
LIMIT 5
```

On Gyoda park (`map-1796959911-2`), RelateDB 1.5 answers the first 5 pairs immediately (`東入口 → 駐車場`: 4 hops; `東入口 → 東区域`: 10 hops; `東入口 → レストランコーナー`: 15 hops)—and computes `shortestPath` from `北入口` to **all 60 other POIs** (58 reachable, max 27 hops, average 15.1 hops) in just **18.88 ms**!

**2. SQL** (nodes and edges as flat tables, using a recursive common table expression; one start node at a time):

```sql
WITH RECURSIVE reach(node_id, hops) AS (
  SELECT e.to_id, 1 FROM edges e
   WHERE e.from_id = :start
     AND e.type IN ('PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO')
  UNION
  SELECT e.to_id, r.hops + 1 FROM reach r
    JOIN edges e ON e.from_id = r.node_id
   WHERE r.hops < 30
     AND e.type IN ('PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO')
)
SELECT n.name, MIN(r.hops) AS hops FROM reach r
  JOIN nodes n ON n.id = r.node_id
 WHERE n.label = 'POI' GROUP BY n.name;
```

(`UNION` without `ALL` stops re-visiting identical `(node, hops)` rows, but the recursion still explores by hop count rather than settling each node once; a production SQL version has to track a visited array manually.)

**3. In-memory adjacency list** (what TrailGraph's Rust router builds per request in `src/graph/routing.rs`): `HashMap<NodeId, Vec<(NodeId, EdgeId, f64)>>`, loaded once from RelateDB's rows, then searched with a `BinaryHeap` Dijkstra loop in ~1 ms.

| Capability | Cypher (RelateDB) | SQL (Recursive CTE) | Rust Adjacency List |
| :------------------------- | :------------------------------------ | :--------------------------- | :--------------------------- |
| Expresses multi-hop paths | Natively (`*1..30`, `shortestPath`) | Verbose recursive CTE | Explicit loop in Rust |
| Variable-length patterns | One ASCII-art line | One CTE per pattern | Custom BFS/DFS function |
| Edge weights & custom rules | `CALL` procedure, or post-filter (slow) | Possible, clumsy & slow | Trivial: any predicate + `BinaryHeap` |
| Ad-hoc user exploration | Yes: live Cypher drawer & CLI | Yes, but no graph vocabulary | No (compiled code only) |
| Weighted routing speed | Good for hop counts only | Poor on cyclic graphs | Best (~1 ms per map) |

TrailGraph uses each tool where it shines: **RelateDB + Cypher** for single-file ACID storage, schema queries, Smart Search, OSM conflation, and ad-hoc exploration; **in-memory Rust adjacency lists + Dijkstra** for metric-weighted, rule-aware routing (§19), exposed seamlessly inside Cypher via `CALL trailgraph.route_from_gps(...)`.

### Math Room: Combinatorial Path Explosion (`[*1..30]`) vs. `shortestPath` & Trail Isomorphism

{% hint style="info" %}
**The Cloned-Hiker Metaphor: Why `[*1..30]` Explodes While `shortestPath` Cruises.**
Imagine standing at `北入口` (North Entrance) in Gyoda park with 254 trail junctions ahead of you:

- **`shortestPath` (Hikers Leaving Chalk Arrows):** A wave of hikers fans out together. The *very first* hiker to reach any junction draws a chalk arrow on the pavement (*"been here at hop 4!"*). Any hiker arriving later sees the chalk mark and stops immediately. Even with loops everywhere, each of the 241 connected junctions is explored **at most once** ($O(V + E)$).
- **Unguarded `[*1..30]` (Self-Cloning Hikers):** At every junction, each hiker **clones themselves** down every outgoing path they haven't personally stepped on yet! With loops and forks, two hikers become 8, then 46, then 3,946—even though they are all milling around the *same* 70 park junctions!
{% endhint %}

To understand *how fast* `[*1..d]` explodes in openCypher, we must distinguish **four** kinds of sequences on a graph $G = (V, E)$:

| Traversal Rule | What Can Repeat? | Mathematical Name | OpenCypher / TrailGraph Equivalent |
| :-------------------- | :-------------------------------- | :-------------------- | :------------------------------------------------- |
| Anything goes | Both nodes **and** edges | **Walk** | Unconstrained matrix power $A^d$ |
| Unique relationship IDs | Nodes may repeat; **edges cannot** | **Trail** (*trail isomorphism*) | `MATCH p = (a)-[:PATH_TO*1..d]->(b)` |
| Unique vertex IDs | Neither nodes nor edges | **Simple path** | Vertex-disjoint DFS |
| Settle each node once | Visited nodes pruned globally | **BFS shortest tree** | `MATCH p = shortestPath((a)-[:PATH_TO*1..d]-(b))` |

**Why does openCypher enforce *trail isomorphism* (relationship-uniqueness)—and why does it STILL explode?**
Standard openCypher prevents infinite ping-pong loops on a single edge by forbidding the **same relationship ID** from appearing twice inside one `MATCH` pattern. That guarantees termination on finite graphs, *not* tractability! Even worse in TrailGraph: because every two-way path segment is stored as **two distinct directed relationships** (`e_0` forward and `e_0-rev` backward), walking $A \xrightarrow{\texttt{e\_0}} B \xrightarrow{\texttt{e\_0-rev}} A$ uses **two different relationship IDs**—making a 2-hop U-turn a legal openCypher trail!

If each junction has an effective forward branching factor $b \approx d_{\text{avg}} - 1$ (or up to $d_{\text{avg}}$ with `-rev` U-turns), the number of trails of length up to $d$ grows as a geometric series:
$$N_{\text{trails}}(d) \approx \sum_{k=1}^{d} b^k = \frac{b(b^d - 1)}{b - 1} = \Theta(b^d).$$

**Exact live measurements on `demo/trailgraph-20261211-1333.rl` (Gyoda park, starting at `北入口` / `map-1796959911-2-j_split_149_1`, 254 junctions total):**

| Max hop $d$ | BFS distinct nodes (`shortestPath`) | Cumulative simple paths | Cumulative junction trails (edge-unique) | Cumulative walks | RelateDB 1.5 `[*1..d]` paths (incl. `poi_snap`) | RelateDB 1.5 `execute_ms` |
| ----------: | ----------------------------------: | ----------------------: | ---------------------------------------: | ---------------: | ----------------------------------------------: | ------------------------: |
| 1 | 2 | 2 | 2 | 2 | 2 | 4.55 ms |
| 2 | 5 | 5 | 7 | 7 | 8 | 4.81 ms |
| 3 | 8 | 8 | 15 | 17 | 19 | 5.22 ms |
| 4 | 12 | 12 | 32 | 42 | 46 | 8.32 ms |
| 5 | 19 | 21 | 61 | 97 | 93 | 10.02 ms |
| 6 | 31 | 46 | 133 | 248 | 213 | 33.98 ms |
| 7 | 47 | 99 | 316 | 646 | 477 | 83.15 ms |
| 8 | 59 | 187 | 939 | 1,974 | 1,328 | 246.97 ms |
| 9 | 69 | 341 | 3,009 | 6,385 | 3,946 | **825.23 ms** |
| 10 | 76 *(capped at 241)* | 616 | **10,741** | **24,183** | *(~12,000+)* | *(~2.7 s)* |

Look at `d = 7 → 8 → 9`: RelateDB's execution time triples at every single extra hop (**83 ms → 247 ms → 825 ms**), with effective branching factor $b \approx 2.65\text{--}3.0$! By $d = 14$ it blows past **two minutes**, and at `[*1..30]`, $2.65^{30} \approx 5.2 \times 10^{12}$ trails—longer than your phone battery could ever survive! Meanwhile, **`shortestPath` from `北入口` to all 60 POIs up to 30 hops settles in 18.88 ms**.

![Left: Exact measured combinatorial explosion from North Entrance on Gyoda park (`demo/trailgraph-20261211-1333.rl`)—openCypher trails soar as $b^d$ (3,946 paths / 825 ms at just $d=9$), while `shortestPath` BFS settles in 18.9 ms. Center: Relational B-tree index joins $O(k\log_2 E)$ vs. RelateDB index-free adjacency $O(k \cdot d_{\text{avg}})$. Right: Measured RelateDB 1.5 write latency comparing per-row `UNWIND ... MATCH` ($O(R \cdot E)$: 14.22 s at 1,000 rows) against chunked `WHERE r.id IN $ids` ($O(E + R)$: 30.7 ms—463× faster!).](../assets/math_cypher_explosion.png)

**Wait: why isn't `shortestPath` enough for TrailGraph's turn-by-turn router?**
Because Cypher's `shortestPath` minimizes **hops** (edge count), **not metres**! A graph where two giant 400-metre outer arterials bypass ten crisp 40-metre neighbourhood blocks tricks `shortestPath` every time. Here are **three real counterexamples** measured directly on `demo/trailgraph-20261211-1333.rl` (comparing RelateDB `shortestPath` vs. TrailGraph's weighted Dijkstra):

| Map (`demo/trailgraph-20261211-1333.rl`) | Origin POI → Destination POI | Cypher `shortestPath` (BFS) | Rust Dijkstra (`route_from_gps`) | Walk Saved! |
| :--------------------------------------- | :--------------------------------------------- | :-------------------------- | :------------------------------- | ----------: |
| **Funabashi town** (`map-1796963138-2`) | `マツモトキヨシ` → `夏見日枝神社` | **9 hops** · **947.8 m** *(uses 385.2 m + 207.0 m arterials!)* | **10 hops** · **432.3 m** | **515.5 m (54%)** |
| **Niseko ski** (`map-1796960290-2`) | `Toilet` (`osm-2039614934`) → `Ace family pair` | **7 hops** · **1,707.8 m** *(rides 839.2 m lift + 691.1 m run!)* | **9 hops** · **748.6 m** | **959.2 m (56%)** |
| **Gyoda park** (`map-1796959911-2`) | `行田団地` → `船橋警察署行田交番` | **6 hops** · **330.8 m** | **7 hops** · **227.7 m** | **103.1 m (31%)** |

Adding **one** extra hop from Matsumoto Kiyoshi to Natsumi Hie Shrine cuts over **half a kilometre** off your walk! That is why Cypher's `shortestPath` is great for quick topological hop counts, while weighted navigation belongs to Dijkstra (§19).

### Math Room: Query Planner Execution Models — `UNWIND` ($O(R \cdot E)$) vs. Chunked `WHERE IN` ($O(E + R)$)

Suppose OpenStreetMap conflation (§26) just compared $R = 1\,000$ trail edges on Funabashi town (`map-1796963138-2`, which has 5,698 `:PATH_TO` edges inside a database holding $E_{\text{PATH\_TO}} = 8\,516$ `:PATH_TO` edges total) and needs to stamp `osm_status` on each edge in RelateDB. Most Cypher textbooks recommend writing `UNWIND $rows AS row MATCH ()-[r:PATH_TO]->() WHERE r.id = row.id SET ...`. Let's ask RelateDB 1.5's own query planner (`EXPLAIN`) what actually executes under the hood!

```text
-- EXPLAIN UNWIND $ids AS eid MATCH ()-[r:PATH_TO]->() WHERE r.map_id = '...' AND r.id = eid
+------------------+----+------------------------------------------------------------+
| Operator         | Id | Details                                                    |
+------------------+----+------------------------------------------------------------+
| + ProduceResults | 0  | 1 item(s)                                                  |
| | + Expand       | 1  | ()-[r:PATH_TO]->(), WHERE filter, strategy: MorselPipeline |
| | | + Unwind     | 2  | AS eid                                                     |
+------------------+----+------------------------------------------------------------+
```

**1. Nested-Loop `Apply` (`UNWIND` → `Expand`):**
Notice that `Unwind` sits *below* `Expand`, and relationship property `r.id` has no relationship index! For **every single row** emitted by `Unwind` ($i = 1, 2, \dots, R$), the `Expand` operator scans **all** $E_{\text{PATH\_TO}}$ relationships from scratch to check `r.id = eid`:
$$C_{\text{UNWIND}}(R, E) = R \times E_{\text{PATH\_TO}} = O(R \cdot E).$$
At $R = 1\,000$ rows and $E_{\text{PATH\_TO}} = 8\,516$, RelateDB performs **$8\,516\,000$ edge inspections**!

**2. Single-Scan `HashSet` Probe (Chunked `WHERE r.id IN $ids`):**
Now invert the loop! Pass two parameters: `$ids` (a list of up to 2,000 IDs) and `$by_id` (a map from edge ID to its property payload):

```sql
MATCH ()-[r:PATH_TO]->()
WHERE r.map_id = $scn AND r.id IN $ids
SET r.osm_status = $by_id[r.id].status,
    r.osm_review = $by_id[r.id].review
```

Now there is **no `Unwind` loop**! RelateDB builds an in-memory set from `$ids` in $O(R)$ and runs `Expand` **exactly once**, testing `r.id IN $ids` in $O(1)$ average time per edge and reading `$by_id[r.id]` in $O(1)$:
$$C_{\text{IN}}(R, E) = E_{\text{PATH\_TO}} + O(R) = O(E + R).$$
For $R = 1\,000$ rows, that is just **8,516** edge inspections instead of **8,516,000**—a **$1\,000\times$ reduction in scan work**!

**Live benchmark measured on `demo/trailgraph-20261211-1333.rl` (Funabashi town `map-1796963138-2`, RelateDB v1.5.0 `--timings`):**

| Rows Updated ($R$) | `UNWIND ... MATCH` (`execute_ms`) | Chunked `WHERE r.id IN $ids` (`execute_ms`) | Measured Speedup |
| -----------------: | --------------------------------: | ------------------------------------------: | ---------------: |
| 50 | 1,685.5 ms | **29.0 ms** | **58×** |
| 200 | 5,771.9 ms | **19.5 ms** | **296×** |
| 400 | 6,501.6 ms | **23.9 ms** | **272×** |
| 1,000 | **14,215.7 ms** (14.2 s!) | **30.7 ms** | **463×** |
| 2,000 | *(~28.4 s linear trend)* | **45.9 ms** | **~620×** |
| 4,000 *(2 chunks of 2,000)* | *(~56.9 s linear trend)* | **~91.7 ms** | **~620×** |

(See Panel 3 of `math_cypher_explosion.png` above, and `write_by_id` in `src/graph/osm_store.rs` §26.4!)

{% hint style="warning" %}
**Pattern-Interrupt Challenge #22 — Be the Query Planner!**
A teammate writes a batch cleanup query to mark 1,500 edges on Niseko (`map-1796960290-2`, inside `demo/trailgraph-20261211-1333.rl` with $E_{\text{SKI\_RUN}} = 2\,170$ ski-run edges):
```sql
UNWIND $ids AS eid
MATCH ()-[r:SKI_RUN {map_id: $map_id}]->()
WHERE r.id = eid
SET r.groomed = true
```
1. How many `:SKI_RUN` edges does RelateDB inspect in total?
2. Rewrite the query in **3 lines** so RelateDB inspects `:SKI_RUN` edges **once**, and compute the exact reduction factor!
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**

1. Without a relationship index on `r.id`, `UNWIND` drives `Expand` $1\,500$ separate times over all $2\,170$ `:SKI_RUN` relationships:
   $$1\,500 \times 2\,170 = \mathbf{3\,255\,000\text{ edge inspections}}!$$

2. Rewrite with `WHERE r.id IN $ids`:

   ```sql
   MATCH ()-[r:SKI_RUN {map_id: $map_id}]->()
   WHERE r.id IN $ids
   SET r.groomed = true
   ```

   Now RelateDB scans the $2\,170$ `:SKI_RUN` edges **exactly once**—a **$1\,500\times$ reduction** in relationship scans!
   *Why it matters in TrailGraph:* Turning an inner scan inside `UNWIND` into a single `WHERE ... IN $ids` pass is the single biggest RelateDB write optimization in the entire codebase (`src/graph/osm_store.rs`).
{% endhint %}

### 17.3 War story: the two-minute query freeze (`[*1..30]` without `shortestPath`)

Early in TrailGraph's Cypher drawer, the `Shortest Path` preset tried to find routes between pairs of POIs using a plain variable-length pattern:

```sql
MATCH p = (a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO*1..30]-(b)
```

On a toy 6-node test map it answered instantly. The moment we ran it on a real scanned map with real loops (like Gyoda park's 254 junctions or Niseko's 1,597 junctions in `demo/trailgraph-20261211-1333.rl`), the query engine **froze past two full minutes**—CPU pegged at 100%, zero rows returning!

The culprit was the exact $O(b^d)$ trail explosion we just derived: even from one single entrance (`北入口` on Gyoda park), enumerating `[*1..9]` already generates **3,946 trails in 825 ms**, tripling with every additional hop. Wrapping the pattern in `shortestPath(...)` cut the preset from a multi-minute hang to **18.9 ms** for all 60 POIs.

And there was a **second** sting hidden in the tail! As `README.md` documents on Niseko, even *with* `shortestPath(...)`, bolting a path-level difficulty filter onto the pattern (`WHERE none(r IN relationships(descent) WHERE r.difficulty = 'expert')`) forced RelateDB 1.5 to reject optimal BFS paths and backtrack through alternative trails—freezing past **two minutes** all over again! The permanent lesson: **variable-length patterns are a convenience, not a routing algorithm.** Use `shortestPath` for unconstrained hop-counts, and call `CALL trailgraph.route_from_gps(...)` (§19) whenever edge weights or difficulty filters matter.

### 17.4 War story: why nested maps broke RelateDB 1.5 (`InvalidPropertyValueType`)

TrailGraph's first graph schema stored curved path polylines inside each edge's `mid` property as JSON-like lists of coordinate maps: `mid: [{lat: 35.7175, lon: 139.9747}, {lat: 35.7175, lon: 139.9746}, …]`. When we upgraded from Relate 1.2 to **RelateDB 1.5**, every map persistence call suddenly crashed at write time with:
```text
InvalidPropertyValueType: relationship properties cannot hold lists of maps
```
Like Neo4j and the openCypher property specification, RelateDB 1.5 permits primitives (`Int`, `Float`, `String`, `Bool`) and **flat homogeneous lists** (`[f64]`, `[i64]`, `[String]`) on nodes and relationships—*never* nested maps inside lists!

The fix was cleaner, smaller, and faster: pack every polyline into a **flat interleaved `f64` array** `[lat0, lon0, lat1, lon1, …]` (for instance, Gyoda park edge `map-1796959911-2-e_0` stores 10 intermediate bends in a 20-float array `[35.717516, 139.974750, 35.717534, 139.974690, …]`, cutting memory overhead by eliminating 10 heap-allocated hash maps per edge!). Even better, the reader (`decode_midpoint_list` in `src/graph/types_and_helpers.rs`) inspects `items[0]`: if it is a legacy `Value::Map`, it decodes `{lat, lon}`; otherwise it reads pairs via `.chunks_exact(2)`—keeping older `.rl` files 100% readable without a migration script:

```rust
// src/graph/types_and_helpers.rs — dual-format polyline decoder
pub(super) fn decode_midpoint_list(value: Option<&Value>) -> Vec<[f64; 2]> {
    let Some(Value::List(items)) = value else { return Vec::new(); };
    if items.is_empty() { return Vec::new(); }
    if matches!(items[0], Value::Map(_)) {
        // Legacy [{lat, lon}, ...] format from pre-1.5 databases
        return items.iter().filter_map(|item| {
            let Value::Map(entry) = item else { return None; };
            let latitude = match entry.get("lat") {
                Some(Value::Float(float_val)) => *float_val,
                Some(Value::Int(int_val)) => *int_val as f64,
                _ => return None,
            };
            let longitude = match entry.get("lon") {
                Some(Value::Float(float_val)) => *float_val,
                Some(Value::Int(int_val)) => *int_val as f64,
                _ => return None,
            };
            Some([latitude, longitude])
        }).collect();
    }
    let floats: Vec<f64> = items.iter().filter_map(|item| match item {
        Value::Float(float_val) => Some(*float_val),
        Value::Int(int_val) => Some(*int_val as f64),
        _ => None,
    }).collect();
    floats.chunks_exact(2).map(|pair| [pair[0], pair[1]]).collect()
}
```

*(The exact same flat `[lat0, lon0, …]` trick also powers `:OsmSeed.node_ref_coords` in `src/graph/osm_store.rs`!)*

### 17.5 War story: the `UNWIND` full-scan cliff in OSM batch diffs

When we built the two-way OpenStreetMap merge (§26), comparing a town map produced hundreds to thousands of `osm_status` and `osm_review_json` updates across both forward and `-rev` edges. Our first persistence code in `src/graph/osm_store.rs` followed standard Cypher folklore: `UNWIND $rows AS row MATCH ()-[r:PATH_TO]->() WHERE r.id = row.id SET ...`.

On a 10-edge unit test it took 3 ms. On the Gyoda town scan, saving 400 edge statuses suddenly stalled for **29 seconds** (and on Funabashi town's 4,000-edge update workload in `demo/trailgraph-20261211-1333.rl`, extrapolated past **56 seconds**!). Profiling revealed the nested-loop cliff from the Math Room above: `UNWIND` re-scanned all 8,516 `:PATH_TO` edges once per row. Replacing it with `write_by_id`—batching **2,000 IDs per query** via `WHERE r.id IN $ids` and reading each row's payload from `$by_id[r.id]`—collapsed town-map comparison writes from **14–29 seconds down to 0.1–0.7 seconds** (and just **45.9 ms** per 2,000-edge chunk on Funabashi town!).

### 17.6 War story: the ghost file lock (`trailgraph.rl` & `Database::clone`)

RelateDB's single-file `.rl` bundle guarantees ACID integrity by acquiring an **exclusive OS file lock** on `trailgraph.rl` for its single writer process. That design is blissfully simple—no daemon to babysit on an Android phone!—until two bugs taught us how seriously RelateDB enforces that lock:

1. **Test suites and stray servers colliding.** Running two integration tests against the default `DATA_DIR=.`, or starting a second `cargo run` when one was already listening on port 3000, crashed with a database lock error—or worse, hung waiting for a ghost lock! TrailGraph now follows two ironclad rules: every test gets its own isolated temp `DATA_DIR`, and `src/server.rs` **binds its TCP port first** *before* opening `trailgraph.rl` (so a second server exits immediately on `EADDRINUSE` instead of touching the lock).
2. **Whole-database export (`GET /api/database/export`).** When we added *Share / Save `trailgraph.rl`*, our first instinct was to call `Database::clone("trailgraph.rl", scratch_out)` directly. RelateDB flatly refused: *you cannot clone a writer-held bundle while a live server has it open, nor stream the raw file while commits are appending to its embedded WAL!* The clean solution in `src/graph/database_export.rs` is a 4-step choreography:
   1. Call `database.checkpoint_if_pending()` to flush pending WAL commits.
   2. Copy the raw bytes of `trailgraph.rl` to a unique scratch file `export-copy-{pid}-{ns}-{seq}.rl`.
   3. Call `Database::clone(copied_bundle, clean_bundle, CloneOptions::default())` on that **unlocked** copy—which replays any remaining WAL entries into a clean, self-contained `.rl` bundle with an empty WAL.
   4. Attach `:MapImage` nodes, stream the bytes, and let the RAII `ScratchFiles` guard delete every temporary file in `Drop`, even if an error fires halfway through!

> **Under the Hood.** All Cypher execution in Rust uses relate's `Connection::query` / `Connection::query_with_params` (never `.run`). Uploaded `.rl` imports (`src/graph/database_import.rs`) use `Database::open_ephemeral`, which loads snapshot + WAL into RAM and releases the file immediately so the scratch upload can be deleted before merging begins.

{% hint style="warning" %}
**Chapter 17 Workshop — Property Graphs, RelateDB Internals & Live `demo/` Diagnostics! (3-Tier Ladder)**

Every exercise below uses the real 3-map dataset in `demo/trailgraph-20261211-1333.rl` (copied to `/tmp/trailgraph-demo.rl`):

- **Level 1 — Warm-Up (Simple):**
  1. On Niseko (`map-1796960290-2`), why does `MATCH (j2:Junction {id: 'map-1796960290-2-osm-j2'})-[:LIFT_TO]->(j1:Junction {id: 'map-1796960290-2-osm-j1'}) RETURN count(*)` return **`0`**, whereas reversing the arrow (`j1 -> j2`) returns **`1`** (`839.2 m`)?
  2. Why does Gyoda park's `:MapRecord` say `edge_count: 652` while `MATCH ()-[r:PATH_TO {map_id: 'map-1796959911-2'}]->() RETURN count(r)` returns **`774`**?
  3. Which relationship type in `demo/trailgraph-20261211-1333.rl` (`3,047` edges total) is strictly **never walkable** by any router?

- **Level 2 — Field Practice (Intermediate):**
  1. **Spot the Explosion!** On Gyoda park (`254` junctions, effective branching factor $b \approx 2.65$ including `-rev` edges), our `[*1..9]` measurement from `北入口` produced `3,946` trails in `825 ms`. Estimate how many trails `[*1..20]` would generate at $b = 2.65$ (hint: $3\,946 \times 2.65^{11}$), and estimate the runtime if RelateDB processes roughly `4,800` trails per second!
  2. **Fix the Planner Cliff!** Suppose you need to stamp `osm_status = 'matched'` on `2,000` `:PATH_TO` edges in Funabashi town (`map-1796963138-2`, inside the 3-map database holding `8,516` `:PATH_TO` edges). Calculate the number of edge inspections for `UNWIND $ids AS eid MATCH ()-[r:PATH_TO]->() WHERE r.id = eid SET ...` versus `MATCH ()-[r:PATH_TO]->() WHERE r.map_id = $scn AND r.id IN $ids SET ...`, and check the ratio against our measured RelateDB 1.5 timings (`~28.4 s` vs `45.9 ms`).

- **Level 3 — Deep Dive (Difficult): Design a Fast `:NEAR` Disconnected-Island & Unsnapped-POI Diagnostic!**
  Gyoda park (`map-1796959911-2`) has `254` junctions split into `5` connected components (`241`, `5`, `3`, `3`, `2`), plus `285` pre-materialized `:NEAR` edges (`102` `dead_end_to_path` and `183` `poi_to_path`).
  1. Write a **fast** Cypher diagnostic query using `:NEAR {near_kind: 'dead_end_to_path'}` that finds the closest unbridged dead-end gaps ($\le 60\text{ m}$) that are **not** connected within 4 hops, and then classifies whether the top 12 tightest gaps are short detours or **disconnected trail islands** (`> 30` hops / unreachable)—*without* triggering a multi-minute `OPTIONAL MATCH shortestPath` stall across all 102 `:NEAR` pairs!
  2. Write a second diagnostic query checking whether **any** `:POI` on Gyoda park lacks a `:SNAPPED_TO` link, and reporting each POI's nearest junction distance from `:NEAR {near_kind: 'poi_to_path'}`.
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions (Verified on `demo/trailgraph-20261211-1333.rl`):**

- **Level 1 (Warm-Up):**
  1. **`:LIFT_TO` is stored one-way uphill only** (`bidirectional: false`, no `-rev` edge), oriented from bottom station `osm-j1` to top station `osm-j2` (`839.2 m`), so querying downhill `j2 -> j1` matches **`0`** edges!
  2. `edge_count: 652` counts junction-to-junction path edges. Snapping Gyoda park's `61` POIs adds `61 × 2 = 122` bidirectional `poi_snap` `:PATH_TO` connector edges (`POI -> Junction` and `Junction -> POI`), and $652 + 122 = \mathbf{774}$!
  3. **`:NEAR`** (`285` on Gyoda, `1,300` on Niseko, `1,462` on Funabashi = `3,047` total) is strictly spatial metadata and is excluded by every router and map reader.
  *Why it matters in TrailGraph:* Prevents skiers from routing downhill on chairlifts and stops hikers from teleporting across cliffs via `:NEAR`.

- **Level 2 (Field Practice):**
  1. Scaling from $d = 9$ (`3,946` trails) by 11 more hops at $b = 2.65$:
     $$2.65^{11} \approx 45\,382 \implies 3\,946 \times 45\,382 \approx \mathbf{1.79 \times 10^8\text{ trails}} \text{ (179 million!)}.$$
     At $4\,800\text{ trails/s}$: $1.79 \times 10^8 / 4\,800 \approx 37\,300\text{ s} \approx \mathbf{10.4\text{ hours}}$—for a tiny 254-junction park! (Meanwhile `shortestPath` settles all 60 POIs in **18.9 ms**.)
  2. Edge inspections:
     - `UNWIND`: $2\,000 \times 8\,516 = \mathbf{17\,032\,000}$ inspections (~28.4 s at RelateDB's measured scan rate).
     - `WHERE r.id IN $ids`: **8,516** inspections + 2,000 $O(1)$ hash lookups (**45.9 ms** measured—**~620× faster**!).
  *Why it matters in TrailGraph:* Understanding exponential path blowup and nested-loop scans turns 10-hour freezes and 30-second writes into sub-50-millisecond queries.

- **Level 3 (Deep Dive):**
  1. **Two-stage `:NEAR` island diagnostic (runs in `21.83 ms` on `demo/trailgraph-20261211-1333.rl`!):**
     The trick is **pruning BEFORE `shortestPath`**: first filter `:NEAR` to tight gaps ($\le 60\text{ m}$), reject pairs already joined within 4 hops using `NOT EXISTS`, and cap to the top 12 candidates with `WITH ... ORDER BY ... LIMIT 12` before running `OPTIONAL MATCH shortestPath`:

     ```sql
     MATCH (dead:Junction {map_id: $map_id})
           -[near:NEAR {near_kind: 'dead_end_to_path'}]->(target:Junction {map_id: $map_id})
     WHERE near.distance_m <= 60.0
       AND NOT EXISTS { MATCH (dead)-[:PATH_TO*1..4]-(target) }
     WITH dead, target, near ORDER BY near.distance_m ASC LIMIT 12
     OPTIONAL MATCH walk = shortestPath((dead)-[:PATH_TO*1..30]-(target))
     RETURN dead.id AS dead_end, target.id AS nearby_junction,
            round(near.distance_m, 1) AS gap_m,
            CASE WHEN walk IS NULL THEN 'ISLAND (>30 hops / disconnected)'
                 ELSE toString(length(walk)) + ' hops' END AS reachability
     ```

     **Exact live output on Gyoda park (`map-1796959911-2`, 12 rows, `21.83 ms`):** immediately exposes **three genuine disconnected islands** sitting just 25.9–30.7 m from the main network:

     ```json
     {"dead_end": "map-1796959911-2-osm-j36", "nearby": "osm-j13",
      "gap_m": 25.9, "reachability": "ISLAND (>30 hops / disconnected)"}
     {"dead_end": "map-1796959911-2-osm-j68", "nearby": "j_split_101_0",
      "gap_m": 27.3, "reachability": "ISLAND (>30 hops / disconnected)"}
     {"dead_end": "map-1796959911-2-osm-j1",  "nearby": "j_98",
      "gap_m": 28.2, "reachability": "16 hops"}
     {"dead_end": "map-1796959911-2-osm-j68", "nearby": "j_15",
      "gap_m": 30.7, "reachability": "ISLAND (>30 hops / disconnected)"}
     ```

  2. **Unsnapped POI & snap-distance audit (runs in `2.69 ms` on Gyoda park):**

     ```sql
     MATCH (p:POI {map_id: $map_id})
     OPTIONAL MATCH (p)-[s:SNAPPED_TO]->(:Junction)
     OPTIONAL MATCH (p)-[n:NEAR {near_kind: 'poi_to_path'}]->(:Junction)
     WITH p, count(DISTINCT s) AS snap_count, round(min(n.distance_m), 1) AS nearest_path_m
     RETURN p.name AS poi, snap_count, nearest_path_m
     ORDER BY snap_count ASC, nearest_path_m DESC
     LIMIT 5
     ```

     **Exact live output:** every one of Gyoda park's 61 POIs has `snap_count: 1` (0 unsnapped!), and the farthest snapped POI from a path node is `船橋市立行田中学校` at `85.0 m` (followed by `税務大学校　東京研修所` at `74.0 m`).
  *Why it matters in TrailGraph:* Pre-materialized `:NEAR` links let you audit CV gap-bridging quality and POI snap health in ~20 ms using pure Cypher—without touching a single line of Rust!
{% endhint %}
