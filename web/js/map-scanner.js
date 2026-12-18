/**
 * Map scan: load photo, encode it (PNG for a server on the device or LAN, JPEG for a remote one),
 * POST /api/maps to the backend (or, in the Android app with no backend reachable, a standalone
 * scan against the build's llama-server endpoint), update history.
 */

import {
  $,
  appState,
  setScanMessage,
  setStatusLine,
  showToast,
  SCAN_MESSAGE_TONES,
  loadHistoryFromStorage,
  saveHistoryToStorage,
} from "./state.js";
import {
  getLastBackendFailure,
  postMapScan,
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
import { MAP_CHANGING_EVENT } from "./smart-search.js";
import { chooseScanUploadFormat, describeBackendVlmProblem } from "./endpoint-config.js";
import {
  getBackendAssetUrl,
  getBackendBaseUrl,
  getOwnVlmEndpoint,
  getVlmEndpoint,
  hasBackendTarget,
  isBrowserStorageMode,
  scansRunOnDevice,
} from "./endpoints.js";
import { saveStandaloneScanInBrowser } from "./local-map-session.js";
import { clearStandaloneMap, runStandaloneTranspose } from "./standalone-transpose.js";
import { loadUprightPhoto } from "./image-orientation.js";
import { buildExtraAnchorsPayload, clearExtraPins } from "./extra-pins.js";
import { buildVlmStageFlags, describeVlmStages, usesAnyVlmStage } from "./vlm-stages.js";
import { buildVlmRequestOverrides } from "./vlm-settings.js";
import { buildOsmMergeFlag, describeOsmMergeResult } from "./osm-merge-setting.js";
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
/** JPEG quality of the photo sent straight to llama-server when no TrailGraph server answers. */
const STANDALONE_VLM_JPEG_QUALITY = 0.85;
/**
 * JPEG quality of the on-screen rotated preview. The preview is only looked at and pinned; the
 * scan upload is drawn from `rotatedPhotoCanvas`, so this lossy copy never reaches the server.
 * (A PNG preview took seconds to encode on a phone for every 90° tap.)
 */
const ROTATED_PREVIEW_JPEG_QUALITY = 0.92;
/** Decode of the upright original, shared by the preload and every rotation of that photo. */
let cachedOriginalImagePromise = null;
let cachedOriginalSrc = null;
/** Full-quality pixels of the current rotation, the same size as the preview (null at 0°). */
let rotatedPhotoCanvas = null;
let rotationRenderSeq = 0;

function clearPhotoControlPins(notifyIfCleared) {
  const hadPins = appState.photoPinPixels.some(Boolean);
  appState.photoPinPixels[0] = null;
  appState.photoPinPixels[1] = null;
  clearExtraPins();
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
  const readout = $("photo-rotation-readout");
  if (readout) {
    readout.textContent = (degrees > 0 ? "+" : "") + degrees + "°";
  }
}

/** Drop the rotated preview URL and its full-quality canvas (new photo, reset, back to 0°). */
export function releaseRotatedPhoto() {
  rotatedPhotoCanvas = null;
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
  if (cachedOriginalImagePromise && cachedOriginalSrc === dataUrl) {
    return cachedOriginalImagePromise;
  }
  const decodePromise = new Promise((resolve, reject) => {
    const sourceImg = new Image();
    sourceImg.onload = () => resolve(sourceImg);
    sourceImg.onerror = reject;
    sourceImg.src = dataUrl;
  });
  cachedOriginalImagePromise = decodePromise;
  cachedOriginalSrc = dataUrl;
  // A failed decode is not cached: the next rotation tries again.
  decodePromise.catch(() => {
    if (cachedOriginalImagePromise === decodePromise) {
      cachedOriginalImagePromise = null;
      cachedOriginalSrc = null;
    }
  });
  return decodePromise;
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
    releaseRotatedPhoto();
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
    releaseRotatedPhoto();
    rotatedPhotoCanvas = canvas;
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

  // JPEG, not PNG: encoding a 2048 px PNG takes seconds on a phone. The scan upload is drawn
  // from `canvas` itself (kept in `rotatedPhotoCanvas`), so the preview's chroma subsampling
  // never reaches the server.
  if (typeof canvas.toBlob === "function") {
    canvas.toBlob(
      (blob) => {
        if (!blob) {
          applyRotatedUrl(canvas.toDataURL("image/jpeg", ROTATED_PREVIEW_JPEG_QUALITY), false);
          return;
        }
        applyRotatedUrl(URL.createObjectURL(blob), true);
      },
      "image/jpeg",
      ROTATED_PREVIEW_JPEG_QUALITY,
    );
  } else {
    applyRotatedUrl(canvas.toDataURL("image/jpeg", ROTATED_PREVIEW_JPEG_QUALITY), false);
  }
}

/**
 * Load a photo for calibration. EXIF orientation is applied here, once (`loadUprightPhoto`), so
 * pins, the uploaded image, standalone analysis and the overlay share one upright pixel space.
 */
export async function loadPhotoFile(file) {
  if (!file || !file.type.startsWith("image/")) {
    setScanMessage("Please choose an image file");
    return;
  }
  let uprightPhoto;
  try {
    uprightPhoto = await loadUprightPhoto(file);
  } catch (readError) {
    setScanMessage("Could not read the image: " + (readError && readError.message ? readError.message : readError), SCAN_MESSAGE_TONES.ERROR);
    return;
  }
  releaseRotatedPhoto();
  cachedOriginalImagePromise = null;
  cachedOriginalSrc = null;
  appState.originalPhotoDataUrl = uprightPhoto.dataUrl;
  appState.originalPhotoName = file.name || "image";
  appState.photoRotationDeg = 0;
  syncRotationControlsUi(0);
  applyPhotoRotation(0, { forceClearPins: true, silent: true });
  // Decode the photo now, while it is being looked at, so the first 90° tap does not wait for it.
  loadOriginalImageElement(uprightPhoto.dataUrl).catch(() => {});
}

/** Pixels the scan is drawn from: the full-quality rotated canvas, or the shown photo at 0°. */
function getScanSourceImage(img) {
  if (
    rotatedPhotoCanvas &&
    rotatedPhotoCanvas.width === img.naturalWidth &&
    rotatedPhotoCanvas.height === img.naturalHeight
  ) {
    return rotatedPhotoCanvas;
  }
  return img;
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

  const extraAnchors = buildExtraAnchorsPayload(scalePixel);
  if (extraAnchors.error) {
    setScanMessage(extraAnchors.error);
    return;
  }
  // The person's own model (Transpose → Vision model): an incomplete choice stops the scan
  // rather than silently using another model.
  const ownVlmEndpoint = usesAnyVlmStage(appState.vlmStages) ? getOwnVlmEndpoint() : null;
  if (ownVlmEndpoint && ownVlmEndpoint.error) {
    setScanMessage(ownVlmEndpoint.error, SCAN_MESSAGE_TONES.ERROR);
    return;
  }

  const canvas = document.createElement("canvas");
  canvas.width = Math.round(img.naturalWidth * imageScale);
  canvas.height = Math.round(img.naturalHeight * imageScale);
  canvas.getContext("2d").drawImage(getScanSourceImage(img), 0, 0, canvas.width, canvas.height);

  const mapNameInput = $("map-name");
  const mapTypeSelect = $("map-type");
  const requestedName = mapNameInput ? mapNameInput.value.trim() : "";
  const requestedMapType = mapTypeSelect ? mapTypeSelect.value : "auto";

  const uploadFormat = chooseScanUploadFormat({
    backendBaseUrl: getBackendBaseUrl(),
    pageOrigin: window.location.origin,
  });
  const scanPayload = {
    image_base64: canvas.toDataURL(uploadFormat.mimeType, uploadFormat.quality),
    name: requestedName || undefined,
    map_type: requestedMapType !== "auto" ? requestedMapType : undefined,
    anchor1_px: scalePixel(appState.photoPinPixels[0]),
    anchor1_gps: anchorGps1,
    anchor2_px: scalePixel(appState.photoPinPixels[1]),
    anchor2_gps: anchorGps2,
    extra_anchors: extraAnchors.anchors.length ? extraAnchors.anchors : undefined,
    goal: appState.preferredGoalKind || undefined,
    img_w: canvas.width,
    img_h: canvas.height,
    sample: appState.activeSampleId || undefined,
    ...buildVlmStageFlags(appState.vlmStages),
    ...buildOsmMergeFlag(appState.osmMergeEnabled),
    ...buildVlmRequestOverrides(ownVlmEndpoint),
  };

  const callsVlm = usesAnyVlmStage(appState.vlmStages);
  const stageNote = describeVlmStages(appState.vlmStages) + (ownVlmEndpoint ? " via " + ownVlmEndpoint.label + " · " + ownVlmEndpoint.model : "");
  if ($("transpose-label")) $("transpose-label").textContent = callsVlm ? "Scanning…" : "Transposing…";
  setScanMessage(
    callsVlm
      ? "scanning… " + stageNote + " · a few minutes on a phone"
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

  const vlmEndpoint = getVlmEndpoint();
  let scanResponse = null;
  try {
    if (hasBackendTarget()) {
      // A background job on the server: no fixed wait to run out, however long the phone takes.
      scanResponse = await postMapScan(scanPayload);
    }
  } finally {
    clearInterval(progressTimer);
  }

  if (!scanResponse) {
    const backendFailure = getLastBackendFailure();
    const backendReason = hasBackendTarget()
      ? (backendFailure && backendFailure.message) || "TrailGraph backend unreachable"
      : isBrowserStorageMode()
        ? "maps are kept in this browser"
        : "no TrailGraph backend in this app build";
    if (hasBackendTarget()) console.error("[scan] backend scan unavailable:", backendReason);
    if (scansRunOnDevice() && extraAnchors.anchors.length) {
      // Rectifying an oblique map from 3+ pins runs in the TrailGraph server (embedded in the app).
      const message =
        "Rectifying from " + (extraAnchors.anchors.length + 2) + " pins needs the TrailGraph server — " + backendReason;
      setScanMessage(message, SCAN_MESSAGE_TONES.ERROR);
      setStatusLine(message);
      if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";
      return;
    }
    if (scansRunOnDevice()) {
      await runStandaloneScan(
        {
          uploadCanvas: canvas,
          // The VLM resizes the image itself, so it gets a smaller JPEG rather than the PNG upload.
          imageDataUrl:
            uploadFormat.mimeType === "image/jpeg"
              ? scanPayload.image_base64
              : canvas.toDataURL("image/jpeg", STANDALONE_VLM_JPEG_QUALITY),
          imageWidth: canvas.width,
          imageHeight: canvas.height,
          anchor1Pixel: scanPayload.anchor1_px,
          anchor1Gps: anchorGps1,
          anchor2Pixel: scanPayload.anchor2_px,
          anchor2Gps: anchorGps2,
          displayImageUrl: img.src,
          displayImageWidth: img.naturalWidth,
          displayImageHeight: img.naturalHeight,
          displayAnchor1Pixel: appState.photoPinPixels[0],
          displayAnchor2Pixel: appState.photoPinPixels[1],
          title: requestedName,
          mapType: requestedMapType,
        },
        vlmEndpoint,
        backendReason,
      );
      return;
    }
    setScanMessage(backendReason, SCAN_MESSAGE_TONES.ERROR);
    setStatusLine(backendReason);
    if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";
    return;
  }

  appState.isOffline = false;
  const scanJson = scanResponse.json;
  if (!scanResponse.ok) {
    const failureText = scanJson.error || "scan failed (HTTP " + scanResponse.status + ")";
    console.error("[scan] backend scan failed:", failureText);
    setScanMessage(failureText, SCAN_MESSAGE_TONES.ERROR);
    if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";
    refreshCredits();
    return;
  }
  clearStandaloneMap();
  window.dispatchEvent(new CustomEvent(MAP_CHANGING_EVENT));
  const vlmProblem = describeBackendVlmProblem(scanJson, appState.vlmStages);
  if (vlmProblem) console.error("[vlm] " + vlmProblem);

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
  const resolvedImageUrl = getBackendAssetUrl(scanJson.image_url);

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

  const osmMergeNote = describeOsmMergeResult(scanJson.osm_merge);
  const doneSummary =
    (historyItem.nodeCount || "?") + " nodes · " + poiCount + " POIs · " + scenarioId + (osmMergeNote ? " · " + osmMergeNote : "");
  if (vlmProblem) {
    setScanMessage("saved CV-only · " + doneSummary + " · " + vlmProblem, SCAN_MESSAGE_TONES.ERROR);
    setStatusLine(vlmProblem);
  } else {
    setScanMessage(
      "done · " + doneSummary + " · " + (scanJson.vlm_status || "?"),
      SCAN_MESSAGE_TONES.SUCCESS,
    );
  }
  if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";

  let overlayApplied = resolvedImageUrl
    ? showTransformedPhotoOverlay(
        resolvedImageUrl,
        scanJson.transform,
        scanJson.image_width,
        scanJson.image_height,
        {
          originalImage: scanJson.original_image || null,
          isRectified: Boolean(scanJson.rectification),
          resolveUrl: getBackendAssetUrl,
        },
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
  // The Transpose sheet that holds the scan message is closed now: a failed OSM merge (busy
  // Overpass, offline) would otherwise only show up the next time the sheet is opened.
  if (scanJson.osm_merge && scanJson.osm_merge.status === "failed") {
    const osmFailureNotice = "Map saved without OSM data · " + osmMergeNote + " · tap Paths later to merge it";
    setStatusLine(osmFailureNotice);
    showToast(osmFailureNotice);
  }
  window.dispatchEvent(
    new CustomEvent("trailgraph:history-updated", { detail: historyItem }),
  );
}

/** Status text of a finished standalone scan, e.g. `24 POIs (19 on labels) · 131 path edges · 72% connected`. */
function describeStandaloneResult(result) {
  const { summary, report } = result;
  const parts = [];
  if (report.poiSource === "label_strips") {
    parts.push(summary.poiCount + " POIs read from " + report.labelsDetected + " map labels");
  } else if (report.poisFromVlm || summary.poiCount) {
    parts.push(summary.poiCount + " POIs" + (report.poisOnLabels ? " (" + report.poisOnLabels + " on labels)" : ""));
  }
  parts.push(summary.edgeCount + " path edges · " + Math.round(summary.lengthM) + " m");
  if (summary.edgeCount) parts.push(Math.round(report.connectedShare * 100) + "% connected");
  const removed = report.removed;
  const removedCount = removed.gridPattern + removed.outsideMap + removed.duplicates;
  if (removedCount) {
    parts.push(
      removedCount +
        " VLM POIs dropped (" +
        [
          removed.outsideMap ? removed.outsideMap + " outside the map" : "",
          removed.gridPattern ? removed.gridPattern + " on a guessed grid" : "",
          removed.duplicates ? removed.duplicates + " duplicates" : "",
        ]
          .filter(Boolean)
          .join(", ") +
        ")",
    );
  }
  if (summary.poiCount > summary.snappedPoiCount) parts.push(summary.poiCount - summary.snappedPoiCount + " POIs far from any path");
  return parts.join(" · ");
}

/**
 * Standalone scan in the app without a reachable backend: on-device region masking, walkway
 * extraction and path graph, plus the build's llama-server for POIs when a VLM stage is on. The
 * result is drawn and routed like a backend map. Every problem is shown: a VLM failure (with its
 * endpoint) in red next to the on-device paths, a missing VLM URL, or a scan that found nothing.
 */
async function runStandaloneScan(scan, configuredVlmEndpoint, backendReason) {
  const callsVlm = usesAnyVlmStage(appState.vlmStages);
  // The browser-storage site's VLM is paid with the visitor's key: without one, paths only.
  const missingVlmKey = callsVlm && configuredVlmEndpoint.keyRequired && !configuredVlmEndpoint.apiKey;
  const vlmEndpoint = missingVlmKey ? { ...configuredVlmEndpoint, url: "" } : configuredVlmEndpoint;
  const noVlmReason = missingVlmKey ? "no VLM API key (Transpose → VLM API key)" : "no VLM URL in this build (TRAILGRAPH_VLM_URL)";
  const vlmNote = callsVlm && vlmEndpoint.url ? describeVlmStages(appState.vlmStages) + " via " + vlmEndpoint.url : "on-device paths only";
  const startedAt = Date.now();
  let currentStep = "analysing the map on this device";
  const progressTimer = setInterval(() => {
    setScanMessage("standalone · " + currentStep + " · " + vlmNote + " (" + Math.round((Date.now() - startedAt) / 1000) + "s)");
  }, 1000);
  setScanMessage((hasBackendTarget() ? backendReason + " → " : "") + "standalone scan · " + vlmNote);
  let result;
  try {
    result = await runStandaloneTranspose(scan, appState.vlmStages, vlmEndpoint, (step) => {
      currentStep = step;
    });
  } catch (standaloneError) {
    const message = standaloneError && standaloneError.message ? standaloneError.message : String(standaloneError);
    console.error("[standalone] scan failed:", message);
    setScanMessage(message, SCAN_MESSAGE_TONES.ERROR);
    setStatusLine(message);
    return;
  } finally {
    clearInterval(progressTimer);
    if ($("transpose-label")) $("transpose-label").textContent = "Transpose Map";
  }

  const { summary } = result;
  if (!summary.edgeCount && !summary.poiCount) {
    const message =
      "found no paths or POIs on this photo" +
      (result.vlmError ? " · " + result.vlmError : callsVlm && !vlmEndpoint.url ? " · " + noVlmReason : "");
    setScanMessage(message, SCAN_MESSAGE_TONES.ERROR);
    setStatusLine(message);
    return;
  }

  clearRouteDestination();
  window.dispatchEvent(new CustomEvent(MAP_CHANGING_EVENT));
  appState.standaloneGraph = result.graph;
  appState.standaloneReport = result.report;
  appState.activeHistoryId = null;
  appState.activeMapDetail = null;
  appState.selectedStartId = "";
  clearCypherHighlightLayer();
  showPhotoOverlay(
    scan.displayImageUrl,
    scan.displayAnchor1Pixel,
    scan.anchor1Gps,
    scan.displayAnchor2Pixel,
    scan.anchor2Gps,
    scan.displayImageWidth,
    scan.displayImageHeight,
  );
  if (!hasRealUserPosition()) setUserPosition(scan.anchor1Gps, USER_POSITION_SOURCES.MAP_CENTER);
  await loadRoute();

  const resultText = describeStandaloneResult(result);
  let problem = "";
  if (result.vlmError) problem = result.vlmError + " — no VLM POIs";
  else if (callsVlm && !vlmEndpoint.url) problem = noVlmReason + " — no POIs";
  else if (appState.vlmStages.pois && vlmEndpoint.url && !result.report.poisFromVlm) problem = "VLM at " + vlmEndpoint.url + " found no POIs";
  const tapHint = summary.snappedPoiCount ? " · tap a POI to route" : "";
  let savedNote = "not saved (no backend)";
  if (isBrowserStorageMode()) {
    try {
      const savedSummary = await saveStandaloneScanInBrowser(scan, result, {
        vlmStatus: result.vlmError || (callsVlm && !vlmEndpoint.url) ? "on-device" : callsVlm ? "on-device+vlm" : "on-device",
      });
      savedNote = "saved in this browser";
      window.dispatchEvent(new CustomEvent("trailgraph:history-updated", { detail: savedSummary }));
    } catch (storageError) {
      savedNote = "not saved: " + (storageError && storageError.message ? storageError.message : String(storageError));
      console.error("[local-maps] save failed:", storageError);
    }
  }
  if (problem) {
    const savedSuffix = isBrowserStorageMode() ? " · " + savedNote : "";
    setScanMessage("standalone · " + resultText + " · " + problem + savedSuffix, SCAN_MESSAGE_TONES.ERROR);
    setStatusLine("Standalone map · " + resultText + " · " + problem + savedSuffix);
  } else {
    const isSaved = savedNote === "saved in this browser";
    setScanMessage("standalone done · " + resultText + " · " + savedNote, isSaved || !isBrowserStorageMode() ? SCAN_MESSAGE_TONES.SUCCESS : SCAN_MESSAGE_TONES.ERROR);
    setStatusLine(
      isBrowserStorageMode()
        ? "Map · " + resultText + tapHint + " · " + savedNote
        : "Standalone map · " + resultText + tapHint + " · not saved (" + backendReason + ")",
    );
  }
  closeTransposeView();
}

export function loadDemoSample(sampleId) {
  appState.activeSampleId = sampleId;
  setScanMessage('sample "' + sampleId + '" selected — still need photo anchors');
}
