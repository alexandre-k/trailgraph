/**
 * Label-first POI reading for standalone scans (Android app without a backend), a port of the
 * backend's `src/map_labels.rs` so the app finds the same POIs as a backend scan:
 *
 * 1. `detectLabelTextBoxes`: dark, low-chroma glyphs inside the map's label area, grouped into
 *    word boxes (≥ 2 glyphs, label-sized), the 40 largest kept, in reading order.
 * 2. `planLabelStrips`: 6 boxes per strip; each row is the padded crop enlarged next to a large
 *    red row number (drawn on a canvas by `standalone-transpose.js`).
 * 3. `buildLabelStripPrompt`: the VLM describes, then reads, each row.
 * 4. `parseLabelStripReply`: readings aligned to rows by expected character count (Gemma skips
 *    empty rows and renumbers the rest), then one POI per read label at its box centre.
 *
 * Box coordinates are pixels of the label image (the ≤ 2048 px upload image).
 */

import { boxBlur, labelComponents, rgbaToLabPlanes } from "./raster-ops.js";
import { POI_CATEGORIES } from "./cypher-helpers.js";
import { parseVlmJsonReply } from "./vlm-direct.js";

export const LABEL_PARAMS = Object.freeze({
  referenceSide: 1024,
  backgroundRadius: 15,
  inkLightnessDrop: 14,
  maxInkChroma: 12,
  minGlyphHeight: 3,
  maxGlyphHeight: 28,
  maxGlyphWidth: 40,
  minGlyphPixels: 4,
  wordGap: 4,
  minWordHeight: 3,
  maxWordHeight: 45,
  minWordWidth: 4,
  maxWordWidth: 220,
  minWordGlyphPixels: 15,
  minWordGlyphs: 2,
  maxLabels: 40,
});

export const ROWS_PER_STRIP = 6;
export const STRIP_WIDTH = 896;
export const STRIP_ROW_HEIGHT = 100;
export const ROW_NUMBER_WIDTH = 100;

/** Grow a mask by a rectangle (`horizontal` px left/right, `vertical` px up/down). */
function dilateRectangle(mask, width, height, horizontal, vertical) {
  const rowPass = new Uint8Array(mask.length);
  for (let y = 0; y < height; y += 1) {
    let lastSet = -Infinity;
    for (let x = 0; x < width; x += 1) {
      if (mask[y * width + x]) lastSet = x;
      if (x - lastSet <= horizontal) rowPass[y * width + x] = 1;
    }
    let nextSet = Infinity;
    for (let x = width - 1; x >= 0; x -= 1) {
      if (mask[y * width + x]) nextSet = x;
      if (nextSet - x <= horizontal) rowPass[y * width + x] = 1;
    }
  }
  const result = new Uint8Array(mask.length);
  for (let x = 0; x < width; x += 1) {
    for (let y = 0; y < height; y += 1) {
      if (!rowPass[y * width + x]) continue;
      for (let targetY = Math.max(0, y - vertical); targetY < Math.min(height, y + vertical + 1); targetY += 1) {
        result[targetY * width + x] = 1;
      }
    }
  }
  return result;
}

function pixelBounds(pixels, width) {
  const bounds = [Infinity, Infinity, 0, 0];
  for (const index of pixels) {
    const x = index % width;
    const y = (index - x) / width;
    if (x < bounds[0]) bounds[0] = x;
    if (y < bounds[1]) bounds[1] = y;
    if (x + 1 > bounds[2]) bounds[2] = x + 1;
    if (y + 1 > bounds[3]) bounds[3] = y + 1;
  }
  return bounds;
}

/**
 * Word boxes of map labels (`detect_label_boxes`): `[{ minX, minY, maxX, maxY, glyphPixels }]`
 * (max exclusive) in reading order. `labelArea` is a mask of the same size (the map's label area).
 */
