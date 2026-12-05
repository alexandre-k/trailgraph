/**
 * TrailGraph v2 entry: view switching, GPS, history, calibration wiring.
 */

import {
  $,
  appState,
  SCENARIO_STARTS,
  loadHistoryFromStorage,
  saveHistoryToStorage,
  setStatusLine,
} from "./state.js";
import { map, applyView, setUserPosition } from "./map-view.js";
import { loadRoute, refreshCredits, fetchMapsList } from "./graph-api.js";
import {
  parseCoordinateText,
  initCrosshairViewer,
  initCalibrationMap,
  openTransposeView,
  closeTransposeView,
  restoreCalibrationState,
  setUserPositionWithSync,
  setPhotoActivePin,
  setSatActivePin,
  updatePinSummaries,
  updateCalibrationStatus,
  placeCalibrationMarker,
  viewportCenterToImagePixels,
} from "./calibration-ui.js";
import { runMapScan, loadPhotoFile } from "./map-scanner.js";
import { mergeMapHistory } from "./coord-math.js";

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
  appState.liveGpsEnabled = enabled;
  updateLiveGpsUi(enabled);
  if (enabled) {
    if (!navigator.geolocation) {
      setStatusLine("Geolocation unavailable");
      setLiveGps(false);
      return;
    }
    if (appState.geoWatchId != null) {
      navigator.geolocation.clearWatch(appState.geoWatchId);
    }
    appState.geoWatchId = navigator.geolocation.watchPosition(
      (pos) => {
        const latLng = [pos.coords.latitude, pos.coords.longitude];
        appState.manualPositionSet = false;
        setUserPositionWithSync(latLng);
        if (appState.liveGpsEnabled) {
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

function wireCypherDrawer() {
  const drawer = $("cypher-drawer");
  const btn = $("btn-cypher-toggle");
  const text = $("cypher-btn-text");
  if (btn && drawer) {
    btn.onclick = () => {
      const hidden = drawer.classList.toggle("hidden");
      if (text) text.textContent = hidden ? "Cypher ▸" : "Cypher ▾";
      btn.setAttribute("aria-expanded", hidden ? "false" : "true");
    };
  }
  const copyBtn = $("btn-copy-cypher");
  if (copyBtn) {
    copyBtn.onclick = async () => {
      const out = $("cypher-out");
      const label = $("copy-label");
      try {
        await navigator.clipboard.writeText(out ? out.textContent : "");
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

function renderHistoryList() {
  const list = $("history-list");
  if (!list) return;
  const items = appState.mapHistory || [];
  if (!items.length) {
    list.innerHTML =
      '<p class="font-body text-body-sm text-ink-muted px-1">No transposed maps yet. Use “Transpose a Map” to create one.</p>';
    return;
  }
  list.innerHTML = "";
  items.forEach((item) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className =
      "history-item p-2.5 rounded-xl bg-slate-deep border flex items-center gap-3 text-left " +
      (item.id === appState.activeHistoryId
        ? "border-accent-cyan"
        : "border-slate-border");
    const thumb = item.thumbnail
      ? '<img src="' +
        item.thumbnail +
        '" alt="" class="w-12 h-12 rounded-lg object-cover shrink-0" />'
      : '<div class="w-12 h-12 rounded-lg bg-slate-surface border border-slate-border shrink-0 flex items-center justify-center"><span class="material-symbols-outlined text-ink-muted text-[20px]">map</span></div>';
    btn.innerHTML =
      thumb +
      '<div class="flex-1 min-w-0"><p class="font-headline text-title-md text-ink-primary truncate">' +
      escapeHtml(item.title || item.id) +
      '</p><p class="font-mono text-mono-sm text-ink-muted">' +
      formatHistoryTime(item.timestamp) +
      " • " +
      (item.nodeCount || "?") +
      " nodes</p></div>" +
      (item.id === appState.activeHistoryId
        ? '<span class="w-2 h-2 rounded-full bg-accent-cyan shrink-0"></span>'
        : "");
    btn.onclick = () => selectHistoryItem(item);
    list.appendChild(btn);
  });
}

async function selectHistoryItem(item) {
  appState.activeHistoryId = item.id;
  appState.activeScenario = item.scenario || item.id;
  appState.selectedGoalId = "";
  appState.selectedStartId = "";
  renderHistoryList();
  const sheet = $("history-sheet");
  if (sheet) sheet.classList.add("hidden");
  await loadRoute();
}

async function refreshHistoryFromServer() {
  const local = loadHistoryFromStorage();
  appState.mapHistory = local;
  const remote = await fetchMapsList();
  if (remote && remote.length) {
    appState.mapHistory = mergeMapHistory(local, remote);
    saveHistoryToStorage(appState.mapHistory);
  }
  renderHistoryList();
}

function wireHistorySheet() {
  const btnHistory = $("btn-history");
  if (btnHistory)
    btnHistory.onclick = () => {
      refreshHistoryFromServer();
      const sheet = $("history-sheet");
      if (sheet) sheet.classList.remove("hidden");
    };
  const btnClose = $("btn-close-history");
  if (btnClose)
    btnClose.onclick = () => {
      const sheet = $("history-sheet");
      if (sheet) sheet.classList.add("hidden");
    };
  const sheet = $("history-sheet");
  if (sheet)
    sheet.onclick = (event) => {
      if (event.target === sheet) sheet.classList.add("hidden");
    };
  window.addEventListener("trailgraph:history-updated", () => {
    appState.mapHistory = loadHistoryFromStorage();
    renderHistoryList();
  });
}

function wireTransposeNav() {
  const go = $("btn-go-transpose");
  if (go)
    go.onclick = () => {
      openTransposeView();
      initCalibrationMap();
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

  initCalibrationMap();
  setPhotoActivePin(1);
  setSatActivePin(2);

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
      setPhotoActivePin(pin === 1 ? 2 : 1);
      updateCalibrationStatus();
    };

  const setSat = $("btn-set-sat-pin");
  if (setSat)
    setSat.onclick = () => {
      const calibMap = appState.calibrationMap || initCalibrationMap();
      if (!calibMap) return;
      const center = calibMap.getCenter();
      const pin = appState.activeSatPin;
      const latLng = [center.lat, center.lng];
      appState.pinGps[pin - 1] = latLng;
      placeCalibrationMarker(pin - 1, latLng);
      if (pin === 1) setUserPosition(latLng);
      updatePinSummaries();
      setSatActivePin(pin === 1 ? 2 : 1);
    };

  const edit1 = $("edit-pin1-btn");
  if (edit1)
    edit1.onclick = () => {
      setPhotoActivePin(1);
      setSatActivePin(1);
      if (appState.pinGps[0] && appState.calibrationMap) {
        appState.calibrationMap.setView(appState.pinGps[0], 18);
      }
    };
  const edit2 = $("edit-pin2-btn");
  if (edit2)
    edit2.onclick = () => {
      setPhotoActivePin(2);
      setSatActivePin(2);
      if (appState.pinGps[1] && appState.calibrationMap) {
        appState.calibrationMap.setView(appState.pinGps[1], 18);
      }
    };

  const resync = $("btn-resync-gps");
  if (resync)
    resync.onclick = () => {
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
          if (appState.calibrationMap) {
            appState.calibrationMap.setView(latLng, 17);
            placeCalibrationMarker(0, latLng);
          }
        },
        (err) => setStatusLine("GPS: " + (err.message || err.code)),
        { enableHighAccuracy: true, timeout: 12000 },
      );
    };

  const paste1 = $("btn-paste-pin1");
  if (paste1)
    paste1.onclick = async () => {
      try {
        const text = await navigator.clipboard.readText();
        if (text) {
          $("pin1-smart").value = text.trim();
          applyPin1Smart();
        }
      } catch {
        setStatusLine("Clipboard blocked — paste into the field");
      }
    };

  const clear1 = $("clear-pin1");
  if (clear1)
    clear1.onclick = () => {
      if ($("pin1-smart")) $("pin1-smart").value = "";
      appState.pinGps[0] = null;
      updatePinSummaries();
    };

  function applyPin1Smart() {
    const text = ($("pin1-smart") && $("pin1-smart").value) || "";
    const parsed = parseCoordinateText(text);
    if (parsed) {
      appState.pinGps[0] = parsed;
      setUserPosition(parsed);
      updatePinSummaries();
      if (appState.calibrationMap) {
        appState.calibrationMap.setView(parsed, 17);
        placeCalibrationMarker(0, parsed);
      }
    }
  }

  const smart = $("pin1-smart");
  if (smart) {
    smart.onchange = applyPin1Smart;
    smart.onkeydown = (event) => {
      if (event.key === "Enter") applyPin1Smart();
    };
  }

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
      if ($("photo-status")) $("photo-status").textContent = "No image yet";
      if ($("pin1-smart")) $("pin1-smart").value = "";
      if ($("mpp")) $("mpp").value = "";
      if ($("api-key")) $("api-key").value = "";
      if ($("scan-msg")) $("scan-msg").textContent = "";
      if (appState.calibrationMarkers) appState.calibrationMarkers.clearLayers();
      if (photoViewer) photoViewer.reset();
      if (appState.userPosition)
        appState.pinGps[0] = appState.userPosition.slice();
      updatePinSummaries();
      setPhotoActivePin(1);
      setSatActivePin(2);
    };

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
  wireCypherDrawer();
  wireHistorySheet();
  wireTransposeNav();
  wireRecenter();
  wireLiveGps();
  wireCalibration();

  appState.mapHistory = loadHistoryFromStorage();
  renderHistoryList();

  if (navigator.geolocation) {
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
    loadRoute().then(() => refreshCredits());
  }

  restoreCalibrationState();
  applyView();
}

boot();
