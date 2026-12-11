### A Pluto.jl notebook ###
# v1.0.3

using Markdown
using InteractiveUtils

# This Pluto notebook uses @bind for interactivity. When running this notebook outside of Pluto, the following 'mock version' of @bind gives bound variables a default value (instead of an error).
macro bind(def, element)
    #! format: off
    return quote
        local iv = try Base.loaded_modules[Base.PkgId(Base.UUID("6e696c72-6542-2067-7265-42206c756150"), "AbstractPlutoDingetjes")].Bonds.initial_value catch; b -> missing; end
        local el = $(esc(element))
        global $(esc(def)) = Core.applicable(Base.get, el) ? Base.get(el) : iv(el)
        el
    end
    #! format: on
end

# ╔═╡ 30000001-0001-4000-8000-000000000001
begin
	using Pkg
	Pkg.activate(@__DIR__)
	using PlutoUI
	using Plots
	using JSON
	using HTTP
	using DataStructures
	using Colors
	using LinearAlgebra
	using Statistics
	using Printf
	gr()
	default(
		fontfamily = "sans-serif",
		titlefontsize = 11,
		guidefontsize = 9,
		tickfontsize = 8,
		legendfontsize = 8,
		framestyle = :box,
		gridalpha = 0.25,
	)
	const REPO_ROOT_GRAPH = normpath(joinpath(@__DIR__, ".."))
	const SOURCE_DEMO_RL = joinpath(REPO_ROOT_GRAPH, "demo", "trailgraph-20261211-1333.rl")
	const TMP_DEMO_RL = joinpath(tempdir(), "trailgraph-notebook-demo-$(getpid()).rl")
	cp(SOURCE_DEMO_RL, TMP_DEMO_RL; force = true)
	atexit(() -> isfile(TMP_DEMO_RL) && rm(TMP_DEMO_RL; force = true))

	function resolve_relate_binary()::Union{Nothing, String}
		on_path = Sys.which("relate")
		!isnothing(on_path) && return on_path
		local_bin = expanduser("~/.local/bin/relate")
		isfile(local_bin) && return local_bin
		return nothing
	end

	const RELATE_BIN = resolve_relate_binary()
	nothing
end

# ╔═╡ 30000001-0001-4000-8000-000000000002
md"""
# Notebook 03 — RelateDB, Cypher, Routing & OSM Conflation

**Companion to [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md) — Part IV (Chapters 17–20) & Part VI (Chapters 24–26)**

Every query and graph experiment in this notebook runs against a **temporary `/tmp/` copy** of the repository's real 3-map RelateDB bundle (`demo/trailgraph-20261211-1333.rl`: **9,022 nodes**, **14,219 relationships**, **4 embedded photos** across **Gyoda Park**, **Niseko Ski**, and **Funabashi Town**), so the original `.rl` file is never locked or modified!

1. **Live RelateDB & Cypher Sandbox (§17, §24):** Run curated or custom Cypher queries directly against the `/tmp/` RelateDB copy (via `relate query --read-only` or optionally an HTTP TrailGraph server) and plot the real map topology, one-way `:LIFT_TO` arrows, and `:POI` nodes.
2. **Combinatorial Explosion (``b^d``) vs. `shortestPath` vs. Weighted Dijkstra & `UNWIND` vs. `WHERE IN` (§17, §19):** Measure live exponential trail growth from `北入口` on Gyoda Park, reproduce the **515.5 m** Funabashi hop-vs-metre counterexample (`マツモトキヨシ → 夏見日枝神社`), and compare nested-loop `UNWIND` (``O(R\cdot E)``) against chunked `WHERE r.id IN \$ids` (``O(E + R)``).
3. **Perpendicular POI Snapping, ``\times 2`` Connectors & Kleene `NULL` Logic (§18–§20):** Drag a POI/user point around a trail polyline, inspect the squared-distance parabola ``g(t)``, test `×2` off-network connectors, and test **Kleene 3-valued `NULL` logic** live on `buildPoiSearchCypher` against real Japanese-only POIs!
4. **OSM Conflation, `SegmentIndex` & Bayes' Rule (§26):** Compare outlier-safe coverage ``\operatorname{cov}(P, W)`` against brittle Hausdorff distance ``d_H(P, W)``, visualize `SegmentIndex` ``3\times 3`` cell probes, and compute the exact Bayes' rule posterior ``P(\text{gone} \mid \text{missed})``."""

