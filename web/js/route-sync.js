/**
 * Reactive destination routing and the route card. Once a destination is selected, the route to
 * it is recomputed from the current `appState.userPosition` whenever that position or the route
 * filters change, with no need to press "GPS → POI" again. The target and its lifecycle live in a
 * route session (`route-target.js`); this module draws and announces it:
 *
 * - A graph POI target routes with `CALL trailgraph.route_from_gps($user_lat, $user_lon, ...)`
 *   (backend) or `routeStandaloneFromPosition` (standalone map).
 * - A temporary destination (a pin dropped by a long-press, never stored) routes with
 *   `GET /api/route?to_lat=…&to_lon=…` (backend) or `routeStandaloneToPoint` (standalone map),
 *   and is drawn as its own dashed target pin with a dashed connector from the path.
 * - The route card shows whenever a route is on screen, with Stop Route (and, for a dropped pin
 *   on a backend map, Save POI). Stop Route, another destination or a map change
 *   (`MAP_CHANGING_EVENT`) end the route; a dropped pin disappears with it.
 */

import { $, appState, setStatusLine } from "./state.js";
import { clearActiveCypherRouteLayer, executeMapCypher, getJson, renderGlowingCypherRoute } from "./graph-api.js";
import {
  buildRouteFilterParams,
  buildRouteFromGpsCypher,
  describeOriginSnap,
  extractDestinationSnap,
  extractOriginSnap,
  resolveRouteTargetNode,
} from "./cypher-helpers.js";
import { LOCATION_MODES } from "./location-mode.js";
import { routeStandaloneFromPosition, routeStandaloneToPoint } from "./standalone-graph.js";
import { pathFilterToWire } from "./path-filter.js";
import { chainPolylines } from "./edge-tap.js";
import { hideTemporaryDestinationPin, showTemporaryDestinationPin } from "./map-view.js";
import {
  createRouteSession,
  ROUTE_DISPLAY_CHANGED_EVENT,
  ROUTE_TARGET_KINDS,
  stopRouteOnMapChange,
  TEMPORARY_DESTINATION_NAME,
} from "./route-target.js";

/** Coalesces bursts of position updates (GPS jitter, rapid taps) into one route query. */
export const ROUTE_REFRESH_DEBOUNCE_MS = 250;
/** Fired (on `window`) by Save POI with `{ latLng }`: the POI card opens with its draft there. */
export const SAVE_TEMPORARY_DESTINATION_EVENT = "trailgraph:save-temporary-destination";

/** Summary of the route on screen for the route card: `{ title, details }`, or null. */
let routeCardSummary = null;

const routeSession = createRouteSession({
  runRoute: runDestinationRoute,
  debounceMs: ROUTE_REFRESH_DEBOUNCE_MS,
  onTargetChange: handleTargetChange,
});

function handleTargetChange(previousTarget, nextTarget) {
  appState.selectedGoalId = routeSession.nodeId;
  appState.temporaryDestination = routeSession.temporaryDestination;
  routeCardSummary = null;
  if (nextTarget && nextTarget.kind === ROUTE_TARGET_KINDS.TEMPORARY) {
    showTemporaryDestinationPin(nextTarget.destination);
  } else if (previousTarget && previousTarget.kind === ROUTE_TARGET_KINDS.TEMPORARY) {
    hideTemporaryDestinationPin();
  }
  if (!nextTarget) clearActiveCypherRouteLayer();
  renderRouteCard();
}

/** Whether a destination (graph POI or dropped pin) is selected and its route kept up to date. */
export function hasRouteDestination() {
  return routeSession.hasTarget();
}

function syncCypherInputToDestinationRoute() {
  const routeQuery = buildRouteFromGpsCypher(appState.activeMapNodes, appState.selectedGoalId);
  const cypherInput = $("cypher-input");
  if (cypherInput) cypherInput.value = routeQuery;
  appState.cypherInputDirty = false;
  return routeQuery;
}

