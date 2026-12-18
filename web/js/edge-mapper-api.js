/**
 * Calls of the Edge Mapper tab to the TrailGraph backend (`/api/edge/...`, see
 * `src/server/edge_mapper_routes.rs`). Every function resolves the parsed JSON on success and
 * throws an `Error` whose message says what went wrong otherwise (the server's `error`, or why
 * the backend could not be reached).
 */

import { deleteJson, getJson, getLastBackendFailure, postJson, putJson, VLM_REQUEST_TIMEOUT_MS } from "./graph-api.js";

/** Photos can be large: uploads get more time than ordinary calls. */
const PHOTO_UPLOAD_TIMEOUT_MS = 120000;
/** OpenStreetMap and Overpass answer slowly at busy hours. */
const OSM_REQUEST_TIMEOUT_MS = 90000;

function unwrap(reply, action) {
  if (!reply) {
    const failure = getLastBackendFailure();
    throw new Error(action + ": the TrailGraph server is not reachable" + (failure ? " (" + failure.message + ")" : ""));
  }
  if (!reply.ok) {
    const message = (reply.json && reply.json.error) || "HTTP " + reply.status;
    throw new Error(action + ": " + message);
  }
  return reply.json;
}

function recordPath(recordId) {
  return "/api/edge/records/" + encodeURIComponent(recordId);
}

function trailPath(trailId) {
  return "/api/edge/trails/" + encodeURIComponent(trailId);
}

export async function fetchEdgeCatalog() {
  return unwrap(await getJson("/api/edge/catalog"), "Load the tag catalog");
}

export async function fetchEdgeSettings() {
  return unwrap(await getJson("/api/edge/settings"), "Load the languages");
}

export async function saveEdgeSettings(languages) {
  return unwrap(await putJson("/api/edge/settings", languages), "Save the languages");
}

export async function rankTags(body) {
  return unwrap(await postJson("/api/edge/tags/rank", body), "Rank tags");
}

export async function checkTags(tags) {
  return unwrap(await postJson("/api/edge/tags/check", { tags }), "Check tags");
}

export async function evaluateGpsQuality(gpsFix) {
  return unwrap(await postJson("/api/edge/gps-quality", gpsFix, 10000), "Check GPS quality");
}

export async function inferCapture(body) {
  return unwrap(await postJson("/api/edge/infer", body), "Suggest tags");
}

export async function fetchRecords() {
  return unwrap(await getJson("/api/edge/records"), "Load records").records || [];
}

export async function fetchRecord(recordId) {
  return unwrap(await getJson(recordPath(recordId)), "Load the record");
}

export async function createRecord(body) {
  return unwrap(await postJson("/api/edge/records", body, PHOTO_UPLOAD_TIMEOUT_MS), "Save the capture");
}

export async function updateRecord(recordId, changes) {
  return unwrap(await putJson(recordPath(recordId), changes), "Save the record");
}

export async function deleteRecord(recordId) {
  return unwrap(await deleteJson(recordPath(recordId)), "Remove the record");
}

export async function addRecordPhoto(recordId, photoUpload) {
  return unwrap(await postJson(recordPath(recordId) + "/photos", photoUpload, PHOTO_UPLOAD_TIMEOUT_MS), "Add the photo");
}

/** Same-origin path of a stored photo, for `getBackendAssetUrl`. */
export function recordPhotoPath(recordId, photoId) {
  return recordPath(recordId) + "/photos/" + encodeURIComponent(photoId);
}

export async function requestAiProposal(recordId, { mode = "enrich_merge", offline = false } = {}) {
  return unwrap(
    await postJson(recordPath(recordId) + "/ai-proposal", { mode, offline }, VLM_REQUEST_TIMEOUT_MS),
    "Ask for tag suggestions",
  );
}

export async function applyAiProposal(recordId, approvalBody) {
  return unwrap(await postJson(recordPath(recordId) + "/ai-apply", approvalBody), "Apply the suggestions");
}

export async function fetchTrails() {
  return unwrap(await getJson("/api/edge/trails"), "Load routes").trails || [];
}

export async function createTrail(body) {
  return unwrap(await postJson("/api/edge/trails", body), "Start the route");
}

export async function updateTrail(trailId, changes) {
  return unwrap(await putJson(trailPath(trailId), changes), "Save the route");
}

export async function deleteTrail(trailId) {
  return unwrap(await deleteJson(trailPath(trailId)), "Remove the route");
}

export async function appendTrailPoints(trailId, points) {
  return unwrap(await postJson(trailPath(trailId) + "/points", { points }), "Save route points");
}

export async function finishTrail(trailId) {
  return unwrap(await postJson(trailPath(trailId) + "/finish", {}), "Finish the route");
}

export async function guessTrailLocation(trailId, apply) {
  return unwrap(await postJson(trailPath(trailId) + "/guess-location", { apply }, OSM_REQUEST_TIMEOUT_MS), "Name the route");
}

export async function previewGpsImport(body) {
  return unwrap(await postJson("/api/edge/import/preview", body, 60000), "Read the GPS log");
}

export async function importGpsLog(body) {
  return unwrap(await postJson("/api/edge/import", body, 60000), "Import the GPS log");
}

export async function checkDuplicates(body) {
  return unwrap(await postJson("/api/edge/duplicates", body, OSM_REQUEST_TIMEOUT_MS), "Check OpenStreetMap");
}

export async function fetchNearbyPlaces(latitude, longitude, radiusMeters = 160) {
  const query = new URLSearchParams({ lat: String(latitude), lon: String(longitude), radius: String(radiusMeters) });
  return unwrap(await getJson("/api/edge/nearby?" + query.toString(), OSM_REQUEST_TIMEOUT_MS), "Load mapped places");
}

/** The export file's text (`GET /api/edge/export?...`). */
export async function fetchExportText(exportPath) {
  const reply = await getJson(exportPath, 60000);
  if (reply && reply.ok) return reply.text;
  unwrap(reply, "Export");
  return "";
}

export async function uploadToOsm(body) {
  return unwrap(await postJson("/api/edge/upload", body, 200000), "Upload to OpenStreetMap");
}

export async function fetchExplorerProfile() {
  return unwrap(await getJson("/api/edge/profile"), "Load the explorer profile");
}
