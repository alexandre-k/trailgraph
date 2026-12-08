/**
 * Server / VLM Endpoint settings: stored values, the Transpose-sheet section and its badge,
 * and Test Connection (`GET <backend>/health`, `GET <llama-server>/v1/models`).
 */

import { $ } from "./state.js";
import {
  BACKEND_URL_STORAGE_KEY,
  CONNECTION_TONES,
  DEFAULT_VLM_MODEL,
  VLM_ENDPOINT_STORAGE_KEY,
  describeConnectionResult,
  extractModelIds,
  normalizeBackendUrl,
  resolveBackendAssetUrl,
  normalizeVlmEndpointUrl,
  parseStoredVlmEndpoint,
  serializeVlmEndpoint,
} from "./endpoint-config.js";
import { isNativeApp, sendHttpRequest } from "./http-client.js";

const CONNECTION_TEST_TIMEOUT_MS = 8000;
/** Fired by graph-api.js after every backend request: `detail = { reachable, message }`. */
export const BACKEND_STATUS_EVENT = "trailgraph:backend-status";
/** Fired after the endpoint settings were saved. */
export const ENDPOINTS_CHANGED_EVENT = "trailgraph:endpoints-changed";

const TONE_TEXT_CLASSES = {
  [CONNECTION_TONES.CONNECTED]: "text-gps-emerald",
  [CONNECTION_TONES.ERROR]: "text-coral-north",
  [CONNECTION_TONES.IDLE]: "text-ink-muted",
};
const TONE_DOT_CLASSES = {
  [CONNECTION_TONES.CONNECTED]: "bg-gps-emerald",
  [CONNECTION_TONES.ERROR]: "bg-coral-north",
  [CONNECTION_TONES.IDLE]: "bg-white/40",
};

function readStorage(key) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key, value) {
  try {
    if (value) window.localStorage.setItem(key, value);
    else window.localStorage.removeItem(key);
  } catch {
    /* quota or private mode */
  }
}

/** Backend base URL (`window.TG_API` wins, then `localStorage.tg_api`), `""` when unset. */
export function getBackendBaseUrl() {
  const normalized = normalizeBackendUrl(window.TG_API || readStorage(BACKEND_URL_STORAGE_KEY) || "");
  return normalized.error ? "" : normalized.url;
}

/** Absolute URL for an asset path the backend returned (`/api/maps/{id}/image`), or `null`. */
export function getBackendAssetUrl(path) {
  return resolveBackendAssetUrl(path, getBackendBaseUrl());
}

/** Direct llama-server endpoint: `{ url, modelsUrl, model }` (`url` is `""` when unset). */
export function getVlmEndpoint() {
  const stored = parseStoredVlmEndpoint(readStorage(VLM_ENDPOINT_STORAGE_KEY));
  const normalized = normalizeVlmEndpointUrl(stored.url);
  return {
    url: normalized.url || "",
    modelsUrl: normalized.modelsUrl || "",
    model: stored.model || DEFAULT_VLM_MODEL,
  };
}

/** True when transposition has some way to run (backend known, or same-origin browser page). */
export function hasBackendTarget() {
  return Boolean(getBackendBaseUrl()) || !isNativeApp();
}

function applyTone(element, tone, toneClasses) {
  if (!element) return;
  Object.values(toneClasses).forEach((className) => element.classList.remove(className));
  element.classList.add(toneClasses[tone] || toneClasses[CONNECTION_TONES.IDLE]);
}

function setStatusText(elementId, label, description) {
  const element = $(elementId);
  if (!element) return;
  element.textContent = label + ": " + description.text;
  applyTone(element, description.tone, TONE_TEXT_CLASSES);
}

function setBadge(text, tone) {
  const badgeText = $("endpoint-badge-text");
  if (badgeText) badgeText.textContent = text;
  applyTone($("endpoint-badge-dot"), tone, TONE_DOT_CLASSES);
  applyTone($("endpoint-badge"), tone, TONE_TEXT_CLASSES);
}

