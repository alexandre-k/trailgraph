/**
 * Calibration UI: crosshair pan/zoom viewers, GPS paste, pin management.
 */

import { $, appState } from "./state.js";
import { setUserPosition } from "./map-view.js";
import {
  parseCoordinateText,
  centerCrosshairToImagePixels,
} from "./coord-math.js";

export { parseCoordinateText };

export function viewportCenterToImagePixels(viewport, stage, img, state) {
  if (!viewport || !img) return null;
  const rect = viewport.getBoundingClientRect();
  return centerCrosshairToImagePixels(
    { width: rect.width, height: rect.height },
    state,
    { naturalWidth: img.naturalWidth, naturalHeight: img.naturalHeight },
  );
}

export function initCrosshairViewer(opts) {
  const viewport = document.getElementById(opts.viewportId);
  const stage = document.getElementById(opts.stageId);
  const zoomReadout = document.getElementById(opts.zoomReadoutId);
  const loupe = opts.loupeId ? document.getElementById(opts.loupeId) : null;
  const loupeImg = opts.loupeImgId
    ? document.getElementById(opts.loupeImgId)
    : null;

  if (!viewport || !stage) {
    return {
      getCenterPercent: () => ({ left: 50, top: 50 }),
      getState: () => ({ x: 0, y: 0, scale: 1 }),
      centerOnPercent: () => {},
      setImage: () => {},
      reset: () => {},
    };
  }

  const state = { x: 0, y: 0, scale: opts.initialScale || 1 };
  const pointers = new Map();
  let lastDist = null;
  let lastMid = null;

  function apply() {
    state.scale = Math.min(4, Math.max(1, state.scale));
    stage.style.transform =
      "translate(" + state.x + "px, " + state.y + "px) scale(" + state.scale.toFixed(2) + ")";
    if (zoomReadout) zoomReadout.textContent = state.scale.toFixed(1) + "x";
    if (loupeImg) {
      const rect = viewport.getBoundingClientRect();
      const cx = 50 - (state.x / Math.max(1, rect.width * state.scale)) * 100;
      const cy = 50 - (state.y / Math.max(1, rect.height * state.scale)) * 100;
      loupeImg.style.backgroundPosition = cx.toFixed(1) + "% " + cy.toFixed(1) + "%";
    }
  }

  viewport.addEventListener("pointerdown", (event) => {
    viewport.setPointerCapture(event.pointerId);
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (loupe) loupe.classList.remove("hidden");
  });

  viewport.addEventListener("pointermove", (event) => {
    if (!pointers.has(event.pointerId)) return;
    const prev = pointers.get(event.pointerId);
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (pointers.size === 1) {
      state.x += event.clientX - prev.x;
      state.y += event.clientY - prev.y;
      apply();
    } else if (pointers.size === 2) {
      const pts = Array.from(pointers.values());
      const dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
      const mid = {
        x: (pts[0].x + pts[1].x) / 2,
        y: (pts[0].y + pts[1].y) / 2,
      };
      if (lastDist !== null) {
        state.scale *= dist / lastDist;
        state.x += mid.x - lastMid.x;
        state.y += mid.y - lastMid.y;
        apply();
      }
      lastDist = dist;
      lastMid = mid;
    }
  });

  function endPointer(event) {
    pointers.delete(event.pointerId);
    if (pointers.size < 2) {
      lastDist = null;
      lastMid = null;
    }
    if (pointers.size === 0 && loupe) loupe.classList.add("hidden");
  }
  viewport.addEventListener("pointerup", endPointer);
  viewport.addEventListener("pointercancel", endPointer);

  if (opts.zoomInId) {
    const btn = document.getElementById(opts.zoomInId);
    if (btn)
      btn.addEventListener("click", () => {
        state.scale += 0.3;
        apply();
      });
  }
  if (opts.zoomOutId) {
    const btn = document.getElementById(opts.zoomOutId);
    if (btn)
      btn.addEventListener("click", () => {
        state.scale -= 0.3;
        apply();
      });
  }

  apply();

  return {
    getCenterPercent() {
      const rect = viewport.getBoundingClientRect();
      return {
        left: Math.min(
          95,
          Math.max(5, 50 - (state.x / Math.max(1, rect.width * state.scale)) * 100),
        ),
        top: Math.min(
          95,
          Math.max(5, 50 - (state.y / Math.max(1, rect.height * state.scale)) * 100),
        ),
      };
    },
    getState() {
      return { x: state.x, y: state.y, scale: state.scale };
    },
    centerOnPercent(leftPct, topPct) {
      const rect = viewport.getBoundingClientRect();
      state.x = ((50 - leftPct) / 100) * rect.width * state.scale;
      state.y = ((50 - topPct) / 100) * rect.height * state.scale;
      apply();
    },
    setImage(url) {
      if (loupeImg && url) loupeImg.style.backgroundImage = "url('" + url + "')";
    },
    reset() {
      state.x = 0;
      state.y = 0;
      state.scale = opts.initialScale || 1;
      apply();
    },
  };
}

