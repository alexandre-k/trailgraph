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

# ╔═╡ 10000001-0001-4000-8000-000000000001
begin
	using Pkg
	Pkg.activate(@__DIR__)
	using PlutoUI
	using Plots
	using FileIO
	using ImageIO
	using ImageCore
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
	const REPO_ROOT = normpath(joinpath(@__DIR__, ".."))
	const METERS_PER_DEGREE = 111_320.0
	const EARTH_MEAN_RADIUS_M = 6_371_000.0
	const WGS84_SEMI_MAJOR_M = 6_378_137.0
	const WGS84_FLATTENING = 1.0 / 298.257223563
	const WGS84_ECCENTRICITY_SQ = WGS84_FLATTENING * (2.0 - WGS84_FLATTENING)
	const HORIZON_WEIGHT_FRACTION = 0.20
	const NEWTON_TOLERANCE_PX = 0.01
	const NEWTON_MAX_ITERATIONS = 40
	nothing
end

# ╔═╡ 10000001-0001-4000-8000-000000000002
md"""
# Notebook 01 — Geometry & Rectification: From Pixels to the Planet

**Companion to [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md) — Part II (Chapters 4–9)**

Photograph a wooden trail signboard, drop two or more GPS pins, and suddenly every pixel knows its latitude and longitude. This notebook lets you push, twist, and stress-test every geometric engine inside TrailGraph:

1. **Complex Similarity & Pin Lever Conditioning (§4–§6):** Slide Pin 1 and Pin 2 closer together, inject tap noise ``\sigma_{\text{px}}``, and watch the lever multiplier ``M(t) = \sqrt{|1 - t|^2 + |t|^2}`` blow up outside the pin segment—verifying the closed-form error ellipse against live Monte Carlo trials.
2. **The 4-Rung Transform Ladder & 2D Newton Inversion (§7):** Compare **Similarity (2 pins)**, **Affine (3 pins)**, **Hartley-normalized DLT Homography (4+ pins)**, and **Homography + Thin-Plate Spline (``U(r) = r^2\ln r``)** on the real **Togakushi ski panorama** (`maps/togakushi_ski.png`, 13 chair-lift station pins), complete with live 2D Newton inversion steps, Jacobian determinant ``\det J_f(p)`` fold-over maps, and horizon guards.
3. **WGS84 Ellipsoid & Pinch-Twist Gestures (§8–§9):** Measure flat ``\gamma = \cos\bar\phi`` vs. ellipsoidal ``\cos\bar\phi\cdot(N/M)`` error across map scales, compare spherical Haversine against full WGS84 Vincenty geodesics, and spin a signboard with two fingertips via ``q = (f'_2 - f'_1)/(f_2 - f_1)``."""

# ╔═╡ 10000001-0001-4000-8000-000000000003
md"""
---
## Section 1. Complex Similarity (``w = c z + b``) & Pin Lever Conditioning (§4–§6)

In TrailGraph's two-pin similarity fit (`pixel_to_gps` in `src/graph/types_and_helpers.rs` and `createPixelToGpsTransform` in `web/js/coord-math.js`), every pixel ``(x, y)`` (with ``y`` pointing **down**) flips into the complex plane ``z = x - i y`` (imaginary axis **up**), and every WGS84 GPS pair ``(\phi, \lambda)`` enters the locally conformal tangent plane:

```math
w = \gamma \lambda + i \phi, \qquad \gamma = \max\!\left(10^{-4},\; \cos\bar\phi\right), \qquad \bar\phi = \frac{\phi_1 + \phi_2}{2}.
```

Two pins ``(z_1, w_1)`` and ``(z_2, w_2)`` fix the entire map in **one complex division**:

```math
c = \frac{w_2 - w_1}{z_2 - z_1}, \qquad b = w_1 - c z_1, \qquad w(z) = c z + b.
```

Any query pixel ``z`` can be written in pin-relative complex coordinates ``t = \frac{z - z_1}{z_2 - z_1}``, so ``w(z) = (1 - t)w_1 + t w_2``. When each pin tap carries independent isotropic noise ``\sigma``, the resulting ground error scales by the **lever multiplier**:

```math
M(t) = \sqrt{|1 - t|^2 + |t|^2} \quad \text{(minimum } \tfrac{1}{\sqrt{2}} \approx 0.707 \text{ at the midpoint } t = \tfrac{1}{2}\text{!)}.
```

> **Try This!** Drag Pin 1 and Pin 2 close together (say `pin1_x = 420`, `pin2_x = 560`) and crank tap jitter up to `6 px`. Watch the Monte Carlo error cloud at the far corners explode past 15 metres while the midpoint between the pins stays tight—just like a seesaw with a short fulcrum!"""

# ╔═╡ 10000001-0001-4000-8000-000000000004
begin
	struct ComplexSimilarityModel
		scale_rotate::ComplexF64
		translation::ComplexF64
		longitude_scale::Float64
	end

	function fit_complex_similarity(
		pin1_pixel::Tuple{Float64, Float64},
		pin1_gps::Tuple{Float64, Float64},
		pin2_pixel::Tuple{Float64, Float64},
		pin2_gps::Tuple{Float64, Float64};
		custom_gamma::Union{Nothing, Float64} = nothing,
	)::ComplexSimilarityModel
		mean_latitude_deg = 0.5 * (pin1_gps[1] + pin2_gps[1])
		longitude_scale = isnothing(custom_gamma) ? max(cosd(mean_latitude_deg), 1e-4) : max(custom_gamma, 1e-4)
		complex_pixel_1 = ComplexF64(pin1_pixel[1], -pin1_pixel[2])
		complex_pixel_2 = ComplexF64(pin2_pixel[1], -pin2_pixel[2])
		pixel_delta = complex_pixel_2 - complex_pixel_1
		abs(pixel_delta) > 1e-3 || error("Calibration pins must be distinct pixels (> 1e-3 px apart)")
		complex_world_1 = ComplexF64(pin1_gps[2] * longitude_scale, pin1_gps[1])
		complex_world_2 = ComplexF64(pin2_gps[2] * longitude_scale, pin2_gps[1])
		scale_rotate = (complex_world_2 - complex_world_1) / pixel_delta
		translation = complex_world_1 - scale_rotate * complex_pixel_1
		return ComplexSimilarityModel(scale_rotate, translation, longitude_scale)
	end

	function apply_complex_similarity(model::ComplexSimilarityModel, pixel_x::Float64, pixel_y::Float64)::Tuple{Float64, Float64}
		complex_world = model.scale_rotate * ComplexF64(pixel_x, -pixel_y) + model.translation
		latitude = imag(complex_world)
		longitude = real(complex_world) / model.longitude_scale
		return (latitude, longitude)
	end

	function invert_complex_similarity(model::ComplexSimilarityModel, latitude::Float64, longitude::Float64)::Tuple{Float64, Float64}
		complex_world = ComplexF64(longitude * model.longitude_scale, latitude)
		complex_pixel = (complex_world - model.translation) / model.scale_rotate
		return (real(complex_pixel), -imag(complex_pixel))
	end

	function similarity_meters_per_pixel(model::ComplexSimilarityModel)::Float64
		return abs(model.scale_rotate) * METERS_PER_DEGREE
	end

	function lever_multiplier(pixel_x::Float64, pixel_y::Float64, pin1_px::Tuple{Float64, Float64}, pin2_px::Tuple{Float64, Float64})::Float64
		z_query = ComplexF64(pixel_x, -pixel_y)
		z_anchor_1 = ComplexF64(pin1_px[1], -pin1_px[2])
		z_anchor_2 = ComplexF64(pin2_px[1], -pin2_px[2])
		relative_coord = (z_query - z_anchor_1) / (z_anchor_2 - z_anchor_1)
		return hypot(abs(1.0 - relative_coord), abs(relative_coord))
	end

	# Base truth model from Guide §5.2 worked example (Gyoda town map)
	const WORKED_PIN1_PX = (120.0, 340.0)
	const WORKED_PIN1_GPS = (35.71737, 139.97467)
	const WORKED_PIN2_PX = (800.0, 340.0)
	const WORKED_PIN2_GPS = (35.71571, 139.98020)
	const BASE_TRUTH_SIMILARITY = fit_complex_similarity(WORKED_PIN1_PX, WORKED_PIN1_GPS, WORKED_PIN2_PX, WORKED_PIN2_GPS)
	nothing
