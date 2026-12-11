import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildBrowserDatabaseExport,
  buildImportedLocalMapRecords,
  buildLocalMapRecords,
  createLocalMapId,
  decodeEncodedPhoto,
  describeLocalMapImport,
  encodePhotoBlob,
  planLocalMapImport,
  isLocalMapId,
  localMapToHistoryItem,
  sortLocalMapSummaries,
} from "../local-maps.js";

const SCAN = {
  displayAnchor1Pixel: [10, 20],
  anchor1Gps: [35.0, 139.0],
  displayAnchor2Pixel: [300, 400],
  anchor2Gps: [35.002, 139.004],
  displayImageWidth: 640,
  displayImageHeight: 480,
};
const PLAIN_GRAPH = { version: 1, planeOrigin: [35, 139], nodes: [{ id: "a" }, { id: "b" }, { id: "p", label: "POI" }], edges: [] };
const SUMMARY = { poiCount: 1, edgeCount: 4, lengthM: 321.5 };

describe("Maps kept in the browser", () => {
  it("makes distinct local ids that never look like server ids", () => {
    const firstId = createLocalMapId(1_700_000_000_000, 0.25);
    assert.match(firstId, /^local-[0-9a-z]+-[0-9a-z]{6}$/);
    assert.notEqual(createLocalMapId(1_700_000_000_000, 0.5), firstId);
    assert.ok(isLocalMapId(firstId));
    assert.ok(!isLocalMapId("scan-1730000000"));
    assert.ok(!isLocalMapId(null));
  });

  it("splits a scan into a History summary and a payload with the overlay pins", () => {
    const photo = { type: "image/jpeg" };
    const { summary, payload } = buildLocalMapRecords({
      id: "local-x",
      title: "Gyoda park",
      createdAtMs: 1000,
      plainGraph: PLAIN_GRAPH,
      report: { connectedShare: 0.8 },
      summary: SUMMARY,
      scan: SCAN,
      photo,
    });
    const { center, ...summaryRest } = summary;
    assert.ok(Math.abs(center[0] - 35.001) < 1e-9 && Math.abs(center[1] - 139.002) < 1e-9);
    assert.deepEqual(summaryRest, {
      id: "local-x",
      title: "Gyoda park",
      createdAtMs: 1000,
      mapType: "auto",
      vlmStatus: "",
      nodeCount: 3,
      poiCount: 1,
      edgeCount: 4,
      lengthM: 321.5,
    });
    assert.equal(payload.id, "local-x");
    assert.equal(payload.graph, PLAIN_GRAPH);
    assert.equal(payload.photo, photo);
    assert.deepEqual(payload.overlay, {
      anchor1Pixel: [10, 20],
      anchor1Gps: [35.0, 139.0],
      anchor2Pixel: [300, 400],
      anchor2Gps: [35.002, 139.004],
      imageWidth: 640,
      imageHeight: 480,
    });
    assert.notEqual(payload.overlay.anchor1Pixel, SCAN.displayAnchor1Pixel, "pins are copied, not shared");
  });

  it("names an untitled scan by its time and lists maps newest first in History's shape", () => {
    const { summary } = buildLocalMapRecords({ id: "local-y", title: "", createdAtMs: 5000, plainGraph: PLAIN_GRAPH, summary: SUMMARY, scan: SCAN, photo: null });
    assert.match(summary.title, /^Scan /);
    const item = localMapToHistoryItem(summary);
    assert.equal(item.timestamp, 5000);
    assert.equal(item.vlmStatus, "on-device");
    assert.equal(item.storedInBrowser, true);
    const ordered = sortLocalMapSummaries([{ id: "old", createdAtMs: 1 }, { id: "new", createdAtMs: 9 }, { id: "mid", createdAtMs: 5 }]);
    assert.deepEqual(ordered.map((entry) => entry.id), ["new", "mid", "old"]);
  });
});

