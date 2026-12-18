import test from "node:test";
import assert from "node:assert/strict";
import {
  describeDetectionCheck,
  describeSimilarity,
  describeTolerance,
  findSimilarityRow,
  formatLength,
  formatShare,
  SIMILARITY_STYLES,
  similarityOverlayItems,
  similaritySections,
} from "../osm-similarity.js";

const report = {
  georeference_error_m: 6.3,
  georeference_error_source: "estimated",
  tolerance_m: 12.7,
  precision: 0.585,
  recall: 0.158,
  agreement: 0.248,
  trails_to_check_count: 2,
  trails_to_check: [
    {
      id: "check:e1:3",
      path_ids: ["e1", "e2"],
      length_m: 936,
      joins: 3,
      lines: [
        [
          [35.71, 139.97],
          [35.711, 139.971],
        ],
        [[35.711, 139.971]],
      ],
      summary: "road, 936 m: joins OSM at 3 points but OSM has no path along it",
    },
  ],
  osm_ways_not_on_map_count: 1,
  osm_ways_not_on_map: [
    {
      id: "osm:way/42",
      osm_id: 42,
      length_m: 1130,
      coverage: 0.05,
      added_from_osm: true,
      line: [
        [35.72, 139.98],
        [35.721, 139.981],
      ],
      summary: "OSM secondary, 1130 m: not traced from the photo (the map has it from the OSM merge)",
    },
  ],
  detection_check: { hidden: 9, found: 8, recall: 8 / 9, missed: [{ osm_id: 7, name: null, length_m: 81 }] },
};

test("shares and lengths read as people say them", () => {
  assert.equal(formatShare(0.585), "59 %");
  assert.equal(formatShare(null), "–");
  assert.equal(formatLength(936.4), "936 m");
  assert.equal(formatLength(3210), "3.2 km");
});

test("the headline gives agreement and both directions", () => {
  assert.equal(describeSimilarity(report), "Agreement 25 % · OSM has 59 % of the traced trails · the photo shows 16 % of OSM's");
  assert.equal(describeSimilarity({ precision: null }), "No traced trails to compare with OSM");
  assert.equal(describeSimilarity(null), "");
});

test("the tolerance line says where the georeference error came from", () => {
  assert.equal(describeTolerance(report), "Georeference error ≈ 6 m (estimated from this map) · match distance 13 m");
  assert.equal(
    describeTolerance({ ...report, georeference_error_source: "default", georeference_error_m: 10, tolerance_m: 20 }),
    "Georeference error ≈ 10 m (default: too little overlap to estimate) · match distance 20 m",
  );
});

test("the detection check reads as a test result, or nothing", () => {
  assert.equal(
    describeDetectionCheck(report.detection_check),
    "Test: 8 of 9 OSM ways hidden from the comparison came back as trails to check (89 %)",
  );
  assert.equal(describeDetectionCheck({ hidden: 1, found: 1, recall: 1 }).includes("1 of 1 OSM way hidden"), true);
  assert.equal(describeDetectionCheck(null), null);
  assert.equal(describeDetectionCheck({ hidden: 0, found: 0, recall: 0 }), null);
});

test("sections list both directions with their totals", () => {
  const sections = similaritySections(report);
  assert.deepEqual(
    sections.map((section) => [section.id, section.total, section.rows.length]),
    [
      ["check", 2, 1],
      ["osm", 1, 1],
    ],
  );
  assert.equal(sections[0].rows[0].meta, "936 m · 2 edges");
  assert.equal(sections[1].rows[0].meta, "1.1 km · 5 % traced · way/42");
  assert.deepEqual(similaritySections(null), []);
});

test("the overlay draws lines only, in each list's style", () => {
  const items = similarityOverlayItems(report);
  assert.deepEqual(
    items.map((entry) => [entry.itemId, entry.shapes.length, entry.shapes[0].style]),
    [
      ["check:e1:3", 1, SIMILARITY_STYLES.check],
      ["osm:way/42", 1, SIMILARITY_STYLES.osm],
    ],
  );
  assert.equal(items[0].shapes[0].kind, "line");
});

test("rows are found by id in either list", () => {
  assert.equal(findSimilarityRow(report, "osm:way/42").section, "osm");
  assert.equal(findSimilarityRow(report, "check:e1:3").section, "check");
  assert.equal(findSimilarityRow(report, "nope"), null);
});
