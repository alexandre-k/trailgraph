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
 *   ink only, plus white roads by whiteness and a white top-hat (`findWhiteRoadInk`), then the
 *   same stroke-width filter.
 *
 * Both return `{ mask, halfWidth, labelInk, source }` on the analysis image.
 */

import {
  boxBlur,
  dilateDisk,
  dominantHalfWidth,
  erodeDisk,
  euclideanDistanceToBackground,
  greyDilate,
  greyErode,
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

/** Keep strokes about `halfWidth` thick (opening unless `skipOpening`, area-fill removal, small components). */
function filterStrokeWidth(candidate, width, height, halfWidth, thickFactor, minExtent, skipOpening = false) {
  const mask = Uint8Array.from(candidate);
  if (!skipOpening) {
    const openingRadius = Math.max(1, Math.floor(halfWidth * 0.6));
    const opened = dilateDisk(erodeDisk(candidate, width, height, openingRadius), width, height, openingRadius);
    for (let index = 0; index < mask.length; index += 1) mask[index] = opened[index] & candidate[index];
  }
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
  // White (light, near-neutral) roads, as `src/band.rs` finds them (`BandParams`, same values):
  // whiteness against a wide paper estimate, which must also stand out in a white top-hat.
  lightPaperWindowFraction: 1 / 6,
  lightPaperRounds: 3,
  paperInkDeltaE: 10,
  lightChromaWeight: 1,
  minLightWhiteness: 4,
  lightTopHatRadiusFraction: 1 / 120,
  maxLightDarkening: 1,
  maxLightChroma: 12,
  minLightHalfWidth: 1.6,
  lightThickAreaFactor: 3.5,
  // Device only: the backend never extracts bands on ski maps (`classical::compute`), but the
  // phone has no ski classification. Snow between blue-shaded trees passes the whiteness rule,
  // so light ink is ignored where the wide paper estimate is bluish (white roads lie on cream,
  // beige or grey paper).
  bluePaperHueRange: [200, 320],
  bluePaperMinChroma: 4,
  // Device only: light ink within this many px of dark label ink is dropped (gaps between glyphs).
  lightLabelGapRadius: 2,
});

/** Local paper colour: a box mean that, after the first round, ignores pixels far from it (`estimate_paper_background`). */
function estimatePaperBackground(labPlanes, width, height, window, rounds, inkDeltaE) {
  const { lightness, greenRed, blueYellow } = labPlanes;
  const pixelCount = width * height;
  const isPaper = new Uint8Array(pixelCount).fill(1);
  let paper = null;
  for (let round = 0; round < Math.max(1, rounds); round += 1) {
    paper = {
      lightness: maskedBoxMean(lightness, isPaper, width, height, window, 0),
      greenRed: maskedBoxMean(greenRed, isPaper, width, height, window, 0),
      blueYellow: maskedBoxMean(blueYellow, isPaper, width, height, window, 0),
    };
    for (let index = 0; index < pixelCount; index += 1) {
      const distance = Math.hypot(
        lightness[index] - paper.lightness[index],
        greenRed[index] - paper.greenRed[index],
        blueYellow[index] - paper.blueYellow[index],
      );
      isPaper[index] = distance < inkDeltaE ? 1 : 0;
    }
  }
  return paper;
}

/**
 * White-road ink, as `band.rs` finds it. Whiteness is the lightness gained plus the chroma lost
 * against a wide paper estimate (1/6 of the side, so park greens and building greys do not leak
 * into nearby paper), smoothed over 3 × 3: white roads between tinted blocks are only ~3 L*
 * lighter than the blocks but lose most of the tint. A pixel counts when its whiteness, and its
 * white top-hat (whiteness minus its grey opening, radius 1/120 of the side), both exceed
 * `minLightWhiteness`, it is near-neutral, not much darker than the paper, and not water or a
 * park-green fill. The top-hat drops smooth paper gradients, halos beside coloured fills and
 * paper strips between dark roads. Unlike the backend, light ink on bluish paper (snow on a
 * ski map) is ignored, since the device does not know the map is a ski map.
 */
