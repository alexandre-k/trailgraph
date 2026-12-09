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

async function sendThroughNativeHttp(plugin, { url, method, jsonBody, timeoutMs, headers }) {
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

async function sendThroughFetch({ url, method, jsonBody, timeoutMs, headers }) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const requestHeaders = { ...headers };
  if (jsonBody !== undefined) requestHeaders["Content-Type"] = "application/json";
  try {
    const response = await fetch(url, {
      method,
      headers: Object.keys(requestHeaders).length ? requestHeaders : undefined,
      body: jsonBody !== undefined ? JSON.stringify(jsonBody) : undefined,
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
 * Send one request. `jsonBody` (any JSON value) makes it a JSON request; `timeoutMs` bounds the
 * whole wait (connect + server work + response); `headers` adds request headers.
 */
export async function sendHttpRequest({ url, method = "GET", jsonBody, timeoutMs = 30000, headers = {} }) {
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
    const reply = plugin
      ? await sendThroughNativeHttp(plugin, { url, method, jsonBody, timeoutMs, headers })
      : await sendThroughFetch({ url, method, jsonBody, timeoutMs, headers });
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
