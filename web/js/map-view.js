/**
 * Leaflet map setup, base layers, user puck, and photo overlay.
 */

import { $, appState } from "./state.js";

export const map = L.map("map", { zoomControl: false }).setView(
  appState.userPosition,
  17,
);

export const satLayer = L.tileLayer(
  "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
  { maxZoom: 19, attribution: "Esri World Imagery" },
);

export const streetLayer = L.tileLayer(
  "https://{s}.basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png",
  { maxZoom: 19, attribution: "&copy; OpenStreetMap &copy; CARTO" },
);

map.createPane("photo");
map.getPane("photo").style.zIndex = 250;

export const puck = L.marker(appState.userPosition, {
  icon: L.divIcon({
    className: "",
    html: '<div class="puck" title="You Are Here"></div>',
    iconSize: [16, 16],
  }),
  zIndexOffset: 1000,
}).addTo(map);

export function applyView() {
  [
    [satLayer, "sat"],
    [streetLayer, "map"],
  ].forEach(([tileLayer, mode]) =>
    appState.mapViewMode === mode ? tileLayer.addTo(map) : tileLayer.remove(),
  );
  document
    .querySelectorAll("#view-switch button")
    .forEach((button) =>
      button.classList.toggle(
        "on",
        button.dataset.view === appState.mapViewMode,
      ),
    );
  if (appState.photoOverlay)
    appState.photoOverlay.setOpacity(appState.photoOpacity);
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
  return (pixel) => {
    const mapped = complexMultiply(scale, [pixel[0], -pixel[1]]);
    return [
      mapped[1] + translation[1],
      (mapped[0] + translation[0]) / cosLatitude,
    ];
  };
}

export function showPhotoOverlay(
  dataUrl,
  width,
  height,
  pixel1,
  gps1,
  pixel2,
  gps2,
) {
  if (appState.photoOverlay) {
    map.removeLayer(appState.photoOverlay);
    appState.photoOverlay = null;
  }
  const toGps = createAffineTransform(pixel1, gps1, pixel2, gps2);
  const topLeft = toGps([0, 0]);
  const topRight = toGps([width, 0]);
  const bottomLeft = toGps([0, height]);
  appState.photoOverlay = L.imageOverlay
    .rotated(dataUrl, topLeft, topRight, bottomLeft, {
      opacity: appState.photoOpacity,
      pane: "photo",
    })
    .addTo(map);
  map.fitBounds(
    L.latLngBounds([topLeft, topRight, bottomLeft, toGps([width, height])]),
  );
}

export function setUserPosition(position) {
  appState.userPosition = position;
  puck.setLatLng(position);
}
