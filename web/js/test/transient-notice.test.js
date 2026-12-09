import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createTransientNotice, NOTICE_VISIBLE_MS } from "../transient-notice.js";

/** A notice over fake timers: `elapse(ms)` runs the timers that are due. */
function createFakeNotice() {
  const visibleTexts = [];
  let currentText = null;
  let now = 0;
  let pendingTimers = [];
  const notice = createTransientNotice({
    render: (text) => {
      currentText = text;
      visibleTexts.push(text);
    },
    hide: () => {
      currentText = null;
    },
    setTimer: (callback, delayMs) => {
      const timer = { callback, dueAt: now + delayMs };
      pendingTimers.push(timer);
      return timer;
    },
    clearTimer: (timer) => {
      pendingTimers = pendingTimers.filter((pendingTimer) => pendingTimer !== timer);
    },
  });
  return {
    notice,
    visibleTexts,
    currentText: () => currentText,
    elapse(milliseconds) {
      now += milliseconds;
      const dueTimers = pendingTimers.filter((timer) => timer.dueAt <= now);
      pendingTimers = pendingTimers.filter((timer) => timer.dueAt > now);
      dueTimers.forEach((timer) => timer.callback());
    },
    pendingTimerCount: () => pendingTimers.length,
  };
}

describe("transient notices (status line, toast)", () => {
  it("hide by themselves three seconds after the last message", () => {
    const fake = createFakeNotice();
    assert.equal(NOTICE_VISIBLE_MS, 3000);
    fake.notice.show("Route: Pinned position → Dropped Pin · 420 m");
    assert.equal(fake.currentText(), "Route: Pinned position → Dropped Pin · 420 m");
    fake.elapse(2000);
    fake.notice.show("Route: Pinned position → Dropped Pin · 380 m");
    fake.elapse(2000);
    assert.equal(fake.currentText(), "Route: Pinned position → Dropped Pin · 380 m", "a new message restarts the clock");
    fake.elapse(1000);
    assert.equal(fake.currentText(), null);
    assert.equal(fake.pendingTimerCount(), 0);
  });

  it("hide at once when touched, and an empty message hides too", () => {
    const fake = createFakeNotice();
    fake.notice.show("Paths rebuilt: 821 paths");
    fake.notice.dismiss();
    assert.equal(fake.currentText(), null);
    assert.equal(fake.pendingTimerCount(), 0, "no stale timer left behind");
    fake.notice.show("Saved");
    fake.notice.show("");
    assert.equal(fake.currentText(), null);
    assert.equal(fake.pendingTimerCount(), 0);
  });

  it("are tap-dismissable on the main screen", () => {
    const stateSource = readFileSync(new URL("../state.js", import.meta.url), "utf8");
    assert.match(stateSource, /createElementNotice\("status-line"/);
    assert.match(stateSource, /createElementNotice\("toast"/);
    assert.match(stateSource, /addEventListener\("click", \(\) => notice\.dismiss\(\)\)/);
  });
});
