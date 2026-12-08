import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  parseCoordinateText,
  centerCrosshairToImagePixels,
  imagePixelsToStagePercent,
  formatCypherForPoi,
  mergeMapHistory,
  removeHistoryEntries,
  createPixelToGpsTransform,
  applyPixelToGpsTransform,
  computeImageCornerLatLngs,
  computeImageLayerMatrix,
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
  it("keeps the image center under the crosshair when zooming around the center", () => {
    const [px, py] = centerCrosshairToImagePixels(viewport, { x: 0, y: 0, scale: 2 }, image);
    assert.ok(Math.abs(px - 500) < 1e-6);
    assert.ok(Math.abs(py - 250) < 1e-6);
  });
  it("accounts for pan distance shrinking with zoom", () => {
    // At 2x, panning the stage 100 CSS px left moves 50 stage px (= 125 natural px).
    const [px, py] = centerCrosshairToImagePixels(viewport, { x: -100, y: 40, scale: 2 }, image);
    assert.ok(Math.abs(px - 625) < 1e-6);
    assert.ok(Math.abs(py - 200) < 1e-6);
  });
  it("accounts for letterboxing with a center-origin zoom", () => {
    const tallImage = { naturalWidth: 500, naturalHeight: 1000 };
    // Drawn 100x200 centered in the 400x200 viewport (offsetX = 150).
    const [px, py] = centerCrosshairToImagePixels(viewport, { x: 60, y: -30, scale: 3 }, tallImage);
    assert.ok(Math.abs(px - 150) < 1e-6);
    assert.ok(Math.abs(py - 550) < 1e-6);
  });
  it("returns null without image dimensions", () => {
    assert.equal(centerCrosshairToImagePixels(viewport, { x: 0, y: 0, scale: 1 }, null), null);
  });
});

