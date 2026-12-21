/**
 * TrailGraph v2 entry: view switching, GPS, history, calibration wiring.
 */

import {
  $,
  appState,
  DEFAULT_SCENARIO,
  SCENARIO_STARTS,
  loadHistoryFromStorage,
  saveHistoryToStorage,
  loadPendingMapDeletions,
  savePendingMapDeletions,
  setScanMessage,
  setStatusLine,
  showToast,
} from "./state.js";
import {
  map,
  applyView,
  isOriginalMapMode,
  setOverlayOpacity,
  setPlacementIndicator,
  setUserPosition,
  hasRealUserPosition,
  USER_POSITION_SOURCES,
  showBoundsPhotoOverlay,
  showTransformedPhotoOverlay,
  clearPhotoOverlay,
  clearUserHeading,
  updateUserHeading,
} from "./map-view.js";
import {
  loadRoute,
  refreshCredits,
  fetchMapsList,
  fetchMapDetail,
  executeMapCypher,
  syncGraphFromRelateDb,
  clearActiveCypherRouteLayer,
  clearCypherHighlightLayer,
  selectCypherHitForNode,
  selectPoiNearContainerPoint,
  isPoiNearContainerPoint,
  isEdgeNearContainerPoint,
  wasPoiJustTapped,
  wirePoiTapGestures,
  selectEdgeNearContainerPoint,
  clearEdgeSelection,
  clearDijkstraRouteLayer,
  deleteMapOnServer,
  deleteAllMapsOnServer,
} from "./graph-api.js";
import {
  parseCoordinateText,
  initCrosshairViewer,
  openTransposeView,
  closeTransposeView,
  restoreCalibrationState,
  setUserPositionWithSync,
  setPhotoActivePin,
  updatePinSummaries,
  updateCalibrationStatus,
  viewportCenterToImagePixels,
  imagePixelsToViewportPercent,
} from "./calibration-ui.js";
import {
  runMapScan,
  loadPhotoFile,
  applyPhotoRotation,
  syncRotationControlsUi,
  releaseRotatedPhoto,
} from "./map-scanner.js";
import { mergeMapHistory, removeHistoryEntries } from "./coord-math.js";
import {
  clearRouteDestination,
  hasRouteDestination,
  initRouteSync,
  refreshDestinationRoute,
  setRouteDestination,
  setTemporaryDestination,
} from "./route-sync.js";
import {
  DROPPED_PIN_PATH_HIT_RADIUS_PX,
  DROPPED_PIN_REJECTIONS,
  isClickAfterLongPress,
  resolveDroppedPinLatLng,
} from "./route-target.js";
import { POI_HIT_TARGET_RADIUS_PX } from "./poi-tap.js";
import { createLongPressDetector } from "./long-press.js";
import {
  LOCATION_MODES,
  isKnownLocationMode,
  nextModeForPinToggle,
  shouldAcceptGpsFix,
  shouldMapTapMoveUser,
} from "./location-mode.js";
import {
  buildRouteFromGpsCypher,
  buildShortestPathCypher,
  describeUnsnappedPois,
  extractCreatedPoiId,
  resolveRouteTargetNode,
  updateCreatePoiCoordinatesInQuery,
} from "./cypher-helpers.js";
import { canReadClipboard, readClipboardText, writeClipboardText } from "./clipboard.js";
import {
  initGpsTelemetry,
  recordGpsError,
  recordGpsFix,
  startGpsTelemetry,
  stopGpsTelemetry,
} from "./gps-telemetry.js";
import { initMapCompass } from "./map-compass.js";
import { APP_TABS, APP_TAB_CHANGED_EVENT, initAppTabs } from "./app-tabs.js";
import { initEdgeMapperTab } from "./edge-mapper.js";
import { initSmartSearch, MAP_CHANGING_EVENT, refreshRecurringKeywords } from "./smart-search.js";
import { initEdgeSelectionUi } from "./edge-selection-ui.js";
import {
  addExtraPin,
  clearExtraPins,
  FIRST_EXTRA_PIN,
  photoPinMarker,
  renderExtraPins,
} from "./extra-pins.js";
import { clearStandaloneMap } from "./standalone-transpose.js";
import { handlePoiPlacementTap, initPoiActions } from "./poi-actions.js";
import { initVlmModelPicker } from "./vlm-model-picker.js";
import { initPathActions } from "./path-actions.js";
import { closeShareSheet, initShareSheet, MAPS_IMPORTED_EVENT, openShareSheet } from "./share-ui.js";
import { initOsmReview } from "./osm-review.js";
import {
  describeVlmStages,
  loadVlmStages,
  saveVlmStages,
  usesAnyVlmStage,
} from "./vlm-stages.js";
import { describeOsmMergeSetting, loadOsmMergeEnabled, saveOsmMergeEnabled } from "./osm-merge-setting.js";
import {
  getBackendAssetUrl,
  getBillingPortalUrl,
  getStoredVlmApiKey,
  isBrowserStorageMode,
  storeVlmApiKey,
} from "./endpoints.js";
import {
  clearLocalHistory,
  deleteLocalHistoryMaps,
  downloadBrowserDatabase,
  importBrowserDatabaseFile,
  openLocalMap,
  refreshLocalHistory,
} from "./local-map-session.js";
import { describeLocalMapImport } from "./local-maps.js";

function wireLayerToggle() {
  const btnMap = $("btn-mode-map");
  const btnSat = $("btn-mode-sat");
  if (btnMap)
    btnMap.onclick = () => {
      if (!appState.originalMapView) {
        setStatusLine("Map view: open a map from History or transpose one first");
        return;
      }
      appState.mapViewMode = "map";
      applyView();
      setStatusLine(
        appState.originalMapView.isOriginalPhoto
          ? "Map view: original map image · your GPS position is projected onto it"
          : "Map view: this map was rectified before original photos were kept — transpose it again to see the original",
      );
    };
  if (btnSat)
    btnSat.onclick = () => {
      appState.mapViewMode = "sat";
      applyView();
    };
  const opacitySlider = $("overlay-opacity");
  if (opacitySlider) {
    opacitySlider.value = String(appState.photoOpacity);
    opacitySlider.addEventListener("input", () => setOverlayOpacity(opacitySlider.value));
  }
  applyView();
}

const THUMB_LOCK_BASE_CLASS =
  "ios-glass w-11 h-11 rounded-full flex items-center justify-center ";
const LIVE_GPS_UNAVAILABLE_MESSAGES = {
  insecure: "Live GPS requires HTTPS — tap the map to place your position pin",
  unsupported: "Geolocation unavailable — tap the map to place your position pin",
};

const GEOLOCATION_PERMISSION_DENIED = 1;

function liveGpsUnavailableReason() {
  if (!window.isSecureContext) return "insecure";
  if (!navigator.geolocation) return "unsupported";
  return null;
}

function stopGpsWatch() {
  if (appState.geoWatchId != null && navigator.geolocation) {
    navigator.geolocation.clearWatch(appState.geoWatchId);
  }
  appState.geoWatchId = null;
  clearUserHeading();
}

