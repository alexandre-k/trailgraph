/**
 * Satellite tiles kept on the device (IndexedDB), so the satellite view of the places you were
 * still shows with no network (see cached-tile-layer.js for how the map uses it).
 *
 * Every tile the map downloads is stored, keyed by its URL, replacing the copy stored before,
 * so the cache holds the latest download of each tile. When the cache passes
 * `TILE_CACHE_MAX_BYTES` or `TILE_CACHE_MAX_TILES`, the tiles shown least recently go first:
 * the region you were in last stays.
 *
 * Two object stores, so eviction reads small records and never the images:
 * - `tiles`: `{ url, blob, storedAtMs }`;
 * - `tileUsage`: `{ url, lastUsedAtMs, byteLength }`.
 *
 * The pure helpers are tested in Node; the IndexedDB calls run only in a browser.
 */

export const TILE_CACHE_DATABASE_NAME = "trailgraph-tile-cache";
export const TILE_CACHE_DATABASE_VERSION = 1;
const TILE_STORE = "tiles";
const USAGE_STORE = "tileUsage";

/** About 8,000 satellite tiles of ~25 kB: a few km² at every zoom level from 12 to 19. */
export const TILE_CACHE_MAX_BYTES = 200 * 1024 * 1024;
export const TILE_CACHE_MAX_TILES = 10000;
/** After this many stored tiles the cache is checked against its limits. */
export const TILE_CACHE_PRUNE_EVERY_STORES = 100;
/** Eviction goes below the limits by this share, so the next few stores do not prune again. */
export const TILE_CACHE_PRUNE_HEADROOM = 0.1;
/** A stored tile younger than this is shown without downloading it again (Esri sends max-age=86400). */
export const TILE_REFRESH_AFTER_MILLISECONDS = 24 * 60 * 60 * 1000;

/**
 * URLs to delete so that what is left fits in `maxBytes` and `maxTiles` minus the headroom,
 * least recently used first. `usageRecords`: `{ url, lastUsedAtMs, byteLength }`.
 */
export function selectTilesToEvict(
  usageRecords,
  { maxBytes = TILE_CACHE_MAX_BYTES, maxTiles = TILE_CACHE_MAX_TILES, headroom = TILE_CACHE_PRUNE_HEADROOM } = {},
) {
  let totalBytes = 0;
  for (const record of usageRecords) totalBytes += record.byteLength || 0;
  if (totalBytes <= maxBytes && usageRecords.length <= maxTiles) return [];
  const targetBytes = maxBytes * (1 - headroom);
  const targetTiles = Math.floor(maxTiles * (1 - headroom));
  const oldestFirst = usageRecords.slice().sort((left, right) => (left.lastUsedAtMs || 0) - (right.lastUsedAtMs || 0));
  const evictedUrls = [];
  let remainingTiles = usageRecords.length;
  for (const record of oldestFirst) {
    if (totalBytes <= targetBytes && remainingTiles <= targetTiles) break;
    evictedUrls.push(record.url);
    totalBytes -= record.byteLength || 0;
    remainingTiles -= 1;
  }
  return evictedUrls;
}

/** True when a tile stored at `storedAtMs` should be downloaded again (when the network allows). */
export function isCachedTileStale(storedAtMs, nowMs = Date.now(), refreshAfterMs = TILE_REFRESH_AFTER_MILLISECONDS) {
  return !Number.isFinite(storedAtMs) || nowMs - storedAtMs >= refreshAfterMs;
}

/**
 * How to load one tile:
 * - `cache`: show the stored copy, no download (fresh, or the device says it is offline);
 * - `cache-then-network`: show the stored copy now, download the latest and swap it in;
 * - `network`: nothing stored, download (an error tile when that fails).
 */
export function planTileLoad({ hasCachedTile, cachedStoredAtMs, online, nowMs = Date.now() }) {
  if (!hasCachedTile) return "network";
  if (online === false) return "cache";
  return isCachedTileStale(cachedStoredAtMs, nowMs) ? "cache-then-network" : "cache";
}

let openDatabasePromise = null;
let storesSincePrune = 0;
let persistenceRequested = false;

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

/** True when this browser can keep tiles (IndexedDB present; private modes may still refuse). */
export function tileCacheAvailable() {
  return typeof indexedDB !== "undefined" && indexedDB !== null;
}

