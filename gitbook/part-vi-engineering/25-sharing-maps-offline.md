# 25. Sharing maps offline

A map can be exported as a **`.trailgraph.json` bundle** (`GET /api/maps/{id}/export`, or all maps at once): the `:MapRecord` with its bounds and `transform_json`, every junction, POI and edge, the stored image as base64 (unless `?image=false`) and, for a rectified map, the original photo and its model. The bundle is plain JSON, so it travels by any means: LocalSend, a messaging app, a USB stick.

The whole database can also leave the phone as a file: *Whole database* → *Share / Save trailgraph.rl* in the Export sheet calls **`GET /api/database/export`**, which returns a consistent copy of `trailgraph.rl` (every map, junction, POI and edge, and each map's photos from `maps/` as `:MapImage` nodes). The server holds the live file open for writing, so it checkpoints, copies the bundle and republishes the copy with `Database::clone` before sending it. The result is a backup, a way to move every map with its photos to another device, or something to inspect with RelateDB tools.

A `.rl` file comes back in through the same Import tab: *Choose File* recognises it (by its `.rl` name, or because it does not start like JSON) and posts its bytes to **`POST /api/database/import`**. The server loads the upload in memory, deletes the uploaded file, and merges every map with the same rules as a bundle import below, so restoring a backup twice adds nothing the second time. Photos in the file come back with their maps; for a map without one (a file from an older version), an image still in `maps/` on this device is attached again, otherwise the map shows on the satellite view. On the browser-storage site, History → *Import .rl* does the same for the maps kept in the browser.

**Import is merge-only** (`POST /api/maps/import`, 160 MiB body limit): a map whose id already exists is skipped, a new one is inserted with its nodes and edges, and an image is written only where none exists. Importing the same bundle twice therefore adds nothing the second time; import is **idempotent**, so a group can pass bundles around freely without creating duplicates. The reply lists per-map summaries and totals.

![Offline map sharing: `.trailgraph.json` bundles and the merge-only import. A second import of the same bundle adds nothing.](../assets/share_merge.png)

{% hint style="warning" %}
**Chapters 22–25 Workshop — Complexity, Offline Sharing & Embedded Servers! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** Match each TrailGraph operation to its Big-O complexity ($O(1)$, $O(n)$, $O(n\log n)$, or $O(n^2)$): (a) one pixel update in a box-blur sliding sum, (b) sorting $n$ Kruskal candidate bridges, (c) naive all-pairs checking of $n$ trail samples against $n$ OSM segments without `SegmentIndex`.
- **Level 2 — Field Practice (Intermediate):** Mai AirDrops `togakushi.trailgraph.json` to Kenji. Kenji imports it, adds `"Secret Powder Stash"`, and accidentally imports the bundle a *second* time. Explain why zero ski-run edges are duplicated and why `"Secret Powder Stash"` survives untouched!
- **Level 3 — Deep Dive (Difficult):** Suppose a map has `10,000` pixels on a tiny icon and you accidentally remove the `.max(1e-4)` guard on `longitude_scale` (`cos(meanLat)`). At the North Pole ($\bar\phi = 90^\circ$), what happens inside `AffineTransform::apply` when dividing `(world.0 + translation.0) / self.longitude_scale`—and what happens when `serde_json` tries to serialize `NaN` or `Infinity` into the HTTP response?
{% endhint %}

{% hint style="success" %}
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
{% endhint %}
