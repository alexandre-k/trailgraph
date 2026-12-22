/**
 * Leaflet main map setup, base layers, user puck, and photo overlay.
 */

import { $, appState } from "./state.js";
import { createAffineImageOverlay } from "./affine-image-overlay.js";
import {
  computeImageCornerLatLngs,
  createPixelToGpsTransform,
} from "./coord-math.js";

import { installRotationRenderSync, ROTATION_SAFE_RENDERER_PADDING } from "./rotation-render-sync.js";
import { chooseClickTolerancePx } from "./poi-tap.js";
import { normalizeBearingDegrees, shouldMarkMapRotated } from "./map-orientation.js";
import {
  headingExpiresInMilliseconds,
  isHeadingCurrent,
  nextHeadingState,
  puckArrowRotationDegrees,
} from "./gps-heading.js";
import { describeOriginalMapView, fitOriginalImageZoom, northBearingOnImage } from "./original-image-projection.js";
import { createOriginalImageCrs, originalPixelLatLng } from "./original-map-crs.js";
import { clipLatLngsToImage, isLatLngOnImage } from "./original-map-clip.js";
import { createCachedTileLayer } from "./cached-tile-layer.js";

/** leaflet-rotate (loaded after Leaflet in index.html) adds `setBearing` / `getBearing`. */
const ROTATION_PLUGIN_LOADED = typeof L.Map.prototype.setBearing === "function";

// Must run before the map (and its default renderer) is created.
if (ROTATION_PLUGIN_LOADED) installRotationRenderSync(L);

// Paths stay drawn into the corners while the map turns mid-gesture (see rotation-render-sync.js).
const MAIN_VECTOR_RENDERER = L.svg({ padding: ROTATION_PLUGIN_LOADED ? ROTATION_SAFE_RENDERER_PADDING : 0.1 });

export const map = L.map("main-map", {
  zoomControl: false,
  renderer: MAIN_VECTOR_RENDERER,
  attributionControl: true,
  rotate: ROTATION_PLUGIN_LOADED,
  bearing: 0,
  touchRotate: ROTATION_PLUGIN_LOADED,
  shiftKeyRotate: ROTATION_PLUGIN_LOADED,
  rotateControl: false,
  // A finger may roll a few px during a tap; Leaflet's default 3 px tolerance turned that into a drag.
  clickTolerance: chooseClickTolerancePx(window.matchMedia("(pointer: coarse)").matches),
  // No tile opacity fade: each new zoom level's tiles used to start transparent over the scaled
  // old level, which blinked on phones after every pinch or +/− step.
  fadeAnimation: false,
}).setView(appState.userPosition, 17);

export function supportsMapRotation(targetMap = map) {
  return ROTATION_PLUGIN_LOADED && typeof targetMap.getBearing === "function";
}

/** Map bearing in degrees (0 = North-up on Sat, the photo upright on the Map view); always 0 without the rotation plugin. */
export function getMapBearing(targetMap = map) {
  return supportsMapRotation(targetMap) ? targetMap.getBearing() || 0 : 0;
}

export function setMapBearing(targetMap, bearingDegrees) {
  if (supportsMapRotation(targetMap)) targetMap.setBearing(bearingDegrees);
}

/**
 * Tile options for flicker-free zooming: the current level stays (scaled) for the whole pinch and
 * new tiles are requested once the zoom settles (`updateWhenZooming: false`), and a wider ring of
 * tiles is kept so panning after a zoom does not uncover blank squares.
 */
export const STABLE_ZOOM_TILE_OPTIONS = Object.freeze({ updateWhenZooming: false, keepBuffer: 4 });

// Every downloaded tile is kept on the device, so places you were still show offline (cached-tile-layer.js).
export const satLayer = createCachedTileLayer(
  L,
  "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
  { maxZoom: 19, attribution: "Esri World Imagery", ...STABLE_ZOOM_TILE_OPTIONS },
);

/**
 * Tile seams under rotation: Leaflet's `mix-blend-mode: plus-lighter` only hides tile edges
 * whose anti-aliasing is exactly complementary, which holds North-up but not once
 * leaflet-rotate turns the tile pane. While the bearing is not 0° the container gets
 * `map-rotated`, and ios-glass.css overlaps each tile onto its right and bottom
 * neighbours by 1 CSS px so no background shows between them.
 */
export const MAP_ROTATED_CLASS = "map-rotated";

let activeTouchCount = 0;

function isMapGestureActive(targetMap) {
  return activeTouchCount > 0 || Boolean(targetMap._animatingZoom);
}

export function syncRotatedTileClass(targetMap = map) {
  const bearing = getMapBearing(targetMap);
  const offNorth = Math.min(Math.abs(bearing % 360), 360 - Math.abs(bearing % 360));
  const container = targetMap.getContainer();
  const marked = shouldMarkMapRotated(container.classList.contains(MAP_ROTATED_CLASS), offNorth, isMapGestureActive(targetMap));
  if (marked !== container.classList.contains(MAP_ROTATED_CLASS)) container.classList.toggle(MAP_ROTATED_CLASS, marked);
}

