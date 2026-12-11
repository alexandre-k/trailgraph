import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildDatabaseFileName,
  buildShareFileName,
  combineShareBundles,
  describeImportOutcome,
  describeImportResult,
  importedMapIds,
  isDatabaseFile,
  parseShareBundleText,
  buildShareFileCandidates,
  pickShareableFile,
  prepareClipboardPayload,
  stripBundleImages,
  ANDROID_CLIPBOARD_MAX_BYTES,
  summarizeShareBundle,
} from "../share-bundle.js";

function entry(mapId, name, imageBase64 = null) {
  return {
    map: { id: mapId, name, created_at: 1, transform_json: "{}" },
    counts: { pois: 2, junctions: 3 },
    nodes: [],
    relationships: [{ type: "PATH_TO", from: "a", to: "b", properties: {} }],
    image: imageBase64 ? { mime: "image/jpeg", base64: imageBase64 } : null,
  };
}

describe("share bundles", () => {
  it("combines per-map bundles without duplicate maps", () => {
    const combined = combineShareBundles(
      [{ maps: [entry("m1", "A")] }, { maps: [entry("m2", "B"), entry("m1", "A")] }],
      1700000000,
    );
    assert.equal(combined.format, "trailgraph.share");
    assert.deepEqual(combined.maps.map((item) => item.map.id), ["m1", "m2"]);
    assert.deepEqual(summarizeShareBundle(combined), { maps: 2, pois: 4, junctions: 6, relationships: 2, images: 0 });
  });
  it("strips images but keeps calibration and graph", () => {
    const stripped = stripBundleImages({ maps: [entry("m1", "A", "QUJD")] });
    assert.equal(stripped.maps[0].image, null);
    assert.equal(stripped.maps[0].image_omitted, true);
    assert.equal(stripped.maps[0].map.transform_json, "{}");
    assert.equal(stripped.maps[0].relationships.length, 1);
  });
  it("compacts heavy clipboard payloads automatically", () => {
    const heavy = combineShareBundles([{ maps: [entry("m1", "A", "x".repeat(2000))] }], 1);
    const small = prepareClipboardPayload(heavy, { thresholdBytes: 100000 });
    assert.equal(small.compacted, false);
    const compact = prepareClipboardPayload(heavy, { thresholdBytes: 1000 });
    assert.equal(compact.compacted, true);
    assert.ok(compact.byteLength < compact.fullByteLength);
    assert.equal(JSON.parse(compact.text).maps[0].image, null);
    assert.equal(prepareClipboardPayload(heavy, { forceCompact: true }).compacted, true);
  });
  it("parses bundles and single entries, rejecting junk", () => {
    const bundle = combineShareBundles([{ maps: [entry("m1", "A")] }], 1);
    assert.equal(parseShareBundleText(JSON.stringify(bundle)).maps.length, 1);
    assert.equal(parseShareBundleText(JSON.stringify(entry("m9", "Z"))).maps[0].map.id, "m9");
    assert.throws(() => parseShareBundleText(""), /empty/);
    assert.throws(() => parseShareBundleText("{oops"), /valid JSON/);
    assert.throws(() => parseShareBundleText('{"format":"other","maps":[]}'), /Unsupported/);
    assert.throws(() => parseShareBundleText('{"maps":[{}]}'), /no maps/);
  });
  it("names files and describes import results", () => {
    const date = new Date(2026, 11, 8);
    assert.equal(
      buildShareFileName({ maps: [entry("m1", "Gyoda Park!")] }, date),
      "trailgraph-gyoda-park-20261208.trailgraph.json",
    );
    assert.equal(
      buildShareFileName({ maps: [entry("m1", "A"), entry("m2", "B")] }, date),
      "trailgraph-2-maps-20261208.trailgraph.json",
    );
    const response = {
      imported: [{ map_id: "m1" }, { map_id: "m2-import-1" }],
      totals: { maps_added: 1, maps_merged: 1, pois_added: 3, junctions_added: 10, relationships_added: 12, nodes_kept: 40 },
    };
    assert.equal(
      describeImportResult(response),
      "Imported 1 new map · 1 map merged · 3 POIs · 22 path elements · 40 local kept",
    );
    assert.deepEqual(importedMapIds(response), ["m1", "m2-import-1"]);
  });
});

