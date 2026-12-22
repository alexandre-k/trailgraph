/**
 * Calibration UI: crosshair pan/zoom, loupe sampling, pin management.
 */

import { $, appState } from "./state.js";
import { setUserPosition } from "./map-view.js";
import { completePinCount, FIRST_EXTRA_PIN } from "./extra-pins.js";
import {
  parseCoordinateText,
  centerCrosshairToImagePixels,
  containDrawRect,
  imagePixelsToStagePercent,
} from "./coord-math.js";

export { parseCoordinateText };

const LOUPE_MAG = 1.8;

export function viewportCenterToImagePixels(viewport, stage, img, state) {
  if (!viewport || !img) return null;
  const rect = viewport.getBoundingClientRect();
  return centerCrosshairToImagePixels(
    { width: rect.width, height: rect.height },
    state,
    { naturalWidth: img.naturalWidth, naturalHeight: img.naturalHeight },
  );
}

/** Image pixels → stage-local percentages for the given viewport element. */
export function imagePixelsToViewportPercent(viewport, img, pixels) {
  if (!viewport || !img) return null;
  const rect = viewport.getBoundingClientRect();
  return imagePixelsToStagePercent(
    { width: rect.width, height: rect.height },
    { naturalWidth: img.naturalWidth, naturalHeight: img.naturalHeight },
    pixels,
  );
}

/**
 * Position the loupe background so the natural-image pixel under the
 * crosshair is exactly centered in the loupe circle.
 */
function updateLoupeSample(viewport, loupeImg, transform, img) {
  if (!viewport || !loupeImg || !img || !img.naturalWidth) return;
  const rect = viewport.getBoundingClientRect();
  const viewW = rect.width;
  const viewH = rect.height;
  if (!(viewW > 0 && viewH > 0)) return;

  const naturalW = img.naturalWidth;
  const naturalH = img.naturalHeight;
  const drawRect = containDrawRect(
    { width: viewW, height: viewH },
    { naturalWidth: naturalW, naturalHeight: naturalH },
  );
  if (!drawRect) return;
  const { drawW } = drawRect;
  const { scale } = transform;
  if (!(scale > 0)) return;

  const pixels = centerCrosshairToImagePixels(
    { width: viewW, height: viewH },
    transform,
    { naturalWidth: naturalW, naturalHeight: naturalH },
  );
  if (!pixels) return;
  const [px, py] = pixels;

  // CSS px of background per natural image pixel:
  // on-screen, one natural px spans (drawW * scale / naturalW) CSS px;
  // loupe magnifies that by LOUPE_MAG.
  const k = (drawW / naturalW) * scale * LOUPE_MAG;
  const bgW = naturalW * k;
  const bgH = naturalH * k;

  const loupeSize = loupeImg.clientWidth || 80;
  const posX = loupeSize / 2 - px * k;
  const posY = loupeSize / 2 - py * k;

  loupeImg.style.backgroundSize = `${bgW.toFixed(2)}px ${bgH.toFixed(2)}px`;
  loupeImg.style.backgroundPosition = `${posX.toFixed(2)}px ${posY.toFixed(2)}px`;
}