if (ROTATION_PLUGIN_LOADED) {
  map.on("rotate", () => syncRotatedTileClass(map));
  // Settle the class once fingers lift or a zoom animation ends.
  map.on("zoomend moveend", () => syncRotatedTileClass(map));
  const mapContainer = map.getContainer();
  const countTouches = (touchEvent) => {
    activeTouchCount = touchEvent.touches ? touchEvent.touches.length : 0;
    if (!activeTouchCount) syncRotatedTileClass(map);
  };
  mapContainer.addEventListener("touchstart", countTouches, { passive: true });
  mapContainer.addEventListener("touchend", countTouches, { passive: true });
  mapContainer.addEventListener("touchcancel", countTouches, { passive: true });
}

// Custom panes rotate with the tiles: under leaflet-rotate they must live in its
// `rotatePane`, or the photo overlay and Cypher hits would stay North-up over a turned map.
const ROTATING_PANE_CONTAINER = map.getPane("rotatePane") || undefined;

map.createPane("photo", ROTATING_PANE_CONTAINER);
map.getPane("photo").style.zIndex = 250;

/**
 * Vector layers are stacked in their own panes, inside the rotating pane, bottom to top:
 * trail network (overlayPane, 400) < selected path (410) < route to the destination (420, so it
 * is never hidden under the paths it runs along, even after they are redrawn) < POI dots and their
 * tap targets (430) < OSM Merge Review overlay (440) < Cypher result points (450) < markers (600:
 * A / B badges, puck).
 * Each pane has its own SVG renderer with the rotation-safe padding of the main renderer.
 */
export const SELECTED_PATH_PANE = "selectedPath";
export const ROUTE_PANE = "route";
export const POI_PANE = "poiDots";
/** Cypher result points sit above the graph's POI dots so taps reach them. */
export const CYPHER_HITS_PANE = "cypherHits";
/** The OSM Merge Review's proposals (`osm-review.js`), above the map's own paths and places. */
export const OSM_MERGE_PANE = "osmMerge";
const VECTOR_PANE_RENDERERS = {};
for (const [paneName, zIndex] of [[SELECTED_PATH_PANE, 410], [ROUTE_PANE, 420], [POI_PANE, 430], [OSM_MERGE_PANE, 440], [CYPHER_HITS_PANE, 450]]) {
  map.createPane(paneName, ROTATING_PANE_CONTAINER);
  map.getPane(paneName).style.zIndex = zIndex;
  VECTOR_PANE_RENDERERS[paneName] = L.svg({
    pane: paneName,
    padding: ROTATION_PLUGIN_LOADED ? ROTATION_SAFE_RENDERER_PADDING : 0.1,
  });
}

/** Leaflet path options that draw a vector layer in `paneName` (one of the panes above). */
export function vectorPaneOptions(paneName) {
  return { pane: paneName, renderer: VECTOR_PANE_RENDERERS[paneName] };
}

/**
 * Map view clip: every vector renderer (paths, route, connectors, POI dots, Cypher hits, OSM
 * review) is clipped to the original photo's `[0, width] × [0, height]` while the Map view is
 * shown, so nothing is drawn on the slate around it. The clip polygon is the photo's four corners
 * in the renderer's layer-point space (the space Leaflet draws the paths in, rotation included),
 * refreshed after every renderer update (pan, zoom, CRS switch).
 */
const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
const ORIGINAL_IMAGE_CLIP_RENDERERS = [MAIN_VECTOR_RENDERER, ...Object.values(VECTOR_PANE_RENDERERS)];
let nextClipPathSerial = 1;

function syncRendererImageClip(renderer) {
  const svgElement = renderer._container;
  const rootGroup = renderer._rootGroup;
  if (!svgElement || !rootGroup || !renderer._map) return;
  const view = appState.originalMapView;
  const crs = appState.originalMapCrs;
  if (!isOriginalMapMode() || !view || !crs) {
    rootGroup.removeAttribute("clip-path");
    return;
  }
  if (!renderer.originalImageClip) {
    const clipId = "original-image-clip-" + nextClipPathSerial;
    nextClipPathSerial += 1;
    const definitions = document.createElementNS(SVG_NAMESPACE, "defs");
    const clipPath = document.createElementNS(SVG_NAMESPACE, "clipPath");
    clipPath.setAttribute("id", clipId);
    clipPath.setAttribute("clipPathUnits", "userSpaceOnUse");
    const polygon = document.createElementNS(SVG_NAMESPACE, "polygon");
    clipPath.appendChild(polygon);
    definitions.appendChild(clipPath);
    svgElement.insertBefore(definitions, svgElement.firstChild);
    renderer.originalImageClip = { clipId, polygon };
  }
  const corners = [
    [0, 0],
    [view.width, 0],
    [view.width, view.height],
    [0, view.height],
  ].map(([pixelX, pixelY]) => map.latLngToLayerPoint(originalPixelLatLng(crs, pixelX, pixelY)));
  if (!corners.every((corner) => Number.isFinite(corner.x) && Number.isFinite(corner.y))) {
    rootGroup.removeAttribute("clip-path");
    return;
  }
  renderer.originalImageClip.polygon.setAttribute("points", corners.map((corner) => corner.x + "," + corner.y).join(" "));
  rootGroup.setAttribute("clip-path", "url(#" + renderer.originalImageClip.clipId + ")");
}

