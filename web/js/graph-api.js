/**
 * Backend fetch helpers and route drawing.
 */

import {
  $,
  appState,
  EDGE_TYPE_COLORS,
  PATH_KIND_COLORS,
  setStatusLine,
  showToast,
} from "./state.js";
import {
  map,
  puck,
  CYPHER_HITS_PANE,
  POI_PANE,
  ROUTE_PANE,
  SELECTED_PATH_PANE,
  fitLatLngsIntoView,
  isLatLngShownInView,
  isOriginalMapMode,
  MAP_VIEW_CHANGED_EVENT,
  polylineLatLngsForView,
  polylineRunsForView,
  vectorPaneOptions,
} from "./map-view.js";
import { isOsmMergedEdge, isOsmMergedNode } from "./original-map-clip.js";
import { resolveBackendRequestUrl, TRANSPORT_FAILURE_KINDS } from "./endpoint-config.js";
import { getBackendBaseUrl, isBrowserStorageMode, usesEmbeddedBackend } from "./endpoints.js";
import { waitForEmbeddedBackend } from "./embedded-backend.js";
import { isNativeApp, sendHttpRequest } from "./http-client.js";
import { buildStandaloneRouteJson } from "./standalone-graph.js";
import { SCAN_JOB_LIMITS, SCAN_JOB_REQUEST_HEADERS, waitForScanJob } from "./scan-job.js";
import {
  findNearestPoiTarget,
  isTapGesture,
  isTrailingClickOfTap,
  POI_HIT_TARGET_RADIUS_PX,
  POI_NEAREST_TAP_RADIUS_PX,
} from "./poi-tap.js";
import { EDGE_TAP_RADIUS_PX, findNearestEdgeTarget, isSelectableEdge } from "./edge-tap.js";
import { CYPHER_ROW_TARGET_KINDS, resolveCypherRowTarget } from "./cypher-row-targets.js";
import { PATH_FOCUS_ROLES, pathFilterToWire, pathFocusRole } from "./path-filter.js";
import { ROUTE_DISPLAY_CHANGED_EVENT } from "./route-target.js";
import {
  describeOriginSnap,
  extractCypherRouteFromResult,
  anchorConnectorToUserPosition,
  extractOriginSnap,
  findPoiNodeForPoint,
  injectPoiSnapThreshold,
  isRouteFromUserPosition,
  injectUserGpsParams,
  isCreatePoiCypher,
  isRefreshPoisCypher,
} from "./cypher-helpers.js";

/**
 * Client wait for requests that call the VLM (POI refresh, Refresh paths): the server's own
 * VLM budget (`DEFAULT_VLM_TIMEOUT_SECONDS` = 240 s in `src/plan.rs`) plus headroom for
 * CV extraction and RelateDB persistence. Map scans do not use it: they run as a background
 * job on the server (`postMapScan`), since a phone needs minutes for a ski board.
 */
export const VLM_REQUEST_TIMEOUT_MS = (240 + 90) * 1000;

let lastBackendFailure = null;

/**
 * Why the last backend request got no reply (`{ kind, message, url }`), or `null` after a reply.
 * The JSON helpers below resolve `null` in that case so callers keep their offline handling;
 * this keeps the exact reason (not configured, cleartext blocked, timeout, refused, TLS).
 */
export function getLastBackendFailure() {
  return lastBackendFailure;
}

function reportBackendReachability(failure) {
  lastBackendFailure = failure;
}

/**
 * Send one backend request (`path` relative to the configured backend URL). Resolves
 * `{ ok, status, json }` for any HTTP reply, `{ ok: false, status: 0, timedOut: true, json }`
 * when `timeoutMs` elapsed (the server may still be working), and `null` when there is no
 * backend to talk to or it cannot be reached (`getLastBackendFailure()` says why).
 */
async function requestBackendJson(path, { method = "GET", jsonBody, binaryBody, contentType, timeoutMs = 30000, headers } = {}) {
  const target = resolveBackendRequestUrl(path, {
    backendBaseUrl: getBackendBaseUrl(),
    isNativeApp: isNativeApp(),
  });
  if (target.error) {
    reportBackendReachability({ kind: target.kind, message: target.error, url: path });
    return null;
  }
  if (usesEmbeddedBackend() && !(await waitForEmbeddedBackend())) {
    reportBackendReachability({
      kind: TRANSPORT_FAILURE_KINDS.UNREACHABLE,
      message: "the TrailGraph server inside the app did not start (adb logcat -s TrailGraphServer)",
      url: target.url,
    });
    return null;
  }
  try {
    const reply = await sendHttpRequest({ url: target.url, method, jsonBody, binaryBody, contentType, timeoutMs, headers });
    reportBackendReachability(null);
    return { ok: reply.ok, status: reply.status, json: reply.json || {}, text: reply.text || "" };
  } catch (transportError) {
    if (transportError.kind === TRANSPORT_FAILURE_KINDS.TIMEOUT && method !== "GET") {
      lastBackendFailure = null;
      return {
        ok: false,
        status: 0,
        timedOut: true,
        json: {
          error:
            "no response from " +
            target.url +
            " after " +
            Math.round(timeoutMs / 1000) +
            " s — the server may still be finishing; check History shortly",
        },
      };
    }
    reportBackendReachability({
      kind: transportError.kind,
      message: transportError.message,
      url: target.url,
    });
    return null;
  }
}

/** POST JSON to the backend; see `requestBackendJson` for the result shape. */
export async function postJson(path, body, timeoutMs = 30000) {
  return requestBackendJson(path, { method: "POST", jsonBody: body, timeoutMs });
}

/** POST a file's bytes (a Blob) to the backend; resolves like `postJson`. */
export async function postBinary(path, blob, timeoutMs = 30000, contentType = "application/octet-stream") {
  return requestBackendJson(path, { method: "POST", binaryBody: blob, contentType, timeoutMs });
}

/** PUT JSON to the backend; resolves like `postJson`. */
export async function putJson(path, body, timeoutMs = 30000) {
  return requestBackendJson(path, { method: "PUT", jsonBody: body, timeoutMs });
}

export async function getJson(path, timeoutMs = 60000) {
  return requestBackendJson(path, { timeoutMs });
}

/**
 * Scan a map (`POST /api/maps`) as a background job on the server and wait for it, however long
 * it takes (`scan-job.js`); resolves like `postJson`. `onProgress(elapsedMs)` reports the
 * server's time spent so far.
 */
export async function postMapScan(scanPayload, { onProgress } = {}) {
  const startResponse = await requestBackendJson("/api/maps", {
    method: "POST",
    jsonBody: scanPayload,
    timeoutMs: SCAN_JOB_LIMITS.startTimeoutMs,
    headers: SCAN_JOB_REQUEST_HEADERS,
  });
  return waitForScanJob(startResponse, {
    fetchStatus: (statusUrl, timeoutMs) => requestBackendJson(statusUrl, { timeoutMs }),
    onProgress,
  });
}

export async function deleteJson(path, timeoutMs = 30000) {
  return requestBackendJson(path, { method: "DELETE", timeoutMs });
}

/**
 * Delete one saved map on the server. Resolves `true` when the map is gone
 * (deleted now, or already unknown to the server), `false` when unreachable.
 */
export async function deleteMapOnServer(mapId) {
  if (!mapId) return true;
  const result = await deleteJson("/api/maps/" + encodeURIComponent(mapId));
  if (!result) return false;
  return result.ok || result.status === 404;
}

/** Delete every saved map on the server. Resolves `true` on success. */
export async function deleteAllMapsOnServer() {
  const result = await deleteJson("/api/maps");
  return Boolean(result && result.ok);
}

export async function refreshCredits() {
  // The browser-storage site has no credit counter: VLM scans are billed to the visitor's key.
  if (isBrowserStorageMode()) return null;
  return getJson("/api/billing/credits");
}

export async function fetchMapsList() {
  const result = await getJson("/api/maps");
  if (result && result.ok && Array.isArray(result.json)) return result.json;
  if (result && result.ok && result.json && Array.isArray(result.json.maps)) {
    return result.json.maps;
  }
  return null;
}

