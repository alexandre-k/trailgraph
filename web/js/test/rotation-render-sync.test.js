import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  installRotationRenderSync,
  isRendererGeometryCurrent,
  ROTATION_SAFE_RENDERER_PADDING,
} from "../rotation-render-sync.js";

function createFakeLeaflet() {
  class Renderer {
    getEvents() {
      return { zoom: this._onZoom, rotate: this._update };
    }
    onAdd() {}
    _onZoomEnd() {}
    _reset() {}
    _update() {
      this.calls.push("update");
    }
    _updateTransform(center, zoom) {
      this.calls.push("transform@" + zoom);
    }
  }
  Renderer.include = (methods) => Object.assign(Renderer.prototype, methods);
  return { Renderer };
}

function fakeMap(zoom, originX, originY) {
  return {
    getZoom: () => zoom,
    getPixelOrigin: () => ({ x: originX, y: originY }),
    getCenter: () => ({ lat: 0, lng: 0 }),
  };
}

describe("rotation render sync", () => {
  it("covers a rotated 390×844 viewport without a redraw", () => {
    const halfDiagonal = Math.hypot(390, 844) / 2;
    assert.ok((0.5 + ROTATION_SAFE_RENDERER_PADDING) * 390 >= halfDiagonal);
  });

  it("compares zoom and pixel origin exactly", () => {
    const state = { zoom: 16, pixelOriginX: 10, pixelOriginY: 20 };
    assert.equal(isRendererGeometryCurrent(state, { ...state }), true);
    assert.equal(isRendererGeometryCurrent(state, { ...state, zoom: 16.4 }), false);
    assert.equal(isRendererGeometryCurrent(state, { ...state, pixelOriginX: 11 }), false);
    assert.equal(isRendererGeometryCurrent(null, state), false);
  });

  it("re-bases on rotate only while path geometry is current; mid-pinch it transforms", () => {
    const leaflet = createFakeLeaflet();
    assert.equal(installRotationRenderSync(leaflet), true);
    assert.equal(installRotationRenderSync(leaflet), false); // idempotent

    const renderer = new leaflet.Renderer();
    renderer.calls = [];
    renderer._map = fakeMap(16, 100, 200);
    renderer.onAdd();
    const rotateHandler = renderer.getEvents().rotate;
    assert.equal(rotateHandler, renderer._onRotateSynced);

    rotateHandler.call(renderer); // settled map: full update
    renderer._map = fakeMap(16.37, 140, 230); // mid-pinch: zoom and origin moved
    rotateHandler.call(renderer);
    renderer._onZoomEnd(); // paths re-projected at the new zoom
    rotateHandler.call(renderer);
    assert.deepEqual(renderer.calls, ["update", "transform@16.37", "update"]);
  });
});
