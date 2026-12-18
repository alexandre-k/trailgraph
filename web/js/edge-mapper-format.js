/**
 * Pure helpers of the Edge Mapper tab: formatting, tag text, compass heading, GPS fixes,
 * selections and export paths. No DOM and no network, so `node --test` covers them.
 */

/** Statuses of a record, in the order the Records list groups them, with their labels. */
export const RECORD_STATUS_LABELS = Object.freeze({
  draft_offline: "Draft",
  ai_enriched: "Enriched",
  ready_to_upload: "Ready",
  uploaded: "Submitted",
});

export const RECORD_FILTERS = Object.freeze(["all", "draft_offline", "ai_enriched", "ready_to_upload", "uploaded"]);

/** Export formats the server writes, with the file extension and MIME type of each. */
export const EXPORT_FORMATS = Object.freeze({
  osm: { label: "OSM XML (.osm)", extension: "osm", mimeType: "application/xml" },
  gpx: { label: "GPX (.gpx)", extension: "gpx", mimeType: "application/gpx+xml" },
  geojson: { label: "GeoJSON", extension: "geojson", mimeType: "application/geo+json" },
});

/** Shortest changeset comment the server accepts. */
export const MIN_CHANGESET_COMMENT_CHARS = 10;

/** "850 m" below a kilometre, "3.42 km" above. */
export function formatDistance(meters) {
  const value = Number(meters);
  if (!Number.isFinite(value) || value < 0) return "—";
  if (value < 1000) return Math.round(value) + " m";
  return (value / 1000).toFixed(value < 10000 ? 2 : 1) + " km";
}

/** "42 s", "12 min", "2 h 05 min". */
export function formatDuration(milliseconds) {
  const totalSeconds = Math.round(Number(milliseconds) / 1000);
  if (!Number.isFinite(totalSeconds) || totalSeconds < 0) return "—";
  if (totalSeconds < 60) return totalSeconds + " s";
  const totalMinutes = Math.floor(totalSeconds / 60);
  if (totalMinutes < 60) return totalMinutes + " min";
  const hours = Math.floor(totalMinutes / 60);
  return hours + " h " + String(totalMinutes % 60).padStart(2, "0") + " min";
}

/** "35.66905, 139.69850" (5 decimals ≈ 1 m). */
export function formatCoordinate(latitude, longitude) {
  if (!Number.isFinite(latitude) || !Number.isFinite(longitude)) return "no position";
  return latitude.toFixed(5) + ", " + longitude.toFixed(5);
}

