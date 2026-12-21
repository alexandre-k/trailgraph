import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildApprovalBody,
  buildExportFileName,
  buildExportPath,
  cardinalName,
  countRecordsByStatus,
  escapeHtml,
  filterRecords,
  formatCoordinate,
  formatDistance,
  formatDuration,
  gpsFixFromPosition,
  gpsQualityColorClass,
  headingFromOrientationEvent,
  parseTagText,
  tagsToText,
  trailPointFromPosition,
  uploadFormProblem,
} from "../edge-mapper-format.js";

describe("formatDistance / formatDuration / formatCoordinate", () => {
  it("formats metres and kilometres", () => {
    assert.equal(formatDistance(849.6), "850 m");
    assert.equal(formatDistance(3421), "3.42 km");
    assert.equal(formatDistance(12500), "12.5 km");
    assert.equal(formatDistance(-1), "—");
  });
  it("formats durations", () => {
    assert.equal(formatDuration(42000), "42 s");
    assert.equal(formatDuration(12 * 60000), "12 min");
    assert.equal(formatDuration((2 * 60 + 5) * 60000), "2 h 05 min");
  });
  it("formats coordinates to five decimals", () => {
    assert.equal(formatCoordinate(35.66905, 139.6985), "35.66905, 139.69850");
    assert.equal(formatCoordinate(NaN, 1), "no position");
  });
});

describe("tag text", () => {
  it("round-trips sorted key=value lines", () => {
    const text = tagsToText({ name: "North Gate", amenity: "bench" });
    assert.equal(text, "amenity=bench\nname=North Gate");
    assert.deepEqual(parseTagText(text), { tags: { amenity: "bench", name: "North Gate" }, invalidLines: [] });
  });
  it("trims, skips comments and reports invalid lines", () => {
    const parsed = parseTagText("# note\n amenity = bench \n\nnovalue=\nbad key=x\nname:ja=北門");
    assert.deepEqual(parsed.tags, { amenity: "bench", "name:ja": "北門" });
    assert.deepEqual(parsed.invalidLines, ["novalue=", "bad key=x"]);
  });
});

describe("headingFromOrientationEvent / cardinalName", () => {
  it("prefers the iOS compass heading", () => {
    assert.equal(headingFromOrientationEvent({ webkitCompassHeading: 90, alpha: 10, absolute: true }), 90);
  });
  it("turns absolute alpha (counter-clockwise) into a clockwise heading and adds the screen angle", () => {
    assert.equal(headingFromOrientationEvent({ alpha: 90, absolute: true }), 270);
    assert.equal(headingFromOrientationEvent({ alpha: 90, absolute: true }, 90), 0);
  });
  it("ignores relative orientation", () => {
    assert.equal(headingFromOrientationEvent({ alpha: 90, absolute: false }), null);
    assert.equal(headingFromOrientationEvent(null), null);
  });
  it("names the cardinal direction", () => {
    assert.equal(cardinalName(0), "N");
    assert.equal(cardinalName(44), "NE");
    assert.equal(cardinalName(359), "N");
    assert.equal(cardinalName(225), "SW");
  });
});

describe("gps fixes and route points", () => {
  const position = { coords: { latitude: 35.1, longitude: 139.2, accuracy: 6, altitude: null }, timestamp: 1000.4 };
  it("builds the gps-quality body with the previous fix", () => {
    const first = gpsFixFromPosition(position);
    assert.equal(first.accuracy_meters, 6);
    assert.equal(first.timestamp, 1000);
    assert.equal(first.previous_latitude, null);
    const second = gpsFixFromPosition({ ...position, timestamp: 5000 }, first);
    assert.equal(second.previous_latitude, 35.1);
    assert.equal(second.previous_timestamp, 1000);
  });
  it("builds a trail point and rejects a position without coordinates", () => {
    assert.deepEqual(trailPointFromPosition(position), {
      latitude: 35.1,
      longitude: 139.2,
      altitude_meters: null,
      accuracy_meters: 6,
      recorded_at: 1000,
    });
    assert.equal(trailPointFromPosition({ coords: {} }), null);
    assert.equal(gpsFixFromPosition({}), null);
  });
});

describe("records", () => {
  const views = [
    { record: { id: "a", status: "draft_offline" } },
    { record: { id: "b", status: "uploaded" } },
    { record: { id: "c", status: "draft_offline" } },
  ];
  it("filters by status", () => {
    assert.deepEqual(filterRecords(views, "draft_offline").map((view) => view.record.id), ["a", "c"]);
    assert.equal(filterRecords(views, "all").length, 3);
  });
  it("counts by status", () => {
    const counts = countRecordsByStatus(views);
    assert.equal(counts.all, 3);
    assert.equal(counts.draft_offline, 2);
    assert.equal(counts.uploaded, 1);
    assert.equal(counts.ai_enriched, 0);
  });
});

describe("export and upload", () => {
  it("builds export paths and file names", () => {
    assert.equal(buildExportPath("gpx"), "/api/edge/export?format=gpx");
    assert.equal(
      buildExportPath("osm", ["rec-1", "rec-2"], ["trail-1"]),
      "/api/edge/export?format=osm&record_ids=rec-1%2Crec-2&trail_ids=trail-1",
    );
    assert.equal(buildExportFileName("geojson", new Date("2026-12-18T03:00:00Z")), "edge-mapper-2026-12-18.geojson");
  });
  it("explains what an upload form still needs", () => {
    const ready = { accessToken: "token", comment: "Surveyed benches", target: "sandbox", selectedCount: 2 };
    assert.equal(uploadFormProblem(ready), "");
    assert.match(uploadFormProblem({ ...ready, selectedCount: 0 }), /Select/);
    assert.match(uploadFormProblem({ ...ready, accessToken: " " }), /token/);
    assert.match(uploadFormProblem({ ...ready, comment: "short" }), /10 characters/);
    assert.match(uploadFormProblem({ ...ready, target: "production" }), /live OpenStreetMap/);
    assert.equal(uploadFormProblem({ ...ready, target: "production", confirmProduction: true }), "");
  });
});

describe("misc", () => {
  it("builds the approval body", () => {
    const body = buildApprovalBody(
      { proposed: { id: "rec-1" } },
      { acceptedTagKeys: new Set(["amenity"]), acceptSummary: true, acceptNotes: false, acceptDistance: 1, acceptMetadata: 0 },
    );
    assert.deepEqual(body, {
      proposed: { id: "rec-1" },
      accept_summary: true,
      accept_notes: false,
      accept_distance: true,
      accept_metadata: false,
      accepted_tag_keys: ["amenity"],
    });
  });
  it("colours GPS levels and escapes HTML", () => {
    assert.equal(gpsQualityColorClass("good"), "text-gps-emerald");
    assert.equal(gpsQualityColorClass("suspect"), "text-coral-north");
    assert.equal(escapeHtml(`<a href="x">&'</a>`), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");
  });
});