export async function fetchMapDetail(mapId) {
  if (!mapId) return null;
  const result = await getJson("/api/maps/" + encodeURIComponent(mapId));
  if (result && result.ok && result.json) {
    return result.json;
  }
  return null;
}

/**
 * Select the rendered POI whose dot is nearest `containerPoint` (map container px) within
 * `maxRadiusPx`. Returns true when a POI was selected. Used by the POI hit circles and as the
 * map-tap fallback, so dense or slightly off-centre taps pick the dot nearest the finger.
 */
export function selectPoiNearContainerPoint(containerPoint, maxRadiusPx = POI_NEAREST_TAP_RADIUS_PX) {
  const nearest = findPoiNearContainerPoint(containerPoint, maxRadiusPx);
  if (!nearest) return false;
  selectPoiDestination(nearest.nodeId);
  return true;
}

function findPoiNearContainerPoint(containerPoint, maxRadiusPx) {
  if (!containerPoint || !appState.poiTapTargets.length) return null;
  const candidates = appState.poiTapTargets.map((target) => ({
    nodeId: target.nodeId,
    point: map.latLngToContainerPoint(target.latLng),
  }));
  return findNearestPoiTarget(containerPoint, candidates, maxRadiusPx);
}

/** Whether a rendered POI dot is within `maxRadiusPx` of `containerPoint` (nothing is selected). */
export function isPoiNearContainerPoint(containerPoint, maxRadiusPx = POI_NEAREST_TAP_RADIUS_PX) {
  return Boolean(findPoiNearContainerPoint(containerPoint, maxRadiusPx));
}

let lastPoiTap = null;

/**
 * True when a click at `containerPoint` is the browser's trailing click of a pointer tap that
 * already selected a POI (same spot, just after), so it is not handled twice.
 */
export function wasPoiJustTapped(containerPoint, nowMs = performance.now()) {
  return isTrailingClickOfTap(lastPoiTap, containerPoint, nowMs);
}

/**
 * Select POIs on touch taps detected from pointer events, not only from `click`: browsers drop
 * the click when the finger rolls more than a few px, while a tap here allows `TAP_SLOP_PX`.
 * A tap within `POI_NEAREST_TAP_RADIUS_PX` of a dot selects it and suppresses the trailing click,
 * so it neither starts a second route request nor moves an unlocked user pin.
 */
export function wirePoiTapGestures(targetMap = map) {
  const container = targetMap.getContainer();
  const activePointers = new Map();
  let maxActivePointers = 0;
  container.addEventListener(
    "pointerdown",
    (pointerEvent) => {
      if (pointerEvent.pointerType === "mouse") return;
      if (!activePointers.size) maxActivePointers = 0;
      activePointers.set(pointerEvent.pointerId, {
        x: pointerEvent.clientX,
        y: pointerEvent.clientY,
        timeMs: pointerEvent.timeStamp,
      });
      maxActivePointers = Math.max(maxActivePointers, activePointers.size);
    },
    { capture: true, passive: true },
  );
  const finishPointer = (pointerEvent, isCancelled) => {
    const pointerDown = activePointers.get(pointerEvent.pointerId);
    activePointers.delete(pointerEvent.pointerId);
    if (isCancelled || !pointerDown || appState.poiPlacementActive) return;
    const pointerUp = { x: pointerEvent.clientX, y: pointerEvent.clientY, timeMs: pointerEvent.timeStamp };
    if (!isTapGesture(pointerDown, pointerUp, maxActivePointers)) return;
    // Taps on controls, popups or markers floating over the map are theirs, not the map's.
    const tappedElement = pointerEvent.target;
    if (tappedElement && tappedElement.closest && tappedElement.closest(".leaflet-marker-icon, .leaflet-popup, .leaflet-control")) {
      return;
    }
    const tapPoint = targetMap.mouseEventToContainerPoint(pointerEvent);
    if (selectPoiNearContainerPoint(tapPoint) || selectEdgeNearContainerPoint(tapPoint)) {
      lastPoiTap = { x: tapPoint.x, y: tapPoint.y, timeMs: performance.now() };
    }
  };
  container.addEventListener("pointerup", (pointerEvent) => finishPointer(pointerEvent, false), { capture: true, passive: true });
  container.addEventListener("pointercancel", (pointerEvent) => finishPointer(pointerEvent, true), { capture: true, passive: true });
}

/** Stable key of a network edge: its RelateDB / standalone id, else its end nodes and shape. */
function edgeKeyOf(edge, edgeIndex) {
  if (edge.id) return String(edge.id);
  return [edge.type, edge.from, edge.to, edgeIndex].join("|");
}

const SELECTED_EDGE_GLOW_STYLE = {
  color: "#22D3EE",
  weight: 16,
  opacity: 0.38,
  lineCap: "round",
  lineJoin: "round",
  interactive: false,
  className: "trail-edge-selected-glow",
};
const SELECTED_EDGE_CORE_STYLE = {
  color: "#FBBF24",
  weight: 7,
  opacity: 1,
  lineCap: "round",
  lineJoin: "round",
  interactive: false,
  className: "trail-edge-selected-core",
};

function drawSelectedEdgeHighlight(latLngs) {
  if (appState.selectedEdgeLayer) map.removeLayer(appState.selectedEdgeLayer);
  appState.selectedEdgeLayer = null;
  const drawnLatLngs = polylineLatLngsForView(latLngs);
  if (!drawnLatLngs) return;
  appState.selectedEdgeLayer = L.layerGroup([
    L.polyline(drawnLatLngs, { ...SELECTED_EDGE_GLOW_STYLE, ...vectorPaneOptions(SELECTED_PATH_PANE) }),
    L.polyline(drawnLatLngs, { ...SELECTED_EDGE_CORE_STYLE, ...vectorPaneOptions(SELECTED_PATH_PANE) }),
  ]).addTo(map);
}

/** Remove the trail edge highlight and announce it (`trailgraph:edge-selected` with `edge: null`). */
export function clearEdgeSelection({ announce = true } = {}) {
  const hadSelection = Boolean(appState.selectedEdgeKey);
  appState.selectedEdgeKey = "";
  if (appState.selectedEdgeLayer) {
    map.removeLayer(appState.selectedEdgeLayer);
    appState.selectedEdgeLayer = null;
  }
  if (announce && hadSelection) {
    window.dispatchEvent(new CustomEvent("trailgraph:edge-selected", { detail: { edge: null } }));
  }
}

/**
 * Highlight the drawn edge `edgeKey` (cyan glow under an amber core; other paths unchanged) and
 * announce it with `trailgraph:edge-selected` (`{ edge, latLngs }`) for the status pill.
 */
export function selectEdge(edgeKey) {
  const target = appState.edgeTapTargets.find((entry) => entry.edgeKey === edgeKey);
  if (!target) return false;
  appState.selectedEdgeKey = edgeKey;
  drawSelectedEdgeHighlight(target.latLngs);
  map.closePopup();
  if (typeof navigator.vibrate === "function") navigator.vibrate(8);
  window.dispatchEvent(
    new CustomEvent("trailgraph:edge-selected", { detail: { edge: target.edge, latLngs: target.latLngs } }),
  );
  return true;
}

/** One serial per standalone scan graph, so each scan is its own map for the Smart Search. */
const STANDALONE_SCAN_SERIALS = new WeakMap();
let nextStandaloneScanSerial = 1;
function standaloneScanSerial(standaloneGraph) {
  if (!standaloneGraph || typeof standaloneGraph !== "object") return "sample";
  if (!STANDALONE_SCAN_SERIALS.has(standaloneGraph)) {
    STANDALONE_SCAN_SERIALS.set(standaloneGraph, nextStandaloneScanSerial);
    nextStandaloneScanSerial += 1;
  }
  return String(STANDALONE_SCAN_SERIALS.get(standaloneGraph));
}

