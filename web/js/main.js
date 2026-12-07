/**
 * TrailGraph v2 entry: view switching, GPS, history, calibration wiring.
 */

import {
  $,
  appState,
  API_BASE,
  DEFAULT_SCENARIO,
  SCENARIO_STARTS,
  loadHistoryFromStorage,
  saveHistoryToStorage,
  loadPendingMapDeletions,
  savePendingMapDeletions,
  setStatusLine,
} from "./state.js";
import {
  map,
  applyView,
  setUserPosition,
  showBoundsPhotoOverlay,
  clearPhotoOverlay,
} from "./map-view.js";
import {
  loadRoute,
  refreshCredits,
  fetchMapsList,
  fetchMapDetail,
  executeMapCypher,
  clearActiveCypherRouteLayer,
  clearCypherHighlightLayer,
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
} from "./calibration-ui.js";
import {
  runMapScan,
  loadPhotoFile,
  applyPhotoRotation,
  syncRotationControlsUi,
  revokeRotatedPreviewUrl,
} from "./map-scanner.js";
import { mergeMapHistory, removeHistoryEntries } from "./coord-math.js";
import {
  buildCreatePoiCypher,
  buildRouteFromGpsCypher,
  buildShortestPathCypher,
  updateCreatePoiCoordinatesInQuery,
} from "./cypher-helpers.js";

function wireLayerToggle() {
  const btnMap = $("btn-mode-map");
  const btnSat = $("btn-mode-sat");
  if (btnMap)
    btnMap.onclick = () => {
      appState.mapViewMode = "map";
      applyView();
    };
  if (btnSat)
    btnSat.onclick = () => {
      appState.mapViewMode = "sat";
      applyView();
    };
  applyView();
}

function updateLiveGpsUi(enabled) {
  const btn = $("btn-live-gps");
  const dot = $("live-gps-dot");
  if (!btn) return;
  btn.setAttribute("aria-pressed", enabled ? "true" : "false");
  if (enabled) {
    btn.className =
      "inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-slate-deep/90 backdrop-blur-md border border-slate-border text-gps-emerald font-label text-label-sm";
    if (dot)
      dot.className = "w-1.5 h-1.5 rounded-full bg-gps-emerald inline-block";
  } else {
    btn.className =
      "inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-slate-deep/90 backdrop-blur-md border border-slate-border text-ink-muted font-label text-label-sm";
    if (dot)
      dot.className = "w-1.5 h-1.5 rounded-full bg-ink-muted inline-block";
  }
}

function setLiveGps(enabled) {
  if (enabled && !window.isSecureContext) {
    appState.liveGpsEnabled = false;
    updateLiveGpsUi(false);
    if (appState.geoWatchId != null && navigator.geolocation) {
      navigator.geolocation.clearWatch(appState.geoWatchId);
      appState.geoWatchId = null;
    }
    setStatusLine(
      "Live GPS requires HTTPS — tap the map to place your GPS pin manually",
    );
    return;
  }
  if (enabled && !navigator.geolocation) {
    appState.liveGpsEnabled = false;
    updateLiveGpsUi(false);
    setStatusLine(
      "Geolocation unavailable — tap the map to place your GPS pin manually",
    );
    return;
  }
  appState.liveGpsEnabled = enabled;
  updateLiveGpsUi(enabled);
  if (enabled) {
    if (appState.geoWatchId != null) {
      navigator.geolocation.clearWatch(appState.geoWatchId);
    }
    appState.geoWatchId = navigator.geolocation.watchPosition(
      (pos) => {
        const latLng = [pos.coords.latitude, pos.coords.longitude];
        appState.manualPositionSet = false;
        setUserPositionWithSync(latLng);
        if (appState.liveGpsEnabled) {
          clearActiveCypherRouteLayer();
          map.setView(latLng, map.getZoom());
          loadRoute();
        }
      },
      (err) => setStatusLine("GPS error: " + (err.message || err.code)),
      { enableHighAccuracy: true, maximumAge: 5000, timeout: 15000 },
    );
  } else if (appState.geoWatchId != null) {
    navigator.geolocation.clearWatch(appState.geoWatchId);
    appState.geoWatchId = null;
  }
}

