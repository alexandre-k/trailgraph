---
title: "TrailGraph: The Complete Guide"
subtitle: "From a photo of a signboard to turn-by-turn directions: geometry, vision, graphs and GNSS, with every derivation shown"
geometry:
  - margin=0.85in
header-includes: |
  ```{=latex}
  \emergencystretch=3em
  \relpenalty=100
  \binoppenalty=150
  \directlua{
    luaotfload.add_fallback("notoseriffallback", {
      "Noto Serif CJK JP:mode=harf;",
      "Noto Sans CJK JP:mode=harf;",
      "Noto Sans Math:mode=harf;",
      "Noto Sans Symbols:mode=harf;",
      "Noto Sans Symbols 2:mode=harf;"
    })
    luaotfload.add_fallback("notosansfallback", {
      "Noto Sans CJK JP:mode=harf;",
      "Noto Sans Math:mode=harf;",
      "Noto Sans Symbols:mode=harf;",
      "Noto Sans Symbols 2:mode=harf;"
    })
    luaotfload.add_fallback("notomonofallback", {
      "Noto Sans Mono CJK JP:mode=harf;",
      "Noto Sans Math:mode=harf;",
      "Noto Sans Symbols:mode=harf;",
      "Noto Sans Symbols 2:mode=harf;"
    })
  }
  \setmainfont[RawFeature={fallback=notoseriffallback}]{Noto Serif}
  \setsansfont[RawFeature={fallback=notosansfallback}]{Noto Sans}
  \setmonofont[RawFeature={fallback=notomonofallback}]{Noto Sans Mono}
  \linespread{1.22}
  \setlength{\parskip}{6pt}
  \setlength{\parindent}{0pt}
  \usepackage{microtype}
  \usepackage{xurl}
  \usepackage{titlesec}
  \usepackage[most]{tcolorbox}
  \usepackage{etoolbox}
  \definecolor{headnavy}{HTML}{1B365D}
  \definecolor{headteal}{HTML}{0E5A6D}
  \definecolor{headrust}{HTML}{9B2C2C}
  \titleformat{\section}{\Large\sffamily\bfseries\color{headnavy}}{\thesection}{0.6em}{}[\vspace{3pt}{\color{headnavy}\titlerule[0.8pt]}]
  \titlespacing*{\section}{0pt}{20pt plus 4pt minus 2pt}{10pt plus 2pt}
  \titleformat{\subsection}{\large\sffamily\bfseries\color{headteal}}{\thesubsection}{0.5em}{}
  \titlespacing*{\subsection}{0pt}{16pt plus 3pt minus 2pt}{6pt plus 2pt}
  \titleformat{\subsubsection}{\normalsize\sffamily\bfseries\color{headrust}}{\thesubsubsection}{0.5em}{}
  \titlespacing*{\subsubsection}{0pt}{12pt plus 2pt minus 2pt}{4pt plus 1pt}
  \definecolor{conceptbg}{HTML}{EEF6FF}
  \definecolor{conceptbar}{HTML}{2B6CB0}
  \definecolor{symbolbg}{HTML}{FFF8EB}
  \definecolor{symbolbar}{HTML}{D97706}
  \definecolor{storybg}{HTML}{F0FAF4}
  \definecolor{storybar}{HTML}{2F855A}
  \definecolor{profilebg}{HTML}{F8F5F0}
  \definecolor{profilebar}{HTML}{7C5C3E}
  \definecolor{exercisebg}{HTML}{F3F0FF}
  \definecolor{exercisebar}{HTML}{6D28D9}
  \definecolor{solutionbg}{HTML}{F0FDFA}
  \definecolor{solutionbar}{HTML}{0F766E}
  \definecolor{vscodebg}{HTML}{1E1E1E}
  \definecolor{vscodeborder}{HTML}{3C3C3C}
  \definecolor{vscodefg}{HTML}{D4D4D4}
  \newtcolorbox{conceptbox}{
    enhanced, breakable,
    colback=conceptbg, colframe=conceptbg,
    borderline west={3.5pt}{0pt}{conceptbar},
    boxrule=0pt, arc=3pt,
    left=14pt, right=14pt, top=12pt, bottom=12pt,
    before skip=14pt, after skip=14pt,
    before upper={\tcbset{breakable=false}\setlength{\parskip}{6pt}}
  }
  \newtcolorbox{symbolbox}{
    enhanced, breakable,
    colback=symbolbg, colframe=symbolbg,
    borderline west={3.5pt}{0pt}{symbolbar},
    boxrule=0pt, arc=3pt,
    left=14pt, right=14pt, top=12pt, bottom=12pt,
    before skip=14pt, after skip=14pt,
    before upper={\tcbset{breakable=false}\setlength{\parskip}{6pt}}
  }
  \newtcolorbox{storybox}{
    enhanced, breakable,
    colback=storybg, colframe=storybg,
    borderline west={3.5pt}{0pt}{storybar},
    boxrule=0pt, arc=3pt,
    left=14pt, right=14pt, top=12pt, bottom=12pt,
    before skip=14pt, after skip=14pt,
    before upper={\tcbset{breakable=false}\setlength{\parskip}{6pt}}
  }
  \newtcolorbox{profilebox}{
    enhanced, breakable,
    colback=profilebg, colframe=profilebg,
    borderline west={3.5pt}{0pt}{profilebar},
    boxrule=0pt, arc=3pt,
    left=14pt, right=14pt, top=12pt, bottom=12pt,
    before skip=14pt, after skip=14pt,
    before upper={\tcbset{breakable=false}\setlength{\parskip}{6pt}}
  }
  \newtcolorbox{exercisebox}{
    enhanced, breakable,
    colback=exercisebg, colframe=exercisebg,
    borderline west={3.5pt}{0pt}{exercisebar},
    boxrule=0pt, arc=3pt,
    left=14pt, right=14pt, top=12pt, bottom=12pt,
    before skip=14pt, after skip=14pt,
    before upper={\tcbset{breakable=false}\setlength{\parskip}{6pt}}
  }
  \newtcolorbox{solutionbox}{
    enhanced, breakable,
    colback=solutionbg, colframe=solutionbg,
    borderline west={3.5pt}{0pt}{solutionbar},
    boxrule=0pt, arc=3pt,
    left=14pt, right=14pt, top=12pt, bottom=12pt,
    before skip=14pt, after skip=14pt,
    before upper={\tcbset{breakable=false}\setlength{\parskip}{6pt}}
  }
  \newtcolorbox{vscodebox}{
    enhanced, breakable,
    colback=vscodebg, colframe=vscodeborder,
    colupper=vscodefg,
    boxrule=0.6pt, arc=3pt,
    left=10pt, right=10pt, top=8pt, bottom=8pt,
    before skip=10pt, after skip=10pt
  }
  \AtBeginDocument{%
    \ifdef{\Shaded}{%
      \renewenvironment{Shaded}{\begin{vscodebox}}{\end{vscodebox}}%
    }{}%
  }
  \usepackage{fvextra}
  \AtBeginDocument{%
    \DefineVerbatimEnvironment{Highlighting}{Verbatim}{%
      breaklines=true,
      breakanywhere=true,
      breaksymbolleft={},
      commandchars=\\\{\},
      fontsize=\small
    }%
  }
  ```
---

# TrailGraph: The Complete Guide

*From a photo of a signboard to turn-by-turn directions: geometry, vision, graphs and GNSS, with every derivation shown.*

This is the one document about how TrailGraph works. It replaces the five earlier notes: `transposition-math.md`, `MATH_FOR_10YO.md`, `MATH_FOR_DEVELOPERS.md`, `MATH_FOR_UNDERGRAD.md` and `skeleton.md`. Everything they said is here. Where the code has moved on since they were written, the guide describes the code as it is today and records what changed in the [History](#history-the-roads-not-taken) chapter, so nothing is silently lost. [`ARCHITECTURE.md`](../ARCHITECTURE.md) remains the module-by-module reference and [`STATUS.md`](../STATUS.md) the dated change log; this guide explains *why* the modules do what they do.

## How to read this guide

You can read this book straight through from cover to cover, or jump directly to the chapter you need. **Zero prior background in linear algebra, complex numbers, computer vision, graph theory, or geodesy is assumed**: every technical word, Greek letter, hat, bar, and bracket is unpacked in plain English the very first time it appears.

To keep the book effortless to navigate, six color-coded callout boxes and dark-themed code panels act as visual signposts:

::: {.concept}
**Blue Concept Boxes (`conceptbox`).** Plain-English mental models, etymologies, and everyday metaphors (rubber bands, speed bumps, chess kings, onions) *before* any equation appears.
:::

::: {.symbols}
**Amber Symbol Decoders (`symbolbox`).** Line-by-line translations of every bar ($\bar z$), wave ($\tilde{\mathbf{x}}$), hat ($\hat{\mathbf{u}}$), double bar ($\|\mathbf{v}\|_2$), Greek letter, and operator right beside the equation that introduces it.
:::

::: {.story}
**Sage History Boxes (`storybox`).** The human stories, happy accidents, and cartographic dramas behind the formulas—from 15th-century Florentine painters to 1956 Amsterdam coffee breaks.
:::

::: {.profile}
**Parchment Pioneer Plates (`profilebox`).** Illustrated portrait plates and mini-biographies of the mathematicians, cartographers, and computer scientists whose ideas power TrailGraph.
:::

::: {.exercise}
**Lavender 3-Tier Chapter Workshops (`exercisebox`).** Hands-on *Head First*-style "Sharpen Your Pencil" workouts at the end of every chapter, progressing from **Level 1 — Warm-Up (Simple)** to **Level 2 — Field Practice (Intermediate)** to **Level 3 — Deep Dive (Difficult)** to build real fluency without reader fatigue.
:::

::: {.solution}
**Teal Worked Solutions (`solutionbox`).** Every single exercise across all three difficulty levels is followed immediately by a complete, line-by-line worked solution showing every intermediate number, unit conversion, and *"Why it matters in TrailGraph"* takeaway.
:::

All Rust, JavaScript, SQL/Cypher, and shell snippets are rendered in a **Visual Studio Code Dark+ (`#1E1E1E`)** theme so code stands out cleanly from prose. In addition, the original three depth markers remain intact:

> **The Big Picture.** Plain words, no formulas. If you have ever stretched a sticker over a globe, you can follow these. Read only these boxes and you will still know how a photo turns into directions.

> **Under the Hood.** For developers: the function that does it, the file it lives in, the constant that tunes it, and the bug that taught us why.

> **The Math Room.** Dedicated `### Math Room` subsections written gently for a curious reader who wants every algebraic step, custom illustration, worked numerical example, Rust snippet from the repo, fully solved exercises, and ideas for future research. Skip them freely; nothing outside a Math Room depends on reading it.

Between the callouts the main text keeps one level: precise, with formulas where they are shorter than words.

Ten **war stories** recount bugs that shaped the design: the pinch-zoom drift (§9.4), tile seams under rotation (§9.5), `<think>` blocks inside JSON (§16.5), the two-minute Cypher query freeze (§17.3), why nested maps broke RelateDB 1.5 (§17.4), the `UNWIND` full-scan cliff (§17.5), the ghost file lock (§17.6), the missing Japanese POIs (§20.1), the offline Android phone (§22.3), and the 330-second scan (§22.4).

::: {.concept}
**Try It Live in Julia (`notebooks/`):** Every mathematical model, computer-vision filter, RelateDB Cypher pattern, and GNSS uncertainty circle in Parts II–VI has an interactive companion [Pluto.jl](https://plutojl.org/) notebook (`notebooks/01_geometry_and_rectification.jl` through `notebooks/04_gnss_and_uncertainty.jl`) running on real repository maps (`maps/`) and a safe read-only `/tmp/` copy of `demo/trailgraph-20261211-1333.rl`. Launch the whole lab with `julia --project=notebooks -e 'using Pluto; Pluto.run()'` (see Appendix A.6 and `notebooks/README.md`).
:::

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

## Contents

- **Part I. The Big Picture**
  - 1. What TrailGraph does
  - 2. Six tricks, explained with stickers and LEGO
  - 3. A day on the mountain: one scan, end to end
- **Part II. Geometry: from pixels to the planet**
  - 4. Seven coordinate systems and the journey between them
  - 5. The similarity transform
  - 6. Conditioning: where to put your pins
  - 7. Beyond similarity: affine, homography and the thin-plate spline
  - 8. The Earth is not flat (but nearly)
  - 9. Screens, pinches and North
- **Part III. Seeing: computer vision**
  - 10. Colour that matches the eye
  - 11. Where is the map? Finding the artwork
  - 12. Bands: roads, walkways and ski runs as ink
  - 13. Ridges: the Hessian at six scales
  - 14. Morphology: distance, thinning and simplification
  - 15. Bridging the gaps
  - 16. CV, VLM, or both
- **Part IV. Graphs and routing**
  - 17. A property graph in RelateDB
  - 18. Snapping places onto paths
  - 19. Shortest paths with rules
  - 20. Smart Search and the results table
- **Part V. GNSS: knowing where you are**
  - 21. Accuracy circles, satellites and the arrow
- **Part VI. Engineering**
  - 22. One server, everywhere
  - 23. Data structures, complexity and numerical guards
  - 24. The HTTP and Cypher API
  - 25. Sharing maps offline
  - 26. Giving back: the two-way OpenStreetMap merge
  - 27. How the claims in this guide are tested
- **History: the roads not taken**
- **Annotated bibliography**
- **Appendix: regenerating figures and building a PDF**

\newpage

# Part I. The Big Picture

## 1. What TrailGraph does

You are standing at a trailhead in front of a wooden signboard. It shows the trails, the lifts, the lodge, the toilets. Your phone knows where *you* are, within a few metres, from satellites. The signboard knows where *everything else* is, but only as paint. Neither knows about the other.

TrailGraph introduces them. You photograph the board and drop two pins: "this lodge on the photo is *here* on Earth" and "this lift top is *there*". From then on, every pixel of the photo has a latitude and longitude. The app finds the trails in the photo, turns them into a network of junctions and segments, reads the place names, and plugs each place into the network. Tap "Toilet" and it draws the shortest walk from your blue arrow to the nearest one, over the paths painted on the board.

![TrailGraph's topology: one Rust backend that runs embedded in the Android app or on a machine on the local network; the web front end talks to it over HTTP; a vision-language model (VLM) is optional.](assets/architecture.png)

> **The Big Picture.** Four jobs, in order. (1) *Pin*: two taps tie the photo to the planet. (2) *See*: find the painted paths and turn them into a network of dots and lines. (3) *Read*: find the place names and put each place on the nearest path. (4) *Route*: from where you stand, follow the network to where you want to go. Everything else in this guide is a detail of one of those four.

> **Under the Hood.** The same Rust program (`src/main.rs` → `server::build_router`) is the backend everywhere. On Android it is cross-compiled and packaged inside the APK as `libtrailgraph_server.so`, started by `EmbeddedServer.java` on `127.0.0.1`; on a desktop it serves `web/` to any browser on the network. The front end is plain ES modules under `web/js/` with `main.js` as the entry point; Leaflet draws the map. Maps, junctions, places and paths live in **RelateDB**, an embedded property-graph database queried in Cypher, in one file, `trailgraph.rl`. When no server answers, the phone can still do steps 1–4 on its own in JavaScript (the *standalone scan*, §22.3).

::: {.concept}
**Zero-Prerequisites Vocabulary Check (Chapter 1).**
Before we go one step further, let's unpack six everyday computing words you just met:
- **Pixel** (short for *picture element*): one tiny coloured square dot in a digital photo. A `4032 × 3024` phone photo is a giant mosaic of over 12 million dots arranged in rows and columns.
- **Latitude & Longitude**: Earth's two-number address. *Latitude* ($\phi$) counts degrees north/south of the equator ($0^\circ$ at the equator, $+90^\circ$ at the North Pole). *Longitude* ($\lambda$) counts degrees east/west of Greenwich, London ($+139.98^\circ$ in Tokyo).
- **Graph** (in computer science, *not* a bar chart!): a collection of dots (**nodes** or **vertices**, like trail junctions and lodges) joined by lines (**edges**, like paths and ski lifts).
- **HTTP & JSON**: *HTTP* is the polite question-and-answer protocol browsers use (`GET /api/route`, `POST /api/maps`); *JSON* is a plain-text way of writing labelled lists and dictionaries like `{"lat": 35.71, "lon": 139.97}`.
- **Embedded server (`127.0.0.1`)**: `127.0.0.1` is a special internet address that always means *"talk to yourself."* On Android, TrailGraph runs its Rust server *inside the phone itself*, so the web interface can talk to it even with airplane mode on!
:::

::: {.concept}
**There are No Dumb Questions (Chapter 1)**

**Q: Wait—why not just look at the signboard photo in my phone's gallery? Why do we need math at all?**
**A:** A photo in your gallery has *no idea where you are standing*. You can pinch-zoom it, sure, but you can't see your live blue GPS arrow walking along the painted trails, and you can't ask *"which way to the nearest open toilet?"* Turning paint into coordinates is what introduces the signboard to your GPS chip.

**Q: Why on earth does the phone run a "web server" inside itself (`127.0.0.1`)? Doesn't a server require the internet?**
**A:** Nope! A "server" is just a program that listens for HTTP questions and sends back JSON answers. Running the exact same Rust server *locally* on `127.0.0.1` inside the Android app means TrailGraph needs zero cell reception on the mountain—and we only have to write and test the core routing/CV brain *once* for desktop, server, and phone!
:::

::: {.exercise}
**Chapter 1–3 Workshop — Sharpen Your Pencil! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** You photograph a park signboard at `4000 × 3000` pixels. TrailGraph shrinks the longer side to `1280` pixels to create the "work image" before running computer vision. Keeping the same aspect ratio, what are the width and height of the work image?
- **Level 2 — Field Practice (Intermediate):** How many *times fewer* pixels does the computer-vision pipeline inspect on that `1280 × 960` work image compared to the raw `4000 × 3000` photo? And during a 330-second scan where the app polls `GET /api/jobs/{id}` every 2 seconds, how many status polls happen?
- **Level 3 — Deep Dive (Difficult):** A teammate proposes two "clever shortcuts": (A) skip peeling wide green ski slopes down to a 1-pixel spine and just route along the green blob's outer border; (B) skip splitting a 400 m trail edge when snapping a toilet sitting 8 m off its midpoint, and connect the toilet straight to the trail's far endpoint instead. Diagnose *exact* failure modes for both shortcuts!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. The shrink factor is $\text{scale} = 1280 / 4000 = 0.32$.
  2. Multiply the shorter side by the exact same factor: $3000 \times 0.32 = \mathbf{960\text{ px}}$.
  3. Work image size: **`1280 × 960` pixels**.
  *Why it matters in TrailGraph:* Keeping the aspect ratio identical ensures a circle on the photo stays a circle in the work image—no accidental anisotropic stretching!

- **Level 2 (Field Practice):**
  1. Raw pixels: $4000 \times 3000 = 12\,000\,000$ px. Work pixels: $1280 \times 960 = 1\,228\,800$ px.
  2. Ratio: $12\,000\,000 / 1\,228\,800 = 1 / 0.32^2 \approx \mathbf{9.77\times}$ fewer pixels—cutting CPU time and battery drain by nearly $10\times$!
  3. Over $330\text{ s}$ at 1 poll per $2\text{ s}$: $330 / 2 = \mathbf{165}$ tiny HTTP polls (each taking milliseconds, cleanly bypassing the 120-second browser HTTP timeout!).
  *Why it matters in TrailGraph:* Shrinking and async polling (`202 Accepted`) are what let an offline phone scan a giant ski panorama without freezing or timing out.

- **Level 3 (Deep Dive):**
  1. **Shortcut A fails**: Tracing the *border* of a 20-px wide slope produces **two parallel rails** (left bank and right bank) separated by empty space—and at crossroads, their outlines form an empty ring instead of a 4-way junction dot!
  2. **Shortcut B fails**: A hiker approaching from Junction A passes the midpoint toilet at $200\text{ m}$, keeps walking another $200\text{ m}$ to Junction B, and doubles back $200\text{ m}$ to the toilet—a **$600\text{ m}$ detour** for a $208\text{ m}$ walk!
  *Why it matters in TrailGraph:* Medial-axis thinning (§14) and perpendicular edge splitting (§18) guarantee clean topology and accurate turn-by-turn distances.
:::

## 2. Six tricks, explained with stickers and LEGO

This chapter is the friendly tour: the same six ideas the rest of the guide proves, told without a single formula. (It was once a separate note "for 10-year-olds". Grown-ups read it too.)

### Trick 1: pinning and stretching the photo like a rubber sticker

Have you ever stretched a sticker so that two dots on it land on two spots on a globe?

```text
  Photo sticker (pixels)              Real Earth (GPS)
  +-------------------+               +----------------------+
  |   * Pin 1         |   stretch,    |     * GPS 1          |
  |        \          |   rotate,     |        \             |
  |         \         |   & slide!    |         \            |
  |          * Pin 2  |  ==========>  |          * GPS 2     |
  +-------------------+               +----------------------+
```

Drop **Pin 1** on the lodge in the photo and tell TrailGraph "that lodge is *here* in real life"; drop **Pin 2** on a lift top and give its real position. TrailGraph draws an imaginary arrow from Pin 1 to Pin 2 on the photo, and another arrow between the two real positions. Comparing the two arrows gives three things at once:

1. **how much to stretch or shrink** the photo (the arrows' lengths),
2. **which way to turn** it so the photo's North matches real North (the arrows' directions),
3. **where to slide** the whole sheet over the Earth (where the arrows start).

Once those three are fixed, *every* pixel on the photo has its own latitude and longitude. (Chapter 5 shows this is one division of complex numbers. Chapter 6 shows why the two pins should be far apart.)

Some maps are painted at an angle, like a mountain panorama seen from a helicopter: far slopes squeezed, near ones stretched. A sticker can't fix that by stretching evenly, so for those maps you add more pins (up to 12), and TrailGraph bends the sticker like a rubber sheet so that every pin lands exactly on its spot (Chapter 7).

### Trick 2: seeing colours like human eyes, not like red-green-blue lamps

Screens mix red, green and blue light (RGB). That confuses a computer: a cloud's shadow turns white snow bluish, and a green ski run next to grey rock can have RGB numbers closer to the rock than to another green run in the sun. So TrailGraph switches to a colour system called **CIE Lab**, which sorts colours the way eyes do, into three labelled bins:

```text
  L*  -->  How BRIGHT is it?     (0 = pitch black ... 100 = bright snow)
  a*  -->  GREEN  <--- 0 --->  RED
  b*  -->  BLUE   <--- 0 --->  YELLOW
```

On a ski map, white snow has high brightness ($L^*$ near 90) and almost no colour ($a^*$, $b^*$ near 0); winter pine forest is dark, a little blue, and stripy; beginner slopes (lime green), intermediate runs (red or blue) and orange lifts pop out clearly from snow and rock. In a city, white roads are hardly brighter than the cream blocks between them, but they are *less coloured*, and Lab measures exactly that (§10.4, the white-road rule that made the Tokyo station board work).

### Trick 3: finding ridges by running a finger over a bump map

Trace a trail on a wooden board with your eyes closed. Open snow feels **smooth in every direction**. A trail feels like a **long, narrow speed bump**: step sideways off it and the brightness drops sharply, but walk *along* it and nothing changes.

```text
   Cross-section across a trail:

   Bright trail ->    /\     <-- peak: curved across, flat along line
   Snow / field  -> __/  \__
```

TrailGraph runs a magnifying glass over the image at **six sizes**, from 1-pixel pencil lines to 12-pixel highway ribbons, so both skinny dashed paths and wide slopes light up as ridges (Chapter 13). Forests feel like sandpaper, with tiny bumps pointing every which way, while real trails point steadily in one direction; that difference can be used to ignore forest patches. (On today's ski maps a more direct trick, sorting pixels by the run colours, does that job, §12.3.)

### Trick 4: shrinking fat painted slopes down to a single string

Wide beginner runs are often painted as **thick green ribbons**, 20 pixels across. A naive edge tracer would find **two rails**, the left bank and the right bank, instead of one trail down the middle. TrailGraph plays a **distance game** instead:

```text
  Green slope blob       Distance to snow edge       Centre string!
  ################              1 1 1 1 1 1 1 1
  ################  ===>    1 2 2 2 2 2 2 1   ===>   ================
  ################              1 1 1 1 1 1 1 1
```

1. Every pixel inside the blob counts how many steps away the nearest snow pixel is (1, 2, 3, …).
2. The pixels with the **biggest numbers** sit on the **spine** (the *medial axis*) down the middle.
3. TrailGraph then peels the blob like an onion, outside layers first, checking at every pixel that peeling it never breaks a loop or cuts a road in two, until every road, slope and lift is a neat **one-pixel-wide string** (Chapter 14).
4. Zigzag strings are straightened into clean segments joined at **junction dots**.

### Trick 5: jumping over labels, without jumping onto the wrong trail

Printed maps stamp words and number badges like "21" or "Park Blvd" right across the trails, cutting one trail into two pieces. Dashed orange ski lifts (`- - - - -`) start out as separate little dashes. TrailGraph fixes broken trails like a careful bridge builder:

1. Orange dashes are inflated a little, like warm candle wax dripping between them, until neighbours fuse into one lift line.
2. For the remaining gaps, each loose end sends out **ripples**, paying a toll per step: crossing a **letter or badge** is cheap, walking inside a **coloured slope** is cheap, crossing **empty snow** is expensive, so ripples only cross gaps that a real trail would cross.
3. **Rule of thumb:** a green beginner piece may only join another green piece heading the same way, never a parallel red run across the snow, *unless* a side trail runs straight into a wide slope at a **T-junction** (Chapter 15).

### Trick 6: snapping places onto paths and finding the shortest walk

Finally TrailGraph reads the places (*POIs*, points of interest, like "Gondola Base" or "Upper Bowl 13"), puts each on the GPS grid, and connects it to the network:

```text
  Before snapping:  =====[ edge 0 ]=====   (POI floating 8 m off trail)

  Drop a line and split edge 0 at the closest spot:
                      =====[a]====(split junction)=====[b]=====
                                        ^
                                        |  [:SNAPPED_TO]
                                      (POI)
```

Why split the trail in two halves? Because now the place isn't floating beside the road: it is **plugged into the network**. From there, **Dijkstra's algorithm** does the rest: "starting at the lodge, keep visiting whichever nearby junction has the smallest total distance so far, until you reach the ski run" (Chapter 19).

And that's how a folded paper sign becomes turn-by-turn directions on your phone.

::: {.exercise}
**Pattern-Interrupt Challenge #2 — The 60-Second Mental Experiment!**
Look back at the six tricks in Chapter 2. Imagine you are designing TrailGraph from scratch and a teammate proposes two "clever shortcuts":
- **Shortcut A**: *"Skip Trick 4 (peeling wide green slopes to a 1-pixel spine). Just trace the outline of the green blob and route along it!"*
- **Shortcut B**: *"Skip Trick 6's edge split. Leave the toilet POI floating 8 m off the trail and just draw a straight dotted line to the trail's far endpoint."*
What goes hilariously wrong with each shortcut?
:::

::: {.solution}
**Step-by-Step Solution:**
- **Why Shortcut A fails**: Tracing the *outline* of a 20-pixel-wide ski slope produces **two parallel railroad tracks** (the left bank and the right bank) with an empty gap down the middle. Worse, where two wide slopes meet at a crossroads, their outlines form a giant ring instead of a clean 4-way junction dot, confusing the router into thinking a single slope is a divided highway!
- **Why Shortcut B fails**: Suppose a trail is 400 m long from Junction A to Junction B, and the toilet sits right next to the midpoint (200 m from A, 8 m off the trail). If you connect the toilet only to the far endpoint B instead of splitting the edge at the closest perpendicular foot, a hiker standing near A would be told to walk **400 m past the toilet** to Junction B and then double back **200 m** to the toilet—a 600 m hike for a 208 m walk! Splitting the edge plugs the toilet in right where it sits.
:::

## 3. A day on the mountain: one scan, end to end

The rest of the guide follows one realistic scene; here it is in full, so the later chapters have something to point at.

**08:40, Togakushi ski area, Nagano.** At the base station a large painted panorama shows the whole resort looking south: north at the *bottom*, far slopes compressed near the top, the summit ridge bending the drawing. Mai photographs it with her phone (4032 × 3024 px) and opens *Transpose a Map*.

1. **Pins (Chapter 7).** A flat town map needs two pins. A panorama does not fit any flat stretch: a single best homography through the 13 lift stations still misses them by up to 64 px (RMS 32 px). Mai taps four lift stations she can identify on the satellite view: two at the base, one halfway, one at the top (later she will add more). With four pins the server fits a homography plus a thin-plate spline that passes exactly through every pin.

2. **Upload (§22.4).** The app shrinks the photo to fit 2048 px, sends it with the pins to the TrailGraph server running inside the phone, and gets back a job number at once. Every 2 seconds it asks "done yet?". On the phone a ski board takes minutes: the CV alone about three, plus one VLM request per strip of labels, pictograms and run badges if the VLM is on. That is why this is a job, not one long request; the first version of the app gave up after 330 s.

3. **Rectification (Chapter 7).** The server warps the photo north-up onto a metric ground plane: 1920 × 1087 px at 2.07 m/px for these four pins. From here on the map behaves like a flat, north-up map with an exact similarity transform.

4. **Seeing (Chapters 10–15).** Runs are classified by colour into beginner (blue and green on this Japanese map), intermediate (red) and advanced (black); the magenta management-area band is recognised as a boundary, never a run; the black dotted lifts between white station rings are traced on their own so a lift crossing a run is not joined to it. Thinning reduces every run to a string, and the bridging solver joins pieces cut by course-name banners. Result: a little over a hundred graph edges (runs are stored in both directions, so about 220 drawn, tappable segments).

5. **Reading (Chapter 16).** Course badges and pictograms are found by shape in the image; only their *reading* is asked of the VLM, in numbered strips: "toilet", "restaurant", "first aid", "parking", lift letters.

6. **Snapping (Chapter 18).** Each place is projected perpendicularly onto the nearest path and plugged in with a `SNAPPED_TO` link, splitting the path at the foot of the perpendicular.

7. **Where am I? (Chapter 21).** The phone reports Mai's position with an accuracy of ±6 m (Android means: a 68 % circle). The puck becomes an arrow once she walks faster than 0.5 m/s, showing her direction of travel.

8. **Search and route (Chapters 19–20).** In the Cypher drawer the keyword chips are *this* map's places: `toilet`, `restaurant`, `Lift 5 bottom`, `Lodge`. She taps `toilet`: the results table lists two, the nearer one is selected, and the route is drawn from her arrow, on top of the runs but under the place markers. She types `beginner`: only beginner runs stay drawn and routable.

9. **Map view (§9.6).** Switching from *Sat* to *Map* shows the original painted panorama with her position and the route drawn *on the painting*, its own North marked by the compass at the centre of the view; at the top of the ridge, North on the painting points a different way than at the base, and the compass follows.

10. **Sharing (Chapter 25).** At the lodge she exports the map as a `.trailgraph.json` bundle and sends it to a friend, whose phone imports it without any network.

> **The Big Picture.** Every step above is either *geometry* (pins, warping, North), *vision* (finding runs and labels), *graphs* (snapping and routing) or *radio* (GPS). Parts II–V take them in that order; Part VI is about the engineering that keeps it all running on a phone in the cold.

::: {.exercise}
**Pattern-Interrupt Challenge #3 — The Cold-Mountain Pipeline Audit**
Look at Mai's Togakushi scan in Chapter 3: the phone spends ~180 seconds on classical computer vision and ~150 seconds waiting for VLM label strips, totaling ~330 seconds.
1. If a browser's default HTTP request timeout is 120 seconds, what happens if `POST /api/maps` blocks until the entire scan finishes?
2. How does returning HTTP `202 Accepted` with a job ID and polling `GET /api/jobs/{id}` every 2 seconds solve the problem—and how many status polls happen during a 330-second scan?
:::

::: {.solution}
**Step-by-Step Solution:**
1. At the 120-second mark, the browser or Android WebView slams the phone down with a network timeout error—even though the Rust server is happily halfway through the scan! The user sees a failure screen and taps *Scan* again, queuing a second 5-minute scan on top of the first.
2. With `202 Accepted` (RFC 7240 `Prefer: respond-async`, §22.4), `POST /api/maps` finishes in milliseconds and hands back `{"job_id": "..."}`. Each `GET /api/jobs/{id}` poll takes a few milliseconds and stays well under any timeout. Over 330 seconds, polling every 2 seconds makes $330 / 2 = \mathbf{165}$ lightweight status checks (and displays live progress phases so Mai knows the phone hasn't frozen!).
:::

\newpage

# Part II. Geometry: from pixels to the planet

## Zero-Prerequisites Toolkit: Coordinates, Vectors, Distances, Matrices & Complex Numbers

Before we connect a photo to the planet, let's build every mathematical tool used in Part II from absolute zero. If you already know vectors, matrices, and $a + bi$, skim the boxes and enjoy the illustrations; if you have never met them—or forgot them the afternoon after final exams—you are in the exact right place.

### 1. Coordinates & Why Photos Count Downward

Every flat surface can be turned into a grid by picking a starting corner (**origin** $(0, 0)$) and counting two numbers: $x$ (how far right) and $y$ (how far up or down).

In school geometry, $y$ points **up** (just like North on a compass). In digital images, $y$ points **down**—row 0 is the top of the photo, and row 959 is the bottom. Why? Because 1950s television tubes painted pictures line-by-line from top to bottom with an electron beam, and computer graphics never broke the habit! That one tiny historical quirk is why TrailGraph has to flip $y \to -y$ before matching a photo to a north-up map.

### 2. Vectors (Arrows) & The Dot Product

A **vector** $\mathbf{v} = (v_x, v_y)$ is nothing scarier than a straight **arrow** telling you *"step $v_x$ right and $v_y$ up."*
- **Adding arrows** $\mathbf{u} + \mathbf{v}$ means placing them tip-to-tail: $(u_x + v_x,\; u_y + v_y)$.
- **Scaling an arrow** $k\mathbf{v}$ stretches or shrinks it by $k$: $(k v_x,\; k v_y)$.
- **Subtracting two points** $\mathbf{q} - \mathbf{p}$ gives the arrow pointing *from* $\mathbf{p}$ *to* $\mathbf{q}$.
- **Dot product** $\mathbf{u} \cdot \mathbf{v} = u_x v_x + u_y v_y$ multiplies matching pieces and adds them up. Its superpower? **It measures alignment!**
  $$\mathbf{u} \cdot \mathbf{v} = \|\mathbf{u}\|_2 \,\|\mathbf{v}\|_2 \cos\theta,$$
  where $\theta$ is the angle between the two arrows. If $\mathbf{u} \cdot \mathbf{v} = 0$, the arrows meet at an **exact $90^\circ$ right angle** (remember this in Chapter 18 when we snap a toilet perpendicularly onto a trail!).

### 3. Three Ways to Measure Distance: Manhattan, Euclidean, and Chebyshev

Ask someone *"how far is it from $(0, 0)$ to $(4, 3)$?"* and the honest answer is: **it depends on how you are allowed to walk!** Throughout this guide, TrailGraph uses three distinct distance rulers—and you can tell which ruler is in use from the tiny subscript on the double vertical bars $\|\mathbf{p} - \mathbf{q}\|_p$:

::: {.concept}
**Core Concept: Manhattan ($L_1$), Euclidean ($L_2$), and Chebyshev ($L_\infty$) Distances.**
Let $\Delta x = |p_x - q_x|$ and $\Delta y = |p_y - q_y|$ be the horizontal and vertical gaps between two points $\mathbf{p}$ and $\mathbf{q}$:
1. **Manhattan distance** $\|\mathbf{p} - \mathbf{q}\|_1 = \Delta x + \Delta y$: how far a taxi drives on a rectangular city street grid (no cutting diagonally through buildings!). From $(0, 0)$ to $(4, 3)$ is $4 + 3 = 7$ blocks.
2. **Euclidean distance** $\|\mathbf{p} - \mathbf{q}\|_2 = \sqrt{\Delta x^2 + \Delta y^2}$: ordinary crow-flies straight-line distance via Pythagoras' theorem. From $(0, 0)$ to $(4, 3)$ is $\sqrt{4^2 + 3^2} = \sqrt{25} = 5$.
3. **Chebyshev distance** $\|\mathbf{p} - \mathbf{q}\|_\infty = \max(\Delta x, \Delta y)$: the **chessboard king's move**! Because a chess king can step horizontally, vertically, *or diagonally* in a single turn, getting from $(0, 0)$ to $(4, 3)$ takes 3 diagonal steps to $(3, 3)$ plus 1 sideways step to $(4, 3)$—just $\max(4, 3) = \mathbf{4}$ moves!

**Wait—why the infinity symbol $\infty$ on Chebyshev distance?**
All three belong to one unified family called the **$L_p$ norm**:
$$\|\mathbf{p} - \mathbf{q}\|_p = \bigl(\Delta x^p + \Delta y^p\bigr)^{1/p}.$$
Plug in $p = 1$ and you get $\Delta x + \Delta y$ (Manhattan). Plug in $p = 2$ and you get $\sqrt{\Delta x^2 + \Delta y^2}$ (Euclidean). Now crank $p$ huge—say $p = 100$ on $(4, 3)$: $4^{100}$ is roughly $3 \times 10^{12}$ times bigger than $3^{100}$, so $3^{100}$ is invisible next to $4^{100}$, and taking the $100$-th root gives $(4^{100})^{1/100} = 4$! As $p \to \infty$, the biggest coordinate completely dominates, so $\lim_{p\to\infty}(\Delta x^p + \Delta y^p)^{1/p} = \max(\Delta x, \Delta y)$!

TrailGraph uses **Euclidean distance** for real-world trail lengths and colour gaps ($\Delta E_{76}$), and **Chebyshev distance** ($\|p - q\|_\infty \le 2$, meaning within a $5\times 5$ pixel square!) when clustering 8-connected junction pixels (History §H.1) and looking up grid cells in `SegmentIndex` (§26.1).
:::

![Three distance rulers from (0,0) to (4,3): Manhattan taxi (7), Euclidean crow-flies (5), and Chebyshev chess king (4), plus their "unit circles" (all points at distance 1 form a diamond, a circle, and a square!).](assets/concept_distance_metrics.png)

::: {.profile}
![Pafnuty Chebyshev (1821–1894)](assets/portraits/chebyshev.png){.portrait}

**Pafnuty Lvovich Chebyshev (1821–1894)** — *The Master of Worst-Case Errors & Chess-King Distances.*
Born in western Russia, Chebyshev walked with a limp from childhood and spent hours building intricate mechanical toys and linkages—a habit that led him to study how closely a machine's motion can match a straight line. Instead of minimizing *average* error, Chebyshev asked how to shrink the **single worst error** ($\max$), which gave birth to the Chebyshev norm $\|\cdot\|_\infty$ and Chebyshev polynomials. Today, whenever a computer checks whether two pixels sit inside the same $5\times 5$ square ($\|p - q\|_\infty \le 2$), it is playing by Chebyshev's chess-king rule.
:::

### 4. Matrices as Arrow-Transforming Machines

A **matrix** is simply a neat box of numbers that acts as a **machine**: feed a vector arrow in on the right, and a transformed arrow pops out on the left! For a $2\times 2$ matrix:
$$
\begin{bmatrix} a & b \\ c & d \end{bmatrix}
\begin{bmatrix} x \\ y \end{bmatrix}
=
\begin{bmatrix} a x + b y \\ c x + d y \end{bmatrix}.
$$
Think of each row as taking a dot product with $(x, y)$: the top row computes the new $x$, and the bottom row computes the new $y$. What happens to the two unit arrows $(1, 0)$ (east) and $(0, 1)$ (north)?
- Feed $(1, 0)$ in $\implies$ out pops the **first column** $(a, c)$!
- Feed $(0, 1)$ in $\implies$ out pops the **second column** $(b, d)$!

That gives you a superpower: **the columns of a matrix literally show you where the grid axes land!** And the **determinant** $\det = ad - bc$ is the signed area of the parallelogram formed by those two landed columns. If $\det = 2$, the matrix doubles areas; if $\det = 0$, the matrix squashes the whole 2D plane flat onto a 1D line (no undo/inverse exists!); if $\det < 0$, the matrix **flips the sheet upside down like a pancake** (which is how `src/rectify.rs` catches folded ski maps!).

### 5. Complex Numbers ($a + bi$) as 2D Map Spinners

Forget any school anxiety about *"the imaginary square root of $-1$."* For a mapmaker, a **complex number** $z = x + i y$ is just a 2D point $(x, y)$ written on one line, with one extra rule: **$i^2 = -1$**.
- **Addition**: $(x_1 + i y_1) + (x_2 + i y_2) = (x_1 + x_2) + i(y_1 + y_2)$ — ordinary arrow addition!
- **Multiplication**: multiply out like high-school algebra and replace $i^2$ with $-1$:
  $$(a + bi)(x + iy) = ax + aiy + bix + bi^2y = (ax - by) + i(ay + bx).$$
  Try multiplying $(3 + 2i)$ by $i$: you get $3i + 2i^2 = -2 + 3i$, which is **$(3, 2)$ rotated exactly $90^\circ$ counter-clockwise!** In general, multiplying by $c = s(\cos\alpha + i\sin\alpha)$ stretches every arrow by $s = |c|$ and spins it by $\alpha = \arg c$—no trigonometry tables or $2\times 2$ matrices needed!
- **Complex conjugate** $\bar z = x - i y$: flips the sign of the imaginary part (mirroring across the horizontal axis). Its neatest trick: $z \cdot \bar z = (x + iy)(x - iy) = x^2 - i^2 y^2 = x^2 + y^2 = |z|^2$, always a plain non-negative real number! That is how computers divide complex numbers:
  $$\frac{u}{v} = \frac{u \cdot \bar v}{v \cdot \bar v} = \frac{u \cdot \bar v}{|v|^2}.$$

::: {.exercise}
**Pattern-Interrupt Challenge #4 — Race a Taxi, a Crow, and a Chess King!**
Two junctions on a park map sit at pixels $\mathbf{p} = (10, 12)$ and $\mathbf{q} = (16, 20)$.
1. Compute all three distances between $\mathbf{p}$ and $\mathbf{q}$: Manhattan $\|\mathbf{p} - \mathbf{q}\|_1$, Euclidean $\|\mathbf{p} - \mathbf{q}\|_2$, and Chebyshev $\|\mathbf{p} - \mathbf{q}\|_\infty$.
2. Bonus complex warm-up: compute $(2 + i) \cdot (3 - 4i)$ by hand, and verify that $|(2+i)(3-4i)| = |2+i|\cdot|3-4i|$.
:::

::: {.solution}
**Step-by-Step Solution:**
1. First find the horizontal and vertical gaps:
   $$\Delta x = |16 - 10| = 6, \qquad \Delta y = |20 - 12| = 8.$$
   - **Manhattan ($L_1$)**: $6 + 8 = \mathbf{14}$ px (the taxi).
   - **Euclidean ($L_2$)**: $\sqrt{6^2 + 8^2} = \sqrt{36 + 64} = \sqrt{100} = \mathbf{10}$ px (the crow—a classic $6$-$8$-$10$ right triangle!).
   - **Chebyshev ($L_\infty$)**: $\max(6, 8) = \mathbf{8}$ px (the chess king takes 6 diagonal steps + 2 vertical steps).
   Notice the universal ordering: $\|\cdot\|_\infty \le \|\cdot\|_2 \le \|\cdot\|_1$ ($8 \le 10 \le 14$)!
2. Multiply out $(2 + i)(3 - 4i)$:
   $$2(3) + 2(-4i) + i(3) + i(-4i) = 6 - 8i + 3i - 4(-1) = (6 + 4) + (-8 + 3)i = \mathbf{10 - 5i}.$$
   Check lengths: $|2 + i| = \sqrt{4 + 1} = \sqrt{5}$; $|3 - 4i| = \sqrt{9 + 16} = 5$; their product is $5\sqrt{5}$. Meanwhile $|10 - 5i| = \sqrt{100 + 25} = \sqrt{125} = \mathbf{5\sqrt{5}}$. Exact match!
:::

## 4. Seven coordinate systems and the journey between them

A point on the signboard is written down in up to seven different ways on its way to your screen. Most bugs in this kind of software are a point written in one system and read in another, so it is worth naming them all once.

| # | System | Units and orientation | Who uses it |
| :--- | :---------------------- | :---------------- | :----------------------- |
| 1 | **Photo pixels** $(x, y)$ | px; origin top-left, $y$ down | the uploaded photo, CV, pins |
| 2 | **VLM grid** $[0, 1000]^2$ | thousandths of width and height, $y$ down | what the VLM is asked to answer in |
| 3 | **UV** $[0, 1]^2$ | fractions of width and height | everything about POIs after parsing (`normalize_poi_coords_to_uv`) |
| 4 | **Flipped complex plane** $z = x - i\,y$ | px; imaginary axis up | the similarity fit |
| 5 | **Local tangent plane** $w = \gamma\lambda + i\,\phi$, or metres east/north | degrees (isotropic) or m | the similarity fit; rectification works in metres |
| 6 | **WGS84** $(\phi, \lambda)$ | degrees on the ellipsoid | RelateDB, GeoJSON (as `[lon, lat]`), GPS |
| 7 | **Web Mercator layer and screen pixels** | px; $y$ down; the screen also rotates | Leaflet, the drawing |

![The journey of one point: photo pixels, the VLM's 0–1000 grid, the flipped complex plane, the similarity, and the WGS84 overlay. The same five panels are the five steps of `pixel_to_gps`.](assets/transform_journey.png)

> **The Big Picture.** A photo counts its rows from the top down; a map counts north upwards. A sloppy program forgets to flip, and your map comes out upside down and mirror-imaged, which is surprisingly easy to miss on a symmetric park (until you try to walk to the café and end up in a parallel-universe parking lot). TrailGraph flips once, at a single, well-tested place.

::: {.concept}
**Core Concept: Tangent Plane, Conformal, and Anisotropic.**
Imagine pressing a stiff sheet of cardboard against the side of an orange at one spot. Right where it touches, the curved orange looks flat—that flat sheet is the **tangent plane**.

A map is **conformal** (from *con-form*, "same shape") if tiny squares and circles on the ground stay true squares and circles on the map, without getting squished in one direction. If east–west distances get stretched differently from north–south distances, the map is **anisotropic** (*an-* "not", *iso-* "equal", *tropic* "direction")—like printing a photo on a rubber band and pulling only sideways.
:::

![Visualizing isotropy vs. anisotropy: on a conformal grid (left), circles stay true circles. On an anisotropic grid (right)—like a map printed on a rubber band pulled sideways, or raw unscaled longitude/latitude degrees—circles squash into ovals.](assets/concept_anisotropy_rubberband.png)

**In the codebase (Rust): how `detect_coord_space` stops coordinate mix-ups.** When a vision-language model (VLM) returns POI coordinates, [`detect_coord_space`](file:///home/alex/Documents/trailgraph/src/plan.rs#L307-L336) inspects the *entire batch* once before picking a single coordinate space:

```rust
// src/plan.rs — pick ONE coordinate space for the whole reply
let all_unit = finite_points.iter().all(|point| {
    (0.0..=1.0).contains(&point[0])
        && (0.0..=1.0).contains(&point[1])
});
if all_unit {
    return CoordSpace::UnitFloat;
}
let exceeds_thousand = finite_points
    .iter()
    .any(|point| point[0] > 1000.0 || point[1] > 1000.0);
if exceeds_thousand && image_width > 1.0 && image_height > 1.0 {
    return CoordSpace::RawPixels {
        width: image_width,
        height: image_height,
    };
}
CoordSpace::NormalizedThousand
```

::: {.exercise}
**Chapter 4 Workshop — Coordinate Systems & Teleporting Toilets! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A pixel sits at `(x = 300, y = 200)` in photo coordinates (where $y$ points **down**). Write its flipped complex coordinate $z = x - iy$. If you forget the minus sign on $y$, which way does the map flip?
- **Level 2 — Field Practice (Intermediate):** A VLM inspects a `1280 × 960` station board and returns `Toilet` at `[0.8, 0.9]` and `Exit A` at `[450, 620]`. Which `CoordSpace` does `detect_coord_space` select for the batch, and what pixel coordinate `(x, y)` does `Exit A` land on?
- **Level 3 — Deep Dive (Difficult):** Suppose a VLM returns 10 places in `[0, 1000]` coordinates, including a genuinely top-left entrance at `[1, 1]` and a central station at `[500, 500]`. Explain what happens if a naive parser classifies *each point individually* instead of choosing one space per reply—and calculate how many pixels `[1, 1]` teleports on a `1000 × 1000` photo!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. Plug $x = 300, y = 200$ into $z = x - iy$: **$z = 300 - 200i$**.
  2. Forgetting the minus sign keeps $y$ pointing downward while north points upward—so the map comes out **mirror-imaged upside down** (east and west swapped or north and south flipped)!
  *Why it matters in TrailGraph:* Complex multiplication can spin and zoom, never mirror—so flipping $y$ once up front makes photo space right-handed, matching Earth's `(east, north)`.

- **Level 2 (Field Practice):**
  1. `all_unit` is `false` because `Exit A` has `450 > 1.0`.
  2. `exceeds_thousand` is `false` because no value exceeds `1000.0`.
  3. Therefore `detect_coord_space` picks **`CoordSpace::NormalizedThousand`** (`[0, 1000]` grid) for the entire batch.
  4. Convert `Exit A`: UV $= (450/1000,\; 620/1000) = (0.45, 0.62)$. Multiply by `(1280, 960)`:
     $$x = 0.45 \times 1280 = \mathbf{576\text{ px}}, \qquad y = 0.62 \times 960 = \mathbf{595.2\text{ px}}.$$
  *Why it matters in TrailGraph:* Normalizing everything into `[0, 1]` UV means downscaling the photo for the VLM never shifts a single POI!

- **Level 3 (Deep Dive):**
  1. A point-by-point parser sees `[1, 1]` has both values in `[0.0, 1.0]`, so it misclassifies `[1, 1]` as `UnitFloat` (`UV = (1.0, 1.0)` $\to$ pixel **`(1000, 1000)`**, bottom-right corner!) instead of `[0, 1000]` (`UV = (0.001, 0.001)` $\to$ pixel **`(1, 1)`**, top-left corner!).
  2. Teleport distance: $\sqrt{(1000 - 1)^2 + (1000 - 1)^2} = 999\sqrt{2} \approx \mathbf{1\,413\text{ px}}$—literally across the entire diagonal of the map!
  *Why it matters in TrailGraph:* One coordinate-space decision per payload (`src/plan.rs`) eliminates split-brain POI teleportation forever.
:::

> **Under the Hood.** Steps 2 → 3 happen in `src/plan.rs`: a VLM may answer in $[0, 1]$ floats, $[0, 1000]$ integers or raw pixels, and it does not always say which. `detect_coord_space` decides **one space for the whole reply** (all values in $[0,1]$ → unit floats; any value above 1000 with known image size → raw pixels; otherwise the $[0, 1000]$ grid), so a reply never mixes interpretations point by point (otherwise half the toilets in Tokyo would quietly teleport into the top-left corner of the map); out-of-range, `NaN` and infinite values are dropped. Steps 4 → 6 are `pixel_to_gps` and `AffineTransform::apply` in `src/graph/types_and_helpers.rs` (mirrored by `createPixelToGpsTransform` / `applyPixelToGpsTransform` in `web/js/coord-math.js`). Step 7 is Leaflet's job; Chapter 9 explains how the rotated screen relates to it.

## 5. The similarity transform

### 5.1 The model

A **similarity** is a uniform scale, a rotation and a translation: four numbers. Two pins give four equations (two coordinates each), so two pins determine a similarity exactly. That is why TrailGraph asks for two pins and not three.

::: {.story}
**History: Caspar Wessel & How "Imaginary" Numbers Became Map Arrows (1797).**
For two hundred years, mathematicians treated $\sqrt{-1}$ like a bad joke—Descartes literally coined the word *imaginary* as an insult. Then in the 1790s, a Norwegian-Danish land surveyor named Caspar Wessel was busy mapping Denmark. He noticed that if you draw a 2D map on the complex plane, multiplying any arrow by $i$ just **turns it $90^\circ$ counter-clockwise**! That turned messy 2D map rotations and scaling into plain-old multiplication and division—and TrailGraph uses his surveyor's trick on every single scan.
:::

::: {.profile}
![Caspar Wessel (1745–1818), engraved cameo medallion (no contemporary painting survives)](assets/portraits/wessel.png){.portrait}

**Caspar Wessel (1745–1818)** — *The Surveyor Who Taught Complex Numbers to Read a Compass.*
Working for the Royal Danish Academy of Sciences, Wessel spent forty years triangulating the coastlines of Denmark and Schleswig-Holstein. In 1797 he presented a paper (*Om Direktionens analytiske Betegning*) showing that complex numbers are simply 2D map vectors whose multiplication stretches and rotates. Written in Danish, his paper sat unread for nearly a century until 1897—long after Argand and Gauss rediscovered the same idea! Today every complex division in `pixel_to_gps` pays homage to Wessel's surveying notebook.
:::

In complex numbers a similarity is a single multiplication and addition. Write a pixel with the $y$ axis flipped and a position on the tangent plane as

$$
z = x - i\,y, \qquad w = \gamma\,\lambda + i\,\phi, \qquad \gamma = \max\!\left(10^{-4},\ \cos\bar\phi\right),\quad \bar\phi = \tfrac{1}{2}(\phi_1 + \phi_2).
$$

Then the model is

$$
\boxed{\,w = c\,z + b\,}, \qquad c = s\,e^{i\alpha} \in \mathbb{C},\quad b \in \mathbb{C},
$$

where $|c| = s$ is the scale (degrees of latitude per pixel), $\arg c = \alpha$ the rotation and $b$ the translation.

::: {.symbols}
**Symbol Decoder:**
- $\phi,\ \lambda$: Greek *phi* (latitude, north–south) and *lambda* (longitude, east–west) in degrees.
- $\bar\phi$ (**bar on top**): here, the *average* latitude of the two pins, $\tfrac{1}{2}(\phi_1 + \phi_2)$. (Watch out: in complex-number formulas later, a bar like $\bar z$ means the *complex conjugate*—flipping the sign of $y$!)
- $\gamma$ (Greek *gamma*): the east–west longitude squeeze factor $\cos\bar\phi$ that accounts for meridians narrowing toward the poles.
- $|c|$ and $\arg c$: for a complex number $c = s\,e^{i\alpha}$, single bars $|c|$ mean its **zoom/stretch factor** $s$, and $\arg c$ ("argument") means its **compass twist angle** $\alpha$.
- $\in \mathbb{C}$: "is a member of ($\in$) the complex numbers ($\mathbb{C}$)."
:::

**Why the flip?** Image $y$ points down, so pixel axes $(x, y)$ form a *left-handed* frame when north is up. Multiplying by $c$ can rotate and scale but never mirror. Writing $z = x - iy$ makes the pixel frame right-handed, matching (east, north); without the flip the fit would need a reflection that a complex multiplication cannot express.

**Why $\gamma$?** One degree of latitude is about 111 km everywhere, but one degree of longitude is $111\,\mathrm{km}\cdot\cos\phi$: 90 km at Tokyo. Raw $(\lambda, \phi)$ degrees are therefore *anisotropic*, and a similarity, which scales both axes equally, would distort shapes. Multiplying longitude by $\cos\bar\phi$ makes one unit east the same length as one unit north. Then the plane is locally conformal and the similarity is metric. The clamp at $10^{-4}$ keeps the division $\lambda = \operatorname{Re}(w)/\gamma$ finite near the poles. Nobody photographs a ski map at the pole, but division by zero has a way of finding a test case.

::: {.concept}
**There are No Dumb Questions (Chapter 5)**

**Q: Wait—why on earth does $i^2 = -1$ have anything to do with rotating a trail map?**
**A:** Think of $i$ as a **90° left-turn instruction**! Start facing East (`+1`). Turn left 90° once: you face North (`+i`). Turn left 90° a *second* time (`i × i = i²`): you now face West (`-1`)! That's why $i^2 = -1$ isn't mystical at all—it is literally the geometry of turning left twice to face backwards!

**Q: Why can't we just use plain `(longitude, latitude)` as `(x, y)` without that $\gamma = \cos\bar\phi$ factor?**
**A:** Because lines of longitude pinch together as you walk north toward the North Pole! At Tokyo's latitude ($35.7^\circ$ N), $1^\circ$ of longitude is only $90.4\text{ km}$ wide while $1^\circ$ of latitude is still $111\text{ km}$ tall. Without $\gamma$, your map behaves like the stretched rubber band in Chapter 4—tilted signboards would shear every $90^\circ$ street corner into a crooked diamond!

**Q: What actually happens if a user accidentally drops both pins on the exact same pixel?**
**A:** Our formula computes $c = (w_2 - w_1) / (z_2 - z_1)$, which tries to divide by $z_2 - z_1 = 0$! That's why both Rust (`pixel_to_gps`) and JavaScript (`createPixelToGpsTransform`) refuse pins closer than `1e-3` px (`"anchors must be distinct pixels"`).
:::

### 5.2 Solving with two pins

Subtract the two equations $w_k = c\,z_k + b$:

$$
w_2 - w_1 = c\,(z_2 - z_1) \quad\Longrightarrow\quad c = \frac{w_2 - w_1}{z_2 - z_1}, \qquad b = w_1 - c\,z_1.
$$

That is the whole fit: one complex division and one multiply-add. The division requires $z_2 \ne z_1$; `pixel_to_gps` rejects pins closer than $10^{-3}$ px (`"anchors must be distinct pixels"`). In code:

```text
scale_rotate = complex_divide(world_2 - world_1, pixel_2 - pixel_1)
translation  = world_1 - complex_multiply(scale_rotate, pixel_1)
```

with `pixel_*` already flipped ($z = x - iy$) and `world_*` already scaled ($w = \gamma\lambda + i\phi$). The struct is `AffineTransform { scale_rotate: c, translation: b, longitude_scale: γ }`.

**Forward** (`apply(x, y)`): form $z = x - iy$, compute $w = cz + b$, and read

$$
\phi = \operatorname{Im} w, \qquad \lambda = \operatorname{Re} w / \gamma.
$$

**Inverse** (`inverse(lat, lon)`), closed form:

$$
z = \frac{(\gamma\lambda - \operatorname{Re} b) + i\,(\phi - \operatorname{Im} b)}{c}, \qquad x = \operatorname{Re} z,\quad y = -\operatorname{Im} z.
$$

**Ground sampling distance** (`meters_per_pixel`): $|c|$ is in degrees of latitude per pixel, so

$$
\mathrm{GSD} = |c| \cdot 111\,320\ \mathrm{m/px}.
$$

(Chapter 8 shows 111 320 m is the *equatorial* degree; at 36° N a meridian degree is 110 973 m, so this GSD reads 0.31 % high. Distances along edges use haversine, not GSD, so routing is unaffected.)

**The same thing as a matrix.** Write $c = p + i\,q$. Then $w = cz + b$ with $z = x - iy$ reads, in real coordinates $(E, N) = (\operatorname{Re} w, \operatorname{Im} w)$:

$$
\begin{bmatrix} E \\ N \end{bmatrix}
=
\begin{bmatrix} p & q \\ q & -p \end{bmatrix}
\begin{bmatrix} x \\ y \end{bmatrix}
+
\begin{bmatrix} \operatorname{Re} b \\ \operatorname{Im} b \end{bmatrix}.
$$

The matrix has determinant $-(p^2 + q^2) < 0$: it maps the left-handed pixel frame onto the right-handed ground frame, with equal scale $\sqrt{p^2+q^2} = |c|$ on both axes. In homogeneous form it is a $3\times3$ matrix with last row $(0, 0, 1)$, the special case of the homography in Chapter 7 with $H_{31} = H_{32} = 0$ and the upper-left block a scaled reflection-rotation.

### 5.3 A worked example, every digit

Two pins on a park board near Chiba:

| | pixel $(x, y)$ | GPS $(\phi, \lambda)$ |
| :----------- | :--------------------- | :-------------------------------- |
| Pin 1 | $(120, 340)$ | $(35.71737, 139.97467)$ |
| Pin 2 | $(800, 340)$ | $(35.71571, 139.98020)$ |

1. Mean latitude $\bar\phi = 35.71654°$, so $\gamma = \cos 35.71654° = 0.8119150$.
2. Flipped pixels: $z_1 = 120 - 340i$, $z_2 = 800 - 340i$, so $z_2 - z_1 = 680$ (the pins are level on the photo).
3. Plane positions: $w_1 = 113.6475395 + 35.71737i$, $w_2 = 113.6520294 + 35.71571i$, so $w_2 - w_1 = 0.0044899 - 0.0016600i$.
4. $c = (w_2 - w_1)/680 = 6.6027796\times10^{-6} - 2.4411765\times10^{-6}\,i$. Its modulus is $7.03961\times10^{-6}$ degrees per pixel, its argument $-20.29°$: the board is turned about 20° clockwise from north.
5. GSD $= 7.03961\times10^{-6}\times 111\,320 = 0.78365$ m/px. Check: the pins are 680 px apart and $|w_2 - w_1|\times 111\,320 = 532.9$ m apart, and $532.9/680 = 0.7837$. ✓
6. $b = w_1 - c\,z_1 = 113.6475772 + 35.7199079i$.
7. **Forward**, the board's centre pixel $(460, 340)$: $z = 460 - 340i$, $w = cz + b$, giving $\phi = 35.71654$, $\lambda = 139.977435$, exactly halfway between the pins, as it must be for the midpoint of a similarity.
8. **Inverse**, a tap at $(35.7165, 139.977)$: $x = 414.913$, $y = 362.728$.

Applying the transform to the pins themselves returns their GPS positions to machine precision (pinned by the Rust test `similarity_transform_is_metric_isotropic_and_exact_at_anchors` and the JS tests of `createPixelToGpsTransform`).

### Math Room: Least squares with $n$ pins (Procrustes in one line)

Imagine trying to pin a slightly stretchy rubber poster onto a wall. With **two** pins, a rigid-plus-zoom transform (a *similarity*: slide, spin, and uniform stretch) has just enough freedom to hit both pins on the nose. Drop **four** pins on a slightly warped trail map, though, and no single spin-and-stretch can hit all four at once. Instead, we imagine attaching little springs from each fitted point to its target pin and letting the poster settle where the **total spring energy** is smallest!

In linear algebra, this is called *least squares*, and in shape matching it is playfully named the **Procrustes problem** (after the Greek myth of Procrustes, who stretched or trimmed guests to fit his bed—except here we stretch the map gently to fit the Earth!).

**First, why complex numbers?** A 2D point $(x, y)$ can be written as $z = x + i y$. Why bother? Because multiplying by a single complex number $c = s(\cos\theta + i\sin\theta)$ **simultaneously stretches by $s$ and rotates by $\theta$**! No $2\times 2$ rotation matrices needed—one number $c$ does both jobs.

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $z_k = x_k - i y_k$ | $k$-th pin in flipped pixel coordinates (px) |
| $w_k = \gamma\lambda_k + i\phi_k$ | $k$-th pin on the local tangent plane (isotropic deg) |
| $c \in \mathbb{C}$ | complex scale-and-rotation factor ($\lvert c\rvert$ = scale, $\arg c$ = rotation) |
| $b \in \mathbb{C}$ | complex translation (where pixel $(0,0)$ lands) |
| $\bar z,\ \bar w$ | average (centroid) of the photo pins and GPS pins |
| $z'_k,\ w'_k$ | shifted coordinates relative to the centroid: $z_k - \bar z$ and $w_k - \bar w$ |

![Left: multiplying a 2D vector by a complex number c rotates and stretches it in one shot. Right: Procrustes maps the centroid z_bar to w_bar and minimizes the red spring residuals.](assets/math_procrustes.png)

**Step-by-step derivation (using only basic calculus!).** We want to choose $c$ and $b$ to minimize the total squared distance ("spring energy"):
$$F(c, b) = \sum_{k=1}^{n} |c z_k + b - w_k|^2.$$
Let's first find the best shift $b$ for any fixed $c$. Write $b = b_x + i b_y$ and let $r_k = c z_k - w_k = u_k + i v_k$. Then $|b + r_k|^2 = (b_x + u_k)^2 + (b_y + v_k)^2$. Taking the ordinary partial derivatives $\partial F / \partial b_x = 0$ and $\partial F / \partial b_y = 0$:
$$2\sum_{k=1}^n (b_x + u_k) = 0 \implies b_x = -\frac{1}{n}\sum_{k=1}^n u_k, \qquad b_y = -\frac{1}{n}\sum_{k=1}^n v_k.$$
Putting $b_x$ and $b_y$ back together as $b = b_x + i b_y$ gives:
$$b = -\frac{1}{n}\sum_{k=1}^n (c z_k - w_k) = \bar w - c\,\bar z.$$
Look how intuitive that is: **the best-fit map always sends the average photo pin $\bar z$ straight to the average GPS pin $\bar w$!**

Now plug $b = \bar w - c\,\bar z$ back into $c z_k + b - w_k$. It simplifies to $c(z_k - \bar z) - (w_k - \bar w) = c z'_k - w'_k$. So we only have one variable left to pick: $c = c_x + i c_y$, minimizing
$$F(c) = \sum_{k=1}^{n} |c z'_k - w'_k|^2.$$
Using the complex identity $|A - B|^2 = |A|^2 + |B|^2 - 2\operatorname{Re}(\overline{A} B)$:
$$F(c) = |c|^2 \sum_{k=1}^n |z'_k|^2 - 2\operatorname{Re}\!\left(\overline{c}\sum_{k=1}^n z'_k \overline{w'_k}\right) + \sum_{k=1}^n |w'_k|^2.$$
Notice that $(c_x^2 + c_y^2) S - 2(c_x P_x + c_y P_y) + \text{const}$ is just an upward-opening parabola in $c_x$ and $c_y$, where $S = \sum |z'_k|^2$ and $P = \sum \overline{z'_k} w'_k$! Setting $\partial F / \partial c_x = 0$ and $\partial F / \partial c_y = 0$ gives $c_x = P_x / S$ and $c_y = P_y / S$, or in one crisp line:
$$c = \frac{\sum_{k=1}^{n} \overline{z'_k}\, w'_k}{\sum_{k=1}^{n} |z'_k|^2}.$$
No matrices, no eigenvalues, no SVD—just one complex fraction! And when $n = 2$, $z'_{1,2} = \mp \Delta z / 2$ and $w'_{1,2} = \mp \Delta w / 2$, so the $\tfrac{1}{2}\overline{\Delta z}$ cancels top and bottom, leaving $c = \Delta w / \Delta z$.

**Worked example.** Suppose three pins have centred pixel coordinates $z'_1 = -100$, $z'_2 = 100$, $z'_3 = 0 + 100i$, and centred plane coordinates $w'_1 = -200$, $w'_2 = 200$, $w'_3 = 0 + 210i$ (say, in metres for simplicity). Then $\sum |z'_k|^2 = 100^2 + 100^2 + 100^2 = 30\,000$. The numerator is $(-100)(-200) + (100)(200) + (-100i)(210i) = 20\,000 + 20\,000 + 21\,000 = 61\,000$. Thus $c = 61\,000 / 30\,000 \approx 2.033$ m/px with zero rotation, splitting the difference between the $2.0$ horizontal scale and $2.1$ vertical scale.

**In the codebase (Rust).** For two pins, [`pixel_to_gps`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L194-L220) computes $c = (w_2 - w_1)/(z_2 - z_1)$ directly via complex division:

```rust
// src/graph/types_and_helpers.rs
let scale_rotate = complex_divide(
    (world_2.0 - world_1.0, world_2.1 - world_1.1),
    (pixel_2.0 - pixel_1.0, pixel_2.1 - pixel_1.1),
);
let scaled_pixel_1 = complex_multiply(scale_rotate, pixel_1);
Ok(AffineTransform {
    scale_rotate,
    translation: (
        world_1.0 - scaled_pixel_1.0,
        world_1.1 - scaled_pixel_1.1,
    ),
    longitude_scale,
})
```

TrailGraph does not use the $n$-pin similarity: when a user places three or more pins, the photo is usually oblique or hand-drawn, so Chapter 7's affine, homography and thin-plate spline models fit better.

**And on the phone (JavaScript).** [`createPixelToGpsTransform`](file:///home/alex/Documents/trailgraph/web/js/coord-math.js#L249-L269) mirrors the Rust code line for line so standalone phone scans produce identical coordinates to machine precision:

```javascript
// web/js/coord-math.js — identical complex similarity on the phone
export function createPixelToGpsTransform(px1, gps1, px2, gps2) {
  const meanLatRad = (((gps1[0] + gps2[0]) / 2) * Math.PI) / 180;
  const longitudeScale = Math.max(Math.cos(meanLatRad), 1e-4);
  const pixel1 = [px1[0], -px1[1]];
  const pixel2 = [px2[0], -px2[1]];
  if (Math.hypot(pixel2[0] - pixel1[0], pixel2[1] - pixel1[1]) < 1e-3)
    return null;
  const world1 = [gps1[1] * longitudeScale, gps1[0]];
  const world2 = [gps2[1] * longitudeScale, gps2[0]];
  const scaleRotate = complexDivide(
    [world2[0] - world1[0], world2[1] - world1[1]],
    [pixel2[0] - pixel1[0], pixel2[1] - pixel1[1]],
  );
  const scaled1 = complexMultiply(scaleRotate, pixel1);
  return {
    scale_rotate: scaleRotate,
    translation: [world1[0] - scaled1[0], world1[1] - scaled1[1]],
    longitude_scale: longitudeScale,
  };
}
```

::: {.exercise}
**Chapter 5 Workshop — Complex Similarities & Procrustes! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Two pins sit at pixels `(0, 0)` and `(100, 0)` on a flat map aligned with true north, corresponding to local plane positions $w_1 = 0$ and $w_2 = 200$ (metres east). Compute $c = (w_2 - w_1)/(z_2 - z_1)$ and the Ground Sample Distance ($\mathrm{GSD}$) in metres per pixel.
- **Level 2 — Field Practice (Intermediate):** Now rotate the signboard $90^\circ$ clockwise so Pin 1 is at `(0, 0)` ($z_1 = 0$) and Pin 2 is at `(0, 100)` ($z_2 = -100i$), while the ground positions are still $w_1 = 0$ and $w_2 = 200$ (metres east). Compute $c = (w_2 - w_1)/(z_2 - z_1)$, its zoom $|c|$, and its rotation angle $\arg c$. Then predict where pixel `(50, 50)` lands!
- **Level 3 — Deep Dive (Difficult):** Using the $n$-pin Procrustes formula $c = \frac{\sum_k \overline{z'_k}\,w'_k}{\sum_k |z'_k|^2}$, prove that rotating every photo pin $z'_k$ by any angle $\theta$ (multiplying each $z'_k$ by $e^{i\theta}$) while keeping $w'_k$ fixed multiplies $c$ by $e^{-i\theta}$, keeping every mapped ground position $c\,z'_k$ completely unchanged! Also explain how `pixel_to_gps` guards against coincident pins.
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. $z_1 = 0$, $z_2 = 100$.
  2. $c = (200 - 0)/(100 - 0) = \mathbf{2.0\text{ m/px}}$ with $0^\circ$ rotation ($\mathrm{GSD} = 2.0\text{ m/px}$).
  *Why it matters in TrailGraph:* One complex division recovers scale and compass bearing simultaneously.

- **Level 2 (Field Practice):**
  1. Compute $c$:
     $$c = \frac{200 - 0}{-100i - 0} = \frac{2}{-i} = \frac{2 \cdot i}{(-i)(i)} = \frac{2i}{+1} = \mathbf{2i}.$$
  2. Read zoom and angle: $|c| = |2i| = \mathbf{2.0\text{ m/px}}$; $\arg(2i) = \mathbf{+90^\circ}$ (rotating photo pixels $90^\circ$ counter-clockwise undoes the signboard's $90^\circ$ clockwise tilt!).
  3. Map pixel `(50, 50)`: first flip $y$ to get $z = 50 - 50i$. Then:
     $$w = c\,z + 0 = (2i)(50 - 50i) = 100i - 100i^2 = \mathbf{100 + 100i}$$
     ($100\text{ m}$ east, $100\text{ m}$ north!).
  *Why it matters in TrailGraph:* Even a sideways signboard becomes perfectly north-up with zero trigonometric `if/else` quadrant bugs.

- **Level 3 (Deep Dive):**
  1. Replace each $z'_k$ by $z^{\text{new}}_k = e^{i\theta} z'_k$. Its conjugate is $\overline{e^{i\theta} z'_k} = e^{-i\theta}\overline{z'_k}$, and its squared length is $|e^{i\theta} z'_k|^2 = |z'_k|^2$ (rotation preserves length!).
  2. Substitute into the Procrustes fraction:
     $$c_{\text{new}} = \frac{\sum_k (e^{-i\theta}\overline{z'_k})\,w'_k}{\sum_k |z'_k|^2} = e^{-i\theta} c.$$
  3. Check the mapped spot: $c_{\text{new}}\,z^{\text{new}}_k = (e^{-i\theta} c)(e^{i\theta} z'_k) = c\,z'_k$!
  4. If all pins share the exact same pixel, $\sum |z'_k|^2 = 0$ (`0 / 0 = NaN`). For $n = 2$, `pixel_to_gps` guards with `(pixel_2.0 - pixel_1.0).hypot(pixel_2.1 - pixel_1.1) < 1e-3`, returning an explicit error instead of dividing by zero.
  *Why it matters in TrailGraph:* Rotational invariance guarantees that how you hold your phone camera never changes the least-squares fit.
:::

**Going further / potential improvements.**
- *Weighted Procrustes*: if some pins are known more accurately (e.g., sharp building corners vs. vague trailheads), weighting each term by $1/\sigma_k^2$ replaces $\bar z, \bar w$ with weighted means and multiplies each term in the numerator and denominator by $1/\sigma_k^2$.
- *Huber or RANSAC similarity*: if a user accidentally mis-clicks one of $n \ge 4$ pins, ordinary least squares pulls the entire map toward the outlier; iteratively reweighted least squares (IRLS) would down-weight it automatically.

> **Under the Hood.** Rust and JavaScript implement the same arithmetic and are tested against the same anchors: `pixel_to_gps` (`src/graph/types_and_helpers.rs`) on the server, `createPixelToGpsTransform` (`web/js/coord-math.js`) on the phone. Both clamp $\gamma$ at $10^{-4}$. The stored map carries the transform as `transform_json` on its `:MapRecord`, so every later reader (overlay, export, routing, the Map view) uses exactly the numbers the scan used.

### 5.4 What the similarity cannot do

- **Perspective.** A photo taken at an angle foreshortens the far side. A similarity scales uniformly, so a strongly oblique photo is wrong at its edges. Use more pins (Chapter 7) or photograph the board square-on.
- **Hand-drawn artwork.** Brochures exaggerate the paths near the entrance and squeeze the far car park. No transform fixes the artist; the error grows with distance from the pins (Chapter 6 says how fast).
- **The curved Earth.** The tangent plane is flat. For boards covering a few kilometres the error is metres at most, and Chapter 8 measures it exactly.

## 6. Conditioning: where to put your pins

Taps are not perfect. On a phone a pin lands a few pixels from where you meant it; call the error $\sigma$ per axis (3 px is realistic). How much does that move a place far from the pins?

::: {.concept}
**Core Concept: Conditioning, Standard Deviation ($\sigma$), and RMS.**
Three everyday statistics words, unpacked from zero:
- **Conditioning**: how touchy a formula is to tiny input jitters. A *well-conditioned* setup (two pins far apart) barely budges if your thumb slips by 3 px; an *ill-conditioned* setup (two pins 1 cm apart) swings the far edge of the map by 30 metres!
- **Standard deviation ($\sigma$)**: the typical size of a random wobble around the bullseye. Saying "your finger tap has $\sigma = 3$ px per axis" means your tap typically misses left/right by around 3 px and up/down by around 3 px.
- **RMS (Root-Mean-Square)**: square every error (so pluses and minuses don't cancel out), take the average (*Mean*), and take the square *Root* to get back into metres or pixels.
:::

### Math Room: The lever formula and pin conditioning

Imagine balancing a long wooden plank on two fingers placed near the middle. Even a tiny 1-millimetre wobble of your fingers makes the far ends of the plank swing wildly up and down! Placing two pins close together on a trail map does the exact same thing—and complex numbers let us calculate the exact "swing factor" in three lines of calculus.

**Variables and notation:**

| Symbol | Meaning |
| :------------------ | :---------------------------------------------- |
| $z_1,\ z_2$ | true pixel coordinates of pins 1 and 2 |
| $\delta_1,\ \delta_2 \in \mathbb{C}$ | small random tap errors on pins 1 and 2 (px) |
| $\sigma$ | per-axis standard deviation of tap error (e.g. $3$ px) |
| $t \in \mathbb{C}$ | dimensionless complex coordinate $(z - z_1)/(z_2 - z_1)$ |
| $\mathrm{GSD}$ | ground sample distance in m/px (scaled by $\lvert c\rvert$) |

```text
  Rigid lever analogy:
        z_1 (wobble d_1)     z_2 (wobble d_2)
             ^                    ^
     ========o====================o================* z (far end)
     t = 0                t = 1                    |t| >> 1
                                                   swings |t|x further!
```

**Step-by-step derivation.** Because $w(z) = c z + b$ is affine in $z$ and passes through $w(z_1) = w_1$ and $w(z_2) = w_2$, we can rewrite it as a weighted combination of the two pin GPS coordinates:
$$w(z) = (1 - t)\,w_1 + t\,w_2, \qquad t = \frac{z - z_1}{z_2 - z_1} \in \mathbb{C}.$$
Notice the geometry of $t$: $t = 0$ at pin 1, $t = 1$ at pin 2, $t = \tfrac{1}{2}$ at their midpoint, and $\operatorname{Im} t \ne 0$ whenever $z$ lies off the straight line connecting the pins.

Now suppose the user's finger misses the true pixels by small amounts $\delta_1$ and $\delta_2$ (while the GPS pins $w_1, w_2$ are exact). Perturbing $z_1$ and $z_2$ changes $t$:
$$\frac{\partial t}{\partial z_1} = \frac{-(z_2 - z_1) + (z - z_1)}{(z_2 - z_1)^2} = \frac{t - 1}{z_2 - z_1}, \qquad \frac{\partial t}{\partial z_2} = \frac{-(z - z_1)}{(z_2 - z_1)^2} = \frac{-t}{z_2 - z_1}.$$
By the chain rule, $\delta t = \frac{(t - 1)\delta_1 - t\,\delta_2}{z_2 - z_1}$. Since $w_2 - w_1 = c\,(z_2 - z_1)$, the resulting ground error $\delta w = (w_2 - w_1)\,\delta t$ simplifies cleanly:
$$\delta w = c\,\bigl[(t - 1)\,\delta_1 - t\,\delta_2\bigr].$$
Assume $\delta_1$ and $\delta_2$ are independent and isotropic with variance $\sigma^2$ in $x$ and $\sigma^2$ in $y$, so $\mathbb{E}|\delta_k|^2 = \sigma^2 + \sigma^2 = 2\sigma^2$ and $\mathbb{E}[\overline{\delta_1}\delta_2] = 0$. Taking the expected squared magnitude:
$$\mathbb{E}|\delta w|^2 = |c|^2 \cdot 2\sigma^2 \cdot \bigl(|1 - t|^2 + |t|^2\bigr).$$
Converting $|c|$ from degrees/px to metres/px ($\mathrm{GSD}$) gives the **RMS ground error**:
$$\text{RMS ground error} = \sqrt{2}\;\sigma \cdot \mathrm{GSD} \cdot \sqrt{|1 - t|^2 + |t|^2}.$$
The multiplier $M(t) = \sqrt{|1 - t|^2 + |t|^2}$ reaches its minimum $1/\sqrt{2} \approx 0.707$ at $t = \tfrac{1}{2}$ (the midpoint between the pins), equals $1$ at each pin ($t = 0$ or $t = 1$), and grows linearly with $|t|$ as you move away from the pins—just like a rigid plank resting on two noisy supports.

**Worked example.** With $\mathrm{GSD} = 0.78$ m/px and $\sigma = 3$ px, consider a point $600$ px perpendicular to the midpoint between the two pins:
- If the pins are **100 px apart**, $t = 0.5 + \frac{600}{100}i = 0.5 + 6i$. Then $|1 - t|^2 + |t|^2 = (0.25 + 36) + (0.25 + 36) = 72.5$, so $\sqrt{72.5} \approx 8.51$, giving an RMS error of $\sqrt{2}\cdot 3\cdot 0.78\cdot 8.51 \approx 28.2$ m.
- If the pins are **800 px apart**, $t = 0.5 + \frac{600}{800}i = 0.5 + 0.75i$, so $\sqrt{0.25 + 0.5625 + 0.25 + 0.5625} = 1.275$, cutting the RMS error to $4.2$ m.

**In the codebase (Rust).** The same sensitivity exists whenever [`pixel_to_gps`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L194-L220) divides by `(pixel_2 - pixel_1)`. It rejects near-coincident pins below $10^{-3}$ px:

```rust
// src/graph/types_and_helpers.rs
if (pixel_2.0 - pixel_1.0).hypot(pixel_2.1 - pixel_1.1) < 1e-3 {
    return Err("anchors must be distinct pixels".into());
}
```

::: {.exercise}
**Chapter 6 Workshop — Mastering the Pin Lever! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Using the lever multiplier $M(t) = \sqrt{|1 - t|^2 + |t|^2}$, evaluate $M(t)$ at three landmarks: Pin 1 ($t = 0$), Pin 2 ($t = 1$), and their exact midpoint ($t = \tfrac{1}{2}$). Why is the midpoint *more* accurate than either pin itself?!
- **Level 2 — Field Practice (Intermediate):** Suppose $\mathrm{GSD} = 1.0\text{ m/px}$ and your tap jitter is $\sigma = 3\text{ px}$ per axis. Compute the lever multiplier $M(t)$ and the RMS ground error $\sqrt{2}\,\sigma\,\mathrm{GSD}\,M(t)$ at a lodge standing collinear with the pins, one full pin-spacing past Pin 2 ($t = 2$).
- **Level 3 — Deep Dive (Difficult):** Expand $|1 - t|^2 + |t|^2$ algebraically (for any complex number $t \in \mathbb{C}$) to prove it equals $2|t - \tfrac{1}{2}|^2 + \tfrac{1}{2}$. Explain why this proves the error contours in `anchor_conditioning.png` are **exact concentric circles** centred at the midpoint—and derive the maximum distance $|z - \bar z|$ from the midpoint where RMS error stays under $5\text{ m}$ when pins are $500\text{ px}$ apart ($\mathrm{GSD} = 0.5\text{ m/px}$, $\sigma = 3\text{ px}$).
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Pin 1 ($t = 0$): $M(0) = \sqrt{1^2 + 0^2} = \mathbf{1.000}$.
  - Pin 2 ($t = 1$): $M(1) = \sqrt{0^2 + 1^2} = \mathbf{1.000}$.
  - Midpoint ($t = \tfrac{1}{2}$): $M(\tfrac{1}{2}) = \sqrt{0.25 + 0.25} = \sqrt{0.5} = \mathbf{1/\sqrt{2} \approx 0.707}$!
  Because the midpoint *averages* two independent shaky taps, opposite wobbles partially cancel out—giving $29\%$ less error than either pin alone!
  *Why it matters in TrailGraph:* Placing your two pins on opposite edges of the trail network puts the heart of your hike right in the $0.707\times$ sweet spot.

- **Level 2 (Field Practice):**
  1. At $t = 2$: $M(2) = \sqrt{|1 - 2|^2 + |2|^2} = \sqrt{1 + 4} = \sqrt{5} \approx \mathbf{2.236}$.
  2. Multiply out RMS ground error:
     $$\sqrt{2} \times 3\text{ px} \times 1.0\text{ m/px} \times 2.236 \approx 1.4142 \times 6.708 \approx \mathbf{9.49\text{ m}}.$$
  *Why it matters in TrailGraph:* Extrapolating even one pin-spacing outside your pins more than triples the error compared to staying between them ($9.49\text{ m}$ vs. $3.00\text{ m}$ at the midpoint!).

- **Level 3 (Deep Dive):**
  1. Let $u = t - \tfrac{1}{2}$, so $t = \tfrac{1}{2} + u$ and $1 - t = \tfrac{1}{2} - u$. Using $|A \pm B|^2 = |A|^2 \pm 2\operatorname{Re}(\bar A B) + |B|^2$:
     $$|1 - t|^2 + |t|^2 = \left(\tfrac{1}{4} - \operatorname{Re}(u) + |u|^2\right) + \left(\tfrac{1}{4} + \operatorname{Re}(u) + |u|^2\right) = 2\left|t - \tfrac{1}{2}\right|^2 + \tfrac{1}{2}.$$
     Because this depends *only* on the radius $|t - \tfrac{1}{2}|$, every equal-error contour is a perfect circle around the midpoint!
  2. Solve $\sqrt{2}(3)(0.5)\sqrt{2|u|^2 + 0.5} \le 5$:
     $$\sqrt{2|u|^2 + 0.5} \le \frac{5}{2.1213} = 2.357 \implies 2|u|^2 + 0.5 \le 5.556 \implies |u| \le 1.590.$$
     Since $|u| = |z - \bar z| / 500\text{ px}$, error stays under $5\text{ m}$ anywhere within $1.590 \times 500 = \mathbf{795\text{ px}}$ of the midpoint!
  *Why it matters in TrailGraph:* Gives an exact geometric radius inside which two pins stay rock-solid.
:::

**Going further / potential improvements.**
- *Live conditioning warning in the UI*: `web/` could compute $\mathrm{GSD} \cdot \sqrt{|1-t|^2 + |t|^2}$ at the photo corners as soon as two pins are placed, and warn the user ("Pins are close together; corner error may exceed 20 m") before they run a scan.

**Numbers.** Take the worked example's 0.78 m/px, $\sigma = 3$ px and a place 600 px to the side of the pins' midpoint.

- Pins **100 px apart**: $t = 0.5 + 6i$, factor $\sqrt{0.25 + 36 + 0.25 + 36} = 8.51$, RMS error $\sqrt{2}\cdot 3\cdot 0.78\cdot 8.51 = 28.2$ m. You could miss the trailhead.
- Pins **800 px apart**: $t = 0.5 + 0.75i$, factor $1.275$, RMS error 4.2 m.

![Spread your pins. Left: the error multiplier √(|1−t|² + |t|²) over a board for two pin placements. Right: why — a rigid lever pivoting on two noisy pins swings far at its ends.](assets/anchor_conditioning.png)

> **The Big Picture.** Put your two pins far apart, on opposite sides of the area you care about, and on things you can identify precisely on the satellite view (a building corner, a bridge, a lift station). Two pins close together are like holding a long plank by two fingers in the middle: a tiny wobble of your fingers swings the ends wildly.

## 7. Beyond similarity: affine, homography and the thin-plate spline

### 7.1 A ladder of models

::: {.concept}
**Core Concept: The 4-Rung Transform Ladder.**
Think of four everyday ways to place a printed map onto a table:
1. **Similarity** (2 pins): a rigid **sticker**—you can slide it, spin it, and zoom it evenly, but you cannot squish it.
2. **Affine** (3 pins): a **parallelogram**—you can now stretch sideways differently from up-and-down, and tilt it (shear), while parallel lines stay parallel.
3. **Homography** (4+ pins): a **tilted window pane**—what a camera actually sees when you photograph a flat signboard from the side. Rectangles turn into trapezoids, straight lines stay straight, and parallel trail edges meet at a vanishing horizon.
4. **Thin-plate spline** (4+ pins): a **flexible rubber sheet** pinned down with thumbtacks—it bends smoothly between pins so every single pin lands *exactly* on its target.
:::

![The four-rung transform ladder: (1) Similarity spins, slides, and zooms evenly; (2) Affine adds shear and unequal axis stretch; (3) Homography introduces perspective convergence toward a horizon; (4) Thin-plate spline bends a rubber sheet smoothly through every thumbtack pin.](assets/concept_transform_ladder.png)

| Pins | Model | Degrees of freedom | What it can express |
| :---- | :------------------- | :------------- | :--------------------------- |
| 2 | similarity | 4 | translate, rotate, uniform scale |
| 3 | affine | 6 | + shear and different scales per axis |
| ≥ 4 | homography (least squares) | 8 | + perspective (parallel lines meet at a horizon) |
| ≥ 4 | homography + thin-plate spline | 8 + $n$ | + smooth bending, exact at every pin |

Each rung fits more, and each costs more pins and more risk: a richer model chases tap noise (much like trying to connect three shaky coffee stains with a roller-coaster track instead of a ruler). The figure below runs the experiment: a true ground grid seen in a photo, taps with $\sigma = 6$ px, and the grid each model reconstructs.

![The trade-off. Grey: the true ground grid in the photo; colour: the grid one fit reconstructs from noisy taps. On a square-on board (top) the similarity wins (mean error 9.2 px, affine 12.5 px, homography 14.5 px): the extra freedom only fits the noise. On an oblique panorama (bottom) it loses badly (101 px, against 25.2 px affine and 19.5 px homography).](assets/transform_tradeoffs.png)

> **The Big Picture.** More pins let the app bend the photo more, which is what a tilted panorama needs and exactly what a flat town map does *not* need. On a flat map, extra flexibility just follows your shaky taps. That is why two pins stay the default, and more pins are offered for oblique maps.

::: {.concept}
**There are No Dumb Questions (Chapter 7)**

**Q: If a thin-plate spline hits EVERY pin with zero error, why shouldn't TrailGraph always use a thin-plate spline even on a flat city map?**
**A:** Because your finger taps aren't perfect! On a flat map photographed straight-on, the true map has *zero* bending. If you give a rubber sheet 12 extra degrees of freedom, it dutifully twists and ripples the city blocks just to hit every 4-pixel finger wobble—making the streets *between* your pins worse (overfitting!). Simple models beat flexible models whenever reality is simple.

**Q: Wait—what does a "horizon" mean on a flat photo of a signboard?**
**A:** Imagine tilting a flat checkerboard so far back that its parallel lines converge to a line across the sky. Mathematically, that line is where the homography's denominator $h_3(x, y) = H_{31}x + H_{32}y + H_{33} = 0$! Cross past it and the formula divides by a negative number, flipping the universe upside down behind the camera—which is why `src/rectify.rs` guards every pin against falling near the horizon!
:::

### 7.2 Three pins: the affine map

Three non-collinear pins determine the six parameters of $\mathbf{x}' = A\mathbf{x} + \mathbf{t}$ exactly (two linear equations per pin). Collinear pins do not; `Rectification::fit` treats pins whose spread across their main axis is below 2 % of the spread along it (`MIN_PIN_SPREAD_RATIO`) as collinear and refuses (`"one line"`).

### 7.3 Four or more pins: the homography

::: {.story}
**History: Renaissance Painters & Alberti's Veil (1435).**
In 1435, the Florentine architect Leon Battista Alberti stretched a grid of threads inside a wooden frame ("Alberti's veil") so painters could trace 3D scenes onto a flat canvas in true perspective. Five centuries later, that exact projective geometry—a $3\times 3$ **homography**—is what your phone uses when you stand off to the side of a crowded ski signboard to dodge a tour group.
:::

::: {.profile}
![Leon Battista Alberti (1404–1472)](assets/portraits/alberti.png){.portrait}

**Leon Battista Alberti (1404–1472)** — *The Renaissance Polymath Who Codified Perspective.*
Architect, cryptographer, linguist, and author of *De Pictura* (1435), Alberti wrote the first mathematical recipe for perspective drawing: place a flat transparent veil between your eye and the world, and trace where each straight light ray pierces the glass. That ray-piercing geometry is literally a $3\times 3$ homography! Every time TrailGraph un-tilts an oblique signboard photo, it runs Alberti's 1435 veil in reverse.
:::

![How homogeneous coordinates work: (Left) Every 3D point on the same pinhole light ray—like (x, y, 1) and (2x, 2y, 2)—hits the exact same pixel on the z = 1 image plane after dividing by the third coordinate. (Right) Adding that third coordinate '1' unlocks sliding (translation) and perspective inside one single 3×3 matrix multiply.](assets/concept_homogeneous_projection.png)

A **homography** maps the plane through a projective transformation: in homogeneous coordinates $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$, $H \in \mathbb{R}^{3\times3}$ defined up to scale (8 degrees of freedom). It is exactly what a pinhole camera does to a flat ground plane. Each correspondence $(x, y) \mapsto (u, v)$ gives two linear equations in the nine entries $\mathbf{h}$ of $H$:

::: {.symbols}
**Symbol Decoder:**
- $\tilde{\mathbf{x}}, \tilde{\mathbf{w}}$ (**wave / tilde hat**): *homogeneous coordinates*—we tack an extra `1` onto a 2D point `(x, y)` to make `(x, y, 1)`, so sliding and perspective division fit inside a single $3\times 3$ matrix multiply.
- $\sim$ (**wave**): "equal up to an overall scale factor" (because dividing `(w_1, w_2, w_3)` by `w_3` gives the exact same 2D point even if you multiply all entries of $H$ by 10).
- $\mapsto$ (**arrow with bar**): "gets mapped/sent to" (point `(x, y)` lands at `(u, v)`).
- $\mathbb{R}^{3\times 3}$: a $3$-by-$3$ grid of ordinary real numbers.
:::

$$
\begin{bmatrix}
-x & -y & -1 & 0 & 0 & 0 & u x & u y & u \\
0 & 0 & 0 & -x & -y & -1 & v x & v y & v
\end{bmatrix} \mathbf{h} = \mathbf{0}.
$$

Stacking $n \ge 4$ pins gives $A\mathbf{h} = 0$ with $A \in \mathbb{R}^{2n \times 9}$; the least-squares solution with $\|\mathbf{h}\| = 1$ is the right singular vector of $A$ for its smallest singular value, equivalently the eigenvector of $A^\top A$ for its smallest eigenvalue. That is the **Direct Linear Transform** (DLT).

### Math Room: Why normalize first (Hartley normalization)

First, a quick detour into **homogeneous coordinates**—one of the neatest tricks in 2D geometry. A regular 2D point $(x, y)$ can't be *translated* by a $2\times 2$ matrix, because any $2\times 2$ matrix sends $(0, 0)$ to $(0, 0)$. Adding a third coordinate `1` to make $\tilde{\mathbf{x}} = (x, y, 1)^\top$ fixes translation, *and* lets a $3\times 3$ matrix $H$ do perspective division: compute $(w_1, w_2, w_3)^\top = H \tilde{\mathbf{x}}$, then divide by $w_3$ to get $(u, v) = (w_1/w_3,\; w_2/w_3)$.

Now comes the numerical trap. In the Direct Linear Transform (DLT), we stack each pin's equations into a matrix $A$ and find the vector $\mathbf{h}$ (the 9 entries of $H$) that minimizes $\|A\mathbf{h}\|^2$ by finding the smallest eigenvector of $A^\top A$. Why does feeding raw pixel coordinates into $A^\top A$ blow up?

**Variables and notation:**

| Symbol | Meaning |
| :-------------- | :-------------------------------------------------- |
| $(x, y)$ | source coordinate on the ground plane (km, around $1$) |
| $(u, v)$ | target coordinate in the photo (pixels, around $1000$) |
| $A \in \mathbb{R}^{2n \times 9}$ | stacked DLT matrix |
| $\kappa(M)$ | **condition number**: ratio of biggest stretch to smallest stretch of matrix $M$ |
| $T,\ T'$ | $3\times 3$ shift-and-scale matrices normalizing source and target |
| $\hat H$ | homography solved on the nicely scaled points |

![Left: Hartley normalization shifts the centroid to (0, 0) and scales the cloud so its average distance is sqrt(2). Right: Newton's method inverting a curved 2D map.](assets/math_hartley_newton.png)

**Why raw numbers break floating-point math.** Look at one row of $A$:
$$[-x,\ -y,\ -1,\ 0,\ 0,\ 0,\ u x,\ u y,\ u].$$
If $(u, v) \approx (1000, 800)$ px and $(x, y) \approx (1, 1)$ km, the entries in that single row range from $1$ up to $1000$. When we compute $A^\top A$, we multiply entries together: $(ux)^2 \approx 10^6$ sits in the same matrix as $1 \cdot 1 = 1$! Think of trying to weigh a feather while standing on a scale with an elephant: in 64-bit floating-point arithmetic, a condition number $\kappa(A^\top A) \ge 10^{10}$ means the tiny "feather" direction (the smallest eigenvector we actually want!) gets swamped by rounding noise from the elephant. Even worse, changing units from km to m changes the answer!

**Hartley's fix (1997).** Before building $A$, apply a translation and uniform scale $T$ to the source points and $T'$ to the target points so that:
1. the centroid of each point set is at the origin $(0, 0)$, and
2. the mean Euclidean distance from the origin is $\sqrt{2}$ (so a typical point is near $(\pm 1, \pm 1)$).

Solve the DLT on the normalized points to obtain $\hat H$, then undo the normalizations:
$$\tilde{\mathbf{w}}_{\text{norm}} \sim \hat H \tilde{\mathbf{x}}_{\text{norm}} \implies T'\tilde{\mathbf{w}} \sim \hat H T \tilde{\mathbf{x}} \implies H = T'^{-1} \hat H T.$$
Because every coordinate is now $O(1)$, $A^\top A$ is well-conditioned and the solution is completely invariant to translations, rotations, or unit changes in either coordinate system.

**Worked example.** Suppose four photo pins have $(u, v)$ around $(640, 480)$ with average distance $300$ px from their centroid. Then $s = \sqrt{2} / 300 \approx 0.004714$, and the normalization matrix is
$$T' = \begin{bmatrix} s & 0 & -640 s \\ 0 & s & -480 s \\ 0 & 0 & 1 \end{bmatrix}.$$
Every normalized pin now has coordinates near $[-1.5, 1.5]$, matching the normalized ground pins.

**In the codebase (Rust).** [`fit_homography`](file:///home/alex/Documents/trailgraph/src/rectify.rs#L352-L374) in `src/rectify.rs` calls `hartley_normalize` on both point sets, builds the $9\times 9$ normal matrix, extracts `smallest_eigenvector_9`, and conjugates back:

```rust
// src/rectify.rs
let (source_norm, source_pts) = hartley_normalize(source);
let (target_norm, target_pts) = hartley_normalize(target);
// ... accumulate normal_matrix from source_pts, target_pts ...
let norm_h = smallest_eigenvector_9(normal_matrix);
let target_denorm = invert_3x3(&target_norm)?;
let h = multiply_3x3(
    &multiply_3x3(&target_denorm, &norm_h),
    &source_norm,
);
```

The figure generator in `docs/assets/generate_figures.py` re-implements the exact same algorithm in NumPy (`hartley_normalization`, `fit_homography_dlt`).

::: {.exercise}
**Pattern-Interrupt Challenge #8 — Homogeneous Coordinates by Hand!**
1. Why did Hartley pick $\sqrt{2}$ as the target average distance from the origin instead of $1$? (*Hint*: where does the typical corner point $(1, 1)$ sit?)
2. Show that if $H$ maps $\tilde{\mathbf{x}} = (x, y, 1)^\top$ to $\tilde{\mathbf{w}} = (w_1, w_2, w_3)^\top$, multiplying every entry of $H$ by any nonzero number $\alpha$ (say $\alpha = 7$) produces the *exact same* 2D output pixel $(u, v)$.
:::

::: {.solution}
**Step-by-Step Solution:**
1. A "typical" normalized point whose $x$ and $y$ coordinates are both around $1$ sits at $(1, 1)$. By Pythagoras, its Euclidean distance from $(0, 0)$ is:
   $$\sqrt{1^2 + 1^2} = \mathbf{\sqrt{2}} \approx 1.414.$$
   Scaling the cloud so its average radius is $\sqrt{2}$ makes the typical $x$, $y$, and homogeneous `1` coordinate all live around magnitude $1$, keeping every column of the DLT matrix balanced!
2. Replace $H$ with $\alpha H$. Then the homogeneous output becomes:
   $$(\alpha H)\tilde{\mathbf{x}} = \alpha(H\tilde{\mathbf{x}}) = (\alpha w_1,\; \alpha w_2,\; \alpha w_3)^\top.$$
   Now divide the first two entries by the third entry to recover ordinary 2D coordinates:
   $$u = \frac{\alpha w_1}{\alpha w_3} = \frac{w_1}{w_3}, \qquad v = \frac{\alpha w_2}{\alpha w_3} = \frac{w_2}{w_3}.$$
   The $\alpha$ cancels top and bottom completely! That is why a $3\times 3$ homography matrix has 9 numbers but only **8 degrees of freedom**, and why we write $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$ ("equal up to scale").
:::

**Going further / potential improvements.**
- *Direct SVD vs. normal equations*: forming $A^\top A$ squares the condition number ($\kappa(A^\top A) = \kappa(A)^2$). With Hartley normalization $\kappa(A)$ is small enough that $A^\top A$ is accurate, though a direct thin SVD of $A$ (e.g., via Jacobi SVD) avoids squaring the condition number altogether.
- *Non-linear Sampson error refinement*: DLT minimizes algebraic error $\|A\mathbf{h}\|$, not geometric pixel reprojection error $\sum \|\mathbf{w}_k - \pi(H\mathbf{x}_k)\|^2$; a few Levenberg–Marquardt steps after DLT would minimize true pixel error.

**The horizon guard.** A homography divides by its third coordinate $h_3(\mathbf{x}) = H_{31}x + H_{32}y + H_{33}$. Where $h_3 \to 0$ lies the horizon line; beyond it points come back from infinity on the other side, mirrored. Noisy pins can put the fitted horizon *between* pins. `src/rectify.rs` calls a point "behind the horizon" when its projective weight falls below `HORIZON_WEIGHT_FRACTION` = 0.2 of the smallest weight at a pin; if any pin is behind it, the homography is discarded and an affine map is used under the spline instead.

### 7.4 The thin-plate spline: exact at every pin

::: {.story}
**History: Shipbuilders' Wooden Splines & Lead "Ducks" (1700s → 1989).**
Before CAD software, 18th-century shipwrights drew smooth boat hulls by bending thin, springy strips of wood—called **splines**—around heavy lead weights shaped like little **ducks** sitting on the drafting floor. In 1989, biostatistician Fred Bookstein generalized that bent-strip physics into 2D *thin-plate splines* to compare biological shapes and skulls—and TrailGraph uses Bookstein's exact steel-plate formula to un-bend artistic mountain panoramas.
:::

A painted ski panorama is not even a photograph: the artist bends ridges and exaggerates the slopes skiers care about. On Togakushi, a least-squares homography through the 13 lift stations (positions from OpenStreetMap) misses them by 2–64 px (RMS 32 px; leave-one-out up to 78 px), a single affine map by up to 89 px. So, after the homography, TrailGraph fits the **residuals** with a thin-plate spline:

$$
f(\mathbf{p}) = \underbrace{\mathbf{a}_0 + A\,\mathbf{p}}_{\text{affine part}} + \sum_{k=1}^{n} \mathbf{c}_k\, U\bigl(\|\mathbf{p} - \mathbf{p}_k\|\bigr), \qquad U(r) = r^2 \ln r,
$$

with the side conditions $\sum_k \mathbf{c}_k = 0$ and $\sum_k \mathbf{c}_k\,\mathbf{p}_k^\top = 0$, solved as one $(n+3)\times(n+3)$ linear system per output coordinate. The spline passes exactly through every pin and, among all interpolants, minimizes the bending energy $\iint (f_{xx}^2 + 2f_{xy}^2 + f_{yy}^2)\,dx\,dy$, the energy of a thin steel plate pinned at the control points (Bookstein 1989). Its kernel is `thin_plate_kernel` in `src/rectify.rs` ($r^2\ln r$, with $U(0) = 0$).

![The backward model of `src/rectify.rs` on a synthetic panorama (perspective plus a mountain bulge), 13 pins. A homography alone leaves pin errors of tens of pixels; homography + thin-plate spline passes through every pin and bends smoothly between them.](assets/rectification.png)

### Math Room: Backward models and Newton's method

`Rectification` fits the map **plane $\to$ photo** (kilometres east/north $\mathbf{p}$ to photo pixels $\mathbf{x}$), which feels backwards! Why fit backwards, and how do we invert a rubber-sheet thin-plate spline when we need to go the other way?

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $\mathbf{p} \in \mathbb{R}^2$ | position on the flat ground plane (km east, north) |
| $\mathbf{x} \in \mathbb{R}^2$ | pixel coordinate in the original photo (px) |
| $f(\mathbf{p})$ | backward model: homography + thin-plate spline |
| $J_f(\mathbf{p}) \in \mathbb{R}^{2\times 2}$ | **Jacobian**: the 2D matrix of partial derivatives $\partial f / \partial \mathbf{p}$ |
| $\det J_f(\mathbf{p})$ | local area stretch factor; a negative sign means the sheet folded over! |

```text
  Rendering (backward):               Mapping vertices (forward):
  Rectified pixel p                   Photo vertex x
        |                                   |
        |  evaluate f(p) directly           |  solve f(p) = x
        v  (no holes, 1 call/px)            v  via 2D Newton's method
  Sample photo at x                   Place vertex at p in rectified map
```

**Why backward for rendering.** To draw a north-up rectified PNG, we visit every output pixel $\mathbf{p}$ on a neat grid and ask: *"which pixel of the original photo should I copy here?"* Evaluating $\mathbf{x} = f(\mathbf{p})$ gives that exact spot, so every single output pixel gets filled cleanly with **zero holes**. (If we had fitted photo $\to$ plane instead, throwing photo pixels forward onto the grid would leave ugly blank gaps wherever the photo is stretched!)

**Why 2D Newton for the forward direction.** Later, when our computer-vision code traces a trail vertex $\mathbf{x}$ in the photo, we need the ground coordinate $\mathbf{p}$ that lands at $\mathbf{x}$, i.e. we must solve $f(\mathbf{p}) = \mathbf{x}$. Because $f$ contains the nonlinear rubber-sheet term $\sum \mathbf{c}_k r^2 \ln r$, we can't solve it with algebra alone.

Remember **Newton's method** from first-year calculus for finding a root $g(p) = 0$? You approximate the curve by its tangent line and jump to where the tangent hits zero: $p_{\text{new}} = p - g(p)/g'(p)$. In 2D, the derivative $g'(p)$ becomes the $2\times 2$ **Jacobian matrix** $J_f(\mathbf{p})$ of partial derivatives, and dividing by $g'$ becomes multiplying by $J_f(\mathbf{p})^{-1}$:
$$\mathbf{p}_{m+1} = \mathbf{p}_m - \alpha\, J_f(\mathbf{p}_m)^{-1}\bigl(f(\mathbf{p}_m) - \mathbf{x}\bigr).$$
Starting from the base homography's inverse $\mathbf{p}_0$, each step replaces the curved spline with a flat tangent plane (see the right panel of `math_hartley_newton.png` above!). If a full step ($\alpha = 1$) accidentally overshoots, we halve $\alpha \to \tfrac{1}{2}, \tfrac{1}{4}, \dots$ until the pixel error shrinks. We stop as soon as the error is below $0.01$ px (`NEWTON_TOLERANCE_PX`), usually in 3–5 steps!

**Watch out for fold-overs!** What does $\det J_f(\mathbf{p})$ mean geometrically? A tiny $1\times 1$ square on the ground gets mapped to a parallelogram of area $|\det J_f|$ in the photo. If two pins are placed backwards, the rubber sheet creases and **folds over itself**, flipping the sign of $\det J_f$. Any pixel where $\det J_f$ flips sign is left transparent, and any pin causing a fold is rejected immediately.

**Worked example.** Suppose $f(p_x, p_y) = (100 p_x + 2 p_y^2,\; 100 p_y)$ and we want $f(\mathbf{p}) = (102, 100)$. Starting from the base guess $\mathbf{p}_0 = (1.02, 1.00)$ gives $f(\mathbf{p}_0) = (104, 100)$, an error of $(2, 0)$ px. The Jacobian at $\mathbf{p}_0$ is $\begin{bmatrix} 100 & 4 \\ 0 & 100 \end{bmatrix}$. One Newton step subtracts $J_f^{-1}(2, 0)^\top = (0.02, 0)^\top$, landing at $\mathbf{p}_1 = (1.00, 1.00)$, where $f(\mathbf{p}_1) = (102, 100)$ with zero error!

**In the codebase (Rust).** [`source_to_rectified`](file:///home/alex/Documents/trailgraph/src/rectify.rs#L814-L861) implements Newton with backtracking:

```rust
// src/rectify.rs
let jacobian = self.backward.jacobian(plane_point)?;
let det = jacobian[0] * jacobian[3] - jacobian[1] * jacobian[2];
if det.abs() < 1e-12 {
    return None;
}
let step = [
    (jacobian[3] * error[0] - jacobian[1] * error[1]) / det,
    (-jacobian[2] * error[0] + jacobian[0] * error[1]) / det,
];
```

::: {.profile}
![Sir Isaac Newton (1643–1727)](assets/portraits/newton.png){.portrait}

**Sir Isaac Newton (1643–1727)** — *Chasing Roots Down Tangent Lines.*
While locked away at his family farm in Woolsthorpe during the Great Plague of 1665–1666, Newton co-invented calculus and devised an iterative recipe to solve polynomial equations by approximating curves with straight tangent lines. Three and a half centuries later, TrailGraph's `source_to_rectified` uses the 2D version of Newton's tangent-hopping method to invert warped mountain panoramas to within $0.01$ pixels!
:::

::: {.profile}
![Carl Gustav Jacob Jacobi (1804–1851)](assets/portraits/jacobi.png){.portrait}

**Carl Gustav Jacob Jacobi (1804–1851)** — *The Architect of Local Stretch & Fold Detection.*
A relentlessly energetic Prussian mathematician who famously urged students *"Invert, always invert!"*, Jacobi formalized the matrix of partial derivatives now called the **Jacobian** ($J_f$). Its determinant $\det J_f$ measures how much a curved map stretches or compresses a tiny square of ground—and flips sign the exact instant a warped ski panorama tries to fold over itself!
:::

::: {.exercise}
**Chapter 7 Workshop — Homographies, Newton & Fold-Over Detection! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Why did Hartley pick $\sqrt{2}$ (not $1$) as the target average radius from the origin when normalizing pixel coordinates? And why is `NEWTON_TOLERANCE_PX = 0.01` px more than accurate enough on a signboard with $\mathrm{GSD} = 2\text{ m/px}$?
- **Level 2 — Field Practice (Intermediate):** Prove that multiplying every entry of a $3\times 3$ homography matrix $H$ by any nonzero scalar $\alpha$ (say $\alpha = 7$) produces the *exact same* 2D mapped pixel $(u, v)$ after homogeneous division. Then check how a single 1D Newton step $p_1 = p_0 - g(p_0)/g'(p_0)$ solves $g(p) = p^2 - 9 = 0$ starting from $p_0 = 4$!
- **Level 3 — Deep Dive (Difficult):** Suppose a user accidentally swaps the GPS coordinates of Pin 3 and Pin 4 on an oblique ski panorama, causing the fitted thin-plate spline to crease and fold back over itself. Explain (a) what happens to the sign of $\det J_f(\mathbf{p})$ across the crease, (b) what goes wrong in `source_to_rectified`'s $2\times 2$ inverse formula when $\det J_f(\mathbf{p}) = 0$, and (c) why `src/rectify.rs` rejects both `det.abs() < 1e-12` and wrong-sign determinants at fit time!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. A "typical" normalized point with $x \approx 1$ and $y \approx 1$ sits at $(1, 1)$, whose distance from $(0, 0)$ is $\sqrt{1^2 + 1^2} = \mathbf{\sqrt{2}} \approx 1.414$. Scaling the cloud to mean radius $\sqrt{2}$ puts $x$, $y$, and the homogeneous `1` on the exact same $O(1)$ footing!
  2. At $\mathrm{GSD} = 2\text{ m/px}$, $0.01\text{ px}$ is just **$2\text{ centimetres}$** on the mountain—$300\times$ tighter than phone GPS noise!
  *Why it matters in TrailGraph:* Hartley normalization prevents $10^{10}$ condition numbers, and $0.01\text{ px}$ Newton stops cleanly in 3–5 steps.

- **Level 2 (Field Practice):**
  1. Let $H\tilde{\mathbf{x}} = (w_1, w_2, w_3)^\top$. Multiplying $H$ by $\alpha \ne 0$ gives $(\alpha H)\tilde{\mathbf{x}} = (\alpha w_1, \alpha w_2, \alpha w_3)^\top$. Dividing by the third entry cancels $\alpha$:
     $$u = \frac{\alpha w_1}{\alpha w_3} = \frac{w_1}{w_3}, \qquad v = \frac{\alpha w_2}{\alpha w_3} = \frac{w_2}{w_3}.$$
  2. For $g(p) = p^2 - 9$, $g'(p) = 2p$. Starting from $p_0 = 4$: $g(4) = 7$, $g'(4) = 8$, so $p_1 = 4 - 7/8 = \mathbf{3.125}$ (already within $0.125$ of the exact root $3$ in one step; one more step hits $3.0025$!).
  *Why it matters in TrailGraph:* Quadratic convergence lets Newton invert a curved thin-plate spline for thousands of trail vertices in milliseconds.

- **Level 3 (Deep Dive):**
  1. On an unfolded map, $\det J_f(\mathbf{p})$ keeps one consistent sign everywhere (preserving handedness). Across a crease where the sheet folds back over itself, $\det J_f(\mathbf{p})$ crosses **$0$** and **flips sign**!
  2. Inside `source_to_rectified`, the $2\times 2$ inverse step divides by `det`: at `det == 0` the tangent plane collapses onto a 1D line and the Newton step explodes to `Infinity` / `NaN`.
  3. Checking `det.abs() < 1e-12` prevents division-by-zero blowups, and rejecting wrong-sign determinants at fit time catches swapped pins immediately with an actionable message (*"pin N folds the map over"*).
  *Why it matters in TrailGraph:* Protects hikers from corrupted, inverted ski runs caused by a single mis-clicked pin.
:::

**Going further / potential improvements.**
- *Analytic Jacobian*: computing $J_f$ analytically from $\nabla (r^2 \ln r) = (2\ln r + 1)\,\mathbf{r}$ would avoid 4 extra evaluations of $f$ per Newton step and eliminate finite-difference step-size tuning.
- *Smoothing spline (TPS with $\lambda > 0$)*: adding a regularization term $\lambda I$ to the TPS kernel matrix $K$ lets the spline smooth out minor pin-tap noise instead of fitting every pixel of jitter exactly.

**The extent.** The rectified image covers the pins' bounding box grown by 25 % of its larger side (`EXTENT_MARGIN_FRACTION`), cropped to where the photo is actually seen (a 160 × 160 probe grid), and sampled north-up at one `meters_per_pixel` so that its longer side is 1.5 × the work image's (clamped to the server's minimum and maximum). The result has an exact north-up similarity (`Rectification::transform`), so storage, overlay, export and routing never know a panorama was involved.

> **Under the Hood.** Pins arrive as `extra_anchors: [{"px": [x, y], "gps": [lat, lon]}]` next to the two classic anchors (`POST /api/maps`). `process_map_image` (`src/lib.rs`) fits `Rectification::fit`, renders the rectified PNG (transparent outside the photo), maps traced edges and POIs with `rectify_extraction` / `rectify_plan_pois`, keeps the **original** photo (`maps/{id}-original.jpg`, longest side ≤ 2560 px) and stores the model as `original_model_json`. The Map view (§9.6) and *Refresh VLM* use that original: asking a VLM to read the stretched, half-transparent rectified PNG made it invent a grid of park words on the Niseko map (§16.4). The reply's `rectification` object reports `{control_points, model, base_rms_px, meters_per_pixel, width, height}`, `model` being `affine`, `homography+spline` or `affine+spline`.

## 8. The Earth is not flat (but nearly)

::: {.story}
**History: Gerardus Mercator's 1569 Sailor's Cheat.**
In 1569, Flemish cartographer Gerardus Mercator published a world map that famously blew Greenland up to look as big as Africa. He didn't do it out of vanity—he did it so 16th-century sailors could lay a straight wooden ruler on a chart and steer **one constant compass heading** across the ocean without doing spherical trigonometry in a storm. Four hundred years later, Google Maps accidentally revived Mercator's 1569 sailor's cheat for the web (Web Mercator, §8.4), which is why TrailGraph's Leaflet tiles also live on a stretched sphere!
:::

::: {.profile}
![Gerardus Mercator (1512–1594)](assets/portraits/mercator.png){.portrait}

**Gerardus Mercator (1512–1594)** — *The Cartographer Whose 1569 Cheat Still Runs Your Browser.*
Born Geert de Kremer in Flanders (he Latinized his name to *Mercator*, "merchant"), he was an engraver, globe-maker, and mathematician who also coined the word *Atlas*. By stretching latitude spacing proportional to $\sec\phi = 1/\cos\phi$ to match the east–west squeeze, he made angles everywhere locally **conformal**—a decision that still determines how Leaflet places every tile on your phone screen.
:::

::: {.concept}
**Core Concept: Ellipsoid & Taylor Series (From Zero!).**
- **Ellipsoid**: a sphere slightly squished at the North and South Poles because the Earth spins once every 24 hours. Earth's equator bulges outward by about $21.4$ km relative to the poles (flattening $f = 1/298.257$).
- **Taylor series**: a universal zoom-in recipe invented by Brook Taylor in 1715. Zoom in close enough on *any* smooth curved surface and it looks first like a flat line (linear term), then a gentle parabola (quadratic term), then a cubic, and so on:
  $$f(x + h) = f(x) + f'(x)\,h + \frac{1}{2}f''(x)\,h^2 + \dots$$
  Below, Taylor's second-order formula exposes the exact origin of our $1.53$ m flat-plane error!
:::

### 8.1 WGS84 in two radii

GPS positions are on the WGS84 ellipsoid: semi-major axis $a = 6\,378\,137$ m, flattening $f = 1/298.257223563$, eccentricity $e^2 = f(2 - f)$. At latitude $\phi$ the surface has two principal radii of curvature:

$$
M(\phi) = \frac{a(1 - e^2)}{(1 - e^2\sin^2\phi)^{3/2}} \ \ (\text{north–south}), \qquad
N(\phi) = \frac{a}{(1 - e^2\sin^2\phi)^{1/2}} \ \ (\text{east–west}).
$$

A degree of latitude is $M\pi/180$ and a degree of longitude $N\cos\phi\,\pi/180$. At 36.75° N (Hakuba, Togakushi): $N/M = 1.0043268$, and a meridian degree is 110 972.96 m, so the constant 111 320 m (the *equatorial* degree, $a\pi/180$) overstates north–south distances by 0.3127 %. At 35.7° N (Tokyo): $N/M = 1.00444$, meridian degree 110 953.75 m.

### 8.2 How wrong is the tangent plane?

`pixel_to_gps` treats $(\gamma\lambda, \phi)$ as a flat, isotropic plane. On the ellipsoid it is neither exactly flat nor exactly isotropic: east–west distances are $N\cos\phi\,\Delta\lambda$ and north–south $M\Delta\phi$, and $\gamma = \cos\bar\phi$ ignores the factor $N/M$. The figure measures the consequence for a perfectly drawn map whose two pins are placed by the formulas above, compared against exact WGS84 positions.

![Left: the error of the two-anchor (γ·lon, lat) similarity against WGS84 on a perfectly drawn map at 36.75° N, as a function of map size. Right: edge lengths by haversine on a 6 371 km sphere against WGS84 (Vincenty): a direction-dependent scale bias below 0.5 %.](assets/tangent_plane_error.png)

| Map half-size | worst error, $\gamma = \cos\bar\phi$ | worst error, $\gamma = \cos\bar\phi\cdot N/M$ |
| :---------------- | :---------------------- | :-------------------------- |
| 0.5 km | 1.53 m | 0.011 m |
| 4.4 km | 13.96 m | 0.81 m |
| 10.4 km | 35.4 m | 4.6 m |

Two lessons. First, for park and town boards (≤ 1 km) the error is below typical GPS noise; for a 4 km ski area it is comparable to GPS noise, and well below the artist's distortion. Second, almost all of it is the missing factor $N/M$: an *anisotropy* of 0.43 % that no similarity can absorb. Using $\gamma = \cos\bar\phi\cdot N(\bar\phi)/M(\bar\phi)$ would cut it by more than ten. That is a one-line improvement left for the future, deliberately: it would change stored transforms, and the stored `transform_json` must stay readable by older clients.

### Math Room: Where the tangent-plane residual comes from

Because the Earth spins, it bulges slightly at the equator like a squished grapefruit: its north–south curvature radius $M(\bar\phi)$ is about $0.43\,\%$ smaller than its east–west curvature radius $N(\bar\phi)$ at mid-latitudes. Using a 2D **Taylor expansion** (just the multivariable version of $f(x + h) \approx f(x) + f'(x)h + \tfrac{1}{2}f''(x)h^2$), we can see *exactly* where our $1.53$ m error on a $0.5$ km map comes from—and how one multiplication shrinks it by $100\times$!

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $\bar\phi,\ \bar\lambda$ | centre latitude and longitude of the map (radians) |
| $\Delta\phi,\ \Delta\lambda$ | small offsets from the centre (radians) |
| $M(\bar\phi),\ N(\bar\phi)$ | north–south and east–west radii of curvature (m) |
| $E,\ N_{\text{orth}}$ | true local east and north distances on the ellipsoid (m) |
| $r$ | distance from the map centre (m) |

```text
  Ellipsoid surface near (phi_bar, lambda_bar):
     N-S radius M < E-W radius N  (by ~0.43% at mid-latitudes)
     
     Pure gamma = cos(phi_bar) assumes M = N --> stretch error ~0.0043 r
     Corrected gamma = cos(phi_bar) * N/M    --> only r^2/R error left!
```

**Step-by-step derivation.** Expanding the true east and north distances $(E, N_{\text{orth}})$ in $(\Delta\lambda, \Delta\phi)$ up to second-order (quadratic) terms:
$$E \approx \underbrace{N\cos\bar\phi\,\Delta\lambda}_{\text{linear}} - \underbrace{N\sin\bar\phi\,\Delta\phi\,\Delta\lambda}_{\text{quadratic}} + \dots$$
$$N_{\text{orth}} \approx \underbrace{M\,\Delta\phi}_{\text{linear}} + \underbrace{\tfrac{1}{2}N\sin\bar\phi\cos\bar\phi\,\Delta\lambda^2}_{\text{quadratic}} + \dots$$
Look at the **linear part** first: $E_{\text{lin}} = N(\cos\bar\phi\,\Delta\lambda)$ and $N_{\text{lin}} = M\,\Delta\phi$.
In `pixel_to_gps`, we flatten the Earth by plotting $(\gamma\,\Delta\lambda,\; \Delta\phi)$ with $\gamma = \cos\bar\phi$. That turns $(\gamma\,\Delta\lambda,\; \Delta\phi)$ into $(N\cdot(\gamma\,\Delta\lambda),\; M\cdot\Delta\phi)$: **east–west is stretched by $N$, while north–south is stretched by $M$!** Because $N/M \approx 1.0043$, a circle on the photo becomes a slightly squished $0.43\,\%$ oval on the Earth. A rigid similarity can't fix an oval, leaving a linear error of roughly $(N/M - 1)\,r \approx 0.0043\,r$.

Now watch the magic trick: if we set $\gamma = \cos\bar\phi \cdot \frac{N(\bar\phi)}{M(\bar\phi)}$, then $N\cos\bar\phi\,\Delta\lambda = M \cdot (\gamma\,\Delta\lambda)$! Both axes are stretched by the *exact same* factor $M$, so the linear part becomes a **100 % exact similarity**! All that remains are the tiny **quadratic terms** (caused by meridians converging toward the poles), which scale like $r^2 / R$ and stay tiny until $r$ exceeds $10$ km (as shown in Figure `tangent_plane_error.png`).

**Worked example.** At $\bar\phi = 36.75°$ N and $r = 500$ m:
- With $\gamma = \cos\bar\phi$: linear anisotropy $\approx 0.00433 \times 500\text{ m} \approx 2.16$ m (reduced to $1.53$ m depending on pin orientation).
- With $\gamma = \cos\bar\phi \cdot N/M$: linear error is $0$, and the quadratic term $\sim \frac{500^2}{6.37\times 10^6}\sin(36.75°) \approx 0.023$ m (actually $0.011$ m after two pins absorb part of it).

**In the codebase (Rust).** [`pixel_to_gps`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L194-L202) uses the simple $\gamma = \cos\bar\phi$ (clamped at $10^{-4}$ for polar safety), while [`haversine`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L149-L158) computes edge lengths on a $6\,371\,000$ m sphere:

```rust
// src/graph/types_and_helpers.rs
let longitude_scale = (((gps_anchor_1.0 + gps_anchor_2.0) / 2.0)
    .to_radians())
    .cos()
    .max(1e-4);
```

::: {.profile}
![Brook Taylor (1685–1731)](assets/portraits/taylor.png){.portrait}

**Brook Taylor (1685–1731)** — *Approximating Any Curve with Simple Polynomials.*
An English mathematician, harpsichordist, and painter who published *Methodus Incrementorum* in 1715, Taylor showed how any smooth curve can be peeled apart into a constant, a straight slope, a quadratic bend, and smaller higher-order ripples. Whenever engineers ask *"how big is the error of treating a curved Earth as flat over 500 metres?"*, Taylor's quadratic term gives the answer on the back of an envelope.
:::

::: {.exercise}
**Chapter 8 Workshop — Flat Maps on a Squished Planet! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** At Tokyo's latitude ($\phi = 35.7^\circ$ N, $\cos 35.7^\circ \approx 0.812$), how many kilometres wide is $1^\circ$ of latitude vs. $1^\circ$ of longitude? (Use $111.32\text{ km}$ per equatorial degree.)
- **Level 2 — Field Practice (Intermediate):** Look at the Taylor expansion of the ellipsoid in §8.2. At the equator ($\bar\phi = 0^\circ$), what is $\sin\bar\phi$, and which quadratic error terms vanish completely? Next, compute the map half-size $r$ (in km) where the spherical curvature error $r^2 / (2R)$ first reaches $1\text{ metre}$ (take $R = 6\,371\,000\text{ m}$).
- **Level 3 — Deep Dive (Difficult):** Two ski-lift towers lie directly north–south of each other at $(36.750^\circ\text{ N}, 137.850^\circ\text{ E})$ and $(36.760^\circ\text{ N}, 137.850^\circ\text{ E})$ ($\Delta\phi = 0.010^\circ$, $\Delta\lambda = 0$). Compute their exact haversine distance $d$ using $R = 6\,371\,000\text{ m}$, and compare it to the WGS84 meridian length ($110\,972.96\text{ m/deg}$ at $36.75^\circ$ N). What is the percentage difference—and why does it never change which route Dijkstra picks?
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - $1^\circ$ of latitude (north–south): $\approx \mathbf{111.3\text{ km}}$ (or $110.95\text{ km}$ on the WGS84 ellipsoid).
  - $1^\circ$ of longitude (east–west): $111.32 \times 0.812 \approx \mathbf{90.4\text{ km}}$.
  *Why it matters in TrailGraph:* That $111\text{ vs. }90$ ratio is exactly why `pixel_to_gps` multiplies longitude by $\gamma = \cos\bar\phi$!

- **Level 2 (Field Practice):**
  1. At $\bar\phi = 0^\circ$, $\sin 0^\circ = \mathbf{0}$, so **both** quadratic terms ($-N\sin\bar\phi\,\Delta\phi\,\Delta\lambda$ and $\tfrac{1}{2}N\sin\bar\phi\cos\bar\phi\,\Delta\lambda^2$) disappear completely! Geometrically, meridians cross the equator parallel to each other.
  2. Solve $r^2 / (2R) = 1\text{ m}$:
     $$r = \sqrt{2 \times 6\,371\,000} = \sqrt{12\,742\,000} \approx 3\,570\text{ m} \approx \mathbf{3.57\text{ km}}.$$
  *Why it matters in TrailGraph:* You can map an entire $7\text{ km} \times 7\text{ km}$ ski area before Earth's spherical curvature reaches even $1$ metre!

- **Level 3 (Deep Dive):**
  1. Since $\Delta\lambda = 0$, the haversine simplifies to $h = \sin^2(\Delta\phi / 2)$, so $2R\arcsin\sqrt{h} = R\cdot\Delta\phi_{\text{rad}}$!
  2. Convert $\Delta\phi = 0.010^\circ$ to radians: $0.010 \times \pi / 180 = 1.74533 \times 10^{-4}\text{ rad}$.
  3. Multiply by $R = 6\,371\,000\text{ m}$:
     $$d_{\text{haversine}} = 6\,371\,000 \times 1.74533 \times 10^{-4} \approx \mathbf{1\,111.95\text{ m}}.$$
  4. True WGS84 meridian length: $0.010 \times 110\,972.96 = \mathbf{1\,109.73\text{ m}}$ — a tiny **$+0.20\%$** bias ($2.2\text{ m}$ over $1.1\text{ km}$).
  5. Because that $0.2\%$ scale factor multiplies *every* edge on a local map almost uniformly, scaling every trail length by $1.002$ never changes which route has the shortest total length!
  *Why it matters in TrailGraph:* Lets both Rust and JavaScript use fast spherical haversine with zero routing regressions.
:::

**Going further / potential improvements.**
- *Backwards-compatible $N/M$ correction*: as noted in §8.2, multiplying `longitude_scale` by $N(\bar\phi)/M(\bar\phi)$ would cut sub-kilometre projection error by $>100\times$. Adding a `version` field to `transform_json` would let new clients use $N/M$ while still reading legacy maps.

### 8.3 Haversine and the radius question

::: {.concept}
**Core Concept: Haversine (Crow-Flies Distance on a Ball).**
On a flat sheet of paper, Pythagoras gives distance as $\sqrt{\Delta x^2 + \Delta y^2}$. On a round planet, straight lines curve over the horizon, so **haversine** ("half-versed-sine", an old navigation trig shortcut) measures the shortest *great-circle* arc along the surface of a sphere.
:::

Edge lengths (`dist_m`, the routing weight) use the haversine formula on a sphere:

$$
h = \sin^2\!\frac{\Delta\phi}{2} + \cos\phi_1\cos\phi_2\sin^2\!\frac{\Delta\lambda}{2}, \qquad d = 2R\arcsin\sqrt{h}.
$$

The server uses $R = 6\,371\,000$ m (`haversine` in Rust), the standalone phone code $R = 6\,371\,008.8$ m (the IUGG mean radius, `haversineMeters` in `web/js/standalone-graph.js`, and the same in `poi-keywords.js`). The 8.8 m difference is a relative 1.4 ppm: 1.4 mm per kilometre. Both are within the sphere's own error against the ellipsoid, a direction-dependent bias below 0.5 % (right panel above), which affects all edges of a small map almost equally and therefore never changes which route is shortest.

**In the codebase (Rust).** Here is [`haversine`](file:///home/alex/Documents/trailgraph/src/graph/types_and_helpers.rs#L149-L158) in full—notice how every degree is converted to radians (`.to_radians()`) before calling `.sin()` or `.cos()`:

```rust
// src/graph/types_and_helpers.rs
pub fn haversine(from: (f64, f64), to: (f64, f64)) -> f64 {
    let earth_radius_meters = 6_371_000.0_f64;
    let from_lat_rad = from.0.to_radians();
    let to_lat_rad = to.0.to_radians();
    let delta_lat = (to.0 - from.0).to_radians();
    let delta_lon = (to.1 - from.1).to_radians();
    let half_chord = (delta_lat / 2.0).sin().powi(2)
        + from_lat_rad.cos() * to_lat_rad.cos()
            * (delta_lon / 2.0).sin().powi(2);
    2.0 * earth_radius_meters * half_chord.sqrt().asin()
}
```

### 8.4 Web Mercator, and a correction

Leaflet draws in **Web Mercator** (EPSG:3857): $X = R\lambda$, $Y = R\ln\tan(\pi/4 + \phi/2)$ on a sphere of $R = 6\,378\,137$ m, with $2^{z}$ scaling per zoom level $z$ and 156 543.03392 m per pixel at zoom 0 (`MERCATOR_METERS_PER_PIXEL_AT_ZOOM_0`). The photo overlay is placed by an affine CSS matrix through three projected corners (`AffineImageOverlay`, `web/js/affine-image-overlay.js`), so *inside* the photo, positions are interpolated linearly in Mercator $Y$, whereas paths and POIs are projected exactly. The two disagree by Mercator's curvature in latitude. At 35.7° N, measured as the midpoint deviation of a north–south span, in ground metres:

| Span | 1 km | 2 km | 4 km | 10 km |
| :--------------- | :------------- | :------------- | :------------- | :----------- |
| deviation | 0.014 m | 0.056 m | 0.226 m | 1.41 m |

Across a 4 km map $\cos\phi$ itself varies by 0.045 % from one edge to the other. (Earlier versions of `ARCHITECTURE.md` said "under 0.1 m over ~4 km" and "0.02 %"; the 0.02 % is the variation about the mean, half the span, and the Mercator figure was low by about a factor of two. Both are fixed there now.) A quarter of a metre over a whole ski area is still invisible next to GPS noise.

## 9. Screens, pinches and North

### 9.1 The view as a similarity

Leaflet keeps a *layer* coordinate system (Web Mercator pixels at the current zoom, unrotated) and the *screen*. With the leaflet-rotate plugin the screen is the layer rotated by the bearing $\beta$ about the view centre. In complex screen coordinates (both $y$ down, so here no flip is needed), with $\ell$ a layer point, $s$ its screen point, $\ell_c$ the layer point at the screen centre $s_c$, and zoom factor $k = 2^{\Delta z}$ relative to the layer's zoom:

$$
s = s_c + k\,e^{i\beta}\,(\ell - \ell_c).
$$

That is a similarity again, the same algebra as Chapter 5.

### 9.2 Pinch and twist about the focal point

Two fingers move from $f_1, f_2$ to $f'_1, f'_2$. The gesture is the unique similarity of the screen that maps the old finger pair onto the new one, in one complex division:

$$
q = \frac{f'_2 - f'_1}{f_2 - f_1}, \qquad s' = f' + q\,(s - f), \qquad f = \tfrac{1}{2}(f_1 + f_2),\ f' = \tfrac{1}{2}(f'_1 + f'_2).
$$

$|q|$ is the ratio of finger distances (zoom by $\log_2|q|$ levels) and $\arg q$ the change of finger angle (rotate the bearing by $\arg q$). The map content under the fingers' midpoint must stay under it. Solve for the new centre: the layer point under $f$ before the gesture is $\ell_f = \ell_c + (s_c\text{-relative})$, i.e. $\ell_f = \ell_c + (f - s_c)/(k e^{i\beta})$; after it, with $k' = k|q|$ and $\beta' = \beta + \arg q$, we need $f' = s_c + k'e^{i\beta'}(\ell_f - \ell'_c)$, hence

$$
\ell'_c = \ell_f - \frac{f' - s_c}{k' e^{i\beta'}}.
$$

> **The Big Picture.** Pinching and twisting is the same trick as the two pins: two fingers before, two fingers after, and the map does the one stretch-turn-slide that keeps the spot under your fingers under your fingers.

![Pinch, rotation and North. (1) Pinch + twist is a similarity about the focal point. (2) Everything that must stay glued sits in one rotating frame. (3) The 320-pixel drift war story. (4) In the Map view, the photo's own North at the view centre.](assets/pinch_rotation.png)

### 9.3 One rotating frame for everything that must stay glued

Tiles (`tilePane`), path and POI vectors (`overlayPane`), the photo (`photo` pane) and Cypher hit highlights all live in leaflet-rotate's single `rotatePane`. They share one projection (`map.latLngToLayerPoint`, which the plugin leaves unrotated) and one CSS rotation about one pivot, so they cannot drift relative to each other. DOM markers (the user puck, the B badge) sit in the non-rotating `norotatePane` and are re-projected by the plugin, because a puck should not spin with the map: its *arrow* turns by itself (§21.4). `AffineImageOverlay` needs no rotate handler for that reason. `scripts/verify-rotated-map.mjs` checks it in Firefox at bearings 0°, 17.5°, 45°, …, 315°: the worst photo ↔ path offset is 0.83 px at every bearing (the same sub-pixel residual as North-up, so rotation adds no drift), vector ↔ DOM marker ≤ 0.02 px.

### 9.4 War story: the 320-pixel drift

During a two-finger pinch *with* rotation, POI dots and route lines slid off the photo, up to about 320 px at zoom 16 with bearings between 9° and 54°, and snapped back only when the fingers lifted.

The cause was two clocks. Leaflet draws SVG paths once per zoom level, in layer pixels for the pixel origin at that time, and during a zoom animation moves the path container with a translate + scale on every frame (`_updateTransform`) until `zoomend` re-projects them. leaflet-rotate additionally calls the renderer's `_update()` on every `rotate` event. Mid-pinch that **re-based** the container (`_topLeft`, `_zoom`, position, viewBox) on the *current fractional zoom* while the paths were still projected for the *old* one. The photo, positioned by its own CSS transform, stayed right; the paths were drawn at the wrong scale about the wrong origin.

The fix, `web/js/rotation-render-sync.js` (`installRotationRenderSync`), makes the rotate handler re-base only when the path geometry matches the current zoom and pixel origin (`isRendererGeometryCurrent`); otherwise it applies the same transform a zoom frame would, on the same animation frame as the photo and markers. `scripts/verify-map-interactions.mjs` now reads the photo's *in-flight* computed CSS transform on every sampled frame of a scripted pinch and compares it with the drawn SVG POI dots.

### 9.5 War story: tile seams under rotation

North-up, Leaflet hides the anti-aliased edges between 256 px tiles with `mix-blend-mode: plus-lighter`: two complementary half-transparent edge pixels add up to one opaque pixel. Rotated by leaflet-rotate, the edges are no longer complementary, and the dark map background shows through as a fine grid of lines: 3 152–3 345 background pixels on a 390 × 844 phone viewport at DPR 2, at 45°, 135°, 225° and 315°.

The fix is deliberately low-tech. While the bearing is off North, the map container gets the class `map-rotated`, and `ios-glass.css` makes each tile 257 px so that it overlaps its right and bottom neighbours by 1 CSS px (it is placed by its top-left corner); normal blending keeps the overlap from drawing a brighter line. Measured seam pixels: 0 at every bearing.

The fix had a sequel. `syncRotatedTileClass` first toggled the class on every `rotate` event. During a pinch near North, the finger twist moved the bearing back and forth across 0°, so every tile was resized and the tile container's GPU layer created and destroyed frame by frame: the map *blinked*. Three pinch-out/in pairs with ±1.2° of finger wobble flipped the class 7 times. Now `shouldMarkMapRotated` (`web/js/map-orientation.js`) adds the class as soon as the map is off North but removes it only once the gesture is over, a hysteresis of exactly one gesture. A related constant is the SVG renderer's padding: a 390 × 844 viewport has half-diagonal $\tfrac{1}{2}\sqrt{390^2 + 844^2} = 465$ px, and padding $(0.5 + 0.7)\times 390 = 468$ px still covers it after any rotation without a redraw.

### 9.6 North-lock, the compass, and the photo's own North

The round compass above the zoom buttons follows `map.getBearing()` on every `rotate` event (coral North needle). A tap eases the map back to 0° (`easeOutCubic`, shortest rotation by `shortestRotationDegrees`); a second tap within 320 ms and 30 px is a double tap (`classifyCompassTap`) and toggles **North lock** (`setNorthLocked`): the map snaps to 0° and two-finger rotation is switched off until the next double tap.

The **Map view** draws everything on the *original* photo instead of satellite tiles: a custom Leaflet CRS (`createOriginalImageCrs`, `web/js/original-map-crs.js`) projects real GPS positions onto the photo's pixels with the stored model (`T⁻¹`: GPS → original pixel), so paths, POIs, route, the B badge, the user puck, Cypher hits and taps are drawn on the painting without any change to the code that draws them. Beyond a panorama's horizon a pixel has no exact GPS position; each `LatLng` the CRS creates therefore carries the pixel it came from, and `project` returns that pixel unchanged, so pan and zoom round trips are exact everywhere.

On an oblique panorama, North on the painting is different at every pixel. `northBearingOnImage(projection, x, y)` (`web/js/original-image-projection.js`) measures it: it maps a short step north and south of the pixel's GPS position ($\pm 10^{-5}$ degrees of latitude) back into the photo and takes the angle of that step, $\operatorname{atan2}(\Delta x, -\Delta y)$, clockwise from the photo's up. The compass in the Map view shows that angle at the view centre, and "North-up" in the Map view means turning the painting so that *its* North at the centre points up. Togakushi, painted looking south, opens at bearing 111.8° with North 0.04° off screen-up and the whole turned painting on screen.

**In the codebase (JavaScript): placing the signboard with a CSS `matrix()`.** To glue the signboard photo onto Leaflet's map layer without redrawing pixels on every pan, [`computeImageLayerMatrix`](file:///home/alex/Documents/trailgraph/web/js/coord-math.js#L298-L307) computes the 6 numbers of an affine CSS transform from three projected corners:

```javascript
// web/js/coord-math.js — 3 corners → CSS matrix(a, b, c, d, e, f)
export function computeImageLayerMatrix(
  topLeft, topRight, bottomLeft, imageWidth, imageHeight,
) {
  return {
    a: (topRight.x - topLeft.x) / imageWidth,
    b: (topRight.y - topLeft.y) / imageWidth,
    c: (bottomLeft.x - topLeft.x) / imageHeight,
    d: (bottomLeft.y - topLeft.y) / imageHeight,
    e: topLeft.x,
    f: topLeft.y,
  };
}
```

::: {.exercise}
**Chapter 9 Workshop — Pinches, Bearings & Rotating Tiles! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A phone screen is `390 × 844` CSS pixels. Compute its half-diagonal $\tfrac{1}{2}\sqrt{390^2 + 844^2}$ and verify why Leaflet's SVG renderer padding of `468` px covers the entire screen even when the map is rotated $45^\circ$!
- **Level 2 — Field Practice (Intermediate):** Two fingers rest on the screen at $f_1 = (100, 300)$ and $f_2 = (200, 300)$ ($100\text{ px}$ apart horizontally). You spread and twist them $90^\circ$ counter-clockwise to $f'_1 = (150, 400)$ and $f'_2 = (150, 200)$ ($y$ points **down**!). Compute $q = (f'_2 - f'_1)/(f_2 - f_1)$, the zoom change $\log_2|q|$, and the rotation angle $\arg q$.
- **Level 3 — Deep Dive (Difficult):** Using `computeImageLayerMatrix` (`web/js/coord-math.js`), suppose a `1000 × 500` photo's three projected layer corners are `topLeft = (100, 200)`, `topRight = (600, 200)`, and `bottomLeft = (100, 450)`. Compute all 6 CSS matrix coefficients `(a, b, c, d, e, f)` and verify where pixel `(500, 250)` (the photo's exact centre) lands on the layer!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  $$\tfrac{1}{2}\sqrt{390^2 + 844^2} = \tfrac{1}{2}\sqrt{152\,100 + 712\,336} = \tfrac{1}{2}\sqrt{864\,436} \approx \mathbf{464.9\text{ px}}.$$
  Because $468 > 464.9$, the padded SVG canvas covers every corner of the rotating phone screen at *any* angle from $0^\circ$ to $360^\circ$ without clipping trails!
  *Why it matters in TrailGraph:* Prevents disappearing trail lines near screen corners while spinning the map.

- **Level 2 (Field Practice):**
  1. Before: $f_2 - f_1 = 100$. After: $f'_2 - f'_1 = (150 - 150) + i(200 - 400) = -200i$.
  2. Divide: $q = -200i / 100 = \mathbf{-2i}$.
  3. Scale $|q| = 2 \implies \log_2(2) = \mathbf{+1.0}$ full Leaflet zoom level; $\arg(-2i) = \mathbf{-90^\circ}$ ($90^\circ$ counter-clockwise in $y$-down screen space).
  *Why it matters in TrailGraph:* Keeps the exact trail junction under your fingers glued to your fingertips during simultaneous pinch + rotate!

- **Level 3 (Deep Dive):**
  1. Plug into `computeImageLayerMatrix`:
     - $a = (600 - 100)/1000 = \mathbf{0.5}$, $b = (200 - 200)/1000 = \mathbf{0}$,
     - $c = (100 - 100)/500 = \mathbf{0}$, $d = (450 - 200)/500 = \mathbf{0.5}$,
     - $e = \mathbf{100}$, $f = \mathbf{200}$.
  2. Apply the CSS matrix to photo centre $(x, y) = (500, 250)$:
     $$X = a x + c y + e = 0.5(500) + 0 + 100 = \mathbf{350}, \qquad Y = b x + d y + f = 0 + 0.5(250) + 200 = \mathbf{325}.$$
     Check: $(350, 325)$ is the exact midpoint between `(100, 200)` and `(600, 450)`! ✓
  *Why it matters in TrailGraph:* Lets the browser's GPU draw the signboard at 60 FPS inside `rotatePane` with zero drift (`≤ 0.83 px`) at every bearing.
:::

::: {.concept}
**Try It Live in Julia — `notebooks/01_geometry_and_rectification.jl` (Part II Lab):**
Want to feel the seesaw lever $M(t)$ blow up when two pins sit too close, compare all four rungs of the transform ladder on the real 13-pin Togakushi ski panorama (`maps/togakushi_ski.png`) with live 2D Newton inversion steps and $\det J_f(\mathbf{p})$ fold-over heatmaps, measure flat $\gamma = \cos\bar\phi$ against ellipsoidal $\cos\bar\phi\cdot(N/M)$ and Vincenty geodesics, or twist a signboard with two fingertips via $q = (f'_2 - f'_1)/(f_2 - f_1)$? Open `notebooks/01_geometry_and_rectification.jl` in Pluto (`julia --project=notebooks -e 'using Pluto; Pluto.run()'`)!
:::

\newpage

# Part III. Seeing: computer vision

## Zero-Prerequisites Toolkit: Pixels, Histograms & Convolutions

Before we ask a computer to spot ski slopes and footpaths in a photo, let's unpack three bedrock ideas of computer vision from scratch—no signal-processing background required!

::: {.concept}
**Core Concept: What a Photo Really Looks Like to a Computer.**
To your eyes, a signboard photo shows green runs, orange lifts, and white snow. To Rust and JavaScript, a photo is just a giant 2D spreadsheet of integers from `0` to `255`—three numbers `(R, G, B)` per cell! Three tools turn that giant spreadsheet into geometry:
1. **Histogram**: tally how many pixels fall into each brightness or colour bucket (like sorting coins by size into 256 jars). A map of dark ink on light paper produces a two-humped histogram (one mountain of paper pixels, one smaller hill of ink pixels).
2. **Convolution (the sliding stamp)**: slide a small grid of weights—called a **kernel**—over every pixel, multiply matching neighbours by the kernel's weights, and add them up!
   - A flat kernel where every weight is `1/9` averages a $3\times 3$ patch (**blurring** out camera noise).
   - A kernel like `[1, -2, 1]` measures how much the centre pixel sticks up above its left and right neighbours (**second derivative**, spotting bright ridges!).
3. **Binary mask**: a yes/no (`true`/`false`) grid of the exact same size as the photo: `true` means *"this pixel looks like trail ink"*, `false` means *"background."*
:::

```text
  Tiny 1D convolution with ridge kernel [1, -2, 1]:
    Flat snow:   [ 90, 90, 90 ] -> 1(90) - 2(90) + 1(90) =    0 (flat!)
    Bright line: [ 40, 90, 40 ] -> 1(40) - 2(90) + 1(40) = -100 (RIDGE!)
    Dark ink:    [ 90, 30, 90 ] -> 1(90) - 2(30) + 1(90) = +120 (RIDGE!)
```

The vision pipeline turns pixels into a graph. On the server it is `process_map_image` in `src/lib.rs`: decode and shrink to the work image, find the map artwork, compute *evidence* (where are the paths?), trace it into a skeleton graph, classify each edge's style, bridge gaps, then merge POIs and transpose to GPS. On the phone without a server, `web/js/map-analysis.js` and `skeleton-graph.js` run a reduced copy of the same steps.

![The CV pipeline on a synthetic park signboard: (1) the photo; (2) the map artwork mask (fill chroma, closing, holes filled; title and table excluded); (3) the binary walkway mask; (4) the Zhang–Suen skeleton; (5) the graph after RDP simplification, with POIs snapped perpendicularly and a Dijkstra route from Gate to Cafe.](assets/cv_pipeline.png)

## 10. Colour that matches the eye

### 10.1 From sRGB to CIE Lab

::: {.concept}
**Core Concept: CIE $L^*a^*b^*$ Colour Space.**
Cameras record Red, Green, and Blue (RGB) light, which mixes brightness and colour together—so a cloud's shadow over white snow makes all three RGB numbers plummet at once. **CIE $L^*a^*b^*$** splits every colour into three eye-friendly knobs:
- $L^*$ (**lightness**): how bright it is, from $0$ (pitch black) to $100$ (bright snow).
- $a^*$: how **green** (negative) vs. **red** (positive) it is.
- $b^*$: how **blue** (negative) vs. **yellow** (positive) it is.
Shadows change $L^*$, leaving $a^*$ and $b^*$ almost untouched!
:::

![Why TrailGraph switches from RGB to CIE Lab: (Left) Under a cloud shadow, a green ski run's RGB numbers drop together so far that it ends up closer in RGB to grey rock (84) than to sunlit green (115)! (Right) In CIE Lab, shadow only drops lightness L* while keeping (a*, b*) in the exact same green cluster, miles away from neutral rock and snow near (0, 0).](assets/concept_lab_vs_rgb.png)

A camera's sRGB triple $(R, G, B) \in \{0,\dots,255\}^3$ is gamma-encoded and perceptually uneven: equal RGB distances do not look equally different, and a white-balance cast shifts all three numbers at once. Every colour decision in TrailGraph is made in **CIE $L^*a^*b^*$** instead (`srgb_to_lab` in `src/classical.rs`, `rgbaToLabPlanes` in `web/js/raster-ops.js`):

1. **Linearize** each channel $v = C/255$ (IEC 61966-2-1):
$$ v_{\mathrm{lin}} = \begin{cases} v/12.92, & v \le 0.04045,\\ \left(\dfrac{v + 0.055}{1.055}\right)^{2.4}, & v > 0.04045. \end{cases} $$
2. **To CIE XYZ** (D65 white):
$$ \begin{bmatrix} X\\ Y\\ Z \end{bmatrix} = \begin{bmatrix} 0.4124564 & 0.3575761 & 0.1804375\\ 0.2126729 & 0.7151522 & 0.0721750\\ 0.0193339 & 0.1191920 & 0.9503041 \end{bmatrix} \begin{bmatrix} R_{\mathrm{lin}}\\ G_{\mathrm{lin}}\\ B_{\mathrm{lin}} \end{bmatrix}, $$
normalized by the D65 white point $(X_n, Y_n, Z_n) = (0.95047,\ 1.00000,\ 1.08883)$ to $(x, y, z) = (X/X_n, Y/Y_n, Z/Z_n)$.
3. **Compress** with the piecewise cube root
$$ f(t) = \begin{cases} t^{1/3}, & t > 0.008856,\\ 7.787\,t + \tfrac{16}{116}, & t \le 0.008856, \end{cases} $$
$$ L^* = 116 f(y) - 16, \qquad a^* = 500\,\bigl(f(x) - f(y)\bigr), \qquad b^* = 200\,\bigl(f(y) - f(z)\bigr). $$

$L^* \in [0, 100]$ is lightness, $a^*$ the green–red axis, $b^*$ the blue–yellow axis. Three derived quantities are used everywhere:

- **Colour difference** (CIE76): $\Delta E_{76}(\mathbf{c}_1, \mathbf{c}_2) = \|\mathbf{c}_1 - \mathbf{c}_2\|_2$ (`lab_delta_e`).
- **Chroma** (colourfulness): $C^* = \sqrt{a^{*2} + b^{*2}}$ (`lab_chroma`). Blacks, whites and greys have $C^* < 14$; paper and snow are below 5.
- **Hue angle**: $h = \operatorname{atan2}(b^*, a^*) \bmod 360°$ (`lab_hue_deg`), partitioned by `style::family_of` into red, orange, yellow, green, blue and purple.

::: {.symbols}
**Symbol Decoder:**
- **Single bars** $|x|$: the plain size of a single number, ignoring minus signs ($|-5| = 5$).
- **Double bars** $\|\mathbf{c}_1 - \mathbf{c}_2\|_2$: a 2D/3D **ruler** measuring the straight-line length of an arrow/vector via Pythagoras ($\sqrt{\Delta L^{*2} + \Delta a^{*2} + \Delta b^{*2}}$). The little subscript `2` means ordinary crow-flies *Euclidean* distance (whereas $\|\mathbf{q}\|_\infty = \max(|x|, |y|)$ is the "king's move on a chessboard" distance).
- $\Delta$ (capital Greek *Delta*): "change in" or "difference between two points" ($\Delta E$ = difference in colour).
:::

### Math Room: Why the cube root, and why $0.008856$

Turn on a dim lamp in a dark room and it feels *much* brighter; turn on a second identical lamp and it barely feels twice as bright. Our eyes compress brightness like a **cube root** ($t^{1/3}$), which is why CIE Lab uses $t^{1/3}$ to measure lightness $L^*$.

There is just one catch from first-year calculus: what is the derivative of $f(t) = t^{1/3}$? It is $f'(t) = \tfrac{1}{3}t^{-2/3}$, which **shoots off to $+\infty$ as $t \to 0$**! On a real camera sensor, dark shadows always have tiny random noise ($t \approx 0.001 \pm 0.0005$). Multiplying that tiny noise by a nearly vertical slope would blow it up into giant blotches of fake lightness! So near zero, the CIE committee snipped off the vertical tip of $t^{1/3}$ and glued on a gentle straight-line ramp instead.

**Variables and notation:**

| Symbol | Meaning |
| :----------------- | :----------------------------------------------- |
| $t \in [0, 1]$ | normalized light intensity ($X/X_n$, $Y/Y_n$, or $Z/Z_n$) |
| $f(t)$ | Lab perceptual transfer function |
| $t_0 = (6/29)^3$ | join point ($0.00885645\dots$) between straight ramp and cube root |
| $L^*$ | perceptual lightness $116\,f(Y/Y_n) - 16 \in [0, 100]$ |

![Left: the full Lab lightness curve. Right: zooming into dark shadows shows the straight ramp 7.787t + 4/29 meeting t^(1/3) smoothly with the exact same slope at t_0 = 0.008856.](assets/math_lab_transfer.png)

**Step-by-step derivation (a classic calculus tangent-line puzzle!).** We want a straight line $f(t) = m t + c$ that starts at $c = 4/29$ (chosen so pure black $t=0$ gives $L^* = 116(4/29) - 16 = 0$) and **kisses** the curve $t^{1/3}$ tangentially at some join point $t_0$:
1. **Same height at $t_0$**: $m t_0 + \frac{4}{29} = t_0^{1/3}$.
2. **Same slope at $t_0$**: $m = \frac{1}{3}\,t_0^{-2/3}$.

Plug the slope $m$ into the height equation:
$$\left(\frac{1}{3} t_0^{-2/3}\right) t_0 + \frac{4}{29} = t_0^{1/3} \implies \frac{1}{3} t_0^{1/3} + \frac{4}{29} = t_0^{1/3}.$$
Subtract $\tfrac{1}{3}t_0^{1/3}$ from both sides:
$$\frac{2}{3} t_0^{1/3} = \frac{4}{29} \implies t_0^{1/3} = \frac{6}{29} \implies t_0 = \left(\frac{6}{29}\right)^3 \approx \mathbf{0.008856}.$$
And the slope is $m = \frac{1}{3}\left(\frac{29}{6}\right)^2 = \frac{841}{108} \approx \mathbf{7.787}$! That is where those mysterious magic numbers `0.008856`, `7.787`, and `16.0 / 116.0` ($= 4/29$) in every colour library on Earth come from.

**Worked example.** For a very dark shadow pixel with $t = 0.004 < 0.008856$, the linear branch gives $f(0.004) = 7.787(0.004) + 4/29 \approx 0.03115 + 0.13793 = 0.16908$, so $L^* = 116(0.16908) - 16 \approx 3.61$. At the join $t_0 = 0.008856$, both branches give $f(t_0) = 6/29 \approx 0.20690$ and $L^* = 8.00$.

**In the codebase (Rust).** [`rgb_to_lab`](file:///home/alex/Documents/trailgraph/src/classical.rs#L141-L150) in `src/classical.rs` implements the exact piecewise transfer function:

```rust
// src/classical.rs
let transfer = |t: f32| {
    if t > 0.008856 {
        t.cbrt()
    } else {
        7.787 * t + 16.0 / 116.0
    }
};
let (fx, fy, fz) = (transfer(x), transfer(y), transfer(z));
[116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
```

::: {.exercise}
**Pattern-Interrupt Challenge #12 — Check the Pure-Black & Pure-White Endpoints!**
1. Plug pure black ($t = 0$) and pure white ($t = 1$) into CIE Lab's formula $L^* = 116\,f(t) - 16$ using $f(t) = 7.787\,t + 16/116$ for $t \le 0.008856$ and $f(t) = t^{1/3}$ for $t > 0.008856$. Verify that they land cleanly on $L^* = 0$ and $L^* = 100$.
2. Show that the fraction `16.0 / 116.0` in `src/classical.rs` reduces to `4 / 29`—the exact intercept from our calculus derivation!
:::

::: {.solution}
**Step-by-Step Solution:**
1. Check both endpoints:
   - **Pure black ($t = 0 \le 0.008856$)**: use the linear branch:
     $$f(0) = 7.787(0) + \frac{16}{116} = \frac{16}{116} \implies L^* = 116 \cdot \frac{16}{116} - 16 = 16 - 16 = \mathbf{0}.$$
   - **Pure white ($t = 1 > 0.008856$)**: use the cube-root branch:
     $$f(1) = 1^{1/3} = 1 \implies L^* = 116(1) - 16 = \mathbf{100}.$$
2. Divide numerator and denominator of $\frac{16}{116}$ by $4$:
   $$\frac{16 \div 4}{116 \div 4} = \mathbf{\frac{4}{29}} \approx 0.13793.$$
   Exact match!
:::

**Going further / potential improvements.**
- *Perceptual uniformity ($\Delta E_{2000}$ vs. $\Delta E_{76}$)*: CIE76 Euclidean distance in Lab is fast, but saturated blues and greens are stretched differently than reds; for subtle colour-coded ski runs under yellow glare, $\Delta E_{94}$ or CIEDE2000 would weight chroma and hue differences more accurately.

### 10.2 Why Lab: shade, cast and the ski map

On a shaded slope a green run keeps its hue and chroma while its lightness drops. On a city map a grey road and cream paper differ almost only in lightness and chroma. Lab separates exactly these: brightness on one axis, colour on the other two. Several extractors therefore weigh the axes differently (§10.4, §12, and the legacy chroma-adaptive $\Delta E$ of the History chapter).

### 10.3 Ink against the local paper

::: {.story}
**History: Nobuyuki Otsu's Automatic Ink-Finder (1979).**
In 1979, Japanese engineer Nobuyuki Otsu got tired of humans having to twiddle a brightness slider by hand every time they scanned a page of text. He asked: *"if a histogram has two humps—dark ink and bright paper—where is the single cut that makes each hump as tight and well-separated as possible?"* His variance-maximizing formula needs zero magic constants and still powers document scanners and TrailGraph's ink detector today.
:::

A photographed board is lit unevenly: glare on one side, shadow on the other. A global "paper colour" does not exist. `band.rs` estimates the **local paper colour** as a masked box mean that ignores inked pixels (window `background_radius_frac` of the longer side), and every pixel is judged by its $\Delta E$ to *its own* local paper. Ink darker than the paper and lighter near-neutral ink (white roads) are thresholded separately, each with **Otsu's method** on the $\Delta E$ histogram (the threshold that maximizes the between-class variance), clamped to $[10, 22]$ so that a nearly blank board or a nearly all-ink board cannot drive it to absurd values.

![Left: Nobuyuki Otsu's 1979 method automatically finds the cut between the paper hump and the ink hump by maximizing between-class variance. Right: Cold War CFAR radar detection adapts its threshold to local background clutter, catching faint trails hiding inside dark shadows.](assets/concept_otsu_cfar.png)

**In the codebase (Rust).** [`otsu_threshold`](file:///home/alex/Documents/trailgraph/src/band.rs#L326-L358) in `src/band.rs` sweeps all 256 histogram bins in a single linear loop, maximizing $w_{\text{low}} \cdot w_{\text{high}} \cdot (\mu_{\text{low}} - \mu_{\text{high}})^2$:

```rust
// src/band.rs — Otsu's automatic two-hump threshold in 14 lines
for (bin, &count) in histogram.iter().enumerate() {
    lower_count += count;
    lower_moment += bin as f64 * count;
    let upper_count = total - lower_count;
    if lower_count == 0.0 || upper_count == 0.0 {
        continue;
    }
    let mean_gap = lower_moment / lower_count
        - (total_moment - lower_moment) / upper_count;
    let variance = lower_count * upper_count * mean_gap * mean_gap;
    if variance > best_variance {
        best_variance = variance;
        best_bin = bin;
    }
}
```

### 10.4 The white-road rule (the Tokyo station board)

The Monzen-nakachō station board (`maps/tokyo.jpg`) is a photo in dim light. Its roads are white, $L^* \approx 82$, $C^* \approx 2$; its building blocks are cream, $L^* \approx 78$, $C^* \approx 8$. The roads are only 4 L* lighter than the blocks, below the 6 L* that `band.rs` demanded of light ink, so almost every road was skipped (65 edges for a whole district). But the roads are clearly *less coloured*. Define **whiteness**

$$ W = L^* - k\,C^*, \qquad k = 1.5 \ (\texttt{whiteness\_chroma\_weight}). $$

Roads score $82 - 3 = 79$, blocks $78 - 12.5 = 65.5$: a contrast of 13.5 where lightness alone gave 4. A pixel counts as white-road ink when all of the following hold, with the *reference* being the local box mean (same window) over light, low-chroma pixels only ($C^* < 12$ and $L^* >$ paper $L^* - 8$, so that text, buildings and coloured fills do not pull it down):

1. its whiteness stands more than 4 above the reference whiteness (`min_whiteness_contrast`);
2. the reference is tinted, chroma $> 5.5$ (`min_white_road_reference_chroma`): cream blocks, not white paper;
3. the pixel is at least 2 less chromatic than the reference (`min_white_road_chroma_drop`);
4. the pixel itself is near-neutral, $C^* < 8$ (`max_white_road_chroma`).

Condition 2 is what keeps the rule safe: on near-neutral paper (chroma about 3.5, the Gyoda town flyers) the reference is never tinted, so plain paper next to text is never mistaken for a road. The thresholds came from measurement: the reference chroma median is 6.5 on Tokyo against 3.5–3.7 on the Gyoda and café photos.

| Map | band pixels added by the rule |
| :------------------------------------- | :--------------------------- |
| Monzen-nakachō station board | +64 622 (65 → 1 162 edges) |
| Monzen photo (second crop) | +83 208 |
| Gyoda town flyer | +631 (0.4 %) |
| Gyoda flyer, rotated photo; café photo; Hakuba | 0 |
| Park signboard | +668 |

> **Under the Hood.** `local_whiteness_contrast` in `src/band.rs` returns the per-pixel whiteness contrast and chroma drop from weighted `box_blur` means; `extract_ink_bands` ORs the rule into the light-ink mask. The phone has the same rule with the same numbers (`findWhiteRoadInk` in `web/js/path-extract.js`; each ink kind filtered at its own dominant stroke width), so a standalone scan of the board finds 38 838 band pixels instead of 7 493. `tests/town_white_roads.rs` scans the board with the VLM off and requires ≥ 600 edges, ≥ 10 000 px of roads inside the map and ≥ 10 edges in every ninth of it (actual: 1 162 edges, every ninth ≥ 17); it fails without the change. `web/js/test/white-road-ink.test.js` checks the rule on synthetic cream blocks and white paper.

::: {.concept}
**There are No Dumb Questions (Chapter 10)**

**Q: Wait—if my phone's camera captures RGB and my screen displays RGB, why bother converting every pixel into CIE $L^*a^*b^*$?**
**A:** RGB describes how *LED bulbs* mix light, not how *eyes* judge colour! Under a cloud shadow, RGB drops all three numbers simultaneously so a green ski run looks mathematically closer to grey rock than to sunlit green. Converting to $L^*a^*b^*$ separates brightness ($L^*$) from colour ($a^*, b^*$), so TrailGraph can see straight through shadows and fluorescent-lamp casts!
:::

::: {.exercise}
**Chapter 10 Workshop — CIE Lab, Otsu & Tokyo White Roads! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Plug pure black ($t = 0$) and pure white ($t = 1$) into CIE Lab's transfer formula $L^* = 116\,f(t) - 16$ (linear branch $7.787t + 16/116$ below $0.008856$; cube root $t^{1/3}$ above) to verify they land on $L^* = 0$ and $L^* = 100$. Also show that `16 / 116 = 4 / 29`.
- **Level 2 — Field Practice (Intermediate):** On the Monzen-nakachō station board, the local cream block reference has $L^*_{\text{ref}} = 78, C^*_{\text{ref}} = 8.0$. Using $W = L^* - 1.5\,C^*$ and the four rules of §10.4, test **Pixel A** ($L^* = 81, C^* = 2.0$, white street) and **Pixel B** ($L^* = 80, C^* = 7.0$, sunlit cream wall). Which passes, and which fails?
- **Level 3 — Deep Dive (Difficult):** Suppose a pixel sits on *plain white paper* ($L^*_{\text{ref}} = 92, C^*_{\text{ref}} = 3.5$) next to black text, and a bright glare spot has $L^* = 97, C^* = 1.0$. Compute its whiteness contrast $W - W_{\text{ref}}$ and chroma drop $C^*_{\text{ref}} - C^*$. Why does Rule 2 (`min_white_road_reference_chroma = 5.5`) save the Gyoda town flyer from flooding white paper with fake white roads?
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - $t = 0$: $f(0) = 16/116 \implies L^* = 116(16/116) - 16 = \mathbf{0}$.
  - $t = 1$: $f(1) = 1^{1/3} = 1 \implies L^* = 116(1) - 16 = \mathbf{100}$.
  - Divide top & bottom of $16/116$ by $4$: $\mathbf{4/29}$.
  *Why it matters in TrailGraph:* Keeps lightness cleanly bounded on $[0, 100]$ with zero shadow-noise explosion near $t = 0$.

- **Level 2 (Field Practice):**
  - Reference whiteness: $W_{\text{ref}} = 78 - 1.5(8.0) = \mathbf{66.0}$; $C^*_{\text{ref}} = 8.0 > 5.5$ ✓.
  - **Pixel A**: $W_A = 81 - 3.0 = 78.0$ (contrast $+12.0 > 4$ ✓); chroma drop $8.0 - 2.0 = 6.0 \ge 2$ ✓; $C^*_A = 2.0 < 8$ ✓ $\implies$ **ACCEPTED as white road!**
  - **Pixel B**: $W_B = 80 - 10.5 = 69.5$ (contrast $+3.5 \le 4$ ✗); chroma drop $1.0 < 2$ ✗ $\implies$ **REJECTED!**
  *Why it matters in TrailGraph:* Turned the Monzen-nakachō station scan from 65 broken fragments into 1,162 clean city roads.

- **Level 3 (Deep Dive):**
  1. $W_{\text{ref}} = 92 - 1.5(3.5) = 86.75$; $W_{\text{glare}} = 97 - 1.5(1.0) = 95.5$ (contrast $+8.75 > 4$!), and chroma drop $= 3.5 - 1.0 = 2.5 \ge 2$!
  2. Glare on plain white paper would pass Rules 1, 3, and 4—**only Rule 2** ($C^*_{\text{ref}} = 3.5 \not> 5.5$) blocks it! Because plain paper isn't tinted cream, Rule 2 safely switches the white-road detector off on white-paper maps.
  *Why it matters in TrailGraph:* Gives $+64\,622$ real road pixels on Tokyo while adding $0$ false pixels on Gyoda's rotated flyer and Hakuba!
:::

## 11. Where is the map? Finding the artwork

A park signboard is a coloured map on a grey or white board, next to a title banner, a compass, notes and facility tables printed in the same dark ink as the map's labels. Anything that reads the photo must stay inside the artwork, or the title's glyphs become roads and the table rows become places. `src/map_region.rs` (`detect_map_region`, ported to `web/js/map-region.js` as `detectMapRegion` with the same parameters) finds it:

1. **Fill pixels** are clearly chromatic (chroma above an Otsu threshold, floored) and not dark.
2. A **morphological closing** with a Euclidean distance transform, radius about 3 % of the longer side, joins fills separated by paths, plazas and narrow gaps; enclosed holes (lawns, plazas, labels) are filled; components under 1 % of the image or under a quarter of the largest are dropped.
3. **Acceptance**, all required: the region covers 15–85 % of the image; it is mostly fill; the **mean fill is clearly coloured**, chroma $\ge 12$ (`min_mean_fill_chroma`); its hue is green or teal (100–235°); and its surround is near-neutral (chroma < 6).
4. `label_area` widens the artwork by a margin, so labels printed just outside the fill (area names, entrances) still count as inside, while the title and tables further away do not.

**Why the chroma test exists (a war story in miniature).** The Monzen-nakachō board has small green parks, blue canals and cream blocks scattered over it. Averaged, they make a near-grey "fill" of chroma 8.5 with a green-ish hue, and the board passed every other test: the town map was accepted as a park signboard, and the park walkway extractor (which looks for *unpainted* pixels in a coloured fill) replaced the road extractor. Real park fills average chroma 15–17. Requiring 12 rejects the town map and keeps every park board (`tests/park_signboard.rs`: park boards detected; town, ski and station maps rejected).

::: {.concept}
**Core Concept: Hysteresis Thresholding (Lighting a Fuse!).**
Both `park_paths.rs` (§12.2) and `trace.rs` (§14.4) use **hysteresis** (two thresholds: a strict *high* bar and a generous *low* bar). Imagine trying to detect a trail that starts bold and crisp, then fades slightly under a tree shadow:
- A single **high** threshold breaks the trail in the shadow.
- A single **low** threshold catches the shadow, *and* sprinkles thousands of noise specks across the empty snow.
- **Hysteresis** sparks a fire only at **high-confidence seed pixels** (`>= hi`), then lets the fire spread into neighbouring **medium-confidence pixels** (`>= lo`) *only if they touch the burning trail*! Isolated noise specks in the snow never catch fire because no seed touches them.
:::

## 12. Bands: roads, walkways and ski runs as ink

A road on a map is a *band*: a stroke of roughly constant width in an ink that differs from the paper. Three extractors find bands, chosen by the kind of map; their output masks feed the same tracer.

### 12.1 Town maps: `band.rs`

1. Local paper colour and $\Delta E$ thresholds (§10.3), plus the white-road rule (§10.4). Water-blue and park-green fills are excluded.
2. **The map's own road width.** The dominant stroke half-width is read from the distance-transform values on the *medial axis* of the ink (the ridge of the distance map), so the filter adapts to the map's scale, not the photo's resolution.
3. A **morphological opening** at that width removes strokes thinner than a road (text, hairlines); pixels within reach of anything much thicker than a road (area fills) are removed; small components (glyph clusters, symbols) are dropped.

Crossing roads share one blob and therefore one junction after thinning: the topology comes for free.

### 12.2 Park boards: `park_paths.rs`

On park boards the walkways are left *unpainted*: pale grey bands through a green or teal fill, the same colour as the board around the map. `band.rs`, which looks for ink that differs from the paper, cannot see them. Inside the artwork the problem flips: a walkway is any pixel that **lacks the fill colour**.

1. Project each pixel's $(a^*, b^*)$ onto the mean fill direction: fill pixels score high, neutral walkways near zero, pale lawns in between.
2. Normalize by the *local* fill strength (masked box mean over about 5 % of the longer side), because a lighting gradient scales the fill score. A pixel is pale when its score is below a fixed fraction of the local fill, **with hysteresis**: certainly pale pixels seed, less pale pixels connected to them grow the walkway (thin walkways blend with the fill in downscaled JPEGs). CLAHE followed by a global Otsu cut was tried and rejected: equalizing each tile pushes walkways in mostly-fill tiles into the middle of the range and floods the lawns.
3. Dark, glyph-sized label ink sitting *in* a walkway counts as walkway, so labels printed across paths do not cut them; long ink lines (bridge and plaza outlines) stay barriers. An opening at the walkway's own half-width removes glyph strokes standing in the fill.
4. Areas far thicker than a walkway (lawns, gaps between map parts) are removed; plazas a few walkway-widths wide stay and are skeletonized with the paths, so routes cross them.

On the phone the same steps are `extractParkPaths` in `web/js/path-extract.js`.

### 12.3 Ski maps: `ski_runs.rs`

On a ski map, runs are coloured lines and translucent bands whose colour is their level; lifts are orange dashed lines with lettered station boxes; the area boundary is a red dashed line; every run carries a round badge with its number. Ridge evidence on such maps picks up forest texture, boundary dashes and badges, so `ski_runs.rs` replaces it:

1. Classify pixels into green, red, orange, blue and dark ink by Lab chroma, hue and lightness.
2. **Erode** each class by about 1 % of the side: thin lines vanish, compact blobs survive. A compact, round or square, well-filled blob is a **badge**: a course badge (its colour is the course's level) or, in orange, a lift station's letter box. Other dark or red blobs are banners and icon boxes. Badges and banners are cut out of the line masks.
3. Short red pieces are **boundary dashes** (runs are continuous), so they are dropped.
4. Orange dashes are **closed** into lift lines, kept when long enough.
5. **The level colours in use are those of the badges found.** A colour without any badge (the blue forest shading on a map whose courses are green, red and black) is not a run. A map needs `min_course_badges_for_colors` badges for this; with fewer, every colour counts.

Japanese panoramas such as Togakushi add course-name banners instead of badges, black dotted lifts between white station rings, a magenta management-area band with hatching, four levels (blue 初心者 and green 初級者 beginner, red 中級者 intermediate, black 上級者 advanced) and painted forest with dark grey shadows. So: magenta ink (hue 300–345°) is a boundary, never a run, and red fringes along it are dropped; blue is a beginner colour when the map also has red runs (European and Japanese conventions) and intermediate otherwise (North American); when the dark pixels are mostly mid-grey texture, only ink close to the map's darkest tone counts as black; and small dark dots in a straight row are a dotted lift.

`run_class` stores the level of every run pixel; `style::classify` gives each traced edge the majority level along it, and lifts are traced separately (`trace_map_evidence` in `src/lib.rs`) so a lift crossing a run is never joined to it. On Togakushi with 13 pins and no VLM, against OpenStreetMap (`tests/oblique_ski_map.rs`, 60 m tolerance): 77 % of beginner run length lies on a mapped piste, 86 % of intermediate, 50 % of advanced (the advanced runs fan out on the west face, where the painting departs most from the ground between pins).

::: {.exercise}
**Chapters 11–12 Workshop — Park Borders, Hysteresis & Ski Badges! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A park signboard's green fill averages chroma $C^* = 16$, while the Monzen-nakachō city map averages chroma $C^* = 8.5$. Against `min_mean_fill_chroma = 12`, which map is accepted as a park signboard and which is handed to the town-road extractor?
- **Level 2 — Field Practice (Intermediate):** A trail on a ski map fades from probability `0.65` in sunlight to `0.35` under a pine shadow, while an isolated snowflake speck in open snow scores `0.40`. With hysteresis thresholds `hi = 0.50` and `lo = 0.25`, trace which of the three regions survive!
- **Level 3 — Deep Dive (Difficult):** On a Japanese ski panorama (like Togakushi), why does `trace_map_evidence` trace `LIFT_TO` chairlifts on a **separate mask** from ski runs instead of combining them into one binary mask before thinning? What disastrous routing bug would happen at every point where a chairlift passes *over* a black-diamond ski run?
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Park board: $16 \ge 12 \implies$ **ACCEPTED** as a park board (`park_paths.rs`, looking for unpainted pale walkways inside the green fill).
  - Tokyo station board: $8.5 < 12 \implies$ **REJECTED** as a park board and routed to `band.rs` (town roads!).
  *Why it matters in TrailGraph:* Stops city maps with scattered parks from mis-triggering the park-walkway extractor.

- **Level 2 (Field Practice):**
  - Sunlit trail (`0.65 >= 0.50`): **STRONG SEED** — lights up immediately!
  - Shaded trail (`0.35 >= 0.25`): touches the burning sunlit seed, so hysteresis grows right across the shadow — **SURVIVES!**
  - Isolated snowflake (`0.40 >= 0.25`, `< 0.50`): not touching any strong seed, so the fuse never reaches it — **DROPPED!**
  *Why it matters in TrailGraph:* Keeps faint shaded walkways unbroken while leaving open snow spotless.

- **Level 3 (Deep Dive):**
  - If chairlifts and ski runs shared one binary mask before thinning, every spot where an overhead lift cable crosses a ski slope would merge into a **4-way intersection junction**!
  - Dijkstra's router would then cheerfully instruct a beginner skier to *"jump off the chairlift mid-air 15 metres above the ground onto the expert slope below!"* Tracing lifts on their own mask keeps crossings strictly grade-separated (only joining at lift stations!).
  *Why it matters in TrailGraph:* Keeps skiers safely on the snow until the top station.
:::

## 13. Ridges: the Hessian at six scales

For thin lines, and for maps none of the band extractors claims, the general detector is a multi-scale **ridge** detector (`src/classical.rs`, `compute`).

### 13.1 The Hessian and its eigenvalues

::: {.concept}
**Core Concept: The Hessian Matrix & Eigenvalues (Speed-Bump Curvature).**
Imagine walking blindfolded over a brightness landscape where white trails are raised speed bumps. At any spot, the **Hessian matrix** $\mathbf{H}_\sigma$ collects all the second derivatives (how sharply the ground bends). Its two **eigenvalues** ($\lambda_1, \lambda_2$) simply tell you the steepest curvature and the flattest curvature:
- On a **trail** (a speed bump): stepping *across* the trail drops off sharply (huge $|\lambda_1|$), while walking *along* the top is flat ($\lambda_2 \approx 0$).
- On a **dot/badge** (a round hill): it drops off equally in every direction ($|\lambda_1| \approx |\lambda_2|$).
- On **flat snow**: both are near zero.
:::

![Hessian curvature as a bump map: (Left) A trail ridge curves steeply across (huge |λ₁|) and stays flat along (λ₂ ≈ 0). (Middle) A round badge curves equally in every direction (|λ₁| ≈ |λ₂|), so the line-ness factor suppresses it. (Right) Flat snow has zero curvature everywhere.](assets/concept_hessian_speedbump.png)

::: {.profile}
![Otto Hesse (1811–1874)](assets/portraits/hesse.png){.portrait}

**Ludwig Otto Hesse (1811–1874)** — *The Man Who Mapped How Surfaces Bend.*
A student of Carl Jacobi in Königsberg and later professor in Heidelberg and Munich, Hesse introduced the $2\times 2$ (and $n\times n$) matrix of second partial derivatives now known as the **Hessian**. While 19th-century geometers used it to classify inflection points on algebraic curves, computer vision engineers realized Hesse's matrix is the ultimate ridge-and-vessel detector—telling a ski trail apart from a round trail badge at a glance.
:::

Blur a channel $I$ at scale $\sigma$ and take second derivatives by central differences. At each pixel the **Hessian**

$$
\mathbf{H}_\sigma = \begin{bmatrix} I_{xx} & I_{xy}\\ I_{xy} & I_{yy} \end{bmatrix}, \qquad
\lambda_{1,2} = \frac{I_{xx} + I_{yy}}{2} \pm \sqrt{\left(\frac{I_{xx} - I_{yy}}{2}\right)^2 + I_{xy}^2},
$$

describes the local curvature: ordered so that $|\lambda_1| \ge |\lambda_2|$, the eigenvector $\mathbf{v}_1 = (\cos\theta, \sin\theta)$ of $\lambda_1$ points **across** the line (strong curvature) and the other along it (flat). A line has $|\lambda_1| \gg |\lambda_2|$; a blob has $|\lambda_1| \approx |\lambda_2|$; flat paper has both near 0.

The ridge strength of one channel at one scale is

$$
s_\sigma = \sigma^2\,|\lambda_1|\cdot\max\!\left(0,\ 1 - \frac{|\lambda_2|}{|\lambda_1|}\right).
$$

The $\sigma^2$ factor is **scale normalization** (Lindeberg): second derivatives of a blurred image shrink like $\sigma^{-2}$, so without it wide bands would always lose to thin lines. The last factor is a *line-ness* weight that suppresses blobs (badges, icons, dots). Taking $|\lambda_1|$ responds to both polarities: dark ink on light paper and light trails on dark fills. The three Lab channels are combined by root-sum-of-squares, $s = \sqrt{s_{L^*}^2 + s_{a^*}^2 + s_{b^*}^2}$, so a colour edge counts even with no lightness edge; the strongest channel sets $\theta$. Finally the strength is maximized over the six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ px.

![A 3 px trail and a 24 px slope band, and which scale sees what: the scale-normalized response of each scale across both. The thin trail peaks at small σ, the band at large σ; the maximum over scales finds both.](assets/ridge_scale_space.png)

### Math Room: Three box blurs make a Gaussian

Blurring an image with a true Gaussian bell curve at $\sigma = 12$ px means taking a weighted average over a $73\times 73$ window at every pixel—thousands of multiplications per pixel! Instead, TrailGraph blurs by running a simple flat **box average** (add up $2r+1$ neighbours and divide by $2r+1$) just **three times** in a row. How does a flat brick turn into a smooth bell curve, and how do we pick the box radius $r$?

**Variables and notation:**

| Symbol | Meaning |
| :--------------- | :------------------------------------------------- |
| $r \in \mathbb{Z}_{\ge 1}$ | box-filter half-width (full window width $k = 2r + 1$ px) |
| $\sigma$ | target Gaussian standard deviation (px) |
| $\mathrm{Var}_{\text{box}}$ | variance of one uniform box step |
| $W, H$ | image width and height (px) |

![Left: 1 box pass is a flat brick, 2 passes make a tent, and 3 passes already hug the Gaussian bell curve. Right: the scale-normalized ridge response 2u*phi(u) peaks right at u = a/sigma = 1.](assets/math_box_to_gauss.png)

**Step-by-step derivation.** Think of a 1D box blur as rolling a fair $(2r+1)$-sided die whose faces are numbered $\{-r, \dots, 0, \dots, +r\}$. The average of three blurs is like **rolling that die three times and adding the results**! By the Central Limit Theorem (the same reason rolling 3 six-sided dice gives a bell-shaped histogram instead of a flat line), 3 box passes already look remarkably like a Gaussian.

What is the variance of one roll of our die? Since every offset $j \in \{-r, \dots, r\}$ has probability $\frac{1}{2r+1}$ and mean $0$, we just sum $j^2$ using the classic sum-of-squares formula $\sum_{j=1}^r j^2 = \frac{r(r+1)(2r+1)}{6}$:
$$\mathrm{Var}_{\text{box}} = \frac{1}{2r + 1} \sum_{j=-r}^{r} j^2 = \frac{2}{2r + 1} \cdot \frac{r(r+1)(2r+1)}{6} = \frac{r(r+1)}{3}.$$
When you add three independent random steps, **variances add**:
$$\mathrm{Var}_{3\text{ boxes}} = 3 \cdot \frac{r(r+1)}{3} = r(r+1).$$
To match a Gaussian of variance $\sigma^2$, set $r(r + 1) = \sigma^2$, i.e. $r^2 + r - \sigma^2 = 0$. The quadratic formula gives:
$$r = \frac{\sqrt{1 + 4\sigma^2} - 1}{2},$$
rounded to the nearest integer $\ge 1$. Best of all, a box blur uses a **sliding sum** (add the new pixel entering on the right, subtract the old pixel leaving on the left), so it costs only 2 additions per pixel whether $r = 1$ or $r = 100$!

**Worked example.** For the largest scale $\sigma = 12.0$ px:
$$r = \frac{\sqrt{1 + 4(144)} - 1}{2} = \frac{\sqrt{577} - 1}{2} \approx \frac{24.02 - 1}{2} = 11.51 \xrightarrow{\text{round}} 12\text{ px}.$$
The actual variance of three $r = 12$ box passes is $12 \times 13 = 156$, giving an effective $\sigma_{\text{eff}} = \sqrt{156} \approx 12.49$ px.

**In the codebase (Rust).** [`gauss`](file:///home/alex/Documents/trailgraph/src/classical.rs#L194-L201) in `src/classical.rs` computes `r` and applies [`box_blur`](file:///home/alex/Documents/trailgraph/src/classical.rs#L169-L191) three times:

```rust
// src/classical.rs
fn gauss(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    let r = (((1.0 + 4.0 * sigma * sigma).sqrt() - 1.0) * 0.5)
        .round()
        .max(1.0) as usize;
    for _ in 0..3 {
        box_blur(buf, w, h, r);
    }
}
```

::: {.profile}
![Carl Friedrich Gauss (1777–1855)](assets/portraits/gauss.png){.portrait}

**Carl Friedrich Gauss (1777–1855)** — *The Prince of Mathematicians (and Reluctant Land Surveyor!).*
From the Gaussian bell curve to least-squares fitting and the geometry of curved surfaces, Gauss's fingerprints are on almost every chapter of this book. Few people know he spent a decade outdoors in the 1820s personally lugging surveying instruments across the Kingdom of Hanover—inventing the *heliotrope* mirror to bounce sunlight across mountain peaks so he could triangulate maps! TrailGraph's 3-box Gaussian pyramid is a fast digital descendant of Gauss's bell curve.
:::

::: {.exercise}
**Pattern-Interrupt Challenge #14 — Build TrailGraph's Six-Scale Blur Pyramid!**
Using $r = \operatorname{round}\!\left(\frac{\sqrt{1 + 4\sigma^2} - 1}{2}\right)$ (clamped to $\ge 1$) and effective standard deviation $\sigma_{\text{eff}} = \sqrt{r(r+1)}$:
1. Compute the integer box radius $r$ and $\sigma_{\text{eff}}$ for $\sigma = 1.2$, $\sigma = 5.0$, and $\sigma = 12.0$ px.
2. Why does `gauss` in `src/classical.rs` clamp `r` with `.max(1.0)`? What would happen if `r` rounded down to `0`?
:::

::: {.solution}
**Step-by-Step Solution:**
1. Plug each $\sigma$ into $r_{\text{raw}} = \frac{\sqrt{1 + 4\sigma^2} - 1}{2}$:
   - $\sigma = 1.2$: $\frac{\sqrt{1 + 5.76} - 1}{2} = \frac{2.60 - 1}{2} = 0.80 \xrightarrow{\text{round}} \mathbf{r = 1}$, giving $\sigma_{\text{eff}} = \sqrt{1 \times 2} = \mathbf{1.414}$ px.
   - $\sigma = 5.0$: $\frac{\sqrt{1 + 100} - 1}{2} = \frac{10.05 - 1}{2} = 4.525 \xrightarrow{\text{round}} \mathbf{r = 5}$, giving $\sigma_{\text{eff}} = \sqrt{5 \times 6} = \mathbf{5.477}$ px.
   - $\sigma = 12.0$: $\frac{\sqrt{1 + 576} - 1}{2} = \frac{24.02 - 1}{2} = 11.51 \xrightarrow{\text{round}} \mathbf{r = 12}$, giving $\sigma_{\text{eff}} = \sqrt{12 \times 13} = \mathbf{12.49}$ px.
2. A box filter of radius `r = 0` has window width $2(0) + 1 = 1$ pixel—it averages each pixel only with *itself* (doing literally zero blurring!), so `box_blur` immediately returns early on `if r == 0`. Clamping to `.max(1.0)` guarantees the image is always smoothed before taking noisy second derivatives.
:::

**Going further / potential improvements.**
- *Exact-variance fractional box blur (Kovesi)*: when $\sigma = 1.2$, $r = 1$ gives $\sigma_{\text{eff}} = \sqrt{2} = 1.414$, an $18\,\%$ mismatch; mixing passes of radius $r_{\text{lo}}$ and $r_{\text{hi}}$ (e.g. two passes of $1$ and one of $0$, or a $1$-D `[a, 1-2a, a]` kernel) matches arbitrary fractional $\sigma$ exactly.

### Math Room: Why the scale-normalized peak finds the width

Suppose we blur a trail of half-width $a$ (total width $2a$) at six different blur sizes $\sigma$. If we just measure how sharply the blurred trail curves at its centre ($|I''(0)|$), skinny blurs always win because heavy blurring flattens everything out! Multiplying by $\sigma^2$ fixes that—and even better, it makes the response peak right when **$\sigma = a$**!

**Variables and notation:**

| Symbol | Meaning |
| :------------- | :--------------------------------------------------- |
| $a$ | half-width of the trail stroke (full width $= 2a$ px) |
| $\sigma$ | Gaussian blur scale (px) |
| $\varphi(u),\ \Phi(u)$ | standard normal bell curve $\frac{1}{\sqrt{2\pi}}e^{-u^2/2}$ and its area $\int_{-\infty}^u \varphi(t)\,dt$ |
| $I(x)$ | cross-section profile of the trail after blurring by $\sigma$ |
| $s_\sigma(0)$ | scale-normalized ridge strength $\sigma^2 |I''(0)|$ at the centre |

**Step-by-step derivation.** Imagine walking across a bright trail of width $2a$ (from $-a$ to $+a$) after blurring it with a Gaussian of width $\sigma$. By the Fundamental Theorem of Calculus, integrating the Gaussian bell curve from $-a$ to $+a$ gives the difference of two normal CDFs:
$$I(x) = \Phi\!\left(\frac{x + a}{\sigma}\right) - \Phi\!\left(\frac{x - a}{\sigma}\right).$$
Using $\Phi'(u) = \varphi(u)$ and $\varphi'(u) = -u\,\varphi(u)$, differentiate twice by the chain rule:
$$I'(x) = \frac{1}{\sigma}\varphi\!\left(\frac{x + a}{\sigma}\right) - \frac{1}{\sigma}\varphi\!\left(\frac{x - a}{\sigma}\right),$$
$$I''(x) = -\frac{x + a}{\sigma^3}\varphi\!\left(\frac{x + a}{\sigma}\right) + \frac{x - a}{\sigma^3}\varphi\!\left(\frac{x - a}{\sigma}\right).$$
At the centre of the trail ($x = 0$), since the bell curve is symmetric ($\varphi(-u) = \varphi(u)$), the two halves combine into:
$$I''(0) = -\frac{2a}{\sigma^3}\,\varphi\!\left(\frac{a}{\sigma}\right).$$
Now multiply by $\sigma^2$ to cancel the $\sigma^{-2}$ decay, and let $u = a/\sigma$ (the ratio of trail half-width to blur size):
$$s_\sigma(0) = \sigma^2 |I''(0)| = \frac{2a}{\sigma}\,\varphi\!\left(\frac{a}{\sigma}\right) = 2 u\,\varphi(u).$$
To find where $g(u) = 2u\,\varphi(u)$ reaches its peak, use the product rule:
$$g'(u) = 2\varphi(u) + 2u\,\varphi'(u) = 2\varphi(u) - 2u^2\varphi(u) = 2\varphi(u)(1 - u^2).$$
Setting $g'(u) = 0$ for $u > 0$ gives $u = 1$, which means **$\sigma = a$** (look at the right panel of `math_box_to_gauss.png` above!). That is why our six scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ px act like a set of six tuned stethoscopes, each lighting up loudest on trails whose half-width matches its $\sigma$!

**Worked example.** A $10$ px wide trail has half-width $a = 5$ px. Evaluating $2u\,\varphi(u)$ at $\sigma = 2.0$ ($u = 2.5$), $\sigma = 5.0$ ($u = 1.0$), and $\sigma = 12.0$ ($u = 0.417$):
- At $\sigma = 2.0$: $5\,\varphi(2.5) = 5 \times 0.0175 = 0.088$.
- At $\sigma = 5.0$: $2\,\varphi(1.0) = 2 \times 0.2420 = \mathbf{0.484}$ (the peak!).
- At $\sigma = 12.0$: $0.833\,\varphi(0.417) = 0.833 \times 0.3657 = 0.305$.

**In the codebase (Rust).** [`compute`](file:///home/alex/Documents/trailgraph/src/classical.rs#L398-L412) in `src/classical.rs` computes the $2\times 2$ Hessian eigenvalues `l1, l2` and multiplies the dominant curvature by `sg * sg`:

```rust
// src/classical.rs
let m = 0.5 * (xx + yy);
let d = (0.25 * (xx - yy) * (xx - yy) + xy * xy).sqrt();
let (l1, l2) = (m + d, m - d);
let (main, other) = if l1.abs() >= l2.abs() {
    (l1, l2)
} else {
    (l2, l1)
};
let line = (1.0 - other.abs() / main.abs().max(1e-6)).max(0.0);
let s = sg * sg * main.abs() * line;
```

::: {.concept}
**There are No Dumb Questions (Chapter 13)**

**Q: Wait—why on earth do we BLUR the photo before looking for trails?! Doesn't blurring ruin sharp details?**
**A:** Great question! Two reasons: (1) Real photos have pixel-level camera static; taking second derivatives of unblurred static explodes into confetti. (2) A wide 20-pixel green highway looks *completely flat* at its centre if you only look 1 pixel left and right! Blurring at scale $\sigma = 10$ px turns that wide flat ribbon into a single smooth hill whose curvature peaks right down the dead centre of the highway!
:::

::: {.exercise}
**Chapter 13 Workshop — Box Pyramids, Peaks & Blob Killing! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Using $r = \operatorname{round}\!\left(\frac{\sqrt{1 + 4\sigma^2} - 1}{2}\right)$ (clamped to $\ge 1$) and $\sigma_{\text{eff}} = \sqrt{r(r+1)}$, compute the integer box radius $r$ and $\sigma_{\text{eff}}$ for $\sigma = 1.2$, $\sigma = 5.0$, and $\sigma = 12.0$ px. Why does `gauss` clamp `r` at `.max(1.0)`?
- **Level 2 — Field Practice (Intermediate):** At a pixel on a trail ridge, the Hessian eigenvalues are $\lambda_1 = -12.0$ and $\lambda_2 = -0.6$. At a pixel on a circular course badge, $\lambda_1 = -12.0$ and $\lambda_2 = -11.4$. Compute the line-ness factor $\max(0,\; 1 - |\lambda_2|/|\lambda_1|)$ for both! How many times stronger is the trail than the badge?
- **Level 3 — Deep Dive (Difficult):** Differentiate $g'(u) = 2\varphi(u)(1 - u^2)$ once more (using $\varphi'(u) = -u\varphi(u)$) and plug in $u = 1$ to prove $g''(1) < 0$ (confirming $\sigma = a$ is a genuine maximum!). Then check why orientation coherence (§13.3) doubles every normal angle $\theta \to 2\theta$ inside $(\cos 2\theta, \sin 2\theta)$—what happens if two adjacent ridge pixels on the exact same vertical trail report normals $0^\circ$ and $180^\circ$ *without* doubling?
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - $\sigma = 1.2$: $\frac{\sqrt{6.76}-1}{2} = 0.80 \to \mathbf{r = 1}$, $\sigma_{\text{eff}} = \sqrt{2} = \mathbf{1.414}$ px.
  - $\sigma = 5.0$: $\frac{\sqrt{101}-1}{2} = 4.525 \to \mathbf{r = 5}$, $\sigma_{\text{eff}} = \sqrt{30} = \mathbf{5.477}$ px.
  - $\sigma = 12.0$: $\frac{\sqrt{577}-1}{2} = 11.51 \to \mathbf{r = 12}$, $\sigma_{\text{eff}} = \sqrt{156} = \mathbf{12.49}$ px.
  - Clamping `.max(1.0)` avoids `r = 0` (window width $1$, zero smoothing before noisy second derivatives!).
  *Why it matters in TrailGraph:* Lets six scales cover strokes from $2$ px to $24$ px wide in $O(1)$ per pixel.

- **Level 2 (Field Practice):**
  - Trail ridge: $1 - |-0.6| / |-12.0| = 1 - 0.05 = \mathbf{0.95}$.
  - Round badge: $1 - |-11.4| / |-12.0| = 1 - 0.95 = \mathbf{0.05}$.
  - Ratio: $0.95 / 0.05 = \mathbf{19\times}$ stronger on the trail than on the badge!
  *Why it matters in TrailGraph:* Stops numbered circles and icons from spawning phantom stub trails.

- **Level 3 (Deep Dive):**
  1. Product rule: $g''(u) = 2\varphi'(u)(1 - u^2) + 2\varphi(u)(-2u) = 2\varphi(u)[-u(1-u^2) - 2u]$. At $u = 1$: $g''(1) = -4\varphi(1) \approx \mathbf{-0.968 < 0}$ (concave down $\implies$ strict peak!).
  2. Without doubling, $\theta = 0^\circ$ gives $(+1, 0)$ and $\theta = 180^\circ$ gives $(-1, 0)$—summing to **$(0, 0)$** so a perfectly straight trail cancels itself out to zero coherence! Doubling sends both $0^\circ \to 0^\circ$ and $180^\circ \to 360^\circ \equiv 0^\circ$, giving $(+1, 0) + (+1, 0) = (+2, 0)$ (coherence $= \mathbf{1.0}$!).
  *Why it matters in TrailGraph:* Makes orientation coherence invariant to the arbitrary $\pm$ sign of an eigenvector.
:::

**Going further / potential improvements.**
- *$\gamma$-normalized derivatives ($\sigma^{2\gamma}$)*: Lindeberg showed that for ridges vs. edges, choosing $\gamma = 3/4$ ($\sigma^{1.5}|I''|$) rather than $\gamma = 1$ ($\sigma^2|I''|$) avoids favouring overly wide blurs on noisy ramps; testing $\gamma \in [0.75, 1.0]$ on textured ski maps could sharpen thin dashed trails.

### 13.2 CFAR normalization and non-maximum suppression

::: {.story}
**History: Cold War Radar Operators & CFAR.**
During the Cold War, radar operators staring at green CRT screens had a constant headache: a storm cloud or choppy ocean waves raised the background static so high that either real planes vanished or the screen lit up with false alarms. Radar engineers invented **Constant False-Alarm Rate (CFAR)** detection: instead of comparing a blip to one fixed volume knob, divide every blip by the *average noise in its own neighbourhood*. TrailGraph borrows that exact Cold War radar trick to spot faint trails hiding under dappled pine-tree shadows.
:::

A global threshold fails when half the photo is in shadow. Borrowing the radar idea of a **constant false-alarm rate** (CFAR), the strength is divided by its own local level:

$$
R_{\mathrm{rel}}(x, y) = \frac{s(x, y)}{\mu_s(x, y) + \text{abs\_floor}}, \qquad \text{abs\_floor} = 2.0,
$$

where $\mu_s$ is a box mean of $s$ over a radius of 1/30 of the longer side (`local_radius_frac`). The floor keeps flat regions, where $\mu_s \approx 0$ ($\approx$ means "approximately equal to"), from turning noise into ridges.

**Non-maximum suppression** then keeps only the crest: a pixel survives if its raw strength is at least that of its two neighbours across the line, the neighbours one step along $\pm(\operatorname{round}\cos\theta, \operatorname{round}\sin\theta)$; the stored value is the relative strength. The strong threshold is $R_{\mathrm{rel}} \ge 1.6$ (`rel_strong`), the weak (linking) threshold 0.75 of it (`weak_ratio`).

### 13.3 Forest texture and the orientation coherence

Painted forests are a field of short ridges in every direction, whereas trails are long and consistently oriented. With $\theta_q$ the ridge normal at pixel $q$ and $w_q$ its strength, the **coherence** of a neighbourhood is

$$
\mathrm{coh} = \frac{\left\| \sum_q w_q\,(\cos 2\theta_q,\ \sin 2\theta_q) \right\|}{\sum_q w_q} \in [0, 1].
$$

The angle is *doubled* because a line's normal is defined only up to sign: $\theta$ and $\theta + \pi$ describe the same line and must reinforce, not cancel (that is the structure tensor in disguise). `compute` can mask regions with ridge density above 0.13, coherence below 0.58 and a thickness of at least 2.8 % of the side as "tree" (`tree_density`, `tree_coherence`, `tree_min_dim`), but **this mask is off by default** (`enable_tree_mask: false`) and is never applied to ski maps, where the colour classes of §12.3 replace ridge evidence altogether. (An earlier ski-specific detector with its own thresholds is described in the History chapter.)

## 14. Morphology: distance, thinning and simplification

::: {.concept}
**Core Concept: Mathematical Morphology (Paintbrushes & Onions).**
**Morphology** is just geometry with shapes—think of painting or peeling:
- **Erosion**: shave $r$ pixels off the outside edge of a shape (thin text vanishes!).
- **Dilation**: puff a shape outward by $r$ pixels, like dipping a wet brush in paint.
- **Opening** (erode, then dilate): erases skinny whiskers like text while keeping thick roads the same width.
- **Closing** (dilate, then erode): seals tiny pinholes and dashed gaps without fattening the road.
- **Thinning**: peel a thick road like an onion, one outer layer at a time, *never* deleting a pixel that would snap a loop or cut a road in two, until only a 1-pixel string remains.
:::

![Mathematical morphology in action: (Top row) Opening = Erode then Dilate—shaving 1 pixel wipes out skinny text whiskers and stray dots, then puffing back restores the clean road. (Bottom row) Closing = Dilate then Erode—puffing 1 pixel fuses dashed ski-lift strokes into one continuous line, then shaving back restores its original width.](assets/concept_morphology_visual.png)

### 14.1 Distance transforms

The **distance transform** gives every foreground pixel its distance to the nearest background pixel. It answers three questions at once: how wide is this stroke (twice the value on its medial axis), where is its centre (the ridge of the distance map), and is a pixel near something thick (dilate the "thick" set by the distance).

`trace.rs` uses the **chamfer 3-4** approximation (`chamfer_edt`): two raster passes, forward then backward, each pixel taking the minimum over its already-visited neighbours of their distance plus 3 (orthogonal step) or 4 (diagonal step), divided by 3 at the end. `band.rs`, `map_region.rs` and the phone's extractors use an exact Euclidean distance transform where the stroke width must be precise.

### Math Room: How far off is chamfer 3-4?

Imagine walking on a chessboard where straight steps (up/down/left/right) cost $3$ units and diagonal steps cost $4$ units (and at the end, you divide your total by $3$). Notice that $4/3 = 1.333\dots$, which is a surprisingly good integer approximation to $\sqrt{2} \approx 1.4142$! How close does this fast integer trick get to true Euclidean distance across *every* angle?

**Variables and notation:**

| Symbol | Meaning |
| :-------------- | :-------------------------------------------------- |
| $(\Delta x, \Delta y)$ | grid offset from a foreground pixel to the nearest background pixel |
| $\theta \in [0, 45°]$ | direction angle, with $\tan\theta = |\Delta y|/|\Delta x|$ |
| $d_{\text{chamfer}}$ | chamfer 3-4 distance $(3\cdot\text{orth} + 4\cdot\text{diag})/3$ |
| $d_{\text{Euc}}$ | true Euclidean distance $\sqrt{\Delta x^2 + \Delta y^2}$ |

![Left: the chamfer 3-4 relative error across angles 0° to 45° stays between -5.7% and +5.4%. Right: why Zhang-Suen splits into SE and NW passes to save a 2-pixel road from disappearing.](assets/math_chamfer_error.png)

**Step-by-step derivation.** By symmetry of the square grid, every direction looks like one in the first octant where $|\Delta x| \ge |\Delta y| \ge 0$ ($\theta \in [0, 45°]$). To walk from $(0, 0)$ to $(\Delta x, \Delta y)$ as cheaply as possible, take $|\Delta y|$ diagonal steps (each covering 1 in $x$ and 1 in $y$, costing $4$) and then $|\Delta x| - |\Delta y|$ straight steps (costing $3$):
$$d_{\text{chamfer}} = \frac{3(|\Delta x| - |\Delta y|) + 4|\Delta y|}{3} = |\Delta x| + \frac{1}{3}|\Delta y|.$$
Divide by the true crow-flies distance $d_{\text{Euc}} = \sqrt{\Delta x^2 + \Delta y^2}$ and use basic trigonometry ($\cos\theta = |\Delta x|/d_{\text{Euc}}$, $\sin\theta = |\Delta y|/d_{\text{Euc}}$):
$$R(\theta) = \frac{d_{\text{chamfer}}}{d_{\text{Euc}}} = \cos\theta + \frac{1}{3}\sin\theta, \qquad \theta \in [0, 45°].$$
Where is $R(\theta)$ biggest and smallest?
- At $\theta = 0°$ (straight): $R(0°) = 1.0000$ (**exact!**).
- At $\theta = 45°$ (diagonal): $R(45°) = \frac{4}{3\sqrt{2}} \approx \mathbf{0.9428}$ ($-5.7\,\%$, because $4/3$ is slightly less than $\sqrt{2}$).
- Peak in between: set $R'(\theta) = -\sin\theta + \tfrac{1}{3}\cos\theta = 0 \implies \tan\theta = \tfrac{1}{3}$ ($\theta \approx 18.43°$). Drawing a $3$-$1$-$\sqrt{10}$ right triangle gives $\cos\theta = 3/\sqrt{10}$ and $\sin\theta = 1/\sqrt{10}$, so:
$$R_{\max} = \frac{3}{\sqrt{10}} + \frac{1}{3\sqrt{10}} = \frac{10}{3\sqrt{10}} = \frac{\sqrt{10}}{3} \approx \mathbf{1.0541} \quad (+5.4\,\%).$$
So chamfer 3-4 is always within $[-5.7\,\%, +5.4\,\%]$ of the true Euclidean distance in every direction—plenty good for deciding which pixels to peel first!

**Worked example.** For a pixel at offset $(6, 6)$ from the boundary ($\theta = 45°$): true distance is $\sqrt{72} \approx 8.485$ px, while chamfer 3-4 takes $6$ diagonal steps of weight $4$, giving $24/3 = 8.000$ px ($8.000 / 8.485 = 0.9428$).

**In the codebase (Rust).** [`chamfer_edt`](file:///home/alex/Documents/trailgraph/src/trace.rs#L414-L451) in `src/trace.rs` computes the two-pass transform in integer arithmetic:

```rust
// src/trace.rs
// Forward pass (top-left to bottom-right):
let v = (get(&d, x - 1, y) + 3)
    .min(get(&d, x - 1, y - 1) + 4)
    .min(get(&d, x, y - 1) + 3)
    .min(get(&d, x + 1, y - 1) + 4);
d[i] = d[i].min(v);
```

::: {.exercise}
**Pattern-Interrupt Challenge #16 — Chessboard vs. Chamfer 3-4 & Integer Overflow!**
1. If you used "chamfer 1-1" (straight step $= 1$, diagonal step $= 1$—which is just **Chebyshev distance**!), what would the relative error be along a $45^\circ$ diagonal? Compare that with chamfer 3-4's $-5.7\%$!
2. Look at `src/trace.rs`: why does `chamfer_edt` initialize foreground pixels to `const INF: u32 = u32::MAX / 4;` instead of `u32::MAX`?
:::

::: {.solution}
**Step-by-Step Solution:**
1. Along a $45^\circ$ diagonal of offset $(k, k)$, the true Euclidean distance is $k\sqrt{2} \approx 1.4142\,k$, while chamfer 1-1 (Chebyshev) counts just $k$ diagonal steps! Its ratio is $1 / \sqrt{2} \approx 0.7071$, a huge **$-29.3\%$ underestimate**—more than $5\times$ worse than chamfer 3-4's $-5.7\%$!
2. Inside the forward/backward loops, the code writes `get(&d, x - 1, y - 1) + 4`. If an unvisited neighbour still held `u32::MAX`, adding `+ 4` would **overflow** a 32-bit unsigned integer (panicking in debug builds or wrapping around to `3` in release builds, corrupting the entire distance map!). Using `u32::MAX / 4` ($\approx 1.07\times 10^9$) leaves plenty of headroom for `+ 3` and `+ 4` while still being far larger than any image diagonal.
:::

**Going further / potential improvements.**
- *Exact 1D separable EDT (Felzenszwalb & Huttenlocher)*: computes exact squared Euclidean distance in $O(WH)$ using two 1D lower-envelope passes, eliminating the $5.7\,\%$ bias completely if `trace.rs` ever needs exact local radii.

![Morphology on a small mask: the mask, its distance transform, an opening that removes thin text strokes, a closing that seals pinholes, and the Zhang–Suen skeleton with RDP per branch (ε = 2 px).](assets/morphology_thinning.png)

### 14.2 Opening and closing

With a disk $B_r$ of radius $r$, **opening** $M \circ B_r = (M \ominus B_r) \oplus B_r$ keeps exactly the parts of $M$ that a disk of radius $r$ fits inside: strokes thinner than $2r$ disappear, thicker ones are unchanged. **Closing** $M \bullet B_r = (M \oplus B_r) \ominus B_r$ fills holes and gaps narrower than $2r$. With a distance transform both are two thresholds: erosion by $r$ is "distance to background $> r$", dilation by $r$ is "distance to the set $\le r$". That is how `band.rs` drops text at the road width and how `map_region.rs` joins fills at 3 % of the side.

### 14.3 Thinning to a one-pixel skeleton

Thinning peels pixels off a mask until it is one pixel wide, without changing its **topology**: no component may split or vanish, no hole may open or close.

**On the server** (`trace.rs`), the peeling is *priority-ordered*: boundary pixels are removed in order of increasing distance-transform value, and only if they are **simple points** (removing them keeps the number of 8-connected foreground components and 4-connected background components in the $3\times3$ neighbourhood unchanged) and not line ends. Because the thinnest parts go first, the skeleton ends up on the medial axis, and because only simple points go, connectivity is kept exactly.

**On the phone** (`thinMask` in `web/js/skeleton-graph.js`), the classic **Zhang–Suen** parallel algorithm (1984). Number the 8 neighbours of $p_1$ clockwise from north:

$$
\begin{bmatrix} p_9 & p_2 & p_3\\ p_8 & p_1 & p_4\\ p_7 & p_6 & p_5 \end{bmatrix}
$$

Let $B(p_1) = \sum_{k=2}^{9} p_k$ (foreground neighbours) and $A(p_1)$ the number of $0 \to 1$ transitions in the cyclic sequence $p_2, p_3, \dots, p_9, p_2$. A foreground pixel is deleted when $2 \le B(p_1) \le 6$, $A(p_1) = 1$, and

- in the first sub-iteration (south-east boundary): $p_2 p_4 p_6 = 0$ and $p_4 p_6 p_8 = 0$;
- in the second (north-west boundary): $p_2 p_4 p_8 = 0$ and $p_2 p_6 p_8 = 0$.

The sub-iterations alternate until nothing changes. $A = 1$ means the neighbours form a single run, so removing $p_1$ cannot disconnect them; $B \ge 2$ protects line ends; $B \le 6$ protects pixels inside the shape.

### Math Room: Why Zhang–Suen splits its sub-iterations

Imagine trying to peel a 2-pixel-wide noodle down to a 1-pixel string by checking every pixel **at the same time** (in parallel). Each pixel on the left edge looks right and says *"I have plenty of support on my right, I can be deleted!"* Meanwhile, each pixel on the right edge looks left and says *"I have plenty of support on my left, I can be deleted!"* If both sides delete themselves at once, **the entire road evaporates!** (See the right panel of `math_chamfer_error.png` above.)

**Variables and notation:**

| Symbol | Meaning |
| :--------------- | :------------------------------------------------- |
| $p_1$ | centre foreground pixel under test |
| $p_2, \dots, p_9$ | 8-neighbours of $p_1$ ordered clockwise from north ($p_2$) |
| $B(p_1)$ | count of foreground neighbours $\sum_{k=2}^9 p_k$ |
| $A(p_1)$ | count of $0 \to 1$ transitions around the 8-ring |

**How the two-pass split saves the road.** Zhang–Suen breaks the symmetry by taking turns:
- **Pass 1 (south-east bite)**: requires $p_2 p_4 p_6 = 0$ and $p_4 p_6 p_8 = 0$, which only lets a pixel go if its **east** ($p_4$) or **south** ($p_6$) neighbour is empty. On our 2-pixel vertical road, the right column has empty east ($p_4 = 0$), so it gets peeled off—while the left column has $p_2 = p_4 = p_6 = 1$ and stays **safe**!
- **Pass 2 (north-west bite)**: requires $p_2 p_4 p_8 = 0$ and $p_2 p_6 p_8 = 0$, peeling only from the **north-west** side. By the time Pass 2 runs, the right column is already gone, so the surviving 1-pixel spine now has north ($p_2 = 1$) and south ($p_6 = 1$) separated by empty east and west ($p_4 = p_8 = 0$). That gives **$A(p_1) = 2$** separate runs, which protects the 1-pixel spine forever!

**Worked example.** Check a 1-pixel vertical line pixel $p_1$ with $p_2 = 1$, $p_6 = 1$, and all other neighbours $0$. The cyclic ring $(p_2, p_3, p_4, p_5, p_6, p_7, p_8, p_9, p_2)$ is $(1, 0, 0, 0, 1, 0, 0, 0, 1)$, which has $B(p_1) = 2$ and **$A(p_1) = 2$** transitions ($0 \to 1$ at $p_6$ and $p_2$). Since $A \ne 1$, $p_1$ can never be deleted in either sub-iteration.

**In the codebase (Rust).** On the server, [`thin`](file:///home/alex/Documents/trailgraph/src/trace.rs#L520-L551) in `src/trace.rs` avoids parallel-pass ambiguity altogether by peeling sequentially in priority order of `chamfer_edt` using a min-heap (`BinaryHeap<Reverse<...>>`) and checking `is_simple(&nb)`:

```rust
// src/trace.rs
while let Some(Reverse((_, i))) = heap.pop() {
    let i = i as usize;
    if !mask[i] { continue; }
    let nb = ring_of(mask, w, h, (i % w) as i32, (i / w) as i32);
    if nb.iter().filter(|&&b| b).count() <= 1 {
        continue; // line end or isolated pixel: keep
    }
    if is_simple(&nb) {
        mask[i] = false;
        // push foreground neighbours onto heap...
    }
}
```

Zhang–Suen runs on the phone in `thinMask` (`web/js/skeleton-graph.js`), where a simple two-pass loop over typed arrays is fast in JavaScript.

::: {.exercise}
**Pattern-Interrupt Challenge #17 — Be the Thinning Algorithm!**
1. Sketch two $3\times 3$ neighbourhoods around a centre pixel $p_1$ that both have $B(p_1) = 3$ foreground neighbours: one with $A(p_1) = 1$ (one connected clump) and one with $A(p_1) = 2$ (two disconnected clumps). Which centre pixel is safe to peel, and which one acts as a bridge?
2. Why does `thin` in `src/trace.rs` skip pixels with `count <= 1` foreground neighbours?
:::

::: {.solution}
**Step-by-Step Solution:**
1. Compare the two $3\times 3$ patterns (`X` = foreground, `.` = background):
   ```text
   Safe to peel (B=3, A=1):        Bridge! DO NOT peel (B=3, A=2):
     X X X  <-- 1 clump on north     X X .  <-- clump 1 (NW)
     . p .                           . p .
     . . .                           . . X  <-- clump 2 (SE)
   ```
   Deleting $p$ on the left leaves the top three `X` pixels untouched and still connected. Deleting $p$ on the right **snaps the trail in two**, disconnecting NW from SE! That is why $A(p_1) = 1$ is the golden topology rule.
2. A pixel with **1** neighbour is the **tip of a dead-end trail** (like a trailhead leading to a lookout!). If you peeled pixels with 1 neighbour, every dead-end trail would shrink inward from its tip like a burning fuse until the entire trail vanished into thin air!
:::

**Going further / potential improvements.**
- *Guo–Hall thinning on the phone*: Guo–Hall (1989) uses a 4-connected transition count $C(p)$ instead of $A(p)$, producing cleaner 1-pixel diagonal skeletons without losing corner pixels on 2-pixel diagonals.

### 14.4 From skeleton to graph

1. **Classify** skeleton pixels by their neighbours: end points (one neighbour), path pixels (two), junction pixels (three or more, judged by neighbour components rather than raw counts).
2. **Cluster junctions**: a crossing typically forms a small cluster of 2–5 junction pixels; each cluster becomes one node at its centroid.
3. **Walk** from node to node along path pixels to get each edge's polyline (pure cycles without any junction are walked too).
4. **Prune spurs**: dead-end stubs shorter than $\max(\text{spur\_len}, 1.2\,w)$ (10 px, or 1.2 × the stroke width $w$) are artefacts of thick corners and are removed; tiny islands (under 12 px) are dropped; nodes left with degree 2 are merged away.
5. **Smooth** (window 5) and **simplify** with Ramer–Douglas–Peucker, $\varepsilon = 0.8$ px; then **extend** each dead end by half the stroke width, because a medial axis stops one radius short of the true end.

Hysteresis comes first: the tracer keeps pixels whose centerline probability (times the road-like probability) reaches 0.5, and grows from them through 8-neighbours down to 0.25 (`hi`, `lo`); components under 20 px, and components lying mostly in the text mask without being road-like, are dropped. On the phone, `vectorizePathMask` does the same with RDP $\varepsilon = 1.2$ px and spurs under $\max(8, 4w)$ px.

### 14.5 Ramer–Douglas–Peucker

::: {.story}
**History: Invented Twice in Twelve Months (1972–1973).**
In the early 1970s, computer pen plotters were physically slow—tracing a coastline with 50,000 tiny zigzags could grind a plotter for hours. In 1972, electrical engineer Urs Ramer published a neat recursive rule to keep only the corners that actually bend the line. Twelve months later, cartographers David Douglas and Thomas Peucker independently published the *exact same algorithm* for digital maps—so both names stuck together as **RDP**.
:::

A traced edge is hundreds of pixel steps. RDP keeps only the points that matter: for a chain $\mathbf{q}_0, \dots, \mathbf{q}_n$, find the interior point farthest from the chord $\overline{\mathbf{q}_0\mathbf{q}_n}$,

$$
d_{\max} = \max_{1 \le i < n} \frac{\bigl|(y_n - y_0)\,x_i - (x_n - x_0)\,y_i + x_n y_0 - y_n x_0\bigr|}{\|\mathbf{q}_n - \mathbf{q}_0\|_2}.
$$

If $d_{\max} > \varepsilon$, split there and recurse on both halves; otherwise replace the chain by its chord. The result is within $\varepsilon$ of every original point (by induction: each kept chord is within $\varepsilon$ of the points it replaced). Worst case $O(n^2)$, typically $O(n\log n)$. With $\varepsilon = 0.8$ px a 300-pixel curved run becomes a few dozen vertices without visible change.

::: {.exercise}
**Chapter 14 Workshop — Chamfer Error, Onion Thinning & RDP! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A traced bend has three points: $\mathbf{q}_0 = (0, 0)$, $\mathbf{q}_1 = (5, 1.5)$, and $\mathbf{q}_2 = (10, 0)$. Compute the perpendicular distance $d_{\max}$ of $\mathbf{q}_1$ from the chord $\overline{\mathbf{q}_0\mathbf{q}_2}$. Does the server (`ε = 0.8` px) keep or drop $\mathbf{q}_1$? What about the phone (`ε = 1.2` px) and legacy extractor (`ε = 2.5` px)?
- **Level 2 — Field Practice (Intermediate):** Sketch two $3\times 3$ pixel neighbourhoods that both have $B(p_1) = 3$ foreground neighbours: one with $A(p_1) = 1$ (safe to peel) and one with $A(p_1) = 2$ (bridge—do NOT peel!). Also explain why `thin` (`src/trace.rs`) skips any pixel with `count <= 1`.
- **Level 3 — Deep Dive (Difficult):** Along a $45^\circ$ diagonal, chamfer 3-4 underestimates Euclidean distance by $-5.7\%$ ($4/(3\sqrt{2}) = 0.9428$). Compare that with chamfer 1-1 (Chebyshev distance!) along $45^\circ$, and explain why `chamfer_edt` initializes foreground pixels to `u32::MAX / 4` instead of `u32::MAX`.
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. Chord $\overline{\mathbf{q}_0\mathbf{q}_2}$ lies along the $x$-axis, so $d_{\max} = \mathbf{1.5\text{ px}}$.
  2. Server ($1.5 > 0.8$): **KEEP**. Phone ($1.5 > 1.2$): **KEEP**. Legacy ($1.5 \le 2.5$): **DROP**.
  *Why it matters in TrailGraph:* Shrinks 300-pixel zigzags into clean polylines without rounding off real switchbacks.

- **Level 2 (Field Practice):**
  ```text
  Safe to peel (B=3, A=1):        Bridge! DO NOT peel (B=3, A=2):
    X X X  <-- 1 clump on north     X X .  <-- clump 1 (NW)
    . p .                           . p .
    . . .                           . . X  <-- clump 2 (SE)
  ```
  Pixels with `count <= 1` are **dead-end tips**; deleting them would burn every cul-de-sac inward like a lit fuse until the entire trail disappeared!
  *Why it matters in TrailGraph:* Preserves exact trail connectivity and dead-end trailheads during skeletonization.

- **Level 3 (Deep Dive):**
  1. Chamfer 1-1 (Chebyshev) along $(k, k)$ returns $k$ vs. true $k\sqrt{2}$: ratio $1/\sqrt{2} = 0.7071$, a huge **$-29.3\%$ error**—over $5\times$ worse than chamfer 3-4!
  2. Inside the raster loops, `get(&d, x - 1, y - 1) + 4` adds `4` to neighbour values. If an unvisited pixel held `u32::MAX`, adding `+ 4` would **overflow** 32-bit unsigned arithmetic (panicking in debug or wrapping to `3` in release!). `u32::MAX / 4` leaves huge safe headroom.
  *Why it matters in TrailGraph:* Fast, overflow-proof integer peeling order on every server scan.
:::

## 15. Bridging the gaps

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

::: {.symbols}
**Symbol Decoder:**
- $\hat{\mathbf{u}}$ (**pointy hat**): a pure direction pointer shrunk to length `1` (a *unit vector*), so only its compass direction matters. (Elsewhere, a pointy hat like $\hat H$ marks a temporary normalized matrix during Hartley's DLT trick.)
- $\sum_k$ (capital Greek *Sigma*): "add all of these up" over every step $k$ along the bridge.
:::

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

::: {.profile}
![Joseph Kruskal (1928–2010)](assets/portraits/kruskal.png){.portrait}

**Joseph Bernard Kruskal (1928–2010)** — *Connecting Every Island at Minimum Cost.*
An American mathematician and Bell Labs statistician (and brother of two other famous mathematicians!), Kruskal published his 3-page minimum-spanning-tree paper in 1956—the exact same year Dijkstra sat down for coffee in Amsterdam! His greedy "sort edges and skip cycles" recipe is why TrailGraph bridges broken trail fragments cleanly without inventing phantom shortcut loops.
:::

::: {.concept}
**Core Concept: Union–Find (Disjoint Sets) — The "Boss of the Island" Trick.**
How does Kruskal's loop check in practically $O(1)$ time whether two dead ends already belong to the same connected trail island? Using a **Disjoint Set** (also called **Union–Find**):
- Every trail island starts as its own tiny club where it is its own **boss** (`parent[i] = i`).
- `find(x)` follows `parent` pointers up to the club's boss. Along the way, **path compression** re-points everyone it passed *straight to the boss*, flattening tall chains into 1-hop lookups!
- `union(a, b)` checks if `find(a) == find(b)`. If they already share a boss, adding a bridge would create a cycle—**reject it!** Otherwise, make one boss report to the other—**bridge accepted!**
:::

![Visual proof of Kruskal's Cut Property: (Left) Adding Kruskal's cheapest bridge e_k (cost 1.8) across the cut to a rival forest T* creates a loop that must cross back along some pricier bridge e' (3.9). (Right) Swapping out e' for e_k keeps everything connected and cycle-free while strictly saving cost!](assets/concept_kruskal_swap.png)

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

::: {.exercise}
**Chapter 15 Workshop — Cost Fields, Bridges & Kruskal Forests! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Using the pixel cost field in §15.1 (`text = 2.2`, `background = 8.5`, efficiency gate `<= 4.8` cost/px), compute the cost per pixel of: (a) a 30 px bridge crossing straight across a text badge, and (b) a 30 px bridge crossing empty snow. Which one passes Gate 2?
- **Level 2 — Field Practice (Intermediate):** Suppose 4 disconnected trail islands `{A, B, C, D}` have 5 gate-passing candidate bridges: `(A, B): 1.9`, `(C, D): 2.1`, `(B, C): 2.5`, `(A, C): 2.8`, `(A, D): 3.2`. Run Kruskal's algorithm with Union–Find by hand, listing each bridge as ACCEPTED or REJECTED and giving the total forest cost.
- **Level 3 — Deep Dive (Difficult):** Explain (a) why accepting redundant bridges under cost `4.8` would create dangerous phantom shortcuts on a ski map, and (b) what happens to `DisjointSet::find`'s worst-case runtime over $N$ unions if you remove the path-compression loop (`self.parent[cursor] = root`).
:::

::: {.solution}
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
:::

**Going further / potential improvements.**
- *Union by rank*: adding a small `rank: Vec<u8>` array to `DisjointSet` alongside path compression guarantees $O(\alpha(V))$ amortized time per operation even in adversarial merge orders.
- *Controlled cycle closure*: real trail networks *do* have loops broken by labels; allowing a second pass of very high-confidence bridges (e.g. cost/px $< 2.5$ across text masks) between vertices whose current graph distance is $> 3\times$ the bridge length could restore genuine loops without inventing shortcuts.

### 15.4 On the phone

`snapDeadEnds` and `bridgeComponents` in `web/js/skeleton-graph.js` are the same two passes in simplified form: a dead end snaps onto a road just across a gap ($\max(12, 2.5w)$ px), then components are joined by bounded bridges, shortest first, Kruskal-style, up to 5 % of the longer side (park boards: snaps 2.5 %, bridges 14 %, but bridges longer than 5 % must face along the walkway within 38°).

## 16. CV, VLM, or both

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

![VLM sanitizing. Left: `sanitize_plan_pois` drops POIs on a regular lattice of guessed positions, POIs outside the map artwork and duplicate labels. Right: `detect_coord_space` decides one coordinate space per reply.](assets/vlm_sanitize.png)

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

::: {.exercise}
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
:::

::: {.solution}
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
:::

::: {.concept}
**Try It Live in Julia — `notebooks/02_computer_vision_pipeline.jl` (Part III Lab):**
Run TrailGraph's vision stages interactively on real map crops (`maps/tokyo.jpg`, `maps/park.jpg`, `maps/ski.jpg`): test sRGB vs. CIE $L^*a^*b^*$ shadow invariance and the $t_0 = (6/29)^3$ transfer ramp, sweep Otsu's between-class variance on local $\Delta E$, slide $k$ in the Tokyo White-Road Rule ($W = L^* - k C^*$), step through the 6-scale Hessian ridge pyramid ($\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$) with 3-pass box blurs, CFAR, and orientation coherence, and compare Chamfer 3-4 vs. exact Euclidean EDT, Zhang–Suen vs. priority thinning, RDP ($\epsilon$), and Dijkstra + Kruskal gap bridging!
:::

\newpage

# Part IV. Graphs and routing

## Zero-Prerequisites Toolkit: Graphs, Adjacency Pointers, Min-Heaps & Cypher Patterns

Before diving into RelateDB, query planners, and Dijkstra's algorithm, let's unpack the core graph-database concepts you need—using zero computer-science prerequisites!

::: {.concept}
**Core Concept: Graphs, Postcard Pointers vs. Phonebooks, Min-Heaps, and Cypher ASCII Art.**

- **Property graph**: dots (**nodes / vertices**, like trail junctions and toilets) linked by arrows (**relationships / edges**, like ski runs and footpaths), where *both* dots and arrows carry sticky-note key–value properties (`{name: '北入口', category: 'landmark'}` on a node; `{distance_m: 839.2, bidirectional: false}` on an arrow).
- **Index-free adjacency (postcards with direct room numbers) vs. B-tree joins (a 10,000-page phonebook)**: imagine asking *"from North Entrance, what junctions can I reach in 5 turns?"* A relational SQL database flips through a giant global phonebook (**B-tree**) at *every single turn* to look up who connects to whom. A native graph store like RelateDB instead staples a **postcard with the exact memory/page address of its neighbours** directly onto every junction—hopping from junction to junction is just following a direct room number, no matter how many other maps sit in the building!
- **Priority queue (binary min-heap)**: a VIP waiting room where you drop in `(distance, junction)` tickets in any order, and asking *"who's next?"* (`heap.pop()`) **always** hands you the ticket with the **smallest distance** in just $O(\log V)$ steps.
- **Cypher pattern**: a visual ASCII-art database query! Writing `(:POI)-[:SNAPPED_TO]->(:Junction)` literally draws the node-arrow-node picture you want RelateDB to match on the chalkboard.
- **Three-valued `NULL` logic**: in databases, a missing property (`p.name_en` on a Japanese-only shrine) is not `""` (empty text) and not `FALSE`—it is **`NULL` ("I don't know!")**, which quietly turns comparisons like `NULL <> 'wc'` and `NOT NULL` into `NULL` (dropped by `WHERE`) unless you wrap them in `coalesce(p.name_en, '')`!
:::

::: {.symbols}
**Cypher ASCII-Art & Complexity Symbol Decoder (Part IV):**

| Cypher / Math Syntax | Plain-English Translation |
| :----------------------------------------- | :---------------------------------------------------------------------- |
| `(p:POI {map_id: $map_id})` | Match a **node** nicknamed `p` with label `:POI` whose `map_id` equals parameter `$map_id`. |
| `-[r:LIFT_TO]->` | Follow a **directed** relationship nicknamed `r` of type `:LIFT_TO` strictly left-to-right (uphill). |
| `-[:PATH_TO` or `:SKI_RUN]-` | Match **either** `:PATH_TO` **or** `:SKI_RUN` (separated by `|`) in **either** direction (note the missing `>`). |
| `*1..30` | Repeat this relationship pattern between **1 and 30 hops** in a row (variable-length traversal). |
| `shortestPath((a)-[*1..30]-(b))` | Find **one** fewest-hop path by breadth-first search instead of enumerating every winding trail. |
| `$map_id`, `$ids`, `$by_id` | Query **parameters** bound safely outside the query string (no SQL/Cypher injection, reusable query plan). |
| $V,\ E,\ d_{\text{avg}}$ | Number of **vertices** (nodes), **edges** (relationships), and average outgoing edges per junction. |
| $b^d$ | Exponential branching blowup: $b$ choices per fork raised to hop depth $d$. |
| $O(R \cdot E)$ vs. $O(E + R)$ | Scanning all $E$ edges once per input row $R$ (slow cliff!) vs. scanning $E$ **once** with a hash-set probe (fast!). |
:::

### Our Running Lab Dataset: `demo/trailgraph-20261211-1333.rl`

Every worked example, benchmark, query trace, figure, and workshop solution in Part IV is measured directly against the repository's real self-contained demo bundle, `demo/trailgraph-20261211-1333.rl` (9.58 MB, carrying **3 scanned maps**, **9,022 nodes**, **14,219 relationships**, and **4 embedded map photos** inside a single RelateDB v1.5.0 file). To explore it yourself without touching the original file's writer lock, copy it to `/tmp/` and open it read-only:

```bash
cp demo/trailgraph-20261211-1333.rl /tmp/trailgraph-demo.rl
echo "MATCH (m:MapRecord)
RETURN m.id AS map_id, m.name AS name, m.map_type AS type,
       m.node_count AS junctions, m.edge_count AS edges, m.poi_count AS pois
ORDER BY m.created_at" \
  | relate query --database /tmp/trailgraph-demo.rl --read-only --mode jsonl
```

```json
{"map_id": "map-1796959911-2", "name": "Gyoda park", "type": "park",
 "junctions": 254, "edges": 652, "pois": 61}
{"map_id": "map-1796960290-2", "name": "map-1796960290-2", "type": "ski",
 "junctions": 1597, "edges": 3900, "pois": 182}
{"map_id": "map-1796963138-2", "name": "map-1796963138-2", "type": "town",
 "junctions": 1872, "edges": 5348, "pois": 181}
```

| Map & `map_id` | Junctions ($d_{\text{avg}}$) | POIs (`NULL name_en`) | Walkable Edges | `:NEAR` / `:OsmSeed` | Components (main) |
| :----------------------------------------- | ---------------------------: | --------------------: | :--------------------------------------------------------- | -------------------: | ----------------: |
| **Gyoda park** (`map-1796959911-2`, park) | 254 (2.807) | 61 (37) | 774 `:PATH_TO`, 61 `:SNAPPED_TO` | 285 / 414 | 5 (241) |
| **Niseko ski** (`map-1796960290-2`, ski) | 1,597 (2.556) | 182 (127) | 2,158 `:SKI_RUN`, 2,044 `:PATH_TO`, 62 `:LIFT_TO`, 182 `:SNAPPED_TO` | 1,300 / 1,641 | 92 (1,365) |
| **Funabashi town** (`map-1796963138-2`, town) | 1,872 (2.954) | 181 (161) | 5,698 `:PATH_TO`, 12 `:SKI_RUN`, 181 `:SNAPPED_TO` | 1,462 / 2,813 | 35 (1,794) |
| **Whole `.rl` totals** *(+4 `:MapImage`)* | **3,723** (2.773) | **424** (325) | **11,172** walkable relationships | **3,047** / **4,868** | — |

*(Why does Gyoda park list `edge_count: 652` on `:MapRecord` while RelateDB holds `774` `:PATH_TO` relationships? Because `652` counts the junction-to-junction path segments, and snapping the `61` POIs adds `61 × 2 = 122` bidirectional `poi_snap` `:PATH_TO` connectors: $652 + 122 = 774$!)*

## 17. A property graph in RelateDB

::: {.story}
**History: Leonhard Euler and the Seven Bridges of Königsberg (1736).**
In the 1730s, citizens of the Prussian city of Königsberg (now Kaliningrad) loved strolling across the Pregel River, whose two islands were joined to the north and south banks by **seven bridges**. A favourite Sunday puzzle haunted the town: *can you take a single walk that crosses every bridge **exactly once**?* Nobody could find a route, yet nobody could prove it impossible either. In 1736, the 29-year-old Swiss mathematician **Leonhard Euler** solved the riddle with a stroke of radical minimalism: he **threw away the map's geometry**—the river's width, the island shapes, the bridge lengths in metres—and reduced the entire city to **4 dots** (landmasses) and **7 lines** (bridges). Counting how many lines touched each dot (its **degree**: 3, 3, 3, and 5—all odd!), Euler observed that every time you pass *through* an intermediate landmass you must enter by one bridge and leave by another, consuming bridges in pairs. At most two dots (start and finish) can have odd degree; with four odd dots, the walk is **mathematically impossible**. By discarding metric geometry to study pure **incidence topology**, Euler invented **graph theory**—and every modern property graph (`(:Junction)-[:PATH_TO]->(:Junction)`) is a direct descendant of his 1736 sketch!
:::

::: {.profile}
![Leonhard Euler (1707–1783)](assets/portraits/euler.png){.portrait}

**Leonhard Euler (1707–1783)** — *The Inventor of Graph Theory and Master of Mathematical Abstraction.*
Working in St. Petersburg and Berlin—and producing nearly half of his monumental output *after going completely blind*—Euler founded graph theory, topology, and much of modern notation ($e$, $i$, $f(x)$, $\Sigma$). His 1736 Königsberg paper (*Solutio problematis ad geometriam situs pertinentis*) gave us the exact abstraction behind TrailGraph's nodes, edges, vertex degrees, and **Eulerian trails** (walks that never repeat an edge—the very rule openCypher enforces nearly three centuries later!).
:::

### 17.1 The model

A **property graph** has nodes and directed relationships, each with a label (or type) and key–value properties. A trail network is one almost by definition: junctions are nodes, path segments are relationships, and a place is a node linked to the junction where it meets the paths. TrailGraph stores every map in **RelateDB**, an embedded graph database (one file, `trailgraph.rl`, no separate database daemon) queried in **Cypher**.

Each uploaded map gets a unique `map_id` (for example `map-1796959911-2` for Gyoda park or `map-1796960290-2` for Niseko), stamped on its routable nodes and relationships as both `map_id` and the older `scn` ("scenario"), so maps stay cleanly isolated inside one `.rl` file. A fresh install starts with an empty database: there are no built-in demo maps.

![TrailGraph's property-graph topology populated with real nodes and edges around the Ace family pair chairlift on Niseko (`map-1796960290-2`) in `demo/trailgraph-20261211-1333.rl`: metadata (`:MapRecord`, `:MapImage`, isolated `:OsmSeed`), attached `:POI` nodes, one-way uphill `:LIFT_TO`, bidirectional `:SKI_RUN` pairs, and the non-walkable dashed `:NEAR` halo.](assets/graph_schema_visual_map.png)

**Node labels.**

- `:MapRecord {id, map_id, name, map_type, created_at, image_width, image_height, center_lat, center_lon, min_lat, max_lat, min_lon, max_lon, transform_json, image_path, vlm_status, source, node_count, poi_count, edge_count}`, plus, for a rectified map, `original_image_path, original_width, original_height, original_model_json` (and `osm_tolerance_m, osm_changeset_id` when OSM merge runs).
- `:Junction {id, name, kind: 'junction', lat, lon, px_x, px_y, split, scn, map_id, hidden: true, goal: false}`; `split: true` marks junctions created by snapping a POI onto an edge.
- `:POI {id, name, name_en, kind, category, lat, lon, px_x, px_y, scn, map_id, hidden: false, goal, snapped}`; POIs merged from OpenStreetMap also carry `source: 'osm'`, whereas scanned POIs omit `source` (and **325 of 424** POIs in `demo/trailgraph-20261211-1333.rl` have `name_en: null`!).
- `:MapImage {image_of, role, mime, byte_count, data_base64}` (`src/graph/map_images.rs`): carries each map's work `photo` (and rectified `original`) inside exported `.rl` bundles. Notice it deliberately has **no `scn` or `map_id`** property, so routing, map readers, and deletes never accidentally touch megabyte base64 blobs!
- `:OsmSeed`, `:OsmRemovalCandidate`, `:OsmChangeset` (`src/graph/osm_store.rs`): OpenStreetMap conflation cache and audit state, isolated behind `osm_map_id` (not `scn` / `map_id`), so routing and share exports stay completely blind to them.

**Relationship types.** Walkable ones (`TRAVERSABLE_RELATIONSHIP_TYPES` in `src/graph/proximity.rs`) are `PATH`, `PATH_TO`, `SNAPPED_TO`, `LIFT_TO`, `SKI_RUN` and `EXIT_TO`. Every path edge carries `{id, mid, dist_m, distance_m, length_m, kind, path_type, grade, line_style, extraction, difficulty, step_free, source, scn, map_id, color, bridged, confidence, bidirectional}`.

- `(:Junction)-[:PATH_TO]->(:Junction)`: roads, walkways, trails (`path_type` `road`, `walkway`, `hiking_trail`; dashed strokes become trails), stored **in both directions** (a forward edge like `map-1796959911-2-e_0` and a `-rev` twin `map-1796959911-2-e_0-rev` with the flat `mid` vertex list reversed).
- `(:Junction)-[:SKI_RUN]->(:Junction)`: runs, stored in both directions, `difficulty` `beginner` / `intermediate` / `expert`. On Niseko (`map-1796960290-2`), that is 956 beginner edges (478 segments, 77.6 km), 696 expert edges (348 segments, 61.8 km), and 506 intermediate edges (253 segments, 43.2 km).
- `(:Junction)-[:LIFT_TO]->(:Junction)`: lifts, **one direction only**, uphill (`bidirectional: false`). On the image "up" is assumed to be uphill: `merge.rs` swaps a lift's ends so that it runs from the larger image $y$ to the smaller (`orient_lifts_by_image_y`). On Niseko (`map-1796960290-2`), `Ace family pair` (`osm-j1`) rides **839.2 m uphill** to `osm-j2` (`1` `:LIFT_TO` edge), while querying the reverse direction `osm-j2 -> osm-j1` returns **0**!
- `(:POI)-[:SNAPPED_TO]->(:Junction)`: `{dist_m, snap_px, difficulty: 'easy', step_free: true, source: 'merge', …}`, plus a pair of `PATH_TO` edges of `extraction: 'poi_snap'` so routers that only follow `PATH_TO` still reach the place. Routing and Cypher patterns traverse `SNAPPED_TO` in both directions.
- `:NEAR {distance_m, near_kind, radius_m}`: **never walkable**. A pre-materialized spatial fact (*"this POI is 61.1 m from `osm-j664`"* or *"dead end `osm-j36` sits 25.9 m from `osm-j13`"*), rebuilt for the whole map whenever its graph changes (`rebuild_near_links_in_connection` in `src/graph/proximity.rs`): up to `NEAR_LINKS_PER_NODE = 3` nearest junctions within `DEFAULT_NEAR_RADIUS_METERS = 120.0 m` for each POI (`poi_to_path`) and for each degree-1 dead end (`dead_end_to_path`, excluding its already-connected neighbour). Every router and map reader explicitly excludes `:NEAR`.

Here are three real `README.md`-style exploration queries verified directly against `demo/trailgraph-20261211-1333.rl`:

```sql
-- 1. Kilometres of Niseko ski run by grade (halved because runs are stored fwd + -rev)
MATCH ()-[run:SKI_RUN {map_id: 'map-1796960290-2'}]->()
RETURN run.difficulty AS difficulty,
       count(*) / 2 AS segments,
       round(sum(run.distance_m) / 2000.0, 2) AS km
ORDER BY km DESC
```

```text
{"difficulty":"beginner","segments":478,"km":77.61}
{"difficulty":"expert","segments":348,"km":61.82}
{"difficulty":"intermediate","segments":253,"km":43.16}
```

```sql
-- 2. Verify one-way uphill LIFT_TO on Ace family pair (Niseko: 839.2 m up, 0 down!)
MATCH (station:POI {id: 'map-1796960290-2-osm-node-242920053'})
      -[:SNAPPED_TO]->(bot:Junction)-[lift:LIFT_TO]->(top:Junction)
RETURN station.name AS station, bot.id AS bottom, top.id AS top,
       round(lift.distance_m, 1) AS ride_m
```

```json
{"station": "Ace family pair", "bottom": "map-1796960290-2-osm-j1",
 "top": "map-1796960290-2-osm-j2", "ride_m": 839.2}
```

```sql
-- 3. Provenance audit on Funabashi town (CV traced vs bridged vs OSM merged — 62.6 ms)
MATCH ()-[segment]->()
WHERE segment.map_id = 'map-1796963138-2'
  AND type(segment) IN ['PATH_TO', 'SKI_RUN', 'LIFT_TO']
RETURN segment.source AS source, segment.extraction AS extraction,
       count(*) AS edges, round(sum(segment.distance_m) / 1000.0, 1) AS km
ORDER BY edges DESC
```

```text
{"source":"osm","extraction":"osm","edges":3726,"km":265.3}
{"source":"unified-cv-vlm","extraction":"traced","edges":1326,"km":70.9}
{"source":"reextract_manual","extraction":"poi_snap","edges":300,"km":4.1}
{"source":"osm","extraction":"traced","edges":230,"km":11.3}
{"source":"unified-cv-vlm","extraction":"bridged","edges":66,"km":2.9}
{"source":"merge","extraction":"poi_snap","edges":62,"km":5.7}
```

::: {.concept}
**There are No Dumb Questions (Chapter 17 — Schema Design)**

**Q: Wait—if a footpath lets you walk both ways, why does TrailGraph store TWO directed `:PATH_TO` relationships (`e_0` and `e_0-rev`) instead of one undirected edge?**
**A:** Two very practical reasons! First, openCypher and RelateDB require every stored relationship to have a **direction** (`->`)—there is no undirected edge primitive on disk. Second, a curved trail segment stores its intermediate bends in `mid: [lat0, lon0, lat1, lon1, …]` **ordered from start junction to end junction**! Storing a forward edge (`e_0`) and its reversed twin (`e_0-rev`, with `mid` flipped) means *any* directed query `(a)-[:PATH_TO|SKI_RUN|LIFT_TO]->(b)` can obey one-way uphill lifts (`LIFT_TO` has no `-rev` twin!) **and** draw every curved path in exact travel order without ever guessing whether to reverse `mid`!

**Q: Why bother pre-materializing 3,047 `:NEAR` relationships in RelateDB when Cypher already has `point.distance(...)`?**
**A:** Try asking *"find every dead end sitting within 40 m of another trail it isn't connected to"* using `point.distance(...)` on Funabashi town (`1,872` junctions, `312` dead ends): without a spatial R-tree index, Cypher would compute $312 \times 1,872 = \mathbf{584\,064}$ Haversine distances on every query! Pre-computing at most `3` `:NEAR` edges per POI and dead end inside Rust (`rebuild_near_links_in_connection`) turns spatial gap-hunting into an instant **$O(d_{\text{near}})$ pointer hop**—returning Gyoda park's top 11 unbridged gaps in **7.07 ms**!
:::

### Math Room: Index-Free Adjacency vs. Relational Joins & RelateDB Page Layout

Why did TrailGraph choose an embedded property-graph database (**RelateDB**) instead of dropping two tables (`nodes` and `edges`) into SQLite? Let's compare what happens inside the CPU and disk cache when you walk a $k$-hop trail path!

**Variables and notation:**

| Symbol | Meaning | Value in `demo/trailgraph-20261211-1333.rl` |
| :--------------- | :----------------------------------------------------- | :------------------------------------------- |
| $V,\ E$ | Total nodes and total relationships in the database | $V = 9\,022$ nodes; $E = 14\,219$ relationships |
| $d_{\text{avg}}$ | Average outgoing walkable edges per `:Junction` | $2.807$ (Gyoda), $2.556$ (Niseko), $2.954$ (Funabashi) |
| $k$ | Number of hops along a queried trail path | e.g. $k = 15$ hops (Gyoda park average POI–POI path) |
| $B$ | B-tree branching factor (keys per 4 KiB disk page) | typically $B \approx 64\text{--}256$ |

**1. Relational SQL (`edges` table with a B-tree index on `from_id`).**
To step from junction $u_0$ to its neighbours, a relational engine searches a **global B-tree** indexing every edge in the entire `edges` table. A balanced binary/B-tree holding $E$ entries has height $\log_B E$ pages and requires $\approx \log_2 E$ key comparisons per lookup. Walking a $k$-hop chain performs $k$ independent index probes (a $k$-way self-join):
$$T_{\text{SQL}}(k, E) = O\!\left(k \cdot (\log_2 E + d_{\text{avg}})\right).$$
Notice the hidden villain: **$\log_2 E$ depends on the TOTAL size of the database!** Even if you only care about tiny 254-junction Gyoda park, stuffing 100 other scanned maps into `edges` grows $E$ from $14\,219$ ($\log_2 E \approx 13.8$) to $1\,400\,000$ ($\log_2 E \approx 20.4$), forcing deeper B-tree traversals and colder cache lines on *every single hop*.

**2. Native Graph Storage (Index-Free Adjacency in RelateDB).**
Inside a native property graph store, each node record holds a direct fixed-offset pointer (an adjacency slot / page ID) to the head of its outgoing and incoming relationship lists—like a hotel room with the exact room numbers of its neighbouring rooms written inside the door! Once you land on the starting node (one entry lookup), **zero global indexes are consulted for the next $k$ hops**:
$$T_{\text{graph}}(k) = O(k \cdot d_{\text{avg}}).$$
Look at the astonishing consequence: **$E$ disappeared from the formula!** Traversing $k = 15$ hops on Gyoda park inspects roughly $15 \times 2.807 \approx \mathbf{42}$ direct adjacency pointers—whether `trailgraph.rl` holds 3 maps ($E = 14\,219$) or 3,000 maps ($E = 14\,000\,000$)! (Look at Panel 2 of `math_cypher_explosion.png` below.)

**Worked numerical comparison on `demo/trailgraph-20261211-1333.rl`.**
Take a typical $k = 15$-hop walk on Gyoda park inside the 3-map bundle ($E = 14\,219$, $d_{\text{avg}} = 2.807$):
- **Relational B-tree self-join**: $15 \times (\lceil\log_2 14\,219\rceil + 2.81) \approx 15 \times (14 + 2.81) \approx \mathbf{252}$ index-key comparisons + page lookups across the global edge table.
- **Index-free adjacency**: $15 \times 2.81 \approx \mathbf{42}$ direct pointer dereferences—**$6\times$ fewer operations** even at just 3 maps, and completely immune to database growth!

**3. Wait—what about finding the *very first* node? (Where indexes DO matter!)**
Index-free adjacency accelerates *hopping* once you are already standing on a node, **not** finding the starting node by string `id`! If you run `EXPLAIN MATCH (p:POI {map_id: 'map-1796959911-2'})-[:SNAPPED_TO]->(j:Junction) RETURN p.name LIMIT 5` in RelateDB 1.5, the planner's `MorselPipeline` emits a polite performance hint:
```text
Relate.Notification.Statement.MissingIndex:
  the equality predicate on map_id filters :POI without a range index on (:POI {map_id})
  remedy: CREATE INDEX relate_POI__map_5fid FOR (n:POI) ON (n.map_id)
```
TrailGraph felt this firsthand when persisting a 4,240-element Niseko map edge-by-edge (`MATCH (a:Junction {id: $from_id}), (b:Junction {id: $to_id}) CREATE (a)-[:SKI_RUN]->(b)`): without `id` indexes, every edge write scanned all 1,597 junctions! Adding explicit label-scoped node-ID indexes in `src/graph/browser_export.rs` (and matching endpoints by label in `persist_merged_graph` and `rebuild_near_links_in_connection`) collapsed writing Niseko from **31 seconds to 2 seconds**—a **$15.5\times$ speedup**:

```rust
// src/graph/browser_export.rs — index entry points for fast edge creation
pub fn create_node_id_indexes(database: &Database) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    for (index_name, label) in [
        ("trailgraph_junction_id", "Junction"),
        ("trailgraph_poi_id", "POI"),
    ] {
        connection
            .query(&format!(
                "CREATE INDEX {index_name} IF NOT EXISTS FOR (node:{label}) ON (node.id)"
            ))
            .map_err(to_error_string)?;
    }
    Ok(())
}
```

**RelateDB single-file page layout & embedded WAL.** Everything lives inside one binary file (`trailgraph.rl`): fixed-size storage pages hold node/relationship records and property blocks, paired with an embedded **Write-Ahead Log (WAL)** so every committed transaction is atomic and crash-safe (ACID). Calling `database.checkpoint()` folds WAL entries cleanly back into the main pages; calling `Database::open(":memory:")` runs the identical engine in RAM for unit tests and public-site read-only Cypher (`src/graph/browser_query.rs`).

### 17.2 Cypher vs SQL vs adjacency lists

::: {.story}
**History: Edgar F. Codd's 1970 Relational Revolution—and Why Graph Queries Went Back to the Chalkboard.**
In 1970, British-born IBM researcher **Edgar F. Codd** published a 12-page paper (*A Relational Model of Data for Large Shared Data Banks*) that overthrew messy, brittle mainframe pointer-chasing databases (IMS, CODASYL) by proving that *all* business data could live in simple mathematical **tables** (relations) queried declaratively with set algebra—the blueprint that gave birth to **SQL**. Codd won the 1981 Turing Award and transformed computing. Yet half a century later, when your data is a dense web of trails, lifts, and social links, forcing variable-length paths into flat tables makes SQL write tangled `WITH RECURSIVE` self-joins. In 2011, engineers at Neo4j (and later the **openCypher** community) asked a disarmingly simple question: *what if a declarative query language kept Codd's clean separation of "what I want" from "how to execute it," while letting you draw the graph right inside the text—`(a:POI)-[:SNAPPED_TO]->(j:Junction)`—just like on a chalkboard?* RelateDB speaks that exact openCypher dialect!
:::

::: {.profile}
![Edgar F. Codd (1923–2003)](assets/portraits/codd.png){.portrait}

**Edgar F. Codd (1923–2003)** — *Father of the Relational Model and Declarative Querying.*
An RAF coastal-command pilot in World War II before joining IBM Research in San Jose, Codd gave databases their mathematical spine: physical data independence, declarative set-based queries, and three-valued `NULL` logic (which we will meet face-to-face in Chapter 20!). Cypher doesn't reject Codd—it generalizes his declarative insight from flat tables to connected graphs.
:::

Here is the exact same question asked three ways on `demo/trailgraph-20261211-1333.rl`: *for pairs of places on Gyoda park (`map-1796959911-2`), how many walkable hops apart are they?*

**1. Cypher** (the drawer's `Shortest Path` preset, verbatim):

```sql
MATCH (a:POI {map_id: $map_id}), (b:POI {map_id: $map_id})
WHERE a.id <> b.id
MATCH p = shortestPath(
  (a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO|PATH*1..30]-(b)
)
RETURN a.name AS from_poi, b.name AS to_poi, length(p) AS hops
LIMIT 5
```

On Gyoda park (`map-1796959911-2`), RelateDB 1.5 answers the first 5 pairs immediately (`東入口 → 駐車場`: 4 hops; `東入口 → 東区域`: 10 hops; `東入口 → レストランコーナー`: 15 hops)—and computes `shortestPath` from `北入口` to **all 60 other POIs** (58 reachable, max 27 hops, average 15.1 hops) in just **18.88 ms**!

**2. SQL** (nodes and edges as flat tables, using a recursive common table expression; one start node at a time):

```sql
WITH RECURSIVE reach(node_id, hops) AS (
  SELECT e.to_id, 1 FROM edges e
   WHERE e.from_id = :start
     AND e.type IN ('PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO')
  UNION
  SELECT e.to_id, r.hops + 1 FROM reach r
    JOIN edges e ON e.from_id = r.node_id
   WHERE r.hops < 30
     AND e.type IN ('PATH_TO', 'SKI_RUN', 'LIFT_TO', 'SNAPPED_TO')
)
SELECT n.name, MIN(r.hops) AS hops FROM reach r
  JOIN nodes n ON n.id = r.node_id
 WHERE n.label = 'POI' GROUP BY n.name;
```

(`UNION` without `ALL` stops re-visiting identical `(node, hops)` rows, but the recursion still explores by hop count rather than settling each node once; a production SQL version has to track a visited array manually.)

**3. In-memory adjacency list** (what TrailGraph's Rust router builds per request in `src/graph/routing.rs`): `HashMap<NodeId, Vec<(NodeId, EdgeId, f64)>>`, loaded once from RelateDB's rows, then searched with a `BinaryHeap` Dijkstra loop in ~1 ms.

| Capability | Cypher (RelateDB) | SQL (Recursive CTE) | Rust Adjacency List |
| :------------------------- | :------------------------------------ | :--------------------------- | :--------------------------- |
| Expresses multi-hop paths | Natively (`*1..30`, `shortestPath`) | Verbose recursive CTE | Explicit loop in Rust |
| Variable-length patterns | One ASCII-art line | One CTE per pattern | Custom BFS/DFS function |
| Edge weights & custom rules | `CALL` procedure, or post-filter (slow) | Possible, clumsy & slow | Trivial: any predicate + `BinaryHeap` |
| Ad-hoc user exploration | Yes: live Cypher drawer & CLI | Yes, but no graph vocabulary | No (compiled code only) |
| Weighted routing speed | Good for hop counts only | Poor on cyclic graphs | Best (~1 ms per map) |

TrailGraph uses each tool where it shines: **RelateDB + Cypher** for single-file ACID storage, schema queries, Smart Search, OSM conflation, and ad-hoc exploration; **in-memory Rust adjacency lists + Dijkstra** for metric-weighted, rule-aware routing (§19), exposed seamlessly inside Cypher via `CALL trailgraph.route_from_gps(...)`.

### Math Room: Combinatorial Path Explosion (`[*1..30]`) vs. `shortestPath` & Trail Isomorphism

::: {.concept}
**The Cloned-Hiker Metaphor: Why `[*1..30]` Explodes While `shortestPath` Cruises.**
Imagine standing at `北入口` (North Entrance) in Gyoda park with 254 trail junctions ahead of you:

- **`shortestPath` (Hikers Leaving Chalk Arrows):** A wave of hikers fans out together. The *very first* hiker to reach any junction draws a chalk arrow on the pavement (*"been here at hop 4!"*). Any hiker arriving later sees the chalk mark and stops immediately. Even with loops everywhere, each of the 241 connected junctions is explored **at most once** ($O(V + E)$).
- **Unguarded `[*1..30]` (Self-Cloning Hikers):** At every junction, each hiker **clones themselves** down every outgoing path they haven't personally stepped on yet! With loops and forks, two hikers become 8, then 46, then 3,946—even though they are all milling around the *same* 70 park junctions!
:::

To understand *how fast* `[*1..d]` explodes in openCypher, we must distinguish **four** kinds of sequences on a graph $G = (V, E)$:

| Traversal Rule | What Can Repeat? | Mathematical Name | OpenCypher / TrailGraph Equivalent |
| :-------------------- | :-------------------------------- | :-------------------- | :------------------------------------------------- |
| Anything goes | Both nodes **and** edges | **Walk** | Unconstrained matrix power $A^d$ |
| Unique relationship IDs | Nodes may repeat; **edges cannot** | **Trail** (*trail isomorphism*) | `MATCH p = (a)-[:PATH_TO*1..d]->(b)` |
| Unique vertex IDs | Neither nodes nor edges | **Simple path** | Vertex-disjoint DFS |
| Settle each node once | Visited nodes pruned globally | **BFS shortest tree** | `MATCH p = shortestPath((a)-[:PATH_TO*1..d]-(b))` |

**Why does openCypher enforce *trail isomorphism* (relationship-uniqueness)—and why does it STILL explode?**
Standard openCypher prevents infinite ping-pong loops on a single edge by forbidding the **same relationship ID** from appearing twice inside one `MATCH` pattern. That guarantees termination on finite graphs, *not* tractability! Even worse in TrailGraph: because every two-way path segment is stored as **two distinct directed relationships** (`e_0` forward and `e_0-rev` backward), walking $A \xrightarrow{\texttt{e\_0}} B \xrightarrow{\texttt{e\_0-rev}} A$ uses **two different relationship IDs**—making a 2-hop U-turn a legal openCypher trail!

If each junction has an effective forward branching factor $b \approx d_{\text{avg}} - 1$ (or up to $d_{\text{avg}}$ with `-rev` U-turns), the number of trails of length up to $d$ grows as a geometric series:
$$N_{\text{trails}}(d) \approx \sum_{k=1}^{d} b^k = \frac{b(b^d - 1)}{b - 1} = \Theta(b^d).$$

**Exact live measurements on `demo/trailgraph-20261211-1333.rl` (Gyoda park, starting at `北入口` / `map-1796959911-2-j_split_149_1`, 254 junctions total):**

| Max hop $d$ | BFS distinct nodes (`shortestPath`) | Cumulative simple paths | Cumulative junction trails (edge-unique) | Cumulative walks | RelateDB 1.5 `[*1..d]` paths (incl. `poi_snap`) | RelateDB 1.5 `execute_ms` |
| ----------: | ----------------------------------: | ----------------------: | ---------------------------------------: | ---------------: | ----------------------------------------------: | ------------------------: |
| 1 | 2 | 2 | 2 | 2 | 2 | 4.55 ms |
| 2 | 5 | 5 | 7 | 7 | 8 | 4.81 ms |
| 3 | 8 | 8 | 15 | 17 | 19 | 5.22 ms |
| 4 | 12 | 12 | 32 | 42 | 46 | 8.32 ms |
| 5 | 19 | 21 | 61 | 97 | 93 | 10.02 ms |
| 6 | 31 | 46 | 133 | 248 | 213 | 33.98 ms |
| 7 | 47 | 99 | 316 | 646 | 477 | 83.15 ms |
| 8 | 59 | 187 | 939 | 1,974 | 1,328 | 246.97 ms |
| 9 | 69 | 341 | 3,009 | 6,385 | 3,946 | **825.23 ms** |
| 10 | 76 *(capped at 241)* | 616 | **10,741** | **24,183** | *(~12,000+)* | *(~2.7 s)* |

Look at `d = 7 → 8 → 9`: RelateDB's execution time triples at every single extra hop (**83 ms → 247 ms → 825 ms**), with effective branching factor $b \approx 2.65\text{--}3.0$! By $d = 14$ it blows past **two minutes**, and at `[*1..30]`, $2.65^{30} \approx 5.2 \times 10^{12}$ trails—longer than your phone battery could ever survive! Meanwhile, **`shortestPath` from `北入口` to all 60 POIs up to 30 hops settles in 18.88 ms**.

![Left: Exact measured combinatorial explosion from North Entrance on Gyoda park (`demo/trailgraph-20261211-1333.rl`)—openCypher trails soar as $b^d$ (3,946 paths / 825 ms at just $d=9$), while `shortestPath` BFS settles in 18.9 ms. Center: Relational B-tree index joins $O(k\log_2 E)$ vs. RelateDB index-free adjacency $O(k \cdot d_{\text{avg}})$. Right: Measured RelateDB 1.5 write latency comparing per-row `UNWIND ... MATCH` ($O(R \cdot E)$: 14.22 s at 1,000 rows) against chunked `WHERE r.id IN $ids` ($O(E + R)$: 30.7 ms—463× faster!).](assets/math_cypher_explosion.png)

**Wait: why isn't `shortestPath` enough for TrailGraph's turn-by-turn router?**
Because Cypher's `shortestPath` minimizes **hops** (edge count), **not metres**! A graph where two giant 400-metre outer arterials bypass ten crisp 40-metre neighbourhood blocks tricks `shortestPath` every time. Here are **three real counterexamples** measured directly on `demo/trailgraph-20261211-1333.rl` (comparing RelateDB `shortestPath` vs. TrailGraph's weighted Dijkstra):

| Map (`demo/trailgraph-20261211-1333.rl`) | Origin POI → Destination POI | Cypher `shortestPath` (BFS) | Rust Dijkstra (`route_from_gps`) | Walk Saved! |
| :--------------------------------------- | :--------------------------------------------- | :-------------------------- | :------------------------------- | ----------: |
| **Funabashi town** (`map-1796963138-2`) | `マツモトキヨシ` → `夏見日枝神社` | **9 hops** · **947.8 m** *(uses 385.2 m + 207.0 m arterials!)* | **10 hops** · **432.3 m** | **515.5 m (54%)** |
| **Niseko ski** (`map-1796960290-2`) | `Toilet` (`osm-2039614934`) → `Ace family pair` | **7 hops** · **1,707.8 m** *(rides 839.2 m lift + 691.1 m run!)* | **9 hops** · **748.6 m** | **959.2 m (56%)** |
| **Gyoda park** (`map-1796959911-2`) | `行田団地` → `船橋警察署行田交番` | **6 hops** · **330.8 m** | **7 hops** · **227.7 m** | **103.1 m (31%)** |

Adding **one** extra hop from Matsumoto Kiyoshi to Natsumi Hie Shrine cuts over **half a kilometre** off your walk! That is why Cypher's `shortestPath` is great for quick topological hop counts, while weighted navigation belongs to Dijkstra (§19).

### Math Room: Query Planner Execution Models — `UNWIND` ($O(R \cdot E)$) vs. Chunked `WHERE IN` ($O(E + R)$)

Suppose OpenStreetMap conflation (§26) just compared $R = 1\,000$ trail edges on Funabashi town (`map-1796963138-2`, which has 5,698 `:PATH_TO` edges inside a database holding $E_{\text{PATH\_TO}} = 8\,516$ `:PATH_TO` edges total) and needs to stamp `osm_status` on each edge in RelateDB. Most Cypher textbooks recommend writing `UNWIND $rows AS row MATCH ()-[r:PATH_TO]->() WHERE r.id = row.id SET ...`. Let's ask RelateDB 1.5's own query planner (`EXPLAIN`) what actually executes under the hood!

```text
-- EXPLAIN UNWIND $ids AS eid MATCH ()-[r:PATH_TO]->() WHERE r.map_id = '...' AND r.id = eid
+------------------+----+------------------------------------------------------------+
| Operator         | Id | Details                                                    |
+------------------+----+------------------------------------------------------------+
| + ProduceResults | 0  | 1 item(s)                                                  |
| | + Expand       | 1  | ()-[r:PATH_TO]->(), WHERE filter, strategy: MorselPipeline |
| | | + Unwind     | 2  | AS eid                                                     |
+------------------+----+------------------------------------------------------------+
```

**1. Nested-Loop `Apply` (`UNWIND` → `Expand`):**
Notice that `Unwind` sits *below* `Expand`, and relationship property `r.id` has no relationship index! For **every single row** emitted by `Unwind` ($i = 1, 2, \dots, R$), the `Expand` operator scans **all** $E_{\text{PATH\_TO}}$ relationships from scratch to check `r.id = eid`:
$$C_{\text{UNWIND}}(R, E) = R \times E_{\text{PATH\_TO}} = O(R \cdot E).$$
At $R = 1\,000$ rows and $E_{\text{PATH\_TO}} = 8\,516$, RelateDB performs **$8\,516\,000$ edge inspections**!

**2. Single-Scan `HashSet` Probe (Chunked `WHERE r.id IN $ids`):**
Now invert the loop! Pass two parameters: `$ids` (a list of up to 2,000 IDs) and `$by_id` (a map from edge ID to its property payload):

```sql
MATCH ()-[r:PATH_TO]->()
WHERE r.map_id = $scn AND r.id IN $ids
SET r.osm_status = $by_id[r.id].status,
    r.osm_review = $by_id[r.id].review
```

Now there is **no `Unwind` loop**! RelateDB builds an in-memory set from `$ids` in $O(R)$ and runs `Expand` **exactly once**, testing `r.id IN $ids` in $O(1)$ average time per edge and reading `$by_id[r.id]` in $O(1)$:
$$C_{\text{IN}}(R, E) = E_{\text{PATH\_TO}} + O(R) = O(E + R).$$
For $R = 1\,000$ rows, that is just **8,516** edge inspections instead of **8,516,000**—a **$1\,000\times$ reduction in scan work**!

**Live benchmark measured on `demo/trailgraph-20261211-1333.rl` (Funabashi town `map-1796963138-2`, RelateDB v1.5.0 `--timings`):**

| Rows Updated ($R$) | `UNWIND ... MATCH` (`execute_ms`) | Chunked `WHERE r.id IN $ids` (`execute_ms`) | Measured Speedup |
| -----------------: | --------------------------------: | ------------------------------------------: | ---------------: |
| 50 | 1,685.5 ms | **29.0 ms** | **58×** |
| 200 | 5,771.9 ms | **19.5 ms** | **296×** |
| 400 | 6,501.6 ms | **23.9 ms** | **272×** |
| 1,000 | **14,215.7 ms** (14.2 s!) | **30.7 ms** | **463×** |
| 2,000 | *(~28.4 s linear trend)* | **45.9 ms** | **~620×** |
| 4,000 *(2 chunks of 2,000)* | *(~56.9 s linear trend)* | **~91.7 ms** | **~620×** |

(See Panel 3 of `math_cypher_explosion.png` above, and `write_by_id` in `src/graph/osm_store.rs` §26.4!)

::: {.exercise}
**Pattern-Interrupt Challenge #22 — Be the Query Planner!**
A teammate writes a batch cleanup query to mark 1,500 edges on Niseko (`map-1796960290-2`, inside `demo/trailgraph-20261211-1333.rl` with $E_{\text{SKI\_RUN}} = 2\,170$ ski-run edges):
```sql
UNWIND $ids AS eid
MATCH ()-[r:SKI_RUN {map_id: $map_id}]->()
WHERE r.id = eid
SET r.groomed = true
```
1. How many `:SKI_RUN` edges does RelateDB inspect in total?
2. Rewrite the query in **3 lines** so RelateDB inspects `:SKI_RUN` edges **once**, and compute the exact reduction factor!
:::

::: {.solution}
**Step-by-Step Solution:**

1. Without a relationship index on `r.id`, `UNWIND` drives `Expand` $1\,500$ separate times over all $2\,170$ `:SKI_RUN` relationships:
   $$1\,500 \times 2\,170 = \mathbf{3\,255\,000\text{ edge inspections}}!$$

2. Rewrite with `WHERE r.id IN $ids`:

   ```sql
   MATCH ()-[r:SKI_RUN {map_id: $map_id}]->()
   WHERE r.id IN $ids
   SET r.groomed = true
   ```

   Now RelateDB scans the $2\,170$ `:SKI_RUN` edges **exactly once**—a **$1\,500\times$ reduction** in relationship scans!
   *Why it matters in TrailGraph:* Turning an inner scan inside `UNWIND` into a single `WHERE ... IN $ids` pass is the single biggest RelateDB write optimization in the entire codebase (`src/graph/osm_store.rs`).
:::

### 17.3 War story: the two-minute query freeze (`[*1..30]` without `shortestPath`)

Early in TrailGraph's Cypher drawer, the `Shortest Path` preset tried to find routes between pairs of POIs using a plain variable-length pattern:

```sql
MATCH p = (a)-[:SNAPPED_TO|SKI_RUN|LIFT_TO|PATH_TO*1..30]-(b)
```

On a toy 6-node test map it answered instantly. The moment we ran it on a real scanned map with real loops (like Gyoda park's 254 junctions or Niseko's 1,597 junctions in `demo/trailgraph-20261211-1333.rl`), the query engine **froze past two full minutes**—CPU pegged at 100%, zero rows returning!

The culprit was the exact $O(b^d)$ trail explosion we just derived: even from one single entrance (`北入口` on Gyoda park), enumerating `[*1..9]` already generates **3,946 trails in 825 ms**, tripling with every additional hop. Wrapping the pattern in `shortestPath(...)` cut the preset from a multi-minute hang to **18.9 ms** for all 60 POIs.

And there was a **second** sting hidden in the tail! As `README.md` documents on Niseko, even *with* `shortestPath(...)`, bolting a path-level difficulty filter onto the pattern (`WHERE none(r IN relationships(descent) WHERE r.difficulty = 'expert')`) forced RelateDB 1.5 to reject optimal BFS paths and backtrack through alternative trails—freezing past **two minutes** all over again! The permanent lesson: **variable-length patterns are a convenience, not a routing algorithm.** Use `shortestPath` for unconstrained hop-counts, and call `CALL trailgraph.route_from_gps(...)` (§19) whenever edge weights or difficulty filters matter.

### 17.4 War story: why nested maps broke RelateDB 1.5 (`InvalidPropertyValueType`)

TrailGraph's first graph schema stored curved path polylines inside each edge's `mid` property as JSON-like lists of coordinate maps: `mid: [{lat: 35.7175, lon: 139.9747}, {lat: 35.7175, lon: 139.9746}, …]`. When we upgraded from Relate 1.2 to **RelateDB 1.5**, every map persistence call suddenly crashed at write time with:
```text
InvalidPropertyValueType: relationship properties cannot hold lists of maps
```
Like Neo4j and the openCypher property specification, RelateDB 1.5 permits primitives (`Int`, `Float`, `String`, `Bool`) and **flat homogeneous lists** (`[f64]`, `[i64]`, `[String]`) on nodes and relationships—*never* nested maps inside lists!

The fix was cleaner, smaller, and faster: pack every polyline into a **flat interleaved `f64` array** `[lat0, lon0, lat1, lon1, …]` (for instance, Gyoda park edge `map-1796959911-2-e_0` stores 10 intermediate bends in a 20-float array `[35.717516, 139.974750, 35.717534, 139.974690, …]`, cutting memory overhead by eliminating 10 heap-allocated hash maps per edge!). Even better, the reader (`decode_midpoint_list` in `src/graph/types_and_helpers.rs`) inspects `items[0]`: if it is a legacy `Value::Map`, it decodes `{lat, lon}`; otherwise it reads pairs via `.chunks_exact(2)`—keeping older `.rl` files 100% readable without a migration script:

```rust
// src/graph/types_and_helpers.rs — dual-format polyline decoder
pub(super) fn decode_midpoint_list(value: Option<&Value>) -> Vec<[f64; 2]> {
    let Some(Value::List(items)) = value else { return Vec::new(); };
    if items.is_empty() { return Vec::new(); }
    if matches!(items[0], Value::Map(_)) {
        // Legacy [{lat, lon}, ...] format from pre-1.5 databases
        return items.iter().filter_map(|item| {
            let Value::Map(entry) = item else { return None; };
            let latitude = match entry.get("lat") {
                Some(Value::Float(float_val)) => *float_val,
                Some(Value::Int(int_val)) => *int_val as f64,
                _ => return None,
            };
            let longitude = match entry.get("lon") {
                Some(Value::Float(float_val)) => *float_val,
                Some(Value::Int(int_val)) => *int_val as f64,
                _ => return None,
            };
            Some([latitude, longitude])
        }).collect();
    }
    let floats: Vec<f64> = items.iter().filter_map(|item| match item {
        Value::Float(float_val) => Some(*float_val),
        Value::Int(int_val) => Some(*int_val as f64),
        _ => None,
    }).collect();
    floats.chunks_exact(2).map(|pair| [pair[0], pair[1]]).collect()
}
```

*(The exact same flat `[lat0, lon0, …]` trick also powers `:OsmSeed.node_ref_coords` in `src/graph/osm_store.rs`!)*

### 17.5 War story: the `UNWIND` full-scan cliff in OSM batch diffs

When we built the two-way OpenStreetMap merge (§26), comparing a town map produced hundreds to thousands of `osm_status` and `osm_review_json` updates across both forward and `-rev` edges. Our first persistence code in `src/graph/osm_store.rs` followed standard Cypher folklore: `UNWIND $rows AS row MATCH ()-[r:PATH_TO]->() WHERE r.id = row.id SET ...`.

On a 10-edge unit test it took 3 ms. On the Gyoda town scan, saving 400 edge statuses suddenly stalled for **29 seconds** (and on Funabashi town's 4,000-edge update workload in `demo/trailgraph-20261211-1333.rl`, extrapolated past **56 seconds**!). Profiling revealed the nested-loop cliff from the Math Room above: `UNWIND` re-scanned all 8,516 `:PATH_TO` edges once per row. Replacing it with `write_by_id`—batching **2,000 IDs per query** via `WHERE r.id IN $ids` and reading each row's payload from `$by_id[r.id]`—collapsed town-map comparison writes from **14–29 seconds down to 0.1–0.7 seconds** (and just **45.9 ms** per 2,000-edge chunk on Funabashi town!).

### 17.6 War story: the ghost file lock (`trailgraph.rl` & `Database::clone`)

RelateDB's single-file `.rl` bundle guarantees ACID integrity by acquiring an **exclusive OS file lock** on `trailgraph.rl` for its single writer process. That design is blissfully simple—no daemon to babysit on an Android phone!—until two bugs taught us how seriously RelateDB enforces that lock:

1. **Test suites and stray servers colliding.** Running two integration tests against the default `DATA_DIR=.`, or starting a second `cargo run` when one was already listening on port 3000, crashed with a database lock error—or worse, hung waiting for a ghost lock! TrailGraph now follows two ironclad rules: every test gets its own isolated temp `DATA_DIR`, and `src/server.rs` **binds its TCP port first** *before* opening `trailgraph.rl` (so a second server exits immediately on `EADDRINUSE` instead of touching the lock).
2. **Whole-database export (`GET /api/database/export`).** When we added *Share / Save `trailgraph.rl`*, our first instinct was to call `Database::clone("trailgraph.rl", scratch_out)` directly. RelateDB flatly refused: *you cannot clone a writer-held bundle while a live server has it open, nor stream the raw file while commits are appending to its embedded WAL!* The clean solution in `src/graph/database_export.rs` is a 4-step choreography:
   1. Call `database.checkpoint_if_pending()` to flush pending WAL commits.
   2. Copy the raw bytes of `trailgraph.rl` to a unique scratch file `export-copy-{pid}-{ns}-{seq}.rl`.
   3. Call `Database::clone(copied_bundle, clean_bundle, CloneOptions::default())` on that **unlocked** copy—which replays any remaining WAL entries into a clean, self-contained `.rl` bundle with an empty WAL.
   4. Attach `:MapImage` nodes, stream the bytes, and let the RAII `ScratchFiles` guard delete every temporary file in `Drop`, even if an error fires halfway through!

> **Under the Hood.** All Cypher execution in Rust uses relate's `Connection::query` / `Connection::query_with_params` (never `.run`). Uploaded `.rl` imports (`src/graph/database_import.rs`) use `Database::open_ephemeral`, which loads snapshot + WAL into RAM and releases the file immediately so the scratch upload can be deleted before merging begins.

::: {.exercise}
**Chapter 17 Workshop — Property Graphs, RelateDB Internals & Live `demo/` Diagnostics! (3-Tier Ladder)**

Every exercise below uses the real 3-map dataset in `demo/trailgraph-20261211-1333.rl` (copied to `/tmp/trailgraph-demo.rl`):

- **Level 1 — Warm-Up (Simple):**
  1. On Niseko (`map-1796960290-2`), why does `MATCH (j2:Junction {id: 'map-1796960290-2-osm-j2'})-[:LIFT_TO]->(j1:Junction {id: 'map-1796960290-2-osm-j1'}) RETURN count(*)` return **`0`**, whereas reversing the arrow (`j1 -> j2`) returns **`1`** (`839.2 m`)?
  2. Why does Gyoda park's `:MapRecord` say `edge_count: 652` while `MATCH ()-[r:PATH_TO {map_id: 'map-1796959911-2'}]->() RETURN count(r)` returns **`774`**?
  3. Which relationship type in `demo/trailgraph-20261211-1333.rl` (`3,047` edges total) is strictly **never walkable** by any router?

- **Level 2 — Field Practice (Intermediate):**
  1. **Spot the Explosion!** On Gyoda park (`254` junctions, effective branching factor $b \approx 2.65$ including `-rev` edges), our `[*1..9]` measurement from `北入口` produced `3,946` trails in `825 ms`. Estimate how many trails `[*1..20]` would generate at $b = 2.65$ (hint: $3\,946 \times 2.65^{11}$), and estimate the runtime if RelateDB processes roughly `4,800` trails per second!
  2. **Fix the Planner Cliff!** Suppose you need to stamp `osm_status = 'matched'` on `2,000` `:PATH_TO` edges in Funabashi town (`map-1796963138-2`, inside the 3-map database holding `8,516` `:PATH_TO` edges). Calculate the number of edge inspections for `UNWIND $ids AS eid MATCH ()-[r:PATH_TO]->() WHERE r.id = eid SET ...` versus `MATCH ()-[r:PATH_TO]->() WHERE r.map_id = $scn AND r.id IN $ids SET ...`, and check the ratio against our measured RelateDB 1.5 timings (`~28.4 s` vs `45.9 ms`).

- **Level 3 — Deep Dive (Difficult): Design a Fast `:NEAR` Disconnected-Island & Unsnapped-POI Diagnostic!**
  Gyoda park (`map-1796959911-2`) has `254` junctions split into `5` connected components (`241`, `5`, `3`, `3`, `2`), plus `285` pre-materialized `:NEAR` edges (`102` `dead_end_to_path` and `183` `poi_to_path`).
  1. Write a **fast** Cypher diagnostic query using `:NEAR {near_kind: 'dead_end_to_path'}` that finds the closest unbridged dead-end gaps ($\le 60\text{ m}$) that are **not** connected within 4 hops, and then classifies whether the top 12 tightest gaps are short detours or **disconnected trail islands** (`> 30` hops / unreachable)—*without* triggering a multi-minute `OPTIONAL MATCH shortestPath` stall across all 102 `:NEAR` pairs!
  2. Write a second diagnostic query checking whether **any** `:POI` on Gyoda park lacks a `:SNAPPED_TO` link, and reporting each POI's nearest junction distance from `:NEAR {near_kind: 'poi_to_path'}`.
:::

::: {.solution}
**Complete Step-by-Step Solutions (Verified on `demo/trailgraph-20261211-1333.rl`):**

- **Level 1 (Warm-Up):**
  1. **`:LIFT_TO` is stored one-way uphill only** (`bidirectional: false`, no `-rev` edge), oriented from bottom station `osm-j1` to top station `osm-j2` (`839.2 m`), so querying downhill `j2 -> j1` matches **`0`** edges!
  2. `edge_count: 652` counts junction-to-junction path edges. Snapping Gyoda park's `61` POIs adds `61 × 2 = 122` bidirectional `poi_snap` `:PATH_TO` connector edges (`POI -> Junction` and `Junction -> POI`), and $652 + 122 = \mathbf{774}$!
  3. **`:NEAR`** (`285` on Gyoda, `1,300` on Niseko, `1,462` on Funabashi = `3,047` total) is strictly spatial metadata and is excluded by every router and map reader.
  *Why it matters in TrailGraph:* Prevents skiers from routing downhill on chairlifts and stops hikers from teleporting across cliffs via `:NEAR`.

- **Level 2 (Field Practice):**
  1. Scaling from $d = 9$ (`3,946` trails) by 11 more hops at $b = 2.65$:
     $$2.65^{11} \approx 45\,382 \implies 3\,946 \times 45\,382 \approx \mathbf{1.79 \times 10^8\text{ trails}} \text{ (179 million!)}.$$
     At $4\,800\text{ trails/s}$: $1.79 \times 10^8 / 4\,800 \approx 37\,300\text{ s} \approx \mathbf{10.4\text{ hours}}$—for a tiny 254-junction park! (Meanwhile `shortestPath` settles all 60 POIs in **18.9 ms**.)
  2. Edge inspections:
     - `UNWIND`: $2\,000 \times 8\,516 = \mathbf{17\,032\,000}$ inspections (~28.4 s at RelateDB's measured scan rate).
     - `WHERE r.id IN $ids`: **8,516** inspections + 2,000 $O(1)$ hash lookups (**45.9 ms** measured—**~620× faster**!).
  *Why it matters in TrailGraph:* Understanding exponential path blowup and nested-loop scans turns 10-hour freezes and 30-second writes into sub-50-millisecond queries.

- **Level 3 (Deep Dive):**
  1. **Two-stage `:NEAR` island diagnostic (runs in `21.83 ms` on `demo/trailgraph-20261211-1333.rl`!):**
     The trick is **pruning BEFORE `shortestPath`**: first filter `:NEAR` to tight gaps ($\le 60\text{ m}$), reject pairs already joined within 4 hops using `NOT EXISTS`, and cap to the top 12 candidates with `WITH ... ORDER BY ... LIMIT 12` before running `OPTIONAL MATCH shortestPath`:

     ```sql
     MATCH (dead:Junction {map_id: $map_id})
           -[near:NEAR {near_kind: 'dead_end_to_path'}]->(target:Junction {map_id: $map_id})
     WHERE near.distance_m <= 60.0
       AND NOT EXISTS { MATCH (dead)-[:PATH_TO*1..4]-(target) }
     WITH dead, target, near ORDER BY near.distance_m ASC LIMIT 12
     OPTIONAL MATCH walk = shortestPath((dead)-[:PATH_TO*1..30]-(target))
     RETURN dead.id AS dead_end, target.id AS nearby_junction,
            round(near.distance_m, 1) AS gap_m,
            CASE WHEN walk IS NULL THEN 'ISLAND (>30 hops / disconnected)'
                 ELSE toString(length(walk)) + ' hops' END AS reachability
     ```

     **Exact live output on Gyoda park (`map-1796959911-2`, 12 rows, `21.83 ms`):** immediately exposes **three genuine disconnected islands** sitting just 25.9–30.7 m from the main network:

     ```json
     {"dead_end": "map-1796959911-2-osm-j36", "nearby": "osm-j13",
      "gap_m": 25.9, "reachability": "ISLAND (>30 hops / disconnected)"}
     {"dead_end": "map-1796959911-2-osm-j68", "nearby": "j_split_101_0",
      "gap_m": 27.3, "reachability": "ISLAND (>30 hops / disconnected)"}
     {"dead_end": "map-1796959911-2-osm-j1",  "nearby": "j_98",
      "gap_m": 28.2, "reachability": "16 hops"}
     {"dead_end": "map-1796959911-2-osm-j68", "nearby": "j_15",
      "gap_m": 30.7, "reachability": "ISLAND (>30 hops / disconnected)"}
     ```

  2. **Unsnapped POI & snap-distance audit (runs in `2.69 ms` on Gyoda park):**

     ```sql
     MATCH (p:POI {map_id: $map_id})
     OPTIONAL MATCH (p)-[s:SNAPPED_TO]->(:Junction)
     OPTIONAL MATCH (p)-[n:NEAR {near_kind: 'poi_to_path'}]->(:Junction)
     WITH p, count(DISTINCT s) AS snap_count, round(min(n.distance_m), 1) AS nearest_path_m
     RETURN p.name AS poi, snap_count, nearest_path_m
     ORDER BY snap_count ASC, nearest_path_m DESC
     LIMIT 5
     ```

     **Exact live output:** every one of Gyoda park's 61 POIs has `snap_count: 1` (0 unsnapped!), and the farthest snapped POI from a path node is `船橋市立行田中学校` at `85.0 m` (followed by `税務大学校　東京研修所` at `74.0 m`).
  *Why it matters in TrailGraph:* Pre-materialized `:NEAR` links let you audit CV gap-bridging quality and POI snap health in ~20 ms using pure Cypher—without touching a single line of Rust!
:::

## 18. Snapping places onto paths

### 18.1 The perpendicular foot

For a place at $\mathbf{q}$ and a segment $\overline{\mathbf{p}_k\mathbf{p}_{k+1}}$, the nearest point of the segment is

$$
t^\star = \operatorname{clamp}\!\left(\frac{(\mathbf{q} - \mathbf{p}_k)\cdot(\mathbf{p}_{k+1} - \mathbf{p}_k)}{\|\mathbf{p}_{k+1} - \mathbf{p}_k\|^2},\ 0,\ 1\right), \qquad \mathbf{x}^\star = \mathbf{p}_k + t^\star(\mathbf{p}_{k+1} - \mathbf{p}_k).
$$

### Math Room: Proof that the clamp is right

Suppose you want to walk from a café at $\mathbf{q}$ to the nearest point on a straight trail segment running from $\mathbf{p}_k$ to $\mathbf{p}_{k+1}$. The standard recipe projects $\mathbf{q}$ onto the *infinite* line through the segment, and then clamps the parameter $t$ to $[0, 1]$. Why does clamping always give the exact closest point on the finite segment?

**Variables and notation:**

| Symbol | Meaning |
| :------------------- | :--------------------------------------------- |
| $\mathbf{p}_k,\ \mathbf{p}_{k+1} \in \mathbb{R}^2$ | start and end points of the $k$-th polyline segment |
| $\mathbf{d} = \mathbf{p}_{k+1} - \mathbf{p}_k$ | segment direction vector |
| $\mathbf{q} \in \mathbb{R}^2$ | query point (café or GPS position) |
| $t \in \mathbb{R}$ | position along the line: $\mathbf{x}(t) = \mathbf{p}_k + t\,\mathbf{d}$ |
| $t_0,\ t^\star$ | bottom of the bowl on the infinite line, and clamped winner on $[0, 1]$ |

![Left: squared distance g(t) is an upward-opening parabola (a bowl); if its bottom t_0 lies outside [0, 1], the lowest spot inside [0, 1] is the closer endpoint. Right: 1D Normal vs 2D Rayleigh confidence curves.](assets/math_clamp_rayleigh.png)

**Step-by-step derivation (it's just a parabola!).** Minimizing the Euclidean distance $\|\mathbf{x}(t) - \mathbf{q}\|$ is the exact same thing as minimizing its square (without the square root, calculus is much nicer!):
$$g(t) = \|\mathbf{p}_k + t\mathbf{d} - \mathbf{q}\|^2 = \bigl(t\mathbf{d} - (\mathbf{q} - \mathbf{p}_k)\bigr) \cdot \bigl(t\mathbf{d} - (\mathbf{q} - \mathbf{p}_k)\bigr).$$
Multiply out the dot product just like $(a - b)^2 = a^2 - 2ab + b^2$:
$$g(t) = \|\mathbf{d}\|^2 t^2 - 2\bigl(\mathbf{d} \cdot (\mathbf{q} - \mathbf{p}_k)\bigr)\,t + \|\mathbf{q} - \mathbf{p}_k\|^2.$$
Look at that: as long as $\|\mathbf{d}\|^2 > 0$, $g(t)$ is just an **upward-opening parabola** $A t^2 + B t + C$—shaped like a smooth symmetric bowl! Its single bottom sits where $g'(t) = 0$:
$$g'(t) = 2\|\mathbf{d}\|^2 t - 2\,\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_k) = 0 \implies t_0 = \frac{\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_k)}{\|\mathbf{d}\|^2}.$$
At $t_0$, the derivative $g'(t_0) = 2\mathbf{d}\cdot(\mathbf{x}(t_0) - \mathbf{q}) = 0$, which says the dot product is zero—the dashed line from $\mathbf{q}$ to $\mathbf{x}(t_0)$ meets the trail at a **$90°$ right angle**!

Now imagine you are only allowed to stand on the interval $t \in [0, 1]$ (see the green band in the left panel of `math_clamp_rayleigh.png`):
- If the bottom of the bowl $t_0$ is inside $[0, 1]$, you stand right at $t^\star = t_0$.
- If $t_0 < 0$, the bowl slopes uphill across all of $[0, 1]$, so the lowest spot is $t^\star = 0$ ($\mathbf{p}_k$).
- If $t_0 > 1$, the bowl slopes downhill across all of $[0, 1]$, so the lowest spot is $t^\star = 1$ ($\mathbf{p}_{k+1}$).

In every case, $t^\star = \operatorname{clamp}(t_0, 0, 1)$! (And if $\|\mathbf{d}\|^2 < 10^{-9}$, the segment has collapsed to a single dot, so we return $t^\star = 0$.)

**Worked example.** Let $\mathbf{p}_k = (0, 0)$, $\mathbf{p}_{k+1} = (10, 0)$ (so $\mathbf{d} = (10, 0)$, $\|\mathbf{d}\|^2 = 100$), and $\mathbf{q} = (13, 4)$. Then $\mathbf{q} - \mathbf{p}_k = (13, 4)$, so $t_0 = \frac{10\cdot 13 + 0\cdot 4}{100} = 1.3 > 1$. Clamping gives $t^\star = 1$, so the nearest point on the segment is $\mathbf{p}_{k+1} = (10, 0)$ at distance $\sqrt{(13-10)^2 + 4^2} = 5$.

**In the codebase (Rust).** [`project_point_onto_polyline`](file:///home/alex/Documents/trailgraph/src/merge.rs#L245-L265) in `src/merge.rs` (and identically in `src/graph/poi_snap.rs` and `src/graph/routing.rs`) computes `fraction` with `.clamp(0.0, 1.0)`:

```rust
// src/merge.rs
let len_sq = delta_x * delta_x + delta_y * delta_y;
let seg_len = len_sq.sqrt();
let fraction = if len_sq < 1e-9 {
    0.0
} else {
    (((point[0] - start_x) * delta_x
        + (point[1] - start_y) * delta_y) / len_sq)
        .clamp(0.0, 1.0)
};
```

::: {.exercise}
**Chapter 18 Workshop — Perpendicular Projection, Clamping & Splitting! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A straight trail segment runs from $\mathbf{p}_0 = (0, 0)$ to $\mathbf{p}_1 = (10, 0)$ ($\mathbf{d} = (10, 0)$, $\|\mathbf{d}\|^2 = 100$). A café sits at $\mathbf{q} = (4, 5)$. Compute the unconstrained projection $t_0 = \frac{\mathbf{d}\cdot(\mathbf{q} - \mathbf{p}_0)}{\|\mathbf{d}\|^2}$, the snapped point $\mathbf{x}^\star$, and the dot product $(\mathbf{q} - \mathbf{x}^\star)\cdot\mathbf{d}$.
- **Level 2 — Field Practice (Intermediate):** Now test a toilet sitting past the end of that exact same segment at $\mathbf{q}_B = (13, 4)$. Compute $t_0$, the clamped parameter $t^\star$, the snapped point $\mathbf{x}^\star$, the perpendicular distance $\|\mathbf{q}_B - \mathbf{x}^\star\|_2$, and check the sign of $(\mathbf{q}_B - \mathbf{x}^\star)\cdot\mathbf{d}$!
- **Level 3 — Deep Dive (Difficult):** Two POIs project onto the exact same 100 px edge at arc lengths $s_1 = 42.0$ px and $s_2 = 43.8$ px, and a degenerate zero-length segment ($\|\mathbf{d}\|^2 < 10^{-9}$) sits at the start of the polyline. Explain (a) why `merge.rs` **coalesces** $s_1$ and $s_2$ into a single `split: true` junction (`merge_split_tolerance_px = 2.5` px), (b) why splitting preserves exact total route length, and (c) what `len_sq < 1e-9` prevents!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  1. $t_0 = \frac{10(4) + 0(5)}{100} = \mathbf{0.4} \in [0, 1]$, so $t^\star = 0.4$ and $\mathbf{x}^\star = \mathbf{(4, 0)}$.
  2. Residual $\mathbf{q} - \mathbf{x}^\star = (0, 5)$; dot product $(0)(10) + (5)(0) = \mathbf{0}$ (an exact **$90^\circ$ right angle**!).
  *Why it matters in TrailGraph:* Confirms the shortest path from a café onto a straight trail always meets the trail perpendicularly.

- **Level 2 (Field Practice):**
  1. $t_0 = \frac{10(13) + 0(4)}{100} = \mathbf{1.3} > 1$, clamped to $t^\star = \mathbf{1.0}$, so $\mathbf{x}^\star = \mathbf{(10, 0)}$.
  2. Distance: $\sqrt{(13 - 10)^2 + (4 - 0)^2} = \sqrt{9 + 16} = \mathbf{5.0}$.
  3. Residual $\mathbf{q}_B - \mathbf{x}^\star = (3, 4)$; dot product $(3)(10) + (4)(0) = \mathbf{+30 > 0}$ (pointing past the far endpoint!).
  *Why it matters in TrailGraph:* Guarantees a POI never snaps onto thin air beyond the end of a trail segment.

- **Level 3 (Deep Dive):**
  1. Since $|43.8 - 42.0| = 1.8\text{ px} \le 2.5\text{ px}$, coalescing attaches both POIs to **one shared split junction** instead of creating a microscopic $1.8$ px micro-edge between two nearly identical junctions.
  2. Each sub-edge carries an exact contiguous slice of the original polyline's vertices, so $\sum \text{haversine}(\text{piece}_i) = \text{haversine}(\text{original})$ identically!
  3. Guarding `len_sq < 1e-9` prevents `0.0 / 0.0 = NaN` on coincident vertices from poisoning every downstream distance comparison.
  *Why it matters in TrailGraph:* Keeps snapped graphs numerically spotless and length-invariant.
:::

**Going further / potential improvements.**
- *Shared projection helper*: currently the 8-line clamped projection appears in `merge.rs`, `poi_snap.rs`, and `routing.rs`; extracting one shared `project_onto_segment` helper in `src/graph/types_and_helpers.rs` would keep all three callers identical by construction.

Over a polyline the nearest segment wins, and its arc-length position $s = \sum_{j<k}\|\mathbf{p}_{j+1} - \mathbf{p}_j\| + t^\star\|\mathbf{d}\|$ is recorded. The same projection, in pixels or in metres on the tangent plane, is used by `merge.rs` (places after a scan), `poi_snap.rs` (places created later with Cypher), `routing.rs` (the user's position) and `projectOntoPolyline` on the phone.

![(1) Perpendicular projection onto a segment. (2) Origin snapping: candidate entries on the 6 nearest goal-reachable roads, Dijkstra picks one. (3) A path filter {difficulty: [beginner, intermediate]}: expert runs and the lift are pruned before Dijkstra runs.](assets/routing_snapping.png)

### 18.2 Splitting, coalescing, invariance

If the distance is within the snap threshold ($0.18\times$ the longer side, clamped to 48–260 px, `snap_threshold_px`):

- near an existing junction (within 6 px, `existing_junction_snap_px`), the place attaches to it directly;
- otherwise the edge is split at $\mathbf{x}^\star$. All pending splits of one edge are sorted by arc length $s$ and **coalesced** within 2.5 px (`merge_split_tolerance_px`): two places projecting to almost the same spot share one new junction (`split: true`) instead of creating a zero-length edge between two;
- the sub-edges are contiguous pieces of the original polyline, so their haversine lengths **sum exactly** to the original length: splitting never changes a route's length. Vertices closer than 0.05 px are dropped (`push_distinct_point`).

Places farther than the threshold stay unsnapped (`unsnapped_poi_ids`) and cannot be routed to. On the phone (`buildStandaloneGraph`) the threshold is 120 m on the ground (`POI_SNAP_MAX_M`), and a place prefers the main network over a nearer fragment when the main network is at most 15 m farther.

> **Under the Hood.** POIs added later (Create POI, Cypher `CREATE (p:POI …)`) are snapped by the server after the mutation (`poi_snap.rs`, threshold `snap_threshold_m` in the request), and `CALL trailgraph.refresh_pois()` re-reads the photo with the VLM; on a rectified map it reads the *original* photo and maps the places through the stored model (§7.4).

## 19. Shortest paths with rules

### 19.1 Dijkstra

::: {.story}
**History: Edsger Dijkstra's 20-Minute Amsterdam Coffee Break (1956).**
In 1956, Dutch computer scientist Edsger Dijkstra was sitting on a sunny café terrace in Amsterdam with his fiancée, Maria Debets, sipping coffee. Looking for a quick problem to demonstrate a new Dutch computer (the ARMAC), he invented his famous shortest-path algorithm **in twenty minutes without pencil or paper**, routing between 64 Dutch cities. One rule is sacred: every road must have a non-negative length—because a negative-weight "bonus" road would turn a mountain hike into an infinite-loop distance-farming exploit (a broken time machine where walking in circles makes your trip *shorter*).
:::

::: {.profile}
![Edsger Wybe Dijkstra (1930–2002)](assets/portraits/dijkstra.png){.portrait}

**Edsger Wybe Dijkstra (1930–2002)** — *Master of Elegance, Simplicity, and Shortest Paths.*
Winner of the 1972 Turing Award and famous for writing his research notes (*EWDs*) neatly by hand with a fountain pen, Dijkstra shaped how the entire world thinks about algorithms, structured programming, and concurrency. His 2-page 1959 paper (*A Note on Two Problems in Connexion with Graphs*) remains the exact engine powering TrailGraph's router—and its pixel-gap bridger too!
:::

The weight of an edge is its length in metres (`dist_m`). Dijkstra's algorithm keeps a priority queue of tentative distances, repeatedly settles the closest unsettled node, and relaxes its outgoing edges: $d(v) \leftarrow \min(d(v),\ d(u) + w(u, v))$. With a binary heap it runs in $O((V + E)\log V)$; on a map of a few thousand junctions that is a millisecond.

### Math Room: Why Dijkstra is correct (non-negative weights)

Dijkstra's algorithm is famously impatient: the moment it pulls a junction $u$ off the top of its min-heap, it locks in $u$'s distance forever and **never checks $u$ again**. How can it be so sure a sneaky, winding shortcut won't show up later? Let's catch the *very first mistake* red-handed!

**Variables and notation:**

| Symbol | Meaning |
| :------------------ | :---------------------------------------------- |
| $s$ | start node |
| $\delta(v)$ | true shortest-path distance from $s$ to $v$ |
| $d(v)$ | Dijkstra's current best guess for $v$ |
| $w(x, y) \ge 0$ | edge weight (length in metres) from $x$ to $y$ |

![Left: catching Dijkstra's hypothetical "first mistake" u red-handed—if u were wrong, y on the true path would have been popped first! Right: coverage ignores 1 bad label-jump whereas Hausdorff is ruined by it.](assets/math_graphs_coverage.png)

**Step-by-step proof (by contradiction).** Suppose Dijkstra *did* make a mistake. Let $u$ be the **very first** node it ever settles with a wrong distance $d(u) > \delta(u)$. (Clearly $u \ne s$, since $d(s) = 0 = \delta(s)$.)
1. Trace the *true* shortest path from $s$ to $u$. Since $s$ is already settled and $u$ is about to be settled, there must be a first node $y$ on that path that hasn't been settled yet, right after some settled node $x$.
2. Because $u$ was the *first* mistake, $x$ was settled **correctly**: $d(x) = \delta(x)$.
3. When $x$ was settled, Dijkstra looked at its neighbour $y$ and relaxed edge $(x, y)$, so $d(y) \le d(x) + w(x, y) = \delta(x) + w(x, y) = \delta(y)$.
4. Because all trail lengths are **non-negative** ($w \ge 0$), walking the rest of the way from $y$ to $u$ can only add $\ge 0$ metres, so $\delta(y) \le \delta(u)$.
5. Put it all together:
   $$d(y) \le \delta(y) \le \delta(u) < d(u).$$
Wait a second! That says $y$ was sitting in the min-heap with a **smaller** key $d(y)$ than $u$'s key $d(u)$! A min-heap *always* pops the smaller number first, so it is impossible for Dijkstra to pop $u$ before $y$. Contradiction! Therefore, a "first mistake" can never happen.

Notice step 4: if an edge had a *negative* "bonus" weight, $\delta(y)$ could be *bigger* than $\delta(u)$, and Dijkstra could lock in $u$ too early! That is why TrailGraph only ever uses non-negative lengths.

**Worked example.** Try $s \to u$ with weight $2$, and $s \to y \to u$ with weights $5$ and $-4$. Dijkstra pops $s$, sees $d(u)=2, d(y)=5$, pops $u$ with $d(u)=2$ and stops—missing the true shortest path $5 + (-4) = 1$!

**In the codebase (Rust).** [`route_with_options`](file:///home/alex/Documents/trailgraph/src/graph/routing.rs#L1047-L1082) in `src/graph/routing.rs` runs Dijkstra with a `BinaryHeap` (`DijkstraState` orders by reversed `cost_meters` so the smallest cost pops first):

```rust
// src/graph/routing.rs
if cost_meters > distances.get(&node_id)
    .copied().unwrap_or(f64::INFINITY) + 1e-6 {
    continue; // stale heap entry
}
for (next_id, edge_index, step_weight) in
    adjacency.get(&node_id).cloned().unwrap_or_default()
{
    let next_cost = cost_meters + step_weight;
    if next_cost < distances.get(&next_id)
        .copied().unwrap_or(f64::INFINITY)
    {
        distances.insert(next_id.clone(), next_cost);
        previous.insert(next_id.clone(), (node_id.clone(), edge_index));
        heap.push(DijkstraState {
            cost_meters: next_cost,
            node_id: next_id,
        });
    }
}
```

::: {.exercise}
**Pattern-Interrupt Challenge #23 — Stale Heap Tickets & Paved-Path Bonuses!**
1. In `route_with_options` (`src/graph/routing.rs`), why does the loop immediately skip entries where `cost_meters > distances[node_id] + 1e-6`? (*Hint*: Rust's standard `BinaryHeap` has no `decrease_key` method!)
2. Suppose you want TrailGraph to prefer paved paths over muddy dirt trails by $20\%$. Should you subtract $20\text{ m}$ from paved paths or multiply dirt trail weights by $1.25$? Why?
:::

::: {.solution}
**Step-by-Step Solution:**
1. When Dijkstra discovers a *shorter* path to a node `next_id` that is already waiting in the heap, Rust's `BinaryHeap` cannot edit the old ticket in place—so it simply pushes a **new, cheaper ticket** onto the heap! Later, when the obsolete, pricier ticket finally bubbles to the top, `cost_meters > distances[node_id] + 1e-6` recognizes it as stale and throws it away in $O(1)$ without re-expanding all outgoing edges.
2. **Always multiply dirt weights by $1.25$ (never subtract a fixed bonus)!** Subtracting $20\text{ m}$ from a $15\text{ m}$ paved sidewalk produces a **$-5\text{ m}$ negative weight**, which instantly shatters Dijkstra's proof and lets the router farm infinite negative distance by pacing back and forth on that sidewalk! Multiplying dirt edges by $1.25 > 0$ keeps every edge strictly positive (and even keeps A\*'s straight-line haversine heuristic admissible!).
:::

**Going further / potential improvements.**
- *A\* with haversine heuristic*: for large city-wide graphs, replacing key `cost_meters` with `cost_meters + haversine(next_id, goal_id)` is admissible and consistent (by the triangle inequality), visiting far fewer nodes while guaranteeing the exact same optimal path.

**A\*** is Dijkstra with the key $d(v) + h(v)$, where $h$ is an *admissible* heuristic ($h(v) \le \delta(v, \text{goal})$). The straight-line haversine distance to the goal is admissible for metric edge lengths, and also *consistent* ($h(u) \le w(u, v) + h(v)$ by the triangle inequality), so A\* settles each node once and returns the same route while exploring fewer nodes. The maps are small enough that the server's router stays with plain Dijkstra; the legacy extractor used A\* on the pixel grid (History).

::: {.concept}
**There are No Dumb Questions (Chapter 19)**

**Q: If A\* visits fewer nodes than Dijkstra and returns the exact same shortest route, why doesn't TrailGraph's server use A\*?**
**A:** Because a signboard map only has a few hundred to a few thousand junctions (`254` on Gyoda park, `1,872` on Funabashi town in `demo/trailgraph-20261211-1333.rl`)! Plain Dijkstra solves the entire graph in **~1 millisecond**—and doesn't even need a goal coordinate when finding the *nearest* match among 12 different `"toilet"` POIs simultaneously (multi-target Dijkstra stops the very instant the nearest toilet pops out of the heap!).

**Q: Why can't I just subtract 20 metres from paved trails to make the router prefer them?**
**A:** Because if a paved sidewalk is 15 metres long, subtracting 20 gives **$-5$ metres**—turning Dijkstra into a broken time machine! Always *multiply* undesirable edges by a factor $> 1$ (like $\times 1.25$ for dirt or $\times 2.0$ for off-network connectors) so every weight stays strictly positive.

**Q: When should I write a declarative Cypher query versus calling `CALL trailgraph.route_from_gps(...)`?**
**A:** Use **declarative Cypher** whenever your question is about *topology, counts, properties, proximity, or provenance*: *"which ski-in/ski-out lodges touch a beginner run?"*, *"how many kilometres of road came from CV vs. OSM?"*, or *"which dead ends sit within 40 m of a disconnected island via `:NEAR`?"* Switch to **`CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")`** the instant you need **metric-weighted shortest paths in metres**, **live off-network GPS snapping** (`×2` connector + 12 m slack), **grade/step-free filtering** without `shortestPath` backtracking freezes (§17.3), or **strict one-way uphill `:LIFT_TO` enforcement**. Declarative Cypher lets you ask *anything* about the graph; `route_from_gps` is the precision metric navigation engine plugged right into the same Cypher drawer!
:::

### 19.2 Rules as predicates on edges

Every rule is a predicate that removes edges *before* the search, which keeps Dijkstra's correctness argument intact—and avoids the multi-minute backtracking freeze that happens when you bolt a `WHERE none(... = 'expert')` predicate onto Cypher's `shortestPath` (§17.3):

- **Path filter** (Smart Search): `PathFilter { difficulties, path_types, step_free_only }` (`src/graph/path_filter.rs`, parsed from `{"difficulty": [...], "path_type": [...], "step_free": bool}`; mirrored by `edgeMatchesPathFilter` in `web/js/path-filter.js`). Values of one field are alternatives, fields combine with AND; connectors (`SNAPPED_TO`, POI snaps, the GPS connector) always stay.
- **Step-free**: only `step_free: true` edges.
- **Lifts are one-way**: `LIFT_TO` is directed uphill (`osm-j1 -> osm-j2` on Niseko's `Ace family pair`, 839.2 m; reverse returns 0 edges); everything else is traversed both ways.
- **Never `:NEAR`**: `is_traversable_relationship` (`src/graph/proximity.rs`) strips all 3,047 `:NEAR` edges from `demo/trailgraph-20261211-1333.rl` before the adjacency list is even populated.
- `max_difficulty` (older API parameter, still accepted): runs harder than the given level are removed.

### 19.3 Starting from where you are

Your GPS position is almost never on a path. `route_with_options` (`src/graph/routing.rs`) projects it perpendicularly onto the polylines that can actually reach the goal, keeps the **6 nearest** (`ORIGIN_ENTRY_CANDIDATE_LIMIT`), and among those only roads at most **12 m** farther than the nearest (`ORIGIN_ENTRY_SLACK_METERS`), so a route starts on the road beside you, or an equally close one at a corner, never on a farther road reached by a long diagonal. The walk from you to each entry is a temporary `GPS_CONNECTOR` edge weighted **×2** (`OFF_NETWORK_WEIGHT_FACTOR`), so the route prefers joining the network early over cutting across blocks. Dijkstra then picks the best entry by itself. On the Gyoda photo, routes joining more than 25 m beyond the nearest road fell from 88 % to 6 % with the slack rule. The reply carries `total_m`, `snap_m` (the connector) and `nearest_road_m`. The phone's router (`routeStandaloneFromPosition`) applies the same 12 m slack and ×2 weight.

Here is how the exact procedure looks in the Cypher drawer (matching the live screenshot in `demo/demo-cypher.jpg` on Funabashi):

```sql
CALL trailgraph.route_from_gps($user_lat, $user_lon, "長津川ふれあい広場")
```

`execute_map_cypher` (`src/graph/types_and_helpers.rs`) detects the call via `is_route_from_gps_procedure_call`, binds `$user_lat` and `$user_lon` from the browser's live GPS puck (plus optional `step_free`, `max_difficulty`, or `path_filter` parameters), runs `route_with_options` purely in memory so **`trailgraph.rl` stays strictly read-only**, and returns a single Cypher-shaped row (`from_poi`, `to_poi`, `snap_dist_m`, `total_dist`, `hops`, `route_coords`) ready for the results table and the map route layer. On Funabashi town (`map-1796963138-2`), routing from `マツモトキヨシ` to `夏見日枝神社` via `route_from_gps` finds the **10-hop, 432.3 m** metric optimum—beating RelateDB's **9-hop, 947.8 m** `shortestPath` by **515.5 m**!

> **Under the Hood.** The weighted route is available three ways: `GET /api/route?scenario=…&lat=…&lon=…&to=…`, the Cypher procedure `CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")` (which keeps `trailgraph.rl` strictly read-only), and on the phone `routeStandaloneFromPosition`. `to` resolves by node id, exact `name` / `name_en`, or substring. `web/js/route-sync.js` re-runs the route as the user moves (debounced), so the line always starts at the puck. Note that `trailgraph.route_from_gps` is registered inside TrailGraph's Rust server, so it runs in the Cypher drawer and `POST /api/maps/{id}/cypher` (not in the standalone `relate` CLI).

### 19.4 Going anywhere: dropped pins and Stop Route

Not every destination is a saved place. A **long-press** on an empty spot of the map (a right-click with a mouse) drops a **temporary destination pin**, "Dropped Pin", and routes to it at once. Routing to it is the origin problem of §19.3 run at the other end. The pin is projected perpendicularly (§18.1) onto the roads that the origin's own nearby roads can reach, the same rules choose its exits (the nearest one plus any within 12 m of it, at most 6), and the leg from each exit point to the pin is a temporary `DESTINATION_CONNECTOR` edge weighted ×2. With $\mathbf{u}$ the user, $\mathbf{e}_o$ the road entry, $\mathbf{e}_d$ the road exit and $\mathbf{q}$ the pin, Dijkstra minimises

$$
C = 2\,\|\mathbf{u} - \mathbf{e}_o\| + L_{\text{network}}(\mathbf{e}_o \to \mathbf{e}_d) + 2\,\|\mathbf{e}_d - \mathbf{q}\|,
$$

while the distance shown is the unweighted walk, $\|\mathbf{u} - \mathbf{e}_o\| + L + \|\mathbf{e}_d - \mathbf{q}\|$. The weight only decides where to join and leave the paths. Restricting the exits to roads reachable from the origin mirrors §19.3: a pin beside a stray fragment leaves from the nearest road you can actually walk to, and the reply's `nearest_road_m` still says how close the stray road was.

One case needs care. When you and the pin are on the same road, the plain construction would walk to the road's end and back. The pieces of the road leading up to each exit point are therefore themselves offered to the origin as entries, so a pin 90 m along your own road is 90 m away (tested in `routing.rs`).

Nothing about the pin is stored. On the server it is the virtual node `temp-dest`, living for one `GET /api/route?…&to_lat=…&to_lon=…` request: no `:POI` node, no `:SNAPPED_TO` edge, nothing in the export (`tests/api_integration.rs` compares the map detail, the export and the POI count before and after). On the phone, `routeStandaloneToPoint` builds the same graph pieces in a copy of the graph, and the pin is never added to the map's nodes, so it never becomes a POI dot or a Smart Search keyword.

In the **Map** view (§9) a tap lands on a pixel of the original photo, not on the ground. The pin takes the GPS position of that pixel through the scan's own model, inverted exactly (`pixelToModelledGps`). A pixel off the photo, or one where the model has no ground (beyond the base homography's horizon, or where the Newton inversion fails), is refused with a short notice. The affine fallback that lets the view draw past the horizon is deliberately not used for a pin.

The lifecycle is deliberately simple: **there is one route target at a time**. A new pin replaces the old one. Choosing a saved place, a Smart Search hit, a Cypher row or a path's *Route* replaces the pin. **Stop Route**, the red button on the route card shown whenever a route is drawn, ends whatever route is on screen: the destination is forgotten, the queued refresh is cancelled, and a reply already in flight is dropped when it arrives (each request carries an id that must still be the latest). The pin goes with it. Opening another map does the same (`MAP_CHANGING_EVENT`). To keep a spot, *Save POI* on the route card hands the pin to the Create POI card; only *Create* writes it to RelateDB, and the route then continues to the new, permanent place.

> **Under the Hood.** The target and its lifecycle are a small pure module (`web/js/route-target.js`, `createRouteSession`), unit-tested with fake timers; `route-sync.js` draws it. The finger's long-press is detected from pointer events (`web/js/long-press.js`: one finger held 550 ms within 10 px), because browsers disagree on whether a held touch is a `contextmenu`. A long-press within a POI's 22 px hit circle or 6 px of a drawn path line drops nothing. The 22 px radius that selects a path by *tap* would leave almost no free spot on a dense town map at overview zoom, and a pin dropped just beside a path snaps onto it anyway.

::: {.exercise}
**Chapter 19 Workshop — Dijkstra, $\times 2$ Connectors & Negative-Weight Traps! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** In `route_with_options` (`src/graph/routing.rs`), why does the loop skip any popped heap ticket where `cost_meters > distances[node_id] + 1e-6`?
- **Level 2 — Field Practice (Intermediate):** You are standing $10\text{ m}$ from Road A and $20\text{ m}$ from Road B (both within the $12\text{ m}$ slack). Walking via Road A takes $10\text{ m}$ off-network + $140\text{ m}$ on-road; walking via Road B takes $20\text{ m}$ off-network + $125\text{ m}$ on-road. Compute both the **true walking distance** and TrailGraph's **$\times 2$ weighted cost** ($2\times\text{snap} + L_{\text{network}}$). Which road wins, and what distance is displayed on screen?
- **Level 3 — Deep Dive (Difficult):** Trace Dijkstra step by step on a 3-node graph: $s \to u$ (weight $2$), $s \to y$ (weight $5$), and a forbidden negative "bonus" edge $y \to u$ (weight $-4$). Show the exact heap contents at each pop, proving how Dijkstra locks in the *wrong* distance for $u$—and explain how multiplying dirt paths by $1.25$ achieves a $20\%$ paved preference safely!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  Rust's `BinaryHeap` has no `decrease_key` method, so whenever Dijkstra discovers a shorter route to `next_id`, it pushes a *fresh, cheaper ticket* onto the heap. When the obsolete older ticket later pops off, `cost_meters > distances[node_id] + 1e-6` catches and discards it in $O(1)$ without re-relaxing any edges!
  *Why it matters in TrailGraph:* Standard lazy-deletion pattern keeps Rust Dijkstra fast, safe, and simple.

- **Level 2 (Field Practice):**
  - **Road A**: true walk $= 10 + 140 = \mathbf{150\text{ m}}$; weighted cost $= 2(10) + 140 = \mathbf{160}$.
  - **Road B**: true walk $= 20 + 125 = \mathbf{145\text{ m}}$; weighted cost $= 2(20) + 125 = \mathbf{165}$.
  - **Winner**: **Road A** ($160 < 165$), because cutting $20\text{ m}$ off-trail through brush or snow just to save $5\text{ m}$ is a bad trade! And the UI still displays the honest unweighted distance: **`150 m`**.
  *Why it matters in TrailGraph:* Guides hikers onto the path beside them instead of diagonally across fenced blocks.

- **Level 3 (Deep Dive):**
  1. Start: heap = `[(0, s)]`. Pop `s`: relax `u -> 2`, `y -> 5`. Heap = `[(2, u), (5, y)]`.
  2. Next pop: `(2, u)`! Dijkstra settles $u$ at $d(u) = 2$ (and if $u$ is the goal, **exits immediately**!).
  3. It completely misses $s \to y \to u$ with true cost $5 + (-4) = \mathbf{1}$!
  4. By contrast, multiplying dirt weights by $1.25$ keeps every weight strictly positive ($w > 0$), preserving Dijkstra's contradiction proof (and A\*'s admissibility!).
  *Why it matters in TrailGraph:* Guarantees every route is provably optimal under any path filter.
:::

## 20. Smart Search and the results table

### 20.1 Keywords from the map's own places

The Cypher drawer opens with a search bar and keyword chips. The chips are **the places of the map on screen**: the categories of its *snapped* POIs with counts, most places first, then their names. On `demo/trailgraph-20261211-1333.rl`, Gyoda park (`map-1796959911-2`) offers `landmark 28, park 9, bus stop 5, school 5, information 4, parking 3, toilet 2, shop 2, …`; Niseko ski (`map-1796960290-2`) offers `station 60, parking 44, landmark 41, toilet 20, restaurant 4, first aid 3, …`. Each map keeps its own set, and nothing of one map is ever shown on another.

The set comes from RelateDB (`POI_KEYWORDS_CYPHER` in `web/js/poi-keywords.js`):

```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en,
       p.category AS category, p.lat AS lat, p.lon AS lon
ORDER BY name
```

or, on standalone and offline maps, from the graph drawn on the device (POI nodes marked `snapped` or joined by a `SNAPPED_TO` edge). Categories that say nothing about a place (`pin`, `you_are_here`) give no chip; such places are found by name.

A chip or a typed query becomes search terms that must all hold. A term matches a place whose category it names, synonyms included (`food` → `restaurant`, `train` → `station`, `wc` → `toilet`, `公園` → `park`), or whose name or English name contains it, Japanese included. The whole query is one term when something matches it, otherwise each word is a term. The same criteria run on the device (`findMatchingPois`) and in RelateDB (`buildPoiSearchCypher`, with quotes escaped), so the results table and the route always agree. Here is the exact Cypher `buildPoiSearchCypher` generates when a user searches `公園` on Gyoda park (`map-1796959911-2`):

```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
WHERE (toLower(coalesce(p.category, '')) IN ['park']
       OR toLower(p.name) CONTAINS '公園'
       OR toLower(coalesce(p.name_en, '')) CONTAINS '公園')
RETURN DISTINCT p.id AS poi_id, p.name AS name,
       p.category AS category, p.lat AS lat, p.lon AS lon
ORDER BY name
```

On `demo/trailgraph-20261211-1333.rl`, RelateDB executes that query in **2.24 ms** and returns all **14** matching places (`バク広場`, `催物広場`, `日本庭園`, `東メイン広場`, `芝生広場`, `行田3丁目公園`, `行田公園(1)`, `行田公園(2)`, `行田子供の広場`, `西メイン広場`, `送生広場`, plus three `県立行田公園　案内図` signboards).

#### War story: the missing Japanese POIs

Look closely at the `coalesce(p.name_en, '')` wrapper in the query above—it looks like minor boilerplate until you see what happens in `demo/trailgraph-20261211-1333.rl` without it! Across the three maps in our demo bundle, **325 of 424 POIs (76.7%) have `name_en: null`** (37 of 61 on Gyoda park, 127 of 182 on Niseko, and **161 of 181**—nearly 90%—on Funabashi town, where neighbourhood shrines like `夏見日枝神社`, bus stops like `行田団地`, and plazas like `西メイン広場` carry only Japanese names!).

Early Smart Search prototypes concatenated or negated fields without `coalesce(...)`—for example `WHERE toLower(p.name + ' ' + p.name_en) CONTAINS '行田'` or `WHERE toLower(p.name_en) <> 'wc'`. In JavaScript, you might half-expect missing text to turn into `""`. In Cypher, `NULL` is **contagious**: `'行田天満宮' + ' ' + NULL` collapses to **`NULL`**, `NULL CONTAINS '行田'` evaluates to **`NULL`**, and `WHERE NULL` **silently drops the row with zero errors or warnings!** On Gyoda park, searching `行田` with unguarded concatenation silently dropped **14 of 20** Japanese POIs (`行田天満宮`, `行田団地`, `行田3丁目公園`, …), returning only the 6 bilingual ones! Wrapping every optional property in `coalesce(..., '')` inside `buildPoiSearchCypher` (`web/js/poi-keywords.js`) ended the ghost disappearances forever.

### Math Room: Three-Valued Kleene Logic (`NULL` Propagation) & Set Semantics in Cypher

Why does `NULL <> 'wc'` fail to match a Japanese shrine whose English name is `NULL`? Because Cypher (like SQL before it, going back to E. F. Codd and logician Stephen Cole Kleene's 1938 **strong three-valued logic** $K_3$) adds a third truth value: **`NULL` ("UNKNOWN")**.

::: {.concept}
**Mental Model: The "Mystery Envelope" (`NULL`).**
Think of `NULL` not as *blank paper*, but as a **sealed mystery envelope** whose contents nobody opened!

- Ask *"is what's inside the envelope equal to `'wc'`?"* → **"I don't know!" (`NULL`)**
- Ask *"is what's inside the envelope NOT equal to `'wc'`?"* → **Still "I don't know!" (`NULL`)**
- Ask *"is `NOT (I don't know)` true?"* → **Still "I don't know!" (`NULL`)**
- Only **short-circuit absorption** can overpower an unknown envelope: `TRUE OR NULL` is guaranteed **`TRUE`** (no matter what's inside the envelope!), and `FALSE AND NULL` is guaranteed **`FALSE`**!
:::

**Kleene's Three-Valued Truth Tables (`T` = `TRUE`, `F` = `FALSE`, `U` = `NULL` / UNKNOWN):**

| `A` | `B` | `A AND B` | `A OR B` | `NOT A` |
| :--: | :--: | :-------: | :------: | :-----: |
| `T` | `T` | `T` | `T` | `F` |
| `T` | `F` | `F` | `T` | `F` |
| `T` | `U` | **`U`** | **`T`** *(rescued!)* | `F` |
| `F` | `F` | `F` | `F` | `T` |
| `F` | `U` | **`F`** | **`U`** *(dropped in `WHERE`!)* | `T` |
| `U` | `U` | **`U`** | **`U`** | **`U`** *(still unknown!)* |

And Cypher's `WHERE` filter follows one strict rule: **keep a row if and only if the predicate evaluates to `TRUE`**—both `FALSE` **and** `NULL` are discarded! Meanwhile, string and comparison operators propagate `NULL`:
$$\text{str} + \texttt{NULL} = \texttt{NULL}, \qquad \texttt{NULL}\ \texttt{CONTAINS}\ s = \texttt{NULL}, \qquad \texttt{NULL} \ne s = \texttt{NULL}, \qquad \texttt{toLower}(\texttt{NULL}) = \texttt{NULL}.$$

**Measured proof on Gyoda park (`map-1796959911-2`, 61 snapped POIs: 24 with `name_en`, 37 with `name_en IS NULL`):**

| Cypher `WHERE` Predicate (Gyoda park, 61 POIs) | Without `coalesce(p.name_en, '')` | With `coalesce(p.name_en, '')` | Japanese POIs Silently Lost! |
| :------------------------------------------------------- | --------------------------------: | -----------------------------: | ---------------------------: |
| `toLower(p.name + ' ' + p.name_en) CONTAINS '行田'` | **6** rows | **20** rows | **14 lost (70%!)** |
| `toLower(p.name_en) <> 'wc'` | **23** rows | **60** rows | **37 lost (62%!)** |
| `NOT (toLower(p.name_en) CONTAINS 'toilet')` | **24** rows | **61** rows | **37 lost (61%!)** |

Notice how `coalesce(x, '')` acts as a mathematical **projection** mapping the 3-valued domain $\{\text{String} \cup \{\texttt{NULL}\}\}$ cleanly back onto the 2-valued Boolean domain $\{T, F\}$ before `toLower`, `CONTAINS`, `<>`, or `NOT` ever sees it!

**Set Semantics vs. Bag Semantics: Why `RETURN DISTINCT` Is Non-Negotiable.**
A Cypher `MATCH` clause operates under **bag (multiset) semantics**, *not* set semantics: it emits **one output row per matching subgraph homomorphism**! Consider:
```sql
MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()
```
If a POI sits at a four-way corner and ever acquires $m$ `:SNAPPED_TO` links (or if a diagnostic query matches `(p:POI)-[:SNAPPED_TO]->(:Junction)-[r:PATH_TO]->()` where a junction has degree $d$), Cypher emits that single POI **$m$ times** (or $d$ times)—inflating chip counts (`restaurant 6` instead of `restaurant 3`!) and flooding the results table with duplicate rows. Adding `RETURN DISTINCT p.id AS poi_id, …` applies a hash-set deduplication operator before `ORDER BY name`, restoring clean **set semantics** regardless of node degree.

![Inside TrailGraph's Dual Query Engine, calibrated to `demo/trailgraph-20261211-1333.rl`. Top lane: `buildPoiSearchCypher` on Gyoda park (`2.24 ms`)—ASCII pattern + `$map_id` parameter binding, `MorselPipeline Expand`, Kleene 3-valued `coalesce` gate rescuing 37 Japanese-only POIs, and `RETURN DISTINCT`. Bottom lane: `CALL trailgraph.route_from_gps` on Funabashi town—procedure intercept (strictly read-only on `trailgraph.rl`), edge-predicate pruning, Rust `BinaryHeap` Dijkstra with $\times 2$ GPS connectors, saving `515.5 m` over hop-count `shortestPath`.](assets/cypher_execution_pipeline.png)

**In the codebase (JavaScript).** [`buildPoiSearchCypher`](file:///home/alex/Documents/trailgraph/web/js/poi-keywords.js#L207-L224) in `web/js/poi-keywords.js` wraps both `p.category` and `p.name_en` in `coalesce(..., '')`, escapes single quotes (`O'Neill` → `'o\'neill'`), and ends with `RETURN DISTINCT`:

```javascript
// web/js/poi-keywords.js — Kleene-safe, quote-escaped Cypher builder
export function buildPoiSearchCypher(criteria) {
  const termConditions = (Array.isArray(criteria) ? criteria : []).map((term) => {
    const alternatives = [];
    if (term.categories.length) {
      alternatives.push(
        "toLower(coalesce(p.category, '')) IN [" +
          term.categories.map(cypherString).join(", ") + "]"
      );
    }
    if (term.text) {
      alternatives.push("toLower(p.name) CONTAINS " + cypherString(term.text));
      alternatives.push(
        "toLower(coalesce(p.name_en, '')) CONTAINS " + cypherString(term.text)
      );
    }
    return "(" + alternatives.join(" OR ") + ")";
  });
  return (
    "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()" +
    (termConditions.length ? " WHERE " + termConditions.join(" AND ") : "") +
    " RETURN DISTINCT p.id AS poi_id, p.name AS name, p.category AS category, " +
    "p.lat AS lat, p.lon AS lon ORDER BY name"
  );
}
```

::: {.exercise}
**Pattern-Interrupt Challenge #24 — Be Kleene's Truth Evaluator!**
Evaluate these four Cypher predicates on Gyoda park's `行田天満宮` (`{name: '行田天満宮', name_en: NULL, category: 'landmark'}`), stating whether each produces `TRUE`, `FALSE`, or `NULL`—and whether `WHERE` keeps or drops the shrine:
1. `toLower(p.name) CONTAINS '行田' OR toLower(p.name_en) CONTAINS '行田'`
2. `toLower(p.name) CONTAINS 'shrine' OR toLower(p.name_en) CONTAINS 'shrine'`
3. `NOT (toLower(p.name_en) CONTAINS 'toilet')`
4. `NOT (toLower(coalesce(p.name_en, '')) CONTAINS 'toilet')`
:::

::: {.solution}
**Step-by-Step Solution:**
1. `TRUE OR NULL` = **`TRUE`** → **KEPT!** (Short-circuit `TRUE` rescues the `OR`!)
2. `FALSE OR NULL` = **`NULL`** → **DROPPED!** (Correct here since neither matches, *but* notice it evaluated to `NULL`, not `FALSE`—so wrapping it in `NOT (...)` would fail!)
3. `NOT (NULL)` = **`NULL`** → **DROPPED!** (Bug: a shrine that is obviously *not* a toilet vanished!)
4. `coalesce(NULL, '')` = `''` → `'' CONTAINS 'toilet'` = `FALSE` → `NOT (FALSE)` = **`TRUE`** → **KEPT!**
*Why it matters in TrailGraph:* Never trust bare `NULL` inside `WHERE`—always project optional properties with `coalesce(prop, '')`!
:::

The matches fill the results table, and the app routes to the nearest one from your position: *"14 places match “公園” · route to the nearest: …"*. A word that matches nothing says what the map has instead. A typed **grade or path type of this map's own paths** (`beginner` on Niseko, `walkway` on Gyoda park) still works as a path filter (§19.2): only matching paths are drawn and routed until *Clear*. Those grade words are checked against the map's own edges (`RECURRING_KEYWORDS_CYPHER`) but are not shown as chips: "easy", "trail" and "step-free" made no sense as suggestions on a city map.

> **Under the Hood.** `web/js/poi-keywords.js` is pure (keyword building, search criteria, Cypher, nearest place) and unit-tested; `web/js/smart-search.js` wires it to the drawer. Keyword sets live per map in `keywordSetsByMap`, keyed by map id or `standalone:<serial>`; a map opened again shows its stored set at once while it is refreshed, and a reply for a map that is no longer on screen only fills that map's own set. Opening another map clears the chips, the filter and the results table *before* the new map is drawn (`MAP_CHANGING_EVENT`), because a stale row could otherwise select a place of the previous map.

### 20.2 Rows that point at the map

Every results row that names something on the map can be touched (`resolveCypherRowTarget` in `web/js/cypher-row-targets.js`): a row naming an edge selects that path as a tap on it would (amber core, cyan glow, the edge information pill), a POI row selects the place, a junction row marks the node, and a row with only coordinates or a polyline marks that point or line. Smart Search selects the row of the place it routes to.

### 20.3 What is drawn on top of what

Vector layers sit in their own panes inside the rotating pane, bottom to top: the trail network (z 400) < the selected path (410) < the route to the destination (420) < POI dots and their tap targets (430) < Cypher result points (450) < markers (600: A / B badges, the dropped pin, the puck). A route to a dropped pin ends in a dashed fuchsia leg from the path to the pin, and the pin itself (a dashed, slowly turning fuchsia ring around a B) stands in for the orange B badge. The route therefore always lies *on* the paths it follows, even after they are redrawn, and never hides a place.

::: {.exercise}
**Chapter 20 Workshop — Smart Search, Kleene `NULL` Traps & Set Semantics! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Funabashi town (`map-1796963138-2` in `demo/trailgraph-20261211-1333.rl`) has `181` snapped POIs, of which `161` have `name_en: null` and `20` have an English `name_en` (none of which equals `'dummy'`). How many rows does `MATCH (p:POI {map_id: 'map-1796963138-2'}) WHERE p.name_en <> 'dummy' RETURN count(p)` return—and how many does it return when fixed with `coalesce(p.name_en, '') <> 'dummy'`?
- **Level 2 — Field Practice (Intermediate):** Suppose a contributor runs the following Cypher query on Niseko (`map-1796960290-2`) to list every ski-in/ski-out lodge or hot spring directly touching a ski run:
  ```sql
  MATCH (stay:POI {map_id: 'map-1796960290-2'})-[:SNAPPED_TO]->(:Junction)-[:SKI_RUN]->()
  WHERE stay.category IN ['landmark', 'bath']
  RETURN stay.name AS ski_in_ski_out
  ```
  If `いこいの湯宿　いろは` is snapped to a junction with `3` outgoing `:SKI_RUN` edges, how many times will it appear in the output? What single keyword fixes the query, and why might the inn *still* appear twice with slightly different spelling?
- **Level 3 — Deep Dive (Difficult):** Explain what happens in `buildPoiSearchCypher` (`web/js/poi-keywords.js`) when a user types a **two-word query** like `"park 案内図"` (neither matching a single POI name verbatim) versus a single-word query containing an apostrophe like `"Mo'orea"` (a real lodge on Niseko, `map-1796960290-2-osm-node-2039460434`). Write the exact Cypher `WHERE` clause generated for `"Mo'orea"` and explain how `cypherString` prevents Cypher syntax errors and injection!
:::

::: {.solution}
**Complete Step-by-Step Solutions (Verified on `demo/trailgraph-20261211-1333.rl`):**

- **Level 1 (Warm-Up):**
  - Without `coalesce`: `NULL <> 'dummy'` evaluates to `NULL` (dropped!) for all `161` Japanese-only POIs, so the query returns only **`20`** rows—losing **89%** of Funabashi's POIs!
  - With `coalesce(p.name_en, '') <> 'dummy'`: `'' <> 'dummy'` is `TRUE`, returning all **`181`** POIs!
  *Why it matters in TrailGraph:* Most Japanese signboard POIs have `name_en: null`; forgetting `coalesce` silently hides them.

- **Level 2 (Field Practice):**
  1. Under Cypher's **bag semantics**, matching `3` outgoing `:SKI_RUN` edges emits `3` separate match bindings, so `いこいの湯宿　いろは` appears **`3` times**!
  2. Adding **`DISTINCT`** (`RETURN DISTINCT stay.name AS ski_in_ski_out`) collapses duplicate bindings back to set semantics.
  3. Even with `DISTINCT`, the inn still appears **twice** on Niseko (`いこいの湯宿　いろは` with a full-width space as `category: 'bath'`, and `いこいの湯宿いろは` without a space as `category: 'landmark'`) because OpenStreetMap models the bath and the lodging as two separate nodes with slightly different Unicode strings!
  *Why it matters in TrailGraph:* `RETURN DISTINCT` fixes graph-multiplicity duplicates, while Unicode normalization (`NFKC`) in `poi-keywords.js` bridges full-width/half-width spacing on the client.

- **Level 3 (Deep Dive):**
  1. For `"park 案内図"`, `buildPoiSearchCriteria` first checks if any single POI matches the whole string `"park 案内図"`; when none does, it splits on spaces into **two terms** joined with `AND` in the `WHERE` clause (so a POI must satisfy *both* the `park` term—matching `category: 'park'` or text `'park'`—*and* the `案内図` term!).
  2. For `"Mo'orea"`, `cypherString` escapes backslashes (`\ → \\`) and single quotes (`' → \'`), generating:
     ```sql
     WHERE (toLower(p.name) CONTAINS 'mo\'orea'
            OR toLower(coalesce(p.name_en, '')) CONTAINS 'mo\'orea')
     ```
     Because the single quote is escaped before wrapping in `'...'`, an apostrophe in `"Mo'orea"` or `"O'Neill's Pub"` never terminates the Cypher string literal early—blocking both accidental syntax crashes and crafted injection strings!
  *Why it matters in TrailGraph:* Real-world place names are full of apostrophes, full-width Japanese spaces, and missing translations; defensive Cypher generation keeps Smart Search rock-solid on every map.
:::

::: {.concept}
**Try It Live in Julia — `notebooks/03_graphs_cypher_and_routing.jl` (Part IV & VI Lab):**
Experiment directly against a safe `/tmp/` copy of `demo/trailgraph-20261211-1333.rl` (never locking or modifying the original `.rl` file): execute live Cypher queries via `relate` (or a local TrailGraph HTTP server), watch `[*1..d]` explode vs. `shortestPath` and weighted Dijkstra (reproducing the **515.5 m** Funabashi counterexample live!), benchmark `UNWIND` ($O(R\cdot E)$) vs. chunked `WHERE r.id IN $ids` ($O(E + R)$), drag perpendicular POI snaps with $\times 2$ connectors, toggle `coalesce(p.name_en, '')` live on Kleene 3-valued `NULL` queries, and test Chapter 26's OSM coverage vs. Hausdorff distance, `SegmentIndex` grid probes, and Bayes' rule $P(\text{gone} \mid \text{missed})$!
:::

\newpage

# Part V. GNSS: knowing where you are

## Zero-Prerequisites Toolkit: Satellites, Light-Speed Clocks & Trilateration

Before we decode accuracy circles, let's see how a tiny chip inside your phone knows where you stand on planet Earth without any cell tower or Wi-Fi!

::: {.concept}
**Core Concept: GNSS Trilateration & Dilution of Precision (HDOP).**
Roughly 20,200 km above your head, dozens of satellites (GPS, Galileo, GLONASS, BeiDou, QZSS) constantly broadcast one tiny radio message: *"I am satellite #14, I am at position $(X, Y, Z)$, and the exact atomic-clock time right now is $t$."*
- Your phone checks how long the radio wave took to arrive and multiplies by the **speed of light** ($c \approx 300\,000\text{ km/s}$, or **$30\text{ cm}$ per nanosecond**!) to get its distance $r$ to each satellite.
- One satellite puts you on a giant sphere; intersecting **4 satellites** nails down your 3D position $(x, y, z)$ *plus* your phone's cheap wristwatch clock error!
- **Why mountains and city canyons hurt**: every range measurement has a few metres of radio noise. When satellites are spread all around the sky, their noisy bands cross near $90^\circ$ into a tight bullseye (**low HDOP**). When a cliff blocks half the sky, the remaining satellites bunch together and their bands cross at shallow angles, smearing your fix into a wide oval (**high HDOP**)!
:::

![GNSS trilateration & satellite geometry: (Left) Under open sky, satellites spread around the horizon intersect at sharp angles for a tight green bullseye. (Right) Beside a mountain cliff or tall buildings, satellites bunch on one side and their noisy range bands smear sideways into a wide uncertainty oval.](assets/concept_gnss_trilateration.png)

## 21. Accuracy circles, satellites and the arrow

### 21.1 What "±6 m" means (it depends who says it)

::: {.story}
**History: Lord Rayleigh's Random Walks & The 2D Bullseye Trap (1880).**
In the late 19th century, British physicist Lord Rayleigh studied what happens when you add up many random, overlapping sound waves—or take random steps east and north on a flat field. He discovered that the resulting distance from the centre follows a skewed curve (now called the **Rayleigh distribution**) where a "1-sigma" circle holds far fewer darts than a 1D bell curve. Two centuries later, that exact 1880 math explains why Android's "$\pm 6\text{ m}$" circle and a web browser's "$\pm 6\text{ m}$" circle actually mean two different things!
:::

::: {.profile}
![Lord Rayleigh / John William Strutt (1842–1919)](assets/portraits/rayleigh.png){.portrait}

**Lord Rayleigh — John William Strutt (1842–1919)** — *Why the Sky Is Blue and Why GPS Circles Are Sneaky.*
Winner of the 1904 Nobel Prize in Physics (for discovering argon) and author of *The Theory of Sound*, Rayleigh explained why the daytime sky is blue (*Rayleigh scattering*) and derived the radial distribution of 2D random vectors. Every time your phone draws a blue GPS uncertainty ring around your location puck, it is plotting a slice of Lord Rayleigh's 1880 probability curve.
:::

::: {.concept}
**Core Concept: Why 2D GPS Circles Hold 39%, Not 68%.**
In 1D (a number line), $68\%$ of random errors land within $\pm 1\sigma$. In 2D (throwing darts at a bullseye), you can miss *either* east–west *or* north–south, so only **$39.35\%$** of darts land inside a $1\sigma$ circle! To catch $68\%$ of darts (Android's `getAccuracy()`), the circle must grow to $1.51\sigma$; to catch $95\%$ (the W3C web standard), it grows to $2.45\sigma$.
:::

A phone reports each fix with an **accuracy** in metres. The number is the radius of a circle around the reported position that should contain the true position with some probability. Which probability is the trap:

- The **W3C Geolocation API** says `accuracy` "should correspond to a 95 % confidence level" (W3C Geolocation; MDN, `GeolocationCoordinates.accuracy`).
- **Android** documents `Location.getAccuracy()` as the radius of **68 %** confidence. An Android WebView, and therefore TrailGraph in the app, passes Android's number through.

So the same "±6 m" is a 68 % circle on Android and, by the spec, a 95 % circle elsewhere. `web/js/gps-signal.js` treats the value as Android's 68 % radius (`GPS_SIGNAL_THRESHOLDS`: *Strong* ≤ 10 m, *Moderate* ≤ 30 m, *Weak* beyond; a fix older than 15 s is *stale*).

### Math Room: From $\sigma$ to circles — the Rayleigh distribution

Every statistics class teaches the "68–95–99.7 rule": $68\,\%$ of a 1D bell curve lands within $\pm 1\sigma$. So why does a "$1\sigma$ circle" around your GPS dot hold only **$39.35\,\%$** of fixes—and why is Android's $68\,\%$ accuracy radius $1.5096\,\sigma$ while W3C's $95\,\%$ radius is $2.4477\,\sigma$? Because throwing darts at a 2D board is *not* the same as throwing them on a 1D line!

**Variables and notation:**

| Symbol | Meaning |
| :------------------- | :--------------------------------------------- |
| $e,\ n \sim \mathcal{N}(0, \sigma^2)$ | independent east and north horizontal position errors (m) |
| $\sigma$ | per-axis standard deviation (m) |
| $r = \sqrt{e^2 + n^2}$ | radial distance from the true position (m) |
| $\rho_p$ | circle radius containing probability $p \in (0, 1)$ |

**Step-by-step derivation (polar coordinates + $u$-substitution!).** Model your GPS error as two independent 1D bell curves: $e$ (east–west) and $n$ (north–south), each with standard deviation $\sigma$. Multiplying their two bell-curve densities gives the 2D dartboard density:
$$f(e, n) = \frac{1}{\sqrt{2\pi}\sigma} e^{-e^2/(2\sigma^2)} \cdot \frac{1}{\sqrt{2\pi}\sigma} e^{-n^2/(2\sigma^2)} = \frac{1}{2\pi\sigma^2} e^{-(e^2 + n^2)/(2\sigma^2)}.$$
To find the chance of landing inside a circle of radius $\rho$, switch from $(e, n)$ to polar coordinates $(r, \theta)$ where $e^2 + n^2 = r^2$ and the tiny area patch $de\,dn$ becomes $r\,dr\,d\theta$ (remember that extra factor of $r$—outer rings have more area than the bullseye!):
$$P(r \le \rho) = \int_0^{2\pi} \int_0^{\rho} \frac{1}{2\pi\sigma^2} e^{-r^2/(2\sigma^2)} r\,dr\,d\theta = \int_0^{\rho} \frac{r}{\sigma^2} e^{-r^2/(2\sigma^2)}\,dr.$$
That extra $r$ from polar coordinates is a gift—it makes **$u$-substitution** effortless! Set $u = \frac{r^2}{2\sigma^2}$, so $du = \frac{r}{\sigma^2}\,dr$:
$$P(r \le \rho) = \int_0^{\rho^2/(2\sigma^2)} e^{-u}\,du = 1 - e^{-\rho^2/(2\sigma^2)}.$$
This is the **Rayleigh distribution** (plotted against the 1D Normal curve in the right panel of `math_clamp_rayleigh.png` above!). Now solve $1 - e^{-\rho_p^2/(2\sigma^2)} = p$ for $\rho_p$ using natural logs:
$$e^{-\rho_p^2/(2\sigma^2)} = 1 - p \implies \rho_p = \sigma\sqrt{-2\ln(1 - p)}.$$

Plugging in standard confidence levels gives the conversion table:

| Circle | Probability $p$ | Formula $\sqrt{-2\ln(1-p)}$ | Radius |
| :------------------------ | :------------- | :---------------- | :---------- |
| "1$\sigma$ circle" | $39.35\,\%$ | $\sqrt{-2\ln(1 - 0.3935)}$ | $1.0000\,\sigma$ |
| CEP (circular error probable) | $50\,\%$ | $\sqrt{2\ln 2}$ | $1.1774\,\sigma$ |
| Android accuracy | $68\,\%$ | $\sqrt{-2\ln 0.32}$ | $1.5096\,\sigma$ |
| W3C accuracy | $95\,\%$ | $\sqrt{-2\ln 0.05}$ | $2.4477\,\sigma$ |

Notice the trap: to get from Android's $68\,\%$ circle to W3C's $95\,\%$ circle, you multiply by $2.4477 / 1.5096 \approx \mathbf{1.6214}$. Android's "$\pm 6$ m" means "$\pm 9.7$ m" at $95\,\%$ confidence!

**Worked example.** Suppose a phone has per-axis noise $\sigma = 4.0$ m. What does Android report, and what is the $95\,\%$ circle?
- Android $68\,\%$ radius: $\rho_{0.68} = 1.5096 \times 4.0 \approx 6.04$ m.
- W3C $95\,\%$ radius: $\rho_{0.95} = 2.4477 \times 4.0 \approx 9.79$ m (which equals $6.04 \times 1.6214$).

**In the codebase (JavaScript).** [`classifyGpsSignal`](file:///home/alex/Documents/trailgraph/web/js/gps-signal.js#L33-L45) in `web/js/gps-signal.js` turns Android's $68\,\%$ `accuracyMeters` into the 3-bar signal indicator shown in the UI:

```javascript
// web/js/gps-signal.js — classifying Android's 68% accuracy radius
export function classifyGpsSignal(accuracyMeters) {
  let level = GPS_SIGNAL_LEVELS.NONE;
  if (Number.isFinite(accuracyMeters) && accuracyMeters >= 0) {
    if (accuracyMeters <= GPS_SIGNAL_THRESHOLDS.STRONG_MAX_METERS) {
      level = GPS_SIGNAL_LEVELS.STRONG;       // <= 10 m (3 green bars)
    } else if (
      accuracyMeters <= GPS_SIGNAL_THRESHOLDS.MODERATE_MAX_METERS
    ) {
      level = GPS_SIGNAL_LEVELS.MODERATE;     // <= 30 m (2 amber bars)
    } else {
      level = GPS_SIGNAL_LEVELS.WEAK;         // > 30 m  (1 coral bar)
    }
  }
  return { level, ...SIGNAL_PRESENTATION[level] };
}
```

Meanwhile, the simulation in [`docs/assets/generate_figures.py`](file:///home/alex/Documents/trailgraph/docs/assets/generate_figures.py) draws 1,500 independent $(\mathcal{N}(0, \sigma^2), \mathcal{N}(0, \sigma^2))$ samples to verify the Rayleigh circles empirically in Figure `gnss_accuracy.png`.

::: {.concept}
**There are No Dumb Questions (Chapter 21)**

**Q: If my phone says `±5 m`, does that guarantee I am somewhere inside that 5-metre circle?**
**A:** Not at all! On Android, `±5 m` is a **68% confidence circle**—meaning roughly **1 in every 3 fixes** lies *outside* the circle even under an open sky! And beside a skyscraper or steep cliff, reflected radio waves (*multipath*) can fool the chip into drawing a confident tiny circle 25 metres away from your real boots.

**Q: Why does my directional arrow turn back into a plain round dot when I stand still at a trail fork?**
**A:** Your phone's GPS heading comes from *how your position changed over the last second* (Doppler shift), not a magnetic compass needle! Standing still makes your movement smaller than GPS wobble, so the heading spins like a roulette wheel. Holding the last good heading for 20 seconds (`HEADING_HOLD_MILLISECONDS`) keeps the arrow calm while you pause, then honestly switches to a dot.
:::

::: {.exercise}
**Chapter 21 Workshop — The 2D Dartboard & Android vs. W3C Circles! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Plug $\rho = \sigma$ into the Rayleigh CDF $P(r \le \rho) = 1 - e^{-\rho^2/(2\sigma^2)}$ to prove that a "$1\sigma$ circle" in 2D holds only **$39.35\%$** of GPS fixes—not the $68\%$ you learned for 1D bell curves!
- **Level 2 — Field Practice (Intermediate):** Your Android phone reports `accuracy = 8.0 m` (a $68\%$ circle, $\rho_{0.68} = 1.5096\,\sigma$). Compute (a) the underlying per-axis standard deviation $\sigma$, (b) the equivalent W3C $95\%$ radius ($\rho_{0.95} = 2.4477\,\sigma$), and (c) which signal level (`Strong`, `Moderate`, or `Weak`) `classifyGpsSignal` displays!
- **Level 3 — Deep Dive (Difficult):** Using $\rho_p = \sigma\sqrt{-2\ln(1 - p)}$, compute the exact multiplier to convert Android's $68\%$ radius to a **$99\%$ confidence circle**, and calculate the probability that an Android fix lands *outside* **twice** its reported Android accuracy radius ($r > 2\rho_{0.68}$)!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  $$P(r \le \sigma) = 1 - e^{-\sigma^2/(2\sigma^2)} = 1 - e^{-0.5} = 1 - 0.60653 = \mathbf{39.35\%}.$$
  *Why it matters in TrailGraph:* Reminds developers never to confuse 1D $\sigma$ with 2D GPS circles!

- **Level 2 (Field Practice):**
  1. Underlying per-axis noise: $\sigma = 8.0 / 1.5096 \approx \mathbf{5.30\text{ m}}$.
  2. W3C $95\%$ circle: $\rho_{0.95} = 2.4477 \times 5.30 \approx \mathbf{12.97\text{ m}}$ (equivalently $8.0 \times 1.6214 = 12.97\text{ m}$).
  3. Signal level: $8.0 \le 10.0\text{ m} \implies$ **`Strong` (3 green bars)**!
  *Why it matters in TrailGraph:* Explains why Android's `±8 m` corresponds to `±13 m` in a desktop browser's W3C spec.

- **Level 3 (Deep Dive):**
  1. For $p = 0.99$: $\rho_{0.99} = \sigma\sqrt{-2\ln(0.01)} = \sigma\sqrt{9.21034} \approx \mathbf{3.0349\,\sigma}$. Ratio to Android's $68\%$ radius: $3.0349 / 1.5096 \approx \mathbf{2.010}$ (twice as wide!).
  2. For $r > 2\rho_{0.68} = 3.0192\,\sigma$:
     $$P(r > 2\rho_{0.68}) = e^{-(3.0192)^2 / 2} = e^{-4.5578} \approx \mathbf{0.0105\ (1.05\%)}.$$
     (Roughly 1 in every 95 fixes lands even outside *double* the Android circle!)
  *Why it matters in TrailGraph:* Shows why TrailGraph draws the explicit dashed `GPS_CONNECTOR` line from your puck to the snapped path rather than pretending GPS fixes sit right on the trail.
:::

**Going further / potential improvements.**
- *Elliptical (anisotropic) error*: near tall cliffs or urban canyons, satellites are blocked in one direction, making $\sigma_{\text{east}} \ne \sigma_{\text{north}}$ (horizontal dilution of precision, HDOP, becomes an ellipse rather than a circle). Using a Kalman filter with $2\times 2$ covariance $\Sigma$ and snapping onto the trail network's direction can reduce cross-trail jitter.

![1500 simulated fixes with σ = 5 m per axis, the Rayleigh radii (CEP, 68 %, 95 %), and an illustrative GnssStatus payload: satellites used / in view and mean C/N₀ per constellation.](assets/gnss_accuracy.png)

### 21.2 Satellites: used, in view, and C/N₀

In the app, a small native plugin (`GnssStatusPlugin.java`) forwards Android's `GnssStatus` to the web layer; `normalizeGnssStatus` turns it into `{satellitesUsed, satellitesInView, meanSnr, constellations: [{name, used, inView, meanSnr}]}`, and the GPS info sheet shows "Sats: 14/27" and a bar per constellation (GPS, GLONASS, Galileo, BeiDou, QZSS).

- **In view** is every satellite the receiver is tracking. **Used in fix** (`usedInFix`) are those it actually trusted for the position. The gap between the two is a quality signal: under trees or between buildings many satellites are seen but few are good enough to use.
- **C/N₀** (carrier-to-noise density, dB-Hz) measures each satellite's signal strength relative to the noise in a 1 Hz bandwidth. Open sky gives about 35–50 dB-Hz; values in the low 20s are weak signals that are often reflected (multipath) and pull the position sideways. A high mean C/N₀ with many satellites used is the best predictor that the next fixes will be good.

### 21.3 Why accuracy is not the error

The accuracy circle is the receiver's *estimate* of its own error. In a forest or a street canyon, reflected signals produce errors the receiver does not know about, and the true position can sit outside a confident small circle. TrailGraph therefore routes from the *reported* position and draws the connector to the network explicitly (the dashed line from the puck to the path, `snap_m`), so a jump in the fix is visible as a jump in the connector, not hidden in the route.

### 21.4 The direction of travel

The GNSS chip computes a **course over ground** from the Doppler shift of the satellite signals and reports it as `GeolocationCoordinates.heading` (degrees clockwise from true north), but only while the phone moves: at rest it is `null` or `NaN`, and below walking pace it swings at random because the position noise is as large as a step. `web/js/gps-heading.js` therefore:

- updates the heading only from fixes with a finite heading and a speed of at least 0.5 m/s (`HEADING_MIN_SPEED_METERS_PER_SECOND`; a fix with a heading but no speed is trusted, as some chips report one without the other);
- holds the last good heading for 20 s (`HEADING_HOLD_MILLISECONDS`), so a stop at a crossing keeps the arrow, then falls back to the plain dot;
- turns the arrow by heading **plus where north is on screen**: $\text{rotation} = \text{heading} + \text{northOnScreen}$ (`puckArrowRotationDegrees`), where north on screen is the map bearing, plus in the Map view the photo's own North offset (§9.6). The puck lives in the non-rotating marker pane, so it must be turned explicitly.

> **The Big Picture.** Your phone knows which way you're *going* only when you're actually going. Stand still and it forgets, so TrailGraph keeps showing the last direction for 20 seconds, then switches back to a dot. The arrow shows where you are heading, not where the phone points: walk backwards and it will cheerfully point behind you.

::: {.concept}
**Try It Live in Julia — `notebooks/04_gnss_and_uncertainty.jl` (Part V Lab):**
Throw 1,500 simulated 2D GPS darts to verify why $1\sigma$ holds only **39.35%** while Android's 68% ($1.5096\sigma$) and W3C's 95% ($2.4477\sigma$) circles sit $1.62\times$ apart, place a virtual cliff wall on the skyplot to watch HDOP stretch circular error into an oval, and test TrailGraph's $0.5\text{ m/s}$ speed gate and $20\text{ s}$ `HEADING_HOLD_MILLISECONDS` on a live walk–pause–turn hike!
:::

\newpage

# Part VI. Engineering

## Zero-Prerequisites Toolkit: Big-O Speed, Numerical Guards & Idempotency

Before we inspect the server, APIs, offline bundles, and OpenStreetMap merge, let's unpack three everyday engineering ideas that keep a math pipeline from crashing on a cold mountainside:

::: {.concept}
**Core Concept: Big-O Notation, Numerical Guards & Idempotency.**
- **Big-O notation ($O(1)$, $O(n)$, $O(n \log n)$, $O(n^2)$)**: a rough speedometer showing how runtime grows when your map gets bigger:
  - $O(1)$ (*constant*): same time whether the map has 10 trails or 10 million (e.g. a box-blur running sum or a hash-table lookup).
  - $O(n)$ (*linear*): double the pixels $\implies$ double the work.
  - $O(n \log n)$ (*linearithmic*): almost linear—sorting $1\,000$ bridges takes $\approx 10\,000$ comparisons instead of $1\,000\,000$.
  - $O(n^2)$ (*quadratic*): checking every point against every other point—fine for 100 items, fatal for 1,000,000!
- **Numerical guard**: a tiny safety fence (like `.max(1e-4)` or `if len_sq < 1e-9`) preventing `0 / 0 = NaN` or `Infinity` when real-world data hits an ugly corner case.
- **Idempotent** (Latin *idem* "same", *potens* "power"): an action you can run twice—or ten times—and get the **exact same result** as running it once (like pressing an elevator call button, or importing the same `.trailgraph.json` share bundle twice!).
:::

## 22. One server, everywhere

### 22.1 Three ways to run

1. **Inside the phone.** The Rust backend is cross-compiled for Android (`aarch64-linux-android`, release build, `--no-default-features --features server`) and packaged in the APK as `lib/arm64-v8a/libtrailgraph_server.so` (about 31 MB), because native libraries are the only files an Android app may execute. `EmbeddedServer.java` starts it on `127.0.0.1`, with RelateDB and images in the app's private storage (kept across updates, removed on uninstall), and forwards its output to logcat (tag `TrailGraphServer`). The web app waits for `/health` before its first request (`embedded-backend.js`).
2. **On a machine on the local network.** `cargo run --release` serves the API and `web/` to any browser; `HTTPS_PORT` adds HTTPS with a self-signed certificate for phone testing (`src/https.rs`).
3. **With no server at all.** The standalone scan (§22.3).

The VLM is separate in all three: an OpenAI-compatible endpoint (llama-server with Gemma 3 12B by default, the address in `DEFAULT_VLM_URL`), optional, used only for reading places.

### 22.2 Transport on a phone

Inside the app the WebView's origin is `https://localhost`. Requests to the embedded server or a LAN machine go through **CapacitorHttp** (native HTTP), not the WebView's `fetch`: a pre-serialized JSON body carries multi-megabyte base64 photos, and failures are classified (cleartext blocked, TLS, timeout, unreachable) with the URL in the message (`web/js/http-client.js`). Cleartext HTTP is allowed only to `localhost`, `127.0.0.1`, the emulator host and LAN hosts named at build time (`network_security_config.xml`).

### 22.3 War story: the offline Android phone

The first Android build had no server. Its scans broke in instructive ways, one after another:

- **Relative URLs went nowhere.** The WebView runs on `https://localhost`, so a relative `fetch("/api/maps")` reached Capacitor's local asset handler, never a backend. Direct `fetch` to a LAN address was then blocked three times over: by Mixed Content (an `https` page calling `http`), by Android's cleartext policy, and by Private Network Access preflights. Fix: native HTTP and build-time endpoints.
- **Nothing was saved.** Scans ran in the WebView, and History, automatic names, the Cypher drawer, Refresh VLM, Create POI and export all said "Server unreachable", because they need RelateDB.
- **The on-device scan was a toy.** With only a VLM, places sat in straight rows over the title banner and paths were a few straight VLM lines.

The answers came in two steps. First, the **standalone pipeline**: the backend's stages ported to JavaScript and run in a module worker (`map-region.js`, `path-extract.js`, `skeleton-graph.js`, `map-analysis.js`, `standalone-pois.js`, `standalone-graph.js`), producing a routable GPS graph on the phone with no server and, if needed, no VLM. Second, the **embedded server**: the real backend inside the APK, so History, Cypher and everything else work offline exactly as on a desktop. The standalone pipeline stays as the fallback when the embedded server does not answer, which is why the phone has its own copies of the white-road rule, the map-region test and the thinning (and why those copies are tested against the same fixtures as the server).

One limit remains: rectifying from three or more pins needs the server. The phone refuses such a scan with a clear message rather than silently using two pins.

### 22.4 War story: the 330-second scan

Adding a ski map on the phone with four pins failed with *"no response from http://127.0.0.1:39731/api/maps after 330 s"*. The pins were innocent: rectification takes well under a second. The phone was not. The client waited 330 s, the VLM budget (240 s) plus 90 s for everything else, assuming one VLM call. But a ski board makes one request for the plan and then **one per strip** of six labels, pictograms and run badges (§16.2), and on the phone the CV alone took 191 s for a ski board that a desktop processes in 4 s. Recent scans on the phone took 168–327 s; the failing one finished on the server after 327 s, by which time the client, which had also spent time uploading, had given up.

Raising the timeout would only move the cliff. Instead the scan became a **background job**: `POST /api/maps` with the standard header `Prefer: respond-async` (RFC 7240) reads the upload, answers `202 Accepted` with a `status_url`, and runs the unchanged scan in a task. `GET /api/maps/jobs/{job_id}` reports `running` with the elapsed time, then `done` with the HTTP status and body the synchronous call would have returned. The client polls every 2 s with 15 s requests (`waitForScanJob` in `web/js/scan-job.js`), so no fixed wait can run out; a 404 means the server lost the job, 15 unanswered polls in a row mean it stopped answering. Requests without the header behave exactly as before.

The phone log held one more lesson. When the app goes to the background during a long scan, Android's phantom-process killer stops the embedded server for excessive CPU use (`Killing … libtrailgraph_server.so: excessive cpu … limit=25`). The job then disappears with the restarted server, and the app now says so ("keep the app open") instead of waiting forever. Keeping the server alive in the background would need an Android foreground service.

## 23. Data structures, complexity and numerical guards

### 23.1 The pipeline at a glance

$W, H \le 1280$ are the work image's dimensions, $P$ the number of POIs, $V$ and $E$ vertices and edges, $S$ the total number of polyline vertices.

| Stage | Entry point | Algorithm | Time | Space |
| :------- | :---------------- | :-------------------- | :------------- | :-------- |
| decode and shrink | `lib.rs::process_map_image` | triangle-filter downscale if $\max(W_0, H_0) > 1280$ | $O(W_0H_0)$ | $O(WH)$ |
| map region | `map_region::detect_map_region` | chroma Otsu, EDT closing, hole filling | $O(WH)$ | $O(WH)$ |
| VLM | `plan::plan_map_with_fallback`, `map_labels` | HTTP chat completions; JSON repair; one request per label strip | network-bound, ≤ 240 s per request | $O(P)$ |
| evidence | `classical::compute` (+ `band`, `park_paths`, `ski_runs`) | Lab, 6-scale Hessian via 3-pass box blurs, CFAR, NMS; bands by Otsu + EDT | $O(K\,WH)$, $K = 6$ | about $12 \times 4WH$ bytes |
| tracing | `trace::trace` | hysteresis, chamfer EDT, priority-ordered thinning, graph walk, RDP | $O(WH\log WH)$ worst case, $O(WH)$ in practice | $O(WH)$ |
| style | `style::classify` | ink sampled every 2 px along each edge, median Lab, dashed detection, legend | $O(S)$ | $O(E)$ |
| bridging | `solve::solve` | bounded 8-neighbour Dijkstra per dead end, Kruskal union–find, edge splitting | $O(N_{\mathrm{ends}}\cdot X\log X)$, $X \le 32\,768$ | $O(WH + X)$ |
| rectification | `rectify::Rectification` | normalized DLT, thin-plate spline, Newton per vertex | $O(n^3 + WH)$ | $O(WH)$ |
| merge | `merge::merge_graph` | perpendicular projection, arc-sorted coalesced splits, similarity + haversine | $O(P\cdot S)$ | $O(V + E + S)$ |
| persistence | `graph::persist_merged_graph` | parameterized Cypher `CREATE`s (label-indexed `Junction(id)` / `POI(id)`), `:NEAR` rebuild | $O(V + E)$ indexed statements (~2 s for Niseko) | file pages + WAL |
| OSM batch diff write | `graph::osm_store::write_by_id` | single-scan chunked `WHERE x.id IN $ids` (2,000 IDs/chunk, `$by_id[x.id]`) | $O(E + R)$ (~46 ms/2,000 edges vs. ~28 s with `UNWIND`) | $O(R)$ params |
| routing | `graph::routing::route_with_options` | Dijkstra with a binary heap over pruned in-memory adjacency list | $O((V + E)\log V)$ (~1 ms) | $O(V + E)$ |

### 23.2 Core data structures

- **`classical::Evidence`**: `w`, `h`; probability maps `centerline`, `road_like`; masks `text`, `tree`, `excluded` (outside the map or tree), `lift_mask`, `ribbon_mask`, `band_mask`, `park_path_mask`, `open_area_mask`; `ski_runs: Option<SkiRuns>` (run levels per pixel, lifts, labels, course badges) and `map_region: Option<MapRegion>`; `resolved_mode: ExtractionMode`; the raw `ridge`, `lab` and local background `bg` planes; and `strong_thr`.
- **`trace::TraceGraph`**: `nodes` (`pos: [f32; 2]`) and `edges` (`a`, `b`, `pts`, `length`, `width`, `mean_p`, `text_frac`). `endpoints(tangent_len)` returns outward unit tangents of degree-1 nodes; `edge_label_raster()` rasterizes component and edge ids (Bresenham) in $O(S)$.
- **`style::EdgeStyle`**: `ink_lab`, `family`, `kind`, `difficulty`, `coverage`, `is_dashed`; `to_wire_attributes(mode)` maps it deterministically to the stored `(edge_type, kind, difficulty, color)`.
- **`solve::SolvedGraph`**: compacted nodes and `SolvedEdge`s with `provenance: Traced | Bridged { geodesic_cost, crosses_text }`, plus `bridges_added`, `bridged_length_px`, `component_count`.
- **`merge::MergedGraph`**: `junctions`, `pois`, `edges`, `unsnapped_poi_ids`; every vertex and edge keeps both pixel (`pixel_coord`, `polyline_px`) and WGS84 (`latitude`, `longitude`, `polyline_gps`) coordinates and the haversine `distance_meters`; `to_geojson()` writes RFC 7946 (`[longitude, latitude]`).
- **`graph::AffineTransform`** and **`GeoBounds`**: the complex similarity (`scale_rotate`, `translation`, `longitude_scale`) with `apply`, `inverse`, `meters_per_pixel`, `image_bounds`.
- **`rectify::Rectification`**: the backward model (base homography or affine, optional spline, orientation sign), the extent, `meters_per_pixel`, and the exact north-up `transform()`; serializable as `RectificationModel`.

### 23.3 Numerical guards

1. **Degenerate pins.** `pixel_to_gps` rejects pins closer than $10^{-3}$ px (`"anchors must be distinct pixels"`); $\gamma$ is clamped at $10^{-4}$ in Rust and in `createPixelToGpsTransform` (`web/js/coord-math.js`); `Rectification::fit` rejects collinear pins (spread ratio < 2 %), pins behind a fitted horizon and folding pins.
2. **Coordinate spaces.** VLM coordinates are classified once per reply (`detect_coord_space`) and converted by `plan::normalize_coord` ($[0, 1]$, $[0, 1000]$ or raw pixels); out-of-range, `NaN` and infinite values are dropped.
3. **NaN-safe sorting.** Every float comparison (`style::median`, `solve`, `merge`, the router's `BinaryHeap` keys) uses `.total_cmp(…)`, never `partial_cmp(…).unwrap()`.
4. **Zero-length segments.** Projection guards $\|\mathbf{d}\|^2 < 10^{-9}$ ($t = 0$); splits within 2.5 px coalesce; vertices closer than 0.05 px are dropped.
5. **Newton.** `source_to_rectified` stops at 0.01 px or 40 iterations and returns `None` beyond the horizon rather than a wrong point.
6. **Storage & RelateDB guards.**
   - **Flat `mid` & `node_ref_coords` lists:** RelateDB 1.5 rejects lists of maps on relationship properties (`InvalidPropertyValueType`, §17.4), so polylines serialize as flat `[lat0, lon0, …]` `f64` arrays while `decode_midpoint_list` still decodes legacy `[{lat, lon}, …]` maps.
   - **Exclusive writer lock & safe export/import:** one `DATA_DIR` per process/test suite, TCP port bound *before* opening `trailgraph.rl`, whole-database exports flush via `checkpoint_if_pending` → scratch copy → `Database::clone` (`src/graph/database_export.rs`, §17.6), and `.rl` uploads load via `Database::open_ephemeral` (`src/graph/database_import.rs`) with RAII `ScratchFiles` cleanup.
   - **Subgraph namespace isolation:** `:MapImage` nodes carry `image_of` (no `scn` / `map_id`), and `:OsmSeed` / `:OsmRemovalCandidate` nodes carry `osm_map_id` (no `scn` / `map_id`), so routers, share bundles, and map deletes never mix non-routable metadata into the trail network.
   - **Label-indexed writes & chunked batch updates:** `create_node_id_indexes` (`src/graph/browser_export.rs`) creates `Junction(id)` and `POI(id)` indexes (cutting Niseko write time from 31 s to 2 s), and `write_by_id` (`src/graph/osm_store.rs`) chunks `WHERE x.id IN $ids` at 2,000 rows to avoid RelateDB's $O(R \cdot E)$ `UNWIND` full-scan cliff (§17.5).

## 24. The HTTP and Cypher API

The complete, current reference with every field is `ARCHITECTURE.md` (`src/server.rs` section and the curl walkthrough). The essentials:

- **`GET /health`** → `"ok"`.
- **`POST /api/maps`** (legacy alias `POST /api/scan-map`): multipart (`image`, `pin1_px`, `pin1_gps`, `pin2_px`, `pin2_gps`, optional `name`, `map_type`, `scale_m_per_px`, `vlm_fixture`, `vlm_url`, `api_key`, `snap_threshold_px`, `use_vlm_pois`, `use_vlm_paths`, `extra_anchors` as JSON text) or JSON (`image_base64`, `anchor1_px`, `anchor1_gps`, …, `extra_anchors: [{"px": [x, y], "gps": [lat, lon]}]`). Replies `201` with `{id, map_id, scenario, name, map_type, engine, vlm_status, created_at, image_width, image_height, image_url, bounds, transform, rectification, original_image, stats, geojson, graph: {all_nodes, network}, network, cypher_diff, vlm_stages, credits_left}`. An anchors-only scan (both VLM stages off) costs no credit.
- **With `Prefer: respond-async`**: `202 Accepted`, `Location` and `{job_id, status: "running", status_url}`; then **`GET /api/maps/jobs/{job_id}`** → `{status: "running", elapsed_ms}` or `{status: "done", elapsed_ms, http_status, result}` (finished jobs kept for an hour; unknown job → 404).
- **`GET /api/maps`** → `{maps: [...]}`, newest first. **`GET /api/maps/{id}`** → the map with `graph`, `transform`, `original_image`, `suggested_cypher`. **`DELETE /api/maps/{id}`**, **`DELETE /api/maps`**.
- **`GET /api/maps/{id}/image`**: the work image stored as `$DATA_DIR/maps/{id}.jpg` (`.png` for a rectified map; the content type is detected from the bytes). **`GET /api/maps/{id}/original-image`**: the original photo of a rectified map, `maps/{id}-original.jpg`.
- **`POST /api/maps/{id}/cypher`** with `{"query": "...", "params": {...}}`: `$map_id` and `$scn` are bound to `{id}` unless given; runs through `Connection::query_with_params` and returns `{map_id, query, columns, column_types, rows, row_count, stats, elapsed_ms, mutated, auto_snapped, unsnapped}`. Three special paths sit inside `execute_map_cypher` (`src/graph/types_and_helpers.rs`):
  1. `CALL trailgraph.route_from_gps($user_lat, $user_lon, "<goal>")` intercepts to Rust's weighted Dijkstra (§19) without touching disk.
  2. `CALL trailgraph.refresh_pois()` re-reads the map's photo with the VLM.
  3. Any **mutating** Cypher statement (`CREATE`, `SET`, `DELETE`, or positive write stats) automatically snaps newly created `:POI` nodes (`snap_unsnapped_pois_in_connection`), rebuilds `:NEAR` links (`rebuild_near_links_in_connection`), syncs `:MapRecord` counts, and calls `database.checkpoint()`.
- **`POST /api/rl-cypher`** (browser-storage public site, `src/graph/browser_query.rs`): accepts the visitor's IndexedDB map JSON alongside a read-only Cypher query, loads it into a per-request `:memory:` RelateDB with `Junction(id)` / `POI(id)` indexes (preserving the browser's own node/edge IDs so clicked result rows highlight right on the map!), executes `execute_map_cypher`, and drops the database. Any mutating statement (`CREATE`, `SET`, `DETACH DELETE`, `refresh_pois`) is refused before or after execution.
- **`POST /api/maps/{id}/pois/refresh`**, **`POST /api/maps/{id}/reextract`** (rebuild the paths from the stored photo with the current extractor, keep the POIs; no VLM, no credit).
- **`GET /api/maps/{id}/export`**, **`POST /api/maps/import`**, **`GET /api/database/export`**, **`POST /api/database/import`** (Chapter 25).
- **`POST /api/maps/{id}/osm-seed`**, **`POST …/osm-diff`**, **`GET`/`POST …/osm-review`**, **`GET …/export-osc`**, **`GET …/export-osm?format=josm|geojson`**, **`POST …/osm-upload`** (Chapter 26).
- **`GET /api/route?scenario=…&lat=…&lon=…&from=…&to=…&step_free=…&path_filter=…`**: weighted Dijkstra (§19), returning `edges`, `nodes`, `network`, `all_nodes`, `total_m`, `snap_m` and a display `cypher` string.

**Inspecting `.rl` bundles directly from the terminal (`relate` CLI & `trailgraph-plot`).**
Because `trailgraph.rl` is a standard RelateDB v1.5.0 file, you can run read-only Cypher diagnostics—and even render coloured Unicode Braille trail maps directly in your terminal with `src/terminal_plot.rs` (`cargo build --release --bin trailgraph-plot`)—without starting the TrailGraph server (always copy a live `.rl` to `/tmp/` or stop the server first):

```bash
# Inspect all embedded photos inside demo/trailgraph-20261211-1333.rl (4 rows)
cp demo/trailgraph-20261211-1333.rl /tmp/trailgraph-demo.rl
echo "MATCH (image:MapImage)
RETURN image.image_of AS map_id, image.role AS role,
       image.mime AS mime, image.byte_count AS bytes
ORDER BY map_id, role" \
  | relate query --database /tmp/trailgraph-demo.rl --read-only --mode jsonl --timings

# Plot every uphill lift on Niseko directly in the terminal as coloured Braille
echo "MATCH (from:Junction {map_id: 'map-1796960290-2'})-[lift:LIFT_TO]->(to:Junction)
RETURN from, lift, to" \
  | relate query --database /tmp/trailgraph-demo.rl --read-only --mode jsonl --max-rows 0 \
  | target/release/trailgraph-plot
```

```json
{"map_id": "map-1796959911-2", "role": "photo",    "mime": "image/jpeg", "bytes": 123733}
{"map_id": "map-1796960290-2", "role": "original", "mime": "image/jpeg", "bytes": 602662}
{"map_id": "map-1796960290-2", "role": "photo",    "mime": "image/png",  "bytes": 4462579}
{"map_id": "map-1796963138-2", "role": "photo",    "mime": "image/jpeg", "bytes": 80294}
```

## 25. Sharing maps offline

A map can be exported as a **`.trailgraph.json` bundle** (`GET /api/maps/{id}/export`, or all maps at once): the `:MapRecord` with its bounds and `transform_json`, every junction, POI and edge, the stored image as base64 (unless `?image=false`) and, for a rectified map, the original photo and its model. The bundle is plain JSON, so it travels by any means: LocalSend, a messaging app, a USB stick.

The whole database can also leave the phone as a file: *Whole database* → *Share / Save trailgraph.rl* in the Export sheet calls **`GET /api/database/export`**, which returns a consistent copy of `trailgraph.rl` (every map, junction, POI and edge, and each map's photos from `maps/` as `:MapImage` nodes). The server holds the live file open for writing, so it checkpoints, copies the bundle and republishes the copy with `Database::clone` before sending it. The result is a backup, a way to move every map with its photos to another device, or something to inspect with RelateDB tools.

A `.rl` file comes back in through the same Import tab: *Choose File* recognises it (by its `.rl` name, or because it does not start like JSON) and posts its bytes to **`POST /api/database/import`**. The server loads the upload in memory, deletes the uploaded file, and merges every map with the same rules as a bundle import below, so restoring a backup twice adds nothing the second time. Photos in the file come back with their maps; for a map without one (a file from an older version), an image still in `maps/` on this device is attached again, otherwise the map shows on the satellite view. On the browser-storage site, History → *Import .rl* does the same for the maps kept in the browser.

**Import is merge-only** (`POST /api/maps/import`, 160 MiB body limit): a map whose id already exists is skipped, a new one is inserted with its nodes and edges, and an image is written only where none exists. Importing the same bundle twice therefore adds nothing the second time; import is **idempotent**, so a group can pass bundles around freely without creating duplicates. The reply lists per-map summaries and totals.

![Offline map sharing: `.trailgraph.json` bundles and the merge-only import. A second import of the same bundle adds nothing.](assets/share_merge.png)

::: {.exercise}
**Chapters 22–25 Workshop — Complexity, Offline Sharing & Embedded Servers! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Match each TrailGraph operation to its Big-O complexity ($O(1)$, $O(n)$, $O(n\log n)$, or $O(n^2)$): (a) one pixel update in a box-blur sliding sum, (b) sorting $n$ Kruskal candidate bridges, (c) naive all-pairs checking of $n$ trail samples against $n$ OSM segments without `SegmentIndex`.
- **Level 2 — Field Practice (Intermediate):** Mai AirDrops `togakushi.trailgraph.json` to Kenji. Kenji imports it, adds `"Secret Powder Stash"`, and accidentally imports the bundle a *second* time. Explain why zero ski-run edges are duplicated and why `"Secret Powder Stash"` survives untouched!
- **Level 3 — Deep Dive (Difficult):** Suppose a map has `10,000` pixels on a tiny icon and you accidentally remove the `.max(1e-4)` guard on `longitude_scale` (`cos(meanLat)`). At the North Pole ($\bar\phi = 90^\circ$), what happens inside `AffineTransform::apply` when dividing `(world.0 + translation.0) / self.longitude_scale`—and what happens when `serde_json` tries to serialize `NaN` or `Infinity` into the HTTP response?
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - (a) Box-blur running sum per pixel: **$O(1)$** (just 1 addition + 1 subtraction regardless of blur radius!).
  - (b) Sorting $n$ candidate bridges: **$O(n \log n)$**.
  - (c) All-pairs segment checking: **$O(n^2)$** (which `SegmentIndex` shrinks to $O(n)$!).
  *Why it matters in TrailGraph:* Keeps full scans snappy even on a mid-range smartphone CPU.

- **Level 2 (Field Practice):**
  1. Every node and edge carries a stable `id`, and bundle import is **merge-only and idempotent**: existing IDs are skipped, so importing twice adds **zero** duplicates.
  2. Merge-only never wipes existing records, so Kenji's local `"Secret Powder Stash"` POI stays completely intact.
  *Why it matters in TrailGraph:* Safe offline sharing at a mountain lodge with zero network and zero fear of data loss.

- **Level 3 (Deep Dive):**
  1. At $\bar\phi = 90^\circ$, $\cos 90^\circ = 0.0$, so dividing by `longitude_scale` produces `Infinity` or `NaN` for every single longitude!
  2. Standard JSON (RFC 8259) has **no `NaN` or `Infinity` literals**: `serde_json` serializes them as `null` (or fails), crashing Leaflet's `LatLng` constructor on the phone! Clamping `longitude_scale` to `1e-4` guarantees every coordinate stays finite everywhere on Earth.
  *Why it matters in TrailGraph:* Small numerical guards prevent catastrophic downstream crashes.
:::

## 26. Giving back: the two-way OpenStreetMap merge

A scan often knows something OpenStreetMap does not: a toilet's name on the park board, a new trail, a lift that was dismantled. The OSM merge turns those differences into proposed edits, and a person decides every one of them before anything leaves the phone.

> **The Big Picture.** Think of two maps laid on top of each other: the one TrailGraph read from the signboard, and OSM's. Wherever they disagree, a coloured mark appears. Green: the board shows something OSM lacks. Amber: both have it, but the details differ. Dashed coral: OSM has it, the board does not *seem* to. Only you can turn a dashed coral mark into a crimson "really gone".

### 26.1 Four states

`POST /api/maps/{id}/osm-seed` fetches OSM inside the map's bounds from the Overpass API and stores it as `:OsmSeed` nodes. They are scoped by their own `osm_map_id` property, so routing, the map detail and share bundles never see them. Each element keeps its `version`, all its tags, and for a way its node ids, coordinates and versions. The comparison (`src/osm_diff.rs`, `conflate`) then sorts every feature into one of four states:

| State | Meaning | Exported? |
| :------------------------- | :--------------------------- | :------------ |
| `new` (emerald `#24A148`) | on the map, not in OSM | after *Approve* |
| `modified` (amber `#FF9500`) | in both, tags or a surveyed position differ | after *Approve* |
| `candidate_removed` (dashed coral) | in OSM, not found on the map | **never** |
| `confirmed_removed` (crimson `#FF3B30`) | a candidate the user deprecated or deleted | yes |

Places pair one-to-one within a match distance $\tau$ (25 m by default, 3–200 m), nearest first, and a name that agrees wins over a slightly nearer stranger. Paths are compared by **coverage**. Sample the map's path every 5 m, giving points $\mathbf{p}_1, \dots, \mathbf{p}_n$, and let $d(\mathbf{p}, W)$ be the perpendicular distance to an OSM way $W$ (§18.1):

$$
\operatorname{cov}(P, W) = \frac{1}{n}\,\bigl|\{\, i : d(\mathbf{p}_i, W) \le \tau \,\}\bigr| .
$$

A path with coverage $\ge 0.6$ against some way is the same path. One below $0.2$ against every way, and at least 25 m long, is `new`. The same measure run the other way round, OSM's way sampled against the map's paths, finds removal candidates: below $0.25$, and at least 30 m long.

### Math Room: Why coverage and not Hausdorff distance?

::: {.profile}
![Felix Hausdorff (1868–1942)](assets/portraits/hausdorff.png){.portrait}

**Felix Hausdorff (1868–1942)** — *The Father of Modern Topology & Set Distances.*
A German mathematician (who also published plays and philosophy under the pen name *Paul Mongré*), Hausdorff founded general topology in his 1914 classic *Grundzüge der Mengenlehre* and defined the **Hausdorff distance** between two arbitrary shapes. It is mathematically gorgeous for clean shapes—and as TrailGraph learned on real trail maps, ruthlessly unforgiving of a single 40-metre label detour!
:::

When comparing a traced trail $P$ against an OpenStreetMap way $W$, textbooks often reach for the **Hausdorff distance** $d_H(P, W)$. Yet `src/osm_diff.rs` uses the **coverage fraction** $\operatorname{cov}(P, W)$ instead—and pairs it with a grid (`SegmentIndex`) so the check runs in linear time $O(n)$. Why?

**Variables and notation:**

| Symbol | Meaning |
| :------------------ | :---------------------------------------------- |
| $\mathbf{p}_1, \dots, \mathbf{p}_n$ | points sampled every $5$ m along the traced trail $P$ |
| $W$ | an OpenStreetMap way (polyline of $m$ segments) |
| $d(\mathbf{p}_i, W)$ | perpendicular distance from sample $\mathbf{p}_i$ to $W$ (m) |
| $\tau$ | match tolerance (default $25$ m) |
| $\operatorname{cov}(P, W)$ | fraction of samples $\mathbf{p}_i$ within $\tau$ of $W$ |

**Why $\max$ is brittle, and a fraction is tough.** The directed Hausdorff distance from $P$ to $W$ is the *worst-case* distance over every sample:
$$d_H(P \to W) = \max_{1 \le i \le n} d(\mathbf{p}_i, W).$$
Think of grading a student's 40-question exam by looking *only* at their single worst answer! Because a trail traced from a signboard almost always has one brief detour—for instance, hopping around a text label (§15)—a single sample $40$ m off the true road makes Hausdorff shout *"No match!"* even when $97\,\%$ of the trail is dead-on (look at the right panel of `math_graphs_coverage.png` above!).

By contrast, **coverage** simply counts what *fraction* of samples land inside the tolerance band $\tau$:
$$\operatorname{cov}(P, W) = \frac{1}{n}\,\bigl|\{\, i : d(\mathbf{p}_i, W) \le \tau \,\}\bigr| \in [0, 1].$$
Now that one bad sample out of $40$ only nudges the score by $1/40 = 0.025$!

**Why `SegmentIndex` turns $O(n\cdot m)$ into $O(n)$.** Checking $n$ samples against all $m$ OSM segments on a map would take $n \times m$ distance calculations. Instead, `SegmentIndex` lays a square checkerboard grid over the map, with each square at least $\tau$ wide. Each OSM segment is filed into the squares it touches. When we test sample $\mathbf{p}_i$, `lines_within` only peeks into the $3\times 3$ (or few) grid squares within $\tau$ of $\mathbf{p}_i$—usually just a handful of segments! Since each lookup takes constant $O(1)$ work, checking all $n$ samples takes **$O(n)$** time total.

**Worked example.** Suppose a $200$ m trail is sampled every $5$ m ($n = 40$ points). Thirty-seven points lie within $8$ m of an OSM way $W$, and $3$ points around a badge detour lie $35$ m away. With $\tau = 25$ m:
- Hausdorff distance: $35\text{ m} > 25\text{ m}$ (fails).
- Coverage: $37 / 40 = 0.925 \ge 0.6$ (clean match!).

**In the codebase (Rust).** [`SegmentIndex::lines_within`](file:///home/alex/Documents/trailgraph/src/osm_diff.rs#L388-L395) in `src/osm_diff.rs` queries only the bounding cells within `radius_m`:

```rust
// src/osm_diff.rs
let min_cell = Self::cell_of(
    (point.0 - radius_m, point.1 - radius_m), self.cell_size_m,
);
let max_cell = Self::cell_of(
    (point.0 + radius_m, point.1 + radius_m), self.cell_size_m,
);
for cell_x in min_cell.0..=max_cell.0 {
    for cell_y in min_cell.1..=max_cell.1 {
        // check segments in self.cells.get(&(cell_x, cell_y))...
    }
}
```

::: {.exercise}
**Pattern-Interrupt Challenge #27 — Count the Grid Cells in `SegmentIndex`!**
1. Look at `SegmentIndex::lines_within` (`src/osm_diff.rs`): why does it query every grid cell from `cell_of(point - radius_m)` through `cell_of(point + radius_m)` rather than checking only the single cell containing `point`?
2. When `cell_size_m == radius_m` (say both are $25\text{ m}$), what is the **maximum** number of grid cells visited by one `lines_within` lookup?
:::

::: {.solution}
**Step-by-Step Solution:**
1. Imagine `point` sits $1\text{ m}$ inside the right edge of cell `(5, 5)`, and an OSM trail passes $2\text{ m}$ to the right—inside cell `(6, 5)`! Even though the trail is only $3\text{ m} \le 25\text{ m}$ away, checking only cell `(5, 5)` would miss it completely! Spanning `point - radius_m` to `point + radius_m` guarantees we check every cell within Chebyshev distance $\tau$ of `point`.
2. Since `cell_size_m == radius_m`, moving left by `radius_m` shifts `cell_x` by at most `-1`, and moving right by `radius_m` shifts `cell_x` by at most `+1`—so `min_cell.0..=max_cell.0` spans at most **3** columns (`cx - 1, cx, cx + 1`) and **3** rows (`cy - 1, cy, cy + 1`):
   $$3 \times 3 = \mathbf{9\text{ grid cells maximum}}!$$
   That is why each lookup stays $O(1)$ regardless of how huge the OpenStreetMap extract is!
:::

**Going further / potential improvements.**
- *Direction-aware (oriented) coverage*: at a tight switchback or parallel road, a sample might lie within $\tau$ of the *wrong* way running perpendicularly. Requiring the local tangent of $P$ and $W$ to agree within e.g. $45°$ (`|\cos\Delta\theta| \ge 0.707`) would prevent false matches at crossings without losing tolerance to curved bends.

### 26.2 Why a missing feature is only a candidate

::: {.profile}
![Thomas Bayes (1701–1761)](assets/portraits/bayes.png){.portrait}

**Thomas Bayes (1701–1761)** — *The Minister Who Saved OpenStreetMap from False Alarms.*
An English Presbyterian minister and mathematician whose famous theorem on conditional probability was published two years *after* his death (1763) by his friend Richard Price, Bayes showed how to update your belief when rare events meet imperfect detectors. Whenever a computer-vision scan says *"this OSM trail seems missing"*, Bayes' rule reminds TrailGraph that a missed detection is $10\times$ more likely than a vanished trail!
:::

An unconfirmed miss never deletes anything. Computer vision misses things far more often than the world loses them. A trail hidden under a label, a pale walkway below the band threshold, a toilet icon the VLM read as decoration: each of these makes an OSM feature "missing from the map". Its real-world probability of being gone is small. Suppose a scan finds 90 % of the real features and 1 % of OSM's features are truly obsolete. Then among OSM features the scan did not find, Bayes' rule gives

$$
P(\text{gone} \mid \text{missed}) = \frac{0.01 \cdot 1}{0.01 \cdot 1 + 0.99 \cdot 0.10} \approx 0.09 .
$$

![Bayes' rule in 100 squares: out of 100 OSM trails, only 1 is truly gone (coral), while 10 real trails are simply missed by CV (amber). Zooming into the 11 "missing" squares (right), 10 out of 11 (91%) are false alarms!](assets/concept_bayes_osm.png)

::: {.concept}
**There are No Dumb Questions (Chapter 26)**

**Q: If TrailGraph already spotted a trail in OpenStreetMap that isn't on the signboard, why can't it just auto-delete it from OSM to keep the map clean?**
**A:** Because of **Bayes' rule**! Real trails rarely vanish (maybe 1% per year), whereas computer vision easily misses 10% of real trails hidden behind text, glare, or pale ink. That means **9 out of 10** "missing" trails are actually still right there on the mountain! Auto-deleting them would commit 9 acts of map vandalism for every 1 real fix—which is why TrailGraph *always* asks a human and defaults to non-destructive lifecycle tags (`disused:` / `abandoned:`)!
:::

::: {.exercise}
**Chapter 26 Workshop — Coverage, `SegmentIndex` & Bayes' Rule! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** A 200 m traced trail is sampled every 5 m ($n = 40$ samples). Suppose 37 samples sit within $8\text{ m}$ of an OSM way $W$, and 3 samples detour $35\text{ m}$ around a printed label. With match tolerance $\tau = 25\text{ m}$, compute both the **Hausdorff distance** and **coverage fraction** $\operatorname{cov}(P, W)$. Which one correctly matches the trail?
- **Level 2 — Field Practice (Intermediate):** In `SegmentIndex::lines_within` (`src/osm_diff.rs`), why must the lookup scan from `cell_of(point - radius_m)` through `cell_of(point + radius_m)` rather than checking only `cell_of(point)`? When `cell_size_m == radius_m`, what is the maximum number of grid cells visited per lookup?
- **Level 3 — Deep Dive (Difficult):** Suppose next year we upgrade TrailGraph's computer vision from $90\%$ recall to **$98\%$ recall** (only a **$2\%$ miss rate**), while $1\%$ of OSM trails are truly obsolete. Recompute $P(\text{gone} \mid \text{missed})$ with Bayes' rule—and calculate how many *real* trails automatic deletion would STILL destroy for every 1 truly obsolete trail it removed!
:::

::: {.solution}
**Complete Step-by-Step Solutions:**

- **Level 1 (Warm-Up):**
  - Hausdorff distance: $\max_i d(\mathbf{p}_i, W) = \mathbf{35\text{ m}} > 25\text{ m}$ (**FALSE REJECTION** caused by 3 detour samples!).
  - Coverage fraction: $37 / 40 = \mathbf{0.925} \ge 0.60$ (**CLEAN MATCH!**).
  *Why it matters in TrailGraph:* Lets real CV trails match OSM ways cleanly even when a signboard label forces a brief detour.

- **Level 2 (Field Practice):**
  1. A sample sitting $1\text{ m}$ inside the border of cell `(5, 5)` can be just $3\text{ m}$ from an OSM trail lying in neighbour cell `(6, 5)`! Checking only `(5, 5)` would miss it completely.
  2. When `cell_size_m == radius_m`, `point ± radius_m` spans at most 3 columns (`cx-1, cx, cx+1`) $\times$ 3 rows (`cy-1, cy, cy+1`) = **$9$ grid cells maximum**!
  *Why it matters in TrailGraph:* Turns $O(n \cdot m)$ pairwise segment checks into $O(n)$ instant OSM conflation.

- **Level 3 (Deep Dive):**
  1. Out of 100 OSM trails: 1 is truly gone ($0.01 \times 1 = 0.01$), and 99 are still real, of which $2\%$ are missed ($0.99 \times 0.02 = 0.0198$). Plug into Bayes' rule:
     $$P(\text{gone} \mid \text{missed}) = \frac{0.01}{0.01 + 0.0198} = \frac{0.01}{0.0298} \approx \mathbf{33.6\%}.$$
  2. That means **$66.4\%$—2 out of every 3** "missing" trails—are STILL real! Automatic deletion would destroy **2 real trails for every 1 obsolete trail** removed!
  *Why it matters in TrailGraph:* Proves mathematically why human review is permanent, not a temporary workaround.
:::

So nine in ten "missing" features are still there. Automatic deletion would vandalise OSM at that rate. So a candidate is drawn dashed, kept out of every export and upload, and the server refuses to *approve* one as it is (422). It becomes `confirmed_removed` only through a person's *Deprecate* or *Delete*. Candidates are also only raised where they can mean something:

- inside the map's inner area, at least max(30 m, 5 % of the shorter side) from its edge, where the artwork usually ends;
- for kinds of features the map draws at all: no ski-lift candidates on a town map, no restaurant candidates on a map that shows no restaurants.

**Deprecate is the default** for removals. It keeps the element and moves its main tags behind OSM's lifecycle prefixes: `aerialway=chair_lift` becomes `disused:aerialway=chair_lift`, `highway=path` becomes `abandoned:highway=path`, with the user's note. History, relations and other mappers' work stay intact. *Delete* is offered only when nothing else depends on the element; it is greyed out, with the reason, for a member of a relation or a way whose nodes other ways share.

### 26.3 Geometry is not moved on a hunch

A signboard is a drawing, so its positions are not measurements. A place on the map that is 14 m from OSM's node is reported ("the map's position is 14 m from OSM's but comes from the signboard"), but OSM's geometry is moved only in two cases. The position may be a **survey**: *I am here* on the inspection card takes a fresh GPS fix of ±15 m or better, moves the TrailGraph POI there and marks it `source='survey'`. Or the user ticks *Move OSM's geometry*. A moved way only shifts its interior nodes that are untagged and unshared, by 0.5–60 m. Areas are never moved.

### 26.4 From decisions to a changeset

Only approved items reach `build_change_set` (`src/osm_export.rs`):

- A **modify** keeps the element's id, its seed `version`, and every tag the user did not touch.
- A **create** gets a negative placeholder id; a new path reuses an existing OSM node within 3 m at its ends.
- A **delete** removes a way before its unshared, untagged nodes.

If OSM changed an element since the seed (a version mismatch), the item is skipped, not forced. The result can be saved as an OsmChange `.osc`, a JOSM `.osm`, or a GeoJSON review layer. It can also be uploaded as one changeset: `create` → `upload` → `close` over the OSM API 0.6 with an OAuth2 token. The upload goes to the OSM **sandbox** unless the user picks *Live OSM* and confirms. The changeset comment (at least 10 characters) and the source `survey;signboard` say where the knowledge came from. The changeset id is stored on the map (`osm_changeset_id`). The review itself stays on the device that made it: share bundles strip it (Chapter 25).

> **Under the Hood.** Overpass and the OSM API speak HTTPS through reqwest, TrailGraph's only HTTP client, set up with rustls on the `ring` provider (`http_client.rs`). It needs no OpenSSL and no extra C toolchain, so it builds for the Android server too. Inside RelateDB (`src/graph/osm_store.rs`), `:OsmSeed` nodes store way coordinates in the same flat `[lat0, lon0, …]` list format as path `mid` polylines (`node_ref_coords`, decoded with `decode_midpoint_list`) and are isolated behind `osm_map_id` (414 on Gyoda park, 1,641 on Niseko, and 2,813 on Funabashi town = 4,868 `:OsmSeed` nodes in `demo/trailgraph-20261211-1333.rl`). The review state lives on the compared `:POI` nodes and both directions (`id` and `id-rev`) of path edges (`osm_status`, `osm_review_json`, …) plus `:OsmRemovalCandidate` nodes. Decisions carry over a re-comparison while OSM's `version` is unchanged. Crucially, `write_by_id` applies updates in chunks of `IDS_PER_QUERY = 2000` using a single-pass `MATCH … AND x.id IN $ids SET x.osm_status = $by_id[x.id].status, …` instead of per-row `UNWIND … MATCH`, collapsing Funabashi town's 1,000-edge update time from **14.22 s** to **30.7 ms** (**463× faster**, §17.5)!

```rust
// src/graph/osm_store.rs — single-scan chunked batch write (O(E + R), not O(R · E))
fn write_by_id(
    connection: &mut Connection, map_id: &str, match_clause: &str,
    alias: &str, action: &str, rows_by_id: Vec<(String, JsonValue)>,
) -> GraphResult<()> {
    const IDS_PER_QUERY: usize = 2000;
    for chunk in rows_by_id.chunks(IDS_PER_QUERY) {
        let mut params = map_params(map_id);
        let ids: Vec<JsonValue> = chunk.iter().map(|(id, _)| json!(id)).collect();
        let by_id: serde_json::Map<String, JsonValue> = chunk.iter().cloned().collect();
        params.insert("ids".into(), json_to_relate_value(&JsonValue::Array(ids)));
        params.insert("by_id".into(), json_to_relate_value(&JsonValue::Object(by_id)));
        connection.query_with_params(
            &format!("{match_clause} AND {alias}.id IN $ids {action}"), params,
        ).map_err(to_error_string)?;
    }
    Ok(())
}
```

### 26.5 Taking from OSM: the merge on scan and Paths refresh

The comparison above only proposes edits *to* OSM. The **OSM Data Merge** switch on the Transpose a Map screen (Step 3, below *VLM Path Extraction*, on by default) works the other way: it folds OSM's paths and places into the map itself, so the routed map shows both what the board drew and what OSM knows. With the switch on, a scan fetches OSM for the map (Overpass) and the **Paths** refresh on the main screen merges again, from the map's cached OSM data when it has some. The rules (`src/osm_import.rs`):

- **OSM only adds.** Nothing the scan traced or read is moved, renamed or removed. A failed fetch leaves the map as traced, and the reply says why.
- **Paths fill gaps.** Every OSM footway, path, track, steps or road way (and on a ski map every run and lift) is cut at the nodes it shares with other OSM ways. Each piece is sampled every 5 m, and the samples within $\tau$ of a traced path count as *covered*, exactly as in §26.1. A run of uncovered samples at least 20 m long, on the map image, becomes a new edge with `source='osm'`. A run is extended to the covered samples just before and after it, so it starts within $\tau$ of the traced path it continues.
- **New paths join the network.** An end on an OSM node that another imported piece also uses becomes one junction, so OSM's crossings stay crossings. Any other end attaches to the nearest traced junction within $\tau$. Failing that, it cuts the nearest traced edge of its own family there into two (a footway never cuts a ski run), and failing that it is a dead end, as it is in OSM.
- **Places are matched first.** An OSM place within $\tau$ of a map POI with an agreeing name or a compatible kind is the same place. It keeps the board's position. OSM only fills its English name, or its name when the board's is a generic label like トイレ. An unmatched place becomes a POI with `source='osm'` and is snapped onto the paths like a hand-placed one. Unnamed places become pins only for a few useful kinds (toilets, parking, shelters, viewpoints, information offices, trailheads, lift stations), and street furniture never does (benches, vending machines, waste baskets). A map takes at most 150 places, most useful kinds first.
- **The review stays honest.** A feature taken from OSM matches its own OSM element in §26.1's comparison, so it is `matched`, never `new`, and proposes no tag change back to OSM.

Merging again is idempotent for places: an imported POI's id carries its OSM type and id (`{map}-osm-node-104`), so a second merge finds it and adds nothing. Imported paths are rebuilt with the traced network on every Paths refresh.

## 27. How the claims in this guide are tested

Every number in this guide comes from code that runs. The main checks:

| Claim | Test |
| :------------------------------- | :--------------------------------- |
| the similarity is exact at the pins and metric | `similarity_transform_is_metric_isotropic_and_exact_at_anchors` (Rust); `coord-math` tests (JS) |
| homography + spline passes through all pins; the Togakushi runs lie on OSM pistes | `src/rectify.rs` unit tests; `tests/oblique_ski_map.rs` |
| park boards are detected, town and ski maps are not | `tests/park_signboard.rs` |
| white roads are found on the station board, and nowhere else | `tests/town_white_roads.rs`; `web/js/test/white-road-ink.test.js` |
| ski runs, lifts and badges on Hakuba | `tests/ski_map.rs` |
| upload, History, Cypher, routing, background jobs, sharing end to end | `tests/api_integration.rs` |
| VLM JSON repair and 25-POI routing on a real board | `tests/funabashi_poi_routing.rs` |
| a dropped pin is reached along the user's own road, leaves from a reachable road, and is never stored | `temporary_destination_*` in `src/graph/routing.rs`; `temporary_destination_route_leaves_the_stored_map_untouched` (`tests/api_integration.rs`); `web/js/test/temporary-destination.test.js`, `web/js/test/long-press.test.js` |
| the OSM Data Merge adds only what the traced map lacks, joins it to the network, matches its own POIs on a second merge, and reads the cache on a Paths refresh | `src/osm_import.rs` unit tests; `tests/osm_import.rs` (Gyoda scan against a mock Overpass server); `web/js/test/osm-merge-setting.test.js` |
| a missing feature is never exported until confirmed; a modify keeps id, version and other tags; a deprecated lift becomes `disused:aerialway`; delete emits `<delete>`; the upload runs create → upload → close | `src/osm_diff.rs`, `src/osm_export.rs` unit tests; `tests/osm_merge.rs` (Gyoda scan against a mock OSM API); `web/js/test/osm-merge.test.js` |
| photo, paths and markers stay aligned at every bearing and mid-gesture | `scripts/verify-rotated-map.mjs`, `scripts/verify-map-interactions.mjs` (Firefox over WebDriver BiDi) |
| the standalone pipeline on the phone matches the server | `web/js/test/standalone-map.test.js`, `scripts/verify-standalone-scan.mjs` |
| POI keywords, scan jobs, GPS heading, path filters, … | `npm test` (`web/js/test/*.test.js`) |
| Part IV Cypher counts, `[*1..9]` explosion (3,946 paths / 825 ms vs. `shortestPath` 18.9 ms), hop-vs-metre counterexamples (Funabashi 515.5 m, Niseko 959.2 m, Gyoda 103.1 m), Kleene `NULL` drops (37/61 Gyoda POIs), `:NEAR` island diagnostics (21.8 ms), and `UNWIND` vs. `WHERE IN` write speedup (463× at 1,000 rows) | Verified live with Relate v1.5.0 (`relate query --read-only --mode jsonl --timings` and scratch copy in `/tmp/`) against `demo/trailgraph-20261211-1333.rl`; unit/integration tests in `src/graph/*.rs`, `tests/api_integration.rs`, `tests/browser_site.rs`, and `web/js/test/poi-keywords.test.js` |
| Interactive Julia notebooks (`notebooks/01_*.jl` – `04_*.jl`) execute cleanly on real repository maps and `/tmp/` RelateDB copy without modifying `demo/trailgraph-20261211-1333.rl` | `GKSwstype=100 julia --project=notebooks notebooks/verify_notebooks.jl` (Pluto DAG topology checks, end-to-end execution, numerical invariants, and SHA-256 immutability check) |
| every figure | `docs/assets/generate_figures.py` re-implements the mathematics it plots |

Run `cargo test --release` and `npm test`; the browser checks need Firefox and are run with `npm run verify:rotated` and friends.

\newpage

# History: the roads not taken

Code evolves faster than prose. This chapter keeps the designs and numbers that earlier versions of TrailGraph and of its documentation described but the current code no longer uses. They are worth knowing for two reasons: each was replaced for a reason that teaches something, and anyone reading an old commit, issue or screenshot will meet them.

## H.1 The seed-driven extractor (`src/skeleton.rs`)

The first extractor was *seed-driven*: a vision-language model pointed at a few places on each path ("seeds"), and the extractor grew the path's colour from there. The module no longer exists. The VLM's seeds were too often on the wrong thing (a road's border, a label), and the current pipeline (Part III) needs no seeds at all. Its eight stages were:

| Stage | Input | Operation | Output |
| :------------- | :----------- | :------------------------- | :--------------- |
| 1. colour space | sRGB image + VLM seeds | gamma expansion → CIE XYZ (D65) → CIE Lab (§10.1, unchanged today) | perceptually uniform colours |
| 2. seed snapping and guard | VLM seed $(x_0, y_0)$ | minimum-variance 3×3 patch + area coverage check | verified path colours $\mathcal{S}$ |
| 3. perceptual masking | image + $\mathcal{S}$ | chroma-weighted $\Delta E$ threshold | binary mask $M_0$ |
| 4. stroke-width filtering | $M_0$ | two-pass chamfer distance transform + opening | text-free mask $M_1$ |
| 5. thinning | $M_1$ | Zhang–Suen + iterative spur pruning | one-pixel skeleton $S$ |
| 6. junction clustering | $S$ | 8-connected degree analysis + BFS centroid contraction | vertices $V$ |
| 7. vectorization | $S$, $V$ | chain tracing + RDP | edges $E$ |
| 8. gap bridging | end points | collinearity filter + cost-weighted grid A\* | bridges across icons and labels |

**Seed snapping.** A seed might land on a road's dark border. Within a window $[-r, r]^2$ around it, every 3×3 patch $P$ of colours $\mathbf{c}_1, \dots, \mathbf{c}_9$ was scored by its total variance (the trace of its covariance)

$$ \operatorname{Var}(P) = \frac{1}{9}\sum_{i=1}^{9}\|\mathbf{c}_i - \boldsymbol{\mu}\|_2^2, \qquad \boldsymbol{\mu} = \frac{1}{9}\sum_{i=1}^9 \mathbf{c}_i, $$

and the patch of minimum variance was taken: the flat interior of a road, not an edge or a glyph.

**Background and coverage guards.** Lab values on a subsampled grid were quantized into $4\times4\times4$ bins; the mode $\mathbf{c}_{\mathrm{dom}}$ was the paper or snow. Seeds whose colour lay within $\Delta E < 9.0$ of it were discarded, so a misplaced seed could not mask the whole background. And no traversable network covers more than 45 % or less than 0.1 % of a cropped map: a colour was accepted only if the fraction $\rho$ of pixels matching it satisfied $0.001 \le \rho \le 0.45$ (`is_valid_path_color`).

**Chroma-adaptive distance.** A shaded coloured trail changes lightness but keeps its hue; a grey road differs from cream paper almost only in lightness. So the distance to a seed $\mathbf{s}$ weighted lightness by the seed's chroma:

$$ \Delta E_{\mathrm{adapt}}(\mathbf{p}, \mathbf{s}) = \sqrt{w_L^2(L_1^* - L_2^*)^2 + (a_1^* - a_2^*)^2 + (b_1^* - b_2^*)^2}, \qquad w_L = \begin{cases} 0.5, & C^*(\mathbf{s}) > 18,\\ 1.0, & C^*(\mathbf{s}) \le 18, \end{cases} $$

with acceptance at $\Delta E_{\mathrm{adapt}} \le 9.5$. Worked examples: a grey road seed $(60, 1, 4)$ has $C^* = 4.12$, so $w_L = 1$, and cream paper $(78, 2, 12)$ is at $\sqrt{18^2 + 1^2 + 8^2} = 19.7 > 9.5$: rejected. A shaded green run seed $(68, -38, 42)$ has $C^* = 56.6$, so $w_L = 0.5$, and a sunlit patch of the same run $(82, -36, 40)$ is at $\sqrt{(0.5\cdot14)^2 + 2^2 + 2^2} = \sqrt{57} = 7.55 \le 9.5$: kept. (Today's whiteness $W = L^* - 1.5\,C^*$ of §10.4 is the same idea turned around: weight *chroma* to separate near-neutral roads from tinted blocks.)

**Stroke-width filtering.** The chamfer transform was then written with weights 1 and $\sqrt{2}$:

$$ D(x, y) = \min\bigl(D(x, y),\ D(x{-}1, y) + 1,\ D(x, y{-}1) + 1,\ D(x{-}1, y{-}1) + \sqrt2,\ D(x{+}1, y{-}1) + \sqrt2\bigr) $$

forward (top to bottom, left to right), and the mirror-image update backward. At a seed, $r_{\mathrm{seed}} = D(s_x, s_y)$ is the road's inscribed half-width. When $r_{\mathrm{seed}} \ge 3.2$ px, the mask was opened by a disk of radius $r_{\min} = \max(1.8,\ 0.42\,r_{\mathrm{seed}})$: a 2 px kanji stroke ($\max D \approx 1.0$) vanished, a 16 px road ($D = 8$) survived. Blobs with a bounding-box span under 36 px were dropped and a 5×5 closing $(M \oplus B_2) \ominus B_2$ sealed pinholes. Text and roads were separated by width: text strokes are 1–3 px, arterial roads 12–28 px.

**Thinning and pruning.** Zhang–Suen exactly as in §14.3 (it lives on in the phone's `thinMask`), then spurs were peeled by removing all degree-1 pixels for $K = \operatorname{round}(\texttt{min\_spur\_px})$ iterations, which trims 3–10 px whiskers at thick corners (and, as a side effect, shortens every genuine dead end by $K$; today's tracer removes whole short branches instead and re-extends dead ends by half the stroke width).

**Junctions and RDP.** Pixels of degree $\ne 2$ within Chebyshev distance $\|p - q\|_\infty \le 2$ were grouped by BFS and each cluster $C_k$ contracted to its centroid $v_k = \frac{1}{|C_k|}\sum_{(x,y)\in C_k}(x, y)$. Chains were simplified with RDP (§14.5) at $\varepsilon = 2.5$ px.

**Collinear A\* bridging.** Traffic-light icons, station boxes and lift badges punch 15–45 px gaps into routes. For each dead end $u$, walking back $k \le 8$ px to $\mathbf{q}_{\mathrm{ref}}$ gave the outward direction $\hat{\mathbf{d}}_u = (u - \mathbf{q}_{\mathrm{ref}})/\|u - \mathbf{q}_{\mathrm{ref}}\|$. Two dead ends at distance $L = \|v - u\| \in [4, L_{\max}]$ with chord $\hat{\mathbf{u}}_{uv} = (v - u)/L$ were paired when they faced each other within $\arccos 0.78 = 38.7°$:

$$ \hat{\mathbf{d}}_u\cdot\hat{\mathbf{u}}_{uv} > 0.78 \quad\text{and}\quad -\hat{\mathbf{d}}_v\cdot\hat{\mathbf{u}}_{uv} > 0.78. $$

A grid A\* with the Euclidean heuristic $h(\mathbf{x}) = \|v - \mathbf{x}\|$ then searched for the cheapest 8-connected path, each step of length $\ell \in \{1, \sqrt2\}$ costing $\ell\cdot w(\mathbf{x})$ with $w = 1.0$ on path pixels (dashed trails), $2.2$ on icons and labels ($\Delta E \ge 9$ from the canvas colour) and $10.0$ on open canvas ($\Delta E < 9$), within a budget of $3.2L$. A 24 px traffic-light icon across a road: $24 \times 2.2 = 52.8 \le 3.2 \times 24 = 76.8$, bridged. Two cul-de-sacs 24 px apart across cream background: $24 \times 10 = 240 > 76.8$, refused. The 38° cone and the cost-per-length budget survive in `solve.rs` (§15.2); the pairwise A\* became a Dijkstra search from each dead end, because a gap's other side is not always a dead end (T-junctions).

## H.2 Retired detectors and parameters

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

## H.3 Corrections to the earlier documents

- The worked transposition example gave $\cos\bar\phi \approx 0.8115$ for $\bar\phi = 35.71654°$; the correct value is $0.8119150$ (used in §5).
- The old architecture notes said $\cos\varphi$ varies "by about 0.02 %" across a map and Web Mercator departs "under 0.1 m". Across 4 km of latitude at 36° it varies by 0.045 % (±0.023 % about the mean), and the departure reaches 0.226 m (§8).
- The undergraduate notes described thinning in `trace.rs` as Zhang–Suen. The server thins by priority-ordered simple-point removal (§14.3); Zhang–Suen is the phone's algorithm.
- `gps-signal.js` calls the reported accuracy "68 % radius as reported by the Geolocation API"; that is Android's definition, the W3C specification asks for 95 % (§21.1).

\newpage

# Annotated bibliography

**Projections and geodesy**

- Snyder, J. P. (1987). *Map Projections: A Working Manual.* USGS Professional Paper 1395. The reference for every projection formula used here: the equirectangular, the Mercator and its scale factor $\sec\varphi$, the radii of curvature. Readable, with worked numbers.
- National Imagery and Mapping Agency (2000). *Department of Defense World Geodetic System 1984.* TR8350.2, 3rd ed. The defining parameters of WGS84 ($a$, $1/f$) behind the $N/M$ ratios of §8.
- EPSG:3857, *WGS 84 / Pseudo-Mercator.* The spherical Web Mercator used by every web map tile, and why it is "pseudo".

**Geometry and vision**

- Hartley, R. & Zisserman, A. (2004). *Multiple View Geometry in Computer Vision*, 2nd ed. Cambridge. Homographies, the DLT, Hartley normalization and conditioning (§6); the standard text.
- Szeliski, R. (2022). *Computer Vision: Algorithms and Applications*, 2nd ed. Springer (free online). Image formation, filtering, morphology, feature detection; the broad map of the territory of Part III.
- Umeyama, S. (1991). "Least-squares estimation of transformation parameters between two point patterns." *IEEE TPAMI* 13(4). The closed-form similarity from $n$ point pairs (§5).
- Bookstein, F. L. (1989). "Principal warps: thin-plate splines and the decomposition of deformations." *IEEE TPAMI* 11(6). The spline that bends the homography through every pin (§7).
- Lindeberg, T. (1998). "Edge detection and ridge detection with automatic scale selection." *IJCV* 30(2). Scale-normalized derivatives and why the $\sigma^2$ factor finds a line's width (§13).
- Frangi, A. F. et al. (1998). "Multiscale vessel enhancement filtering." *MICCAI*. Hessian eigenvalue ratios as a "line-ness" measure, the ancestor of the anisotropy factor.
- Otsu, N. (1979). "A threshold selection method from gray-level histograms." *IEEE Trans. SMC* 9(1). The between-class-variance threshold of §10.3 and §11.
- Borgefors, G. (1986). "Distance transformations in digital images." *CVGIP* 34(3). Chamfer distances and the 3-4 weights (§14.1).
- Zhang, T. Y. & Suen, C. Y. (1984). "A fast parallel algorithm for thinning digital patterns." *CACM* 27(3). The two-sub-iteration thinning of §14.3.
- Ramer, U. (1972). "An iterative procedure for the polygonal approximation of plane curves." *CGIP* 1(3); Douglas, D. H. & Peucker, T. K. (1973). "Algorithms for the reduction of the number of points required to represent a digitized line or its caricature." *The Canadian Cartographer* 10(2). The same simplification, found twice (§14.5).
- Sharma, G., Wu, W. & Dalal, E. N. (2005). "The CIEDE2000 color-difference formula." *Color Research & Application* 30(1); and IEC 61966-2-1 (sRGB). Lab, $\Delta E$ and the sRGB transfer curve (§10.1); a reminder that $\Delta E_{76}$ is the simplest of several colour differences.

**Graphs and queries**

- Euler, L. (1736). "Solutio problematis ad geometriam situs pertinentis." *Commentarii Academiae Scientiarum Imperialis Petropolitanae* 8, 128–140. The Seven Bridges of Königsberg and the birth of graph theory (§17).
- Kleene, S. C. (1938). "On notation for ordinal numbers." *Journal of Symbolic Logic* 3(4); and Kleene, S. C. (1952), *Introduction to Metamathematics*. Strong three-valued logic ($K_3$) behind SQL and Cypher `NULL` propagation (§20.1).
- Codd, E. F. (1970). "A relational model of data for large shared data banks." *Communications of the ACM* 13(6), 377–387. Declarative set-based querying and physical data independence (§17.2).
- Dijkstra, E. W. (1959). "A note on two problems in connexion with graphs." *Numerische Mathematik* 1. Two pages; still the best introduction to §19.
- Hart, P. E., Nilsson, N. J. & Raphael, B. (1968). "A formal basis for the heuristic determination of minimum cost paths." *IEEE Trans. SSC* 4(2). A\* and admissibility.
- Cormen, T. H., Leiserson, C. E., Rivest, R. L. & Stein, C. (2022). *Introduction to Algorithms*, 4th ed. MIT Press. Proofs for Dijkstra, Kruskal and union–find (§15.3, §19).
- Robinson, I., Webber, J. & Eifrem, E. (2015). *Graph Databases*, 2nd ed. O'Reilly (free online); and the openCypher project, *Cypher Query Language Reference*. Index-free adjacency, trail isomorphism, the property-graph model, and the Cypher of Part IV.

**GNSS**

- Kaplan, E. D. & Hegarty, C. J. (eds.) (2017). *Understanding GPS/GNSS: Principles and Applications*, 3rd ed. Artech House. Error budgets, C/N₀, multipath.
- Misra, P. & Enge, P. (2011). *Global Positioning System: Signals, Measurements, and Performance*, revised 2nd ed. Ganga-Jamuna. Accuracy measures (CEP, 2DRMS) derived carefully.
- W3C, *Geolocation API* (Recommendation), `GeolocationCoordinates.accuracy`: the 95 % confidence wording; and MDN Web Docs, `GeolocationCoordinates.accuracy`.
- Android Developers, `android.location.Location#getAccuracy()` (68 % confidence) and `android.location.GnssStatus` (`usedInFix`, `getCn0DbHz`).
- RFC 7240, *Prefer Header for HTTP* (`respond-async`, §22.4); RFC 7946, *The GeoJSON Format* (`[longitude, latitude]`).

\newpage

# Appendix: regenerating figures and building a PDF

## A.1 Regenerating the figures and portraits

Every mathematical diagram and visual concept plate in this guide (35 figures in `docs/assets/`, plus Caspar Wessel's engraved cameo in `docs/assets/portraits/wessel.png`) is drawn reproducibly by one Python script, and all 16 historical portrait plates in `docs/assets/portraits/` are verified by `fetch_portraits.py`:

```bash
python3 docs/assets/fetch_portraits.py
python3 docs/assets/generate_figures.py
```

`generate_figures.py` needs Python 3 with NumPy and Matplotlib, writes the PNGs next to itself in `docs/assets/`, and produces identical images on every run (every random draw is seeded).

## A.2 Building a PDF

The guide is Markdown with LaTeX mathematics, O'Reilly-style book typography (`Noto Serif` + `Noto Sans` + `Noto Sans Mono` with full CJK/Math/Symbols HarfBuzz fallbacks), colored `titlesec` headings, six spacious `tcolorbox` environments (`docs/callout-boxes.lua` with automatic table-width balancing and breakable inline code), and Visual Studio Code Dark+ (`#1E1E1E`) syntax highlighting (`docs/vscode-dark.theme`). Build into `/tmp/trailgraph-guide.pdf` with:

```bash
pandoc docs/TRAILGRAPH_GUIDE.md -o /tmp/trailgraph-guide.pdf \
  --pdf-engine=lualatex --resource-path=docs \
  --lua-filter=docs/callout-boxes.lua \
  --highlight-style=docs/vscode-dark.theme
```

The `Noto Serif CJK JP` / `Noto Sans CJK JP` fallback fonts ensure Japanese signboard labels render seamlessly. Without LaTeX, running pandoc with `-s --mathml --resource-path=docs --lua-filter=docs/callout-boxes.lua --highlight-style=docs/vscode-dark.theme -o /tmp/guide.html` produces a standalone HTML book with matching colored boxes and Dark+ code panels.

## A.3 Symbol & Notation Decoder

::: {.symbols}
**Visual Typographic Marks (bars, hats, waves, and brackets):**
This quick-reference table decodes every decoration (tilde, bar, hat, single/double vertical bars) and calculus/set symbol used in the guide so you never have to guess what a mark means.
:::

| Mark | Name | Plain-English Meaning |
| :--------- | :----------- | :-------------------------------------------- |
| $\tilde{\mathbf{x}},\ \tilde{\mathbf{w}}$ | Wave / tilde hat | **Homogeneous coordinates**: tack an extra `1` onto `(x, y)` to make `(x, y, 1)` so sliding and perspective fit in one $3\times 3$ matrix. |
| $\bar\phi,\ \bar z$ | Bar on top | Two meanings by context: (1) **average/mean** (e.g. $\bar\phi$ = midpoint latitude), or (2) **complex conjugate** ($\overline{x + iy} = x - iy$, flipping the $y$ sign). |
| $\hat{\mathbf{u}},\ \hat H$ | Pointy hat | **Unit / normalized**: $\hat{\mathbf{u}}$ is a direction arrow shrunk to length `1`; $\hat H$ is a temporary Hartley-normalized matrix. |
| $\lvert x\rvert,\ \lvert c\rvert$ | Single vertical bars | **Plain size**: magnitude of one number ($|-5| = 5$), or zoom factor of complex number $c = s e^{i\alpha}$. |
| $\lVert \mathbf{v}\rVert_2,\ \lVert \mathbf{q}\rVert_\infty$ | Double vertical bars | **Vector ruler**: $\lVert \mathbf{v}\rVert_2$ is ordinary crow-flies Pythagorean length; $\lVert \mathbf{q}\rVert_\infty = \max(|x|, |y|)$ is chessboard king's-move distance. |
| $\sim$ | Tilde | "Equal up to an overall scale factor" (used in homogeneous coordinates $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$). |
| $\approx$ | Wavy equals | "Approximately equal to." |
| $\in$ / $\mapsto$ | Set / arrow | "Is a member of" ($\in$) / "gets mapped or sent to" ($\mapsto$). |
| $\sum$ / $\iint$ | Sum / double integral | "Add all discrete items up" ($\sum$) / "add up across an entire 2D surface" ($\iint$). |
| $\partial$ | Curly *d* | **Partial derivative**: nudge just this one variable while freezing all other variables. |

| Symbol | Meaning |
| :------------------- | :--------------------------------------------- |
| $(x, y)$ | image pixel, $x$ right, $y$ down |
| $z = x - iy$ | pixel as a complex number with the $y$ axis flipped up |
| $\varphi, \lambda$ | latitude, longitude (degrees in code, radians in formulas) |
| $\gamma = \cos\bar\varphi$ | longitude compression at the map's mean latitude |
| $w = \gamma\lambda + i\varphi$ | ground position as a complex number (isotropic degrees) |
| $c, b$ | complex scale-rotation and translation of the similarity, $w = cz + b$ |
| $\arg c$ | compass rotation angle of complex factor $c$ |
| $\mathbf{H}$ | $3\times3$ homography (§7) or Hessian (§13), by context |
| $\sigma$ | blur scale (Part III) or per-axis GNSS error (Part V) |
| $\Delta$ | "change in" / difference between two points |
| $L^*, a^*, b^*, C^*, h$ | CIE Lab lightness, green–red, blue–yellow, chroma, hue |
| $\Delta E_{76}$ | Euclidean Lab colour distance |
| $W = L^* - 1.5\,C^*$ | whiteness (§10.4) |
| $R_{\mathrm{rel}}$ | CFAR-normalized ridge strength |
| $t^\star$ | clamped projection parameter on a segment |
| $\delta(u, v)$ | true shortest-path distance |
| $V,\ E,\ d_{\text{avg}}$ | graph vertex count, relationship count, and mean outgoing degree (§17) |
| $()-[:\texttt{REL}*1..d]->()$ | Cypher ASCII-art variable-length relationship pattern up to $d$ hops (§17) |
| `T`, `F`, `U` (`NULL`) | Kleene three-valued truth values in Cypher `WHERE` predicates (§20.1) |

## A.4 Glossary

- **Affine transform**: a 6-parameter 2D linear warp plus shift ($\mathbf{x}' = A\mathbf{x} + \mathbf{t}$) that preserves straight lines and parallelism while adding shear and unequal axis stretch (3 pins, §7.2).
- **Anchor / pin**: a pixel on the photo paired with its real-world GPS position.
- **Anisotropic**: stretched unequally along different directions (like a rubber band pulled sideways; opposite of *isotropic*).
- **Band**: a stroke of roughly constant width; a road or walkway on a map (§12).
- **Bayes' rule**: the conditional-probability formula updating the chance of a hidden cause (a truly vanished trail) given imperfect evidence (a CV miss, §26.2).
- **Bearing**: the map's rotation on screen, in degrees clockwise from north.
- **B-tree**: a balanced multi-way search tree used by relational databases to index table keys in $O(\log E)$ time (§17).
- **CEP**: circular error probable, the radius holding 50 % of 2D GPS fixes ($1.1774\,\sigma$, §21.1).
- **CFAR**: constant false-alarm rate; a Cold War radar technique dividing a detector's strength by its local neighbourhood average (§13.2).
- **Chamfer distance**: a fast integer-weighted approximation to Euclidean distance on a pixel grid (weights 3 orthogonal, 4 diagonal, within ±5.7 %, §14.1).
- **Chebyshev distance ($\|\mathbf{p} - \mathbf{q}\|_\infty$)**: the chessboard king's-move distance $\max(|\Delta x|, |\Delta y|)$ (Part II Toolkit, §H.1).
- **CIE $L^*a^*b^*$**: a perceptually uniform colour space separating lightness ($L^*$) from green–red ($a^*$) and blue–yellow ($b^*$) (§10.1).
- **Closing**: morphological dilation followed by erosion; seals pinholes and fuses dashed strokes (§14.2).
- **C/N₀**: carrier-to-noise density of a satellite radio signal, measured in dB-Hz (§21.2).
- **Condition number ($\kappa$)**: ratio of a matrix's largest stretch to its smallest stretch; measures sensitivity to rounding and tap noise (§6, §7.3).
- **Conformal**: angle-preserving; tiny circles on the ground remain circles on the map (Part II Toolkit, §5.1, §8.4).
- **Convolution**: sliding a small grid of weights (a *kernel*) over an image, multiplying and summing neighbours to blur or measure curvature (Part III Toolkit).
- **Dead end**: a path node connected to only one edge (degree 1).
- **Dijkstra's algorithm**: greedy shortest-path search using a min-heap; guaranteed optimal when all edge weights are non-negative (§19.1).
- **DLT (Direct Linear Transform)**: solving a $3\times 3$ homography from 4+ pin pairs by stacking linear equations $A\mathbf{h} = \mathbf{0}$ (§7.3).
- **Eigenvalue / eigenvector**: a matrix's special stretch directions ($\mathbf{v}$) and stretch factors ($\lambda$); for the Hessian, they measure curvature across vs. along a trail (§13.1).
- **Euclidean distance ($\|\mathbf{p} - \mathbf{q}\|_2$)**: ordinary straight-line crow-flies length $\sqrt{\Delta x^2 + \Delta y^2}$.
- **GSD**: ground sample distance, real-world metres per photo pixel.
- **Hartley normalization**: shifting points to $(0, 0)$ and scaling mean radius to $\sqrt{2}$ before running DLT so condition numbers stay tame (§7.3).
- **Hausdorff distance**: the single worst-case distance between two shapes; brittle to a single outlier detour (§26.1).
- **Haversine**: great-circle spherical distance formula on a round Earth (§8.3).
- **HDOP**: Horizontal Dilution of Precision; how satellite sky geometry amplifies horizontal GPS noise (Part V Toolkit).
- **Hessian matrix ($\mathbf{H}_\sigma$)**: the $2\times 2$ matrix of second partial derivatives measuring local ridge vs. blob curvature (§13.1).
- **Homogeneous coordinates ($\tilde{\mathbf{x}}$)**: appending `1` to $(x, y)$ to form $(x, y, 1)$ so translation and perspective division fit in one $3\times 3$ matrix (§7.3).
- **Homography**: an 8-DOF $3\times 3$ projective warp mapping a flat plane seen by an angled camera (§7.3).
- **Hysteresis thresholding**: using a strict seed threshold plus a generous connected-growth threshold so trails survive shadows without background noise (§12.2).
- **Idempotent**: safe to repeat without duplicating work or changing the outcome (Part VI Toolkit, §25).
- **Index-free adjacency**: native graph storage where each node holds direct pointers to its incident relationships, giving $O(k \cdot d_{\text{avg}})$ traversal independent of total database size (§17).
- **Jacobian matrix ($J_f$)**: the $2\times 2$ matrix of first partial derivatives of a 2D map; its determinant measures area stretch and catches fold-overs (§7.4).
- **Junction**: a path node where three or more edges meet, or a POI split point.
- **Kleene three-valued logic ($K_3$)**: truth algebra with `TRUE`, `FALSE`, and `NULL` ("unknown") used by SQL and Cypher; `WHERE` drops both `FALSE` and `NULL`, requiring `coalesce(...)` on optional properties (§20.1).
- **Kruskal's algorithm**: greedy minimum-spanning-forest algorithm using Union–Find to reconnect broken trail islands without creating cycles (§15.3).
- **Manhattan distance ($\|\mathbf{p} - \mathbf{q}\|_1$)**: city-block taxi distance $|\Delta x| + |\Delta y|$.
- **Map view**: the original signboard photo displayed with live GPS, paths, and routes aligned directly on the artwork (§9.6).
- **Medial axis**: the centre spine of a thick stroke—the ridge of its distance transform (§14.1).
- **Morphology**: shape-based pixel operations (erosion, dilation, opening, closing, thinning; §14).
- **Opening**: morphological erosion followed by dilation; erases skinny text whiskers while preserving wide roads (§14.2).
- **Otsu's method**: automatic histogram cut maximizing between-class variance to separate ink from paper (§10.3).
- **POI**: point of interest, a named place on the map (lodge, toilet, lift station).
- **Procrustes problem**: closed-form least-squares fit of a rigid similarity across $n$ point pairs (§5).
- **Ramer–Douglas–Peucker (RDP)**: recursive polyline simplifier keeping vertices farther than $\varepsilon$ from each chord (§14.5).
- **Rayleigh distribution**: probability distribution of radial distance $\sqrt{e^2 + n^2}$ for two independent normal errors (§21.1).
- **Rectification**: warping an oblique or hand-drawn signboard photo onto a flat north-up metric ground plane (§7).
- **Similarity transform**: slide, spin, and uniform zoom (4 DOF, solved in one complex division from 2 pins; §5).
- **Snap**: attach a place or GPS position perpendicularly to the nearest point of a path (§18).
- **Standalone scan**: the on-device JavaScript pipeline that runs with zero server connectivity (§22.3).
- **Tangent plane**: a flat local map sheet resting against the curved Earth at one central latitude/longitude (§4, §8.2).
- **Thin-plate spline (TPS)**: minimum-bending-energy rubber-sheet interpolant ($U(r) = r^2\ln r$) passing exactly through every control pin (§7.4).
- **Trail isomorphism**: openCypher's pattern-matching rule forbidding the same relationship ID from appearing twice in one matched path, while still permitting vertices (and separate `-rev` twins) to repeat (§17).
- **Union–Find (Disjoint Set)**: near-$O(1)$ club-membership tracker used by Kruskal's algorithm to detect cycles (§15.3).
- **VLM**: vision-language model; reads text labels, pictograms, and ski run badges (§16).
- **WAL (Write-Ahead Log)**: append-only commit log embedded inside `trailgraph.rl` ensuring crash-safe ACID durability until folded into pages by `checkpoint()` (§17.6).
- **Zhang–Suen thinning**: two-sub-iteration parallel skeletonization algorithm used on the phone (§14.3).

## A.5 Hall of Pioneers: Chronological Portrait & Concept Index

Every idea inside TrailGraph stands on centuries of human curiosity. Here is every historical pioneer profiled in this guide—alongside the modern computer-vision and geodesy researchers whose papers complete the pipeline:

| Pioneer | Years | Key Contribution in TrailGraph | Chapter | Portrait Plate |
| :--------------- | :------- | :----------------------- | :------ | :-------------- |
| **Leon Battista Alberti** | 1404–1472 | Perspective veil $\to$ $3\times 3$ homography | §7.3 | `portraits/alberti.png` |
| **Gerardus Mercator** | 1512–1594 | Conformal projection $\to$ Web Mercator / Leaflet | §8 | `portraits/mercator.png` |
| **Sir Isaac Newton** | 1643–1727 | Tangent-line root finding $\to$ 2D spline inversion | §7.4 | `portraits/newton.png` |
| **Brook Taylor** | 1685–1731 | Taylor series $\to$ tangent-plane residual proof | §8.2 | `portraits/taylor.png` |
| **Thomas Bayes** | 1701–1761 | Bayes' rule $\to$ OSM false-alarm protection | §26.2 | `portraits/bayes.png` |
| **Leonhard Euler** | 1707–1783 | Seven Bridges of Königsberg $\to$ graph theory & trails | §17 | `portraits/euler.png` |
| **Caspar Wessel** | 1745–1818 | Complex numbers as 2D map spinners (`pixel_to_gps`) | §5.1 | `portraits/wessel.png` |
| **Carl Friedrich Gauss** | 1777–1855 | Gaussian blur pyramid, least squares & geodesy | §13.1 | `portraits/gauss.png` |
| **Carl Gustav Jacob Jacobi** | 1804–1851 | Jacobian matrix & fold-over determinant check | §7.4 | `portraits/jacobi.png` |
| **Otto Hesse** | 1811–1874 | Hessian curvature matrix for multi-scale ridges | §13.1 | `portraits/hesse.png` |
| **Pafnuty Chebyshev** | 1821–1894 | Chess-king $L_\infty$ distance & worst-case bounds | Part II | `portraits/chebyshev.png` |
| **Lord Rayleigh** | 1842–1919 | 2D Rayleigh distribution & GPS confidence circles | §21.1 | `portraits/rayleigh.png` |
| **Felix Hausdorff** | 1868–1942 | Hausdorff set distance vs. outlier-safe coverage | §26.1 | `portraits/hausdorff.png` |
| **Edgar F. Codd** | 1923–2003 | Relational model, declarative queries & 3-valued `NULL` | §17.2 | `portraits/codd.png` |
| **Joseph Kruskal** | 1928–2010 | Greedy minimum spanning forest for gap bridging | §15.3 | `portraits/kruskal.png` |
| **Edsger Wybe Dijkstra** | 1930–2002 | Shortest-path routing & pixel-gap search | §19.1 | `portraits/dijkstra.png` |

**Modern Vision & Cartography Pioneers Cited in the Text:**
- **Urs Ramer (1972) & David Douglas / Thomas Peucker (1973)**: polyline simplification (RDP, §14.5).
- **Nobuyuki Otsu (1979)**: automatic between-class-variance ink thresholding (§10.3).
- **T. Y. Zhang & C. Y. Suen (1984)**: two-pass parallel thinning (§14.3).
- **Gunilla Borgefors (1986)**: chamfer 3-4 distance weights (§14.1).
- **Fred Bookstein (1989)**: thin-plate splines for biological & map warps (§7.4).
- **Shinji Umeyama (1991)**: closed-form similarity Procrustes estimator (§5).
- **Richard Hartley (1997)**: isotropic point normalization for DLT homographies (§7.3).
- **Tony Lindeberg (1998)**: $\sigma^2$ scale-normalized ridge detection (§13.1).

## A.6 Interactive Julia Notebooks (`notebooks/`)

To explore every equation, vision filter, RelateDB Cypher query, and GNSS error circle interactively, the repository ships a self-contained four-notebook [Pluto.jl](https://plutojl.org/) curriculum in `notebooks/` pinned by `notebooks/Project.toml`:

| Notebook | Guide Parts & Chapters | Highlights |
| :-------------------------------------------- | :--------------------------- | :-------------------------------------------------------------------------------------------------------- |
| `notebooks/01_geometry_and_rectification.jl` | Part II (§4–§9) | Complex similarity & lever $M(t)$, 4-rung ladder & 2D Newton on `maps/togakushi_ski.png`, WGS84 $N/M$ & pinch-rotate |
| `notebooks/02_computer_vision_pipeline.jl` | Part III (§10–§16) | CIE $L^*a^*b^*$ ramp, Otsu & Tokyo White-Road Rule on `maps/tokyo.jpg`, 6-scale Hessian + CFAR, EDT, thinning, RDP & Kruskal bridging |
| `notebooks/03_graphs_cypher_and_routing.jl` | Part IV & VI (§17–§20, §24–§26) | Live RelateDB Cypher sandbox on `/tmp/` copy of `demo/trailgraph-20261211-1333.rl`, $b^d$ explosion, `UNWIND` vs. `WHERE IN`, snapping, Kleene `NULL`, OSM coverage & Bayes |
| `notebooks/04_gnss_and_uncertainty.jl` | Part V (§21) | 2D Rayleigh dartboard ($1\sigma$/CEP/68%/95%), cliff-occluded HDOP skyplot & ellipse, $0.5\text{ m/s}$ + $20\text{ s}$ heading hold |

Launch the interactive browser UI from the repository root:

```bash
julia --project=notebooks -e 'using Pkg; Pkg.instantiate()'
julia --project=notebooks -e 'using Pluto; Pluto.run()'
```

Or run the headless end-to-end verification test across all four notebooks:

```bash
GKSwstype=100 julia --project=notebooks notebooks/verify_notebooks.jl
```
