/**
 * Backend fetch helpers, route drawing, offline sample-graph fallback.
 */

import {
  $,
  appState,
  API_BASE,
  EDGE_TYPE_COLORS,
  PATH_KIND_COLORS,
  setStatusLine,
} from "./state.js";
import { map, puck } from "./map-view.js";

export async function postJson(path, body, timeoutMs = 30000) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const response = await fetch(API_BASE + path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: controller.signal,
    });
    const json = await response.json().catch(() => ({}));
    return { ok: response.ok, status: response.status, json };
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export async function getJson(path) {
  try {
    const response = await fetch(API_BASE + path);
    const json = await response.json().catch(() => ({}));
    return { ok: response.ok, status: response.status, json };
  } catch {
    return null;
  }
}

export async function refreshCredits() {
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

export async function loadRoute() {
  const params = new URLSearchParams();
  params.set("scenario", appState.activeScenario || "park");
  params.set("lat", String(appState.userPosition[0]));
  params.set("lon", String(appState.userPosition[1]));
  if (appState.selectedStartId) params.set("from", appState.selectedStartId);
  if (appState.selectedGoalId) params.set("to", appState.selectedGoalId);

  let routeResponse = await getJson("/api/route?" + params.toString());
  if (!routeResponse) {
    appState.isOffline = true;
    if (!appState.cachedSampleGraph) {
      try {
        const sampleRes = await fetch("sample-graph.json");
        appState.cachedSampleGraph = await sampleRes.json();
      } catch {
        /* ignore */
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
  } else {
    appState.isOffline = false;
  }

  const routeJson = routeResponse.json;
  if (!routeResponse.ok) {
    setStatusLine((routeJson && routeJson.error) || "route failed");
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
    L.polyline(latlngs, {
      color: "#F97316",
      weight: 5.5,
      opacity: 0.95,
    }).addTo(appState.routeLayer);
  });

  (routeJson.nodes || []).forEach((node) => {
    if (node.id === "user") return;
    const isStart =
      node.id === activeStartNodeId || node.id === appState.selectedStartId;
    const isGoal = !!node.goal;
    const marker = L.circleMarker([node.lat, node.lon], {
      radius: isGoal || isStart ? 8 : 5,
      color: isGoal ? "#06B6D4" : isStart ? "#F97316" : "#38BDF8",
      fillColor: isGoal ? "#22D3EE" : isStart ? "#FB923C" : "#7DD3FC",
      fillOpacity: 0.9,
      weight: 2,
    }).addTo(appState.routeLayer);
    marker.bindPopup((node.name || node.id) + (isGoal ? " (goal)" : ""));
    marker.on("click", () => {
      appState.selectedGoalId = node.id;
      loadRoute();
    });
  });

  puck.setLatLng(appState.userPosition);

  const statusParts = [];
  if (routeJson.total_m != null) statusParts.push(routeJson.total_m + " m");
  if (routeJson.snap_m != null) statusParts.push("snap " + routeJson.snap_m + " m");
  if (appState.isOffline) statusParts.push("offline");
  setStatusLine(statusParts.join(" · ") || "");

  if (routeJson.cypher && $("cypher-out")) {
    $("cypher-out").textContent = routeJson.cypher;
  }
}
