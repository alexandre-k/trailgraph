import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  easeOutCubic,
  interpolateBearing,
  isNorthUp,
  normalizeBearingDegrees,
  shortestRotationDegrees,
} from "../map-orientation.js";

describe("map bearing math", () => {
  it("normalizes into [0, 360)", () => {
    assert.equal(normalizeBearingDegrees(-90), 270);
    assert.equal(normalizeBearingDegrees(725), 5);
    assert.equal(normalizeBearingDegrees(NaN), 0);
  });
  it("rotates the short way round", () => {
    assert.equal(shortestRotationDegrees(350, 0), 10);
    assert.equal(shortestRotationDegrees(10, 0), -10);
    assert.equal(shortestRotationDegrees(0, 180), 180);
  });
  it("eases to north and detects north-up", () => {
    assert.equal(easeOutCubic(0), 0);
    assert.equal(easeOutCubic(1), 1);
    assert.equal(interpolateBearing(300, 0, 1), 0);
    assert.ok(interpolateBearing(300, 0, 0.5) > 300);
    assert.equal(isNorthUp(359.8), true);
    assert.equal(isNorthUp(12), false);
  });
});
