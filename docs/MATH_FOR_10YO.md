# How TrailGraph Turns a Photo Map into GPS Directions (For 10-Year-Olds!)

Imagine you took a picture of a big ski resort sign or a park signboard on a hike. Your phone knows *where you are standing* on Earth (GPS), and the sign shows all the trails, lifts, and lodges — **but the photo has no idea where Earth is**, and your phone doesn't know which pixels on the photo are trails!

TrailGraph uses a handful of smart geometry and detective tricks to turn that flat picture into a live GPS map. Let's walk through all six tricks one by one.

---

## Trick 1: Pinning & Stretching the Photo Like a Rubber Sticker

Have you ever stretched a sticker to make two dots match two spots on a globe?

```text
  Photo Sticker (Pixels)              Real Earth (GPS)
  +-------------------+               +----------------------+
  |   * Pin 1         |   stretch,    |     * GPS 1 (Base)   |
  |        \          |   rotate,     |        \             |
  |         \         |   & slide!    |         \            |
  |          * Pin 2  |  ==========>  |          * GPS 2     |
  +-------------------+               +----------------------+
```

- If you drop **Pin 1** on the Lodge in the photo and tell TrailGraph *"that's where this lodge sits in real life"*, and drop **Pin 2** on a Lift Top and give its real GPS spot, TrailGraph draws an imaginary arrow from Pin 1 to Pin 2 on the photo, and another arrow between the two real GPS spots.
- Comparing those two arrows tells the computer three numbers at once:
  1. **How big to stretch or shrink** the photo.
  2. **Which way to turn (rotate)** it so North on the photo matches real North.
  3. **Where to slide** the whole sheet over Earth.
- Once those three things are locked in, *every single pixel* on the photo immediately gets its own real latitude and longitude!

---

## Trick 2: Seeing Colors Like Human Eyes (Not Red-Green-Blue Lamps)

Screens mix Red, Green, and Blue light (`RGB`), which confuses computers when a bright white cloud shadow turns blue or a green ski run sits next to grey rock.

So TrailGraph switches to a color system called **CIE Lab** (like sorting LEGO bricks into three labeled bins):

```text
  L*  -->  How BRIGHT is it?        (0 = Pitch Black ... 100 = Bright Snow)
  a*  -->  GREEN  <--- 0 --->  RED
  b*  -->  BLUE   <--- 0 --->  YELLOW
```

Why is this awesome on a ski map?
- **White snow** has high brightness (`L*` near 90) and almost zero color (`a*` and `b*` near 0).
- **Pine trees in winter** look dark and bluish, so they sit in the negative-`b*` (blue) bin with choppy black-and-white stripes everywhere.
- **Beginner slopes (lime green)**, **intermediate runs (bright red or blue)**, and **orange lifts** pop out clearly from the snow and rock background!

---

## Trick 3: Finding "Ridges" Like Running Your Finger Over a Bump Map

Imagine tracing every trail on a wooden board in the dark with your eyes closed:
- Flat open snow feels **smooth in every direction**.
- Standing on a road or ski trail feels like standing on top of a **long, narrow speed bump (a ridge)**: if you step sideways off the trail, the brightness/color drops sharply, while walking *along* the trail stays steady!

```text
   Cross-section across a trail:

   Bright Trail  ->    /\     <-- Peak! High curvature across, flat along the line
   Snow / Field  -> __/  \__
```

TrailGraph runs a magnifying glass over the image at **six different sizes** (tiny 1-pixel pencil lines all the way up to 12-pixel highway ribbons) so both skinny dashed paths and wide green slopes light up as bright ridges.

Meanwhile, snowy pine forests feel like sandpaper (lots of tiny random bumps pointing every which way!), while real trails are smooth and point in one steady direction for a long distance. That lets TrailGraph spot pine tree patches and ignore them.

---

## Trick 4: Shrinking Fat Painted Slopes Down to a Single String

Wide beginner ski runs on a trail map are often painted as **thick green ribbons** — 20 pixels wide! If a naive detector only traced edges, it would trace **two rails** (the left bank and the right bank) instead of one trail down the middle!

TrailGraph avoids double-rails using a **Distance Game**:

```text
  Green Slope Blob           Distance from Snow Edge        Center String!
  ################              1 1 1 1 1 1 1 1
  ################   ====>      1 2 2 2 2 2 2 1   ====>    ================
  ################              1 1 1 1 1 1 1 1
```

1. Every pixel inside the green blob counts how many steps away the nearest white-snow border is (`1, 2, 3, ...`).
2. Pixels touching the outer border (`distance <= 2`) are quieted down so the twin outer edges don't win.
3. The center pixels with the **biggest distance numbers** form the **spine (medial axis)** right down the middle of the slope!
4. Then TrailGraph gently peels away outside layers—checking that it never breaks a loop or cuts a road in two—until every road, slope, and lift is a neat **1-pixel-wide string**, and converts sharp zigzags into clean straight segments joined at **Junction dots**.

---

## Trick 5: Jumping Over Text Labels (Without Jumping Between the Wrong Trails!)

On printed maps, words and number circles like `"21"`, `"19"`, or `"Park Blvd"` are stamped right across trails, cutting one trail into two broken pieces! Also, **dashed orange ski lifts** (`- - - - -`) look like little separate dashes at first.

TrailGraph fixes broken trails like a smart bridge builder:
1. For **orange dashed lifts**, it inflates small orange dashes just enough (like dripping warm candle wax between dashes) so nearby dashes fuse into one lift line before tracing.
2. For remaining gaps, dead ends search outward like **ripples in water**, paying a tiny toll per step:
   - Walking over a **detected letter or number badge** is super cheap!
   - Walking inside a **colored slope** toward its middle spine is also cheap!
   - Walking over **empty blank snow** is expensive!
3. **Rule of thumb:** A green beginner slope can only jump a gap to meet another green piece heading the same way (never across snow to a parallel red run!), *unless* a side trail drives straight into a wide slope at a **T-intersection**.

---

## Trick 6: Snapping Places ("POIs") & Finding the Shortest Walk

Finally, TrailGraph reads place pins (Points of Interest, or **POIs**, like `"Gondola Base"` or `"Upper Bowl 13"`), drops each pin onto Earth's GPS grid, and connects it to the trail network:

```text
  Before snapping:    ========[ Edge 0 ]========          (POI floating 8m off trail)

  Drop a line & split Edge 0 at the closest spot:
                      =====[a]====(Split Junction)=====[b]=====
                                        ^
                                        |  [:SNAPPED_TO]
                                      (POI)
```

Why split the trail into two halves (`a -> Split Junction` and `Split Junction -> b`)?
Because now the POI isn't floating beside the road—it's actually **plugged into the road network**!

From there, TrailGraph asks **Dijkstra's algorithm** (and **RelateDB Cypher `shortestPath`**):
*"Starting at Lodge A, keep visiting whichever nearby junction has the smallest total distance so far until we reach Ski Run B!"*

And that's how a folded paper sign becomes turn-by-turn GPS directions on your phone!
