import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  isRefreshPoisCypher,
  isRouteFromGpsCypher,
  injectUserGpsParams,
  buildCreatePoiCypher,
  updateCreatePoiCoordinatesInQuery,
  buildRouteFromGpsCypher,
  buildShortestPathCypher,
  extractCypherRouteFromResult,
} from "../cypher-helpers.js";

describe("isRefreshPoisCypher", () => {
  it("matches CALL trailgraph.refresh_pois() case-insensitively", () => {
    assert.equal(isRefreshPoisCypher("CALL trailgraph.refresh_pois()"), true);
    assert.equal(isRefreshPoisCypher("  call  trailgraph.refresh_pois ( ) ; "), true);
    assert.equal(isRefreshPoisCypher("MATCH (n) RETURN n"), false);
  });
});

describe("isRouteFromGpsCypher & injectUserGpsParams & buildRouteFromGpsCypher", () => {
  it("matches CALL trailgraph.route_from_gps(...) case-insensitively", () => {
    assert.equal(
      isRouteFromGpsCypher('CALL trailgraph.route_from_gps($user_lat, $user_lon, "イオンモール船橋")'),
      true,
    );
    assert.equal(
      isRouteFromGpsCypher("  call trailgraph.route_from_gps ($user_lat, $user_lon, $target_poi_name) ; "),
      true,
    );
    assert.equal(isRouteFromGpsCypher("MATCH (n) RETURN n"), false);
  });

  it("auto-injects user_lat and user_lon without overwriting explicit values", () => {
    const injected = injectUserGpsParams({ target_poi_name: "行田公園" }, [35.7175, 139.976]);
    assert.deepEqual(injected, {
      target_poi_name: "行田公園",
      user_lat: 35.7175,
      user_lon: 139.976,
    });

    const preserved = injectUserGpsParams(
      { user_lat: 35.7, user_lon: 139.95, target_poi_name: "行田公園" },
      [35.7175, 139.976],
    );
    assert.deepEqual(preserved, {
      user_lat: 35.7,
      user_lon: 139.95,
      target_poi_name: "行田公園",
    });

    const invalidPos = injectUserGpsParams(null, [Number.NaN, 139.9]);
    assert.deepEqual(invalidPos, {});
  });

  it("builds a stateless CALL trailgraph.route_from_gps query targeting selected or preferred POI", () => {
    const nodes = [
      { id: "p1", label: "POI", name: "行田公園" },
      { id: "p2", label: "POI", name: "イオンモール船橋" },
    ];
    assert.equal(
      buildRouteFromGpsCypher(nodes, "p1"),
      'CALL trailgraph.route_from_gps($user_lat, $user_lon, "行田公園")',
    );
    assert.equal(
      buildRouteFromGpsCypher(nodes, ""),
      'CALL trailgraph.route_from_gps($user_lat, $user_lon, "イオンモール船橋")',
    );
  });
});

describe("buildCreatePoiCypher & updateCreatePoiCoordinatesInQuery", () => {
  it("builds a Create POI template with clicked coordinates", () => {
    const query = buildCreatePoiCypher("map-1", [35.7212345, 139.9834567], 2);
    assert.match(query, /id:\s*"poi-custom-2"/);
    assert.match(query, /scn:\s*"map-1"/);
    assert.match(query, /lat:\s*35\.721235/);
    assert.match(query, /lon:\s*139\.983457/);
  });

  it("falls back to default coordinates when latLng is missing", () => {
    const query = buildCreatePoiCypher("map-2", null, 1);
    assert.match(query, /lat:\s*35\.721900/);
    assert.match(query, /lon:\s*139\.983200/);
  });

  it("updates lat/lon in an existing CREATE (:POI) template", () => {
    const template = buildCreatePoiCypher("map-3", [35.72, 139.98], 1);
    const updated = updateCreatePoiCoordinatesInQuery(template, [35.715555, 139.991111]);
    assert.ok(updated);
    assert.match(updated, /lat:\s*35\.715555/);
    assert.match(updated, /lon:\s*139\.991111/);
    assert.equal(updateCreatePoiCoordinatesInQuery("MATCH (n) RETURN n", [35.7, 139.9]), null);
  });
});

