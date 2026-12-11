/**
 * Standalone path graph and routing (Android app without a TrailGraph backend): the in-memory
 * counterpart of the backend's RelateDB graph (`src/merge.rs` POI snapping, `src/graph/routing.rs`
 * `route_from_gps`).
 *
 * - `buildStandaloneGraph`: analysis-pixel path graph (+ VLM traces) → GPS nodes and edges with
 *   `length_m`, `grade`, `step_free`, `path_type`; every POI is split onto its nearest walkable edge
 *   (preferring the main network when it is at most 15 m farther) with a `SNAPPED_TO` connector.
 * - `routeStandaloneFromPosition`: shortest path from the user's exact position to a POI, honouring
 *   the `All Grades` / `Step-free` filters. Like the backend, the position joins the nearest road
 *   that reaches the goal (other roads up to 12 m farther are also tried) by a straight connector
 *   weighted 2× as off-network walking.
 * - `routeStandaloneToPoint`: the same route to arbitrary coordinates (a temporary dropped pin),
 *   which leave the network the same way the origin joins it, like the backend's `to_lat`/`to_lon`
 *   route. The pin lives in a copy of the graph for this one query: the graph is never changed.
 * - `buildStandaloneRouteJson`: the `/api/route`-shaped `{ network, all_nodes }` that `loadRoute`
 *   draws, so POI dots, tap targets and paths look and behave exactly as for a backend map.
 */

import { applyPixelToGpsTransform } from "./coord-math.js";
import { bridgeComponents, compactGraph, projectOntoPolyline, snapDeadEnds } from "./skeleton-graph.js";
import { edgeMatchesPathFilter } from "./path-filter.js";
import { TEMPORARY_DESTINATION_ID, TEMPORARY_DESTINATION_NAME } from "./route-target.js";

const EARTH_RADIUS_M = 6371008.8;
export const POI_SNAP_MAX_M = 120;
const MAJOR_NETWORK_SLACK_M = 15;
export const ORIGIN_ENTRY_SLACK_M = 12;
const OFF_NETWORK_WEIGHT = 2;
export const STANDALONE_EDGE_TYPES = Object.freeze({ PATH: "PATH", SNAPPED_TO: "SNAPPED_TO" });

/**
 * Walkability by path kind: `grade` (`easy` | `intermediate` | `expert`, the backend's difficulty
 * ranks) and `step_free`. Kinds missing here (e.g. `rail`) are not walkable.
 */
export const PATH_KIND_ATTRIBUTES = Object.freeze({
  walkway: { pathType: "walkway", grade: "easy", stepFree: true },
  road: { pathType: "road", grade: "easy", stepFree: true },
  path: { pathType: "walkway", grade: "easy", stepFree: true },
  trail: { pathType: "hiking_trail", grade: "intermediate", stepFree: false },
  ski_run: { pathType: "ski_run", grade: "intermediate", stepFree: false },
  lift: { pathType: "lift", grade: "easy", stepFree: false },
});

const DIFFICULTY_RANKS = { beginner: 1, easy: 1, intermediate: 2, moderate: 2, expert: 3, hard: 3 };

/** Backend `difficulty_rank`: unknown grades count as beginner. */
export function difficultyRank(difficulty) {
  return DIFFICULTY_RANKS[String(difficulty || "").toLowerCase()] || 1;
}

export function haversineMeters(from, to) {
  const toRadians = (degrees) => (degrees * Math.PI) / 180;
  const deltaLat = toRadians(to[0] - from[0]);
  const deltaLon = toRadians(to[1] - from[1]);
  const chord =
    Math.sin(deltaLat / 2) ** 2 + Math.cos(toRadians(from[0])) * Math.cos(toRadians(to[0])) * Math.sin(deltaLon / 2) ** 2;
  return 2 * EARTH_RADIUS_M * Math.asin(Math.min(1, Math.sqrt(chord)));
}

function polylineMeters(latLngs) {
  let total = 0;
  for (let index = 1; index < latLngs.length; index += 1) total += haversineMeters(latLngs[index - 1], latLngs[index]);
  return total;
}