export function initCrosshairViewer(opts) {
  const viewport = document.getElementById(opts.viewportId);
  const stage = document.getElementById(opts.stageId);
  const zoomReadout = document.getElementById(opts.zoomReadoutId);
  const loupe = opts.loupeId ? document.getElementById(opts.loupeId) : null;
  const loupeImg = opts.loupeImgId
    ? document.getElementById(opts.loupeImgId)
    : null;
  const photoImg = () => document.getElementById("calib-photo-img");

  if (!viewport || !stage) {
    return {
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
      "translate(" +
      state.x +
      "px, " +
      state.y +
      "px) scale(" +
      state.scale.toFixed(2) +
      ")";
    if (zoomReadout) zoomReadout.textContent = state.scale.toFixed(1) + "x";
    updateLoupeSample(viewport, loupeImg, state, photoImg());
  }

  viewport.addEventListener("pointerdown", (event) => {
    viewport.setPointerCapture(event.pointerId);
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (loupe) loupe.classList.remove("hidden");
    apply();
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
      if (loupeImg && url) {
        loupeImg.style.backgroundImage = "url('" + url + "')";
        apply();
      }
    },
    refreshLoupe() {
      apply();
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
  const count = completePinCount();
  const el = $("calibration-status");
  if (el) {
    // Two pins: similarity (map drawn from above). Three or more: the backend rectifies.
    el.textContent =
      count > 2 ? count + " Pins · Rectify" : count + " / 2 Pins Ready";
    el.className =
      has1 && has2
        ? "font-mono text-mono-sm text-gps-emerald"
        : "font-mono text-mono-sm text-ink-muted";
  }
}

function formatGps(latLng) {
  if (!latLng) return "";
  return latLng[0].toFixed(6) + ", " + latLng[1].toFixed(6);
}

function formatPixel(px) {
  if (!px) return "photo —";
  return "photo " + Math.round(px[0]) + "," + Math.round(px[1]);
}

export function updatePinSummaries() {
  const smart1 = $("pin1-smart");
  const smart2 = $("pin2-smart");
  if (smart1 && document.activeElement !== smart1) {
    smart1.value = formatGps(appState.pinGps[0]);
  }
  if (smart2 && document.activeElement !== smart2) {
    smart2.value = formatGps(appState.pinGps[1]);
  }
  const badge1 = $("pin1-pixel-badge");
  const badge2 = $("pin2-pixel-badge");
  if (badge1) badge1.textContent = formatPixel(appState.photoPinPixels[0]);
  if (badge2) badge2.textContent = formatPixel(appState.photoPinPixels[1]);

  const card1 = $("pin1-card");
  const card2 = $("pin2-card");
  if (card1) {
    card1.classList.toggle(
      "border-route-orange",
      appState.activePhotoPin === 1,
    );
    card1.classList.toggle(
      "border-route-orange/40",
      appState.activePhotoPin !== 1,
    );
  }
  if (card2) {
    card2.classList.toggle(
      "border-accent-cyan",
      appState.activePhotoPin === 2,
    );
    card2.classList.toggle(
      "border-accent-cyan/40",
      appState.activePhotoPin !== 2,
    );
  }
  updateCalibrationStatus();
}

/**
 * Accent classes of a pin: orange (1), cyan (2), amber (3+). Full class names, not "bg-" + colour:
 * the Tailwind build (`npm run build:css`) only emits classes it finds written out in
 * web/index.html and web/js.
 */
const PIN_ACCENT_CLASSES = {
  1: { dot: "bg-route-orange", border: "border-route-orange/70", text: "text-route-orange" },
  2: { dot: "bg-accent-cyan", border: "border-accent-cyan/70", text: "text-accent-cyan" },
  other: { dot: "bg-amber-300", border: "border-amber-300/70", text: "text-amber-300" },
};

function pinAccentClasses(pin) {
  return PIN_ACCENT_CLASSES[pin] || PIN_ACCENT_CLASSES.other;
}

export function setPhotoActivePin(pin) {
  appState.activePhotoPin = pin;
  const accentClasses = pinAccentClasses(pin);
  const dot = $("photo-step-dot");
  if (dot) dot.className = "w-2 h-2 rounded-full shrink-0 " + accentClasses.dot;
  const text = $("photo-step-text");
  if (text) text.textContent = "Active: Pin " + pin + " — pan photo under crosshair";
  const label = $("btn-set-photo-label");
  if (label) label.textContent = "Set Pin " + pin + " Here";
  const btn = $("btn-set-photo-pin");
  if (btn) {
    btn.className =
      "ios-glass-btn w-full min-h-11 px-3 py-2 " + accentClasses.border + " font-label text-label-lg";
  }
  const icon = btn && btn.querySelector(".material-symbols-outlined");
  if (icon) icon.className = "material-symbols-outlined text-[16px] " + accentClasses.text;
  const loupe = $("photo-loupe");
  if (loupe) {
    loupe.classList.toggle("border-route-orange", pin === 1);
    loupe.classList.toggle("border-accent-cyan", pin === 2);
    loupe.classList.toggle("border-amber-300", pin >= FIRST_EXTRA_PIN);
  }
  updatePinSummaries();
}

/** @deprecated sat pin picking removed — kept as no-op for callers */
export function setSatActivePin(_pin) {
  /* no-op */
}

export function setUserPositionWithSync(latLng, source) {
  setUserPosition(latLng, source);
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

/** Calibration mini-map removed from pin flow; keep stubs for safety. */
export function initCalibrationMap() {
  return null;
}

export function placeCalibrationMarker() {
  /* no-op */
}
