/**
 * Finger-friendly POI selection (pure helpers; the Leaflet wiring is in graph-api.js and main.js).
 *
 * POI dots stay small (6–8 px radius) so dense maps stay readable, but each dot gets an invisible
 * hit circle of `POI_HIT_TARGET_RADIUS_PX` (44×44 CSS px, the iOS/Android minimum touch target),
 * and any tap — on a hit circle or on the bare map — resolves to the POI whose dot is nearest the
 * finger within `POI_NEAREST_TAP_RADIUS_PX`. Overlapping hit circles therefore never pick the
 * wrong POI: the nearest dot wins, not the topmost circle.
 */

/** Invisible hit circle radius: 22 px → a 44×44 px touch target. */
export const POI_HIT_TARGET_RADIUS_PX = 22;

/** A map tap this close to a POI dot (screen px) selects that POI instead of moving the pin. */
export const POI_NEAREST_TAP_RADIUS_PX = 28;

/**
 * Leaflet `clickTolerance` on touch-first devices: a finger rolling up to 8 px during a tap is
 * still a tap (Leaflet's default of 3 px turned such taps into tiny map drags and dropped them).
 */
export const TOUCH_CLICK_TOLERANCE_PX = 8;
export const MOUSE_CLICK_TOLERANCE_PX = 3;

/**
 * The candidate nearest `tapPoint` within `maxRadiusPx`, or null.
 * `candidates`: `[{ nodeId, point: { x, y } }]` in the same screen/container pixel space.
 */
export function findNearestPoiTarget(tapPoint, candidates, maxRadiusPx = POI_NEAREST_TAP_RADIUS_PX) {
  if (!tapPoint || !Number.isFinite(tapPoint.x) || !Number.isFinite(tapPoint.y)) return null;
  let nearest = null;
  for (const candidate of candidates || []) {
    if (!candidate || !candidate.point) continue;
    const distancePx = Math.hypot(candidate.point.x - tapPoint.x, candidate.point.y - tapPoint.y);
    if (!Number.isFinite(distancePx) || distancePx > maxRadiusPx) continue;
    if (!nearest || distancePx < nearest.distancePx) nearest = { ...candidate, distancePx };
  }
  return nearest;
}

/** A touch counts as a tap when the finger travels at most this far (screen px)… */
export const TAP_SLOP_PX = 10;
/** …and lifts within this time. */
export const TAP_MAX_DURATION_MS = 600;
/** A POI selected by a tap suppresses the browser's own click on the same spot for this long… */
export const TAP_CLICK_DEDUPE_MS = 500;
/** …within this distance of the tap (a quick tap elsewhere is a new tap). */
export const TAP_CLICK_DEDUPE_RADIUS_PX = 24;

/** Whether a click at `clickPoint` / `clickTimeMs` is the trailing click of `lastTap` (`{ x, y, timeMs }`). */
export function isTrailingClickOfTap(lastTap, clickPoint, clickTimeMs) {
  if (!lastTap || !clickPoint) return false;
  const elapsedMs = clickTimeMs - lastTap.timeMs;
  if (!(elapsedMs >= 0 && elapsedMs < TAP_CLICK_DEDUPE_MS)) return false;
  return Math.hypot(clickPoint.x - lastTap.x, clickPoint.y - lastTap.y) <= TAP_CLICK_DEDUPE_RADIUS_PX;
}

/**
 * Whether one pointer's down → up was a tap: a single finger, little travel, short press.
 * `pointerDown` / `pointerUp`: `{ x, y, timeMs }`; `maxActivePointers`: most fingers down at once.
 */
export function isTapGesture(pointerDown, pointerUp, maxActivePointers = 1, slopPx = TAP_SLOP_PX, maxDurationMs = TAP_MAX_DURATION_MS) {
  if (!pointerDown || !pointerUp || maxActivePointers > 1) return false;
  const travelPx = Math.hypot(pointerUp.x - pointerDown.x, pointerUp.y - pointerDown.y);
  const durationMs = pointerUp.timeMs - pointerDown.timeMs;
  return travelPx <= slopPx && durationMs >= 0 && durationMs <= maxDurationMs;
}

/** `clickTolerance` for the map: generous for coarse (touch) pointers, Leaflet's default otherwise. */
export function chooseClickTolerancePx(hasCoarsePointer) {
  return hasCoarsePointer ? TOUCH_CLICK_TOLERANCE_PX : MOUSE_CLICK_TOLERANCE_PX;
}
