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

# ╔═╡ 20000001-0001-4000-8000-000000000001
begin
	using Pkg
	Pkg.activate(@__DIR__)
	using PlutoUI
	using Plots
	using FileIO
	using ImageIO
	using ImageCore
	using ImageTransformations
	using Colors
	using DataStructures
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
	const REPO_ROOT_CV = normpath(joinpath(@__DIR__, ".."))
	const LAB_LINEAR_THRESHOLD = (6.0 / 29.0)^3 # 0.00885645...
	nothing
end

# ╔═╡ 20000001-0001-4000-8000-000000000002
md"""
# Notebook 02 — Computer Vision Pipeline: From Signboard Paint to Clean Trail Skeletons

**Companion to [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md) — Part III (Chapters 10–16)**

How does TrailGraph look at a dim photograph of a Tokyo station map, a park board, or a ski panorama and extract crisp, routable road centrelines without turning kanji text or circular trail badges into fake roads? Explore every stage interactively on **real repository map photos** (`maps/tokyo.jpg`, `maps/park.jpg`, `maps/ski.jpg`):

1. **sRGB ``\to`` CIE ``L^*a^*b^*``, Otsu & the Tokyo White-Road Rule (§10–§12):** Test shadow invariance, inspect the ``t_0 = (6/29)^3`` transfer ramp, sweep **Otsu's between-class variance** on local ``\Delta E`` histograms, and tune ``W = L^* - k C^*`` live on real signboard crops.
2. **6-Scale Hessian Ridge Pyramid, 3-Pass Box Blur & CFAR (§13):** Compare 1-, 2-, and 3-pass box blurs against true Gaussians across ``\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}``, toggle Hessian line-ness blob suppression ``\max(0, 1 - |\lambda_2|/|\lambda_1|)``, tune Cold War **CFAR** normalization ``s / (\mu_s + \text{floor})``, and inspect doubled-angle **orientation coherence** ``\text{coh} \in [0, 1]``.
3. **Distance Transforms, Thinning, RDP & Geodesic Gap Bridging (§14–§15):** Compare **Chamfer 3-4** vs. exact **Euclidean EDT**, **Zhang–Suen** vs. **priority-ordered simple-point thinning**, interactive **Ramer–Douglas–Peucker** (``\epsilon``), and **Dijkstra + Kruskal Union-Find** bridging across printed text labels!"""

# ╔═╡ 20000001-0001-4000-8000-000000000003
md"""
---
## Section 1. sRGB ``\to`` CIE ``L^*a^*b^*``, Otsu Thresholding & the Tokyo White-Road Rule (§10–§12)

TrailGraph converts every sRGB pixel into **CIE ``L^*a^*b^*``** (`srgb_to_lab` in `src/classical.rs`) so lightness ``L^* \in [0, 100]`` separates cleanly from colour axes ``(a^*, b^*)`` and chroma ``C^* = \sqrt{a^{*2} + b^{*2}}``. Near pure black, the cube root ``t^{1/3}`` has infinite slope, so CIE splices a tangent linear ramp below ``t_0 = (6/29)^3 \approx 0.008856``:

```math
f(t) = \begin{cases} t^{1/3}, & t > t_0,\\ \tfrac{1}{3}\!\left(\tfrac{29}{6}\right)^2 t + \tfrac{4}{29} \approx 7.787\,t + \tfrac{16}{116}, & t \le t_0. \end{cases}
```

On dim Tokyo station maps (`maps/tokyo.jpg`), white streets (``L^* \approx 82, C^* \approx 2``) are barely lighter than cream city blocks (``L^* \approx 78, C^* \approx 8``). Defining **whiteness** ``W = L^* - k C^*`` (``k = 1.5``) rewards *losing tint* as well as gaining lightness—turning a tiny ``+4\,L^*`` step into a crisp ``+13.5`` whiteness jump while Rule 2 (``C^*_{\text{ref}} > 5.5``) prevents false white roads on neutral paper!

> **Try This!** Select **`Tokyo station (maps/tokyo.jpg)`** below and slide `k` from `0.0` (lightness only) up to `1.5`: watch the white streets between cream blocks pop cleanly out of the noise! Then switch to **`Gyoda Park (maps/park.jpg)`** and lower `min_ref_chroma` below `3.5` to see why Rule 2 (`> 5.5`) saves plain paper from glare!"""

