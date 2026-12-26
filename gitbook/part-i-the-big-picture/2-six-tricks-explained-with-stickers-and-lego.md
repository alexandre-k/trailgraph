# 2. Six tricks, explained with stickers and LEGO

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

{% hint style="warning" %}
**Pattern-Interrupt Challenge #2 — The 60-Second Mental Experiment!**
Look back at the six tricks in Chapter 2. Imagine you are designing TrailGraph from scratch and a teammate proposes two "clever shortcuts":
- **Shortcut A**: *"Skip Trick 4 (peeling wide green slopes to a 1-pixel spine). Just trace the outline of the green blob and route along it!"*
- **Shortcut B**: *"Skip Trick 6's edge split. Leave the toilet POI floating 8 m off the trail and just draw a straight dotted line to the trail's far endpoint."*
What goes hilariously wrong with each shortcut?
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
- **Why Shortcut A fails**: Tracing the *outline* of a 20-pixel-wide ski slope produces **two parallel railroad tracks** (the left bank and the right bank) with an empty gap down the middle. Worse, where two wide slopes meet at a crossroads, their outlines form a giant ring instead of a clean 4-way junction dot, confusing the router into thinking a single slope is a divided highway!
- **Why Shortcut B fails**: Suppose a trail is 400 m long from Junction A to Junction B, and the toilet sits right next to the midpoint (200 m from A, 8 m off the trail). If you connect the toilet only to the far endpoint B instead of splitting the edge at the closest perpendicular foot, a hiker standing near A would be told to walk **400 m past the toilet** to Junction B and then double back **200 m** to the toilet—a 600 m hike for a 208 m walk! Splitting the edge plugs the toilet in right where it sits.
{% endhint %}
