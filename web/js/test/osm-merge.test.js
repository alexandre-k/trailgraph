import test from "node:test";
import assert from "node:assert/strict";
import {
  applyTagOverrides,
  availableDecisions,
  baseTagsFor,
  buildReviewRequest,
  buildTagDiffRows,
  buildUploadRequest,
  describeGeometry,
  describeSeed,
  exportFileName,
  groupReviewItems,
  itemLatLngs,
  lifecycleTags,
  overlayShapesFor,
  OSM_STATUS_STYLES,
  summarizeCounts,
  tagOverridesFromEdits,
  validateUploadRequest,
} from "../osm-merge.js";

const toilet = {
  item_id: "poi:p1",
  feature_class: "poi",
  status: "modified",
  effective_status: "modified",
  name: "第1トイレ",
  osm: { osm_type: "node", osm_id: 2001, version: 5 },
  osm_tags: { amenity: "toilets", opening_hours: "24/7" },
  proposed_tags: { amenity: "toilets", opening_hours: "24/7", name: "第1トイレ" },
  final_tags: { amenity: "toilets", opening_hours: "24/7", name: "第1トイレ" },
  trailgraph_lines: [[[35.72, 139.98]]],
  osm_line: [[35.72003, 139.98]],
  geometry: null,
  delete_blocker: null,
  review: { decision: "pending", removal_action: "none", tag_overrides: {}, apply_geometry: false },
  exportable: false,
};

const missingLift = {
  ...toilet,
  item_id: "osm:way/60",
  feature_class: "lift",
  status: "candidate_removed",
  effective_status: "candidate_removed",
  name: "第5リフト",
  osm: { osm_type: "way", osm_id: 60, version: 12 },
  osm_tags: { aerialway: "chair_lift", name: "第5リフト" },
  proposed_tags: { "disused:aerialway": "chair_lift", name: "第5リフト" },
  trailgraph_lines: [],
  osm_line: [[36.745, 138.1], [36.755, 138.1]],
  delete_blocker: "it is a member of relation/500",
};

test("review sections: pending items to review, approved, matched, ignored and uploaded apart", () => {
  const items = [
    toilet,
    { ...toilet, item_id: "poi:p2", exportable: true, review: { decision: "approved" } },
    { ...toilet, item_id: "way:9", status: "matched", effective_status: "matched" },
    { ...toilet, item_id: "poi:p3", review: { decision: "ignored" } },
    { ...toilet, item_id: "poi:p4", effective_status: "uploaded", review: { decision: "uploaded" } },
  ];
  assert.deepEqual(
    groupReviewItems(items).map((section) => [section.id, section.items.map((item) => item.item_id)]),
    [
      ["review", ["poi:p1"]],
      ["approved", ["poi:p2"]],
      ["matched", ["way:9"]],
      ["ignored", ["poi:p3"]],
      ["uploaded", ["poi:p4"]],
    ],
  );
});

test("tag table lists changed tags first, with OSM's and the proposed values", () => {
  const rows = buildTagDiffRows(toilet);
  assert.deepEqual(rows[0], { key: "name", osmValue: null, proposedValue: "第1トイレ", changed: true });
  assert.ok(rows.slice(1).every((row) => !row.changed));
});

test("edits become overrides that reproduce the edited tags, removals included", () => {
  const base = baseTagsFor(toilet, "none");
  const edited = { amenity: "toilets", name: "第一トイレ", wheelchair: "no", opening_hours: "" };
  const overrides = tagOverridesFromEdits(base, edited);
  assert.deepEqual(overrides, { name: "第一トイレ", wheelchair: "no", opening_hours: "" });
  assert.deepEqual(applyTagOverrides(base, overrides), { amenity: "toilets", name: "第一トイレ", wheelchair: "no" });
  assert.deepEqual(tagOverridesFromEdits(base, { ...base }), {});
});

test("deprecation uses OSM lifecycle prefixes like the server", () => {
  assert.deepEqual(lifecycleTags({ aerialway: "chair_lift", highway: "path", name: "X" }), {
    "disused:aerialway": "chair_lift",
    "abandoned:highway": "path",
    name: "X",
  });
  assert.deepEqual(baseTagsFor(missingLift, "deprecate"), { "disused:aerialway": "chair_lift", name: "第5リフト" });
});

