/**
 * Map scan pipeline: canvas downscale, base64 JPEG, runMapScan, sample load.
 */

import { $, appState, calibrationImage, SCENARIO_STARTS, setScanMessage } from "./state.js";
import { showPhotoOverlay } from "./map-view.js";
import { postJson, loadRoute, refreshCredits } from "./graph-api.js";
import {
  applyCoordBox,
  readGpsPin,
  readNumberField,
  drawPhotoPins,
  saveCalibrationState,
} from "./calibration-ui.js";

export async function runMapScan(quickMode) {
  if (
    !calibrationImage ||
    !calibrationImage.src ||
    !calibrationImage.naturalWidth
  ) {
    setScanMessage("pick an image first");
    return;
  }
  applyCoordBox(1);
  applyCoordBox(2);
  const metersPerPixel = readNumberField("mpp");
  const anchorGps1 = readGpsPin(1);
  const anchorGps2 = readGpsPin(2);
  const imageScale = Math.min(1, 1024 / calibrationImage.naturalWidth);
  const scalePixel = (pixel) =>
    pixel && [pixel[0] * imageScale, pixel[1] * imageScale];
  if (!anchorGps1) {
    setScanMessage("Pin 1 GPS missing");
    return;
  }
  if (
    !quickMode &&
    !(
      appState.photoPinPixels[0] &&
      (appState.photoPinPixels[1] || metersPerPixel > 0)
    )
  ) {
    setScanMessage("set Pin 1 and Pin 2 on the photo");
    return;
  }
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(calibrationImage.naturalWidth * imageScale);
  canvas.height = Math.round(calibrationImage.naturalHeight * imageScale);
  canvas
    .getContext("2d")
    .drawImage(calibrationImage, 0, 0, canvas.width, canvas.height);
  const scanPayload = {
    image_base64: canvas.toDataURL("image/jpeg", 0.85),
    anchor1_px: scalePixel(appState.photoPinPixels[0]) || undefined,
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
    api_key: $("api-key")?.value,
    img_w: canvas.width,
    img_h: canvas.height,
    sample: appState.activeSampleId,
  };
  if ($("transpose-label")) $("transpose-label").textContent = "Scanning…";
  setScanMessage("scanning… VLM may take 30–120s");
  const startedAt = Date.now();
  const progressTimer = setInterval(
    () =>
      setScanMessage(
        `scanning… VLM working (${Math.round((Date.now() - startedAt) / 1000)}s)`,
      ),
    1000,
  );
  let scanResponse;
  try {
    scanResponse = await postJson("/api/scan-map", scanPayload, 180000);
  } finally {
    clearInterval(progressTimer);
  }
  if (!scanResponse) {
    setScanMessage("server unreachable");
    if ($("transpose-label"))
      $("transpose-label").textContent = "Transpose Map";
    return;
  }
  appState.isOffline = false;
  const scanJson = scanResponse.json;
  if (!scanResponse.ok) {
    setScanMessage(scanJson.error || "scan failed");
    if ($("transpose-label"))
      $("transpose-label").textContent = "Transpose Map";
    refreshCredits();
    return;
  }
  if (scanJson.needs_pin2) {
    setScanMessage("現在地 found — set Pin 2, then Transpose Map");
    if ($("transpose-label"))
      $("transpose-label").textContent = "Transpose Map";
    refreshCredits();
    return;
  }
  setScanMessage(
    `engine=${scanJson.engine} · ${scanJson.landmarks} landmarks · ${scanJson.junctions || 0} junctions · ${scanJson.paths} paths`,
  );
  if ($("cypher-code"))
    $("cypher-code").textContent = (scanJson.cypher_diff || []).join("\n");
  refreshCredits();
  appState.selectedGoalId = "";
  appState.selectedStartId = "";
  appState.isOffline = false;
  appState.lastScanResult = null;
  placeScannedPhoto(
    scanPayload,
    scanJson.anchor1_px || scanPayload.anchor1_px,
  );
  appState.photoPinPixels[0] = appState.photoPinPixels[1] = null;
  drawPhotoPins();
  if (appState.calibrationMarkers) appState.calibrationMarkers.clearLayers();
  if ($("transpose-label")) $("transpose-label").textContent = "Transposed";
  $("modal").classList.remove("open");
  SCENARIO_STARTS.scan = scanPayload.anchor1_gps;
  if ($("tab-scan")) $("tab-scan").style.display = "";
  appState.activeScenario = "scan";
  document
    .querySelectorAll("#scenario-tabs button")
    .forEach((button) =>
      button.classList.toggle("on", button.dataset.scn === "scan"),
    );
  setTimeout(() => {
    appState.isOffline = false;
    loadRoute();
  }, 200);
}

export function placeScannedPhoto(scanPayload, anchorPixel1) {
  let anchorPixel2 = scanPayload.anchor2_px;
  let anchorGps2 = scanPayload.anchor2_gps;
  if (!anchorPixel2) {
    anchorPixel2 = [anchorPixel1[0] + 100, anchorPixel1[1]];
    anchorGps2 = [
      scanPayload.anchor1_gps[0],
      scanPayload.anchor1_gps[1] +
        (100 * (scanPayload.scale_m_per_px || 1)) /
          (111320 * Math.cos((scanPayload.anchor1_gps[0] * Math.PI) / 180)),
    ];
  }
  showPhotoOverlay(
    scanPayload.image_base64,
    scanPayload.img_w,
    scanPayload.img_h,
    anchorPixel1,
    scanPayload.anchor1_gps,
    anchorPixel2,
    anchorGps2,
  );
  saveCalibrationState({
    dataUrl: scanPayload.image_base64,
    w: scanPayload.img_w,
    h: scanPayload.img_h,
    p1: anchorPixel1,
    g1: scanPayload.anchor1_gps,
    p2: anchorPixel2,
    g2: anchorGps2,
    body: scanPayload,
  });
}

export function loadPhotoFile(file) {
  if (!file || !calibrationImage) return;
  appState.activeSampleId = null;
  appState.photoPinPixels[0] = appState.photoPinPixels[1] = null;
  drawPhotoPins();
  calibrationImage.style.display = "block";
  calibrationImage.onload = () => {
    drawPhotoPins();
    if ($("photo-status")) {
      $("photo-status").textContent = file.name || "image loaded";
      $("photo-status").classList.add("ok");
    }
  };
  calibrationImage.src = URL.createObjectURL(file);
}

export async function loadDemoSample(which) {
  appState.activeSampleId = which;
  appState.photoPinPixels[0] = appState.photoPinPixels[1] = null;
  drawPhotoPins();
  const url =
    which === "trail" ? "samples/trail-map.svg" : "samples/park-map.svg";
  try {
    const response = await fetch(url);
    const blob = await response.blob();
    const file = new File([blob], which + "-map.svg", {
      type: blob.type || "image/svg+xml",
    });
    loadPhotoFile(file);
    setScanMessage("sample loaded — set pins / GPS, then Transpose Map");
  } catch (error) {
    setScanMessage("sample not found: " + url);
  }
}
