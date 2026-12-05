/**
 * Shared application state and constants for TrailGraph.
 * Mutated by map-view, calibration-ui, graph-api, map-scanner, and main.
 */

export const byId = (id) => document.getElementById(id);
export const $ = byId;

export const SCENARIO_STARTS = {
  park: [35.66905, 139.6985],
  ski: [36.698, 137.833],
  forest: [35.787, 139.0295],
  subway: [35.68925, 139.7001],
  scan: null,
};

export const EDGE_TYPE_COLORS = {
  PATH_TO: "#D9531E",
  LIFT_TO: "#3B82F6",
  SKI_RUN: "#10B981",
  EXIT_TO: "#F27D52",
};

export const PATH_KIND_COLORS = {
  road: "#94a3b8",
  trail: "#a78bfa",
  walkway: "#94a3b8",
  path: "#94a3b8",
  rail: "#64748b",
  ski_run: "#10B981",
  lift: "#3B82F6",
  exit: "#F27D52",
};

export const API_BASE = window.TG_API || localStorage.tg_api || "";

/** Mutable runtime state (single shared object). */
export const appState = {
  activeScenario: "park",
  userPosition: SCENARIO_STARTS.park.slice(),
  liveGpsEnabled: false,
  geoWatchId: null,
  routeLayer: null,
  manualPositionSet: false,
  isOffline: false,
  cachedSampleGraph: null,
  lastScanResult: null,
  preferredGoalKind: null,
  photoOverlay: null,
  mapViewMode: "map",
  photoOpacity: 0.85,
  photoPinPixels: [null, null],
  activeSampleId: null,
  freePickEnabled: false,
  photoPinToggle: 0,
  mapPinToggle: 0,
  calibrationMap: null,
  calibrationMarkers: null,
  selectedGoalId: "",
  selectedStartId: "",
};

export const calibrationImage = $("calib-photo-img");

export function setScanMessage(text) {
  if ($("scan-msg")) $("scan-msg").textContent = text;
}
