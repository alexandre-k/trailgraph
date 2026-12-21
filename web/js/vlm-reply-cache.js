/**
 * VLM replies kept in this browser for scans that run on the device (the Android app without a
 * server, the public browser-storage site, or your own model picked in Transpose → Vision model),
 * like the server's `src/vlm_cache.rs`: the same photo asked the same way of the same model is
 * answered from here and costs no request.
 *
 * The key is the SHA-256 of the endpoint URL and the exact request body (model, prompt, image,
 * settings); the API key is not part of it. Only replies that parse as JSON are kept. At most
 * `VLM_REPLY_CACHE_MAX_ENTRIES` replies (a few kilobytes each) live in `localStorage`; the oldest go
 * first. Without Web Crypto (a page served over plain http from another machine) nothing is kept.
 */

export const VLM_REPLY_CACHE_STORAGE_KEY = "trailgraph_vlm_replies_v1";
export const VLM_REPLY_CACHE_MAX_ENTRIES = 60;

function hexOf(buffer) {
  return Array.from(new Uint8Array(buffer), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** SHA-256 hex of `text` with Web Crypto, or `null` where it is unavailable. */
export async function sha256Hex(text, subtleCrypto = globalThis.crypto && globalThis.crypto.subtle) {
  if (!subtleCrypto || typeof subtleCrypto.digest !== "function") return null;
  try {
    return hexOf(await subtleCrypto.digest("SHA-256", new TextEncoder().encode(text)));
  } catch {
    return null;
  }
}

/** Cache key of one request (`null` without Web Crypto). */
export function vlmReplyCacheKey(url, requestBody, subtleCrypto) {
  return sha256Hex(String(url) + "\n" + JSON.stringify(requestBody), subtleCrypto);
}

function readEntries(storage) {
  try {
    const saved = JSON.parse(storage.getItem(VLM_REPLY_CACHE_STORAGE_KEY) || "{}");
    return saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {};
  } catch {
    return {};
  }
}

/** The kept reply text for `key`, or `null`. */
export function readCachedVlmReply(storage, key) {
  if (!storage || !key) return null;
  const entry = readEntries(storage)[key];
  return entry && typeof entry.text === "string" && entry.text.trim() ? entry.text : null;
}

/**
 * Keep `replyText` for `key`, dropping the oldest replies beyond `maxEntries`. When storage is full
 * the oldest half goes and the write is tried once more; failing that, nothing is kept.
 */
export function storeCachedVlmReply(storage, key, replyText, { now = Date.now(), maxEntries = VLM_REPLY_CACHE_MAX_ENTRIES } = {}) {
  if (!storage || !key || typeof replyText !== "string") return;
  const entries = readEntries(storage);
  entries[key] = { text: replyText, savedAt: now };
  let keys = Object.keys(entries).sort((left, right) => (entries[left].savedAt || 0) - (entries[right].savedAt || 0));
  while (keys.length > maxEntries) delete entries[keys.shift()];
  try {
    storage.setItem(VLM_REPLY_CACHE_STORAGE_KEY, JSON.stringify(entries));
  } catch {
    keys = keys.filter((entryKey) => entryKey !== key);
    for (const oldKey of keys.slice(0, Math.ceil(keys.length / 2))) delete entries[oldKey];
    try {
      storage.setItem(VLM_REPLY_CACHE_STORAGE_KEY, JSON.stringify(entries));
    } catch {
      // Storage refused even a smaller list: the reply is simply asked again next time.
    }
  }
}