function startGpsWatch() {
  stopGpsWatch();
  let isFirstFix = true;
  appState.geoWatchId = navigator.geolocation.watchPosition(
    (pos) => {
      if (!shouldAcceptGpsFix(appState.locationMode)) return;
      recordGpsFix(pos);
      const latLng = [pos.coords.latitude, pos.coords.longitude];
      appState.manualPositionSet = false;
      setUserPositionWithSync(latLng, USER_POSITION_SOURCES.GPS);
      updateUserHeading(pos.coords);
      if (isFirstFix) {
        isFirstFix = false;
        map.setView(latLng, Math.max(map.getZoom(), 16));
      }
      refreshRoutesAfterPositionChange();
    },
    (err) => {
      if (!shouldAcceptGpsFix(appState.locationMode)) return;
      recordGpsError(err);
      if (err && err.code === GEOLOCATION_PERMISSION_DENIED) {
        setUserPositionWithSync(appState.userPosition, appState.userPositionSource);
        setLocationMode(LOCATION_MODES.MANUAL_UNLOCKED);
        setStatusLine(
          "Location permission denied — tap the map to place your position pin",
        );
        return;
      }
      setStatusLine("GPS error: " + (err.message || err.code));
    },
    { enableHighAccuracy: true, maximumAge: 5000, timeout: 15000 },
  );
}

function updateLocationModeUi(mode) {
  const isLive = mode === LOCATION_MODES.LIVE_GPS;
  const isLocked = mode === LOCATION_MODES.MANUAL_LOCKED;
  const isPlacing = shouldMapTapMoveUser(mode);

  // The bottom pin toggle is the only pin control: Live GPS → place a pin → lock ↔ unlock.
  const thumbLock = $("btn-thumb-lock");
  if (thumbLock) {
    const accentClass = isLive
      ? "text-ink-primary"
      : isPlacing
        ? "text-amber-pin border-amber-pin/70"
        : "text-gps-emerald border-gps-emerald/70";
    thumbLock.className = THUMB_LOCK_BASE_CLASS + accentClass;
    thumbLock.setAttribute("aria-pressed", isLocked ? "true" : "false");
    const actionLabel = isLive
      ? "Switch to a manual position pin"
      : isLocked
        ? "Pin locked — unlock to reposition"
        : "Placing pin — lock position";
    thumbLock.setAttribute("aria-label", actionLabel);
    thumbLock.title = actionLabel;
  }
  const thumbLockIcon = $("thumb-lock-icon");
  if (thumbLockIcon) {
    thumbLockIcon.textContent = isLive ? "push_pin" : isLocked ? "lock" : "lock_open";
  }

  const resumeLiveGps = $("btn-resume-live-gps");
  if (resumeLiveGps) {
    resumeLiveGps.classList.toggle("hidden", isLive);
    resumeLiveGps.classList.toggle("flex", !isLive);
  }
  const helper = $("placement-helper");
  if (helper) {
    helper.classList.toggle("hidden", !isPlacing);
    helper.classList.toggle("flex", isPlacing);
  }
  setPlacementIndicator(isPlacing);
}

/**
 * Switch the user-position mode. Entering `live_gps` without a secure context or
 * geolocation support falls back to `manual_unlocked` so the user can tap to place.
 */
function setLocationMode(requestedMode) {
  let mode = isKnownLocationMode(requestedMode)
    ? requestedMode
    : LOCATION_MODES.MANUAL_UNLOCKED;
  if (mode === LOCATION_MODES.LIVE_GPS) {
    const unavailableReason = liveGpsUnavailableReason();
    if (unavailableReason) {
      setStatusLine(LIVE_GPS_UNAVAILABLE_MESSAGES[unavailableReason]);
      mode = LOCATION_MODES.MANUAL_UNLOCKED;
    }
  }
  appState.locationMode = mode;
  appState.liveGpsEnabled = mode === LOCATION_MODES.LIVE_GPS;
  if (appState.liveGpsEnabled) {
    startGpsTelemetry();
    startGpsWatch();
  } else {
    stopGpsWatch();
    stopGpsTelemetry();
  }
  updateLocationModeUi(mode);
}

/**
 * Re-route after `appState.userPosition` moved (GPS fix or manual pin). With a
 * destination selected, the route to it is recomputed from the new position
 * (debounced); otherwise stale Cypher results are cleared and the overview route reloads.
 */
function refreshRoutesAfterPositionChange() {
  if (hasRouteDestination()) {
    loadRoute();
    refreshDestinationRoute();
    return;
  }
  clearCypherHighlightLayer();
  loadRoute();
}

function placeUserPinAt(latLng) {
  appState.manualPositionSet = true;
  setUserPositionWithSync(latLng, USER_POSITION_SOURCES.MANUAL);
  setStatusLine(
    "Position pinned at " + latLng[0].toFixed(5) + ", " + latLng[1].toFixed(5),
  );
  refreshRoutesAfterPositionChange();
}

/**
 * After a Cypher mutation: route to a newly created and road-snapped POI (or refresh the
 * active destination route over the re-split edges), and explain POIs left unconnected.
 */
function handleGraphMutationResult(cypherResult) {
  if (!cypherResult) return;
  const createdPoiId = extractCreatedPoiId(cypherResult.query);
  const createdUnsnapped = (cypherResult.unsnapped || []).filter(
    (poi) => createdPoiId && poi.poi_id === createdPoiId,
  );
  const unsnappedNote = describeUnsnappedPois(
    createdUnsnapped,
    cypherResult.snap_threshold_m || appState.poiSnapThresholdMeters,
  );
  const createdPoi = createdPoiId
    ? (cypherResult.auto_snapped || []).find((poi) => poi.poi_id === createdPoiId)
    : null;
  if (createdPoi) {
    setRouteDestination(createdPoi.poi_id);
    loadRoute();
  } else if (hasRouteDestination()) {
    refreshDestinationRoute({ immediate: true });
  }
  if (unsnappedNote) setStatusLine(unsnappedNote);
}

/**
 * A tapped blue point always becomes the destination (B), replacing any previous one,
 * and the route is recomputed at once from the current user position (the green dot).
 */
function handleDestinationSelected(nodeId, { fromCypherHit = false } = {}) {
  if (!nodeId) return;
  // A graph POI dot that is also listed in the Cypher results selects that row too,
  // so the results table stays up just as when the row itself is tapped.
  const isCypherHit = fromCypherHit || selectCypherHitForNode(nodeId);
  setRouteDestination(nodeId, { fromCypherHit: isCypherHit });
  loadRoute();
}

/** The last pin dropped by a long-press (container px, time), so the click on lift is not a tap. */
let lastPinDrop = null;

/**
 * Long-press (right-click with a mouse) on an empty spot: drop a temporary destination pin there
 * and route to it from the user's position. It replaces any earlier pin or destination and is
 * never stored. A long-press on a POI dot (its hit circle) or right on a path line is left alone
 * (a tap selects those), and in the Map view a spot beyond an oblique panorama's horizon has no
 * ground to route to.
 */
function handleMapLongPress(mapEvent) {
  if (!mapEvent || !mapEvent.latlng) return;
  // No browser context menu over the map.
  if (mapEvent.originalEvent && typeof mapEvent.originalEvent.preventDefault === "function") {
    mapEvent.originalEvent.preventDefault();
  }
  if (appState.poiPlacementActive) return;
  const containerPoint = mapEvent.containerPoint;
  // A browser that also reports the finger's long-press as `contextmenu` (Chrome on Android,
  // Leaflet's iOS emulation) has already dropped this pin through `wireLongPressPinDrop`.
  if (mapEvent.type === "contextmenu" && isClickAfterLongPress(lastPinDrop, containerPoint, performance.now())) return;
  if (isPoiNearContainerPoint(containerPoint, POI_HIT_TARGET_RADIUS_PX)) {
    showToast("That is a POI · tap it to route there");
    return;
  }
  if (isEdgeNearContainerPoint(containerPoint, DROPPED_PIN_PATH_HIT_RADIUS_PX)) {
    showToast("That is a path · long-press just beside it to drop a pin");
    return;
  }
  const inOriginalMap = isOriginalMapMode() && appState.originalMapView;
  const resolved = resolveDroppedPinLatLng({
    tappedLatLng: [mapEvent.latlng.lat, mapEvent.latlng.lng],
    originalImagePixel: inOriginalMap ? mapEvent.latlng.originalImagePixel || null : null,
    projection: inOriginalMap ? appState.originalMapView.projection : null,
  });
  if (resolved.rejection) {
    showToast(
      resolved.rejection === DROPPED_PIN_REJECTIONS.BEYOND_HORIZON
        ? "No ground there · drop the pin on the map below its horizon"
        : "Cannot drop a pin there",
    );
    return;
  }
  if (!setTemporaryDestination(resolved.latLng)) return;
  lastPinDrop = containerPoint ? { x: containerPoint.x, y: containerPoint.y, timeMs: performance.now() } : null;
  showToast("B · Dropped Pin (temporary) · Stop Route removes it");
  if (typeof navigator.vibrate === "function") navigator.vibrate(12);
}