/**
 * Select the drawn trail edge passing nearest `containerPoint` within `EDGE_TAP_RADIUS_PX`.
 * Called after the POI test (a POI dot near the finger wins). Returns true when one was selected.
 */
export function selectEdgeNearContainerPoint(containerPoint, maxRadiusPx = EDGE_TAP_RADIUS_PX) {
  if (appState.poiPlacementActive) return false;
  const nearest = findEdgeNearContainerPoint(containerPoint, maxRadiusPx);
  if (!nearest) return false;
  return selectEdge(nearest.edgeKey);
}

function findEdgeNearContainerPoint(containerPoint, maxRadiusPx) {
  if (!containerPoint || !appState.edgeTapTargets.length) return null;
  // In the Map view a GPS bounding box of the screen is not a rectangle on the photo (and has no
  // exact corners beyond the model's horizon), so every edge is tested there.
  const viewBounds = isOriginalMapMode() ? null : map.getBounds().pad(0.2);
  const candidates = [];
  for (const target of appState.edgeTapTargets) {
    if (viewBounds && !target.bounds.intersects(viewBounds)) continue;
    // Only the drawn runs are tappable (on the Map view, the parts the photo shows).
    for (const run of target.drawnRuns || [target.latLngs]) {
      candidates.push({
        edgeKey: target.edgeKey,
        points: run.map((latLng) => map.latLngToContainerPoint(latLng)),
      });
    }
  }
  return findNearestEdgeTarget(containerPoint, candidates, maxRadiusPx);
}

/** Whether a drawn trail edge passes within `maxRadiusPx` of `containerPoint` (nothing is selected). */
export function isEdgeNearContainerPoint(containerPoint, maxRadiusPx = EDGE_TAP_RADIUS_PX) {
  return Boolean(findEdgeNearContainerPoint(containerPoint, maxRadiusPx));
}

/**
 * Immediate feedback (goal styling, pulse ring, "B · name" toast), then route to the POI as B.
 * A toast rather than a popup: a popup would cover neighbouring dots and swallow the next tap.
 */
export function selectPoiDestination(nodeId) {
  const target = appState.poiTapTargets.find((entry) => entry.nodeId === nodeId);
  if (target) {
    appState.poiTapTargets.forEach((entry) => {
      if (entry.nodeId !== nodeId && entry.dotMarker.options.radius === 8 && entry.isTapSelected) {
        entry.dotMarker.setStyle({ radius: 6, color: "#38BDF8", fillColor: "#7DD3FC" });
        entry.isTapSelected = false;
      }
    });
    target.dotMarker.setStyle({ radius: 8, color: "#06B6D4", fillColor: "#22D3EE" });
    target.isTapSelected = true;
    const pulseRing = L.circleMarker(target.latLng, {
      radius: 16,
      color: "#22D3EE",
      weight: 3,
      fill: false,
      interactive: false,
      className: "poi-tap-pulse",
      ...vectorPaneOptions(POI_PANE),
    }).addTo(map);
    setTimeout(() => map.removeLayer(pulseRing), 700);
    map.closePopup();
    showToast("B · " + target.name);
    if (typeof navigator.vibrate === "function") navigator.vibrate(12);
  }
  window.dispatchEvent(new CustomEvent("trailgraph:destination-selected", { detail: { nodeId } }));
}

export function clearDijkstraRouteLayer() {
  if (appState.dijkstraRouteLayer) {
    map.removeLayer(appState.dijkstraRouteLayer);
    appState.dijkstraRouteLayer = null;
  }
}

export function clearActiveCypherRouteLayer() {
  const wasDrawn = Boolean(appState.activeCypherRouteLayer);
  if (appState.activeCypherRouteLayer) {
    map.removeLayer(appState.activeCypherRouteLayer);
    appState.activeCypherRouteLayer = null;
  }
  appState.originConnectorLine = null;
  lastGlowingRouteInfo = null;
  if (wasDrawn) announceRouteDisplay({ visible: false });
}

/**
 * Redraw the graph and the active route for the view now on screen: the Map view leaves out the
 * paths merged from OpenStreetMap and cuts every line to the original photo, Sat draws them all.
 */
function redrawForMapView() {
  const routeInfo = lastGlowingRouteInfo;
  if (lastRenderedRouteGraph) renderRouteGraph(lastRenderedRouteGraph.routeJson, { isStandalone: lastRenderedRouteGraph.isStandalone });
  if (routeInfo && appState.activeCypherRouteLayer) renderGlowingCypherRoute({ ...routeInfo, fitRouteToView: false });
}

window.addEventListener(MAP_VIEW_CHANGED_EVENT, redrawForMapView);

function announceRouteDisplay(detail) {
  window.dispatchEvent(new CustomEvent(ROUTE_DISPLAY_CHANGED_EVENT, { detail }));
}

export function clearCypherHighlightLayer() {
  if (appState.cypherHighlightLayer) {
    map.removeLayer(appState.cypherHighlightLayer);
    appState.cypherHighlightLayer = null;
  }
  clearCypherRowSelection();
  activeCypherHitSelection = null;
  clearActiveCypherRouteLayer();
}

/** Highlight of the result row touched last (ring, line), and the path a row selected. */
let cypherRowSelectionLayer = null;
let pathSelectedByCypherRow = "";

function clearCypherRowSelection() {
  if (cypherRowSelectionLayer) {
    map.removeLayer(cypherRowSelectionLayer);
    cypherRowSelectionLayer = null;
  }
  // A path a row selected goes with the row; one the user tapped on the map stays.
  if (pathSelectedByCypherRow && appState.selectedEdgeKey === pathSelectedByCypherRow) clearEdgeSelection();
  pathSelectedByCypherRow = "";
}

/** Row selection of the results table currently shown, if its rows have points. */
let activeCypherHitSelection = null;

const GPS_CONNECTOR_EDGE_TYPE = "GPS_CONNECTOR";
const ORIGIN_CONNECTOR_STYLE = {
  color: "#10B981",
  weight: 3,
  opacity: 0.95,
  dashArray: "4, 7",
  lineCap: "round",
  interactive: false,
};

function sameLatLng(left, right) {
  return (
    Array.isArray(left) &&
    Array.isArray(right) &&
    Math.abs(left[0] - right[0]) < 1e-7 &&
    Math.abs(left[1] - right[1]) < 1e-7
  );
}

/**
 * Split route coordinates into the off-network connector (user → road entry) and
 * the on-network path, using the server's origin snap when it matches the route head.
 */
function splitOriginConnector(coordinates, originSnap) {
  if (
    originSnap &&
    coordinates.length >= 2 &&
    sameLatLng(coordinates[0], originSnap.userLatLng)
  ) {
    const entryIndex = coordinates.findIndex((pair) =>
      sameLatLng(pair, originSnap.snapLatLng),
    );
    if (entryIndex >= 1) {
      return {
        connector: coordinates.slice(0, entryIndex + 1),
        networkPath: coordinates.slice(entryIndex),
      };
    }
  }
  return { connector: null, networkPath: coordinates };
}

/** Dashed leg from the path to a dropped pin (temporary destination), in the pin's colour. */
const DESTINATION_CONNECTOR_STYLE = {
  color: "#E879F9",
  weight: 3,
  opacity: 0.95,
  dashArray: "4, 7",
  lineCap: "round",
  interactive: false,
};

/**
 * Split route coordinates into the on-network path and the off-network leg to a dropped pin
 * (road exit → pin), using the route's destination snap when it matches the route's end.
 */
function splitDestinationConnector(coordinates, destinationSnap) {
  const lastIndex = coordinates.length - 1;
  if (destinationSnap && coordinates.length >= 2 && sameLatLng(coordinates[lastIndex], destinationSnap.destinationLatLng)) {
    for (let exitIndex = lastIndex - 1; exitIndex >= 0; exitIndex -= 1) {
      if (sameLatLng(coordinates[exitIndex], destinationSnap.snapLatLng)) {
        return { networkPath: coordinates.slice(0, exitIndex + 1), connector: coordinates.slice(exitIndex) };
      }
    }
  }
  return { networkPath: coordinates, connector: null };
}

