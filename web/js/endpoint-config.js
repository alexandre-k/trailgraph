/**
 * Pure helpers for the Server / VLM Endpoint settings (no DOM, no network).
 *
 * - TrailGraph backend URL: stored under the existing `localStorage.tg_api` key, so a value set
 *   before this sheet existed keeps working. Empty means "same origin" in a browser served by the
 *   backend; inside the Capacitor app (page origin `https://localhost`) an empty value means
 *   "not configured", because relative `/api/...` URLs would hit Capacitor's local asset handler.
 * - Direct `llama-server` VLM endpoint: `{ url, model }` JSON under `trailgraph_vlm_endpoint_v1`,
 *   used for standalone transposition when no backend is reachable.
 */

/** Existing key (unchanged) holding the TrailGraph backend base URL. */
export const BACKEND_URL_STORAGE_KEY = "tg_api";
export const VLM_ENDPOINT_STORAGE_KEY = "trailgraph_vlm_endpoint_v1";
/** Same default model as the backend (`DEFAULT_VLM_MODEL` in src/plan.rs). */
export const DEFAULT_VLM_MODEL = "gemma-3-12b-it-Q4_K_M";
const CHAT_COMPLETIONS_PATH = "/v1/chat/completions";
const MODELS_PATH = "/v1/models";

export const CONNECTION_TONES = Object.freeze({
  CONNECTED: "connected",
  ERROR: "error",
  IDLE: "idle",
});

export const TRANSPORT_FAILURE_KINDS = Object.freeze({
  NOT_CONFIGURED: "not_configured",
  INVALID_URL: "invalid_url",
  CLEARTEXT_BLOCKED: "cleartext_blocked",
  TLS: "tls",
  TIMEOUT: "timeout",
  UNREACHABLE: "unreachable",
});

function parseHttpUrl(text) {
  const trimmed = String(text || "").trim();
  if (!trimmed) return { empty: true };
  const withScheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed) ? trimmed : "http://" + trimmed;
  let parsedUrl;
  try {
    parsedUrl = new URL(withScheme);
  } catch {
    return { error: "not a valid URL: " + trimmed };
  }
  if (parsedUrl.protocol !== "http:" && parsedUrl.protocol !== "https:") {
    return { error: "use http:// or https:// (got " + parsedUrl.protocol + ")" };
  }
  if (!parsedUrl.hostname) return { error: "missing host in " + trimmed };
  return { parsedUrl };
}

/**
 * Normalize a TrailGraph backend URL (`192.168.8.176:3000` → `http://192.168.8.176:3000`).
 * Returns `{ url }` (`""` when cleared) or `{ error }`. Query strings and fragments are dropped and
 * a trailing slash is removed so `url + "/api/maps"` is always well formed.
 */
export function normalizeBackendUrl(text) {
  const parsed = parseHttpUrl(text);
  if (parsed.empty) return { url: "" };
  if (parsed.error) return { error: parsed.error };
  const pathPrefix = parsed.parsedUrl.pathname.replace(/\/+$/, "");
  return { url: parsed.parsedUrl.origin + pathPrefix };
}

/**
 * Normalize a direct `llama-server` URL to its OpenAI-compatible chat endpoint. Accepts the
 * server root (`http://host:8080`), the `/v1` base, or the full `/v1/chat/completions` URL.
 * Returns `{ url, modelsUrl }` (both `""` when cleared) or `{ error }`.
 */
export function normalizeVlmEndpointUrl(text) {
  const parsed = parseHttpUrl(text);
  if (parsed.empty) return { url: "", modelsUrl: "" };
  if (parsed.error) return { error: parsed.error };
  let pathName = parsed.parsedUrl.pathname.replace(/\/+$/, "");
  if (pathName.endsWith(CHAT_COMPLETIONS_PATH)) {
    pathName = pathName.slice(0, -CHAT_COMPLETIONS_PATH.length);
  } else if (pathName.endsWith("/v1")) {
    pathName = pathName.slice(0, -"/v1".length);
  }
  const serverRoot = parsed.parsedUrl.origin + pathName;
  return { url: serverRoot + CHAT_COMPLETIONS_PATH, modelsUrl: serverRoot + MODELS_PATH };
}

