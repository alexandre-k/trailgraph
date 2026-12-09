/**
 * Waiting for a map scan that runs as a background job on the server (pure).
 *
 * A scan on the phone takes minutes (a ski board: CV, then a VLM request for the POIs and one per
 * strip of six labels, pictograms and run badges; 3–6 min on the embedded server), longer than an
 * HTTP request should be held open. So `POST /api/maps` is sent with `Prefer: respond-async`: the
 * server answers `202 Accepted` with a `status_url` at once, and `waitForScanJob` polls it with
 * short requests until the job is `done`, then hands back the HTTP status and body the synchronous
 * call would have answered. A server that ignores the header answers the scan itself, which is
 * passed through unchanged.
 */

/** Request header asking the server to run the scan as a job. */
export const SCAN_JOB_REQUEST_HEADERS = Object.freeze({ Prefer: "respond-async" });

export const SCAN_JOB_LIMITS = Object.freeze({
  /** Upload and acceptance of the scan (the photo travels once). */
  startTimeoutMs: 120000,
  /** Between two polls. */
  pollIntervalMs: 2000,
  /** One poll (the server answers from memory). */
  pollTimeoutMs: 15000,
  /** Polls in a row that may go unanswered (server busy, Wi-Fi hiccup) before giving up. */
  maxMissedPolls: 15,
  /** A scan that is still running after this long is abandoned by the client. */
  maxWaitMs: 30 * 60 * 1000,
});

/** True when `startResponse` (`{ ok, status, json }`) accepted a background job. */
export function isAcceptedScanJob(startResponse) {
  return Boolean(
    startResponse && startResponse.status === 202 && startResponse.json && typeof startResponse.json.status_url === "string",
  );
}

function failedScan(message) {
  return { ok: false, status: 0, json: { error: message } };
}

/**
 * Poll the job `startResponse` accepted until it is done. `fetchStatus(statusUrl, timeoutMs)`
 * resolves like `getJson` (`{ ok, status, json }`, or null when the server cannot be reached);
 * `onProgress(elapsedMs)` reports the server's time spent so far. Resolves `{ ok, status, json }`
 * with the scan's own HTTP status and body, or a failure whose `json.error` says what happened.
 * A response that is not an accepted job is returned as it is.
 */
export async function waitForScanJob(
  startResponse,
  { fetchStatus, wait = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds)), now = () => Date.now(), onProgress = () => {}, limits = SCAN_JOB_LIMITS },
) {
  if (!isAcceptedScanJob(startResponse)) return startResponse;
  const statusUrl = startResponse.json.status_url;
  const startedAt = now();
  let missedPolls = 0;
  for (;;) {
    await wait(limits.pollIntervalMs);
    const polled = await fetchStatus(statusUrl, limits.pollTimeoutMs);
    if (polled && polled.status === 404) {
      return failedScan(
        "the TrailGraph server lost this scan (it restarted while scanning — on a phone, Android stops it when the app " +
          "stays in the background); scan the map again and keep the app open",
      );
    }
    if (polled && polled.ok && polled.json && polled.json.status === "done") {
      const httpStatus = Number(polled.json.http_status) || 0;
      return { ok: httpStatus >= 200 && httpStatus < 300, status: httpStatus, json: polled.json.result || {} };
    }
    if (polled && polled.ok && polled.json && polled.json.status === "running") {
      missedPolls = 0;
      onProgress(Number(polled.json.elapsed_ms) || now() - startedAt);
    } else {
      missedPolls += 1;
      if (missedPolls >= limits.maxMissedPolls) {
        return failedScan(
          "the TrailGraph server stopped answering during the scan (" + missedPolls + " status checks unanswered); " +
            "check History in a moment, the map may still have been saved",
        );
      }
    }
    if (now() - startedAt > limits.maxWaitMs) {
      return failedScan(
        "the scan is still running after " + Math.round(limits.maxWaitMs / 60000) + " min; check History later",
      );
    }
  }
}
