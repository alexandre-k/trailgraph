/**
 * Maps kept in this browser (IndexedDB), for the browser-storage site
 * (`RUNTIME_CONFIG.storage === "browser"`): every visitor has their own maps, the server keeps
 * none. A map is a scan made on the device (`standalone-transpose.js`): its graph in the plain
 * form of `serializeStandaloneGraph`, its photo as a Blob, and the two calibration pins that
 * place the photo on the satellite map.
 *
 * Two object stores, so History lists maps without reading photos:
 * - `maps`: the summary shown in History (`LocalMapSummary`), keyed by `id`;
 * - `payloads`: `{ id, graph, report, photo, overlay }`, read only when a map is opened.
 *
 * The pure helpers (ids, records, History items) are tested in Node; the IndexedDB calls run
 * only in a browser.
 */

export const LOCAL_MAPS_DATABASE_NAME = "trailgraph-local-maps";
export const LOCAL_MAPS_DATABASE_VERSION = 1;
const SUMMARY_STORE = "maps";
const PAYLOAD_STORE = "payloads";
/** Prefix of every map id made here, so a local map is never confused with a server map id. */
export const LOCAL_MAP_ID_PREFIX = "local-";

/** New map id: `local-<time base 36>-<random base 36>`. */
export function createLocalMapId(nowMs = Date.now(), randomValue = Math.random()) {
  return LOCAL_MAP_ID_PREFIX + nowMs.toString(36) + "-" + Math.floor(randomValue * 36 ** 6).toString(36).padStart(6, "0");
}

export function isLocalMapId(mapId) {
  return typeof mapId === "string" && mapId.startsWith(LOCAL_MAP_ID_PREFIX);
}

/**
 * Summary and payload records of one scanned map.
 * `scan` holds the overlay inputs (`displayAnchor1Pixel`, `anchor1Gps`, `displayAnchor2Pixel`,
 * `anchor2Gps`, `displayImageWidth`, `displayImageHeight`); `summary` is
 * `summarizeStandaloneGraph`'s output; `plainGraph` is `serializeStandaloneGraph`'s.
 */
export function buildLocalMapRecords({ id, title, createdAtMs, mapType = "auto", vlmStatus = "", plainGraph, report, summary, scan, photo }) {
  const center = scan.anchor1Gps && scan.anchor2Gps
    ? [(scan.anchor1Gps[0] + scan.anchor2Gps[0]) / 2, (scan.anchor1Gps[1] + scan.anchor2Gps[1]) / 2]
    : null;
  return {
    summary: {
      id,
      title: title || "Scan " + new Date(createdAtMs).toLocaleString(),
      createdAtMs,
      mapType,
      vlmStatus,
      nodeCount: plainGraph.nodes.length,
      poiCount: summary.poiCount,
      edgeCount: summary.edgeCount,
      lengthM: summary.lengthM,
      center,
    },
    payload: {
      id,
      graph: plainGraph,
      report: report || null,
      photo,
      overlay: {
        anchor1Pixel: [scan.displayAnchor1Pixel[0], scan.displayAnchor1Pixel[1]],
        anchor1Gps: [scan.anchor1Gps[0], scan.anchor1Gps[1]],
        anchor2Pixel: [scan.displayAnchor2Pixel[0], scan.displayAnchor2Pixel[1]],
        anchor2Gps: [scan.anchor2Gps[0], scan.anchor2Gps[1]],
        imageWidth: scan.displayImageWidth,
        imageHeight: scan.displayImageHeight,
      },
    },
  };
}

/** History list entry (the shape `renderHistoryList` draws) of a stored summary. */
export function localMapToHistoryItem(summary) {
  return {
    id: summary.id,
    title: summary.title,
    timestamp: summary.createdAtMs,
    nodeCount: summary.nodeCount,
    poiCount: summary.poiCount,
    edgeCount: summary.edgeCount,
    mapType: summary.mapType || "auto",
    vlmStatus: summary.vlmStatus || "on-device",
    center: summary.center || null,
    storedInBrowser: true,
  };
}

/** Newest first, like the server's History. */
export function sortLocalMapSummaries(summaries) {
  return summaries.slice().sort((left, right) => right.createdAtMs - left.createdAtMs);
}

/** Path of the browser-storage site's `.rl` builder (`src/server/browser_site.rs`). */
export const RL_EXPORT_PATH = "/api/rl-export";

/** Photo bytes per `btoa` call: small enough for `String.fromCharCode.apply`. */
const PHOTO_ENCODE_CHUNK_BYTES = 0x8000;

/** A photo Blob as `{ mime, base64 }`, the form a `.rl` export carries it in. */
export async function encodePhotoBlob(photoBlob) {
  const photoBytes = new Uint8Array(await photoBlob.arrayBuffer());
  let binaryText = "";
  for (let offset = 0; offset < photoBytes.length; offset += PHOTO_ENCODE_CHUNK_BYTES) {
    binaryText += String.fromCharCode.apply(null, photoBytes.subarray(offset, offset + PHOTO_ENCODE_CHUNK_BYTES));
  }
  return { mime: photoBlob.type || "image/jpeg", base64: btoa(binaryText) };
}