/** `{ url, model }` from the stored JSON, tolerating missing or malformed values. */
export function parseStoredVlmEndpoint(rawJson) {
  let stored = null;
  try {
    stored = rawJson ? JSON.parse(rawJson) : null;
  } catch {
    stored = null;
  }
  const normalized = normalizeVlmEndpointUrl(stored && typeof stored.url === "string" ? stored.url : "");
  const model = stored && typeof stored.model === "string" ? stored.model.trim() : "";
  return { url: normalized.error ? "" : normalized.url, model };
}

/** JSON stored under `VLM_ENDPOINT_STORAGE_KEY`. */
export function serializeVlmEndpoint(vlmEndpoint) {
  return JSON.stringify({
    url: (vlmEndpoint && vlmEndpoint.url) || "",
    model: (vlmEndpoint && vlmEndpoint.model) || "",
  });
}

/**
 * True for hosts that only exist on the local network: `localhost`, loopback, RFC 1918 private
 * IPv4 (10/8, 172.16/12, 192.168/16), link-local, the Android emulator host, IPv6 loopback /
 * unique-local / link-local, and mDNS `*.local` names.
 */
export function isPrivateNetworkHost(hostname) {
  const host = String(hostname || "").trim().toLowerCase().replace(/^\[|\]$/g, "");
  if (!host) return false;
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) return true;
  const ipv4Match = host.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/);
  if (ipv4Match) {
    const octets = ipv4Match.slice(1).map(Number);
    if (octets.some((octet) => octet > 255)) return false;
    const [first, second] = octets;
    return (
      first === 127 ||
      first === 10 ||
      (first === 172 && second >= 16 && second <= 31) ||
      (first === 192 && second === 168) ||
      (first === 169 && second === 254)
    );
  }
  if (host.includes(":")) {
    return host === "::1" || /^f[cd][0-9a-f]{2}:/.test(host) || /^fe[89ab][0-9a-f]:/.test(host);
  }
  return false;
}

/**
 * Full URL for a backend API path, or `{ error }` when the app cannot know where the backend is.
 * In a browser an empty base keeps the request same-origin (`/api/maps`); in the native app it is
 * an error, never a request to `https://localhost/api/...`.
 */
