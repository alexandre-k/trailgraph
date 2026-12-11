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

# ╔═╡ 40000001-0001-4000-8000-000000000001
begin
	using Pkg
	Pkg.activate(@__DIR__)
	using PlutoUI
	using Plots
	using Colors
	using LinearAlgebra
	using Statistics
	using Random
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
	# Exact constants from web/js/gps-signal.js & web/js/gps-heading.js
	const RAYLEIGH_CEP_FACTOR = sqrt(2.0 * log(2.0))         # 1.1774100... (50%)
	const RAYLEIGH_ANDROID_68_FACTOR = sqrt(-2.0 * log(0.32)) # 1.5095921... (68%)
	const RAYLEIGH_W3C_95_FACTOR = sqrt(-2.0 * log(0.05))     # 2.4477468... (95%)
	const GPS_STRONG_MAX_METERS = 10.0
	const GPS_MODERATE_MAX_METERS = 30.0
	const DEFAULT_HEADING_MIN_SPEED_MPS = 0.5
	const DEFAULT_HEADING_HOLD_SECONDS = 20.0
	nothing
end

# ╔═╡ 40000001-0001-4000-8000-000000000002
md"""
# Notebook 04 — GNSS Uncertainty, Rayleigh Circles, HDOP & Heading Hold

**Companion to [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md) — Part V (Chapter 21)**

When your phone reports `±6 m`, what does that circle *actually* mean—and why does Android's `±6 m` mean something different from a desktop browser's `±6 m`? Why does a cliff wall turn your GPS circle into a smeared oval? And why does TrailGraph's green arrow stay steady for 20 seconds when you stop at a trail fork, then revert to a plain dot?

1. **2D Dartboard & Rayleigh Distribution Simulator (§21.1):** Simulate ``(e, n) \sim \mathcal{N}(0, \sigma^2)`` fixes and verify why a ``1\sigma`` circle catches only **39.35%** of fixes—while **CEP** (50%), **Android `getAccuracy()`** (68%, ``1.5096\sigma``), and **W3C Geolocation** (95%, ``2.4477\sigma``) sit at completely different radii!
2. **HDOP Satellite Geometry & Cliff Occlusion (§21.2–§21.3):** Block part of the sky with a virtual mountain cliff, solve the exact GNSS design matrix ``(G^\top G)^{-1}``, and watch open-sky circles stretch into high-HDOP ellipses!
3. **Walking Trajectory, Speed Gate & 20-Second Heading Hold (§21.4):** Run TrailGraph's exact `web/js/gps-heading.js` state machine (`0.5 m/s` speed threshold + `20 s` `HEADING_HOLD_MILLISECONDS`) across a simulated walk–stop–turn hike!"""

# ╔═╡ 40000001-0001-4000-8000-000000000003
md"""
---
## Section 1. The 2D Dartboard & Rayleigh Distribution Simulator (§21.1)

Model horizontal GNSS error as two independent 1D Gaussian variables ``e, n \sim \mathcal{N}(0, \sigma^2)``. Switching to polar coordinates (``de\,dn = r\,dr\,d\theta``) gives Lord Rayleigh's 1880 radial distribution:

```math
f_R(r) = \frac{r}{\sigma^2} e^{-r^2 / (2\sigma^2)}, \qquad P(r \le \rho) = 1 - e^{-\rho^2 / (2\sigma^2)}, \qquad \rho_p = \sigma\sqrt{-2\ln(1 - p)}.
```

That single formula exposes the classic 2D trap:
- **``1\sigma`` circle:** ``1 - e^{-1/2} = \mathbf{39.35\%}`` (NOT 68%!)
- **CEP (50%):** ``1.1774\,\sigma``
- **Android `Location.getAccuracy()` (68%):** ``1.5096\,\sigma``
- **W3C Geolocation API (95%):** ``2.4477\,\sigma`` (**1.6214× wider** than Android's circle!)

> **Try This!** Set per-axis noise `sigma_axis_m = 4.0 m`: Android reports **`±6.0 m`** (`Strong`, 3 green bars in `classifyGpsSignal`), while W3C's 95% circle for the *exact same receiver* is **`±9.8 m`**! Crank `sigma_axis_m` past `6.7 m` and watch Android's circle cross `10.0 m` (`Strong → Moderate`)!"""

