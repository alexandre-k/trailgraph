# Pixel-to-GPS similarity transform

This document describes the exact mathematical model implemented by
`pixel_to_gps` and `AffineTransform::apply` in
`src/graph/types_and_helpers.rs`.

## 1. Coordinate spaces

**Image pixel space** $(x, y)$:

- Origin at the **top-left** corner of the map photo.
- $x$ increases to the right.
- $y$ increases **downward** (standard image / canvas convention).

**Local tangent-plane GPS space** $(\mathrm{lat}, \mathrm{lon})$:

- Latitude in decimal degrees (positive north).
- Longitude in decimal degrees (positive east).
- For the short distances typical of a park / ski / trail board, a flat
  local chart is an excellent approximation.

Because image $y$ points down while geographic north points "up" on a
usual map, the implementation works with a **flipped** pixel coordinate

$$
p = x - i\, y
$$

so that positive imaginary direction in the complex plane aligns with
north after the transform.

## 2. Equirectangular / cosine-latitude scaling

One degree of latitude is approximately constant ($\approx 111\,320\,\mathrm{m}$).
One degree of longitude shrinks by $\cos\phi$:

$$
1^\circ \mathrm{lon} \approx 111\,320 \cdot \cos\phi \;\mathrm{m}.
$$

To make the local chart **isotropic in degree units**, longitude is scaled
by the cosine of the mean latitude of the two anchors:

$$
\bar\phi = \frac{\mathrm{lat}_1 + \mathrm{lat}_2}{2},
\qquad
\lambda' = \mathrm{lon} \cdot \cos\bar\phi.
$$

World coordinates used inside the transform are therefore the complex
numbers

$$
w = \lambda' + i\,\mathrm{lat} = (\mathrm{lon}\cos\bar\phi) + i\,\mathrm{lat}.
$$

After the similarity is applied, the inverse scaling
$\mathrm{lon} = \lambda' / \cos\bar\phi$ restores ordinary longitude.

## 3. 2D similarity via complex numbers

A similarity (uniform scale + rotation + translation) is multiplication
by a complex factor $s\,e^{i\theta}$ followed by a translation $t$:

$$
w = (s\,e^{i\theta})\, p + t.
$$

### Solving for scale-and-rotation and translation

Given two distinct anchors $(p_1, w_1)$ and $(p_2, w_2)$:

$$
s\,e^{i\theta}
  = \frac{w_2 - w_1}{p_2 - p_1}
  \qquad\text{(complex division)},
$$

$$
t = w_1 - (s\,e^{i\theta})\, p_1.
$$

In code this is exactly:

```text
scale_rotate = complex_divide(world_2 - world_1, pixel_2 - pixel_1)
translation  = world_1 - complex_multiply(scale_rotate, pixel_1)
```

where `pixel_*` already use the flipped $y$ ($p = x - iy$).

### Forward mapping

For any VLM-extracted pixel $(x, y)$:

1. Form $p = x - iy$.
2. Compute $w = (s\,e^{i\theta})\, p + t$.
3. Recover

$$
\mathrm{lat} = \Im(w),
\qquad
\mathrm{lon} = \frac{\Re(w)}{\cos\bar\phi}.
$$

This is `AffineTransform::apply`.

### Worked numerical example

Anchors (illustrative):

| | pixel $(x,y)$ | GPS $(\mathrm{lat}, \mathrm{lon})$ |
|---|---|---|
| A1 | $(120, 340)$ | $(35.71737, 139.97467)$ |
| A2 | $(800, 340)$ | $(35.71571, 139.98020)$ |

Mean latitude $\bar\phi \approx 35.71654^\circ$, so
$\cos\bar\phi \approx 0.8115$.

Flipped pixels:

$$
p_1 = 120 - 340i, \qquad p_2 = 800 - 340i.
$$

Applying the resulting transform to the anchors recovers the input GPS
coordinates to machine precision.

## 4. Accuracy limits

- **Flat-Earth / equirectangular chart.** Valid for map boards covering
  a few kilometres.
- **Perspective photo distortion.** The model is a **similarity**; strong
  perspective is not corrected.
- **Two-point calibration.** Only scale, rotation, and translation are
  observed.

For the intended use—geo-referencing a trail / park / ski board from two
user-placed pins—the similarity is simple, invertible, and accurate
enough for routing on the extracted network.