end

# ╔═╡ 10000001-0001-4000-8000-000000000005
md"""
**Pin 1 X (px):** $(@bind pin1_x Slider(60:20:460; default=120, show_value=true))
  **Pin 1 Y (px):** $(@bind pin1_y Slider(80:20:680; default=340, show_value=true))

**Pin 2 X (px):** $(@bind pin2_x Slider(500:20:940; default=800, show_value=true))
  **Pin 2 Y (px):** $(@bind pin2_y Slider(80:20:680; default=340, show_value=true))

**Tap jitter ``\sigma_{\text{px}}`` (px):** $(@bind tap_jitter_px Slider(0.5:0.5:10.0; default=3.0, show_value=true))
  **Monte Carlo trials:** $(@bind lever_mc_trials Slider(100:100:1000; default=400, show_value=true))"""

# ╔═╡ 10000001-0001-4000-8000-000000000006
begin
	active_pin1_px = (Float64(pin1_x), Float64(pin1_y))
	active_pin2_px = (Float64(pin2_x), Float64(pin2_y))
	active_pin1_gps = apply_complex_similarity(BASE_TRUTH_SIMILARITY, active_pin1_px[1], active_pin1_px[2])
	active_pin2_gps = apply_complex_similarity(BASE_TRUTH_SIMILARITY, active_pin2_px[1], active_pin2_px[2])
	active_sim_model = fit_complex_similarity(active_pin1_px, active_pin1_gps, active_pin2_px, active_pin2_gps)
	active_scale_m_per_px = similarity_meters_per_pixel(active_sim_model)
	active_rotation_deg = rad2deg(angle(active_sim_model.scale_rotate))
	active_pin_span_px = hypot(active_pin2_px[1] - active_pin1_px[1], active_pin2_px[2] - active_pin1_px[2])

	# Evaluate analytic lever multiplier M(t) across the 1000x760 signboard
	grid_xs = collect(range(0.0, 1000.0; length=65))
	grid_ys = collect(range(0.0, 760.0; length=50))
	analytic_rms_error_m = [
		lever_multiplier(gx, gy, active_pin1_px, active_pin2_px) * Float64(tap_jitter_px) * active_scale_m_per_px * sqrt(2.0)
		for gy in grid_ys, gx in grid_xs
	]

	# Monte Carlo verification along the horizontal transect y = 340 and at the corner (960, 60)
	lever_rng = MersenneTwister(2026)
	transect_xs = collect(range(20.0, 980.0; length=49))
	transect_y = 0.5 * (active_pin1_px[2] + active_pin2_px[2])
	transect_truth_gps = [apply_complex_similarity(active_sim_model, tx, transect_y) for tx in transect_xs]
	transect_sq_errors = zeros(Float64, length(transect_xs))
	corner_pixel = (960.0, 60.0)
	corner_truth_gps = apply_complex_similarity(active_sim_model, corner_pixel[1], corner_pixel[2])
	corner_east_errors = Float64[]
	corner_north_errors = Float64[]

	for _ in 1:Int(lever_mc_trials)
		noisy_pin1 = (active_pin1_px[1] + randn(lever_rng) * tap_jitter_px, active_pin1_px[2] + randn(lever_rng) * tap_jitter_px)
		noisy_pin2 = (active_pin2_px[1] + randn(lever_rng) * tap_jitter_px, active_pin2_px[2] + randn(lever_rng) * tap_jitter_px)
		noisy_model = fit_complex_similarity(noisy_pin1, active_pin1_gps, noisy_pin2, active_pin2_gps)
		for idx in eachindex(transect_xs)
			est_lat, est_lon = apply_complex_similarity(noisy_model, transect_xs[idx], transect_y)
			delta_n = (est_lat - transect_truth_gps[idx][1]) * METERS_PER_DEGREE
			delta_e = (est_lon - transect_truth_gps[idx][2]) * active_sim_model.longitude_scale * METERS_PER_DEGREE
			transect_sq_errors[idx] += delta_e^2 + delta_n^2
		end
		est_c_lat, est_c_lon = apply_complex_similarity(noisy_model, corner_pixel[1], corner_pixel[2])
		push!(corner_east_errors, (est_c_lon - corner_truth_gps[2]) * active_sim_model.longitude_scale * METERS_PER_DEGREE)
		push!(corner_north_errors, (est_c_lat - corner_truth_gps[1]) * METERS_PER_DEGREE)
	end
	transect_mc_rms_m = sqrt.(transect_sq_errors ./ Int(lever_mc_trials))
	transect_analytic_rms_m = [
		lever_multiplier(tx, transect_y, active_pin1_px, active_pin2_px) * Float64(tap_jitter_px) * active_scale_m_per_px * sqrt(2.0)
		for tx in transect_xs
	]
	corner_analytic_rms_m = lever_multiplier(corner_pixel[1], corner_pixel[2], active_pin1_px, active_pin2_px) * Float64(tap_jitter_px) * active_scale_m_per_px * sqrt(2.0)
	corner_mc_rms_m = sqrt(mean(corner_east_errors .^ 2 .+ corner_north_errors .^ 2))

	panel_contour = contourf(
		grid_xs,
		grid_ys,
		analytic_rms_error_m;
		yflip = true,
		aspect_ratio = :equal,
		color = :viridis,
		levels = 12,
		xlabel = "image x (px)",
		ylabel = "image y (px, down)",
		title = "Analytic RMS Ground Error (m) — Pin span $(round(active_pin_span_px; digits=0)) px",
		colorbar_title = "m",
	)
	plot!(panel_contour, [active_pin1_px[1], active_pin2_px[1]], [active_pin1_px[2], active_pin2_px[2]]; color=:white, lw=2, ls=:dash, label="Pin baseline")
	scatter!(panel_contour, [active_pin1_px[1], active_pin2_px[1]], [active_pin1_px[2], active_pin2_px[2]]; color=[:orange, :cyan], markersize=7, markerstrokecolor=:black, label="Pins 1 & 2")
	scatter!(panel_contour, [corner_pixel[1]], [corner_pixel[2]]; color=:red, markershape=:star5, markersize=8, label="Corner probe")

	panel_transect = plot(
		transect_xs,
		transect_analytic_rms_m;
		lw = 2.5,
		color = :navy,
		label = "Analytic √2 · σ_px · GSD · M(t)",
		xlabel = "transect x (px at y = $(round(transect_y; digits=0)))",
		ylabel = "2D RMS ground error (m)",
		title = "Monte Carlo vs. Analytic Lever Curve",
	)
	scatter!(panel_transect, transect_xs[1:2:end], transect_mc_rms_m[1:2:end]; color=:darkorange, markersize=4, label="Monte Carlo ($(lever_mc_trials) trials)")
	vline!(panel_transect, [active_pin1_px[1], active_pin2_px[1]]; color=:gray, ls=:dot, lw=1.2, label="Pin x locations")

	plot(panel_contour, panel_transect; layout=(1, 2), size=(940, 380))
