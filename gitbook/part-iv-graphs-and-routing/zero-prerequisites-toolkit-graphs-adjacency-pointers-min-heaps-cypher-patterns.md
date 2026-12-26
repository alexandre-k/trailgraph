# Zero-Prerequisites Toolkit: Graphs, Adjacency Pointers, Min-Heaps & Cypher Patterns

Before diving into RelateDB, query planners, and Dijkstra's algorithm, let's unpack the core graph-database concepts you need—using zero computer-science prerequisites!

{% hint style="info" %}
**Core Concept: Graphs, Postcard Pointers vs. Phonebooks, Min-Heaps, and Cypher ASCII Art.**

- **Property graph**: dots (**nodes / vertices**, like trail junctions and toilets) linked by arrows (**relationships / edges**, like ski runs and footpaths), where *both* dots and arrows carry sticky-note key–value properties (`{name: '北入口', category: 'landmark'}` on a node; `{distance_m: 839.2, bidirectional: false}` on an arrow).
- **Index-free adjacency (postcards with direct room numbers) vs. B-tree joins (a 10,000-page phonebook)**: imagine asking *"from North Entrance, what junctions can I reach in 5 turns?"* A relational SQL database flips through a giant global phonebook (**B-tree**) at *every single turn* to look up who connects to whom. A native graph store like RelateDB instead staples a **postcard with the exact memory/page address of its neighbours** directly onto every junction—hopping from junction to junction is just following a direct room number, no matter how many other maps sit in the building!
- **Priority queue (binary min-heap)**: a VIP waiting room where you drop in `(distance, junction)` tickets in any order, and asking *"who's next?"* (`heap.pop()`) **always** hands you the ticket with the **smallest distance** in just $O(\log V)$ steps.
- **Cypher pattern**: a visual ASCII-art database query! Writing `(:POI)-[:SNAPPED_TO]->(:Junction)` literally draws the node-arrow-node picture you want RelateDB to match on the chalkboard.
- **Three-valued `NULL` logic**: in databases, a missing property (`p.name_en` on a Japanese-only shrine) is not `""` (empty text) and not `FALSE`—it is **`NULL` ("I don't know!")**, which quietly turns comparisons like `NULL <> 'wc'` and `NOT NULL` into `NULL` (dropped by `WHERE`) unless you wrap them in `coalesce(p.name_en, '')`!
{% endhint %}

{% hint style="info" %}
**Cypher ASCII-Art & Complexity Symbol Decoder (Part IV):**

| Cypher / Math Syntax | Plain-English Translation |
| :----------------------------------------- | :---------------------------------------------------------------------- |
| `(p:POI {map_id: $map_id})` | Match a **node** nicknamed `p` with label `:POI` whose `map_id` equals parameter `$map_id`. |
| `-[r:LIFT_TO]->` | Follow a **directed** relationship nicknamed `r` of type `:LIFT_TO` strictly left-to-right (uphill). |
| `-[:PATH_TO` or `:SKI_RUN]-` | Match **either** `:PATH_TO` **or** `:SKI_RUN` (separated by `|`) in **either** direction (note the missing `>`). |
| `*1..30` | Repeat this relationship pattern between **1 and 30 hops** in a row (variable-length traversal). |
| `shortestPath((a)-[*1..30]-(b))` | Find **one** fewest-hop path by breadth-first search instead of enumerating every winding trail. |
| `$map_id`, `$ids`, `$by_id` | Query **parameters** bound safely outside the query string (no SQL/Cypher injection, reusable query plan). |
| $V,\ E,\ d_{\text{avg}}$ | Number of **vertices** (nodes), **edges** (relationships), and average outgoing edges per junction. |
| $b^d$ | Exponential branching blowup: $b$ choices per fork raised to hop depth $d$. |
| $O(R \cdot E)$ vs. $O(E + R)$ | Scanning all $E$ edges once per input row $R$ (slow cliff!) vs. scanning $E$ **once** with a hash-set probe (fast!). |
{% endhint %}

### Our Running Lab Dataset: `demo/trailgraph-20261211-1333.rl`

Every worked example, benchmark, query trace, figure, and workshop solution in Part IV is measured directly against the repository's real self-contained demo bundle, `demo/trailgraph-20261211-1333.rl` (9.58 MB, carrying **3 scanned maps**, **9,022 nodes**, **14,219 relationships**, and **4 embedded map photos** inside a single RelateDB v1.5.0 file). To explore it yourself without touching the original file's writer lock, copy it to `/tmp/` and open it read-only:

```bash
cp demo/trailgraph-20261211-1333.rl /tmp/trailgraph-demo.rl
echo "MATCH (m:MapRecord)
RETURN m.id AS map_id, m.name AS name, m.map_type AS type,
       m.node_count AS junctions, m.edge_count AS edges, m.poi_count AS pois
ORDER BY m.created_at" \
  | relate query --database /tmp/trailgraph-demo.rl --read-only --mode jsonl
```

```json
{"map_id": "map-1796959911-2", "name": "Gyoda park", "type": "park",
 "junctions": 254, "edges": 652, "pois": 61}
{"map_id": "map-1796960290-2", "name": "map-1796960290-2", "type": "ski",
 "junctions": 1597, "edges": 3900, "pois": 182}
{"map_id": "map-1796963138-2", "name": "map-1796963138-2", "type": "town",
 "junctions": 1872, "edges": 5348, "pois": 181}
```

| Map & `map_id` | Junctions ($d_{\text{avg}}$) | POIs (`NULL name_en`) | Walkable Edges | `:NEAR` / `:OsmSeed` | Components (main) |
| :----------------------------------------- | ---------------------------: | --------------------: | :--------------------------------------------------------- | -------------------: | ----------------: |
| **Gyoda park** (`map-1796959911-2`, park) | 254 (2.807) | 61 (37) | 774 `:PATH_TO`, 61 `:SNAPPED_TO` | 285 / 414 | 5 (241) |
| **Niseko ski** (`map-1796960290-2`, ski) | 1,597 (2.556) | 182 (127) | 2,158 `:SKI_RUN`, 2,044 `:PATH_TO`, 62 `:LIFT_TO`, 182 `:SNAPPED_TO` | 1,300 / 1,641 | 92 (1,365) |
| **Funabashi town** (`map-1796963138-2`, town) | 1,872 (2.954) | 181 (161) | 5,698 `:PATH_TO`, 12 `:SKI_RUN`, 181 `:SNAPPED_TO` | 1,462 / 2,813 | 35 (1,794) |
| **Whole `.rl` totals** *(+4 `:MapImage`)* | **3,723** (2.773) | **424** (325) | **11,172** walkable relationships | **3,047** / **4,868** | — |

*(Why does Gyoda park list `edge_count: 652` on `:MapRecord` while RelateDB holds `774` `:PATH_TO` relationships? Because `652` counts the junction-to-junction path segments, and snapping the `61` POIs adds `61 × 2 = 122` bidirectional `poi_snap` `:PATH_TO` connectors: $652 + 122 = 774$!)*
