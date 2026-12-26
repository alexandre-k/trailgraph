# 26. Giving back: the two-way OpenStreetMap merge

A scan often knows something OpenStreetMap does not: a toilet's name on the park board, a new trail, a lift that was dismantled. The OSM merge turns those differences into proposed edits, and a person decides every one of them before anything leaves the phone.

> **The Big Picture.** Think of two maps laid on top of each other: the one TrailGraph read from the signboard, and OSM's. Wherever they disagree, a coloured mark appears. Green: the board shows something OSM lacks. Amber: both have it, but the details differ. Dashed coral: OSM has it, the board does not *seem* to. Only you can turn a dashed coral mark into a crimson "really gone".

### 26.1 Four states

`POST /api/maps/{id}/osm-seed` fetches OSM inside the map's bounds from the Overpass API and stores it as `:OsmSeed` nodes. They are scoped by their own `osm_map_id` property, so routing, the map detail and share bundles never see them. Each element keeps its `version`, all its tags, and for a way its node ids, coordinates and versions. The comparison (`src/osm_diff.rs`, `conflate`) then sorts every feature into one of four states:

| State | Meaning | Exported? |
| :------------------------- | :--------------------------- | :------------ |
| `new` (emerald `#24A148`) | on the map, not in OSM | after *Approve* |
| `modified` (amber `#FF9500`) | in both, tags or a surveyed position differ | after *Approve* |
| `candidate_removed` (dashed coral) | in OSM, not found on the map | **never** |
| `confirmed_removed` (crimson `#FF3B30`) | a candidate the user deprecated or deleted | yes |

Places pair one-to-one within a match distance $\tau$ (25 m by default, 3–200 m), nearest first, and a name that agrees wins over a slightly nearer stranger. Paths are compared by **coverage**. Sample the map's path every 5 m, giving points $\mathbf{p}_1, \dots, \mathbf{p}_n$, and let $d(\mathbf{p}, W)$ be the perpendicular distance to an OSM way $W$ (§18.1):

$$
\operatorname{cov}(P, W) = \frac{1}{n}\,\bigl|\{\, i : d(\mathbf{p}_i, W) \le \tau \,\}\bigr| .
$$

A path with coverage $\ge 0.6$ against some way is the same path. One below $0.2$ against every way, and at least 25 m long, is `new`. The same measure run the other way round, OSM's way sampled against the map's paths, finds removal candidates: below $0.25$, and at least 30 m long.

### Math Room: Why coverage and not Hausdorff distance?

{% hint style="info" %}
![Felix Hausdorff (1868–1942)](../assets/portraits/hausdorff.png)

**Felix Hausdorff (1868–1942)** — *The Father of Modern Topology & Set Distances.*
A German mathematician (who also published plays and philosophy under the pen name *Paul Mongré*), Hausdorff founded general topology in his 1914 classic *Grundzüge der Mengenlehre* and defined the **Hausdorff distance** between two arbitrary shapes. It is mathematically gorgeous for clean shapes—and as TrailGraph learned on real trail maps, ruthlessly unforgiving of a single 40-metre label detour!
{% endhint %}

When comparing a traced trail $P$ against an OpenStreetMap way $W$, textbooks often reach for the **Hausdorff distance** $d_H(P, W)$. Yet `src/osm_diff.rs` uses the **coverage fraction** $\operatorname{cov}(P, W)$ instead—and pairs it with a grid (`SegmentIndex`) so the check runs in linear time $O(n)$. Why?

**Variables and notation:**

| Symbol | Meaning |
| :------------------ | :---------------------------------------------- |
| $\mathbf{p}_1, \dots, \mathbf{p}_n$ | points sampled every $5$ m along the traced trail $P$ |
| $W$ | an OpenStreetMap way (polyline of $m$ segments) |
| $d(\mathbf{p}_i, W)$ | perpendicular distance from sample $\mathbf{p}_i$ to $W$ (m) |
| $\tau$ | match tolerance (default $25$ m) |
| $\operatorname{cov}(P, W)$ | fraction of samples $\mathbf{p}_i$ within $\tau$ of $W$ |