end

# ╔═╡ 10000001-0001-4000-8000-000000000007
md"""
**Live Similarity Readout (§5–§6):**
- Tangent-plane longitude scale \gamma = \cos\bar\phi = **$(round(active_sim_model.longitude_scale; digits=7))**
- Complex scale-rotation c = **$(@sprintf("%.3e %+.3ei", real(active_sim_model.scale_rotate), imag(active_sim_model.scale_rotate)))**
- Ground sample distance (GSD): **$(round(active_scale_m_per_px; digits=3)) m/px**, rotation \arg c = **$(round(active_rotation_deg; digits=2))°**
- Corner probe `(960, 60)` lever M(t) = **$(round(lever_multiplier(corner_pixel[1], corner_pixel[2], active_pin1_px, active_pin2_px); digits=2))**: analytic RMS = **$(round(corner_analytic_rms_m; digits=2)) m** vs. Monte Carlo RMS = **$(round(corner_mc_rms_m; digits=2)) m**"""

# ╔═╡ 10000001-0001-4000-8000-000000000008
md"""
---
## Section 2. The 4-Rung Transform Ladder, Hartley DLT & 2D Newton Inversion (§7)

Oblique ski panoramas—like **Togakushi Ski Resort, Nagano** (`maps/togakushi_ski.png`, ``1313 \times 982`` px, 13 real chair-lift station pins from `tests/oblique_ski_map.rs`)—are painted in perspective over mountainous relief. No single flat similarity or homography fits every lift station! TrailGraph climbs a **4-rung transform ladder** (`src/rectify.rs`):

| Rung | Model | Degrees of Freedom | Fits Exact Pins? |
| :--- | :---- | -----------------: | :--------------- |
| 1 | **Similarity** (Procrustes / 2 pins) | 4 | Only for ``n = 2`` |
| 2 | **Affine** (3 pins / least-squares) | 6 | Only for ``n = 3`` |
| 3 | **Hartley-Normalized DLT Homography** (4+ pins) | 8 | Only for ``n = 4`` |
| 4 | **Homography + Thin-Plate Spline** (``U(r) = r^2\ln r``) | ``8 + 2(n+3)`` | **Exact through all ``n`` pins!** |

Because rectification models run **backward** (ground plane ``\mathbf{p} \in \mathbb{R}^2`` in km ``\mapsto`` photo pixel ``f(\mathbf{p}) \in \mathbb{R}^2``), mapping an extracted trail pixel ``\mathbf{q}`` *forward* onto the ground uses **2D Newton–Raphson** (`source_to_rectified` in `src/rectify.rs`):

```math
\mathbf{p}_{k+1} = \mathbf{p}_k - J_f(\mathbf{p}_k)^{-1}\bigl(f(\mathbf{p}_k) - \mathbf{q}\bigr), \qquad \text{stop when } \|f(\mathbf{p}_k) - \mathbf{q}\|_2 < 0.01\text{ px}.
```

TrailGraph simultaneously guards against two geometric hazards:
- **Projective horizon blowup:** reject any ground point whose homography weight ``h_{31} e + h_{32} n + h_{33} < 0.20 \cdot w_{\min}``.
- **Rubber-sheet fold-over:** reject any ground region where the Jacobian determinant ``\det J_f(\mathbf{p})`` flips sign relative to the orientation at the pins!

> **Try This!** Compare `pin_count = 4` vs `pin_count = 13` on Togakushi, watch the **Hartley condition number** drop by ~1000×, and drag the probe pixel near the upper ridge (`probe_y = 140`) to watch Newton converge in 2–4 quadratic steps—and see how the Jacobian determinant ``\det J_f(\mathbf{p})`` tracks perspective foreshortening near the mountain horizon!"""

