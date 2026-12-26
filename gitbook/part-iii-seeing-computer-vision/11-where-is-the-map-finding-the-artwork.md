# 11. Where is the map? Finding the artwork

A park signboard is a coloured map on a grey or white board, next to a title banner, a compass, notes and facility tables printed in the same dark ink as the map's labels. Anything that reads the photo must stay inside the artwork, or the title's glyphs become roads and the table rows become places. `src/map_region.rs` (`detect_map_region`, ported to `web/js/map-region.js` as `detectMapRegion` with the same parameters) finds it:

1. **Fill pixels** are clearly chromatic (chroma above an Otsu threshold, floored) and not dark.
2. A **morphological closing** with a Euclidean distance transform, radius about 3 % of the longer side, joins fills separated by paths, plazas and narrow gaps; enclosed holes (lawns, plazas, labels) are filled; components under 1 % of the image or under a quarter of the largest are dropped.
3. **Acceptance**, all required: the region covers 15–85 % of the image; it is mostly fill; the **mean fill is clearly coloured**, chroma $\ge 12$ (`min_mean_fill_chroma`); its hue is green or teal (100–235°); and its surround is near-neutral (chroma < 6).
4. `label_area` widens the artwork by a margin, so labels printed just outside the fill (area names, entrances) still count as inside, while the title and tables further away do not.

**Why the chroma test exists (a war story in miniature).** The Monzen-nakachō board has small green parks, blue canals and cream blocks scattered over it. Averaged, they make a near-grey "fill" of chroma 8.5 with a green-ish hue, and the board passed every other test: the town map was accepted as a park signboard, and the park walkway extractor (which looks for *unpainted* pixels in a coloured fill) replaced the road extractor. Real park fills average chroma 15–17. Requiring 12 rejects the town map and keeps every park board (`tests/park_signboard.rs`: park boards detected; town, ski and station maps rejected).

{% hint style="info" %}
**Core Concept: Hysteresis Thresholding (Lighting a Fuse!).**
Both `park_paths.rs` (§12.2) and `trace.rs` (§14.4) use **hysteresis** (two thresholds: a strict *high* bar and a generous *low* bar). Imagine trying to detect a trail that starts bold and crisp, then fades slightly under a tree shadow:
- A single **high** threshold breaks the trail in the shadow.
- A single **low** threshold catches the shadow, *and* sprinkles thousands of noise specks across the empty snow.
- **Hysteresis** sparks a fire only at **high-confidence seed pixels** (`>= hi`), then lets the fire spread into neighbouring **medium-confidence pixels** (`>= lo`) *only if they touch the burning trail*! Isolated noise specks in the snow never catch fire because no seed touches them.
{% endhint %}
