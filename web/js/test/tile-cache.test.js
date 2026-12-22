import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  TILE_REFRESH_AFTER_MILLISECONDS,
  isCachedTileStale,
  planTileLoad,
  selectTilesToEvict,
} from "../tile-cache.js";

function usageRecord(url, lastUsedAtMs, byteLength = 100) {
  return { url, lastUsedAtMs, byteLength };
}

describe("selectTilesToEvict", () => {
  it("keeps everything while the cache is within its limits", () => {
    const usageRecords = [usageRecord("a", 1), usageRecord("b", 2)];
    assert.deepEqual(selectTilesToEvict(usageRecords, { maxBytes: 1000, maxTiles: 10 }), []);
  });

  it("evicts the least recently used tiles first, down to the byte limit minus headroom", () => {
    const usageRecords = [
      usageRecord("newest", 40),
      usageRecord("oldest", 10),
      usageRecord("middle", 20),
      usageRecord("recent", 30),
    ];
    // 400 bytes against a 300-byte limit: the target is 270 bytes, so two tiles go.
    assert.deepEqual(selectTilesToEvict(usageRecords, { maxBytes: 300, maxTiles: 100, headroom: 0.1 }), ["oldest", "middle"]);
  });

  it("evicts by tile count when the count is over its limit", () => {
    const usageRecords = Array.from({ length: 12 }, (_, order) => usageRecord("tile-" + order, order, 1));
    const evictedUrls = selectTilesToEvict(usageRecords, { maxBytes: 1e9, maxTiles: 10, headroom: 0.2 });
    assert.deepEqual(evictedUrls, ["tile-0", "tile-1", "tile-2", "tile-3"]);
  });

  it("keeps the region used last when an old region fills the cache", () => {
    const oldRegion = Array.from({ length: 50 }, (_, order) => usageRecord("old-" + order, 1000 + order));
    const lastRegion = Array.from({ length: 10 }, (_, order) => usageRecord("last-" + order, 9000 + order));
    const evictedUrls = selectTilesToEvict([...lastRegion, ...oldRegion], { maxBytes: 3000, maxTiles: 1000 });
    assert.ok(evictedUrls.every((url) => url.startsWith("old-")));
    assert.ok(evictedUrls.length > 0);
  });
});

describe("isCachedTileStale", () => {
  it("is fresh within the refresh age and stale after it", () => {
    const storedAtMs = 1_000_000;
    assert.equal(isCachedTileStale(storedAtMs, storedAtMs + TILE_REFRESH_AFTER_MILLISECONDS - 1), false);
    assert.equal(isCachedTileStale(storedAtMs, storedAtMs + TILE_REFRESH_AFTER_MILLISECONDS), true);
  });

  it("treats a missing store time as stale", () => {
    assert.equal(isCachedTileStale(undefined, 5), true);
  });
});

describe("planTileLoad", () => {
  const nowMs = 10 * TILE_REFRESH_AFTER_MILLISECONDS;

  it("downloads a tile that is not stored, online or not", () => {
    assert.equal(planTileLoad({ hasCachedTile: false, online: true, nowMs }), "network");
    assert.equal(planTileLoad({ hasCachedTile: false, online: false, nowMs }), "network");
  });

  it("shows a fresh stored tile without downloading it", () => {
    assert.equal(planTileLoad({ hasCachedTile: true, cachedStoredAtMs: nowMs - 1000, online: true, nowMs }), "cache");
  });

  it("shows an old stored tile and refreshes it when online", () => {
    const cachedStoredAtMs = nowMs - 2 * TILE_REFRESH_AFTER_MILLISECONDS;
    assert.equal(planTileLoad({ hasCachedTile: true, cachedStoredAtMs, online: true, nowMs }), "cache-then-network");
  });

  it("never downloads a stored tile while the device is offline", () => {
    const cachedStoredAtMs = nowMs - 2 * TILE_REFRESH_AFTER_MILLISECONDS;
    assert.equal(planTileLoad({ hasCachedTile: true, cachedStoredAtMs, online: false, nowMs }), "cache");
  });
});