**Why $\max$ is brittle, and a fraction is tough.** The directed Hausdorff distance from $P$ to $W$ is the *worst-case* distance over every sample:
$$d_H(P \to W) = \max_{1 \le i \le n} d(\mathbf{p}_i, W).$$
Think of grading a student's 40-question exam by looking *only* at their single worst answer! Because a trail traced from a signboard almost always has one brief detour—for instance, hopping around a text label (§15)—a single sample $40$ m off the true road makes Hausdorff shout *"No match!"* even when $97\,\%$ of the trail is dead-on (look at the right panel of `math_graphs_coverage.png` above!).

By contrast, **coverage** simply counts what *fraction* of samples land inside the tolerance band $\tau$:
$$\operatorname{cov}(P, W) = \frac{1}{n}\,\bigl|\{\, i : d(\mathbf{p}_i, W) \le \tau \,\}\bigr| \in [0, 1].$$
Now that one bad sample out of $40$ only nudges the score by $1/40 = 0.025$!

**Why `SegmentIndex` turns $O(n\cdot m)$ into $O(n)$.** Checking $n$ samples against all $m$ OSM segments on a map would take $n \times m$ distance calculations. Instead, `SegmentIndex` lays a square checkerboard grid over the map, with each square at least $\tau$ wide. Each OSM segment is filed into the squares it touches. When we test sample $\mathbf{p}_i$, `lines_within` only peeks into the $3\times 3$ (or few) grid squares within $\tau$ of $\mathbf{p}_i$—usually just a handful of segments! Since each lookup takes constant $O(1)$ work, checking all $n$ samples takes **$O(n)$** time total.

**Worked example.** Suppose a $200$ m trail is sampled every $5$ m ($n = 40$ points). Thirty-seven points lie within $8$ m of an OSM way $W$, and $3$ points around a badge detour lie $35$ m away. With $\tau = 25$ m:
- Hausdorff distance: $35\text{ m} > 25\text{ m}$ (fails).
- Coverage: $37 / 40 = 0.925 \ge 0.6$ (clean match!).

