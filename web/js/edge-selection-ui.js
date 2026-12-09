/**
 * Selected trail edge in the bottom `.ios-glass` status pill: name (or grade + path type), path
 * type, grade, length and step-free status, with `Route` (from the user's position along the edge)
 * and `Clear`. Selection itself (hit test, highlight) lives in graph-api.js and is announced by
 * `trailgraph:edge-selected`.
 */

import { $, appState, setStatusLine } from "./state.js";
import { clearEdgeSelection, getJson, renderGlowingCypherRoute } from "./graph-api.js";
import { describeSelectedEdge, chainPolylines, edgeLengthMeters, planRouteAlongEdge } from "./edge-tap.js";
import { extractOriginSnap } from "./cypher-helpers.js";
import { pathFilterToWire } from "./path-filter.js";
import { clearRouteDestination } from "./route-sync.js";
import { routeStandaloneFromPosition } from "./standalone-graph.js";
import { LOCATION_MODES } from "./location-mode.js";

let currentSelection = null;
let routeRequestId = 0;

function renderEdgePill() {
  const pill = $("edge-info-pill");
  if (!pill) return;
  if (!currentSelection) {
    pill.classList.add("hidden");
    pill.classList.remove("flex");
    return;
  }
  const facts = describeSelectedEdge(currentSelection.edge);
  const title = $("edge-info-title");
  const details = $("edge-info-details");
  if (title) title.textContent = facts.title;
  if (details) details.textContent = facts.summary;
  const routeButton = $("btn-edge-route");
  if (routeButton) routeButton.disabled = !(currentSelection.edge.from && currentSelection.edge.to);
  pill.classList.remove("hidden");
  pill.classList.add("flex");
}

function routeOriginLabel() {
  return appState.locationMode === LOCATION_MODES.LIVE_GPS ? "Live GPS" : "Pinned position";
}

/** Route from the user's position to the nearer end of the selected edge, then along it. */
async function routeAlongSelectedEdge() {
  if (!currentSelection) return;
  const { edge, latLngs } = currentSelection;
  const facts = describeSelectedEdge(edge);
  const userLatLng = appState.userPosition;
  const plan = planRouteAlongEdge(edge, latLngs, userLatLng);
  const edgeMeters = edgeLengthMeters(edge);
  const requestId = ++routeRequestId;
  // A POI destination route would replace this one on the next GPS fix.
  clearRouteDestination();

  let approachCoordinates = [[userLatLng[0], userLatLng[1]]];
  let approachMeters = 0;
  let originSnap = null;
  if (appState.standaloneGraph) {
    const route = routeStandaloneFromPosition(appState.standaloneGraph, userLatLng, plan.entryNodeId, {
      stepFreeOnly: appState.stepFreeOnly,
      pathFilter: appState.pathFilter,
    });
    if (route.error) {
      setStatusLine("No route to " + facts.title + ": " + route.error);
      return;
    }
    approachCoordinates = route.coordinates;
    approachMeters = route.totalDist;
    originSnap = route.originSnap;
  } else {
    setStatusLine("Routing along " + facts.title + "…");
    const params = new URLSearchParams();
    params.set("scenario", appState.activeScenario || "park");
    params.set("lat", String(userLatLng[0]));
    params.set("lon", String(userLatLng[1]));
    params.set("to", plan.entryNodeId);
    const pathFilterWire = pathFilterToWire(appState.pathFilter);
    if (pathFilterWire) params.set("path_filter", JSON.stringify(pathFilterWire));
    if (appState.stepFreeOnly) params.set("step_free", "true");
    const response = await getJson("/api/route?" + params.toString());
    if (requestId !== routeRequestId) return;
    if (!response || !response.ok) {
      setStatusLine(
        "No route to " + facts.title + ": " + ((response && response.json && response.json.error) || "server unreachable"),
      );
      return;
    }
    const routeEdges = response.json.edges || [];
    if (routeEdges.length) {
      approachCoordinates = chainPolylines(routeEdges.map((routeEdge) => routeEdge.polyline));
      approachMeters = Number(response.json.total_m) || 0;
      originSnap = extractOriginSnap(response.json.origin_snap);
    } else if (response.json.goal_id !== plan.entryNodeId && response.json.start_id !== plan.entryNodeId) {
      setStatusLine("No connected route to " + facts.title + " from here");
      return;
    }
  }
  const coordinates = chainPolylines([approachCoordinates, plan.alongEdge]);
  const totalMeters = approachMeters + edgeMeters;
  const startLabel = routeOriginLabel();
  renderGlowingCypherRoute({
    coordinates,
    totalDist: totalMeters,
    startLabel,
    endLabel: facts.title + " (end)",
    originSnap,
    fitRouteToView: true,
  });
  setStatusLine(
    "Route: " + startLabel + " → along " + facts.title + " · " + Math.round(totalMeters) + " m (" + Math.round(edgeMeters) + " m on it)",
  );
}

export function initEdgeSelectionUi() {
  window.addEventListener("trailgraph:edge-selected", (selectionEvent) => {
    const detail = selectionEvent.detail || {};
    currentSelection = detail.edge ? { edge: detail.edge, latLngs: detail.latLngs } : null;
    renderEdgePill();
  });
  const clearButton = $("btn-edge-clear");
  if (clearButton) clearButton.onclick = () => clearEdgeSelection();
  const routeButton = $("btn-edge-route");
  if (routeButton) routeButton.onclick = () => routeAlongSelectedEdge();
}
