/**
 * On-device map analysis for the standalone app (no TrailGraph backend): one pure pass over the
 * upright analysis image that mirrors the backend's CV stages for a scan.
 *
 * 1. `detectMapRegion` (park signboards): artwork + label area, so titles, tables, the compass
 *    and the board are excluded from POIs and paths.
 * 2. `extractParkPaths` inside the region, else `extractInkBands`: the walkway / road mask.
 * 3. `vectorizePathMask`: thinned, traced, pruned, gap-snapped and bridged path graph.
 * 4. Park maps: `detectLabelTextBoxes` (`label-strips.js`, port of `src/map_labels.rs`) on the
 *    ≤ 2048 px label image: the label boxes the VLM reads strip by strip, as on the backend.
 *    `findLabelBoxes` (analysis image) only refines POIs of the whole-image fallback prompt.
 *
 * Runs in `map-analysis-worker.js` when module workers are available, else on the main thread.
 */

import { dilateDisk, fitDimensionsWithin, labelComponents, resampleMask, resampleRgbaTriangle, rgbaToLabPlanes } from "./raster-ops.js";
import { detectLabelTextBoxes } from "./label-strips.js";
import { detectMapRegion } from "./map-region.js";
import { extractInkBands, extractParkPaths, PATH_MASK_SOURCES } from "./path-extract.js";
import { largestComponentShare, PARK_VECTORIZE_PARAMS, VECTORIZE_PARAMS, vectorizePathMask } from "./skeleton-graph.js";

/** Longest side of the analysis image, as the backend's work image (`src/lib.rs`, 1280 px). */
export const ANALYSIS_MAX_SIDE = 1280;

export const LABEL_BOX_PARAMS = Object.freeze({
  glyphJoinFraction: 0.004,
  minExtentFraction: 0.008,
  maxExtentFraction: 0.12,
  maxThicknessFraction: 0.05,
  minInkPixels: 12,
  minGlyphs: 2,
});

/**
 * Word boxes of dark label text: label ink joined across inter-glyph gaps, kept when the group
 * has label size and at least two glyphs (`detect_label_boxes`). `allowedArea` (the region's
 * label area) limits boxes to the map. Returns `[{ minX, minY, maxX, maxY, centerX, centerY }]`.
 */
export function findLabelBoxes(labelInk, width, height, allowedArea = null, params = LABEL_BOX_PARAMS) {
  const longerSide = Math.max(width, height);
  const joinRadius = Math.max(1, Math.round(longerSide * params.glyphJoinFraction));
  const joined = dilateDisk(labelInk, width, height, joinRadius);
  const glyphs = labelComponents(labelInk, width, height);
  const groups = labelComponents(joined, width, height);
  const glyphCountByGroup = new Map();
  for (const glyph of glyphs.components) {
    if (glyph.pixels.length < 3) continue;
    const groupId = groups.labels[glyph.pixels[0]];
    glyphCountByGroup.set(groupId, (glyphCountByGroup.get(groupId) || 0) + 1);
  }
  const boxes = [];
  groups.components.forEach((group, groupId) => {
    const minX = Math.min(width - 1, group.minX + joinRadius);
    const minY = Math.min(height - 1, group.minY + joinRadius);
    const maxX = Math.max(minX, group.maxX - joinRadius);
    const maxY = Math.max(minY, group.maxY - joinRadius);
    const long = Math.max(maxX - minX, maxY - minY) + 1;
    const short = Math.min(maxX - minX, maxY - minY) + 1;
    if (long < longerSide * params.minExtentFraction || long > longerSide * params.maxExtentFraction) return;
    if (short > longerSide * params.maxThicknessFraction) return;
    if ((glyphCountByGroup.get(groupId) || 0) < params.minGlyphs) return;
    let inkPixels = 0;
    for (const index of group.pixels) inkPixels += labelInk[index];
    if (inkPixels < params.minInkPixels) return;
    const centerX = (minX + maxX) / 2;
    const centerY = (minY + maxY) / 2;
    if (allowedArea && !allowedArea[Math.round(centerY) * width + Math.round(centerX)]) return;
    boxes.push({ minX, minY, maxX, maxY, centerX, centerY });
  });
  return boxes;
}

/**
 * Analyse one RGBA image (`width × height`, already upright). `labelImage` (`{ rgba, width,
 * height }`, the same photo at up to 2048 px) is searched for label text boxes when a park region
 * is found. Returns plain data that can cross a worker boundary: `{ width, height, region:
 * { width, height, labelArea, labelBounds } | null, pathSource, halfWidth, pathGraph, labelBoxes,
 * labelTextBoxes, labelImageWidth, labelImageHeight, connectedShare, timingsMs }`.
 */
export function analyzeMapImage(rgbaData, width, height, labelImage = null) {
  const startedAt = Date.now();
  const labPlanes = rgbaToLabPlanes(rgbaData, width, height);
  const region = detectMapRegion(labPlanes, width, height);
  const regionDoneAt = Date.now();
  const paths = region ? extractParkPaths(labPlanes, region) : extractInkBands(labPlanes, width, height);
  const pathsDoneAt = Date.now();
  const vectorizeParams = paths.source === PATH_MASK_SOURCES.PARK_WALKWAYS ? PARK_VECTORIZE_PARAMS : VECTORIZE_PARAMS;
  const pathGraph =
    paths.halfWidth === null ? { nodes: [], edges: [] } : vectorizePathMask(paths.mask, width, height, paths.halfWidth, vectorizeParams);
  const graphDoneAt = Date.now();
  const labelBoxes = findLabelBoxes(paths.labelInk, width, height, region ? region.labelArea : null);
  const labelTextBoxes =
    region && labelImage
      ? detectLabelTextBoxes(
          labelImage.rgba,
          labelImage.width,
          labelImage.height,
          resampleMask(region.labelArea, width, height, labelImage.width, labelImage.height),
        )
      : [];
  return {
    width,
    height,
    region: region ? { width, height, labelArea: region.labelArea, labelBounds: region.labelBounds } : null,
    pathSource: paths.source,
    halfWidth: paths.halfWidth,
    pathGraph,
    labelBoxes,
    labelTextBoxes,
    labelImageWidth: labelImage ? labelImage.width : 0,
    labelImageHeight: labelImage ? labelImage.height : 0,
    connectedShare: largestComponentShare(pathGraph),
    timingsMs: {
      region: regionDoneAt - startedAt,
      paths: pathsDoneAt - regionDoneAt,
      graph: graphDoneAt - pathsDoneAt,
      labels: Date.now() - graphDoneAt,
    },
  };
}

/**
 * Analyse the upload image (`width × height` RGBA, ≤ 2048 px, upright) the way the backend does:
 * the ≤ 1280 px analysis image is made with the backend's Triangle filter
 * (`resampleRgbaTriangle`; WebView canvas scaling measures thinner walkways and loses half of
 * them), and the upload image itself is the label image.
 */
export function analyzeUploadImage(rgbaData, width, height) {
  const startedAt = Date.now();
  const analysisSize = fitDimensionsWithin(width, height, ANALYSIS_MAX_SIDE);
  const analysisRgba = resampleRgbaTriangle(rgbaData, width, height, analysisSize.width, analysisSize.height);
  const resampleMs = Date.now() - startedAt;
  const analysis = analyzeMapImage(analysisRgba, analysisSize.width, analysisSize.height, { rgba: rgbaData, width, height });
  analysis.timingsMs = { resample: resampleMs, ...analysis.timingsMs };
  return analysis;
}
