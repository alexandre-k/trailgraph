/**
 * Map scan: load photo, encode JPEG, POST /api/scan-map, update history.
 */

import {
  $,
  appState,
  API_BASE,
  setScanMessage,
  loadHistoryFromStorage,
  saveHistoryToStorage,
} from "./state.js";
import {
  postJson,
  loadRoute,
  refreshCredits,
  clearCypherHighlightLayer,
} from "./graph-api.js";
import {
  updatePinSummaries,
  updateCalibrationStatus,
  closeTransposeView,
} from "./calibration-ui.js";
import {
  map,
  setUserPosition,
  showPhotoOverlay,
  showBoundsPhotoOverlay,
} from "./map-view.js";

export function loadPhotoFile(file) {
  if (!file || !file.type.startsWith("image/")) {
    setScanMessage("Please choose an image file");
    return;
  }
  const reader = new FileReader();
  reader.onload = () => {
    const img = $("calib-photo-img");
    if (!img) return;
    img.onload = () => {
      img.classList.remove("hidden");
      img.style.display = "block";
      const status = $("photo-status");
      if (status) {
        status.textContent =
          img.naturalWidth + "x" + img.naturalHeight + " · " + (file.name || "image");
        status.classList.add("text-gps-emerald");
      }
      appState.photoPinPixels[0] = null;
      appState.photoPinPixels[1] = null;
      ["photo-pin1-marker", "photo-pin2-marker"].forEach((id) => {
        const m = $(id);
        if (m) m.classList.add("hidden");
      });
      updateCalibrationStatus();
      const loupeImg = $("photo-loupe-img");
      if (loupeImg) loupeImg.style.backgroundImage = "url('" + img.src + "')";
    };
    img.src = reader.result;
  };
  reader.readAsDataURL(file);
}

