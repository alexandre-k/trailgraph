/**
 * The one route target on screen and its lifecycle, free of Leaflet and the DOM (`route-sync.js`
 * wires it to the map):
 *
 * - A target is a graph node (`{ kind: "node", nodeId, fromCypherHit }`: a saved POI, a Smart
 *   Search hit, a Cypher row) or a temporary destination (`{ kind: "temporary", destination }`):
 *   a pin dropped anywhere on the map by a long-press, `{ id: "temp-dest", temporary: true,
 *   name: "Dropped Pin", lat, lon }`. A temporary destination lives only here: it is never written
 *   to RelateDB, never exported, never listed among the map's POIs or Smart Search keywords.
 * - Selecting a target replaces the previous one (a new dropped pin replaces the old pin), and
 *   `stop` (the Stop Route button, a map change) removes it. `onTargetChange(previous, next)`
 *   reports every change so the pin marker and the route card follow.
 * - Position updates are debounced into one route request; a request answers only while it is
 *   the latest for the current target (`isCurrent`), so a reply arriving after Stop Route or after
 *   another selection is dropped.
 */

export const TEMPORARY_DESTINATION_ID = "temp-dest";
export const TEMPORARY_DESTINATION_NAME = "Dropped Pin";
/** Fired (on `window`) when another map is about to replace the one on screen. */
export const MAP_CHANGING_EVENT = "trailgraph:map-changing";
/**
 * Fired (on `window`) when the drawn route appears, changes or goes; `detail` is
 * `{ visible, startLabel, endLabel, totalDist }` (labels and distance only while visible).
 */
export const ROUTE_DISPLAY_CHANGED_EVENT = "trailgraph:route-display-changed";

export const ROUTE_TARGET_KINDS = Object.freeze({ NODE: "node", TEMPORARY: "temporary" });

/**
 * A long-press this close to a drawn path line (its 4 px stroke and a little) hits the path and
 * drops no pin. Deliberately far smaller than the 22 px tap radius that selects a path: on a dense
 * town map nearly every spot is within 22 px of some path at overview zoom, and a pin dropped just
 * beside a path still snaps onto it.
 */
export const DROPPED_PIN_PATH_HIT_RADIUS_PX = 6;

/** Why a long-press did not drop a pin. */
export const DROPPED_PIN_REJECTIONS = Object.freeze({
  BEYOND_HORIZON: "beyond_horizon",
  INVALID_POSITION: "invalid_position",
});

function isValidLatitudeLongitude(latitude, longitude) {
  return (
    Number.isFinite(latitude) &&
    Number.isFinite(longitude) &&
    Math.abs(latitude) <= 90 &&
    Math.abs(longitude) <= 180
  );
}

function toLatitudeLongitudePair(latLng) {
  if (Array.isArray(latLng)) return [Number(latLng[0]), Number(latLng[1])];
  if (latLng && typeof latLng === "object") return [Number(latLng.lat), Number(latLng.lng ?? latLng.lon)];
  return [Number.NaN, Number.NaN];
}

/** The temporary destination at `latLng` (`[lat, lon]` or `{ lat, lng }`), or null when invalid. */
export function createTemporaryDestination(latLng) {
  const [latitude, longitude] = toLatitudeLongitudePair(latLng);
  if (!isValidLatitudeLongitude(latitude, longitude)) return null;
  return Object.freeze({
    id: TEMPORARY_DESTINATION_ID,
    temporary: true,
    name: TEMPORARY_DESTINATION_NAME,
    lat: latitude,
    lon: longitude,
  });
}

/**
 * GPS position of a long-press. In the Sat view it is the tapped position. In the Map view the
 * tap is a pixel of the original photo (`originalImagePixel`, `original-map-crs.js`), turned into
 * GPS by the projection's exact inverse (`pixelToModelledGps`): a pixel beyond an oblique
 * panorama's horizon (sky, the far side of a ridge) has no ground position and is rejected, rather
 * than placed by the approximate affine fallback the view uses for drawing.
 * Returns `{ latLng: [lat, lon] }` or `{ rejection }` (one of `DROPPED_PIN_REJECTIONS`).
 */
export function resolveDroppedPinLatLng({ tappedLatLng, originalImagePixel = null, projection = null }) {
  if (originalImagePixel && projection) {
    const exactInverse =
      typeof projection.pixelToModelledGps === "function" ? projection.pixelToModelledGps : projection.pixelToGps;
    const gps = exactInverse.call(projection, originalImagePixel.x, originalImagePixel.y);
    if (!gps || !isValidLatitudeLongitude(gps[0], gps[1])) {
      return { rejection: DROPPED_PIN_REJECTIONS.BEYOND_HORIZON };
    }
    return { latLng: [gps[0], gps[1]] };
  }
  const [latitude, longitude] = toLatitudeLongitudePair(tappedLatLng);
  if (!isValidLatitudeLongitude(latitude, longitude)) return { rejection: DROPPED_PIN_REJECTIONS.INVALID_POSITION };
  return { latLng: [latitude, longitude] };
}