export function detectLabelTextBoxes(rgbaData, width, height, labelArea, params = LABEL_PARAMS) {
  const pixelCount = width * height;
  if (!pixelCount || labelArea.length !== pixelCount) return [];
  const scale = Math.max(width, height) / params.referenceSide;
  const { lightness, greenRed, blueYellow } = rgbaToLabPlanes(rgbaData, width, height);
  const backgroundLightness = boxBlur(Float32Array.from(lightness), width, height, Math.max(2, Math.round(params.backgroundRadius * scale)));
  const ink = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    ink[index] =
      labelArea[index] &&
      lightness[index] < backgroundLightness[index] - params.inkLightnessDrop &&
      Math.hypot(greenRed[index], blueYellow[index]) < params.maxInkChroma
        ? 1
        : 0;
  }

  const glyphs = new Uint8Array(pixelCount);
  const glyphIds = new Int32Array(pixelCount).fill(-1);
  labelComponents(ink, width, height).components.forEach((component, componentNumber) => {
    const glyphWidth = component.maxX + 1 - component.minX;
    const glyphHeight = component.maxY + 1 - component.minY;
    const isGlyph =
      glyphHeight >= params.minGlyphHeight * scale &&
      glyphHeight <= params.maxGlyphHeight * scale &&
      glyphWidth <= params.maxGlyphWidth * scale &&
      Math.max(glyphWidth, glyphHeight) >= 3 * scale &&
      component.pixels.length >= params.minGlyphPixels * scale * scale;
    if (!isGlyph) return;
    for (const index of component.pixels) {
      glyphs[index] = 1;
      glyphIds[index] = componentNumber;
    }
  });

  const words = dilateRectangle(glyphs, width, height, Math.max(1, Math.round(params.wordGap * scale)), Math.max(1, Math.round(scale)));
  const boxes = [];
  for (const component of labelComponents(words, width, height).components) {
    const glyphPixels = component.pixels.filter((index) => glyphs[index]);
    if (!glyphPixels.length) continue;
    if (new Set(glyphPixels.map((index) => glyphIds[index])).size < params.minWordGlyphs) continue;
    const [minX, minY, maxX, maxY] = pixelBounds(glyphPixels, width);
    const wordWidth = maxX - minX;
    const wordHeight = maxY - minY;
    const isWord =
      wordHeight >= params.minWordHeight * scale &&
      wordHeight <= params.maxWordHeight * scale &&
      wordWidth >= params.minWordWidth * scale &&
      wordWidth <= params.maxWordWidth * scale &&
      glyphPixels.length >= params.minWordGlyphPixels * scale * scale;
    if (isWord) boxes.push({ minX, minY, maxX, maxY, glyphPixels: glyphPixels.length });
  }
  boxes.sort((left, right) => right.glyphPixels - left.glyphPixels);
  boxes.length = Math.min(boxes.length, params.maxLabels);
  boxes.sort((left, right) => left.minY - right.minY || left.minX - right.minX);
  return boxes;
}

/** Characters a box probably holds: its long side over its short side (`estimated_characters`). */
export function estimateBoxCharacters(box) {
  const boxWidth = Math.max(1, box.maxX - box.minX);
  const boxHeight = Math.max(1, box.maxY - box.minY);
  return Math.max(1, Math.max(boxWidth, boxHeight) / Math.min(boxWidth, boxHeight));
}

/**
 * Strip layout (`build_label_strips`): `[{ boxIndices, width, height, rows: [{ rowNumber, top,
 * crop: { x, y, width, height }, target: { x, y, width, height } }] }]`, 6 rows per strip.
 */
export function planLabelStrips(boxes, imageWidth, imageHeight) {
  const scale = Math.max(imageWidth, imageHeight) / 1024;
  const strips = [];
  for (let start = 0; start < boxes.length; start += ROWS_PER_STRIP) {
    const chunk = boxes.slice(start, start + ROWS_PER_STRIP);
    const rows = chunk.map((box, row) => {
      const top = row * STRIP_ROW_HEIGHT;
      const labelHeight = box.maxY - box.minY;
      const padX = Math.floor(labelHeight * 0.8 + 4 * scale);
      const padY = Math.floor(labelHeight * 0.3 + 4 * scale);
      const cropX = Math.max(0, box.minX - padX);
      const cropY = Math.max(0, box.minY - padY);
      const cropWidth = Math.min(box.maxX + padX, imageWidth) - cropX;
      const cropHeight = Math.min(box.maxY + padY, imageHeight) - cropY;
      const availableWidth = STRIP_WIDTH - ROW_NUMBER_WIDTH - 4;
      const availableHeight = STRIP_ROW_HEIGHT - 8;
      const enlargement = Math.min(availableHeight / cropHeight, availableWidth / cropWidth);
      return {
        rowNumber: row + 1,
        top,
        crop: { x: cropX, y: cropY, width: cropWidth, height: cropHeight },
        target: {
          x: ROW_NUMBER_WIDTH,
          y: top + 4,
          width: Math.max(1, Math.floor(cropWidth * enlargement)),
          height: Math.max(1, Math.floor(cropHeight * enlargement)),
        },
      };
    });
    strips.push({
      boxIndices: chunk.map((_, row) => start + row),
      width: STRIP_WIDTH,
      height: STRIP_ROW_HEIGHT * chunk.length,
      rows,
    });
  }
  return strips;
}

/** The backend's strip prompt (`build_label_strip_prompt`), word for word. */
export function buildLabelStripPrompt(rowCount) {
  return (
    "This image has " +
    rowCount +
    " numbered rows separated by black lines. Each row shows one small area cut out of a map, enlarged; the large red number at the left is the row number.\n\n" +
    "Go through the rows one by one, from row 1 to row " +
    rowCount +
    '. For each row, first describe in a few words what that row shows (for example "green shapes, no text", "circle with small text", "large dark text"), then read the place label printed in that row (Japanese or English) exactly as written; vertical text reads top to bottom (東 / 入 / 口 is 東入口). Use "" when the row shows no legible text. Never guess, and never move text from one row to another.\n\n' +
    "Return ONLY a single valid JSON object with exactly " +
    rowCount +
    " entries in row order:\n" +
    '{"rows": [{"row": <row number>, "seen": "<what this row shows>", "text": "<the label, or \\"\\">", "name_en": "<English name, or \\"\\">", "category": "<category, or \\"\\">"}, ...]}\n\n' +
    '"category" is one of: "park" (plazas, lawns, gardens: 広場, 庭園, 公園), "mall", "store", "station", "hospital", "school", "shrine", "bath", "bus_stop", "landmark" (parking 駐車場, toilets WC 便所, shelters 四阿, offices 管理事務所, observation decks 展望台, entrances 入口, bridges 歩道橋, storage 置場), "pin" (you-are-here 現在位置, numbered pins).'
  );
}

