/**
 * State and helpers shared by the Edge Mapper tab's panels (`edge-mapper-capture.js`,
 * `edge-mapper-routes.js`, `edge-mapper-records.js`, `edge-mapper-guild.js`): the tab's own
 * Leaflet map, the records and routes it draws, the live GPS fix and compass heading, the
 * tap-to-place mode and messages.
 */

import { fetchRecords, fetchTrails } from "./edge-mapper-api.js";
import { escapeHtml, formatDistance } from "./edge-mapper-format.js";

/** Fired on `window` after records or routes were reloaded. */
export const EDGE_DATA_CHANGED_EVENT = "edge-mapper:data-changed";
/** Fired on `window` to open a record's detail sheet, with `detail.recordId`. */
export const EDGE_OPEN_RECORD_EVENT = "edge-mapper:open-record";
/** Fired on `window` when a panel opens, with `detail.panel`. */
export const EDGE_PANEL_OPENED_EVENT = "edge-mapper:panel-opened";

const STATUS_PIN_COLORS = Object.freeze({
  draft_offline: "#FBBF24",
  ai_enriched: "#38BDF8",
  ready_to_upload: "#2DD4BF",
  uploaded: "#10B981",
});
const ROUTE_COLOR = "#A78BFA";
const ACTIVE_ROUTE_COLOR = "#F97316";
const DEFAULT_CENTER = [35.66905, 139.6985];

export const edgeState = {
  /** `GET /api/edge/catalog`. */
  catalog: null,
  /** Record views of `GET /api/edge/records` (`{ record, display_name, … }`). */
  recordViews: [],
  /** Trail views of `GET /api/edge/trails` (`{ trail, statistics, … }`). */
  trailViews: [],
  /** Latest browser fix as a `GpsFix` body, `null` before the first one. */
  liveFix: null,
  /** Last fix the server called reliable: the "previous fix" of the next check. */
  lastReliableFix: null,
  /** Latest GPS quality report. */
  gpsQuality: null,
  /** Compass heading of the back camera in degrees, `null` without a compass. */
  headingDegrees: null,
  /** Id of the route being recorded, `null` when none. */
  activeTrailId: null,
  selectedRecordIds: new Set(),
  selectedTrailIds: new Set(),
};

let edgeMap = null;
let recordLayer = null;
let trailLayer = null;
let highlightLayer = null;
let livePuck = null;
let hasCenteredOnUser = false;
let placementCallback = null;
let toastTimer = null;

export function getEdgeMap() {
  return edgeMap;
}

function pinIcon(status) {
  const color = STATUS_PIN_COLORS[status] || STATUS_PIN_COLORS.draft_offline;
  return L.divIcon({
    className: "",
    html: '<div class="edge-record-pin" style="background:' + color + '"></div>',
    iconSize: [16, 16],
    iconAnchor: [8, 8],
  });
}

/** Create the tab's map (OSM standard tiles, or satellite) on `#edge-map`. */
export function createEdgeMap() {
  edgeMap = L.map("edge-map", { zoomControl: false, attributionControl: true, fadeAnimation: false }).setView(DEFAULT_CENTER, 16);
  const osmLayer = L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
    maxZoom: 19,
    attribution: "© OpenStreetMap contributors",
  });
  const satelliteLayer = L.tileLayer(
    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    { maxZoom: 19, attribution: "Esri World Imagery" },
  );
  osmLayer.addTo(edgeMap);
  const osmButton = document.getElementById("edge-layer-osm");
  const satelliteButton = document.getElementById("edge-layer-sat");
  const activeClass = "ios-glass-pill-active px-3 py-1 font-label text-label-sm";
  const idleClass = "px-3 py-1 rounded-full text-ink-secondary font-label text-label-sm";
  const useLayer = (showSatellite) => {
    if (showSatellite) {
      edgeMap.removeLayer(osmLayer);
      satelliteLayer.addTo(edgeMap);
    } else {
      edgeMap.removeLayer(satelliteLayer);
      osmLayer.addTo(edgeMap);
    }
    osmButton.className = showSatellite ? idleClass : activeClass;
    satelliteButton.className = showSatellite ? activeClass : idleClass;
  };
  osmButton.addEventListener("click", () => useLayer(false));
  satelliteButton.addEventListener("click", () => useLayer(true));

  trailLayer = L.layerGroup().addTo(edgeMap);
  recordLayer = L.layerGroup().addTo(edgeMap);
  highlightLayer = L.layerGroup().addTo(edgeMap);
  edgeMap.on("click", (event) => {
    if (!placementCallback) return;
    const callback = placementCallback;
    cancelPlacement();
    callback(event.latlng.lat, event.latlng.lng);
  });
  return edgeMap;
}

