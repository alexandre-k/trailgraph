/**
 * Walkway / road mask extraction on the device (standalone app without a backend).
 *
 * - Park signboards (`detectMapRegion` found the artwork): port of `src/park_paths.rs`.
 *   Pixels are projected onto the park fill's (a, b) colour direction and compared with the
 *   local fill level (adaptive, so lighting gradients across a photographed board do not
 *   matter), with hysteresis; dark ink is split into long outlines (barriers, never paths) and
 *   glyphs (labels printed on a walkway, bridged over); an opening, thick-area removal and
 *   component filters keep thin connected walkways.
 * - Other maps: colour-agnostic road bands, a reduced port of `src/band.rs`: Lab ΔE against the
 *   local paper colour with an Otsu threshold clamped to 10–22, near-neutral lighter or darker
 *   ink only, then the same stroke-width filter.
 *
 * Both return `{ mask, halfWidth, labelInk, source }` on the analysis image.
 */

import {
  boxBlur,
  dilateDisk,
  dominantHalfWidth,
  erodeDisk,
  euclideanDistanceToBackground,
  labelComponents,
  maskedBoxMean,
  maskedMean,
  otsuThreshold,
  removeSmallComponents,
} from "./raster-ops.js";

export const PARK_PATH_PARAMS = Object.freeze({
  paleFillRatio: 0.32,
  weakPaleFillRatio: 0.5,
  levelWindowFraction: 0.05,
  inkLightnessDrop: 12,
  outlineLightnessDrop: 6,
  maxGlyphExtentFraction: 0.025,
  minHalfWidth: 1.5,
  maxHalfWidthFraction: 1 / 60,
  thickAreaFactor: 4,
  minExtentFraction: 1 / 30,
  minPaleShare: 0.5,
});

export const PATH_MASK_SOURCES = Object.freeze({ PARK_WALKWAYS: "park_walkways", INK_BANDS: "ink_bands" });

/** Keep strokes about `halfWidth` thick (opening, area-fill removal, small components). */
function filterStrokeWidth(candidate, width, height, halfWidth, thickFactor, minExtent) {
  const openingRadius = Math.max(1, Math.floor(halfWidth * 0.6));
  const opened = dilateDisk(erodeDisk(candidate, width, height, openingRadius), width, height, openingRadius);
  const mask = new Uint8Array(candidate.length);
  for (let index = 0; index < mask.length; index += 1) mask[index] = opened[index] & candidate[index];
  const thickHalfWidth = halfWidth * thickFactor;
  const distance = euclideanDistanceToBackground(mask, width, height);
  const thickCore = new Uint8Array(mask.length);
  for (let index = 0; index < mask.length; index += 1) thickCore[index] = distance[index] > thickHalfWidth ? 1 : 0;
  const thickArea = dilateDisk(thickCore, width, height, Math.ceil(thickHalfWidth) + 1);
  for (let index = 0; index < mask.length; index += 1) if (thickArea[index]) mask[index] = 0;
  removeSmallComponents(mask, width, height, minExtent);
  return mask;
}

