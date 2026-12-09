import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { extractInkBands, findWhiteRoadInk, INK_BAND_PARAMS } from "../path-extract.js";
import { boxBlur } from "../raster-ops.js";

const SIZE = 480;
// Blocks smaller than the reference window, as on a real board (tokyo: 40–60 px blocks, 38 px radius at 1280 px).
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

function whiteRoadInkOf(planes) {
  const window = Math.max(4, Math.floor(SIZE * INK_BAND_PARAMS.paperWindowFraction));
  const paperLightness = boxBlur(Float32Array.from(planes.lightness), SIZE, SIZE, window);
  return findWhiteRoadInk(planes, paperLightness, SIZE, SIZE, window);
}

describe("White roads between cream blocks (board photo, src/band.rs rule)", () => {
  // Monzen-nakachō board photo: roads L* 82 neutral, blocks L* 78 cream (b* 8.3).
  const boardPhoto = paintLabPlanes((x, y) => (isRoad(x, y) ? [82, 2, 0] : [78, -0.7, 8.3]));

  it("finds the roads, which are barely lighter than the blocks but clearly less coloured", () => {
    const ink = whiteRoadInkOf(boardPhoto);
    let roadPixels = 0;
    let roadFound = 0;
    let blockPixels = 0;
    let blockFound = 0;
    for (let y = 0; y < SIZE; y += 1) {
      for (let x = 0; x < SIZE; x += 1) {
        if (isRoad(x, y)) {
          roadPixels += 1;
          roadFound += ink[y * SIZE + x];
        } else {
          blockPixels += 1;
          blockFound += ink[y * SIZE + x];
        }
      }
    }
    assert.ok(roadFound / roadPixels > 0.9, `roads found: ${(roadFound / roadPixels).toFixed(2)}`);
    assert.equal(blockFound / blockPixels, 0);
  });

  it("puts the road grid into the band mask, where the ΔE threshold alone found nothing", () => {
    const withRule = extractInkBands(boardPhoto, SIZE, SIZE);
    const withoutRule = extractInkBands(boardPhoto, SIZE, SIZE, { ...INK_BAND_PARAMS, minWhitenessContrast: Infinity });
    const count = (mask) => mask.reduce((total, value) => total + value, 0);
    assert.equal(count(withoutRule.mask), 0);
    assert.ok(count(withRule.mask) > 0.5 * SIZE * SIZE * (1 - (1 - ROAD_WIDTH / GRID_STEP) ** 2));
  });

  it("finds nothing on near-neutral paper, whatever the dark text beside it", () => {
    // White flyer paper (chroma ~3) with dark 2 px text strokes every 12 px.
    const flyer = paintLabPlanes((x, y) => (y % 12 < 2 && x % 30 < 20 ? [30, 0, 0] : [88, 0, 3]));
    const ink = whiteRoadInkOf(flyer);
    assert.equal(ink.reduce((total, value) => total + value, 0), 0);
  });
});