describe("buildShortestPathCypher", () => {
  it("prefers 行田公園 and ヨークフーズ when present in available nodes", () => {
    const nodes = [
      { id: "p1", label: "POI", name: "行田公園 (Gyoda Park)" },
      { id: "p2", label: "POI", name: "塚田駅" },
      { id: "p3", label: "POI", name: "ヨークフーズ船橋店" },
    ];
    const query = buildShortestPathCypher("map-gyoda", nodes);
    assert.match(query, /scn:\s*"map-gyoda"/);
    assert.match(query, /行田公園/);
    assert.match(query, /ヨークフーズ/);
    assert.match(query, /route_coords/);
    assert.match(query, /total_dist/);
  });

  it("uses distinct POIs when active map uses other names", () => {
    const nodes = [
      { id: "p1", label: "POI", name: "Summit Station" },
      { id: "p2", label: "POI", name: "Base Lodge" },
    ];
    const query = buildShortestPathCypher("map-ski", nodes);
    assert.match(query, /Summit Station/);
    assert.match(query, /Base Lodge/);
  });
});

describe("extractCypherRouteFromResult", () => {
  it("extracts route_coords and labels from object rows", () => {
    const extracted = extractCypherRouteFromResult({
      columns: ["from_poi", "to_poi", "route_coords", "total_dist"],
      rows: [
        {
          from_poi: "Start Spot",
          to_poi: "Goal Spot",
          route_coords: [
            [35.719, 139.973],
            [35.720, 139.978],
            [35.721, 139.983],
          ],
          total_dist: 842.5,
        },
      ],
    });
    assert.ok(extracted);
    assert.equal(extracted.startLabel, "Start Spot");
    assert.equal(extracted.endLabel, "Goal Spot");
    assert.equal(extracted.totalDist, 842.5);
    assert.equal(extracted.coordinates.length, 3);
  });

  it("weaves RelateDB alternating path array with reversed relationship midpoints", () => {
    const extracted = extractCypherRouteFromResult({
      columns: ["route_coords", "p"],
      rows: [
        {
          route_coords: [
            [35.719, 139.973],
            [35.721, 139.983],
          ],
          p: [
            {
              kind: "node",
              id: 10,
              labels: ["Junction"],
              properties: { id: "j_10", lat: 35.719, lon: 139.973 },
            },
            {
              kind: "relationship",
              id: 50,
              type: "PATH_TO",
              start_node: 20,
              end_node: 10,
              properties: { mid: [35.7205, 139.980, 35.7198, 139.976] },
            },
            {
              kind: "node",
              id: 20,
              labels: ["Junction"],
              properties: { id: "j_20", lat: 35.721, lon: 139.983 },
            },
          ],
        },
      ],
    });
    assert.ok(extracted);
    assert.equal(extracted.coordinates.length, 4);
    assert.deepEqual(extracted.coordinates[0], [35.719, 139.973]);
    assert.deepEqual(extracted.coordinates[1], [35.7198, 139.976]);
    assert.deepEqual(extracted.coordinates[2], [35.7205, 139.980]);
    assert.deepEqual(extracted.coordinates[3], [35.721, 139.983]);
  });

  it("extracts object paths with nodes array", () => {
    const extracted = extractCypherRouteFromResult({
      columns: ["p"],
      rows: [
        {
          p: {
            kind: "path",
            nodes: [
              { properties: { name: "Alpha", lat: 35.1, lon: 139.1 } },
              { properties: { name: "Beta", lat: 35.2, lon: 139.2 } },
            ],
            relationships: [],
          },
        },
      ],
    });
    assert.ok(extracted);
    assert.equal(extracted.coordinates.length, 2);
    assert.equal(extracted.startLabel, "Alpha");
    assert.equal(extracted.endLabel, "Beta");
  });

  it("extracts stateless route_from_gps procedure result for renderGlowingCypherRoute", () => {
    const extracted = extractCypherRouteFromResult({
      columns: ["from_poi", "to_poi", "snap_dist_m", "total_dist", "hops", "route_coords"],
      column_types: ["STRING", "STRING", "FLOAT", "FLOAT", "INT", "LIST"],
      rows: [
        {
          from_poi: "Live GPS",
          to_poi: "イオンモール船橋",
          snap_dist_m: 12.4,
          total_dist: 418.7,
          hops: 4,
          route_coords: [
            [35.7175, 139.976],
            [35.7176, 139.9761],
            [35.7182, 139.9795],
            [35.7191, 139.9812],
          ],
        },
      ],
    });
    assert.ok(extracted);
    assert.equal(extracted.startLabel, "Live GPS");
    assert.equal(extracted.endLabel, "イオンモール船橋");
    assert.equal(extracted.totalDist, 418.7);
    assert.equal(extracted.coordinates.length, 4);
  });

  it("returns null for non-route queries", () => {
    assert.equal(
      extractCypherRouteFromResult({
        columns: ["label", "total"],
        rows: [{ label: "POI", total: 8 }],
      }),
      null,
    );
  });
});