const CYPHER_PRESETS = {
  snapped:
    "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->(j:Junction) RETURN p.name AS poi, p.category AS category, p.lat AS lat, p.lon AS lon, j.id AS junction",
  runs:
    "MATCH (a:Junction {map_id: $map_id})-[r]->(b:Junction {map_id: $map_id}) RETURN type(r) AS edge_type, r.difficulty AS difficulty, r.kind AS kind, r.dist_m AS dist_m LIMIT 25",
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
      requestAnimationFrame(() => map.invalidateSize());
    };
  }
  if (cypherInput) {
    cypherInput.oninput = () => {
      appState.cypherInputDirty = true;
    };
  }
  map.on("click", (mapEvent) => {
    if (!mapEvent || !mapEvent.latlng) return;
    const clickedPair = [mapEvent.latlng.lat, mapEvent.latlng.lng];
    appState.lastClickedLatLng = clickedPair;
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
    if (!appState.liveGpsEnabled) {
      appState.manualPositionSet = true;
      setUserPositionWithSync(clickedPair);
      clearCypherHighlightLayer();
      loadRoute();
    }
  });
  document.querySelectorAll("[data-cypher-preset]").forEach((presetBtn) => {
    presetBtn.onclick = () => {
      const presetKey = presetBtn.getAttribute("data-cypher-preset");
      if (!cypherInput) return;

      if (presetKey === "refreshPois") {
        const refreshQuery = "CALL trailgraph.refresh_pois()";
        cypherInput.value = refreshQuery;
        appState.cypherInputDirty = true;
        executeMapCypher(appState.activeScenario, refreshQuery, null, 240000);
        return;
      }

      if (presetKey === "createPoi") {
        const template = buildCreatePoiCypher(
          appState.activeScenario,
          appState.lastClickedLatLng || appState.userPosition,
          appState.customPoiCounter,
        );
        cypherInput.value = template;
        appState.cypherInputDirty = true;
        cypherInput.focus();
        setStatusLine(
          "Click map to update lat/lon or press Run Query to create & auto-snap POI",
        );
        return;
      }

      if (presetKey === "gpsRoute") {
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
        await navigator.clipboard.writeText(textToCopy);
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

function wireRouteFilters() {
  const difficultySelect = $("filter-difficulty");
  if (difficultySelect) {
    difficultySelect.onchange = () => {
      appState.maxDifficulty = difficultySelect.value || "";
      clearActiveCypherRouteLayer();
      loadRoute();
    };
  }
  const stepFreeCheckbox = $("filter-step-free");
  if (stepFreeCheckbox) {
    stepFreeCheckbox.onchange = () => {
      appState.stepFreeOnly = Boolean(stepFreeCheckbox.checked);
      clearActiveCypherRouteLayer();
      loadRoute();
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
  "history-card relative p-3 rounded-xl bg-card-abyss border flex items-center gap-3 min-h-[72px]";

function buildHistoryThumbnail(item) {
  const thumbSource = item.thumbnail
    ? item.thumbnail
    : item.imageUrl
      ? API_BASE + item.imageUrl
      : null;
  if (thumbSource) {
    const thumbImage = document.createElement("img");
    thumbImage.src = thumbSource;
    thumbImage.alt = "";
    thumbImage.className =
      "w-12 h-12 rounded-lg object-cover shrink-0 border border-card-border";
    return thumbImage;
  }
  const placeholder = document.createElement("div");
  placeholder.className =
    "w-12 h-12 rounded-lg bg-btn-slate border border-card-border shrink-0 flex items-center justify-center";
  placeholder.innerHTML =
    '<span class="material-symbols-outlined text-ink-muted text-[20px]" aria-hidden="true">map</span>';
  return placeholder;
}

function buildHistoryCard(item) {
  const isActive = item.id === appState.activeHistoryId;
  const card = document.createElement("article");
  card.className =
    HISTORY_CARD_BASE_CLASS +
    (isActive ? " border-accent-cyan" : " border-card-border");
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
    "w-10 h-10 rounded-lg text-ink-muted hover:text-danger-red active:text-danger-red flex items-center justify-center shrink-0 transition-colors";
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
    "history-card relative p-3 rounded-xl bg-card-abyss border border-danger-red/50 flex items-center justify-between gap-2 min-h-[72px]";
  card.dataset.mapId = item.id;
  card.setAttribute("role", "group");
  card.setAttribute("aria-label", "Confirm deleting " + (item.title || item.id));
  card.innerHTML =
    '<span class="font-label text-label-lg text-ink-primary pl-1">Delete this map?</span>' +
    '<div class="flex items-center gap-2 shrink-0">' +
    '<button type="button" data-history-action="cancel-delete" class="px-3.5 py-2 rounded-full bg-btn-slate border border-card-border text-ink-primary font-label text-label-sm hover:opacity-90 transition-opacity">Cancel</button>' +
    '<button type="button" data-history-action="confirm-delete" class="px-3.5 py-2 rounded-full bg-danger-solid text-ink-primary font-label text-label-sm hover:opacity-90 transition-opacity">Delete</button>' +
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
  appState.selectedGoalId = "";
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
  appState.selectedGoalId = "";
  appState.selectedStartId = "";
  appState.cypherInputDirty = false;
  appState.historyConfirmation = null;
  clearCypherHighlightLayer();
  renderHistoryList();
  const sheet = $("history-sheet");
  if (sheet) sheet.classList.add("hidden");

  const detail = await fetchMapDetail(item.id);
  appState.activeMapDetail = detail;
  if (detail && detail.bounds) {
    const center = [detail.bounds.center_lat, detail.bounds.center_lon];
    setUserPositionWithSync(center);
    if (detail.image_url) {
      showBoundsPhotoOverlay(API_BASE + detail.image_url, detail.bounds);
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
    showBoundsPhotoOverlay(API_BASE + item.imageUrl, item.bounds);
    setUserPositionWithSync([item.bounds.center_lat, item.bounds.center_lon]);
  } else {
    clearPhotoOverlay();
  }
  await loadRoute();
}

async function refreshHistoryFromServer() {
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
    appState.mapHistory = removeHistoryEntries(
      loadHistoryFromStorage(),
      loadPendingMapDeletions(),
    );
    renderHistoryList();
  });
  window.addEventListener("trailgraph:map-graph-updated", () => {
    refreshHistoryFromServer();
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
      map.setView(appState.userPosition, 17);
      loadRoute();
    };
}

function wireLiveGps() {
  const btn = $("btn-live-gps");
  if (btn) btn.onclick = () => setLiveGps(!appState.liveGpsEnabled);
  updateLiveGpsUi(appState.liveGpsEnabled);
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
      const pos = photoViewer.getCenterPercent();
      const marker = $(pin === 1 ? "photo-pin1-marker" : "photo-pin2-marker");
      if (marker) {
        marker.style.left = pos.left + "%";
        marker.style.top = pos.top + "%";
        marker.classList.remove("hidden");
      }
      updatePinSummaries();
      const other = pin === 1 ? 2 : 1;
      if (!appState.photoPinPixels[other - 1]) setPhotoActivePin(other);
      else setPhotoActivePin(pin);
    };

  function selectPinForPhotoEdit(pin) {
    setPhotoActivePin(pin);
    const px = appState.photoPinPixels[pin - 1];
    const img = $("calib-photo-img");
    if (px && img && img.naturalWidth && photoViewer) {
      const leftPct = (px[0] / img.naturalWidth) * 100;
      const topPct = (px[1] / img.naturalHeight) * 100;
      photoViewer.centerOnPercent(leftPct, topPct);
    }
  }

  const edit1 = $("edit-pin1-btn");
  if (edit1) edit1.onclick = () => selectPinForPhotoEdit(1);
  const edit2 = $("edit-pin2-btn");
  if (edit2) edit2.onclick = () => selectPinForPhotoEdit(2);

  const resync = $("btn-resync-gps");
  if (resync)
    resync.onclick = () => {
      if (!window.isSecureContext) {
        setStatusLine(
          "Live GPS requires HTTPS — tap the map to place your GPS pin manually",
        );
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
          setUserPosition(latLng);
          updatePinSummaries();
        },
        (err) => setStatusLine("GPS: " + (err.message || err.code)),
        { enableHighAccuracy: true, timeout: 12000 },
      );
    };

  function wireSmartInput(inputId, pasteId, clearId, pinIndex) {
    const apply = () => {
      const el = $(inputId);
      const text = (el && el.value) || "";
      const parsed = parseCoordinateText(text);
      if (parsed) {
        appState.pinGps[pinIndex] = parsed;
        if (pinIndex === 0) setUserPosition(parsed);
        updatePinSummaries();
      }
    };
    const pasteBtn = $(pasteId);
    if (pasteBtn)
      pasteBtn.onclick = async () => {
        try {
          const text = await navigator.clipboard.readText();
          if (text && $(inputId)) {
            $(inputId).value = text.trim();
            apply();
          }
        } catch {
          setStatusLine("Clipboard blocked — paste into the field");
        }
      };
    const clearBtn = $(clearId);
    if (clearBtn)
      clearBtn.onclick = () => {
        if ($(inputId)) $(inputId).value = "";
        appState.pinGps[pinIndex] = null;
        updatePinSummaries();
      };
    const input = $(inputId);
    if (input) {
      input.onchange = apply;
      input.onkeydown = (event) => {
        if (event.key === "Enter") apply();
      };
    }
  }

  wireSmartInput("pin1-smart", "btn-paste-pin1", "clear-pin1", 0);
  wireSmartInput("pin2-smart", "btn-paste-pin2", "clear-pin2", 1);

  const adv = $("btn-advanced");
  if (adv)
    adv.onclick = () => {
      const panel = $("adv-panel");
      const chev = $("adv-chev");
      if (!panel) return;
      const hidden = panel.classList.toggle("hidden");
      if (chev) chev.textContent = hidden ? "expand_more" : "expand_less";
    };

  const reset = $("btn-reset-all");
  if (reset)
    reset.onclick = () => {
      appState.photoPinPixels[0] = null;
      appState.photoPinPixels[1] = null;
      appState.pinGps[1] = null;
      ["photo-pin1-marker", "photo-pin2-marker"].forEach((id) => {
        const m = $(id);
        if (m) m.classList.add("hidden");
      });
      const img = $("calib-photo-img");
      if (img) {
        img.removeAttribute("src");
        img.classList.add("hidden");
      }
      revokeRotatedPreviewUrl();
      appState.originalPhotoDataUrl = null;
      appState.originalPhotoName = "";
      appState.photoRotationDeg = 0;
      syncRotationControlsUi(0);
      if ($("photo-status")) $("photo-status").textContent = "No image yet";
      if ($("pin1-smart")) $("pin1-smart").value = "";
      if ($("pin2-smart")) $("pin2-smart").value = "";
      if ($("mpp")) $("mpp").value = "";
      if ($("api-key")) $("api-key").value = "";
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
  const rotateCwBtn = $("btn-rotate-cw");
  if (rotateCwBtn) {
    rotateCwBtn.onclick = () =>
      rotatePhoto((appState.photoRotationDeg || 0) + 90);
  }
  const rotateResetBtn = $("btn-rotate-reset");
  if (rotateResetBtn) {
    rotateResetBtn.onclick = () => rotatePhoto(0);
  }
  const rotateSlider = $("photo-rotation-slider");
  if (rotateSlider) {
    rotateSlider.oninput = () => {
      rotatePhoto(parseFloat(rotateSlider.value));
    };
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

function boot() {
  wireLayerToggle();
  wireRouteFilters();
  wireCypherDrawer();
  wireHistorySheet();
  wireTransposeNav();
  wireRecenter();
  wireLiveGps();
  wireCalibration();

  appState.mapHistory = removeHistoryEntries(
    loadHistoryFromStorage(),
    loadPendingMapDeletions(),
  );
  renderHistoryList();
  refreshHistoryFromServer();

  if (window.isSecureContext && navigator.geolocation) {
    navigator.geolocation.getCurrentPosition(
      (pos) => {
        const latLng = [pos.coords.latitude, pos.coords.longitude];
        setUserPositionWithSync(latLng);
        map.setView(latLng, 16);
        loadRoute().then(() => refreshCredits());
      },
      () => {
        setUserPositionWithSync(SCENARIO_STARTS.park.slice());
        loadRoute().then(() => refreshCredits());
      },
      { enableHighAccuracy: true, timeout: 8000 },
    );
  } else {
    setUserPositionWithSync(SCENARIO_STARTS.park.slice());
    loadRoute().then(() => {
      refreshCredits();
      if (!window.isSecureContext) {
        setStatusLine(
          "Live GPS requires HTTPS — tap the map to place your GPS pin manually",
        );
      }
    });
  }

  restoreCalibrationState();
  applyView();
}

boot();