function syncOriginalImageClips() {
  ORIGINAL_IMAGE_CLIP_RENDERERS.forEach(syncRendererImageClip);
}

ORIGINAL_IMAGE_CLIP_RENDERERS.forEach((renderer) => {
  renderer.on("update", () => syncRendererImageClip(renderer));
  renderer.on("add", () => syncRendererImageClip(renderer));
});

/**
 * The user puck: a green dot, or a green arrow pointing along the GNSS course while the phone
 * moves (`updateUserHeading`). The arrow's tip and notch sit symmetric about the icon centre, so
 * the position is the arrow's middle at every rotation.
 */
const PUCK_SIZE_PX = 28;
export const puck = L.marker(appState.userPosition, {
  icon: L.divIcon({
    className: "",
    html:
      '<div class="puck-wrap" title="YOU (GPS)"><div class="placement-ring"></div>' +
      '<svg class="puck-heading" viewBox="0 0 28 28" aria-hidden="true">' +
      '<circle class="puck-heading-halo" cx="14" cy="14" r="13"></circle>' +
      '<path class="puck-heading-arrow" d="M14 3.5 L21.5 23 L14 18.6 L6.5 23 Z"></path></svg>' +
      '<div class="puck"></div></div>',
    iconSize: [PUCK_SIZE_PX, PUCK_SIZE_PX],
    iconAnchor: [PUCK_SIZE_PX / 2, PUCK_SIZE_PX / 2],
  }),
  zIndexOffset: 1000,
}).addTo(map);
let headingExpiryTimer = null;
/** Last arrow rotation drawn, unwrapped, so an animated turn takes the short way round. */
let drawnArrowRotation = null;

/** Web Mercator, the CRS of the satellite view (Leaflet's default). */
const SATELLITE_CRS = L.CRS.EPSG3857;
/** On the map container while the Map view (original photo on slate) is shown. */
export const ORIGINAL_MAP_CLASS = "original-map-mode";
/** Zoom range of the Map view around the zoom that fits the whole photo. */
const ORIGINAL_MAP_ZOOM_OUT_LEVELS = 2;
const ORIGINAL_MAP_ZOOM_IN_LEVELS = 6;
/** `localStorage` key of the overlay opacity slider (0–1). */
export const OVERLAY_OPACITY_STORAGE_KEY = "trailgraph_overlay_opacity_v1";

/** True while the Map view draws everything on the active map's original photo. */
export function isOriginalMapMode() {
  return appState.mapViewMode === "map" && Boolean(appState.originalMapView) && map.options.crs === appState.originalMapCrs;
}

/** Fired on `window` when the view switches between Sat and the Map view (or the Map view's map changes). */
export const MAP_VIEW_CHANGED_EVENT = "trailgraph:map-view-changed";

/**
 * Leaflet polyline coordinates of `latLngs` for the view on screen: unchanged on Sat; on the Map
 * view, only the runs the original photo shows (`clipLatLngsToImage`), or `null` when none.
 */
export function polylineLatLngsForView(latLngs) {
  if (!isOriginalMapMode()) return latLngs && latLngs.length >= 2 ? latLngs : null;
  const runs = clipLatLngsToImage(appState.originalMapView, latLngs);
  if (!runs.length) return null;
  return runs.length === 1 ? runs[0] : runs;
}

/** The runs of `latLngs` drawn in the view on screen (`[latLngs]` on Sat). */
export function polylineRunsForView(latLngs) {
  if (!isOriginalMapMode()) return latLngs && latLngs.length >= 2 ? [latLngs] : [];
  return clipLatLngsToImage(appState.originalMapView, latLngs);
}

/** Whether a marker at `latLng` is drawn in the view on screen: always on Sat, on the photo only in the Map view. */
export function isLatLngShownInView(latLng) {
  return !isOriginalMapMode() || isLatLngOnImage(appState.originalMapView, latLng);
}

/**
 * Degrees clockwise from the unturned screen's "up" to geographic North at the view centre:
 * 0 on the satellite map (Web Mercator is North-up); on the Map view, the original photo's own
 * North there, which varies across a rectified panorama. The bearing that shows the map
 * North-up is the negative of this; 0 shows the photo upright ("map direction").
 */
export function getNorthOffsetDegrees(targetMap = map) {
  const crs = appState.originalMapCrs;
  // Keyed on the CRS on screen, not the mode: leaving the Map view reads it after the switch to Sat.
  if (targetMap !== map || !crs || !appState.originalMapView || map.options.crs !== crs) return 0;
  const centerPixel = crs.projection.project(map.getCenter());
  const northDegrees = northBearingOnImage(appState.originalMapView.projection, centerPixel.x, centerPixel.y);
  return northDegrees === null ? crs.northAtImageCenterDegrees || 0 : northDegrees;
}

