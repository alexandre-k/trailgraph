/**
 * Backend API clients and route loading (sample-graph offline fallback).
 */

import {
  $,
  API_BASE,
  appState,
  EDGE_TYPE_COLORS,
  PATH_KIND_COLORS,
} from "./state.js";
import { map, puck } from "./map-view.js";

export async function fetchJson(path, fetchOptions = {}) {
  try {
    const httpResponse = await fetch(API_BASE + path, {
      ...fetchOptions,
      signal: AbortSignal.timeout(fetchOptions.timeout || 15000),
    });
    if (!(httpResponse.headers.get("content-type") || "").includes("json"))
      return null;
    appState.isOffline = false;
    return { ok: httpResponse.ok, json: await httpResponse.json() };
  } catch (error) {
    return null;
  }
}

export const postJson = (path, body, timeout) =>
  fetchJson(path, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    timeout,
  });

export async function refreshCredits() {
  const creditsResponse = await fetchJson("/api/billing/credits");
  if ($("scans-left"))
    $("scans-left").textContent = creditsResponse
      ? creditsResponse.json.credits
      : "∞";
}

export async function loadRoute() {
  if ($("map-chip-text"))
    $("map-chip-text").textContent =
      appState.activeScenario + (appState.isOffline ? " · offline" : "");
  const stepFree = $("chk-step-free") && $("chk-step-free").checked;
  const fromParam = appState.selectedStartId
    ? `&from=${encodeURIComponent(appState.selectedStartId)}`
    : "";
  const toParam = appState.selectedGoalId
    ? `&to=${encodeURIComponent(appState.selectedGoalId)}`
    : "";
  const query = `/api/route?scenario=${encodeURIComponent(appState.activeScenario)}&lat=${appState.userPosition[0]}&lon=${appState.userPosition[1]}${stepFree ? "&step_free=1" : ""}${fromParam}${toParam}`;
  let routeResponse = await fetchJson(query);
  if (!routeResponse) {
    appState.isOffline = true;
    if (!appState.cachedSampleGraph) {
      try {
        appState.cachedSampleGraph = await fetch("sample-graph.json").then(
          (response) => response.json(),
        );
      } catch (error) {
        appState.cachedSampleGraph = null;
      }
    }
    if (appState.cachedSampleGraph) {
      const sample =
        appState.cachedSampleGraph[appState.activeScenario] ||
        appState.cachedSampleGraph.park ||
        appState.cachedSampleGraph;
      routeResponse = { ok: true, json: sample };
    } else {
      routeResponse = {
        ok: false,
        json: { error: "server unreachable — is cargo run active?" },
      };
    }
  }
  const routeJson = routeResponse.json;
  if (!routeResponse.ok) {
    if ($("status"))
      $("status").textContent =
        (routeJson && routeJson.error) || "route failed";
    return;
  }
  if (appState.routeLayer) {
    map.removeLayer(appState.routeLayer);
    appState.routeLayer = null;
  }
  appState.routeLayer = L.layerGroup().addTo(map);
  const activeStartNodeId = routeJson.start_id || null;
  (routeJson.network || []).forEach((edge) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    const color =
      edge.color ||
      EDGE_TYPE_COLORS[edge.type] ||
      PATH_KIND_COLORS[edge.kind] ||
      "#94a3b8";
    L.polyline(latlngs, { color, weight: 4, opacity: 0.75 }).addTo(
      appState.routeLayer,
    );
  });
  (routeJson.edges || []).forEach((edge) => {
    const latlngs = (edge.polyline || []).map((pair) => [pair[0], pair[1]]);
    if (latlngs.length < 2) return;
    L.polyline(latlngs, { color: "#F59E0B", weight: 6, opacity: 0.95 }).addTo(
      appState.routeLayer,
    );
  });
  (routeJson.nodes || []).forEach((node) => {
    if (node.id === "user") return;
    const isStart =
      node.id === activeStartNodeId || node.id === appState.selectedStartId;
    const marker = L.circleMarker([node.lat, node.lon], {
      radius: node.goal || isStart ? 8 : 5,
      color: node.goal ? "#EF4444" : isStart ? "#10B981" : "#0EA5E9",
      fillColor: node.goal ? "#FCA5A5" : isStart ? "#6EE7B7" : "#7DD3FC",
      fillOpacity: 0.9,
      weight: 2,
    }).addTo(appState.routeLayer);
    marker.bindPopup((node.name || node.id) + (node.goal ? " (goal)" : ""));
    marker.on("click", () => {
      appState.selectedGoalId = node.id;
      loadRoute();
    });
  });
  puck.setLatLng(appState.userPosition);
  if ($("status")) {
    $("status").textContent =
      (routeJson.total_m != null ? routeJson.total_m + " m" : "") +
      (routeJson.snap_m != null ? " · snap " + routeJson.snap_m + " m" : "");
  }
  if (routeJson.cypher && $("cypher-out"))
    $("cypher-out").textContent = routeJson.cypher;
}