describe("LocalSend file sharing", () => {
  const createFile = (candidate) => ({ name: candidate.fileName, type: candidate.mimeType });
  // Chrome on Android: allowlisted MIME type and extension both required.
  const chromeAndroidCanShare = ({ files }) =>
    files.every((file) => file.type === "text/plain" && /\.(txt|text)$/.test(file.name));
  const safariCanShare = ({ files }) => files.every((file) => file.type === "application/json");

  it("keeps .trailgraph.json as application/json where the browser accepts it", () => {
    const picked = pickShareableFile(buildShareFileCandidates("trailgraph-hakuba-20261208.trailgraph.json"), createFile, safariCanShare);
    assert.deepEqual(picked.candidate, { fileName: "trailgraph-hakuba-20261208.trailgraph.json", mimeType: "application/json" });
  });

  it("falls back to a text/plain .txt file for Chrome's share allowlist", () => {
    const picked = pickShareableFile(buildShareFileCandidates("trailgraph-hakuba-20261208.trailgraph.json"), createFile, chromeAndroidCanShare);
    assert.deepEqual(picked.candidate, { fileName: "trailgraph-hakuba-20261208.trailgraph.json.txt", mimeType: "text/plain" });
  });

  it("returns null when files cannot be shared or canShare throws", () => {
    const candidates = buildShareFileCandidates("a.trailgraph.json");
    assert.equal(pickShareableFile(candidates, createFile, () => false), null);
    assert.equal(pickShareableFile(candidates, createFile, () => { throw new TypeError("no files"); }), null);
    assert.equal(pickShareableFile(candidates, createFile, null), null);
  });

  it("flags clipboard copies that exceed the Android clipboard limit", () => {
    const bigNodes = Array.from({ length: 12000 }, (_, nodeIndex) => ({ labels: ["Junction"], properties: { id: "j" + nodeIndex, lat: 36.7, lon: 137.8, px_x: 1, px_y: 2 } }));
    const heavy = combineShareBundles([{ maps: [{ ...entry("m1", "Huge"), nodes: bigNodes }] }], 1);
    const payload = prepareClipboardPayload(heavy, { maxBytes: ANDROID_CLIPBOARD_MAX_BYTES });
    assert.equal(payload.tooLarge, true);
    assert.equal(prepareClipboardPayload(heavy).tooLarge, false);
  });
});

describe("database export", () => {
  it("names the file with the local date and time", () => {
    assert.equal(buildDatabaseFileName(new Date(2026, 11, 8, 9, 5)), "trailgraph-20261208-0905.rl");
    assert.equal(buildDatabaseFileName(new Date(2026, 0, 31, 23, 59)), "trailgraph-20260131-2359.rl");
  });
});

describe("Whole-database .rl import", () => {
  const bytesOf = (text) => new TextEncoder().encode(text);

  it("sends .rl files and binary files to the database import, JSON to the bundle import", () => {
    const relateHeader = new Uint8Array([0x4d, 0x44, 0x42, 0x43, 0x4c, 0x42, 0x30, 0x31, 0x01, 0x00]);
    assert.equal(isDatabaseFile("trailgraph-20261211-0902.rl", relateHeader), true);
    assert.equal(isDatabaseFile("BACKUP.RL", bytesOf("{")), true, "the name decides first");
    assert.equal(isDatabaseFile("download", relateHeader), true, "a renamed .rl is still a database");
    assert.equal(isDatabaseFile("map.trailgraph.json", bytesOf('{"format":"trailgraph.share"}')), false);
    assert.equal(isDatabaseFile("map.trailgraph.json.txt", bytesOf('\uFEFF \n {"maps":[]}')), false);
    assert.equal(isDatabaseFile("maps.json", bytesOf("[{}]")), false);
    assert.equal(isDatabaseFile("empty.json", bytesOf("  \n")), false, "blank files get the JSON error");
    assert.equal(isDatabaseFile("", new Uint8Array(0)), false);
  });

  it("describes skipped maps and notes after the totals", () => {
    const response = {
      totals: { maps_added: 2, pois_added: 207, junctions_added: 2070, relationships_added: 5727 },
      errors: [],
      notes: ["1 map without a photo in the file"],
    };
    assert.equal(
      describeImportOutcome(response),
      "Imported 2 new maps · 207 POIs · 7797 path elements · 1 map without a photo in the file",
    );
    assert.equal(
      describeImportOutcome({ totals: { maps_merged: 1 }, errors: ["map x has no calibration transform"] }),
      "Imported 1 map merged · 0 POIs · 0 path elements · 1 skipped: map x has no calibration transform",
    );
  });
});
