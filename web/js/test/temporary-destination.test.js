import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  createRouteSession,
  createTemporaryDestination,
  DROPPED_PIN_REJECTIONS,
  isClickAfterLongPress,
  MAP_CHANGING_EVENT,
  resolveDroppedPinLatLng,
  ROUTE_TARGET_KINDS,
  stopRouteOnMapChange,
  TEMPORARY_DESTINATION_ID,
  TEMPORARY_DESTINATION_NAME,
} from "../route-target.js";
import { createRectificationProjection, createSimilarityProjection } from "../original-image-projection.js";
import { applyPixelToGpsTransform, createPixelToGpsTransform } from "../coord-math.js";
import {
  buildStandaloneGraph,
  buildStandaloneRouteJson,
  haversineMeters,
  routeStandaloneFromPosition,
  routeStandaloneToPoint,
} from "../standalone-graph.js";
import { buildPoiKeywordSet, poiRecordsFromGraph } from "../poi-keywords.js";
import { extractDestinationSnap } from "../cypher-helpers.js";

const TOGAKUSHI_MODEL = JSON.parse(
  readFileSync(new URL("./fixtures/togakushi-rectification.json", import.meta.url), "utf8"),
);

/** Fake timers: `setTimer` queues, `flush` fires everything queued. */
function createManualTimers() {
  const pending = new Map();
  let nextId = 1;
  return {
    setTimer(callback) {
      const timerId = nextId++;
      pending.set(timerId, callback);
      return timerId;
    },
    clearTimer(timerId) {
      pending.delete(timerId);
    },
    get pendingCount() {
      return pending.size;
    },
    flush() {
      const callbacks = [...pending.values()];
      pending.clear();
      callbacks.forEach((callback) => callback());
    },
  };
}

/** A route session whose routes are recorded, with the pin shown/hidden like route-sync.js does. */
function createRecordedSession() {
  const timers = createManualTimers();
  const routeRuns = [];
  const shownPins = [];
  let pinOnMap = null;
  const session = createRouteSession({
    debounceMs: 250,
    setTimer: timers.setTimer,
    clearTimer: timers.clearTimer,
    runRoute: (target, options) => routeRuns.push({ target, ...options }),
    onTargetChange: (previousTarget, nextTarget) => {
      if (nextTarget && nextTarget.kind === ROUTE_TARGET_KINDS.TEMPORARY) {
        pinOnMap = nextTarget.destination;
        shownPins.push(nextTarget.destination);
      } else if (previousTarget && previousTarget.kind === ROUTE_TARGET_KINDS.TEMPORARY) {
        pinOnMap = null;
      }
    },
  });
  return { session, timers, routeRuns, shownPins, pinOnMap: () => pinOnMap };
}

