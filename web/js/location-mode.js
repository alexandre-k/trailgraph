/**
 * User-position mode state machine: live GPS tracking vs. manual tap-to-place pinning.
 *
 *   live_gps ──(pin toggle)──▶ manual_unlocked ◀──(pin toggle)──▶ manual_locked
 *      ▲                               │                                 │
 *      └──────────(resume Live GPS)────┴─────────────────────────────────┘
 *
 * The pin toggle is the single bottom (thumb-reach) button next to Recenter.
 */

export const LOCATION_MODES = Object.freeze({
  LIVE_GPS: "live_gps",
  MANUAL_UNLOCKED: "manual_unlocked",
  MANUAL_LOCKED: "manual_locked",
});

const KNOWN_LOCATION_MODES = new Set(Object.values(LOCATION_MODES));

export function isKnownLocationMode(mode) {
  return KNOWN_LOCATION_MODES.has(mode);
}

export function isManualLocationMode(mode) {
  return (
    mode === LOCATION_MODES.MANUAL_UNLOCKED ||
    mode === LOCATION_MODES.MANUAL_LOCKED
  );
}

/**
 * Next mode when the bottom pin toggle is tapped: live GPS switches to manual placement,
 * then the toggle locks and unlocks the pin.
 */
export function nextModeForPinToggle(mode) {
  if (mode === LOCATION_MODES.MANUAL_UNLOCKED) return LOCATION_MODES.MANUAL_LOCKED;
  if (mode === LOCATION_MODES.MANUAL_LOCKED) return LOCATION_MODES.MANUAL_UNLOCKED;
  return LOCATION_MODES.MANUAL_UNLOCKED;
}

/** Whether a plain map tap should move the user position marker. */
export function shouldMapTapMoveUser(mode) {
  return mode === LOCATION_MODES.MANUAL_UNLOCKED;
}

/** Whether a geolocation fix may overwrite the user position marker. */
export function shouldAcceptGpsFix(mode) {
  return mode === LOCATION_MODES.LIVE_GPS;
}
