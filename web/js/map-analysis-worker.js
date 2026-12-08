/**
 * Module worker for `analyzeMapImage` (standalone scans), so region detection, walkway
 * extraction and vectorization (a few seconds on a phone) never freeze the map or the progress
 * text. Message in: `{ rgbaBuffer, width, height }` (the buffer is transferred). Message out:
 * `{ ok: true, analysis }` or `{ ok: false, message }`.
 */

import { analyzeMapImage } from "./map-analysis.js";

self.onmessage = (messageEvent) => {
  const { rgbaBuffer, width, height } = messageEvent.data || {};
  try {
    const analysis = analyzeMapImage(new Uint8ClampedArray(rgbaBuffer), width, height);
    const transferList = analysis.region ? [analysis.region.labelArea.buffer] : [];
    self.postMessage({ ok: true, analysis }, transferList);
  } catch (analysisError) {
    self.postMessage({ ok: false, message: analysisError && analysisError.message ? analysisError.message : String(analysisError) });
  }
};
