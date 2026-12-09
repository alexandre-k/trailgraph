/**
 * Floating map compass: the needle follows the map bearing in real time (two-finger rotate, or
 * Shift + wheel on desktop, via leaflet-rotate).
 *
 * - Single tap: eases the map back to North-up (0°); rotation stays free.
 * - Double tap while unlocked: snaps to 0° and locks North ("North Locked"): leaflet-rotate's
 *   two-finger rotation and Shift + wheel rotation are disabled (pinch-zoom still works), the
 *   compass shows a lock badge and an emerald / cyan ring.
 * - Double tap while locked: unlocks; gesture rotation works again.
 *
 * North is geographic North in both views. On the satellite map it is bearing 0°; on the Map
 * view (the original photo, which opens North-up) it is the photo's own North at the view
 * centre (`getNorthOffsetDegrees`), so the needle, the reset and the lock all follow it. The
 * Map view's "map direction" button (`#btn-map-direction`) turns the photo upright (0°) instead,
 * unlocking North if it was locked.
 */

import { $, appState, showToast } from "./state.js";
import { getMapBearing, getNorthOffsetDegrees, getNorthUpBearing, isOriginalMapMode, setMapBearing, supportsMapRotation } from "./map-view.js";
import { classifyCompassTap, interpolateBearing, isNorthUp, normalizeBearingDegrees } from "./map-orientation.js";

const RESET_DURATION_MS = 380;

let resetAnimationFrame = null;
let previousTap = null;

/** Screen direction of North, clockwise from "up": what the needle shows. */
function northOnScreenDegrees(map) {
  return normalizeBearingDegrees(getMapBearing(map) + getNorthOffsetDegrees(map));
}

function renderMapDirectionButton(map) {
  const button = $("btn-map-direction");
  if (!button) return;
  const upright = isOriginalMapMode() && isNorthUp(getMapBearing(map));
  button.classList.toggle("is-map-upright", upright);
  button.setAttribute("aria-pressed", upright ? "true" : "false");
}

function renderCompass(map) {
  renderMapDirectionButton(map);
  const bearing = northOnScreenDegrees(map);
  const needle = $("compass-needle");
  if (needle) needle.style.transform = "rotate(" + bearing.toFixed(1) + "deg)";
  const button = $("btn-compass");
  if (!button) return;
  const northUp = isNorthUp(bearing);
  const locked = Boolean(appState.northLocked);
  button.classList.toggle("is-north-up", northUp);
  button.classList.toggle("is-north-locked", locked);
  button.setAttribute("aria-pressed", locked ? "true" : "false");
  button.title = locked ? "North Locked · double-tap to unlock" : "Tap: North-up · double-tap: lock North";
  button.setAttribute(
    "aria-label",
    locked
      ? "Compass: North Locked. Double-tap to unlock rotation"
      : "Compass: map bearing " +
          Math.round(bearing) +
          "°" +
          (northUp ? " (North-up)" : ". Tap to reset North-up") +
          ". Double-tap to lock North",
  );
}

/** Ease the map to `targetBearing` (shortest way round), about the view centre. */
function animateToBearing(map, targetBearing) {
  cancelAnimationFrame(resetAnimationFrame);
  const startBearing = getMapBearing(map);
  if (isNorthUp(startBearing - targetBearing)) {
    setMapBearing(map, targetBearing);
    return;
  }
  const startedAt = performance.now();
  const step = (frameTime) => {
    const progress = Math.min(1, (frameTime - startedAt) / RESET_DURATION_MS);
    setMapBearing(map, progress >= 1 ? targetBearing : interpolateBearing(startBearing, targetBearing, progress));
    if (progress < 1) resetAnimationFrame = requestAnimationFrame(step);
  };
  resetAnimationFrame = requestAnimationFrame(step);
}

function animateToNorth(map) {
  animateToBearing(map, getNorthUpBearing(map));
}