/**
 * Route target state and debounced route refreshes.
 * - `runRoute(target, { requestId, fitRouteToView })` computes and draws the route; it should
 *   check `isCurrent(requestId)` after any await.
 * - `onTargetChange(previousTarget, nextTarget)` runs whenever the target changes (or goes).
 */
export function createRouteSession({
  runRoute,
  debounceMs,
  onTargetChange = () => {},
  setTimer = setTimeout,
  clearTimer = clearTimeout,
}) {
  let target = null;
  let pendingTimer = null;
  let latestRequestId = 0;

  function cancelPendingRefresh() {
    if (pendingTimer !== null) {
      clearTimer(pendingTimer);
      pendingTimer = null;
    }
  }

  function runNow(fitRouteToView) {
    pendingTimer = null;
    if (!target) return undefined;
    latestRequestId += 1;
    return runRoute(target, { requestId: latestRequestId, fitRouteToView });
  }

  /** Swap the target: queued refreshes are cancelled and in-flight replies become stale. */
  function replaceTarget(nextTarget) {
    const previousTarget = target;
    cancelPendingRefresh();
    latestRequestId += 1;
    target = nextTarget;
    if (previousTarget || nextTarget) onTargetChange(previousTarget, nextTarget);
    return previousTarget;
  }

  return {
    get target() {
      return target;
    },
    /** The active dropped pin, or null. */
    get temporaryDestination() {
      return target && target.kind === ROUTE_TARGET_KINDS.TEMPORARY ? target.destination : null;
    },
    /** Graph node id of the target, or "" (none, or a dropped pin). */
    get nodeId() {
      return target && target.kind === ROUTE_TARGET_KINDS.NODE ? target.nodeId : "";
    },
    hasTarget() {
      return target !== null;
    },
    hasPendingRefresh() {
      return pendingTimer !== null;
    },
    /** Whether a reply to `requestId` still belongs on screen. */
    isCurrent(requestId) {
      return target !== null && requestId === latestRequestId;
    },
    /** Route to graph node `nodeId` now (replacing any dropped pin); a falsy id stops routing. */
    selectNode(nodeId, { fromCypherHit = false } = {}) {
      if (!nodeId) {
        replaceTarget(null);
        return undefined;
      }
      replaceTarget({ kind: ROUTE_TARGET_KINDS.NODE, nodeId, fromCypherHit: Boolean(fromCypherHit) });
      return runNow(true);
    },
    /**
     * Drop a temporary destination at `latLng` (replacing any earlier pin or POI target) and route
     * to it now. Returns the destination, or null for an invalid position (nothing changes).
     */
    dropTemporaryDestination(latLng) {
      const destination = createTemporaryDestination(latLng);
      if (!destination) return null;
      replaceTarget({ kind: ROUTE_TARGET_KINDS.TEMPORARY, destination });
      runNow(true);
      return destination;
    },
    /** Recompute the route: now (fitted in view) or debounced (a position update). */
    refresh({ immediate = false } = {}) {
      if (!target) return undefined;
      cancelPendingRefresh();
      if (immediate) return runNow(true);
      pendingTimer = setTimer(() => runNow(false), debounceMs);
      return undefined;
    },
    /** Stop routing: forget the target (a dropped pin disappears with it). Returns the old target. */
    stop() {
      return replaceTarget(null);
    },
  };
}

/**
 * A long-press may be followed by the browser's click when the finger lifts, possibly well after
 * the pin was dropped: a click this close to the drop, this soon, belongs to the long-press.
 */
export const LONG_PRESS_CLICK_DEDUPE_MS = 2000;
export const LONG_PRESS_CLICK_DEDUPE_RADIUS_PX = 24;

/** Whether a map click at `clickPoint` (container px) is the lift of the long-press `lastDrop` (`{ x, y, timeMs }`). */
export function isClickAfterLongPress(lastDrop, clickPoint, clickTimeMs) {
  if (!lastDrop || !clickPoint) return false;
  const elapsedMs = clickTimeMs - lastDrop.timeMs;
  if (!(elapsedMs >= 0 && elapsedMs < LONG_PRESS_CLICK_DEDUPE_MS)) return false;
  return Math.hypot(clickPoint.x - lastDrop.x, clickPoint.y - lastDrop.y) <= LONG_PRESS_CLICK_DEDUPE_RADIUS_PX;
}

/** Stop `session` whenever `eventTarget` fires `MAP_CHANGING_EVENT`; returns the unbind function. */
export function stopRouteOnMapChange(session, eventTarget) {
  const handleMapChanging = () => session.stop();
  eventTarget.addEventListener(MAP_CHANGING_EVENT, handleMapChanging);
  return () => eventTarget.removeEventListener(MAP_CHANGING_EVENT, handleMapChanging);
}
