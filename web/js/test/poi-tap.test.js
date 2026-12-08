import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  chooseClickTolerancePx,
  findNearestPoiTarget,
  isTapGesture,
  isTrailingClickOfTap,
  POI_HIT_TARGET_RADIUS_PX,
  POI_NEAREST_TAP_RADIUS_PX,
  TAP_SLOP_PX,
} from "../poi-tap.js";

const candidates = [
  { nodeId: "gate", point: { x: 100, y: 100 } },
  { nodeId: "toilet", point: { x: 127, y: 100 } },
  { nodeId: "far", point: { x: 300, y: 300 } },
];

describe("POI tap targets", () => {
  it("gives every POI at least a 44×44 px target and a wider nearest-tap radius", () => {
    assert.ok(POI_HIT_TARGET_RADIUS_PX * 2 >= 44);
    assert.ok(POI_NEAREST_TAP_RADIUS_PX >= 24 && POI_NEAREST_TAP_RADIUS_PX <= 28);
  });

  it("resolves a tap to the nearest dot, not the first or topmost", () => {
    assert.equal(findNearestPoiTarget({ x: 109, y: 100 }, candidates).nodeId, "gate");
    assert.equal(findNearestPoiTarget({ x: 118, y: 100 }, candidates).nodeId, "toilet");
    assert.equal(findNearestPoiTarget({ x: 100, y: 126 }, candidates).nodeId, "gate");
  });

  it("ignores taps beyond the radius and bad input", () => {
    assert.equal(findNearestPoiTarget({ x: 100, y: 140 }, candidates), null);
    assert.equal(findNearestPoiTarget({ x: Number.NaN, y: 0 }, candidates), null);
    assert.equal(findNearestPoiTarget({ x: 0, y: 0 }, []), null);
  });
});

describe("tap gestures", () => {
  const down = { x: 50, y: 50, timeMs: 1000 };
  it("accepts finger roll up to the slop and rejects drags, long presses and pinches", () => {
    assert.equal(isTapGesture(down, { x: 56, y: 58, timeMs: 1120 }), true); // 10 px
    assert.equal(isTapGesture(down, { x: 50 + TAP_SLOP_PX + 1, y: 50, timeMs: 1120 }), false);
    assert.equal(isTapGesture(down, { x: 50, y: 50, timeMs: 1700 }), false);
    assert.equal(isTapGesture(down, { x: 50, y: 50, timeMs: 1100 }, 2), false);
  });

  it("drops only the browser's trailing click on the same spot", () => {
    const lastTap = { x: 80, y: 80, timeMs: 2000 };
    assert.equal(isTrailingClickOfTap(lastTap, { x: 84, y: 82 }, 2150), true);
    assert.equal(isTrailingClickOfTap(lastTap, { x: 200, y: 80 }, 2150), false);
    assert.equal(isTrailingClickOfTap(lastTap, { x: 84, y: 82 }, 2600), false);
    assert.equal(isTrailingClickOfTap(null, { x: 84, y: 82 }, 2100), false);
  });

  it("uses a touch-friendly click tolerance only for coarse pointers", () => {
    assert.equal(chooseClickTolerancePx(true), 8);
    assert.equal(chooseClickTolerancePx(false), 3);
  });
});