/** Pale walkways inside a park signboard's artwork (`extract_park_paths`). */
export function extractParkPaths(labPlanes, region, params = PARK_PATH_PARAMS) {
  const { width, height, artwork, labelArea } = region;
  const { lightness, greenRed, blueYellow } = labPlanes;
  const pixelCount = width * height;
  const longerSide = Math.max(width, height);
  const borderMargin = Math.floor(longerSide * 0.02);
  const searchArea = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    const x = index % width;
    const y = (index - x) / width;
    const nearBorder = x < borderMargin || y < borderMargin || x + borderMargin >= width || y + borderMargin >= height;
    searchArea[index] = artwork[index] || (labelArea[index] && !nearBorder) ? 1 : 0;
  }

  const fillAbLength = Math.max(1e-3, Math.hypot(region.fillLab[1], region.fillLab[2]));
  const fillDirection = [region.fillLab[1] / fillAbLength, region.fillLab[2] / fillAbLength];
  const fillScore = new Float32Array(pixelCount);
  const isFill = new Uint8Array(pixelCount);
  const unpainted = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    fillScore[index] = greenRed[index] * fillDirection[0] + blueYellow[index] * fillDirection[1];
    isFill[index] =
      artwork[index] && Math.hypot(greenRed[index], blueYellow[index]) > region.fillChromaThreshold && fillScore[index] > 0 ? 1 : 0;
    unpainted[index] = artwork[index] && !isFill[index] ? 1 : 0;
  }
  const window = Math.max(4, Math.floor(longerSide * params.levelWindowFraction));
  const globalFillLevel = maskedMean(fillScore, isFill) ?? fillAbLength;
  const localFillLevel = maskedBoxMean(fillScore, isFill, width, height, window, globalFillLevel);
  const globalUnpaintedLightness = maskedMean(lightness, unpainted) ?? 60;
  const localUnpaintedLightness = maskedBoxMean(lightness, unpainted, width, height, window, globalUnpaintedLightness);

  const strongPale = new Uint8Array(pixelCount);
  const weakPale = new Uint8Array(pixelCount);
  const ink = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    if (!searchArea[index]) continue;
    const isInk = !isFill[index] && lightness[index] < localUnpaintedLightness[index] - params.inkLightnessDrop;
    ink[index] = isInk ? 1 : 0;
    if (!isInk) {
      strongPale[index] = fillScore[index] < params.paleFillRatio * localFillLevel[index] ? 1 : 0;
      weakPale[index] = fillScore[index] < params.weakPaleFillRatio * localFillLevel[index] ? 1 : 0;
    }
  }
  const pale = new Uint8Array(pixelCount);
  for (const component of labelComponents(weakPale, width, height).components) {
    if (component.pixels.some((index) => strongPale[index])) for (const index of component.pixels) pale[index] = 1;
  }

  const maxHalfWidth = Math.max(params.minHalfWidth + 1, longerSide * params.maxHalfWidthFraction);
  const halfWidth = dominantHalfWidth(pale, width, height, params.minHalfWidth, maxHalfWidth);
  if (halfWidth === null) {
    return { mask: new Uint8Array(pixelCount), halfWidth: null, labelInk: ink, source: PATH_MASK_SOURCES.PARK_WALKWAYS };
  }

  const maxGlyphExtent = Math.floor(longerSide * params.maxGlyphExtentFraction);
  const faintInk = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    faintInk[index] =
      searchArea[index] && !isFill[index] && lightness[index] < localUnpaintedLightness[index] - params.outlineLightnessDrop ? 1 : 0;
  }
  const glyphInk = new Uint8Array(pixelCount);
  const outline = new Uint8Array(pixelCount);
  for (const component of labelComponents(faintInk, width, height).components) {
    const isLine = Math.max(component.maxX - component.minX, component.maxY - component.minY) >= maxGlyphExtent;
    for (const index of component.pixels) {
      if (isLine) outline[index] = 1;
      else if (ink[index]) glyphInk[index] = 1;
    }
  }

  let candidate = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) candidate[index] = (pale[index] || glyphInk[index]) && !outline[index] ? 1 : 0;
  candidate = erodeDisk(dilateDisk(candidate, width, height, 1), width, height, 1);
  for (let index = 0; index < pixelCount; index += 1) candidate[index] = candidate[index] && searchArea[index] && !outline[index] ? 1 : 0;

  const mask = filterStrokeWidth(candidate, width, height, halfWidth, params.thickAreaFactor, 1);
  for (const component of labelComponents(mask, width, height).components) {
    let paleCount = 0;
    for (const index of component.pixels) paleCount += pale[index];
    if (paleCount < params.minPaleShare * component.pixels.length) for (const index of component.pixels) mask[index] = 0;
  }
  removeSmallComponents(mask, width, height, Math.floor(longerSide * params.minExtentFraction));

  // Label text: dark glyph ink, without the long outlines (barriers, lawn edges) that would
  // otherwise join neighbouring labels into one blob.
  const labelInk = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) labelInk[index] = ink[index] && !outline[index] && !mask[index] ? 1 : 0;
  return { mask, halfWidth, labelInk, source: PATH_MASK_SOURCES.PARK_WALKWAYS };
}

export const INK_BAND_PARAMS = Object.freeze({
  paperWindowFraction: 0.03,
  minDeltaE: 10,
  maxDeltaE: 22,
  maxBandChroma: 18,
  minHalfWidth: 1.5,
  maxHalfWidthFraction: 1 / 60,
  thickAreaFactor: 2.2,
  minExtentFraction: 1 / 30,
  labelLightnessDrop: 25,
  // White roads between cream blocks (`src/band.rs` `BandParams`, same values): on a board
  // photo they are barely lighter than the blocks but clearly less coloured.
  whitenessChromaWeight: 1.5,
  minWhitenessContrast: 4,
  maxWhiteRoadChroma: 8,
  minWhiteRoadChromaDrop: 2,
  minWhiteRoadReferenceChroma: 5.5,
  whitenessReferenceMaxChroma: 12,
  whitenessReferenceLightnessDrop: 8,
});

/**
 * White-road ink, as `band.rs` finds it: near-neutral pixels whose whiteness `L* − k·C*` stands
 * at least `minWhitenessContrast` above the local mean of light, low-chroma pixels (paper,
 * blocks, roads; not text, buildings or coloured fills), where that local reference is tinted
 * (cream blocks) and the pixel is clearly less coloured than it. On near-neutral paper the
 * reference is untinted and nothing is found, so plain paper beside text never counts.
 */
