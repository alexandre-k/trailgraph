import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { describePathRefresh } from "../cypher-helpers.js";

describe("Refresh paths result line", () => {
  it("names paths, junctions, snapped POIs and the time", () => {
    assert.equal(
      describePathRefresh({ edge_count: 97, junction_count: 86, pois_restored: 24, pois_snapped: 23, elapsed_ms: 25218.08 }),
      "Paths rebuilt: 97 paths, 86 junctions · 23 of 24 POIs snapped · 25.2 s",
    );
  });

  it("leaves out POIs when the map has none, and copes with a sparse reply", () => {
    assert.equal(describePathRefresh({ edge_count: 1, junction_count: 2, pois_restored: 0, elapsed_ms: 900 }), "Paths rebuilt: 1 path, 2 junctions · 0.9 s");
    assert.equal(describePathRefresh({}), "Paths rebuilt: 0 paths, 0 junctions");
  });
});