/** Show the live position puck (the TrailGraph puck style) and centre once on the first fix. */
export function drawLivePosition(latitude, longitude) {
  if (!edgeMap) return;
  const latLng = [latitude, longitude];
  if (!livePuck) {
    livePuck = L.marker(latLng, {
      icon: L.divIcon({ className: "", html: '<div class="puck-wrap"><div class="puck"></div></div>', iconSize: [28, 28], iconAnchor: [14, 14] }),
      interactive: false,
      zIndexOffset: 1000,
    }).addTo(edgeMap);
  } else {
    livePuck.setLatLng(latLng);
  }
  if (!hasCenteredOnUser) {
    hasCenteredOnUser = true;
    edgeMap.setView(latLng, 18);
  }
}

export function centerOnUser() {
  if (edgeMap && edgeState.liveFix) edgeMap.setView([edgeState.liveFix.latitude, edgeState.liveFix.longitude], 18);
}

/** Draw records (pins coloured by status) and routes on the map. */
export function renderEdgeLayers() {
  if (!edgeMap) return;
  recordLayer.clearLayers();
  trailLayer.clearLayers();
  for (const view of edgeState.trailViews) {
    const points = (view.trail.points || []).map((point) => [point.latitude, point.longitude]);
    if (points.length < 2) continue;
    const isActive = view.trail.id === edgeState.activeTrailId;
    L.polyline(points, { color: isActive ? ACTIVE_ROUTE_COLOR : ROUTE_COLOR, weight: isActive ? 5 : 4, opacity: 0.9 })
      .bindTooltip(escapeHtml(view.trail.name) + " · " + formatDistance(view.statistics.total_distance_meters))
      .addTo(trailLayer);
  }
  for (const view of edgeState.recordViews) {
    const marker = L.marker([view.effective_latitude, view.effective_longitude], { icon: pinIcon(view.record.status) });
    marker.bindTooltip(escapeHtml(view.display_name));
    marker.on("click", () => openRecord(view.record.id));
    marker.addTo(recordLayer);
  }
}

/** Highlight one record: the camera position, the line of sight and the feature. */
export function highlightRecord(view) {
  if (!edgeMap) return;
  highlightLayer.clearLayers();
  if (!view) return;
  const record = view.record;
  const feature = [view.effective_latitude, view.effective_longitude];
  const camera = [record.latitude, record.longitude];
  L.polyline([camera, feature], { color: "#22D3EE", weight: 2, dashArray: "4 6", interactive: false }).addTo(highlightLayer);
  L.circleMarker(camera, { radius: 5, color: "#FFFFFF", weight: 2, fillColor: "#22D3EE", fillOpacity: 1, interactive: false }).addTo(highlightLayer);
  const uncertainty = view.position_uncertainty && view.position_uncertainty.total_combined_error_meters;
  if (Number.isFinite(uncertainty) && uncertainty > 0) {
    L.circle(feature, { radius: uncertainty, color: "#22D3EE", weight: 1, fillOpacity: 0.08, interactive: false }).addTo(highlightLayer);
  }
  edgeMap.panTo(feature);
}

export function clearHighlight() {
  if (highlightLayer) highlightLayer.clearLayers();
}

/** Fit the map to a route's points. */
export function showTrailOnMap(view) {
  const points = (view.trail.points || []).map((point) => [point.latitude, point.longitude]);
  if (edgeMap && points.length) edgeMap.fitBounds(L.latLngBounds(points), { padding: [40, 40] });
}