const CLAIM_MISMATCH_COST = 0.1;

/**
 * Assign readings (in reply order) to strictly increasing rows, minimizing |ln(characters /
 * expected)| plus a small cost when the row the model claimed is not used (`align_readings_to_rows`).
 */
export function alignReadingsToRows(readings, claimedRows, rowCharacterEstimates) {
  const readingCount = readings.length;
  const rowCount = rowCharacterEstimates.length;
  if (!readingCount) return [];
  const pairCost = (reading, row) => {
    const characters = Math.max(1, [...readings[reading].text].length);
    const lengthCost = Math.abs(Math.log(characters / Math.max(1, rowCharacterEstimates[row])));
    return lengthCost + (claimedRows[reading] === row ? 0 : CLAIM_MISMATCH_COST);
  };
  const best = Array.from({ length: readingCount }, () => new Array(rowCount).fill(Infinity));
  const previousRow = Array.from({ length: readingCount }, () => new Array(rowCount).fill(-1));
  for (let row = 0; row < rowCount; row += 1) best[0][row] = pairCost(0, row);
  for (let reading = 1; reading < readingCount; reading += 1) {
    let runningMin = Infinity;
    let runningRow = -1;
    for (let row = 1; row < rowCount; row += 1) {
      if (best[reading - 1][row - 1] < runningMin) {
        runningMin = best[reading - 1][row - 1];
        runningRow = row - 1;
      }
      if (Number.isFinite(runningMin)) {
        best[reading][row] = runningMin + pairCost(reading, row);
        previousRow[reading][row] = runningRow;
      }
    }
  }
  const last = readingCount - 1;
  let row = 0;
  for (let candidate = 1; candidate < rowCount; candidate += 1) if (best[last][candidate] < best[last][row]) row = candidate;
  const assignment = new Array(readingCount).fill(0);
  for (let reading = last; reading >= 0; reading -= 1) {
    assignment[reading] = row;
    if (reading > 0) row = previousRow[reading][row];
  }
  return assignment;
}

const SEPARATOR_PATTERN = /[\s/|／・]/gu;
const LETTER_OR_DIGIT_PATTERN = /[\p{L}\p{N}]/u;

/**
 * Readings of one strip, one entry per row (`null` for rows without a legible label):
 * `{ text, nameEn, category }` (`parse_label_strip_reply`). Throws when the reply has no rows.
 */
export function parseLabelStripReply(replyText, rowCharacterEstimates) {
  const rowCount = rowCharacterEstimates.length;
  const parsed = parseVlmJsonReply(replyText);
  const entries = parsed && (Array.isArray(parsed.rows) ? parsed.rows : Array.isArray(parsed.labels) ? parsed.labels : null);
  if (!entries) throw new Error('label strip reply has no "rows" array');
  const readings = [];
  const claimedRows = [];
  for (const entry of entries) {
    if (!entry || typeof entry !== "object") continue;
    const rawText = typeof entry.text === "string" ? entry.text : typeof entry.name === "string" ? entry.name : "";
    const text = rawText.replace(SEPARATOR_PATTERN, "");
    if (!LETTER_OR_DIGIT_PATTERN.test(text)) continue;
    const nameEn = typeof entry.name_en === "string" ? entry.name_en.trim() : "";
    const category = typeof entry.category === "string" && POI_CATEGORIES.includes(entry.category.trim()) ? entry.category.trim() : "landmark";
    const claimed = Number.isInteger(entry.row) && entry.row >= 1 && entry.row <= rowCount ? entry.row - 1 : null;
    readings.push({ text, nameEn, category });
    claimedRows.push(claimed);
  }
  readings.length = Math.min(readings.length, rowCount);
  claimedRows.length = readings.length;
  const assignment = alignReadingsToRows(readings, claimedRows, rowCharacterEstimates);
  const aligned = new Array(rowCount).fill(null);
  readings.forEach((reading, readingIndex) => {
    aligned[assignment[readingIndex]] = reading;
  });
  return aligned;
}

/** POIs (`{ name, nameEn, category, uv, placement: "label" }`) at the centres of the read boxes. */
export function labelReadingsToPois(stripReadings, boxes, imageWidth, imageHeight) {
  const pois = [];
  for (const { boxIndices, readings } of stripReadings) {
    readings.forEach((reading, row) => {
      if (!reading) return;
      const box = boxes[boxIndices[row]];
      pois.push({
        name: reading.text,
        nameEn: reading.nameEn && reading.nameEn !== reading.text ? reading.nameEn : "",
        category: reading.category,
        uv: [(box.minX + box.maxX) / 2 / imageWidth, (box.minY + box.maxY) / 2 / imageHeight],
        placement: "label",
      });
    });
  }
  return pois;
}