export function findWhiteRoadInk(labPlanes, width, height, params = INK_BAND_PARAMS) {
  const { lightness, greenRed, blueYellow } = labPlanes;
  const pixelCount = width * height;
  const longerSide = Math.max(width, height);
  const lightWindow = Math.max(4, Math.floor(longerSide * params.lightPaperWindowFraction));
  const paper = estimatePaperBackground(labPlanes, width, height, lightWindow, params.lightPaperRounds, params.paperInkDeltaE);
  const whiteness = new Float32Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    const paperChroma = Math.hypot(paper.greenRed[index], paper.blueYellow[index]);
    whiteness[index] = lightness[index] - paper.lightness[index]
      + params.lightChromaWeight * (paperChroma - Math.hypot(greenRed[index], blueYellow[index]));
  }
  boxBlur(whiteness, width, height, 1);
  const topHatRadius = Math.max(2, Math.round(longerSide * params.lightTopHatRadiusFraction));
  const opened = greyDilate(greyErode(whiteness, width, height, topHatRadius), width, height, topHatRadius);
  const whiteRoad = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    const chroma = Math.hypot(greenRed[index], blueYellow[index]);
    const hueDegrees = ((Math.atan2(blueYellow[index], greenRed[index]) * 180) / Math.PI + 360) % 360;
    const isWater = hueDegrees >= 200 && hueDegrees < 290 && chroma > 8 && lightness[index] > 45;
    const isGreenFill = hueDegrees >= 95 && hueDegrees < 160 && chroma > 15;
    const paperChroma = Math.hypot(paper.greenRed[index], paper.blueYellow[index]);
    const paperHueDegrees = ((Math.atan2(paper.blueYellow[index], paper.greenRed[index]) * 180) / Math.PI + 360) % 360;
    const isOnBluePaper = paperChroma >= params.bluePaperMinChroma
      && paperHueDegrees >= params.bluePaperHueRange[0]
      && paperHueDegrees < params.bluePaperHueRange[1];
    whiteRoad[index] = !isOnBluePaper
      && whiteness[index] > params.minLightWhiteness
      && whiteness[index] - opened[index] > params.minLightWhiteness
      && lightness[index] - paper.lightness[index] > -params.maxLightDarkening
      && chroma < params.maxLightChroma
      && !isWater
      && !isGreenFill ? 1 : 0;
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
  const whiteRoadInk = findWhiteRoadInk(labPlanes, width, height, params);
  // Paper gaps between dark glyphs (vertical text columns on flyers) pass the white top-hat.
  const nearLabelInk = dilateDisk(labelInk, width, height, params.lightLabelGapRadius);
  for (let index = 0; index < pixelCount; index += 1) if (nearLabelInk[index]) whiteRoadInk[index] = 0;
  const mask = new Uint8Array(pixelCount);
  let halfWidth = null;
  const inkKinds = [
    { ink: candidate, minHalfWidth: params.minHalfWidth, thickAreaFactor: params.thickAreaFactor, skipOpening: false },
    // White lanes are thinner than dark roads and text is rarely printed in white: light bands
    // accept thinner strokes, skip the opening and keep main white streets beside lanes.
    { ink: whiteRoadInk, minHalfWidth: params.minLightHalfWidth, thickAreaFactor: params.lightThickAreaFactor, skipOpening: true },
  ];
  for (const { ink, minHalfWidth, thickAreaFactor, skipOpening } of inkKinds) {
    const inkHalfWidth = dominantHalfWidth(ink, width, height, minHalfWidth, maxHalfWidth);
    if (inkHalfWidth === null) continue;
    if (halfWidth === null) halfWidth = inkHalfWidth;
    const band = filterStrokeWidth(ink, width, height, inkHalfWidth, thickAreaFactor, minExtent, skipOpening);
    for (let index = 0; index < pixelCount; index += 1) if (band[index]) mask[index] = 1;
  }
  for (let index = 0; index < pixelCount; index += 1) if (mask[index]) labelInk[index] = 0;
  return { mask, halfWidth, labelInk, source: PATH_MASK_SOURCES.INK_BANDS };
}
