/**
 * Pure Cypher query builders and route-result extractors for the RelateDB drawer.
 */

const DEFAULT_CUSTOM_POI_COORDS = [35.7219, 139.9832];

function escapeCypherDoubleQuoted(text) {
  return String(text || "")
    .replace(/\\/g, "\\\\")
    .replace(/"/g, '\\"');
}

function isValidLatLonPair(pair) {
  return (
    Array.isArray(pair) &&
    pair.length >= 2 &&
    typeof pair[0] === "number" &&
    typeof pair[1] === "number" &&
    Number.isFinite(pair[0]) &&
    Number.isFinite(pair[1]) &&
    Math.abs(pair[0]) <= 90 &&
    Math.abs(pair[1]) <= 180
  );
}

function formatCoordinateNumber(value) {
  return Number(value).toFixed(6);
}

export function isRefreshPoisCypher(queryText) {
  if (typeof queryText !== "string") return false;
  return /^\s*CALL\s+trailgraph\.refresh_pois\s*\(/i.test(queryText);
}

export function isRouteFromGpsCypher(queryText) {
  if (typeof queryText !== "string") return false;
  return /^\s*CALL\s+trailgraph\.route_from_gps\s*\(/i.test(queryText);
}

export function injectUserGpsParams(params, userPosition) {
  const mergedParams =
    params && typeof params === "object" && !Array.isArray(params)
      ? { ...params }
      : {};
  if (isValidLatLonPair(userPosition)) {
    if (mergedParams.user_lat === undefined || mergedParams.user_lat === null) {
      mergedParams.user_lat = userPosition[0];
    }
    if (mergedParams.user_lon === undefined || mergedParams.user_lon === null) {
      mergedParams.user_lon = userPosition[1];
    }
  }
  return mergedParams;
}

export function routablePoiNodes(availableNodes) {
  const candidateList = Array.isArray(availableNodes) ? availableNodes : [];
  return candidateList.filter(
    (node) =>
      node &&
      (node.label === "POI" || node.hidden === false) &&
      typeof node.name === "string" &&
      node.name.trim().length > 0,
  );
}

const SAME_POINT_TOLERANCE_DEG = 1e-6;

/**
 * The routable POI node a Cypher result point refers to: by `nodeId` when the
 * result carried one, else by identical coordinates (name breaks ties), else by a
 * POI name that is unique on the map. `null` when the point is not a known POI.
 */
export function findPoiNodeForPoint(availableNodes = [], point = null) {
  if (!point) return null;
  const poiNodes = routablePoiNodes(availableNodes);
  if (point.nodeId) {
    const nodeById = poiNodes.find((node) => node.id === point.nodeId);
    if (nodeById) return nodeById;
  }
  const pointName = typeof point.label === "string" ? point.label.trim() : "";
  const nodesAtPoint = poiNodes.filter(
    (node) =>
      Number.isFinite(node.lat) &&
      Number.isFinite(node.lon) &&
      Math.abs(node.lat - point.lat) < SAME_POINT_TOLERANCE_DEG &&
      Math.abs(node.lon - point.lon) < SAME_POINT_TOLERANCE_DEG,
  );
  if (nodesAtPoint.length) {
    return nodesAtPoint.find((node) => node.name.trim() === pointName) || nodesAtPoint[0];
  }
  const nodesWithName = poiNodes.filter((node) => node.name.trim() === pointName);
  return nodesWithName.length === 1 ? nodesWithName[0] : null;
}

/** The POI a GPS → POI route should target: the selected one, else a sensible default. */
export function resolveRouteTargetNode(availableNodes = [], selectedGoalId = "") {
  const poiNodes = routablePoiNodes(availableNodes);
  if (selectedGoalId) {
    const selectedNode = poiNodes.find((node) => node.id === selectedGoalId);
    if (selectedNode) return selectedNode;
  }
  return (
    poiNodes.find((node) => node.name.includes("イオンモール")) ||
    poiNodes.find((node) => node.name.includes("行田公園")) ||
    poiNodes.find((node) => Boolean(node.goal)) ||
    poiNodes[0] ||
    null
  );
}

/**
 * `CALL trailgraph.route_from_gps(...)` for the resolved target. The target is named by
 * its POI name for readability, or by node id when several POIs share that name.
 */
export function buildRouteFromGpsCypher(availableNodes = [], selectedGoalId = "") {
  const targetNode = resolveRouteTargetNode(availableNodes, selectedGoalId);
  if (!targetNode) {
    return `CALL trailgraph.route_from_gps($user_lat, $user_lon, "イオンモール船橋")`;
  }
  const targetName = targetNode.name.trim();
  const isNameAmbiguous =
    routablePoiNodes(availableNodes).filter((node) => node.name.trim() === targetName)
      .length > 1;
  const targetReference = isNameAmbiguous && targetNode.id ? targetNode.id : targetName;
  return `CALL trailgraph.route_from_gps($user_lat, $user_lon, "${escapeCypherDoubleQuoted(targetReference)}")`;
}

/**
 * Optional `route_from_gps` params mirroring the active Smart Search filter (`path_filter`, the
 * wire object of `pathFilterToWire`; step-free is its `step_free` field).
 */
export function buildRouteFilterParams(pathFilterWire) {
  const params = {};
  if (pathFilterWire) params.path_filter = pathFilterWire;
  return params;
}

/**
 * Create POI template. `uniqueSuffix` (e.g. a base-36 timestamp) keeps ids unique across
 * sessions, since `customPoiIndex` restarts at 1 on every page load.
 */
/** Categories offered when creating a POI on the map (the VLM's 11 categories). */
export const POI_CATEGORIES = Object.freeze([
  "pin",
  "landmark",
  "park",
  "station",
  "bus_stop",
  "store",
  "mall",
  "hospital",
  "school",
  "shrine",
  "bath",
]);

/**
 * `CREATE (p:POI {...})` for a new POI at `latLng`. `poiDetails.name` (default
 * `Custom Spot N`) and `poiDetails.category` (one of `POI_CATEGORIES`, default `pin`)
 * describe it.
 */
export function buildCreatePoiCypher(
  mapId,
  latLng,
  customPoiIndex = 1,
  uniqueSuffix = "",
  poiDetails = {},
) {
  const safeMapId = escapeCypherDoubleQuoted(mapId || "park");
  const safeIndex = Math.max(1, Number.isFinite(customPoiIndex) ? Math.floor(customPoiIndex) : 1);
  const safeSuffix = String(uniqueSuffix || "").replace(/[^A-Za-z0-9_-]/g, "");
  const poiId = "poi-custom-" + safeIndex + (safeSuffix ? "-" + safeSuffix : "");
  const coords = isValidLatLonPair(latLng) ? latLng : DEFAULT_CUSTOM_POI_COORDS;
  const formattedLat = formatCoordinateNumber(coords[0]);
  const formattedLon = formatCoordinateNumber(coords[1]);
  const requestedName = String((poiDetails && poiDetails.name) || "").trim();
  const safeName = escapeCypherDoubleQuoted(requestedName || "Custom Spot " + safeIndex);
  const requestedCategory = poiDetails && poiDetails.category;
  const safeCategory = POI_CATEGORIES.includes(requestedCategory) ? requestedCategory : "pin";
  return `CREATE (p:POI {id: "${poiId}", scn: "${safeMapId}", name: "${safeName}", category: "${safeCategory}", lat: ${formattedLat}, lon: ${formattedLon}}) RETURN p`;
}

/** Default reach (meters) for snapping a new POI onto the nearest road edge. */
export const DEFAULT_POI_SNAP_THRESHOLD_M = 80;

export function isCreatePoiCypher(queryText) {
  return typeof queryText === "string" && /\bCREATE\s*\([^)]*:POI\b/i.test(queryText);
}

/** The literal `id` a Create POI query assigns, or `null`. */
export function extractCreatedPoiId(queryText) {
  if (!isCreatePoiCypher(queryText)) return null;
  const idMatch = queryText.match(/:POI\b[^)]*?\bid\s*:\s*"((?:[^"\\]|\\.)*)"/i);
  return idMatch ? idMatch[1] : null;
}