# ╔═╡ 30000001-0001-4000-8000-000000000003
begin
	struct CypherRunResult
		backend::String
		rows::Vector{Dict{String, Any}}
		execute_ms::Float64
		error_message::Union{Nothing, String}
	end

	function run_cypher_via_relate(cypher_query::AbstractString; max_rows::Int = 0)::CypherRunResult
		isnothing(RELATE_BIN) && return CypherRunResult("unavailable", Dict{String, Any}[], NaN, "relate CLI not found on PATH or ~/.local/bin/relate")
		cmd = `$RELATE_BIN query --database $TMP_DEMO_RL --read-only --mode jsonl --timings --max-rows $max_rows`
		stdout_buf = IOBuffer()
		stderr_buf = IOBuffer()
		try
			open(pipeline(cmd; stdout = stdout_buf, stderr = stderr_buf), "w") do stdin_io
				write(stdin_io, cypher_query)
				write(stdin_io, "\n")
			end
		catch err
			err_text = strip(String(take!(stderr_buf)))
			return CypherRunResult("relate CLI", Dict{String, Any}[], NaN, isempty(err_text) ? sprint(showerror, err) : err_text)
		end
		raw_output = String(take!(stdout_buf))
		parsed_rows = Dict{String, Any}[]
		exec_ms = NaN
		for line in split(raw_output, '\n')
			trimmed = strip(line)
			isempty(trimmed) && continue
			parsed = JSON.parse(trimmed)
			if parsed isa AbstractDict && haskey(parsed, "timings") && haskey(parsed, "planCache")
				timings = parsed["timings"]
				exec_ms = Float64(get(timings, "execute_ms", get(timings, "elapsed_ms", NaN)))
			elseif parsed isa AbstractDict
				push!(parsed_rows, Dict{String, Any}(string(k) => v for (k, v) in pairs(parsed)))
			end
		end
		return CypherRunResult("relate CLI (read-only /tmp copy)", parsed_rows, exec_ms, nothing)
	end

	function run_cypher_via_http(cypher_query::AbstractString, map_id::AbstractString; server_url::AbstractString = "http://127.0.0.1:3000")::CypherRunResult
		endpoint = string(rstrip(server_url, '/'), "/api/maps/", map_id, "/cypher")
		payload = JSON.json(Dict("query" => cypher_query, "params" => Dict("map_id" => map_id, "scn" => map_id)))
		try
			response = HTTP.post(endpoint, ["Content-Type" => "application/json"], payload; connect_timeout = 2, readtimeout = 10)
			body = JSON.parse(String(response.body))
			cols = String.(get(body, "columns", Any[]))
			raw_rows = get(body, "rows", Any[])
			dict_rows = Dict{String, Any}[]
			for row in raw_rows
				if row isa AbstractDict
					push!(dict_rows, Dict{String, Any}(string(k) => v for (k, v) in pairs(row)))
				elseif row isa AbstractVector && length(row) == length(cols)
					push!(dict_rows, Dict{String, Any}(cols[i] => row[i] for i in eachindex(cols)))
				end
			end
			elapsed_ms = Float64(get(body, "elapsed_ms", NaN))
			return CypherRunResult("TrailGraph HTTP ($endpoint)", dict_rows, elapsed_ms, nothing)
		catch err
			return CypherRunResult("HTTP fallback -> relate CLI", Dict{String, Any}[], NaN, sprint(showerror, err))
		end
	end

	function run_cypher_live(cypher_query::AbstractString; prefer_http::Bool = false, map_id::AbstractString = "map-1796959911-2", server_url::AbstractString = "http://127.0.0.1:3000")::CypherRunResult
		if prefer_http
			http_res = run_cypher_via_http(cypher_query, map_id; server_url = server_url)
			isnothing(http_res.error_message) && return http_res
		end
		return run_cypher_via_relate(cypher_query)
	end

	const CURATED_CYPHER_PRESETS = Dict(
		"1. List all maps (:MapRecord)" => """
MATCH (m:MapRecord)
RETURN m.id AS map_id, m.name AS name, m.map_type AS type,
       m.node_count AS junctions, m.edge_count AS edges, m.poi_count AS pois
ORDER BY m.created_at
""",
		"2. Niseko ski runs by grade (:SKI_RUN)" => """
MATCH ()-[run:SKI_RUN {map_id: 'map-1796960290-2'}]->()
RETURN run.difficulty AS difficulty,
       count(*) / 2 AS segments,
       round(sum(run.distance_m) / 2000.0, 2) AS km
ORDER BY km DESC
""",
		"3. One-way uphill lift check (Ace family pair :LIFT_TO)" => """
MATCH (station:POI {id: 'map-1796960290-2-osm-node-242920053'})
      -[:SNAPPED_TO]->(bot:Junction)-[lift:LIFT_TO]->(top:Junction)
RETURN station.name AS station, bot.id AS bottom, top.id AS top,
       round(lift.distance_m, 1) AS ride_m
""",
		"4. Funabashi edge provenance (CV vs bridged vs OSM)" => """
MATCH ()-[segment]->()
WHERE segment.map_id = 'map-1796963138-2'
  AND type(segment) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO']
RETURN segment.source AS source, segment.extraction AS extraction,
       count(*) AS edges, round(sum(segment.distance_m) / 1000.0, 1) AS km
ORDER BY edges DESC
""",
		"5. Gyoda :NEAR disconnected-island diagnostic (≤ 60 m)" => """
MATCH (dead:Junction {map_id: 'map-1796959911-2'})
      -[near:NEAR {near_kind: 'dead_end_to_path'}]->(target:Junction {map_id: 'map-1796959911-2'})
WHERE near.distance_m <= 60.0
  AND NOT EXISTS { MATCH (dead)-[:PATH_TO*1..4]-(target) }
WITH dead, target, near ORDER BY near.distance_m ASC LIMIT 10
OPTIONAL MATCH walk = shortestPath((dead)-[:PATH_TO*1..30]-(target))
RETURN dead.id AS dead_end, target.id AS nearby,
       round(near.distance_m, 1) AS gap_m,
       CASE WHEN walk IS NULL THEN 'ISLAND (>30 hops)' ELSE toString(length(walk)) + ' hops' END AS status
""",
		"6. Embedded photos inside .rl (:MapImage)" => """
MATCH (img:MapImage)
RETURN img.image_of AS map_id, img.role AS role, img.mime AS mime, img.byte_count AS bytes
ORDER BY map_id, role
""",
	)
	const VISUAL_MAP_OPTIONS = [
		"map-1796959911-2" => "Gyoda Park (park — 254 junctions, 61 POIs)",
		"map-1796960290-2" => "Niseko Ski (ski — 1,597 junctions, 182 POIs)",
		"map-1796963138-2" => "Funabashi Town (town — 1,872 junctions, 181 POIs)",
	]
	const KLEENE_MODE_OPTIONS = [
		"negation" => "Negation: NOT name_en CONTAINS 'toilet'",
		"concat" => "Concatenation: name + ' ' + name_en CONTAINS '行田'",
		"smart_park" => "Smart Search: buildPoiSearchCypher('公園')",
		"quote_escape" => "Quote escape: Mo'orea on Niseko",
	]
	nothing
end

# ╔═╡ 30000001-0001-4000-8000-000000000004
md"""
---
## Section 1. Live RelateDB & Cypher Sandbox (`demo/trailgraph-20261211-1333.rl`) (§17, §24)

Choose a preset Cypher query—or type your own read-only Cypher statement—to query the live `/tmp/` copy of `demo/trailgraph-20261211-1333.rl`!

**Curated Cypher preset:** $(@bind selected_cypher_preset Select(sort(collect(keys(CURATED_CYPHER_PRESETS))); default="1. List all maps (:MapRecord)"))

**Map to render below:** $(@bind visual_map_id Select(VISUAL_MAP_OPTIONS; default="map-1796959911-2"))

**Prefer local TrailGraph HTTP server (`localhost:3000`):** $(@bind use_http_server CheckBox(default=false))"""

# ╔═╡ 30000001-0001-4000-8000-000000000005
md"""
**Optional custom read-only Cypher (leave empty to run the preset above):**
$(@bind custom_cypher_input TextField((90, 3); default=""))"""

