import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  createRectificationProjection,
  createSimilarityProjection,
  describeOriginalMapView,
  estimateMetersPerPixel,
  fitAffine,
  fitOriginalImageZoom,
  northBearingOnImage,
  originalImageScaleAtZoomZero,
} from "../original-image-projection.js";
import { applyPixelToGpsTransform, createPixelToGpsTransform } from "../coord-math.js";

// `original_image.rectification` of the Togakushi panorama scanned with 13 pins (src/rectify.rs).
const TOGAKUSHI_MODEL = JSON.parse(
  readFileSync(new URL("./fixtures/togakushi-rectification.json", import.meta.url), "utf8"),
);

describe("original-photo projection of a rectified map", () => {
  const projection = createRectificationProjection(TOGAKUSHI_MODEL);

  it("evaluates the homography + spline model exactly like Rust: every pin lands on its photo pixel", () => {
    assert.ok(projection);
    assert.equal(projection.width, 1280);
    assert.equal(projection.height, 957);
    assert.equal(TOGAKUSHI_MODEL.control_points.length, 13);
    for (const pin of TOGAKUSHI_MODEL.control_points) {
      const pixel = projection.gpsToPixel(pin.gps[0], pin.gps[1]);
      assert.ok(Math.hypot(pixel[0] - pin.pixel[0], pixel[1] - pin.pixel[1]) < 1e-6, `${pixel} vs ${pin.pixel}`);
    }
  });

  it("inverts the model (photo pixel → GPS → the same pixel) across the painted slopes", () => {
    for (const pixel of [[400, 300], [640, 480], [900, 650], [300, 700], [1100, 560], [520, 200]]) {
      const gps = projection.pixelToGps(pixel[0], pixel[1]);
      const back = projection.gpsToPixel(gps[0], gps[1]);
      assert.ok(Math.hypot(back[0] - pixel[0], back[1] - pixel[1]) < 0.05, `${pixel} → ${gps} → ${back}`);
      assert.ok(projection.isModelled(gps[0], gps[1]));
    }
  });

  it("stays finite far from the pins and beyond the horizon", () => {
    for (const gps of [[37.5, 139.0], [36.0, 137.0], [36.9, 138.1], [-10, 20]]) {
      const pixel = projection.gpsToPixel(gps[0], gps[1]);
      assert.ok(pixel.every(Number.isFinite), `${gps} → ${pixel}`);
    }
    for (const pixel of [[640, -4000], [-9000, 200], [640, 0]]) {
      const gps = projection.pixelToGps(pixel[0], pixel[1]);
      assert.ok(gps.every(Number.isFinite), `${pixel} → ${gps}`);
    }
  });

  it("refuses malformed models", () => {
    assert.equal(createRectificationProjection(null), null);
    assert.equal(createRectificationProjection({ ...TOGAKUSHI_MODEL, base_matrix: [1, 2, 3] }), null);
    assert.equal(createRectificationProjection({ ...TOGAKUSHI_MODEL, spline_weights: [] }), null);
  });
});

describe("original-photo projection of a two-pin map", () => {
  const transform = createPixelToGpsTransform([120, 340], [36.12, 139.48], [880, 95], [36.131, 139.502]);
  const projection = createSimilarityProjection(transform, 1000, 700);

  it("is the exact inverse of the pixel → GPS similarity", () => {
    for (const pixel of [[0, 0], [120, 340], [880, 95], [500, 350], [1000, 700]]) {
      const gps = applyPixelToGpsTransform(transform, pixel);
      const back = projection.gpsToPixel(gps[0], gps[1]);
      assert.ok(Math.hypot(back[0] - pixel[0], back[1] - pixel[1]) < 1e-6);
      const again = projection.pixelToGps(pixel[0], pixel[1]);
      assert.ok(Math.abs(again[0] - gps[0]) < 1e-12 && Math.abs(again[1] - gps[1]) < 1e-12);
    }
  });

  it("matches Map and Sat zoom levels through the ground size of a pixel", () => {
    // At the zoom where a Mercator pixel covers the photo pixel's ground size, scale is 1.
    const latitudeRadians = (projection.referenceLatitude * Math.PI) / 180;
    const matchingZoom = Math.log2((156543.03392 * Math.cos(latitudeRadians)) / projection.metersPerPixel);
    assert.ok(Math.abs(originalImageScaleAtZoomZero(projection) * 2 ** matchingZoom - 1) < 1e-9);
    // The Map view fits the photo exactly at a whole zoom, within √2 of the ground-matched scale.
    const { fitZoom, scaleAtZoomZero } = fitOriginalImageZoom(projection, 390, 844);
    assert.equal(Math.round(fitZoom), fitZoom);
    const drawnWidth = projection.width * scaleAtZoomZero * 2 ** fitZoom;
    assert.ok(Math.abs(drawnWidth - 390 * 0.94) < 1e-6, `photo drawn ${drawnWidth} px wide`);
    const ratio = scaleAtZoomZero / originalImageScaleAtZoomZero(projection);
    assert.ok(ratio >= Math.SQRT1_2 - 1e-9 && ratio <= Math.SQRT2 + 1e-9, `scale ratio ${ratio}`);
  });
});