/** Add `$snap_threshold_m` to a Create POI query's params unless one is already set. */
export function injectPoiSnapThreshold(params, queryText, snapThresholdMeters) {
  const mergedParams =
    params && typeof params === "object" && !Array.isArray(params) ? { ...params } : {};
  if (
    isCreatePoiCypher(queryText) &&
    mergedParams.snap_threshold_m == null &&
    Number.isFinite(snapThresholdMeters) &&
    snapThresholdMeters > 0
  ) {
    mergedParams.snap_threshold_m = snapThresholdMeters;
  }
  return mergedParams;
}

/** Status note for POIs the server could not connect within the snap threshold. */
export function describeUnsnappedPois(unsnappedPois, snapThresholdMeters) {
  if (!Array.isArray(unsnappedPois) || !unsnappedPois.length) return "";
  return unsnappedPois
    .map((poi) => {
      const name = poi.poi_name || poi.poi_id || "New POI";
      const distance =
        typeof poi.nearest_edge_m === "number"
          ? Math.round(poi.nearest_edge_m) + " m from the nearest road"
          : "not near any road";
      return (
        name +
        " is " +
        distance +
        " (snap limit " +
        Math.round(snapThresholdMeters) +
        " m) — not connected"
      );
    })
    .join(" · ");
}