**In the codebase (Rust).** [`SegmentIndex::lines_within`](file:///home/alex/Documents/trailgraph/src/osm_diff.rs#L388-L395) in `src/osm_diff.rs` queries only the bounding cells within `radius_m`:

```rust
// src/osm_diff.rs
let min_cell = Self::cell_of(
    (point.0 - radius_m, point.1 - radius_m), self.cell_size_m,
);
let max_cell = Self::cell_of(
    (point.0 + radius_m, point.1 + radius_m), self.cell_size_m,
);
for cell_x in min_cell.0..=max_cell.0 {
    for cell_y in min_cell.1..=max_cell.1 {
        // check segments in self.cells.get(&(cell_x, cell_y))...
    }
}
```

{% hint style="warning" %}
**Pattern-Interrupt Challenge #27 — Count the Grid Cells in `SegmentIndex`!**
1. Look at `SegmentIndex::lines_within` (`src/osm_diff.rs`): why does it query every grid cell from `cell_of(point - radius_m)` through `cell_of(point + radius_m)` rather than checking only the single cell containing `point`?
2. When `cell_size_m == radius_m` (say both are $25\text{ m}$), what is the **maximum** number of grid cells visited by one `lines_within` lookup?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. Imagine `point` sits $1\text{ m}$ inside the right edge of cell `(5, 5)`, and an OSM trail passes $2\text{ m}$ to the right—inside cell `(6, 5)`! Even though the trail is only $3\text{ m} \le 25\text{ m}$ away, checking only cell `(5, 5)` would miss it completely! Spanning `point - radius_m` to `point + radius_m` guarantees we check every cell within Chebyshev distance $\tau$ of `point`.
2. Since `cell_size_m == radius_m`, moving left by `radius_m` shifts `cell_x` by at most `-1`, and moving right by `radius_m` shifts `cell_x` by at most `+1`—so `min_cell.0..=max_cell.0` spans at most **3** columns (`cx - 1, cx, cx + 1`) and **3** rows (`cy - 1, cy, cy + 1`):
   $$3 \times 3 = \mathbf{9\text{ grid cells maximum}}!$$
   That is why each lookup stays $O(1)$ regardless of how huge the OpenStreetMap extract is!
{% endhint %}

**Going further / potential improvements.**
- *Direction-aware (oriented) coverage*: at a tight switchback or parallel road, a sample might lie within $\tau$ of the *wrong* way running perpendicularly. Requiring the local tangent of $P$ and $W$ to agree within e.g. $45°$ (`|\cos\Delta\theta| \ge 0.707`) would prevent false matches at crossings without losing tolerance to curved bends.

### 26.2 Why a missing feature is only a candidate

{% hint style="info" %}
![Thomas Bayes (1701–1761)](../assets/portraits/bayes.png)

**Thomas Bayes (1701–1761)** — *The Minister Who Saved OpenStreetMap from False Alarms.*
An English Presbyterian minister and mathematician whose famous theorem on conditional probability was published two years *after* his death (1763) by his friend Richard Price, Bayes showed how to update your belief when rare events meet imperfect detectors. Whenever a computer-vision scan says *"this OSM trail seems missing"*, Bayes' rule reminds TrailGraph that a missed detection is $10\times$ more likely than a vanished trail!
{% endhint %}

An unconfirmed miss never deletes anything. Computer vision misses things far more often than the world loses them. A trail hidden under a label, a pale walkway below the band threshold, a toilet icon the VLM read as decoration: each of these makes an OSM feature "missing from the map". Its real-world probability of being gone is small. Suppose a scan finds 90 % of the real features and 1 % of OSM's features are truly obsolete. Then among OSM features the scan did not find, Bayes' rule gives

$$
P(\text{gone} \mid \text{missed}) = \frac{0.01 \cdot 1}{0.01 \cdot 1 + 0.99 \cdot 0.10} \approx 0.09 .
$$

![Bayes' rule in 100 squares: out of 100 OSM trails, only 1 is truly gone (coral), while 10 real trails are simply missed by CV (amber). Zooming into the 11 "missing" squares (right), 10 out of 11 (91%) are false alarms!](../assets/concept_bayes_osm.png)

{% hint style="info" %}
**There are No Dumb Questions (Chapter 26)**

**Q: If TrailGraph already spotted a trail in OpenStreetMap that isn't on the signboard, why can't it just auto-delete it from OSM to keep the map clean?**
**A:** Because of **Bayes' rule**! Real trails rarely vanish (maybe 1% per year), whereas computer vision easily misses 10% of real trails hidden behind text, glare, or pale ink. That means **9 out of 10** "missing" trails are actually still right there on the mountain! Auto-deleting them would commit 9 acts of map vandalism for every 1 real fix—which is why TrailGraph *always* asks a human and defaults to non-destructive lifecycle tags (`disused:` / `abandoned:`)!
{% endhint %}

{% hint style="warning" %}
**Chapter 26 Workshop — Coverage, `SegmentIndex` & Bayes' Rule! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A 200 m traced trail is sampled every 5 m ($n = 40$ samples). Suppose 37 samples sit within $8\text{ m}$ of an OSM way $W$, and 3 samples detour $35\text{ m}$ around a printed label. With match tolerance $\tau = 25\text{ m}$, compute both the **Hausdorff distance** and **coverage fraction** $\operatorname{cov}(P, W)$. Which one correctly matches the trail?
- **Level 2 — Field Practice (Intermediate):** In `SegmentIndex::lines_within` (`src/osm_diff.rs`), why must the lookup scan from `cell_of(point - radius_m)` through `cell_of(point + radius_m)` rather than checking only `cell_of(point)`? When `cell_size_m == radius_m`, what is the maximum number of grid cells visited per lookup?
- **Level 3 — Deep Dive (Difficult):** Suppose next year we upgrade TrailGraph's computer vision from $90\%$ recall to **$98\%$ recall** (only a **$2\%$ miss rate**), while $1\%$ of OSM trails are truly obsolete. Recompute $P(\text{gone} \mid \text{missed})$ with Bayes' rule—and calculate how many *real* trails automatic deletion would STILL destroy for every 1 truly obsolete trail it removed!
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Hausdorff distance: $\max_i d(\mathbf{p}_i, W) = \mathbf{35\text{ m}} > 25\text{ m}$ (**FALSE REJECTION** caused by 3 detour samples!).
  - Coverage fraction: $37 / 40 = \mathbf{0.925} \ge 0.60$ (**CLEAN MATCH!**).
  *Why it matters in TrailGraph:* Lets real CV trails match OSM ways cleanly even when a signboard label forces a brief detour.

- **Level 2 (Field Practice):**
  1. A sample sitting $1\text{ m}$ inside the border of cell `(5, 5)` can be just $3\text{ m}$ from an OSM trail lying in neighbour cell `(6, 5)`! Checking only `(5, 5)` would miss it completely.
  2. When `cell_size_m == radius_m`, `point ± radius_m` spans at most 3 columns (`cx-1, cx, cx+1`) $\times$ 3 rows (`cy-1, cy, cy+1`) = **$9$ grid cells maximum**!
  *Why it matters in TrailGraph:* Turns $O(n \cdot m)$ pairwise segment checks into $O(n)$ instant OSM conflation.

- **Level 3 (Deep Dive):**
  1. Out of 100 OSM trails: 1 is truly gone ($0.01 \times 1 = 0.01$), and 99 are still real, of which $2\%$ are missed ($0.99 \times 0.02 = 0.0198$). Plug into Bayes' rule:
     $$P(\text{gone} \mid \text{missed}) = \frac{0.01}{0.01 + 0.0198} = \frac{0.01}{0.0298} \approx \mathbf{33.6\%}.$$
  2. That means **$66.4\%$—2 out of every 3** "missing" trails—are STILL real! Automatic deletion would destroy **2 real trails for every 1 obsolete trail** removed!
  *Why it matters in TrailGraph:* Proves mathematically why human review is permanent, not a temporary workaround.
{% endhint %}

So nine in ten "missing" features are still there. Automatic deletion would vandalise OSM at that rate. So a candidate is drawn dashed, kept out of every export and upload, and the server refuses to *approve* one as it is (422). It becomes `confirmed_removed` only through a person's *Deprecate* or *Delete*. Candidates are also only raised where they can mean something:

- inside the map's inner area, at least max(30 m, 5 % of the shorter side) from its edge, where the artwork usually ends;
- for kinds of features the map draws at all: no ski-lift candidates on a town map, no restaurant candidates on a map that shows no restaurants.

**Deprecate is the default** for removals. It keeps the element and moves its main tags behind OSM's lifecycle prefixes: `aerialway=chair_lift` becomes `disused:aerialway=chair_lift`, `highway=path` becomes `abandoned:highway=path`, with the user's note. History, relations and other mappers' work stay intact. *Delete* is offered only when nothing else depends on the element; it is greyed out, with the reason, for a member of a relation or a way whose nodes other ways share.

### 26.3 Geometry is not moved on a hunch

A signboard is a drawing, so its positions are not measurements. A place on the map that is 14 m from OSM's node is reported ("the map's position is 14 m from OSM's but comes from the signboard"), but OSM's geometry is moved only in two cases. The position may be a **survey**: *I am here* on the inspection card takes a fresh GPS fix of ±15 m or better, moves the TrailGraph POI there and marks it `source='survey'`. Or the user ticks *Move OSM's geometry*. A moved way only shifts its interior nodes that are untagged and unshared, by 0.5–60 m. Areas are never moved.

### 26.4 From decisions to a changeset

Only approved items reach `build_change_set` (`src/osm_export.rs`):

- A **modify** keeps the element's id, its seed `version`, and every tag the user did not touch.
- A **create** gets a negative placeholder id; a new path reuses an existing OSM node within 3 m at its ends.
- A **delete** removes a way before its unshared, untagged nodes.

If OSM changed an element since the seed (a version mismatch), the item is skipped, not forced. The result can be saved as an OsmChange `.osc`, a JOSM `.osm`, or a GeoJSON review layer. It can also be uploaded as one changeset: `create` → `upload` → `close` over the OSM API 0.6 with an OAuth2 token. The upload goes to the OSM **sandbox** unless the user picks *Live OSM* and confirms. The changeset comment (at least 10 characters) and the source `survey;signboard` say where the knowledge came from. The changeset id is stored on the map (`osm_changeset_id`). The review itself stays on the device that made it: share bundles strip it (Chapter 25).

> **Under the Hood.** Overpass and the OSM API speak HTTPS through reqwest, TrailGraph's only HTTP client, set up with rustls on the `ring` provider (`http_client.rs`). It needs no OpenSSL and no extra C toolchain, so it builds for the Android server too. Inside RelateDB (`src/graph/osm_store.rs`), `:OsmSeed` nodes store way coordinates in the same flat `[lat0, lon0, …]` list format as path `mid` polylines (`node_ref_coords`, decoded with `decode_midpoint_list`) and are isolated behind `osm_map_id` (414 on Gyoda park, 1,641 on Niseko, and 2,813 on Funabashi town = 4,868 `:OsmSeed` nodes in `demo/trailgraph-20261211-1333.rl`). The review state lives on the compared `:POI` nodes and both directions (`id` and `id-rev`) of path edges (`osm_status`, `osm_review_json`, …) plus `:OsmRemovalCandidate` nodes. Decisions carry over a re-comparison while OSM's `version` is unchanged. Crucially, `write_by_id` applies updates in chunks of `IDS_PER_QUERY = 2000` using a single-pass `MATCH … AND x.id IN $ids SET x.osm_status = $by_id[x.id].status, …` instead of per-row `UNWIND … MATCH`, collapsing Funabashi town's 1,000-edge update time from **14.22 s** to **30.7 ms** (**463× faster**, §17.5)!

```rust
// src/graph/osm_store.rs — single-scan chunked batch write (O(E + R), not O(R · E))
fn write_by_id(
    connection: &mut Connection, map_id: &str, match_clause: &str,
    alias: &str, action: &str, rows_by_id: Vec<(String, JsonValue)>,
) -> GraphResult<()> {
    const IDS_PER_QUERY: usize = 2000;
    for chunk in rows_by_id.chunks(IDS_PER_QUERY) {
        let mut params = map_params(map_id);
        let ids: Vec<JsonValue> = chunk.iter().map(|(id, _)| json!(id)).collect();
        let by_id: serde_json::Map<String, JsonValue> = chunk.iter().cloned().collect();
        params.insert("ids".into(), json_to_relate_value(&JsonValue::Array(ids)));
        params.insert("by_id".into(), json_to_relate_value(&JsonValue::Object(by_id)));
        connection.query_with_params(
            &format!("{match_clause} AND {alias}.id IN $ids {action}"), params,
        ).map_err(to_error_string)?;
    }
    Ok(())
}
```

### 26.5 Taking from OSM: the merge on scan and Paths refresh

The comparison above only proposes edits *to* OSM. The **OSM Data Merge** switch on the Transpose a Map screen (Step 3, below *VLM Path Extraction*, on by default) works the other way: it folds OSM's paths and places into the map itself, so the routed map shows both what the board drew and what OSM knows. With the switch on, a scan fetches OSM for the map (Overpass) and the **Paths** refresh on the main screen merges again, from the map's cached OSM data when it has some. The rules (`src/osm_import.rs`):

- **OSM only adds.** Nothing the scan traced or read is moved, renamed or removed. A failed fetch leaves the map as traced, and the reply says why.
- **Paths fill gaps.** Every OSM footway, path, track, steps or road way (and on a ski map every run and lift) is cut at the nodes it shares with other OSM ways. Each piece is sampled every 5 m, and the samples within $\tau$ of a traced path count as *covered*, exactly as in §26.1. A run of uncovered samples at least 20 m long, on the map image, becomes a new edge with `source='osm'`. A run is extended to the covered samples just before and after it, so it starts within $\tau$ of the traced path it continues.
- **New paths join the network.** An end on an OSM node that another imported piece also uses becomes one junction, so OSM's crossings stay crossings. Any other end attaches to the nearest traced junction within $\tau$. Failing that, it cuts the nearest traced edge of its own family there into two (a footway never cuts a ski run), and failing that it is a dead end, as it is in OSM.
- **Places are matched first.** An OSM place within $\tau$ of a map POI with an agreeing name or a compatible kind is the same place. It keeps the board's position. OSM only fills its English name, or its name when the board's is a generic label like トイレ. An unmatched place becomes a POI with `source='osm'` and is snapped onto the paths like a hand-placed one. Unnamed places become pins only for a few useful kinds (toilets, parking, shelters, viewpoints, information offices, trailheads, lift stations), and street furniture never does (benches, vending machines, waste baskets). A map takes at most 150 places, most useful kinds first.
- **The review stays honest.** A feature taken from OSM matches its own OSM element in §26.1's comparison, so it is `matched`, never `new`, and proposes no tag change back to OSM.

Merging again is idempotent for places: an imported POI's id carries its OSM type and id (`{map}-osm-node-104`), so a second merge finds it and adds nothing. Imported paths are rebuilt with the traced network on every Paths refresh.
