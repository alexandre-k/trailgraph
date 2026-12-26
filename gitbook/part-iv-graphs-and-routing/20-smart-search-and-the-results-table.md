# 20. Smart Search and the results table

### 20.1 Keywords from the map's own places

The Cypher drawer opens with a search bar and keyword chips. The chips are **the places of the map on screen**: the categories of its *snapped* POIs with counts, most places first, then their names. On `demo/trailgraph-20261211-1333.rl`, Gyoda park (`map-1796959911-2`) offers `landmark 28, park 9, bus stop 5, school 5, information 4, parking 3, toilet 2, shop 2, …`; Niseko ski (`map-1796960290-2`) offers `station 60, parking 44, landmark 41, toilet 20, restaurant 4, first aid 3, …`. Each map keeps its own set, and nothing of one map is ever shown on another.

The set comes from RelateDB (`POI_KEYWORDS_CYPHER` in `web/js/poi-keywords.js`):

```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en,
       p.category AS category, p.lat AS lat, p.lon AS lon
ORDER BY name
```

or, on standalone and offline maps, from the graph drawn on the device (POI nodes marked `snapped` or joined by a `SNAPPED_TO` edge). Categories that say nothing about a place (`pin`, `you_are_here`) give no chip; such places are found by name.

A chip or a typed query becomes search terms that must all hold. A term matches a place whose category it names, synonyms included (`food` → `restaurant`, `train` → `station`, `wc` → `toilet`, `公園` → `park`), or whose name or English name contains it, Japanese included. The whole query is one term when something matches it, otherwise each word is a term. The same criteria run on the device (`findMatchingPois`) and in RelateDB (`buildPoiSearchCypher`, with quotes escaped), so the results table and the route always agree. Here is the exact Cypher `buildPoiSearchCypher` generates when a user searches `公園` on Gyoda park (`map-1796959911-2`):

```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
WHERE (toLower(coalesce(p.category, '')) IN ['park']
       OR toLower(p.name) CONTAINS '公園'
       OR toLower(coalesce(p.name_en, '')) CONTAINS '公園')
RETURN DISTINCT p.id AS poi_id, p.name AS name,
       p.category AS category, p.lat AS lat, p.lon AS lon
ORDER BY name
```

On `demo/trailgraph-20261211-1333.rl`, RelateDB executes that query in **2.24 ms** and returns all **14** matching places (`バク広場`, `催物広場`, `日本庭園`, `東メイン広場`, `芝生広場`, `行田3丁目公園`, `行田公園(1)`, `行田公園(2)`, `行田子供の広場`, `西メイン広場`, `送生広場`, plus three `県立行田公園　案内図` signboards).

#### War story: the missing Japanese POIs

Look closely at the `coalesce(p.name_en, '')` wrapper in the query above—it looks like minor boilerplate until you see what happens in `demo/trailgraph-20261211-1333.rl` without it! Across the three maps in our demo bundle, **325 of 424 POIs (76.7%) have `name_en: null`** (37 of 61 on Gyoda park, 127 of 182 on Niseko, and **161 of 181**—nearly 90%—on Funabashi town, where neighbourhood shrines like `夏見日枝神社`, bus stops like `行田団地`, and plazas like `西メイン広場` carry only Japanese names!).

Early Smart Search prototypes concatenated or negated fields without `coalesce(...)`—for example `WHERE toLower(p.name + ' ' + p.name_en) CONTAINS '行田'` or `WHERE toLower(p.name_en) <> 'wc'`. In JavaScript, you might half-expect missing text to turn into `""`. In Cypher, `NULL` is **contagious**: `'行田天満宮' + ' ' + NULL` collapses to **`NULL`**, `NULL CONTAINS '行田'` evaluates to **`NULL`**, and `WHERE NULL` **silently drops the row with zero errors or warnings!** On Gyoda park, searching `行田` with unguarded concatenation silently dropped **14 of 20** Japanese POIs (`行田天満宮`, `行田団地`, `行田3丁目公園`, …), returning only the 6 bilingual ones! Wrapping every optional property in `coalesce(..., '')` inside `buildPoiSearchCypher` (`web/js/poi-keywords.js`) ended the ghost disappearances forever.

