/**
 * Edge Mapper tab: field mapping for OpenStreetMap, ported from the edge-mapper app (Flutter)
 * onto TrailGraph's backend (`src/edge_mapper/`, `/api/edge/...`) and UI (glass styles,
 * Leaflet). Its four panels mirror edge-mapper's navigation: Capture, Routes, Records, Guild.
 *
 * The tab starts the first time it is opened: its map, the tag catalog, the GPS watch and the
 * compass. The GPS watch stops while the TrailGraph tab is shown, unless a route is recording.
 */

import { APP_TABS, APP_TAB_CHANGED_EVENT } from "./app-tabs.js";
import { evaluateGpsQuality, fetchEdgeCatalog } from "./edge-mapper-api.js";
import { initCapturePanel, prepareRouteCapture, refreshCapturePosition } from "./edge-mapper-capture.js";
import {
  cardinalName,
  gpsFixFromPosition,
  gpsQualityColorClass,
  headingFromOrientationEvent,
  trailPointFromPosition,
} from "./edge-mapper-format.js";
import { initGuildPanel } from "./edge-mapper-guild.js";
import { initRecordsPanel } from "./edge-mapper-records.js";
import { handleRouteFix, initRoutesPanel } from "./edge-mapper-routes.js";
import {
  EDGE_PANEL_OPENED_EVENT,
  centerOnUser,
  createEdgeMap,
  drawLivePosition,
  edgeState,
  getEdgeMap,
  reloadEdgeData,
  setEdgeMessage,
} from "./edge-mapper-shared.js";
import { isBrowserStorageMode } from "./endpoints.js";

/** GPS quality is asked of the server at most this often. */
const GPS_QUALITY_INTERVAL_MS = 3000;
const PANELS = Object.freeze(["capture", "routes", "records", "guild"]);
const GPS_PILL_BASE_CLASS = "ios-glass rounded-full px-3 py-1 font-mono text-mono-sm ios-metric whitespace-nowrap ";

const tabState = {
  started: false,
  isVisible: false,
  geolocationWatchId: null,
  lastQualityCheckAt: 0,
  pendingQualityFix: null,
  qualityTimer: null,
  compassListening: false,
};

const element = (id) => document.getElementById(id);

// ---- panels ----

function showPanel(panelName) {
  for (const name of PANELS) {
    const panel = document.querySelector('[data-edge-panel="' + name + '"]');
    panel.classList.toggle("hidden", name !== panelName);
    panel.classList.toggle("flex", name === panelName);
  }
  for (const button of document.querySelectorAll("[data-edge-panel-button]")) {
    button.setAttribute("role", "tab");
    button.setAttribute("aria-selected", button.dataset.edgePanelButton === panelName ? "true" : "false");
  }
  element("edge-sheet").classList.remove("is-folded");
  window.dispatchEvent(new CustomEvent(EDGE_PANEL_OPENED_EVENT, { detail: { panel: panelName } }));
}

// ---- GPS ----

function renderGpsQuality(report) {
  const pill = element("edge-gps-pill");
  const accuracy = Number.isFinite(report.accuracy_meters) ? " ±" + Math.round(report.accuracy_meters) + " m" : "";
  pill.textContent = "GPS" + accuracy;
  pill.className = GPS_PILL_BASE_CLASS + gpsQualityColorClass(report.level);
  pill.title = report.headline + ". " + report.detail + " Tap to centre the map on you.";
  const warning = element("edge-gps-warning");
  warning.textContent = report.should_warn ? report.headline + ": " + report.detail : "";
  warning.classList.toggle("hidden", !report.should_warn);
}

async function checkGpsQuality() {
  const fix = tabState.pendingQualityFix;
  if (!fix) return;
  tabState.pendingQualityFix = null;
  tabState.lastQualityCheckAt = Date.now();
  try {
    const report = await evaluateGpsQuality({ ...fix, ...previousFixFields() });
    edgeState.gpsQuality = report;
    if (report.is_reliable) edgeState.lastReliableFix = fix;
    renderGpsQuality(report);
  } catch {
    // The pill keeps its last state; capture works without the server's grade.
  }
}

function previousFixFields() {
  const previous = edgeState.lastReliableFix;
  return {
    previous_latitude: previous ? previous.latitude : null,
    previous_longitude: previous ? previous.longitude : null,
    previous_timestamp: previous ? previous.timestamp : null,
  };
}

function handlePosition(position) {
  const fix = gpsFixFromPosition(position);
  if (!fix) return;
  edgeState.liveFix = fix;
  drawLivePosition(fix.latitude, fix.longitude);
  handleRouteFix(trailPointFromPosition(position));
  refreshCapturePosition();
  tabState.pendingQualityFix = fix;
  const wait = GPS_QUALITY_INTERVAL_MS - (Date.now() - tabState.lastQualityCheckAt);
  if (wait <= 0) checkGpsQuality();
  else if (!tabState.qualityTimer) {
    tabState.qualityTimer = setTimeout(() => {
      tabState.qualityTimer = null;
      checkGpsQuality();
    }, wait);
  }
}