# ╔═╡ 40000001-0001-4000-8000-000000000004
begin
	function classify_gps_signal(android_accuracy_m::Float64)
		if android_accuracy_m <= GPS_STRONG_MAX_METERS
			return (level = "Strong", bars = 3, color = colorant"#10B981")
		elseif android_accuracy_m <= GPS_MODERATE_MAX_METERS
			return (level = "Moderate", bars = 2, color = colorant"#FBBF24")
		else
			return (level = "Weak", bars = 1, color = colorant"#FB7185")
		end
	end

	function circle_xy(radius::Float64; center_x::Float64 = 0.0, center_y::Float64 = 0.0, n_pts::Int = 160)
		angles = range(0.0, 2π; length = n_pts)
		return (center_x .+ radius .* cos.(angles), center_y .+ radius .* sin.(angles))
	end
	nothing
end

# ╔═╡ 40000001-0001-4000-8000-000000000005
md"""
**Per-axis noise ``\sigma`` (m):** $(@bind sigma_axis_m Slider(1.0:0.5:25.0; default=5.0, show_value=true))
  **Simulated fixes ``N``:** $(@bind sample_count Slider(200:200:4000; default=1500, show_value=true))
  **Random seed:** $(@bind gnss_seed Slider(1:1:50; default=21, show_value=true))"""

# ╔═╡ 40000001-0001-4000-8000-000000000006
begin
	dart_rng = MersenneTwister(Int(gnss_seed))
	sigma_val = Float64(sigma_axis_m)
	east_errs = randn(dart_rng, Int(sample_count)) .* sigma_val
	north_errs = randn(dart_rng, Int(sample_count)) .* sigma_val
	radial_errs = hypot.(east_errs, north_errs)

	r_1sigma = sigma_val
	r_cep = RAYLEIGH_CEP_FACTOR * sigma_val
	r_android = RAYLEIGH_ANDROID_68_FACTOR * sigma_val
	r_w3c = RAYLEIGH_W3C_95_FACTOR * sigma_val

	emp_1sigma_pct = 100.0 * count(r -> r <= r_1sigma, radial_errs) / length(radial_errs)
	emp_cep_pct = 100.0 * count(r -> r <= r_cep, radial_errs) / length(radial_errs)
	emp_android_pct = 100.0 * count(r -> r <= r_android, radial_errs) / length(radial_errs)
	emp_w3c_pct = 100.0 * count(r -> r <= r_w3c, radial_errs) / length(radial_errs)
	signal_badge = classify_gps_signal(r_android)

	bound_m = 3.4 * sigma_val
	panel_darts = scatter(
		east_errs,
		north_errs;
		alpha = 0.28,
		markersize = 2.4,
		markerstrokewidth = 0,
		color = colorant"#3B82F6",
		aspect_ratio = :equal,
		xlims = (-bound_m, bound_m),
		ylims = (-bound_m, bound_m),
		xlabel = "East error e (m)",
		ylabel = "North error n (m)",
		title = "2D GNSS Dartboard (N=$(sample_count), σ=$(sigma_val) m)",
		label = "Simulated fixes",
	)
	for (rad, col, ls, lbl) in (
		(r_1sigma, :gray, :dot, "1σ ($(round(r_1sigma; digits=1)) m): $(round(emp_1sigma_pct; digits=1))% [theory 39.4%]"),
		(r_cep, :darkorange, :dashdot, "CEP ($(round(r_cep; digits=1)) m): $(round(emp_cep_pct; digits=1))% [theory 50.0%]"),
		(r_android, colorant"#10B981", :solid, "Android 68% ($(round(r_android; digits=1)) m): $(round(emp_android_pct; digits=1))%"),
		(r_w3c, :crimson, :dash, "W3C 95% ($(round(r_w3c; digits=1)) m): $(round(emp_w3c_pct; digits=1))%"),
	)
		cx, cy = circle_xy(rad)
		plot!(panel_darts, cx, cy; lw=2.3, color=col, ls=ls, label=lbl)
	end
	scatter!(panel_darts, [0.0], [0.0]; color=:black, markershape=:cross, markersize=7, label=false)

	r_axis = collect(range(0.0, 3.8 * sigma_val; length=200))
	rayleigh_pdf = (r_axis ./ sigma_val^2) .* exp.(-0.5 .* (r_axis ./ sigma_val).^2)
	rayleigh_cdf = 1.0 .- exp.(-0.5 .* (r_axis ./ sigma_val).^2)
	sorted_r = sort(radial_errs)
	emp_cdf_y = collect(1:length(sorted_r)) ./ length(sorted_r)

	panel_pdf = histogram(
		radial_errs;
		bins = 32,
		normalize = :pdf,
		alpha = 0.35,
		color = :steelblue,
		linecolor = :white,
		label = "Empirical radial error r",
		xlabel = "Radial error r = √(e² + n²) (m)",
		ylabel = "Probability density",
		title = "Rayleigh PDF (mode peaks at r = σ = $(sigma_val) m!)",
	)
	plot!(panel_pdf, r_axis, rayleigh_pdf; lw=2.6, color=:navy, label="Exact Rayleigh PDF")
	vline!(panel_pdf, [r_1sigma, r_android, r_w3c]; color=[:gray, colorant"#10B981", :crimson], ls=[:dot, :solid, :dash], lw=1.8, label=false)

	panel_cdf = plot(
		r_axis,
		100.0 .* rayleigh_cdf;
		lw = 2.6,
		color = :navy,
		label = "Exact CDF 1 − exp(−r² / 2σ²)",
		xlabel = "Circle radius ρ (m)",
		ylabel = "Fixes contained (%)",
		title = "Cumulative Containment (Android $(round(r_android; digits=1)) m → $(signal_badge.level))",
	)
	plot!(panel_cdf, sorted_r, 100.0 .* emp_cdf_y; lw=1.8, ls=:dash, color=:darkorange, label="Empirical CDF")
	hline!(panel_cdf, [39.35, 50.0, 68.0, 95.0]; color=:silver, ls=:dot, label=false)

	plot(panel_darts, plot(panel_pdf, panel_cdf; layout=(2, 1)); layout=(1, 2), size=(980, 500))
