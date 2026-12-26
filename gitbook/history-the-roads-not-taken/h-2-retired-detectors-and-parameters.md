# H.2 Retired detectors and parameters

| Then | Now | Why it changed |
| :----------------------------------- | :--------------- | :-------------- |
| **`detect_snowy_pine_trees`**: forest flagged where lightness standard deviation $\sigma_{L^*} \ge 8$, blue shadow bias $\bar b^* < -2$, a snow-plus-shadow texture mix, dilated weak-ridge density $\ge 0.025$ and coherence $< 0.72$; its box-blur variance $E[L^2] - E[L]^2$ was clamped at 0 before the square root (a guard against `-0.0` and `NaN` from cancellation) | removed; a generic tree mask (density > 0.13, coherence < 0.58, §13.3) exists but is **off by default** | ski maps now use colour classes (§12.3), not ridges; the snowy-pine rule was tuned to one panorama |
| **`compute_ski_priors`**: on wide coloured ribbons (half-width ≥ 4 px, chamfer EDT ≥ 12), boundary pixels with EDT ≤ 6 were suppressed (against double-edge ridges) and a synthetic spine injected where EDT / local max EDT ≥ 0.72 | removed; `ribbon_mask` comes from `ski_runs` | the ribbon's medial axis now comes from thinning the run mask itself |
| ridge magnitude $\sigma^2\max(0, \pm\lambda_1)$ with sign by polarity, **maximum over channels** | $\sigma^2|\lambda_1|\max(0, 1 - |\lambda_2|/|\lambda_1|)$, **root-sum-of-squares** over channels (§13.1) | the anisotropy factor rejects blobs; RSS counts weak edges present in two channels |
| CFAR $R/\max(\mu_R, \text{floor})$ | $s/(\mu_s + \text{floor})$, floor 2.0 (§13.2) | the sum is smooth where $\mu \approx$ floor; the max had a kink |
| NMS by **bilinear interpolation** of the neighbours along $\mathbf{v}_1$ | the neighbours at the **rounded** normal direction, on the raw strength | cheaper and equally stable at one-pixel crest width |
| VLM budget ≤ 90 s per request | 240 s (`DEFAULT_VLM_TIMEOUT_SECONDS`) | label strips and a 12B model on a laptop GPU |
| the phone waits 330 s for a scan | background scan jobs (§22.4) | ski boards on a phone take up to 327 s |
| Smart Search chips: grades and path types (`easy`, `trail`, `step-free`) | the map's own places (§20.1) | grade words meant nothing on a city map |
| a `Step-free` toggle in the top row | the GPS information button; step-free is a Smart Search filter | the toggle was rarely used and crowded the row |
