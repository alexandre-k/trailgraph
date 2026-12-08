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
