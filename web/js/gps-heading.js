/**
 * Direction of travel for the user puck (pure). The GNSS chip reports a course over ground in
 * `GeolocationCoordinates.heading` (degrees clockwise from true North) only while the phone moves;
 * it is `null` or `NaN` at rest, and at walking pace below about 0.5 m/s it swings at random
 * because the position noise is as large as the step. So:
 *
 * - a fix updates the heading only when it carries a finite heading and a speed of at least
 *   `HEADING_MIN_SPEED_METERS_PER_SECOND` (a fix without a speed but with a heading is trusted:
 *   some chips report one without the other);
 * - the last good heading is kept for `HEADING_HOLD_MILLISECONDS` (a stop at a crossing keeps the
 *   arrow), then the puck falls back to the plain dot;
 * - on screen the arrow turns by heading + where North is on screen (map bearing plus, on the Map
 *   view, the photo's own North offset), because the puck itself never rotates with the map.
 */

/** Below this speed the course over ground is noise. */
export const HEADING_MIN_SPEED_METERS_PER_SECOND = 0.5;
/** How long the last good heading is still shown after the phone stops reporting one. */
export const HEADING_HOLD_MILLISECONDS = 20000;

/**
 * Course of a fix (`{ heading, speed }`, a `GeolocationCoordinates` or a stored fix) in degrees
 * clockwise from true North, or null when the chip has no usable course.
 */
export function courseFromFix(fix) {
  if (!fix) return null;
  const heading = fix.heading;
  if (typeof heading !== "number" || !Number.isFinite(heading)) return null;
  const speed = fix.speed;
  const hasSpeed = typeof speed === "number" && Number.isFinite(speed);
  if (hasSpeed && speed < HEADING_MIN_SPEED_METERS_PER_SECOND) return null;
  return wrapDegrees(heading);
}

/**
 * Heading state after a fix: `{ degrees, receivedAt }` of the newest usable course, or the previous
 * state while it is held, or null.
 */
export function nextHeadingState(previousState, fix, nowMilliseconds) {
  const course = courseFromFix(fix);
  if (course !== null) return { degrees: course, receivedAt: nowMilliseconds };
  return isHeadingCurrent(previousState, nowMilliseconds) ? previousState : null;
}

/** Whether a heading state is still recent enough to draw the arrow. */
export function isHeadingCurrent(headingState, nowMilliseconds) {
  return (
    Boolean(headingState) &&
    Number.isFinite(headingState.degrees) &&
    nowMilliseconds - headingState.receivedAt <= HEADING_HOLD_MILLISECONDS
  );
}

/** Milliseconds until a heading state expires (0 when it already has). */
export function headingExpiresInMilliseconds(headingState, nowMilliseconds) {
  if (!isHeadingCurrent(headingState, nowMilliseconds)) return 0;
  return Math.max(0, headingState.receivedAt + HEADING_HOLD_MILLISECONDS - nowMilliseconds);
}

/**
 * Screen rotation of the arrow, clockwise from screen-up: the heading measured from North, plus
 * where North points on screen.
 */
export function puckArrowRotationDegrees(headingDegrees, northOnScreenDegrees) {
  return wrapDegrees(headingDegrees + northOnScreenDegrees);
}

/** An angle in [0, 360). */
function wrapDegrees(degrees) {
  if (degrees >= 0 && degrees < 360) return degrees;
  const wrapped = ((degrees % 360) + 360) % 360;
  return wrapped >= 360 ? 0 : wrapped;
}
