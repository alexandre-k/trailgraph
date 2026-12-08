/**
 * Standalone transposition (Android app without a reachable TrailGraph backend): the scan runs on
 * the device. The upload image is analysed in a module worker (`map-analysis-worker.js`: park
 * region mask, walkway extraction, path graph, label boxes) while the build's llama-server reads
 * the POIs (and path traces) when a VLM stage is on. `assembleStandaloneMap` turns both into a
 * routable graph that `loadRoute` draws like a backend map and `route-sync.js` routes on.
 * Nothing is persisted: there is no RelateDB without the backend.
 */

import { appState } from "./state.js";
import { createPixelToGpsTransform } from "./coord-math.js";
import { sendHttpRequest } from "./http-client.js";
import { ANALYSIS_MAX_SIDE, analyzeMapImage } from "./map-analysis.js";
import { assembleStandaloneMap } from "./standalone-map.js";
import {
  DIRECT_VLM_TIMEOUT_MS,
  buildDirectVlmPrompt,
  buildDirectVlmRequestBody,
  extractChatCompletionText,
  normalizeDirectVlmPlan,
  parseVlmJsonReply,
} from "./vlm-direct.js";

/** Forget the standalone map (a backend map, a History map or a new scan replaces it). */
export function clearStandaloneMap() {
  appState.standaloneGraph = null;
  appState.standaloneReport = null;
}

/** Downscaled RGBA copy of the upload canvas for analysis (≤ `ANALYSIS_MAX_SIDE`). */
function readAnalysisPixels(uploadCanvas) {
  const scale = Math.min(1, ANALYSIS_MAX_SIDE / Math.max(uploadCanvas.width, uploadCanvas.height));
  const width = Math.max(1, Math.round(uploadCanvas.width * scale));
  const height = Math.max(1, Math.round(uploadCanvas.height * scale));
  const analysisCanvas = document.createElement("canvas");
  analysisCanvas.width = width;
  analysisCanvas.height = height;
  const context = analysisCanvas.getContext("2d", { willReadFrequently: true });
  context.imageSmoothingQuality = "high";
  context.drawImage(uploadCanvas, 0, 0, width, height);
  return { rgba: context.getImageData(0, 0, width, height).data, width, height };
}

function analyzeInWorker(rgba, width, height) {
  return new Promise((resolve, reject) => {
    let worker;
    try {
      worker = new Worker(new URL("./map-analysis-worker.js", import.meta.url), { type: "module" });
    } catch (workerError) {
      reject(workerError);
      return;
    }
    worker.onmessage = (messageEvent) => {
      worker.terminate();
      if (messageEvent.data && messageEvent.data.ok) resolve(messageEvent.data.analysis);
      else reject(new Error((messageEvent.data && messageEvent.data.message) || "map analysis failed"));
    };
    worker.onerror = (errorEvent) => {
      worker.terminate();
      reject(new Error(errorEvent.message || "map analysis worker failed"));
    };
    const buffer = rgba.buffer.slice(rgba.byteOffset, rgba.byteOffset + rgba.byteLength);
    worker.postMessage({ rgbaBuffer: buffer, width, height }, [buffer]);
  });
}

/** On-device analysis of the upload canvas, in a worker when possible, else on the main thread. */
async function analyzeUploadCanvas(uploadCanvas) {
  const { rgba, width, height } = readAnalysisPixels(uploadCanvas);
  if (typeof Worker === "function") {
    try {
      return await analyzeInWorker(rgba, width, height);
    } catch (workerError) {
      console.warn("[standalone] analysis worker unavailable, analysing on the main thread:", workerError.message || workerError);
    }
  }
  await new Promise((resolve) => setTimeout(resolve, 0));
  return analyzeMapImage(rgba, width, height);
}

/**
 * POIs / traces from the llama-server. Resolves `{ plan, latencyMs }`; rejects with an `Error`
 * naming the endpoint and the exact failure (transport, HTTP status, unusable reply).
 */
async function requestVlmPlan(scan, vlmStages, vlmEndpoint) {
  const prompt = buildDirectVlmPrompt(vlmStages);
  console.info("[vlm] POST " + vlmEndpoint.url + " (standalone, model " + vlmEndpoint.model + ")");
  let reply;
  try {
    reply = await sendHttpRequest({
      url: vlmEndpoint.url,
      method: "POST",
      jsonBody: buildDirectVlmRequestBody({ model: vlmEndpoint.model, prompt, imageDataUrl: scan.imageDataUrl }),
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
  return { plan: normalizeDirectVlmPlan(planValue, scan.imageWidth, scan.imageHeight), latencyMs: reply.latencyMs };
}

/**
 * Run one standalone transposition. `scan` carries `uploadCanvas` (upright, EXIF already applied),
 * `imageDataUrl`, `imageWidth`, `imageHeight` and the anchors in that pixel space. The VLM is asked
 * only when `vlmEndpoint.url` is set and a stage is on. Resolves `{ graph, summary, report,
 * vlmError, vlmLatencyMs, transform }` (the caller makes `graph` the active map); a VLM failure is
 * returned as `vlmError` (the on-device paths are still usable). Rejects when the anchors are
 * unusable or the analysis itself fails.
 */
export async function runStandaloneTranspose(scan, vlmStages, vlmEndpoint) {
  const transform = createPixelToGpsTransform(scan.anchor1Pixel, scan.anchor1Gps, scan.anchor2Pixel, scan.anchor2Gps);
  if (!transform) throw new Error("pins 1 and 2 are at the same photo position — move one of them");
  const wantsVlm = Boolean(vlmEndpoint.url && buildDirectVlmPrompt(vlmStages));
  const vlmRequest = wantsVlm
    ? requestVlmPlan(scan, vlmStages, vlmEndpoint).then(
        (result) => ({ ...result, error: null }),
        (vlmError) => ({ plan: null, latencyMs: null, error: vlmError.message || String(vlmError) }),
      )
    : Promise.resolve({ plan: null, latencyMs: null, error: null });
  const analysis = await analyzeUploadCanvas(scan.uploadCanvas);
  console.info(
    "[standalone] analysis " +
      analysis.width +
      "×" +
      analysis.height +
      ": " +
      (analysis.region ? "park region" : "no park region") +
      ", " +
      analysis.pathGraph.edges.length +
      " path edges (" +
      Math.round(analysis.connectedShare * 100) +
      "% connected), " +
      analysis.labelBoxes.length +
      " label boxes, ms " +
      JSON.stringify(analysis.timingsMs),
  );
  const vlmResult = await vlmRequest;
  if (vlmResult.error) console.error("[vlm] standalone VLM failed:", vlmResult.error);
  const assembled = assembleStandaloneMap({
    analysis,
    vlmPlan: vlmResult.plan,
    transform,
    uploadWidth: scan.imageWidth,
    uploadHeight: scan.imageHeight,
  });
  console.info("[standalone] map: " + JSON.stringify(assembled.summary) + " · " + JSON.stringify(assembled.report));
  return {
    graph: assembled.graph,
    summary: assembled.summary,
    report: assembled.report,
    vlmError: vlmResult.error,
    vlmLatencyMs: vlmResult.latencyMs,
    transform,
  };
}