/** Local metric plane (east, north in metres) around `origin`, for projections. */
function createLocalPlane(origin) {
  const metersPerDegreeLat = (Math.PI / 180) * EARTH_RADIUS_M;
  const metersPerDegreeLon = metersPerDegreeLat * Math.cos((origin[0] * Math.PI) / 180);
  return {
    toPlane: (latLng) => [(latLng[1] - origin[1]) * metersPerDegreeLon, (latLng[0] - origin[0]) * metersPerDegreeLat],
    toLatLng: (point) => [origin[0] + point[1] / metersPerDegreeLat, origin[1] + point[0] / metersPerDegreeLon],
  };
}

/**
 * Add VLM-traced lines (analysis pixels) to a CV graph where the CV found nothing near them:
 * a trace is kept when at least 60 % of its length lies farther than `coverageDistance` px from
 * every CV edge and its points are inside the map (`isInsideMap(x, y)`). Dead ends of the added
 * lines are then snapped into, and bridged to, the network. Returns a new pixel graph.
 */
export function mergeVlmTraces(cvGraph, vlmLines, { coverageDistance, snapDistance, bridgeDistance, isInsideMap = () => true }) {
  const working = {
    nodes: cvGraph.nodes.map((node) => ({ ...node })),
    edges: cvGraph.edges.map((edge) => ({ ...edge, extraction: edge.extraction || "cv" })),
  };
  let added = 0;
  for (const line of vlmLines) {
    const points = line.points.filter((point) => isInsideMap(point[0], point[1]));
    if (points.length < 2) continue;
    let uncovered = 0;
    for (const point of points) {
      const nearestCv = working.edges.reduce(
        (nearest, edge) => (edge.extraction === "cv" ? Math.min(nearest, projectOntoPolyline(point, edge.points).distance) : nearest),
        Infinity,
      );
      if (nearestCv > coverageDistance) uncovered += 1;
    }
    if (working.edges.some((edge) => edge.extraction === "cv") && uncovered < 0.6 * points.length) continue;
    const nextNodeId = working.nodes.reduce((maxId, node) => Math.max(maxId, node.id), -1) + 1;
    working.nodes.push({ id: nextNodeId, x: points[0][0], y: points[0][1] });
    working.nodes.push({ id: nextNodeId + 1, x: points[points.length - 1][0], y: points[points.length - 1][1] });
    working.edges.push({
      id: working.edges.reduce((maxId, edge) => Math.max(maxId, edge.id), -1) + 1,
      from: nextNodeId,
      to: nextNodeId + 1,
      points,
      bridged: false,
      kind: line.kind,
      extraction: "vlm",
    });
    added += 1;
  }
  if (!added) return { graph: compactGraph(working), addedVlmLines: 0 };
  const snapped = snapDeadEnds(working, snapDistance);
  return { graph: bridgeComponents(snapped, bridgeDistance), addedVlmLines: added };
}

function nodeKey(prefix, id) {
  return prefix + id;
}

/**
 * GPS graph from an analysis-pixel graph. `pixelToUpload` scales analysis pixels into the upload
 * image's pixels, the space of `transform` (the two calibration anchors). `defaultKind` labels CV
 * edges (`walkway` on park signboards, `road` elsewhere). POIs are `{ name, nameEn, category, uv }`
 * in upload UV with `uploadWidth × uploadHeight`.
 */