describe("trailgraph.rl export request", () => {
  it("sends graphs, pins and sizes in the server's field names, and a photo only when given", () => {
    const { summary, payload } = buildLocalMapRecords({
      id: "local-z",
      title: "Gyoda",
      createdAtMs: 1_765_000_000_000,
      mapType: "park",
      vlmStatus: "on-device+vlm",
      plainGraph: PLAIN_GRAPH,
      summary: SUMMARY,
      scan: SCAN,
      photo: { type: "image/jpeg", size: 2_000_000 },
    });
    const request = buildBrowserDatabaseExport([{ summary, payload }]);
    assert.deepEqual(request, {
      maps: [
        {
          id: "local-z",
          name: "Gyoda",
          map_type: "park",
          vlm_status: "on-device+vlm",
          created_at_ms: 1_765_000_000_000,
          image_width: 640,
          image_height: 480,
          anchor1_px: [10, 20],
          anchor1_gps: [35.0, 139.0],
          anchor2_px: [300, 400],
          anchor2_gps: [35.002, 139.004],
          graph: PLAIN_GRAPH,
        },
      ],
    });
    assert.ok(!JSON.stringify(request).includes("image/jpeg"));

    const withPhoto = buildBrowserDatabaseExport([{ summary, payload }], new Map([["local-z", { mime: "image/jpeg", base64: "/9j/" }]]));
    assert.deepEqual(withPhoto.maps[0].photo, { mime: "image/jpeg", base64: "/9j/" });
  });

  it("encodes a photo to base64 and back, byte for byte", async () => {
    const photoBytes = new Uint8Array(100_000);
    for (let index = 0; index < photoBytes.length; index += 1) photoBytes[index] = (index * 7919) % 256;
    const encoded = await encodePhotoBlob(new Blob([photoBytes], { type: "image/png" }));
    assert.equal(encoded.mime, "image/png");
    assert.equal(encoded.base64, Buffer.from(photoBytes).toString("base64"));
    const decoded = decodeEncodedPhoto(encoded);
    assert.equal(decoded.type, "image/png");
    assert.deepEqual(new Uint8Array(await decoded.arrayBuffer()), photoBytes);
    assert.equal(decodeEncodedPhoto(null), null);
    assert.equal(decodeEncodedPhoto({ mime: "image/jpeg", base64: "not base64!" }), null);
    assert.equal(decodeEncodedPhoto({ mime: "text/html", base64: "/9j/" }).type, "image/jpeg");
  });
});

describe("Importing a .rl file into the browser", () => {
  const importedMap = (id) => ({
    id,
    source_map_id: id.replace(/^local-/, ""),
    name: "Niseko",
    map_type: "ski",
    vlm_status: "live",
    created_at_ms: 1_796_945_050_000,
    image_width: 1734,
    image_height: 1920,
    anchor1_px: [0, 0],
    anchor1_gps: [42.9, 140.6],
    anchor2_px: [1734, 1920],
    anchor2_gps: [42.83, 140.74],
    graph: PLAIN_GRAPH,
  });

  it("stores only maps this browser does not have yet", () => {
    const plan = planLocalMapImport(
      [importedMap("local-map-1"), importedMap("local-map-2"), importedMap("local-map-2"), { id: "map-3", graph: PLAIN_GRAPH }, null],
      new Set(["local-map-1"]),
    );
    assert.deepEqual(plan.toStore.map((browserMap) => browserMap.id), ["local-map-2"]);
    assert.deepEqual(plan.alreadyStoredIds, ["local-map-1", "local-map-2"]);
  });

  it("keeps the imported map's calibration, counts and date, without a photo", () => {
    const { summary, payload } = buildImportedLocalMapRecords(importedMap("local-map-1"), SUMMARY);
    assert.equal(summary.id, "local-map-1");
    assert.equal(summary.title, "Niseko");
    assert.equal(summary.mapType, "ski");
    assert.equal(summary.createdAtMs, 1_796_945_050_000);
    assert.equal(summary.nodeCount, 3);
    assert.ok(Math.abs(summary.center[0] - 42.865) < 1e-9 && Math.abs(summary.center[1] - 140.67) < 1e-9, String(summary.center));
    assert.equal(payload.photo, null);
    assert.equal(payload.report, null);
    assert.deepEqual(payload.overlay, {
      anchor1Pixel: [0, 0],
      anchor1Gps: [42.9, 140.6],
      anchor2Pixel: [1734, 1920],
      anchor2Gps: [42.83, 140.74],
      imageWidth: 1734,
      imageHeight: 1920,
    });
    assert.equal(payload.graph, PLAIN_GRAPH);
  });

  it("stores the photo the file carries", async () => {
    const withPhoto = { ...importedMap("local-map-1"), photo: { mime: "image/jpeg", base64: Buffer.from([0xff, 0xd8, 0xff]).toString("base64") } };
    const { payload } = buildImportedLocalMapRecords(withPhoto, SUMMARY);
    assert.equal(payload.photo.type, "image/jpeg");
    assert.deepEqual([...new Uint8Array(await payload.photo.arrayBuffer())], [0xff, 0xd8, 0xff]);
  });

  it("describes what the import did", () => {
    assert.equal(
      describeLocalMapImport({ addedIds: ["a", "b"], alreadyStoredIds: ["c"], skipped: [] }),
      "Imported 2 maps · 1 already in this browser",
    );
    assert.equal(
      describeLocalMapImport({ addedIds: ["a", "b"], alreadyStoredIds: [], skipped: [], withoutPhotoCount: 1 }),
      "Imported 2 maps · 1 without a photo in the file",
    );
    assert.equal(
      describeLocalMapImport({ addedIds: [], alreadyStoredIds: ["c"], skipped: ["map-9: no calibration"] }),
      "No new maps · 1 already in this browser · 1 skipped: map-9: no calibration",
    );
  });
});