/**
 * Drop pins on a finger's long-press, detected from pointer events (`long-press.js`) so it works
 * whatever the browser does with a held touch; a mouse right-click arrives as `contextmenu`.
 */
function wireLongPressPinDrop(targetMap) {
  const container = targetMap.getContainer();
  const detector = createLongPressDetector({
    onLongPress: ({ x, y }) => {
      const containerPoint = targetMap.mouseEventToContainerPoint({ clientX: x, clientY: y });
      handleMapLongPress({ type: "longpress", containerPoint, latlng: targetMap.containerPointToLatLng(containerPoint) });
    },
  });
  const isFinger = (pointerEvent) => pointerEvent.pointerType !== "mouse";
  container.addEventListener(
    "pointerdown",
    (pointerEvent) => {
      if (!isFinger(pointerEvent)) return;
      // Presses on controls, popups or markers floating over the map are theirs.
      const pressedElement = pointerEvent.target;
      if (pressedElement && pressedElement.closest && pressedElement.closest(".leaflet-control, .leaflet-popup, .leaflet-marker-icon")) {
        detector.cancel();
        return;
      }
      detector.pointerDown({ pointerId: pointerEvent.pointerId, x: pointerEvent.clientX, y: pointerEvent.clientY });
    },
    { capture: true, passive: true },
  );
  container.addEventListener(
    "pointermove",
    (pointerEvent) => {
      if (isFinger(pointerEvent)) detector.pointerMove({ pointerId: pointerEvent.pointerId, x: pointerEvent.clientX, y: pointerEvent.clientY });
    },
    { capture: true, passive: true },
  );
  for (const endEventName of ["pointerup", "pointercancel"]) {
    container.addEventListener(
      endEventName,
      (pointerEvent) => {
        if (isFinger(pointerEvent)) detector.pointerEnd({ pointerId: pointerEvent.pointerId });
      },
      { capture: true, passive: true },
    );
  }
}

const CYPHER_PRESETS = {
  snapped:
    "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) RETURN p.name AS poi, p.category AS category, p.lat AS lat, p.lon AS lon, j.id AS junction",
  runs:
    "MATCH (a:Junction {map_id: $map_id})-[r]->(b:Junction {map_id: $map_id}) WHERE type(r) <> 'NEAR' RETURN r.id AS edge_id, type(r) AS edge_type, r.difficulty AS difficulty, r.kind AS kind, r.dist_m AS dist_m, a.id AS from_id, b.id AS to_id LIMIT 25",
  summary:
    "MATCH (n {map_id: $map_id}) RETURN labels(n)[0] AS label, count(n) AS total",
};

function wireCypherDrawer() {
  const drawer = $("cypher-drawer");
  const toggleBtn = $("btn-cypher-toggle");
  const toggleText = $("cypher-btn-text");
  const cypherInput = $("cypher-input");
  const cypherOut = $("cypher-out");
  const copyBtn = $("btn-copy-cypher");
  const runBtn = $("btn-run-cypher");

  if (toggleBtn && drawer) {
    toggleBtn.onclick = () => {
      const hidden = drawer.classList.toggle("hidden");
      if (toggleText) toggleText.textContent = hidden ? "Cypher ▸" : "Cypher ▾";
      toggleBtn.setAttribute("aria-expanded", hidden ? "false" : "true");
      if (!hidden) refreshRecurringKeywords();
    };
  }
  if (cypherInput) {
    cypherInput.oninput = () => {
      appState.cypherInputDirty = true;
    };
  }
  map.on("click", (mapEvent) => {
    if (!mapEvent || !mapEvent.latlng) return;
    // The finger lifting after a long-press pin drop is not a tap.
    if (isClickAfterLongPress(lastPinDrop, mapEvent.containerPoint, performance.now())) return;
    const clickedPair = [mapEvent.latlng.lat, mapEvent.latlng.lng];
    appState.lastClickedLatLng = clickedPair;
    if (handlePoiPlacementTap(clickedPair)) return;
    // A tap that just misses a POI dot selects that POI rather than moving the user pin, and a
    // tap within 22 px of a path line selects that trail edge; a click trailing a pointer tap
    // that already selected either is ignored. Neither moves an unlocked user pin.
    if (wasPoiJustTapped(mapEvent.containerPoint) || selectPoiNearContainerPoint(mapEvent.containerPoint)) return;
    if (selectEdgeNearContainerPoint(mapEvent.containerPoint)) return;
    // The first tap beside the paths only dismisses a selected edge.
    if (appState.selectedEdgeKey) {
      clearEdgeSelection();
      return;
    }
    if (drawer && !drawer.classList.contains("hidden") && cypherInput) {
      const updatedQuery = updateCreatePoiCoordinatesInQuery(cypherInput.value, clickedPair);
      if (updatedQuery) {
        cypherInput.value = updatedQuery;
        appState.cypherInputDirty = true;
        setStatusLine(
          "Picked coordinates: " +
            clickedPair[0].toFixed(5) +
            ", " +
            clickedPair[1].toFixed(5),
        );
        return;
      }
    }
    if (shouldMapTapMoveUser(appState.locationMode)) {
      placeUserPinAt(clickedPair);
    }
  });
  document.querySelectorAll("[data-cypher-preset]").forEach((presetBtn) => {
    presetBtn.onclick = () => {
      const presetKey = presetBtn.getAttribute("data-cypher-preset");
      if (!cypherInput) return;

      if (presetKey === "gpsRoute") {
        const targetNode = resolveRouteTargetNode(
          appState.activeMapNodes,
          appState.selectedGoalId,
        );
        if (targetNode) {
          setRouteDestination(targetNode.id);
          loadRoute();
          return;
        }
        const gpsRouteQuery = buildRouteFromGpsCypher(
          appState.activeMapNodes,
          appState.selectedGoalId,
        );
        cypherInput.value = gpsRouteQuery;
        appState.cypherInputDirty = true;
        executeMapCypher(appState.activeScenario, gpsRouteQuery);
        return;
      }

      if (presetKey === "shortest") {
        const shortestQuery = buildShortestPathCypher(
          appState.activeScenario,
          appState.activeMapNodes,
          appState.selectedStartId,
          appState.selectedGoalId,
        );
        cypherInput.value = shortestQuery;
        appState.cypherInputDirty = true;
        executeMapCypher(appState.activeScenario, shortestQuery);
        return;
      }

      const template = CYPHER_PRESETS[presetKey];
      if (!template) return;
      cypherInput.value = template;
      appState.cypherInputDirty = true;
      executeMapCypher(appState.activeScenario, template);
    };
  });
  const syncButton = $("btn-sync-relatedb");
  if (syncButton) {
    syncButton.onclick = async () => {
      const syncIcon = $("sync-relatedb-icon");
      syncButton.disabled = true;
      if (syncIcon) syncIcon.classList.add("spin");
      setStatusLine("Syncing paths, nodes, edges and POIs from RelateDB…");
      try {
        const graphSummary = await syncGraphFromRelateDb();
        if (!graphSummary) setStatusLine("RelateDB sync failed — server unreachable");
      } finally {
        syncButton.disabled = false;
        if (syncIcon) syncIcon.classList.remove("spin");
      }
    };
  }
  if (runBtn) {
    runBtn.onclick = () => {
      appState.cypherInputDirty = true;
      const queryText =
        (cypherInput && cypherInput.value.trim()) ||
        (cypherOut && cypherOut.textContent.trim()) ||
        CYPHER_PRESETS.summary;
      executeMapCypher(appState.activeScenario, queryText);
    };
  }
  if (copyBtn) {
    copyBtn.onclick = async () => {
      const textToCopy =
        (cypherInput && cypherInput.value) ||
        (cypherOut && cypherOut.textContent) ||
        "";
      const label = $("copy-label");
      try {
        await writeClipboardText(textToCopy);
        if (label) label.textContent = "Copied";
        setTimeout(() => {
          if (label) label.textContent = "Copy";
        }, 1500);
      } catch {
        if (label) label.textContent = "Failed";
      }
    };
  }
}

