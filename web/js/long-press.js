/**
 * Long-press detection from pointer events (touch and pen), free of Leaflet and the DOM.
 *
 * Browsers disagree on turning a held finger into `contextmenu`: Chrome on Android does, Safari
 * on iOS does not (Leaflet simulates it there), desktop Firefox with touch does not. The dropped
 * pin (`route-target.js`) needs the gesture everywhere, so it is detected here: one finger held
 * `holdMs` without travelling more than `slopPx`. A second finger (pinch, rotate), a drag or a lift
 * before the hold time cancels it.
 */

import { TAP_SLOP_PX } from "./poi-tap.js";

/** How long a finger must rest for a long-press (close to Android's 500 ms system long-press). */
export const LONG_PRESS_HOLD_MS = 550;
/** Finger travel that turns a press into a drag. */
export const LONG_PRESS_SLOP_PX = TAP_SLOP_PX;

/**
 * Feed `pointerDown` / `pointerMove` / `pointerEnd` with `{ pointerId, x, y }` (client px);
 * `onLongPress({ pointerId, x, y })` fires once with the press position when the hold completes.
 */
export function createLongPressDetector({
  onLongPress,
  holdMs = LONG_PRESS_HOLD_MS,
  slopPx = LONG_PRESS_SLOP_PX,
  setTimer = setTimeout,
  clearTimer = clearTimeout,
}) {
  const fingersDown = new Set();
  let press = null;
  let holdTimer = null;

  function cancel() {
    if (holdTimer !== null) clearTimer(holdTimer);
    holdTimer = null;
    press = null;
  }

  return {
    pointerDown({ pointerId, x, y }) {
      fingersDown.add(pointerId);
      cancel();
      // Only a lone finger can long-press; a second one makes the gesture a pinch or a turn.
      if (fingersDown.size !== 1) return;
      press = { pointerId, x, y };
      holdTimer = setTimer(() => {
        holdTimer = null;
        const completedPress = press;
        press = null;
        if (completedPress) onLongPress(completedPress);
      }, holdMs);
    },
    pointerMove({ pointerId, x, y }) {
      if (press && press.pointerId === pointerId && Math.hypot(x - press.x, y - press.y) > slopPx) cancel();
    },
    pointerEnd({ pointerId }) {
      fingersDown.delete(pointerId);
      if (press && press.pointerId === pointerId) cancel();
    },
    isPressing() {
      return press !== null;
    },
    cancel,
  };
}