export function buildStandaloneGraph({ pixelGraph, pixelToUpload, transform, defaultKind = "walkway", pois = [], uploadWidth, uploadHeight, idPrefix = "sa" }) {
  const toLatLng = (point) => applyPixelToGpsTransform(transform, [point[0] * pixelToUpload, point[1] * pixelToUpload]);
  const nodes = new Map();
  for (const node of pixelGraph.nodes) {
    const latLng = toLatLng([node.x, node.y]);
    nodes.set(nodeKey(idPrefix + "-j", node.id), { id: nodeKey(idPrefix + "-j", node.id), label: "Junction", lat: latLng[0], lon: latLng[1] });
  }
  const edges = [];
  for (const edge of pixelGraph.edges) {
    const kind = edge.kind || defaultKind;
    const attributes = PATH_KIND_ATTRIBUTES[kind];
    if (!attributes) continue;
    const polyline = edge.points.map(toLatLng);
    edges.push({
      id: idPrefix + "-e" + edges.length,
      from: nodeKey(idPrefix + "-j", edge.from),
      to: nodeKey(idPrefix + "-j", edge.to),
      type: STANDALONE_EDGE_TYPES.PATH,
      kind,
      pathType: attributes.pathType,
      grade: attributes.grade,
      stepFree: attributes.stepFree,
      bridged: Boolean(edge.bridged),
      extraction: edge.extraction || "cv",
      polyline,
      lengthM: polylineMeters(polyline),
    });
  }
  const graph = { nodes, edges, pois: [], unsnappedPois: [] };
  const firstNode = nodes.values().next().value;
  const planeOrigin = firstNode ? [firstNode.lat, firstNode.lon] : transform ? toLatLng([0, 0]) : [0, 0];
  graph.planeOrigin = planeOrigin;
  graph.plane = createLocalPlane(planeOrigin);
  const componentOf = labelEdgeComponents(graph);
  const majorComponent = largestComponent(graph, componentOf);

  pois.forEach((poi, poiIndex) => {
    const uploadPixel = [poi.uv[0] * uploadWidth, poi.uv[1] * uploadHeight];
    const latLng = applyPixelToGpsTransform(transform, uploadPixel);
    const poiNode = {
      id: idPrefix + "-poi-" + poiIndex,
      label: "POI",
      name: poi.name,
      name_en: poi.nameEn || "",
      category: poi.category,
      placement: poi.placement || "vlm",
      px_x: uploadPixel[0],
      px_y: uploadPixel[1],
      lat: latLng[0],
      lon: latLng[1],
      snapped: false,
    };
    graph.pois.push(poiNode);
    nodes.set(poiNode.id, poiNode);
    const nearest = nearestEdgeProjection(graph, [poiNode.lat, poiNode.lon], (edge) => edge.type === STANDALONE_EDGE_TYPES.PATH);
    const nearestMajor = nearestEdgeProjection(
      graph,
      [poiNode.lat, poiNode.lon],
      (edge) => edge.type === STANDALONE_EDGE_TYPES.PATH && componentOf.get(edge.from) === majorComponent,
    );
    const chosen =
      nearestMajor && nearest && nearestMajor.distanceM <= nearest.distanceM + MAJOR_NETWORK_SLACK_M ? nearestMajor : nearest;
    if (!chosen || chosen.distanceM > POI_SNAP_MAX_M) {
      graph.unsnappedPois.push(poiNode);
      return;
    }
    const junctionId = splitGraphEdge(graph, chosen, idPrefix);
    const junction = nodes.get(junctionId);
    const connector = [
      [poiNode.lat, poiNode.lon],
      [junction.lat, junction.lon],
    ];
    edges.push({
      id: idPrefix + "-snap-" + poiIndex,
      from: poiNode.id,
      to: junctionId,
      type: STANDALONE_EDGE_TYPES.SNAPPED_TO,
      kind: "poi_snap",
      pathType: "walkway",
      grade: "easy",
      stepFree: true,
      bridged: false,
      extraction: "poi_snap",
      polyline: connector,
      lengthM: polylineMeters(connector),
    });
    poiNode.snapped = true;
  });
  return graph;
}

function labelEdgeComponents(graph) {
  const parent = new Map();
  const find = (id) => {
    if (!parent.has(id)) parent.set(id, id);
    let root = id;
    while (parent.get(root) !== root) root = parent.get(root);
    parent.set(id, root);
    return root;
  };
  for (const edge of graph.edges) parent.set(find(edge.from), find(edge.to));
  const componentOf = new Map();
  for (const id of graph.nodes.keys()) componentOf.set(id, find(id));
  return componentOf;
}

function largestComponent(graph, componentOf) {
  const lengthByComponent = new Map();
  for (const edge of graph.edges) {
    const component = componentOf.get(edge.from);
    lengthByComponent.set(component, (lengthByComponent.get(component) || 0) + edge.lengthM);
  }
  let best = null;
  for (const [component, length] of lengthByComponent) if (!best || length > best.length) best = { component, length };
  return best ? best.component : null;
}

/** Nearest projection of `latLng` onto the edges passing `accept`: `{ edge, segmentIndex, latLng, distanceM }`. */
function nearestEdgeProjection(graph, latLng, accept) {
  const point = graph.plane.toPlane(latLng);
  let best = null;
  for (const edge of graph.edges) {
    if (!accept(edge)) continue;
    const projection = projectOntoPolyline(point, edge.polyline.map(graph.plane.toPlane));
    if (!best || projection.distance < best.distanceM) {
      best = { edge, segmentIndex: projection.segmentIndex, latLng: graph.plane.toLatLng(projection.point), distanceM: projection.distance };
    }
  }
  return best;
}

