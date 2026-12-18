import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { APP_TABS, tabFromHash } from "../app-tabs.js";

describe("tabFromHash", () => {
  it("opens Edge Mapper only for its own hash", () => {
    assert.equal(tabFromHash("#edge-mapper"), APP_TABS.EDGE_MAPPER);
    assert.equal(tabFromHash("edge-mapper"), APP_TABS.EDGE_MAPPER);
  });
  it("opens TrailGraph, the first tab, for anything else", () => {
    assert.equal(tabFromHash(""), APP_TABS.TRAILGRAPH);
    assert.equal(tabFromHash("#trailgraph"), APP_TABS.TRAILGRAPH);
    assert.equal(tabFromHash("#something"), APP_TABS.TRAILGRAPH);
    assert.equal(tabFromHash(undefined), APP_TABS.TRAILGRAPH);
  });
});