# ╔═╡ 10000001-0001-4000-8000-000000000009
begin
	# Real 13 Togakushi lift-station pins from tests/oblique_ski_map.rs (1313 x 982 panorama)
	const TOGAKUSHI_PINS_PX = [
		(403.0, 121.0), (520.0, 367.0), (318.0, 211.0), (420.0, 494.0),
		(446.0, 493.0), (381.0, 717.0), (811.0, 390.0), (464.0, 713.0),
		(580.0, 767.0), (707.0, 665.0), (826.0, 393.0), (1170.0, 703.0),
		(1187.0, 620.0),
	]
	const TOGAKUSHI_PINS_GPS = [
		(36.74648, 138.12039), (36.74863, 138.10830), (36.75056, 138.11311), (36.75239, 138.10220),
		(36.75200, 138.10247), (36.75480, 138.09556), (36.74689, 138.10022), (36.75447, 138.09497),
		(36.75355, 138.09331), (36.75162, 138.09424), (36.74665, 138.09999), (36.74679, 138.09063),
		(36.74464, 138.09238),
	]

	struct LocalGroundPlane
		origin_lat::Float64
		origin_lon::Float64
		longitude_scale::Float64
	end

	function build_local_ground_plane(gps_points::Vector{Tuple{Float64, Float64}})::LocalGroundPlane
		origin_lat = mean(point[1] for point in gps_points)
		origin_lon = mean(point[2] for point in gps_points)
		return LocalGroundPlane(origin_lat, origin_lon, max(cosd(origin_lat), 1e-4))
	end

	function gps_to_plane_km(plane::LocalGroundPlane, gps::Tuple{Float64, Float64})::Tuple{Float64, Float64}
		east_km = (gps[2] - plane.origin_lon) * plane.longitude_scale * METERS_PER_DEGREE / 1000.0
		north_km = (gps[1] - plane.origin_lat) * METERS_PER_DEGREE / 1000.0
		return (east_km, north_km)
	end

	# Rung 1: Closed-form Procrustes similarity (plane km -> pixel)
	function fit_procrustes_similarity(ground_km::Matrix{Float64}, pixels::Matrix{Float64})
		z_ground = ComplexF64.(ground_km[:, 1], ground_km[:, 2])
		z_pixel = ComplexF64.(pixels[:, 1], -pixels[:, 2])
		mean_ground = mean(z_ground)
		mean_pixel = mean(z_pixel)
		centered_ground = z_ground .- mean_ground
		centered_pixel = z_pixel .- mean_pixel
		scale_rot = sum(conj.(centered_ground) .* centered_pixel) / max(sum(abs2.(centered_ground)), 1e-12)
		offset = mean_pixel - scale_rot * mean_ground
		return (scale_rot = scale_rot, offset = offset)
	end

	function eval_procrustes(sim, east_km::Float64, north_km::Float64)::Tuple{Float64, Float64}
		mapped = sim.scale_rot * ComplexF64(east_km, north_km) + sim.offset
		return (real(mapped), -imag(mapped))
	end

	# Rung 2: Least-squares affine (plane km -> pixel)
	function fit_affine_backward(ground_km::Matrix{Float64}, pixels::Matrix{Float64})::Matrix{Float64}
		design_matrix = hcat(ground_km, ones(size(ground_km, 1)))
		return design_matrix \ pixels # 3 x 2
	end

	function eval_affine(affine_coeffs::Matrix{Float64}, east_km::Float64, north_km::Float64)::Tuple{Float64, Float64}
		px_x = affine_coeffs[1, 1] * east_km + affine_coeffs[2, 1] * north_km + affine_coeffs[3, 1]
		px_y = affine_coeffs[1, 2] * east_km + affine_coeffs[2, 2] * north_km + affine_coeffs[3, 2]
		return (px_x, px_y)
	end

	# Rung 3: Hartley-normalized DLT Homography (matches src/rectify.rs)
	function hartley_normalizer(points::Matrix{Float64})::Matrix{Float64}
		centroid_x = mean(points[:, 1])
		centroid_y = mean(points[:, 2])
		mean_radius = mean(hypot.(points[:, 1] .- centroid_x, points[:, 2] .- centroid_y))
		norm_scale = sqrt(2.0) / max(mean_radius, 1e-12)
		return [
			norm_scale 0.0 -norm_scale * centroid_x;
			0.0 norm_scale -norm_scale * centroid_y;
			0.0 0.0 1.0
		]
	end

	function build_dlt_design(source_pts::Matrix{Float64}, target_pts::Matrix{Float64})::Matrix{Float64}
		point_count = size(source_pts, 1)
		design = zeros(Float64, 2 * point_count, 9)
		for row_idx in 1:point_count
			src_x, src_y = source_pts[row_idx, 1], source_pts[row_idx, 2]
			dst_x, dst_y = target_pts[row_idx, 1], target_pts[row_idx, 2]
			design[2 * row_idx - 1, :] = [-src_x, -src_y, -1.0, 0.0, 0.0, 0.0, dst_x * src_x, dst_x * src_y, dst_x]
			design[2 * row_idx, :]     = [0.0, 0.0, 0.0, -src_x, -src_y, -1.0, dst_y * src_x, dst_y * src_y, dst_y]
		end
		return design
	end

	function fit_hartley_homography(ground_km::Matrix{Float64}, pixels::Matrix{Float64})
		raw_design = build_dlt_design(ground_km, pixels)
		raw_sv = svdvals(raw_design)
		raw_condition = raw_sv[1] / max(raw_sv[min(8, length(raw_sv))], 1e-15)

		norm_src = hartley_normalizer(ground_km)
		norm_dst = hartley_normalizer(pixels)
		homog_src = (norm_src * vcat(ground_km', ones(1, size(ground_km, 1))))'
		homog_dst = (norm_dst * vcat(pixels', ones(1, size(pixels, 1))))'
		norm_design = build_dlt_design(Matrix(homog_src[:, 1:2]), Matrix(homog_dst[:, 1:2]))
		svd_result = svd(norm_design)
		norm_condition = svd_result.S[1] / max(svd_result.S[min(8, length(svd_result.S))], 1e-15)

		h_hat = reshape(svd_result.V[:, end], 3, 3)'
		homography = inv(norm_dst) * h_hat * norm_src
		# Orient so weights at pins are positive
		pin_weights = [homography[3, 1] * ground_km[i, 1] + homography[3, 2] * ground_km[i, 2] + homography[3, 3] for i in 1:size(ground_km, 1)]
		if mean(pin_weights) < 0.0
			homography = -homography
			pin_weights = -pin_weights
		end
		homography ./= abs(homography[3, 3]) > 1e-12 ? homography[3, 3] : 1.0
		pin_weights = [homography[3, 1] * ground_km[i, 1] + homography[3, 2] * ground_km[i, 2] + homography[3, 3] for i in 1:size(ground_km, 1)]
		min_pin_weight = minimum(pin_weights)
		return (
			matrix = homography,
			min_weight = HORIZON_WEIGHT_FRACTION * min_pin_weight,
			min_pin_weight = min_pin_weight,
			raw_condition = raw_condition,
			norm_condition = norm_condition,
		)
	end

	function eval_homography(homog, east_km::Float64, north_km::Float64)::Union{Nothing, Tuple{Float64, Float64}}
		mat = homog.matrix
		proj_weight = mat[3, 1] * east_km + mat[3, 2] * north_km + mat[3, 3]
		if proj_weight < homog.min_weight
			return nothing
		end
		px_x = (mat[1, 1] * east_km + mat[1, 2] * north_km + mat[1, 3]) / proj_weight
		px_y = (mat[2, 1] * east_km + mat[2, 2] * north_km + mat[2, 3]) / proj_weight
		return (px_x, px_y)
	end

	function invert_homography(homog, px_x::Float64, px_y::Float64)::Union{Nothing, Tuple{Float64, Float64}}
		inv_mat = inv(homog.matrix)
		proj_weight = inv_mat[3, 1] * px_x + inv_mat[3, 2] * px_y + inv_mat[3, 3]
		if abs(proj_weight) < 1e-12
			return nothing
		end
		return (
			(inv_mat[1, 1] * px_x + inv_mat[1, 2] * px_y + inv_mat[1, 3]) / proj_weight,
			(inv_mat[2, 1] * px_x + inv_mat[2, 2] * px_y + inv_mat[2, 3]) / proj_weight,
		)
	end

	# Rung 4: Thin-Plate Spline residual U(r) = r^2 * log(r) (Bookstein 1989 / src/rectify.rs)
	@inline function tps_kernel(distance_sq::Float64)::Float64
		return distance_sq <= 1e-15 ? 0.0 : 0.5 * distance_sq * log(distance_sq)
	end

	function fit_thin_plate_spline(centers::Matrix{Float64}, residuals::Matrix{Float64}; regularization::Float64 = 1e-8)
		pin_count = size(centers, 1)
		kernel_mat = zeros(Float64, pin_count, pin_count)
		for row_i in 1:pin_count, col_j in 1:pin_count
			if row_i == col_j
				kernel_mat[row_i, col_j] = regularization
			else
				dist_sq = (centers[row_i, 1] - centers[col_j, 1])^2 + (centers[row_i, 2] - centers[col_j, 2])^2
				kernel_mat[row_i, col_j] = tps_kernel(dist_sq)
			end
		end
		poly_block = hcat(ones(pin_count), centers)
		system_matrix = [kernel_mat poly_block; poly_block' zeros(3, 3)]
		rhs_matrix = vcat(residuals, zeros(3, 2))
		solution = system_matrix \ rhs_matrix
		return (
			centers = copy(centers),
			weights = solution[1:pin_count, :],
			affine = solution[(pin_count + 1):end, :],
		)
	end

	function eval_tps(tps, east_km::Float64, north_km::Float64)::Tuple{Float64, Float64}
		offset_x = tps.affine[1, 1] + tps.affine[2, 1] * east_km + tps.affine[3, 1] * north_km
		offset_y = tps.affine[1, 2] + tps.affine[2, 2] * east_km + tps.affine[3, 2] * north_km
		for idx in 1:size(tps.centers, 1)
			dist_sq = (east_km - tps.centers[idx, 1])^2 + (north_km - tps.centers[idx, 2])^2
			basis_val = tps_kernel(dist_sq)
			offset_x += tps.weights[idx, 1] * basis_val
			offset_y += tps.weights[idx, 2] * basis_val
		end
		return (offset_x, offset_y)
	end

	function eval_homography_plus_tps(homog, tps, east_km::Float64, north_km::Float64)::Union{Nothing, Tuple{Float64, Float64}}
		base_px = eval_homography(homog, east_km, north_km)
		isnothing(base_px) && return nothing
		delta_px = eval_tps(tps, east_km, north_km)
		return (base_px[1] + delta_px[1], base_px[2] + delta_px[2])
	end

	function finite_diff_jacobian(backward_fn, east_km::Float64, north_km::Float64; step_km::Float64 = 1e-4)::Union{Nothing, Matrix{Float64}}
		p_e_plus = backward_fn(east_km + step_km, north_km)
		p_e_minus = backward_fn(east_km - step_km, north_km)
		p_n_plus = backward_fn(east_km, north_km + step_km)
		p_n_minus = backward_fn(east_km, north_km - step_km)
		(isnothing(p_e_plus) || isnothing(p_e_minus) || isnothing(p_n_plus) || isnothing(p_n_minus)) && return nothing
		return [
			(p_e_plus[1] - p_e_minus[1]) / (2 * step_km) (p_n_plus[1] - p_n_minus[1]) / (2 * step_km);
			(p_e_plus[2] - p_e_minus[2]) / (2 * step_km) (p_n_plus[2] - p_n_minus[2]) / (2 * step_km)
		]
	end

	function newton_invert_with_trace(homog, tps, target_px::Tuple{Float64, Float64})
		initial_guess = invert_homography(homog, target_px[1], target_px[2])
		isnothing(initial_guess) && return (converged = false, trace_km = Tuple{Float64, Float64}[], errors_px = Float64[])
		backward_fn = (e_km, n_km) -> eval_homography_plus_tps(homog, tps, e_km, n_km)
		current_e, current_n = initial_guess
		trace_km = [(current_e, current_n)]
		errors_px = Float64[]
		for _ in 1:NEWTON_MAX_ITERATIONS
			predicted_px = backward_fn(current_e, current_n)
			isnothing(predicted_px) && return (converged = false, trace_km = trace_km, errors_px = errors_px)
			err_x = predicted_px[1] - target_px[1]
			err_y = predicted_px[2] - target_px[2]
			err_norm = hypot(err_x, err_y)
			push!(errors_px, err_norm)
			if err_norm < NEWTON_TOLERANCE_PX
				return (converged = true, trace_km = trace_km, errors_px = errors_px)
			end
			jac = finite_diff_jacobian(backward_fn, current_e, current_n)
			(isnothing(jac) || abs(det(jac)) < 1e-10) && return (converged = false, trace_km = trace_km, errors_px = errors_px)
			step_vec = jac \ [err_x, err_y]
			current_e -= step_vec[1]
			current_n -= step_vec[2]
			push!(trace_km, (current_e, current_n))
		end
		return (converged = false, trace_km = trace_km, errors_px = errors_px)
	end

	const TOGAKUSHI_IMAGE_PATH = joinpath(REPO_ROOT, "maps", "togakushi_ski.png")
	const TOGAKUSHI_IMAGE = load(TOGAKUSHI_IMAGE_PATH)
	nothing
end

# ╔═╡ 10000001-0001-4000-8000-000000000010
md"""
**Active Togakushi pins (``n``):** $(@bind togakushi_pin_count Slider(4:1:13; default=13, show_value=true))
  **Visualized rung:** $(@bind selected_rung Select(["Homography + TPS (4+ pins)", "Hartley Homography (4+ pins)", "Affine (3+ pins)", "Similarity (2+ pins)"]; default="Homography + TPS (4+ pins)"))

**Newton probe pixel X:** $(@bind newton_probe_x Slider(250:25:1150; default=625, show_value=true))
  **Newton probe pixel Y:** $(@bind newton_probe_y Slider(120:25:760; default=420, show_value=true))"""

# ╔═╡ 10000001-0001-4000-8000-000000000011
begin
	pin_subset_indices = collect(1:Int(togakushi_pin_count))
	togakushi_plane = build_local_ground_plane(TOGAKUSHI_PINS_GPS)
	all_ground_km = reduce(vcat, [[gps_to_plane_km(togakushi_plane, gps)[1] gps_to_plane_km(togakushi_plane, gps)[2]] for gps in TOGAKUSHI_PINS_GPS])
	all_pixels_mat = reduce(vcat, [[px[1] px[2]] for px in TOGAKUSHI_PINS_PX])

	sub_ground_km = all_ground_km[pin_subset_indices, :]
	sub_pixels_mat = all_pixels_mat[pin_subset_indices, :]

	toga_sim = fit_procrustes_similarity(sub_ground_km, sub_pixels_mat)
	toga_aff = fit_affine_backward(sub_ground_km, sub_pixels_mat)
	toga_homog = fit_hartley_homography(sub_ground_km, sub_pixels_mat)

	homog_residuals = zeros(Float64, length(pin_subset_indices), 2)
	for idx in eachindex(pin_subset_indices)
		pred_h = eval_homography(toga_homog, sub_ground_km[idx, 1], sub_ground_km[idx, 2])
		if !isnothing(pred_h)
			homog_residuals[idx, 1] = sub_pixels_mat[idx, 1] - pred_h[1]
			homog_residuals[idx, 2] = sub_pixels_mat[idx, 2] - pred_h[2]
		end
	end
	toga_tps = fit_thin_plate_spline(sub_ground_km, homog_residuals)

	# Compute RMS reprojection errors across ALL 13 pins (measuring generalization when n < 13)
	function rms_reprojection_px(eval_fn)::Float64
		sq_sum = 0.0
		valid_count = 0
		for idx in 1:size(all_ground_km, 1)
			pred = eval_fn(all_ground_km[idx, 1], all_ground_km[idx, 2])
			if !isnothing(pred)
				sq_sum += (pred[1] - all_pixels_mat[idx, 1])^2 + (pred[2] - all_pixels_mat[idx, 2])^2
				valid_count += 1
			end
		end
		return valid_count > 0 ? sqrt(sq_sum / valid_count) : NaN
	end

	sim_rms_all = rms_reprojection_px((e, n) -> eval_procrustes(toga_sim, e, n))
	aff_rms_all = rms_reprojection_px((e, n) -> eval_affine(toga_aff, e, n))
	homog_rms_all = rms_reprojection_px((e, n) -> eval_homography(toga_homog, e, n))
	tps_rms_all = rms_reprojection_px((e, n) -> eval_homography_plus_tps(toga_homog, toga_tps, e, n))

	selected_eval_fn = if selected_rung == "Similarity (2+ pins)"
		(e, n) -> eval_procrustes(toga_sim, e, n)
	elseif selected_rung == "Affine (3+ pins)"
		(e, n) -> eval_affine(toga_aff, e, n)
	elseif selected_rung == "Hartley Homography (4+ pins)"
		(e, n) -> eval_homography(toga_homog, e, n)
	else
		(e, n) -> eval_homography_plus_tps(toga_homog, toga_tps, e, n)
	end

	# Plot 1: Real Togakushi panorama with observed pins vs. model predictions
	panel_toga_img = plot(
		TOGAKUSHI_IMAGE;
		title = "Togakushi Panorama — $(selected_rung) (n=$(togakushi_pin_count))",
		xlabel = "source x (px)",
		ylabel = "source y (px)",
	)
	scatter!(panel_toga_img, sub_pixels_mat[:, 1], sub_pixels_mat[:, 2]; color=:lime, markersize=6, markerstrokecolor=:black, label="Fit pins (n=$(togakushi_pin_count))")
	pred_xs = Float64[]
	pred_ys = Float64[]
	for idx in 1:size(all_ground_km, 1)
		predicted = selected_eval_fn(all_ground_km[idx, 1], all_ground_km[idx, 2])
		if !isnothing(predicted)
			push!(pred_xs, predicted[1])
			push!(pred_ys, predicted[2])
			plot!(panel_toga_img, [all_pixels_mat[idx, 1], predicted[1]], [all_pixels_mat[idx, 2], predicted[2]]; color=:yellow, lw=1.6, label=false)
		end
	end
	scatter!(panel_toga_img, pred_xs, pred_ys; color=:red, markershape=:xcross, markersize=6, lw=2, label="Model projection")
	scatter!(panel_toga_img, [Float64(newton_probe_x)], [Float64(newton_probe_y)]; color=:cyan, markershape=:star5, markersize=9, markerstrokecolor=:black, label="Newton probe")

	# Plot 2: Jacobian determinant map + horizon guard + 2D Newton convergence path
	east_range = collect(range(minimum(all_ground_km[:, 1]) - 0.55, maximum(all_ground_km[:, 1]) + 0.55; length=48))
	north_range = collect(range(minimum(all_ground_km[:, 2]) - 0.55, maximum(all_ground_km[:, 2]) + 0.55; length=48))
	tps_backward_fn = (e, n) -> eval_homography_plus_tps(toga_homog, toga_tps, e, n)
	pin_jac_signs = [
		begin
			jmat = finite_diff_jacobian(tps_backward_fn, sub_ground_km[i, 1], sub_ground_km[i, 2])
			isnothing(jmat) ? 0.0 : sign(det(jmat))
		end
		for i in 1:size(sub_ground_km, 1)
	]
	expected_orientation = sign(sum(pin_jac_signs))
	jacobian_det_grid = fill(NaN, length(north_range), length(east_range))
	horizon_blocked_count, foldover_count = let hb = 0, fo = 0
		for (row_i, north_val) in enumerate(north_range), (col_j, east_val) in enumerate(east_range)
			weight_val = toga_homog.matrix[3, 1] * east_val + toga_homog.matrix[3, 2] * north_val + toga_homog.matrix[3, 3]
			if weight_val < toga_homog.min_weight
				hb += 1
				continue
			end
			jmat = finite_diff_jacobian(tps_backward_fn, east_val, north_val)
			if !isnothing(jmat)
				signed_det = det(jmat) * expected_orientation
				jacobian_det_grid[row_i, col_j] = signed_det / 1e5 # scaled for clean colorbar
				if signed_det <= 0.0
					fo += 1
				end
			end
		end
		(hb, fo)
	end

	newton_result = newton_invert_with_trace(toga_homog, toga_tps, (Float64(newton_probe_x), Float64(newton_probe_y)))
	panel_jac = heatmap(
		east_range,
		north_range,
		jacobian_det_grid;
		color = :RdBu,
		clims = (-6.0, 6.0),
		aspect_ratio = :equal,
		xlabel = "east (km)",
		ylabel = "north (km)",
		title = "Signed det J_f (×10⁵) · Horizon & Fold-Over Guard",
	)
	scatter!(panel_jac, sub_ground_km[:, 1], sub_ground_km[:, 2]; color=:black, markersize=4, label="Pins")
	if !isempty(newton_result.trace_km)
		trace_e = [pt[1] for pt in newton_result.trace_km]
		trace_n = [pt[2] for pt in newton_result.trace_km]
		plot!(panel_jac, trace_e, trace_n; color=:gold, lw=2.5, marker=:circle, markersize=4, label="Newton path ($(length(newton_result.errors_px)) iters)")
	end

	# Plot 3: Newton quadratic convergence log-error curve
	iter_indices = collect(0:(length(newton_result.errors_px) - 1))
	panel_newton_err = plot(
		iter_indices,
		max.(newton_result.errors_px, 1e-12);
		yscale = :log10,
		lw = 2.5,
		marker = :circle,
		color = :purple,
		xlabel = "Newton iteration k",
		ylabel = "Residual ‖f(p_k) − q‖₂ (px)",
		title = "2D Newton Convergence ($(newton_result.converged ? "CONVERGED" : "STOPPED"))",
		label = "Error (px)",
	)
	hline!(panel_newton_err, [NEWTON_TOLERANCE_PX]; color=:green, ls=:dash, lw=1.5, label="Stop threshold (0.01 px)")

	plot(panel_toga_img, plot(panel_jac, panel_newton_err; layout=(1, 2)); layout=@layout([a; b]), size=(940, 740))
end

# ╔═╡ 10000001-0001-4000-8000-000000000012
md"""
**4-Rung Transform Ladder Benchmark on Togakushi (all 13 lift stations, fitted on first `n = $(togakushi_pin_count)` pins):**

| Rung | RMS Reprojection Error (all 13 pins) | Key Diagnostic |
| :--- | -----------------------------------: | :------------- |
| 1. Similarity (Procrustes) | **$(round(sim_rms_all; digits=2)) px** | Cannot model perspective foreshortening or ridge warp |
| 2. Affine (Least Squares) | **$(round(aff_rms_all; digits=2)) px** | Handles tilt/shear, misses keystone taper |
| 3. Hartley-DLT Homography | **$(round(homog_rms_all; digits=2)) px** | Condition number ``\kappa``: raw **$(@sprintf("%.2e", toga_homog.raw_condition))** ``\to`` Hartley **$(@sprintf("%.1f", toga_homog.norm_condition))** (**$(round(toga_homog.raw_condition / toga_homog.norm_condition; digits=0))× better!**) |
| 4. Homography + Thin-Plate Spline | **$(round(tps_rms_all; digits=2)) px** | Horizon-blocked grid cells: **$(horizon_blocked_count)** · Fold-over cells (``\det J_f \le 0``): **$(foldover_count)** |"""

# ╔═╡ 10000001-0001-4000-8000-000000000013
md"""
---
## Section 3. WGS84 Ellipsoid Tangent-Plane Error & Pinch-Twist Gestures (§8–§9)

### 3A. Why ``\gamma = \cos\bar\phi`` Beats Raw Degrees — and Where the Ellipsoid (``N/M``) Enters (§8)

On the WGS84 reference ellipsoid (``a = 6\,378\,137\text{ m}``, ``f = 1/298.257223563``), the meridional radius of curvature ``M(\phi)`` (north–south) and prime-vertical radius of curvature ``N(\phi)`` (east–west) differ slightly:

```math
M(\phi) = \frac{a(1 - e^2)}{(1 - e^2\sin^2\phi)^{3/2}}, \qquad N(\phi) = \frac{a}{\sqrt{1 - e^2\sin^2\phi}}, \qquad \gamma_{\text{ellipsoid}} = \cos\bar\phi \cdot \frac{N(\bar\phi)}{M(\bar\phi)}.
```

Using spherical ``\gamma = \cos\bar\phi`` omits the ``N/M`` ratio (about ``0.45\%`` at mid-latitudes) and holds ``\cos\phi`` constant across the map. Below you can compare both tangent-plane approximations and inspect the difference between **spherical Haversine** and **full iterative WGS84 Vincenty** geodesic distance!

### 3B. Two-Finger Pinch-Rotate Complex Similarity (§9.4)

When two fingers move from screen positions ``(f_1, f_2)`` to ``(f'_1, f'_2)``, the unique similarity keeping **both** fingertips glued to the exact same trail junctions is a single complex ratio (`web/js/pinch-rotate.js`):

```math
q = \frac{f'_2 - f'_1}{f_2 - f_1} = s\,e^{i\Delta\theta}, \qquad f'(z) = f'_1 + q\,(z - f_1).
```

> **Try This!** Slide center latitude from Tokyo (``35.7^\circ``) up to Svalbard (``75^\circ``) to see how meridian convergence amplifies tangent-plane error at larger map scales—and twist the two-finger pinch angle to verify that both fingertip dots stay locked on their painted trail landmarks!"""

# ╔═╡ 10000001-0001-4000-8000-000000000014
begin
	function wgs84_radii_m(latitude_deg::Float64)::Tuple{Float64, Float64}
		sin_lat = sind(latitude_deg)
		denom_sq = 1.0 - WGS84_ECCENTRICITY_SQ * sin_lat^2
		meridional_m = WGS84_SEMI_MAJOR_M * (1.0 - WGS84_ECCENTRICITY_SQ) / (denom_sq^(1.5))
		prime_vertical_n = WGS84_SEMI_MAJOR_M / sqrt(denom_sq)
		return (meridional_m, prime_vertical_n)
	end

	function enu_to_geodetic(origin_lat::Float64, origin_lon::Float64, east_m::Float64, north_m::Float64)::Tuple{Float64, Float64}
		meridional_m, prime_vertical_n = wgs84_radii_m(origin_lat)
		lat_deg = origin_lat + rad2deg(north_m / meridional_m)
		lon_deg = origin_lon + rad2deg(east_m / (prime_vertical_n * cosd(origin_lat)))
		return (lat_deg, lon_deg)
	end

	function haversine_meters(lat1::Float64, lon1::Float64, lat2::Float64, lon2::Float64)::Float64
		d_lat = deg2rad(lat2 - lat1)
		d_lon = deg2rad(lon2 - lon1)
		half_chord_sq = sin(d_lat / 2)^2 + cosd(lat1) * cosd(lat2) * sin(d_lon / 2)^2
		return 2.0 * EARTH_MEAN_RADIUS_M * asin(min(1.0, sqrt(half_chord_sq)))
	end

	function vincenty_meters(lat1::Float64, lon1::Float64, lat2::Float64, lon2::Float64)::Float64
		semi_minor_b = WGS84_SEMI_MAJOR_M * (1.0 - WGS84_FLATTENING)
		reduced_u1 = atan((1.0 - WGS84_FLATTENING) * tand(lat1))
		reduced_u2 = atan((1.0 - WGS84_FLATTENING) * tand(lat2))
		delta_lon = deg2rad(lon2 - lon1)
		lambda_iter = delta_lon
		sin_u1, cos_u1 = sin(reduced_u1), cos(reduced_u1)
		sin_u2, cos_u2 = sin(reduced_u2), cos(reduced_u2)
		sin_sigma = 0.0
		cos_sigma = 1.0
		sigma = 0.0
		cos_sq_alpha = 1.0
		cos_2sigma_m = 0.0
		for _ in 1:200
			sin_lam, cos_lam = sin(lambda_iter), cos(lambda_iter)
			sin_sigma = hypot(cos_u2 * sin_lam, cos_u1 * sin_u2 - sin_u1 * cos_u2 * cos_lam)
			sin_sigma == 0.0 && return 0.0
			cos_sigma = sin_u1 * sin_u2 + cos_u1 * cos_u2 * cos_lam
			sigma = atan(sin_sigma, cos_sigma)
			sin_alpha = cos_u1 * cos_u2 * sin_lam / sin_sigma
			cos_sq_alpha = 1.0 - sin_alpha^2
			cos_2sigma_m = cos_sq_alpha > 1e-12 ? cos_sigma - 2.0 * sin_u1 * sin_u2 / cos_sq_alpha : 0.0
			coeff_c = (WGS84_FLATTENING / 16.0) * cos_sq_alpha * (4.0 + WGS84_FLATTENING * (4.0 - 3.0 * cos_sq_alpha))
			lambda_prev = lambda_iter
			lambda_iter = delta_lon + (1.0 - coeff_c) * WGS84_FLATTENING * sin_alpha * (
				sigma + coeff_c * sin_sigma * (cos_2sigma_m + coeff_c * cos_sigma * (-1.0 + 2.0 * cos_2sigma_m^2))
			)
			abs(lambda_iter - lambda_prev) < 1e-12 && break
		end
		u_sq = cos_sq_alpha * (WGS84_SEMI_MAJOR_M^2 - semi_minor_b^2) / (semi_minor_b^2)
		series_a = 1.0 + (u_sq / 16384.0) * (4096.0 + u_sq * (-768.0 + u_sq * (320.0 - 175.0 * u_sq)))
		series_b = (u_sq / 1024.0) * (256.0 + u_sq * (-128.0 + u_sq * (74.0 - 47.0 * u_sq)))
		delta_sigma = series_b * sin_sigma * (
			cos_2sigma_m + (series_b / 4.0) * (
				cos_sigma * (-1.0 + 2.0 * cos_2sigma_m^2) -
				(series_b / 6.0) * cos_2sigma_m * (-3.0 + 4.0 * sin_sigma^2) * (-3.0 + 4.0 * cos_2sigma_m^2)
			)
		)
		return semi_minor_b * series_a * (sigma - delta_sigma)
	end
	nothing
end

# ╔═╡ 10000001-0001-4000-8000-000000000015
md"""
**Center latitude ``\bar\phi`` (°N):** $(@bind ellipsoid_lat_deg Slider(0.0:5.0:75.0; default=35.0, show_value=true))
  **Pinch zoom scale ``s``:** $(@bind pinch_zoom_scale Slider(0.6:0.1:2.0; default=1.3, show_value=true))

**Pinch twist ``\Delta\theta`` (°):** $(@bind pinch_twist_deg Slider(-90:5:90; default=25, show_value=true))
  **Finger drag ``\Delta x`` (px):** $(@bind pinch_drag_px Slider(-80:10:80; default=30, show_value=true))"""

# ╔═╡ 10000001-0001-4000-8000-000000000016
begin
	# 3A: Tangent-plane error across map scales (0.5 km to 40 km)
	map_scales_km = collect(range(0.5, 40.0; length=40))
	merid_m, prime_n = wgs84_radii_m(Float64(ellipsoid_lat_deg))
	nm_ratio = prime_n / merid_m
	spherical_gamma_errors_m = Float64[]
	ellipsoidal_gamma_errors_m = Float64[]

	for side_km in map_scales_km
		side_m = side_km * 1000.0
		anchor_a_gps = enu_to_geodetic(Float64(ellipsoid_lat_deg), 139.98, -0.35 * side_m, -0.30 * side_m)
		anchor_b_gps = enu_to_geodetic(Float64(ellipsoid_lat_deg), 139.98,  0.35 * side_m,  0.30 * side_m)
		corner_true_gps = enu_to_geodetic(Float64(ellipsoid_lat_deg), 139.98, -0.50 * side_m, 0.50 * side_m)

		anchor_a_px = (-350.0, 300.0)
		anchor_b_px = ( 350.0, -300.0)
		corner_px = (-500.0, -500.0)

		sph_model = fit_complex_similarity(anchor_a_px, anchor_a_gps, anchor_b_px, anchor_b_gps)
		ell_gamma = cosd(0.5 * (anchor_a_gps[1] + anchor_b_gps[1])) * nm_ratio
		ell_model = fit_complex_similarity(anchor_a_px, anchor_a_gps, anchor_b_px, anchor_b_gps; custom_gamma=ell_gamma)

		sph_est = apply_complex_similarity(sph_model, corner_px[1], corner_px[2])
		ell_est = apply_complex_similarity(ell_model, corner_px[1], corner_px[2])
		push!(spherical_gamma_errors_m, vincenty_meters(corner_true_gps[1], corner_true_gps[2], sph_est[1], sph_est[2]))
		push!(ellipsoidal_gamma_errors_m, vincenty_meters(corner_true_gps[1], corner_true_gps[2], ell_est[1], ell_est[2]))
	end

	# 3B: Haversine vs Vincenty relative bias across azimuths at 10 km
	azimuths_deg = collect(0.0:10.0:180.0)
	haversine_bias_pct = Float64[]
	for az_deg in azimuths_deg
		east_step = 10_000.0 * sind(az_deg)
		north_step = 10_000.0 * cosd(az_deg)
		dest_lat, dest_lon = enu_to_geodetic(Float64(ellipsoid_lat_deg), 139.98, east_step, north_step)
		dist_hav = haversine_meters(Float64(ellipsoid_lat_deg), 139.98, dest_lat, dest_lon)
		dist_vin = vincenty_meters(Float64(ellipsoid_lat_deg), 139.98, dest_lat, dest_lon)
		push!(haversine_bias_pct, 100.0 * (dist_hav - dist_vin) / max(dist_vin, 1e-6))
	end

	# 3C: Two-finger pinch-rotate complex similarity q = (f'_2 - f'_1) / (f_2 - f_1)
	finger_1_start = ComplexF64(140.0, 210.0)
	finger_2_start = ComplexF64(280.0, 170.0)
	pinch_factor = Float64(pinch_zoom_scale) * cis(deg2rad(Float64(pinch_twist_deg)))
	finger_1_end = finger_1_start + ComplexF64(Float64(pinch_drag_px), -0.4 * Float64(pinch_drag_px))
	finger_2_end = finger_1_end + pinch_factor * (finger_2_start - finger_1_start)
	recovered_q = (finger_2_end - finger_1_end) / (finger_2_start - finger_1_start)

	board_outline = ComplexF64[60+60im, 340+60im, 340+280im, 60+280im, 60+60im]
	board_trail = [ComplexF64(90 + 210 * t, 230 - 110 * sin(pi * t)) for t in range(0.0, 1.0; length=40)]
	board_outline_moved = [finger_1_end + recovered_q * (pt - finger_1_start) for pt in board_outline]
	board_trail_moved = [finger_1_end + recovered_q * (pt - finger_1_start) for pt in board_trail]

	panel_tangent = plot(
		map_scales_km,
		spherical_gamma_errors_m;
		lw = 2.5,
		color = :crimson,
		label = "Flat γ = cos(φ̄) error (m)",
		xlabel = "Map side length L (km)",
		ylabel = "Corner position error vs. WGS84 (m)",
		title = "Tangent-Plane Error at φ̄ = $(ellipsoid_lat_deg)°N (N/M = $(round(nm_ratio; digits=5)))",
	)
	plot!(panel_tangent, map_scales_km, ellipsoidal_gamma_errors_m; lw=2.5, color=:teal, ls=:dash, label="Ellipsoidal γ = cos(φ̄)·(N/M) error (m)")

	panel_hav = plot(
		azimuths_deg,
		haversine_bias_pct;
		lw = 2.5,
		color = :darkorange,
		xlabel = "Bearing (0°=N, 90°=E, 180°=S)",
		ylabel = "(Haversine − Vincenty) / Vincenty (%)",
		title = "Haversine vs. Vincenty Bias (10 km @ $(ellipsoid_lat_deg)°N)",
		label = "Relative error (%)",
	)
	hline!(panel_hav, [0.0]; color=:gray, ls=:dot, label=false)

	panel_pinch = plot(
		real.(board_outline),
		imag.(board_outline);
		lw = 1.6,
		ls = :dash,
		color = :gray,
		aspect_ratio = :equal,
		xlabel = "screen x (px)",
		ylabel = "screen y (px)",
		title = "Pinch-Rotate q = $(round(abs(recovered_q); digits=2))·exp(i·$(round(rad2deg(angle(recovered_q)); digits=1))°)",
		label = "Before gesture",
	)
	plot!(panel_pinch, real.(board_trail), imag.(board_trail); lw=2, color=:silver, label=false)
	plot!(panel_pinch, real.(board_outline_moved), imag.(board_outline_moved); lw=2.2, color=:navy, label="After gesture")
	plot!(panel_pinch, real.(board_trail_moved), imag.(board_trail_moved); lw=2.8, color=:darkorange, label="Moved trail")
	scatter!(panel_pinch, [real(finger_1_start), real(finger_2_start)], [imag(finger_1_start), imag(finger_2_start)]; color=:gray, markersize=6, label="Fingers start")
	scatter!(panel_pinch, [real(finger_1_end), real(finger_2_end)], [imag(finger_1_end), imag(finger_2_end)]; color=[colorant"#10B981", :cyan], markersize=7, markerstrokecolor=:black, label="Fingers end (glued!)")

	plot(panel_tangent, panel_hav, panel_pinch; layout=(1, 3), size=(1020, 340))
end

# ╔═╡ 10000001-0001-4000-8000-000000000017
md"""
**Takeaways & Cross-References:**
- At **4 km** town-map scale and Tokyo latitude (``35^\circ\text{N}``), plain ``\gamma = \cos\bar\phi`` stays within a few metres while avoiding any ellipsoid lookup—matching §8.2 of `docs/TRAILGRAPH_GUIDE.md`.
- On oblique panoramas like Togakushi, moving from Rung 1 (**Similarity**) to Rung 4 (**Hartley Homography + Thin-Plate Spline**) drives pin error to **0.00 px** while keeping Newton inversion convergent in ~3–5 iterations (§7.3–§7.4).
- Next up: open [`02_computer_vision_pipeline.jl`](02_computer_vision_pipeline.jl) to explore how TrailGraph turns photo pixels into clean trail skeletons!"""

# ╔═╡ Cell order:
# ╠═10000001-0001-4000-8000-000000000001
# ╟─10000001-0001-4000-8000-000000000002
# ╟─10000001-0001-4000-8000-000000000003
# ╠═10000001-0001-4000-8000-000000000004
# ╟─10000001-0001-4000-8000-000000000005
# ╠═10000001-0001-4000-8000-000000000006
# ╟─10000001-0001-4000-8000-000000000007
# ╟─10000001-0001-4000-8000-000000000008
# ╠═10000001-0001-4000-8000-000000000009
# ╟─10000001-0001-4000-8000-000000000010
# ╠═10000001-0001-4000-8000-000000000011
# ╟─10000001-0001-4000-8000-000000000012
# ╟─10000001-0001-4000-8000-000000000013
# ╠═10000001-0001-4000-8000-000000000014
# ╟─10000001-0001-4000-8000-000000000015
# ╠═10000001-0001-4000-8000-000000000016
# ╟─10000001-0001-4000-8000-000000000017
