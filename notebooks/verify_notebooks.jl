#!/usr/bin/env julia
"""
Headless verification harness for the TrailGraph Julia notebook suite (`notebooks/01_*.jl` – `04_*.jl`).

Usage:
    GKSwstype=100 julia --project=notebooks notebooks/verify_notebooks.jl

Verifies:
1. Every notebook parses cleanly as a Pluto.jl notebook with zero reactive cycles or duplicate definitions.
2. Every notebook executes cleanly top-to-bottom with default `@bind` widget values and renders its plots without error.
3. Domain-specific numerical invariants match `docs/TRAILGRAPH_GUIDE.md` and live `demo/trailgraph-20261211-1333.rl` queries.
4. The original `demo/trailgraph-20261211-1333.rl` file is never modified (verified by SHA-256).
"""

using Pkg
Pkg.activate(@__DIR__)

ENV["GKSwstype"] = get(ENV, "GKSwstype", "100")

using Test
using SHA
using Pluto
using PlutoUI
using Plots

const NOTEBOOK_DIR = @__DIR__
const REPO_ROOT = normpath(joinpath(NOTEBOOK_DIR, ".."))
const DEMO_RL_PATH = joinpath(REPO_ROOT, "demo", "trailgraph-20261211-1333.rl")

const NOTEBOOK_FILES = [
	"01_geometry_and_rectification.jl",
	"02_computer_vision_pipeline.jl",
	"03_graphs_cypher_and_routing.jl",
	"04_gnss_and_uncertainty.jl",
]

function sha256_file(path::String)::String
	return open(path, "r") do io
		bytes2hex(sha256(io))
	end
end

function verify_pluto_structure(notebook_path::String)
	notebook = Pluto.load_notebook_nobackup(notebook_path)
	@test !isempty(notebook.cells)
	# Verify Pluto's own dependency graph detects zero multiple-definition or cycle errors
	new_topology = Pluto.updated_topology(notebook.topology, notebook, notebook.cells)
	order = Pluto.topological_order(new_topology)
	@test isempty(order.errable)
	if !isempty(order.errable)
		for (cell, err) in order.errable
			@error "Pluto reactivity error in $(basename(notebook_path))" cell_id=cell.cell_id err=err
		end
	end
	return length(notebook.cells)
end

function run_notebook_isolated(notebook_path::String, mod_name::Symbol)::Module
	mod = Module(mod_name)
	Base.include(mod, notebook_path)
	return mod
end

function getval(mod::Module, sym::Symbol)
	return Base.invokelatest(getfield, mod, sym)
end

function main()
	demo_hash_before = sha256_file(DEMO_RL_PATH)
	println("SHA-256 before: ", demo_hash_before)

	loaded_modules = Dict{String, Module}()

	@testset "TrailGraph Julia Notebooks Suite" begin
		for (idx, filename) in enumerate(NOTEBOOK_FILES)
			full_path = joinpath(NOTEBOOK_DIR, filename)
			@testset "$filename" begin
				@test isfile(full_path)
				cell_count = verify_pluto_structure(full_path)
				println("  [Pluto DAG OK] $filename ($cell_count cells)")
				t0 = time()
				mod = run_notebook_isolated(full_path, Symbol("VerifyNotebook_$idx"))
				elapsed = round(time() - t0; digits = 2)
				println("  [Executed OK]  $filename ($(elapsed) s)")
				loaded_modules[filename] = mod
			end
		end

		@testset "Notebook 01 Numerical Invariants" begin
			mod1 = loaded_modules["01_geometry_and_rectification.jl"]
			@test isapprox(getval(mod1, :active_sim_model).longitude_scale, 0.811915; atol = 1e-4)
			@test getval(mod1, :toga_homog).raw_condition / getval(mod1, :toga_homog).norm_condition > 100.0
			@test getval(mod1, :tps_rms_all) < 1e-3
			@test getval(mod1, :newton_result).converged
			@test getval(mod1, :newton_result).errors_px[end] < 0.01
		end

		@testset "Notebook 02 Numerical Invariants" begin
			mod2 = loaded_modules["02_computer_vision_pipeline.jl"]
			@test getval(mod2, :white_road_count) > 100
			@test getval(mod2, :chamfer_max_err_pct) <= 5.8
			@test length(getval(mod2, :simplified_curve)) < length(getval(mod2, :dense_trail_curve))
			@test length(getval(mod2, :accepted_bridges)) == 1
			@test getval(mod2, :accepted_bridges)[1].name == "Label gap (main road)"
		end

		@testset "Notebook 03 Live RelateDB & Routing Invariants" begin
			mod3 = loaded_modules["03_graphs_cypher_and_routing.jl"]
			@test isnothing(getval(mod3, :sandbox_result).error_message)
			@test length(getval(mod3, :sandbox_result).rows) == 3
			@test length(getval(mod3, :edge_vis_res).rows) == 326
			# Also verify every single curated Cypher preset executes with zero errors and >= 1 row
			run_live = getval(mod3, :run_cypher_live)
			for (preset_name, preset_sql) in getval(mod3, :CURATED_CYPHER_PRESETS)
				preset_res = Base.invokelatest(run_live, strip(preset_sql))
				@test isnothing(preset_res.error_message)
				@test !isempty(preset_res.rows)
			end
			@test getval(mod3, :FUNABASHI_BFS_ROUTE).hops == 9
			@test getval(mod3, :FUNABASHI_DIJKSTRA_ROUTE).hops == 10
			@test getval(mod3, :FUNABASHI_BFS_ROUTE).meters - getval(mod3, :FUNABASHI_DIJKSTRA_ROUTE).meters > 500.0
			@test length(getval(mod3, :kleene_res).rows) == 61
			@test getval(mod3, :coverage_fraction) >= 0.60
			@test getval(mod3, :hausdorff_dist_m) > getval(mod3, :osm_tau_m)
			@test isapprox(getval(mod3, :posterior_gone), 0.0917; atol = 0.005)
		end

		@testset "Notebook 04 GNSS & Rayleigh Invariants" begin
			mod4 = loaded_modules["04_gnss_and_uncertainty.jl"]
			@test isapprox(getval(mod4, :r_android), 1.5096 * 5.0; atol = 0.02)
			@test isapprox(getval(mod4, :r_w3c), 2.4477 * 5.0; atol = 0.02)
			@test getval(mod4, :signal_badge).level == "Strong"
			@test getval(mod4, :cliff_dop).valid
			@test getval(mod4, :cliff_dop).hdop > getval(mod4, :open_sky_dop).hdop
			@test getval(mod4, :n_held) > 0
			@test getval(mod4, :n_dot) > 0
		end

		@testset "Original Demo .rl Unmodified" begin
			demo_hash_after = sha256_file(DEMO_RL_PATH)
			println("SHA-256 after:  ", demo_hash_after)
			@test demo_hash_after == demo_hash_before
		end
	end

	println("ALL 4 TRAILGRAPH JULIA NOTEBOOKS VERIFIED SUCCESSFULLY!")
end

main()