/** A date for lists, in the viewer's locale: "Dec 18, 14:05". */
export function formatTimestamp(milliseconds, locale = undefined) {
  if (!Number.isFinite(milliseconds) || milliseconds <= 0) return "";
  return new Date(milliseconds).toLocaleString(locale, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** `{amenity: "bench"}` → "amenity=bench", one tag per line, keys sorted. */
export function tagsToText(tags) {
  return Object.keys(tags || {})
    .sort()
    .map((key) => key + "=" + tags[key])
    .join("\n");
}

/**
 * Parse "key=value" lines (also "key = value", blank and `#` lines ignored) into a tag map.
 * Returns `{ tags, invalidLines }`; a later line with the same key wins.
 */
export function parseTagText(text) {
  const tags = {};
  const invalidLines = [];
  for (const rawLine of String(text || "").split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const separator = line.indexOf("=");
    const key = separator > 0 ? line.slice(0, separator).trim() : "";
    const value = separator > 0 ? line.slice(separator + 1).trim() : "";
    if (!key || !value || /\s/.test(key)) {
      invalidLines.push(rawLine);
      continue;
    }
    tags[key] = value;
  }
  return { tags, invalidLines };
}

/**
 * Compass heading (0° = North, clockwise) of the device's back camera from a
 * `deviceorientation` / `deviceorientationabsolute` event, corrected for the screen rotation.
 * `null` when the event has no usable direction (no sensor, or relative `alpha` only).
 */
export function headingFromOrientationEvent(orientationEvent, screenAngleDegrees = 0) {
  if (!orientationEvent) return null;
  let heading = null;
  if (Number.isFinite(orientationEvent.webkitCompassHeading)) {
    heading = orientationEvent.webkitCompassHeading;
  } else if (orientationEvent.absolute === true && Number.isFinite(orientationEvent.alpha)) {
    heading = 360 - orientationEvent.alpha;
  } else {
    return null;
  }
  return normalizeDegrees(heading + (Number(screenAngleDegrees) || 0));
}

export function normalizeDegrees(degrees) {
  return ((degrees % 360) + 360) % 360;
}

const CARDINAL_NAMES = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

/** "N", "NE", … for a heading in degrees. */
export function cardinalName(headingDegrees) {
  if (!Number.isFinite(headingDegrees)) return "";
  return CARDINAL_NAMES[Math.round(normalizeDegrees(headingDegrees) / 45) % 8];
}

/**
 * The `GpsFix` body of `POST /api/edge/gps-quality` from a browser `GeolocationPosition`
 * and the previous fix the page kept (or `null`).
 */
export function gpsFixFromPosition(position, previousFix = null) {
  const coordinates = position && position.coords;
  if (!coordinates || !Number.isFinite(coordinates.latitude) || !Number.isFinite(coordinates.longitude)) return null;
  return {
    latitude: coordinates.latitude,
    longitude: coordinates.longitude,
    accuracy_meters: Number.isFinite(coordinates.accuracy) ? coordinates.accuracy : 9999,
    timestamp: Number.isFinite(position.timestamp) ? Math.round(position.timestamp) : Date.now(),
    is_mocked: false,
    previous_latitude: previousFix ? previousFix.latitude : null,
    previous_longitude: previousFix ? previousFix.longitude : null,
    previous_timestamp: previousFix ? previousFix.timestamp : null,
  };
}

/** A recorded route point (`TrailPoint`) from a browser `GeolocationPosition`. */
export function trailPointFromPosition(position) {
  const coordinates = position && position.coords;
  if (!coordinates || !Number.isFinite(coordinates.latitude) || !Number.isFinite(coordinates.longitude)) return null;
  return {
    latitude: coordinates.latitude,
    longitude: coordinates.longitude,
    altitude_meters: Number.isFinite(coordinates.altitude) ? coordinates.altitude : null,
    accuracy_meters: Number.isFinite(coordinates.accuracy) ? coordinates.accuracy : null,
    recorded_at: Number.isFinite(position.timestamp) ? Math.round(position.timestamp) : Date.now(),
  };
}

/** Records whose status matches `filterName` (`"all"` keeps every one). */
export function filterRecords(recordViews, filterName) {
  const views = Array.isArray(recordViews) ? recordViews : [];
  if (!filterName || filterName === "all") return views;
  return views.filter((view) => view && view.record && view.record.status === filterName);
}

/** Count of records per status, plus `all`. */
export function countRecordsByStatus(recordViews) {
  const counts = { all: 0 };
  for (const status of Object.keys(RECORD_STATUS_LABELS)) counts[status] = 0;
  for (const view of recordViews || []) {
    if (!view || !view.record) continue;
    counts.all += 1;
    counts[view.record.status] = (counts[view.record.status] || 0) + 1;
  }
  return counts;
}

/** Query string of `GET /api/edge/export` for a format and a selection (none = everything). */
export function buildExportPath(formatName, recordIds = [], trailIds = []) {
  const parameters = new URLSearchParams({ format: formatName });
  if (recordIds.length) parameters.set("record_ids", recordIds.join(","));
  if (trailIds.length) parameters.set("trail_ids", trailIds.join(","));
  return "/api/edge/export?" + parameters.toString();
}

/** File name of an export: `edge-mapper-2026-12-18.osm`. */
export function buildExportFileName(formatName, date = new Date()) {
  const format = EXPORT_FORMATS[formatName];
  const day = date.toISOString().slice(0, 10);
  return "edge-mapper-" + day + "." + (format ? format.extension : formatName);
}

/** Why an upload form cannot be sent yet, or `""` when it can. */
export function uploadFormProblem({ accessToken, comment, target, confirmProduction, selectedCount }) {
  if (!selectedCount) return "Select at least one record or route to upload.";
  if (!String(accessToken || "").trim()) return "Paste an OpenStreetMap OAuth2 access token.";
  if (String(comment || "").trim().length < MIN_CHANGESET_COMMENT_CHARS) {
    return "Write a changeset comment of at least " + MIN_CHANGESET_COMMENT_CHARS + " characters.";
  }
  if (target === "production" && !confirmProduction) {
    return "Tick the box to confirm an upload to the live OpenStreetMap.";
  }
  return "";
}

/**
 * The approval body of `POST /api/edge/records/{id}/ai-apply`: the proposed record and the
 * parts the mapper kept, from the review sheet's checkboxes.
 */
export function buildApprovalBody(diff, { acceptedTagKeys, acceptSummary, acceptNotes, acceptDistance, acceptMetadata }) {
  return {
    proposed: diff.proposed,
    accept_summary: Boolean(acceptSummary),
    accept_notes: Boolean(acceptNotes),
    accept_distance: Boolean(acceptDistance),
    accept_metadata: Boolean(acceptMetadata),
    accepted_tag_keys: Array.from(acceptedTagKeys || []),
  };
}

/** Text colour class of a GPS quality level from `POST /api/edge/gps-quality`. */
export function gpsQualityColorClass(level) {
  switch (level) {
    case "good":
      return "text-gps-emerald";
    case "fair":
      return "text-amber-pin";
    case "poor":
    case "suspect":
    case "unavailable":
      return "text-coral-north";
    default:
      return "text-ink-muted";
  }
}

/** HTML-escape text for `innerHTML` templates. */
export function escapeHtml(text) {
  return String(text == null ? "" : text)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}
