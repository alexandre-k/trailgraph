/**
 * Live GPS telemetry pill: horizontal accuracy with Strong / Moderate / Weak bars, a pulse
 * per fix, and satellite counts when a native GNSS bridge reports them.
 *
 * Fixes come from `navigator.geolocation.watchPosition` (see `startGpsWatch` in main.js).
 * The Web Geolocation API exposes no satellite data, so without a bridge the pill says
 * `Sats: N/A (Web API)`. A bridge can report satellites in either of two ways:
 * - the Android Capacitor plugin `GnssStatus` (android/app/src/main/java/app/trailgraph/
 *   GnssStatusPlugin.java) emitting `gnssStatus` events after `startUpdates()`, or
 * - `window.dispatchEvent(new CustomEvent("trailgraph:gnss-status", { detail }))`,
 * with any payload `normalizeGnssStatus` accepts (summary counts or a per-satellite list).
 */

import { $ } from "./state.js";
import {
  classifyGpsSignal,
  describeConstellations,
  describeNativeGnssFailure,
  describeSatelliteCount,
  SATELLITES_UNAVAILABLE_WEB,
  formatAccuracyMeters,
  formatFixAge,
  isFixStale,
  normalizeGnssStatus,
} from "./gps-signal.js";

export const GNSS_STATUS_EVENT = "trailgraph:gnss-status";
const GNSS_PLUGIN_NAME = "GnssStatus";
const GNSS_PLUGIN_EVENT = "gnssStatus";

const telemetryState = {
  isActive: false,
  latestFix: null,
  gnssStatus: null,
  lastError: null,
  ageTimer: null,
  nativeListenerHandle: null,
  unavailableText: SATELLITES_UNAVAILABLE_WEB,
};

function gnssPlugin() {
  const capacitor = window.Capacitor;
  if (!capacitor || typeof capacitor.isNativePlatform !== "function") return null;
  if (!capacitor.isNativePlatform()) return null;
  return (capacitor.Plugins && capacitor.Plugins[GNSS_PLUGIN_NAME]) || null;
}

async function subscribeNativeGnss() {
  const plugin = gnssPlugin();
  if (!plugin || telemetryState.nativeListenerHandle) return;
  telemetryState.unavailableText = "Sats: waiting for GNSS…";
  try {
    telemetryState.nativeListenerHandle = await plugin.addListener(GNSS_PLUGIN_EVENT, (rawStatus) =>
      updateGnssStatus(rawStatus),
    );
    if (typeof plugin.startUpdates === "function") await plugin.startUpdates();
  } catch (error) {
    console.warn("GNSS status bridge unavailable", error);
    telemetryState.unavailableText = describeNativeGnssFailure(error);
    const handle = telemetryState.nativeListenerHandle;
    telemetryState.nativeListenerHandle = null;
    if (handle && typeof handle.remove === "function") handle.remove();
  }
  renderSignal();
}

async function unsubscribeNativeGnss() {
  const plugin = gnssPlugin();
  const handle = telemetryState.nativeListenerHandle;
  telemetryState.nativeListenerHandle = null;
  try {
    if (handle && typeof handle.remove === "function") await handle.remove();
    if (plugin && typeof plugin.stopUpdates === "function") await plugin.stopUpdates();
  } catch {
    /* the bridge went away with the page */
  }
}

function setDetailText(elementId, text) {
  const element = $(elementId);
  if (element) element.textContent = text;
}

function renderSignal() {
  const fix = telemetryState.latestFix;
  const nowMs = Date.now();
  const isStale = !fix || isFixStale(fix.receivedAt, nowMs);
  const signal = classifyGpsSignal(fix && !isStale ? fix.accuracy : NaN);

  const bars = $("gps-signal-bars");
  if (bars) {
    Array.from(bars.children).forEach((bar, barIndex) => {
      bar.style.backgroundColor = barIndex < signal.bars ? signal.color : "";
    });
  }
  setDetailText("gps-accuracy", formatAccuracyMeters(fix ? fix.accuracy : NaN));
  const label = $("gps-signal-label");
  if (label) {
    let labelText = signal.label;
    if (fix && isStale) labelText = "Stale";
    else if (!fix && telemetryState.lastError) labelText = "Searching";
    label.textContent = labelText;
    label.style.color = fix && !isStale ? signal.color : "";
  }
  const pulse = $("gps-fix-pulse");
  if (pulse) pulse.classList.toggle("is-stale", Boolean(fix) && isStale);

  setDetailText(
    "gps-satellites",
    describeSatelliteCount(telemetryState.gnssStatus, telemetryState.unavailableText),
  );
  renderDetail(nowMs);
}

