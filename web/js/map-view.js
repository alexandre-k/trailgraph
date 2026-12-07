/**
 * Leaflet main map setup, base layers, user puck, and photo overlay.
 */

import { $, appState } from "./state.js";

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

export function setUserPosition(latLng) {
  if (!latLng || latLng.length < 2) return;
  appState.userPosition = [latLng[0], latLng[1]];
  puck.setLatLng(appState.userPosition);
}

function complexMultiply(left, right) {
  return [
    left[0] * right[0] - left[1] * right[1],
    left[0] * right[1] + left[1] * right[0],
  ];
}

function complexDivide(numerator, denominator) {
  const denom =
    denominator[0] * denominator[0] + denominator[1] * denominator[1];
  if (denom === 0) return [0, 0];
  return [
    (numerator[0] * denominator[0] + numerator[1] * denominator[1]) / denom,
    (numerator[1] * denominator[0] - numerator[0] * denominator[1]) / denom,
  ];
}

function createAffineTransform(pixel1, gps1, pixel2, gps2) {
  const cosLatitude = Math.cos(((gps1[0] + gps2[0]) / 2) * (Math.PI / 180));
  const complexPixel1 = [pixel1[0], -pixel1[1]];
  const complexPixel2 = [pixel2[0], -pixel2[1]];
  const complexGps1 = [gps1[1] * cosLatitude, gps1[0]];
  const complexGps2 = [gps2[1] * cosLatitude, gps2[0]];
  const scale = complexDivide(
    [complexGps2[0] - complexGps1[0], complexGps2[1] - complexGps1[1]],
    [complexPixel2[0] - complexPixel1[0], complexPixel2[1] - complexPixel1[1]],
  );
  const scaledOrigin = complexMultiply(scale, complexPixel1);
  const translation = [
    complexGps1[0] - scaledOrigin[0],
    complexGps1[1] - scaledOrigin[1],
  ];
  return { scale, translation, cosLatitude };
}

function pixelToLatLng(pixel, transform) {
  const complexPixel = [pixel[0], -pixel[1]];
  const scaled = complexMultiply(transform.scale, complexPixel);
  const mapped = [
    scaled[0] + transform.translation[0],
    scaled[1] + transform.translation[1],
  ];
  return [mapped[1], mapped[0] / transform.cosLatitude];
}

export function showPhotoOverlay(imageUrl, pixel1, gps1, pixel2, gps2, imgW, imgH) {
  if (appState.photoOverlay) {
    map.removeLayer(appState.photoOverlay);
    appState.photoOverlay = null;
  }
  if (!imageUrl || !pixel1 || !gps1 || !pixel2 || !gps2) return;
  const transform = createAffineTransform(pixel1, gps1, pixel2, gps2);
  const corners = [
    [0, 0],
    [imgW, 0],
    [imgW, imgH],
    [0, imgH],
  ].map((px) => pixelToLatLng(px, transform));
  try {
    const bounds = L.latLngBounds(corners);
    appState.photoOverlay = L.imageOverlay(imageUrl, bounds, {
      opacity: appState.photoOpacity,
      pane: "photo",
      interactive: false,
    }).addTo(map);
    map.fitBounds(bounds.pad(0.15));
  } catch (err) {
    console.warn("photo overlay failed", err);
  }
}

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
