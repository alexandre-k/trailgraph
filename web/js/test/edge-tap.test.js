import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  chainPolylines,
  describeSelectedEdge,
  distanceToSegment,
  EDGE_TAP_RADIUS_PX,
  findNearestEdgeTarget,
  isSelectableEdge,
  planRouteAlongEdge,
} from "../edge-tap.js";
import { classifyCompassTap, COMPASS_DOUBLE_TAP_MS, shouldMarkMapRotated } from "../map-orientation.js";

describe("trail edge taps", () => {
  it("measures the distance to a segment", () => {
    assert.equal(distanceToSegment({ x: 5, y: 3 }, { x: 0, y: 0 }, { x: 10, y: 0 }), 3);
    assert.equal(distanceToSegment({ x: -4, y: 3 }, { x: 0, y: 0 }, { x: 10, y: 0 }), 5);
  });

  it("selects the line nearest the finger within 22 px", () => {
    assert.ok(EDGE_TAP_RADIUS_PX >= 20 && EDGE_TAP_RADIUS_PX <= 24);
    const candidates = [
      { edgeKey: "north", points: [{ x: 0, y: 0 }, { x: 100, y: 0 }] },
      { edgeKey: "south", points: [{ x: 0, y: 30 }, { x: 50, y: 30 }, { x: 100, y: 30 }] },
    ];
    assert.equal(findNearestEdgeTarget({ x: 50, y: 12 }, candidates).edgeKey, "north");
    assert.equal(findNearestEdgeTarget({ x: 80, y: 18 }, candidates).edgeKey, "south");
    assert.equal(findNearestEdgeTarget({ x: 50, y: 60 }, candidates), null);
    assert.equal(findNearestEdgeTarget({ x: 50, y: -21 }, candidates).edgeKey, "north");
  });

  it("describes the selected edge for the status pill", () => {
    const run = describeSelectedEdge({ type: "SKI_RUN", kind: "ski_run", path_type: "ski_run", difficulty: "beginner", dist_m: 412.4, step_free: false, polyline: [[0, 0], [0, 1]] });
    assert.equal(run.title, "Beginner ski run");
    assert.equal(run.summary, "Ski run · beginner · 412 m · not step-free");
    const walkway = describeSelectedEdge({ type: "PATH", kind: "walkway", pathType: "walkway", grade: "easy", stepFree: true, polyline: [[35, 139], [35.001, 139]] });
    assert.equal(walkway.title, "Easy walkway");
    assert.equal(walkway.summary, "Walkway · easy · 111 m · step-free");
    const parkTrail = describeSelectedEdge({ type: "PATH_TO", kind: "trail", path_type: "hiking_trail", difficulty: "beginner", polyline: [[35, 139], [35.001, 139]] });
    assert.equal(parkTrail.title, "Easy trail");
    assert.equal(parkTrail.summary, "Trail · easy · 111 m · step-free unknown");
    const expertRun = describeSelectedEdge({ type: "SKI_RUN", path_type: "ski_run", difficulty: "expert", dist_m: 300, polyline: [[0, 0], [0, 1]] });
    assert.equal(expertRun.title, "Advanced ski run");
    assert.equal(expertRun.summary, "Ski run · advanced · 300 m · step-free unknown");
    const lift = describeSelectedEdge({ type: "LIFT_TO", kind: "lift", difficulty: "easy", dist_m: 900, polyline: [[0, 0], [0, 1]] });
    assert.equal(lift.title, "Lift");
    assert.equal(lift.summary, "Lift · 900 m · step-free unknown");
    assert.ok(!isSelectableEdge({ type: "SNAPPED_TO", polyline: [[0, 0], [1, 1]] }));
    assert.ok(isSelectableEdge({ type: "PATH_TO", kind: "road", polyline: [[0, 0], [1, 1]] }));
  });

  it("chains route polylines and enters the edge at the nearer end", () => {
    assert.deepEqual(chainPolylines([[[0, 0], [0, 1]], [[0, 2], [0, 1]], [[0, 2], [0, 3]]]), [[0, 0], [0, 1], [0, 2], [0, 3]]);
    const edge = { type: "SKI_RUN", from: "top", to: "bottom", bidirectional: true };
    const latLngs = [[36.01, 138], [36.0, 138]];
    const nearBottom = planRouteAlongEdge(edge, latLngs, [35.999, 138]);
    assert.equal(nearBottom.entryNodeId, "bottom");
    assert.deepEqual(nearBottom.alongEdge[0], [36.0, 138]);
    // A lift is ridden from its stored start, wherever the user is.
    const lift = planRouteAlongEdge({ type: "LIFT_TO", from: "base", to: "summit" }, [[36.0, 138], [36.01, 138]], [36.011, 138]);
    assert.equal(lift.entryNodeId, "base");
  });
});

describe("compass and zoom stability", () => {
  it("tells single from double compass taps", () => {
    assert.equal(classifyCompassTap(null, { x: 0, y: 0, timeMs: 100 }), "single");
    assert.equal(classifyCompassTap({ x: 0, y: 0, timeMs: 100 }, { x: 4, y: 2, timeMs: 100 + COMPASS_DOUBLE_TAP_MS - 1 }), "double");
    assert.equal(classifyCompassTap({ x: 0, y: 0, timeMs: 100 }, { x: 0, y: 0, timeMs: 100 + COMPASS_DOUBLE_TAP_MS + 50 }), "single");
    assert.equal(classifyCompassTap({ x: 0, y: 0, timeMs: 100 }, { x: 80, y: 0, timeMs: 150 }), "single");
  });

  it("never drops the rotated-tile class mid-gesture", () => {
    assert.equal(shouldMarkMapRotated(false, 3, true), true);
    // Bearing jitter back across 0° during a pinch keeps the class (no tile resize, no blink)…
    assert.equal(shouldMarkMapRotated(true, 0.01, true), true);
    // …and it goes once the gesture has ended.
    assert.equal(shouldMarkMapRotated(true, 0.01, false), false);
    assert.equal(shouldMarkMapRotated(false, 0.01, true), false);
  });
});
