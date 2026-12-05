async function runMapScan(quickMode) {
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
    !(photoPinPixels[0] && (photoPinPixels[1] || metersPerPixel > 0))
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
    anchor1_px: scalePixel(photoPinPixels[0]) || undefined,
    anchor1_gps: anchorGps1,
    anchor2_px:
      photoPinPixels[1] && anchorGps2
        ? scalePixel(photoPinPixels[1])
        : undefined,
    anchor2_gps: photoPinPixels[1] && anchorGps2 ? anchorGps2 : undefined,
    scale_m_per_px:
      metersPerPixel > 0 ? metersPerPixel / imageScale : undefined,
    goal: preferredGoalKind || undefined,
    api_key: $("api-key")?.value,
    img_w: canvas.width,
    img_h: canvas.height,
    sample: activeSampleId,
  };
  if ($("transpose-label"))
    $("transpose-label").textContent = "Scanning…";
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
  isOffline = false;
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
  selectedGoalId = "";
  selectedStartId = "";
  isOffline = false;
  lastScanResult = null;
  placeScannedPhoto(
    scanPayload,
    scanJson.anchor1_px || scanPayload.anchor1_px,
  );
  photoPinPixels[0] = photoPinPixels[1] = null;
  drawPhotoPins();
  if (calibrationMarkers) calibrationMarkers.clearLayers();
  if ($("transpose-label"))
    $("transpose-label").textContent = "Transposed";
  $("modal").classList.remove("open");
  SCENARIO_STARTS.scan = scanPayload.anchor1_gps;
  if ($("tab-scan")) $("tab-scan").style.display = "";
  activeScenario = "scan";
  document
    .querySelectorAll("#scenario-tabs button")
    .forEach((button) =>
      button.classList.toggle("on", button.dataset.scn === "scan"),
    );
  setTimeout(() => {
    isOffline = false;
    loadRoute();
  }, 200);
}
function placeScannedPhoto(scanPayload, anchorPixel1) {
  let anchorPixel2 = scanPayload.anchor2_px;
  let anchorGps2 = scanPayload.anchor2_gps;
  if (!anchorPixel2) {
    anchorPixel2 = [anchorPixel1[0] + 100, anchorPixel1[1]];
    anchorGps2 = [
      scanPayload.anchor1_gps[0],
      scanPayload.anchor1_gps[1] +
        (100 * (scanPayload.scale_m_per_px || 1)) /
          (111320 *
            Math.cos((scanPayload.anchor1_gps[0] * Math.PI) / 180)),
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
if ($("btn-scan-board"))
  $("btn-scan-board").onclick = () => runMapScan(false);

function loadPhotoFile(file) {
  if (!file || !calibrationImage) return;
  activeSampleId = null;
  photoPinPixels[0] = photoPinPixels[1] = null;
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
if ($("file-in"))
  $("file-in").onchange = (event) => {
    const file = event.target.files[0];
    if (file) loadPhotoFile(file);
    event.target.value = "";
  };
if ($("cam-in"))
  $("cam-in").onchange = (event) => {
    const file = event.target.files[0];
    if (file) loadPhotoFile(file);
    event.target.value = "";
  };

[1, 2].forEach((pinNumber) => {
  const box = $(`pin${pinNumber}-coords`);
  if (box) {
    box.addEventListener("change", () => applyCoordBox(pinNumber));
    box.addEventListener("keydown", (event) => {
      if (event.key === "Enter") applyCoordBox(pinNumber);
    });
  }
  const pasteButton = $(`btn-paste-${pinNumber}`);
  if (pasteButton)
    pasteButton.onclick = async () => {
      try {
        const text = await navigator.clipboard.readText();
        if ($(`pin${pinNumber}-coords`))
          $(`pin${pinNumber}-coords`).value = text.trim();
        applyCoordBox(pinNumber);
      } catch (error) {
        setScanMessage("clipboard blocked — paste into the field");
      }
    };
});

if ($("btn-reset"))
  $("btn-reset").onclick = () => {
    photoPinPixels[0] = photoPinPixels[1] = null;
    drawPhotoPins();
    if (calibrationImage) {
      calibrationImage.removeAttribute("src");
      calibrationImage.style.display = "none";
    }
    if ($("photo-status")) {
      $("photo-status").textContent = "No image yet";
      $("photo-status").classList.remove("ok");
    }
    ["pin1-coords", "pin2-coords", "a1lat", "a1lon", "a2lat", "a2lon"].forEach(
      (id) => {
        if ($(id)) $(id).value = "";
      },
    );
    if ($("transpose-label"))
      $("transpose-label").textContent = "Transpose Map";
    if ($("scan-msg")) $("scan-msg").textContent = "";
    if (calibrationMarkers) calibrationMarkers.clearLayers();
    syncPin1();
  };

async function loadDemoSample(which) {
  activeSampleId = which;
  photoPinPixels[0] = photoPinPixels[1] = null;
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
if ($("sample-park"))
  $("sample-park").onclick = () => loadDemoSample("park");
if ($("sample-trail"))
  $("sample-trail").onclick = () => loadDemoSample("trail");
if ($("btn-elevator"))
  $("btn-elevator").onclick = () => {
    preferredGoalKind = "elevator";
    setScanMessage("goal: elevator");
  };
if ($("btn-car-exit"))
  $("btn-car-exit").onclick = () => {
    preferredGoalKind = "exit";
    setScanMessage("goal: exit");
  };

["a1lat", "a1lon"].forEach((id) => {
  if ($(id)) $(id).disabled = true;
});

// --- Boot ---
loadRoute().then(() => {
  refreshCredits();
  restoreCalibrationState();
});
applyView();
