/**
 * Leaflet main map setup, base layers, user puck, and photo overlay.
 */

import { $, appState } from "./state.js";
import { createAffineImageOverlay } from "./affine-image-overlay.js";
import {
  computeImageCornerLatLngs,
  createPixelToGpsTransform,
} from "./coord-math.js";

export const map = L.map("main-map", {
  zoomControl: false,
  attributionControl: true,
}).setView(appState.userPosition, 17);

export const satLayer = L.tileLayer(
  "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
  { maxZoom: 19, attribution: "Esri World Imagery" },
);

export const streetLayer = L.tileLayer(
  "https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png",
  { maxZoom: 19, attribution: "OpenStreetMap CARTO" },
);

map.createPane("photo");
map.getPane("photo").style.zIndex = 250;

/** Cypher result points sit above the graph's POI dots (overlayPane, 400) so taps reach them. */
export const CYPHER_HITS_PANE = "cypherHits";
map.createPane(CYPHER_HITS_PANE);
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
    if (mode === "sat") {
      btnSat.className =
        "px-2.5 py-1 rounded-md bg-slate-surface text-ink-primary font-label text-label-sm border border-slate-border";
      btnMap.className =
        "px-2.5 py-1 rounded-md text-ink-muted font-label text-label-sm";
    } else {
      btnMap.className =
        "px-2.5 py-1 rounded-md bg-slate-surface text-ink-primary font-label text-label-sm border border-slate-border";
      btnSat.className =
        "px-2.5 py-1 rounded-md text-ink-muted font-label text-label-sm";
    }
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
