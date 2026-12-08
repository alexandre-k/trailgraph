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
  VLM_REQUEST_TIMEOUT_MS,
  loadRoute,
  refreshCredits,
  clearCypherHighlightLayer,
} from "./graph-api.js";
import {
  updatePinSummaries,
  updateCalibrationStatus,
  closeTransposeView,
  setPhotoActivePin,
} from "./calibration-ui.js";
import {
  normalizeRotationDeg,
  computeRotatedDimensions,
} from "./coord-math.js";
import { clearRouteDestination } from "./route-sync.js";
import { buildVlmStageFlags, describeVlmStages, usesAnyVlmStage } from "./vlm-stages.js";
import {
  map,
  setUserPosition,
  showPhotoOverlay,
  showBoundsPhotoOverlay,
  showTransformedPhotoOverlay,
  hasRealUserPosition,
  USER_POSITION_SOURCES,
} from "./map-view.js";

const MAX_WORKING_DIMENSION = 2048;
// Longest side of the uploaded photo: the server reads small map labels from it
// (`LABEL_IMAGE_MAX_SIDE` in src/lib.rs) and runs path extraction on a smaller copy.
const MAX_UPLOAD_DIMENSION = 2048;
let cachedOriginalImage = null;
let cachedOriginalSrc = null;
let rotationRenderSeq = 0;

function clearPhotoControlPins(notifyIfCleared) {
  const hadPins = Boolean(
    appState.photoPinPixels[0] || appState.photoPinPixels[1],
  );
  appState.photoPinPixels[0] = null;
  appState.photoPinPixels[1] = null;
  ["photo-pin1-marker", "photo-pin2-marker"].forEach((id) => {
    const marker = $(id);
    if (marker) marker.classList.add("hidden");
  });
  updatePinSummaries();
  updateCalibrationStatus();
  setPhotoActivePin(1);
  if (notifyIfCleared && hadPins) {
    setScanMessage("Image rotated — re-place photo pins");
  }
}

export function syncRotationControlsUi(degrees) {
  const slider = $("photo-rotation-slider");
  if (slider) slider.value = String(degrees);
  const readout = $("photo-rotation-readout");
  if (readout) {
    readout.textContent = (degrees > 0 ? "+" : "") + degrees + "°";
  }
}

export function revokeRotatedPreviewUrl() {
  if (appState.rotatedPreviewObjectUrl) {
    URL.revokeObjectURL(appState.rotatedPreviewObjectUrl);
    appState.rotatedPreviewObjectUrl = null;
  }
}

function updatePhotoStatusReadout(img) {
  const status = $("photo-status");
  if (!status || !img || !img.naturalWidth) return;
  const angle = appState.photoRotationDeg || 0;
  const angleTag = angle !== 0 ? " · " + (angle > 0 ? "+" : "") + angle + "°" : "";
  status.textContent =
    img.naturalWidth +
    "x" +
    img.naturalHeight +
    angleTag +
    " · " +
    (appState.originalPhotoName || "image");
  status.classList.add("text-gps-emerald");
}

function loadOriginalImageElement(dataUrl) {
  if (cachedOriginalImage && cachedOriginalSrc === dataUrl) {
    return Promise.resolve(cachedOriginalImage);
  }
  return new Promise((resolve, reject) => {
    const sourceImg = new Image();
    sourceImg.onload = () => {
      cachedOriginalImage = sourceImg;
      cachedOriginalSrc = dataUrl;
      resolve(sourceImg);
    };
    sourceImg.onerror = reject;
    sourceImg.src = dataUrl;
  });
}