describe("Temporary destination (dropped pin)", () => {
  it("is a plain, never-stored record at the tapped position", () => {
    const destination = createTemporaryDestination([35.72, 139.99]);
    assert.deepEqual({ ...destination }, {
      id: TEMPORARY_DESTINATION_ID,
      temporary: true,
      name: TEMPORARY_DESTINATION_NAME,
      lat: 35.72,
      lon: 139.99,
    });
    assert.deepEqual({ ...createTemporaryDestination({ lat: 1, lng: 2 }) }.lat, 1);
    assert.equal(createTemporaryDestination([Number.NaN, 2]), null);
    assert.equal(createTemporaryDestination([95, 2]), null);
  });

  it("takes the tapped position in the Sat view", () => {
    assert.deepEqual(resolveDroppedPinLatLng({ tappedLatLng: [35.7, 139.9] }), { latLng: [35.7, 139.9] });
    assert.deepEqual(resolveDroppedPinLatLng({ tappedLatLng: [Number.NaN, 1] }), {
      rejection: DROPPED_PIN_REJECTIONS.INVALID_POSITION,
    });
  });

  it("turns a Map view tap (photo pixel) into GPS through the photo's projection", () => {
    const transform = createPixelToGpsTransform([0, 0], [35.72, 139.99], [1000, 0], [35.72, 139.99 + 1000 / 90400]);
    const projection = createSimilarityProjection(transform, 1000, 800);
    const resolved = resolveDroppedPinLatLng({
      tappedLatLng: [0, 0],
      originalImagePixel: { x: 400, y: 300 },
      projection,
    });
    const expected = applyPixelToGpsTransform(transform, [400, 300]);
    assert.ok(Math.abs(resolved.latLng[0] - expected[0]) < 1e-9 && Math.abs(resolved.latLng[1] - expected[1]) < 1e-9);
    assert.deepEqual(resolveDroppedPinLatLng({ tappedLatLng: [0, 0], originalImagePixel: { x: -5, y: 300 }, projection }), {
      rejection: DROPPED_PIN_REJECTIONS.BEYOND_HORIZON,
    });
  });

  it("rejects panorama pixels with no ground: off the photo or beyond the model's horizon", () => {
    const projection = createRectificationProjection(TOGAKUSHI_MODEL);
    const onSlope = resolveDroppedPinLatLng({ tappedLatLng: [0, 0], originalImagePixel: { x: 640, y: 480 }, projection });
    const back = projection.gpsToPixel(onSlope.latLng[0], onSlope.latLng[1]);
    assert.ok(Math.hypot(back[0] - 640, back[1] - 480) < 0.1, `${back}`);
    for (const pixel of [{ x: 640, y: -4000 }, { x: -9000, y: 200 }]) {
      assert.equal(resolveDroppedPinLatLng({ tappedLatLng: [0, 0], originalImagePixel: pixel, projection }).rejection, DROPPED_PIN_REJECTIONS.BEYOND_HORIZON);
    }
    // Raise the model's minimum homography weight to the one at y = 300: below that row the
    // plane point lies behind the horizon. The drawing fallback still answers there; a pin may not.
    const horizonModel = { ...TOGAKUSHI_MODEL, min_weight: 0.6014500136494141 };
    const horizonProjection = createRectificationProjection(horizonModel);
    assert.ok(horizonProjection.pixelToGps(640, 600).every(Number.isFinite));
    assert.equal(
      resolveDroppedPinLatLng({ tappedLatLng: [0, 0], originalImagePixel: { x: 640, y: 600 }, projection: horizonProjection }).rejection,
      DROPPED_PIN_REJECTIONS.BEYOND_HORIZON,
    );
    assert.ok(resolveDroppedPinLatLng({ tappedLatLng: [0, 0], originalImagePixel: { x: 640, y: 150 }, projection: horizonProjection }).latLng);
  });

  it("ignores the click of the finger lifting after a long-press, not later taps", () => {
    const drop = { x: 100, y: 200, timeMs: 1000 };
    assert.ok(isClickAfterLongPress(drop, { x: 110, y: 205 }, 2500));
    assert.ok(!isClickAfterLongPress(drop, { x: 110, y: 205 }, 3100));
    assert.ok(!isClickAfterLongPress(drop, { x: 160, y: 200 }, 1200));
    assert.ok(!isClickAfterLongPress(null, { x: 100, y: 200 }, 1200));
  });

  it("reads the backend's destination snap", () => {
    assert.deepEqual(
      extractDestinationSnap({ dest_lat: 35.1, dest_lon: 139.2, snap_lat: 35.10002, snap_lon: 139.2, snap_dist_m: 2.2, nearest_road_m: 2.2 }),
      { destinationLatLng: [35.1, 139.2], snapLatLng: [35.10002, 139.2], snapDistM: 2.2, nearestRoadM: 2.2 },
    );
    assert.equal(extractDestinationSnap({ dest_lat: 35.1, dest_lon: 139.2, nearest_road_m: 400 }), null);
  });
});

