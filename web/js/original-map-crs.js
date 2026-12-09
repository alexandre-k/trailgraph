/**
 * Leaflet CRS of the Map view: real GPS positions are projected onto the original photo's
 * pixels (`original-image-projection.js`), so every layer that already draws GPS data (paths,
 * POIs, route, B badge, the user puck, Cypher hits, taps) is drawn on the photo without change.
 *
 * Exact round trips: Leaflet turns screen points into a `LatLng` (`unproject`) and back
 * (`project`) whenever it pans or zooms around a centre. Beyond the model's horizon a pixel has
 * no exact GPS position, so each `LatLng` this CRS creates carries the pixel it came from
 * (`originalImagePixel`, keyed by the CRS) and `project` returns that pixel unchanged. GPS data
 * from the graph carries no such key and goes through the model.
 */

import { originalImageScaleAtZoomZero } from "./original-image-projection.js";

const EARTH_RADIUS_METERS = 6371000;
let nextCrsSerial = 1;

/**
 * Map view CRS for `projection`; one photo pixel is drawn `scaleAtZoomZero · 2^zoom` screen
 * pixels wide (default: its ground size in Web Mercator). `L` is the Leaflet namespace.
 */
export function createOriginalImageCrs(projection, scaleAtZoomZero = originalImageScaleAtZoomZero(projection), leaflet = L) {
  const crsKey = "original-image-" + nextCrsSerial;
  nextCrsSerial += 1;

  const pixelProjection = {
    project(latLng) {
      const carried = latLng.originalImagePixel;
      if (carried && carried.crsKey === crsKey) return leaflet.point(carried.x, carried.y);
      const pixel = projection.gpsToPixel(latLng.lat, latLng.lng);
      return leaflet.point(pixel[0], pixel[1]);
    },
    unproject(point) {
      const gps = projection.pixelToGps(point.x, point.y);
      const latLng = leaflet.latLng(gps[0], gps[1]);
      latLng.originalImagePixel = { crsKey, x: point.x, y: point.y };
      return latLng;
    },
    bounds: leaflet.bounds([-1e7, -1e7], [1e7, 1e7]),
  };

  return leaflet.extend({}, leaflet.CRS, {
    code: "TrailGraph:" + crsKey,
    crsKey,
    scaleAtZoomZero,
    projection: pixelProjection,
    transformation: new leaflet.Transformation(1, 0, 1, 0),
    scale(zoom) {
      return Math.pow(2, zoom) * scaleAtZoomZero;
    },
    zoom(scale) {
      return Math.log(scale / scaleAtZoomZero) / Math.LN2;
    },
    // Distances stay geographic: the LatLngs are real GPS positions.
    R: EARTH_RADIUS_METERS,
    distance: leaflet.CRS.Earth.distance,
    infinite: true,
  });
}

/** `LatLng` of original-photo pixel `[x, y]` under `crs`, carrying the pixel for exact placement. */
export function originalPixelLatLng(crs, x, y, leaflet = L) {
  return crs.projection.unproject(leaflet.point(x, y));
}
