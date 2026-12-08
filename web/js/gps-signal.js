/**
 * Pure GPS telemetry helpers: signal quality from horizontal accuracy, and normalized
 * GNSS satellite status from a native bridge. No DOM access, so it runs under `node --test`.
 */

/** Horizontal accuracy bands (meters, 68% radius as reported by the Geolocation API). */
export const GPS_SIGNAL_THRESHOLDS = Object.freeze({
  STRONG_MAX_METERS: 10,
  MODERATE_MAX_METERS: 30,
});

/** A fix older than this is shown as stale. */
export const GPS_FIX_STALE_AFTER_MS = 15000;

export const GPS_SIGNAL_LEVELS = Object.freeze({
  STRONG: "strong",
  MODERATE: "moderate",
  WEAK: "weak",
  NONE: "none",
});

const SIGNAL_PRESENTATION = {
  strong: { label: "Strong", color: "#10B981", bars: 3 },
  moderate: { label: "Moderate", color: "#FBBF24", bars: 2 },
  weak: { label: "Weak", color: "#FB7185", bars: 1 },
  none: { label: "No fix", color: "#CBD5E1", bars: 0 },
};

/**
 * Signal quality for a horizontal accuracy in meters:
 * `{ level, label, color, bars }` (`bars` 0–3).
 */
export function classifyGpsSignal(accuracyMeters) {
  let level = GPS_SIGNAL_LEVELS.NONE;
  if (Number.isFinite(accuracyMeters) && accuracyMeters >= 0) {
    if (accuracyMeters <= GPS_SIGNAL_THRESHOLDS.STRONG_MAX_METERS) {
      level = GPS_SIGNAL_LEVELS.STRONG;
    } else if (accuracyMeters <= GPS_SIGNAL_THRESHOLDS.MODERATE_MAX_METERS) {
      level = GPS_SIGNAL_LEVELS.MODERATE;
    } else {
      level = GPS_SIGNAL_LEVELS.WEAK;
    }
  }
  return { level, ...SIGNAL_PRESENTATION[level] };
}

/** `±4.2 m` below 100 m, `±240 m` above, `±— m` without a value. */
export function formatAccuracyMeters(accuracyMeters) {
  if (!Number.isFinite(accuracyMeters) || accuracyMeters < 0) return "±— m";
  if (accuracyMeters >= 100) return "±" + Math.round(accuracyMeters) + " m";
  return "±" + accuracyMeters.toFixed(1) + " m";
}

/** Age of a fix in whole seconds, as `3 s` / `2 min`. */
export function formatFixAge(fixTimestampMs, nowMs) {
  if (!Number.isFinite(fixTimestampMs) || !Number.isFinite(nowMs)) return "—";
  const ageSeconds = Math.max(0, Math.round((nowMs - fixTimestampMs) / 1000));
  if (ageSeconds < 60) return ageSeconds + " s";
  return Math.round(ageSeconds / 60) + " min";
}

export function isFixStale(fixTimestampMs, nowMs) {
  return (
    !Number.isFinite(fixTimestampMs) ||
    !Number.isFinite(nowMs) ||
    nowMs - fixTimestampMs > GPS_FIX_STALE_AFTER_MS
  );
}

function finiteCount(value) {
  const number = Number(value);
  return Number.isFinite(number) && number >= 0 ? Math.round(number) : null;
}

function finiteSnr(value) {
  const number = Number(value);
  return Number.isFinite(number) && number > 0 ? number : null;
}

function meanOf(values) {
  const present = values.filter((value) => value != null);
  if (!present.length) return null;
  return present.reduce((sum, value) => sum + value, 0) / present.length;
}

/**
 * Normalize a GNSS status message from a native bridge into
 * `{ satellitesUsed, satellitesInView, meanSnr, constellations: [{ name, used, inView, meanSnr }] }`,
 * or `null` when it carries no satellite count.
 *
 * Accepted shapes: summary counts (`satellitesUsed` / `usedInFix`, `satellitesInView` /
 * `inView`, `meanSnr` / `meanCn0`, optional `constellations` as an object or array) or a
 * per-satellite list (`satellites: [{ constellation, cn0DbHz | snr, usedInFix }]`, the shape
 * of Android's `GnssStatus`).
 */