function renderIdleBadge() {
  const backendUrl = getBackendBaseUrl();
  const vlmEndpoint = getVlmEndpoint();
  if (backendUrl) setBadge(new URL(backendUrl).host, CONNECTION_TONES.IDLE);
  else if (!isNativeApp()) setBadge("Same origin", CONNECTION_TONES.IDLE);
  else if (vlmEndpoint.url) setBadge("VLM only · " + new URL(vlmEndpoint.url).host, CONNECTION_TONES.IDLE);
  else setBadge("Not set", CONNECTION_TONES.ERROR);
}

function fillInputs() {
  const backendInput = $("endpoint-backend-url");
  if (backendInput) backendInput.value = getBackendBaseUrl();
  const vlmEndpoint = getVlmEndpoint();
  const vlmInput = $("endpoint-vlm-url");
  if (vlmInput) vlmInput.value = vlmEndpoint.url;
  const modelInput = $("endpoint-vlm-model");
  const storedModel = parseStoredVlmEndpoint(readStorage(VLM_ENDPOINT_STORAGE_KEY)).model;
  if (modelInput) modelInput.value = storedModel;
}

/** Validate and store the inputs. Returns `true` when both URLs are valid (or empty). */
function saveInputs() {
  const backendInput = $("endpoint-backend-url");
  const vlmInput = $("endpoint-vlm-url");
  const modelInput = $("endpoint-vlm-model");
  const backend = normalizeBackendUrl(backendInput ? backendInput.value : "");
  const vlm = normalizeVlmEndpointUrl(vlmInput ? vlmInput.value : "");
  if (backend.error) {
    setStatusText("endpoint-backend-status", "Backend", { text: "Error: " + backend.error, tone: CONNECTION_TONES.ERROR });
  }
  if (vlm.error) {
    setStatusText("endpoint-vlm-status", "VLM", { text: "Error: " + vlm.error, tone: CONNECTION_TONES.ERROR });
  }
  if (backend.error || vlm.error) return false;
  writeStorage(BACKEND_URL_STORAGE_KEY, backend.url);
  writeStorage(
    VLM_ENDPOINT_STORAGE_KEY,
    vlm.url || (modelInput && modelInput.value.trim())
      ? serializeVlmEndpoint({ url: vlm.url, model: modelInput ? modelInput.value.trim() : "" })
      : "",
  );
  fillInputs();
  renderIdleBadge();
  window.dispatchEvent(new CustomEvent(ENDPOINTS_CHANGED_EVENT));
  return true;
}

async function probeEndpoint(url) {
  try {
    const reply = await sendHttpRequest({ url, timeoutMs: CONNECTION_TEST_TIMEOUT_MS });
    return { ok: reply.ok, status: reply.status, latencyMs: reply.latencyMs, url, json: reply.json };
  } catch (transportError) {
    return { failure: { kind: transportError.kind, message: transportError.message }, url };
  }
}

/** `GET <backend>/health`; resolves the described result. */
export async function testBackendConnection() {
  const backendUrl = getBackendBaseUrl();
  if (!backendUrl && isNativeApp()) {
    return { text: "not set (required for full scans in the app)", tone: CONNECTION_TONES.ERROR };
  }
  const result = await probeEndpoint((backendUrl || window.location.origin) + "/health");
  console.info("[endpoint] backend test", result.url, result.failure ? result.failure.message : "HTTP " + result.status);
  return describeConnectionResult(result);
}

function fillModelOptions(modelIds) {
  const options = $("endpoint-vlm-model-options");
  if (options) {
    options.replaceChildren(
      ...modelIds.map((modelId) => {
        const option = document.createElement("option");
        option.value = modelId;
        return option;
      }),
    );
  }
  const modelInput = $("endpoint-vlm-model");
  if (modelInput && !modelInput.value.trim() && modelIds.length) {
    modelInput.value = modelIds[0];
    saveInputs();
  }
}

