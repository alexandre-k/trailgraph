/**
 * Shared application state and constants for TrailGraph v2 UI.
 */

import { createTransientNotice, NOTICE_VISIBLE_MS } from "./transient-notice.js";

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
  PATH_TO: "#F97316",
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

export const HISTORY_STORAGE_KEY = "trailgraph_map_history_v2";
export const PENDING_MAP_DELETIONS_STORAGE_KEY =
  "trailgraph_pending_map_deletions_v1";
export const DEFAULT_SCENARIO = "park";

export const appState = {
  activeScenario: "park",
  userPosition: SCENARIO_STARTS.park.slice(),
  userPositionSource: "default",
  /** GNSS course of the user, `{ degrees, receivedAt }` (gps-heading.js), or null. */
  userHeading: null,
  liveGpsEnabled: false,
  locationMode: "live_gps",
  geoWatchId: null,
  routeLayer: null,
  dijkstraRouteLayer: null,
  manualPositionSet: false,
  isOffline: false,
  cachedSampleGraph: null,
  lastScanResult: null,
  preferredGoalKind: null,
  photoOverlay: null,
  mapViewMode: "sat",
  /** Opacity of the transposed map over the satellite / slate background (0–1, slider steps of 0.1). */
  photoOpacity: 0.8,
  /** Map view of the active map (`describeOriginalMapView`): original photo + GPS projection. */
  originalMapView: null,
  /** Leaflet CRS of the Map view (`createOriginalImageCrs`), or null. */
  originalMapCrs: null,
  /** The original photo layer shown in the Map view. */
  originalImageOverlay: null,
  photoPinPixels: [null, null],
  pinGps: [null, null],
  activeSampleId: null,
  freePickEnabled: false,
  photoPinToggle: 0,
  mapPinToggle: 0,
  calibrationMap: null,
  calibrationMarkers: null,
  selectedGoalId: "",
  /**
   * The pin dropped by a long-press as a temporary destination (`route-target.js`):
   * `{ id: "temp-dest", temporary: true, name, lat, lon }`, or null. Never stored or exported.
   */
  temporaryDestination: null,
  selectedStartId: "",
  /** Compass double tap: North-up with gesture rotation disabled. */
  northLocked: false,
  /** Smart Search filter (`path-filter.js`): `{ difficulties, pathTypes, stepFreeOnly }` or null. */
  pathFilter: null,
  /** Drawn, selectable path edges: `[{ edgeKey, edge, latLngs }]` (reset in `loadRoute`). */
  edgeTapTargets: [],
  /** Key of the selected trail edge (`edge.id`, else from/to) and its highlight layer. */
  selectedEdgeKey: "",
  selectedEdgeLayer: null,
  activeMapDetail: null,
  activeMapNodes: [],
  cypherHighlightLayer: null,
  activeCypherRouteLayer: null,
  originConnectorLine: null,
  lastClickedLatLng: null,
  customPoiCounter: 1,
  poiSnapThresholdMeters: 80,
  cypherInputDirty: false,
  mapHistory: [],
  activeHistoryId: null,
  historyConfirmation: null,
  activePhotoPin: 1,
  activeSatPin: 2,
  originalPhotoDataUrl: null,
  originalPhotoName: "",
  photoRotationDeg: 0,
  rotatedPreviewObjectUrl: null,
  vlmStages: { pois: true, paths: true },
  /** "OSM Data Merge" (osm-merge-setting.js): scans and Paths refreshes merge OSM in. */
  osmMergeEnabled: true,
  poiPlacementActive: false,
  poiDraftLatLng: null,
  poiDraftMarker: null,
  /** Rendered POI dots for finger-tap resolution: `[{ nodeId, latLng, dotMarker }]` (graph-api.js). */
  poiTapTargets: [],
  poiRefreshInFlight: false,
  pathRefreshInFlight: false,
  /**
   * On-device map of a standalone scan (app without a backend, standalone-transpose.js): the
   * routable GPS graph `loadRoute` draws and `route-sync.js` routes on. Not persisted.
   */
  standaloneGraph: null,
  /** What the standalone scan found and dropped (`assembleStandaloneMap` report). */
  standaloneReport: null,
};

export const SCAN_MESSAGE_TONES = Object.freeze({ NEUTRAL: "neutral", ERROR: "error", SUCCESS: "success" });
const SCAN_MESSAGE_TONE_CLASSES = {
  neutral: "text-ink-muted",
  error: "text-coral-north",
  success: "text-gps-emerald",
};

/** Transpose-sheet status text; `tone` colours it (`error` #FB7185, `success` #10B981). */
export function setScanMessage(text, tone = SCAN_MESSAGE_TONES.NEUTRAL) {
  const el = $("scan-msg");
  if (!el) return;
  el.textContent = text || "";
  Object.values(SCAN_MESSAGE_TONE_CLASSES).forEach((className) => el.classList.remove(className));
  el.classList.add(SCAN_MESSAGE_TONE_CLASSES[tone] || SCAN_MESSAGE_TONE_CLASSES.neutral);
}

/** Wire a transient notice to element `elementId`; a tap on it dismisses it at once. */
function createElementNotice(elementId, { render, hide }) {
  let isWired = false;
  const notice = createTransientNotice({
    render: (text) => {
      const element = $(elementId);
      if (element) render(element, text);
    },
    hide: () => {
      const element = $(elementId);
      if (element) hide(element);
    },
  });
  return {
    show(text, visibleMs) {
      const element = $(elementId);
      if (!element) return;
      if (!isWired) {
        element.addEventListener("click", () => notice.dismiss());
        isWired = true;
      }
      notice.show(text, visibleMs);
    },
  };
}

const statusLineNotice = createElementNotice("status-line", {
  render: (element, text) => {
    element.textContent = text;
    element.classList.remove("hidden");
  },
  hide: (element) => element.classList.add("hidden"),
});

/** Informational line above the map buttons: hides after 3 s or when tapped. */
export function setStatusLine(text) {
  statusLineNotice.show(text);
}

const toastNotice = createElementNotice("toast", {
  render: (element, text) => {
    element.textContent = text;
    element.classList.remove("is-hidden");
  },
  hide: (element) => element.classList.add("is-hidden"),
});

/** Brief frosted-glass confirmation at the top of the map: hides after 3 s or when tapped. */
export function showToast(text, visibleMs = NOTICE_VISIBLE_MS) {
  if (!text) return;
  toastNotice.show(text, visibleMs);
}

export function loadHistoryFromStorage() {
  try {
    const raw = localStorage.getItem(HISTORY_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function saveHistoryToStorage(items) {
  try {
    localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(items || []));
  } catch {
    /* quota or private mode */
  }
}

export function loadPendingMapDeletions() {
  try {
    const raw = localStorage.getItem(PENDING_MAP_DELETIONS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((mapId) => typeof mapId === "string" && mapId)
      : [];
  } catch {
    return [];
  }
}

export function savePendingMapDeletions(mapIds) {
  try {
    const uniqueIds = Array.from(new Set(mapIds || []));
    if (uniqueIds.length) {
      localStorage.setItem(
        PENDING_MAP_DELETIONS_STORAGE_KEY,
        JSON.stringify(uniqueIds),
      );
    } else {
      localStorage.removeItem(PENDING_MAP_DELETIONS_STORAGE_KEY);
    }
  } catch {
    /* quota or private mode */
  }
}
