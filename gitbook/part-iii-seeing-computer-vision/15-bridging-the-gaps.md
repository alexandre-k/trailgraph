# 15. Bridging the gaps

Labels, badges and icons punch holes in trails; a thinned skeleton is therefore a forest of fragments. `src/solve.rs` reconnects them, carefully: a bridge must look like a trail that was *hidden*, not invent a trail that never existed.

### 15.1 A cost field

Every pixel gets a walking cost:

$$
c(\mathbf{x}) = \begin{cases}
1.3, & \text{on a lift line},\\
\min\!\bigl(3.5,\ \tfrac{1}{0.15 + p(\mathbf{x})}\bigr), & \text{where the path probability } p(\mathbf{x}) \ge 0.25,\\
1.6, & \text{inside a ski run ribbon},\\
2.0, & \text{in an open area (plaza, lawn on a park map)},\\
2.2, & \text{on text or a badge},\\
8.5, & \text{on background},\\
\infty, & \text{excluded (outside the map, tree mask)}.
\end{cases}
$$

### 15.2 Searching from every loose end

Each dead end $e$, with outward unit tangent $\hat{\mathbf{u}}$, runs a Dijkstra search over 8-connected pixels, path cost $\sum_k c(\mathbf{x}_k)\,\|\mathbf{x}_k - \mathbf{x}_{k-1}\|$, bounded by a length budget of 8 stroke widths, at least 32 px and at most 95 px (135 px when the gap is text: `max_bridge_width_factor`, `min_bridge_length_px`, `max_bridge_length_px`, `text_bridge_length_px`), and by 32 768 expansions.