describe("Route session: dropped pin lifecycle and Stop Route", () => {
  it("routes to a dropped pin at once, and a second drop replaces the first pin", () => {
    const { session, routeRuns, shownPins, pinOnMap } = createRecordedSession();
    const firstPin = session.dropTemporaryDestination([35.72, 139.99]);
    assert.equal(routeRuns.length, 1);
    assert.equal(routeRuns[0].target.kind, ROUTE_TARGET_KINDS.TEMPORARY);
    assert.equal(routeRuns[0].fitRouteToView, true);
    assert.deepEqual(pinOnMap(), firstPin);

    const secondPin = session.dropTemporaryDestination([35.73, 139.98]);
    assert.equal(shownPins.length, 2);
    assert.deepEqual(pinOnMap(), secondPin, "one pin at a time");
    assert.equal(session.temporaryDestination, secondPin);
    assert.ok(!session.isCurrent(routeRuns[0].requestId), "the first pin's reply is stale");
    assert.ok(session.isCurrent(routeRuns[1].requestId));
    assert.equal(session.dropTemporaryDestination([Number.NaN, 0]), null);
    assert.equal(session.temporaryDestination, secondPin, "an invalid drop changes nothing");
  });

  it("follows position updates debounced while a pin is active", () => {
    const { session, timers, routeRuns } = createRecordedSession();
    session.dropTemporaryDestination([35.72, 139.99]);
    session.refresh();
    session.refresh();
    session.refresh();
    assert.equal(timers.pendingCount, 1, "a burst of fixes queues one refresh");
    timers.flush();
    assert.equal(routeRuns.length, 2);
    assert.equal(routeRuns[1].fitRouteToView, false, "live updates keep the view");
  });

  it("Stop Route clears the target, halts updates, drops in-flight replies and removes the pin", () => {
    const { session, timers, routeRuns, pinOnMap } = createRecordedSession();
    session.dropTemporaryDestination([35.72, 139.99]);
    const inFlightRequest = routeRuns[0].requestId;
    session.refresh();
    const stoppedTarget = session.stop();
    assert.equal(stoppedTarget.kind, ROUTE_TARGET_KINDS.TEMPORARY);
    assert.equal(session.hasTarget(), false);
    assert.equal(session.temporaryDestination, null);
    assert.equal(pinOnMap(), null, "the pin is gone");
    assert.equal(timers.pendingCount, 0, "the queued refresh was cancelled");
    assert.ok(!session.isCurrent(inFlightRequest), "a late reply is not drawn");
    session.refresh();
    timers.flush();
    assert.equal(routeRuns.length, 1, "no route runs after Stop Route");
  });

  it("selecting a saved POI replaces the dropped pin", () => {
    const { session, routeRuns, pinOnMap } = createRecordedSession();
    session.dropTemporaryDestination([35.72, 139.99]);
    session.selectNode("poi-station", { fromCypherHit: true });
    assert.equal(pinOnMap(), null);
    assert.equal(session.temporaryDestination, null);
    assert.equal(session.nodeId, "poi-station");
    assert.deepEqual(routeRuns[1].target, { kind: ROUTE_TARGET_KINDS.NODE, nodeId: "poi-station", fromCypherHit: true });
    session.dropTemporaryDestination([35.72, 139.99]);
    assert.equal(session.nodeId, "", "a dropped pin replaces a POI destination too");
  });

  it("a map change (MAP_CHANGING_EVENT) removes the dropped pin", () => {
    const { session, pinOnMap } = createRecordedSession();
    const windowLike = new EventTarget();
    const unbind = stopRouteOnMapChange(session, windowLike);
    session.dropTemporaryDestination([35.72, 139.99]);
    windowLike.dispatchEvent(new Event(MAP_CHANGING_EVENT));
    assert.equal(session.hasTarget(), false);
    assert.equal(pinOnMap(), null);
    unbind();
    session.dropTemporaryDestination([35.72, 139.99]);
    windowLike.dispatchEvent(new Event(MAP_CHANGING_EVENT));
    assert.ok(session.hasTarget(), "unbound sessions ignore later map changes");
  });
});

