/**
 * Mask → path graph on the device (standalone app), the JS counterpart of the backend's
 * `src/trace.rs` (thinning, junction splitting, spur pruning, RDP) and the gap passes of
 * `src/solve.rs` (dead-end snaps onto a road just across a gap, then bounded bridges that join
 * separate components, shortest first, Kruskal-style so no cycle is added by a bridge).
 *
 * Works in analysis-image pixels: `{ nodes: [{ id, x, y }], edges: [{ id, from, to, points: [[x, y], …], bridged }] }`.
 */

const NEIGHBOR_OFFSETS = [
  [0, -1],
  [1, -1],
  [1, 0],
  [1, 1],
  [0, 1],
  [-1, 1],
  [-1, 0],
  [-1, -1],
];

/** Zhang–Suen thinning to a one-pixel-wide 8-connected skeleton (new mask). */
export function thinMask(mask, width, height) {
  const skeleton = Uint8Array.from(mask);
  for (let x = 0; x < width; x += 1) {
    skeleton[x] = 0;
    skeleton[(height - 1) * width + x] = 0;
  }
  for (let y = 0; y < height; y += 1) {
    skeleton[y * width] = 0;
    skeleton[y * width + width - 1] = 0;
  }
  const toClear = [];
  let changed = true;
  while (changed) {
    changed = false;
    for (let pass = 0; pass < 2; pass += 1) {
      toClear.length = 0;
      for (let y = 1; y < height - 1; y += 1) {
        for (let x = 1; x < width - 1; x += 1) {
          const index = y * width + x;
          if (!skeleton[index]) continue;
          const north = skeleton[index - width];
          const northEast = skeleton[index - width + 1];
          const east = skeleton[index + 1];
          const southEast = skeleton[index + width + 1];
          const south = skeleton[index + width];
          const southWest = skeleton[index + width - 1];
          const west = skeleton[index - 1];
          const northWest = skeleton[index - width - 1];
          const ring = [north, northEast, east, southEast, south, southWest, west, northWest];
          const neighborCount = north + northEast + east + southEast + south + southWest + west + northWest;
          if (neighborCount < 2 || neighborCount > 6) continue;
          let transitions = 0;
          for (let ringIndex = 0; ringIndex < 8; ringIndex += 1) {
            if (ring[ringIndex] === 0 && ring[(ringIndex + 1) % 8] === 1) transitions += 1;
          }
          if (transitions !== 1) continue;
          if (pass === 0) {
            if (north * east * south !== 0 || east * south * west !== 0) continue;
          } else if (north * east * west !== 0 || north * south * west !== 0) {
            continue;
          }
          toClear.push(index);
        }
      }
      for (const index of toClear) skeleton[index] = 0;
      if (toClear.length) changed = true;
    }
  }
  return skeleton;
}

function skeletonNeighbors(skeleton, width, height, index) {
  const x = index % width;
  const y = (index - x) / width;
  const neighbors = [];
  for (const [offsetX, offsetY] of NEIGHBOR_OFFSETS) {
    const neighborX = x + offsetX;
    const neighborY = y + offsetY;
    if (neighborX < 0 || neighborY < 0 || neighborX >= width || neighborY >= height) continue;
    const neighbor = neighborY * width + neighborX;
    if (skeleton[neighbor]) neighbors.push(neighbor);
  }
  return neighbors;
}

/** Perpendicular distance of `point` from segment `start`–`end`. */
function distanceToSegment(point, start, end) {
  const deltaX = end[0] - start[0];
  const deltaY = end[1] - start[1];
  const lengthSquared = deltaX * deltaX + deltaY * deltaY;
  if (lengthSquared === 0) return Math.hypot(point[0] - start[0], point[1] - start[1]);
  const along = Math.max(0, Math.min(1, ((point[0] - start[0]) * deltaX + (point[1] - start[1]) * deltaY) / lengthSquared));
  return Math.hypot(point[0] - (start[0] + along * deltaX), point[1] - (start[1] + along * deltaY));
}

