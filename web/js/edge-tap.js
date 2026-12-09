/**
 * Finger-friendly trail edge selection (pure helpers; the Leaflet wiring is in graph-api.js).
 *
 * Path lines are 4 px wide, far too thin for a fingertip, so a tap selects the drawn edge whose
 * polyline passes nearest the finger within `EDGE_TAP_RADIUS_PX` (screen px). POIs win over edges:
 * the edge test runs only when no POI dot is within its own tap radius.
 */

import { canonicalDifficulty, isConnectorEdge, pathTypeForEdge } from "./path-filter.js";

/** A tap this close to a path line (screen px) selects it: a 44 px wide touch corridor. */
export const EDGE_TAP_RADIUS_PX = 22;

/** Distance from `point` to the segment `start`–`end` (all `{ x, y }`). */
export function distanceToSegment(point, start, end) {
  const segmentX = end.x - start.x;
  const segmentY = end.y - start.y;
  const lengthSquared = segmentX * segmentX + segmentY * segmentY;
  let along = 0;
  if (lengthSquared > 0) {
    along = ((point.x - start.x) * segmentX + (point.y - start.y) * segmentY) / lengthSquared;
    along = Math.min(1, Math.max(0, along));
  }
  return Math.hypot(point.x - (start.x + along * segmentX), point.y - (start.y + along * segmentY));
}

/**
 * The candidate whose polyline passes nearest `tapPoint` within `maxRadiusPx`, or null.
 * `candidates`: `[{ edgeKey, points: [{ x, y }, …] }]` in the same screen space as `tapPoint`.
 */
export function findNearestEdgeTarget(tapPoint, candidates, maxRadiusPx = EDGE_TAP_RADIUS_PX) {
  if (!tapPoint || !Number.isFinite(tapPoint.x) || !Number.isFinite(tapPoint.y)) return null;
  let nearest = null;
  for (const candidate of candidates || []) {
    const points = candidate && candidate.points;
    if (!points || points.length < 2) continue;
    for (let segmentIndex = 1; segmentIndex < points.length; segmentIndex += 1) {
      const distancePx = distanceToSegment(tapPoint, points[segmentIndex - 1], points[segmentIndex]);
      if (!Number.isFinite(distancePx) || distancePx > maxRadiusPx) continue;
      if (!nearest || distancePx < nearest.distancePx) nearest = { ...candidate, distancePx };
    }
  }
  return nearest;
}

/** Whether a drawn network edge can be selected (connectors between POIs and paths cannot). */
export function isSelectableEdge(edge) {
  return Boolean(edge) && !isConnectorEdge(edge) && Array.isArray(edge.polyline) && edge.polyline.length >= 2;
}

const PATH_TYPE_NAMES = Object.freeze({
  ski_run: "Ski run",
  lift: "Lift",
  hiking_trail: "Trail",
  walkway: "Walkway",
  road: "Road",
  exit: "Exit",
});

/** Grade words: ski grades on ski runs, walking grades on every other path (as the Smart Search keywords). */
const GRADE_NAMES = Object.freeze({
  ski: Object.freeze({ beginner: "beginner", intermediate: "intermediate", expert: "advanced" }),
  trail: Object.freeze({ beginner: "easy", intermediate: "moderate", expert: "hard" }),
});

function haversineMeters(from, to) {
  const toRadians = (degrees) => (degrees * Math.PI) / 180;
  const latitudeDelta = toRadians(to[0] - from[0]);
  const longitudeDelta = toRadians(to[1] - from[1]);
  const chord =
    Math.sin(latitudeDelta / 2) ** 2 +
    Math.cos(toRadians(from[0])) * Math.cos(toRadians(to[0])) * Math.sin(longitudeDelta / 2) ** 2;
  return 2 * 6371008.8 * Math.asin(Math.min(1, Math.sqrt(chord)));
}

/** Length of an edge in metres: the stored length, else measured along its polyline. */
export function edgeLengthMeters(edge) {
  const stored = [edge.length_m, edge.dist_m, edge.lengthM].find((value) => Number.isFinite(value) && value > 0);
  if (stored) return stored;
  let total = 0;
  for (let index = 1; index < (edge.polyline || []).length; index += 1) {
    total += haversineMeters(edge.polyline[index - 1], edge.polyline[index]);
  }
  return total;
}

