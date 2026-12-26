# 3. A day on the mountain: one scan, end to end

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

{% hint style="warning" %}
**Pattern-Interrupt Challenge #3 — The Cold-Mountain Pipeline Audit**
Look at Mai's Togakushi scan in Chapter 3: the phone spends ~180 seconds on classical computer vision and ~150 seconds waiting for VLM label strips, totaling ~330 seconds.
1. If a browser's default HTTP request timeout is 120 seconds, what happens if `POST /api/maps` blocks until the entire scan finishes?
2. How does returning HTTP `202 Accepted` with a job ID and polling `GET /api/jobs/{id}` every 2 seconds solve the problem—and how many status polls happen during a 330-second scan?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. At the 120-second mark, the browser or Android WebView slams the phone down with a network timeout error—even though the Rust server is happily halfway through the scan! The user sees a failure screen and taps *Scan* again, queuing a second 5-minute scan on top of the first.
2. With `202 Accepted` (RFC 7240 `Prefer: respond-async`, §22.4), `POST /api/maps` finishes in milliseconds and hands back `{"job_id": "..."}`. Each `GET /api/jobs/{id}` poll takes a few milliseconds and stays well under any timeout. Over 330 seconds, polling every 2 seconds makes $330 / 2 = \mathbf{165}$ lightweight status checks (and displays live progress phases so Mai knows the phone hasn't frozen!).
{% endhint %}