end

# ╔═╡ 40000001-0001-4000-8000-000000000007
md"""
**Live `classifyGpsSignal` Readout (`web/js/gps-signal.js`):**
- Android reported radius (`68%`): **±$(round(r_android; digits=2)) m** ``\implies`` Signal Level: **$(signal_badge.level)** (**$(signal_badge.bars) / 3 bars**)
- Equivalent W3C Geolocation radius (`95%`): **±$(round(r_w3c; digits=2)) m** (**1.6214×** Android's number!)
- Empirical check (``N`` = $(sample_count)): ``1\sigma`` = **$(round(emp_1sigma_pct; digits=1))%**, CEP = **$(round(emp_cep_pct; digits=1))%**, Android = **$(round(emp_android_pct; digits=1))%**, W3C = **$(round(emp_w3c_pct; digits=1))%**.
"""

# ╔═╡ 40000001-0001-4000-8000-000000000008
md"""
---
## Section 2. HDOP Satellite Geometry & Mountain Cliff Occlusion (§21.2–§21.3)

Each visible satellite at azimuth ``\alpha_i`` and elevation ``\theta_i`` provides one row of the linearized GNSS **geometry matrix** ``G`` (east, north, up unit line-of-sight vector + clock bias column):

```math
G_i = \bigl[\cos\theta_i\sin\alpha_i,\;\; \cos\theta_i\cos\alpha_i,\;\; \sin\theta_i,\;\; 1\bigr].
```

Assuming independent pseudorange noise ``\sigma_{\text{range}}`` (UERE), the receiver's 4D covariance matrix is ``\Sigma = \sigma_{\text{range}}^2 (G^\top G)^{-1}``, and **Horizontal Dilution of Precision** is:

```math
\mathrm{HDOP} = \sqrt{Q_{EE} + Q_{NN}}, \qquad Q = (G^\top G)^{-1}.
```

Under open sky, satellites ring the horizon and ``(Q_{EE}, Q_{NN})`` form a tight, round bullseye. Put a steep **mountain cliff** on one side of the sky, and the remaining satellites bunch together: their noisy range bands intersect at shallow angles, stretching your GPS circle into a wide, lopsided **anisotropic error ellipse** perpendicular to the cliff!

> **Try This!** Slide `cliff_arc_width_deg` from `0°` (open mountain summit) up to **`200°`** (steep gorge / urban canyon): watch satellites vanish behind the shaded cliff wedge, **HDOP** jump from ~`0.9` past **`3.0+`**, and the green bullseye smear sideways into a long crimson oval!"""