/** Bearing that turns the view North-up (0 on the satellite map). */
export function getNorthUpBearing(targetMap = map) {
  return -getNorthOffsetDegrees(targetMap);
}

/** Overlay opacity from `localStorage`, rounded to the slider's 0.1 steps (default 0.8). */
export function loadOverlayOpacity(storage = globalThis.localStorage) {
  try {
    const stored = storage ? Number.parseFloat(storage.getItem(OVERLAY_OPACITY_STORAGE_KEY)) : Number.NaN;
    if (Number.isFinite(stored)) return Math.round(Math.min(Math.max(stored, 0), 1) * 10) / 10;
  } catch (error) {
    console.warn("overlay opacity not readable", error);
  }
  return 0.8;
}

/** Set the transposed map's opacity over the satellite (or slate) background: 0 = hidden, 1 = opaque. */
export function setOverlayOpacity(opacity) {
  const clamped = Math.round(Math.min(Math.max(Number(opacity) || 0, 0), 1) * 10) / 10;
  appState.photoOpacity = clamped;
  if (appState.photoOverlay) appState.photoOverlay.setOpacity(clamped);
  if (appState.originalImageOverlay) appState.originalImageOverlay.setOpacity(clamped);
  try {
    globalThis.localStorage.setItem(OVERLAY_OPACITY_STORAGE_KEY, String(clamped));
  } catch (error) {
    console.warn("overlay opacity not saved", error);
  }
  syncOverlayOpacityControl();
}

/** Show the opacity slider while a transposed map is drawn, with its value in 0.1 steps. */
export function syncOverlayOpacityControl() {
  const control = $("overlay-opacity-control");
  const slider = $("overlay-opacity");
  const valueLabel = $("overlay-opacity-value");
  const hasOverlay = Boolean(appState.photoOverlay || appState.originalImageOverlay);
  if (control) {
    control.classList.toggle("hidden", !hasOverlay);
    control.classList.toggle("flex", hasOverlay);
  }
  if (slider && Number(slider.value) !== appState.photoOpacity) slider.value = String(appState.photoOpacity);
  if (valueLabel) valueLabel.textContent = appState.photoOpacity.toFixed(1);
}

/** Zoom that fits the whole original photo, and the `LatLng` of its centre, under the Map CRS. */
function originalImageFit() {
  const view = appState.originalMapView;
  return {
    fitZoom: appState.originalMapCrs.fitZoom,
    center: originalPixelLatLng(appState.originalMapCrs, view.width / 2, view.height / 2),
  };
}

/**
 * Swap the map's CRS (Web Mercator ↔ the original photo's pixels) without re-creating the map:
 * Leaflet re-projects every layer on `viewreset`. Entering the Map view fits the whole photo,
 * turned North-up (the "map direction" button turns it upright); leaving it keeps the place,
 * the zoom and the geographic orientation that were on screen.
 */
function switchMapCrs(targetCrs) {
  if (map.options.crs === targetCrs) return;
  map.stop();
  const enteringOriginal = targetCrs !== SATELLITE_CRS;
  const previousCenter = map.getCenter();
  const previousZoom = map.getZoom();
  // Screen bearing of North before the switch, so Sat comes back turned the same way.
  const previousNorthOnScreen = getMapBearing(map) + getNorthOffsetDegrees(map);
  map.options.crs = targetCrs;
  if (enteringOriginal) {
    const { fitZoom, center } = originalImageFit();
    map.options.minZoom = fitZoom - ORIGINAL_MAP_ZOOM_OUT_LEVELS;
    map.options.maxZoom = fitZoom + ORIGINAL_MAP_ZOOM_IN_LEVELS;
    // Reset first, turn second: leaflet-rotate turns about the view centre, which is now the photo's.
    map._resetView(center, fitZoom);
    setMapBearing(map, -(targetCrs.northAtImageCenterDegrees || 0));
  } else {
    map.options.minZoom = undefined;
    map.options.maxZoom = undefined;
    map._resetView(L.latLng(previousCenter.lat, previousCenter.lng), Math.min(previousZoom, 19));
    setMapBearing(map, appState.northLocked ? 0 : previousNorthOnScreen);
  }
  map.fire("zoomlevelschange");
}

let lastAppliedViewKey = null;

