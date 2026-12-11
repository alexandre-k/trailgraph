/**
 * What the Map view may draw on the original photo (pure; the Leaflet wiring is in
 * `map-view.js` and `graph-api.js`).
 *
 * The Map view places GPS data with `projection.gpsToPixel`, which always answers: beyond a
 * panorama's horizon it falls back to the affine map through the pins, so a path that runs on
 * past what the photo shows becomes a long ray across the slate around it. Here every vertex is
 * tested with `projection.gpsToImagePixel` (the model itself, `null` beyond the horizon or off
 * `[0, width] × [0, height]`), a polyline is cut into the runs that stay on the photo, and each
 * run ends exactly on the photo's edge (or the horizon) by bisection along the GPS segment.
 *
 * Paths merged from OpenStreetMap (`source = "osm"`) are not part of the map's own drawing and
 * are left out of the Map view entirely; Sat shows them.
 */

/** Edge source of the paths merged in from OpenStreetMap (`OSM_SOURCE` in `src/osm_import.rs`). */
export const OSM_EDGE_SOURCE = "osm";

/** Halvings of a GPS segment that crosses the photo's edge: 2⁻²⁴ of a segment is far below a pixel. */
export const IMAGE_EDGE_BISECTION_STEPS = 24;

/** `[lat, lon]` of a `[lat, lon]` pair or a Leaflet-like `{ lat, lng }`, or `null`. */
export function toLatLonPair(latLng) {
  if (Array.isArray(latLng)) {
    const latitude = Number(latLng[0]);
    const longitude = Number(latLng[1]);
    return Number.isFinite(latitude) && Number.isFinite(longitude) ? [latitude, longitude] : null;
  }
  if (latLng && typeof latLng === "object") {
    const latitude = Number(latLng.lat);
    const longitude = Number(latLng.lng ?? latLng.lon);
    return Number.isFinite(latitude) && Number.isFinite(longitude) ? [latitude, longitude] : null;
  }
  return null;
}

/**
 * `[x, y]` photo pixel of a GPS position when the view's photo shows it, else `null`.
 * `view` is a Map view descriptor (`describeOriginalMapView`): `{ projection, width, height }`.
 */
export function imagePixelOfLatLng(view, latLng) {
  const pair = toLatLonPair(latLng);
  if (!pair || !view || !view.projection) return null;
  const projection = view.projection;
  const pixel =
    typeof projection.gpsToImagePixel === "function"
      ? projection.gpsToImagePixel(pair[0], pair[1])
      : projection.gpsToPixel(pair[0], pair[1]);
  if (!pixel || !Number.isFinite(pixel[0]) || !Number.isFinite(pixel[1])) return null;
  const width = Number(view.width) || projection.width;
  const height = Number(view.height) || projection.height;
  if (pixel[0] < 0 || pixel[1] < 0 || pixel[0] > width || pixel[1] > height) return null;
  return pixel;
}

/** Whether the view's photo shows a GPS position (a marker there may be drawn). */
export function isLatLngOnImage(view, latLng) {
  return Boolean(imagePixelOfLatLng(view, latLng));
}

/** Last point on the photo along `inside → outside` (GPS pairs), found by bisection. */
function edgePointBetween(view, inside, outside) {
  let shown = inside;
  let hidden = outside;
  for (let step = 0; step < IMAGE_EDGE_BISECTION_STEPS; step += 1) {
    const middle = [(shown[0] + hidden[0]) / 2, (shown[1] + hidden[1]) / 2];
    if (imagePixelOfLatLng(view, middle)) shown = middle;
    else hidden = middle;
  }
  return shown;
}

/**
 * The parts of a GPS polyline the view's photo shows, as `[[lat, lon], …]` runs of two or more
 * points. A run that leaves the photo ends on its edge; vertices beyond the horizon or off the
 * photo are dropped, and no segment joins two runs. Between two shown vertices the straight
 * pixel segment stays on the photo, a rectangle.
 */
export function clipLatLngsToImage(view, latLngs) {
  const runs = [];
  let currentRun = [];
  let previousPair = null;
  let previousShown = false;
  for (const latLng of latLngs || []) {
    const pair = toLatLonPair(latLng);
    if (!pair) continue;
    const isShown = Boolean(imagePixelOfLatLng(view, pair));
    if (isShown) {
      if (previousPair && !previousShown) currentRun.push(edgePointBetween(view, pair, previousPair));
      currentRun.push(pair);
    } else if (previousPair && previousShown) {
      currentRun.push(edgePointBetween(view, previousPair, pair));
      if (currentRun.length >= 2) runs.push(currentRun);
      currentRun = [];
    }
    previousPair = pair;
    previousShown = isShown;
  }
  if (currentRun.length >= 2) runs.push(currentRun);
  return runs;
}

/** Whether a network edge is a path merged in from OpenStreetMap rather than traced on the map. */
export function isOsmMergedEdge(edge) {
  return Boolean(edge) && edge.source === OSM_EDGE_SOURCE;
}

/** Whether a node (POI) was added from OpenStreetMap rather than read off the map. */
export function isOsmMergedNode(node) {
  return Boolean(node) && node.source === OSM_EDGE_SOURCE;
}