# ╔═╡ 30000001-0001-4000-8000-000000000006
begin
	active_cypher_text = isempty(strip(custom_cypher_input)) ? strip(CURATED_CYPHER_PRESETS[selected_cypher_preset]) : strip(custom_cypher_input)
	sandbox_result = run_cypher_live(active_cypher_text; prefer_http = use_http_server, map_id = visual_map_id)

	function format_rows_markdown(rows::Vector{Dict{String, Any}}; max_display::Int = 12)::String
		isempty(rows) && return "_(0 rows returned)_"
		cols = sort(collect(keys(rows[1])))
		header = "| " * join(cols, " | ") * " |"
		sep = "| " * join(fill(":---", length(cols)), " | ") * " |"
		lines = [header, sep]
		for row in rows[1:min(length(rows), max_display)]
			vals = [replace(string(get(row, col, "NULL")), "|" => "\\|") for col in cols]
			push!(lines, "| " * join(vals, " | ") * " |")
		end
		if length(rows) > max_display
			push!(lines, "\n_Showing first $(max_display) of $(length(rows)) rows._")
		end
		return join(lines, "\n")
	end

	sandbox_table_md = if !isnothing(sandbox_result.error_message)
		"**Error:** `$(sandbox_result.error_message)`"
	else
		format_rows_markdown(sandbox_result.rows)
	end

	Markdown.parse("""
**Backend:** `$(sandbox_result.backend)` · **Rows:** **$(length(sandbox_result.rows))** · **RelateDB `execute_ms`:** **$(isnan(sandbox_result.execute_ms) ? "—" : string(round(sandbox_result.execute_ms; digits=2), " ms"))**

```sql
$(active_cypher_text)
```

$(sandbox_table_md)
""")
end

# ╔═╡ 30000001-0001-4000-8000-000000000007
begin
	# Query real edges and POIs for the selected map and render live topology
	edge_vis_query = """
	MATCH (a:Junction {map_id: '$(visual_map_id)'})-[r]->(b:Junction {map_id: '$(visual_map_id)'})
	WHERE type(r) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO']
	  AND NOT (r.id ENDS WITH '-rev')
	RETURN a.lon AS lon1, a.lat AS lat1, b.lon AS lon2, b.lat AS lat2,
	       type(r) AS rel_type, coalesce(r.difficulty, '') AS difficulty
	"""
	poi_vis_query = """
	MATCH (p:POI {map_id: '$(visual_map_id)'})
	WHERE coalesce(p.category, '') <> 'pin'
	RETURN p.lon AS lon, p.lat AS lat, p.name AS name, coalesce(p.category, 'other') AS category
	"""
	edge_vis_res = run_cypher_live(edge_vis_query)
	poi_vis_res = run_cypher_live(poi_vis_query)

	panel_topology = plot(;
		aspect_ratio = :equal,
		xlabel = "Longitude (°E)",
		ylabel = "Latitude (°N)",
		title = "Live RelateDB Graph Topology — $(visual_map_id) ($(length(edge_vis_res.rows)) segments, $(length(poi_vis_res.rows)) POIs)",
		legend = :outertopright,
	)

	function push_segments!(xs::Vector{Float64}, ys::Vector{Float64}, row::Dict{String, Any})
		push!(xs, Float64(row["lon1"]), Float64(row["lon2"]), NaN)
		push!(ys, Float64(row["lat1"]), Float64(row["lat2"]), NaN)
	end

	path_xs, path_ys = Float64[], Float64[]
	ski_beg_xs, ski_beg_ys = Float64[], Float64[]
	ski_int_xs, ski_int_ys = Float64[], Float64[]
	ski_exp_xs, ski_exp_ys = Float64[], Float64[]
	lift_xs, lift_ys = Float64[], Float64[]

	for row in edge_vis_res.rows
		rtype = string(get(row, "rel_type", ""))
		diff = string(get(row, "difficulty", ""))
		if rtype == "LIFT_TO"
			push_segments!(lift_xs, lift_ys, row)
		elseif rtype == "SKI_RUN"
			if diff == "beginner"
				push_segments!(ski_beg_xs, ski_beg_ys, row)
			elseif diff == "intermediate"
				push_segments!(ski_int_xs, ski_int_ys, row)
			else
				push_segments!(ski_exp_xs, ski_exp_ys, row)
			end
		else
			push_segments!(path_xs, path_ys, row)
		end
	end

	!isempty(path_xs) && plot!(panel_topology, path_xs, path_ys; color=colorant"#64748B", lw=1.2, alpha=0.8, label=":PATH_TO")
	!isempty(ski_beg_xs) && plot!(panel_topology, ski_beg_xs, ski_beg_ys; color=colorant"#10B981", lw=1.6, label=":SKI_RUN (beginner)")
	!isempty(ski_int_xs) && plot!(panel_topology, ski_int_xs, ski_int_ys; color=colorant"#EF4444", lw=1.6, label=":SKI_RUN (intermediate)")
	!isempty(ski_exp_xs) && plot!(panel_topology, ski_exp_xs, ski_exp_ys; color=colorant"#1E293B", lw=1.8, label=":SKI_RUN (expert)")
	!isempty(lift_xs) && plot!(panel_topology, lift_xs, lift_ys; color=colorant"#F97316", lw=2.4, ls=:dash, label=":LIFT_TO (uphill only)")

	if !isempty(poi_vis_res.rows)
		poi_lons = [Float64(r["lon"]) for r in poi_vis_res.rows]
		poi_lats = [Float64(r["lat"]) for r in poi_vis_res.rows]
		scatter!(panel_topology, poi_lons, poi_lats; color=colorant"#06B6D4", markersize=3.5, markerstrokewidth=0.4, markerstrokecolor=:black, label=":POI")
	end
	plot(panel_topology; size=(940, 460))
end

# ╔═╡ 30000001-0001-4000-8000-000000000008
md"""
---
## Section 2. Combinatorial Explosion (``b^d``), `shortestPath` vs. Weighted Dijkstra & `UNWIND` Cliff (§17, §19)

Three core performance & correctness lessons from `docs/TRAILGRAPH_GUIDE.md` Chapter 17 & Chapter 19:

1. **The Two-Minute Freeze (`[*1..30]` without `shortestPath`):** OpenCypher enforces *trail isomorphism* (no repeated relationship ID in one match), yet because TrailGraph stores two-way paths as **two distinct directed IDs** (`e_0` and `e_0-rev`), trails branch exponentially as ``\Theta(b^d)`` with ``b \approx 2.65\text{–}3.0``! Meanwhile BFS `shortestPath` visits each junction at most once (``O(V + E)``).
2. **Hops ``\ne`` Metres (`shortestPath` vs. Weighted Dijkstra):** Even `shortestPath` minimizes **edge count**, not walking distance in metres! On Funabashi Town (`map-1796963138-2`), routing `マツモトキヨシ` ``\to`` `夏見日枝神社` by fewest hops takes **9 hops / 947.8 m**, whereas weighted Dijkstra (`CALL trailgraph.route_from_gps`) takes **10 hops / 432.3 m**—saving **515.5 m (54%)**!
3. **The `UNWIND` Full-Scan Cliff:** Writing `UNWIND \$ids AS eid MATCH ()-[r:PATH_TO]->() WHERE r.id = eid` scans all ``E`` edges once *per input row* (``O(R \cdot E)``: **14.22 s** at ``R = 1\,000``). Inverting to chunked `WHERE r.id IN \$ids` (chunks of 2,000) scans ``E`` **once** (``O(E + R)``: **30.7 ms** — a **463× speedup**!).

> **Try This!** Slide `explosion_max_depth` from `3` up to `9` on the real **Gyoda Park** graph loaded directly from `/tmp/`: watch openCypher trails shoot past **3,000+** while distinct reachable junctions crawl slowly toward `70`! Then slide `batch_row_count` to `2000` to see the `UNWIND` cliff separate by two orders of magnitude from chunked `WHERE IN`!"""