/** Origin label of GPS → POI routes: the live fix or the manually placed pin. */
function describeRouteOrigin() {
  return appState.locationMode === LOCATION_MODES.LIVE_GPS ? "Live GPS" : "Pinned position";
}

function formatRouteMeters(meters) {
  return meters >= 1000 ? (meters / 1000).toFixed(1) + " km" : Math.round(meters) + " m";
}

/** " · pin 8 m off the path" when the dropped pin is not on a path. */
function describeDestinationSnap(destinationSnap) {
  if (!destinationSnap || !(destinationSnap.snapDistM >= 1)) return "";
  return " · pin " + formatRouteMeters(destinationSnap.snapDistM) + " off the path";
}

function showRouteSummary({ startLabel, endLabel, totalMeters, originNote = "", destinationNote = "" }) {
  routeCardSummary = {
    title: "Route → " + endLabel,
    details: formatRouteMeters(totalMeters) + " from " + startLabel + (originNote ? " · " + originNote : "") + destinationNote,
  };
  setStatusLine(
    "Route: " + startLabel + " → " + endLabel + " · " + Math.round(totalMeters) + " m" + (originNote ? " · " + originNote : "") + destinationNote,
  );
  renderRouteCard();
}

function reportNoRoute(message) {
  clearActiveCypherRouteLayer();
  routeCardSummary = null;
  setStatusLine(message);
  renderRouteCard();
}

/**
 * Standalone map (app without a backend): route on the in-memory graph from the green dot to the
 * destination POI with the active Smart Search filter (step-free included), drawn with the same
 * layers as a backend route (dashed green connector, cyan halo under a white core, B badge).
 */
function runStandaloneNodeRoute(target, { fitRouteToView }) {
  const destination = appState.standaloneGraph.nodes.get(target.nodeId);
  const route = routeStandaloneFromPosition(appState.standaloneGraph, appState.userPosition, target.nodeId, {
    pathFilter: appState.pathFilter,
  });
  if (route.error) {
    reportNoRoute("No route: " + route.error);
    return;
  }
  const startLabel = describeRouteOrigin();
  renderGlowingCypherRoute({ ...route, startLabel, fitRouteToView });
  showRouteSummary({
    startLabel,
    endLabel: (destination && destination.name) || route.endLabel,
    totalMeters: route.totalDist,
    originNote: describeOriginSnap(route.originSnap, route.endLabel, "path"),
  });
}

async function runBackendNodeRoute(target, { requestId, fitRouteToView }) {
  const destinationNode = resolveRouteTargetNode(appState.activeMapNodes, target.nodeId);
  const routeQuery = buildRouteFromGpsCypher(appState.activeMapNodes, target.nodeId);
  const resultJson = await executeMapCypher(
    appState.activeScenario,
    routeQuery,
    buildRouteFilterParams(pathFilterToWire(appState.pathFilter)),
    null,
    {
      isCurrent: () => routeSession.isCurrent(requestId),
      fitRouteToView: fitRouteToView && !target.fromCypherHit,
      keepResultsPanel: target.fromCypherHit,
    },
  );
  if (!routeSession.isCurrent(requestId) || !resultJson) return;
  if (!resultJson.row_count) {
    reportNoRoute("No connected route to " + (destinationNode ? destinationNode.name : "the destination") + " from here");
    return;
  }
  const routeRow = (resultJson.rows || [])[0] || {};
  const totalMeters = Number(routeRow.total_dist);
  routeCardSummary = {
    title: "Route → " + ((destinationNode && destinationNode.name) || routeRow.to_poi || "destination"),
    details: Number.isFinite(totalMeters) ? formatRouteMeters(totalMeters) + " from " + describeRouteOrigin() : describeRouteOrigin(),
  };
  renderRouteCard();
}