export function updateCreatePoiCoordinatesInQuery(queryText, latLng) {
  if (typeof queryText !== "string" || !isValidLatLonPair(latLng)) return null;
  if (!/\bCREATE\s*\([^)]*:POI\b/i.test(queryText)) return null;
  if (!/\blat\s*:/i.test(queryText) || !/\blon\s*:/i.test(queryText)) return null;

  const formattedLat = formatCoordinateNumber(latLng[0]);
  const formattedLon = formatCoordinateNumber(latLng[1]);
  const updatedLat = queryText.replace(
    /(\blat\s*:\s*)(-?\d+(?:\.\d+)?)/i,
    `$1${formattedLat}`,
  );
  const updatedBoth = updatedLat.replace(
    /(\blon\s*:\s*)(-?\d+(?:\.\d+)?)/i,
    `$1${formattedLon}`,
  );
  return updatedBoth;
}

function pickShortestPathEndpoints(availableNodes, selectedStartId, selectedGoalId) {
  const candidateList = Array.isArray(availableNodes) ? availableNodes : [];
  const poiNodes = candidateList.filter(
    (node) => node && (node.label === "POI" || node.hidden === false) && node.name,
  );
  const preferredStart = poiNodes.find((node) => String(node.name).includes("行田公園"));
  const preferredEnd = poiNodes.find((node) => String(node.name).includes("ヨークフーズ"));
  if (preferredStart && preferredEnd && preferredStart.id !== preferredEnd.id) {
    return ["行田公園", "ヨークフーズ"];
  }

  if (selectedStartId && selectedGoalId && selectedStartId !== selectedGoalId) {
    const startMatch = poiNodes.find((node) => node.id === selectedStartId);
    const goalMatch = poiNodes.find((node) => node.id === selectedGoalId);
    if (startMatch && goalMatch) {
      return [String(startMatch.name), String(goalMatch.name)];
    }
  }

  const distinctNames = [];
  const seenNames = new Set();
  poiNodes.forEach((node) => {
    const trimmed = String(node.name || "").trim();
    if (!trimmed || seenNames.has(trimmed)) return;
    seenNames.add(trimmed);
    distinctNames.push(trimmed);
  });

  if (distinctNames.length >= 2) {
    return [distinctNames[0], distinctNames[distinctNames.length - 1]];
  }
  return ["行田公園", "ヨークフーズ"];
}