function renderDetail(nowMs) {
  const fix = telemetryState.latestFix;
  setDetailText(
    "gps-detail-position",
    fix ? fix.latitude.toFixed(6) + ", " + fix.longitude.toFixed(6) : "—",
  );
  setDetailText(
    "gps-detail-accuracy",
    fix ? formatAccuracyMeters(fix.accuracy) + " · " + classifyGpsSignal(fix.accuracy).label : "—",
  );
  setDetailText(
    "gps-detail-altitude",
    fix && Number.isFinite(fix.altitude)
      ? fix.altitude.toFixed(1) +
          " m" +
          (Number.isFinite(fix.altitudeAccuracy) ? " ±" + fix.altitudeAccuracy.toFixed(0) + " m" : "")
      : "—",
  );
  const speedText =
    fix && Number.isFinite(fix.speed) ? (fix.speed * 3.6).toFixed(1) + " km/h" : "—";
  const headingText =
    fix && Number.isFinite(fix.heading) ? Math.round(fix.heading) + "°" : "—";
  setDetailText("gps-detail-motion", speedText + " · " + headingText);
  setDetailText("gps-detail-age", fix ? formatFixAge(fix.receivedAt, nowMs) + " ago" : "—");

  const gnssStatus = telemetryState.gnssStatus;
  let satelliteText = gnssPlugin()
    ? telemetryState.unavailableText.replace("Sats: ", "")
    : "N/A — the Web Geolocation API exposes no satellite data";
  if (gnssStatus) {
    satelliteText =
      describeSatelliteCount(gnssStatus).replace("Sats: ", "") +
      " used/in view" +
      (gnssStatus.meanSnr != null ? " · " + Math.round(gnssStatus.meanSnr) + " dB-Hz" : "");
  }
  setDetailText("gps-detail-satellites", satelliteText);
  const constellationList = $("gps-detail-constellations");
  if (constellationList) {
    constellationList.innerHTML = "";
    describeConstellations(gnssStatus).forEach((line) => {
      const row = document.createElement("span");
      row.textContent = line;
      constellationList.appendChild(row);
    });
  }
}

function setDetailOpen(isOpen) {
  const pill = $("gps-telemetry");
  const detail = $("gps-telemetry-detail");
  const shouldOpen = Boolean(isOpen) && telemetryState.isActive;
  if (pill) pill.setAttribute("aria-expanded", shouldOpen ? "true" : "false");
  if (detail) {
    detail.classList.toggle("hidden", !shouldOpen);
    detail.classList.toggle("flex", shouldOpen);
  }
}

export function initGpsTelemetry() {
  const pill = $("gps-telemetry");
  if (pill) {
    pill.onclick = () => setDetailOpen(pill.getAttribute("aria-expanded") !== "true");
  }
  window.addEventListener(GNSS_STATUS_EVENT, (event) => updateGnssStatus(event && event.detail));
}

/** Show the pill and start listening for satellites (Live GPS turned on). */
export function startGpsTelemetry() {
  telemetryState.isActive = true;
  const pill = $("gps-telemetry");
  if (pill) {
    pill.classList.remove("hidden");
    pill.classList.add("inline-flex");
  }
  clearInterval(telemetryState.ageTimer);
  telemetryState.ageTimer = setInterval(renderSignal, 1000);
  subscribeNativeGnss();
  renderSignal();
}

/** Hide the pill and forget every reading (Live GPS turned off). */
export function stopGpsTelemetry() {
  telemetryState.isActive = false;
  telemetryState.latestFix = null;
  telemetryState.gnssStatus = null;
  telemetryState.lastError = null;
  telemetryState.unavailableText = SATELLITES_UNAVAILABLE_WEB;
  clearInterval(telemetryState.ageTimer);
  telemetryState.ageTimer = null;
  unsubscribeNativeGnss();
  setDetailOpen(false);
  const pill = $("gps-telemetry");
  if (pill) {
    pill.classList.add("hidden");
    pill.classList.remove("inline-flex");
  }
  renderSignal();
}

/** Record a `GeolocationPosition` from the watch. */
export function recordGpsFix(position) {
  if (!telemetryState.isActive || !position || !position.coords) return;
  const coords = position.coords;
  telemetryState.lastError = null;
  telemetryState.latestFix = {
    latitude: coords.latitude,
    longitude: coords.longitude,
    accuracy: coords.accuracy,
    altitude: coords.altitude,
    altitudeAccuracy: coords.altitudeAccuracy,
    speed: coords.speed,
    heading: coords.heading,
    receivedAt: Date.now(),
  };
  renderSignal();
  const pulse = $("gps-fix-pulse");
  if (pulse) {
    pulse.classList.remove("is-pulsing");
    // Restart the CSS animation for every fix.
    void pulse.offsetWidth;
    pulse.classList.add("is-pulsing");
  }
}

export function recordGpsError(error) {
  if (!telemetryState.isActive) return;
  telemetryState.lastError = error || { message: "GPS error" };
  renderSignal();
}

/** Apply a GNSS satellite status message from a native bridge. */
export function updateGnssStatus(rawStatus) {
  if (!telemetryState.isActive) return;
  telemetryState.gnssStatus = normalizeGnssStatus(rawStatus);
  renderSignal();
}