/** Ramer–Douglas–Peucker simplification (endpoints kept). */
export function simplifyPolyline(points, tolerance) {
  if (points.length <= 2) return points.slice();
  const keep = new Uint8Array(points.length);
  keep[0] = 1;
  keep[points.length - 1] = 1;
  const stack = [[0, points.length - 1]];
  while (stack.length) {
    const [first, last] = stack.pop();
    let farthestIndex = -1;
    let farthestDistance = tolerance;
    for (let index = first + 1; index < last; index += 1) {
      const distance = distanceToSegment(points[index], points[first], points[last]);
      if (distance > farthestDistance) {
        farthestDistance = distance;
        farthestIndex = index;
      }
    }
    if (farthestIndex >= 0) {
      keep[farthestIndex] = 1;
      stack.push([first, farthestIndex], [farthestIndex, last]);
    }
  }
  return points.filter((_, index) => keep[index]);
}

export function polylineLength(points) {
  let length = 0;
  for (let index = 1; index < points.length; index += 1) {
    length += Math.hypot(points[index][0] - points[index - 1][0], points[index][1] - points[index - 1][1]);
  }
  return length;
}

/**
 * Trace a skeleton into nodes (end points, junction clusters) and pixel polylines between them.
 * Closed loops without any junction get one node.
 */
export function traceSkeletonGraph(skeleton, width, height) {
  const pixelCount = width * height;
  const degree = new Uint8Array(pixelCount);
  for (let index = 0; index < pixelCount; index += 1) {
    if (skeleton[index]) degree[index] = skeletonNeighbors(skeleton, width, height, index).length;
  }
  const nodeOfPixel = new Int32Array(pixelCount).fill(-1);
  const nodes = [];
  const addNodeCluster = (seedIndex) => {
    const nodeId = nodes.length;
    const cluster = [seedIndex];
    nodeOfPixel[seedIndex] = nodeId;
    for (let cursor = 0; cursor < cluster.length; cursor += 1) {
      for (const neighbor of skeletonNeighbors(skeleton, width, height, cluster[cursor])) {
        if (nodeOfPixel[neighbor] < 0 && degree[neighbor] >= 3) {
          nodeOfPixel[neighbor] = nodeId;
          cluster.push(neighbor);
        }
      }
    }
    let sumX = 0;
    let sumY = 0;
    for (const index of cluster) {
      sumX += index % width;
      sumY += Math.floor(index / width);
    }
    nodes.push({ id: nodeId, x: sumX / cluster.length, y: sumY / cluster.length, pixels: cluster });
    return nodeId;
  };
  for (let index = 0; index < pixelCount; index += 1) {
    if (skeleton[index] && nodeOfPixel[index] < 0 && (degree[index] === 1 || degree[index] >= 3 || degree[index] === 0)) {
      addNodeCluster(index);
    }
  }

  const visitedPixel = new Uint8Array(pixelCount);
  const edges = [];
  const pixelPoint = (index) => [index % width, Math.floor(index / width)];
  const walkFrom = (startNodeId, firstPixel, previousPixel) => {
    const points = [[nodes[startNodeId].x, nodes[startNodeId].y]];
    let current = firstPixel;
    let previous = previousPixel;
    for (;;) {
      if (nodeOfPixel[current] >= 0) {
        const endNodeId = nodeOfPixel[current];
        points.push([nodes[endNodeId].x, nodes[endNodeId].y]);
        return { endNodeId, points };
      }
      visitedPixel[current] = 1;
      points.push(pixelPoint(current));
      // Prefer arriving at another node, then continuing along unvisited line pixels, and only
      // then closing a loop back to the start node (never right after leaving it).
      const candidates = skeletonNeighbors(skeleton, width, height, current).filter((neighbor) => neighbor !== previous);
      const next =
        candidates.find((neighbor) => nodeOfPixel[neighbor] >= 0 && nodeOfPixel[neighbor] !== startNodeId) ??
        candidates.find((neighbor) => nodeOfPixel[neighbor] < 0 && !visitedPixel[neighbor]) ??
        (points.length > 3 ? candidates.find((neighbor) => nodeOfPixel[neighbor] === startNodeId) : undefined);
      if (next === undefined) return { endNodeId: -1, points };
      previous = current;
      current = next;
    }
  };
  for (const node of nodes) {
    for (const nodePixel of node.pixels) {
      for (const neighbor of skeletonNeighbors(skeleton, width, height, nodePixel)) {
        if (nodeOfPixel[neighbor] === node.id || visitedPixel[neighbor]) continue;
        if (nodeOfPixel[neighbor] >= 0) {
          // Two node clusters touching directly: a zero-length link, kept so they stay joined.
          const otherId = nodeOfPixel[neighbor];
          if (otherId > node.id && !edges.some((edge) => (edge.from === node.id && edge.to === otherId) || (edge.from === otherId && edge.to === node.id))) {
            edges.push({ from: node.id, to: otherId, points: [[node.x, node.y], [nodes[otherId].x, nodes[otherId].y]] });
          }
          continue;
        }
        const { endNodeId, points } = walkFrom(node.id, neighbor, nodePixel);
        if (endNodeId >= 0 && points.length >= 2) edges.push({ from: node.id, to: endNodeId, points });
      }
    }
  }
  // Closed loops with no end point or junction.
  for (let index = 0; index < pixelCount; index += 1) {
    if (!skeleton[index] || visitedPixel[index] || nodeOfPixel[index] >= 0) continue;
    const loopNodeId = addNodeCluster(index);
    const firstNeighbor = skeletonNeighbors(skeleton, width, height, index)[0];
    if (firstNeighbor === undefined) continue;
    const { endNodeId, points } = walkFrom(loopNodeId, firstNeighbor, index);
    if (endNodeId === loopNodeId && points.length >= 4) edges.push({ from: loopNodeId, to: loopNodeId, points });
  }
  return {
    nodes: nodes.map(({ id, x, y }) => ({ id, x, y })),
    edges: edges.map((edge, edgeIndex) => ({ ...edge, id: edgeIndex, bridged: false })),
  };
}

