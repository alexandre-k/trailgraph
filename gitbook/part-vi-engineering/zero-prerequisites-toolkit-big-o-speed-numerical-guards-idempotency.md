# Zero-Prerequisites Toolkit: Big-O Speed, Numerical Guards & Idempotency

Before we inspect the server, APIs, offline bundles, and OpenStreetMap merge, let's unpack three everyday engineering ideas that keep a math pipeline from crashing on a cold mountainside:

{% hint style="info" %}
**Core Concept: Big-O Notation, Numerical Guards & Idempotency.**
- **Big-O notation ($O(1)$, $O(n)$, $O(n \log n)$, $O(n^2)$)**: a rough speedometer showing how runtime grows when your map gets bigger:
  - $O(1)$ (*constant*): same time whether the map has 10 trails or 10 million (e.g. a box-blur running sum or a hash-table lookup).
  - $O(n)$ (*linear*): double the pixels $\implies$ double the work.
  - $O(n \log n)$ (*linearithmic*): almost linear—sorting $1\,000$ bridges takes $\approx 10\,000$ comparisons instead of $1\,000\,000$.
  - $O(n^2)$ (*quadratic*): checking every point against every other point—fine for 100 items, fatal for 1,000,000!
- **Numerical guard**: a tiny safety fence (like `.max(1e-4)` or `if len_sq < 1e-9`) preventing `0 / 0 = NaN` or `Infinity` when real-world data hits an ugly corner case.
- **Idempotent** (Latin *idem* "same", *potens* "power"): an action you can run twice—or ten times—and get the **exact same result** as running it once (like pressing an elevator call button, or importing the same `.trailgraph.json` share bundle twice!).
{% endhint %}