export function buildShortestPathCypher(
  mapId,
  availableNodes = [],
  selectedStartId = "",
  selectedGoalId = "",
) {
  const safeMapId = escapeCypherDoubleQuoted(mapId || "park");
  const [startName, endName] = pickShortestPathEndpoints(
    availableNodes,
    selectedStartId,
    selectedGoalId,
  );
  const safeStart = escapeCypherDoubleQuoted(startName);
  const safeEnd = escapeCypherDoubleQuoted(endName);

  return [
    `MATCH (a:POI {scn: "${safeMapId}"})-[:SNAPPED_TO]->(start),`,
    `      (b:POI {scn: "${safeMapId}"})-[:SNAPPED_TO]->(goal)`,
    `WHERE a.name CONTAINS "${safeStart}" AND b.name CONTAINS "${safeEnd}"`,
    `MATCH p = shortestPath((start)-[:PATH|PATH_TO|SNAPPED_TO|SKI_RUN|LIFT_TO|EXIT_TO*..40]-(goal))`,
    `RETURN a.name AS from_poi, b.name AS to_poi,`,
    `       [n IN nodes(p) | [n.lat, n.lon]] AS route_coords,`,
    `       reduce(m = 0.0, r IN relationships(p) | m + coalesce(r.dist_m, r.length_m, r.length_px, 0.0)) AS total_dist,`,
    `       p AS path`,
  ].join("\n");
}

function decodeMidpointPairs(rawMid) {
  if (!Array.isArray(rawMid) || rawMid.length === 0) return [];
  if (typeof rawMid[0] === "number") {
    const pairs = [];
    for (let cursor = 0; cursor + 1 < rawMid.length; cursor += 2) {
      const candidate = [rawMid[cursor], rawMid[cursor + 1]];
      if (isValidLatLonPair(candidate)) pairs.push(candidate);
    }
    return pairs;
  }
  return rawMid
    .map((item) => {
      if (isValidLatLonPair(item)) return [item[0], item[1]];
      if (item && typeof item === "object") {
        const candidate = [item.lat, item.lon];
        if (isValidLatLonPair(candidate)) return candidate;
      }
      return null;
    })
    .filter(Boolean);
}

function appendUniqueCoord(coords, pair) {
  if (!isValidLatLonPair(pair)) return;
  const previous = coords[coords.length - 1];
  if (
    !previous ||
    Math.abs(previous[0] - pair[0]) > 1e-7 ||
    Math.abs(previous[1] - pair[1]) > 1e-7
  ) {
    coords.push([pair[0], pair[1]]);
  }
}

function orientMidpoints(midPairs, prevNode, nextNode, rel) {
  if (!midPairs.length) return [];
  if (
    rel &&
    rel.start_node != null &&
    rel.end_node != null &&
    prevNode &&
    nextNode &&
    prevNode.id != null &&
    nextNode.id != null
  ) {
    if (rel.start_node === nextNode.id && rel.end_node === prevNode.id) {
      return midPairs.slice().reverse();
    }
    return midPairs;
  }
  const prevProps = prevNode && (prevNode.properties || prevNode);
  const nextProps = nextNode && (nextNode.properties || nextNode);
  if (
    prevProps &&
    nextProps &&
    typeof prevProps.lat === "number" &&
    typeof nextProps.lat === "number"
  ) {
    const firstMid = midPairs[0];
    const lastMid = midPairs[midPairs.length - 1];
    const forwardCost =
      Math.hypot(firstMid[0] - prevProps.lat, firstMid[1] - prevProps.lon) +
      Math.hypot(lastMid[0] - nextProps.lat, lastMid[1] - nextProps.lon);
    const reverseCost =
      Math.hypot(lastMid[0] - prevProps.lat, lastMid[1] - prevProps.lon) +
      Math.hypot(firstMid[0] - nextProps.lat, firstMid[1] - nextProps.lon);
    if (reverseCost < forwardCost) {
      return midPairs.slice().reverse();
    }
  }
  return midPairs;
}

