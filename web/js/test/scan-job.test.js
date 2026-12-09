import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { isAcceptedScanJob, SCAN_JOB_LIMITS, waitForScanJob } from "../scan-job.js";

const ACCEPTED = { ok: true, status: 202, json: { job_id: "job-1", status: "running", status_url: "/api/maps/jobs/job-1" } };

/** Fake clock and server: `replies` are returned one per poll (the last one repeats). */
function fakeServer(replies) {
  let clockMs = 0;
  const polledUrls = [];
  const progress = [];
  return {
    polledUrls,
    progress,
    options: {
      fetchStatus: async (statusUrl, timeoutMs) => {
        assert.equal(timeoutMs, SCAN_JOB_LIMITS.pollTimeoutMs);
        polledUrls.push(statusUrl);
        return replies[Math.min(polledUrls.length - 1, replies.length - 1)];
      },
      wait: async (milliseconds) => {
        clockMs += milliseconds;
      },
      now: () => clockMs,
      onProgress: (elapsedMs) => progress.push(elapsedMs),
    },
  };
}

const running = (elapsedMs) => ({ ok: true, status: 200, json: { status: "running", elapsed_ms: elapsedMs } });

describe("Waiting for a background map scan", () => {
  it("polls the job until done and returns the scan's own status and body", async () => {
    const created = { id: "map-1", name: "Hakuba" };
    const server = fakeServer([
      running(2000),
      running(4000),
      null,
      running(8000),
      { ok: true, status: 200, json: { status: "done", http_status: 201, result: created } },
    ]);
    const scan = await waitForScanJob(ACCEPTED, server.options);
    assert.deepEqual(scan, { ok: true, status: 201, json: created });
    assert.deepEqual(server.polledUrls, Array(5).fill("/api/maps/jobs/job-1"));
    assert.deepEqual(server.progress, [2000, 4000, 8000]);
  });

  it("a scan that ran for 6 minutes (a ski board on a phone) still arrives", async () => {
    const pollsIn6Minutes = (6 * 60 * 1000) / SCAN_JOB_LIMITS.pollIntervalMs;
    const replies = Array.from({ length: pollsIn6Minutes }, (_, pollIndex) => running((pollIndex + 1) * 2000));
    replies.push({ ok: true, status: 200, json: { status: "done", http_status: 201, result: { id: "map-ski" } } });
    const scan = await waitForScanJob(ACCEPTED, fakeServer(replies).options);
    assert.equal(scan.ok, true);
    assert.equal(scan.json.id, "map-ski");
  });

  it("a failed scan keeps its HTTP status and error", async () => {
    const server = fakeServer([{ ok: true, status: 200, json: { status: "done", http_status: 422, result: { error: "rectification: pin 3 folds the map over" } } }]);
    const scan = await waitForScanJob(ACCEPTED, server.options);
    assert.deepEqual(scan, { ok: false, status: 422, json: { error: "rectification: pin 3 folds the map over" } });
  });

  it("a job the server no longer knows (it was restarted, e.g. killed in the background) says so", async () => {
    const scan = await waitForScanJob(ACCEPTED, fakeServer([running(2000), { ok: false, status: 404, json: { error: "no such scan job" } }]).options);
    assert.equal(scan.ok, false);
    assert.match(scan.json.error, /lost this scan .*keep the app open/);
  });

  it("gives up after many unanswered polls in a row, pointing at History", async () => {
    const server = fakeServer([running(2000), null]);
    const scan = await waitForScanJob(ACCEPTED, server.options);
    assert.equal(scan.ok, false);
    assert.match(scan.json.error, /stopped answering .*15 status checks.*History/);
    assert.equal(server.polledUrls.length, 1 + SCAN_JOB_LIMITS.maxMissedPolls);
  });

  it("passes through a server that answered the scan itself, an error, or no server", async () => {
    const created = { ok: true, status: 201, json: { id: "map-old-server" } };
    const server = fakeServer([]);
    assert.equal(await waitForScanJob(created, server.options), created);
    const noCredits = { ok: false, status: 402, json: { error: "no scan credits left" } };
    assert.equal(await waitForScanJob(noCredits, server.options), noCredits);
    assert.equal(await waitForScanJob(null, server.options), null);
    assert.equal(server.polledUrls.length, 0);
    assert.equal(isAcceptedScanJob({ ok: true, status: 202, json: {} }), false);
  });
});
