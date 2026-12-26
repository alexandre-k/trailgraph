# 16. CV, VLM, or both

### 16.1 What each is good at

| | classical CV | vision-language model (VLM) |
| :--------- | :--------------------- | :--------------------------------- |
| finds paths | yes, pixel-accurate | badly: coarse polylines, invented shortcuts |
| finds places | as *boxes*: labels, badges, pictograms | yes, but positions tens to hundreds of px off, often on a guessed grid |
| reads text | no | yes, Japanese included, when the text is large |
| runs offline | always | only with a reachable model server |
| cost | milliseconds to seconds | 20–60 s per request on a local GPU |

TrailGraph's answer is a **hybrid**: positions from the image, reading from the VLM. A small local model (the default is `gemma-3-12b-it-Q4_K_M`, served by llama-server at the address in `DEFAULT_VLM_URL`, `src/plan.rs`) reads Japanese labels well when it sees them large, but cannot localize them: asked for `[x, y]` over a whole signboard, it returns coarse, often grid-shaped guesses and invents labels it cannot read.

### 16.2 Label strips (`src/map_labels.rs`)

1. **Label boxes.** Inside the map's label area, label ink is dark and near-neutral relative to its surroundings. Glyph-sized ink components are grouped into words by a dilation of about one glyph gap; each word's bounding box is a candidate label. Sizes scale with the image (reference: 1024 px longer side).
2. **Strips.** Candidates are cropped with context, enlarged, and stacked into strips of six numbered rows, 896 px wide: one VLM image tile. One row per crop keeps the answers aligned with the rows; a free-form contact sheet did not (Gemma renumbered and skipped cells).
3. **Reading.** Each strip is one request returning `{"rows": [{"row", "text", "name_en", "category"}]}`; rows without legible text come back empty and are dropped. Each POI is placed at the centre of its label box: exactly where the text is.

Ski maps add two more strip passes: **pictograms** (`read_pictograms`, one word from a fixed list per row: toilet, restaurant, first aid, parking, lift station…) and **run badges** (`read_ski_badges`, the number on each badge). On a park board the label-first approach gave 25 routable POIs where the whole-image prompt gave 8–10. Every strip is one request, which is why a ski board on a phone takes minutes, and why scans run as background jobs (§22.4).

### 16.3 One coordinate space per reply

When the VLM *is* asked for positions (the whole-image plan, Refresh VLM), `detect_coord_space` picks one space for all points of the reply (§4), never mixing $[0, 1]$ floats and $[0, 1000]$ integers point by point; ambiguous single values are the classic way to get half the places in the top-left corner.

![VLM sanitizing. Left: `sanitize_plan_pois` drops POIs on a regular lattice of guessed positions, POIs outside the map artwork and duplicate labels. Right: `detect_coord_space` decides one coordinate space per reply.](../assets/vlm_sanitize.png)

### 16.4 Sanitizing what comes back

`sanitize_plan_pois` (`src/plan.rs`) removes three kinds of fabrication from POIs in UV space:

- **Lattices.** A model that cannot localize often places POIs on a regular grid. POIs whose coordinates fall on a few shared lattice lines (within 0.002 UV), with a regular step that may skip up to 4 steps between occupied columns or rows, are dropped (`grid_pattern`). The skip tolerance came from Niseko, where Refresh VLM read the stretched rectified PNG and produced a grid of park words with one column missing, which escaped the first detector.
- **Outside the map.** POIs outside the detected artwork (title banner, tables, margins) are dropped when a map region was found (`outside_map`).
- **Duplicates.** Same-name POIs closer than 0.03 UV are one place; fragmentary labels are merged (`duplicates`).

The counts come back in the scan reply, and the scan sheet shows them ("10 VLM POIs dropped (1 outside the map, 8 on a guessed grid, 1 duplicates)").

### 16.5 War story: `<think>` blocks inside JSON

Modern open-weight models often "think out loud" before answering: a `<think> … </think>` section, then the JSON. Worse, the thinking frequently *drafts* the answer, braces and all: `<think>The first label might be {"name": "Lodge"... no, that is the toilet</think>{"pois": [...]}`. Any parser that takes "the first `{`" now parses the draft.

TrailGraph's defence is layered, and honest about its limits:

1. **Don't let it think.** Every request carries `"reasoning": {"effort": "none"}` (`VLM_REASONING_EFFORT` in `src/plan.rs`), and the temperature is 0.1. With llama-server and Gemma 3 this produces bare JSON.
2. **Take the first *balanced* object.** `parse_json_payload` strips Markdown code fences, then `extract_first_json_object` scans from the first `{` counting brace depth while respecting strings and escapes, and parses the first complete object. Prose before or after the JSON is ignored.
3. **Repair truncation.** Replies are capped at 2048 tokens; a long POI list can stop mid-object. `repair_truncated_json` walks the text with an explicit **LIFO stack** of open delimiters and string state, remembers the last safe checkpoint after a complete value, cuts there, and closes the open delimiters in reverse order.
4. **Salvage complete objects.** If that still fails, `recover_complete_poi_objects` collects every complete `{…}` POI object it can find and returns `{"pois": [...]}`.