export function updateCalibrationStatus() {
  const has1 = !!(appState.photoPinPixels[0] && appState.pinGps[0]);
  const has2 = !!(appState.photoPinPixels[1] && appState.pinGps[1]);
  const count = (has1 ? 1 : 0) + (has2 ? 1 : 0);
  const el = $("calibration-status");
  if (el) {
    el.textContent = count + " / 2 Pins Ready";
    el.className =
      count === 2
        ? "font-mono text-mono-sm text-gps-emerald"
        : "font-mono text-mono-sm text-ink-muted";
  }
}

export function updatePinSummaries() {
  const s1 = $("summary-pin1");
  const s2 = $("summary-pin2");
  if (s1) {
    s1.textContent = appState.pinGps[0]
      ? appState.pinGps[0][0].toFixed(6) + ", " + appState.pinGps[0][1].toFixed(6)
      : "—";
  }
  if (s2) {
    s2.textContent = appState.pinGps[1]
      ? appState.pinGps[1][0].toFixed(6) + ", " + appState.pinGps[1][1].toFixed(6)
      : "—";
  }
  const smart = $("pin1-smart");
  if (smart && appState.pinGps[0] && document.activeElement !== smart) {
    smart.value =
      appState.pinGps[0][0].toFixed(6) + ", " + appState.pinGps[0][1].toFixed(6);
  }
  updateCalibrationStatus();
}

export function setPhotoActivePin(pin) {
  appState.activePhotoPin = pin;
  const isPin1 = pin === 1;
  const dot = $("photo-step-dot");
  if (dot)
    dot.className =
      "w-2 h-2 rounded-full shrink-0 " +
      (isPin1 ? "bg-route-orange" : "bg-accent-cyan");
  const text = $("photo-step-text");
  if (text)
    text.textContent = isPin1
      ? "Step 1 of 2: Pan photo to Pin 1 (You)"
      : "Step 2 of 2: Pan photo to Pin 2 (Target)";
  const label = $("btn-set-photo-label");
  if (label) label.textContent = isPin1 ? "Set Pin 1 Here" : "Set Pin 2 Here";
}

export function setSatActivePin(pin) {
  appState.activeSatPin = pin;
  const isPin1 = pin === 1;
  const dot = $("sat-step-dot");
  if (dot)
    dot.className =
      "w-2 h-2 rounded-full shrink-0 " +
      (isPin1 ? "bg-route-orange" : "bg-accent-cyan");
  const text = $("sat-step-text");
  if (text)
    text.textContent = isPin1
      ? "Step 1 of 2: Pan map to Pin 1 (You)"
      : "Step 2 of 2: Pan map to Pin 2 (Target)";
  const label = $("btn-set-sat-label");
  if (label) label.textContent = isPin1 ? "Set Pin 1 Here" : "Set Pin 2 Here";
}

export function setUserPositionWithSync(latLng) {
  setUserPosition(latLng);
  if (!appState.pinGps[0]) {
    appState.pinGps[0] = [latLng[0], latLng[1]];
    updatePinSummaries();
  }
}

export function openTransposeView() {
  const view = $("transpose-view");
  if (view) {
    view.classList.add("open");
    view.style.display = "flex";
  }
  setTimeout(() => {
    if (appState.calibrationMap) {
      appState.calibrationMap.invalidateSize();
      appState.calibrationMap.setView(appState.userPosition, 17);
    }
  }, 80);
}

export function closeTransposeView() {
  const view = $("transpose-view");
  if (view) {
    view.classList.remove("open");
    view.style.display = "none";
  }
}

export function restoreCalibrationState() {
  if (appState.userPosition) {
    appState.pinGps[0] = appState.userPosition.slice();
    updatePinSummaries();
  }
}

export function initCalibrationMap() {
  if (appState.calibrationMap) return appState.calibrationMap;
  const el = $("calib-map");
  if (!el) return null;
  const calibMap = L.map(el, {
    zoomControl: false,
    attributionControl: false,
  }).setView(appState.userPosition, 17);
  L.tileLayer(
    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    { maxZoom: 19 },
  ).addTo(calibMap);
  appState.calibrationMap = calibMap;
  appState.calibrationMarkers = L.layerGroup().addTo(calibMap);
  calibMap.on("zoomend", () => {
    const readout = $("sat-zoom-readout");
    if (readout) readout.textContent = String(calibMap.getZoom());
  });
  return calibMap;
}

export function placeCalibrationMarker(pinIndex, latLng) {
  if (!appState.calibrationMarkers) return;
  const color = pinIndex === 0 ? "#F97316" : "#06B6D4";
  const existing = appState.calibrationMarkers
    .getLayers()
    .find((layer) => layer.options && layer.options.pinIndex === pinIndex);
  if (existing) appState.calibrationMarkers.removeLayer(existing);
  const marker = L.circleMarker(latLng, {
    radius: 7,
    color: "#F8FAFC",
    fillColor: color,
    fillOpacity: 1,
    weight: 2,
    pinIndex: pinIndex,
  });
  appState.calibrationMarkers.addLayer(marker);
}
