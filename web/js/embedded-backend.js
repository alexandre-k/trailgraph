/**
 * Readiness of the TrailGraph server embedded in the Android app. `MainActivity` starts it when
 * the app starts; opening RelateDB takes a moment, so the first backend request waits here for
 * `GET /health` instead of failing with "server unreachable". Browsers and builds with an
 * external `TRAILGRAPH_BACKEND_URL` never wait.
 */

import { EMBEDDED_BACKEND_URL } from "./endpoint-config.js";
import { sendHttpRequest } from "./http-client.js";

/** How long the app waits for the embedded server after start (RelateDB open, demo seed). */
export const EMBEDDED_BACKEND_START_TIMEOUT_MS = 20000;
const HEALTH_POLL_INTERVAL_MS = 250;
const HEALTH_REQUEST_TIMEOUT_MS = 1500;

let readinessPromise = null;

async function pollHealth() {
  const startedAt = Date.now();
  let lastError = null;
  while (Date.now() - startedAt < EMBEDDED_BACKEND_START_TIMEOUT_MS) {
    try {
      const reply = await sendHttpRequest({ url: EMBEDDED_BACKEND_URL + "/health", timeoutMs: HEALTH_REQUEST_TIMEOUT_MS });
      if (reply.ok) {
        console.info("[embedded] TrailGraph server ready at " + EMBEDDED_BACKEND_URL + " after " + (Date.now() - startedAt) + " ms");
        return true;
      }
      lastError = new Error("HTTP " + reply.status);
    } catch (healthError) {
      lastError = healthError;
    }
    await new Promise((resolve) => setTimeout(resolve, HEALTH_POLL_INTERVAL_MS));
  }
  console.error(
    "[embedded] TrailGraph server at " + EMBEDDED_BACKEND_URL + " did not start within " + EMBEDDED_BACKEND_START_TIMEOUT_MS / 1000 + " s:",
    lastError && lastError.message,
  );
  return false;
}

/**
 * Resolves `true` once the embedded server answers, `false` after the start timeout. A failed
 * wait is not cached, so a later request tries again (Android may have restarted the server).
 */
export function waitForEmbeddedBackend() {
  if (!readinessPromise) {
    readinessPromise = pollHealth().then((isReady) => {
      if (!isReady) readinessPromise = null;
      return isReady;
    });
  }
  return readinessPromise;
}
