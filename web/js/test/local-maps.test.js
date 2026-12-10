import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildBrowserDatabaseExport,
  buildLocalMapRecords,
  createLocalMapId,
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
  it("sends graphs, pins and sizes in the server's field names, never photos", () => {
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
  });
});
