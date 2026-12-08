/**
 * Standalone POI clean-up and placement (app without a backend), matching the backend's scan:
 * `sanitizeStandalonePois` ports `sanitize_plan_pois` (`src/plan.rs`: guessed lattices, POIs
 * outside the map artwork, duplicates), and `placePoisOnLabels` moves each POI onto the printed
 * label it names, as the backend's label-first placement does (`src/map_labels.rs`).
 * All coordinates are UV (0–1 over the whole upright image).
 */

import { regionContainsUv } from "./map-region.js";

const GRID_COORDINATE_TOLERANCE = 0.002;
const DUPLICATE_DISTANCE_UV = 0.03;

function countShared(pois, value, axis) {
  return pois.filter((other) => Math.abs(other.uv[axis] - value) <= GRID_COORDINATE_TOLERANCE).length;
}

function distinctSorted(values) {
  const sorted = values.slice().sort((left, right) => left - right);
  const distinct = [];
  for (const value of sorted) {
    if (!distinct.length || Math.abs(value - distinct[distinct.length - 1]) > GRID_COORDINATE_TOLERANCE) distinct.push(value);
  }
  return distinct;
}

function isEvenlySpaced(values) {
  if (values.length < 2) return false;
  const gaps = values.slice(1).map((value, index) => value - values[index]);
  const meanGap = gaps.reduce((sum, gap) => sum + gap, 0) / gaps.length;
  return meanGap > 0 && gaps.every((gap) => Math.abs(gap - meanGap) <= 0.15 * meanGap + GRID_COORDINATE_TOLERANCE);
}

/**
 * Flags for POIs on a regular lattice of guessed positions (`find_lattice_members`): ≥ 3 evenly
 * spaced columns × ≥ 2 rows (or the reverse), each shared by several POIs, mostly filled.
 */
export function findLatticeMembers(pois) {
  const flags = pois.map(() => false);
  if (pois.length < 6) return flags;
  const candidates = pois
    .map((poi, index) => ({ poi, index }))
    .filter(({ poi }) => {
      const sharedColumn = countShared(pois, poi.uv[0], 0);
      const sharedRow = countShared(pois, poi.uv[1], 1);
      return (sharedColumn >= 2 && sharedRow >= 3) || (sharedColumn >= 3 && sharedRow >= 2);
    });
  const columns = distinctSorted(candidates.map(({ poi }) => poi.uv[0]));
  const rows = distinctSorted(candidates.map(({ poi }) => poi.uv[1]));
  const [longAxis, shortAxis] = columns.length >= rows.length ? [columns, rows] : [rows, columns];
  const latticeSize = columns.length * rows.length;
  if (
    longAxis.length >= 3 &&
    shortAxis.length >= 2 &&
    candidates.length >= 6 &&
    candidates.length * 4 >= latticeSize * 3 &&
    isEvenlySpaced(columns) &&
    isEvenlySpaced(rows)
  ) {
    for (const { index } of candidates) flags[index] = true;
  }
  return flags;
}

/** Whether UV lies inside the map: the region's label area, else the VLM's `map_bbox`, else anywhere. */
export function isInsideMap(uv, { region = null, mapBbox = null } = {}) {
  if (region) return regionContainsUv(region, uv);
  if (mapBbox) {
    const margin = 0.02;
    return uv[0] >= mapBbox.minU - margin && uv[0] <= mapBbox.maxU + margin && uv[1] >= mapBbox.minV - margin && uv[1] <= mapBbox.maxV + margin;
  }
  return true;
}

/**
 * `{ pois, report: { gridPattern, outsideMap, duplicates } }`: lattice members, POIs outside the map
 * and same-name repeats at the same place (the longer name wins) removed.
 */