/** Map view: turn the original photo upright, as it was drawn. */
function turnToMapDirection(map) {
  if (!isOriginalMapMode() || !supportsMapRotation(map)) return;
  if (appState.northLocked) {
    setNorthLocked(map, false);
    showToast("North unlocked · map direction");
  }
  animateToBearing(map, 0);
}

/** Turn a North-locked map back to North (the Map view's North moves as the view pans). */
function holdNorthLock(map) {
  const northUpBearing = getNorthUpBearing(map);
  if (appState.northLocked && !isNorthUp(getMapBearing(map) - northUpBearing)) {
    setMapBearing(map, northUpBearing);
    return true;
  }
  return false;
}

/** Enable or disable leaflet-rotate's gesture rotation (two fingers, Shift + wheel). */
function setGestureRotationEnabled(map, enabled) {
  if (!supportsMapRotation(map)) return;
  for (const handlerName of ["touchRotate", "shiftKeyRotate"]) {
    const handler = map[handlerName];
    if (!handler) continue;
    if (enabled) handler.enable();
    else handler.disable();
  }
  // Shift + wheel disables wheel zoom while rotating; never leave it off.
  if (map.scrollWheelZoom && !map.scrollWheelZoom.enabled()) map.scrollWheelZoom.enable();
}

/** Lock (snap to 0°, gesture rotation off) or unlock North. */
export function setNorthLocked(map, locked) {
  appState.northLocked = Boolean(locked);
  if (locked) {
    cancelAnimationFrame(resetAnimationFrame);
    setMapBearing(map, getNorthUpBearing(map));
  }
  setGestureRotationEnabled(map, !locked);
  renderCompass(map);
}

function handleCompassTap(map, tapEvent) {
  const tap = { x: tapEvent.clientX || 0, y: tapEvent.clientY || 0, timeMs: tapEvent.timeStamp || performance.now() };
  const kind = classifyCompassTap(previousTap, tap);
  // A double tap consumes both taps; a third tap starts afresh.
  previousTap = kind === "double" ? null : tap;
  if (kind === "single") {
    animateToNorth(map);
    return;
  }
  if (!supportsMapRotation(map)) return;
  const lock = !appState.northLocked;
  setNorthLocked(map, lock);
  showToast(lock ? "North Locked · rotation off" : "North unlocked · rotate with two fingers");
  if (typeof navigator.vibrate === "function") navigator.vibrate(lock ? [10, 40, 10] : 10);
}

export function initMapCompass(map) {
  const button = $("btn-compass");
  if (button) {
    button.onclick = (clickEvent) => handleCompassTap(map, clickEvent);
    // Double taps must not zoom the page or select text.
    button.addEventListener("dblclick", (doubleClickEvent) => doubleClickEvent.preventDefault());
    if (!supportsMapRotation(map)) button.title = "Map is North-up";
  }
  const mapDirectionButton = $("btn-map-direction");
  if (mapDirectionButton) mapDirectionButton.onclick = () => turnToMapDirection(map);
  map.on("rotate", () => {
    // Nothing may turn a locked map (a stray plugin call, an animation frame in flight).
    if (holdNorthLock(map)) return;
    renderCompass(map);
  });
  // A view switch (Sat ↔ Map) sets its own bearing; an older reset must not finish over it.
  map.on("viewreset", () => cancelAnimationFrame(resetAnimationFrame));
  // On the Map view North depends on the view centre: the needle (and a lock) follow pans.
  map.on("moveend zoomend viewreset", () => {
    if (holdNorthLock(map)) return;
    renderCompass(map);
  });
  // A user rotation gesture takes over from a running reset animation.
  map.getContainer().addEventListener(
    "touchstart",
    (touchEvent) => {
      if (touchEvent.touches && touchEvent.touches.length > 1) {
        cancelAnimationFrame(resetAnimationFrame);
      }
    },
    { passive: true },
  );
  renderCompass(map);
}
