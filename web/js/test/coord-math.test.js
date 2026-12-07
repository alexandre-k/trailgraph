import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  parseCoordinateText,
  centerCrosshairToImagePixels,
  formatCypherForPoi,
  mergeMapHistory,
  removeHistoryEntries,
  normalizeRotationDeg,
  computeRotatedDimensions,
} from "../coord-math.js";

describe("parseCoordinateText", () => {
  it("parses plain lat, lon", () => {
    assert.deepEqual(parseCoordinateText("35.669050, 139.698500"), [35.66905, 139.6985]);
  });
  it("parses Google Maps @lat,lon", () => {
    assert.deepEqual(
      parseCoordinateText("https://www.google.com/maps/@35.66905,139.6985,17z"),
      [35.66905, 139.6985],
    );
  });
  it("parses q= lat,lon query", () => {
    assert.deepEqual(parseCoordinateText("https://maps.google.com/?q=35.67,139.70"), [35.67, 139.7]);
  });
  it("parses OSM hash map", () => {
    assert.deepEqual(
      parseCoordinateText("https://www.openstreetmap.org/#map=17/35.6690/139.6985"),
      [35.669, 139.6985],
    );
  });
  it("parses geo: URI", () => {
    assert.deepEqual(parseCoordinateText("geo:35.67,139.70"), [35.67, 139.7]);
  });
  it("rejects invalid latitude", () => {
    assert.equal(parseCoordinateText("99.0, 10.0"), null);
  });
  it("returns null for empty / garbage", () => {
    assert.equal(parseCoordinateText(""), null);
    assert.equal(parseCoordinateText("hello"), null);
    assert.equal(parseCoordinateText(null), null);
  });
});

describe("centerCrosshairToImagePixels", () => {
  const image = { naturalWidth: 1000, naturalHeight: 500 };
  const viewport = { width: 400, height: 200 };
  it("maps center at identity transform to image center", () => {
    const [px, py] = centerCrosshairToImagePixels(viewport, { x: 0, y: 0, scale: 1 }, image);
    assert.ok(Math.abs(px - 500) < 1);
    assert.ok(Math.abs(py - 250) < 1);
  });
  it("scales consistently with zoom", () => {
    const [px, py] = centerCrosshairToImagePixels(viewport, { x: 0, y: 0, scale: 2 }, image);
    assert.ok(px >= 0 && px <= 1000);
    assert.ok(py >= 0 && py <= 500);
  });
  it("returns null without image dimensions", () => {
    assert.equal(centerCrosshairToImagePixels(viewport, { x: 0, y: 0, scale: 1 }, null), null);
  });
});

describe("formatCypherForPoi", () => {
  it("embeds POI name", () => {
    const q = formatCypherForPoi("Pond Overlook");
    assert.match(q, /Pond Overlook/);
    assert.match(q, /PATH_TO/);
  });
});

describe("removeHistoryEntries", () => {
  it("removes listed ids and keeps order of the rest", () => {
    const items = [{ id: "a" }, { id: "b" }, { id: "c" }];
    assert.deepEqual(
      removeHistoryEntries(items, ["b"]).map((item) => item.id),
      ["a", "c"],
    );
  });
  it("drops malformed entries and tolerates missing inputs", () => {
    assert.deepEqual(removeHistoryEntries([null, { title: "x" }, { id: "a" }], []), [{ id: "a" }]);
    assert.deepEqual(removeHistoryEntries(undefined, ["a"]), []);
  });
  it("filters remote entries pending deletion after a merge", () => {
    const merged = mergeMapHistory([], [{ id: "gone", created_at: 2 }, { id: "kept", created_at: 1 }]);
    assert.deepEqual(
      removeHistoryEntries(merged, ["gone"]).map((item) => item.id),
      ["kept"],
    );
  });
});

describe("mergeMapHistory", () => {
  it("merges local and remote unique by id, newest first", () => {
    const local = [
      { id: "a", title: "A", timestamp: 100 },
      { id: "b", title: "B", timestamp: 50 },
    ];
    const remote = [
      { id: "c", name: "C", created_at: 200 },
      { id: "a", name: "A-remote", created_at: 150, poi_count: 6, image_url: "/api/maps/a/image" },
    ];
    const merged = mergeMapHistory(local, remote);
    assert.equal(merged[0].id, "c");
    const mergedA = merged.find((entry) => entry.id === "a");
    assert.equal(mergedA.title, "A");
    assert.equal(mergedA.poiCount, 6);
    assert.equal(mergedA.imageUrl, "/api/maps/a/image");
    assert.equal(merged.length, 3);
  });

  it("scales Unix-second timestamps into milliseconds and preserves bounds", () => {
    const remote = [
      {
        id: "map-1",
        name: "Hakuba",
        created_at: 1700000000,
        map_type: "ski",
        node_count: 42,
        poi_count: 8,
        edge_count: 45,
        bounds: { min_lat: 36.69, max_lat: 36.71, min_lon: 137.82, max_lon: 137.84 },
      },
    ];
    const merged = mergeMapHistory([], remote);
    assert.equal(merged[0].timestamp, 1700000000000);
    assert.equal(merged[0].mapType, "ski");
    assert.equal(merged[0].poiCount, 8);
    assert.equal(merged[0].bounds.min_lat, 36.69);
  });
});

describe("normalizeRotationDeg & computeRotatedDimensions", () => {
  it("normalizes angles into [-180, 180]", () => {
    assert.equal(normalizeRotationDeg(0), 0);
    assert.equal(normalizeRotationDeg(90), 90);
    assert.equal(normalizeRotationDeg(270), -90);
    assert.equal(normalizeRotationDeg(-270), 90);
    assert.equal(normalizeRotationDeg(180), 180);
    assert.equal(normalizeRotationDeg(-180), -180);
  });

  it("swaps width and height for +/-90 degree rotations", () => {
    assert.deepEqual(computeRotatedDimensions(800, 600, 0), { width: 800, height: 600 });
    assert.deepEqual(computeRotatedDimensions(800, 600, 90), { width: 600, height: 800 });
    assert.deepEqual(computeRotatedDimensions(800, 600, -90), { width: 600, height: 800 });
    assert.deepEqual(computeRotatedDimensions(800, 600, 180), { width: 800, height: 600 });
  });

  it("expands bounding box for diagonal rotations", () => {
    const rotated = computeRotatedDimensions(100, 100, 45);
    assert.equal(rotated.width, 141);
    assert.equal(rotated.height, 141);
  });
});
