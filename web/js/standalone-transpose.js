/**
 * Standalone transposition (Android app without a reachable TrailGraph backend): the scan runs on
 * the device, in the backend's order (`plan_map_pois` in `src/lib.rs`):
 *
 * 1. The upload image is analysed in a module worker (`map-analysis-worker.js`): park region mask,
 *    walkway extraction, path graph and, on park maps, the label text boxes.
 * 2. POIs, with `VLM POI Detection` on: on a park map the build's llama-server reads the label
 *    boxes in numbered 6-row strips (`label-strips.js`) and each read label becomes a POI at its
 *    box; otherwise, or when no strip gives a label, one whole-image prompt is used (`vlm-direct.js`).
 *    With only `VLM Path Extraction` on, the whole-image prompt asks for path traces.
 * 3. `assembleStandaloneMap` turns both into a routable graph that `loadRoute` draws like a
 *    backend map and `route-sync.js` routes on. Nothing is persisted (no RelateDB without the backend).
 */

import { appState } from "./state.js";
import { createPixelToGpsTransform } from "./coord-math.js";
import { sendHttpRequest } from "./http-client.js";
import { ANALYSIS_MAX_SIDE, analyzeMapImage } from "./map-analysis.js";
import {
  buildLabelStripPrompt,
  estimateBoxCharacters,
  labelReadingsToPois,
  parseLabelStripReply,
  planLabelStrips,
  ROW_NUMBER_WIDTH,
} from "./label-strips.js";
import { assembleStandaloneMap } from "./standalone-map.js";
import {
  COORDINATE_SPACES,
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

/** RGBA of `sourceCanvas` drawn at most `maxSide` px on its longest side. */
function readCanvasPixels(sourceCanvas, maxSide) {
  const scale = Math.min(1, maxSide / Math.max(sourceCanvas.width, sourceCanvas.height));
  const width = Math.max(1, Math.round(sourceCanvas.width * scale));
  const height = Math.max(1, Math.round(sourceCanvas.height * scale));
  const targetCanvas = document.createElement("canvas");
  targetCanvas.width = width;
  targetCanvas.height = height;
  const context = targetCanvas.getContext("2d", { willReadFrequently: true });
  context.imageSmoothingQuality = "high";
  context.drawImage(sourceCanvas, 0, 0, width, height);
  return { rgba: context.getImageData(0, 0, width, height).data, width, height };
}

function analyzeInWorker(analysisPixels, labelPixels) {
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
    const copyBuffer = (rgba) => rgba.buffer.slice(rgba.byteOffset, rgba.byteOffset + rgba.byteLength);
    const rgbaBuffer = copyBuffer(analysisPixels.rgba);
    const labelRgbaBuffer = copyBuffer(labelPixels.rgba);
    worker.postMessage(
      {
        rgbaBuffer,
        width: analysisPixels.width,
        height: analysisPixels.height,
        labelRgbaBuffer,
        labelWidth: labelPixels.width,
        labelHeight: labelPixels.height,
      },
      [rgbaBuffer, labelRgbaBuffer],
    );
  });
}

/**
 * On-device analysis of the upload canvas (≤ 2048 px, also the label image), in a worker when
 * possible, else on the main thread.
 */
async function analyzeUploadCanvas(uploadCanvas) {
  const analysisPixels = readCanvasPixels(uploadCanvas, ANALYSIS_MAX_SIDE);
  const labelPixels = readCanvasPixels(uploadCanvas, Math.max(uploadCanvas.width, uploadCanvas.height));
  if (typeof Worker === "function") {
    try {
      return await analyzeInWorker(analysisPixels, labelPixels);
    } catch (workerError) {
      console.warn("[standalone] analysis worker unavailable, analysing on the main thread:", workerError.message || workerError);
    }
  }
  await new Promise((resolve) => setTimeout(resolve, 0));
  return analyzeMapImage(analysisPixels.rgba, analysisPixels.width, analysisPixels.height, labelPixels);
}

