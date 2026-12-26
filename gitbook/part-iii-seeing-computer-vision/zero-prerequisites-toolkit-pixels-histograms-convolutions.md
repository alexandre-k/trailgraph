# Zero-Prerequisites Toolkit: Pixels, Histograms & Convolutions

Before we ask a computer to spot ski slopes and footpaths in a photo, let's unpack three bedrock ideas of computer vision from scratch—no signal-processing background required!

{% hint style="info" %}
**Core Concept: What a Photo Really Looks Like to a Computer.**
To your eyes, a signboard photo shows green runs, orange lifts, and white snow. To Rust and JavaScript, a photo is just a giant 2D spreadsheet of integers from `0` to `255`—three numbers `(R, G, B)` per cell! Three tools turn that giant spreadsheet into geometry:
1. **Histogram**: tally how many pixels fall into each brightness or colour bucket (like sorting coins by size into 256 jars). A map of dark ink on light paper produces a two-humped histogram (one mountain of paper pixels, one smaller hill of ink pixels).
2. **Convolution (the sliding stamp)**: slide a small grid of weights—called a **kernel**—over every pixel, multiply matching neighbours by the kernel's weights, and add them up!
   - A flat kernel where every weight is `1/9` averages a $3\times 3$ patch (**blurring** out camera noise).
   - A kernel like `[1, -2, 1]` measures how much the centre pixel sticks up above its left and right neighbours (**second derivative**, spotting bright ridges!).
3. **Binary mask**: a yes/no (`true`/`false`) grid of the exact same size as the photo: `true` means *"this pixel looks like trail ink"*, `false` means *"background."*
{% endhint %}

```text
  Tiny 1D convolution with ridge kernel [1, -2, 1]:
    Flat snow:   [ 90, 90, 90 ] -> 1(90) - 2(90) + 1(90) =    0 (flat!)
    Bright line: [ 40, 90, 40 ] -> 1(40) - 2(90) + 1(40) = -100 (RIDGE!)
    Dark ink:    [ 90, 30, 90 ] -> 1(90) - 2(30) + 1(90) = +120 (RIDGE!)
```

The vision pipeline turns pixels into a graph. On the server it is `process_map_image` in `src/lib.rs`: decode and shrink to the work image, find the map artwork, compute *evidence* (where are the paths?), trace it into a skeleton graph, classify each edge's style, bridge gaps, then merge POIs and transpose to GPS. On the phone without a server, `web/js/map-analysis.js` and `skeleton-graph.js` run a reduced copy of the same steps.

![The CV pipeline on a synthetic park signboard: (1) the photo; (2) the map artwork mask (fill chroma, closing, holes filled; title and table excluded); (3) the binary walkway mask; (4) the Zhang–Suen skeleton; (5) the graph after RDP simplification, with POIs snapped perpendicularly and a Dijkstra route from Gate to Cafe.](../assets/cv_pipeline.png)
