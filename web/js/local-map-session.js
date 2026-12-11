/**
 * Glue between the maps kept in this browser (`local-maps.js`) and the page: save a finished
 * on-device scan, list maps for History, open one (graph, photo overlay, routing), delete them.
 * Used only on the browser-storage site (`isBrowserStorageMode()`).
 */

import { appState } from "./state.js";
import { loadRoute, clearCypherHighlightLayer } from "./graph-api.js";
import { clearRouteDestination } from "./route-sync.js";
import { MAP_CHANGING_EVENT } from "./smart-search.js";
import { hasRealUserPosition, map, setUserPosition, showPhotoOverlay, USER_POSITION_SOURCES } from "./map-view.js";
import { restoreStandaloneGraph, serializeStandaloneGraph, summarizeStandaloneGraph } from "./standalone-graph.js";
import {
  buildLocalMapRecords,
  clearLocalMaps,
  createLocalMapId,
  deleteLocalMaps,
  RL_EXPORT_PATH,
  RL_IMPORT_PATH,
  buildBrowserDatabaseExport,
  buildImportedLocalMapRecords,
  encodePhotoBlob,
  planLocalMapImport,
  listLocalMaps,
  loadAllLocalMaps,
  loadLocalMap,
  localMapToHistoryItem,
  requestPersistentStorage,
  saveLocalMap,
} from "./local-maps.js";

/** Object URL of the photo on screen, revoked when another map opens. */
let activePhotoObjectUrl = null;

function replaceActivePhotoObjectUrl(nextUrl) {
  if (activePhotoObjectUrl) URL.revokeObjectURL(activePhotoObjectUrl);
  activePhotoObjectUrl = nextUrl;
}

/** The photo behind a `data:` or `blob:` URL, as a Blob. */
async function photoBlobFromUrl(photoUrl) {
  const response = await fetch(photoUrl);
  if (!response.ok) throw new Error("cannot read the photo (" + response.status + ")");
  return response.blob();
}

/**
 * Keep a finished on-device scan in this browser and make it the active History map.
 * Resolves the History item. Rejects when the browser refuses to store it (quota, private mode).
 */
export async function saveStandaloneScanInBrowser(scan, result, { vlmStatus = "on-device" } = {}) {
  const createdAtMs = Date.now();
  const mapId = createLocalMapId(createdAtMs);
  const photo = await photoBlobFromUrl(scan.displayImageUrl);
  const records = buildLocalMapRecords({
    id: mapId,
    title: scan.title,
    createdAtMs,
    mapType: scan.mapType && scan.mapType !== "auto" ? scan.mapType : "auto",
    vlmStatus,
    plainGraph: serializeStandaloneGraph(result.graph),
    report: result.report,
    summary: result.summary || summarizeStandaloneGraph(result.graph),
    scan,
    photo,
  });
  await saveLocalMap(records);
  requestPersistentStorage();
  appState.activeHistoryId = mapId;
  const historyItem = localMapToHistoryItem(records.summary);
  appState.mapHistory = [historyItem].concat((appState.mapHistory || []).filter((entry) => entry.id !== mapId));
  return historyItem;
}

/** Reload History (`appState.mapHistory`) from this browser's maps. */
export async function refreshLocalHistory() {
  const summaries = await listLocalMaps();
  appState.mapHistory = summaries.map(localMapToHistoryItem);
  return appState.mapHistory;
}

/**
 * Open a stored map: its graph becomes the active on-device graph (routing, Smart Search), its
 * photo is placed on the map by the two calibration pins. Resolves false when it is gone.
 */
export async function openLocalMap(mapId) {
  const stored = await loadLocalMap(mapId);
  if (!stored) return false;
  const graph = restoreStandaloneGraph(stored.payload.graph);
  clearRouteDestination();
  window.dispatchEvent(new CustomEvent(MAP_CHANGING_EVENT));
  appState.standaloneGraph = graph;
  appState.standaloneReport = stored.payload.report;
  appState.activeHistoryId = mapId;
  appState.activeMapDetail = null;
  appState.selectedStartId = "";
  clearCypherHighlightLayer();
  const overlay = stored.payload.overlay;
  if (stored.payload.photo) {
    const photoUrl = URL.createObjectURL(stored.payload.photo);
    replaceActivePhotoObjectUrl(photoUrl);
    showPhotoOverlay(
      photoUrl,
      overlay.anchor1Pixel,
      overlay.anchor1Gps,
      overlay.anchor2Pixel,
      overlay.anchor2Gps,
      overlay.imageWidth,
      overlay.imageHeight,
    );
  } else if (stored.summary.center) {
    map.setView(stored.summary.center, 16);
  }
  if (!hasRealUserPosition()) setUserPosition(overlay.anchor1Gps, USER_POSITION_SOURCES.MAP_CENTER);
  await loadRoute();
  return true;
}

/** Delete maps from this browser; when the open map is one of them, it is closed. */
export async function deleteLocalHistoryMaps(mapIds) {
  await deleteLocalMaps(mapIds);
  appState.mapHistory = (appState.mapHistory || []).filter((entry) => !mapIds.includes(entry.id));
  if (mapIds.includes(appState.activeHistoryId)) closeActiveLocalMap();
}

