import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { greyDilate, greyErode } from "../raster-ops.js";

/** Square-window min / max by brute force, clipped at the borders. */
function bruteForceExtreme(values, width, height, radius, takeMax) {
  const result = new Float32Array(values.length);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      let extreme = takeMax ? -Infinity : Infinity;
      for (let windowY = Math.max(0, y - radius); windowY <= Math.min(height - 1, y + radius); windowY += 1) {
        for (let windowX = Math.max(0, x - radius); windowX <= Math.min(width - 1, x + radius); windowX += 1) {
          const value = values[windowY * width + windowX];
          extreme = takeMax ? Math.max(extreme, value) : Math.min(extreme, value);
        }
      }
      result[y * width + x] = extreme;
    }
  }
  return result;
}

describe("Grey-level erosion and dilation (band.rs grey_extreme port)", () => {
  it("match a brute-force square-window min / max for several radii and odd sizes", () => {
    const width = 23;
    const height = 17;
    let seed = 7;
    const values = Float32Array.from({ length: width * height }, () => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return (seed / 2147483648) * 100 - 50;
    });
    for (const radius of [1, 2, 4, 11]) {
      assert.deepEqual(greyErode(values, width, height, radius), bruteForceExtreme(values, width, height, radius, false), `erode radius ${radius}`);
      assert.deepEqual(greyDilate(values, width, height, radius), bruteForceExtreme(values, width, height, radius, true), `dilate radius ${radius}`);
    }
  });
});
