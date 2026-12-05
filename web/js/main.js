/**
 * TrailGraph entry: DOM bindings, toolbar, GPS, scenario tabs, boot.
 */

import {
  $,
  appState,
  SCENARIO_STARTS,
  calibrationImage,
  setScanMessage,
} from "./state.js";
import { map, applyView, setUserPosition } from "./map-view.js";
import { loadRoute, refreshCredits, postJson } from "./graph-api.js";
import {
  parseCoordinateText,
  applyCoordBox,
  drawPhotoPins,
  openTransposeModal,
  restoreCalibrationState,
  setUserPositionWithSync,
  updateCalibrationHint,
  syncPin1,
} from "./calibration-ui.js";
import { runMapScan, loadPhotoFile, loadDemoSample } from "./map-scanner.js";

document.querySelectorAll("#view-switch button").forEach((button) => {
  button.onclick = () => {
    appState.mapViewMode = button.dataset.view;
    applyView();
  };
});
if ($("photo-opacity"))
  $("photo-opacity").oninput = (event) => {
    appState.photoOpacity = event.target.value / 100;
    if ($("photo-opacity-val"))
      $("photo-opacity-val").textContent = event.target.value + "%";
    applyView();
  };
applyView();

function selectScenario(scenarioId) {
  appState.activeScenario = scenarioId;
  appState.selectedStartId = "";
  appState.selectedGoalId = "";
  appState.isOffline = false;
  document.querySelectorAll("#scenario-tabs button").forEach((button) => {
    button.classList.toggle("on", button.dataset.scn === scenarioId);
  });
  if (
    SCENARIO_STARTS[scenarioId] &&
    !appState.manualPositionSet &&
    !appState.liveGpsEnabled
  ) {
    setUserPositionWithSync(SCENARIO_STARTS[scenarioId].slice());
  }
  loadRoute();
}
document.querySelectorAll("#scenario-tabs button").forEach((button) => {
  button.onclick = () => selectScenario(button.dataset.scn);
});

if ($("btn-mobile-recenter"))
  $("btn-mobile-recenter").onclick = () => {
    if (SCENARIO_STARTS[appState.activeScenario] && !appState.liveGpsEnabled) {
      appState.manualPositionSet = false;
      setUserPositionWithSync(SCENARIO_STARTS[appState.activeScenario].slice());
    }
    map.setView(appState.userPosition, 17);
    loadRoute();
  };

if ($("btn-toggle-cypher"))
  $("btn-toggle-cypher").onclick = () => {
    const body = $("cypher-body");
    if (body) {
      body.hidden = !body.hidden;
      if ($("cypher-chevron"))
        $("cypher-chevron").textContent = body.hidden ? "▸" : "▾";
    }
  };

function setLiveGps(enabled) {
  appState.liveGpsEnabled = enabled;
  if ($("btn-live"))
    $("btn-live").textContent = "Live GPS: " + (enabled ? "on" : "off");
  if ($("btn-device-gps")) {
    $("btn-device-gps").textContent =
      "Use Device GPS: " + (enabled ? "on" : "off");
    $("btn-device-gps").classList.toggle("on", enabled);
  }
  if (enabled && navigator.geolocation) {
    appState.manualPositionSet = false;
    appState.selectedStartId = "";
    appState.geoWatchId = navigator.geolocation.watchPosition(
      (position) => {
        setUserPositionWithSync([
          position.coords.latitude,
          position.coords.longitude,
        ]);
        loadRoute();
      },
      () => {},
      { enableHighAccuracy: true },
    );
  } else if (appState.geoWatchId !== null) {
    navigator.geolocation.clearWatch(appState.geoWatchId);
    appState.geoWatchId = null;
  }
}
if ($("btn-live"))
  $("btn-live").onclick = () => setLiveGps(!appState.liveGpsEnabled);
if ($("btn-device-gps"))
  $("btn-device-gps").onclick = () => setLiveGps(!appState.liveGpsEnabled);

function applyHeaderGps() {
  if (!$("gps-in")) return;
  const parsed = parseCoordinateText($("gps-in").value);
  $("gps-in").style.borderColor = parsed ? "" : "var(--red)";
  if (!parsed) return;
  setLiveGps(false);
  appState.manualPositionSet = true;
  appState.selectedStartId = "";
  setUserPositionWithSync(parsed);
  map.setView(parsed, 18);
  loadRoute();
}
if ($("btn-gps-apply")) $("btn-gps-apply").onclick = applyHeaderGps;
if ($("gps-in"))
  $("gps-in").onkeydown = (event) => {
    if (event.key === "Enter") applyHeaderGps();
  };

if ($("btn-top-up"))
  $("btn-top-up").onclick = async () => {
    await postJson("/api/billing/topup", { credits: 5 });
    refreshCredits();
  };

if ($("chk-step-free")) $("chk-step-free").onchange = () => loadRoute();

if ($("btn-map-photo")) $("btn-map-photo").onclick = openTransposeModal;
if ($("btn-close-modal"))
  $("btn-close-modal").onclick = () => $("modal").classList.remove("open");
if ($("btn-free-pick"))
  $("btn-free-pick").onclick = () => {
    appState.freePickEnabled = !appState.freePickEnabled;
    $("btn-free-pick").textContent =
      "Free-Pick: " + (appState.freePickEnabled ? "on" : "off");
    ["a1lat", "a1lon"].forEach((id) => {
      if ($(id)) $(id).disabled = !appState.freePickEnabled;
    });
    if (!appState.freePickEnabled) syncPin1();
    updateCalibrationHint();
  };

if (calibrationImage)
  calibrationImage.addEventListener("click", (event) => {
    const bounds = calibrationImage.getBoundingClientRect();
    const pixel = [
      ((event.clientX - bounds.left) / bounds.width) *
        calibrationImage.naturalWidth,
      ((event.clientY - bounds.top) / bounds.height) *
        calibrationImage.naturalHeight,
    ];
    const pinIndex = !appState.photoPinPixels[0]
      ? 0
      : !appState.photoPinPixels[1]
        ? 1
        : appState.freePickEnabled
          ? appState.photoPinToggle++ % 2
          : 1;
    appState.photoPinPixels[pinIndex] = pixel;
    drawPhotoPins();
  });

if ($("btn-scan-board"))
  $("btn-scan-board").onclick = () => runMapScan(false);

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
    appState.photoPinPixels[0] = appState.photoPinPixels[1] = null;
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
    if (appState.calibrationMarkers) appState.calibrationMarkers.clearLayers();
    syncPin1();
  };

if ($("sample-park"))
  $("sample-park").onclick = () => loadDemoSample("park");
if ($("sample-trail"))
  $("sample-trail").onclick = () => loadDemoSample("trail");
if ($("btn-elevator"))
  $("btn-elevator").onclick = () => {
    appState.preferredGoalKind = "elevator";
    setScanMessage("goal: elevator");
  };
if ($("btn-car-exit"))
  $("btn-car-exit").onclick = () => {
    appState.preferredGoalKind = "exit";
    setScanMessage("goal: exit");
  };

["a1lat", "a1lon"].forEach((id) => {
  if ($(id)) $(id).disabled = true;
});

window._setStart = (id) => {
  appState.selectedStartId = id;
  loadRoute();
};
window._setGoal = (id) => {
  appState.selectedGoalId = id;
  loadRoute();
};

loadRoute().then(() => {
  refreshCredits();
  restoreCalibrationState();
});
applyView();