export function normalizeGnssStatus(rawStatus) {
  if (!rawStatus || typeof rawStatus !== "object") return null;

  if (Array.isArray(rawStatus.satellites)) {
    const byConstellation = new Map();
    rawStatus.satellites.forEach((satellite) => {
      if (!satellite || typeof satellite !== "object") return;
      const name = String(satellite.constellation || satellite.system || "GNSS").toUpperCase();
      const group = byConstellation.get(name) || { name, used: 0, inView: 0, snrValues: [] };
      group.inView += 1;
      if (satellite.usedInFix || satellite.used) group.used += 1;
      group.snrValues.push(finiteSnr(satellite.cn0DbHz ?? satellite.snr ?? satellite.cn0));
      byConstellation.set(name, group);
    });
    const constellations = Array.from(byConstellation.values())
      .map((group) => ({
        name: group.name,
        used: group.used,
        inView: group.inView,
        meanSnr: meanOf(group.snrValues),
      }))
      .sort((left, right) => right.used - left.used || right.inView - left.inView);
    return {
      satellitesUsed: constellations.reduce((sum, group) => sum + group.used, 0),
      satellitesInView: constellations.reduce((sum, group) => sum + group.inView, 0),
      meanSnr: meanOf(constellations.flatMap((group) => (group.meanSnr == null ? [] : [group.meanSnr]))),
      constellations,
    };
  }

  const satellitesUsed = finiteCount(rawStatus.satellitesUsed ?? rawStatus.usedInFix ?? rawStatus.used);
  const satellitesInView = finiteCount(rawStatus.satellitesInView ?? rawStatus.inView);
  if (satellitesUsed == null && satellitesInView == null) return null;

  let constellations = [];
  const rawConstellations = rawStatus.constellations;
  if (Array.isArray(rawConstellations)) {
    constellations = rawConstellations
      .filter((group) => group && typeof group === "object")
      .map((group) => ({
        name: String(group.name || group.constellation || "GNSS").toUpperCase(),
        used: finiteCount(group.used ?? group.usedInFix) ?? 0,
        inView: finiteCount(group.inView) ?? 0,
        meanSnr: finiteSnr(group.meanSnr ?? group.meanCn0),
      }));
  } else if (rawConstellations && typeof rawConstellations === "object") {
    constellations = Object.entries(rawConstellations).map(([name, value]) => {
      const groupValue = value && typeof value === "object" ? value : { used: value };
      return {
        name: name.toUpperCase(),
        used: finiteCount(groupValue.used ?? groupValue.usedInFix) ?? 0,
        inView: finiteCount(groupValue.inView) ?? 0,
        meanSnr: finiteSnr(groupValue.meanSnr ?? groupValue.meanCn0),
      };
    });
  }

  return {
    satellitesUsed,
    satellitesInView,
    meanSnr: finiteSnr(rawStatus.meanSnr ?? rawStatus.meanCn0),
    constellations,
  };
}

/** Compact badge text: `Sats 9/14`, `Sats 9`, or `Sats: N/A (Web API)` without a bridge. */
export const SATELLITES_UNAVAILABLE_WEB = "Sats: N/A (Web API)";

/**
 * `Sats: used/inView` (e.g. `Sats: 14/22`). Without a status, `unavailableText` explains why:
 * the Web API default, or the native plugin's reason (`Sats: N/A (no permission)`).
 */
export function describeSatelliteCount(gnssStatus, unavailableText = SATELLITES_UNAVAILABLE_WEB) {
  if (!gnssStatus) return unavailableText;
  const { satellitesUsed, satellitesInView } = gnssStatus;
  if (satellitesUsed != null && satellitesInView != null) {
    return "Sats: " + satellitesUsed + "/" + satellitesInView;
  }
  if (satellitesUsed != null) return "Sats: " + satellitesUsed;
  return "Sats: ?/" + satellitesInView;
}

export const SATELLITES_WAITING_FOR_GNSS = "Sats: waiting for GNSS…";
export const SATELLITES_WAITING_FOR_PERMISSION = "Sats: waiting for location permission…";
export const SATELLITES_NO_PRECISE_LOCATION = "Sats: N/A (precise location off)";

/**
 * Whether the native GNSS plugin is still waiting for ACCESS_FINE_LOCATION, from the result of
 * `GnssStatus.startUpdates()`. The plugin never asks for the permission itself (the WebView's
 * geolocation prompt is the app's only location request), so it resolves
 * `{ registered: false, waitingForPermission: true }` until that grant exists. A result without
 * the flag (an older plugin) counts as registered.
 */
export function isNativeGnssWaitingForPermission(startResult) {
  return Boolean(startResult && typeof startResult === "object" && startResult.waitingForPermission === true);
}

/**
 * Pill text after `startUpdates()` resolved. While the plugin waits for the permission, the text
 * depends on whether a location fix has arrived: before it, the geolocation dialog may still be
 * open; after it, location was granted but only approximately (GNSS status needs precise).
 */
export function describeNativeGnssStart(startResult, hasLocationFix) {
  if (!isNativeGnssWaitingForPermission(startResult)) return SATELLITES_WAITING_FOR_GNSS;
  return hasLocationFix ? SATELLITES_NO_PRECISE_LOCATION : SATELLITES_WAITING_FOR_PERMISSION;
}

/** Pill text while the native GNSS plugin is present but cannot report (denied, no GNSS). */
export function describeNativeGnssFailure(error) {
  const code = error && typeof error === "object" ? String(error.code || "") : "";
  if (code === "PERMISSION_DENIED") return "Sats: N/A (no permission)";
  if (code === "UNAVAILABLE" || code === "UNIMPLEMENTED") return "Sats: N/A (no GNSS)";
  return "Sats: N/A (GNSS error)";
}

/** One line per constellation, e.g. `GPS 7/9 · 38 dB-Hz`. */
export function describeConstellations(gnssStatus) {
  if (!gnssStatus || !Array.isArray(gnssStatus.constellations)) return [];
  return gnssStatus.constellations.map((group) => {
    const snrNote = group.meanSnr != null ? " · " + Math.round(group.meanSnr) + " dB-Hz" : "";
    return group.name + " " + group.used + "/" + group.inView + snrNote;
  });
}
