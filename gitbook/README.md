# TrailGraph: The Complete Guide

*From a photo of a signboard to turn-by-turn directions: geometry, vision, graphs and GNSS, with every derivation shown.*

This is the one document about how TrailGraph works. It replaces the five earlier notes: `transposition-math.md`, `MATH_FOR_10YO.md`, `MATH_FOR_DEVELOPERS.md`, `MATH_FOR_UNDERGRAD.md` and `skeleton.md`. Everything they said is here. Where the code has moved on since they were written, the guide describes the code as it is today and records what changed in the [History](#history-the-roads-not-taken) chapter, so nothing is silently lost. [`ARCHITECTURE.md`](../ARCHITECTURE.md) remains the module-by-module reference and [`STATUS.md`](../STATUS.md) the dated change log; this guide explains *why* the modules do what they do.

## How to read this guide

You can read this book straight through from cover to cover, or jump directly to the chapter you need. **Zero prior background in linear algebra, complex numbers, computer vision, graph theory, or geodesy is assumed**: every technical word, Greek letter, hat, bar, and bracket is unpacked in plain English the very first time it appears.

To keep the book effortless to navigate, six color-coded callout boxes and dark-themed code panels act as visual signposts:

{% hint style="info" %}
**Blue Concept Boxes (`conceptbox`).** Plain-English mental models, etymologies, and everyday metaphors (rubber bands, speed bumps, chess kings, onions) *before* any equation appears.
{% endhint %}

{% hint style="info" %}
**Amber Symbol Decoders (`symbolbox`).** Line-by-line translations of every bar ($\bar z$), wave ($\tilde{\mathbf{x}}$), hat ($\hat{\mathbf{u}}$), double bar ($\|\mathbf{v}\|_2$), Greek letter, and operator right beside the equation that introduces it.
{% endhint %}

{% hint style="success" %}
**Sage History Boxes (`storybox`).** The human stories, happy accidents, and cartographic dramas behind the formulas—from 15th-century Florentine painters to 1956 Amsterdam coffee breaks.
{% endhint %}

{% hint style="info" %}
**Parchment Pioneer Plates (`profilebox`).** Illustrated portrait plates and mini-biographies of the mathematicians, cartographers, and computer scientists whose ideas power TrailGraph.
{% endhint %}

{% hint style="warning" %}
**Lavender 3-Tier Chapter Workshops (`exercisebox`).** Hands-on *Head First*-style "Sharpen Your Pencil" workouts at the end of every chapter, progressing from **Level 1 — Warm-Up (Simple)** to **Level 2 — Field Practice (Intermediate)** to **Level 3 — Deep Dive (Difficult)** to build real fluency without reader fatigue.
{% endhint %}

{% hint style="success" %}
**Teal Worked Solutions (`solutionbox`).** Every single exercise across all three difficulty levels is followed immediately by a complete, line-by-line worked solution showing every intermediate number, unit conversion, and *"Why it matters in TrailGraph"* takeaway.
{% endhint %}

All Rust, JavaScript, SQL/Cypher, and shell snippets are rendered in a **Visual Studio Code Dark+ (`#1E1E1E`)** theme so code stands out cleanly from prose. In addition, the original three depth markers remain intact:

> **The Big Picture.** Plain words, no formulas. If you have ever stretched a sticker over a globe, you can follow these. Read only these boxes and you will still know how a photo turns into directions.

> **Under the Hood.** For developers: the function that does it, the file it lives in, the constant that tunes it, and the bug that taught us why.

> **The Math Room.** Dedicated `### Math Room` subsections written gently for a curious reader who wants every algebraic step, custom illustration, worked numerical example, Rust snippet from the repo, fully solved exercises, and ideas for future research. Skip them freely; nothing outside a Math Room depends on reading it.

Between the callouts the main text keeps one level: precise, with formulas where they are shorter than words.

Ten **war stories** recount bugs that shaped the design: the pinch-zoom drift (§9.4), tile seams under rotation (§9.5), `<think>` blocks inside JSON (§16.5), the two-minute Cypher query freeze (§17.3), why nested maps broke RelateDB 1.5 (§17.4), the `UNWIND` full-scan cliff (§17.5), the ghost file lock (§17.6), the missing Japanese POIs (§20.1), the offline Android phone (§22.3), and the 330-second scan (§22.4).

{% hint style="info" %}
**Try It Live in Julia (`notebooks/`):** Every mathematical model, computer-vision filter, RelateDB Cypher pattern, and GNSS uncertainty circle in Parts II–VI has an interactive companion [Pluto.jl](https://plutojl.org/) notebook (`notebooks/01_geometry_and_rectification.jl` through `notebooks/04_gnss_and_uncertainty.jl`) running on real repository maps (`maps/`) and a safe read-only `/tmp/` copy of `demo/trailgraph-20261211-1333.rl`. Launch the whole lab with `julia --project=notebooks -e 'using Pluto; Pluto.run()'` (see Appendix A.6 and `notebooks/README.md`).
{% endhint %}

### Conventions

| Symbol | Meaning |
| :--------------- | :------------------------------------------------- |
| $(x, y)$ or $(u, v)$ | image pixel coordinates: origin top-left, $x$ right, $y$ **down** |
| $z = x - i\,y$ | the same pixel as a complex number with the imaginary axis pointing **up** |
| $\phi,\ \lambda$ | latitude and longitude in degrees (WGS84), positive north and east |
| $\gamma$ | longitude scale, $\cos\bar\phi$ of the anchors' mean latitude |
| $w = \gamma\lambda + i\,\phi$ | a GPS position on the local tangent plane, as a complex number |
| $c,\ b$ | the similarity's complex factor (scale·rotation) and translation |
| $L^*, a^*, b^*$ | CIE Lab lightness and colour axes; $C^* = \sqrt{a^{*2} + b^{*2}}$ is chroma |
| $\sigma$ | a standard deviation (per axis unless said otherwise), or a blur scale in Chapter 13 |

Distances on the ground are in metres, on the image in pixels (px). "Work image" means the photo after it is shrunk to at most 1280 px on its longer side (`max_processing_side`; `ANALYSIS_MAX_SIDE` on the phone). File references such as `src/rectify.rs` or `web/js/coord-math.js` are relative to the repository root; a function is named as `module::function` in Rust and plainly in JavaScript.
