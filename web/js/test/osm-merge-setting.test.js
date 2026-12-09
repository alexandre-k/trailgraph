import test from "node:test";
import assert from "node:assert/strict";
import {
  buildOsmMergeFlag,
  buildReextractBody,
  DEFAULT_OSM_MERGE_ENABLED,
  describeOsmMergeResult,
  describeOsmMergeSetting,
  loadOsmMergeEnabled,
  OSM_MERGE_STORAGE_KEY,
  saveOsmMergeEnabled,
} from "../osm-merge-setting.js";

function memoryStorage() {
  const values = new Map();
  return {
    getItem: (key) => (values.has(key) ? values.get(key) : null),
    setItem: (key, value) => values.set(key, String(value)),
  };
}

test("OSM merge is on until the user turns it off, and the choice is kept", () => {
  const storage = memoryStorage();
  assert.equal(DEFAULT_OSM_MERGE_ENABLED, true);
  assert.equal(loadOsmMergeEnabled(storage), true);
  assert.equal(loadOsmMergeEnabled(null), true);
  saveOsmMergeEnabled(storage, false);
  assert.equal(storage.getItem(OSM_MERGE_STORAGE_KEY), "false");
  assert.equal(loadOsmMergeEnabled(storage), false);
  saveOsmMergeEnabled(storage, true);
  assert.equal(loadOsmMergeEnabled(storage), true);
  const brokenStorage = { getItem: () => { throw new Error("denied"); }, setItem: () => { throw new Error("denied"); } };
  assert.equal(loadOsmMergeEnabled(brokenStorage), true);
  saveOsmMergeEnabled(brokenStorage, false);
});

test("the scan and refresh requests carry the setting", () => {
  assert.deepEqual(buildOsmMergeFlag(true), { use_osm_merge: true });
  assert.deepEqual(buildOsmMergeFlag(undefined), { use_osm_merge: false });
  assert.deepEqual(buildReextractBody(true), { osm_merge: true });
  assert.deepEqual(buildReextractBody(false), { osm_merge: false });
  assert.match(describeOsmMergeSetting(true), /merged in/);
  assert.match(describeOsmMergeSetting(false), /off/);
});

test("merge results read as one line", () => {
  assert.equal(describeOsmMergeResult(null), "");
  assert.equal(describeOsmMergeResult({ status: "merged", paths_added: 0, pois_added: 0, pois_named: 0 }), "OSM: nothing missing");
  assert.equal(
    describeOsmMergeResult({ status: "merged", paths_added: 3, path_length_m: 1840.2, pois_added: 1, pois_named: 2 }),
    "OSM added 3 paths (1.8 km) + 1 place · named 2 POIs",
  );
  assert.equal(describeOsmMergeResult({ status: "merged", paths_added: 1, path_length_m: 42.4 }), "OSM added 1 path (42 m)");
  assert.equal(describeOsmMergeResult({ status: "merged", pois_named: 1 }), "OSM · named 1 POI");
  assert.equal(describeOsmMergeResult({ status: "failed", error: "Overpass answered HTTP 429" }), "OSM merge skipped: Overpass answered HTTP 429");
  assert.ok(describeOsmMergeResult({ status: "failed", error: "x".repeat(300) }).length < 150);
});