# ╔═╡ 40000001-0001-4000-8000-000000000009
begin
	struct SatPosition
		constellation::String
		azimuth_deg::Float64
		elevation_deg::Float64
		cn0_dbhz::Float64
	end

	# Realistic multi-constellation sky snapshot (14 satellites across GPS, Galileo, GLONASS, QZSS)
	const BASE_CONSTELLATION = [
		SatPosition("GPS",     18.0,  26.0, 41.0),
		SatPosition("GPS",     72.0,  58.0, 45.0),
		SatPosition("GPS",    148.0,  34.0, 40.0),
		SatPosition("GPS",    215.0,  46.0, 43.0),
		SatPosition("GPS",    298.0,  28.0, 39.0),
		SatPosition("Galileo", 45.0,  31.0, 42.0),
		SatPosition("Galileo",122.0,  64.0, 46.0),
		SatPosition("Galileo",248.0,  24.0, 38.0),
		SatPosition("Galileo",332.0,  52.0, 44.0),
		SatPosition("GLONASS", 96.0,  22.0, 37.0),
		SatPosition("GLONASS",184.0,  55.0, 43.0),
		SatPosition("GLONASS",272.0,  42.0, 41.0),
		SatPosition("QZSS",   170.0,  78.0, 48.0), # High-elevation zenith satellite over Japan!
		SatPosition("QZSS",   352.0,  68.0, 46.0),
	]

	function angular_distance_deg(a::Float64, b::Float64)::Float64
		diff = abs(mod(a - b + 180.0, 360.0) - 180.0)
		return diff
	end

	function compute_dop_and_covariance(sats::Vector{SatPosition})
		length(sats) < 4 && return (valid = false, hdop = Inf, vdop = Inf, pdop = Inf, cov_en = fill(NaN, 2, 2))
		design_g = zeros(Float64, length(sats), 4)
		for (idx, sat) in enumerate(sats)
			cos_el = cosd(sat.elevation_deg)
			design_g[idx, 1] = cos_el * sind(sat.azimuth_deg) # East
			design_g[idx, 2] = cos_el * cosd(sat.azimuth_deg) # North
			design_g[idx, 3] = sind(sat.elevation_deg)        # Up
			design_g[idx, 4] = 1.0                            # Receiver clock
		end
		gram = design_g' * design_g
		cond(gram) > 1e8 && return (valid = false, hdop = Inf, vdop = Inf, pdop = Inf, cov_en = fill(NaN, 2, 2))
		q_mat = inv(gram)
		hdop = sqrt(max(0.0, q_mat[1, 1] + q_mat[2, 2]))
		vdop = sqrt(max(0.0, q_mat[3, 3]))
		pdop = sqrt(max(0.0, q_mat[1, 1] + q_mat[2, 2] + q_mat[3, 3]))
		return (valid = true, hdop = hdop, vdop = vdop, pdop = pdop, cov_en = q_mat[1:2, 1:2])
	end

	function covariance_ellipse_xy(cov_2x2::Matrix{Float64}, scale_factor::Float64; n_pts::Int = 160)
		eig = eigen(Symmetric(cov_2x2))
		radii = sqrt.(max.(eig.values, 0.0)) .* scale_factor
		angles = range(0.0, 2π; length = n_pts)
		unit_circle = vcat(cos.(angles)', sin.(angles)')
		transformed = eig.vectors * (Diagonal(radii) * unit_circle)
		return (vec(transformed[1, :]), vec(transformed[2, :]))
	end
	nothing
