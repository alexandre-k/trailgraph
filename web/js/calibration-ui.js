/**
 * Calibration UI: pin fields, GPS paste, photo pins, transpose modal map.
 */

import { $, appState, calibrationImage } from "./state.js";
import { map, setUserPosition, showPhotoOverlay } from "./map-view.js";
import { loadRoute } from "./graph-api.js";

export function readNumberField(id) {
  const element = $(id);
  return element ? parseFloat(element.value) : NaN;
}

export function readGpsPin(pinNumber) {
  const coords = [
    readNumberField(`a${pinNumber}lat`),
    readNumberField(`a${pinNumber}lon`),
  ];
  return coords.every(isFinite) ? coords : null;
}

export function parseCoordinateText(text) {
  if (!text || typeof text !== "string") return null;
  const trimmed = text.trim();
  let match = trimmed.match(/@(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/[?&]q=(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/#map=\d+\/(-?\d+\.?\d*)\/(-?\d+\.?\d*)/);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  match = trimmed.match(/geo:(-?\d+\.?\d*),\s*(-?\d+\.?\d*)/i);
  if (match) return clampLatLon(parseFloat(match[1]), parseFloat(match[2]));
  const parts = [
    ...trimmed.matchAll(/(-?\d+(?:\.\d+)?)\s*°?\s*([NSEWnsew])?/g),
  ];
  if (parts.length >= 2) {
    let values = parts.slice(0, 2).map((part) => ({
      number: parseFloat(part[1]),
      hemisphere: (part[2] || "").toUpperCase(),
    }));
    if (
      values[0].hemisphere === "E" ||
      values[0].hemisphere === "W" ||
      values[1].hemisphere === "N" ||
      values[1].hemisphere === "S"
    )
      values.reverse();
    const signed = (value) =>
      value.hemisphere === "S" || value.hemisphere === "W"
        ? -Math.abs(value.number)
        : value.number;
    return clampLatLon(signed(values[0]), signed(values[1]));
  }
  return null;
  function clampLatLon(latitude, longitude) {
    return Math.abs(latitude) <= 90 && Math.abs(longitude) <= 180
      ? [latitude, longitude]
      : null;
  }
}

export function writePinFields(pinNumber, latitude, longitude) {
  if ($(`a${pinNumber}lat`)) {
    $(`a${pinNumber}lat`).value = Number(latitude).toFixed(6);
    $(`a${pinNumber}lon`).value = Number(longitude).toFixed(6);
  }
  const box = $(`pin${pinNumber}-coords`);
  if (box)
    box.value = `${Number(latitude).toFixed(6)}, ${Number(longitude).toFixed(6)}`;
}

export function syncPin1() {
  if (!appState.freePickEnabled) {
    writePinFields(1, appState.userPosition[0], appState.userPosition[1]);
    drawCalibrationMarkers();
  }
}

export function applyCoordBox(pinNumber) {
  const box = $(`pin${pinNumber}-coords`);
  if (!box) return;
  const parsed = parseCoordinateText(box.value);
  box.style.borderColor = parsed ? "" : "var(--red)";
  if (parsed) {
    writePinFields(pinNumber, parsed[0], parsed[1]);
    drawCalibrationMarkers();
  }
}

export function updateCalibrationHint() {
  if ($("calib-hint")) {
    $("calib-hint").textContent = appState.freePickEnabled
      ? "Free-Pick: tap photo + satellite for both pins"
      : "On-site: Pin 1 = your GPS. Tap photo for Pin 2, map for Pin 2 GPS";
  }
}

export function drawCalibrationMarkers() {
  if (!appState.calibrationMap) return;
  if (appState.calibrationMarkers) appState.calibrationMarkers.remove();
  appState.calibrationMarkers = L.layerGroup().addTo(appState.calibrationMap);
  [1, 2].forEach((pinNumber) => {
    const gps = readGpsPin(pinNumber);
    if (gps) {
      L.circleMarker(gps, {
        radius: 8,
        color: "#fff",
        weight: 2,
        fillColor: pinNumber === 1 ? "#10B981" : "#06B6D4",
        fillOpacity: 1,
      })
        .bindTooltip(pinNumber === 1 ? "[YOU]" : "[TARGET]", {
          permanent: true,
        })
        .addTo(appState.calibrationMarkers);
    }
  });
}

export function drawPhotoPins() {
  document.querySelectorAll(".cpin").forEach((element) => element.remove());
  if (!calibrationImage || !calibrationImage.naturalWidth) return;
  appState.photoPinPixels.forEach((pixel, index) => {
    if (!pixel) return;
    const pin = document.createElement("div");
    pin.className = "cpin";
    pin.textContent = index + 1;
    pin.style.background = index ? "#06B6D4" : "#10B981";
    pin.style.left =
      (pixel[0] / calibrationImage.naturalWidth) * calibrationImage.clientWidth +
      "px";
    pin.style.top =
      (pixel[1] / calibrationImage.naturalHeight) *
        calibrationImage.clientHeight +
      "px";
    if ($("calib-wrap")) $("calib-wrap").appendChild(pin);
  });
}

export function loadCalibrationState() {
  try {
    return JSON.parse(localStorage.getItem("tg_calib") || "null");
  } catch (error) {
    return null;
  }
}

export function saveCalibrationState(state) {
  try {
    localStorage.setItem("tg_calib", JSON.stringify(state));
  } catch (error) {}
}

export function restoreCalibrationState() {
  const saved = loadCalibrationState();
  if (!saved || !saved.dataUrl) return;
  if (saved.a1 && $("a1lat")) {
    $("a1lat").value = saved.a1[0];
    $("a1lon").value = saved.a1[1];
  }
  if (saved.a2 && $("a2lat")) {
    $("a2lat").value = saved.a2[0];
    $("a2lon").value = saved.a2[1];
  }
  if (saved.mpp && $("mpp")) $("mpp").value = saved.mpp;
  if (calibrationImage) {
    calibrationImage.onload = () => {
      if (saved.rawPins) {
        appState.photoPinPixels[0] = saved.rawPins[0];
        appState.photoPinPixels[1] = saved.rawPins[1];
        drawPhotoPins();
      }
    };
    calibrationImage.style.display = "block";
    calibrationImage.src = saved.dataUrl;
    if ($("photo-status")) {
      $("photo-status").textContent = "restored image";
      $("photo-status").classList.add("ok");
    }
  }
  if (saved.p1 && saved.g1 && saved.p2 && saved.g2) {
    showPhotoOverlay(
      saved.dataUrl,
      saved.w,
      saved.h,
      saved.p1,
      saved.g1,
      saved.p2,
      saved.g2,
    );
    if ($("tab-scan")) $("tab-scan").style.display = "";
    appState.activeScenario = "scan";
    setTimeout(() => {
      appState.isOffline = false;
      loadRoute();
    }, 50);
  }
}

export function openTransposeModal() {
  if (!$("modal")) return;
  $("modal").classList.add("open");
  if (!isFinite(readNumberField("a2lat")) && $("a2lat")) {
    writePinFields(
      2,
      appState.userPosition[0] + 0.0012,
      appState.userPosition[1] + 0.0015,
    );
  }
  if (!appState.freePickEnabled) syncPin1();
  if (!appState.calibrationMap && $("calib-map")) {
    appState.calibrationMap = L.map("calib-map").setView(
      appState.userPosition,
      18,
    );
    L.tileLayer(
      "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
      { maxZoom: 19 },
    ).addTo(appState.calibrationMap);
    appState.calibrationMap.on("click", (event) => {
      const pinNumber = appState.freePickEnabled
        ? !readGpsPin(1)
          ? 1
          : appState.mapPinToggle++ % 2
            ? 1
            : 2
        : 2;
      writePinFields(pinNumber, event.latlng.lat, event.latlng.lng);
      drawCalibrationMarkers();
    });
  }
  setTimeout(() => {
    if (appState.calibrationMap) {
      appState.calibrationMap.invalidateSize();
      appState.calibrationMap.setView(appState.userPosition, 18);
      drawCalibrationMarkers();
    }
  }, 50);
  updateCalibrationHint();
}

export function setUserPositionWithSync(position) {
  setUserPosition(position);
  syncPin1();
}
