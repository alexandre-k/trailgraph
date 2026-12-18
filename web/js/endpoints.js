/**
 * Resolved endpoints for this build: the TrailGraph backend (in the Android app, by default the
 * server embedded in the app) and the direct llama-server VLM. Values come from `build-endpoints.js`
 * (`TRAILGRAPH_*` environment variables at build time). On the browser-storage site
 * (`runtime-config.js`) there is no backend at all and the VLM is the site's proxy, paid with the
 * visitor's own key. The person may also pick their own model and key (Transpose → Vision model,
 * `vlm-settings.js`), which then replaces the built-in VLM everywhere.
 */

import { BUILD_BACKEND_URL, BUILD_VLM_MODEL, BUILD_VLM_URL } from "./build-endpoints.js";
import {
  BACKEND_URL_STORAGE_KEY,
  EMBEDDED_BACKEND_URL,
  normalizeBackendUrl,
  normalizeVlmEndpointUrl,
  resolveBackendAssetUrl,
} from "./endpoint-config.js";
import { isNativeApp } from "./http-client.js";
import { RUNTIME_CONFIG } from "./runtime-config.js";
import { VLM_SETTINGS_STORAGE_KEY, parseVlmSettings, resolveOwnVlmEndpoint, serializeVlmSettings } from "./vlm-settings.js";

/** `localStorage` key of the visitor's VLM API key (browser-storage site only). */
export const VLM_API_KEY_STORAGE_KEY = "trailgraph_vlm_api_key_v1";

function readStorage(key) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

/**
 * True on the browser-storage site (`TRAILGRAPH_MODE=browser`): maps are kept in this browser
 * (`local-maps.js`), scans run on the device and no TrailGraph API is called except the VLM proxy.
 */
export function isBrowserStorageMode() {
  return RUNTIME_CONFIG.storage === "browser";
}

/** Billing portal where visitors get an API key or account number (browser-storage site). */
export function getBillingPortalUrl() {
  return RUNTIME_CONFIG.billingPortalUrl || "";
}

/** The visitor's saved VLM API key or account number, `""` when none. */
export function getStoredVlmApiKey() {
  return (readStorage(VLM_API_KEY_STORAGE_KEY) || "").trim();
}

/** Save (or, with an empty value, forget) the visitor's VLM API key in this browser. */
export function storeVlmApiKey(apiKey) {
  try {
    const trimmed = String(apiKey || "").trim();
    if (trimmed) window.localStorage.setItem(VLM_API_KEY_STORAGE_KEY, trimmed);
    else window.localStorage.removeItem(VLM_API_KEY_STORAGE_KEY);
  } catch {
    // Storage refused (private mode): the key works for this page only.
  }
}

/** The person's model choice saved in this browser (`vlm-settings.js`). */
export function getVlmSettings() {
  return parseVlmSettings(readStorage(VLM_SETTINGS_STORAGE_KEY));
}

/** Save the model choice in this browser (private mode: kept for this page only). */
export function storeVlmSettings(settings) {
  try {
    window.localStorage.setItem(VLM_SETTINGS_STORAGE_KEY, serializeVlmSettings(settings));
  } catch {
    // Storage refused: the choice lasts until the page is closed.
  }
}

/** The person's own model (`{ url, model, apiKey, label }`), `{ error }` when incomplete, `null` for the built-in one. */
export function getOwnVlmEndpoint() {
  return resolveOwnVlmEndpoint(getVlmSettings());
}

/**
 * Backend base URL, `""` for same origin. The developer overrides that existed before
 * (`window.TG_API`, `localStorage.tg_api`) win over the build value; in the Android app a build
 * without `TRAILGRAPH_BACKEND_URL` uses the server embedded in the app.
 */
export function getBackendBaseUrl() {
  const normalized = normalizeBackendUrl(window.TG_API || readStorage(BACKEND_URL_STORAGE_KEY) || BUILD_BACKEND_URL);
  if (!normalized.error && normalized.url) return normalized.url;
  return isNativeApp() ? EMBEDDED_BACKEND_URL : "";
}

/** True when requests go to the TrailGraph server embedded in the Android app. */
export function usesEmbeddedBackend() {
  return isNativeApp() && getBackendBaseUrl() === EMBEDDED_BACKEND_URL;
}

/** Absolute URL for an asset path the backend returned (`/api/maps/{id}/image`), or `null`. */
export function getBackendAssetUrl(path) {
  return resolveBackendAssetUrl(path, getBackendBaseUrl());
}

/**
 * VLM endpoint for scans made on the device: `{ url, model, apiKey }` (`url` is `""` when unset).
 * The person's own model when they picked one (an incomplete choice gives `url: ""` and its
 * `error`); else on the browser-storage site the site's same-origin proxy with the visitor's own
 * key; otherwise the build's direct llama-server, without a key.
 */
export function getVlmEndpoint() {
  const ownEndpoint = getOwnVlmEndpoint();
  if (ownEndpoint && ownEndpoint.error) return { url: "", model: "", apiKey: "", keyRequired: false, error: ownEndpoint.error };
  if (ownEndpoint) return { url: ownEndpoint.url, model: ownEndpoint.model, apiKey: ownEndpoint.apiKey, keyRequired: false, label: ownEndpoint.label };
  if (isBrowserStorageMode()) {
    const proxyUrl = RUNTIME_CONFIG.vlmUrl ? new URL(RUNTIME_CONFIG.vlmUrl, window.location.origin).href : "";
    return { url: proxyUrl, model: RUNTIME_CONFIG.vlmModel || "", apiKey: getStoredVlmApiKey(), keyRequired: Boolean(RUNTIME_CONFIG.vlmKeyRequired) };
  }
  const normalized = normalizeVlmEndpointUrl(BUILD_VLM_URL);
  return { url: normalized.error ? "" : normalized.url, model: BUILD_VLM_MODEL, apiKey: "", keyRequired: false };
}

/**
 * True when scans and history go to a TrailGraph server: the page's own origin in a browser, the
 * build's backend URL or the embedded server in the app (always one of these now).
 */
export function hasBackendTarget() {
  if (isBrowserStorageMode()) return false;
  return Boolean(getBackendBaseUrl()) || !isNativeApp();
}

/** True when map scans run on this device: the browser-storage site, or the app without a server. */
export function scansRunOnDevice() {
  return isBrowserStorageMode() || isNativeApp();
}
