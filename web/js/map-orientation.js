/**
 * Pure map bearing math for the compass: normalization, shortest rotation and easing.
 */

/** Bearing in `[0, 360)` degrees. */
export function normalizeBearingDegrees(bearingDegrees) {
  if (!Number.isFinite(bearingDegrees)) return 0;
  const wrapped = bearingDegrees % 360;
  return wrapped < 0 ? wrapped + 360 : wrapped;
}

/** Signed rotation in `(-180, 180]` degrees that takes `fromDegrees` to `toDegrees`. */
export function shortestRotationDegrees(fromDegrees, toDegrees) {
  const delta = normalizeBearingDegrees(toDegrees) - normalizeBearingDegrees(fromDegrees);
  if (delta > 180) return delta - 360;
  if (delta <= -180) return delta + 360;
  return delta;
}

/** Cubic ease-out on `progress` in `[0, 1]`. */
export function easeOutCubic(progress) {
  const clamped = Math.min(1, Math.max(0, progress));
  return 1 - Math.pow(1 - clamped, 3);
}

/** Bearing part-way through an eased rotation from `startDegrees` towards `targetDegrees`. */
export function interpolateBearing(startDegrees, targetDegrees, progress) {
  const rotation = shortestRotationDegrees(startDegrees, targetDegrees);
  return normalizeBearingDegrees(startDegrees + rotation * easeOutCubic(progress));
}

/** Whether the map counts as North-up (within half a degree). */
export function isNorthUp(bearingDegrees) {
  return Math.abs(shortestRotationDegrees(bearingDegrees, 0)) < 0.5;
}

/** A second compass tap within this time (and distance) is a double tap. */
export const COMPASS_DOUBLE_TAP_MS = 320;
export const COMPASS_DOUBLE_TAP_RADIUS_PX = 30;

/**
 * Compass tap classification: `"double"` when `tap` (`{ x, y, timeMs }`) follows `previousTap`
 * closely enough, otherwise `"single"`.
 */
export function classifyCompassTap(previousTap, tap) {
  if (!previousTap || !tap) return "single";
  const elapsedMs = tap.timeMs - previousTap.timeMs;
  const distancePx = Math.hypot(tap.x - previousTap.x, tap.y - previousTap.y);
  return elapsedMs >= 0 && elapsedMs <= COMPASS_DOUBLE_TAP_MS && distancePx <= COMPASS_DOUBLE_TAP_RADIUS_PX
    ? "double"
    : "single";
}

/** Bearing (degrees off North) below which tiles are drawn as North-up. */
export const NORTH_UP_TILE_TOLERANCE_DEGREES = 0.05;

/**
 * Whether the container should carry `map-rotated`. The class resizes every tile, so it must not
 * flip mid-gesture: a pinch twists the fingers a little and leaflet-rotate moves the bearing back
 * and forth across 0°, which toggled the class every frame and blinked the tile pane. It is added
 * as soon as the map is off North (seams must be covered) and removed only once the gesture or
 * zoom has ended.
 */
export function shouldMarkMapRotated(isMarkedRotated, offNorthDegrees, isGestureActive) {
  if (offNorthDegrees > NORTH_UP_TILE_TOLERANCE_DEGREES) return true;
  return isMarkedRotated && isGestureActive;
}