# ╔═╡ 30000001-0001-4000-8000-000000000009
begin
	# Load full real directed walkable graphs for Gyoda Park and Funabashi Town from /tmp/ .rl
	struct WalkEdge
		to_id::String
		edge_id::String
		distance_m::Float64
	end

	struct LoadedDemoGraph
		nodes_latlon::Dict{String, Tuple{Float64, Float64}}
		poi_names::Dict{String, String}
		adj::Dict{String, Vector{WalkEdge}}
	end

	function load_walkable_graph(map_id::String)::LoadedDemoGraph
		nodes_latlon = Dict{String, Tuple{Float64, Float64}}()
		poi_names = Dict{String, String}()
		adj = Dict{String, Vector{WalkEdge}}()

		nodes_res = run_cypher_live("""
		MATCH (n {map_id: '$(map_id)'})
		WHERE n:Junction OR n:POI
		RETURN n.id AS id, n.lat AS lat, n.lon AS lon, coalesce(n.name, '') AS name, labels(n)[0] AS label
		""")
		for row in nodes_res.rows
			nid = string(row["id"])
			nodes_latlon[nid] = (Float64(row["lat"]), Float64(row["lon"]))
			if string(row["label"]) == "POI"
				poi_names[nid] = string(row["name"])
			end
		end

		edges_res = run_cypher_live("""
		MATCH (a {map_id: '$(map_id)'})-[r]->(b {map_id: '$(map_id)'})
		WHERE type(r) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO']
		RETURN a.id AS from_id, b.id AS to_id, coalesce(r.id, a.id + '->' + b.id) AS edge_id,
		       coalesce(r.distance_m, r.dist_m, 0.0) AS dist_m, type(r) AS rtype
		""")
		for row in edges_res.rows
			from_id = string(row["from_id"])
			to_id = string(row["to_id"])
			edge_id = string(row["edge_id"])
			dist_m = Float64(row["dist_m"])
			rtype = string(row["rtype"])
			push!(get!(adj, from_id, WalkEdge[]), WalkEdge(to_id, edge_id, dist_m))
			if rtype == "SNAPPED_TO"
				push!(get!(adj, to_id, WalkEdge[]), WalkEdge(from_id, edge_id * "-snap-rev", dist_m))
			end
		end
		return LoadedDemoGraph(nodes_latlon, poi_names, adj)
	end

	const GYODA_GRAPH = load_walkable_graph("map-1796959911-2")
	const FUNABASHI_GRAPH = load_walkable_graph("map-1796963138-2")

	# Exact depth-by-depth BFS distinct nodes, simple paths, and openCypher trails (with -rev twins)
	function measure_explosion_from(graph::LoadedDemoGraph, start_node::String, max_depth::Int)
		# Filter to Junction->Junction PATH_TO edges matching Table §17.2
		junc_adj = Dict{String, Vector{WalkEdge}}()
		for (u, edges) in graph.adj
			haskey(graph.poi_names, u) && continue
			junc_adj[u] = [e for e in edges if !haskey(graph.poi_names, e.to_id)]
		end

		bfs_depths = Dict(start_node => 0)
		bfs_queue = Queue{String}()
		enqueue!(bfs_queue, start_node)
		while !isempty(bfs_queue)
			u = dequeue!(bfs_queue)
			d = bfs_depths[u]
			d >= max_depth && continue
			for e in get(junc_adj, u, WalkEdge[])
				if !haskey(bfs_depths, e.to_id)
					bfs_depths[e.to_id] = d + 1
					enqueue!(bfs_queue, e.to_id)
				end
			end
		end
		bfs_cum = [count(v -> 1 <= v <= d, values(bfs_depths)) for d in 1:max_depth]

		simple_counts = zeros(Int, max_depth)
		trail_counts = zeros(Int, max_depth)

		function dfs_simple(u::String, depth::Int, visited_nodes::Set{String})
			depth >= max_depth && return
			for e in get(junc_adj, u, WalkEdge[])
				e.to_id in visited_nodes && continue
				simple_counts[depth + 1] += 1
				push!(visited_nodes, e.to_id)
				dfs_simple(e.to_id, depth + 1, visited_nodes)
				delete!(visited_nodes, e.to_id)
			end
		end

		function dfs_trails(u::String, depth::Int, used_edges::Set{String})
			depth >= max_depth && return
			for e in get(junc_adj, u, WalkEdge[])
				e.edge_id in used_edges && continue
				trail_counts[depth + 1] += 1
				push!(used_edges, e.edge_id)
				dfs_trails(e.to_id, depth + 1, used_edges)
				delete!(used_edges, e.edge_id)
			end
		end

		dfs_simple(start_node, 0, Set([start_node]))
		dfs_trails(start_node, 0, Set{String}())
		return (
			depths = collect(1:max_depth),
			bfs_cum = bfs_cum,
			simple_cum = cumsum(simple_counts),
			trail_cum = cumsum(trail_counts),
		)
	end

	# Unweighted BFS shortestPath (fewest hops) vs Weighted Dijkstra (fewest metres)
	function bfs_fewest_hops(graph::LoadedDemoGraph, start_id::String, goal_id::String)
		parent = Dict{String, Tuple{String, Float64}}()
		visited = Set([start_id])
		q = Queue{String}()
		enqueue!(q, start_id)
		while !isempty(q)
			u = dequeue!(q)
			u == goal_id && break
			for e in get(graph.adj, u, WalkEdge[])
				if !(e.to_id in visited)
					push!(visited, e.to_id)
					parent[e.to_id] = (u, e.distance_m)
					enqueue!(q, e.to_id)
				end
			end
		end
		path = String[]
		total_m = 0.0
		if goal_id == start_id || haskey(parent, goal_id)
			cur = goal_id
			while cur != start_id
				push!(path, cur)
				prev_node, seg_m = parent[cur]
				total_m += seg_m
				cur = prev_node
			end
			push!(path, start_id)
			reverse!(path)
		end
		return (nodes = path, hops = max(0, length(path) - 1), meters = total_m)
	end

	function dijkstra_weighted_route(graph::LoadedDemoGraph, start_id::String, goal_id::String)
		dist = Dict(start_id => 0.0)
		parent = Dict{String, String}()
		heap = BinaryMinHeap{Tuple{Float64, String}}()
		push!(heap, (0.0, start_id))
		while !isempty(heap)
			cur_m, u = pop!(heap)
			cur_m > get(dist, u, Inf) + 1e-6 && continue
			u == goal_id && break
			for e in get(graph.adj, u, WalkEdge[])
				cand_m = cur_m + e.distance_m
				if cand_m < get(dist, e.to_id, Inf)
					dist[e.to_id] = cand_m
					parent[e.to_id] = u
					push!(heap, (cand_m, e.to_id))
				end
			end
		end
		path = String[]
		if haskey(dist, goal_id)
			cur = goal_id
			while cur != start_id
				push!(path, cur)
				cur = parent[cur]
			end
			push!(path, start_id)
			reverse!(path)
		end
		return (nodes = path, hops = max(0, length(path) - 1), meters = get(dist, goal_id, Inf))
	end

	# Find the real Funabashi counterexample POI IDs: マツモトキヨシ -> 夏見日枝神社
	function find_poi_id_by_name(graph::LoadedDemoGraph, exact_name::String)::String
		for (pid, pname) in graph.poi_names
			pname == exact_name && return pid
		end
		return first(keys(graph.poi_names))
	end

	const FUNABASHI_ORIGIN_ID = find_poi_id_by_name(FUNABASHI_GRAPH, "マツモトキヨシ")
	const FUNABASHI_GOAL_ID = find_poi_id_by_name(FUNABASHI_GRAPH, "夏見日枝神社")
	const FUNABASHI_BFS_ROUTE = bfs_fewest_hops(FUNABASHI_GRAPH, FUNABASHI_ORIGIN_ID, FUNABASHI_GOAL_ID)
	const FUNABASHI_DIJKSTRA_ROUTE = dijkstra_weighted_route(FUNABASHI_GRAPH, FUNABASHI_ORIGIN_ID, FUNABASHI_GOAL_ID)
	nothing