export function applyView() {
  if (appState.mapViewMode === "map" && !appState.originalMapView) appState.mapViewMode = "sat";
  const showOriginal = appState.mapViewMode === "map";
  // Layers that do not belong to the target view leave before the CRS changes, so the
  // satellite tiles are never requested in photo pixels (or the photo placed in Mercator).
  if (showOriginal) {
    if (map.hasLayer(satLayer)) map.removeLayer(satLayer);
    if (appState.photoOverlay && map.hasLayer(appState.photoOverlay)) map.removeLayer(appState.photoOverlay);
  } else if (appState.originalImageOverlay && map.hasLayer(appState.originalImageOverlay)) {
    map.removeLayer(appState.originalImageOverlay);
  }
  switchMapCrs(showOriginal ? appState.originalMapCrs : SATELLITE_CRS);
  if (showOriginal) {
    if (!appState.originalImageOverlay) appState.originalImageOverlay = createOriginalImageOverlay();
    if (appState.originalImageOverlay && !map.hasLayer(appState.originalImageOverlay)) appState.originalImageOverlay.addTo(map);
  } else {
    if (!map.hasLayer(satLayer)) satLayer.addTo(map);
    if (appState.photoOverlay && !map.hasLayer(appState.photoOverlay)) appState.photoOverlay.addTo(map);
  }
  map.getContainer().classList.toggle(ORIGINAL_MAP_CLASS, showOriginal);
  const mapDirectionButton = $("btn-map-direction");
  if (mapDirectionButton) {
    mapDirectionButton.classList.toggle("hidden", !showOriginal || !supportsMapRotation(map));
    mapDirectionButton.classList.toggle("flex", showOriginal && supportsMapRotation(map));
  }

  const btnMap = $("btn-mode-map");
  const btnSat = $("btn-mode-sat");
  if (btnMap && btnSat) {
    const activeClass = "ios-glass-pill-active px-3 py-1 font-label text-label-sm";
    const idleClass = "px-3 py-1 rounded-full text-ink-secondary font-label text-label-sm";
    btnSat.className = showOriginal ? idleClass : activeClass;
    btnMap.className = showOriginal ? activeClass : idleClass;
    const hasOriginalView = Boolean(appState.originalMapView);
    btnMap.setAttribute("aria-disabled", hasOriginalView ? "false" : "true");
    btnMap.classList.toggle("opacity-50", !hasOriginalView);
    btnMap.title = hasOriginalView
      ? "Map: the original map image, with your GPS position drawn on it"
      : "Map: open or transpose a map first";
    btnMap.setAttribute("aria-pressed", showOriginal ? "true" : "false");
    btnSat.setAttribute("aria-pressed", showOriginal ? "false" : "true");
  }
  if (appState.photoOverlay) appState.photoOverlay.setOpacity(appState.photoOpacity);
  if (appState.originalImageOverlay) appState.originalImageOverlay.setOpacity(appState.photoOpacity);
  syncOverlayOpacityControl();
  syncOriginalImageClips();
  // Layers drawn for the other view (OSM paths, unclipped lines) are redrawn for this one.
  const viewKey = showOriginal ? appState.originalMapCrs && appState.originalMapCrs.crsKey : "sat";
  if (viewKey !== lastAppliedViewKey) {
    const isFirstApply = lastAppliedViewKey === null;
    lastAppliedViewKey = viewKey;
    if (!isFirstApply) {
      window.dispatchEvent(new CustomEvent(MAP_VIEW_CHANGED_EVENT, { detail: { mode: showOriginal ? "map" : "sat" } }));
    }
  }
}

/** The original photo, placed in its own pixel space under the Map CRS. */
function createOriginalImageOverlay() {
  const view = appState.originalMapView;
  const crs = appState.originalMapCrs;
  if (!view || !crs) return null;
  return createAffineImageOverlay(
    view.imageUrl,
    {
      topLeft: originalPixelLatLng(crs, 0, 0),
      topRight: originalPixelLatLng(crs, view.width, 0),
      bottomLeft: originalPixelLatLng(crs, 0, view.height),
      bottomRight: originalPixelLatLng(crs, view.width, view.height),
    },
    { width: view.width, height: view.height },
    { opacity: appState.photoOpacity, pane: "photo", className: "original-map-image" },
  );
}

/**
 * Make `descriptor` (`describeOriginalMapView`) the Map view of the active map, or clear it
 * with `null`. In the Map view, a new map is shown at once, fitted; without one, Sat returns.
 */
export function setOriginalMapView(descriptor) {
  if (appState.originalImageOverlay) {
    if (map.hasLayer(appState.originalImageOverlay)) map.removeLayer(appState.originalImageOverlay);
    appState.originalImageOverlay = null;
  }
  appState.originalMapView = descriptor || null;
  appState.originalMapCrs = null;
  if (descriptor) {
    const size = map.getSize();
    const projection = descriptor.projection;
    // The Map view opens North-up, so the photo is fitted turned by its North at the centre.
    const northAtImageCenter = supportsMapRotation(map)
      ? northBearingOnImage(projection, descriptor.width / 2, descriptor.height / 2) || 0
      : 0;
    const { fitZoom, scaleAtZoomZero } = fitOriginalImageZoom(projection, size.x, size.y, undefined, northAtImageCenter);
    appState.originalMapCrs = createOriginalImageCrs(projection, scaleAtZoomZero);
    appState.originalMapCrs.fitZoom = fitZoom;
    appState.originalMapCrs.northAtImageCenterDegrees = northAtImageCenter;
  }
  applyView();
}