/** The Blob of an encoded photo (`{ mime, base64 }`), or null when there is none or it is unreadable. */
export function decodeEncodedPhoto(encodedPhoto) {
  if (!encodedPhoto || typeof encodedPhoto.base64 !== "string" || !encodedPhoto.base64) return null;
  let binaryText;
  try {
    binaryText = atob(encodedPhoto.base64);
  } catch {
    return null;
  }
  const photoBytes = new Uint8Array(binaryText.length);
  for (let index = 0; index < binaryText.length; index += 1) photoBytes[index] = binaryText.charCodeAt(index);
  const mime = typeof encodedPhoto.mime === "string" && encodedPhoto.mime.startsWith("image/") ? encodedPhoto.mime : "image/jpeg";
  return new Blob([photoBytes], { type: mime });
}

/**
 * Request body for `POST /api/rl-export` from stored maps (`{ summary, payload }` pairs): graph,
 * pins and size, plus each map's photo from `encodedPhotosById` (a Map of map id to
 * `{ mime, base64 }`, see `encodePhotoBlob`). The server turns it into a fresh `trailgraph.rl`.
 */
export function buildBrowserDatabaseExport(storedMaps, encodedPhotosById = new Map()) {
  return {
    maps: storedMaps.map(({ summary, payload }) => ({
      id: summary.id,
      name: summary.title,
      map_type: summary.mapType || "auto",
      vlm_status: summary.vlmStatus || "on-device",
      created_at_ms: summary.createdAtMs,
      image_width: payload.overlay.imageWidth,
      image_height: payload.overlay.imageHeight,
      anchor1_px: payload.overlay.anchor1Pixel,
      anchor1_gps: payload.overlay.anchor1Gps,
      anchor2_px: payload.overlay.anchor2Pixel,
      anchor2_gps: payload.overlay.anchor2Gps,
      graph: payload.graph,
      ...(encodedPhotosById.has(summary.id) ? { photo: encodedPhotosById.get(summary.id) } : {}),
    })),
  };
}

/** Path of the browser-storage site's `.rl` reader (`src/server/browser_site.rs`). */
export const RL_IMPORT_PATH = "/api/rl-import";

/**
 * Split the maps of `POST /api/rl-import` into those to store and the ids already stored here
 * (`storedIds`, a Set): an import never replaces a map, so importing a file twice adds nothing.
 */
export function planLocalMapImport(browserMaps, storedIds) {
  const toStore = [];
  const alreadyStoredIds = [];
  const seenIds = new Set();
  for (const browserMap of browserMaps || []) {
    if (!browserMap || !isLocalMapId(browserMap.id) || !browserMap.graph) continue;
    if (storedIds.has(browserMap.id) || seenIds.has(browserMap.id)) {
      alreadyStoredIds.push(browserMap.id);
      continue;
    }
    seenIds.add(browserMap.id);
    toStore.push(browserMap);
  }
  return { toStore, alreadyStoredIds };
}

/**
 * Stored records of one map from `POST /api/rl-import`, with its photo when the file carries one
 * (`photo: { mime, base64 }`); a map without one opens on the satellite view. `summary` is
 * `summarizeStandaloneGraph` of its restored graph.
 */
export function buildImportedLocalMapRecords(browserMap, summary) {
  return buildLocalMapRecords({
    id: browserMap.id,
    title: browserMap.name,
    createdAtMs: Number.isFinite(browserMap.created_at_ms) && browserMap.created_at_ms > 0 ? browserMap.created_at_ms : Date.now(),
    mapType: browserMap.map_type || "auto",
    vlmStatus: browserMap.vlm_status || "on-device",
    plainGraph: browserMap.graph,
    report: null,
    summary,
    scan: {
      displayAnchor1Pixel: browserMap.anchor1_px,
      anchor1Gps: browserMap.anchor1_gps,
      displayAnchor2Pixel: browserMap.anchor2_px,
      anchor2Gps: browserMap.anchor2_gps,
      displayImageWidth: browserMap.image_width,
      displayImageHeight: browserMap.image_height,
    },
    photo: decodeEncodedPhoto(browserMap.photo),
  });
}

/** Status text of a browser import: `{ addedIds, alreadyStoredIds, skipped, withoutPhotoCount }`. */
export function describeLocalMapImport({ addedIds = [], alreadyStoredIds = [], skipped = [], withoutPhotoCount = 0 }) {
  const plural = (count, word) => count + " " + word + (count === 1 ? "" : "s");
  const parts = [addedIds.length ? "Imported " + plural(addedIds.length, "map") : "No new maps"];
  if (alreadyStoredIds.length) parts.push(alreadyStoredIds.length + " already in this browser");
  if (skipped.length) parts.push(skipped.length + " skipped: " + skipped[0]);
  if (withoutPhotoCount) parts.push(withoutPhotoCount + " without a photo in the file");
  return parts.join(" · ");
}