/** Split `projection.edge` at its projection point; returns the junction id (an end node when the point is on it). */
function splitGraphEdge(graph, projection, idPrefix) {
  const { edge, segmentIndex, latLng } = projection;
  const startGap = haversineMeters(latLng, edge.polyline[0]);
  const endGap = haversineMeters(latLng, edge.polyline[edge.polyline.length - 1]);
  if (startGap < 0.5) return edge.from;
  if (endGap < 0.5) return edge.to;
  const junctionId = idPrefix + "-split-" + graph.nodes.size;
  graph.nodes.set(junctionId, { id: junctionId, label: "Junction", lat: latLng[0], lon: latLng[1] });
  const head = edge.polyline.slice(0, segmentIndex + 1).concat([latLng]);
  const tail = [latLng].concat(edge.polyline.slice(segmentIndex + 1));
  const index = graph.edges.indexOf(edge);
  graph.edges.splice(
    index,
    1,
    { ...edge, id: edge.id + "a", to: junctionId, polyline: head, lengthM: polylineMeters(head) },
    { ...edge, id: edge.id + "b", from: junctionId, polyline: tail, lengthM: polylineMeters(tail) },
  );
  return junctionId;
}

/** Whether an edge may be walked under the active filters (POI connectors always may); `pathFilter` is the Smart Search filter. */
export function isEdgeAllowed(edge, { maxDifficulty = "", stepFreeOnly = false, pathFilter = null } = {}) {
  if (edge.type === STANDALONE_EDGE_TYPES.SNAPPED_TO) return true;
  if (stepFreeOnly && edge.stepFree === false) return false;
  if (maxDifficulty && difficultyRank(edge.grade) > difficultyRank(maxDifficulty)) return false;
  if (pathFilter && !edgeMatchesPathFilter(edge, pathFilter)) return false;
  return true;
}

/** Dijkstra distances from `sourceId` over allowed edges (undirected): `{ distance, viaEdge }` maps. */
function shortestPathsFrom(graph, sourceId, filters) {
  const adjacency = new Map();
  for (const edge of graph.edges) {
    if (!isEdgeAllowed(edge, filters)) continue;
    if (!adjacency.has(edge.from)) adjacency.set(edge.from, []);
    if (!adjacency.has(edge.to)) adjacency.set(edge.to, []);
    adjacency.get(edge.from).push({ edge, neighborId: edge.to });
    adjacency.get(edge.to).push({ edge, neighborId: edge.from });
  }
  const distance = new Map([[sourceId, 0]]);
  const viaEdge = new Map();
  const settled = new Set();
  const frontier = [[0, sourceId]];
  while (frontier.length) {
    let minIndex = 0;
    for (let index = 1; index < frontier.length; index += 1) if (frontier[index][0] < frontier[minIndex][0]) minIndex = index;
    const [currentDistance, currentId] = frontier.splice(minIndex, 1)[0];
    if (settled.has(currentId)) continue;
    settled.add(currentId);
    for (const { edge, neighborId } of adjacency.get(currentId) || []) {
      // `costM` weights off-network legs (a dropped pin's connector) above their length.
      const candidate = currentDistance + (edge.costM ?? edge.lengthM);
      if (candidate < (distance.has(neighborId) ? distance.get(neighborId) : Infinity)) {
        distance.set(neighborId, candidate);
        viaEdge.set(neighborId, { edge, previousId: currentId });
        frontier.push([candidate, neighborId]);
      }
    }
  }
  return { distance, viaEdge };
}

function orientedPolyline(edge, fromId) {
  return edge.from === fromId ? edge.polyline : edge.polyline.slice().reverse();
}

function appendCoordinates(target, coordinates) {
  for (const coordinate of coordinates) {
    const last = target[target.length - 1];
    if (!last || Math.abs(last[0] - coordinate[0]) > 1e-9 || Math.abs(last[1] - coordinate[1]) > 1e-9) target.push(coordinate);
  }
}

/**
 * Route from `userLatLng` to the POI `goalId`. Returns `{ coordinates, totalDist, originSnap:
 * { userLatLng, snapLatLng, snapDistM, nearestRoadM }, endLabel }` (the shape
 * `renderGlowingCypherRoute` draws), or `{ error }` when the POI is not connected or nothing
 * walkable under the filters reaches it.
 */