function formatHistoryTime(ts) {
  if (!ts) return "";
  const d = new Date(ts);
  const now = new Date();
  const sameDay =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();
  if (sameDay) {
    return (
      "Today • " +
      d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    );
  }
  return (
    d.toLocaleDateString([], { month: "short", day: "2-digit" }) +
    " • " +
    d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
  );
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

const HISTORY_CARD_BASE_CLASS =
  "history-card ios-glass-card relative p-3 flex items-center gap-3 min-h-[72px]";

function buildHistoryThumbnail(item) {
  const thumbSource = item.thumbnail
    ? item.thumbnail
    : item.imageUrl
      ? getBackendAssetUrl(item.imageUrl)
      : null;
  if (thumbSource) {
    const thumbImage = document.createElement("img");
    thumbImage.src = thumbSource;
    thumbImage.alt = "";
    thumbImage.className =
      "w-12 h-12 rounded-xl object-cover shrink-0 border border-white/25";
    return thumbImage;
  }
  const placeholder = document.createElement("div");
  placeholder.className =
    "ios-glass w-12 h-12 rounded-xl shrink-0 flex items-center justify-center";
  placeholder.innerHTML =
    '<span class="material-symbols-outlined text-ink-muted text-[20px]" aria-hidden="true">map</span>';
  return placeholder;
}

function buildHistoryCard(item) {
  const isActive = item.id === appState.activeHistoryId;
  const card = document.createElement("article");
  card.className =
    HISTORY_CARD_BASE_CLASS +
    (isActive ? " !border-accent-cyan" : "");
  card.dataset.mapId = item.id;

  const openButton = document.createElement("button");
  openButton.type = "button";
  openButton.className = "flex-1 min-w-0 flex items-center gap-3 text-left";
  openButton.dataset.historyAction = "open";
  openButton.dataset.mapId = item.id;
  openButton.appendChild(buildHistoryThumbnail(item));

  const metaParts = [
    formatHistoryTime(item.timestamp),
    (item.nodeCount || "?") + " nodes",
  ];
  if (item.poiCount) metaParts.push(item.poiCount + " POIs");
  if (item.mapType && item.mapType !== "auto") metaParts.push(item.mapType);
  if (item.vlmStatus === "vlm_disabled") metaParts.push("no VLM");
  if (item.vlmStatus === "offline_cv_only") metaParts.push("VLM failed · CV only");
  const textColumn = document.createElement("div");
  textColumn.className = "flex-1 min-w-0";
  textColumn.innerHTML =
    '<p class="font-headline text-title-md text-ink-primary truncate">' +
    escapeHtml(item.title || item.id) +
    '</p><p class="font-mono text-mono-sm text-ink-muted truncate tabular-nums">' +
    escapeHtml(metaParts.filter(Boolean).join(" • ")) +
    "</p>";
  openButton.appendChild(textColumn);
  if (isActive) {
    const activeDot = document.createElement("span");
    activeDot.className = "w-2 h-2 rounded-full bg-accent-cyan shrink-0";
    activeDot.setAttribute("aria-label", "Active map");
    openButton.appendChild(activeDot);
  }
  card.appendChild(openButton);

  const trashButton = document.createElement("button");
  trashButton.type = "button";
  trashButton.className =
    "w-10 h-10 rounded-full text-ink-muted hover:text-danger-red active:text-danger-red flex items-center justify-center shrink-0 transition-colors";
  trashButton.dataset.historyAction = "request-delete";
  trashButton.dataset.mapId = item.id;
  trashButton.setAttribute("aria-label", "Delete " + (item.title || item.id));
  trashButton.innerHTML =
    '<span class="material-symbols-outlined text-[20px]" aria-hidden="true">delete_outline</span>';
  card.appendChild(trashButton);
  return card;
}

function buildHistoryConfirmCard(item) {
  const card = document.createElement("article");
  card.className =
    "history-card ios-glass-card relative p-3 !border-danger-red/60 flex items-center justify-between gap-2 min-h-[72px]";
  card.dataset.mapId = item.id;
  card.setAttribute("role", "group");
  card.setAttribute("aria-label", "Confirm deleting " + (item.title || item.id));
  card.innerHTML =
    '<span class="font-label text-label-lg text-ink-primary pl-1">Delete this map?</span>' +
    '<div class="flex items-center gap-2 shrink-0">' +
    '<button type="button" data-history-action="cancel-delete" class="ios-glass-btn px-3.5 py-2 font-label text-label-sm">Cancel</button>' +
    '<button type="button" data-history-action="confirm-delete" class="ios-glass-btn ios-glass-btn-danger px-3.5 py-2 font-label text-label-sm">Delete</button>' +
    "</div>";
  card.querySelectorAll("[data-history-action]").forEach((actionButton) => {
    actionButton.dataset.mapId = item.id;
  });
  return card;
}

function renderHistoryList() {
  const list = $("history-list");
  if (!list) return;
  const items = appState.mapHistory || [];
  const confirmation = appState.historyConfirmation;
  if (
    confirmation &&
    confirmation.kind === "item" &&
    !items.some((item) => item.id === confirmation.mapId)
  ) {
    appState.historyConfirmation = null;
  }
  if (!items.length && confirmation && confirmation.kind === "all") {
    appState.historyConfirmation = null;
  }
  const activeConfirmation = appState.historyConfirmation;
  const isEmpty = items.length === 0;

  const emptyState = $("history-empty-state");
  if (emptyState) {
    emptyState.classList.toggle("hidden", !isEmpty);
    emptyState.classList.toggle("flex", isEmpty);
  }
  list.classList.toggle("hidden", isEmpty);

  const isConfirmingClearAll = Boolean(
    activeConfirmation && activeConfirmation.kind === "all",
  );
  const clearAllButton = $("btn-clear-history");
  if (clearAllButton) {
    clearAllButton.classList.toggle("hidden", isEmpty || isConfirmingClearAll);
  }
  const clearConfirmGroup = $("history-clear-confirm");
  if (clearConfirmGroup) {
    clearConfirmGroup.classList.toggle("hidden", !isConfirmingClearAll);
    clearConfirmGroup.classList.toggle("flex", isConfirmingClearAll);
  }

  list.innerHTML = "";
  items.forEach((item) => {
    const isConfirmingItem = Boolean(
      activeConfirmation &&
        activeConfirmation.kind === "item" &&
        activeConfirmation.mapId === item.id,
    );
    list.appendChild(
      isConfirmingItem ? buildHistoryConfirmCard(item) : buildHistoryCard(item),
    );
  });
}

function resetActiveMapState() {
  appState.activeHistoryId = null;
  appState.activeScenario = DEFAULT_SCENARIO;
  appState.activeMapDetail = null;
  appState.activeMapNodes = [];
  clearRouteDestination();
  appState.selectedStartId = "";
  appState.cypherInputDirty = false;
  clearPhotoOverlay();
  clearCypherHighlightLayer();
  clearActiveCypherRouteLayer();
  clearDijkstraRouteLayer();
  loadRoute();
}

function removeMapsFromLocalHistory(mapIds) {
  appState.mapHistory = removeHistoryEntries(appState.mapHistory, mapIds);
  saveHistoryToStorage(appState.mapHistory);
  const removesActiveMap = mapIds.some(
    (mapId) =>
      mapId === appState.activeHistoryId || mapId === appState.activeScenario,
  );
  if (removesActiveMap) resetActiveMapState();
}

async function flushPendingMapDeletions() {
  const pendingIds = loadPendingMapDeletions();
  if (!pendingIds.length) return;
  const stillPendingIds = [];
  for (const mapId of pendingIds) {
    const isDeleted = await deleteMapOnServer(mapId);
    if (!isDeleted) stillPendingIds.push(mapId);
  }
  savePendingMapDeletions(stillPendingIds);
}

async function deleteHistoryMap(mapId) {
  appState.historyConfirmation = null;
  if (isBrowserStorageMode()) {
    try {
      await deleteLocalHistoryMaps([mapId]);
      setStatusLine("Map deleted from this browser");
    } catch (storageError) {
      setStatusLine("Could not delete the map: " + storageError.message);
    }
    renderHistoryList();
    if (!appState.standaloneGraph) resetActiveMapState();
    return;
  }
  removeMapsFromLocalHistory([mapId]);
  savePendingMapDeletions(loadPendingMapDeletions().concat(mapId));
  renderHistoryList();
  const isDeleted = await deleteMapOnServer(mapId);
  if (isDeleted) {
    savePendingMapDeletions(
      loadPendingMapDeletions().filter((pendingId) => pendingId !== mapId),
    );
    setStatusLine("Map deleted");
  } else {
    setStatusLine("Map removed locally — server delete will retry when online");
  }
}

async function clearAllHistoryMaps() {
  appState.historyConfirmation = null;
  if (isBrowserStorageMode()) {
    try {
      await clearLocalHistory();
      setStatusLine("All maps deleted from this browser");
    } catch (storageError) {
      setStatusLine("Could not delete the maps: " + storageError.message);
    }
    renderHistoryList();
    resetActiveMapState();
    return;
  }
  const removedIds = (appState.mapHistory || []).map((item) => item.id);
  removeMapsFromLocalHistory(removedIds);
  savePendingMapDeletions(loadPendingMapDeletions().concat(removedIds));
  renderHistoryList();
  const isCleared = await deleteAllMapsOnServer();
  if (isCleared) {
    savePendingMapDeletions([]);
    setStatusLine("All transposed maps deleted");
  } else {
    setStatusLine("Maps removed locally — server delete will retry when online");
  }
}

async function selectHistoryItem(item) {
  appState.activeHistoryId = item.id;
  appState.activeScenario = item.scenario || item.id;
  clearRouteDestination();
  appState.selectedStartId = "";
  appState.cypherInputDirty = false;
  appState.historyConfirmation = null;
  clearCypherHighlightLayer();
  renderHistoryList();
  const sheet = $("history-sheet");
  if (sheet) sheet.classList.add("hidden");

  if (isBrowserStorageMode()) {
    try {
      const opened = await openLocalMap(item.id);
      if (!opened) {
        setStatusLine("This map is no longer stored in this browser");
        await refreshHistoryFromServer();
      }
    } catch (storageError) {
      setStatusLine("Could not open the map: " + storageError.message);
    }
    renderHistoryList();
    return;
  }

  clearStandaloneMap();
  window.dispatchEvent(new CustomEvent(MAP_CHANGING_EVENT));
  const detail = await fetchMapDetail(item.id);
  appState.activeMapDetail = detail;
  if (detail && detail.bounds) {
    const center = [detail.bounds.center_lat, detail.bounds.center_lon];
    if (!hasRealUserPosition()) {
      setUserPositionWithSync(center, USER_POSITION_SOURCES.MAP_CENTER);
    }
    if (detail.image_url) {
      const placedExactly = showTransformedPhotoOverlay(
        getBackendAssetUrl(detail.image_url),
        detail.transform,
        detail.image_width,
        detail.image_height,
        {
          originalImage: detail.original_image || null,
          isRectified: /\.png$/i.test(detail.image_path || ""),
          resolveUrl: getBackendAssetUrl,
        },
      );
      if (!placedExactly) {
        showBoundsPhotoOverlay(getBackendAssetUrl(detail.image_url), detail.bounds);
      }
    } else {
      clearPhotoOverlay();
      map.setView(center, 16);
    }
    if (
      Array.isArray(detail.suggested_cypher) &&
      detail.suggested_cypher.length &&
      $("cypher-input")
    ) {
      $("cypher-input").value = detail.suggested_cypher[0];
    }
  } else if (item.imageUrl && item.bounds) {
    showBoundsPhotoOverlay(getBackendAssetUrl(item.imageUrl), item.bounds);
    if (!hasRealUserPosition()) {
      setUserPositionWithSync(
        [item.bounds.center_lat, item.bounds.center_lon],
        USER_POSITION_SOURCES.MAP_CENTER,
      );
    }
  } else {
    clearPhotoOverlay();
  }
  await loadRoute();
}

async function refreshHistoryFromServer() {
  if (isBrowserStorageMode()) {
    try {
      await refreshLocalHistory();
    } catch (storageError) {
      appState.mapHistory = [];
      setStatusLine("Maps cannot be stored in this browser: " + storageError.message);
    }
    renderHistoryList();
    return;
  }
  await flushPendingMapDeletions();
  const pendingIds = loadPendingMapDeletions();
  const local = removeHistoryEntries(loadHistoryFromStorage(), pendingIds);
  appState.mapHistory = local;
  const remote = await fetchMapsList();
  if (remote && remote.length) {
    appState.mapHistory = removeHistoryEntries(
      mergeMapHistory(local, remote),
      pendingIds,
    );
    saveHistoryToStorage(appState.mapHistory);
  }
  renderHistoryList();
}

function closeHistorySheet() {
  const sheet = $("history-sheet");
  if (sheet) sheet.classList.add("hidden");
  if (appState.historyConfirmation) {
    appState.historyConfirmation = null;
    renderHistoryList();
  }
}

function wireHistorySheet() {
  const btnHistory = $("btn-history");
  if (btnHistory)
    btnHistory.onclick = () => {
      appState.historyConfirmation = null;
      refreshHistoryFromServer();
      const sheet = $("history-sheet");
      if (sheet) sheet.classList.remove("hidden");
    };
  const btnClose = $("btn-close-history");
  if (btnClose) btnClose.onclick = closeHistorySheet;
  const sheet = $("history-sheet");
  if (sheet)
    sheet.onclick = (event) => {
      if (event.target === sheet) closeHistorySheet();
    };

  const list = $("history-list");
  if (list)
    list.onclick = (event) => {
      const actionButton = event.target.closest("[data-history-action]");
      if (!actionButton || !list.contains(actionButton)) return;
      const mapId = actionButton.dataset.mapId;
      const action = actionButton.dataset.historyAction;
      if (action === "open") {
        const item = (appState.mapHistory || []).find(
          (entry) => entry.id === mapId,
        );
        if (item) selectHistoryItem(item);
      } else if (action === "request-delete") {
        appState.historyConfirmation = { kind: "item", mapId };
        renderHistoryList();
      } else if (action === "cancel-delete") {
        appState.historyConfirmation = null;
        renderHistoryList();
      } else if (action === "confirm-delete") {
        deleteHistoryMap(mapId);
      }
    };

  const clearAllButton = $("btn-clear-history");
  if (clearAllButton)
    clearAllButton.onclick = () => {
      appState.historyConfirmation = { kind: "all" };
      renderHistoryList();
    };
  const clearCancelButton = $("btn-clear-history-cancel");
  if (clearCancelButton)
    clearCancelButton.onclick = () => {
      appState.historyConfirmation = null;
      renderHistoryList();
    };
  const clearConfirmButton = $("btn-clear-history-confirm");
  if (clearConfirmButton) clearConfirmButton.onclick = () => clearAllHistoryMaps();

  window.addEventListener("trailgraph:history-updated", () => {
    if (isBrowserStorageMode()) {
      // The scan already put the new map first in appState.mapHistory.
      renderHistoryList();
      return;
    }
    appState.mapHistory = removeHistoryEntries(
      loadHistoryFromStorage(),
      loadPendingMapDeletions(),
    );
    renderHistoryList();
  });
  window.addEventListener("trailgraph:map-graph-updated", (event) => {
    refreshHistoryFromServer();
    handleGraphMutationResult(event.detail && event.detail.cypherResult);
  });
  window.addEventListener("trailgraph:map-graph-synced", (event) => {
    const graphSummary = (event.detail && event.detail.graphSummary) || {};
    refreshHistoryFromServer();
    if (hasRouteDestination()) refreshDestinationRoute({ immediate: true });
    setStatusLine(
      "Synced from RelateDB: " +
        (graphSummary.edgeCount || 0) +
        " path edges · " +
        (graphSummary.nodeCount || 0) +
        " nodes · " +
        (graphSummary.poiCount || 0) +
        " POIs",
    );
  });

  const exportButton = $("btn-open-export");
  if (exportButton) exportButton.onclick = () => openShareSheet("export");
  const importButton = $("btn-open-import");
  if (importButton) importButton.onclick = () => openShareSheet("import");
  window.addEventListener(MAPS_IMPORTED_EVENT, async (event) => {
    const importedIds = (event.detail && event.detail.mapIds) || [];
    await refreshHistoryFromServer();
    const firstImported = (appState.mapHistory || []).find((item) => importedIds.includes(item.id));
    if (!firstImported) return;
    closeShareSheet({ restoreHistory: false });
    closeHistorySheet();
    await selectHistoryItem(firstImported);
  });
  window.addEventListener("trailgraph:destination-selected", (event) => {
    const detail = (event && event.detail) || {};
    handleDestinationSelected(detail.nodeId, {
      fromCypherHit: Boolean(detail.fromCypherHit),
    });
  });
}

function wireTransposeNav() {
  const go = $("btn-go-transpose");
  if (go)
    go.onclick = () => {
      openTransposeView();
      restoreCalibrationState();
    };
  const close = $("btn-close-transpose");
  if (close) close.onclick = closeTransposeView;
}

function wireRecenter() {
  const btn = $("btn-recenter");
  if (btn)
    btn.onclick = () => {
      // The Map view keeps its zoom and pans smoothly over the original photo.
      if (isOriginalMapMode()) map.panTo(appState.userPosition, { animate: true, duration: 0.6 });
      else map.setView(appState.userPosition, 17);
      loadRoute();
    };
}

function wireZoomControls() {
  const zoomInButton = $("btn-zoom-in");
  if (zoomInButton) zoomInButton.onclick = () => map.zoomIn();
  const zoomOutButton = $("btn-zoom-out");
  if (zoomOutButton) zoomOutButton.onclick = () => map.zoomOut();
}

/** Keep Leaflet's bottom controls (attribution) above the floating bottom bar. */
function trackBottomOverlayHeight() {
  const bottomBar = $("bottom-cypher-bar");
  if (!bottomBar || typeof ResizeObserver !== "function") return;
  const updateHeight = () => {
    document.documentElement.style.setProperty(
      "--bottom-overlay-height",
      Math.round(bottomBar.getBoundingClientRect().height) + "px",
    );
  };
  new ResizeObserver(updateHeight).observe(bottomBar);
  updateHeight();
}

function renderVlmStageControls() {
  const stages = appState.vlmStages;
  const poisToggle = $("vlm-pois-toggle");
  if (poisToggle) {
    poisToggle.checked = stages.pois;
    poisToggle.setAttribute("aria-checked", stages.pois ? "true" : "false");
  }
  const pathsToggle = $("vlm-paths-toggle");
  if (pathsToggle) {
    pathsToggle.checked = stages.paths;
    pathsToggle.setAttribute("aria-checked", stages.paths ? "true" : "false");
  }
  const summary = $("vlm-stage-summary");
  if (summary) {
    summary.textContent = describeVlmStages(stages);
    summary.classList.toggle("text-accent-cyan", usesAnyVlmStage(stages));
    summary.classList.toggle("text-gps-emerald", !usesAnyVlmStage(stages));
  }
}

function wireVlmStageToggles() {
  appState.vlmStages = loadVlmStages(window.localStorage);
  const onToggle = () => {
    appState.vlmStages = {
      pois: Boolean($("vlm-pois-toggle") && $("vlm-pois-toggle").checked),
      paths: Boolean($("vlm-paths-toggle") && $("vlm-paths-toggle").checked),
    };
    saveVlmStages(window.localStorage, appState.vlmStages);
    renderVlmStageControls();
  };
  ["vlm-pois-toggle", "vlm-paths-toggle"].forEach((toggleId) => {
    const toggle = $(toggleId);
    if (toggle) toggle.onchange = onToggle;
  });
  renderVlmStageControls();
}

function renderOsmMergeControl() {
  const toggle = $("osm-merge-toggle");
  if (toggle) {
    toggle.checked = appState.osmMergeEnabled;
    toggle.setAttribute("aria-checked", appState.osmMergeEnabled ? "true" : "false");
  }
  const summary = $("osm-merge-summary");
  if (summary) {
    summary.textContent = describeOsmMergeSetting(appState.osmMergeEnabled);
    summary.classList.toggle("text-gps-emerald", appState.osmMergeEnabled);
    summary.classList.toggle("text-ink-muted", !appState.osmMergeEnabled);
  }
}

function wireOsmMergeToggle() {
  appState.osmMergeEnabled = loadOsmMergeEnabled(window.localStorage);
  const toggle = $("osm-merge-toggle");
  if (toggle)
    toggle.onchange = () => {
      appState.osmMergeEnabled = Boolean(toggle.checked);
      saveOsmMergeEnabled(window.localStorage, appState.osmMergeEnabled);
      renderOsmMergeControl();
    };
  renderOsmMergeControl();
}

function wireLocationMode() {
  const thumbLock = $("btn-thumb-lock");
  if (thumbLock)
    thumbLock.onclick = () =>
      setLocationMode(nextModeForPinToggle(appState.locationMode));
  const resumeLiveGps = $("btn-resume-live-gps");
  if (resumeLiveGps)
    resumeLiveGps.onclick = () => setLocationMode(LOCATION_MODES.LIVE_GPS);
  updateLocationModeUi(appState.locationMode);
}

let photoViewer = null;

function wireCalibration() {
  photoViewer = initCrosshairViewer({
    viewportId: "photo-viewport",
    stageId: "photo-stage",
    zoomReadoutId: "photo-zoom-readout",
    loupeId: "photo-loupe",
    loupeImgId: "photo-loupe-img",
    zoomInId: "photo-zoom-in",
    zoomOutId: "photo-zoom-out",
    initialScale: 1,
  });

  setPhotoActivePin(1);

  const setPhoto = $("btn-set-photo-pin");
  if (setPhoto)
    setPhoto.onclick = () => {
      const img = $("calib-photo-img");
      if (!img || !img.naturalWidth) {
        setStatusLine("Load a photo first");
        return;
      }
      const pin = appState.activePhotoPin;
      const pixels = viewportCenterToImagePixels(
        $("photo-viewport"),
        $("photo-stage"),
        img,
        photoViewer.getState(),
      );
      if (!pixels) return;
      appState.photoPinPixels[pin - 1] = pixels;
      refreshPinMarkers();
      updatePinSummaries();
      if (pin >= FIRST_EXTRA_PIN) {
        setPhotoActivePin(pin);
        renderExtraPinCards();
        return;
      }
      const other = pin === 1 ? 2 : 1;
      if (!appState.photoPinPixels[other - 1]) setPhotoActivePin(other);
      else setPhotoActivePin(pin);
    };

  // Place (or hide) the photo marker of every pin from its stored pixel.
  function refreshPinMarkers() {
    const img = $("calib-photo-img");
    appState.photoPinPixels.forEach((pixels, index) => {
      const marker = photoPinMarker(index + 1);
      if (!marker) return;
      const pos = pixels && img ? imagePixelsToViewportPercent($("photo-viewport"), img, pixels) : null;
      if (pos) {
        marker.style.left = pos.left + "%";
        marker.style.top = pos.top + "%";
        marker.classList.remove("hidden");
      } else {
        marker.classList.add("hidden");
      }
    });
  }

  function renderExtraPinCards() {
    renderExtraPins({
      onSelect: (pin) => {
        selectPinForPhotoEdit(pin);
        renderExtraPinCards();
      },
      onChange: () => {
        if (appState.activePhotoPin > appState.photoPinPixels.length) setPhotoActivePin(1);
        refreshPinMarkers();
        updatePinSummaries();
        renderExtraPinCards();
      },
    });
  }

  const addPinButton = $("btn-add-pin");
  if (addPinButton)
    addPinButton.onclick = () => {
      const pin = addExtraPin();
      if (!pin) {
        setStatusLine("At most 12 pins");
        return;
      }
      setPhotoActivePin(pin);
      renderExtraPinCards();
    };

  function selectPinForPhotoEdit(pin) {
    setPhotoActivePin(pin);
    const px = appState.photoPinPixels[pin - 1];
    const img = $("calib-photo-img");
    if (px && img && img.naturalWidth && photoViewer) {
      const pos = imagePixelsToViewportPercent($("photo-viewport"), img, px);
      if (pos) photoViewer.centerOnPercent(pos.left, pos.top);
    }
  }

  // Tapping a pin's card makes it the pin the crosshair sets (and re-centers the
  // photo on it if it is already placed).
  const pinCard1 = $("pin1-card");
  if (pinCard1) pinCard1.addEventListener("click", () => selectPinForPhotoEdit(1));
  const pinCard2 = $("pin2-card");
  if (pinCard2) pinCard2.addEventListener("click", () => selectPinForPhotoEdit(2));

  const resync = $("btn-resync-gps");
  if (resync)
    resync.onclick = () => {
      if (!window.isSecureContext) {
        setStatusLine(LIVE_GPS_UNAVAILABLE_MESSAGES.insecure);
        return;
      }
      if (!navigator.geolocation) {
        setStatusLine("Geolocation unavailable");
        return;
      }
      navigator.geolocation.getCurrentPosition(
        (pos) => {
          const latLng = [pos.coords.latitude, pos.coords.longitude];
          appState.pinGps[0] = latLng;
          if (shouldAcceptGpsFix(appState.locationMode)) {
            setUserPosition(latLng, USER_POSITION_SOURCES.GPS);
          }
          updatePinSummaries();
        },
        (err) => setStatusLine("GPS: " + (err.message || err.code)),
        { enableHighAccuracy: true, timeout: 12000 },
      );
    };

  function wireSmartInput(inputId, pasteId, pinIndex) {
    const input = $(inputId);
    const manualPasteHint = "Paste into the Pin " + (pinIndex + 1) + " field (long-press → Paste)";
    let typingTimer = null;
    const apply = () => {
      clearTimeout(typingTimer);
      const text = ((input && input.value) || "").trim();
      if (!text) {
        // Emptying the field clears this pin's GPS.
        appState.pinGps[pinIndex] = null;
        updatePinSummaries();
        return;
      }
      const parsed = parseCoordinateText(text);
      if (parsed) {
        appState.pinGps[pinIndex] = parsed;
        if (pinIndex === 0 && !hasRealUserPosition()) {
          setUserPosition(parsed, USER_POSITION_SOURCES.MAP_CENTER);
        }
        updatePinSummaries();
        const scanMessage = $("scan-msg");
        if (scanMessage && scanMessage.textContent === manualPasteHint) setScanMessage("");
      }
    };
    // When the page cannot read the clipboard itself (plain-HTTP pages have no
    // Clipboard API; mobile browsers and WebViews often refuse it), put the cursor in
    // the field so the keyboard's clipboard suggestion or long-press Paste is one tap
    // away. Focus must happen inside the tap for mobile keyboards to open.
    const focusFieldForManualPaste = () => {
      if (!input) return;
      input.focus();
      input.select();
      setScanMessage(manualPasteHint);
    };
    const pasteBtn = $(pasteId);
    if (pasteBtn)
      pasteBtn.onclick = async () => {
        if (!canReadClipboard()) {
          focusFieldForManualPaste();
          return;
        }
        try {
          const text = await readClipboardText();
          if (text && input) {
            input.value = text.trim();
            apply();
          } else {
            focusFieldForManualPaste();
          }
        } catch {
          focusFieldForManualPaste();
        }
      };
    if (input) {
      input.onchange = apply;
      input.onkeydown = (event) => {
        if (event.key === "Enter") apply();
      };
      // Apply pasted or typed text shortly after it lands, without waiting for blur.
      input.addEventListener("input", () => {
        clearTimeout(typingTimer);
        typingTimer = setTimeout(apply, 500);
      });
    }
  }

  wireSmartInput("pin1-smart", "btn-paste-pin1", 0);
  wireSmartInput("pin2-smart", "btn-paste-pin2", 1);

  const reset = $("btn-reset-all");
  if (reset)
    reset.onclick = () => {
      appState.photoPinPixels[0] = null;
      appState.photoPinPixels[1] = null;
      appState.pinGps[1] = null;
      clearExtraPins();
      ["photo-pin1-marker", "photo-pin2-marker"].forEach((id) => {
        const m = $(id);
        if (m) m.classList.add("hidden");
      });
      const img = $("calib-photo-img");
      if (img) {
        img.removeAttribute("src");
        img.classList.add("hidden");
      }
      releaseRotatedPhoto();
      appState.originalPhotoDataUrl = null;
      appState.originalPhotoName = "";
      appState.photoRotationDeg = 0;
      syncRotationControlsUi(0);
      if ($("photo-status")) $("photo-status").textContent = "No image yet";
      if ($("pin1-smart")) $("pin1-smart").value = "";
      if ($("pin2-smart")) $("pin2-smart").value = "";
      if ($("scan-msg")) $("scan-msg").textContent = "";
      if (photoViewer) photoViewer.reset();
      if (appState.userPosition)
        appState.pinGps[0] = appState.userPosition.slice();
      updatePinSummaries();
      setPhotoActivePin(1);
    };

  const rotatePhoto = (nextDegrees) => {
    applyPhotoRotation(nextDegrees, {
      onResetViewer: () => {
        if (photoViewer) photoViewer.reset();
      },
      onImageReady: () => {
        if (photoViewer) photoViewer.refreshLoupe();
      },
    });
  };
  const rotateCcwBtn = $("btn-rotate-ccw");
  if (rotateCcwBtn) {
    rotateCcwBtn.onclick = () =>
      rotatePhoto((appState.photoRotationDeg || 0) - 90);
  }

  const fileIn = $("file-in");
  if (fileIn)
    fileIn.onchange = (event) => {
      const file = event.target.files && event.target.files[0];
      if (file) loadPhotoFile(file);
      event.target.value = "";
    };
  const camIn = $("cam-in");
  if (camIn)
    camIn.onchange = (event) => {
      const file = event.target.files && event.target.files[0];
      if (file) loadPhotoFile(file);
      event.target.value = "";
    };

  const submit = $("btn-transpose-submit");
  if (submit) submit.onclick = () => runMapScan();
}

/**
 * Controls that need a TrailGraph server (RelateDB Cypher, server-side path and POI refresh,
 * OSM review and upload, export/import of server maps, rectification from 3+ pins): hidden on
 * the browser-storage site.
 */
const SERVER_ONLY_ELEMENT_IDS = [
  "btn-sync-relatedb",
  "btn-refresh-vlm-pois",
  "btn-create-poi",
  "btn-refresh-paths",
  "btn-route-save-poi",
  "btn-open-export",
  "btn-open-import",
  "btn-open-osm-review",
  "btn-add-pin",
  "osm-merge-summary",
];

/** Browser-storage site: hide server-only controls, offer the VLM key field. */
function applyBrowserStorageMode() {
  document.documentElement.dataset.storageMode = "browser";
  const style = document.createElement("style");
  style.textContent = "[data-server-only]{display:none !important}";
  document.head.appendChild(style);
  for (const elementId of SERVER_ONLY_ELEMENT_IDS) {
    const element = $(elementId);
    if (element) element.dataset.serverOnly = "true";
  }
  const osmToggle = $("osm-merge-toggle");
  const osmRow = osmToggle && osmToggle.closest("label");
  if (osmRow) {
    osmRow.dataset.serverOnly = "true";
    const divider = osmRow.previousElementSibling;
    if (divider && divider.classList.contains("h-px")) divider.dataset.serverOnly = "true";
  }
  const shareButtons = $("btn-open-export") && $("btn-open-export").parentElement;
  if (shareButtons && !shareButtons.querySelector("button:not([data-server-only])")) shareButtons.dataset.serverOnly = "true";

  const databaseRow = $("browser-db-row");
  const downloadDatabaseButton = $("btn-download-rl");
  if (databaseRow && downloadDatabaseButton) {
    databaseRow.classList.remove("hidden");
    databaseRow.classList.add("flex");
    downloadDatabaseButton.onclick = async () => {
      const message = $("browser-db-message");
      downloadDatabaseButton.disabled = true;
      if (message) message.textContent = "Building trailgraph.rl from the maps in this browser…";
      try {
        const { mapCount, byteCount } = await downloadBrowserDatabase();
        if (message) message.textContent = "trailgraph.rl · " + mapCount + (mapCount === 1 ? " map · " : " maps · ") + Math.max(1, Math.round(byteCount / 1024)) + " KB";
      } catch (exportError) {
        if (message) message.textContent = exportError.message;
      } finally {
        downloadDatabaseButton.disabled = false;
      }
    };
  }
  const importDatabaseInput = $("browser-rl-import-file");
  if (importDatabaseInput) {
    importDatabaseInput.onchange = async (event) => {
      const file = event.target.files && event.target.files[0];
      event.target.value = "";
      if (!file) return;
      const message = $("browser-db-message");
      importDatabaseInput.disabled = true;
      if (message) message.textContent = "Reading the maps of " + (file.name || "the file") + "…";
      try {
        const importResult = await importBrowserDatabaseFile(file);
        const resultText = describeLocalMapImport(importResult);
        if (message) message.textContent = resultText;
        showToast(resultText);
        window.dispatchEvent(new CustomEvent(MAPS_IMPORTED_EVENT, { detail: { mapIds: importResult.addedIds } }));
      } catch (importError) {
        if (message) message.textContent = importError.message;
      } finally {
        importDatabaseInput.disabled = false;
      }
    };
  }

  const keyRow = $("vlm-key-row");
  const keyInput = $("vlm-key-input");
  if (keyRow && keyInput) {
    keyRow.classList.remove("hidden");
    keyRow.classList.add("flex");
    keyInput.value = getStoredVlmApiKey();
    keyInput.onchange = () => storeVlmApiKey(keyInput.value);
    const portalUrl = getBillingPortalUrl();
    const hint = $("vlm-key-hint");
    if (hint && portalUrl) {
      hint.append(" ");
      const portalLink = document.createElement("a");
      portalLink.href = portalUrl;
      portalLink.target = "_blank";
      portalLink.rel = "noopener";
      portalLink.className = "underline text-accent-cyan";
      portalLink.textContent = "Get a key";
      hint.append(portalLink);
    }
  }
}

function boot() {
  initGpsTelemetry();
  wireLayerToggle();
  wireCypherDrawer();
  wireHistorySheet();
  wireTransposeNav();
  wireRecenter();
  wireZoomControls();
  wireLocationMode();
  wireCalibration();
  wireVlmStageToggles();
  wireOsmMergeToggle();
  initPoiActions();
  initPathActions();
  initShareSheet();
  initOsmReview();
  initMapCompass(map);
  wirePoiTapGestures(map);
  initSmartSearch();
  initEdgeSelectionUi();
  initRouteSync();
  map.on("contextmenu", handleMapLongPress);
  wireLongPressPinDrop(map);
  trackBottomOverlayHeight();
  initEdgeMapperTab();
  // Leaflet measures its container: the map needs a new size after its tab was hidden.
  window.addEventListener(APP_TAB_CHANGED_EVENT, (event) => {
    if (event.detail.tab === APP_TABS.TRAILGRAPH) map.invalidateSize();
  });
  initAppTabs();

  if (isBrowserStorageMode()) {
    applyBrowserStorageMode();
    appState.mapHistory = [];
  } else {
    appState.mapHistory = removeHistoryEntries(
      loadHistoryFromStorage(),
      loadPendingMapDeletions(),
    );
  }
  initVlmModelPicker();
  renderHistoryList();
  const historyReady = refreshHistoryFromServer();

  if (liveGpsUnavailableReason()) {
    setUserPositionWithSync(
      SCENARIO_STARTS.park.slice(),
      USER_POSITION_SOURCES.DEFAULT,
    );
  } else {
    setUserPosition(SCENARIO_STARTS.park.slice(), USER_POSITION_SOURCES.DEFAULT);
  }
  setLocationMode(LOCATION_MODES.LIVE_GPS);
  if (isBrowserStorageMode()) {
    // Reopen the newest map kept in this browser, or start empty.
    historyReady.then(() => {
      const newestMap = (appState.mapHistory || [])[0];
      if (newestMap) selectHistoryItem(newestMap);
      else loadRoute();
    });
  } else {
    loadRoute().then(() => refreshCredits());
  }

  restoreCalibrationState();
  applyView();
}

boot();