/** Ask the next tap on the map for a position; `onPlace(latitude, longitude)`. */
export function startPlacement(hintText, onPlace) {
  placementCallback = onPlace;
  const hint = document.getElementById("edge-placement-hint");
  hint.textContent = hintText;
  hint.classList.remove("hidden");
  edgeMap.getContainer().classList.add("placing-feature");
}

export function cancelPlacement() {
  placementCallback = null;
  document.getElementById("edge-placement-hint").classList.add("hidden");
  if (edgeMap) edgeMap.getContainer().classList.remove("placing-feature");
}

export function openRecord(recordId) {
  window.dispatchEvent(new CustomEvent(EDGE_OPEN_RECORD_EVENT, { detail: { recordId } }));
}

/** Reload records and routes from the server, redraw the map and tell the panels. */
export async function reloadEdgeData() {
  const [recordViews, trailViews] = await Promise.all([fetchRecords(), fetchTrails()]);
  edgeState.recordViews = recordViews;
  edgeState.trailViews = trailViews;
  const recordIds = new Set(recordViews.map((view) => view.record.id));
  const trailIds = new Set(trailViews.map((view) => view.trail.id));
  for (const id of [...edgeState.selectedRecordIds]) if (!recordIds.has(id)) edgeState.selectedRecordIds.delete(id);
  for (const id of [...edgeState.selectedTrailIds]) if (!trailIds.has(id)) edgeState.selectedTrailIds.delete(id);
  const activeTrail = trailViews.find((view) => view.trail.is_active);
  edgeState.activeTrailId = activeTrail ? activeTrail.trail.id : null;
  renderEdgeLayers();
  window.dispatchEvent(new CustomEvent(EDGE_DATA_CHANGED_EVENT));
}

export function findRecordView(recordId) {
  return edgeState.recordViews.find((view) => view.record.id === recordId) || null;
}

export function findTrailView(trailId) {
  return edgeState.trailViews.find((view) => view.trail.id === trailId) || null;
}

/** A short notice over the map. */
export function showEdgeToast(text, visibleMs = 3500) {
  const toast = document.getElementById("edge-toast");
  toast.textContent = text;
  toast.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.add("hidden"), visibleMs);
}

const MESSAGE_TONES = Object.freeze({
  info: "text-ink-muted",
  success: "text-gps-emerald",
  error: "text-coral-north",
  working: "text-accent-cyan",
});

/** Set a panel's status line; `tone` is info, success, error or working. */
export function setEdgeMessage(elementId, text, tone = "info") {
  const element = document.getElementById(elementId);
  if (!element) return;
  element.textContent = text;
  for (const className of Object.values(MESSAGE_TONES)) element.classList.remove(className);
  element.classList.add(MESSAGE_TONES[tone] || MESSAGE_TONES.info);
}

/** Show one element that uses `hidden` + `flex` (Tailwind), or hide it. */
export function setFlexVisible(element, visible) {
  if (!element) return;
  element.classList.toggle("hidden", !visible);
  element.classList.toggle("flex", visible);
}

/** A picked file as a `data:` URL. */
export function readFileAsDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(reader.error || new Error("cannot read " + file.name));
    reader.readAsDataURL(file);
  });
}

/** A picked file as text. */
export function readFileAsText(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(reader.error || new Error("cannot read " + file.name));
    reader.readAsText(file);
  });
}

/** A photo upload body with the live fix and heading of the moment it was taken. */
export function photoUploadFromDataUrl(dataUrl, capturedAt = Date.now()) {
  const fix = edgeState.liveFix;
  return {
    data_base64: dataUrl,
    latitude: fix ? fix.latitude : null,
    longitude: fix ? fix.longitude : null,
    accuracy_meters: fix ? fix.accuracy_meters : null,
    altitude_meters: fix && Number.isFinite(fix.altitude_meters) ? fix.altitude_meters : null,
    heading_degrees: Number.isFinite(edgeState.headingDegrees) ? edgeState.headingDegrees : null,
    captured_at: capturedAt,
  };
}