end

# ╔═╡ 40000001-0001-4000-8000-000000000010
md"""
**Cliff center azimuth (° from N):** $(@bind cliff_azimuth_deg Slider(0:15:345; default=90, show_value=true))
  **Cliff sky blockage width (°):** $(@bind cliff_arc_width_deg Slider(0:15:225; default=165, show_value=true))

**Cliff wall elevation mask (°):** $(@bind cliff_elev_deg Slider(15:5:75; default=55, show_value=true))
  **Pseudorange noise ``\sigma_{\text{range}}`` (m):** $(@bind uere_sigma_m Slider(1.5:0.5:8.0; default=3.5, show_value=true))"""

# ╔═╡ 40000001-0001-4000-8000-000000000011
begin
	visible_sats = SatPosition[]
	blocked_sats = SatPosition[]
	half_arc = 0.5 * Float64(cliff_arc_width_deg)
	for sat in BASE_CONSTELLATION
		in_cliff_az = half_arc > 0.0 && angular_distance_deg(sat.azimuth_deg, Float64(cliff_azimuth_deg)) <= half_arc
		if in_cliff_az && sat.elevation_deg <= Float64(cliff_elev_deg)
			push!(blocked_sats, sat)
		else
			push!(visible_sats, sat)
		end
	end

	open_sky_dop = compute_dop_and_covariance(BASE_CONSTELLATION)
	cliff_dop = compute_dop_and_covariance(visible_sats)

	# Plot 1: Stereographic Skyplot (radius = 90 - elevation, angle = azimuth clockwise from North)
	panel_sky = plot(;
		aspect_ratio = :equal,
		xlims = (-100, 100),
		ylims = (-100, 100),
		axis = false,
		title = "Skyplot: $(length(visible_sats))/$(length(BASE_CONSTELLATION)) Sats Used (Cliff $(cliff_arc_width_deg)°)",
	)
	for elev_ring in (0.0, 30.0, 60.0)
		rx, ry = circle_xy(90.0 - elev_ring)
		plot!(panel_sky, rx, ry; color=:silver, lw=1.0, ls=:dot, label=false)
	end
	annotate!(panel_sky, 0, 96, text("N", 9, :bold, :crimson))
	annotate!(panel_sky, 96, 0, text("E", 9, :bold, :gray))
	annotate!(panel_sky, 0, -96, text("S", 9, :bold, :gray))
	annotate!(panel_sky, -96, 0, text("W", 9, :bold, :gray))

	# Draw shaded cliff blockage wedge
	if half_arc > 0.0
		wedge_az = range(Float64(cliff_azimuth_deg) - half_arc, Float64(cliff_azimuth_deg) + half_arc; length=40)
		r_outer = 90.0
		r_inner = 90.0 - Float64(cliff_elev_deg)
		wx = vcat(r_outer .* sind.(wedge_az), reverse(r_inner .* sind.(wedge_az)))
		wy = vcat(r_outer .* cosd.(wedge_az), reverse(r_inner .* cosd.(wedge_az)))
		plot!(panel_sky, Shape(wx, wy); color=:crimson, alpha=0.22, linecolor=:crimson, lw=1.2, label="Cliff occlusion")
	end

	sat_xy(sat) = ((90.0 - sat.elevation_deg) * sind(sat.azimuth_deg), (90.0 - sat.elevation_deg) * cosd(sat.azimuth_deg))
	if !isempty(visible_sats)
		vis_pts = [sat_xy(s) for s in visible_sats]
		scatter!(panel_sky, [p[1] for p in vis_pts], [p[2] for p in vis_pts]; color=colorant"#10B981", markersize=7, markerstrokecolor=:black, label="Used in fix ($(length(visible_sats)))")
	end
	if !isempty(blocked_sats)
		blk_pts = [sat_xy(s) for s in blocked_sats]
		scatter!(panel_sky, [p[1] for p in blk_pts], [p[2] for p in blk_pts]; color=:crimson, markershape=:xcross, markersize=7, lw=2, label="Blocked by cliff ($(length(blocked_sats)))")
	end

	# Plot 2: Resulting 95% Horizontal Error Ellipse (Open Sky vs Cliff Occlusion)
	chi95_scale = Float64(uere_sigma_m) * RAYLEIGH_W3C_95_FACTOR
	open_ex, open_ey = covariance_ellipse_xy(open_sky_dop.cov_en, chi95_scale)
	panel_hdop = plot(
		open_ex,
		open_ey;
		lw = 2.4,
		ls = :dash,
		color = colorant"#10B981",
		aspect_ratio = :equal,
		xlabel = "East error (m)",
		ylabel = "North error (m)",
		title = cliff_dop.valid ? "95% Error Ellipse: HDOP $(round(open_sky_dop.hdop; digits=2)) → $(round(cliff_dop.hdop; digits=2))" : "INSUFFICIENT SATELLITES (< 4) — NO 3D FIX!",
		label = "Open sky (HDOP $(round(open_sky_dop.hdop; digits=2)))",
	)
	if cliff_dop.valid
		cliff_ex, cliff_ey = covariance_ellipse_xy(cliff_dop.cov_en, chi95_scale)
		plot!(panel_hdop, cliff_ex, cliff_ey; lw=2.8, color=:crimson, fill=(0, 0.12, :crimson), label="With cliff (HDOP $(round(cliff_dop.hdop; digits=2)), VDOP $(round(cliff_dop.vdop; digits=2)))")
	end
	scatter!(panel_hdop, [0.0], [0.0]; color=:black, markershape=:cross, markersize=7, label="True position")

	plot(panel_sky, panel_hdop; layout=(1, 2), size=(940, 420))
