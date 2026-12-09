/**
 * Informational boxes on the map (the status line, the toast) carry no actions: they show
 * a message, then get out of the way after `NOTICE_VISIBLE_MS` or as soon as they are
 * touched. Pure: the DOM and the timers are passed in, so the lifecycle is testable.
 */

export const NOTICE_VISIBLE_MS = 3000;

/**
 * @param {{
 *   render: (text: string) => void,
 *   hide: () => void,
 *   setTimer?: (callback: () => void, delayMs: number) => unknown,
 *   clearTimer?: (timerHandle: unknown) => void,
 * }} handlers
 */
export function createTransientNotice({ render, hide, setTimer = setTimeout, clearTimer = clearTimeout }) {
  let hideTimer = null;

  function cancelTimer() {
    if (hideTimer !== null) {
      clearTimer(hideTimer);
      hideTimer = null;
    }
  }

  function dismiss() {
    cancelTimer();
    hide();
  }

  /** Show `text` for `visibleMs` (each new message restarts the clock); empty text hides. */
  function show(text, visibleMs = NOTICE_VISIBLE_MS) {
    cancelTimer();
    if (!text) {
      hide();
      return;
    }
    render(text);
    hideTimer = setTimer(() => {
      hideTimer = null;
      hide();
    }, visibleMs);
  }

  return { show, dismiss };
}
