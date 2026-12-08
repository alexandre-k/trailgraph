/**
 * Keeps vector layers (paths, POI dots, route lines) locked to the photo overlay and DOM
 * markers while a pinch or zoom animation and a rotation happen together.
 *
 * Leaflet draws SVG paths once per zoom level, in layer pixels for the pixel origin at that
 * time, and moves the container with a translate + scale (`_updateTransform`) on every
 * `zoom` / `zoomanim` frame until `zoomend` re-projects them. leaflet-rotate additionally
 * calls the renderer's `_update()` on every `rotate` event. Mid-pinch that re-bases the
 * container (`_topLeft`, `_zoom`, position, viewBox) on the current fractional zoom while the
 * paths are still projected for the old one, so paths and POIs slid hundreds of pixels off
 * the photo until the fingers lifted (measured: ~320 px at zoom 16, bearing 9°–54°).
 *
 * `installRotationRenderSync` makes the rotate handler re-base only when the path geometry
 * matches the current zoom and pixel origin; otherwise it applies the same transform as a
 * zoom frame, on the same animation frame as the photo and markers.
 */

/**
 * Renderer padding (fraction of the map size on each side) that still covers the viewport
 * after it turns by any angle without a redraw: half the diagonal of a 390×844 phone
 * viewport is 465 px, and (0.5 + 0.7) × 390 px = 468 px.
 */
export const ROTATION_SAFE_RENDERER_PADDING = 0.7;

/** True when paths were last projected for exactly this zoom and pixel origin. */
export function isRendererGeometryCurrent(geometryState, mapState) {
  if (!geometryState || !mapState) return false;
  return (
    geometryState.zoom === mapState.zoom &&
    geometryState.pixelOriginX === mapState.pixelOriginX &&
    geometryState.pixelOriginY === mapState.pixelOriginY
  );
}

function readMapState(map) {
  const pixelOrigin = map.getPixelOrigin();
  return { zoom: map.getZoom(), pixelOriginX: pixelOrigin.x, pixelOriginY: pixelOrigin.y };
}

/** Patch `L.Renderer` (after leaflet-rotate has loaded, before any map is created). */
export function installRotationRenderSync(leaflet = window.L) {
  const rendererPrototype = leaflet.Renderer.prototype;
  if (rendererPrototype._rotationRenderSyncInstalled) return false;
  rendererPrototype._rotationRenderSyncInstalled = true;

  const originalGetEvents = rendererPrototype.getEvents;
  const originalOnAdd = rendererPrototype.onAdd;
  const originalOnZoomEnd = rendererPrototype._onZoomEnd;
  const originalReset = rendererPrototype._reset;

  leaflet.Renderer.include({
    getEvents() {
      const events = originalGetEvents.apply(this, arguments);
      if (events.rotate) events.rotate = this._onRotateSynced;
      return events;
    },

    onAdd() {
      originalOnAdd.apply(this, arguments);
      this._recordGeometryState();
    },

    _onZoomEnd() {
      originalOnZoomEnd.apply(this, arguments);
      this._recordGeometryState();
    },

    _reset() {
      originalReset.apply(this, arguments);
      this._recordGeometryState();
    },

    _recordGeometryState() {
      if (this._map) this._geometryState = readMapState(this._map);
    },

    _onRotateSynced() {
      const map = this._map;
      if (!map) return;
      if (isRendererGeometryCurrent(this._geometryState, readMapState(map))) {
        this._update();
      } else {
        this._updateTransform(map.getCenter(), map.getZoom());
      }
    },
  });
  return true;
}
