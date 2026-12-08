/**
 * Resolved endpoints for this build: the TrailGraph backend (in the Android app, by default the
 * server embedded in the app) and the direct llama-server VLM. Values come from `build-endpoints.js`
 * (`TRAILGRAPH_*` environment variables at build time); there is no settings UI.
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

function readStorage(key) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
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

/** Direct llama-server endpoint of this build: `{ url, model }` (`url` is `""` when unset). */
export function getVlmEndpoint() {
  const normalized = normalizeVlmEndpointUrl(BUILD_VLM_URL);
  return { url: normalized.error ? "" : normalized.url, model: BUILD_VLM_MODEL };
}

/**
 * True when scans and history go to a TrailGraph server: the page's own origin in a browser, the
 * build's backend URL or the embedded server in the app (always one of these now).
 */
export function hasBackendTarget() {
  return Boolean(getBackendBaseUrl()) || !isNativeApp();
}