export function routeStandaloneFromPosition(graph, userLatLng, goalId, filters = {}) {
  const goal = graph.nodes.get(goalId);
  if (!goal) return { error: "unknown destination" };
  const goalName = goal.name || goal.id;
  if (goal.label === "POI" && !goal.snapped) {
    return { error: goalName + " is more than " + POI_SNAP_MAX_M + " m from every extracted path" };
  }
  const { distance: distanceToGoal, viaEdge } = shortestPathsFrom(graph, goalId, filters);
  const nearestRoad = nearestEdgeProjection(graph, userLatLng, (edge) => edge.type === STANDALONE_EDGE_TYPES.PATH);
  const userPoint = graph.plane.toPlane(userLatLng);
  const entries = [];
  for (const edge of graph.edges) {
    if (edge.type !== STANDALONE_EDGE_TYPES.PATH || !isEdgeAllowed(edge, filters)) continue;
    if (!distanceToGoal.has(edge.from) && !distanceToGoal.has(edge.to)) continue;
    const projection = projectOntoPolyline(userPoint, edge.polyline.map(graph.plane.toPlane));
    entries.push({ edge, projection });
  }
  if (!entries.length) return { error: "no walkable path reaches " + goalName + " with the active filters" };
  const nearestReachableM = Math.min(...entries.map((entry) => entry.projection.distance));
  let best = null;
  for (const { edge, projection } of entries) {
    if (projection.distance > nearestReachableM + ORIGIN_ENTRY_SLACK_M) continue;
    const snapLatLng = graph.plane.toLatLng(projection.point);
    const towardStart = [snapLatLng].concat(edge.polyline.slice(0, projection.segmentIndex + 1).reverse());
    const towardEnd = [snapLatLng].concat(edge.polyline.slice(projection.segmentIndex + 1));
    for (const [exitNodeId, partial] of [
      [edge.from, towardStart],
      [edge.to, towardEnd],
    ]) {
      if (!distanceToGoal.has(exitNodeId)) continue;
      const networkM = polylineMeters(partial) + distanceToGoal.get(exitNodeId);
      const cost = OFF_NETWORK_WEIGHT * projection.distance + networkM;
      if (!best || cost < best.cost) best = { cost, snapLatLng, snapDistM: projection.distance, partial, exitNodeId, networkM };
    }
  }
  if (!best) return { error: "no walkable path reaches " + goalName + " with the active filters" };
  // User position, then the exact snap point (the renderer splits the dashed connector off there).
  const coordinates = [[userLatLng[0], userLatLng[1]], best.snapLatLng];
  appendCoordinates(coordinates, best.partial.slice(1));
  let cursorId = best.exitNodeId;
  while (cursorId !== goalId) {
    // `viaEdge` points from each node back towards the goal (the Dijkstra source).
    const step = viaEdge.get(cursorId);
    if (!step) break;
    appendCoordinates(coordinates, orientedPolyline(step.edge, cursorId));
    cursorId = step.previousId;
  }
  return {
    coordinates,
    totalDist: best.snapDistM + best.networkM,
    endLabel: goalName,
    originSnap: {
      userLatLng: [userLatLng[0], userLatLng[1]],
      snapLatLng: best.snapLatLng,
      snapDistM: best.snapDistM,
      nearestRoadM: nearestRoad ? nearestRoad.distanceM : null,
    },
  };
}

/** Ids of the nodes reachable from the walkable roads next to `latLng` under `filters`. */
function nodesReachableFromRoadsNear(graph, latLng, filters) {
  const point = graph.plane.toPlane(latLng);
  const projections = [];
  for (const edge of graph.edges) {
    if (edge.type !== STANDALONE_EDGE_TYPES.PATH || !isEdgeAllowed(edge, filters)) continue;
    projections.push({ edge, distanceM: projectOntoPolyline(point, edge.polyline.map(graph.plane.toPlane)).distance });
  }
  if (!projections.length) return new Set();
  const nearestM = Math.min(...projections.map((projection) => projection.distanceM));
  const reachable = new Set();
  for (const { edge, distanceM } of projections) {
    if (distanceM > nearestM + ORIGIN_ENTRY_SLACK_M || reachable.has(edge.from)) continue;
    for (const nodeId of shortestPathsFrom(graph, edge.from, filters).distance.keys()) reachable.add(nodeId);
  }
  return reachable;
}

