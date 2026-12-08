/**
 * Resolved external endpoints for this build: the TrailGraph backend and, for the Android app
 * without a backend, the direct llama-server VLM. Values come from `build-endpoints.js`
 * (`TRAILGRAPH_*` environment variables at build time); there is no settings UI.
 */

import { BUILD_BACKEND_URL, BUILD_VLM_MODEL, BUILD_VLM_URL } from "./build-endpoints.js";
import {
  BACKEND_URL_STORAGE_KEY,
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
 * Backend base URL, `""` for same origin / none. The developer overrides that existed before
 * (`window.TG_API`, `localStorage.tg_api`) win over the build value.
 */
export function getBackendBaseUrl() {
  const normalized = normalizeBackendUrl(window.TG_API || readStorage(BACKEND_URL_STORAGE_KEY) || BUILD_BACKEND_URL);
  return normalized.error ? "" : normalized.url;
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

/** True when scans and history go to a backend (same-origin page, or a backend URL in the app). */
export function hasBackendTarget() {
  return Boolean(getBackendBaseUrl()) || !isNativeApp();
}