function nodeDegrees(graph) {
  const degrees = new Map(graph.nodes.map((node) => [node.id, 0]));
  for (const edge of graph.edges) {
    degrees.set(edge.from, degrees.get(edge.from) + 1);
    degrees.set(edge.to, degrees.get(edge.to) + 1);
  }
  return degrees;
}

/** Drop nodes without edges and renumber nodes and edges densely. */
export function compactGraph(graph) {
  const used = new Set();
  for (const edge of graph.edges) {
    used.add(edge.from);
    used.add(edge.to);
  }
  const newIds = new Map();
  const nodes = [];
  for (const node of graph.nodes) {
    if (!used.has(node.id)) continue;
    newIds.set(node.id, nodes.length);
    nodes.push({ ...node, id: nodes.length });
  }
  return {
    nodes,
    edges: graph.edges.map((edge, edgeIndex) => ({ ...edge, id: edgeIndex, from: newIds.get(edge.from), to: newIds.get(edge.to) })),
  };
}

/** Repeatedly remove dead-end branches shorter than `maxSpurLength` that hang off a junction. */
export function pruneSpurs(graph, maxSpurLength) {
  let edges = graph.edges.slice();
  for (let round = 0; round < 3; round += 1) {
    const degrees = nodeDegrees({ nodes: graph.nodes, edges });
    const kept = edges.filter((edge) => {
      if (edge.from === edge.to) return true;
      const fromDegree = degrees.get(edge.from);
      const toDegree = degrees.get(edge.to);
      const isSpur = (fromDegree === 1 && toDegree >= 3) || (toDegree === 1 && fromDegree >= 3);
      return !(isSpur && polylineLength(edge.points) < maxSpurLength);
    });
    if (kept.length === edges.length) break;
    edges = kept;
  }
  return mergeDegreeTwoNodes({ nodes: graph.nodes, edges });
}

/** Join the two edges of every degree-2 node (left after pruning) into one polyline. */
export function mergeDegreeTwoNodes(graph) {
  let edges = graph.edges.map((edge) => ({ ...edge, points: edge.points.slice() }));
  let merged = true;
  while (merged) {
    merged = false;
    const degrees = nodeDegrees({ nodes: graph.nodes, edges });
    for (const node of graph.nodes) {
      if (degrees.get(node.id) !== 2) continue;
      const touching = edges.filter((edge) => edge.from === node.id || edge.to === node.id);
      if (touching.length !== 2 || touching[0] === touching[1] || touching.some((edge) => edge.from === edge.to)) continue;
      const [first, second] = touching;
      const firstPoints = first.to === node.id ? first.points : first.points.slice().reverse();
      const firstStart = first.to === node.id ? first.from : first.to;
      const secondPoints = second.from === node.id ? second.points : second.points.slice().reverse();
      const secondEnd = second.from === node.id ? second.to : second.from;
      const joined = {
        ...first,
        from: firstStart,
        to: secondEnd,
        points: firstPoints.concat(secondPoints.slice(1)),
        bridged: Boolean(first.bridged || second.bridged),
      };
      edges = edges.filter((edge) => edge !== first && edge !== second).concat(joined);
      merged = true;
      break;
    }
  }
  return compactGraph({ nodes: graph.nodes, edges });
}