describe("Map view description", () => {
  const transform = createPixelToGpsTransform([0, 0], [36.75, 138.09], [1757, 1920], [36.74, 138.11]);

  it("prefers the original photo of a rectified map", () => {
    const view = describeOriginalMapView(
      { imageUrl: "/api/maps/m/image", transform, width: 1757, height: 1920, isRectified: true },
      { image_url: "/api/maps/m/original-image", width: 1280, height: 957, rectification: TOGAKUSHI_MODEL },
      (url) => "https://host" + url,
    );
    assert.equal(view.imageUrl, "https://host/api/maps/m/original-image");
    assert.equal(view.projection.kind, "rectified");
    assert.deepEqual([view.width, view.height], [1280, 957]);
    assert.equal(view.isOriginalPhoto, true);
  });

  it("falls back to the stored image, and says when that is only a rectification", () => {
    const twoPin = describeOriginalMapView({ imageUrl: "a.jpg", transform, width: 1757, height: 1920 }, null);
    assert.equal(twoPin.projection.kind, "similarity");
    assert.equal(twoPin.isOriginalPhoto, true);
    const olderRectified = describeOriginalMapView({ imageUrl: "b.png", transform, width: 1757, height: 1920, isRectified: true }, null);
    assert.equal(olderRectified.isOriginalPhoto, false);
    assert.equal(describeOriginalMapView(null, null), null);
  });
});

describe("projection helpers", () => {
  it("fits an exact affine map through three points", () => {
    const matrix = fitAffine([[0, 0], [1, 0], [0, 1]], [[10, 20], [12, 21], [9, 25]]);
    assert.deepEqual(matrix.map((value) => Math.round(value * 1e9) / 1e9), [2, -1, 10, 1, 5, 20]);
  });

  it("measures the ground size of a photo pixel from the pins", () => {
    const metersPerPixel = estimateMetersPerPixel([
      { pixel: [0, 0], gps: [36, 138] },
      { pixel: [100, 0], gps: [36, 138 + 100 / (111320 * Math.cos((36 * Math.PI) / 180))] },
    ]);
    assert.ok(Math.abs(metersPerPixel - 1) < 1e-6);
  });
});

describe("North on the original photo", () => {
  it("finds North along the photo's +x axis when the map was drawn with North to the right", () => {
    // Pixel (1000, 0) is due North of pixel (0, 0): North points 90° clockwise from photo-up.
    const transform = createPixelToGpsTransform([0, 0], [36.75, 138.09], [1000, 0], [36.76, 138.09]);
    const projection = createSimilarityProjection(transform, 1000, 800);
    for (const [x, y] of [[0, 0], [500, 400], [1000, 800]]) {
      assert.ok(Math.abs(northBearingOnImage(projection, x, y) - 90) < 1e-6);
    }
  });

  it("is 0° on a North-up photo", () => {
    const transform = createPixelToGpsTransform([0, 0], [36.76, 138.09], [0, 1000], [36.75, 138.09]);
    const projection = createSimilarityProjection(transform, 800, 1000);
    assert.ok(Math.abs(northBearingOnImage(projection, 400, 500)) < 1e-6);
  });

  it("follows the rectified panorama pixel by pixel, and agrees with a step North through the model", () => {
    const projection = createRectificationProjection(TOGAKUSHI_MODEL);
    const bearing = northBearingOnImage(projection, 640, 478);
    assert.ok(Number.isFinite(bearing) && bearing > -180 && bearing <= 180);
    const [latitude, longitude] = projection.pixelToGps(640, 478);
    const [northX, northY] = projection.gpsToPixel(latitude + 1e-4, longitude);
    const coarseBearing = (Math.atan2(northX - 640, -(northY - 478)) * 180) / Math.PI;
    assert.ok(Math.abs(bearing - coarseBearing) < 1, `${bearing}° vs ${coarseBearing}°`);
  });

  it("fits the turned photo: a 90° turn fits like the transposed photo", () => {
    const transform = createPixelToGpsTransform([0, 0], [36.75, 138.09], [1000, 0], [36.76, 138.09]);
    const projection = createSimilarityProjection(transform, 1000, 400);
    const turned = fitOriginalImageZoom(projection, 390, 844, 0.03, 90);
    const turnedHeight = projection.width * turned.scaleAtZoomZero * 2 ** turned.fitZoom;
    const turnedWidth = projection.height * turned.scaleAtZoomZero * 2 ** turned.fitZoom;
    assert.ok(turnedHeight <= 844 * 0.94 + 1e-6 && turnedWidth <= 390 * 0.94 + 1e-6);
    assert.ok(Math.abs(Math.max(turnedHeight / (844 * 0.94), turnedWidth / (390 * 0.94)) - 1) < 1e-9);
  });
});
