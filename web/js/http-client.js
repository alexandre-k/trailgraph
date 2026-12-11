/**
 * One HTTP entry point for backend and VLM requests.
 *
 * Inside the Capacitor Android app, requests to an absolute LAN / remote URL go through the
 * native `CapacitorHttp` plugin (`HttpURLConnection`), which is not subject to the WebView's
 * Mixed Content, CORS or Private Network Access checks; cleartext and certificate trust follow
 * `res/xml/network_security_config.xml`. Everything else (browsers, same-origin paths) uses
 * `fetch`.
 *
 * `sendHttpRequest` resolves `{ ok, status, json, text, latencyMs, transport, url }` for any HTTP
 * reply (including 4xx/5xx) and rejects with an `HttpTransportError` (`kind`, `message`, `url`)
 * when no reply arrived: timeout, refused connection, cleartext blocked, TLS failure.
 *
 * A binary body (`binaryBody`, a Blob such as a `.rl` file) goes to `fetch` as is; through
 * `CapacitorHttp` it crosses the bridge as base64 with `dataType: "file"`, which the plugin
 * decodes back to bytes (Android 8+; older versions send an empty body, which the server refuses).
 */

import { classifyTransportFailure, shouldUseNativeHttp } from "./endpoint-config.js";

const NATIVE_CONNECT_TIMEOUT_MS = 10000;
/** Extra wait after the native read timeout before the JS side gives up on the bridge call. */
const NATIVE_TIMEOUT_GRACE_MS = 5000;

export class HttpTransportError extends Error {
  constructor({ kind, message, url }) {
    super(message);
    this.name = "HttpTransportError";
    this.kind = kind;
    this.url = url;
  }
}

/** True inside the Capacitor Android/iOS app. */
export function isNativeApp() {
  const capacitor = window.Capacitor;
  return Boolean(capacitor && typeof capacitor.isNativePlatform === "function" && capacitor.isNativePlatform());
}

function nativeHttpPlugin() {
  const capacitor = window.Capacitor;
  return (capacitor && capacitor.Plugins && capacitor.Plugins.CapacitorHttp) || null;
}

function parseJsonText(text) {
  if (typeof text !== "string" || !text.trim()) return {};
  try {
    return JSON.parse(text);
  } catch {
    return {};
  }
}

/** Base64 (no `data:` prefix) of a Blob's bytes. */
function blobToBase64(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = String(reader.result || "");
      resolve(dataUrl.slice(dataUrl.indexOf(",") + 1));
    };
    reader.onerror = () => reject(reader.error || new Error("cannot read the file"));
    reader.readAsDataURL(blob);
  });
}

async function sendThroughNativeHttp(plugin, { url, method, jsonBody, binaryBody, contentType, timeoutMs, headers }) {
  const request = {
    url,
    method,
    headers: { Accept: "application/json", ...headers },
    connectTimeout: Math.min(NATIVE_CONNECT_TIMEOUT_MS, timeoutMs),
    readTimeout: timeoutMs,
    responseType: "text",
  };
  if (jsonBody !== undefined) {
    request.headers["Content-Type"] = "application/json";
    // A pre-serialized string is written to the socket as-is (large base64 images included).
    request.data = JSON.stringify(jsonBody);
  } else if (binaryBody !== undefined) {
    request.headers["Content-Type"] = contentType;
    request.data = await blobToBase64(binaryBody);
    request.dataType = "file";
  }
  let bridgeTimer = null;
  const bridgeTimeout = new Promise((_resolve, reject) => {
    bridgeTimer = setTimeout(
      () => reject({ code: "SocketTimeoutException", message: "timed out" }),
      timeoutMs + NATIVE_TIMEOUT_GRACE_MS,
    );
  });
  try {
    const response = await Promise.race([plugin.request(request), bridgeTimeout]);
    const responseData = response.data;
    const text = typeof responseData === "string" ? responseData : JSON.stringify(responseData ?? "");
    const json =
      responseData && typeof responseData === "object" ? responseData : parseJsonText(responseData);
    return { status: Number(response.status) || 0, json, text };
  } finally {
    clearTimeout(bridgeTimer);
  }
}

async function sendThroughFetch({ url, method, jsonBody, binaryBody, contentType, timeoutMs, headers }) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const requestHeaders = { ...headers };
  let body;
  if (jsonBody !== undefined) {
    requestHeaders["Content-Type"] = "application/json";
    body = JSON.stringify(jsonBody);
  } else if (binaryBody !== undefined) {
    requestHeaders["Content-Type"] = contentType;
    body = binaryBody;
  }
  try {
    const response = await fetch(url, {
      method,
      headers: Object.keys(requestHeaders).length ? requestHeaders : undefined,
      body,
      signal: controller.signal,
    });
    const text = await response.text().catch(() => "");
    return { status: response.status, json: parseJsonText(text), text };
  } catch (error) {
    if (controller.signal.aborted) throw { name: "AbortError", message: "timed out" };
    throw error;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Send one request. `jsonBody` (any JSON value) makes it a JSON request, `binaryBody` (a Blob)
 * a binary one sent as `contentType`; `timeoutMs` bounds the whole wait (connect + server work +
 * response); `headers` adds request headers.
 */
export async function sendHttpRequest({
  url,
  method = "GET",
  jsonBody,
  binaryBody,
  contentType = "application/octet-stream",
  timeoutMs = 30000,
  headers = {},
}) {
  const useNative = shouldUseNativeHttp(url, {
    isNativeApp: isNativeApp(),
    pageOrigin: window.location.origin,
  });
  const plugin = useNative ? nativeHttpPlugin() : null;
  if (useNative && !plugin) {
    throw new HttpTransportError({
      kind: "unreachable",
      message: "CapacitorHttp plugin missing in this app build — cannot reach " + url,
      url,
    });
  }
  const startedAt = performance.now();
  try {
    const requestOptions = { url, method, jsonBody, binaryBody, contentType, timeoutMs, headers };
    const reply = plugin
      ? await sendThroughNativeHttp(plugin, requestOptions)
      : await sendThroughFetch(requestOptions);
    return {
      ok: reply.status >= 200 && reply.status < 300,
      status: reply.status,
      json: reply.json,
      text: reply.text,
      latencyMs: performance.now() - startedAt,
      transport: plugin ? "native" : "fetch",
      url,
    };
  } catch (error) {
    const failure = classifyTransportFailure({
      code: error && error.code,
      name: error && error.name,
      message: error && (error.errorMessage || error.message),
      url,
      timeoutMs,
    });
    console.error("[http] " + method + " " + url + " failed via " + (plugin ? "CapacitorHttp" : "fetch") + ":", failure.message, error);
    throw new HttpTransportError({ kind: failure.kind, message: failure.message, url });
  }
}