function openTileCacheDatabase() {
  if (openDatabasePromise) return openDatabasePromise;
  if (!tileCacheAvailable()) return Promise.reject(new Error("no IndexedDB for the tile cache"));
  openDatabasePromise = new Promise((resolve, reject) => {
    const request = indexedDB.open(TILE_CACHE_DATABASE_NAME, TILE_CACHE_DATABASE_VERSION);
    request.onupgradeneeded = () => {
      const database = request.result;
      if (!database.objectStoreNames.contains(TILE_STORE)) database.createObjectStore(TILE_STORE, { keyPath: "url" });
      if (!database.objectStoreNames.contains(USAGE_STORE)) database.createObjectStore(USAGE_STORE, { keyPath: "url" });
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error || new Error("cannot open the tile cache"));
    request.onblocked = () => reject(new Error("tile cache is blocked by another TrailGraph tab"));
  });
  // A failed open (private mode, quota) is retried next time.
  openDatabasePromise.catch(() => {
    openDatabasePromise = null;
  });
  return openDatabasePromise;
}

/** `{ blob, storedAtMs }` of a stored tile, or `null`. Marks the tile as just used. */
export async function readCachedTile(url, nowMs = Date.now()) {
  const database = await openTileCacheDatabase();
  const readTransaction = database.transaction(TILE_STORE, "readonly");
  const record = await requestToPromise(readTransaction.objectStore(TILE_STORE).get(url));
  if (!record || !record.blob) return null;
  const usageTransaction = database.transaction(USAGE_STORE, "readwrite");
  usageTransaction.objectStore(USAGE_STORE).put({ url, lastUsedAtMs: nowMs, byteLength: record.blob.size });
  // The usage mark is best effort: a failed write only makes the tile look older.
  transactionDone(usageTransaction).catch(() => {});
  return { blob: record.blob, storedAtMs: record.storedAtMs };
}

/** Store (or replace) a downloaded tile; prunes the cache every `TILE_CACHE_PRUNE_EVERY_STORES` stores. */
export async function storeCachedTile(url, blob, nowMs = Date.now()) {
  const database = await openTileCacheDatabase();
  const transaction = database.transaction([TILE_STORE, USAGE_STORE], "readwrite");
  transaction.objectStore(TILE_STORE).put({ url, blob, storedAtMs: nowMs });
  transaction.objectStore(USAGE_STORE).put({ url, lastUsedAtMs: nowMs, byteLength: blob.size });
  await transactionDone(transaction);
  if (!persistenceRequested) {
    persistenceRequested = true;
    requestTileStoragePersistence();
  }
  storesSincePrune += 1;
  if (storesSincePrune >= TILE_CACHE_PRUNE_EVERY_STORES) {
    storesSincePrune = 0;
    await pruneTileCache();
  }
}

/** Delete the least recently used tiles while the cache is over its limits; returns how many went. */
export async function pruneTileCache(limits = {}) {
  const database = await openTileCacheDatabase();
  const readTransaction = database.transaction(USAGE_STORE, "readonly");
  const usageRecords = (await requestToPromise(readTransaction.objectStore(USAGE_STORE).getAll())) || [];
  const evictedUrls = selectTilesToEvict(usageRecords, limits);
  if (evictedUrls.length === 0) return 0;
  const deleteTransaction = database.transaction([TILE_STORE, USAGE_STORE], "readwrite");
  for (const url of evictedUrls) {
    deleteTransaction.objectStore(TILE_STORE).delete(url);
    deleteTransaction.objectStore(USAGE_STORE).delete(url);
  }
  await transactionDone(deleteTransaction);
  return evictedUrls.length;
}

/** `{ tileCount, byteLength }` of the cache. */
export async function describeTileCache() {
  const database = await openTileCacheDatabase();
  const transaction = database.transaction(USAGE_STORE, "readonly");
  const usageRecords = (await requestToPromise(transaction.objectStore(USAGE_STORE).getAll())) || [];
  return {
    tileCount: usageRecords.length,
    byteLength: usageRecords.reduce((sum, record) => sum + (record.byteLength || 0), 0),
  };
}

function requestTileStoragePersistence() {
  try {
    if (typeof navigator !== "undefined" && navigator.storage && navigator.storage.persist) {
      // Best effort: without it the browser may evict the tiles under storage pressure.
      navigator.storage.persist().catch(() => {});
    }
  } catch {
    // Not supported: tiles are kept anyway, only eviction under pressure is possible.
  }
}
