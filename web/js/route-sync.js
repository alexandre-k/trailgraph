/**
 * Reactive destination routing: once a destination POI is selected, the
 * `CALL trailgraph.route_from_gps($user_lat, $user_lon, ...)` route is recomputed
 * from the current `appState.userPosition` whenever that position or the route
 * filters change, with no need to press "GPS → POI" again.
 */

import { $, appState, setStatusLine } from "./state.js";
import { clearActiveCypherRouteLayer, executeMapCypher, renderGlowingCypherRoute } from "./graph-api.js";
import {
  buildRouteFilterParams,
  buildRouteFromGpsCypher,
  describeOriginSnap,
  resolveRouteTargetNode,
} from "./cypher-helpers.js";
import { LOCATION_MODES } from "./location-mode.js";
import { routeStandaloneFromPosition } from "./standalone-graph.js";
import { pathFilterToWire } from "./path-filter.js";

/** Coalesces bursts of position updates (GPS jitter, rapid taps) into one route query. */
export const ROUTE_REFRESH_DEBOUNCE_MS = 250;

let pendingRefreshTimer = null;
let latestRouteRequestId = 0;
/**
 * True when the destination was picked from a Cypher results row/point: route updates
 * then leave that results table and the Cypher input alone, and keep the map centered
 * on the picked point instead of fitting the route.
 */
let destinationFromCypherHit = false;

export function hasRouteDestination() {
  return Boolean(appState.selectedGoalId);
}

function cancelPendingRefresh() {
  if (pendingRefreshTimer !== null) {
    clearTimeout(pendingRefreshTimer);
    pendingRefreshTimer = null;
  }
}

function syncCypherInputToDestinationRoute() {
  const routeQuery = buildRouteFromGpsCypher(
    appState.activeMapNodes,
    appState.selectedGoalId,
  );
  const cypherInput = $("cypher-input");
  if (cypherInput) cypherInput.value = routeQuery;
  appState.cypherInputDirty = false;
  return routeQuery;
}

/** Origin label of GPS → POI routes: the live fix or the manually placed pin. */
function describeRouteOrigin() {
  return appState.locationMode === LOCATION_MODES.LIVE_GPS ? "Live GPS" : "Pinned position";
}

/**
 * Standalone map (app without a backend): route on the in-memory graph from the green dot to
 * the destination POI with the active Smart Search / step-free filters, drawn with the same layers as a
 * backend route (dashed green connector, cyan halo under a white core, B badge).
 */
function runStandaloneDestinationRoute({ fitRouteToView }) {
  const destination = appState.standaloneGraph.nodes.get(appState.selectedGoalId);
  const route = routeStandaloneFromPosition(appState.standaloneGraph, appState.userPosition, appState.selectedGoalId, {
    stepFreeOnly: appState.stepFreeOnly,
    pathFilter: appState.pathFilter,
  });
  if (route.error) {
    clearActiveCypherRouteLayer();
    setStatusLine("No route: " + route.error);
    return;
  }
  const startLabel = describeRouteOrigin();
  renderGlowingCypherRoute({ ...route, startLabel, fitRouteToView });
  const originNote = describeOriginSnap(route.originSnap, route.endLabel, "path");
  setStatusLine(
    "Route: " +
      startLabel +
      " → " +
      ((destination && destination.name) || route.endLabel) +
      " · " +
      Math.round(route.totalDist) +
      " m" +
      (originNote ? " · " + originNote : ""),
  );
}

async function runDestinationRoute({ fitRouteToView }) {
  pendingRefreshTimer = null;
  if (!hasRouteDestination()) return;
  if (appState.standaloneGraph) {
    latestRouteRequestId += 1;
    runStandaloneDestinationRoute({ fitRouteToView });
    return;
  }
  const requestId = ++latestRouteRequestId;
  const destinationNode = resolveRouteTargetNode(
    appState.activeMapNodes,
    appState.selectedGoalId,
  );
  const routeQuery = buildRouteFromGpsCypher(
    appState.activeMapNodes,
    appState.selectedGoalId,
  );
  const resultJson = await executeMapCypher(
    appState.activeScenario,
    routeQuery,
    buildRouteFilterParams(pathFilterToWire(appState.pathFilter), appState.stepFreeOnly),
    null,
    {
      isCurrent: () =>
        requestId === latestRouteRequestId && hasRouteDestination(),
      fitRouteToView: fitRouteToView && !destinationFromCypherHit,
      keepResultsPanel: destinationFromCypherHit,
    },
  );
  if (requestId !== latestRouteRequestId || !resultJson) return;
  if (!resultJson.row_count) {
    clearActiveCypherRouteLayer();
    setStatusLine(
      "No connected route to " +
        (destinationNode ? destinationNode.name : "the destination") +
        " from here",
    );
  }
}

/**
 * Recompute the destination route from the current position. Position updates
 * are debounced; explicit selections run immediately and fit the route in view.
 */
export function refreshDestinationRoute({ immediate = false } = {}) {
  if (!hasRouteDestination()) return;
  cancelPendingRefresh();
  if (immediate) {
    runDestinationRoute({ fitRouteToView: true });
    return;
  }
  pendingRefreshTimer = setTimeout(
    () => runDestinationRoute({ fitRouteToView: false }),
    ROUTE_REFRESH_DEBOUNCE_MS,
  );
}

/**
 * Select `nodeId` as the destination and route to it from the current position now.
 * With `fromCypherHit`, the Cypher results table it was picked from stays in place.
 */
export function setRouteDestination(nodeId, { fromCypherHit = false } = {}) {
  if (!nodeId) {
    clearRouteDestination();
    return;
  }
  appState.selectedGoalId = nodeId;
  destinationFromCypherHit = fromCypherHit;
  if (!fromCypherHit && !appState.standaloneGraph) syncCypherInputToDestinationRoute();
  refreshDestinationRoute({ immediate: true });
}

/** Forget the destination, cancel queued/in-flight route updates, and remove the route. */
export function clearRouteDestination() {
  cancelPendingRefresh();
  latestRouteRequestId += 1;
  appState.selectedGoalId = "";
  destinationFromCypherHit = false;
  clearActiveCypherRouteLayer();
}