function extractCoordinatesFromPathArray(pathArray) {
  if (!Array.isArray(pathArray) || pathArray.length < 2) return null;
  const hasPathNodes = pathArray.some(
    (entry) =>
      entry &&
      typeof entry === "object" &&
      (entry.kind === "node" || entry.kind === "relationship"),
  );
  if (!hasPathNodes) return null;

  const coords = [];
  let startLabel = null;
  let endLabel = null;

  for (let cursor = 0; cursor < pathArray.length; cursor += 1) {
    const item = pathArray[cursor];
    if (!item || typeof item !== "object") continue;

    if (item.kind === "node") {
      const props = item.properties || {};
      if (isValidLatLonPair([props.lat, props.lon])) {
        appendUniqueCoord(coords, [props.lat, props.lon]);
        const nodeLabel = props.name || props.id || null;
        if (!startLabel && nodeLabel) startLabel = String(nodeLabel);
        if (nodeLabel) endLabel = String(nodeLabel);
      }
    } else if (item.kind === "relationship") {
      const midPairs = decodeMidpointPairs(item.properties && item.properties.mid);
      if (midPairs.length) {
        const prevNode = cursor > 0 ? pathArray[cursor - 1] : null;
        const nextNode = cursor + 1 < pathArray.length ? pathArray[cursor + 1] : null;
        const oriented = orientMidpoints(midPairs, prevNode, nextNode, item);
        oriented.forEach((pair) => appendUniqueCoord(coords, pair));
      }
    }
  }

  return coords.length >= 2 ? { coordinates: coords, startLabel, endLabel } : null;
}

function extractCoordinatesFromPathObject(pathObject) {
  if (!pathObject || typeof pathObject !== "object" || !Array.isArray(pathObject.nodes)) {
    return null;
  }
  const nodes = pathObject.nodes;
  const relationships = Array.isArray(pathObject.relationships) ? pathObject.relationships : [];
  if (nodes.length < 2) return null;

  const coords = [];
  let startLabel = null;
  let endLabel = null;

  for (let nodeIndex = 0; nodeIndex < nodes.length; nodeIndex += 1) {
    const node = nodes[nodeIndex];
    const props = (node && node.properties) || node || {};
    if (isValidLatLonPair([props.lat, props.lon])) {
      appendUniqueCoord(coords, [props.lat, props.lon]);
      const nodeLabel = props.name || props.id || null;
      if (!startLabel && nodeLabel) startLabel = String(nodeLabel);
      if (nodeLabel) endLabel = String(nodeLabel);
    }
    if (nodeIndex < relationships.length) {
      const rel = relationships[nodeIndex];
      const relProps = (rel && rel.properties) || rel || {};
      const midPairs = decodeMidpointPairs(relProps.mid);
      if (midPairs.length) {
        const oriented = orientMidpoints(midPairs, node, nodes[nodeIndex + 1], rel);
        oriented.forEach((pair) => appendUniqueCoord(coords, pair));
      }
    }
  }

  return coords.length >= 2 ? { coordinates: coords, startLabel, endLabel } : null;
}

function extractCoordinatesFromCoordList(candidate) {
  if (!Array.isArray(candidate) || candidate.length < 2) return null;
  const coords = [];
  for (const item of candidate) {
    if (!isValidLatLonPair(item)) return null;
    appendUniqueCoord(coords, item);
  }
  return coords.length >= 2 ? coords : null;
}