/** The route `renderGlowingCypherRoute` drew last, redrawn when the view switches (Sat ↔ Map). */
let lastGlowingRouteInfo = null;

export function renderGlowingCypherRoute(routeInfo) {
  if (!routeInfo || !Array.isArray(routeInfo.coordinates) || routeInfo.coordinates.length < 2) {
    return;
  }
  clearActiveCypherRouteLayer();
  clearDijkstraRouteLayer();
  lastGlowingRouteInfo = routeInfo;

  const routeLayerGroup = L.layerGroup().addTo(map);
  appState.activeCypherRouteLayer = routeLayerGroup;

  const coordinates = routeInfo.coordinates;
  const startsAtUserPosition = isRouteFromUserPosition(routeInfo);
  const { connector, networkPath } = splitOriginConnector(
    coordinates,
    routeInfo.originSnap,
  );
  if (connector) {
    // The green user dot is the origin: start the dashed connector at the puck's current
    // position and keep a handle so later position updates drag its first vertex along.
    const anchoredConnector = anchorConnectorToUserPosition(connector, appState.userPosition);
    if (!isOriginalMapMode()) {
      appState.originConnectorLine = L.polyline(anchoredConnector, {
        ...ORIGIN_CONNECTOR_STYLE,
        ...vectorPaneOptions(ROUTE_PANE),
      }).addTo(routeLayerGroup);
    } else {
      // On the Map view only the part on the photo is drawn; it keeps the handle only while it
      // still starts at the user (a single run), so dragging its first vertex stays correct.
      const connectorRuns = polylineRunsForView(anchoredConnector);
      connectorRuns.forEach((run, runIndex) => {
        const line = L.polyline(run, { ...ORIGIN_CONNECTOR_STYLE, ...vectorPaneOptions(ROUTE_PANE) }).addTo(routeLayerGroup);
        const startsAtUser = runIndex === 0 && run[0][0] === anchoredConnector[0][0] && run[0][1] === anchoredConnector[0][1];
        if (connectorRuns.length === 1 && startsAtUser) appState.originConnectorLine = line;
      });
    }
  }
  const { networkPath: pathBeforeExit, connector: destinationConnector } = splitDestinationConnector(
    networkPath,
    routeInfo.destinationSnap,
  );
  const drawnDestinationConnector = destinationConnector && polylineLatLngsForView(destinationConnector);
  if (drawnDestinationConnector) {
    L.polyline(drawnDestinationConnector, { ...DESTINATION_CONNECTOR_STYLE, ...vectorPaneOptions(ROUTE_PANE) }).addTo(routeLayerGroup);
  }
  const glowingCoordinates =
    pathBeforeExit.length >= 2 ? pathBeforeExit : networkPath.length >= 2 ? networkPath : coordinates;
  // On the Map view only the stretches the photo shows are drawn (no rays past its edge).
  const drawnGlowingCoordinates = polylineLatLngsForView(glowingCoordinates) || [];
  L.polyline(drawnGlowingCoordinates, {
    color: "#00f5ff",
    weight: 14,
    opacity: 0.28,
    lineCap: "round",
    lineJoin: "round",
    className: "cypher-route-glow-halo",
    interactive: false,
    ...vectorPaneOptions(ROUTE_PANE),
  }).addTo(routeLayerGroup);

  L.polyline(drawnGlowingCoordinates, {
    color: "#ffffff",
    weight: 4,
    opacity: 0.95,
    lineCap: "round",
    lineJoin: "round",
    className: "cypher-route-glow-core",
    ...vectorPaneOptions(ROUTE_PANE),
  }).addTo(routeLayerGroup);

  const startCoord = connector ? glowingCoordinates[0] : coordinates[0];
  const endCoord = coordinates[coordinates.length - 1];
  const distanceNote =
    typeof routeInfo.totalDist === "number"
      ? " (" + Math.round(routeInfo.totalDist) + " m)"
      : "";

  if (!startsAtUserPosition && isLatLngShownInView(startCoord)) {
    // Node-to-node routes (e.g. Shortest Path) have no GPS origin, so they keep an "A" pin.
    const startMarker = L.marker(startCoord, {
      icon: L.divIcon({
        className: "",
        html: '<div class="route-endpoint-marker route-endpoint-start" title="Start (A)">A</div>',
        iconSize: [26, 26],
        iconAnchor: [13, 13],
      }),
      zIndexOffset: 900,
      // Badges sit on top of POI dots; taps go through to the POI hit targets (nearest dot wins).
      interactive: false,
    }).addTo(routeLayerGroup);
    startMarker.bindPopup("A • " + routeInfo.startLabel + distanceNote);
  }

  // A dropped pin is its own B (`showTemporaryDestinationPin`), drawn until the route stops.
  if (!routeInfo.endsAtTemporaryDestination && isLatLngShownInView(endCoord)) {
    const endMarker = L.marker(endCoord, {
      icon: L.divIcon({
        className: "",
        html: '<div class="route-endpoint-marker route-endpoint-end" title="End (B)">B</div>',
        iconSize: [26, 26],
        iconAnchor: [13, 13],
      }),
      zIndexOffset: 900,
      // The B badge covers its POI dot; taps go through to the POI hit targets (nearest dot wins).
      interactive: false,
    }).addTo(routeLayerGroup);
    endMarker.bindPopup("B • " + routeInfo.endLabel + distanceNote);
  }

  if (routeInfo.fitRouteToView !== false) {
    fitLatLngsIntoView(coordinates, { paddingFraction: 0.22, maxZoom: 18 });
  }
  announceRouteDisplay({
    visible: true,
    startLabel: routeInfo.startLabel,
    endLabel: routeInfo.endLabel,
    totalDist: typeof routeInfo.totalDist === "number" ? routeInfo.totalDist : null,
  });
}

function extractCoordinatesFromValue(value, collector) {
  if (!value || typeof value !== "object") return;
  if (Array.isArray(value)) {
    value.forEach((item) => extractCoordinatesFromValue(item, collector));
    return;
  }
  if (value.properties && typeof value.properties === "object") {
    extractCoordinatesFromValue(value.properties, collector);
  }
  if (Array.isArray(value.nodes)) {
    extractCoordinatesFromValue(value.nodes, collector);
  }
  if (
    typeof value.lat === "number" &&
    typeof value.lon === "number" &&
    Number.isFinite(value.lat) &&
    Number.isFinite(value.lon)
  ) {
    collector.push({
      lat: value.lat,
      lon: value.lon,
      label: value.name || value.id || "Cypher hit",
      nodeId: typeof value.id === "string" ? value.id : undefined,
    });
  }
}

function formatCellValue(cellValue) {
  if (cellValue == null) return "null";
  if (Array.isArray(cellValue)) {
    if (
      cellValue.length > 0 &&
      cellValue[0] &&
      typeof cellValue[0] === "object" &&
      cellValue[0].kind === "node"
    ) {
      const hops = Math.floor(cellValue.length / 2);
      return "Path (" + hops + " hop" + (hops === 1 ? "" : "s") + ")";
    }
    if (
      cellValue.length > 0 &&
      Array.isArray(cellValue[0]) &&
      cellValue[0].length === 2 &&
      typeof cellValue[0][0] === "number"
    ) {
      return cellValue.length + " pts";
    }
  }
  if (typeof cellValue === "object") {
    if (cellValue.kind === "path" && Array.isArray(cellValue.nodes)) {
      const hops = Math.max(0, cellValue.nodes.length - 1);
      return "Path (" + hops + " hop" + (hops === 1 ? "" : "s") + ")";
    }
    if (cellValue.properties && cellValue.properties.name) {
      return String(cellValue.properties.name);
    }
    return JSON.stringify(cellValue);
  }
  return String(cellValue);
}

/** Empty and hide the results table (another map is opened: its rows would name that map's objects). */
export function clearCypherResults() {
  const container = $("cypher-results");
  clearCypherHighlightLayer();
  if (!container) return;
  container.innerHTML = "";
  container.classList.add("hidden");
}

