import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import {
  VLM_REPLY_CACHE_STORAGE_KEY,
  readCachedVlmReply,
  sha256Hex,
  storeCachedVlmReply,
  vlmReplyCacheKey,
} from "../vlm-reply-cache.js";
import { planVlmImageCrop, uncropDirectPlan } from "../vlm-direct.js";

function createMemoryStorage({ quotaBytes = Infinity } = {}) {
  const items = new Map();
  return {
    items,
    getItem: (key) => (items.has(key) ? items.get(key) : null),
    setItem: (key, value) => {
      if (String(value).length > quotaBytes) throw new Error("QuotaExceededError");
      items.set(key, String(value));
    },
  };
}

describe("on-device VLM reply cache", () => {
  it("keys on the endpoint and the whole request, with SHA-256", async () => {
    assert.equal(
      await sha256Hex("abc", webcrypto.subtle),
      "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    );
    const body = { model: "m", messages: [{ role: "user", content: "read" }] };
    const key = await vlmReplyCacheKey("https://a/v1/chat/completions", body, webcrypto.subtle);
    assert.equal(key, await vlmReplyCacheKey("https://a/v1/chat/completions", { ...body }, webcrypto.subtle));
    assert.notEqual(key, await vlmReplyCacheKey("https://b/v1/chat/completions", body, webcrypto.subtle));
    assert.notEqual(key, await vlmReplyCacheKey("https://a/v1/chat/completions", { ...body, model: "n" }, webcrypto.subtle));
    // No Web Crypto (plain http from another machine): no key, so nothing is kept.
    assert.equal(await vlmReplyCacheKey("https://a", body, null), null);
  });

  it("gives back kept replies and drops the oldest beyond the limit", () => {
    const storage = createMemoryStorage();
    assert.equal(readCachedVlmReply(storage, "k1"), null);
    storeCachedVlmReply(storage, "k1", '{"pois":[]}', { now: 1, maxEntries: 2 });
    storeCachedVlmReply(storage, "k2", '{"rows":[]}', { now: 2, maxEntries: 2 });
    storeCachedVlmReply(storage, "k3", '{"map_type":"ski"}', { now: 3, maxEntries: 2 });
    assert.equal(readCachedVlmReply(storage, "k1"), null);
    assert.equal(readCachedVlmReply(storage, "k2"), '{"rows":[]}');
    assert.equal(readCachedVlmReply(storage, "k3"), '{"map_type":"ski"}');
    assert.equal(readCachedVlmReply(null, "k3"), null);
    storage.setItem(VLM_REPLY_CACHE_STORAGE_KEY, "not json");
    assert.equal(readCachedVlmReply(storage, "k3"), null);
  });

  it("makes room when storage is full and never throws", () => {
    const storage = createMemoryStorage({ quotaBytes: 400 });
    const reply = "x".repeat(60);
    for (let index = 0; index < 8; index += 1) storeCachedVlmReply(storage, "key" + index, reply, { now: index });
    assert.equal(readCachedVlmReply(storage, "key7"), reply);
    assert.ok(storage.items.get(VLM_REPLY_CACHE_STORAGE_KEY).length <= 400);
    storeCachedVlmReply(createMemoryStorage({ quotaBytes: 10 }), "big", reply);
  });
});

describe("whole-map VLM image crop", () => {
  it("cuts to the park map with a margin and maps answers back", () => {
    const region = { width: 500, height: 250, labelBounds: [100, 50, 400, 200] };
    const cropPlan = planVlmImageCrop({ imageWidth: 1000, imageHeight: 500, region });
    assert.deepEqual(
      [cropPlan.sourceX, cropPlan.sourceY, cropPlan.sourceWidth, cropPlan.sourceHeight],
      [180, 80, 640, 340],
    );
    assert.deepEqual([cropPlan.outputWidth, cropPlan.outputHeight], [640, 340]);
    assert.deepEqual(cropPlan.cropUv, [0.18, 0.16, 0.82, 0.84]);
    const plan = uncropDirectPlan(
      {
        pois: [{ name: "Gate", uv: [0.25, 1] }],
        paths: [{ kind: "walkway", uvPoints: [[0, 0], [1, 1]] }],
        mapBbox: { minU: 0, minV: 0, maxU: 1, maxV: 1 },
        coordinateSpace: "grid",
      },
      cropPlan.cropUv,
    );
    const near = (actual, expected) => actual.every((value, index) => Math.abs(value - expected[index]) < 1e-9);
    assert.ok(near(plan.pois[0].uv, [0.34, 0.84]));
    assert.ok(near(plan.paths[0].uvPoints[0], [0.18, 0.16]) && near(plan.paths[0].uvPoints[1], [0.82, 0.84]));
    const { minU, minV, maxU, maxV } = plan.mapBbox;
    assert.ok(near([minU, minV, maxU, maxV], [0.18, 0.16, 0.82, 0.84]));
    assert.equal(plan.coordinateSpace, "grid");
  });

  it("keeps the whole frame when cropping saves little, and scales big photos to 1280 px", () => {
    const almostAll = { width: 2000, height: 1000, labelBounds: [20, 10, 1990, 995] };
    const cropPlan = planVlmImageCrop({ imageWidth: 2000, imageHeight: 1000, region: almostAll });
    assert.deepEqual(cropPlan.cropUv, [0, 0, 1, 1]);
    assert.deepEqual([cropPlan.outputWidth, cropPlan.outputHeight], [1280, 640]);
    const noRegion = planVlmImageCrop({ imageWidth: 800, imageHeight: 600 });
    assert.deepEqual([noRegion.sourceWidth, noRegion.outputWidth, noRegion.outputHeight], [800, 800, 600]);
    assert.deepEqual(uncropDirectPlan({ pois: [], paths: [], mapBbox: null }, noRegion.cropUv).mapBbox, null);
  });
});
