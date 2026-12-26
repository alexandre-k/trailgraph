# 19. Shortest paths with rules

### 19.1 Dijkstra

{% hint style="success" %}
**History: Edsger Dijkstra's 20-Minute Amsterdam Coffee Break (1956).**
In 1956, Dutch computer scientist Edsger Dijkstra was sitting on a sunny café terrace in Amsterdam with his fiancée, Maria Debets, sipping coffee. Looking for a quick problem to demonstrate a new Dutch computer (the ARMAC), he invented his famous shortest-path algorithm **in twenty minutes without pencil or paper**, routing between 64 Dutch cities. One rule is sacred: every road must have a non-negative length—because a negative-weight "bonus" road would turn a mountain hike into an infinite-loop distance-farming exploit (a broken time machine where walking in circles makes your trip *shorter*).
{% endhint %}

{% hint style="info" %}
![Edsger Wybe Dijkstra (1930–2002)](../assets/portraits/dijkstra.png)

**Edsger Wybe Dijkstra (1930–2002)** — *Master of Elegance, Simplicity, and Shortest Paths.*
Winner of the 1972 Turing Award and famous for writing his research notes (*EWDs*) neatly by hand with a fountain pen, Dijkstra shaped how the entire world thinks about algorithms, structured programming, and concurrency. His 2-page 1959 paper (*A Note on Two Problems in Connexion with Graphs*) remains the exact engine powering TrailGraph's router—and its pixel-gap bridger too!
{% endhint %}

The weight of an edge is its length in metres (`dist_m`). Dijkstra's algorithm keeps a priority queue of tentative distances, repeatedly settles the closest unsettled node, and relaxes its outgoing edges: $d(v) \leftarrow \min(d(v),\ d(u) + w(u, v))$. With a binary heap it runs in $O((V + E)\log V)$; on a map of a few thousand junctions that is a millisecond.

### Math Room: Why Dijkstra is correct (non-negative weights)

Dijkstra's algorithm is famously impatient: the moment it pulls a junction $u$ off the top of its min-heap, it locks in $u$'s distance forever and **never checks $u$ again**. How can it be so sure a sneaky, winding shortcut won't show up later? Let's catch the *very first mistake* red-handed!

**Variables and notation:**

| Symbol | Meaning |
| :------------------ | :---------------------------------------------- |
| $s$ | start node |
| $\delta(v)$ | true shortest-path distance from $s$ to $v$ |
| $d(v)$ | Dijkstra's current best guess for $v$ |
| $w(x, y) \ge 0$ | edge weight (length in metres) from $x$ to $y$ |