export function renderCypherResults(resultJson, errorText = null, renderOptions = {}) {
  const container = $("cypher-results");
  clearCypherHighlightLayer();
  if (!container) return;
  container.classList.remove("hidden");
  container.innerHTML = "";

  if (errorText) {
    const errorLine = document.createElement("p");
    errorLine.className = "text-route-orange";
    errorLine.textContent = errorText;
    container.appendChild(errorLine);
    return;
  }
  if (!resultJson) {
    const emptyLine = document.createElement("p");
    emptyLine.className = "text-ink-muted";
    emptyLine.textContent = "No response from Cypher endpoint";
    container.appendChild(emptyLine);
    return;
  }

  const columns = Array.isArray(resultJson.columns) ? resultJson.columns : [];
  const rows = Array.isArray(resultJson.rows) ? resultJson.rows : [];
  const rowCount =
    typeof resultJson.row_count === "number" ? resultJson.row_count : rows.length;
  const elapsedLabel =
    resultJson.elapsed_ms != null ? " · " + resultJson.elapsed_ms + " ms" : "";

  const headerBar = document.createElement("div");
  headerBar.className = "text-ink-primary mb-1 flex items-center justify-between";
  headerBar.textContent = rowCount + " row(s)" + elapsedLabel;
  container.appendChild(headerBar);

  if (resultJson.refreshed_pois) {
    const refreshBanner = document.createElement("p");
    refreshBanner.className = "text-accent-cyan mb-1";
    refreshBanner.textContent =
      "VLM refreshed " + rowCount + " POI(s) (" + (resultJson.vlm_status || "live") + ")";
    container.appendChild(refreshBanner);
  }

  if (Array.isArray(resultJson.auto_snapped) && resultJson.auto_snapped.length) {
    const snappedSummary = resultJson.auto_snapped
      .map(
        (entry) =>
          (entry.poi_name || entry.poi_id) +
          " → " +
          entry.junction_id +
          " (" +
          entry.dist_m +
          " m)",
      )
      .join(", ");
    const snapBanner = document.createElement("p");
    snapBanner.className = "text-gps-emerald mb-1";
    snapBanner.textContent =
      "Auto-snapped " + resultJson.auto_snapped.length + " POI(s): " + snappedSummary;
    container.appendChild(snapBanner);
  }

  if (!rows.length) {
    const noneLine = document.createElement("p");
    noneLine.className = "text-ink-muted";
    noneLine.textContent = "Query returned 0 rows.";
    container.appendChild(noneLine);
    return;
  }

  const table = document.createElement("table");
  table.className = "w-full text-left border-collapse";
  if (columns.length) {
    const thead = document.createElement("thead");
    const headRow = document.createElement("tr");
    columns.forEach((columnName) => {
      const headerCell = document.createElement("th");
      headerCell.className = "pr-2 pb-1 text-accent-cyan border-b border-white/20";
      headerCell.textContent = String(columnName);
      headRow.appendChild(headerCell);
    });
    thead.appendChild(headRow);
    table.appendChild(thead);
  }

  const tbody = document.createElement("tbody");
  const highlightedPoints = [];
  const rowHits = [];
  const targetContext = { nodes: appState.activeMapNodes, edgeTargets: appState.edgeTapTargets };
  rows.slice(0, 25).forEach((row) => {
    const tableRow = document.createElement("tr");
    const firstPointIndex = highlightedPoints.length;
    const record = Array.isArray(row)
      ? Object.fromEntries(columns.map((columnName, columnIndex) => [columnName, row[columnIndex]]))
      : row;
    const target = resolveCypherRowTarget(record, targetContext);
    if (Array.isArray(row)) {
      row.forEach((cell) => {
        const tableCell = document.createElement("td");
        tableCell.className = "pr-2 py-0.5 text-ink-secondary border-b border-white/10";
        tableCell.textContent = formatCellValue(cell);
        tableRow.appendChild(tableCell);
        extractCoordinatesFromValue(cell, highlightedPoints);
      });
    } else if (row && typeof row === "object") {
      const keys = columns.length ? columns : Object.keys(row);
      if (
        typeof row.lat === "number" &&
        typeof row.lon === "number"
      ) {
        const rowNodeId = row.id || row.poi_id;
        highlightedPoints.push({
          lat: row.lat,
          lon: row.lon,
          label: row.poi || row.name || row.junction || "Cypher result",
          nodeId: typeof rowNodeId === "string" ? rowNodeId : undefined,
        });
      }
      keys.forEach((columnKey) => {
        const tableCell = document.createElement("td");
        tableCell.className = "pr-2 py-0.5 text-ink-secondary border-b border-white/10";
        tableCell.textContent = formatCellValue(row[columnKey]);
        tableRow.appendChild(tableCell);
        extractCoordinatesFromValue(row[columnKey], highlightedPoints);
      });
    }
    if (target || highlightedPoints.length > firstPointIndex) {
      rowHits.push({
        tableRow,
        target,
        pointIndexes: Array.from(
          { length: highlightedPoints.length - firstPointIndex },
          (unused, offset) => firstPointIndex + offset,
        ),
      });
    }
    tbody.appendChild(tableRow);
  });
  table.appendChild(tbody);
  container.appendChild(table);

  const renderedRoute = renderCypherRouteResult(resultJson, renderOptions);
  if (!renderedRoute && rowHits.length) {
    appState.cypherHighlightLayer = L.layerGroup().addTo(map);
    const pointMarkers = highlightedPoints.map((point) => {
      const marker = L.circleMarker([point.lat, point.lon], {
        ...CYPHER_HIT_STYLE,
        ...vectorPaneOptions(CYPHER_HITS_PANE),
      });
      // On the Map view a point the photo does not show is kept for its row but not drawn.
      if (isLatLngShownInView([point.lat, point.lon])) marker.addTo(appState.cypherHighlightLayer);
      marker.bindPopup(String(point.label));
      return marker;
    });
    rowHits.forEach((hit) => {
      const poiNode =
        hit.target && hit.target.kind === CYPHER_ROW_TARGET_KINDS.POI
          ? { id: hit.target.nodeId }
          : hit.pointIndexes
              .map((pointIndex) => findPoiNodeForPoint(appState.activeMapNodes, highlightedPoints[pointIndex]))
              .find(Boolean);
      hit.nodeId = poiNode ? poiNode.id : null;
      hit.label = hit.target ? hit.target.label : highlightedPoints[hit.pointIndexes[0]].label;
    });
    wireCypherRowSelection(rowHits, pointMarkers);
  }
}

/**
 * Draw the route a Cypher result describes (if any) and report it on the status line.
 * Returns whether a route was drawn.
 */
function renderCypherRouteResult(resultJson, renderOptions = {}) {
  const glowingRoute = extractCypherRouteFromResult(resultJson);
  if (!glowingRoute) return false;
  renderGlowingCypherRoute({
    ...glowingRoute,
    fitRouteToView: renderOptions.fitRouteToView !== false,
  });
  const distPart =
    typeof glowingRoute.totalDist === "number"
      ? " · " + Math.round(glowingRoute.totalDist) + " m"
      : "";
  const originNote = describeOriginSnap(glowingRoute.originSnap, glowingRoute.endLabel);
  setStatusLine(
    "Cypher route: " +
      glowingRoute.startLabel +
      " → " +
      glowingRoute.endLabel +
      distPart +
      (originNote ? " · " + originNote : ""),
  );
  return true;
}

/**
 * If the results table lists `nodeId`, select its row (and point) without moving
 * the map. Returns whether a row was selected.
 */
export function selectCypherHitForNode(nodeId) {
  if (!nodeId || !activeCypherHitSelection) return false;
  return activeCypherHitSelection.selectNode(nodeId);
}

function requestRouteToCypherHit(hit) {
  if (!hit.nodeId) {
    setStatusLine(hit.label + " is not a routable POI on this map");
    return;
  }
  window.dispatchEvent(
    new CustomEvent("trailgraph:destination-selected", {
      detail: { nodeId: hit.nodeId, fromCypherHit: true },
    }),
  );
}

