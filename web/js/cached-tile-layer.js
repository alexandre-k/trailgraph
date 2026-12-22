/**
 * A Leaflet tile layer that keeps every tile it downloads on the device (tile-cache.js), so the
 * satellite view of the places you were still shows with no network.
 *
 * Per tile (`planTileLoad`):
 * - nothing stored: download it, show it and store it; a failed download is an error tile, as
 *   with a plain `L.tileLayer`;
 * - stored less than a day ago, or the device is offline: show the stored copy;
 * - stored longer ago: show the stored copy at once, download the latest and swap it in (and
 *   store it). A failed download keeps the stored copy.
 *
 * Downloads use `fetch` (the tile server must send CORS headers; Esri World Imagery sends
 * `Access-Control-Allow-Origin: *`) with a timeout, so a weak signal falls back to the stored
 * tile instead of a blank square. Without IndexedDB (some private modes) it loads tiles like
 * `L.tileLayer`.
 */

import { planTileLoad, readCachedTile, storeCachedTile, tileCacheAvailable } from "./tile-cache.js";

/** A tile download slower than this counts as failed (the stored copy, if any, stays). */
export const TILE_DOWNLOAD_TIMEOUT_MILLISECONDS = 8000;

async function downloadTileBlob(url) {
  const abortController = new AbortController();
  const timeoutId = setTimeout(() => abortController.abort(), TILE_DOWNLOAD_TIMEOUT_MILLISECONDS);
  try {
    const response = await fetch(url, { mode: "cors", signal: abortController.signal });
    if (!response.ok) throw new Error("tile HTTP " + response.status);
    const blob = await response.blob();
    if (!blob.type.startsWith("image/")) throw new Error("tile is not an image (" + (blob.type || "no type") + ")");
    return blob;
  } finally {
    clearTimeout(timeoutId);
  }
}

/** Show `blob` in the tile image; the object URL is released once the image has decoded it. */
function showTileBlob(tileImage, blob) {
  return new Promise((resolve, reject) => {
    const objectUrl = URL.createObjectURL(blob);
    const handleLoad = () => {
      cleanUp();
      resolve();
    };
    const handleError = (errorEvent) => {
      cleanUp();
      reject(errorEvent instanceof Error ? errorEvent : new Error("tile image could not be decoded"));
    };
    function cleanUp() {
      tileImage.removeEventListener("load", handleLoad);
      tileImage.removeEventListener("error", handleError);
      URL.revokeObjectURL(objectUrl);
    }
    tileImage.addEventListener("load", handleLoad);
    tileImage.addEventListener("error", handleError);
    tileImage.src = objectUrl;
  });
}

function deviceReportsOnline() {
  return typeof navigator === "undefined" || navigator.onLine !== false;
}

async function downloadStoreAndShow(tileImage, tileUrl, { onlyIfShown = false } = {}) {
  const blob = await downloadTileBlob(tileUrl);
  // Storing is best effort (quota, private mode): the tile is still shown.
  storeCachedTile(tileUrl, blob).catch((storeError) => console.warn("[tile-cache] store failed:", storeError.message));
  // A refresh that lands after Leaflet unloaded the tile only updates the cache.
  if (onlyIfShown && !tileImage.isConnected) return;
  await showTileBlob(tileImage, blob);
}

async function loadTileIntoImage(tileImage, tileUrl) {
  let cachedTile = null;
  try {
    cachedTile = await readCachedTile(tileUrl);
  } catch (readError) {
    console.warn("[tile-cache] read failed:", readError.message);
  }
  const loadPlan = planTileLoad({
    hasCachedTile: Boolean(cachedTile),
    cachedStoredAtMs: cachedTile ? cachedTile.storedAtMs : NaN,
    online: deviceReportsOnline(),
  });
  if (loadPlan === "network") {
    await downloadStoreAndShow(tileImage, tileUrl);
    return { refresh: null };
  }
  await showTileBlob(tileImage, cachedTile.blob);
  if (loadPlan !== "cache-then-network") return { refresh: null };
  return { refresh: () => downloadStoreAndShow(tileImage, tileUrl, { onlyIfShown: true }) };
}

/** `L.TileLayer` subclass with the device tile cache; same arguments as `L.tileLayer`. */
export function createCachedTileLayer(leaflet, urlTemplate, layerOptions) {
  if (!tileCacheAvailable() || typeof fetch !== "function") return leaflet.tileLayer(urlTemplate, layerOptions);
  const CachedTileLayer = leaflet.TileLayer.extend({
    createTile(coords, done) {
      const tileImage = document.createElement("img");
      // Decorative, as in L.TileLayer (screen readers skip tiles).
      tileImage.alt = "";
      const tileUrl = this.getTileUrl(coords);
      loadTileIntoImage(tileImage, tileUrl)
        .then(({ refresh }) => {
          done(null, tileImage);
          if (refresh) refresh().catch(() => {
            // Offline or slow: the stored copy already on screen stays.
          });
        })
        .catch((loadError) => {
          const errorTileUrl = this.options.errorTileUrl;
          if (errorTileUrl) tileImage.src = errorTileUrl;
          done(loadError, tileImage);
        });
      return tileImage;
    },
  });
  return new CachedTileLayer(urlTemplate, layerOptions);
}