export function resolveBackendRequestUrl(path, { backendBaseUrl, isNativeApp }) {
  if (/^https?:\/\//i.test(path)) return { url: path };
  if (backendBaseUrl) return { url: backendBaseUrl + path };
  if (isNativeApp) {
    return {
      error:
        "TrailGraph backend URL not set — open Transpose a Map → Server / VLM Endpoint",
      kind: TRANSPORT_FAILURE_KINDS.NOT_CONFIGURED,
    };
  }
  return { url: path };
}

/** URL for an image or other asset path returned by the backend (`/api/maps/{id}/image`). */
export function resolveBackendAssetUrl(path, backendBaseUrl) {
  if (!path) return null;
  if (/^(https?:|data:|blob:)/i.test(path)) return path;
  return (backendBaseUrl || "") + path;
}

/**
 * True when a request must go through native `CapacitorHttp`: inside the app, to an absolute
 * http(s) URL on another origin than the WebView page (WebView `fetch` would hit Mixed Content,
 * cleartext, CORS and Private Network Access checks).
 */
export function shouldUseNativeHttp(url, { isNativeApp, pageOrigin }) {
  if (!isNativeApp) return false;
  let parsedUrl;
  try {
    parsedUrl = new URL(url);
  } catch {
    return false;
  }
  if (parsedUrl.protocol !== "http:" && parsedUrl.protocol !== "https:") return false;
  return parsedUrl.origin !== pageOrigin;
}

function hostOf(url) {
  try {
    return new URL(url).host;
  } catch {
    return String(url || "");
  }
}

/**
 * Classify a transport failure from `CapacitorHttp` (Java exception class in `code`, message in
 * `message`) or `fetch` (`AbortError` / `TypeError`). Returns `{ kind, message }` where `message`
 * names the target URL and what to do about it.
 */
export function classifyTransportFailure({ code, name, message, url, timeoutMs }) {
  const errorCode = String(code || name || "");
  const errorText = String(message || "");
  const host = hostOf(url);
  if (/cleartext/i.test(errorText)) {
    return {
      kind: TRANSPORT_FAILURE_KINDS.CLEARTEXT_BLOCKED,
      message:
        "cleartext HTTP to " +
        host +
        " is blocked by the app's network security config — rebuild the APK with TRAILGRAPH_LAN_HOSTS=" +
        host.replace(/:\d+$/, "") +
        " or use https://",
    };
  }
  if (/timeout|timed out|AbortError/i.test(errorCode + " " + errorText)) {
    return {
      kind: TRANSPORT_FAILURE_KINDS.TIMEOUT,
      message:
        "no response from " +
        url +
        (timeoutMs ? " within " + Math.round(timeoutMs / 1000) + " s" : "") +
        " — check the server is running",
    };
  }
  if (/SSL|TLS|Certificate|CertPath|trust anchor/i.test(errorCode + " " + errorText)) {
    return {
      kind: TRANSPORT_FAILURE_KINDS.TLS,
      message:
        "TLS handshake with " +
        host +
        " failed (" +
        (errorText || errorCode) +
        ") — install the server's certificate as a user CA (debug builds trust user CAs) or use http://",
    };
  }
  return {
    kind: TRANSPORT_FAILURE_KINDS.UNREACHABLE,
    message:
      "endpoint unreachable at " +
      url +
      (errorText ? " (" + errorText + ")" : "") +
      " — check the LAN URL and that the server is running",
  };
}

/** Status line for a Test Connection result: `{ text, tone }`. */
export function describeConnectionResult(result) {
  if (!result) return { text: "Not tested", tone: CONNECTION_TONES.IDLE };
  if (result.failure) {
    return { text: "Error: " + result.failure.message, tone: CONNECTION_TONES.ERROR };
  }
  const latencyText = Number.isFinite(result.latencyMs) ? " · " + Math.round(result.latencyMs) + " ms" : "";
  if (result.ok) {
    const modelText = result.modelIds && result.modelIds.length ? " · " + result.modelIds.join(", ") : "";
    return {
      text: "Connected · HTTP " + result.status + latencyText + modelText,
      tone: CONNECTION_TONES.CONNECTED,
    };
  }
  return {
    text: "Error: HTTP " + result.status + latencyText + " from " + result.url,
    tone: CONNECTION_TONES.ERROR,
  };
}

/** Model ids from an OpenAI-compatible `/v1/models` reply (`{ data: [{ id }] }` or `{ models }`). */
export function extractModelIds(modelsJson) {
  if (!modelsJson || typeof modelsJson !== "object") return [];
  const entries = Array.isArray(modelsJson.data)
    ? modelsJson.data
    : Array.isArray(modelsJson.models)
      ? modelsJson.models
      : [];
  return entries
    .map((entry) => (entry && (entry.id || entry.model || entry.name)) || "")
    .filter((modelId) => typeof modelId === "string" && modelId);
}

/**
 * VLM problem in a backend scan reply, or `null` when the requested stages really ran.
 * The backend falls back to CV-only (`vlm_status = "offline_cv_only"`, reason in `vlm_detail`)
 * when its VLM endpoint fails; that must never read as a successful VLM extraction.
 */
export function describeBackendVlmProblem(scanJson, vlmStages) {
  const requested = Boolean(vlmStages && (vlmStages.pois || vlmStages.paths));
  if (!requested || !scanJson) return null;
  const vlmStatus = scanJson.vlm_status || "";
  if (vlmStatus === "live" || vlmStatus === "fixture") return null;
  const detail = scanJson.vlm_detail ? String(scanJson.vlm_detail) : "no detail from the backend";
  if (vlmStatus === "offline_cv_only") {
    return "VLM failed on the backend, map is CV-only — " + detail;
  }
  if (vlmStatus === "vlm_disabled") {
    return "backend skipped the VLM although stages were enabled — " + detail;
  }
  return "VLM status unknown (" + (vlmStatus || "missing") + ") — " + detail;
}