/** Closest point of a polyline to `point`: `{ distance, segmentIndex, point }`. */
export function projectOntoPolyline(point, points) {
  let best = { distance: Infinity, segmentIndex: 0, point: points[0] };
  for (let segmentIndex = 0; segmentIndex + 1 < points.length; segmentIndex += 1) {
    const start = points[segmentIndex];
    const end = points[segmentIndex + 1];
    const deltaX = end[0] - start[0];
    const deltaY = end[1] - start[1];
    const lengthSquared = deltaX * deltaX + deltaY * deltaY;
    const along =
      lengthSquared === 0 ? 0 : Math.max(0, Math.min(1, ((point[0] - start[0]) * deltaX + (point[1] - start[1]) * deltaY) / lengthSquared));
    const projected = [start[0] + along * deltaX, start[1] + along * deltaY];
    const distance = Math.hypot(point[0] - projected[0], point[1] - projected[1]);
    if (distance < best.distance) best = { distance, segmentIndex, point: projected };
  }
  return best;
}

/**
 * Split `edge` at a projection (`segmentIndex`, `point`) and return the new node's id. A
 * projection onto an end returns that end node instead.
 */
export function splitEdgeAt(graph, edge, segmentIndex, point, endSnapDistance = 1.5) {
  const startPoint = edge.points[0];
  const endPoint = edge.points[edge.points.length - 1];
  if (Math.hypot(point[0] - startPoint[0], point[1] - startPoint[1]) <= endSnapDistance) return edge.from;
  if (Math.hypot(point[0] - endPoint[0], point[1] - endPoint[1]) <= endSnapDistance) return edge.to;
  const newNodeId = graph.nodes.reduce((maxId, node) => Math.max(maxId, node.id), -1) + 1;
  graph.nodes.push({ id: newNodeId, x: point[0], y: point[1] });
  const head = edge.points.slice(0, segmentIndex + 1).concat([point]);
  const tail = [point].concat(edge.points.slice(segmentIndex + 1));
  const nextEdgeId = graph.edges.reduce((maxId, existing) => Math.max(maxId, existing.id), -1) + 1;
  graph.edges.splice(
    graph.edges.indexOf(edge),
    1,
    { ...edge, to: newNodeId, points: head },
    { ...edge, id: nextEdgeId, from: newNodeId, points: tail },
  );
  return newNodeId;
}

function connectedComponentIds(graph) {
  const parent = new Map(graph.nodes.map((node) => [node.id, node.id]));
  const find = (nodeId) => {
    if (!parent.has(nodeId)) parent.set(nodeId, nodeId);
    let root = nodeId;
    while (parent.get(root) !== root) root = parent.get(root);
    let cursor = nodeId;
    while (parent.get(cursor) !== root) {
      const next = parent.get(cursor);
      parent.set(cursor, root);
      cursor = next;
    }
    return root;
  };
  for (const edge of graph.edges) parent.set(find(edge.from), find(edge.to));
  return { find, union: (left, right) => parent.set(find(left), find(right)) };
}

/** Unit direction a dead end points to (from its edge's interior towards the end node). */
function deadEndDirection(graph, nodeId) {
  const edge = graph.edges.find((candidate) => candidate.from === nodeId || candidate.to === nodeId);
  if (!edge) return null;
  const points = edge.from === nodeId ? edge.points.slice().reverse() : edge.points;
  const end = points[points.length - 1];
  let reference = points[0];
  let travelled = 0;
  for (let index = points.length - 2; index >= 0; index -= 1) {
    travelled += Math.hypot(points[index + 1][0] - points[index][0], points[index + 1][1] - points[index][1]);
    reference = points[index];
    if (travelled >= 12) break;
  }
  const length = Math.hypot(end[0] - reference[0], end[1] - reference[1]);
  return length > 0 ? [(end[0] - reference[0]) / length, (end[1] - reference[1]) / length] : null;
}

