/**
 * What a row of the RelateDB Cypher results is about on the map (pure), so that touching the row
 * highlights that object: a drawn path, a POI, a junction, a bare point or a line.
 *
 * A row is a record keyed by column name. Its cells may be scalars (`r.id AS edge_id`,
 * `p.name AS poi`, `p.lat AS lat`), whole graph values as the server returns them
 * (`{ kind: "node", properties: { id, lat, lon, … } }`, `{ kind: "relationship", properties: { id } }`,
 * `{ kind: "path", nodes: [...] }`) or coordinate lists (`[[lat, lon], …]`).
 *
 * The first rule that matches wins, most specific object first:
 * 1. a path: a cell holding the id of a drawn edge (its RelateDB `r.id`, the edge's key), or
 *    explicit end-node columns (`from_id` / `to_id`, `source` / `target`, …) of a drawn edge;
 * 2. a POI: a cell holding a POI id, else the row's point or name on a POI (`findPoiNodeForPoint`);
 * 3. a node of the map (junction, waypoint): a cell holding its id, or a node value with lat / lon;
 * 4. a point: the row's `lat` / `lon` (or `latitude` / `longitude`);
 * 5. a line: a path value or coordinate list with at least two points.
 */

import { findPoiNodeForPoint, routablePoiNodes } from "./cypher-helpers.js";

export const CYPHER_ROW_TARGET_KINDS = Object.freeze({
  EDGE: "edge",
  POI: "poi",
  NODE: "node",
  POINT: "point",
  LINE: "line",
});

const FROM_COLUMNS = ["from_id", "from", "source", "source_id", "start_id", "a_id"];
const TO_COLUMNS = ["to_id", "to", "target", "target_id", "end_id", "b_id"];
const NAME_COLUMNS = ["poi", "poi_name", "name", "target_poi", "label"];
const LATITUDE_COLUMNS = ["lat", "latitude"];
const LONGITUDE_COLUMNS = ["lon", "lng", "longitude"];
/** Suffix of the reverse twin the route reply draws for a two-way edge. */
const REVERSE_EDGE_SUFFIX = "-rev";

function isGraphValue(value, kind) {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value) && value.kind === kind;
}

function propertiesOf(value) {
  return value && typeof value.properties === "object" && value.properties ? value.properties : {};
}

function firstColumnValue(record, columnNames) {
  for (const columnName of columnNames) {
    const value = record[columnName];
    if (value !== undefined && value !== null && value !== "") return value;
  }
  return null;
}

/** Every id the row mentions: string cells and the `properties.id` of node / relationship values. */
function idsMentioned(record) {
  const ids = [];
  for (const value of Object.values(record)) {
    if (typeof value === "string" && value) ids.push(value);
    else if (isGraphValue(value, "node") || isGraphValue(value, "relationship")) {
      const id = propertiesOf(value).id;
      if (typeof id === "string" && id) ids.push(id);
    }
  }
  return ids;
}

function finiteLatLng(latitude, longitude) {
  return Number.isFinite(latitude) && Number.isFinite(longitude) ? [latitude, longitude] : null;
}

function rowPoint(record) {
  const latitude = firstColumnValue(record, LATITUDE_COLUMNS);
  const longitude = firstColumnValue(record, LONGITUDE_COLUMNS);
  return finiteLatLng(latitude, longitude);
}

function nodeValueLatLng(value) {
  const properties = propertiesOf(value);
  return finiteLatLng(properties.lat, properties.lon);
}

function lineOf(value) {
  if (isGraphValue(value, "path") && Array.isArray(value.nodes)) {
    const latLngs = value.nodes.map(nodeValueLatLng).filter(Boolean);
    return latLngs.length >= 2 ? latLngs : null;
  }
  if (Array.isArray(value) && value.length >= 2 && value.every((pair) => Array.isArray(pair) && finiteLatLng(pair[0], pair[1]))) {
    return value.map((pair) => [pair[0], pair[1]]);
  }
  return null;
}