/**
 * Status-pill facts for a selected edge: `{ title, pathType, grade, lengthM, stepFree, summary }`.
 * `title` is the edge's name when it has one, else "<Grade> <path type>".
 */
export function describeSelectedEdge(edge) {
  const pathType = edge.path_type || edge.pathType || pathTypeForEdge(edge.type, edge.kind);
  const rawGrade = edge.difficulty || edge.grade || "";
  const grade = pathType === "lift" ? null : canonicalDifficulty(rawGrade);
  const pathTypeName = PATH_TYPE_NAMES[pathType] || pathType;
  const gradeName = grade ? (pathType === "ski_run" ? GRADE_NAMES.ski : GRADE_NAMES.trail)[grade] : "";
  const stepFree = typeof edge.step_free === "boolean" ? edge.step_free : typeof edge.stepFree === "boolean" ? edge.stepFree : null;
  const lengthM = Math.round(edgeLengthMeters(edge));
  const name = typeof edge.name === "string" && edge.name.trim() ? edge.name.trim() : "";
  const title = name || (gradeName ? gradeName.charAt(0).toUpperCase() + gradeName.slice(1) + " " + pathTypeName.toLowerCase() : pathTypeName);
  const storedGrade = rawGrade.toLowerCase();
  const gradeNote =
    rawGrade && gradeName && storedGrade !== grade && storedGrade !== gradeName
      ? gradeName + " (" + rawGrade + ")"
      : gradeName || rawGrade || "ungraded";
  const stepFreeNote = stepFree === true ? "step-free" : stepFree === false ? "not step-free" : "step-free unknown";
  return {
    title,
    pathType,
    grade: grade || rawGrade || "",
    lengthM,
    stepFree,
    summary: [pathTypeName, pathType === "lift" ? "" : gradeNote, lengthM + " m", stepFreeNote].filter(Boolean).join(" · "),
  };
}

function sameOrNearLatLng(left, right) {
  return Math.abs(left[0] - right[0]) < 1e-7 && Math.abs(left[1] - right[1]) < 1e-7;
}

/**
 * Join route edge polylines (stored in their own direction) into one line: each is reversed when
 * its far end is nearer the line so far. Shared vertices are not repeated.
 */
export function chainPolylines(polylines) {
  const chained = [];
  for (const polyline of polylines || []) {
    if (!Array.isArray(polyline) || !polyline.length) continue;
    let oriented = polyline.map((pair) => [pair[0], pair[1]]);
    if (chained.length) {
      const tail = chained[chained.length - 1];
      const head = oriented[0];
      const end = oriented[oriented.length - 1];
      if (Math.hypot(end[0] - tail[0], end[1] - tail[1]) < Math.hypot(head[0] - tail[0], head[1] - tail[1])) {
        oriented = oriented.reverse();
      }
      if (sameOrNearLatLng(oriented[0], tail)) oriented = oriented.slice(1);
    }
    chained.push(...oriented);
  }
  return chained;
}

/**
 * "Route along it": enter the selected edge at the end nearer `userLatLng` (straight line) and
 * follow it to the other end. Returns `{ entryNodeId, exitNodeId, alongEdge }` (lat/lon pairs in
 * travel order); a one-way lift is always ridden from its stored start.
 */
export function planRouteAlongEdge(edge, latLngs, userLatLng) {
  const first = latLngs[0];
  const last = latLngs[latLngs.length - 1];
  const isOneWay = edge.bidirectional === false || (edge.type === "LIFT_TO" && edge.bidirectional !== true);
  const startsAtFirst =
    isOneWay || haversineMeters(userLatLng, first) <= haversineMeters(userLatLng, last);
  return {
    entryNodeId: startsAtFirst ? edge.from : edge.to,
    exitNodeId: startsAtFirst ? edge.to : edge.from,
    alongEdge: startsAtFirst ? latLngs.slice() : latLngs.slice().reverse(),
  };
}