/**
 * Bring `latLngs` into view if they are not all on screen (always, with `onlyIfHidden: false`):
 * `fitBounds` in the satellite view, and the same fit in photo pixels in the Map view (where a
 * GPS bounding box is not a rectangle on screen).
 */
export function fitLatLngsIntoView(latLngs, { paddingFraction = 0.22, maxZoom = 18, animate = true, onlyIfHidden = true } = {}) {
  const points = (latLngs || []).map((latLng) => L.latLng(latLng));
  if (!points.length) return;
  const size = map.getSize();
  const allVisible = points.every((latLng) => {
    const containerPoint = map.latLngToContainerPoint(latLng);
    return containerPoint.x >= 0 && containerPoint.y >= 0 && containerPoint.x <= size.x && containerPoint.y <= size.y;
  });
  if (allVisible && onlyIfHidden) return;
  if (!isOriginalMapMode()) {
    const bounds = L.latLngBounds(points);
    if (bounds.isValid()) map.fitBounds(bounds.pad(paddingFraction), { animate, duration: 0.65, maxZoom });
    return;
  }
  const crs = appState.originalMapCrs;
  const pixels = points.map((latLng) => crs.projection.project(latLng));
  const minX = Math.min(...pixels.map((pixel) => pixel.x));
  const maxX = Math.max(...pixels.map((pixel) => pixel.x));
  const minY = Math.min(...pixels.map((pixel) => pixel.y));
  const maxY = Math.max(...pixels.map((pixel) => pixel.y));
  const spanX = Math.max((maxX - minX) * (1 + 2 * paddingFraction), 1);
  const spanY = Math.max((maxY - minY) * (1 + 2 * paddingFraction), 1);
  const scaleNeeded = Math.min(size.x / spanX, size.y / spanY);
  const fitZoom = Math.floor(Math.log2(scaleNeeded / crs.scaleAtZoomZero));
  map.setView(originalPixelLatLng(crs, (minX + maxX) / 2, (minY + maxY) / 2), Math.min(fitZoom, map.getMaxZoom()), { animate });
}

/** Where North points on screen, degrees clockwise from screen-up (the compass needle's angle). */
export function getNorthOnScreenDegrees(targetMap = map) {
  return normalizeBearingDegrees(getMapBearing(targetMap) + getNorthOffsetDegrees(targetMap));
}

/**
 * Draw the puck as the heading arrow while a GNSS course is current, else as the dot. `animate`
 * eases a new course in; map rotations follow at once so the arrow never lags the map.
 */
export function renderPuckHeading({ animate = false } = {}) {
  const puckElement = puck.getElement();
  const puckWrap = puckElement && puckElement.querySelector(".puck-wrap");
  if (!puckWrap) return;
  const headingState = appState.userHeading;
  const hasHeading = isHeadingCurrent(headingState, Date.now());
  puckWrap.classList.toggle("has-heading", hasHeading);
  puckWrap.title = hasHeading ? "YOU (GPS) · heading " + Math.round(headingState.degrees) + "°" : "YOU (GPS)";
  if (!hasHeading) {
    drawnArrowRotation = null;
    return;
  }
  const arrow = puckWrap.querySelector(".puck-heading");
  const targetRotation = puckArrowRotationDegrees(headingState.degrees, getNorthOnScreenDegrees(map));
  const rotation =
    drawnArrowRotation === null
      ? targetRotation
      : drawnArrowRotation + ((((targetRotation - drawnArrowRotation) % 360) + 540) % 360) - 180;
  arrow.style.transition = animate && drawnArrowRotation !== null ? "transform 0.4s ease-out" : "none";
  arrow.style.transform = "rotate(" + rotation.toFixed(1) + "deg)";
  drawnArrowRotation = rotation;
}

/** Take the course of a GPS fix (`GeolocationCoordinates`) for the puck arrow. */
export function updateUserHeading(fix) {
  appState.userHeading = nextHeadingState(appState.userHeading, fix, Date.now());
  renderPuckHeading({ animate: true });
  clearTimeout(headingExpiryTimer);
  const expiresIn = headingExpiresInMilliseconds(appState.userHeading, Date.now());
  // When the held course runs out the puck turns back into the dot.
  headingExpiryTimer = expiresIn ? setTimeout(() => renderPuckHeading(), expiresIn + 50) : null;
}

/** Forget the course (Live GPS off, or a position that is not a GPS fix). */
export function clearUserHeading() {
  clearTimeout(headingExpiryTimer);
  headingExpiryTimer = null;
  appState.userHeading = null;
  renderPuckHeading();
}

// North on screen changes with rotation, and on the Map view with every pan and zoom; Leaflet
// rebuilds the icon when the puck is added again (a Sat ↔ Map switch).
map.on("rotate moveend zoomend viewreset", () => renderPuckHeading());
puck.on("add", () => {
  drawnArrowRotation = null;
  renderPuckHeading();
});

/** Show or hide the dashed placement ring around the user puck and the crosshair map cursor. */
export function setPlacementIndicator(isPlacing) {
  const puckElement = puck.getElement();
  const puckWrap = puckElement && puckElement.querySelector(".puck-wrap");
  if (puckWrap) puckWrap.classList.toggle("placing-position", Boolean(isPlacing));
  map.getContainer().classList.toggle("placing-position", Boolean(isPlacing));
}