const CYPHER_HIT_STYLE = {
  radius: 9,
  color: "#FACC15",
  fillColor: "#FDE047",
  fillOpacity: 0.75,
  weight: 2.5,
};
const CYPHER_SELECTED_HIT_STYLE = {
  radius: 13,
  color: "#FFFFFF",
  fillColor: "#F97316",
  fillOpacity: 0.95,
  weight: 3.5,
};
const CYPHER_SELECTED_ROW_CLASSES = ["bg-accent-cyan/20", "text-ink-primary"];
const CYPHER_SELECTED_MIN_ZOOM = 17;
const CYPHER_SELECTED_LINE_STYLES = [SELECTED_EDGE_GLOW_STYLE, SELECTED_EDGE_CORE_STYLE];

/**
 * Highlight the map object of a touched row (`hit.target`, `resolveCypherRowTarget`): a path is
 * selected exactly as if it were tapped (amber core, cyan glow, path pill with Route); a POI, a
 * junction or a point gets the orange selection ring; a line gets the path highlight. Returns the
 * points the view should show.
 */
function highlightCypherRowTarget(target) {
  clearCypherRowSelection();
  if (!target) return [];
  if (target.kind === CYPHER_ROW_TARGET_KINDS.EDGE) {
    if (selectEdge(target.edgeKey)) pathSelectedByCypherRow = target.edgeKey;
    return target.latLngs;
  }
  if (appState.selectedEdgeKey) clearEdgeSelection();
  if (target.kind === CYPHER_ROW_TARGET_KINDS.LINE) {
    const drawnLatLngs = polylineLatLngsForView(target.latLngs);
    if (drawnLatLngs) {
      cypherRowSelectionLayer = L.layerGroup(
        CYPHER_SELECTED_LINE_STYLES.map((style) => L.polyline(drawnLatLngs, { ...style, ...vectorPaneOptions(SELECTED_PATH_PANE) })),
      ).addTo(map);
    }
    return target.latLngs;
  }
  if (!isLatLngShownInView(target.latLng)) return [];
  const ring = L.circleMarker(target.latLng, {
    ...CYPHER_SELECTED_HIT_STYLE,
    fillOpacity: 0.35,
    interactive: false,
    ...vectorPaneOptions(CYPHER_HITS_PANE),
  });
  ring.bindPopup(String(target.label));
  cypherRowSelectionLayer = L.layerGroup([ring]).addTo(map);
  return [target.latLng];
}

/**
 * Make each result row that names something on the map selectable (`resolveCypherRowTarget`): a
 * tap (or Enter/Space when focused) highlights that object (path, POI, junction, point, line),
 * brings it into view and, for a POI, routes there from the user position. Clicking a yellow
 * result point selects its row and routes there too.
 */
function wireCypherRowSelection(rowHits, pointMarkers) {
  let selectedHit = null;

  function selectHit(hit, { centerMap }) {
    if (selectedHit) {
      selectedHit.tableRow.classList.remove(...CYPHER_SELECTED_ROW_CLASSES);
      selectedHit.tableRow.setAttribute("aria-selected", "false");
      selectedHit.pointIndexes.forEach((pointIndex) =>
        pointMarkers[pointIndex].setStyle(CYPHER_HIT_STYLE),
      );
    }
    selectedHit = hit;
    hit.tableRow.classList.add(...CYPHER_SELECTED_ROW_CLASSES);
    hit.tableRow.setAttribute("aria-selected", "true");
    hit.tableRow.scrollIntoView({ block: "nearest" });

    const selectedMarkers = hit.pointIndexes.map((pointIndex) => pointMarkers[pointIndex]);
    selectedMarkers.forEach((marker) => {
      marker.setStyle(CYPHER_SELECTED_HIT_STYLE);
      marker.bringToFront();
    });
    const targetLatLngs = highlightCypherRowTarget(hit.target);
    if (!centerMap) return;
    const viewLatLngs = targetLatLngs.length ? targetLatLngs : selectedMarkers.map((marker) => marker.getLatLng());
    if (viewLatLngs.length === 1) {
      map.setView(viewLatLngs[0], Math.max(map.getZoom(), CYPHER_SELECTED_MIN_ZOOM));
      // A POI row routes there and announces it with its own toast; other points show their label.
      const isPoiRow = Boolean(hit.target) && hit.target.kind === CYPHER_ROW_TARGET_KINDS.POI;
      const popupMarker = cypherRowSelectionLayer ? cypherRowSelectionLayer.getLayers()[0] : selectedMarkers[0];
      if (popupMarker && !isPoiRow) popupMarker.openPopup();
    } else if (viewLatLngs.length > 1) {
      fitLatLngsIntoView(viewLatLngs, { paddingFraction: 0.18, maxZoom: CYPHER_SELECTED_MIN_ZOOM });
    }
  }

  rowHits.forEach((hit) => {
    const { tableRow } = hit;
    tableRow.classList.add("cursor-pointer", "hover:bg-white/10");
    tableRow.tabIndex = 0;
    tableRow.setAttribute("role", "button");
    tableRow.setAttribute("aria-selected", "false");
    const isRoutable = !hit.target || hit.target.kind === CYPHER_ROW_TARGET_KINDS.POI;
    const selectAndRoute = (centerMap) => {
      selectHit(hit, { centerMap });
      // A POI row routes there (as tapping the POI does); paths, junctions and lines only highlight.
      if (isRoutable) requestRouteToCypherHit(hit);
    };
    tableRow.addEventListener("click", () => selectAndRoute(true));
    tableRow.addEventListener("keydown", (keyEvent) => {
      if (keyEvent.key === "Enter" || keyEvent.key === " ") {
        keyEvent.preventDefault();
        selectAndRoute(true);
      }
    });
    hit.pointIndexes.forEach((pointIndex) => {
      pointMarkers[pointIndex].on("click", (clickEvent) => {
        if (clickEvent && clickEvent.originalEvent) {
          L.DomEvent.stopPropagation(clickEvent);
        }
        selectAndRoute(false);
      });
    });
  });

  activeCypherHitSelection = {
    selectNode(nodeId) {
      const matchingHit = rowHits.find((hit) => hit.nodeId === nodeId);
      if (!matchingHit) return false;
      selectHit(matchingHit, { centerMap: false });
      return true;
    },
  };
}

/**
 * Run Cypher against `mapId` with `$user_lat`/`$user_lon` injected from the current
 * `appState.userPosition`. `options.isCurrent()` returning `false` once the response
 * arrives discards it unrendered (a newer request superseded it);
 * `options.fitRouteToView: false` keeps the map view when a route renders;
 * `options.keepResultsPanel: true` draws only the route, leaving the results table.
 */
