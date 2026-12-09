import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { CYPHER_ROW_TARGET_KINDS, resolveCypherRowTarget } from "../cypher-row-targets.js";

// Shapes as on the scratch park map: network edges keyed by their RelateDB r.id (two-way edges
// also drawn as an `-rev` twin), junctions hidden, POIs visible.
const NODES = [
  { id: "m-j_0", label: "Junction", hidden: true, name: "m-j_0", lat: 36.1438, lon: 139.4593 },
  { id: "m-j_70", label: "Junction", hidden: true, name: "m-j_70", lat: 36.1441, lon: 139.4601 },
  { id: "m-poi_3", label: "POI", name: "North Gate", lat: 36.145, lon: 139.4612 },
];
const EDGE_TARGETS = [
  { edgeKey: "m-e_78", edge: { id: "m-e_78", from: "m-j_0", to: "m-j_70" }, latLngs: [[36.1438, 139.4593], [36.1441, 139.4601]] },
  { edgeKey: "m-e_33-rev", edge: { id: "m-e_33-rev", from: "m-j_1", to: "m-j_70" }, latLngs: [[36.144, 139.459], [36.1441, 139.4601]] },
];
const CONTEXT = { nodes: NODES, edgeTargets: EDGE_TARGETS };

describe("Cypher result rows → map objects", () => {
  it("a path row (Smart Search / Trail Edges) selects the drawn path by its r.id", () => {
    const target = resolveCypherRowTarget({ edge_id: "m-e_78", edge_type: "PATH_TO", path_type: "road", difficulty: "easy" }, CONTEXT);
    assert.equal(target.kind, CYPHER_ROW_TARGET_KINDS.EDGE);
    assert.equal(target.edgeKey, "m-e_78");
    assert.equal(target.latLngs.length, 2);
  });

  it("finds the drawn reverse twin of a two-way edge", () => {
    assert.equal(resolveCypherRowTarget({ edge_id: "m-e_33" }, CONTEXT).edgeKey, "m-e_33-rev");
  });

  it("a whole relationship value (RETURN a, r) selects its path", () => {
    const row = {
      a: { kind: "node", id: 144, labels: ["Junction"], properties: { id: "m-j_0", lat: 36.1438, lon: 139.4593 } },
      r: { kind: "relationship", id: 655, type: "PATH_TO", properties: { id: "m-e_78" } },
    };
    assert.equal(resolveCypherRowTarget(row, CONTEXT).edgeKey, "m-e_78");
  });

  it("explicit end-node columns select the path between them, in either direction", () => {
    assert.equal(resolveCypherRowTarget({ from_id: "m-j_70", to_id: "m-j_0" }, CONTEXT).edgeKey, "m-e_78");
  });

  it("a POI row (Snapped POIs) highlights the POI, not its junction", () => {
    const row = { poi: "North Gate", category: "gate", lat: 36.145, lon: 139.4612, junction: "m-j_70" };
    const target = resolveCypherRowTarget(row, CONTEXT);
    assert.equal(target.kind, CYPHER_ROW_TARGET_KINDS.POI);
    assert.equal(target.nodeId, "m-poi_3");
    assert.deepEqual(target.latLng, [36.145, 139.4612]);
    assert.equal(resolveCypherRowTarget({ poi_id: "m-poi_3" }, CONTEXT).nodeId, "m-poi_3");
  });

  it("a junction row highlights the junction", () => {
    const target = resolveCypherRowTarget({ id: "m-j_0", kind: "junction" }, CONTEXT);
    assert.equal(target.kind, CYPHER_ROW_TARGET_KINDS.NODE);
    assert.deepEqual(target.latLng, [36.1438, 139.4593]);
    const fromValue = resolveCypherRowTarget({ n: { kind: "node", properties: { id: "other", lat: 1, lon: 2, name: "Hut" } } }, CONTEXT);
    assert.deepEqual([fromValue.kind, fromValue.latLng, fromValue.label], [CYPHER_ROW_TARGET_KINDS.NODE, [1, 2], "Hut"]);
  });

  it("a bare point or a line is highlighted as such", () => {
    assert.deepEqual(resolveCypherRowTarget({ lat: 35.1, lon: 139.2 }, CONTEXT).latLng, [35.1, 139.2]);
    const line = resolveCypherRowTarget({ route_coords: [[35.1, 139.2], [35.2, 139.3]] }, CONTEXT);
    assert.equal(line.kind, CYPHER_ROW_TARGET_KINDS.LINE);
    const path = resolveCypherRowTarget({ p: { kind: "path", nodes: [{ properties: { lat: 1, lon: 2 } }, { properties: { lat: 3, lon: 4 } }] } }, CONTEXT);
    assert.deepEqual(path.latLngs, [[1, 2], [3, 4]]);
  });

  it("a row about nothing on the map is not selectable", () => {
    assert.equal(resolveCypherRowTarget({ label: "Junction", total: 86 }, CONTEXT), null);
    assert.equal(resolveCypherRowTarget({ edge_id: "hidden-by-filter" }, CONTEXT), null);
    assert.equal(resolveCypherRowTarget(null, CONTEXT), null);
  });
});