test("decisions: a missing feature cannot be approved as is, and a relation member is never deleted", () => {
  const forMissing = availableDecisions(missingLift);
  assert.equal(forMissing.approve, false);
  assert.equal(forMissing.deprecate, true);
  assert.equal(forMissing.delete, false);
  assert.match(forMissing.deleteBlocker, /relation\/500/);
  const forNew = availableDecisions({ ...toilet, osm: null, status: "new" });
  assert.equal(forNew.deprecate, false);
  assert.equal(forNew.delete, false);
  assert.equal(availableDecisions({ ...toilet, review: { decision: "uploaded" } }).approve, false);
});

test("requests carry only what was given, and unknown decisions are refused", () => {
  assert.deepEqual(buildReviewRequest("poi:p1", "approve", { tagOverrides: { wheelchair: "no" }, note: "  " }), {
    item_id: "poi:p1",
    decision: "approve",
    tag_overrides: { wheelchair: "no" },
  });
  assert.deepEqual(
    buildReviewRequest("poi:p1", "pending", { surveyPosition: { lat: 35.7, lon: 139.9, accuracyM: 4.5 } }).survey_position,
    { lat: 35.7, lon: 139.9, accuracy_m: 4.5 },
  );
  assert.throws(() => buildReviewRequest("poi:p1", "merge"), /unknown/);
});

test("uploads need a token, a real comment, and confirmation for the live map", () => {
  const ready = { accessToken: "t", changesetComment: "Fix toilet names (park board survey)", target: "sandbox" };
  assert.equal(validateUploadRequest(ready), null);
  assert.match(validateUploadRequest({ ...ready, accessToken: " " }), /token/);
  assert.match(validateUploadRequest({ ...ready, changesetComment: "fix" }), /comment/);
  assert.match(validateUploadRequest({ ...ready, target: "production" }), /live OpenStreetMap/);
  assert.equal(validateUploadRequest({ ...ready, target: "production", confirmProduction: true }), null);
  assert.deepEqual(buildUploadRequest({ ...ready, confirmProduction: true }), {
    access_token: "t",
    changeset_comment: "Fix toilet names (park board survey)",
    target: "sandbox",
    confirm_production: false,
  });
});

test("overlay: removals draw OSM's geometry dashed, geometry fixes add OSM's line as reference", () => {
  const [removal] = overlayShapesFor(missingLift);
  assert.equal(removal.kind, "line");
  assert.equal(removal.style.dashArray, OSM_STATUS_STYLES.candidate_removed.dashArray);
  assert.deepEqual(removal.latLngs, missingLift.osm_line);
  const moved = overlayShapesFor({ ...toilet, geometry: { offset_m: 14, is_verified: true } });
  assert.deepEqual(moved.map((shape) => [shape.kind, shape.isPrimary]), [["point", true], ["point", false]]);
  assert.equal(moved[0].style.color, "#FF9500");
  assert.equal(itemLatLngs(missingLift).length, 2);
});

test("plain-language lines", () => {
  assert.equal(summarizeCounts({ new: 3, modified: 1, candidate_removed: 2, matched: 0 }), "3 new · 1 modified · 2 missing");
  assert.equal(describeSeed(null), "No OSM data yet: fetch it to compare");
  assert.equal(describeSeed({ element_count: 120, fetched_at: 1000 }, 1300), "OSM data: 120 elements · fetched 5 min ago");
  assert.match(describeGeometry({ ...toilet, geometry: { offset_m: 14.2, is_verified: false } }), /signboard, not a survey/);
  assert.equal(exportFileName("map-1/x", "osc"), "map-1_x.osc");
  assert.equal(exportFileName("map-1", "geojson"), "map-1.osm-review.geojson");
});

test("focus box widens a single place to street level and keeps long lines whole", async () => {
  const { focusLatLngs } = await import("../osm-merge.js");
  const single = focusLatLngs({ trailgraph_lines: [[[35.72, 139.98]]], osm_line: [] });
  assert.equal(single.length, 3);
  const spanMeters = (single[2][0] - single[1][0]) * 111320;
  assert.ok(Math.abs(spanMeters - 160) < 1, spanMeters);
  const line = focusLatLngs(missingLift);
  assert.ok(line[line.length - 1][0] - line[line.length - 2][0] < 0.01);
  assert.deepEqual(focusLatLngs({ trailgraph_lines: [], osm_line: [] }), []);
});