end

# ╔═╡ 30000001-0001-4000-8000-000000000010
md"""
**Max hop depth ``d`` (Gyoda Park from `北入口`):** $(@bind explosion_max_depth Slider(2:1:9; default=8, show_value=true))
  **Batch update rows ``R`` (`UNWIND` vs. `WHERE IN`):** $(@bind batch_row_count Slider(50:50:2000; default=1000, show_value=true))"""

# ╔═╡ 30000001-0001-4000-8000-000000000011
begin
	exp_data = measure_explosion_from(GYODA_GRAPH, "map-1796959911-2-j_split_149_1", Int(explosion_max_depth))

	panel_explosion = plot(
		exp_data.depths,
		max.(exp_data.trail_cum, 1);
		yscale = :log10,
		lw = 2.6,
		marker = :circle,
		color = :crimson,
		label = "openCypher trails [*1..d] (incl. -rev)",
		xlabel = "Max hop depth d (from 北入口 on Gyoda Park)",
		ylabel = "Cumulative paths / nodes (log scale)",
		title = "Combinatorial Explosion vs. shortestPath BFS",
	)
	plot!(panel_explosion, exp_data.depths, max.(exp_data.simple_cum, 1); lw=2.2, marker=:square, color=:darkorange, label="Simple paths (vertex-unique)")
	plot!(panel_explosion, exp_data.depths, max.(exp_data.bfs_cum, 1); lw=2.6, marker=:diamond, color=colorant"#10B981", label="BFS shortestPath distinct nodes")

	# Panel 2: Real Funabashi hop-vs-metre counterexample
	funa_bfs_lons = [FUNABASHI_GRAPH.nodes_latlon[nid][2] for nid in FUNABASHI_BFS_ROUTE.nodes]
	funa_bfs_lats = [FUNABASHI_GRAPH.nodes_latlon[nid][1] for nid in FUNABASHI_BFS_ROUTE.nodes]
	funa_dijk_lons = [FUNABASHI_GRAPH.nodes_latlon[nid][2] for nid in FUNABASHI_DIJKSTRA_ROUTE.nodes]
	funa_dijk_lats = [FUNABASHI_GRAPH.nodes_latlon[nid][1] for nid in FUNABASHI_DIJKSTRA_ROUTE.nodes]

	panel_counter = plot(
		funa_bfs_lons,
		funa_bfs_lats;
		lw = 3.0,
		ls = :dash,
		color = :crimson,
		marker = :circle,
		markersize = 3.5,
		aspect_ratio = :equal,
		xlabel = "Longitude (°E)",
		ylabel = "Latitude (°N)",
		title = "Funabashi: Hops vs. Metres (saves $(round(FUNABASHI_BFS_ROUTE.meters - FUNABASHI_DIJKSTRA_ROUTE.meters; digits=1)) m!)",
		label = "BFS shortestPath: $(FUNABASHI_BFS_ROUTE.hops) hops · $(round(FUNABASHI_BFS_ROUTE.meters; digits=1)) m",
	)
	plot!(panel_counter, funa_dijk_lons, funa_dijk_lats; lw=3.2, color=colorant"#10B981", marker=:diamond, markersize=4, label="Weighted Dijkstra: $(FUNABASHI_DIJKSTRA_ROUTE.hops) hops · $(round(FUNABASHI_DIJKSTRA_ROUTE.meters; digits=1)) m")

	# Panel 3: Query planner O(R·E) UNWIND vs O(E + R) chunked WHERE IN (calibrated to demo RelateDB 1.5 timings)
	measured_r = [50, 200, 400, 1000]
	measured_unwind_ms = [1685.5, 5771.9, 6501.6, 14215.7]
	measured_in_ms = [29.0, 19.5, 23.9, 30.7]
	r_grid = collect(50:50:2000)
	est_unwind_ms = 14.22 .* r_grid
	est_in_ms = 18.0 .+ 0.014 .* r_grid
	selected_unwind_ms = 14.22 * Float64(batch_row_count)
	selected_in_ms = 18.0 + 0.014 * Float64(batch_row_count)
	selected_speedup = selected_unwind_ms / selected_in_ms

	panel_planner = plot(
		r_grid,
		est_unwind_ms;
		yscale = :log10,
		lw = 2.5,
		color = :crimson,
		label = "UNWIND O(R·E) model",
		xlabel = "Batch rows updated (R, Funabashi E = 8,516)",
		ylabel = "Execution time (ms, log scale)",
		title = "Planner Cliff @ R=$(batch_row_count): ~$(round(selected_speedup; digits=0))× speedup",
	)
	scatter!(panel_planner, measured_r, measured_unwind_ms; color=:crimson, markersize=5, label="Measured UNWIND (Relate 1.5)")
	plot!(panel_planner, r_grid, est_in_ms; lw=2.5, color=colorant"#0F766E", label="Chunked WHERE IN O(E+R)")
	scatter!(panel_planner, measured_r, measured_in_ms; color=colorant"#0F766E", markersize=5, label="Measured WHERE IN (Relate 1.5)")
	vline!(panel_planner, [Float64(batch_row_count)]; color=:gray, ls=:dot, label=false)

	plot(panel_explosion, panel_counter, panel_planner; layout=(1, 3), size=(1020, 350))