function findEdgeTarget(record, edgeTargets) {
  if (!edgeTargets.length) return null;
  const targetByKey = new Map(edgeTargets.map((target) => [target.edgeKey, target]));
  for (const id of idsMentioned(record)) {
    const target = targetByKey.get(id) || targetByKey.get(id + REVERSE_EDGE_SUFFIX);
    if (target) return target;
  }
  const fromId = firstColumnValue(record, FROM_COLUMNS);
  const toId = firstColumnValue(record, TO_COLUMNS);
  if (typeof fromId !== "string" || typeof toId !== "string") return null;
  return (
    edgeTargets.find((target) => target.edge && target.edge.from === fromId && target.edge.to === toId) ||
    edgeTargets.find((target) => target.edge && target.edge.from === toId && target.edge.to === fromId) ||
    null
  );
}

/**
 * The map object a Cypher result row stands for, or null. `context` is
 * `{ nodes: appState.activeMapNodes, edgeTargets: appState.edgeTapTargets }`.
 *
 * Returns `{ kind: "edge", edgeKey, latLngs }`, `{ kind: "poi", nodeId, latLng, label }`,
 * `{ kind: "node", nodeId, latLng, label }`, `{ kind: "point", latLng, label }` or
 * `{ kind: "line", latLngs, label }`.
 */
export function resolveCypherRowTarget(record, context = {}) {
  if (!record || typeof record !== "object") return null;
  const nodes = Array.isArray(context.nodes) ? context.nodes : [];
  const edgeTargets = Array.isArray(context.edgeTargets) ? context.edgeTargets : [];
  const nameValue = firstColumnValue(record, NAME_COLUMNS);
  const rowLabel = typeof nameValue === "string" ? nameValue : null;

  const edgeTarget = findEdgeTarget(record, edgeTargets);
  if (edgeTarget) return { kind: CYPHER_ROW_TARGET_KINDS.EDGE, edgeKey: edgeTarget.edgeKey, latLngs: edgeTarget.latLngs };

  const mentionedIds = idsMentioned(record);
  const poiNodes = routablePoiNodes(nodes);
  const point = rowPoint(record);
  const poiNode =
    poiNodes.find((node) => mentionedIds.includes(node.id)) ||
    (point || rowLabel
      ? findPoiNodeForPoint(nodes, { lat: point ? point[0] : Number.NaN, lon: point ? point[1] : Number.NaN, label: rowLabel || "" })
      : null);
  if (poiNode && finiteLatLng(poiNode.lat, poiNode.lon)) {
    return { kind: CYPHER_ROW_TARGET_KINDS.POI, nodeId: poiNode.id, latLng: [poiNode.lat, poiNode.lon], label: poiNode.name || poiNode.id };
  }

  const mapNode = nodes.find((node) => node && mentionedIds.includes(node.id) && finiteLatLng(node.lat, node.lon));
  if (mapNode) {
    return { kind: CYPHER_ROW_TARGET_KINDS.NODE, nodeId: mapNode.id, latLng: [mapNode.lat, mapNode.lon], label: mapNode.name || mapNode.id };
  }
  for (const value of Object.values(record)) {
    if (!isGraphValue(value, "node")) continue;
    const latLng = nodeValueLatLng(value);
    if (latLng) {
      const properties = propertiesOf(value);
      return { kind: CYPHER_ROW_TARGET_KINDS.NODE, nodeId: properties.id || null, latLng, label: properties.name || properties.id || "Node" };
    }
  }

  if (point) return { kind: CYPHER_ROW_TARGET_KINDS.POINT, latLng: point, label: rowLabel || "Cypher result" };

  for (const value of Object.values(record)) {
    const latLngs = lineOf(value);
    if (latLngs) return { kind: CYPHER_ROW_TARGET_KINDS.LINE, latLngs, label: rowLabel || "Cypher result" };
  }
  return null;
}