/**
 * Route from `userLatLng` to the arbitrary point `destinationLatLng` (a temporary dropped pin),
 * the standalone twin of the backend's `GET /api/route?to_lat=…&to_lon=…`. The pin leaves the
 * network where it is nearest to a road reachable from the user (other such roads up to 12 m
 * farther are also tried), by a straight connector weighted 2× as off-network walking. The pin,
 * its road exit points and the split road pieces live in a copy of the graph for this query only.
 * Returns what `routeStandaloneFromPosition` returns (`totalDist` is the real walking distance)
 * plus `destinationSnap: { destinationLatLng, snapLatLng, snapDistM, nearestRoadM }`, or `{ error }`.
 */
export function routeStandaloneToPoint(graph, userLatLng, destinationLatLng, filters = {}) {
  const [destinationLat, destinationLon] = destinationLatLng || [];
  if (!Number.isFinite(destinationLat) || !Number.isFinite(destinationLon)) return { error: "invalid destination" };
  const reachableFromUser = nodesReachableFromRoadsNear(graph, userLatLng, filters);
  const nearestRoad = nearestEdgeProjection(graph, destinationLatLng, (edge) => edge.type === STANDALONE_EDGE_TYPES.PATH);
  const destinationPoint = graph.plane.toPlane(destinationLatLng);
  const exits = [];
  for (const edge of graph.edges) {
    if (edge.type !== STANDALONE_EDGE_TYPES.PATH || !isEdgeAllowed(edge, filters)) continue;
    if (!reachableFromUser.has(edge.from) && !reachableFromUser.has(edge.to)) continue;
    exits.push({ edge, projection: projectOntoPolyline(destinationPoint, edge.polyline.map(graph.plane.toPlane)) });
  }
  if (!exits.length) return { error: "no walkable path reachable from your position runs near the dropped pin" };
  const nearestExitM = Math.min(...exits.map((exit) => exit.projection.distance));

  const routingGraph = { ...graph, nodes: new Map(graph.nodes), edges: graph.edges.slice() };
  routingGraph.nodes.set(TEMPORARY_DESTINATION_ID, {
    id: TEMPORARY_DESTINATION_ID,
    label: "TemporaryDestination",
    name: TEMPORARY_DESTINATION_NAME,
    temporary: true,
    lat: destinationLat,
    lon: destinationLon,
  });
  const exitPoints = [];
  for (const { edge, projection } of exits) {
    if (projection.distance > nearestExitM + ORIGIN_ENTRY_SLACK_M) continue;
    const exitIndex = exitPoints.length;
    const exitId = TEMPORARY_DESTINATION_ID + "-snap-" + exitIndex;
    const snapLatLng = graph.plane.toLatLng(projection.point);
    exitPoints.push({ snapLatLng, snapDistM: projection.distance });
    routingGraph.nodes.set(exitId, { id: exitId, label: "Junction", lat: snapLatLng[0], lon: snapLatLng[1] });
    // The road's two pieces up to the exit point (the user may also join them, so a pin on the
    // user's own road is reached along it), and the straight leg off the road to the pin.
    const head = edge.polyline.slice(0, projection.segmentIndex + 1).concat([snapLatLng]);
    const tail = [snapLatLng].concat(edge.polyline.slice(projection.segmentIndex + 1));
    routingGraph.edges.push(
      { ...edge, id: exitId + "-head", to: exitId, polyline: head, lengthM: polylineMeters(head) },
      { ...edge, id: exitId + "-tail", from: exitId, polyline: tail, lengthM: polylineMeters(tail) },
      {
        id: exitId + "-connector",
        type: STANDALONE_EDGE_TYPES.SNAPPED_TO,
        kind: "destination_connector",
        from: exitId,
        to: TEMPORARY_DESTINATION_ID,
        polyline: [snapLatLng, [destinationLat, destinationLon]],
        lengthM: projection.distance,
        costM: Math.max(OFF_NETWORK_WEIGHT * projection.distance, 0.1),
      },
    );
  }

  const route = routeStandaloneFromPosition(routingGraph, userLatLng, TEMPORARY_DESTINATION_ID, filters);
  if (route.error) return { error: route.error.replace(TEMPORARY_DESTINATION_NAME, "the dropped pin") };
  // The route ends exit point → pin (an exit point on the pin itself leaves no separate vertex).
  const coordinates = route.coordinates;
  const lastCoordinate = coordinates[coordinates.length - 1];
  const exitCoordinate = coordinates.length >= 2 ? coordinates[coordinates.length - 2] : lastCoordinate;
  let usedExit = exitPoints[0];
  for (const exitPoint of exitPoints) {
    if (haversineMeters(exitPoint.snapLatLng, exitCoordinate) < haversineMeters(usedExit.snapLatLng, exitCoordinate)) {
      usedExit = exitPoint;
    }
  }
  return {
    ...route,
    totalDist: polylineMeters(coordinates),
    endLabel: TEMPORARY_DESTINATION_NAME,
    destinationSnap: {
      destinationLatLng: [destinationLat, destinationLon],
      snapLatLng: usedExit.snapLatLng,
      snapDistM: usedExit.snapDistM,
      nearestRoadM: nearestRoad ? nearestRoad.distanceM : null,
    },
  };
}