{% hint style="info" %}
**Symbol Decoder:**
- $\hat{\mathbf{u}}$ (**pointy hat**): a pure direction pointer shrunk to length `1` (a *unit vector*), so only its compass direction matters. (Elsewhere, a pointy hat like $\hat H$ marks a temporary normalized matrix during Hartley's DLT trick.)
- $\sum_k$ (capital Greek *Sigma*): "add all of these up" over every step $k$ along the bridge.
{% endhint %}

A landing on another fragment becomes a candidate bridge if it passes four gates:

1. **Direction cone**: the landing lies within 38° of $\hat{\mathbf{u}}$ (`max_angle_deviation_deg`).
2. **Efficiency**: cost per pixel of length at most 4.8 (`max_cost_per_px`): bridges over empty background fail.
3. **Style compatibility**: both sides are lifts or both are not, with compatible levels, ink $\Delta E_{76} \le 26$ and width ratio $\le 2.8$; or a short **T-junction** snap where the bridge crosses into a wide ski ribbon roughly perpendicularly ($|\sin| \ge 0.35$ between bridge and target, cost per pixel $\le 3.5$).
4. **No riding alongside**: a bridge that runs parallel (alignment $> 0.707$) along a stroke of incompatible style is rejected; crossing it nearly perpendicularly is allowed.

On park maps every walkway is the same unpainted class, so the style gates are relaxed ($\Delta E \le 60$, width ratio $\le 6$), bridges may reach 40 widths or 14 % of the longer side, and dead ends may snap up to 2.5 % of it.

### 15.3 Kruskal on the candidates

Candidates are sorted by cost per pixel and accepted greedily with a **union–find** structure, exactly as in Kruskal's minimum spanning tree algorithm: a bridge is taken only if it joins two *different* components. The result adds no cycles, so bridging can never create a phantom loop that shortcuts a route, and the cheapest plausible connection wins whenever two would join the same pair. A landing in the interior of an edge splits that edge at the nearest arc-length point.

### Math Room: Why Kruskal's greedy forest is optimal here

After our geometric and colour checks throw out implausible bridges, `src/solve.rs` sorts the surviving candidate bridges from cheapest to most expensive and greedily accepts each one—*as long as* it connects two islands of trails that aren't already connected. Wait: in life, being greedy (always grabbing the cheapest thing right in front of you) often backfires! Why does greedy actually find the **globally cheapest** way to reconnect the trail network here?

**Variables and notation:**

| Symbol | Meaning |
| :------------- | :--------------------------------------------------- |
| $G = (V, E)$ | candidate graph: vertices $V$ = trail islands, edges $E$ = valid bridges |
| $w(e) > 0$ | cost per pixel of candidate bridge $e \in E$ |
| $F \subseteq E$ | cycle-free set of bridges (a *spanning forest*) |
| $(S, V \setminus S)$ | a *cut*: splitting the islands into two separate groups |

{% hint style="info" %}
![Joseph Kruskal (1928–2010)](../assets/portraits/kruskal.png)

**Joseph Bernard Kruskal (1928–2010)** — *Connecting Every Island at Minimum Cost.*
An American mathematician and Bell Labs statistician (and brother of two other famous mathematicians!), Kruskal published his 3-page minimum-spanning-tree paper in 1956—the exact same year Dijkstra sat down for coffee in Amsterdam! His greedy "sort edges and skip cycles" recipe is why TrailGraph bridges broken trail fragments cleanly without inventing phantom shortcut loops.
{% endhint %}

{% hint style="info" %}
**Core Concept: Union–Find (Disjoint Sets) — The "Boss of the Island" Trick.**
How does Kruskal's loop check in practically $O(1)$ time whether two dead ends already belong to the same connected trail island? Using a **Disjoint Set** (also called **Union–Find**):
- Every trail island starts as its own tiny club where it is its own **boss** (`parent[i] = i`).
- `find(x)` follows `parent` pointers up to the club's boss. Along the way, **path compression** re-points everyone it passed *straight to the boss*, flattening tall chains into 1-hop lookups!
- `union(a, b)` checks if `find(a) == find(b)`. If they already share a boss, adding a bridge would create a cycle—**reject it!** Otherwise, make one boss report to the other—**bridge accepted!**
{% endhint %}

![Visual proof of Kruskal's Cut Property: (Left) Adding Kruskal's cheapest bridge e_k (cost 1.8) across the cut to a rival forest T* creates a loop that must cross back along some pricier bridge e' (3.9). (Right) Swapping out e' for e_k keeps everything connected and cycle-free while strictly saving cost!](../assets/concept_kruskal_swap.png)

**Step-by-step proof (the "edge swap" trick).** Sort the bridges $e_1, e_2, \dots, e_m$ from cheapest to dearest. Suppose Kruskal's greedy loop just picked bridge $e_k$, which joins an island in group $S$ to an island outside $S$.

Notice that $e_k$ must be the **cheapest bridge** crossing between $S$ and the rest of the map (if a cheaper bridge $e_j$ with $j < k$ had crossed between them, we would have already picked it—or its endpoints would already be joined!).

Now imagine a rival claiming they have a *better* cycle-free forest $T^\star$ that doesn't use $e_k$. Watch what happens if we add $e_k$ to $T^\star$:
1. Since $T^\star$ already connects the same islands, adding $e_k$ creates a loop (cycle).
2. That loop crosses from $S$ to outside $S$ along $e_k$, so to get back to $S$ the loop *must* cross back along some other bridge $e'$ in $T^\star$.
3. Because $e_k$ is the cheapest bridge across that gap, $w(e_k) \le w(e')$.
4. **Swap them!** Remove $e'$ from $T^\star$ and keep $e_k$. You still have a valid cycle-free forest, and its total cost is $\le$ $T^\star$'s cost!

Repeating this swap for every greedy choice proves that Kruskal's forest has the **smallest possible total cost** among all cycle-free bridge sets! (Just remember: the geometric gates run *before* sorting, so optimality holds over the bridges the gates allow.)

**Worked example.** Suppose components $\{1, 2, 3\}$ have four valid bridges: $(1,2)$ cost $1.8$, $(2,3)$ cost $2.2$, $(1,3)$ cost $2.9$, and another $(1,2)$ cost $3.4$. Sorting gives $1.8, 2.2, 2.9, 3.4$. Kruskal accepts $(1,2)$ ($1.8$) and $(2,3)$ ($2.2$), then skips $(1,3)$ ($2.9$) and $(1,2)$ ($3.4$) because `find(1) == find(3) == find(2)`. Total cost: $4.0$, cycle-free.

**In the codebase (Rust).** [`DisjointSet`](file:///home/alex/Documents/trailgraph/src/solve.rs#L586-L616) in `src/solve.rs` implements union–find with path compression:

```rust
// src/solve.rs
fn union(&mut self, left: u32, right: u32) -> bool {
    let root_left = self.find(left);
    let root_right = self.find(right);
    if root_left == root_right {
        return false;
    }
    self.parent[root_left as usize] = root_right;
    true
}
```

{% hint style="warning" %}
**Chapter 15 Workshop — Cost Fields, Bridges & Kruskal Forests! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Using the pixel cost field in §15.1 (`text = 2.2`, `background = 8.5`, efficiency gate `<= 4.8` cost/px), compute the cost per pixel of: (a) a 30 px bridge crossing straight across a text badge, and (b) a 30 px bridge crossing empty snow. Which one passes Gate 2?
- **Level 2 — Field Practice (Intermediate):** Suppose 4 disconnected trail islands `{A, B, C, D}` have 5 gate-passing candidate bridges: `(A, B): 1.9`, `(C, D): 2.1`, `(B, C): 2.5`, `(A, C): 2.8`, `(A, D): 3.2`. Run Kruskal's algorithm with Union–Find by hand, listing each bridge as ACCEPTED or REJECTED and giving the total forest cost.
- **Level 3 — Deep Dive (Difficult):** Explain (a) why accepting redundant bridges under cost `4.8` would create dangerous phantom shortcuts on a ski map, and (b) what happens to `DisjointSet::find`'s worst-case runtime over $N$ unions if you remove the path-compression loop (`self.parent[cursor] = root`).
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Across text badge: $2.2 \le 4.8 \implies$ **PASSES** (bridged!).
  - Across empty snow: $8.5 > 4.8 \implies$ **FAILS** (refused!).
  *Why it matters in TrailGraph:* Reconnects trails hidden under printed labels without inventing fake trails across empty snow.

- **Level 2 (Field Practice):**
  Sorted order: `1.9, 2.1, 2.5, 2.8, 3.2`:
  1. `(A, B)` (1.9): `{A, B}`, `{C}`, `{D}` $\implies$ **ACCEPTED**.
  2. `(C, D)` (2.1): `{A, B}`, `{C, D}` $\implies$ **ACCEPTED**.
  3. `(B, C)` (2.5): joins `{A, B}` and `{C, D}` into `{A, B, C, D}` $\implies$ **ACCEPTED**.
  4. `(A, C)` (2.8): `find(A) == find(C)` $\implies$ **REJECTED** (cycle!).
  5. `(A, D)` (3.2): `find(A) == find(D)` $\implies$ **REJECTED** (cycle!).
  Total minimum spanning forest cost: $1.9 + 2.1 + 2.5 = \mathbf{6.5}$.
  *Why it matters in TrailGraph:* Provably lowest-cost cycle-free reconnection via the Cut Property!

- **Level 3 (Deep Dive):**
  1. Redundant bridges between two already-connected parallel ski runs invent **fake cross-snow shortcuts** that Dijkstra would eagerly route beginners down!
  2. Without path compression, chaining `0 -> 1 -> ... -> N-1` builds a tall $N$-node chain, degrading `find` from $O(\alpha(N)) \approx O(1)$ to **$O(N)$ per call** ($O(N^2)$ overall).
  *Why it matters in TrailGraph:* Keeps bridging both topologically safe and instantaneous.
{% endhint %}

**Going further / potential improvements.**
- *Union by rank*: adding a small `rank: Vec<u8>` array to `DisjointSet` alongside path compression guarantees $O(\alpha(V))$ amortized time per operation even in adversarial merge orders.
- *Controlled cycle closure*: real trail networks *do* have loops broken by labels; allowing a second pass of very high-confidence bridges (e.g. cost/px $< 2.5$ across text masks) between vertices whose current graph distance is $> 3\times$ the bridge length could restore genuine loops without inventing shortcuts.

### 15.4 On the phone

`snapDeadEnds` and `bridgeComponents` in `web/js/skeleton-graph.js` are the same two passes in simplified form: a dead end snaps onto a road just across a gap ($\max(12, 2.5w)$ px), then components are joined by bounded bridges, shortest first, Kruskal-style, up to 5 % of the longer side (park boards: snaps 2.5 %, bridges 14 %, but bridges longer than 5 % must face along the walkway within 38°).