/**
 * The temporary destination pin (a long-press drop, `route-target.js`): a dashed fuchsia target
 * ring with a "B", unlike the solid blue dots of saved POIs and the orange B badge of a POI
 * route. A marker, so it sits upright above the turning vector panes and stays put across
 * Sat ↔ Map switches; taps go through it to the map. Only one exists at a time.
 */
const TEMPORARY_PIN_SIZE_PX = 34;
let temporaryDestinationPin = null;

/** Show the dropped pin at `destination` (`{ lat, lon, name }`), moving the one already shown. */
export function showTemporaryDestinationPin(destination) {
  if (!destination) return;
  const latLng = [destination.lat, destination.lon];
  if (temporaryDestinationPin) {
    temporaryDestinationPin.setLatLng(latLng);
    return;
  }
  temporaryDestinationPin = L.marker(latLng, {
    icon: L.divIcon({
      className: "",
      html:
        '<div class="temporary-destination-pin" title="' +
        (destination.name || "Dropped Pin") +
        ' (temporary)"><span>B</span></div>',
      iconSize: [TEMPORARY_PIN_SIZE_PX, TEMPORARY_PIN_SIZE_PX],
      iconAnchor: [TEMPORARY_PIN_SIZE_PX / 2, TEMPORARY_PIN_SIZE_PX / 2],
    }),
    zIndexOffset: 950,
    interactive: false,
    keyboard: false,
  }).addTo(map);
}

const OSM_MERGE_SELECTED_WEIGHT_BONUS_PX = 3;
let osmMergeOverlay = null;

/**
 * Draw the OSM Merge Review: `shapesByItem` is `[{ itemId, shapes }]` (`overlayShapesFor` in
 * osm-merge.js); `selectedItemId` is drawn thicker. `onSelect(itemId)` runs when a shape is tapped.
 * A confirmed removal of a place is a crimson ✕.
 */
export function showOsmMergeOverlay(shapesByItem, { selectedItemId = null, onSelect = null } = {}) {
  clearOsmMergeOverlay();
  osmMergeOverlay = L.layerGroup().addTo(map);
  const paneOptions = vectorPaneOptions(OSM_MERGE_PANE);
  for (const { itemId, shapes } of shapesByItem) {
    const isSelected = itemId === selectedItemId;
    for (const shape of shapes) {
      const style = shape.style;
      // On the Map view a shape is cut to the part the original photo shows.
      const drawnLineLatLngs = shape.kind === "point" ? null : polylineLatLngsForView(shape.latLngs);
      if (shape.kind === "point" ? !isLatLngShownInView(shape.latLngs[0]) : !drawnLineLatLngs) continue;
      let layer;
      if (shape.kind === "point" && shape.isPrimary && shape.status === "confirmed_removed") {
        layer = L.marker(shape.latLngs[0], {
          pane: OSM_MERGE_PANE,
          icon: L.divIcon({
            className: "",
            html: '<div class="osm-merge-removed-marker' + (isSelected ? " is-selected" : "") + '">✕</div>',
            iconSize: [22, 22],
            iconAnchor: [11, 11],
          }),
          keyboard: false,
        });
      } else if (shape.kind === "point") {
        layer = L.circleMarker(shape.latLngs[0], {
          ...paneOptions,
          radius: (shape.isPrimary ? 7 : 5) + (isSelected ? 3 : 0),
          color: style.color,
          weight: isSelected ? 3 : 2,
          fillColor: style.fillColor || style.color,
          fillOpacity: shape.isPrimary ? 0.55 : 0.15,
          dashArray: style.dashArray || null,
        });
      } else {
        layer = L.polyline(drawnLineLatLngs, {
          ...paneOptions,
          color: style.color,
          weight: (style.weight || 3) + (isSelected ? OSM_MERGE_SELECTED_WEIGHT_BONUS_PX : 0),
          opacity: style.opacity ?? (isSelected ? 1 : 0.85),
          dashArray: style.dashArray || null,
          lineCap: "round",
        });
      }
      if (onSelect) layer.on("click", () => onSelect(itemId));
      osmMergeOverlay.addLayer(layer);
    }
  }
}

/** Remove the OSM Merge Review overlay. */
export function clearOsmMergeOverlay() {
  if (!osmMergeOverlay) return;
  map.removeLayer(osmMergeOverlay);
  osmMergeOverlay = null;
}

/** Remove the dropped pin from the map. */
export function hideTemporaryDestinationPin() {
  if (!temporaryDestinationPin) return;
  map.removeLayer(temporaryDestinationPin);
  temporaryDestinationPin = null;
}

/**
 * Where `appState.userPosition` came from. `appState.userPosition` is the single
 * source of truth for the route/Cypher origin; `gps` and `manual` positions are
 * real and must never be overwritten by provisional ones (`default`, `map_center`).
 */