end

# ╔═╡ 40000001-0001-4000-8000-000000000012
md"""
---
## Section 3. Walking Trajectory, Speed Gate & 20-Second Heading Hold (§21.4)

A GNSS chip derives **course over ground** (`GeolocationCoordinates.heading`) from satellite Doppler shift—not a magnetic compass! Below walking pace (`0.5 m/s`), random position wobble swamps your step and spins the heading like a roulette wheel.

TrailGraph's pure state machine (`web/js/gps-heading.js`) solves this cleanly:
1. **Speed gate:** accept a fix's heading only when `speed >= HEADING_MIN_SPEED_METERS_PER_SECOND` (`0.5 m/s`).
2. **Heading hold:** when you pause at a trail fork, hold the last trustworthy arrow for **`HEADING_HOLD_MILLISECONDS = 20,000 ms` (20 s)**, then honestly revert to a plain round dot!
3. **Screen rotation:** turn the arrow by ``\text{rotation} = (\text{heading} + \text{northOnScreen}) \bmod 360^\circ``.

> **Try This!** Slide `crossing_pause_s` from `10 s` (arrow stays calmly locked through the whole pause!) up to `30 s` (watch the arrow hold for exactly `20 s`, then cleanly switch back to a plain dot until you start walking again!). Also lower `speed_gate_mps` down to `0.1 m/s` to see why unfiltered low-speed wobble ruins the arrow!"""