/**
 * Join each dead end to the nearest road just across a gap (≤ `snapDistance` px) that it faces,
 * splitting that road at the landing point (`solve.rs` endpoint snaps; text labels and drawing
 * gaps interrupt walkways).
 */
export function snapDeadEnds(graph, snapDistance) {
  const working = { nodes: graph.nodes.map((node) => ({ ...node })), edges: graph.edges.map((edge) => ({ ...edge })) };
  const degrees = nodeDegrees(working);
  const deadEnds = working.nodes.filter((node) => degrees.get(node.id) === 1).map((node) => node.id);
  for (const deadEndId of deadEnds) {
    const node = working.nodes.find((candidate) => candidate.id === deadEndId);
    const direction = deadEndDirection(working, deadEndId);
    if (!node || !direction) continue;
    const ownEdge = working.edges.find((edge) => edge.from === deadEndId || edge.to === deadEndId);
    let best = null;
    for (const edge of working.edges) {
      if (edge === ownEdge) continue;
      const projection = projectOntoPolyline([node.x, node.y], edge.points);
      if (projection.distance > snapDistance || (best && projection.distance >= best.projection.distance)) continue;
      const towardX = projection.point[0] - node.x;
      const towardY = projection.point[1] - node.y;
      const facing = projection.distance < 3 || (towardX * direction[0] + towardY * direction[1]) / projection.distance > 0.5;
      if (facing) best = { edge, projection };
    }
    if (!best) continue;
    const landingNodeId = splitEdgeAt(working, best.edge, best.projection.segmentIndex, best.projection.point);
    if (landingNodeId === deadEndId) continue;
    const landing = working.nodes.find((candidate) => candidate.id === landingNodeId);
    working.edges.push({
      id: working.edges.reduce((maxId, edge) => Math.max(maxId, edge.id), -1) + 1,
      from: deadEndId,
      to: landingNodeId,
      points: [
        [node.x, node.y],
        [landing.x, landing.y],
      ],
      bridged: true,
    });
  }
  return compactGraph(working);
}

/**
 * Join separate components with straight bridges no longer than `maxBridgeDistance` px, from a
 * dead end of one component to the nearest point of another, shortest first (Kruskal), so each
 * pair of components gets at most one bridge.
 */
/**
 * Join components: each dead end bridges to the nearest other component, shortest bridges first,
 * at most one per component pair. Bridges up to `maxBridgeDistance`; those longer than
 * `facing.freeDistance` must leave the dead end within `facing.maxAngleDeg` of the walkway's own
 * direction (the backend's `max_angle_deviation_deg`), so long bridges continue a path instead of
 * cutting across a lawn.
 */
export function bridgeComponents(graph, maxBridgeDistance, facing = null) {
  const working = { nodes: graph.nodes.map((node) => ({ ...node })), edges: graph.edges.map((edge) => ({ ...edge })) };
  const components = connectedComponentIds(working);
  const degrees = nodeDegrees(working);
  const cosMaxAngle = facing ? Math.cos((facing.maxAngleDeg * Math.PI) / 180) : -1;
  const isFacing = (node, direction, point, distance) => {
    if (!facing || distance <= facing.freeDistance) return true;
    if (!direction) return false;
    return ((point[0] - node.x) * direction[0] + (point[1] - node.y) * direction[1]) / distance >= cosMaxAngle;
  };
  const candidates = [];
  for (const node of working.nodes) {
    if (degrees.get(node.id) !== 1) continue;
    const nodeRoot = components.find(node.id);
    const direction = facing ? deadEndDirection(working, node.id) : null;
    const bestByComponent = new Map();
    for (const edge of working.edges) {
      const edgeRoot = components.find(edge.from);
      if (edgeRoot === nodeRoot) continue;
      const projection = projectOntoPolyline([node.x, node.y], edge.points);
      if (projection.distance > maxBridgeDistance || !isFacing(node, direction, projection.point, projection.distance)) continue;
      const previous = bestByComponent.get(edgeRoot);
      if (!previous || projection.distance < previous.projection.distance) bestByComponent.set(edgeRoot, { nodeId: node.id, edge, projection, direction });
    }
    candidates.push(...bestByComponent.values());
  }
  candidates.sort((left, right) => left.projection.distance - right.projection.distance);
  for (const candidate of candidates) {
    const targetRoot = components.find(candidate.edge.from);
    if (components.find(candidate.nodeId) === targetRoot) continue;
    // Earlier bridges may have split the target edge: project again onto the target
    // component's current edges.
    const node = working.nodes.find((entry) => entry.id === candidate.nodeId);
    let best = null;
    for (const edge of working.edges) {
      if (components.find(edge.from) !== targetRoot) continue;
      const projection = projectOntoPolyline([node.x, node.y], edge.points);
      if (!isFacing(node, candidate.direction, projection.point, projection.distance)) continue;
      if (!best || projection.distance < best.projection.distance) best = { edge, projection };
    }
    if (!best || best.projection.distance > maxBridgeDistance) continue;
    const targetEdgeStart = best.edge.from;
    const landingNodeId = splitEdgeAt(working, best.edge, best.projection.segmentIndex, best.projection.point);
    const landing = working.nodes.find((entry) => entry.id === landingNodeId);
    components.union(landingNodeId, targetEdgeStart);
    components.union(candidate.nodeId, landingNodeId);
    working.edges.push({
      id: working.edges.reduce((maxId, edge) => Math.max(maxId, edge.id), -1) + 1,
      from: candidate.nodeId,
      to: landingNodeId,
      points: [
        [node.x, node.y],
        [landing.x, landing.y],
      ],
      bridged: true,
    });
  }
  return compactGraph(working);
}