### Math Room: Three-Valued Kleene Logic (`NULL` Propagation) & Set Semantics in Cypher

Why does `NULL <> 'wc'` fail to match a Japanese shrine whose English name is `NULL`? Because Cypher (like SQL before it, going back to E. F. Codd and logician Stephen Cole Kleene's 1938 **strong three-valued logic** $K_3$) adds a third truth value: **`NULL` ("UNKNOWN")**.

{% hint style="info" %}
**Mental Model: The "Mystery Envelope" (`NULL`).**
Think of `NULL` not as *blank paper*, but as a **sealed mystery envelope** whose contents nobody opened!

- Ask *"is what's inside the envelope equal to `'wc'`?"* → **"I don't know!" (`NULL`)**
- Ask *"is what's inside the envelope NOT equal to `'wc'`?"* → **Still "I don't know!" (`NULL`)**
- Ask *"is `NOT (I don't know)` true?"* → **Still "I don't know!" (`NULL`)**
- Only **short-circuit absorption** can overpower an unknown envelope: `TRUE OR NULL` is guaranteed **`TRUE`** (no matter what's inside the envelope!), and `FALSE AND NULL` is guaranteed **`FALSE`**!
{% endhint %}

**Kleene's Three-Valued Truth Tables (`T` = `TRUE`, `F` = `FALSE`, `U` = `NULL` / UNKNOWN):**

| `A` | `B` | `A AND B` | `A OR B` | `NOT A` |
| :--: | :--: | :-------: | :------: | :-----: |
| `T` | `T` | `T` | `T` | `F` |
| `T` | `F` | `F` | `T` | `F` |
| `T` | `U` | **`U`** | **`T`** *(rescued!)* | `F` |
| `F` | `F` | `F` | `F` | `T` |
| `F` | `U` | **`F`** | **`U`** *(dropped in `WHERE`!)* | `T` |
| `U` | `U` | **`U`** | **`U`** | **`U`** *(still unknown!)* |

And Cypher's `WHERE` filter follows one strict rule: **keep a row if and only if the predicate evaluates to `TRUE`**—both `FALSE` **and** `NULL` are discarded! Meanwhile, string and comparison operators propagate `NULL`:
$$\text{str} + \texttt{NULL} = \texttt{NULL}, \qquad \texttt{NULL}\ \texttt{CONTAINS}\ s = \texttt{NULL}, \qquad \texttt{NULL} \ne s = \texttt{NULL}, \qquad \texttt{toLower}(\texttt{NULL}) = \texttt{NULL}.$$

**Measured proof on Gyoda park (`map-1796959911-2`, 61 snapped POIs: 24 with `name_en`, 37 with `name_en IS NULL`):**

| Cypher `WHERE` Predicate (Gyoda park, 61 POIs) | Without `coalesce(p.name_en, '')` | With `coalesce(p.name_en, '')` | Japanese POIs Silently Lost! |
| :------------------------------------------------------- | --------------------------------: | -----------------------------: | ---------------------------: |
| `toLower(p.name + ' ' + p.name_en) CONTAINS '行田'` | **6** rows | **20** rows | **14 lost (70%!)** |
| `toLower(p.name_en) <> 'wc'` | **23** rows | **60** rows | **37 lost (62%!)** |
| `NOT (toLower(p.name_en) CONTAINS 'toilet')` | **24** rows | **61** rows | **37 lost (61%!)** |

Notice how `coalesce(x, '')` acts as a mathematical **projection** mapping the 3-valued domain $\{\text{String} \cup \{\texttt{NULL}\}\}$ cleanly back onto the 2-valued Boolean domain $\{T, F\}$ before `toLower`, `CONTAINS`, `<>`, or `NOT` ever sees it!

**Set Semantics vs. Bag Semantics: Why `RETURN DISTINCT` Is Non-Negotiable.**
A Cypher `MATCH` clause operates under **bag (multiset) semantics**, *not* set semantics: it emits **one output row per matching subgraph homomorphism**! Consider:
```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
```
If a POI sits at a four-way corner and ever acquires $m$ `:SNAPPED_TO` links (or if a diagnostic query matches `(p:POI)-[:SNAPPED_TO]->(:Junction)-[r:PATH_TO]->()` where a junction has degree $d$), Cypher emits that single POI **$m$ times** (or $d$ times)—inflating chip counts (`restaurant 6` instead of `restaurant 3`!) and flooding the results table with duplicate rows. Adding `RETURN DISTINCT p.id AS poi_id, …` applies a hash-set deduplication operator before `ORDER BY name`, restoring clean **set semantics** regardless of node degree.

![Inside TrailGraph's Dual Query Engine, calibrated to `demo/trailgraph-20261211-1333.rl`. Top lane: `buildPoiSearchCypher` on Gyoda park (`2.24 ms`)—ASCII pattern + `$map_id` parameter binding, `MorselPipeline Expand`, Kleene 3-valued `coalesce` gate rescuing 37 Japanese-only POIs, and `RETURN DISTINCT`. Bottom lane: `CALL trailgraph.route_from_gps` on Funabashi town—procedure intercept (strictly read-only on `trailgraph.rl`), edge-predicate pruning, Rust `BinaryHeap` Dijkstra with $\times 2$ GPS connectors, saving `515.5 m` over hop-count `shortestPath`.](../assets/cypher_execution_pipeline.png)

**In the codebase (JavaScript).** [`buildPoiSearchCypher`](file:///home/alex/Documents/trailgraph/web/js/poi-keywords.js#L207-L224) in `web/js/poi-keywords.js` wraps both `p.category` and `p.name_en` in `coalesce(..., '')`, escapes single quotes (`O'Neill` → `'o\'neill'`), and ends with `RETURN DISTINCT`:

```javascript
// web/js/poi-keywords.js — Kleene-safe, quote-escaped Cypher builder
export function buildPoiSearchCypher(criteria) {
  const termConditions = (Array.isArray(criteria) ? criteria : []).map((term) => {
    const alternatives = [];
    if (term.categories.length) {
      alternatives.push(
        "toLower(coalesce(p.category, '')) IN [" +
          term.categories.map(cypherString).join(", ") + "]"
      );
    }
    if (term.text) {
      alternatives.push("toLower(p.name) CONTAINS " + cypherString(term.text));
      alternatives.push(
        "toLower(coalesce(p.name_en, '')) CONTAINS " + cypherString(term.text)
      );
    }
    return "(" + alternatives.join(" OR ") + ")";
  });
  return (
    "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()" +
    (termConditions.length ? " WHERE " + termConditions.join(" AND ") : "") +
    " RETURN DISTINCT p.id AS poi_id, p.name AS name, p.category AS category, " +
    "p.lat AS lat, p.lon AS lon ORDER BY name"
  );
}
```

{% hint style="warning" %}
**Pattern-Interrupt Challenge #24 — Be Kleene's Truth Evaluator!**
Evaluate these four Cypher predicates on Gyoda park's `行田天満宮` (`{name: '行田天満宮', name_en: NULL, category: 'landmark'}`), stating whether each produces `TRUE`, `FALSE`, or `NULL`—and whether `WHERE` keeps or drops the shrine:
1. `toLower(p.name) CONTAINS '行田' OR toLower(p.name_en) CONTAINS '行田'`
2. `toLower(p.name) CONTAINS 'shrine' OR toLower(p.name_en) CONTAINS 'shrine'`
3. `NOT (toLower(p.name_en) CONTAINS 'toilet')`
4. `NOT (toLower(coalesce(p.name_en, '')) CONTAINS 'toilet')`
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. `TRUE OR NULL` = **`TRUE`** → **KEPT!** (Short-circuit `TRUE` rescues the `OR`!)
2. `FALSE OR NULL` = **`NULL`** → **DROPPED!** (Correct here since neither matches, *but* notice it evaluated to `NULL`, not `FALSE`—so wrapping it in `NOT (...)` would fail!)
3. `NOT (NULL)` = **`NULL`** → **DROPPED!** (Bug: a shrine that is obviously *not* a toilet vanished!)
4. `coalesce(NULL, '')` = `''` → `'' CONTAINS 'toilet'` = `FALSE` → `NOT (FALSE)` = **`TRUE`** → **KEPT!**
*Why it matters in TrailGraph:* Never trust bare `NULL` inside `WHERE`—always project optional properties with `coalesce(prop, '')`!
{% endhint %}

The matches fill the results table, and the app routes to the nearest one from your position: *"14 places match “公園” · route to the nearest: …"*. A word that matches nothing says what the map has instead. A typed **grade or path type of this map's own paths** (`beginner` on Niseko, `walkway` on Gyoda park) still works as a path filter (§19.2): only matching paths are drawn and routed until *Clear*. Those grade words are checked against the map's own edges (`RECURRING_KEYWORDS_CYPHER`) but are not shown as chips: "easy", "trail" and "step-free" made no sense as suggestions on a city map.

> **Under the Hood.** `web/js/poi-keywords.js` is pure (keyword building, search criteria, Cypher, nearest place) and unit-tested; `web/js/smart-search.js` wires it to the drawer. Keyword sets live per map in `keywordSetsByMap`, keyed by map id or `standalone:<serial>`; a map opened again shows its stored set at once while it is refreshed, and a reply for a map that is no longer on screen only fills that map's own set. Opening another map clears the chips, the filter and the results table *before* the new map is drawn (`MAP_CHANGING_EVENT`), because a stale row could otherwise select a place of the previous map.

### 20.2 Rows that point at the map

Every results row that names something on the map can be touched (`resolveCypherRowTarget` in `web/js/cypher-row-targets.js`): a row naming an edge selects that path as a tap on it would (amber core, cyan glow, the edge information pill), a POI row selects the place, a junction row marks the node, and a row with only coordinates or a polyline marks that point or line. Smart Search selects the row of the place it routes to.

### 20.3 What is drawn on top of what

Vector layers sit in their own panes inside the rotating pane, bottom to top: the trail network (z 400) < the selected path (410) < the route to the destination (420) < POI dots and their tap targets (430) < Cypher result points (450) < markers (600: A / B badges, the dropped pin, the puck). A route to a dropped pin ends in a dashed fuchsia leg from the path to the pin, and the pin itself (a dashed, slowly turning fuchsia ring around a B) stands in for the orange B badge. The route therefore always lies *on* the paths it follows, even after they are redrawn, and never hides a place.

{% hint style="warning" %}
**Chapter 20 Workshop — Smart Search, Kleene `NULL` Traps & Set Semantics! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Funabashi town (`map-1796963138-2` in `demo/trailgraph-20261211-1333.rl`) has `181` snapped POIs, of which `161` have `name_en: null` and `20` have an English `name_en` (none of which equals `'dummy'`). How many rows does `MATCH (p:POI {map_id: 'map-1796963138-2'}) WHERE p.name_en <> 'dummy' RETURN count(p)` return—and how many does it return when fixed with `coalesce(p.name_en, '') <> 'dummy'`?
- **Level 2 — Field Practice (Intermediate):** Suppose a contributor runs the following Cypher query on Niseko (`map-1796960290-2`) to list every ski-in/ski-out lodge or hot spring directly touching a ski run:
  ```sql
  MATCH (stay:POI {map_id: 'map-1796960290-2'})-[:SNAPPED_TO]->(:Junction)-[:SKI_RUN]->()
  WHERE stay.category IN ['landmark', 'bath']
  RETURN stay.name AS ski_in_ski_out
  ```
  If `いこいの湯宿　いろは` is snapped to a junction with `3` outgoing `:SKI_RUN` edges, how many times will it appear in the output? What single keyword fixes the query, and why might the inn *still* appear twice with slightly different spelling?
- **Level 3 — Deep Dive (Difficult):** Explain what happens in `buildPoiSearchCypher` (`web/js/poi-keywords.js`) when a user types a **two-word query** like `"park 案内図"` (neither matching a single POI name verbatim) versus a single-word query containing an apostrophe like `"Mo'orea"` (a real lodge on Niseko, `map-1796960290-2-osm-node-2039460434`). Write the exact Cypher `WHERE` clause generated for `"Mo'orea"` and explain how `cypherString` prevents Cypher syntax errors and injection!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions (Verified on `demo/trailgraph-20261211-1333.rl`):**

- **Level 1 (Warm-Up):**
  - Without `coalesce`: `NULL <> 'dummy'` evaluates to `NULL` (dropped!) for all `161` Japanese-only POIs, so the query returns only **`20`** rows—losing **89%** of Funabashi's POIs!
  - With `coalesce(p.name_en, '') <> 'dummy'`: `'' <> 'dummy'` is `TRUE`, returning all **`181`** POIs!
  *Why it matters in TrailGraph:* Most Japanese signboard POIs have `name_en: null`; forgetting `coalesce` silently hides them.

- **Level 2 (Field Practice):**
  1. Under Cypher's **bag semantics**, matching `3` outgoing `:SKI_RUN` edges emits `3` separate match bindings, so `いこいの湯宿　いろは` appears **`3` times**!
  2. Adding **`DISTINCT`** (`RETURN DISTINCT stay.name AS ski_in_ski_out`) collapses duplicate bindings back to set semantics.
  3. Even with `DISTINCT`, the inn still appears **twice** on Niseko (`いこいの湯宿　いろは` with a full-width space as `category: 'bath'`, and `いこいの湯宿いろは` without a space as `category: 'landmark'`) because OpenStreetMap models the bath and the lodging as two separate nodes with slightly different Unicode strings!
  *Why it matters in TrailGraph:* `RETURN DISTINCT` fixes graph-multiplicity duplicates, while Unicode normalization (`NFKC`) in `poi-keywords.js` bridges full-width/half-width spacing on the client.

- **Level 3 (Deep Dive):**
  1. For `"park 案内図"`, `buildPoiSearchCriteria` first checks if any single POI matches the whole string `"park 案内図"`; when none does, it splits on spaces into **two terms** joined with `AND` in the `WHERE` clause (so a POI must satisfy *both* the `park` term—matching `category: 'park'` or text `'park'`—*and* the `案内図` term!).
  2. For `"Mo'orea"`, `cypherString` escapes backslashes (`\ → \\`) and single quotes (`' → \'`), generating:
     ```sql
     WHERE (toLower(p.name) CONTAINS 'mo\'orea'
            OR toLower(coalesce(p.name_en, '')) CONTAINS 'mo\'orea')
     ```
     Because the single quote is escaped before wrapping in `'...'`, an apostrophe in `"Mo'orea"` or `"O'Neill's Pub"` never terminates the Cypher string literal early—blocking both accidental syntax crashes and crafted injection strings!
  *Why it matters in TrailGraph:* Real-world place names are full of apostrophes, full-width Japanese spaces, and missing translations; defensive Cypher generation keeps Smart Search rock-solid on every map.
{% endhint %}

{% hint style="info" %}
**Try It Live in Julia — `notebooks/03_graphs_cypher_and_routing.jl` (Part IV & VI Lab):**
Experiment directly against a safe `/tmp/` copy of `demo/trailgraph-20261211-1333.rl` (never locking or modifying the original `.rl` file): execute live Cypher queries via `relate` (or a local TrailGraph HTTP server), watch `[*1..d]` explode vs. `shortestPath` and weighted Dijkstra (reproducing the **515.5 m** Funabashi counterexample live!), benchmark `UNWIND` ($O(R\cdot E)$) vs. chunked `WHERE r.id IN $ids` ($O(E + R)$), drag perpendicular POI snaps with $\times 2$ connectors, toggle `coalesce(p.name_en, '')` live on Kleene 3-valued `NULL` queries, and test Chapter 26's OSM coverage vs. Hausdorff distance, `SegmentIndex` grid probes, and Bayes' rule $P(\text{gone} \mid \text{missed})$!
{% endhint %}