What is *not* there is a `<think>` stripper: if a model ignores `effort: none` and drafts braces in its thinking, step 2 parses the draft (and it usually fails validation, after which steps 3–4 salvage what they can). Stripping `<think>…</think>` before step 2 is the obvious hardening if a reasoning model becomes the default.

> **Under the Hood.** Coordinate parsing accepts `x`/`y` keys or `coords` / `xy` / `position` arrays (`extract_raw_xy_from_entry`). A VLM failure never passes silently: a reply whose stages were on but whose `vlm_status` is not `live` or `fixture` (for example `offline_cv_only`) is reported in the scan sheet and status line as "saved CV-only · … VLM failed on the backend" and logged with `console.error`; History cards mark it "VLM failed · CV only". The standalone scan names the endpoint in its errors ("VLM endpoint unreachable at …", "returned HTTP 500", "replied without usable JSON").

{% hint style="warning" %}
**Chapter 16 Workshop — Hybrid CV+VLM & Defensive JSON Parsing! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Why does TrailGraph crop candidate labels with classical CV and pack 6 numbered crops into a strip (`src/map_labels.rs`) instead of sending the whole signboard to the VLM and asking *"where are all the trails and places?"*
- **Level 2 — Field Practice (Intermediate):** A VLM hits its 2048-token cap mid-word and outputs:
  ```json
  {"pois": [{"name": "Lodge", "x": 240, "y": 430}, {"name": "Toil
  ```
  Trace `repair_truncated_json`'s LIFO delimiter stack at the last complete POI object (`"Lodge"`), and write out the exact repaired JSON!
- **Level 3 — Deep Dive (Difficult):** Suppose a reasoning VLM ignores `"effort": "none"` and emits:
  `<think>Maybe {"name": "Fake"}? No, wait.</think>{"pois": [{"name": "Lodge"}]}`
  What does `extract_first_json_object` currently grab, why did the Niseko lattice detector need a 4-step skip tolerance, and what single pre-processing step would harden the parser against `<think>` blocks?
{% endhint %}

{% hint style="success" %}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  Classical CV gives **pixel-exact positions** (and runs offline in seconds), while a local 12B VLM excels at **reading enlarged text** (including Japanese kanji) but guesses noisy, grid-like coordinates over a full image. Combining CV boxes + VLM strip reading plays to each tool's strength (jumping from 8–10 POIs to 25 routable POIs on park boards!).
  *Why it matters in TrailGraph:* Best of both worlds without hallucinated coordinates.

- **Level 2 (Field Practice):**
  Up to the end of `{"name": "Lodge", "x": 240, "y": 430}`, the open delimiters on the LIFO stack are `['{', '[']` (top = `'['`). Truncating there and popping in reverse appends `]` then `}`, producing valid JSON:
  ```json
  {"pois": [{"name": "Lodge", "x": 240, "y": 430}]}
  ```
  *Why it matters in TrailGraph:* Salvages dozens of valid POIs instead of throwing away a 2-minute VLM inference!

- **Level 3 (Deep Dive):**
  1. Because `extract_first_json_object` scans from the first `{`, it grabs the draft `{"name": "Fake"}` inside `<think>` (which fails schema validation, falling back to `recover_complete_poi_objects`).
  2. On Niseko's stretched rectified PNG, the VLM hallucinated a fake grid of park words with one empty column in the middle; allowing up to 4 skipped lattice steps catches incomplete hallucinated grids too.
  3. Stripping everything between `<think>` and `</think>` *before* brace scanning completely immunizes the parser against reasoning traces.
  *Why it matters in TrailGraph:* Real-world LLM integration is 90% defensive engineering!
{% endhint %}

{% hint style="info" %}
**Try It Live in Julia — `notebooks/02_computer_vision_pipeline.jl` (Part III Lab):**
Run TrailGraph's vision stages interactively on real map crops (`maps/tokyo.jpg`, `maps/park.jpg`, `maps/ski.jpg`): test sRGB vs. CIE $L^*a^*b^*$ shadow invariance and the $t_0 = (6/29)^3$ transfer ramp, sweep Otsu's between-class variance on local $\Delta E$, slide $k$ in the Tokyo White-Road Rule ($W = L^* - k C^*$), step through the 6-scale Hessian ridge pyramid ($\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$) with 3-pass box blurs, CFAR, and orientation coherence, and compare Chamfer 3-4 vs. exact Euclidean EDT, Zhang–Suen vs. priority thinning, RDP ($\epsilon$), and Dijkstra + Kruskal gap bridging!
{% endhint %}