export function findWhiteRoadInk(labPlanes, paperLightness, width, height, window, params = INK_BAND_PARAMS) {
  const { lightness, greenRed, blueYellow } = labPlanes;
  const pixelCount = width * height;
  const chroma = new Float32Array(pixelCount);
  const whiteness = new Float32Array(pixelCount);
  const weightedWhiteness = new Float32Array(pixelCount);
  const weightedChroma = new Float32Array(pixelCount);
  const weight = new Float32Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    chroma[index] = Math.hypot(greenRed[index], blueYellow[index]);
    whiteness[index] = lightness[index] - params.whitenessChromaWeight * chroma[index];
    const isReference = chroma[index] < params.whitenessReferenceMaxChroma
      && lightness[index] > paperLightness[index] - params.whitenessReferenceLightnessDrop;
    if (isReference) {
      weight[index] = 1;
      weightedWhiteness[index] = whiteness[index];
      weightedChroma[index] = chroma[index];
    }
  }
  const whitenessSum = boxBlur(weightedWhiteness, width, height, window);
  const chromaSum = boxBlur(weightedChroma, width, height, window);
  const weightSum = boxBlur(weight, width, height, window);
  const whiteRoad = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    if (!(weightSum[index] > 1e-3)) continue;
    const referenceWhiteness = whitenessSum[index] / weightSum[index];
    const referenceChroma = chromaSum[index] / weightSum[index];
    whiteRoad[index] = whiteness[index] - referenceWhiteness > params.minWhitenessContrast
      && referenceChroma > params.minWhiteRoadReferenceChroma
      && referenceChroma - chroma[index] > params.minWhiteRoadChromaDrop
      && chroma[index] < params.maxWhiteRoadChroma ? 1 : 0;
  }
  return whiteRoad;
}

/**
 * Road bands on maps without a park region: near-neutral strokes lighter or darker than the
 * local paper colour by an adaptive ΔE, kept when they have the map's dominant road width,
 * plus white roads between cream blocks (`findWhiteRoadInk`), filtered at their own width.
 */
export function extractInkBands(labPlanes, width, height, params = INK_BAND_PARAMS) {
  const { lightness, greenRed, blueYellow } = labPlanes;
  const pixelCount = width * height;
  const longerSide = Math.max(width, height);
  const window = Math.max(4, Math.floor(longerSide * params.paperWindowFraction));
  const paperLightness = boxBlur(Float32Array.from(lightness), width, height, window);
  const paperGreenRed = boxBlur(Float32Array.from(greenRed), width, height, window);
  const paperBlueYellow = boxBlur(Float32Array.from(blueYellow), width, height, window);
  const deltaE = new Float32Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    deltaE[index] = Math.hypot(
      lightness[index] - paperLightness[index],
      greenRed[index] - paperGreenRed[index],
      blueYellow[index] - paperBlueYellow[index],
    );
  }
  const threshold = Math.min(params.maxDeltaE, Math.max(params.minDeltaE, otsuThreshold(deltaE) ?? params.minDeltaE));
  const candidate = new Uint8Array(pixelCount);
  const labelInk = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    const isNeutral = Math.hypot(greenRed[index], blueYellow[index]) <= params.maxBandChroma;
    candidate[index] = isNeutral && deltaE[index] > threshold ? 1 : 0;
    labelInk[index] = lightness[index] < paperLightness[index] - params.labelLightnessDrop ? 1 : 0;
  }
  const maxHalfWidth = Math.max(params.minHalfWidth + 1, longerSide * params.maxHalfWidthFraction);
  const minExtent = Math.floor(longerSide * params.minExtentFraction);
  const whiteRoadInk = findWhiteRoadInk(labPlanes, paperLightness, width, height, window, params);
  const mask = new Uint8Array(pixelCount);
  let halfWidth = null;
  for (const ink of [candidate, whiteRoadInk]) {
    const inkHalfWidth = dominantHalfWidth(ink, width, height, params.minHalfWidth, maxHalfWidth);
    if (inkHalfWidth === null) continue;
    if (halfWidth === null) halfWidth = inkHalfWidth;
    const band = filterStrokeWidth(ink, width, height, inkHalfWidth, params.thickAreaFactor, minExtent);
    for (let index = 0; index < pixelCount; index += 1) if (band[index]) mask[index] = 1;
  }
  for (let index = 0; index < pixelCount; index += 1) if (mask[index]) labelInk[index] = 0;
  return { mask, halfWidth, labelInk, source: PATH_MASK_SOURCES.INK_BANDS };
}