describe("Standalone routing to a dropped pin", () => {
  // A 200 m east-west walkway (two edges meeting at x = 100) with a 100 m north branch.
  const transform = createPixelToGpsTransform([0, 0], [35.72, 139.99], [1000, 0], [35.72, 139.99 + 1000 / 90400]);
  const graph = buildStandaloneGraph({
    pixelGraph: {
      nodes: [
        { id: 0, x: 0, y: 500 },
        { id: 1, x: 200, y: 500 },
        { id: 2, x: 100, y: 500 },
        { id: 3, x: 100, y: 400 },
      ],
      edges: [
        { id: 0, from: 0, to: 2, points: [[0, 500], [100, 500]], bridged: false },
        { id: 1, from: 2, to: 1, points: [[100, 500], [200, 500]], bridged: false },
        { id: 2, from: 2, to: 3, points: [[100, 500], [100, 400]], bridged: false, kind: "trail" },
      ],
    },
    pixelToUpload: 1,
    transform,
    pois: [{ name: "East Gate", nameEn: "", category: "landmark", uv: [0.2, 0.505] }],
    uploadWidth: 1000,
    uploadHeight: 1000,
  });
  const atPixel = (x, y) => applyPixelToGpsTransform(transform, [x, y]);

  it("routes along the paths and ends with a connector from the path to the pin", () => {
    const user = atPixel(20, 520);
    const pin = atPixel(160, 490);
    const route = routeStandaloneToPoint(graph, user, pin);
    assert.ok(!route.error, route.error);
    assert.deepEqual(route.coordinates[0], user);
    assert.deepEqual(route.coordinates[route.coordinates.length - 1], pin);
    assert.ok(Math.abs(route.destinationSnap.snapDistM - 10) < 1.5, `${route.destinationSnap.snapDistM}`);
    assert.ok(haversineMeters(route.destinationSnap.snapLatLng, atPixel(160, 500)) < 1.5, "perpendicular foot on the walkway");
    // 20 m on to the walkway, 140 m along it on the same edges, 10 m off it to the pin.
    assert.ok(Math.abs(route.totalDist - 170) < 4, `${route.totalDist}`);
    assert.equal(route.endLabel, TEMPORARY_DESTINATION_NAME);
  });

  it("reaches a pin on the user's own path piece directly, without a detour to its end", () => {
    const route = routeStandaloneToPoint(graph, atPixel(20, 505), atPixel(70, 505));
    assert.ok(!route.error, route.error);
    assert.ok(Math.abs(route.totalDist - 60) < 3, `${route.totalDist}`);
  });

  it("honours the route filters and rejects an invalid pin", () => {
    const pinOnTrail = atPixel(110, 430);
    assert.ok(!routeStandaloneToPoint(graph, atPixel(20, 520), pinOnTrail).error);
    const stepFree = routeStandaloneToPoint(graph, atPixel(20, 520), pinOnTrail, { stepFreeOnly: true });
    assert.ok(!stepFree.error, "the pin leaves the walkway instead of the step trail");
    assert.ok(stepFree.destinationSnap.snapDistM > 60, `${stepFree.destinationSnap.snapDistM}`);
    assert.match(routeStandaloneToPoint(graph, atPixel(20, 520), [Number.NaN, 0]).error, /invalid destination/);
  });

  it("never changes the graph, its POIs or its Smart Search keywords", () => {
    const routeJsonBefore = JSON.stringify(buildStandaloneRouteJson(graph));
    const keywordsBefore = buildPoiKeywordSet(poiRecordsFromGraph([...graph.nodes.values()], buildStandaloneRouteJson(graph).network));
    const edgeCount = graph.edges.length;
    const nodeCount = graph.nodes.size;
    routeStandaloneToPoint(graph, atPixel(20, 520), atPixel(160, 490));
    assert.equal(graph.edges.length, edgeCount);
    assert.equal(graph.nodes.size, nodeCount);
    assert.ok(!graph.nodes.has(TEMPORARY_DESTINATION_ID));
    assert.equal(graph.pois.length, 1);
    assert.equal(JSON.stringify(buildStandaloneRouteJson(graph)), routeJsonBefore);
    const keywordsAfter = buildPoiKeywordSet(poiRecordsFromGraph([...graph.nodes.values()], buildStandaloneRouteJson(graph).network));
    assert.deepEqual(keywordsAfter, keywordsBefore);
    // Routing to the saved POI still works as before.
    assert.ok(!routeStandaloneFromPosition(graph, atPixel(20, 520), graph.pois[0].id).error);
  });
});