/** Route to a dropped pin on the in-memory graph (standalone map). */
function runStandaloneTemporaryRoute(destination, { fitRouteToView }) {
  const route = routeStandaloneToPoint(appState.standaloneGraph, appState.userPosition, [destination.lat, destination.lon], {
    pathFilter: appState.pathFilter,
  });
  if (route.error) {
    reportNoRoute("No route to the dropped pin: " + route.error);
    return;
  }
  const startLabel = describeRouteOrigin();
  renderGlowingCypherRoute({ ...route, startLabel, endsAtTemporaryDestination: true, fitRouteToView });
  showRouteSummary({
    startLabel,
    endLabel: TEMPORARY_DESTINATION_NAME,
    totalMeters: route.totalDist,
    originNote: describeOriginSnap(route.originSnap, TEMPORARY_DESTINATION_NAME, "path"),
    destinationNote: describeDestinationSnap(route.destinationSnap),
  });
}

/** Route to a dropped pin with `GET /api/route?to_lat=…&to_lon=…` (nothing is stored). */
async function runBackendTemporaryRoute(destination, { requestId, fitRouteToView }) {
  const params = new URLSearchParams();
  params.set("scenario", appState.activeScenario || "park");
  params.set("lat", String(appState.userPosition[0]));
  params.set("lon", String(appState.userPosition[1]));
  params.set("to_lat", String(destination.lat));
  params.set("to_lon", String(destination.lon));
  const pathFilterWire = pathFilterToWire(appState.pathFilter);
  if (pathFilterWire) params.set("path_filter", JSON.stringify(pathFilterWire));
  const response = await getJson("/api/route?" + params.toString());
  if (!routeSession.isCurrent(requestId)) return;
  if (!response || !response.ok) {
    reportNoRoute(
      "No route to the dropped pin: " + ((response && response.json && response.json.error) || "server unreachable"),
    );
    return;
  }
  const routeEdges = response.json.edges || [];
  if (!routeEdges.length) {
    reportNoRoute("No connected route to the dropped pin from here");
    return;
  }
  const startLabel = describeRouteOrigin();
  const originSnap = extractOriginSnap(response.json.origin_snap);
  const destinationSnap = extractDestinationSnap(response.json.destination_snap);
  const totalMeters = Number(response.json.total_m) || 0;
  renderGlowingCypherRoute({
    coordinates: chainPolylines(routeEdges.map((routeEdge) => routeEdge.polyline)),
    totalDist: totalMeters,
    startLabel,
    endLabel: TEMPORARY_DESTINATION_NAME,
    originSnap,
    destinationSnap,
    endsAtTemporaryDestination: true,
    fitRouteToView,
  });
  showRouteSummary({
    startLabel,
    endLabel: TEMPORARY_DESTINATION_NAME,
    totalMeters,
    originNote: describeOriginSnap(originSnap, TEMPORARY_DESTINATION_NAME, "path"),
    destinationNote: describeDestinationSnap(destinationSnap),
  });
}

async function runDestinationRoute(target, { requestId, fitRouteToView }) {
  if (target.kind === ROUTE_TARGET_KINDS.TEMPORARY) {
    if (appState.standaloneGraph) runStandaloneTemporaryRoute(target.destination, { fitRouteToView });
    else await runBackendTemporaryRoute(target.destination, { requestId, fitRouteToView });
    return;
  }
  if (appState.standaloneGraph) runStandaloneNodeRoute(target, { fitRouteToView });
  else await runBackendNodeRoute(target, { requestId, fitRouteToView });
}

/**
 * Recompute the destination route from the current position. Position updates
 * are debounced; explicit selections run immediately and fit the route in view.
 */
export function refreshDestinationRoute({ immediate = false } = {}) {
  routeSession.refresh({ immediate });
}

/**
 * Select `nodeId` as the destination and route to it from the current position now; a dropped
 * pin goes. With `fromCypherHit`, the Cypher results table it was picked from stays in place.
 */
export function setRouteDestination(nodeId, { fromCypherHit = false } = {}) {
  if (!nodeId) {
    clearRouteDestination();
    return;
  }
  // The node id is set before the route runs so the Cypher text names it.
  appState.selectedGoalId = nodeId;
  if (!fromCypherHit && !appState.standaloneGraph) syncCypherInputToDestinationRoute();
  routeSession.selectNode(nodeId, { fromCypherHit });
}

