import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  classifyGpsSignal,
  describeConstellations,
  describeNativeGnssFailure,
  describeNativeGnssStart,
  describeSatelliteCount,
  isNativeGnssWaitingForPermission,
  formatAccuracyMeters,
  formatFixAge,
  isFixStale,
  normalizeGnssStatus,
} from "../gps-signal.js";

describe("GPS signal quality", () => {
  it("classifies accuracy into strong / moderate / weak bars", () => {
    assert.deepEqual(classifyGpsSignal(4.2), { level: "strong", label: "Strong", color: "#10B981", bars: 3 });
    assert.equal(classifyGpsSignal(10).level, "strong");
    assert.equal(classifyGpsSignal(18).level, "moderate");
    assert.equal(classifyGpsSignal(30).color, "#FBBF24");
    assert.equal(classifyGpsSignal(65).level, "weak");
    assert.equal(classifyGpsSignal(65).color, "#FB7185");
    assert.equal(classifyGpsSignal(undefined).level, "none");
    assert.equal(classifyGpsSignal(NaN).bars, 0);
  });
  it("formats accuracy and fix age", () => {
    assert.equal(formatAccuracyMeters(4.25), "±4.3 m");
    assert.equal(formatAccuracyMeters(240.4), "±240 m");
    assert.equal(formatAccuracyMeters(null), "±— m");
    assert.equal(formatFixAge(1000, 4400), "3 s");
    assert.equal(formatFixAge(0, 150000), "3 min");
    assert.equal(isFixStale(0, 15001), true);
    assert.equal(isFixStale(0, 2000), false);
  });
});

describe("GNSS satellite status", () => {
  it("never invents a satellite count without a bridge", () => {
    assert.equal(normalizeGnssStatus(null), null);
    assert.equal(normalizeGnssStatus({ accuracy: 5 }), null);
    assert.equal(describeSatelliteCount(null), "Sats: N/A (Web API)");
  });
  it("reads summary counts with constellations", () => {
    const status = normalizeGnssStatus({
      satellitesUsed: 9,
      satellitesInView: 14,
      meanCn0: 36.4,
      constellations: { gps: { used: 6, inView: 8, meanSnr: 38 }, galileo: 3 },
    });
    assert.equal(describeSatelliteCount(status), "Sats: 9/14");
    assert.equal(status.meanSnr, 36.4);
    assert.deepEqual(describeConstellations(status), ["GPS 6/8 · 38 dB-Hz", "GALILEO 3/0"]);
  });
  it("aggregates Android-style per-satellite lists", () => {
    const status = normalizeGnssStatus({
      satellites: [
        { constellation: "GPS", cn0DbHz: 40, usedInFix: true },
        { constellation: "GPS", cn0DbHz: 30, usedInFix: false },
        { constellation: "GLONASS", cn0DbHz: 25, usedInFix: true },
      ],
    });
    assert.equal(status.satellitesUsed, 2);
    assert.equal(status.satellitesInView, 3);
    assert.deepEqual(describeConstellations(status), ["GPS 1/2 · 35 dB-Hz", "GLONASS 1/1 · 25 dB-Hz"]);
  });
});

describe("native GNSS plugin payloads", () => {
  it("reads the Android GnssStatus plugin summary as Sats: used/inView", () => {
    const status = normalizeGnssStatus({
      satellitesUsed: 14,
      satellitesInView: 22,
      meanCn0: 31.4,
      constellations: [
        { name: "GPS", used: 8, inView: 11, meanSnr: 33.2 },
        { name: "GALILEO", used: 6, inView: 11, meanSnr: 29.6 },
      ],
      timestampMs: 1796707367000,
    });
    assert.equal(describeSatelliteCount(status), "Sats: 14/22");
    assert.equal(status.meanSnr, 31.4);
    assert.deepEqual(describeConstellations(status), ["GPS 8/11 · 33 dB-Hz", "GALILEO 6/11 · 30 dB-Hz"]);
  });

  it("explains a missing status instead of inventing counts", () => {
    assert.equal(describeSatelliteCount(null, "Sats: N/A (no permission)"), "Sats: N/A (no permission)");
    assert.equal(describeNativeGnssFailure({ code: "PERMISSION_DENIED" }), "Sats: N/A (no permission)");
    assert.equal(describeNativeGnssFailure({ code: "UNAVAILABLE" }), "Sats: N/A (no GNSS)");
    assert.equal(describeNativeGnssFailure(new Error("boom")), "Sats: N/A (GNSS error)");
  });

  it("waits for the WebView's location grant instead of requesting a second permission", () => {
    const waiting = { registered: false, waitingForPermission: true };
    assert.equal(isNativeGnssWaitingForPermission(waiting), true);
    assert.equal(isNativeGnssWaitingForPermission({ registered: true, waitingForPermission: false }), false);
    // An older plugin resolved nothing: treat it as registered.
    assert.equal(isNativeGnssWaitingForPermission(undefined), false);
    assert.equal(describeNativeGnssStart({ registered: true }, false), "Sats: waiting for GNSS…");
    assert.equal(describeNativeGnssStart(undefined, true), "Sats: waiting for GNSS…");
    // Before the first fix the geolocation dialog may still be open.
    assert.equal(describeNativeGnssStart(waiting, false), "Sats: waiting for location permission…");
    // A fix arrived but the plugin still lacks ACCESS_FINE_LOCATION: approximate location only.
    assert.equal(describeNativeGnssStart(waiting, true), "Sats: N/A (precise location off)");
  });
});
