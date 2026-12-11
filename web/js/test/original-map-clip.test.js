import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRectificationProjection, createSimilarityProjection, HOMOGRAPHY_WEIGHT_FLOOR } from "../original-image-projection.js";
import {
  clipLatLngsToImage,
  imagePixelOfLatLng,
  isLatLngOnImage,
  isOsmMergedEdge,
  isOsmMergedNode,
  toLatLonPair,
} from "../original-map-clip.js";

const TOGAKUSHI_MODEL = JSON.parse(
  readFileSync(new URL("./fixtures/togakushi-rectification.json", import.meta.url), "utf8"),
);

function rectifiedView() {
  const projection = createRectificationProjection(TOGAKUSHI_MODEL);
  return { projection, width: projection.width, height: projection.height };
}

/** A 1000 × 500 px map seen from above, 1 px ≈ 1.1 m, its top-left at (36.0, 138.0). */
function similarityView() {
  const transform = { scale_rotate: [1e-5, 0], translation: [138.0 * 0.8, 36.0], longitude_scale: 0.8 };
  const projection = createSimilarityProjection(transform, 1000, 500);
  return { projection, width: 1000, height: 500 };
}

describe("Map view clip of a rectified panorama", () => {
  const view = rectifiedView();

  it("guards the homography: points beyond the horizon have no photo pixel", () => {
    assert.ok(HOMOGRAPHY_WEIGHT_FLOOR > 0);
    for (const pin of TOGAKUSHI_MODEL.control_points) {
      const pixel = view.projection.gpsToImagePixel(pin.gps[0], pin.gps[1]);
      assert.ok(pixel, `pin ${pin.gps} is on the photo`);
      assert.ok(Math.hypot(pixel[0] - pin.pixel[0], pixel[1] - pin.pixel[1]) < 1e-6);
    }
    // Far beyond the panorama's horizon gpsToPixel still answers (affine fallback, for Leaflet),
    // but nothing may be drawn there.
    for (const gps of [[37.5, 139.0], [36.0, 137.0], [36.9, 138.1], [-10, 20]]) {
      assert.ok(view.projection.gpsToPixel(gps[0], gps[1]).every(Number.isFinite));
      assert.equal(view.projection.gpsToImagePixel(gps[0], gps[1]), null, `${gps}`);
      assert.equal(isLatLngOnImage(view, gps), false);
    }
  });

  it("cuts a path that runs past the horizon at the photo's edge, with no ray", () => {
    const inside = view.projection.pixelToGps(640, 600);
    const farAway = [36.9, 138.1];
    const path = [inside, view.projection.pixelToGps(640, 500), farAway, [37.5, 139.0]];
    const runs = clipLatLngsToImage(view, path);
    assert.equal(runs.length, 1);
    assert.equal(runs[0].length, 3);
    for (const point of runs[0]) {
      const pixel = imagePixelOfLatLng(view, point);
      assert.ok(pixel, `${point} lies on the photo`);
    }
    // The cut point sits on the photo's border or the horizon: just past it nothing is shown.
    const cutPoint = runs[0][2];
    const lastShown = runs[0][1];
    const beyond = [cutPoint[0] + (cutPoint[0] - lastShown[0]) * 1e-3, cutPoint[1] + (cutPoint[1] - lastShown[1]) * 1e-3];
    assert.equal(imagePixelOfLatLng(view, beyond), null);
  });

  it("drops a path that never reaches the photo", () => {
    assert.deepEqual(clipLatLngsToImage(view, [[37.5, 139.0], [37.6, 139.1]]), []);
  });
});

describe("Map view clip of a map seen from above", () => {
  const view = similarityView();
  const at = (pixelX, pixelY) => view.projection.pixelToGps(pixelX, pixelY);

  it("keeps a path on the image unchanged", () => {
    const path = [at(100, 100), at(500, 250), at(900, 400)];
    const runs = clipLatLngsToImage(view, path);
    assert.equal(runs.length, 1);
    assert.equal(runs[0].length, 3);
  });

  it("splits a path that leaves and re-enters the image into runs ending on its edges", () => {
    const path = [at(100, 100), at(100, -300), at(300, -300), at(300, 100)];
    const runs = clipLatLngsToImage(view, path);
    assert.equal(runs.length, 2);
    const firstExit = view.projection.gpsToPixel(...runs[0][1]);
    const secondEntry = view.projection.gpsToPixel(...runs[1][0]);
    assert.ok(Math.abs(firstExit[1]) < 1e-3, `exit on the top edge: ${firstExit}`);
    assert.ok(Math.abs(secondEntry[1]) < 1e-3, `entry on the top edge: ${secondEntry}`);
  });

  it("accepts Leaflet-like LatLngs and skips malformed points", () => {
    const first = at(10, 10);
    const second = at(20, 20);
    assert.deepEqual(toLatLonPair({ lat: first[0], lng: first[1] }), first);
    assert.equal(toLatLonPair([Number.NaN, 1]), null);
    const runs = clipLatLngsToImage(view, [{ lat: first[0], lng: first[1] }, null, second]);
    assert.equal(runs.length, 1);
    assert.equal(runs[0].length, 2);
  });
});

describe("OSM merged geometry", () => {
  it("recognises paths and places merged in from OpenStreetMap", () => {
    assert.equal(isOsmMergedEdge({ source: "osm" }), true);
    assert.equal(isOsmMergedEdge({ source: "unified-cv-vlm" }), false);
    assert.equal(isOsmMergedEdge(null), false);
    assert.equal(isOsmMergedNode({ source: "osm" }), true);
    assert.equal(isOsmMergedNode({ label: "POI" }), false);
  });
});
