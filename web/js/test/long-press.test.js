import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { createLongPressDetector, LONG_PRESS_HOLD_MS, LONG_PRESS_SLOP_PX } from "../long-press.js";

function createDetectorWithTimers() {
  const pending = new Map();
  let nextTimerId = 1;
  const presses = [];
  const detector = createLongPressDetector({
    onLongPress: (press) => presses.push(press),
    setTimer: (callback, delayMs) => {
      const timerId = nextTimerId++;
      pending.set(timerId, { callback, delayMs });
      return timerId;
    },
    clearTimer: (timerId) => pending.delete(timerId),
  });
  const elapse = () => {
    const due = [...pending.values()];
    pending.clear();
    due.forEach((timer) => timer.callback());
  };
  return { detector, presses, elapse, pending };
}

describe("Long-press detection (dropped pin gesture)", () => {
  it("fires once for one finger held still for the hold time", () => {
    const { detector, presses, elapse, pending } = createDetectorWithTimers();
    detector.pointerDown({ pointerId: 1, x: 100, y: 200 });
    assert.equal([...pending.values()][0].delayMs, LONG_PRESS_HOLD_MS);
    detector.pointerMove({ pointerId: 1, x: 104, y: 203 });
    elapse();
    assert.deepEqual(presses, [{ pointerId: 1, x: 100, y: 200 }]);
    detector.pointerEnd({ pointerId: 1 });
    elapse();
    assert.equal(presses.length, 1);
  });

  it("is cancelled by a lift before the hold time, a drag, or a second finger", () => {
    const lifted = createDetectorWithTimers();
    lifted.detector.pointerDown({ pointerId: 1, x: 0, y: 0 });
    lifted.detector.pointerEnd({ pointerId: 1 });
    lifted.elapse();
    assert.equal(lifted.presses.length, 0, "a tap is not a long-press");

    const dragged = createDetectorWithTimers();
    dragged.detector.pointerDown({ pointerId: 1, x: 0, y: 0 });
    dragged.detector.pointerMove({ pointerId: 1, x: LONG_PRESS_SLOP_PX + 1, y: 0 });
    dragged.elapse();
    assert.equal(dragged.presses.length, 0, "a pan is not a long-press");

    const pinched = createDetectorWithTimers();
    pinched.detector.pointerDown({ pointerId: 1, x: 0, y: 0 });
    pinched.detector.pointerDown({ pointerId: 2, x: 80, y: 0 });
    pinched.elapse();
    assert.equal(pinched.presses.length, 0, "a pinch is not a long-press");
    pinched.detector.pointerEnd({ pointerId: 2 });
    pinched.detector.pointerEnd({ pointerId: 1 });
    pinched.detector.pointerDown({ pointerId: 3, x: 5, y: 5 });
    pinched.elapse();
    assert.equal(pinched.presses.length, 1, "a fresh single finger after the pinch works again");
  });

  it("ignores another finger's movement", () => {
    const { detector, presses, elapse } = createDetectorWithTimers();
    detector.pointerDown({ pointerId: 1, x: 0, y: 0 });
    detector.pointerMove({ pointerId: 9, x: 500, y: 500 });
    elapse();
    assert.equal(presses.length, 1);
  });
});