describe("imagePixelsToStagePercent", () => {
  const viewport = { width: 400, height: 200 };
  it("maps pixels on a tall image into the letterboxed draw area", () => {
    const tallImage = { naturalWidth: 500, naturalHeight: 1000 };
    // Drawn 100x200 at offsetX = 150, so pixel x=150 → stage x=180 → 45%.
    const { left, top } = imagePixelsToStagePercent(viewport, tallImage, [150, 550]);
    assert.ok(Math.abs(left - 45) < 1e-6);
    assert.ok(Math.abs(top - 55) < 1e-6);
  });
  it("round-trips with centerCrosshairToImagePixels after centering on a pin", () => {
    const wideImage = { naturalWidth: 3000, naturalHeight: 1000 };
    const pinPixels = [2400, 300];
    const { left, top } = imagePixelsToStagePercent(viewport, wideImage, pinPixels);
    const scale = 2.5;
    // Same math as the crosshair viewer's centerOnPercent.
    const transform = {
      x: ((50 - left) / 100) * viewport.width * scale,
      y: ((50 - top) / 100) * viewport.height * scale,
      scale,
    };
    const [px, py] = centerCrosshairToImagePixels(viewport, transform, wideImage);
    assert.ok(Math.abs(px - pinPixels[0]) < 1e-6);
    assert.ok(Math.abs(py - pinPixels[1]) < 1e-6);
  });
  it("returns null without image dimensions", () => {
    assert.equal(imagePixelsToStagePercent(viewport, null, [0, 0]), null);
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

describe("pixel → GPS similarity transform", () => {
  // Stored transform + server bounds of a real transposed Gyoda town map (1024×461, ~2.86° rotation).
  const GYODA_TRANSFORM = {
    scale_rotate: [3.3329041247024106e-5, 1.6623929663464871e-6],
    translation: [113.6384309929891, 35.72360788395655],
    longitude_scale: 0.8119150378630919,
  };
  const GYODA_SERVER_BOUNDS = {
    min_lat: 35.70824319594167,
    max_lat: 35.725310174354085,
    min_lon: 139.96345146171714,
    max_lon: 140.0064304678534,
  };

  it("maps both calibration anchors exactly", () => {
    const pixel1 = [190, 490];
    const gps1 = [36.698, 137.833];
    const pixel2 = [380, 120];
    const gps2 = [36.7062, 137.8235];
    const transform = createPixelToGpsTransform(pixel1, gps1, pixel2, gps2);
    const mapped1 = applyPixelToGpsTransform(transform, pixel1);
    const mapped2 = applyPixelToGpsTransform(transform, pixel2);
    assert.ok(Math.abs(mapped1[0] - gps1[0]) < 1e-12 && Math.abs(mapped1[1] - gps1[1]) < 1e-12);
    assert.ok(Math.abs(mapped2[0] - gps2[0]) < 1e-12 && Math.abs(mapped2[1] - gps2[1]) < 1e-12);
  });

  it("is isotropic in meters (no degree aspect-ratio skew)", () => {
    const transform = createPixelToGpsTransform([0, 0], [35.7, 139.97], [100, 0], [35.7003, 139.9712]);
    const origin = applyPixelToGpsTransform(transform, [0, 0]);
    const east = applyPixelToGpsTransform(transform, [100, 0]);
    const south = applyPixelToGpsTransform(transform, [0, 100]);
    const metersPerDegLat = 111320;
    const metersPerDegLon = 111320 * Math.cos((35.70015 * Math.PI) / 180);
    const eastVector = [(east[1] - origin[1]) * metersPerDegLon, (east[0] - origin[0]) * metersPerDegLat];
    const southVector = [(south[1] - origin[1]) * metersPerDegLon, (south[0] - origin[0]) * metersPerDegLat];
    const eastLength = Math.hypot(...eastVector);
    const southLength = Math.hypot(...southVector);
    assert.ok(Math.abs(eastLength / southLength - 1) < 1e-3);
    const dot = eastVector[0] * southVector[0] + eastVector[1] * southVector[1];
    assert.ok(Math.abs(dot / (eastLength * southLength)) < 1e-3);
  });

  it("reproduces the Rust image_bounds corners for a stored transform", () => {
    const corners = computeImageCornerLatLngs(GYODA_TRANSFORM, 1024, 461);
    const latitudes = Object.values(corners).map((corner) => corner[0]);
    const longitudes = Object.values(corners).map((corner) => corner[1]);
    assert.ok(Math.abs(Math.min(...latitudes) - GYODA_SERVER_BOUNDS.min_lat) < 1e-12);
    assert.ok(Math.abs(Math.max(...latitudes) - GYODA_SERVER_BOUNDS.max_lat) < 1e-12);
    assert.ok(Math.abs(Math.min(...longitudes) - GYODA_SERVER_BOUNDS.min_lon) < 1e-12);
    assert.ok(Math.abs(Math.max(...longitudes) - GYODA_SERVER_BOUNDS.max_lon) < 1e-12);
  });

  it("keeps the rotation instead of stretching to the bounding box", () => {
    const corners = computeImageCornerLatLngs(GYODA_TRANSFORM, 1024, 461);
    // The top edge is not horizontal: the top-right corner sits north of the top-left one.
    assert.ok(corners.topRight[0] > corners.topLeft[0]);
  });

  it("rejects malformed transforms", () => {
    assert.equal(applyPixelToGpsTransform(null, [0, 0]), null);
    assert.equal(computeImageCornerLatLngs({ scale_rotate: [1, 0] }, 10, 10), null);
    assert.equal(computeImageCornerLatLngs(GYODA_TRANSFORM, 0, 10), null);
    assert.equal(createPixelToGpsTransform([1, 1], [35, 139], [1, 1], [35.1, 139.1]), null);
  });

  it("builds a CSS matrix that maps image corners onto projected points", () => {
    const matrix = computeImageLayerMatrix({ x: 10, y: 20 }, { x: 110, y: 30 }, { x: 5, y: 70 }, 200, 100);
    const project = ([pixelX, pixelY]) => [
      matrix.a * pixelX + matrix.c * pixelY + matrix.e,
      matrix.b * pixelX + matrix.d * pixelY + matrix.f,
    ];
    assert.deepEqual(project([0, 0]), [10, 20]);
    assert.deepEqual(project([200, 0]), [110, 30]);
    assert.deepEqual(project([0, 100]), [5, 70]);
  });
});
