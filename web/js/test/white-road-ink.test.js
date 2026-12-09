import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { extractInkBands, findWhiteRoadInk, INK_BAND_PARAMS } from "../path-extract.js";

const SIZE = 480;
// Blocks wider than the white top-hat window (radius 1/120 of the side), as on a real board
// (tokyo: 40–60 px blocks, 11 px radius at 1280 px).
const GRID_STEP = 24;
const ROAD_WIDTH = 4;

/** Lab planes painted by `colourAt(x, y)` → `[L*, a*, b*]`. */
function paintLabPlanes(colourAt) {
  const pixelCount = SIZE * SIZE;
  const planes = { lightness: new Float32Array(pixelCount), greenRed: new Float32Array(pixelCount), blueYellow: new Float32Array(pixelCount) };
  for (let y = 0; y < SIZE; y += 1) {
    for (let x = 0; x < SIZE; x += 1) {
      const [lightness, greenRed, blueYellow] = colourAt(x, y);
      planes.lightness[y * SIZE + x] = lightness;
      planes.greenRed[y * SIZE + x] = greenRed;
      planes.blueYellow[y * SIZE + x] = blueYellow;
    }
  }
  return planes;
}

const isRoad = (x, y) => x % GRID_STEP < ROAD_WIDTH || y % GRID_STEP < ROAD_WIDTH;
/** The two middle rows / columns of a 4 px road (the 3 × 3 whiteness smoothing trims its edges). */
const isRoadMiddle = (x, y) => [1, 2].includes(x % GRID_STEP) || [1, 2].includes(y % GRID_STEP);
const ROAD_PIXEL_COUNT = SIZE * SIZE * (1 - (1 - ROAD_WIDTH / GRID_STEP) ** 2);

const whiteRoadInkOf = (planes) => findWhiteRoadInk(planes, SIZE, SIZE);
const countSet = (mask) => mask.reduce((total, value) => total + value, 0);

describe("White roads between cream blocks (board photo, src/band.rs whiteness + top-hat rule)", () => {
  // Monzen-nakachō board photo: roads L* 82 neutral, blocks L* 78 cream (b* 8.3).
  const boardPhoto = paintLabPlanes((x, y) => (isRoad(x, y) ? [82, 2, 0] : [78, -0.7, 8.3]));

  it("finds the roads, which are barely lighter than the blocks but clearly less coloured", () => {
    const ink = whiteRoadInkOf(boardPhoto);
    let middlePixels = 0;
    let middleFound = 0;
    let blockFound = 0;
    for (let y = 0; y < SIZE; y += 1) {
      for (let x = 0; x < SIZE; x += 1) {
        if (isRoadMiddle(x, y)) {
          middlePixels += 1;
          middleFound += ink[y * SIZE + x];
        } else if (!isRoad(x, y)) {
          blockFound += ink[y * SIZE + x];
        }
      }
    }
    assert.ok(middleFound / middlePixels > 0.75, `road middles found: ${(middleFound / middlePixels).toFixed(2)}`);
    assert.equal(blockFound, 0);
  });

  it("puts the road grid into the band mask, where the ΔE threshold alone found nothing", () => {
    const withRule = extractInkBands(boardPhoto, SIZE, SIZE);
    const withoutRule = extractInkBands(boardPhoto, SIZE, SIZE, { ...INK_BAND_PARAMS, minLightWhiteness: Infinity });
    assert.equal(countSet(withoutRule.mask), 0);
    assert.ok(countSet(withRule.mask) > 0.4 * ROAD_PIXEL_COUNT, `band pixels: ${countSet(withRule.mask)}`);
  });

  it("finds nothing on near-neutral paper, whatever the dark text beside it", () => {
    // White flyer paper (chroma ~3) with dark 2 px text strokes every 12 px.
    const flyer = paintLabPlanes((x, y) => (y % 12 < 2 && x % 30 < 20 ? [30, 0, 0] : [88, 0, 3]));
    assert.equal(countSet(whiteRoadInkOf(flyer)), 0);
  });

  it("ignores snow between blue-shaded trees (ski map; the device has no ski classification)", () => {
    // White snow lanes between bluish forest shading (hue ~280°), the same geometry as the roads.
    const skiSlope = paintLabPlanes((x, y) => (isRoad(x, y) ? [92, 0, -2] : [80, 4, -12]));
    // A few pixels survive along the image border, where the paper estimate is one-sided.
    const withGuard = countSet(whiteRoadInkOf(skiSlope));
    assert.ok(withGuard < 0.002 * ROAD_PIXEL_COUNT, `snow pixels kept: ${withGuard}`);
    const withoutGuard = countSet(findWhiteRoadInk(skiSlope, SIZE, SIZE, { ...INK_BAND_PARAMS, bluePaperMinChroma: Infinity }));
    assert.ok(withoutGuard > 0.25 * ROAD_PIXEL_COUNT, `the guard, not the whiteness rule, rejects the snow (${withoutGuard} without it)`);
  });
});
