# 1. What TrailGraph does

You are standing at a trailhead in front of a wooden signboard. It shows the trails, the lifts, the lodge, the toilets. Your phone knows where *you* are, within a few metres, from satellites. The signboard knows where *everything else* is, but only as paint. Neither knows about the other.

TrailGraph introduces them. You photograph the board and drop two pins: "this lodge on the photo is *here* on Earth" and "this lift top is *there*". From then on, every pixel of the photo has a latitude and longitude. The app finds the trails in the photo, turns them into a network of junctions and segments, reads the place names, and plugs each place into the network. Tap "Toilet" and it draws the shortest walk from your blue arrow to the nearest one, over the paths painted on the board.

![TrailGraph's topology: one Rust backend that runs embedded in the Android app or on a machine on the local network; the web front end talks to it over HTTP; a vision-language model (VLM) is optional.](../assets/architecture.png)

> **The Big Picture.** Four jobs, in order. (1) *Pin*: two taps tie the photo to the planet. (2) *See*: find the painted paths and turn them into a network of dots and lines. (3) *Read*: find the place names and put each place on the nearest path. (4) *Route*: from where you stand, follow the network to where you want to go. Everything else in this guide is a detail of one of those four.

> **Under the Hood.** The same Rust program (`src/main.rs` → `server::build_router`) is the backend everywhere. On Android it is cross-compiled and packaged inside the APK as `libtrailgraph_server.so`, started by `EmbeddedServer.java` on `127.0.0.1`; on a desktop it serves `web/` to any browser on the network. The front end is plain ES modules under `web/js/` with `main.js` as the entry point; Leaflet draws the map. Maps, junctions, places and paths live in **RelateDB**, an embedded property-graph database queried in Cypher, in one file, `trailgraph.rl`. When no server answers, the phone can still do steps 1–4 on its own in JavaScript (the *standalone scan*, §22.3).

{% hint style="info" %}
**Zero-Prerequisites Vocabulary Check (Chapter 1).**
Before we go one step further, let's unpack six everyday computing words you just met:
- **Pixel** (short for *picture element*): one tiny coloured square dot in a digital photo. A `4032 × 3024` phone photo is a giant mosaic of over 12 million dots arranged in rows and columns.
- **Latitude & Longitude**: Earth's two-number address. *Latitude* ($\phi$) counts degrees north/south of the equator ($0^\circ$ at the equator, $+90^\circ$ at the North Pole). *Longitude* ($\lambda$) counts degrees east/west of Greenwich, London ($+139.98^\circ$ in Tokyo).
- **Graph** (in computer science, *not* a bar chart!): a collection of dots (**nodes** or **vertices**, like trail junctions and lodges) joined by lines (**edges**, like paths and ski lifts).
- **HTTP & JSON**: *HTTP* is the polite question-and-answer protocol browsers use (`GET /api/route`, `POST /api/maps`); *JSON* is a plain-text way of writing labelled lists and dictionaries like `{"lat": 35.71, "lon": 139.97}`.
- **Embedded server (`127.0.0.1`)**: `127.0.0.1` is a special internet address that always means *"talk to yourself."* On Android, TrailGraph runs its Rust server *inside the phone itself*, so the web interface can talk to it even with airplane mode on!
{% endhint %}

{% hint style="info" %}
**There are No Dumb Questions (Chapter 1)**

**Q: Wait—why not just look at the signboard photo in my phone's gallery? Why do we need math at all?**
**A:** A photo in your gallery has *no idea where you are standing*. You can pinch-zoom it, sure, but you can't see your live blue GPS arrow walking along the painted trails, and you can't ask *"which way to the nearest open toilet?"* Turning paint into coordinates is what introduces the signboard to your GPS chip.

**Q: Why on earth does the phone run a "web server" inside itself (`127.0.0.1`)? Doesn't a server require the internet?**
**A:** Nope! A "server" is just a program that listens for HTTP questions and sends back JSON answers. Running the exact same Rust server *locally* on `127.0.0.1` inside the Android app means TrailGraph needs zero cell reception on the mountain—and we only have to write and test the core routing/CV brain *once* for desktop, server, and phone!
{% endhint %}

{% hint style="warning" %}
**Chapter 1–3 Workshop — Sharpen Your Pencil! (3-Tier Ladder)**

- **Level 1 — Warm-Up (Simple):** You photograph a park signboard at `4000 × 3000` pixels. TrailGraph shrinks the longer side to `1280` pixels to create the "work image" before running computer vision. Keeping the same aspect ratio, what are the width and height of the work image?
- **Level 2 — Field Practice (Intermediate):** How many *times fewer* pixels does the computer-vision pipeline inspect on that `1280 × 960` work image compared to the raw `4000 × 3000` photo? And during a 330-second scan where the app polls `GET /api/jobs/{id}` every 2 seconds, how many status polls happen?
- **Level 3 — Deep Dive (Difficult):** A teammate proposes two "clever shortcuts": (A) skip peeling wide green ski slopes down to a 1-pixel spine and just route along the green blob's outer border; (B) skip splitting a 400 m trail edge when snapping a toilet sitting 8 m off its midpoint, and connect the toilet straight to the trail's far endpoint instead. Diagnose *exact* failure modes for both shortcuts!
{% endhint %}

{% hint style="success" %}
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
{% endhint %}
