/**
 * Floating map compass: the needle follows the map bearing in real time (two-finger
 * rotate, or Shift + wheel on desktop, via leaflet-rotate) and a tap eases the map back
 * to North-up.
 */

import { $ } from "./state.js";
import { getMapBearing, setMapBearing, supportsMapRotation } from "./map-view.js";
import { interpolateBearing, isNorthUp, normalizeBearingDegrees } from "./map-orientation.js";

const RESET_DURATION_MS = 380;

let resetAnimationFrame = null;

function renderCompass(map) {
  const bearing = normalizeBearingDegrees(getMapBearing(map));
  const needle = $("compass-needle");
  if (needle) needle.style.transform = "rotate(" + bearing.toFixed(1) + "deg)";
  const button = $("btn-compass");
  if (button) {
    const northUp = isNorthUp(bearing);
    button.classList.toggle("is-north-up", northUp);
    button.setAttribute(
      "aria-label",
      "Compass: map bearing " +
        Math.round(bearing) +
        "°" +
        (northUp ? " (North-up)" : ". Tap to reset North-up"),
    );
  }
}

function animateToNorth(map) {
  cancelAnimationFrame(resetAnimationFrame);
  const startBearing = getMapBearing(map);
  if (isNorthUp(startBearing)) {
    setMapBearing(map, 0);
    return;
  }
  const startedAt = performance.now();
  const step = (frameTime) => {
    const progress = Math.min(1, (frameTime - startedAt) / RESET_DURATION_MS);
    setMapBearing(map, progress >= 1 ? 0 : interpolateBearing(startBearing, 0, progress));
    if (progress < 1) resetAnimationFrame = requestAnimationFrame(step);
  };
  resetAnimationFrame = requestAnimationFrame(step);
}

export function initMapCompass(map) {
  const button = $("btn-compass");
  if (button) {
    button.onclick = () => animateToNorth(map);
    if (!supportsMapRotation(map)) button.title = "Map is North-up";
  }
  map.on("rotate", () => renderCompass(map));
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