# ╔═╡ 40000001-0001-4000-8000-000000000013
begin
	wrap_degrees(deg::Float64)::Float64 = mod(mod(deg, 360.0) + 360.0, 360.0)

	# Exact port of web/js/gps-heading.js
	function simulate_heading_state_machine(
		times_s::Vector{Float64},
		speeds_mps::Vector{Float64},
		raw_headings_deg::Vector{Float64};
		min_speed_mps::Float64 = DEFAULT_HEADING_MIN_SPEED_MPS,
		hold_seconds::Float64 = DEFAULT_HEADING_HOLD_SECONDS,
		north_on_screen_deg::Float64 = 0.0,
	)
		held_heading = NaN
		last_good_time = -Inf
		filtered_heading = fill(NaN, length(times_s))
		screen_rotation = fill(NaN, length(times_s))
		state_codes = Vector{String}(undef, length(times_s)) # "moving", "held", "dot"

		for idx in eachindex(times_s)
			t = times_s[idx]
			spd = speeds_mps[idx]
			hdg = raw_headings_deg[idx]
			if isfinite(hdg) && spd >= min_speed_mps
				held_heading = wrap_degrees(hdg)
				last_good_time = t
				filtered_heading[idx] = held_heading
				screen_rotation[idx] = wrap_degrees(held_heading + north_on_screen_deg)
				state_codes[idx] = "moving"
			elseif isfinite(held_heading) && (t - last_good_time) <= hold_seconds
				filtered_heading[idx] = held_heading
				screen_rotation[idx] = wrap_degrees(held_heading + north_on_screen_deg)
				state_codes[idx] = "held"
			else
				held_heading = NaN
				filtered_heading[idx] = NaN
				screen_rotation[idx] = NaN
				state_codes[idx] = "dot"
			end
		end
		return (filtered_heading = filtered_heading, screen_rotation = screen_rotation, state_codes = state_codes)
	end
	nothing
end

# ╔═╡ 40000001-0001-4000-8000-000000000014
md"""
**Pause duration at trail crossing (s):** $(@bind crossing_pause_s Slider(5:5:35; default=28, show_value=true))
  **Speed threshold (m/s):** $(@bind speed_gate_mps Slider(0.1:0.1:1.5; default=0.5, show_value=true))

**Heading hold window (s):** $(@bind heading_hold_s Slider(0:2:30; default=20, show_value=true))
  **Map bearing / North on screen (°):** $(@bind map_bearing_deg Slider(0:15:345; default=30, show_value=true))"""

# ╔═╡ 40000001-0001-4000-8000-000000000015
begin
	# Simulate a 75-second hike (1 Hz GPS):
	# Phase 1 (0..22s): Walk East (~90°) at 1.4 m/s
	# Phase 2 (23..22+pause): Pause at trail fork (true speed ~0.05 m/s, noisy wobble!)
	# Phase 3 (after pause..75s): Turn North-Northeast (~25°) at 1.3 m/s
	walk_rng = MersenneTwister(42)
	total_seconds = 75
	times_s = Float64.(collect(0:total_seconds))
	pause_start = 22.0
	pause_end = pause_start + Float64(crossing_pause_s)

	true_east = zeros(Float64, length(times_s))
	true_north = zeros(Float64, length(times_s))
	measured_speeds = zeros(Float64, length(times_s))
	raw_doppler_headings = zeros(Float64, length(times_s))

	for idx in 2:length(times_s)
		t = times_s[idx]
		if t <= pause_start
			vel_e, vel_n = 1.4, 0.0
			true_hdg = 90.0
			measured_speeds[idx] = max(0.0, 1.4 + 0.12 * randn(walk_rng))
			raw_doppler_headings[idx] = wrap_degrees(true_hdg + 5.0 * randn(walk_rng))
		elseif t <= pause_end
			vel_e, vel_n = 0.0, 0.0
			measured_speeds[idx] = abs(0.18 * randn(walk_rng))
			# Below walking speed, Doppler heading swings wildly!
			raw_doppler_headings[idx] = 360.0 * rand(walk_rng)
		else
			vel_e = 1.3 * sind(25.0)
			vel_n = 1.3 * cosd(25.0)
			true_hdg = 25.0
			measured_speeds[idx] = max(0.0, 1.3 + 0.12 * randn(walk_rng))
			raw_doppler_headings[idx] = wrap_degrees(true_hdg + 5.0 * randn(walk_rng))
		end
		true_east[idx] = true_east[idx - 1] + vel_e
		true_north[idx] = true_north[idx - 1] + vel_n
	end
	measured_speeds[1] = 1.4
	raw_doppler_headings[1] = 90.0

	hdg_sim = simulate_heading_state_machine(
		times_s,
		measured_speeds,
		raw_doppler_headings;
		min_speed_mps = Float64(speed_gate_mps),
		hold_seconds = Float64(heading_hold_s),
		north_on_screen_deg = Float64(map_bearing_deg),
	)

	n_moving = count(==("moving"), hdg_sim.state_codes)
	n_held = count(==("held"), hdg_sim.state_codes)
	n_dot = count(==("dot"), hdg_sim.state_codes)

	panel_speed = plot(
		times_s,
		measured_speeds;
		lw = 2.2,
		color = :steelblue,
		xlabel = "Time (s)",
		ylabel = "GNSS speed (m/s)",
		title = "Speed Gate (≥ $(speed_gate_mps) m/s) during $(crossing_pause_s) s Fork Pause",
		label = "Measured speed",
	)
	hline!(panel_speed, [Float64(speed_gate_mps)]; color=:crimson, ls=:dash, lw=1.8, label="Speed gate ($(speed_gate_mps) m/s)")
	vspan!(panel_speed, [pause_start, min(pause_end, Float64(total_seconds))]; alpha=0.12, color=:orange, label="Stopped at fork")

	panel_heading = scatter(
		times_s,
		raw_doppler_headings;
		color = :silver,
		markersize = 3.5,
		alpha = 0.85,
		xlabel = "Time (s)",
		ylabel = "Heading (° clockwise from N)",
		ylims = (-10, 370),
		title = "Raw Noisy Heading vs. TrailGraph Arrow (moving: $(n_moving)s · held: $(n_held)s · dot: $(n_dot)s)",
		label = "Raw chip heading (roulette when stopped!)",
	)
	plot!(panel_heading, times_s, hdg_sim.filtered_heading; lw=3.0, color=colorant"#10B981", label="TrailGraph ground heading")
	plot!(panel_heading, times_s, hdg_sim.screen_rotation; lw=2.0, ls=:dash, color=:purple, label="Screen arrow (+$(map_bearing_deg)° map bearing)")
	dot_times = [times_s[i] for i in eachindex(times_s) if hdg_sim.state_codes[i] == "dot"]
	if !isempty(dot_times)
		scatter!(panel_heading, dot_times, zeros(Float64, length(dot_times)); color=:crimson, markershape=:circle, markersize=4.5, label="Reverted to plain dot")
	end

	plot(panel_speed, panel_heading; layout=(2, 1), size=(940, 520))