export async function executeMapCypher(
  mapId,
  queryText,
  params = null,
  timeoutMs = null,
  options = {},
) {
  const targetId = mapId || appState.activeScenario || "park";
  const isRefreshCall = isRefreshPoisCypher(queryText);
  const resolvedTimeout = timeoutMs || (isRefreshCall ? VLM_REQUEST_TIMEOUT_MS : 30000);

  if (isRefreshCall) {
    const container = $("cypher-results");
    if (container) {
      container.classList.remove("hidden");
      container.innerHTML =
        '<p class="text-accent-cyan">Refreshing POIs via VLM &amp; snapping to nearest paths…</p>';
    }
    setStatusLine("Refreshing VLM POIs…");
  }

  const mergedParams = injectPoiSnapThreshold(
    injectUserGpsParams(params, appState.userPosition),
    queryText,
    appState.poiSnapThresholdMeters,
  );
  const payload =
    Object.keys(mergedParams).length > 0
      ? { query: queryText, params: mergedParams }
      : { query: queryText };
  const response = isBrowserStorageMode()
    ? await postOpenLocalMapCypher(payload, resolvedTimeout)
    : await postJson("/api/maps/" + encodeURIComponent(targetId) + "/cypher", payload, resolvedTimeout);
  if (typeof options.isCurrent === "function" && !options.isCurrent()) {
    return null;
  }
  if (options.keepResultsPanel) {
    // Background route refresh: draw the route but leave the results table (and its
    // highlighted points) the user is working with untouched.
    if (!response || !response.ok) {
      setStatusLine(
        !response
          ? "Server unreachable"
          : (response.json && response.json.error) || "Cypher error (" + response.status + ")",
      );
      return null;
    }
    renderCypherRouteResult(response.json, { fitRouteToView: options.fitRouteToView });
    return response.json;
  }
  if (!response) {
    renderCypherResults(null, "Server unreachable");
    setStatusLine("Server unreachable");
    return null;
  }
  if (!response.ok) {
    const errorText =
      (response.json && response.json.error) || "Cypher error (" + response.status + ")";
    renderCypherResults(null, errorText);
    setStatusLine(errorText);
    return null;
  }

  renderCypherResults(response.json, null, {
    fitRouteToView: options.fitRouteToView,
  });

  const stats = response.json.stats || {};
  const graphUpdated =
    Boolean(response.json.refreshed_pois) ||
    Boolean(response.json.mutated) ||
    (stats.nodes_created || 0) > 0 ||
    (stats.nodes_deleted || 0) > 0 ||
    (stats.relationships_created || 0) > 0 ||
    (stats.relationships_deleted || 0) > 0;

  if (graphUpdated) {
    if (isCreatePoiCypher(queryText)) {
      appState.customPoiCounter = (appState.customPoiCounter || 1) + 1;
    }
    await loadRoute();
    const detail = await fetchMapDetail(targetId);
    if (detail) {
      appState.activeMapDetail = detail;
    }
    window.dispatchEvent(
      new CustomEvent("trailgraph:map-graph-updated", {
        detail: { mapId: targetId, cypherResult: response.json },
      }),
    );
  }

  return response.json;
}

/** Path of the browser-storage site's query endpoint (`src/server/browser_site.rs`). */
const RL_CYPHER_PATH = "/api/rl-cypher";

/**
 * Browser-storage site: run a Cypher `payload` (`{ query, params }`) on the open map, which goes
 * with it (`POST /api/rl-cypher`); resolves like `postJson`, with `{ error }` when no map is open.
 */
async function postOpenLocalMapCypher(payload, timeoutMs) {
  // Imported when needed: local-map-session.js imports this module.
  const { buildOpenLocalMapForQuery } = await import("./local-map-session.js");
  let openMap;
  try {
    openMap = await buildOpenLocalMapForQuery();
  } catch (openError) {
    return { ok: false, status: 400, json: { error: openError.message } };
  }
  const response = await postJson(RL_CYPHER_PATH, { ...payload, map: openMap }, timeoutMs);
  // This site answers `{ error: { message } }`; the Cypher panel shows `error` as text.
  const siteError = response && response.json && response.json.error;
  if (siteError && typeof siteError === "object") response.json.error = siteError.message || "Cypher error (" + response.status + ")";
  return response;
}

export async function refreshMapPois(mapId, options = {}) {
  const targetId = mapId || appState.activeScenario || "park";
  const response = await postJson(
    "/api/maps/" + encodeURIComponent(targetId) + "/pois/refresh",
    options,
    VLM_REQUEST_TIMEOUT_MS,
  );
  if (!response || !response.ok) return response;
  await loadRoute();
  const detail = await fetchMapDetail(targetId);
  if (detail) {
    appState.activeMapDetail = detail;
  }
  window.dispatchEvent(
    new CustomEvent("trailgraph:map-graph-updated", {
      detail: { mapId: targetId, refreshResult: response.json },
    }),
  );
  return response;
}

function goalLabelFromRoute(routeJson) {
  const goalNode = (routeJson.all_nodes || []).find(
    (node) => node && node.id === routeJson.goal_id,
  );
  return goalNode ? goalNode.name || goalNode.id : "";
}

/**
 * Counts of what `loadRoute` drew: `{ edgeCount, nodeCount, poiCount }`, or `null` when
 * the route request failed.
 */
function summarizeRenderedGraph(routeJson) {
  const allNodes = routeJson.all_nodes || routeJson.nodes || [];
  const poiCount = allNodes.filter((node) => node && node.label === "POI").length;
  return {
    edgeCount: (routeJson.network || []).length,
    nodeCount: allNodes.length - poiCount,
    poiCount,
  };
}

/**
 * Reload the active map from RelateDB: every path polyline, junction, edge and POI
 * (`GET /api/route` network), plus the saved map detail. Fires
 * `trailgraph:map-graph-synced` with the counts so History and the active destination
 * route refresh too. Resolves to the counts, or `null` when the server is unreachable.
 */
export async function syncGraphFromRelateDb() {
  const mapId = appState.activeScenario || "park";
  const [graphSummary, detail] = await Promise.all([loadRoute(), fetchMapDetail(mapId)]);
  if (detail) appState.activeMapDetail = detail;
  if (graphSummary && !appState.isOffline) {
    window.dispatchEvent(
      new CustomEvent("trailgraph:map-graph-synced", {
        detail: { mapId, graphSummary },
      }),
    );
    return graphSummary;
  }
  return null;
}

/**
 * Draw the active map's graph: every path edge, junction and routable POI dot (with its tap
 * target), plus the overview route. A standalone scan's in-memory graph (`appState.standaloneGraph`,
 * app without a backend) is drawn by the same renderer, so it looks and taps exactly like a
 * backend map; otherwise `GET /api/route` is used.
 */
export async function loadRoute() {
  if (appState.standaloneGraph) {
    appState.isOffline = true;
    return renderRouteGraph(buildStandaloneRouteJson(appState.standaloneGraph), { isStandalone: true });
  }
  if (isBrowserStorageMode()) {
    // No server graph on the browser-storage site: nothing to draw until a map is scanned or opened.
    appState.isOffline = true;
    renderRouteGraph({ network: [], all_nodes: [] }, { isStandalone: true });
    setStatusLine("Transpose a map to start · your maps stay in this browser (History)");
    return null;
  }
  const params = new URLSearchParams();
  params.set("scenario", appState.activeScenario || "park");
  params.set("lat", String(appState.userPosition[0]));
  params.set("lon", String(appState.userPosition[1]));
  if (appState.selectedStartId) params.set("from", appState.selectedStartId);
  if (appState.selectedGoalId) params.set("to", appState.selectedGoalId);
  const pathFilterWire = pathFilterToWire(appState.pathFilter);
  if (pathFilterWire) params.set("path_filter", JSON.stringify(pathFilterWire));

  let routeResponse = await getJson("/api/route?" + params.toString());
  if (appState.standaloneGraph) {
    // A standalone scan finished while the request was pending: it wins over the backend reply.
    return renderRouteGraph(buildStandaloneRouteJson(appState.standaloneGraph), { isStandalone: true });
  }
  if (!routeResponse) {
    appState.isOffline = true;
    routeResponse = {
      ok: false,
      json: {
        error:
          "server unreachable — " +
          ((lastBackendFailure && lastBackendFailure.message) || "is cargo run active?"),
      },
    };
  } else {
    appState.isOffline = false;
  }

  const routeJson = routeResponse.json;
  if (!routeResponse.ok) {
    setStatusLine((routeJson && routeJson.error) || "route failed");
    return null;
  }
  return renderRouteGraph(routeJson, { isStandalone: false });
}

/**
 * Smart Search path filter, one polyline per path and no CSS filters (memory-light on phones):
 * matching paths are drawn wider and opaque, the others shrink to faded hairlines (`pathFocusRole`).
 */
const FILTER_MATCH_STYLE = { weight: 7, opacity: 1, lineCap: "round", lineJoin: "round" };
const FILTER_CONTEXT_STYLE = { weight: 1.5, opacity: 0.25 };

/** The graph `renderRouteGraph` drew last, redrawn when the view switches (Sat ↔ Map). */
let lastRenderedRouteGraph = null;