/** `/api/route`-shaped JSON for `loadRoute`: drawn network edges and every node (POIs routable). */
export function buildStandaloneRouteJson(graph) {
  return {
    network: graph.edges.map((edge) => ({
      id: edge.id,
      type: edge.type,
      kind: edge.kind,
      path_type: edge.pathType,
      grade: edge.grade,
      step_free: edge.stepFree,
      length_m: edge.lengthM,
      bridged: edge.bridged,
      extraction: edge.extraction,
      polyline: edge.polyline,
    })),
    nodes: [],
    all_nodes: Array.from(graph.nodes.values()),
    edges: [],
  };
}

/** Counts for status lines: `{ junctionCount, edgeCount, poiCount, snappedPoiCount, lengthM }`. */
export function summarizeStandaloneGraph(graph) {
  const pathEdges = graph.edges.filter((edge) => edge.type === STANDALONE_EDGE_TYPES.PATH);
  return {
    junctionCount: Array.from(graph.nodes.values()).filter((node) => node.label === "Junction").length,
    edgeCount: pathEdges.length,
    poiCount: graph.pois.length,
    snappedPoiCount: graph.pois.filter((poi) => poi.snapped).length,
    lengthM: pathEdges.reduce((sum, edge) => sum + edge.lengthM, 0),
  };
}

/** Version of the plain form written by `serializeStandaloneGraph`. */
export const STANDALONE_GRAPH_FORMAT_VERSION = 1;

/**
 * Plain, JSON-safe copy of a standalone graph, to keep it (browser storage, files): nodes as a
 * list, edges, and the local plane's origin. `restoreStandaloneGraph` rebuilds the live graph.
 */
export function serializeStandaloneGraph(graph) {
  return {
    version: STANDALONE_GRAPH_FORMAT_VERSION,
    planeOrigin: graph.planeOrigin ? [graph.planeOrigin[0], graph.planeOrigin[1]] : null,
    nodes: Array.from(graph.nodes.values(), (node) => ({ ...node })),
    edges: graph.edges.map((edge) => ({ ...edge, polyline: edge.polyline.map((point) => [point[0], point[1]]) })),
  };
}

/**
 * Live standalone graph from `serializeStandaloneGraph`'s output: the node map, POIs (the same
 * objects as their nodes, snapped or not) and the local plane. Throws on another format version.
 */
export function restoreStandaloneGraph(plainGraph) {
  if (!plainGraph || plainGraph.version !== STANDALONE_GRAPH_FORMAT_VERSION) {
    throw new Error("unsupported stored graph (format " + (plainGraph && plainGraph.version) + ")");
  }
  const nodes = new Map();
  for (const node of plainGraph.nodes) nodes.set(node.id, { ...node });
  const edges = plainGraph.edges.map((edge) => ({ ...edge, polyline: edge.polyline.map((point) => [point[0], point[1]]) }));
  const poiNodes = Array.from(nodes.values()).filter((node) => node.label === "POI");
  const firstNode = nodes.values().next().value;
  const planeOrigin = plainGraph.planeOrigin || (firstNode ? [firstNode.lat, firstNode.lon] : [0, 0]);
  return {
    nodes,
    edges,
    pois: poiNodes,
    unsnappedPois: poiNodes.filter((node) => !node.snapped),
    planeOrigin,
    plane: createLocalPlane(planeOrigin),
  };
}
