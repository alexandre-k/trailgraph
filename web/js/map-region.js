/**
 * Park signboard detection on the device (port of `src/map_region.rs`): finds the coloured
 * map artwork printed on a neutral board, so the title banner (e.g. 県立行田公園 案内図), the
 * 施設概要 facility table, the compass and the board margins are excluded from POIs and paths.
 */

import {
  boxBlur,
  closeMask,
  dilateMask,
  fillHoles,
  keepLargeComponents,
  labelComponents,
  maskBounds,
  otsuThreshold,
} from "./raster-ops.js";

export const MAP_REGION_PARAMS = Object.freeze({
  minFillChroma: 8,
  minFillLightness: 35,
  closingRadiusFraction: 0.03,
  minComponentAreaFraction: 0.01,
  minComponentShareOfLargest: 0.25,
  minRegionAreaFraction: 0.15,
  maxRegionAreaFraction: 0.85,
  maxSurroundChroma: 6,
  minFillCoverage: 0.3,
  fillHueRangeDegrees: [100, 235],
  // A park's green / teal fill (chroma 15–17 on the Gyoda boards), not the near-grey mean
  // (chroma ~8) of a town map's scattered parks, water and cream blocks.
  minMeanFillChroma: 12,
  labelMarginFraction: 0.03,
});

/**
 * `{ width, height, artwork, labelArea, labelBounds, fillLab, fillChromaThreshold }` for a
 * coloured map on a neutral board, or `null` (full-bleed, beige town maps, ski maps…).
 * `artwork` is the map fill; `labelArea` adds a 3 % margin for labels printed just outside it.
 */
export function detectMapRegion(labPlanes, width, height, params = MAP_REGION_PARAMS) {
  const pixelCount = width * height;
  const { lightness, greenRed, blueYellow } = labPlanes;
  if (pixelCount < 64 * 64 || lightness.length !== pixelCount) return null;
  const longerSide = Math.max(width, height);

  const blurredGreenRed = boxBlur(Float32Array.from(greenRed), width, height, 1);
  const blurredBlueYellow = boxBlur(Float32Array.from(blueYellow), width, height, 1);
  const chroma = new Float32Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    chroma[index] = Math.hypot(blurredGreenRed[index], blurredBlueYellow[index]);
  }
  const otsu = otsuThreshold(chroma);
  if (otsu === null) return null;
  const fillChromaThreshold = Math.max(otsu, params.minFillChroma);
  const fill = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    fill[index] = chroma[index] > fillChromaThreshold && lightness[index] >= params.minFillLightness ? 1 : 0;
  }

  const closingRadius = Math.max(3, longerSide * params.closingRadiusFraction);
  const artwork = fillHoles(closeMask(fill, width, height, closingRadius), width, height);
  const largestComponent = labelComponents(artwork, width, height).components.reduce(
    (largest, component) => Math.max(largest, component.pixels.length),
    0,
  );
  const minComponentArea = Math.max(
    Math.floor(pixelCount * params.minComponentAreaFraction),
    Math.floor(largestComponent * params.minComponentShareOfLargest),
  );
  keepLargeComponents(artwork, width, height, minComponentArea);

  let regionArea = 0;
  for (let index = 0; index < pixelCount; index += 1) regionArea += artwork[index];
  const regionFraction = regionArea / pixelCount;
  if (regionFraction < params.minRegionAreaFraction || regionFraction > params.maxRegionAreaFraction) return null;

  let fillCount = 0;
  const fillSum = [0, 0, 0];
  for (let index = 0; index < pixelCount; index += 1) {
    if (artwork[index] && fill[index]) {
      fillCount += 1;
      fillSum[0] += lightness[index];
      fillSum[1] += greenRed[index];
      fillSum[2] += blueYellow[index];
    }
  }
  if (fillCount < params.minFillCoverage * regionArea) return null;
  const fillLab = fillSum.map((sum) => sum / fillCount);
  if (Math.hypot(fillLab[1], fillLab[2]) < params.minMeanFillChroma) return null;
  const fillHueDegrees = ((Math.atan2(fillLab[2], fillLab[1]) * 180) / Math.PI + 360) % 360;
  if (fillHueDegrees < params.fillHueRangeDegrees[0] || fillHueDegrees > params.fillHueRangeDegrees[1]) return null;

  const surround = dilateMask(artwork, width, height, Math.max(2, longerSide * 0.005));
  let surroundCount = 0;
  for (let index = 0; index < pixelCount; index += 1) if (!surround[index]) surroundCount += 1;
  if (surroundCount < pixelCount / 10) return null;
  const surroundChroma = new Float32Array(surroundCount);
  for (let index = 0, cursor = 0; index < pixelCount; index += 1) if (!surround[index]) surroundChroma[cursor++] = chroma[index];
  surroundChroma.sort();
  if (surroundChroma[Math.floor(surroundCount / 2)] > params.maxSurroundChroma) return null;

  const labelArea = dilateMask(artwork, width, height, longerSide * params.labelMarginFraction);
  const labelBounds = maskBounds(labelArea, width, height);
  if (!labelBounds) return null;
  return { width, height, artwork, labelArea, labelBounds, fillLab, fillChromaThreshold };
}

/** Whether UV `[u, v]` (0–1 over the whole image) lies in the region's label area (`contains_uv`). */
export function regionContainsUv(region, uv) {
  if (!region) return true;
  const [u, v] = uv;
  if (!(u >= 0 && u <= 1 && v >= 0 && v <= 1)) return false;
  const x = Math.min(region.width - 1, Math.floor(u * region.width));
  const y = Math.min(region.height - 1, Math.floor(v * region.height));
  return region.labelArea[y * region.width + x] === 1;
}

/** Share of the image covered by the map artwork. */
export function regionArtworkFraction(region) {
  let count = 0;
  for (let index = 0; index < region.artwork.length; index += 1) count += region.artwork[index];
  return count / Math.max(1, region.artwork.length);
}