export async function runMapScan() {
  const img = $("calib-photo-img");
  if (!img || !img.naturalWidth || img.classList.contains("hidden")) {
    setScanMessage("Upload a map photo first");
    return;
  }
  const anchorGps1 = appState.pinGps[0];
  const anchorGps2 = appState.pinGps[1];
  if (!anchorGps1) {
    setScanMessage("Pin 1 GPS missing — set GPS or re-sync");
    return;
  }
  if (!appState.photoPinPixels[0]) {
    setScanMessage("Set Pin 1 on the photo (crosshair)");
    return;
  }
  if (!appState.photoPinPixels[1] && !anchorGps2) {
    const mpp = parseFloat(($("mpp") && $("mpp").value) || "");
    if (!(mpp > 0)) {
      setScanMessage("Set Pin 2 (photo + GPS) or provide scale m/px");
      return;
    }
  }

  const metersPerPixel = parseFloat(($("mpp") && $("mpp").value) || "");
  const imageScale = Math.min(1, 1024 / img.naturalWidth);
  const scalePixel = (pixel) =>
    pixel ? [pixel[0] * imageScale, pixel[1] * imageScale] : undefined;

  const canvas = document.createElement("canvas");
  canvas.width = Math.round(img.naturalWidth * imageScale);
  canvas.height = Math.round(img.naturalHeight * imageScale);
  canvas.getContext("2d").drawImage(img, 0, 0, canvas.width, canvas.height);

  const mapNameInput = $("map-name");
  const mapTypeSelect = $("map-type");
  const requestedName = mapNameInput ? mapNameInput.value.trim() : "";
  const requestedMapType = mapTypeSelect ? mapTypeSelect.value : "auto";

  const scanPayload = {
    image_base64: canvas.toDataURL("image/jpeg", 0.85),
    name: requestedName || undefined,
    map_type: requestedMapType !== "auto" ? requestedMapType : undefined,
    anchor1_px: scalePixel(appState.photoPinPixels[0]),
    anchor1_gps: anchorGps1,
    anchor2_px:
      appState.photoPinPixels[1] && anchorGps2
        ? scalePixel(appState.photoPinPixels[1])
        : undefined,
    anchor2_gps:
      appState.photoPinPixels[1] && anchorGps2 ? anchorGps2 : undefined,
    scale_m_per_px:
      metersPerPixel > 0 ? metersPerPixel / imageScale : undefined,
    goal: appState.preferredGoalKind || undefined,
    api_key: ($("api-key") && $("api-key").value) || undefined,
    img_w: canvas.width,
    img_h: canvas.height,
    sample: appState.activeSampleId || undefined,
  };

  if ($("transpose-label")) $("transpose-label").textContent = "Scanning…";
  setScanMessage("scanning… VLM may take 30–120s");
  const startedAt = Date.now();
  const progressTimer = setInterval(() => {
    setScanMessage(
      "scanning… VLM working (" +
        Math.round((Date.now() - startedAt) / 1000) +
        "s)",
    );
  }, 1000);

  let scanResponse;
  try {
    scanResponse = await postJson("/api/maps", scanPayload, 180000);
  } finally {
    clearInterval(progressTimer);
  }

  if (!scanResponse) {
    setScanMessage("server unreachable");
    if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";
    return;
  }

  appState.isOffline = false;
  const scanJson = scanResponse.json;
  if (!scanResponse.ok) {
    setScanMessage(scanJson.error || "scan failed");
    if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";
    refreshCredits();
    return;
  }

  const scenarioId =
    scanJson.id ||
    scanJson.scenario ||
    scanJson.scn ||
    "scan-" + Math.floor(Date.now() / 1000);
  appState.activeScenario = scenarioId;
  appState.lastScanResult = scanJson;
  appState.activeMapDetail = scanJson;
  appState.selectedGoalId = "";
  appState.selectedStartId = "";
  appState.cypherInputDirty = false;
  clearCypherHighlightLayer();

  const stats = scanJson.stats || {};
  const nodeCount =
    stats.junction_count ||
    (scanJson.landmarks || scanJson.nodes || []).length ||
    scanJson.node_count ||
    0;
  const poiCount = stats.poi_count || scanJson.poi_count || 0;
  const resolvedImageUrl = scanJson.image_url
    ? API_BASE + scanJson.image_url
    : null;

  const historyItem = {
    id: scenarioId,
    title:
      requestedName ||
      scanJson.name ||
      scanJson.title ||
      "Scan " + new Date().toLocaleString(),
    timestamp: scanJson.created_at ? scanJson.created_at * 1000 : Date.now(),
    nodeCount,
    poiCount,
    edgeCount: stats.edge_count || 0,
    mapType: scanJson.map_type || requestedMapType || "auto",
    imageUrl: scanJson.image_url || null,
    bounds: scanJson.bounds || null,
    vlmStatus: scanJson.vlm_status || "",
    thumbnail: resolvedImageUrl || canvas.toDataURL("image/jpeg", 0.4),
    scenario: scenarioId,
  };
  const history = loadHistoryFromStorage();
  const filtered = history.filter((entry) => entry.id !== historyItem.id);
  filtered.unshift(historyItem);
  saveHistoryToStorage(filtered.slice(0, 30));
  appState.mapHistory = filtered.slice(0, 30);
  appState.activeHistoryId = historyItem.id;

  setScanMessage(
    "done · " + (historyItem.nodeCount || "?") + " nodes · " + poiCount + " POIs · " + scenarioId,
  );
  if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";

  const overlayApplied =
    resolvedImageUrl && scanJson.bounds
      ? showBoundsPhotoOverlay(resolvedImageUrl, scanJson.bounds)
      : false;
  if (!overlayApplied && appState.photoPinPixels[0] && anchorGps1 && appState.photoPinPixels[1] && anchorGps2) {
    showPhotoOverlay(
      img.src,
      appState.photoPinPixels[0],
      anchorGps1,
      appState.photoPinPixels[1],
      anchorGps2,
      img.naturalWidth,
      img.naturalHeight,
    );
  } else if (!overlayApplied && anchorGps1) {
    map.setView(anchorGps1, 17);
  }
  if (anchorGps1) {
    setUserPosition(anchorGps1);
  } else if (scanJson.bounds) {
    setUserPosition([scanJson.bounds.center_lat, scanJson.bounds.center_lon]);
  }
  closeTransposeView();
  await loadRoute();
  refreshCredits();
  window.dispatchEvent(
    new CustomEvent("trailgraph:history-updated", { detail: historyItem }),
  );
}

export function loadDemoSample(sampleId) {
  appState.activeSampleId = sampleId;
  setScanMessage('sample "' + sampleId + '" selected — still need photo anchors');
}