/** Share of the total edge length in the largest connected component (0–1). */
export function largestComponentShare(graph) {
  const components = connectedComponentIds(graph);
  const lengthByRoot = new Map();
  let total = 0;
  for (const edge of graph.edges) {
    const length = polylineLength(edge.points);
    const root = components.find(edge.from);
    lengthByRoot.set(root, (lengthByRoot.get(root) || 0) + length);
    total += length;
  }
  return total > 0 ? Math.max(...lengthByRoot.values()) / total : 0;
}

export const VECTORIZE_PARAMS = Object.freeze({
  simplifyTolerancePx: 1.2,
  minSpurLengthPx: 8,
  spurHalfWidthFactor: 4,
  minSnapDistancePx: 12,
  snapHalfWidthFactor: 2.5,
  snapFraction: 0,
  bridgeFraction: 0.05,
  facingBridge: null,
  minEdgeLengthPx: 3,
});

/**
 * Park walkways (`SolveParams::for_evidence` with a map region): walkways end at plazas, lawns
 * and the bare board between two map parts, so dead ends snap up to 2.5 % of the longer side and
 * bridges reach 14 % of it; bridges longer than the plain 5 % must face along the walkway (38°).
 */
export const PARK_VECTORIZE_PARAMS = Object.freeze({
  ...VECTORIZE_PARAMS,
  snapFraction: 0.025,
  bridgeFraction: 0.14,
  facingBridge: Object.freeze({ freeFraction: 0.05, maxAngleDeg: 38 }),
});

/**
 * Full mask → graph pass: thin, trace, prune spurs, simplify, snap dead ends across gaps and
 * bridge components. `halfWidth` is the walkway half-width measured on the mask.
 */
export function vectorizePathMask(mask, width, height, halfWidth, params = VECTORIZE_PARAMS) {
  const skeleton = thinMask(mask, width, height);
  let graph = traceSkeletonGraph(skeleton, width, height);
  const strokeHalfWidth = halfWidth || 2;
  graph = pruneSpurs(graph, Math.max(params.minSpurLengthPx, strokeHalfWidth * params.spurHalfWidthFactor));
  graph = compactGraph({
    nodes: graph.nodes,
    edges: graph.edges
      .filter((edge) => edge.from !== edge.to || polylineLength(edge.points) > params.minEdgeLengthPx * 4)
      .map((edge) => ({ ...edge, points: simplifyPolyline(edge.points, params.simplifyTolerancePx) })),
  });
  const longerSide = Math.max(width, height);
  graph = snapDeadEnds(
    graph,
    Math.max(params.minSnapDistancePx, strokeHalfWidth * 2 * params.snapHalfWidthFactor, longerSide * params.snapFraction),
  );
  const facing = params.facingBridge
    ? {
        freeDistance: longerSide * params.facingBridge.freeFraction,
        maxAngleDeg: params.facingBridge.maxAngleDeg,
      }
    : null;
  graph = bridgeComponents(graph, longerSide * params.bridgeFraction, facing);
  return graph;
}
