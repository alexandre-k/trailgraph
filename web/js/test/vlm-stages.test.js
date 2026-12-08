import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildVlmStageFlags,
  describeVlmStages,
  loadVlmStages,
  normalizeVlmStages,
  saveVlmStages,
  usesAnyVlmStage,
  VLM_STAGES_STORAGE_KEY,
} from "../vlm-stages.js";

function memoryStorage() {
  const values = new Map();
  return {
    getItem: (key) => (values.has(key) ? values.get(key) : null),
    setItem: (key, value) => values.set(key, String(value)),
  };
}

describe("VLM stage toggles", () => {
  it("defaults to both stages on", () => {
    assert.deepEqual(normalizeVlmStages(null), { pois: true, paths: true });
    assert.deepEqual(loadVlmStages(memoryStorage()), { pois: true, paths: true });
  });
  it("maps all four combinations onto request flags", () => {
    const combinations = [
      [{ pois: true, paths: true }, { use_vlm_pois: true, use_vlm_paths: true }, "VLM: POIs + paths"],
      [{ pois: true, paths: false }, { use_vlm_pois: true, use_vlm_paths: false }, "VLM: POIs only · CV paths"],
      [{ pois: false, paths: true }, { use_vlm_pois: false, use_vlm_paths: true }, "VLM: paths only · no POIs"],
      [{ pois: false, paths: false }, { use_vlm_pois: false, use_vlm_paths: false }, "No VLM · anchors + CV only (instant, no credit)"],
    ];
    combinations.forEach(([stages, flags, description]) => {
      assert.deepEqual(buildVlmStageFlags(stages), flags);
      assert.equal(describeVlmStages(stages), description);
    });
    assert.equal(usesAnyVlmStage({ pois: false, paths: false }), false);
  });
  it("persists the selection", () => {
    const storage = memoryStorage();
    saveVlmStages(storage, { pois: false, paths: true });
    assert.equal(storage.getItem(VLM_STAGES_STORAGE_KEY), '{"pois":false,"paths":true}');
    assert.deepEqual(loadVlmStages(storage), { pois: false, paths: true });
  });
});