function handlePositionError(error) {
  const reasons = { 1: "Location is not allowed for this page", 2: "No GPS signal", 3: "GPS is slow to answer" };
  renderGpsQuality({
    level: "unavailable",
    accuracy_meters: null,
    headline: reasons[error.code] || "No GPS",
    detail: "Place features on the map by hand, or use photos that have GPS.",
    should_warn: true,
  });
}

function startGpsWatch() {
  if (tabState.geolocationWatchId !== null) return;
  if (!("geolocation" in navigator)) {
    handlePositionError({ code: 2 });
    return;
  }
  tabState.geolocationWatchId = navigator.geolocation.watchPosition(handlePosition, handlePositionError, {
    enableHighAccuracy: true,
    maximumAge: 2000,
    timeout: 30000,
  });
}

function stopGpsWatch() {
  if (tabState.geolocationWatchId === null) return;
  navigator.geolocation.clearWatch(tabState.geolocationWatchId);
  tabState.geolocationWatchId = null;
}

// ---- compass ----

function handleOrientation(orientationEvent) {
  const screenAngle = (screen.orientation && screen.orientation.angle) || 0;
  const heading = headingFromOrientationEvent(orientationEvent, screenAngle);
  if (heading === null) return;
  edgeState.headingDegrees = heading;
  const pill = element("edge-heading-pill");
  pill.textContent = Math.round(heading) + "° " + cardinalName(heading);
  pill.classList.remove("text-ink-muted");
}

function listenToCompass() {
  if (tabState.compassListening) return;
  tabState.compassListening = true;
  if ("ondeviceorientationabsolute" in window) window.addEventListener("deviceorientationabsolute", handleOrientation);
  else window.addEventListener("deviceorientation", handleOrientation);
}

/** iOS asks for motion access on a tap; elsewhere the compass starts at once. */
function startCompass() {
  const orientationApi = window.DeviceOrientationEvent;
  if (orientationApi && typeof orientationApi.requestPermission === "function") {
    const pill = element("edge-heading-pill");
    pill.textContent = "Tap for compass";
    pill.setAttribute("role", "button");
    pill.addEventListener(
      "click",
      async () => {
        try {
          if ((await orientationApi.requestPermission()) === "granted") listenToCompass();
          else pill.textContent = "No compass";
        } catch {
          pill.textContent = "No compass";
        }
      },
      { once: true },
    );
    return;
  }
  listenToCompass();
}

// ---- start and visibility ----

function showBackendMissing(message) {
  const body = element("edge-sheet-body");
  body.innerHTML =
    '<div class="ios-glass-card p-3 flex flex-col gap-1.5"><p class="font-label text-label-lg">Edge Mapper needs the TrailGraph server</p>' +
    '<p class="font-body text-body-sm text-ink-secondary"></p></div>';
  body.querySelector("p:last-child").textContent = message;
  for (const button of document.querySelectorAll("[data-edge-panel-button]")) button.disabled = true;
}

async function startEdgeMapper() {
  tabState.started = true;
  createEdgeMap();
  for (const button of document.querySelectorAll("[data-edge-panel-button]")) {
    button.addEventListener("click", () => showPanel(button.dataset.edgePanelButton));
  }
  element("edge-sheet-grabber").addEventListener("click", () => element("edge-sheet").classList.toggle("is-folded"));
  element("edge-gps-pill").addEventListener("click", centerOnUser);
  element("edge-route-capture-pin").addEventListener("click", () => {
    showPanel("capture");
    prepareRouteCapture();
  });
  showPanel("capture");

  if (isBrowserStorageMode()) {
    showBackendMissing(
      "This site keeps maps in your browser and has no server. Use the TrailGraph app or a self-hosted server to map with Edge Mapper.",
    );
    return;
  }
  try {
    edgeState.catalog = await fetchEdgeCatalog();
  } catch (error) {
    showBackendMissing(error.message);
    return;
  }
  initCapturePanel();
  initRoutesPanel();
  initRecordsPanel();
  initGuildPanel();
  startGpsWatch();
  startCompass();
  try {
    await reloadEdgeData();
  } catch (error) {
    setEdgeMessage("edge-capture-message", error.message, "error");
  }
}

function handleTabChange(event) {
  tabState.isVisible = event.detail.tab === APP_TABS.EDGE_MAPPER;
  if (tabState.isVisible) {
    if (!tabState.started) {
      startEdgeMapper();
    } else {
      const edgeMap = getEdgeMap();
      if (edgeMap) edgeMap.invalidateSize();
      if (edgeState.catalog) startGpsWatch();
    }
  } else if (!edgeState.activeTrailId) {
    stopGpsWatch();
  }
}

/** Register the tab; it starts when first shown. Call before `initAppTabs`. */
export function initEdgeMapperTab() {
  window.addEventListener(APP_TAB_CHANGED_EVENT, handleTabChange);
}