export const USER_POSITION_SOURCES = Object.freeze({
  DEFAULT: "default",
  MAP_CENTER: "map_center",
  GPS: "gps",
  MANUAL: "manual",
});

export function setUserPosition(latLng, source = USER_POSITION_SOURCES.DEFAULT) {
  if (!latLng || latLng.length < 2) return;
  appState.userPosition = [latLng[0], latLng[1]];
  appState.userPositionSource = source;
  puck.setLatLng(appState.userPosition);
  // Only a GPS fix has a course; a placed pin or a provisional position shows the dot.
  if (source !== USER_POSITION_SOURCES.GPS && appState.userHeading) clearUserHeading();
  // Keep an active route's dashed origin connector attached to the green dot until the
  // reactive route refresh replaces it.
  if (appState.originConnectorLine) {
    const connectorLatLngs = appState.originConnectorLine.getLatLngs();
    if (connectorLatLngs.length >= 2) {
      appState.originConnectorLine.setLatLngs([
        L.latLng(appState.userPosition),
        ...connectorLatLngs.slice(1),
      ]);
    }
  }
}

export function hasRealUserPosition() {
  return (
    appState.userPositionSource === USER_POSITION_SOURCES.GPS ||
    appState.userPositionSource === USER_POSITION_SOURCES.MANUAL
  );
}

/**
 * Show `imageUrl` placed exactly by a Rust-shaped pixel→GPS `transform`
 * (`scale_rotate`, `translation`, `longitude_scale`) for an image of
 * `imageWidth` × `imageHeight` pixels. Returns `true` when the overlay was placed.
 * `options.originalImage` is a map's `original_image` (rectified maps), used by the Map view;
 * `options.isRectified` marks a stored image that is a rectification without one.
 */
export function showTransformedPhotoOverlay(imageUrl, transform, imageWidth, imageHeight, options = {}) {
  removeSatellitePhotoOverlay();
  const cornerLatLngs = computeImageCornerLatLngs(transform, imageWidth, imageHeight);
  if (!imageUrl || !cornerLatLngs) {
    setOriginalMapView(null);
    return false;
  }
  try {
    appState.photoOverlay = createAffineImageOverlay(
      imageUrl,
      cornerLatLngs,
      { width: imageWidth, height: imageHeight },
      { opacity: appState.photoOpacity, pane: "photo" },
    );
    setOriginalMapView(
      describeOriginalMapView(
        { imageUrl, transform, width: imageWidth, height: imageHeight, isRectified: Boolean(options.isRectified) },
        options.originalImage || null,
        options.resolveUrl,
      ),
    );
    if (!isOriginalMapMode()) map.fitBounds(appState.photoOverlay.getBounds().pad(0.12));
    return true;
  } catch (error) {
    console.warn("transformed photo overlay failed", error);
    clearPhotoOverlay();
    return false;
  }
}

/** Overlay a local photo from its two calibration anchors (pixel ↔ GPS). */
export function showPhotoOverlay(imageUrl, pixel1, gps1, pixel2, gps2, imageWidth, imageHeight) {
  clearPhotoOverlay();
  if (!imageUrl || !pixel1 || !gps1 || !pixel2 || !gps2) return false;
  const transform = createPixelToGpsTransform(pixel1, gps1, pixel2, gps2);
  return showTransformedPhotoOverlay(imageUrl, transform, imageWidth, imageHeight);
}

/**
 * Legacy fallback for records without a stored transform: stretches the image to the
 * north-aligned bounding box, which is only exact when the calibration has no rotation.
 * Such a map has no Map view.
 */
export function showBoundsPhotoOverlay(imageUrl, bounds) {
  clearPhotoOverlay();
  if (
    !imageUrl ||
    !bounds ||
    typeof bounds.min_lat !== "number" ||
    typeof bounds.max_lat !== "number" ||
    typeof bounds.min_lon !== "number" ||
    typeof bounds.max_lon !== "number"
  ) {
    return false;
  }
  try {
    const latLngBounds = L.latLngBounds(
      [bounds.min_lat, bounds.min_lon],
      [bounds.max_lat, bounds.max_lon],
    );
    appState.photoOverlay = L.imageOverlay(imageUrl, latLngBounds, {
      opacity: appState.photoOpacity,
      pane: "photo",
      interactive: false,
    }).addTo(map);
    syncOverlayOpacityControl();
    map.fitBounds(latLngBounds.pad(0.12));
    return true;
  } catch (error) {
    console.warn("bounds photo overlay failed", error);
    return false;
  }
}

function removeSatellitePhotoOverlay() {
  if (appState.photoOverlay) {
    if (map.hasLayer(appState.photoOverlay)) map.removeLayer(appState.photoOverlay);
    appState.photoOverlay = null;
  }
}

/** Remove the transposed map from both views (back to Sat when the Map view was open). */
export function clearPhotoOverlay() {
  removeSatellitePhotoOverlay();
  setOriginalMapView(null);
}

appState.photoOpacity = loadOverlayOpacity();
satLayer.addTo(map);
applyView();