let openDatabasePromise = null;

function requestToPromise(request) {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error || new Error("IndexedDB request failed"));
  });
}

function transactionDone(transaction) {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error || new Error("IndexedDB transaction failed"));
    transaction.onabort = () => reject(transaction.error || new Error("IndexedDB transaction aborted"));
  });
}

/** True when this browser can keep maps (IndexedDB present; private modes may still refuse). */
export function browserStorageAvailable() {
  return typeof indexedDB !== "undefined" && indexedDB !== null;
}

function openLocalMapsDatabase() {
  if (openDatabasePromise) return openDatabasePromise;
  if (!browserStorageAvailable()) return Promise.reject(new Error("this browser cannot store maps (no IndexedDB)"));
  openDatabasePromise = new Promise((resolve, reject) => {
    const request = indexedDB.open(LOCAL_MAPS_DATABASE_NAME, LOCAL_MAPS_DATABASE_VERSION);
    request.onupgradeneeded = () => {
      const database = request.result;
      if (!database.objectStoreNames.contains(SUMMARY_STORE)) database.createObjectStore(SUMMARY_STORE, { keyPath: "id" });
      if (!database.objectStoreNames.contains(PAYLOAD_STORE)) database.createObjectStore(PAYLOAD_STORE, { keyPath: "id" });
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error || new Error("cannot open the map storage"));
    request.onblocked = () => reject(new Error("map storage is blocked by another TrailGraph tab"));
  });
  // A failed open (private mode, quota) is retried next time.
  openDatabasePromise.catch(() => {
    openDatabasePromise = null;
  });
  return openDatabasePromise;
}

/** Ask the browser not to evict the maps under storage pressure (best effort, no prompt in most browsers). */
export async function requestPersistentStorage() {
  try {
    if (navigator.storage && navigator.storage.persist) return await navigator.storage.persist();
  } catch {
    // Not supported: the maps are kept anyway, only eviction under pressure is possible.
  }
  return false;
}

/** Store one map (both records in one transaction). */
export async function saveLocalMap({ summary, payload }) {
  const database = await openLocalMapsDatabase();
  const transaction = database.transaction([SUMMARY_STORE, PAYLOAD_STORE], "readwrite");
  transaction.objectStore(SUMMARY_STORE).put(summary);
  transaction.objectStore(PAYLOAD_STORE).put(payload);
  await transactionDone(transaction);
}

/** Every stored map's summary, newest first. */
export async function listLocalMaps() {
  const database = await openLocalMapsDatabase();
  const transaction = database.transaction(SUMMARY_STORE, "readonly");
  const summaries = await requestToPromise(transaction.objectStore(SUMMARY_STORE).getAll());
  return sortLocalMapSummaries(summaries || []);
}

/** `{ summary, payload }` of one map, or `null` when it is not stored. */
export async function loadLocalMap(mapId) {
  const database = await openLocalMapsDatabase();
  const transaction = database.transaction([SUMMARY_STORE, PAYLOAD_STORE], "readonly");
  const [summary, payload] = await Promise.all([
    requestToPromise(transaction.objectStore(SUMMARY_STORE).get(mapId)),
    requestToPromise(transaction.objectStore(PAYLOAD_STORE).get(mapId)),
  ]);
  return summary && payload ? { summary, payload } : null;
}

/** Every stored map as `{ summary, payload }`, newest first. */
export async function loadAllLocalMaps() {
  const database = await openLocalMapsDatabase();
  const transaction = database.transaction([SUMMARY_STORE, PAYLOAD_STORE], "readonly");
  const [summaries, payloads] = await Promise.all([
    requestToPromise(transaction.objectStore(SUMMARY_STORE).getAll()),
    requestToPromise(transaction.objectStore(PAYLOAD_STORE).getAll()),
  ]);
  const payloadById = new Map((payloads || []).map((payload) => [payload.id, payload]));
  return sortLocalMapSummaries(summaries || [])
    .filter((summary) => payloadById.has(summary.id))
    .map((summary) => ({ summary, payload: payloadById.get(summary.id) }));
}

/** Delete the given maps; unknown ids are ignored. */
export async function deleteLocalMaps(mapIds) {
  const database = await openLocalMapsDatabase();
  const transaction = database.transaction([SUMMARY_STORE, PAYLOAD_STORE], "readwrite");
  for (const mapId of mapIds) {
    transaction.objectStore(SUMMARY_STORE).delete(mapId);
    transaction.objectStore(PAYLOAD_STORE).delete(mapId);
  }
  await transactionDone(transaction);
}

/** Delete every stored map. */
export async function clearLocalMaps() {
  const database = await openLocalMapsDatabase();
  const transaction = database.transaction([SUMMARY_STORE, PAYLOAD_STORE], "readwrite");
  transaction.objectStore(SUMMARY_STORE).clear();
  transaction.objectStore(PAYLOAD_STORE).clear();
  await transactionDone(transaction);
}