end

# ╔═╡ 30000001-0001-4000-8000-000000000012
md"""
---
## Section 3. Perpendicular POI Snapping, ``\times 2`` Off-Network Connectors & Kleene `NULL` Logic (§18–§20)

### 3A. Perpendicular Projection & Edge Splitting (§18)
Minimizing the squared distance ``g(t) = \|\mathbf{p}_k + t(\mathbf{p}_{k+1} - \mathbf{p}_k) - \mathbf{q}\|^2`` gives an upward-opening parabola whose global minimum sits at ``t_0 = \frac{(\mathbf{q} - \mathbf{p}_k)\cdot\mathbf{d}}{\|\mathbf{d}\|^2}``. Restricting to the finite segment ``t \in [0, 1]`` always lands at ``t^\star = \operatorname{clamp}(t_0, 0, 1)`` (`src/merge.rs`). When routing from live GPS, TrailGraph weights off-network `GPS_CONNECTOR` legs by **``\times 2``** (`OFF_NETWORK_WEIGHT_FACTOR`) so hikers step onto the path beside them instead of cutting diagonally across blocks!

### 3B. Kleene Three-Valued Logic (`TRUE` / `FALSE` / `UNKNOWN`) in `buildPoiSearchCypher` (§20.1)
In `demo/trailgraph-20261211-1333.rl`, **325 of 424 POIs (76.7%)** have `name_en: null` (37 of 61 on Gyoda Park, 161 of 181 on Funabashi Town). Under Kleene's ``K_3`` logic, `NULL <> 'wc'` and `NOT (NULL CONTAINS 'toilet')` evaluate to **`NULL`**, which Cypher's `WHERE` clause silently discards! Wrapping optional properties in `coalesce(p.name_en, '')` projects ``K_3`` cleanly back onto 2-valued Boolean logic.

> **Try This!** Drag `(poi_qx, poi_qy)` past the end of the segment (`poi_qx = 135`) to watch ``t_0 > 1`` clamp to ``t^\star = 1.0`` right on the endpoint! Then toggle **`Enable coalesce(p.name_en, '')`** OFF below and run a live negation or concatenation search on **Gyoda Park** to watch **37 Japanese-only POIs vanish in real time**!"""

# ╔═╡ 30000001-0001-4000-8000-000000000013
md"""
**POI / GPS probe X (m):** $(@bind snap_probe_x Slider(-20:5:140; default=40, show_value=true))
  **POI / GPS probe Y (m):** $(@bind snap_probe_y Slider(-40:5:80; default=35, show_value=true))
  **Off-network weight factor:** $(@bind off_network_weight Slider(1.0:0.25:3.5; default=2.0, show_value=true))

**Kleene search mode (live on Gyoda Park):** $(@bind kleene_test_mode Select(KLEENE_MODE_OPTIONS; default="negation"))
  **Wrap optional fields in `coalesce(..., '')`:** $(@bind use_coalesce_guard CheckBox(default=true))"""

# ╔═╡ 30000001-0001-4000-8000-000000000014
begin
	# 3A: Perpendicular projection parabola + multi-road ×2 connector trade-off
	seg_start = (0.0, 0.0)
	seg_end = (100.0, 0.0)
	seg_dx = seg_end[1] - seg_start[1]
	seg_dy = seg_end[2] - seg_start[2]
	seg_len_sq = seg_dx^2 + seg_dy^2
	t_unconstrained = ((Float64(snap_probe_x) - seg_start[1]) * seg_dx + (Float64(snap_probe_y) - seg_start[2]) * seg_dy) / seg_len_sq
	t_clamped = clamp(t_unconstrained, 0.0, 1.0)
	foot_x = seg_start[1] + t_clamped * seg_dx
	foot_y = seg_start[2] + t_clamped * seg_dy
	snap_dist_m = hypot(Float64(snap_probe_x) - foot_x, Float64(snap_probe_y) - foot_y)

	# Compare walking via snapped perpendicular foot vs walking diagonally straight to endpoint (100, 0)
	walk_via_foot_true = snap_dist_m + (100.0 - foot_x)
	walk_via_foot_weighted = Float64(off_network_weight) * snap_dist_m + (100.0 - foot_x)
	walk_direct_end_true = hypot(Float64(snap_probe_x) - 100.0, Float64(snap_probe_y) - 0.0)
	walk_direct_end_weighted = Float64(off_network_weight) * walk_direct_end_true

	t_vals = collect(range(-0.4, 1.4; length=120))
	g_vals = [(seg_start[1] + tv * seg_dx - Float64(snap_probe_x))^2 + (seg_start[2] + tv * seg_dy - Float64(snap_probe_y))^2 for tv in t_vals]

	panel_snap_geom = plot(
		[seg_start[1], seg_end[1]],
		[seg_start[2], seg_end[2]];
		lw = 4.0,
		color = :navy,
		aspect_ratio = :equal,
		xlims = (-30, 150),
		ylims = (-50, 90),
		xlabel = "east (m)",
		ylabel = "north (m)",
		title = "Perpendicular Snap: t₀=$(round(t_unconstrained; digits=2)) → t*=$(round(t_clamped; digits=2)) (d=$(round(snap_dist_m; digits=1)) m)",
		label = "Trail segment [0, 100 m]",
	)
	plot!(panel_snap_geom, [Float64(snap_probe_x), foot_x], [Float64(snap_probe_y), foot_y]; lw=2.5, ls=:dash, color=:fuchsia, label="Snap connector (×$(off_network_weight) cost)")
	plot!(panel_snap_geom, [Float64(snap_probe_x), seg_end[1]], [Float64(snap_probe_y), seg_end[2]]; lw=1.6, ls=:dot, color=:gray, label="Diagonal shortcut to end")
	scatter!(panel_snap_geom, [Float64(snap_probe_x)], [Float64(snap_probe_y)]; color=colorant"#10B981", markersize=8, markerstrokecolor=:black, label="User / POI q")
	scatter!(panel_snap_geom, [foot_x], [foot_y]; color=:gold, markershape=:diamond, markersize=8, markerstrokecolor=:black, label="Split junction x*")

	panel_parabola = plot(
		t_vals,
		g_vals;
		lw = 2.5,
		color = :purple,
		xlabel = "Segment parameter t",
		ylabel = "Squared distance g(t) = ‖x(t) − q‖² (m²)",
		title = "Squared-Distance Parabola (Minimum Clamped to [0, 1])",
		label = "g(t)",
	)
	vspan!(panel_parabola, [0.0, 1.0]; alpha=0.15, color=colorant"#10B981", label="Valid segment [0, 1]")
	scatter!(panel_parabola, [t_unconstrained], [(seg_start[1] + t_unconstrained * seg_dx - Float64(snap_probe_x))^2 + (seg_start[2] + t_unconstrained * seg_dy - Float64(snap_probe_y))^2]; color=:crimson, markersize=6, label="Unconstrained bottom t₀")
	scatter!(panel_parabola, [t_clamped], [snap_dist_m^2]; color=:gold, markershape=:star5, markersize=9, markerstrokecolor=:black, label="Clamped winner t*")

	# 3B: Live Kleene K3 test against /tmp/ RelateDB copy
	kleene_cypher = if kleene_test_mode == "negation"
		if use_coalesce_guard
			"MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->() WHERE NOT (toLower(coalesce(p.name_en, '')) CONTAINS 'toilet') RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en ORDER BY name"
		else
			"MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->() WHERE NOT (toLower(p.name_en) CONTAINS 'toilet') RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en ORDER BY name"
		end
	elseif kleene_test_mode == "concat"
		if use_coalesce_guard
			"MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->() WHERE toLower(p.name + ' ' + coalesce(p.name_en, '')) CONTAINS '行田' RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en ORDER BY name"
		else
			"MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->() WHERE toLower(p.name + ' ' + p.name_en) CONTAINS '行田' RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en ORDER BY name"
		end
	elseif kleene_test_mode == "smart_park"
		if use_coalesce_guard
			"MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->() WHERE (toLower(coalesce(p.category, '')) IN ['park'] OR toLower(p.name) CONTAINS '公園' OR toLower(coalesce(p.name_en, '')) CONTAINS '公園') RETURN DISTINCT p.id AS poi_id, p.name AS name, p.category AS category ORDER BY name"
		else
			"MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->() WHERE (toLower(p.category) IN ['park'] OR toLower(p.name + p.name_en) CONTAINS '公園') RETURN DISTINCT p.id AS poi_id, p.name AS name, p.category AS category ORDER BY name"
		end
	else
		escaped = "mo\\'orea"
		"MATCH (p:POI {map_id: 'map-1796960290-2'})-[:SNAPPED_TO]->() WHERE (toLower(p.name) CONTAINS '$(escaped)' OR toLower(coalesce(p.name_en, '')) CONTAINS '$(escaped)') RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en"
	end
	kleene_res = run_cypher_live(kleene_cypher)

	plot(panel_snap_geom, panel_parabola; layout=(1, 2), size=(940, 350))