/** Delete every map kept in this browser and close the open one. */
export async function clearLocalHistory() {
  await clearLocalMaps();
  appState.mapHistory = [];
  closeActiveLocalMap();
}

/** Close the open stored map (empty map, nothing drawn). */
export function closeActiveLocalMap() {
  window.dispatchEvent(new CustomEvent(MAP_CHANGING_EVENT));
  appState.standaloneGraph = null;
  appState.standaloneReport = null;
  appState.activeHistoryId = null;
  replaceActivePhotoObjectUrl(null);
}

/**
 * Download every map kept in this browser as one RelateDB file (`trailgraph.rl`), photos
 * included. The site builds it from the maps sent here, in a private temporary directory, and
 * keeps nothing.
 * Resolves `{ mapCount, byteCount }`; rejects with the reason when there is nothing to export
 * or the site refuses.
 */
export async function downloadBrowserDatabase() {
  const storedMaps = await loadAllLocalMaps();
  if (!storedMaps.length) throw new Error("no maps in this browser yet");
  const response = await fetch(RL_EXPORT_PATH, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(buildBrowserDatabaseExport(storedMaps, await encodeStoredPhotos(storedMaps))),
  });
  if (!response.ok) throw new Error(await describeSiteRefusal("export", response));
  const databaseBlob = await response.blob();
  const downloadUrl = URL.createObjectURL(databaseBlob);
  const link = document.createElement("a");
  link.href = downloadUrl;
  link.download = "trailgraph.rl";
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(downloadUrl), 60_000);
  return { mapCount: storedMaps.length, byteCount: databaseBlob.size };
}

/** Map id → `{ mime, base64 }` of every stored map that has a photo. */
async function encodeStoredPhotos(storedMaps) {
  const encodedPhotosById = new Map();
  for (const { summary, payload } of storedMaps) {
    if (payload.photo instanceof Blob && payload.photo.size > 0) encodedPhotosById.set(summary.id, await encodePhotoBlob(payload.photo));
  }
  return encodedPhotosById;
}

/**
 * The open map as `POST /api/rl-cypher` takes it (`buildBrowserDatabaseExport`'s shape, no
 * photo): its stored pins and size with the graph on screen. Rejects when no stored map is open.
 */
export async function buildOpenLocalMapForQuery() {
  const mapId = appState.activeHistoryId;
  if (!mapId || !appState.standaloneGraph) throw new Error("Open a map from History to query it");
  const stored = await loadLocalMap(mapId);
  if (!stored) throw new Error("The open map is no longer in this browser");
  const openMap = { summary: stored.summary, payload: { ...stored.payload, graph: serializeStandaloneGraph(appState.standaloneGraph) } };
  return buildBrowserDatabaseExport([openMap]).maps[0];
}

/** `"<action> failed (HTTP 422: reason)"` from a refused site reply (`{ error: { message } }`). */
async function describeSiteRefusal(action, response) {
  const replyText = await response.text().catch(() => "");
  // A proxy's error page (HTML) says nothing useful in one line: the site itself did not answer,
  // most often because it ran out of memory on a large file.
  let message = /^\s*</.test(replyText) ? "the site did not answer; it may be short of memory for a file this large" : replyText.slice(0, 200);
  try {
    const replyJson = JSON.parse(replyText);
    message = (replyJson.error && (replyJson.error.message || replyJson.error)) || message;
  } catch {
    // Not JSON: keep the text.
  }
  return action + " failed (HTTP " + response.status + (message ? ": " + message : "") + ")";
}

/**
 * Add the maps of a `.rl` file (a `File`) to this browser. The site reads it in memory and sends
 * back its maps (`POST /api/rl-import`, nothing is kept); maps already stored here are left as
 * they are, so importing the same file twice adds nothing. Photos in the file are stored with
 * their maps. Resolves `{ addedIds, alreadyStoredIds, skipped, withoutPhotoCount }`; rejects
 * with the reason when the site refuses the file.
 */
export async function importBrowserDatabaseFile(file) {
  const response = await fetch(RL_IMPORT_PATH, {
    method: "POST",
    headers: { "Content-Type": "application/octet-stream" },
    body: file,
  });
  if (!response.ok) throw new Error(await describeSiteRefusal("import", response));
  const reply = await response.json();
  const storedIds = new Set((await listLocalMaps()).map((summary) => summary.id));
  const { toStore, alreadyStoredIds } = planLocalMapImport(reply.maps, storedIds);
  let withoutPhotoCount = 0;
  for (const browserMap of toStore) {
    const summary = summarizeStandaloneGraph(restoreStandaloneGraph(browserMap.graph));
    const records = buildImportedLocalMapRecords(browserMap, summary);
    if (!records.payload.photo) withoutPhotoCount += 1;
    await saveLocalMap(records);
  }
  if (toStore.length) requestPersistentStorage();
  return { addedIds: toStore.map((browserMap) => browserMap.id), alreadyStoredIds, skipped: reply.skipped || [], withoutPhotoCount };
}
