import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  alignReadingsToRows,
  buildLabelStripPrompt,
  detectLabelTextBoxes,
  estimateBoxCharacters,
  labelReadingsToPois,
  parseLabelStripReply,
  planLabelStrips,
  ROWS_PER_STRIP,
  STRIP_ROW_HEIGHT,
  STRIP_WIDTH,
} from "../label-strips.js";

/**
 * 1024 × 768 board: teal map area with three dark labels of 2, 3 and 4 glyphs, plus a title of
 * the same ink outside the label area (the `src/map_labels.rs` test board, simplified).
 */
function boardWithLabels() {
  const width = 1024;
  const height = 768;
  const rgba = new Uint8ClampedArray(width * height * 4);
  const labelArea = new Uint8Array(width * height);
  const labels = [
    { left: 200, top: 300, glyphs: 2 },
    { left: 500, top: 420, glyphs: 3 },
    { left: 300, top: 560, glyphs: 4 },
    { left: 400, top: 60, glyphs: 6 }, // title: outside the label area
  ];
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const offset = (y * width + x) * 4;
      const insideMap = y >= 150 && y < 700 && x >= 80 && x < 940;
      labelArea[y * width + x] = insideMap ? 1 : 0;
      let color = insideMap ? [120, 190, 175] : [200, 202, 205];
      for (const label of labels) {
        const insideGlyphRow = y >= label.top && y < label.top + 14;
        const glyphIndex = Math.floor((x - label.left) / 16);
        if (insideGlyphRow && x >= label.left && glyphIndex < label.glyphs && (x - label.left) % 16 < 12) color = [35, 38, 42];
      }
      rgba[offset] = color[0];
      rgba[offset + 1] = color[1];
      rgba[offset + 2] = color[2];
      rgba[offset + 3] = 255;
    }
  }
  return { rgba, width, height, labelArea };
}

describe("Standalone label strips (port of src/map_labels.rs)", () => {
  it("finds word boxes inside the map and none on the title", () => {
    const board = boardWithLabels();
    const boxes = detectLabelTextBoxes(board.rgba, board.width, board.height, board.labelArea);
    assert.equal(boxes.length, 3, JSON.stringify(boxes));
    assert.deepEqual(
      boxes.map((box) => [box.minX, box.minY]),
      [
        [200, 300],
        [500, 420],
        [300, 560],
      ],
      "reading order: top to bottom",
    );
    assert.ok(Math.abs(estimateBoxCharacters(boxes[2]) - 60 / 14) < 0.01);
  });

  it("lays out 6 numbered rows per strip with enlarged, padded crops", () => {
    const boxes = Array.from({ length: 8 }, (_, index) => ({ minX: 100 + index, minY: 200, maxX: 160 + index, maxY: 214, glyphPixels: 300 }));
    const strips = planLabelStrips(boxes, 2048, 1536);
    assert.equal(strips.length, 2);
    assert.deepEqual(strips[1].boxIndices, [6, 7]);
    assert.equal(strips[0].rows.length, ROWS_PER_STRIP);
    assert.equal(strips[1].height, 2 * STRIP_ROW_HEIGHT);
    const row = strips[0].rows[0];
    assert.ok(row.crop.x < 100 && row.crop.y < 200 && row.crop.x + row.crop.width > 160);
    assert.ok(row.target.height <= STRIP_ROW_HEIGHT - 8 && row.target.x + row.target.width <= STRIP_WIDTH);
    assert.ok(row.target.height > row.crop.height, "small labels are enlarged");
  });

  it("uses the backend prompt", () => {
    const prompt = buildLabelStripPrompt(4);
    assert.match(prompt, /This image has 4 numbered rows/);
    assert.match(prompt, /exactly 4 entries in row order/);
    assert.match(prompt, /"rows": \[\{"row": <row number>, "seen"/);
    assert.match(prompt, /東 \/ 入 \/ 口 is 東入口/);
  });

  it("aligns readings to rows when the model skips empty rows and renumbers the rest", () => {
    // Rows expect 2, 6, 4 characters; the model skipped row 1 (no text) and numbered the rest 1, 2.
    const aligned = parseLabelStripReply(
      '```json\n{"rows":[{"row":1,"seen":"text","text":"レストコーナー","category":"landmark"},' +
        '{"row":2,"seen":"text","text":"東 / 入 / 口","name_en":"East Entrance","category":"landmark"}]}\n```',
      [2, 6.5, 3.2],
    );
    assert.equal(aligned[0], null);
    assert.equal(aligned[1].text, "レストコーナー");
    assert.deepEqual(aligned[2], { text: "東入口", nameEn: "East Entrance", category: "landmark" });
    assert.deepEqual(alignReadingsToRows([{ text: "ab" }, { text: "abcd" }], [0, 1], [2, 4, 4]), [0, 1]);
    assert.throws(() => parseLabelStripReply("no json", [2]), /no "rows" array/);
  });

  it("drops rows without letters and unknown categories become landmark", () => {
    const aligned = parseLabelStripReply('{"rows":[{"row":1,"text":""},{"row":2,"text":"・/","category":"x"},{"row":3,"text":"WC","category":"volcano"}]}', [2, 2, 2]);
    assert.deepEqual(aligned.slice(0, 2), [null, null]);
    assert.deepEqual(aligned[2], { text: "WC", nameEn: "", category: "landmark" });
  });

  it("places each read label at its box centre", () => {
    const boxes = [
      { minX: 100, minY: 200, maxX: 140, maxY: 214 },
      { minX: 500, minY: 400, maxX: 530, maxY: 420 },
    ];
    const pois = labelReadingsToPois(
      [{ boxIndices: [0, 1], readings: [{ text: "芝生広場", nameEn: "Lawn", category: "park" }, null] }],
      boxes,
      1000,
      1000,
    );
    assert.deepEqual(pois, [{ name: "芝生広場", nameEn: "Lawn", category: "park", uv: [0.12, 0.207], placement: "label" }]);
  });
});
