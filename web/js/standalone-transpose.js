/**
 * Standalone transposition: when no TrailGraph backend is reachable but a direct `llama-server`
 * endpoint is configured, send the photo to the VLM from the app (native `CapacitorHttp` on
 * Android), project the returned POIs and path lines through the two calibration anchors and
 * draw them over the photo. Nothing is persisted: there is no RelateDB without the backend.
 */

import { appState, PATH_KIND_COLORS } from "./state.js";
import { map } from "./map-view.js";
import { createPixelToGpsTransform } from "./coord-math.js";
import { sendHttpRequest } from "./http-client.js";
import {
  DIRECT_VLM_TIMEOUT_MS,
  buildDirectVlmPrompt,
  buildDirectVlmRequestBody,
  extractChatCompletionText,
  normalizeDirectVlmPlan,
  parseVlmJsonReply,
  projectDirectVlmPlan,
} from "./vlm-direct.js";

const STANDALONE_POI_COLOR = "#22D3EE";

function escapeHtml(text) {
  return String(text)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/** Remove the standalone POI / path layer (a backend map or a new scan replaces it). */
export function clearStandaloneVlmLayer() {
  if (appState.standaloneVlmLayer) {
    map.removeLayer(appState.standaloneVlmLayer);
    appState.standaloneVlmLayer = null;
  }
}

function renderStandaloneResult(projectedPlan) {
  clearStandaloneVlmLayer();
  if (appState.routeLayer) {
    map.removeLayer(appState.routeLayer);
    appState.routeLayer = null;
  }
  const layerGroup = L.layerGroup().addTo(map);
  projectedPlan.paths.forEach((path) => {
    L.polyline(path.latLngs, {
      color: PATH_KIND_COLORS[path.kind] || PATH_KIND_COLORS.path,
      weight: 4,
      opacity: 0.9,
      dashArray: path.kind === "lift" ? "8 6" : null,
    })
      .bindTooltip(path.kind + " (VLM trace)")
      .addTo(layerGroup);
  });
  projectedPlan.pois.forEach((poi) => {
    L.circleMarker(poi.latLng, {
      radius: 7,
      color: "#FFFFFF",
      weight: 2,
      fillColor: STANDALONE_POI_COLOR,
      fillOpacity: 0.95,
    })
      .bindPopup(
        "<b>" +
          escapeHtml(poi.name) +
          "</b>" +
          (poi.nameEn ? "<br>" + escapeHtml(poi.nameEn) : "") +
          "<br><span style='opacity:.7'>" +
          escapeHtml(poi.category) +
          " · standalone VLM</span>",
      )
      .addTo(layerGroup);
  });
  appState.standaloneVlmLayer = layerGroup;
}

/**
 * Run one standalone transposition. `scan` carries `imageDataUrl`, `imageWidth`, `imageHeight`
 * (the uploaded image) and the anchors in that pixel space. Resolves
 * `{ poiCount, pathCount, latencyMs, endpointUrl, transform }`; rejects with an `Error` whose
 * message names the endpoint and the exact failure (transport, HTTP status, unusable reply).
 */
export async function runStandaloneTranspose(scan, vlmStages, vlmEndpoint) {
  const transform = createPixelToGpsTransform(scan.anchor1Pixel, scan.anchor1Gps, scan.anchor2Pixel, scan.anchor2Gps);
  if (!transform) throw new Error("pins 1 and 2 are at the same photo position — move one of them");
  const prompt = buildDirectVlmPrompt(vlmStages);
  if (!prompt) throw new Error("enable VLM POI Detection or VLM Path Extraction for a standalone scan");

  console.info("[vlm] POST " + vlmEndpoint.url + " (standalone, model " + vlmEndpoint.model + ")");
  let reply;
  try {
    reply = await sendHttpRequest({
      url: vlmEndpoint.url,
      method: "POST",
      jsonBody: buildDirectVlmRequestBody({
        model: vlmEndpoint.model,
        prompt,
        imageDataUrl: scan.imageDataUrl,
      }),
      timeoutMs: DIRECT_VLM_TIMEOUT_MS,
    });
  } catch (transportError) {
    throw new Error("VLM " + transportError.message);
  }
  if (!reply.ok) {
    const serverMessage =
      (reply.json && reply.json.error && (reply.json.error.message || reply.json.error)) || reply.text.slice(0, 200);
    throw new Error("VLM endpoint " + vlmEndpoint.url + " returned HTTP " + reply.status + (serverMessage ? ": " + serverMessage : ""));
  }
  const replyText = extractChatCompletionText(reply.json);
  const planValue = parseVlmJsonReply(replyText);
  if (!planValue) {
    console.error("[vlm] unparseable standalone reply", replyText);
    throw new Error("VLM at " + vlmEndpoint.url + " replied without usable JSON (" + (replyText ? replyText.slice(0, 120) : "empty reply") + ")");
  }
  const normalizedPlan = normalizeDirectVlmPlan(planValue);
  const projectedPlan = projectDirectVlmPlan(normalizedPlan, transform, scan.imageWidth, scan.imageHeight);
  console.info(
    "[vlm] standalone reply: " + projectedPlan.pois.length + " POIs, " + projectedPlan.paths.length + " paths in " + Math.round(reply.latencyMs) + " ms",
  );
  renderStandaloneResult(projectedPlan);
  return {
    poiCount: projectedPlan.pois.length,
    pathCount: projectedPlan.paths.length,
    latencyMs: reply.latencyMs,
    endpointUrl: vlmEndpoint.url,
    transform,
  };
}
