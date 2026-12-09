import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  courseFromFix,
  headingExpiresInMilliseconds,
  HEADING_HOLD_MILLISECONDS,
  isHeadingCurrent,
  nextHeadingState,
  puckArrowRotationDegrees,
} from "../gps-heading.js";

describe("GNSS course for the puck arrow", () => {
  it("takes the chip's course only while the phone moves", () => {
    assert.equal(courseFromFix({ heading: 87.4, speed: 1.3 }), 87.4);
    assert.equal(courseFromFix({ heading: 87.4, speed: 0.2 }), null, "walking-pace noise");
    assert.equal(courseFromFix({ heading: null, speed: 1.3 }), null, "at rest the chip reports none");
    assert.equal(courseFromFix({ heading: Number.NaN, speed: 0 }), null);
    assert.equal(courseFromFix({ heading: 200, speed: null }), 200, "a course without a speed is trusted");
    assert.equal(courseFromFix({ heading: 360, speed: 2 }), 0);
    assert.equal(courseFromFix({ heading: -90, speed: 2 }), 270);
    assert.equal(courseFromFix(null), null);
  });

  it("holds the last course for a while, then drops back to the dot", () => {
    const moving = nextHeadingState(null, { heading: 45, speed: 1.5 }, 1000);
    assert.deepEqual(moving, { degrees: 45, receivedAt: 1000 });
    const stopped = nextHeadingState(moving, { heading: null, speed: 0 }, 1000 + HEADING_HOLD_MILLISECONDS - 1);
    assert.equal(stopped, moving, "a stop at a crossing keeps the arrow");
    assert.equal(headingExpiresInMilliseconds(stopped, 1000 + HEADING_HOLD_MILLISECONDS - 1), 1);
    assert.equal(nextHeadingState(moving, { heading: null, speed: 0 }, 1001 + HEADING_HOLD_MILLISECONDS), null);
    assert.equal(isHeadingCurrent(null, 0), false);
    assert.equal(headingExpiresInMilliseconds(null, 0), 0);
  });

  it("turns the arrow by the course plus where North is on screen", () => {
    assert.equal(puckArrowRotationDegrees(90, 0), 90, "North-up map: heading east points right");
    // The map turned so North points left on screen (bearing −90°): heading east points up.
    assert.equal(puckArrowRotationDegrees(90, 270), 0);
    // Map view of a panorama whose North is 111.8° clockwise on screen, walking north.
    assert.ok(Math.abs(puckArrowRotationDegrees(0, 111.8) - 111.8) < 1e-9);
    assert.equal(puckArrowRotationDegrees(350, 20), 10);
  });
});
