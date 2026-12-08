/**
 * Pure helpers for the external endpoints (no DOM, no network). The URLs themselves are set at
 * build time (`web/js/build-endpoints.js`, `TRAILGRAPH_*` environment variables); nothing here
 * reads user input.
 *
 * - TrailGraph backend URL: empty means "same origin" in a browser served by the backend; inside
 *   the Capacitor app (page origin `https://localhost`) empty means the server embedded in the
 *   app (`EMBEDDED_BACKEND_URL`), because relative `/api/...` URLs would hit Capacitor's local
 *   asset handler.
 * - Direct `llama-server` VLM endpoint: the embedded server's VLM, and the on-device fallback
 *   scan's when that server cannot start.
 */

/**
 * Loopback port of the TrailGraph server embedded in the Android app (`MainActivity` →
 * `EmbeddedServer` starts the APK's `libtrailgraph_server.so` with `BIND_ADDRESS=127.0.0.1`).
 * `scripts/build-apk.mjs` passes the same port to the app's server config.
 */
export const EMBEDDED_BACKEND_PORT = 39731;
export const EMBEDDED_BACKEND_URL = "http://127.0.0.1:" + EMBEDDED_BACKEND_PORT;

/** Existing developer override key (unchanged) for the TrailGraph backend base URL. */
export const BACKEND_URL_STORAGE_KEY = "tg_api";
const CHAT_COMPLETIONS_PATH = "/v1/chat/completions";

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
 * Returns `{ url }` (`""` when empty) or `{ error }`.
 */
export function normalizeVlmEndpointUrl(text) {
  const parsed = parseHttpUrl(text);
  if (parsed.empty) return { url: "" };
  if (parsed.error) return { error: parsed.error };
  let pathName = parsed.parsedUrl.pathname.replace(/\/+$/, "");
  if (pathName.endsWith(CHAT_COMPLETIONS_PATH)) {
    pathName = pathName.slice(0, -CHAT_COMPLETIONS_PATH.length);
  } else if (pathName.endsWith("/v1")) {
    pathName = pathName.slice(0, -"/v1".length);
  }
  return { url: parsed.parsedUrl.origin + pathName + CHAT_COMPLETIONS_PATH };
}

/**
 * Full URL for a backend API path, or `{ error }` when the build has no backend for the app.
 * In a browser an empty base keeps the request same-origin (`/api/maps`); in the native app it is
 * an error, never a request to `https://localhost/api/...`.
 */
export function resolveBackendRequestUrl(path, { backendBaseUrl, isNativeApp }) {
  if (/^https?:\/\//i.test(path)) return { url: path };
  if (backendBaseUrl) return { url: backendBaseUrl + path };
  if (isNativeApp) {
    return {
      error: "no TrailGraph backend in this app build (TRAILGRAPH_BACKEND_URL unset)",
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
 * True when `hostname` is this device or a private network: loopback, RFC 1918 IPv4, link-local,
 * IPv6 unique-local, or an mDNS `.local` name. Used to pick a lossless upload for nearby servers.
 */
export function isLocalNetworkHostname(hostname) {
  const host = String(hostname || "").toLowerCase().replace(/^\[|\]$/g, "");
  if (!host) return false;
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) return true;
  if (host === "::1" || /^f[cd][0-9a-f]{2}:/.test(host) || /^fe80:/.test(host)) return true;
  const octets = host.split(".");
  if (octets.length !== 4 || !octets.every((octet) => /^\d{1,3}$/.test(octet))) return false;
  const [first, second] = octets.map(Number);
  return (
    first === 127 ||
    first === 10 ||
    (first === 192 && second === 168) ||
    (first === 172 && second >= 16 && second <= 31) ||
    (first === 169 && second === 254)
  );
}

/** Lossless (PNG) map uploads, for a server on this device or the LAN where size is no concern. */
export const SCAN_UPLOAD_FORMAT_PNG = Object.freeze({ mimeType: "image/png", quality: undefined });
/** Lossy map uploads for servers across the internet: a 2048 px PNG photo is several MB. */
export const SCAN_UPLOAD_FORMAT_JPEG = Object.freeze({ mimeType: "image/jpeg", quality: 0.92 });

/**
 * Encoding for the scan upload. The backend sniffs the image type from its bytes, so both work;
 * PNG keeps the colour of thin lines that JPEG chroma subsampling smears. `backendBaseUrl` `""`
 * means same origin, judged by `pageOrigin`.
 */
export function chooseScanUploadFormat({ backendBaseUrl, pageOrigin }) {
  let hostname = "";
  try {
    hostname = new URL(backendBaseUrl || pageOrigin).hostname;
  } catch {
    hostname = "";
  }
  return isLocalNetworkHostname(hostname) ? SCAN_UPLOAD_FORMAT_PNG : SCAN_UPLOAD_FORMAT_JPEG;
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
        " is blocked by the app's network security config — rebuild the APK with this URL in " +
        "TRAILGRAPH_VLM_URL / TRAILGRAPH_BACKEND_URL (or TRAILGRAPH_LAN_HOSTS=" +
        host.replace(/:\d+$/, "") +
        "), or use https://",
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
      " — check that the server is running and reachable from this device",
  };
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