![Left: catching Dijkstra's hypothetical "first mistake" u red-handed—if u were wrong, y on the true path would have been popped first! Right: coverage ignores 1 bad label-jump whereas Hausdorff is ruined by it.](../assets/math_graphs_coverage.png)

**Step-by-step proof (by contradiction).** Suppose Dijkstra *did* make a mistake. Let $u$ be the **very first** node it ever settles with a wrong distance $d(u) > \delta(u)$. (Clearly $u \ne s$, since $d(s) = 0 = \delta(s)$.)
1. Trace the *true* shortest path from $s$ to $u$. Since $s$ is already settled and $u$ is about to be settled, there must be a first node $y$ on that path that hasn't been settled yet, right after some settled node $x$.
2. Because $u$ was the *first* mistake, $x$ was settled **correctly**: $d(x) = \delta(x)$.
3. When $x$ was settled, Dijkstra looked at its neighbour $y$ and relaxed edge $(x, y)$, so $d(y) \le d(x) + w(x, y) = \delta(x) + w(x, y) = \delta(y)$.
4. Because all trail lengths are **non-negative** ($w \ge 0$), walking the rest of the way from $y$ to $u$ can only add $\ge 0$ metres, so $\delta(y) \le \delta(u)$.
5. Put it all together:
   $$d(y) \le \delta(y) \le \delta(u) < d(u).$$
Wait a second! That says $y$ was sitting in the min-heap with a **smaller** key $d(y)$ than $u$'s key $d(u)$! A min-heap *always* pops the smaller number first, so it is impossible for Dijkstra to pop $u$ before $y$. Contradiction! Therefore, a "first mistake" can never happen.

Notice step 4: if an edge had a *negative* "bonus" weight, $\delta(y)$ could be *bigger* than $\delta(u)$, and Dijkstra could lock in $u$ too early! That is why TrailGraph only ever uses non-negative lengths.

**Worked example.** Try $s \to u$ with weight $2$, and $s \to y \to u$ with weights $5$ and $-4$. Dijkstra pops $s$, sees $d(u)=2, d(y)=5$, pops $u$ with $d(u)=2$ and stops—missing the true shortest path $5 + (-4) = 1$!

**In the codebase (Rust).** [`route_with_options`](file:///home/alex/Documents/trailgraph/src/graph/routing.rs#L1047-L1082) in `src/graph/routing.rs` runs Dijkstra with a `BinaryHeap` (`DijkstraState` orders by reversed `cost_meters` so the smallest cost pops first):

```rust
// src/graph/routing.rs
if cost_meters > distances.get(&node_id)
    .copied().unwrap_or(f64::INFINITY) + 1e-6 {
    continue; // stale heap entry
}
for (next_id, edge_index, step_weight) in
    adjacency.get(&node_id).cloned().unwrap_or_default()
{
    let next_cost = cost_meters + step_weight;
    if next_cost < distances.get(&next_id)
        .copied().unwrap_or(f64::INFINITY)
    {
        distances.insert(next_id.clone(), next_cost);
        previous.insert(next_id.clone(), (node_id.clone(), edge_index));
        heap.push(DijkstraState {
            cost_meters: next_cost,
            node_id: next_id,
        });
    }
}
```

{% hint style="warning" %}
**Pattern-Interrupt Challenge #23 — Stale Heap Tickets & Paved-Path Bonuses!**
1. In `route_with_options` (`src/graph/routing.rs`), why does the loop immediately skip entries where `cost_meters > distances[node_id] + 1e-6`? (*Hint*: Rust's standard `BinaryHeap` has no `decrease_key` method!)
2. Suppose you want TrailGraph to prefer paved paths over muddy dirt trails by $20\%$. Should you subtract $20\text{ m}$ from paved paths or multiply dirt trail weights by $1.25$? Why?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. When Dijkstra discovers a *shorter* path to a node `next_id` that is already waiting in the heap, Rust's `BinaryHeap` cannot edit the old ticket in place—so it simply pushes a **new, cheaper ticket** onto the heap! Later, when the obsolete, pricier ticket finally bubbles to the top, `cost_meters > distances[node_id] + 1e-6` recognizes it as stale and throws it away in $O(1)$ without re-expanding all outgoing edges.
2. **Always multiply dirt weights by $1.25$ (never subtract a fixed bonus)!** Subtracting $20\text{ m}$ from a $15\text{ m}$ paved sidewalk produces a **$-5\text{ m}$ negative weight**, which instantly shatters Dijkstra's proof and lets the router farm infinite negative distance by pacing back and forth on that sidewalk! Multiplying dirt edges by $1.25 > 0$ keeps every edge strictly positive (and even keeps A\*'s straight-line haversine heuristic admissible!).
{% endhint %}

**Going further / potential improvements.**
- *A\* with haversine heuristic*: for large city-wide graphs, replacing key `cost_meters` with `cost_meters + haversine(next_id, goal_id)` is admissible and consistent (by the triangle inequality), visiting far fewer nodes while guaranteeing the exact same optimal path.

**A\*** is Dijkstra with the key $d(v) + h(v)$, where $h$ is an *admissible* heuristic ($h(v) \le \delta(v, \text{goal})$). The straight-line haversine distance to the goal is admissible for metric edge lengths, and also *consistent* ($h(u) \le w(u, v) + h(v)$ by the triangle inequality), so A\* settles each node once and returns the same route while exploring fewer nodes. The maps are small enough that the server's router stays with plain Dijkstra; the legacy extractor used A\* on the pixel grid (History).

{% hint style="info" %}
**There are No Dumb Questions (Chapter 19)**

**Q: If A\* visits fewer nodes than Dijkstra and returns the exact same shortest route, why doesn't TrailGraph's server use A\*?**
**A:** Because a signboard map only has a few hundred to a few thousand junctions (`254` on Gyoda park, `1,872` on Funabashi town in `demo/trailgraph-20261211-1333.rl`)! Plain Dijkstra solves the entire graph in **~1 millisecond**—and doesn't even need a goal coordinate when finding the *nearest* match among 12 different `"toilet"` POIs simultaneously (multi-target Dijkstra stops the very instant the nearest toilet pops out of the heap!).

**Q: Why can't I just subtract 20 metres from paved trails to make the router prefer them?**
**A:** Because if a paved sidewalk is 15 metres long, subtracting 20 gives **$-5$ metres**—turning Dijkstra into a broken time machine! Always *multiply* undesirable edges by a factor $> 1$ (like $\times 1.25$ for dirt or $\times 2.0$ for off-network connectors) so every weight stays strictly positive.

**Q: When should I write a declarative Cypher query versus calling `CALL trailgraph.route_from_gps(...)`?**
**A:** Use **declarative Cypher** whenever your question is about *topology, counts, properties, proximity, or provenance*: *"which ski-in/ski-out lodges touch a beginner run?"*, *"how many kilometres of road came from CV vs. OSM?"*, or *"which dead ends sit within 40 m of a disconnected island via `:NEAR`?"* Switch to **`CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")`** the instant you need **metric-weighted shortest paths in metres**, **live off-network GPS snapping** (`×2` connector + 12 m slack), **grade/step-free filtering** without `shortestPath` backtracking freezes (§17.3), or **strict one-way uphill `:LIFT_TO` enforcement**. Declarative Cypher lets you ask *anything* about the graph; `route_from_gps` is the precision metric navigation engine plugged right into the same Cypher drawer!
{% endhint %}

### 19.2 Rules as predicates on edges

Every rule is a predicate that removes edges *before* the search, which keeps Dijkstra's correctness argument intact—and avoids the multi-minute backtracking freeze that happens when you bolt a `WHERE none(... = 'expert')` predicate onto Cypher's `shortestPath` (§17.3):

- **Path filter** (Smart Search): `PathFilter { difficulties, path_types, step_free_only }` (`src/graph/path_filter.rs`, parsed from `{"difficulty": [...], "path_type": [...], "step_free": bool}`; mirrored by `edgeMatchesPathFilter` in `web/js/path-filter.js`). Values of one field are alternatives, fields combine with AND; connectors (`SNAPPED_TO`, POI snaps, the GPS connector) always stay.
- **Step-free**: only `step_free: true` edges.
- **Lifts are one-way**: `LIFT_TO` is directed uphill (`osm-j1 -> osm-j2` on Niseko's `Ace family pair`, 839.2 m; reverse returns 0 edges); everything else is traversed both ways.
- **Never `:NEAR`**: `is_traversable_relationship` (`src/graph/proximity.rs`) strips all 3,047 `:NEAR` edges from `demo/trailgraph-20261211-1333.rl` before the adjacency list is even populated.
- `max_difficulty` (older API parameter, still accepted): runs harder than the given level are removed.

### 19.3 Starting from where you are

Your GPS position is almost never on a path. `route_with_options` (`src/graph/routing.rs`) projects it perpendicularly onto the polylines that can actually reach the goal, keeps the **6 nearest** (`ORIGIN_ENTRY_CANDIDATE_LIMIT`), and among those only roads at most **12 m** farther than the nearest (`ORIGIN_ENTRY_SLACK_METERS`), so a route starts on the road beside you, or an equally close one at a corner, never on a farther road reached by a long diagonal. The walk from you to each entry is a temporary `GPS_CONNECTOR` edge weighted **×2** (`OFF_NETWORK_WEIGHT_FACTOR`), so the route prefers joining the network early over cutting across blocks. Dijkstra then picks the best entry by itself. On the Gyoda photo, routes joining more than 25 m beyond the nearest road fell from 88 % to 6 % with the slack rule. The reply carries `total_m`, `snap_m` (the connector) and `nearest_road_m`. The phone's router (`routeStandaloneFromPosition`) applies the same 12 m slack and ×2 weight.

Here is how the exact procedure looks in the Cypher drawer (matching the live screenshot in `demo/demo-cypher.jpg` on Funabashi):

```sql
CALL trailgraph.route_from_gps($user_lat, $user_lon, "長津川ふれあい広場")
```

`execute_map_cypher` (`src/graph/types_and_helpers.rs`) detects the call via `is_route_from_gps_procedure_call`, binds `$user_lat` and `$user_lon` from the browser's live GPS puck (plus optional `step_free`, `max_difficulty`, or `path_filter` parameters), runs `route_with_options` purely in memory so **`trailgraph.rl` stays strictly read-only**, and returns a single Cypher-shaped row (`from_poi`, `to_poi`, `snap_dist_m`, `total_dist`, `hops`, `route_coords`) ready for the results table and the map route layer. On Funabashi town (`map-1796963138-2`), routing from `マツモトキヨシ` to `夏見日枝神社` via `route_from_gps` finds the **10-hop, 432.3 m** metric optimum—beating RelateDB's **9-hop, 947.8 m** `shortestPath` by **515.5 m**!

> **Under the Hood.** The weighted route is available three ways: `GET /api/route?scenario=…&lat=…&lon=…&to=…`, the Cypher procedure `CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")` (which keeps `trailgraph.rl` strictly read-only), and on the phone `routeStandaloneFromPosition`. `to` resolves by node id, exact `name` / `name_en`, or substring. `web/js/route-sync.js` re-runs the route as the user moves (debounced), so the line always starts at the puck. Note that `trailgraph.route_from_gps` is registered inside TrailGraph's Rust server, so it runs in the Cypher drawer and `POST /api/maps/{id}/cypher` (not in the standalone `relate` CLI).

### 19.4 Going anywhere: dropped pins and Stop Route

Not every destination is a saved place. A **long-press** on an empty spot of the map (a right-click with a mouse) drops a **temporary destination pin**, "Dropped Pin", and routes to it at once. Routing to it is the origin problem of §19.3 run at the other end. The pin is projected perpendicularly (§18.1) onto the roads that the origin's own nearby roads can reach, the same rules choose its exits (the nearest one plus any within 12 m of it, at most 6), and the leg from each exit point to the pin is a temporary `DESTINATION_CONNECTOR` edge weighted ×2. With $\mathbf{u}$ the user, $\mathbf{e}_o$ the road entry, $\mathbf{e}_d$ the road exit and $\mathbf{q}$ the pin, Dijkstra minimises

$$
C = 2\,\|\mathbf{u} - \mathbf{e}_o\| + L_{\text{network}}(\mathbf{e}_o \to \mathbf{e}_d) + 2\,\|\mathbf{e}_d - \mathbf{q}\|,
$$

while the distance shown is the unweighted walk, $\|\mathbf{u} - \mathbf{e}_o\| + L + \|\mathbf{e}_d - \mathbf{q}\|$. The weight only decides where to join and leave the paths. Restricting the exits to roads reachable from the origin mirrors §19.3: a pin beside a stray fragment leaves from the nearest road you can actually walk to, and the reply's `nearest_road_m` still says how close the stray road was.

One case needs care. When you and the pin are on the same road, the plain construction would walk to the road's end and back. The pieces of the road leading up to each exit point are therefore themselves offered to the origin as entries, so a pin 90 m along your own road is 90 m away (tested in `routing.rs`).

Nothing about the pin is stored. On the server it is the virtual node `temp-dest`, living for one `GET /api/route?…&to_lat=…&to_lon=…` request: no `:POI` node, no `:SNAPPED_TO` edge, nothing in the export (`tests/api_integration.rs` compares the map detail, the export and the POI count before and after). On the phone, `routeStandaloneToPoint` builds the same graph pieces in a copy of the graph, and the pin is never added to the map's nodes, so it never becomes a POI dot or a Smart Search keyword.

In the **Map** view (§9) a tap lands on a pixel of the original photo, not on the ground. The pin takes the GPS position of that pixel through the scan's own model, inverted exactly (`pixelToModelledGps`). A pixel off the photo, or one where the model has no ground (beyond the base homography's horizon, or where the Newton inversion fails), is refused with a short notice. The affine fallback that lets the view draw past the horizon is deliberately not used for a pin.

The lifecycle is deliberately simple: **there is one route target at a time**. A new pin replaces the old one. Choosing a saved place, a Smart Search hit, a Cypher row or a path's *Route* replaces the pin. **Stop Route**, the red button on the route card shown whenever a route is drawn, ends whatever route is on screen: the destination is forgotten, the queued refresh is cancelled, and a reply already in flight is dropped when it arrives (each request carries an id that must still be the latest). The pin goes with it. Opening another map does the same (`MAP_CHANGING_EVENT`). To keep a spot, *Save POI* on the route card hands the pin to the Create POI card; only *Create* writes it to RelateDB, and the route then continues to the new, permanent place.

> **Under the Hood.** The target and its lifecycle are a small pure module (`web/js/route-target.js`, `createRouteSession`), unit-tested with fake timers; `route-sync.js` draws it. The finger's long-press is detected from pointer events (`web/js/long-press.js`: one finger held 550 ms within 10 px), because browsers disagree on whether a held touch is a `contextmenu`. A long-press within a POI's 22 px hit circle or 6 px of a drawn path line drops nothing. The 22 px radius that selects a path by *tap* would leave almost no free spot on a dense town map at overview zoom, and a pin dropped just beside a path snaps onto it anyway.

{% hint style="warning" %}
**Chapter 19 Workshop — Dijkstra, $\times 2$ Connectors & Negative-Weight Traps! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** In `route_with_options` (`src/graph/routing.rs`), why does the loop skip any popped heap ticket where `cost_meters > distances[node_id] + 1e-6`?
- **Level 2 — Field Practice (Intermediate):** You are standing $10\text{ m}$ from Road A and $20\text{ m}$ from Road B (both within the $12\text{ m}$ slack). Walking via Road A takes $10\text{ m}$ off-network + $140\text{ m}$ on-road; walking via Road B takes $20\text{ m}$ off-network + $125\text{ m}$ on-road. Compute both the **true walking distance** and TrailGraph's **$\times 2$ weighted cost** ($2\times\text{snap} + L_{\text{network}}$). Which road wins, and what distance is displayed on screen?
- **Level 3 — Deep Dive (Difficult):** Trace Dijkstra step by step on a 3-node graph: $s \to u$ (weight $2$), $s \to y$ (weight $5$), and a forbidden negative "bonus" edge $y \to u$ (weight $-4$). Show the exact heap contents at each pop, proving how Dijkstra locks in the *wrong* distance for $u$—and explain how multiplying dirt paths by $1.25$ achieves a $20\%$ paved preference safely!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  Rust's `BinaryHeap` has no `decrease_key` method, so whenever Dijkstra discovers a shorter route to `next_id`, it pushes a *fresh, cheaper ticket* onto the heap. When the obsolete older ticket later pops off, `cost_meters > distances[node_id] + 1e-6` catches and discards it in $O(1)$ without re-relaxing any edges!
  *Why it matters in TrailGraph:* Standard lazy-deletion pattern keeps Rust Dijkstra fast, safe, and simple.

- **Level 2 (Field Practice):**
  - **Road A**: true walk $= 10 + 140 = \mathbf{150\text{ m}}$; weighted cost $= 2(10) + 140 = \mathbf{160}$.
  - **Road B**: true walk $= 20 + 125 = \mathbf{145\text{ m}}$; weighted cost $= 2(20) + 125 = \mathbf{165}$.
  - **Winner**: **Road A** ($160 < 165$), because cutting $20\text{ m}$ off-trail through brush or snow just to save $5\text{ m}$ is a bad trade! And the UI still displays the honest unweighted distance: **`150 m`**.
  *Why it matters in TrailGraph:* Guides hikers onto the path beside them instead of diagonally across fenced blocks.

- **Level 3 (Deep Dive):**
  1. Start: heap = `[(0, s)]`. Pop `s`: relax `u -> 2`, `y -> 5`. Heap = `[(2, u), (5, y)]`.
  2. Next pop: `(2, u)`! Dijkstra settles $u$ at $d(u) = 2$ (and if $u$ is the goal, **exits immediately**!).
  3. It completely misses $s \to y \to u$ with true cost $5 + (-4) = \mathbf{1}$!
  4. By contrast, multiplying dirt weights by $1.25$ keeps every weight strictly positive ($w > 0$), preserving Dijkstra's contradiction proof (and A\*'s admissibility!).
  *Why it matters in TrailGraph:* Guarantees every route is provably optimal under any path filter.
{% endhint %}
