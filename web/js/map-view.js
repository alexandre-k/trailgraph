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
import { shouldMarkMapRotated } from "./map-orientation.js";

/** leaflet-rotate (loaded after Leaflet in index.html) adds `setBearing` / `getBearing`. */
const ROTATION_PLUGIN_LOADED = typeof L.Map.prototype.setBearing === "function";

// Must run before the map (and its default renderer) is created.
if (ROTATION_PLUGIN_LOADED) installRotationRenderSync(L);

export const map = L.map("main-map", {
  zoomControl: false,
  // Paths stay drawn into the corners while the map turns mid-gesture (see rotation-render-sync.js).
  renderer: L.svg({ padding: ROTATION_PLUGIN_LOADED ? ROTATION_SAFE_RENDERER_PADDING : 0.1 }),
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

/** Map bearing in degrees (0 = North-up); always 0 without the rotation plugin. */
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

export const satLayer = L.tileLayer(
  "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
  { maxZoom: 19, attribution: "Esri World Imagery", ...STABLE_ZOOM_TILE_OPTIONS },
);

export const streetLayer = L.tileLayer(
  "https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png",
  { maxZoom: 19, attribution: "OpenStreetMap CARTO", ...STABLE_ZOOM_TILE_OPTIONS },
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

/** Cypher result points sit above the graph's POI dots (overlayPane, 400) so taps reach them. */
export const CYPHER_HITS_PANE = "cypherHits";
map.createPane(CYPHER_HITS_PANE, ROTATING_PANE_CONTAINER);
map.getPane(CYPHER_HITS_PANE).style.zIndex = 450;

export const puck = L.marker(appState.userPosition, {
  icon: L.divIcon({
    className: "",
    html:
      '<div class="puck-wrap" title="YOU (GPS)"><div class="placement-ring"></div><div class="puck"></div></div>',
    iconSize: [16, 16],
    iconAnchor: [8, 8],
  }),
  zIndexOffset: 1000,
}).addTo(map);

export function applyView() {
  const mode = appState.mapViewMode;
  if (mode === "sat") {
    if (!map.hasLayer(satLayer)) satLayer.addTo(map);
    if (map.hasLayer(streetLayer)) map.removeLayer(streetLayer);
  } else {
    if (!map.hasLayer(streetLayer)) streetLayer.addTo(map);
    if (map.hasLayer(satLayer)) map.removeLayer(satLayer);
  }
  const btnMap = $("btn-mode-map");
  const btnSat = $("btn-mode-sat");
  if (btnMap && btnSat) {
    const activeClass = "ios-glass-pill-active px-3 py-1 font-label text-label-sm";
    const idleClass = "px-3 py-1 rounded-full text-ink-secondary font-label text-label-sm";
    btnSat.className = mode === "sat" ? activeClass : idleClass;
    btnMap.className = mode === "sat" ? idleClass : activeClass;
  }
  if (appState.photoOverlay) {
    appState.photoOverlay.setOpacity(appState.photoOpacity);
  }
}

/** Show or hide the dashed placement ring around the user puck and the crosshair map cursor. */
export function setPlacementIndicator(isPlacing) {
  const puckElement = puck.getElement();
  const puckWrap = puckElement && puckElement.querySelector(".puck-wrap");
  if (puckWrap) puckWrap.classList.toggle("placing-position", Boolean(isPlacing));
  map.getContainer().classList.toggle("placing-position", Boolean(isPlacing));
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
 */
export function showTransformedPhotoOverlay(imageUrl, transform, imageWidth, imageHeight) {
  clearPhotoOverlay();
  const cornerLatLngs = computeImageCornerLatLngs(transform, imageWidth, imageHeight);
  if (!imageUrl || !cornerLatLngs) return false;
  try {
    appState.photoOverlay = createAffineImageOverlay(
      imageUrl,
      cornerLatLngs,
      { width: imageWidth, height: imageHeight },
      { opacity: appState.photoOpacity, pane: "photo" },
    ).addTo(map);
    map.fitBounds(appState.photoOverlay.getBounds().pad(0.12));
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
    map.fitBounds(latLngBounds.pad(0.12));
    return true;
  } catch (error) {
    console.warn("bounds photo overlay failed", error);
    return false;
  }
}

export function clearPhotoOverlay() {
  if (appState.photoOverlay) {
    map.removeLayer(appState.photoOverlay);
    appState.photoOverlay = null;
  }
}

satLayer.addTo(map);
applyView();