export function extractCypherRouteFromResult(resultJson) {
  if (!resultJson || typeof resultJson !== "object") return null;
  const columns = Array.isArray(resultJson.columns) ? resultJson.columns : [];
  const rows = Array.isArray(resultJson.rows) ? resultJson.rows : [];
  if (!rows.length) return null;

  for (const rawRow of rows) {
    const rowMap = {};
    if (Array.isArray(rawRow)) {
      rawRow.forEach((cell, colIndex) => {
        const key = columns[colIndex] || `col_${colIndex}`;
        rowMap[key] = cell;
      });
    } else if (rawRow && typeof rawRow === "object") {
      Object.assign(rowMap, rawRow);
    } else {
      continue;
    }

    let pathExpansion = null;
    let routeCoordsList = null;

    if (rowMap.route_coords !== undefined) {
      routeCoordsList = extractCoordinatesFromCoordList(rowMap.route_coords);
    }

    for (const value of Object.values(rowMap)) {
      if (!pathExpansion) {
        if (Array.isArray(value)) {
          pathExpansion = extractCoordinatesFromPathArray(value);
        } else if (value && typeof value === "object") {
          pathExpansion = extractCoordinatesFromPathObject(value);
        }
      }
      if (!routeCoordsList && Array.isArray(value)) {
        routeCoordsList = extractCoordinatesFromCoordList(value);
      }
    }

    const chosenCoords =
      pathExpansion &&
      (!routeCoordsList || pathExpansion.coordinates.length >= routeCoordsList.length)
        ? pathExpansion.coordinates
        : routeCoordsList;

    if (!chosenCoords || chosenCoords.length < 2) continue;

    const totalDist =
      typeof rowMap.total_dist === "number" && Number.isFinite(rowMap.total_dist)
        ? rowMap.total_dist
        : typeof rowMap.total_m === "number" && Number.isFinite(rowMap.total_m)
          ? rowMap.total_m
          : typeof rowMap.distance_m === "number" && Number.isFinite(rowMap.distance_m)
            ? rowMap.distance_m
            : null;
    const startLabel =
      rowMap.from_poi ||
      rowMap.start_poi ||
      (pathExpansion && pathExpansion.startLabel) ||
      "Start (A)";
    const endLabel =
      rowMap.to_poi ||
      rowMap.end_poi ||
      rowMap.target ||
      (pathExpansion && pathExpansion.endLabel) ||
      "Goal (B)";

    return {
      coordinates: chosenCoords,
      startLabel: String(startLabel),
      endLabel: String(endLabel),
      totalDist,
      originSnap: extractOriginSnap(resultJson.stateless_gps_snap),
    };
  }

  return null;
}

function finiteNumberOrNull(value) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

/**
 * Normalize the server's origin snap info (`stateless_gps_snap` from `route_from_gps`,
 * or `origin_snap` from `/api/route`) into `{ userLatLng, snapLatLng, snapDistM, nearestRoadM }`.
 */
export function extractOriginSnap(rawSnap) {
  if (!rawSnap || typeof rawSnap !== "object") return null;
  const userLat = finiteNumberOrNull(rawSnap.user_lat);
  const userLon = finiteNumberOrNull(rawSnap.user_lon);
  const snapLat = finiteNumberOrNull(rawSnap.snap_lat);
  const snapLon = finiteNumberOrNull(rawSnap.snap_lon);
  if (userLat === null || userLon === null || snapLat === null || snapLon === null) {
    return null;
  }
  return {
    userLatLng: [userLat, userLon],
    snapLatLng: [snapLat, snapLon],
    snapDistM: finiteNumberOrNull(rawSnap.snap_dist_m),
    nearestRoadM: finiteNumberOrNull(rawSnap.nearest_road_m),
  };
}

/**
 * Normalize `/api/route`'s `destination_snap` (a route to a dropped pin, `to_lat`/`to_lon`) into
 * `{ destinationLatLng, snapLatLng, snapDistM, nearestRoadM }`, the shape `routeStandaloneToPoint`
 * returns; null without a found exit point.
 */