/** `GET <llama-server>/v1/models`; fills the model list and resolves the described result. */
export async function testVlmConnection() {
  const vlmEndpoint = getVlmEndpoint();
  if (!vlmEndpoint.url) return { text: "not set (optional)", tone: CONNECTION_TONES.IDLE };
  const result = await probeEndpoint(vlmEndpoint.modelsUrl);
  if (result.ok) {
    result.modelIds = extractModelIds(result.json);
    fillModelOptions(result.modelIds);
  }
  console.info("[endpoint] VLM test", result.url, result.failure ? result.failure.message : "HTTP " + result.status);
  return describeConnectionResult(result);
}

async function runConnectionTest() {
  if (!saveInputs()) return;
  const testButton = $("btn-endpoint-test");
  const testIcon = $("endpoint-test-icon");
  if (testButton) testButton.disabled = true;
  if (testIcon) testIcon.classList.add("animate-spin");
  setStatusText("endpoint-backend-status", "Backend", { text: "testing…", tone: CONNECTION_TONES.IDLE });
  setStatusText("endpoint-vlm-status", "VLM", { text: "testing…", tone: CONNECTION_TONES.IDLE });
  try {
    const [backendDescription, vlmDescription] = await Promise.all([testBackendConnection(), testVlmConnection()]);
    setStatusText("endpoint-backend-status", "Backend", backendDescription);
    setStatusText("endpoint-vlm-status", "VLM", vlmDescription);
    if (backendDescription.tone === CONNECTION_TONES.CONNECTED) {
      setBadge("Connected · " + (getBackendBaseUrl() ? new URL(getBackendBaseUrl()).host : "same origin"), CONNECTION_TONES.CONNECTED);
    } else if (vlmDescription.tone === CONNECTION_TONES.CONNECTED) {
      setBadge("VLM only · " + new URL(getVlmEndpoint().url).host, CONNECTION_TONES.CONNECTED);
    } else {
      setBadge("Offline", CONNECTION_TONES.ERROR);
    }
  } finally {
    if (testButton) testButton.disabled = false;
    if (testIcon) testIcon.classList.remove("animate-spin");
  }
}

function handleBackendStatus(event) {
  const detail = event.detail || {};
  if (detail.reachable) {
    const backendUrl = getBackendBaseUrl();
    setBadge("Connected · " + (backendUrl ? new URL(backendUrl).host : "same origin"), CONNECTION_TONES.CONNECTED);
  } else if (detail.message) {
    setBadge("Offline", CONNECTION_TONES.ERROR);
    setStatusText("endpoint-backend-status", "Backend", { text: "Error: " + detail.message, tone: CONNECTION_TONES.ERROR });
  }
}

/** Open the settings section (e.g. after a transposition failed for lack of an endpoint). */
export function revealEndpointSettings() {
  const details = $("endpoint-settings");
  if (!details) return;
  details.open = true;
  details.scrollIntoView({ block: "start", behavior: "smooth" });
}

export function initEndpointSettings() {
  fillInputs();
  renderIdleBadge();
  const details = $("endpoint-settings");
  if (details && isNativeApp() && !getBackendBaseUrl() && !getVlmEndpoint().url) details.open = true;
  const saveButton = $("btn-endpoint-save");
  if (saveButton) {
    saveButton.onclick = () => {
      if (saveInputs()) {
        setStatusText("endpoint-backend-status", "Backend", { text: "saved, not tested", tone: CONNECTION_TONES.IDLE });
        setStatusText("endpoint-vlm-status", "VLM", { text: "saved, not tested", tone: CONNECTION_TONES.IDLE });
      }
    };
  }
  const testButton = $("btn-endpoint-test");
  if (testButton) testButton.onclick = () => runConnectionTest();
  window.addEventListener(BACKEND_STATUS_EVENT, handleBackendStatus);
}