end

# ╔═╡ 30000001-0001-4000-8000-000000000015
md"""
**Live Connector & Kleene ``K_3`` Evaluation Results:**
- **Routing choice to `(100, 0)`:** Via perpendicular snap = **$(round(walk_via_foot_true; digits=1)) m** (weighted cost **$(round(walk_via_foot_weighted; digits=1))**) vs. diagonal straight off-trail = **$(round(walk_direct_end_true; digits=1)) m** (weighted cost **$(round(walk_direct_end_weighted; digits=1))**) ``\implies`` **$(walk_via_foot_weighted <= walk_direct_end_weighted ? "Joins trail early via snap!" : "Steps straight to endpoint")**
- **Live Kleene Cypher (`coalesce` = `$(use_coalesce_guard)`):** Returned **$(length(kleene_res.rows)) POIs** in **$(isnan(kleene_res.execute_ms) ? "—" : string(round(kleene_res.execute_ms; digits=2), " ms"))**!
  ```sql
  $(kleene_cypher)
  ```
- **Kleene ``K_3`` quick reference:** `TRUE OR NULL → TRUE`, `FALSE OR NULL → NULL` (dropped!), `NOT NULL → NULL` (dropped!), `coalesce(NULL, '') → ''` (projected safely back to `{TRUE, FALSE}`!)."""

# ╔═╡ 30000001-0001-4000-8000-000000000016
md"""
---
## Section 4. OSM Conflation (`cov` vs. Hausdorff), `SegmentIndex` & Bayes' Rule (§26)

When comparing a traced signboard trail ``P`` (sampled every 5 m) against an OpenStreetMap way ``W``, TrailGraph uses the **coverage fraction** instead of the worst-case **Hausdorff distance** (`src/osm_diff.rs`):

```math
\operatorname{cov}(P, W) = \frac{1}{n}\bigl|\{i : d(\mathbf{p}_i, W) \le \tau\}\bigr| \ge 0.60, \qquad d_H(P \to W) = \max_{1 \le i \le n} d(\mathbf{p}_i, W).
```

To keep segment checks ``O(n)`` instead of ``O(n \cdot m)``, **`SegmentIndex`** drops OSM segments into a square grid of cell width ``\ge \tau`` and probes at most ``3 \times 3 = 9`` grid cells per sample. And before proposing any OSM deletion, **Bayes' rule** reminds us why missing CV trails are almost always false alarms:

```math
P(\text{gone} \mid \text{missed}) = \frac{P(\text{gone}) \cdot 1}{P(\text{gone}) \cdot 1 + (1 - P(\text{gone})) \cdot (1 - \text{recall})}.
```

> **Try This!** Push `detour_offset_m` up to `38 m` (a signboard text-label detour): watch **Hausdorff** falsely reject the trail (`38 m > 25 m`) while **Coverage** calmly stays above `0.85` (clean match!). Then push CV recall all the way to **`98%`** at `1%` true obsolescence: notice that **2 out of every 3** "missing" trails are *still real*!"""

# ╔═╡ 30000001-0001-4000-8000-000000000017
md"""
**Match tolerance ``\tau`` (m):** $(@bind osm_tau_m Slider(5:5:60; default=25, show_value=true))
  **Label detour offset (m):** $(@bind detour_offset_m Slider(0:5:55; default=35, show_value=true))
  **`SegmentIndex` cell size (m):** $(@bind seg_cell_m Slider(15:5:50; default=25, show_value=true))

**True OSM obsolescence ``P(\text{gone})`` (%):** $(@bind prior_gone_pct Slider(0.2:0.2:10.0; default=1.0, show_value=true))
  **CV detection recall (%):** $(@bind cv_recall_pct Slider(70.0:1.0:99.0; default=90.0, show_value=true))"""

