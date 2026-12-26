# Zero-Prerequisites Toolkit: Satellites, Light-Speed Clocks & Trilateration

Before we decode accuracy circles, let's see how a tiny chip inside your phone knows where you stand on planet Earth without any cell tower or Wi-Fi!

{% hint style="info" %}
**Core Concept: GNSS Trilateration & Dilution of Precision (HDOP).**
Roughly 20,200 km above your head, dozens of satellites (GPS, Galileo, GLONASS, BeiDou, QZSS) constantly broadcast one tiny radio message: *"I am satellite #14, I am at position $(X, Y, Z)$, and the exact atomic-clock time right now is $t$."*
- Your phone checks how long the radio wave took to arrive and multiplies by the **speed of light** ($c \approx 300\,000\text{ km/s}$, or **$30\text{ cm}$ per nanosecond**!) to get its distance $r$ to each satellite.
- One satellite puts you on a giant sphere; intersecting **4 satellites** nails down your 3D position $(x, y, z)$ *plus* your phone's cheap wristwatch clock error!
- **Why mountains and city canyons hurt**: every range measurement has a few metres of radio noise. When satellites are spread all around the sky, their noisy bands cross near $90^\circ$ into a tight bullseye (**low HDOP**). When a cliff blocks half the sky, the remaining satellites bunch together and their bands cross at shallow angles, smearing your fix into a wide oval (**high HDOP**)!
{% endhint %}

![GNSS trilateration & satellite geometry: (Left) Under open sky, satellites spread around the horizon intersect at sharp angles for a tight green bullseye. (Right) Beside a mountain cliff or tall buildings, satellites bunch on one side and their noisy range bands smear sideways into a wide uncertainty oval.](../assets/concept_gnss_trilateration.png)