# ╔═╡ 20000001-0001-4000-8000-000000000004
begin
	@inline function srgb_channel_to_linear(channel_01::Float64)::Float64
		return channel_01 <= 0.04045 ? (channel_01 / 12.92) : ((channel_01 + 0.055) / 1.055)^2.4
	end

	@inline function lab_transfer_fn(ratio::Float64)::Float64
		return ratio > 0.008856 ? cbrt(ratio) : (7.787 * ratio + 16.0 / 116.0)
	end

	function srgb_to_lab_exact(red_01::Float64, green_01::Float64, blue_01::Float64)::NTuple{3, Float64}
		lin_r = srgb_channel_to_linear(red_01)
		lin_g = srgb_channel_to_linear(green_01)
		lin_b = srgb_channel_to_linear(blue_01)
		# D65 matrix identical to src/classical.rs
		x_norm = (0.4124 * lin_r + 0.3576 * lin_g + 0.1805 * lin_b) / 0.95047
		y_norm = (0.2126 * lin_r + 0.7152 * lin_g + 0.0722 * lin_b) / 1.00000
		z_norm = (0.0193 * lin_r + 0.1192 * lin_g + 0.9505 * lin_b) / 1.08883
		fx = lab_transfer_fn(x_norm)
		fy = lab_transfer_fn(y_norm)
		fz = lab_transfer_fn(z_norm)
		return (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
	end

	function image_to_lab_planes(rgb_img)
		height, width = size(rgb_img)
		plane_l = Matrix{Float64}(undef, height, width)
		plane_a = Matrix{Float64}(undef, height, width)
		plane_b = Matrix{Float64}(undef, height, width)
		for row in 1:height, col in 1:width
			pixel = RGB{Float64}(rgb_img[row, col])
			l_val, a_val, b_val = srgb_to_lab_exact(pixel.r, pixel.g, pixel.b)
			plane_l[row, col] = l_val
			plane_a[row, col] = a_val
			plane_b[row, col] = b_val
		end
		return (L = plane_l, a = plane_a, b = plane_b)
	end

	# O(1)-per-pixel separable box blur matching src/classical.rs::box_blur
	function separable_box_blur(input::Matrix{Float64}, radius::Int)::Matrix{Float64}
		height, width = size(input)
		radius <= 0 && return copy(input)
		horiz = Matrix{Float64}(undef, height, width)
		kernel_len = Float64(2 * radius + 1)
		for row in 1:height
			acc = input[row, 1] * radius
			for offset in 0:radius
				acc += input[row, min(width, 1 + offset)]
			end
			for col in 1:width
				horiz[row, col] = acc / kernel_len
				enter_col = min(width, col + radius + 1)
				leave_col = max(1, col - radius)
				acc += input[row, enter_col] - input[row, leave_col]
			end
		end
		output = Matrix{Float64}(undef, height, width)
		for col in 1:width
			acc = horiz[1, col] * radius
			for offset in 0:radius
				acc += horiz[min(height, 1 + offset), col]
			end
			for row in 1:height
				output[row, col] = acc / kernel_len
				enter_row = min(height, row + radius + 1)
				leave_row = max(1, row - radius)
				acc += horiz[enter_row, col] - horiz[leave_row, col]
			end
		end
		return output
	end

	function three_pass_gaussian(input::Matrix{Float64}, sigma::Float64)::Tuple{Matrix{Float64}, Int, Float64}
		box_radius = max(1, round(Int, (sqrt(1.0 + 4.0 * sigma^2) - 1.0) * 0.5))
		blurred = copy(input)
		for _ in 1:3
			blurred = separable_box_blur(blurred, box_radius)
		end
		sigma_effective = sqrt(Float64(box_radius * (box_radius + 1)))
		return (blurred, box_radius, sigma_effective)
	end

	function otsu_variance_sweep(values::Vector{Float64}; bin_count::Int = 128, max_val::Float64 = 60.0)
		edges = collect(range(0.0, max_val; length=bin_count + 1))
		counts = zeros(Float64, bin_count)
		for val in values
			(val < 0.0 || val >= max_val) && continue
			bin_idx = clamp(floor(Int, val / max_val * bin_count) + 1, 1, bin_count)
			counts[bin_idx] += 1.0
		end
		total_count = sum(counts)
		bin_centers = 0.5 .* (edges[1:end-1] .+ edges[2:end])
		total_moment = sum(bin_centers .* counts)
		variances = zeros(Float64, bin_count)
		lower_count = 0.0
		lower_moment = 0.0
		best_var = -1.0
		best_idx = 1
		for idx in 1:bin_count
			lower_count += counts[idx]
			lower_moment += bin_centers[idx] * counts[idx]
			upper_count = total_count - lower_count
			if lower_count > 0.0 && upper_count > 0.0
				mean_gap = (lower_moment / lower_count) - ((total_moment - lower_moment) / upper_count)
				between_var = (lower_count / total_count) * (upper_count / total_count) * mean_gap^2
				variances[idx] = between_var
				if between_var > best_var
					best_var = between_var
					best_idx = idx
				end
			end
		end
		return (centers = bin_centers, counts = counts, variances = variances, threshold = bin_centers[best_idx])
	end

	function load_representative_crop(map_choice::String)
		if map_choice == "Tokyo station (maps/tokyo.jpg)"
			full_img = load(joinpath(REPO_ROOT_CV, "maps", "tokyo.jpg"))
			# Central district crop resized to a fast interactive 240 x 300 patch
			raw_crop = full_img[900:1800, 1400:2500]
			return imresize(raw_crop, (220, 268))
		elseif map_choice == "Gyoda Park (maps/park.jpg)"
			full_img = load(joinpath(REPO_ROOT_CV, "maps", "park.jpg"))
			raw_crop = full_img[240:740, 280:940]
			return imresize(raw_crop, (220, 268))
		else
			full_img = load(joinpath(REPO_ROOT_CV, "maps", "ski.jpg"))
			raw_crop = full_img[80:460, 80:520]
			return imresize(raw_crop, (220, 268))
		end
	end

	const CACHED_CROPS = Dict(
		"Tokyo station (maps/tokyo.jpg)" => load_representative_crop("Tokyo station (maps/tokyo.jpg)"),
		"Gyoda Park (maps/park.jpg)" => load_representative_crop("Gyoda Park (maps/park.jpg)"),
		"Ski map (maps/ski.jpg)" => load_representative_crop("Ski map (maps/ski.jpg)"),
	)
	nothing
end

# ╔═╡ 20000001-0001-4000-8000-000000000005
md"""
**Map crop:** $(@bind cv_map_choice Select(["Tokyo station (maps/tokyo.jpg)", "Gyoda Park (maps/park.jpg)", "Ski map (maps/ski.jpg)"]; default="Tokyo station (maps/tokyo.jpg)"))
  **Shadow dimming factor:** $(@bind shadow_dim_factor Slider(0.25:0.05:1.0; default=0.60, show_value=true))

**Whiteness chroma weight ``k`` (`W = L* − k·C*`):** $(@bind whiteness_k Slider(0.0:0.25:3.0; default=1.5, show_value=true))
  **Min contrast ``\Delta W``:** $(@bind whiteness_min_contrast Slider(1.0:0.5:10.0; default=4.0, show_value=true))

**Min reference chroma ``C^*_{\text{ref}}`` (Rule 2):** $(@bind min_ref_chroma Slider(0.0:0.5:10.0; default=5.5, show_value=true))
  **Min chroma drop (Rule 3):** $(@bind min_chroma_drop Slider(0.0:0.5:6.0; default=2.0, show_value=true))"""

# ╔═╡ 20000001-0001-4000-8000-000000000006
begin
	active_crop_rgb = CACHED_CROPS[cv_map_choice]
	active_lab = image_to_lab_planes(active_crop_rgb)
	crop_height, crop_width = size(active_lab.L)

	# Local paper estimate + ΔE + Otsu sweep
	bg_radius = max(8, round(Int, max(crop_height, crop_width) / 14))
	bg_l = separable_box_blur(active_lab.L, bg_radius)
	bg_a = separable_box_blur(active_lab.a, bg_radius)
	bg_b = separable_box_blur(active_lab.b, bg_radius)
	delta_e_map = sqrt.((active_lab.L .- bg_l).^2 .+ (active_lab.a .- bg_a).^2 .+ (active_lab.b .- bg_b).^2)
	otsu_res = otsu_variance_sweep(vec(delta_e_map))
	clamped_otsu_thr = clamp(otsu_res.threshold, 10.0, 22.0)

	# Tokyo White-Road Rule (§10.4): W = L* - k * C* against wide light-pixel reference
	chroma_map = hypot.(active_lab.a, active_lab.b)
	whiteness_map = active_lab.L .- Float64(whiteness_k) .* chroma_map
	ref_mask = Float64.((chroma_map .< 12.0) .& (active_lab.L .> (bg_l .- 8.0)))
	ref_weight_sum = max.(separable_box_blur(ref_mask, bg_radius), 1e-4)
	ref_whiteness = separable_box_blur(whiteness_map .* ref_mask, bg_radius) ./ ref_weight_sum
	ref_chroma = separable_box_blur(chroma_map .* ref_mask, bg_radius) ./ ref_weight_sum
	white_road_mask = (
		((whiteness_map .- ref_whiteness) .> Float64(whiteness_min_contrast)) .&
		(ref_chroma .> Float64(min_ref_chroma)) .&
		((ref_chroma .- chroma_map) .>= Float64(min_chroma_drop)) .&
		(chroma_map .< 8.0)
	)
	white_road_count = count(white_road_mask)

	# Shadow-invariance check: sunlit green ski run RGB=(0.24, 0.72, 0.34) dimmed by shadow_dim_factor
	sunlit_green_rgb = (0.24, 0.72, 0.34)
	shaded_green_rgb = sunlit_green_rgb .* Float64(shadow_dim_factor)
	grey_rock_rgb = (0.35, 0.36, 0.35)
	lab_sunlit = srgb_to_lab_exact(sunlit_green_rgb...)
	lab_shaded = srgb_to_lab_exact(shaded_green_rgb...)
	lab_rock = srgb_to_lab_exact(grey_rock_rgb...)
	rgb_dist_shadow = hypot((sunlit_green_rgb .- shaded_green_rgb)...)
	rgb_dist_rock = hypot((shaded_green_rgb .- grey_rock_rgb)...)
	lab_ab_shadow = hypot(lab_sunlit[2] - lab_shaded[2], lab_sunlit[3] - lab_shaded[3])
	lab_ab_rock = hypot(lab_shaded[2] - lab_rock[2], lab_shaded[3] - lab_rock[3])

	# Plot 1: CIE f(t) linear ramp vs cube root around t0 = (6/29)^3
	t_samples = collect(range(0.0, 0.04; length=200))
	f_exact_vals = [lab_transfer_fn(t) for t in t_samples]
	f_cbrt_vals = cbrt.(t_samples)
	panel_ramp = plot(
		t_samples,
		f_cbrt_vals;
		lw = 2.0,
		ls = :dash,
		color = :gray,
		label = "Pure t^(1/3) (infinite slope at 0!)",
		xlabel = "Linear luminance ratio t = Y / Y_n",
		ylabel = "CIE transfer f(t)",
		title = "CIE L*a*b* Transfer Ramp at t₀ = (6/29)³",
	)
	plot!(panel_ramp, t_samples, f_exact_vals; lw=2.6, color=:navy, label="CIE f(t) with linear ramp")
	vline!(panel_ramp, [LAB_LINEAR_THRESHOLD]; color=:crimson, ls=:dot, lw=1.6, label="t₀ = 0.008856")

	# Plot 2: Otsu ΔE histogram + between-class variance curve
	norm_hist = otsu_res.counts ./ max(maximum(otsu_res.counts), 1.0)
	norm_var = otsu_res.variances ./ max(maximum(otsu_res.variances), 1e-9)
	panel_otsu = plot(
		otsu_res.centers,
		norm_hist;
		seriestype = :bar,
		alpha = 0.45,
		color = :steelblue,
		linecolor = :transparent,
		label = "ΔE histogram (norm.)",
		xlabel = "Local paper colour distance ΔE",
		ylabel = "Normalized height / σ²_B",
		title = "Otsu Sweep: raw $(round(otsu_res.threshold; digits=1)) → clamped $(round(clamped_otsu_thr; digits=1))",
	)
	plot!(panel_otsu, otsu_res.centers, norm_var; lw=2.5, color=:darkorange, label="Between-class variance σ²_B(T)")
	vline!(panel_otsu, [clamped_otsu_thr]; color=:crimson, lw=2.0, ls=:dash, label="Clamped cut [10, 22]")

	# Plot 3 & 4: Real map crop vs Tokyo White-Road Rule mask
	panel_crop = plot(active_crop_rgb; title="Real Map Crop ($(crop_width)×$(crop_height))", axis=false)
	panel_white = heatmap(
		Float64.(white_road_mask);
		yflip = true,
		color = :grays,
		colorbar = false,
		axis = false,
		aspect_ratio = :equal,
		title = "White-Road Mask: $(white_road_count) px ($(round(100 * white_road_count / (crop_height * crop_width); digits=1))%)",
	)

	plot(panel_ramp, panel_otsu, panel_crop, panel_white; layout=(2, 2), size=(940, 620))
end

# ╔═╡ 20000001-0001-4000-8000-000000000007
md"""
**Shadow-Invariance Check (Green Ski Run at $(round(100 * shadow_dim_factor; digits=0))% brightness vs. Grey Rock):**
- In **sRGB**, shaded green is **$(round(rgb_dist_shadow; digits=3))** from sunlit green vs. **$(round(rgb_dist_rock; digits=3))** from grey rock ($(rgb_dist_rock < rgb_dist_shadow ? "**RGB confuses shaded green with rock!**" : "RGB separates them at this brightness")).
- In **CIE ``(a^*, b^*)`` chromaticity**, shaded green stays **$(round(lab_ab_shadow; digits=1))** Lab units from sunlit green vs. **$(round(lab_ab_rock; digits=1))** from grey rock (hue stays firmly green while only ``L^*`` drops from $(round(lab_sunlit[1]; digits=1)) to $(round(lab_shaded[1]; digits=1))).
- **White-road rule median reference chroma ``C^*_{\text{ref}}`` on this crop:** **$(round(median(ref_chroma); digits=2))** (Tokyo station cream blocks sit around `6.5` vs. `3.5` on neutral paper!)."""

# ╔═╡ 20000001-0001-4000-8000-000000000008
md"""
---
## Section 2. Six-Scale Hessian Ridge Pyramid, 3-Pass Box Blur & CFAR (§13)

TrailGraph detects trails at **six scales** ``\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}`` px (`src/classical.rs`):

1. **Fast Gaussian via 3 Box Blurs:** Choose integer radius ``r = \max\!\left(1, \operatorname{round}\!\left(\frac{\sqrt{1 + 4\sigma^2} - 1}{2}\right)\right)``. Three box passes have total variance ``r(r + 1) \approx \sigma^2`` in ``O(1)`` additions per pixel!
2. **Hessian Eigenvalues & Line-ness Filter:** At each pixel of blurred Lab channel ``I``, form ``\mathbf{H}_\sigma = \begin{bmatrix} I_{xx} & I_{xy} \\ I_{xy} & I_{yy} \end{bmatrix}`` with eigenvalues ``|\lambda_1| \ge |\lambda_2|``. Scale-normalized ridge strength is:
   ```math
s_\sigma = \sigma^2 |\lambda_1| \cdot \max\!\left(0,\; 1 - \frac{|\lambda_2|}{|\lambda_1|}\right), \qquad s = \sqrt{s_{L^*}^2 + s_{a^*}^2 + s_{b^*}^2}.
```
   A trail has ``|\lambda_1| \gg |\lambda_2|`` (factor ``\approx 1``); a round course badge has ``|\lambda_1| \approx |\lambda_2|`` (factor ``\approx 0``)!
3. **Cold War CFAR Normalization:** Divide ridge strength by its local mean plus floor: ``R_{\text{rel}} = s / (\mu_s + \text{floor})`` (default `floor = 2.0`).
4. **Doubled-Angle Orientation Coherence:** Because normal vectors ``\theta`` and ``\theta + \pi`` point across the same line, TrailGraph averages ``(\cos 2\theta, \sin 2\theta)`` locally to measure coherence ``\text{coh} \in [0, 1]`` (high on smooth trails, low inside noisy pine-tree texture).

> **Try This!** Step ``\sigma`` across ``\{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}`` on the real map crop: tiny ``\sigma = 1.2`` lights up thin kanji strokes and hairlines, while ``\sigma = 5.0\text{–}8.0`` lights up wide avenues! Toggle **Blob suppression** OFF to watch round junctions and badges flare up!"""

# ╔═╡ 20000001-0001-4000-8000-000000000009
begin
	function compute_hessian_ridge_at_scale(
		lab_planes,
		sigma::Float64;
		use_lineness_filter::Bool = true,
	)
		height, width = size(lab_planes.L)
		rss_sq = zeros(Float64, height, width)
		best_channel_strength = zeros(Float64, height, width)
		normal_angle = zeros(Float64, height, width)
		used_radius = 1
		used_sigma_eff = sigma

		for channel in (lab_planes.L, lab_planes.a, lab_planes.b)
			blurred, box_radius, sigma_eff = three_pass_gaussian(channel, sigma)
			used_radius = box_radius
			used_sigma_eff = sigma_eff
			for row in 1:height, col in 1:width
				rm1, rp1 = max(1, row - 1), min(height, row + 1)
				cm1, cp1 = max(1, col - 1), min(width, col + 1)
				center_val = blurred[row, col]
				dxx = blurred[row, cp1] + blurred[row, cm1] - 2.0 * center_val
				dyy = blurred[rp1, col] + blurred[rm1, col] - 2.0 * center_val
				dxy = 0.25 * (blurred[rp1, cp1] + blurred[rm1, cm1] - blurred[rm1, cp1] - blurred[rp1, cm1])
				half_trace = 0.5 * (dxx + dyy)
				disc = sqrt(0.25 * (dxx - dyy)^2 + dxy^2)
				eig_hi = half_trace + disc
				eig_lo = half_trace - disc
				main_eig, other_eig = abs(eig_hi) >= abs(eig_lo) ? (eig_hi, eig_lo) : (eig_lo, eig_hi)
				lineness = use_lineness_filter ? max(0.0, 1.0 - abs(other_eig) / max(abs(main_eig), 1e-6)) : 1.0
				strength = sigma^2 * abs(main_eig) * lineness
				rss_sq[row, col] += strength^2
				if strength > best_channel_strength[row, col]
					best_channel_strength[row, col] = strength
					vec_x, vec_y = abs(main_eig - dyy) >= abs(main_eig - dxx) ? (main_eig - dyy, dxy) : (dxy, main_eig - dxx)
					normal_angle[row, col] = atan(vec_y, vec_x)
				end
			end
		end
		return (
			strength = sqrt.(rss_sq),
			normal_angle = normal_angle,
			box_radius = used_radius,
			sigma_eff = used_sigma_eff,
		)
	end

	function compute_orientation_coherence(strength::Matrix{Float64}, normal_angle::Matrix{Float64}, window_radius::Int)::Matrix{Float64}
		cos_2theta = strength .* cos.(2.0 .* normal_angle)
		sin_2theta = strength .* sin.(2.0 .* normal_angle)
		sum_cos = separable_box_blur(cos_2theta, window_radius)
		sum_sin = separable_box_blur(sin_2theta, window_radius)
		sum_mag = separable_box_blur(strength, window_radius)
		return clamp.(hypot.(sum_cos, sum_sin) ./ max.(sum_mag, 1e-6), 0.0, 1.0)
	end

	function convolve_1d_box(signal::Vector{Float64}, radius::Int)::Vector{Float64}
		n = length(signal)
		out = zeros(Float64, n)
		width_inv = 1.0 / Float64(2 * radius + 1)
		for idx in 1:n
			acc = 0.0
			for offset in (-radius):radius
				j = idx + offset
				if 1 <= j <= n
					acc += signal[j]
				end
			end
			out[idx] = acc * width_inv
		end
		return out
	end
	nothing
end

# ╔═╡ 20000001-0001-4000-8000-000000000010
md"""
**Hessian blur scale ``\sigma`` (px):** $(@bind hessian_sigma Select([1.2, 2.0, 3.2, 5.0, 8.0, 12.0]; default=3.2))
  **CFAR floor:** $(@bind cfar_floor Slider(0.5:0.5:8.0; default=2.0, show_value=true))
  **Line-ness blob killer:** $(@bind enable_lineness CheckBox(default=true))"""

# ╔═╡ 20000001-0001-4000-8000-000000000011
begin
	hessian_res = compute_hessian_ridge_at_scale(active_lab, Float64(hessian_sigma); use_lineness_filter=enable_lineness)
	cfar_radius = max(6, round(Int, max(crop_height, crop_width) * 0.06))
	local_ridge_mean = separable_box_blur(hessian_res.strength, cfar_radius)
	cfar_relative = hessian_res.strength ./ (local_ridge_mean .+ Float64(cfar_floor))
	coherence_map = compute_orientation_coherence(hessian_res.strength, hessian_res.normal_angle, 7)

	# 1D kernel check: 1, 2, 3 box passes vs exact Gaussian
	half_grid = 42
	kernel_xs = collect((-half_grid):half_grid)
	impulse = zeros(Float64, length(kernel_xs))
	impulse[half_grid + 1] = 1.0
	box_pass_1 = convolve_1d_box(impulse, hessian_res.box_radius)
	box_pass_2 = convolve_1d_box(box_pass_1, hessian_res.box_radius)
	box_pass_3 = convolve_1d_box(box_pass_2, hessian_res.box_radius)
	true_gauss = exp.(-0.5 .* (kernel_xs ./ Float64(hessian_sigma)).^2) ./ (sqrt(2π) * Float64(hessian_sigma))

	panel_kernel = plot(
		kernel_xs,
		box_pass_1;
		lw = 1.6,
		ls = :dot,
		color = :gray,
		label = "1 box pass (r=$(hessian_res.box_radius))",
		xlabel = "Offset x (px)",
		ylabel = "Kernel weight",
		title = "3-Pass Box Blur (σ_eff=$(round(hessian_res.sigma_eff; digits=2))) vs. Gaussian (σ=$(hessian_sigma))",
	)
	plot!(panel_kernel, kernel_xs, box_pass_2; lw=1.8, ls=:dash, color=:steelblue, label="2 box passes (tent)")
	plot!(panel_kernel, kernel_xs, box_pass_3; lw=2.6, color=:darkorange, label="3 box passes (TrailGraph)")
	plot!(panel_kernel, kernel_xs, true_gauss; lw=2.0, color=:navy, ls=:dashdot, label="Exact Gaussian N(0, σ²)")

	panel_ridge = heatmap(
		hessian_res.strength;
		yflip = true,
		color = :inferno,
		axis = false,
		aspect_ratio = :equal,
		title = "Hessian Ridge s_σ (σ=$(hessian_sigma), line-ness=$(enable_lineness))",
	)

	panel_cfar = heatmap(
		clamp.(cfar_relative, 0.0, 5.0);
		yflip = true,
		color = :magma,
		axis = false,
		aspect_ratio = :equal,
		title = "CFAR Normalized s / (μ_s + $(cfar_floor))",
	)

	panel_coh = heatmap(
		coherence_map;
		yflip = true,
		color = :viridis,
		clims = (0.0, 1.0),
		axis = false,
		aspect_ratio = :equal,
		title = "Orientation Coherence coh ∈ [0, 1] (mean=$(round(mean(coherence_map); digits=2)))",
	)

	plot(panel_kernel, panel_ridge, panel_cfar, panel_coh; layout=(2, 2), size=(940, 620))
end

# ╔═╡ 20000001-0001-4000-8000-000000000012
md"""
---
## Section 3. Distance Transforms, Thinning, RDP & Geodesic Gap Bridging (§14–§15)

Once ink bands and ridges form a binary road mask, TrailGraph converts pixels into a clean vector graph:

1. **Chamfer 3-4 vs. Exact Euclidean EDT (§14.1):** Two linear sweeps using integer weights `3` (orthogonal) and `4` (diagonal), divided by `3`, approximate exact Euclidean distance within **5.7%**—fast enough for a smartphone CPU!
2. **Skeletonization (§14.3):** Compare **Zhang–Suen** (2-sub-iteration parallel peeling, used on the phone's `web/js/skeleton-graph.js`) against **priority-ordered simple-point thinning** (peeling boundary pixels in *ascending EDT order* so the deepest medial ridge survives, matching `src/trace.rs`).
3. **Ramer–Douglas–Peucker (§14.5):** Recursively keep only polyline vertices farther than ``\epsilon`` px from each chord (`rdp` in `src/trace.rs`).
4. **Dijkstra + Kruskal Union-Find Gap Bridging (§15):** When a text label punches a 20-pixel hole in a road, 8-neighbour geodesic Dijkstra searches from each dead end across a cost landscape (``1.0`` on ink, ``c_{\text{label}}`` across text, ``c_{\text{bg}}`` across blank canvas), and **Kruskal's Union–Find** accepts bridges within budget ``B \cdot L`` without creating bogus cycles!

> **Try This!** Slide `rdp_epsilon_px` from `0.5` to `8.0 px` to see vertex count collapse while keeping corners sharp. Then adjust `label_crossing_cost` and `canvas_crossing_cost`: at default (`2.2` vs `10.0`, budget `3.2×L`), Dijkstra bridges right through the text label (`cost = 2.2 L ≤ 3.2 L`) while safely refusing the empty-paper gap between two separate cul-de-sacs!"""

# ╔═╡ 20000001-0001-4000-8000-000000000013
begin
	# Build a crisp synthetic signboard scene: curved road split by a text label + separate cul-de-sac
	function build_morphology_scene()
		rows, cols = 90, 140
		road_mask = falses(rows, cols)
		label_mask = falses(rows, cols)
		# Main road: gentle sine curve from col 10 to col 130, thickness ~9 px
		for col in 10:130
			center_row = 36.0 + 10.0 * sin(2π * (col - 10) / 110.0)
			for row in 1:rows
				if abs(row - center_row) <= 4.5
					road_mask[row, col] = true
				end
			end
		end
		# Side spur branching down from (36, 42) to (76, 42)
		for row in 36:76, col in 38:46
			road_mask[row, col] = true
		end
		# Second disconnected cul-de-sac to the right (rows 66..74, cols 72..120) — separated by open paper!
		for row in 66:74, col in 72:120
			road_mask[row, col] = true
		end
		# Punch a 18-pixel printed label box across the main road at cols 66..83
		for row in 24:46, col in 66:83
			label_mask[row, col] = true
			road_mask[row, col] = false
		end
		return (road_mask = road_mask, label_mask = label_mask)
	end

	# Two-pass Chamfer 3-4 distance transform (§14.1, Borgefors 1986)
	function chamfer_34_edt(mask::BitMatrix)::Matrix{Float64}
		rows, cols = size(mask)
		large_val = 10_000
		dist = [mask[r, c] ? large_val : 0 for r in 1:rows, c in 1:cols]
		for r in 1:rows, c in 1:cols
			dist[r, c] == 0 && continue
			best = dist[r, c]
			r > 1 && (best = min(best, dist[r - 1, c] + 3))
			c > 1 && (best = min(best, dist[r, c - 1] + 3))
			(r > 1 && c > 1) && (best = min(best, dist[r - 1, c - 1] + 4))
			(r > 1 && c < cols) && (best = min(best, dist[r - 1, c + 1] + 4))
			dist[r, c] = best
		end
		for r in rows:-1:1, c in cols:-1:1
			dist[r, c] == 0 && continue
			best = dist[r, c]
			r < rows && (best = min(best, dist[r + 1, c] + 3))
			c < cols && (best = min(best, dist[r, c + 1] + 3))
			(r < rows && c < cols) && (best = min(best, dist[r + 1, c + 1] + 4))
			(r < rows && c > 1) && (best = min(best, dist[r + 1, c - 1] + 4))
			dist[r, c] = best
		end
		return dist ./ 3.0
	end

	# Exact Euclidean Distance Transform (separable Meijster / Felzenszwalb O(WH))
	function exact_euclidean_edt(mask::BitMatrix)::Matrix{Float64}
		rows, cols = size(mask)
		inf_val = 1e9
		# Vertical squared distance to nearest 0 pixel
		vert_sq = fill(inf_val, rows, cols)
		for c in 1:cols
			for r in 1:rows
				if !mask[r, c]
					vert_sq[r, c] = 0.0
				elseif r > 1 && vert_sq[r - 1, c] < inf_val
					vert_sq[r, c] = (sqrt(vert_sq[r - 1, c]) + 1.0)^2
				end
			end
			for r in (rows - 1):-1:1
				if mask[r, c] && vert_sq[r + 1, c] < inf_val
					cand = (sqrt(vert_sq[r + 1, c]) + 1.0)^2
					vert_sq[r, c] = min(vert_sq[r, c], cand)
				end
			end
		end
		# Exact 1D horizontal lower envelope
		edt_out = zeros(Float64, rows, cols)
		v_idx = Vector{Int}(undef, cols)
		z_bound = Vector{Float64}(undef, cols + 1)
		for r in 1:rows
			k = 1
			v_idx[1] = 1
			z_bound[1] = -Inf
			z_bound[2] = Inf
			for q in 2:cols
				fq = vert_sq[r, q]
				s = 0.0
				while true
					p = v_idx[k]
					fp = vert_sq[r, p]
					s = ((fq + q^2) - (fp + p^2)) / (2.0 * (q - p))
					if s <= z_bound[k] && k > 1
						k -= 1
					else
						break
					end
				end
				k += 1
				v_idx[k] = q
				z_bound[k] = s
				z_bound[k + 1] = Inf
			end
			k = 1
			for q in 1:cols
				while z_bound[k + 1] < q
					k += 1
				end
				p = v_idx[k]
				edt_out[r, q] = mask[r, q] ? sqrt(max(0.0, (q - p)^2 + vert_sq[r, p])) : 0.0
			end
		end
		return edt_out
	end

	# Zhang-Suen parallel thinning (§14.3, web/js/skeleton-graph.js)
	function zhang_suen_thin(mask::BitMatrix)::BitMatrix
		rows, cols = size(mask)
		img = copy(mask)
		changed = true
		while changed
			changed = false
			for sub_iter in 1:2
				to_remove = Tuple{Int, Int}[]
				for r in 2:(rows - 1), c in 2:(cols - 1)
					img[r, c] || continue
					p2 = img[r - 1, c];     p3 = img[r - 1, c + 1]
					p4 = img[r, c + 1];     p5 = img[r + 1, c + 1]
					p6 = img[r + 1, c];     p7 = img[r + 1, c - 1]
					p8 = img[r, c - 1];     p9 = img[r - 1, c - 1]
					neighbors = (p2, p3, p4, p5, p6, p7, p8, p9)
					b_count = count(neighbors)
					(b_count < 2 || b_count > 6) && continue
					transitions = 0
					for idx in 1:8
						if !neighbors[idx] && neighbors[mod1(idx + 1, 8)]
							transitions += 1
						end
					end
					transitions == 1 || continue
					if sub_iter == 1
						(p2 && p4 && p6) && continue
						(p4 && p6 && p8) && continue
					else
						(p2 && p4 && p8) && continue
						(p2 && p6 && p8) && continue
					end
					push!(to_remove, (r, c))
				end
				if !isempty(to_remove)
					changed = true
					for (r, c) in to_remove
						img[r, c] = false
					end
				end
			end
		end
		return img
	end

	# Priority-ordered simple-point thinning (ascending EDT order, matching src/trace.rs)
	function is_simple_8connected(img::BitMatrix, r::Int, c::Int)::Bool
		ring = (
			img[r - 1, c], img[r - 1, c + 1], img[r, c + 1], img[r + 1, c + 1],
			img[r + 1, c], img[r + 1, c - 1], img[r, c - 1], img[r - 1, c - 1],
		)
		fg_count = count(ring)
		fg_count <= 1 && return false # preserve endpoints
		# Count 8-connected foreground components in the 8-ring via 0->1 transitions
		# (a pixel is simple in 2D if fg has 1 8-component and bg has 1 4-component)
		has_4bg = !(ring[1] && ring[3] && ring[5] && ring[7])
		has_4bg || return false
		transitions = 0
		for idx in 1:8
			if !ring[idx] && ring[mod1(idx + 1, 8)]
				transitions += 1
			end
		end
		return transitions == 1
	end

	function priority_simple_thin(mask::BitMatrix, edt::Matrix{Float64})::BitMatrix
		rows, cols = size(mask)
		img = copy(mask)
		heap = BinaryMinHeap{Tuple{Float64, Int, Int}}()
		in_queue = falses(rows, cols)
		for r in 2:(rows - 1), c in 2:(cols - 1)
			if img[r, c] && !(img[r - 1, c] && img[r + 1, c] && img[r, c - 1] && img[r, c + 1])
				push!(heap, (edt[r, c], r, c))
				in_queue[r, c] = true
			end
		end
		while !isempty(heap)
			_, r, c = pop!(heap)
			img[r, c] || continue
			if is_simple_8connected(img, r, c)
				img[r, c] = false
				for dr in -1:1, dc in -1:1
					(dr == 0 && dc == 0) && continue
					nr, nc = r + dr, c + dc
					if 2 <= nr <= rows - 1 && 2 <= nc <= cols - 1 && img[nr, nc] && !in_queue[nr, nc]
						push!(heap, (edt[nr, nc], nr, nc))
						in_queue[nr, nc] = true
					end
				end
			end
		end
		return img
	end

	# Ramer-Douglas-Peucker polyline simplification (§14.5)
	function rdp_simplify(points::Vector{Tuple{Float64, Float64}}, epsilon::Float64)::Vector{Tuple{Float64, Float64}}
		length(points) <= 2 && return copy(points)
		p_start, p_end = points[1], points[end]
		dx = p_end[1] - p_start[1]
		dy = p_end[2] - p_start[2]
		chord_len = hypot(dx, dy)
		max_dist = -1.0
		split_idx = 2
		for idx in 2:(length(points) - 1)
			px, py = points[idx]
			dist = chord_len > 1e-9 ? abs(dy * (px - p_start[1]) - dx * (py - p_start[2])) / chord_len : hypot(px - p_start[1], py - p_start[2])
			if dist > max_dist
				max_dist = dist
				split_idx = idx
			end
		end
		if max_dist > epsilon
			left_part = rdp_simplify(points[1:split_idx], epsilon)
			right_part = rdp_simplify(points[split_idx:end], epsilon)
			return vcat(left_part[1:end-1], right_part)
		else
			return [p_start, p_end]
		end
	end

	# 8-neighbour Geodesic Dijkstra + Kruskal Union-Find gap bridging (§15)
	function geodesic_dijkstra_bridge(
		cost_grid::Matrix{Float64},
		start_rc::Tuple{Int, Int},
		goal_rc::Tuple{Int, Int},
	)
		rows, cols = size(cost_grid)
		dist = fill(Inf, rows, cols)
		parent = fill((0, 0), rows, cols)
		dist[start_rc...] = 0.0
		heap = BinaryMinHeap{Tuple{Float64, Int, Int}}()
		push!(heap, (0.0, start_rc[1], start_rc[2]))
		dirs = ((-1, 0, 1.0), (1, 0, 1.0), (0, -1, 1.0), (0, 1, 1.0), (-1, -1, sqrt(2.0)), (-1, 1, sqrt(2.0)), (1, -1, sqrt(2.0)), (1, 1, sqrt(2.0)))
		while !isempty(heap)
			cur_cost, r, c = pop!(heap)
			cur_cost > dist[r, c] + 1e-9 && continue
			(r, c) == goal_rc && break
			for (dr, dc, step_len) in dirs
				nr, nc = r + dr, c + dc
				(1 <= nr <= rows && 1 <= nc <= cols) || continue
				cand_cost = cur_cost + step_len * cost_grid[nr, nc]
				if cand_cost < dist[nr, nc]
					dist[nr, nc] = cand_cost
					parent[nr, nc] = (r, c)
					push!(heap, (cand_cost, nr, nc))
				end
			end
		end
		path = Tuple{Int, Int}[]
		cur = goal_rc
		if isfinite(dist[goal_rc...])
			while cur != (0, 0)
				push!(path, cur)
				cur == start_rc && break
				cur = parent[cur...]
			end
			reverse!(path)
		end
		return (cost = dist[goal_rc...], path = path)
	end

	struct UnionFindSet
		parent::Vector{Int}
	end
	UnionFindSet(n::Int) = UnionFindSet(collect(1:n))
	function uf_find!(uf::UnionFindSet, x::Int)::Int
		while uf.parent[x] != x
			uf.parent[x] = uf.parent[uf.parent[x]]
			x = uf.parent[x]
		end
		return x
	end
	function uf_union!(uf::UnionFindSet, a::Int, b::Int)::Bool
		ra, rb = uf_find!(uf, a), uf_find!(uf, b)
		ra == rb && return false
		uf.parent[rb] = ra
		return true
	end

	const MORPH_SCENE = build_morphology_scene()
	const SCENE_CHAMFER_EDT = chamfer_34_edt(MORPH_SCENE.road_mask)
	const SCENE_EXACT_EDT = exact_euclidean_edt(MORPH_SCENE.road_mask)
	const SCENE_SKEL_ZS = zhang_suen_thin(MORPH_SCENE.road_mask)
	const SCENE_SKEL_PRIO = priority_simple_thin(MORPH_SCENE.road_mask, SCENE_EXACT_EDT)
	nothing
end

# ╔═╡ 20000001-0001-4000-8000-000000000014
md"""
**RDP tolerance ``\epsilon`` (px):** $(@bind rdp_epsilon_px Slider(0.5:0.5:10.0; default=2.5, show_value=true))
  **Label crossing cost ``w_{\text{label}}``:** $(@bind label_cost Slider(1.0:0.4:6.0; default=2.2, show_value=true))

**Blank paper cost ``w_{\text{paper}}``:** $(@bind paper_cost Slider(2.0:1.0:15.0; default=10.0, show_value=true))
  **Bridge budget multiplier (``B \cdot L``):** $(@bind budget_mult Slider(1.5:0.2:6.0; default=3.2, show_value=true))"""

# ╔═╡ 20000001-0001-4000-8000-000000000015
begin
	# 1. Chamfer 3-4 vs Exact EDT relative error on foreground pixels
	fg_indices = findall(MORPH_SCENE.road_mask .& (SCENE_EXACT_EDT .>= 2.0))
	chamfer_rel_errors_pct = [100.0 * abs(SCENE_CHAMFER_EDT[idx] - SCENE_EXACT_EDT[idx]) / SCENE_EXACT_EDT[idx] for idx in fg_indices]
	chamfer_max_err_pct = maximum(chamfer_rel_errors_pct)
	chamfer_diff_map = abs.(SCENE_CHAMFER_EDT .- SCENE_EXACT_EDT)

	# 2. RDP simplification on the curved road spine (x = 10..130)
	dense_trail_curve = [(Float64(col), 36.0 + 10.0 * sin(2π * (col - 10) / 110.0)) for col in 10:130]
	simplified_curve = rdp_simplify(dense_trail_curve, Float64(rdp_epsilon_px))

	# 3. Geodesic Dijkstra + Kruskal Union-Find across two candidate gaps:
	#    Gap A (across printed label): comp 1 (36, 65) <-> comp 2 (31, 84)
	#    Gap B (across blank paper):   comp 1 (70, 46) <-> comp 3 (70, 72)
	rows_sc, cols_sc = size(MORPH_SCENE.road_mask)
	cost_grid = fill(Float64(paper_cost), rows_sc, cols_sc)
	for r in 1:rows_sc, c in 1:cols_sc
		if MORPH_SCENE.road_mask[r, c]
			cost_grid[r, c] = 1.0
		elseif MORPH_SCENE.label_mask[r, c]
			cost_grid[r, c] = Float64(label_cost)
		end
	end

	candidates = [
		(name = "Label gap (main road)", comp_a = 1, comp_b = 2, start_rc = (36, 65), goal_rc = (31, 84)),
		(name = "Open paper gap (cul-de-sac)", comp_a = 1, comp_b = 3, start_rc = (70, 46), goal_rc = (70, 72)),
	]
	scored_bridges = []
	for cand in candidates
		res = geodesic_dijkstra_bridge(cost_grid, cand.start_rc, cand.goal_rc)
		euclid_len = hypot(cand.goal_rc[1] - cand.start_rc[1], cand.goal_rc[2] - cand.start_rc[2])
		budget = Float64(budget_mult) * euclid_len
		push!(scored_bridges, (
			name = cand.name,
			comp_a = cand.comp_a,
			comp_b = cand.comp_b,
			cost = res.cost,
			euclid_len = euclid_len,
			budget = budget,
			within_budget = res.cost <= budget,
			path = res.path,
		))
	end
	sort!(scored_bridges; by = b -> b.cost)
	kruskal_uf = UnionFindSet(3)
	accepted_bridges = []
	for bridge in scored_bridges
		if bridge.within_budget && uf_union!(kruskal_uf, bridge.comp_a, bridge.comp_b)
			push!(accepted_bridges, bridge)
		end
	end

	# Plot 1: Exact EDT vs Chamfer 3-4 absolute error
	panel_edt = heatmap(
		SCENE_CHAMFER_EDT;
		yflip = true,
		color = :viridis,
		aspect_ratio = :equal,
		title = "Chamfer 3-4 EDT (max err vs exact = $(round(chamfer_max_err_pct; digits=1))% ≤ 5.7%)",
		xlabel = "x (px)",
		ylabel = "y (px)",
	)

	# Plot 2: Zhang-Suen vs Priority-Ordered Simple-Point Skeletons
	skel_overlay = zeros(Float64, rows_sc, cols_sc)
	skel_overlay[MORPH_SCENE.road_mask] .= 0.25
	skel_overlay[SCENE_SKEL_ZS] .= 0.65
	skel_overlay[SCENE_SKEL_PRIO] .= 1.0
	panel_skel = heatmap(
		skel_overlay;
		yflip = true,
		color = :plasma,
		colorbar = false,
		aspect_ratio = :equal,
		title = "Skeletons: Zhang–Suen ($(count(SCENE_SKEL_ZS)) px) vs. Priority ($(count(SCENE_SKEL_PRIO)) px)",
		xlabel = "x (px)",
		ylabel = "y (px)",
	)

	# Plot 3: Ramer-Douglas-Peucker simplification
	panel_rdp = plot(
		[pt[1] for pt in dense_trail_curve],
		[pt[2] for pt in dense_trail_curve];
		yflip = true,
		lw = 2.0,
		color = :silver,
		label = "Original ($(length(dense_trail_curve)) vertices)",
		xlabel = "x (px)",
		ylabel = "y (px)",
		title = "RDP (ε = $(rdp_epsilon_px) px): $(length(dense_trail_curve)) → $(length(simplified_curve)) vertices",
	)
	plot!(panel_rdp, [pt[1] for pt in simplified_curve], [pt[2] for pt in simplified_curve]; lw=2.5, color=:navy, marker=:circle, markersize=5, label="Simplified ($(length(simplified_curve)) vertices)")

	# Plot 4: Dijkstra + Kruskal gap bridging
	scene_bg = zeros(Float64, rows_sc, cols_sc)
	scene_bg[MORPH_SCENE.road_mask] .= 0.55
	scene_bg[MORPH_SCENE.label_mask] .= 0.90
	panel_bridge = heatmap(
		scene_bg;
		yflip = true,
		color = :Blues,
		colorbar = false,
		aspect_ratio = :equal,
		title = "Dijkstra + Kruskal Gap Bridging ($(length(accepted_bridges)) accepted)",
		xlabel = "x (px)",
		ylabel = "y (px)",
	)
	for bridge in scored_bridges
		isempty(bridge.path) && continue
		path_xs = [pt[2] for pt in bridge.path]
		path_ys = [pt[1] for pt in bridge.path]
		is_accepted = any(acc -> acc.name == bridge.name, accepted_bridges)
		plot!(
			panel_bridge,
			path_xs,
			path_ys;
			lw = is_accepted ? 3.2 : 2.0,
			ls = is_accepted ? :solid : :dash,
			color = is_accepted ? colorant"#10B981" : :crimson,
			label = "$(bridge.name): $(round(bridge.cost; digits=1)) / $(round(bridge.budget; digits=1)) ($(is_accepted ? "BRIDGED" : "REFUSED"))",
		)
	end

	plot(panel_edt, panel_skel, panel_rdp, panel_bridge; layout=(2, 2), size=(960, 620))
end

# ╔═╡ 20000001-0001-4000-8000-000000000016
md"""
**Takeaways & Cross-References:**
- **CIE ``L^*a^*b^*`` + Tokyo White-Road Rule (§10.4):** Combining lightness gain and chroma loss (``W = L^* - 1.5\,C^*``) with the reference-chroma gate (``C^*_{\text{ref}} > 5.5``) boosted Monzen-nakachō's extracted road network from 65 edges to 1,162 edges with zero false positives on white-paper flyers.
- **6-Scale Hessian + CFAR (§13):** 3-pass box blur gives ``O(1)``-per-pixel Gaussian smoothing, while ``\max(0, 1 - |\lambda_2|/|\lambda_1|)`` suppresses round icons and badges.
- **Next up:** Open [`03_graphs_cypher_and_routing.jl`](03_graphs_cypher_and_routing.jl) to query the real RelateDB graph in `demo/trailgraph-20261211-1333.rl`!"""

# ╔═╡ Cell order:
# ╠═20000001-0001-4000-8000-000000000001
# ╟─20000001-0001-4000-8000-000000000002
# ╟─20000001-0001-4000-8000-000000000003
# ╠═20000001-0001-4000-8000-000000000004
# ╟─20000001-0001-4000-8000-000000000005
# ╠═20000001-0001-4000-8000-000000000006
# ╟─20000001-0001-4000-8000-000000000007
# ╟─20000001-0001-4000-8000-000000000008
# ╠═20000001-0001-4000-8000-000000000009
# ╟─20000001-0001-4000-8000-000000000010
# ╠═20000001-0001-4000-8000-000000000011
# ╟─20000001-0001-4000-8000-000000000012
# ╠═20000001-0001-4000-8000-000000000013
# ╟─20000001-0001-4000-8000-000000000014
# ╠═20000001-0001-4000-8000-000000000015
# ╟─20000001-0001-4000-8000-000000000016
