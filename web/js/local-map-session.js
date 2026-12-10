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
  listLocalMaps,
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