function renderRouteGraph(routeJson, { isStandalone }) {
  lastRenderedRouteGraph = { routeJson, isStandalone };
  // The Map view shows the map's own drawing on its original photo: paths merged in from
  // OpenStreetMap stay on Sat, and every line and dot is cut to the part the photo shows.
  const inOriginalMap = isOriginalMapMode();
  if (appState.routeLayer) {
    map.removeLayer(appState.routeLayer);
    appState.routeLayer = null;
  }
  clearDijkstraRouteLayer();
  appState.routeLayer = L.layerGroup().addTo(map);
  appState.poiTapTargets = [];
  appState.edgeTapTargets = [];
  appState.renderedNetwork = routeJson.network || [];
  appState.dijkstraRouteLayer = L.layerGroup().addTo(map);
  appState.activeMapNodes = routeJson.all_nodes || routeJson.nodes || [];
  const activeStartNodeId = routeJson.start_id || null;

  let hiddenByFilter = 0;
  (routeJson.network || []).forEach((edge, edgeIndex) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    if (inOriginalMap && isOsmMergedEdge(edge)) return;
    const drawnRuns = polylineRunsForView(latlngs);
    if (!drawnRuns.length) return;
    // Smart Search: matching paths are wide and opaque; the others stay as thin faded lines (not
    // tappable, not routed) so it is plain where to look while the map still reads around them.
    const focusRole = pathFocusRole(edge, appState.pathFilter);
    const isContext = focusRole === PATH_FOCUS_ROLES.CONTEXT;
    if (isContext) hiddenByFilter += 1;
    if (!isContext && isSelectableEdge(edge)) {
      appState.edgeTapTargets.push({
        edgeKey: edgeKeyOf(edge, edgeIndex),
        edge,
        latLngs: latlngs,
        drawnRuns,
        bounds: L.latLngBounds(latlngs),
      });
    }
    const isSnapLink = edge.type === "SNAPPED_TO";
    const isDashed = edge.type === "LIFT_TO" || Boolean(edge.bridged);
    const color = isSnapLink
      ? "#E2E8F0"
      : edge.color ||
        EDGE_TYPE_COLORS[edge.type] ||
        PATH_KIND_COLORS[edge.kind] ||
        "#94a3b8";
    const options = {
      color,
      weight: isSnapLink ? 2 : 4,
      opacity: isSnapLink ? 0.65 : 0.82,
    };
    if (focusRole === PATH_FOCUS_ROLES.MATCH) {
      Object.assign(options, FILTER_MATCH_STYLE);
    } else if (isContext) {
      Object.assign(options, FILTER_CONTEXT_STYLE);
    }
    if (isSnapLink) options.dashArray = "2, 5";
    else if (isDashed) options.dashArray = "6, 6";
    // Taps are resolved geometrically (nearest line within EDGE_TAP_RADIUS_PX), not by the 4 px stroke.
    options.interactive = false;
    L.polyline(drawnRuns.length === 1 ? drawnRuns[0] : drawnRuns, options).addTo(appState.routeLayer);
  });
  appState.hiddenEdgeCount = hiddenByFilter;
  // Keep the selected edge highlighted across redraws (filter changes, route updates) while it is drawn.
  if (appState.selectedEdgeKey) {
    const selectedTarget = appState.edgeTapTargets.find((entry) => entry.edgeKey === appState.selectedEdgeKey);
    if (selectedTarget) drawSelectedEdgeHighlight(selectedTarget.latLngs);
    else clearEdgeSelection();
  }

  const destinationRouteIsReactive = Boolean(appState.selectedGoalId || appState.temporaryDestination);
  if (!appState.activeCypherRouteLayer && !destinationRouteIsReactive) {
    (routeJson.edges || []).forEach((edge) => {
      const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
      if (latlngs.length < 2) return;
      const drawnLatLngs = polylineLatLngsForView(latlngs);
      if (!drawnLatLngs) return;
      const routeStyle =
        edge.type === GPS_CONNECTOR_EDGE_TYPE
          ? ORIGIN_CONNECTOR_STYLE
          : { color: "#F97316", weight: 5.5, opacity: 0.95 };
      L.polyline(drawnLatLngs, { ...routeStyle, ...vectorPaneOptions(ROUTE_PANE) }).addTo(appState.dijkstraRouteLayer);
    });
  }

  const renderedNodeIds = new Set();
  const renderInteractiveNode = (node) => {
    if (!node || node.id === "user" || renderedNodeIds.has(node.id)) return;
    renderedNodeIds.add(node.id);
    if (inOriginalMap && (isOsmMergedNode(node) || !isLatLngShownInView([node.lat, node.lon]))) return;
    const isStart =
      node.id === activeStartNodeId || node.id === appState.selectedStartId;
    const isGoal = Boolean(node.goal) || node.id === appState.selectedGoalId;
    const isPoi = node.label === "POI" || node.hidden === false;
    if (!isStart && !isGoal && !isPoi) return;
    // Compact visible dot; taps go to the invisible 44×44 px hit circle drawn above it.
    const marker = L.circleMarker([node.lat, node.lon], {
      radius: isGoal || isStart ? 8 : 6,
      color: isGoal ? "#06B6D4" : isStart ? "#F97316" : "#38BDF8",
      fillColor: isGoal ? "#22D3EE" : isStart ? "#FB923C" : "#7DD3FC",
      fillOpacity: 0.92,
      weight: 2,
      interactive: false,
      ...vectorPaneOptions(POI_PANE),
    }).addTo(appState.routeLayer);
    const categoryNote = node.category || node.kind ? " [" + (node.category || node.kind) + "]" : "";
    marker.bindPopup((node.name || node.id) + categoryNote + (isGoal ? " (goal)" : ""));
    appState.poiTapTargets.push({
      nodeId: node.id,
      name: node.name || node.id,
      latLng: marker.getLatLng(),
      dotMarker: marker,
    });
    const hitTarget = L.circleMarker([node.lat, node.lon], {
      radius: POI_HIT_TARGET_RADIUS_PX,
      stroke: false,
      fill: true,
      fillColor: "#000000",
      fillOpacity: 0,
      className: "poi-hit-target",
      ...vectorPaneOptions(POI_PANE),
    }).addTo(appState.routeLayer);
    hitTarget.on("click", (clickEvent) => {
      // While a new POI is being placed, the tap belongs to the placement (map click handler).
      if (appState.poiPlacementActive) return;
      if (clickEvent && clickEvent.originalEvent) L.DomEvent.stopPropagation(clickEvent);
      const tapPoint = clickEvent && clickEvent.containerPoint;
      if (wasPoiJustTapped(tapPoint)) return; // the pointer tap handler already selected it
      if (!selectPoiNearContainerPoint(tapPoint, POI_HIT_TARGET_RADIUS_PX + 1)) {
        selectPoiDestination(node.id);
      }
    });
  };

  (routeJson.nodes || []).forEach(renderInteractiveNode);
  (routeJson.all_nodes || []).forEach(renderInteractiveNode);

  puck.setLatLng(appState.userPosition);

  const statusParts = [];
  if (routeJson.total_m != null) statusParts.push(routeJson.total_m + " m");
  const originNote = describeOriginSnap(
    extractOriginSnap(routeJson.origin_snap),
    goalLabelFromRoute(routeJson),
  );
  if (originNote) statusParts.push(originNote);
  if (appState.isOffline) statusParts.push("offline");
  // A standalone map keeps its scan summary (or its route) in the status line.
  if (!destinationRouteIsReactive && !isStandalone) {
    setStatusLine(statusParts.join(" · ") || "");
  }

  if (!isStandalone && routeJson.cypher && $("cypher-out")) {
    $("cypher-out").textContent = routeJson.cypher;
    if ($("cypher-input") && !appState.cypherInputDirty) {
      $("cypher-input").value = routeJson.cypher;
    }
  }
  window.dispatchEvent(
    new CustomEvent("trailgraph:graph-rendered", {
      detail: {
        mapKey: isStandalone ? "standalone:" + standaloneScanSerial(appState.standaloneGraph) : appState.activeScenario || "park",
      },
    }),
  );
  return summarizeRenderedGraph(routeJson);
}