/**
 * Drop a temporary destination at `latLng` (replacing any earlier pin or destination) and route
 * to it now. Returns the destination, or null for an invalid position.
 */
export function setTemporaryDestination(latLng) {
  return routeSession.dropTemporaryDestination(latLng);
}

/** Forget the destination (a dropped pin disappears), cancel queued/in-flight route updates, and remove the route. */
export function clearRouteDestination() {
  routeSession.stop();
  clearActiveCypherRouteLayer();
}

/**
 * A new Smart Search replaces the previous one: a route to one of the previous search's results
 * (picked by the search or from its results table) goes with it; a destination the user chose
 * on the map stays.
 */
export function clearSearchResultDestination() {
  const target = routeSession.target;
  if (target && target.fromCypherHit) clearRouteDestination();
}

/** Stop Route: end whatever route is on screen, reactive or not, and say so. */
export function stopRoute() {
  const hadRoute = routeSession.hasTarget() || Boolean(appState.activeCypherRouteLayer);
  clearRouteDestination();
  if (hadRoute) setStatusLine("Route stopped");
}

function renderRouteCard() {
  const card = $("route-card");
  if (!card) return;
  const temporaryDestination = routeSession.temporaryDestination;
  const isVisible = routeSession.hasTarget() || Boolean(appState.activeCypherRouteLayer);
  card.classList.toggle("hidden", !isVisible);
  card.classList.toggle("flex", isVisible);
  if (!isVisible) return;
  const title = $("route-card-title");
  const details = $("route-card-details");
  const fallbackTitle = temporaryDestination ? "Route → " + TEMPORARY_DESTINATION_NAME : "Route";
  if (title) title.textContent = routeCardSummary ? routeCardSummary.title : fallbackTitle;
  if (details) {
    details.textContent = routeCardSummary
      ? routeCardSummary.details
      : temporaryDestination
        ? temporaryDestination.lat.toFixed(5) + ", " + temporaryDestination.lon.toFixed(5)
        : "";
  }
  const saveButton = $("btn-route-save-poi");
  if (saveButton) {
    // Saving writes a :POI to RelateDB, so it needs a backend map.
    const canSave = Boolean(temporaryDestination) && !appState.standaloneGraph;
    saveButton.classList.toggle("hidden", !canSave);
    saveButton.classList.toggle("flex", canSave);
  }
}

/** Save POI: the dropped pin becomes the draft of the Create POI card (named and confirmed there). */
function saveTemporaryDestinationAsPoi() {
  const destination = routeSession.temporaryDestination;
  if (!destination) return;
  clearRouteDestination();
  window.dispatchEvent(
    new CustomEvent(SAVE_TEMPORARY_DESTINATION_EVENT, { detail: { latLng: [destination.lat, destination.lon] } }),
  );
}

export function initRouteSync() {
  stopRouteOnMapChange(routeSession, window);
  window.addEventListener(ROUTE_DISPLAY_CHANGED_EVENT, (displayEvent) => {
    // A route without a reactive destination (path pill, Cypher result) is summarised from the
    // drawing itself; a reactive one keeps the summary its refresh wrote.
    if (!routeSession.hasTarget()) {
      const detail = displayEvent.detail || {};
      routeCardSummary = detail.visible
        ? {
            title: "Route → " + (detail.endLabel || "destination"),
            details:
              (Number.isFinite(detail.totalDist) ? formatRouteMeters(detail.totalDist) + " from " : "from ") +
              (detail.startLabel || "start"),
          }
        : null;
    }
    renderRouteCard();
  });
  const stopButton = $("btn-route-stop");
  if (stopButton) stopButton.onclick = () => stopRoute();
  const saveButton = $("btn-route-save-poi");
  if (saveButton) saveButton.onclick = () => saveTemporaryDestinationAsPoi();
  renderRouteCard();
}