end

# ╔═╡ 40000001-0001-4000-8000-000000000016
md"""
**Takeaways & Cross-References:**
- **Rayleigh 2D Circles (§21.1):** Never confuse 1D ``\sigma`` (68%) with a 2D GPS circle (``1\sigma`` holds only **39.35%**!). Android's `getAccuracy()` reports **``1.5096\sigma`` (68%)**, while W3C asks for **``2.4477\sigma`` (95%)**.
- **HDOP & Cliffs (§21.2–§21.3):** Satellite occlusion stretches circular uncertainty into an anisotropic ellipse; high-elevation QZSS satellites over Japan help anchor vertical geometry, while explicit dashed `GPS_CONNECTOR` lines keep fix jumps honest on screen.
- **Heading Hold (§21.4):** Filtering at `0.5 m/s` and holding the last course for `20 s` eliminates roulette-wheel compass spin at trail crossings.
- Return to [`notebooks/README.md`](README.md) or [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md) to explore the full four-notebook curriculum!"""

# ╔═╡ Cell order:
# ╠═40000001-0001-4000-8000-000000000001
# ╟─40000001-0001-4000-8000-000000000002
# ╟─40000001-0001-4000-8000-000000000003
# ╠═40000001-0001-4000-8000-000000000004
# ╟─40000001-0001-4000-8000-000000000005
# ╠═40000001-0001-4000-8000-000000000006
# ╟─40000001-0001-4000-8000-000000000007
# ╟─40000001-0001-4000-8000-000000000008
# ╠═40000001-0001-4000-8000-000000000009
# ╟─40000001-0001-4000-8000-000000000010
# ╠═40000001-0001-4000-8000-000000000011
# ╟─40000001-0001-4000-8000-000000000012
# ╠═40000001-0001-4000-8000-000000000013
# ╟─40000001-0001-4000-8000-000000000014
# ╠═40000001-0001-4000-8000-000000000015
# ╟─40000001-0001-4000-8000-000000000016