export async function applyPhotoRotation(rawDegrees, options = {}) {
  const degrees = normalizeRotationDeg(rawDegrees);
  const angleChanged = degrees !== appState.photoRotationDeg;
  appState.photoRotationDeg = degrees;
  syncRotationControlsUi(degrees);

  if (!appState.originalPhotoDataUrl) return;

  if (angleChanged || options.forceClearPins) {
    clearPhotoControlPins(!options.silent);
    if (typeof options.onResetViewer === "function") {
      options.onResetViewer();
    }
  }

  const renderSeq = ++rotationRenderSeq;
  const img = $("calib-photo-img");
  if (!img) return;

  if (degrees === 0) {
    revokeRotatedPreviewUrl();
    img.onload = () => {
      img.classList.remove("hidden");
      img.style.display = "block";
      updatePhotoStatusReadout(img);
      const loupeImg = $("photo-loupe-img");
      if (loupeImg) {
        loupeImg.style.backgroundImage = "url('" + img.src + "')";
      }
      if (typeof options.onImageReady === "function") {
        options.onImageReady(img.src);
      }
    };
    img.src = appState.originalPhotoDataUrl;
    return;
  }

  let sourceImg;
  try {
    sourceImg = await loadOriginalImageElement(appState.originalPhotoDataUrl);
  } catch {
    setScanMessage("Failed to decode image for rotation");
    return;
  }
  if (renderSeq !== rotationRenderSeq) return;

  const origW = sourceImg.naturalWidth;
  const origH = sourceImg.naturalHeight;
  const downscale = Math.min(1, MAX_WORKING_DIMENSION / Math.max(origW, origH));
  const drawW = Math.max(1, Math.round(origW * downscale));
  const drawH = Math.max(1, Math.round(origH * downscale));
  const { width: rotatedW, height: rotatedH } = computeRotatedDimensions(
    drawW,
    drawH,
    degrees,
  );

  const canvas = document.createElement("canvas");
  canvas.width = rotatedW;
  canvas.height = rotatedH;
  const canvasContext = canvas.getContext("2d");
  canvasContext.fillStyle = "#0F172A";
  canvasContext.fillRect(0, 0, rotatedW, rotatedH);
  canvasContext.translate(rotatedW / 2, rotatedH / 2);
  canvasContext.rotate((degrees * Math.PI) / 180);
  canvasContext.drawImage(sourceImg, -drawW / 2, -drawH / 2, drawW, drawH);

  const applyRotatedUrl = (nextUrl, isObjectUrl) => {
    if (renderSeq !== rotationRenderSeq) {
      if (isObjectUrl) URL.revokeObjectURL(nextUrl);
      return;
    }
    revokeRotatedPreviewUrl();
    if (isObjectUrl) {
      appState.rotatedPreviewObjectUrl = nextUrl;
    }
    img.onload = () => {
      img.classList.remove("hidden");
      img.style.display = "block";
      updatePhotoStatusReadout(img);
      const loupeImg = $("photo-loupe-img");
      if (loupeImg) {
        loupeImg.style.backgroundImage = "url('" + nextUrl + "')";
      }
      if (typeof options.onImageReady === "function") {
        options.onImageReady(nextUrl);
      }
    };
    img.src = nextUrl;
  };

  if (typeof canvas.toBlob === "function") {
    canvas.toBlob(
      (blob) => {
        if (!blob) {
          applyRotatedUrl(canvas.toDataURL("image/jpeg", 0.92), false);
          return;
        }
        applyRotatedUrl(URL.createObjectURL(blob), true);
      },
      "image/jpeg",
      0.92,
    );
  } else {
    applyRotatedUrl(canvas.toDataURL("image/jpeg", 0.92), false);
  }
}

export function loadPhotoFile(file) {
  if (!file || !file.type.startsWith("image/")) {
    setScanMessage("Please choose an image file");
    return;
  }
  const reader = new FileReader();
  reader.onload = () => {
    revokeRotatedPreviewUrl();
    cachedOriginalImage = null;
    cachedOriginalSrc = null;
    appState.originalPhotoDataUrl = reader.result;
    appState.originalPhotoName = file.name || "image";
    appState.photoRotationDeg = 0;
    syncRotationControlsUi(0);
    applyPhotoRotation(0, { forceClearPins: true, silent: true });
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
  if (!appState.photoPinPixels[1] || !anchorGps2) {
    setScanMessage("Set Pin 2 (photo + GPS)");
    return;
  }

  const imageScale = Math.min(
    1,
    MAX_UPLOAD_DIMENSION / Math.max(img.naturalWidth, img.naturalHeight),
  );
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
    anchor2_px: scalePixel(appState.photoPinPixels[1]),
    anchor2_gps: anchorGps2,
    goal: appState.preferredGoalKind || undefined,
    img_w: canvas.width,
    img_h: canvas.height,
    sample: appState.activeSampleId || undefined,
    ...buildVlmStageFlags(appState.vlmStages),
  };

  const callsVlm = usesAnyVlmStage(appState.vlmStages);
  const stageNote = describeVlmStages(appState.vlmStages);
  if ($("transpose-label")) $("transpose-label").textContent = callsVlm ? "Scanning…" : "Transposing…";
  setScanMessage(
    callsVlm
      ? "scanning… " + stageNote + " · may take up to " + Math.round(VLM_REQUEST_TIMEOUT_MS / 60000) + " min"
      : "transposing from calibration anchors · no VLM calls",
  );
  const startedAt = Date.now();
  const progressTimer = setInterval(() => {
    setScanMessage(
      (callsVlm ? "scanning… VLM working (" : "transposing… CV extraction (") +
        Math.round((Date.now() - startedAt) / 1000) +
        "s)",
    );
  }, 1000);

  let scanResponse;
  try {
    scanResponse = await postJson("/api/maps", scanPayload, VLM_REQUEST_TIMEOUT_MS);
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
  clearRouteDestination();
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
    "done · " +
      (historyItem.nodeCount || "?") +
      " nodes · " +
      poiCount +
      " POIs · " +
      (scanJson.vlm_status || "?") +
      " · " +
      scenarioId,
  );
  if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";

  let overlayApplied = resolvedImageUrl
    ? showTransformedPhotoOverlay(
        resolvedImageUrl,
        scanJson.transform,
        scanJson.image_width,
        scanJson.image_height,
      )
    : false;
  if (!overlayApplied && resolvedImageUrl && scanJson.bounds) {
    overlayApplied = showBoundsPhotoOverlay(resolvedImageUrl, scanJson.bounds);
  }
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
  // A live GPS fix or manually pinned position stays the route origin; only a
  // provisional position is moved onto the new map.
  if (!hasRealUserPosition()) {
    const provisionalOrigin = anchorGps1
      ? anchorGps1
      : scanJson.bounds
        ? [scanJson.bounds.center_lat, scanJson.bounds.center_lon]
        : null;
    if (provisionalOrigin) {
      setUserPosition(provisionalOrigin, USER_POSITION_SOURCES.MAP_CENTER);
    }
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
