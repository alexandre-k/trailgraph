/**
 * User-position mode state machine: live GPS tracking vs. manual tap-to-place pinning.
 *
 *   live_gps ──(location pill)──▶ manual_unlocked ◀──(lock toggle)──▶ manual_locked
 *      ▲                                 │                                  │
 *      └───────────(resume Live GPS)─────┴──────────────────────────────────┘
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

/** Next mode when the top-row location pill is tapped. */
export function nextModeForLocationPill(mode) {
  if (mode === LOCATION_MODES.MANUAL_UNLOCKED) return LOCATION_MODES.MANUAL_LOCKED;
  if (mode === LOCATION_MODES.MANUAL_LOCKED) return LOCATION_MODES.MANUAL_UNLOCKED;
  return LOCATION_MODES.MANUAL_UNLOCKED;
}

/** Next mode when a lock toggle is tapped; a no-op while tracking live GPS. */
export function nextModeForLockToggle(mode) {
  if (mode === LOCATION_MODES.MANUAL_UNLOCKED) return LOCATION_MODES.MANUAL_LOCKED;
  if (mode === LOCATION_MODES.MANUAL_LOCKED) return LOCATION_MODES.MANUAL_UNLOCKED;
  return mode;
}

/** Whether a plain map tap should move the user position marker. */
export function shouldMapTapMoveUser(mode) {
  return mode === LOCATION_MODES.MANUAL_UNLOCKED;
}

/** Whether a geolocation fix may overwrite the user position marker. */
export function shouldAcceptGpsFix(mode) {
  return mode === LOCATION_MODES.LIVE_GPS;
}