export function extractDestinationSnap(rawSnap) {
  if (!rawSnap || typeof rawSnap !== "object") return null;
  const destinationLat = finiteNumberOrNull(rawSnap.dest_lat);
  const destinationLon = finiteNumberOrNull(rawSnap.dest_lon);
  const snapLat = finiteNumberOrNull(rawSnap.snap_lat);
  const snapLon = finiteNumberOrNull(rawSnap.snap_lon);
  if (destinationLat === null || destinationLon === null || snapLat === null || snapLon === null) {
    return null;
  }
  return {
    destinationLatLng: [destinationLat, destinationLon],
    snapLatLng: [snapLat, snapLon],
    snapDistM: finiteNumberOrNull(rawSnap.snap_dist_m),
    nearestRoadM: finiteNumberOrNull(rawSnap.nearest_road_m),
  };
}

/**
 * Whether a rendered route starts at the user's own position (GPS → POI), in which case
 * the green user dot is the origin and no separate "A" marker is drawn.
 */
export function isRouteFromUserPosition(routeInfo) {
  return Boolean(routeInfo && routeInfo.originSnap);
}

/**
 * Re-anchor the off-network connector so it starts exactly at `userPosition`
 * (the green dot) and still ends at the road entry point.
 */
export function anchorConnectorToUserPosition(connector, userPosition) {
  if (!Array.isArray(connector) || connector.length < 2) return connector;
  if (!isValidLatLonPair(userPosition)) return connector;
  return [[userPosition[0], userPosition[1]], ...connector.slice(1)];
}

/** Extra off-road distance beyond which the nearest road is reported as not connected. */
const DISCONNECTED_ROAD_SLACK_METERS = 25;

function formatMeters(meters) {
  return meters >= 1000 ? (meters / 1000).toFixed(1) + " km" : Math.round(meters) + " m";
}

/**
 * Short status note explaining how the user's position joins the route network. `networkWord`
 * names what is joined (`road` for backend maps, `path` for standalone walkway graphs).
 */
export function describeOriginSnap(originSnap, destinationLabel, networkWord = "road") {
  if (!originSnap || originSnap.snapDistM === null) return "";
  const snapDistM = originSnap.snapDistM;
  const nearestRoadM = originSnap.nearestRoadM;
  if (
    nearestRoadM !== null &&
    snapDistM - nearestRoadM > DISCONNECTED_ROAD_SLACK_METERS
  ) {
    return (
      "nearest " +
      networkWord +
      " (" +
      formatMeters(nearestRoadM) +
      ") isn't connected to " +
      (destinationLabel || "the destination") +
      " — joining " +
      formatMeters(snapDistM) +
      " away"
    );
  }
  return snapDistM < 1 ? "on " + networkWord : formatMeters(snapDistM) + " to " + networkWord;
}

/** One-line result of `POST /api/maps/{id}/reextract` (Refresh paths) for the toast and the status line. */
export function describePathRefresh(result) {
  const pathCount = Number(result && result.edge_count) || 0;
  const junctionCount = Number(result && result.junction_count) || 0;
  const restoredCount = Number(result && result.pois_restored) || 0;
  const snappedCount = Number(result && result.pois_snapped) || 0;
  const seconds = Number(result && result.elapsed_ms) / 1000;
  const parts = [
    "Paths rebuilt: " + pathCount + " path" + (pathCount === 1 ? "" : "s") + ", " + junctionCount + " junction" + (junctionCount === 1 ? "" : "s"),
  ];
  if (restoredCount) parts.push(snappedCount + " of " + restoredCount + " POI" + (restoredCount === 1 ? "" : "s") + " snapped");
  if (Number.isFinite(seconds) && seconds > 0) parts.push(seconds.toFixed(1) + " s");
  return parts.join(" · ");
}