/**
 * One chat completion with an image; resolves the assistant text. Rejects with an `Error` naming
 * the endpoint and the exact failure (transport, HTTP status).
 */
async function postVlmChat(imageDataUrl, prompt, vlmEndpoint) {
  console.info("[vlm] POST " + vlmEndpoint.url + " (standalone, model " + vlmEndpoint.model + ")");
  let reply;
  try {
    reply = await sendHttpRequest({
      url: vlmEndpoint.url,
      method: "POST",
      jsonBody: buildDirectVlmRequestBody({ model: vlmEndpoint.model, prompt, imageDataUrl }),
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
  return extractChatCompletionText(reply.json);
}

/** Whole-image plan (POIs and/or path traces + `map_bbox`), normalized to UV. */
async function requestWholeImagePlan(scan, vlmStages, vlmEndpoint) {
  const replyText = await postVlmChat(scan.imageDataUrl, buildDirectVlmPrompt(vlmStages), vlmEndpoint);
  const planValue = parseVlmJsonReply(replyText);
  if (!planValue) {
    console.error("[vlm] unparseable standalone reply", replyText);
    throw new Error("VLM at " + vlmEndpoint.url + " replied without usable JSON (" + (replyText ? replyText.slice(0, 120) : "empty reply") + ")");
  }
  return { ...normalizeDirectVlmPlan(planValue, scan.imageWidth, scan.imageHeight), poiSource: "whole_image" };
}

/** PNG of one label strip: numbered rows of enlarged label crops (`build_label_strips`). */
function renderLabelStrip(sourceCanvas, strip) {
  const stripCanvas = document.createElement("canvas");
  stripCanvas.width = strip.width;
  stripCanvas.height = strip.height;
  const context = stripCanvas.getContext("2d");
  context.fillStyle = "#FFFFFF";
  context.fillRect(0, 0, strip.width, strip.height);
  context.imageSmoothingQuality = "high";
  for (const row of strip.rows) {
    context.fillStyle = "#000000";
    context.fillRect(0, row.top, strip.width, 2);
    context.fillStyle = "#DC0000";
    context.font = "bold 52px sans-serif";
    context.textBaseline = "top";
    context.fillText(String(row.rowNumber), 10, row.top + 26, ROW_NUMBER_WIDTH - 14);
    if (row.crop.width > 0 && row.crop.height > 0) {
      context.drawImage(
        sourceCanvas,
        row.crop.x,
        row.crop.y,
        row.crop.width,
        row.crop.height,
        row.target.x,
        row.target.y,
        row.target.width,
        row.target.height,
      );
    }
  }
  return stripCanvas.toDataURL("image/png");
}

/**
 * Read the park map's label boxes strip by strip (`read_prepared_labels`). Resolves `{ pois,
 * boxesDetected, stripsSent, stripsFailed, firstError }`; a failed strip is counted and skipped.
 */
async function readLabelStrips(scan, analysis, vlmEndpoint, onProgress) {
  const boxes = analysis.labelTextBoxes;
  const strips = planLabelStrips(boxes, analysis.labelImageWidth, analysis.labelImageHeight);
  const stripReadings = [];
  let stripsFailed = 0;
  let firstError = null;
  for (let stripIndex = 0; stripIndex < strips.length; stripIndex += 1) {
    const strip = strips[stripIndex];
    onProgress("reading map labels via VLM: strip " + (stripIndex + 1) + " of " + strips.length + " (" + boxes.length + " labels)");
    try {
      const replyText = await postVlmChat(renderLabelStrip(scan.uploadCanvas, strip), buildLabelStripPrompt(strip.rows.length), vlmEndpoint);
      const readings = parseLabelStripReply(
        replyText,
        strip.boxIndices.map((boxIndex) => estimateBoxCharacters(boxes[boxIndex])),
      );
      stripReadings.push({ boxIndices: strip.boxIndices, readings });
    } catch (stripError) {
      stripsFailed += 1;
      firstError = firstError || (stripError && stripError.message) || String(stripError);
      console.error("[vlm] label strip " + (stripIndex + 1) + " failed:", firstError);
    }
  }
  return {
    pois: labelReadingsToPois(stripReadings, boxes, analysis.labelImageWidth, analysis.labelImageHeight),
    boxesDetected: boxes.length,
    stripsSent: strips.length,
    stripsFailed,
    firstError,
  };
}

/**
 * POIs and traces from the llama-server, the backend's way: label strips on park maps (POI stage
 * on), the whole-image prompt otherwise or when no strip produced a label. Resolves `{ plan,
 * error }`; `error` names the endpoint and failure when no usable reply came back.
 */
async function requestVlmPlan(scan, analysis, vlmStages, vlmEndpoint, onProgress) {
  let labelNote = "";
  if (vlmStages.pois && analysis.region && analysis.labelTextBoxes.length) {
    const labels = await readLabelStrips(scan, analysis, vlmEndpoint, onProgress);
    console.info(
      "[vlm] label strips: read " + labels.pois.length + " of " + labels.boxesDetected + " labels in " + labels.stripsSent + " strips" +
        (labels.stripsFailed ? ", " + labels.stripsFailed + " failed (" + labels.firstError + ")" : ""),
    );
    if (labels.pois.length) {
      return {
        plan: {
          pois: labels.pois,
          paths: [],
          mapBbox: null,
          coordinateSpace: COORDINATE_SPACES.UNIT,
          poiSource: "label_strips",
          labelsDetected: labels.boxesDetected,
          stripsSent: labels.stripsSent,
          stripsFailed: labels.stripsFailed,
        },
        error: labels.stripsFailed ? labels.stripsFailed + " of " + labels.stripsSent + " label strips failed: " + labels.firstError : null,
      };
    }
    labelNote = labels.stripsFailed === labels.stripsSent ? "label strips failed (" + labels.firstError + ")" : "no legible labels";
    console.warn("[vlm] " + labelNote + "; falling back to the whole-image prompt");
  }
  onProgress("asking the VLM about the whole map");
  try {
    return { plan: await requestWholeImagePlan(scan, vlmStages, vlmEndpoint), error: null };
  } catch (vlmError) {
    const message = (vlmError && vlmError.message) || String(vlmError);
    return { plan: null, error: labelNote ? labelNote + "; " + message : message };
  }
}

/**
 * Run one standalone transposition. `scan` carries `uploadCanvas` (upright, EXIF already applied),
 * `imageDataUrl`, `imageWidth`, `imageHeight` and the anchors in that pixel space. The VLM is asked
 * only when `vlmEndpoint.url` is set and a stage is on; `onProgress(text)` reports each step.
 * Resolves `{ graph, summary, report, vlmError, transform }` (the caller makes `graph` the active
 * map); a VLM failure is returned as `vlmError` (the on-device paths are still usable). Rejects
 * when the anchors are unusable or the analysis itself fails.
 */
export async function runStandaloneTranspose(scan, vlmStages, vlmEndpoint, onProgress = () => {}) {
  const transform = createPixelToGpsTransform(scan.anchor1Pixel, scan.anchor1Gps, scan.anchor2Pixel, scan.anchor2Gps);
  if (!transform) throw new Error("pins 1 and 2 are at the same photo position — move one of them");
  onProgress("analysing the map on this device");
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
      analysis.labelTextBoxes.length +
      " label text boxes, ms " +
      JSON.stringify(analysis.timingsMs),
  );
  const wantsVlm = Boolean(vlmEndpoint.url && buildDirectVlmPrompt(vlmStages));
  const vlmResult = wantsVlm ? await requestVlmPlan(scan, analysis, vlmStages, vlmEndpoint, onProgress) : { plan: null, error: null };
  if (vlmResult.error) console.error("[vlm] standalone VLM problem:", vlmResult.error);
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
    transform,
  };
}