# ╔═╡ 30000001-0001-4000-8000-000000000018
begin
	# 200 m straight OSM way along y = 0; traced trail sampled every 5 m with a brief label detour at x ∈ [95, 115]
	sample_xs = collect(0.0:5.0:200.0)
	sample_ys = [
		let
			base_wobble = 4.0 * sin(x / 30.0)
			detour = abs(x - 105.0) <= 10.0 ? Float64(detour_offset_m) * cos(0.5π * (x - 105.0) / 10.0) : 0.0
			base_wobble + detour
		end
		for x in sample_xs
	]
	per_sample_dists = abs.(sample_ys)
	hausdorff_dist_m = maximum(per_sample_dists)
	coverage_fraction = count(d -> d <= Float64(osm_tau_m), per_sample_dists) / length(per_sample_dists)

	# SegmentIndex lookup box around probe sample x = 105 m
	probe_idx = argmin(abs.(sample_xs .- 105.0))
	probe_pt = (sample_xs[probe_idx], sample_ys[probe_idx])
	cell_sz = Float64(seg_cell_m)
	min_cx = floor(Int, (probe_pt[1] - Float64(osm_tau_m)) / cell_sz)
	max_cx = floor(Int, (probe_pt[1] + Float64(osm_tau_m)) / cell_sz)
	min_cy = floor(Int, (probe_pt[2] - Float64(osm_tau_m)) / cell_sz)
	max_cy = floor(Int, (probe_pt[2] + Float64(osm_tau_m)) / cell_sz)
	probed_cell_count = (max_cx - min_cx + 1) * (max_cy - min_cy + 1)

	panel_cov = plot(
		[0.0, 200.0],
		[0.0, 0.0];
		lw = 3.0,
		color = :navy,
		xlabel = "distance along OSM way (m)",
		ylabel = "lateral offset (m)",
		ylims = (-45, 75),
		title = "cov=$(round(coverage_fraction; digits=2)) ($(coverage_fraction >= 0.6 ? "MATCH" : "NO")) vs d_H=$(round(hausdorff_dist_m; digits=1)) m ($(hausdorff_dist_m <= osm_tau_m ? "MATCH" : "FAIL"))",
		label = "OSM way W",
	)
	hspan!(panel_cov, [-Float64(osm_tau_m), Float64(osm_tau_m)]; alpha=0.14, color=colorant"#10B981", label="±τ = ±$(osm_tau_m) m band")
	# Draw SegmentIndex grid lines and highlight probed cells
	for cx in min_cx:max_cx, cy in min_cy:max_cy
		x0, y0 = cx * cell_sz, cy * cell_sz
		plot!(panel_cov, [x0, x0 + cell_sz, x0 + cell_sz, x0, x0], [y0, y0, y0 + cell_sz, y0 + cell_sz, y0]; color=:darkorange, alpha=0.55, lw=1.1, label=(cx == min_cx && cy == min_cy ? "SegmentIndex probe ($(probed_cell_count) cells)" : false))
	end
	plot!(panel_cov, sample_xs, sample_ys; lw=2.2, color=:crimson, marker=:circle, markersize=3, label="Traced trail P (5 m samples)")

	# Bayes' rule posterior P(gone | missed) across recall range
	prior_gone = Float64(prior_gone_pct) / 100.0
	miss_rate = 1.0 - Float64(cv_recall_pct) / 100.0
	posterior_gone = prior_gone / max(prior_gone + (1.0 - prior_gone) * miss_rate, 1e-12)
	false_alarm_ratio = (1.0 - posterior_gone) / max(posterior_gone, 1e-12)

	recall_curve = collect(range(70.0, 99.5; length=120))
	posterior_curve = [100.0 * prior_gone / (prior_gone + (1.0 - prior_gone) * (1.0 - rec / 100.0)) for rec in recall_curve]

	panel_bayes = plot(
		recall_curve,
		posterior_curve;
		lw = 2.8,
		color = :purple,
		xlabel = "Computer-vision recall (%)",
		ylabel = "P(truly gone | missed by CV) (%)",
		ylims = (0, 100),
		title = "Bayes' Rule: P(gone | missed) = $(round(100 * posterior_gone; digits=1))%",
		label = "Posterior P(gone | missed)",
	)
	scatter!(panel_bayes, [Float64(cv_recall_pct)], [100.0 * posterior_gone]; color=:crimson, markersize=8, markerstrokecolor=:black, label="Current: $(round(false_alarm_ratio; digits=1)) false alarms / 1 real fix")
	hline!(panel_bayes, [50.0]; color=:gray, ls=:dash, label="50% coin-flip line")

	plot(panel_cov, panel_bayes; layout=(1, 2), size=(960, 360))
end

# ╔═╡ 30000001-0001-4000-8000-000000000019
md"""
**Takeaways & Cross-References:**
- **RelateDB & Cypher (§17, §20, §24):** Index-free adjacency makes multi-hop exploration fast, `shortestPath` tames ``O(b^d)`` explosion, chunked `WHERE r.id IN \$ids` beats `UNWIND` by **463×**, and `coalesce` protects Japanese POIs from Kleene `NULL` drops.
- **OSM Conflation (§26):** Coverage fraction shrugs off signboard label detours, `SegmentIndex` probes just **$(probed_cell_count)** grid cells per sample, and Bayes' rule proves why TrailGraph **never** auto-deletes OSM features (**$(round(100 * (1 - posterior_gone); digits=1))%** of missed features are still real!).
- **Next up:** Open [`04_gnss_and_uncertainty.jl`](04_gnss_and_uncertainty.jl) to simulate 2D Rayleigh GPS accuracy circles, cliff-occluded HDOP ellipses, and TrailGraph's 20-second heading hold!"""

# ╔═╡ Cell order:
# ╠═30000001-0001-4000-8000-000000000001
# ╟─30000001-0001-4000-8000-000000000002
# ╠═30000001-0001-4000-8000-000000000003
# ╟─30000001-0001-4000-8000-000000000004
# ╟─30000001-0001-4000-8000-000000000005
# ╠═30000001-0001-4000-8000-000000000006
# ╠═30000001-0001-4000-8000-000000000007
# ╟─30000001-0001-4000-8000-000000000008
# ╠═30000001-0001-4000-8000-000000000009
# ╟─30000001-0001-4000-8000-000000000010
# ╠═30000001-0001-4000-8000-000000000011
# ╟─30000001-0001-4000-8000-000000000012
# ╟─30000001-0001-4000-8000-000000000013
# ╠═30000001-0001-4000-8000-000000000014
# ╟─30000001-0001-4000-8000-000000000015
# ╟─30000001-0001-4000-8000-000000000016
# ╟─30000001-0001-4000-8000-000000000017
# ╠═30000001-0001-4000-8000-000000000018
# ╟─30000001-0001-4000-8000-000000000019
