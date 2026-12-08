/**
 * Module worker for `analyzeMapImage` (standalone scans), so region detection, walkway
 * extraction, vectorization and label detection (a few seconds on a phone) never freeze the map or
 * the progress text. Message in: `{ rgbaBuffer, width, height, labelRgbaBuffer, labelWidth,
 * labelHeight }` (buffers transferred; the label image is optional). Message out:
 * `{ ok: true, analysis }` or `{ ok: false, message }`.
 */

import { analyzeMapImage } from "./map-analysis.js";

self.onmessage = (messageEvent) => {
  const { rgbaBuffer, width, height, labelRgbaBuffer, labelWidth, labelHeight } = messageEvent.data || {};
  try {
    const labelImage = labelRgbaBuffer ? { rgba: new Uint8ClampedArray(labelRgbaBuffer), width: labelWidth, height: labelHeight } : null;
    const analysis = analyzeMapImage(new Uint8ClampedArray(rgbaBuffer), width, height, labelImage);
    const transferList = analysis.region ? [analysis.region.labelArea.buffer] : [];
    self.postMessage({ ok: true, analysis }, transferList);
  } catch (analysisError) {
    self.postMessage({ ok: false, message: analysisError && analysisError.message ? analysisError.message : String(analysisError) });
  }
};
