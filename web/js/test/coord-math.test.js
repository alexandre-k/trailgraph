import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  parseCoordinateText,
  centerCrosshairToImagePixels,
  formatCypherForPoi,
  mergeMapHistory,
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

describe("mergeMapHistory", () => {
  it("merges local and remote unique by id, newest first", () => {
    const local = [
      { id: "a", title: "A", timestamp: 100 },
      { id: "b", title: "B", timestamp: 50 },
    ];
    const remote = [
      { id: "c", name: "C", created_at: 200 },
      { id: "a", name: "A-remote", created_at: 150 },
    ];
    const merged = mergeMapHistory(local, remote);
    assert.equal(merged[0].id, "c");
    assert.equal(merged.find((x) => x.id === "a").title, "A");
    assert.equal(merged.length, 3);
  });
});