export function sanitizeStandalonePois(pois, mapArea = {}) {
  const report = { gridPattern: 0, outsideMap: 0, duplicates: 0 };
  const latticeFlags = findLatticeMembers(pois);
  report.gridPattern = latticeFlags.filter(Boolean).length;
  let remaining = pois.filter((_, index) => !latticeFlags[index]);
  const beforeOutside = remaining.length;
  remaining = remaining.filter((poi) => isInsideMap(poi.uv, mapArea));
  report.outsideMap = beforeOutside - remaining.length;
  const kept = [];
  for (const poi of remaining) {
    const name = poi.name.trim();
    const duplicateIndex = kept.findIndex((existing) => {
      const existingName = existing.name.trim();
      const distance = Math.hypot(existing.uv[0] - poi.uv[0], existing.uv[1] - poi.uv[1]);
      return distance < DUPLICATE_DISTANCE_UV && (existingName === name || existingName.includes(name) || name.includes(existingName));
    });
    if (duplicateIndex >= 0) {
      report.duplicates += 1;
      if ([...name].length > [...kept[duplicateIndex].name.trim()].length) kept[duplicateIndex] = poi;
    } else {
      kept.push(poi);
    }
  }
  return { pois: kept, report };
}

/** Farthest a VLM position may be from the printed label it is moved onto (share of the longer image side). */
export const LABEL_SNAP_RADIUS_FRACTION = 0.02;
/** Accepted ratio between a box's length and the length its name would print at the box's glyph size. */
const LABEL_LENGTH_RATIO_RANGE = [0.45, 2.2];

/**
 * Whether a box could hold `name`: CJK labels print about one glyph-height per character, Latin
 * ones about 0.6, horizontally or vertically.
 */
export function labelBoxFitsName(box, name) {
  const characters = [...String(name).replace(/\s+/g, "")];
  if (!characters.length) return false;
  const glyphSize = Math.min(box.maxX - box.minX, box.maxY - box.minY) + 1;
  const boxLength = Math.max(box.maxX - box.minX, box.maxY - box.minY) + 1;
  const expectedLength = characters.reduce((sum, character) => sum + (character.charCodeAt(0) > 0x2e80 ? 1 : 0.6), 0) * glyphSize;
  const ratio = boxLength / expectedLength;
  return ratio >= LABEL_LENGTH_RATIO_RANGE[0] && ratio <= LABEL_LENGTH_RATIO_RANGE[1];
}

/**
 * Move each POI onto the centre of the nearest unclaimed label box within the snap radius whose
 * size fits the POI's name (closest pairs first, one POI per box). A POI with no such box keeps
 * the VLM position: a wrong label would misplace it worse than the VLM did. `labelBoxes` are in
 * analysis pixels of an image of `width × height`. POIs get `placement: "label"` or `"vlm"`.
 */
export function placePoisOnLabels(pois, labelBoxes, width, height, radiusFraction = LABEL_SNAP_RADIUS_FRACTION) {
  const longerSide = Math.max(width, height);
  const maxDistance = longerSide * radiusFraction;
  const pairs = [];
  pois.forEach((poi, poiIndex) => {
    // POIs read from their own label box (label strips) are already on it.
    if (poi.placement === "label") return;
    const poiX = poi.uv[0] * width;
    const poiY = poi.uv[1] * height;
    labelBoxes.forEach((box, boxIndex) => {
      if (!labelBoxFitsName(box, poi.name)) return;
      // Distance to the box itself (0 inside), so long labels are matched from any end.
      const gapX = Math.max(box.minX - poiX, 0, poiX - box.maxX);
      const gapY = Math.max(box.minY - poiY, 0, poiY - box.maxY);
      const distance = Math.hypot(gapX, gapY);
      if (distance <= maxDistance) pairs.push({ poiIndex, boxIndex, distance });
    });
  });
  pairs.sort((left, right) => left.distance - right.distance);
  const placed = pois.map((poi) => ({ ...poi, placement: poi.placement === "label" ? "label" : "vlm" }));
  const usedPois = new Set();
  const usedBoxes = new Set();
  for (const pair of pairs) {
    if (usedPois.has(pair.poiIndex) || usedBoxes.has(pair.boxIndex)) continue;
    usedPois.add(pair.poiIndex);
    usedBoxes.add(pair.boxIndex);
    const box = labelBoxes[pair.boxIndex];
    placed[pair.poiIndex] = {
      ...placed[pair.poiIndex],
      uv: [box.centerX / width, box.centerY / height],
      placement: "label",
      labelBox: box,
    };
  }
  return placed;
}
