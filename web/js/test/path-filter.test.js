import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildPathFilterCypher,
  collectRecurringKeywords,
  describePathFilter,
  edgeMatchesPathFilter,
  parsePathFilterQuery,
  restrictFilterToMapKeywords,
  pathFilterToWire,
} from "../path-filter.js";
import { isEdgeAllowed } from "../standalone-graph.js";

const SKI_EDGES = [
  { type: "SKI_RUN", kind: "ski_run", path_type: "ski_run", difficulty: "beginner", step_free: false },
  { type: "SKI_RUN", kind: "ski_run", path_type: "ski_run", difficulty: "beginner", step_free: false },
  { type: "SKI_RUN", kind: "ski_run", path_type: "ski_run", difficulty: "intermediate", step_free: false },
  { type: "SKI_RUN", kind: "ski_run", path_type: "ski_run", difficulty: "expert", step_free: false },
  { type: "LIFT_TO", kind: "lift", difficulty: "easy", step_free: false },
  { type: "SNAPPED_TO", kind: "poi_snap", difficulty: "easy" },
];

describe("Smart Search path filter", () => {
  it("parses typed queries into grades, path types and step-free", () => {
    assert.deepEqual(parsePathFilterQuery("beginner ski paths").filter, {
      difficulties: ["beginner"],
      pathTypes: ["ski_run"],
      stepFreeOnly: false,
    });
    assert.deepEqual(parsePathFilterQuery("Beginner").filter.difficulties, ["beginner"]);
    assert.deepEqual(parsePathFilterQuery("green runs and lifts").filter, {
      difficulties: ["beginner"],
      pathTypes: ["ski_run", "lift"],
      stepFreeOnly: false,
    });
    assert.equal(parsePathFilterQuery("step free walkways").filter.stepFreeOnly, true);
    assert.deepEqual(parsePathFilterQuery("advanced trail").filter.difficulties, ["expert"]);
    const unknown = parsePathFilterQuery("toboggan");
    assert.equal(unknown.filter, null);
    assert.deepEqual(unknown.unknownWords, ["toboggan"]);
  });

  it("keeps only beginner runs on a ski map, connectors always", () => {
    const { filter } = parsePathFilterQuery("beginner");
    const kept = SKI_EDGES.filter((edge) => edgeMatchesPathFilter(edge, filter));
    assert.equal(kept.length, 3);
    assert.ok(kept.every((edge) => edge.difficulty === "beginner" || edge.type === "SNAPPED_TO"));
    // Lifts are kept only when asked for.
    const withLifts = parsePathFilterQuery("beginner lift").filter;
    assert.ok(edgeMatchesPathFilter(SKI_EDGES[4], withLifts));
    assert.ok(!edgeMatchesPathFilter(SKI_EDGES[2], withLifts));
    // Walkway grade `easy` is beginner; a missing path type comes from type / kind.
    assert.ok(edgeMatchesPathFilter({ type: "PATH_TO", kind: "road", difficulty: "easy" }, filter));
    assert.ok(edgeMatchesPathFilter({ type: "PATH_TO", kind: "road", difficulty: "easy" }, parsePathFilterQuery("roads").filter));
  });

  it("filters the standalone router like the backend", () => {
    const filter = parsePathFilterQuery("expert").filter;
    assert.ok(!isEdgeAllowed({ type: "PATH", kind: "ski_run", pathType: "ski_run", grade: "beginner", stepFree: false }, { pathFilter: filter }));
    assert.ok(isEdgeAllowed({ type: "PATH", kind: "ski_run", pathType: "ski_run", grade: "expert", stepFree: false }, { pathFilter: filter }));
    assert.ok(isEdgeAllowed({ type: "SNAPPED_TO", kind: "poi_snap" }, { pathFilter: filter }));
  });

  it("builds the wire object, label and Cypher", () => {
    const { filter } = parsePathFilterQuery("beginner ski runs");
    assert.deepEqual(pathFilterToWire(filter), { difficulty: ["beginner"], path_type: ["ski_run"] });
    assert.equal(pathFilterToWire(null), null);
    assert.equal(describePathFilter(filter), "Beginner · Ski runs");
    const cypher = buildPathFilterCypher(filter);
    assert.match(cypher, /^MATCH \(a:Junction \{map_id: \$map_id\}\)-\[r\]->\(b:Junction \{map_id: \$map_id\}\) WHERE /);
    assert.match(cypher, /r\.path_type IN \['ski_run'\]/);
    assert.match(cypher, /r\.difficulty IN \['beginner', 'easy'\] AND r\.path_type <> 'lift'/);
    assert.match(buildPathFilterCypher(parsePathFilterQuery("beginner lifts").filter), /OR r\.path_type = 'lift'/);
  });

  it("collects Recurring Keywords by frequency from RelateDB rows or drawn edges", () => {
    const fromRows = collectRecurringKeywords([
      { edge_type: "SKI_RUN", path_type: "ski_run", difficulty: "beginner", step_free: false, total: 12 },
      { edge_type: "SKI_RUN", path_type: "ski_run", difficulty: "expert", step_free: false, total: 5 },
      { edge_type: "LIFT_TO", kind: "lift", difficulty: "easy", step_free: false, total: 7 },
      { edge_type: "SNAPPED_TO", kind: "poi_snap", total: 40 },
      { edge_type: "NEAR", kind: null, path_type: null, difficulty: null, step_free: null, total: 35 },
    ]);
    assert.deepEqual(fromRows.map((entry) => entry.keyword), ["ski run", "beginner", "lift", "expert"]);
    assert.equal(fromRows[0].count, 17);
    const local = collectRecurringKeywords(SKI_EDGES);
    assert.equal(local.find((entry) => entry.keyword === "beginner").count, 2);
    // Step-free shows up only when some paths are not step-free.
    const park = collectRecurringKeywords([
      { type: "PATH_TO", kind: "road", difficulty: "easy", step_free: true },
      { type: "PATH_TO", kind: "trail", difficulty: "moderate", step_free: false },
    ]);
    assert.ok(park.some((entry) => entry.keyword === "step-free"));
    assert.ok(park.some((entry) => entry.keyword === "trail"));
  });
});

describe("Smart Search keywords belong to the map on screen", () => {
  const parkKeywords = [{ keyword: "walkway", count: 120 }, { keyword: "beginner", count: 120 }, { keyword: "step-free", count: 80 }];

  it("keeps the terms this map has and reports the others", () => {
    const { filter } = parsePathFilterQuery("beginner lifts");
    const restricted = restrictFilterToMapKeywords(filter, parkKeywords);
    assert.deepEqual(restricted.filter, { difficulties: ["beginner"], pathTypes: [], stepFreeOnly: false });
    assert.deepEqual(restricted.absentKeywords, ["lift"]);
  });

  it("refuses a search made only of another map's attributes", () => {
    const { filter } = parsePathFilterQuery("expert ski runs");
    const restricted = restrictFilterToMapKeywords(filter, parkKeywords);
    assert.equal(restricted.filter, null);
    assert.deepEqual(restricted.absentKeywords, ["expert", "ski run"]);
  });

  it("allows step-free only where some paths are not step-free", () => {
    const { filter } = parsePathFilterQuery("step-free walkways");
    assert.deepEqual(restrictFilterToMapKeywords(filter, parkKeywords).filter, { difficulties: [], pathTypes: ["walkway"], stepFreeOnly: true });
    const allStepFree = restrictFilterToMapKeywords(filter, ["walkway"]);
    assert.deepEqual(allStepFree.absentKeywords, ["step-free"]);
  });
});
