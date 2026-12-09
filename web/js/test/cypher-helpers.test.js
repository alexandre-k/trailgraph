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
  extractOriginSnap,
  describeOriginSnap,
  resolveRouteTargetNode,
  findPoiNodeForPoint,
  buildRouteFilterParams,
  isCreatePoiCypher,
  injectPoiSnapThreshold,
  describeUnsnappedPois,
  extractCreatedPoiId,
  isRouteFromUserPosition,
  anchorConnectorToUserPosition,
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

  it("uses the chosen name and category, escaping quotes and rejecting unknown categories", () => {
    const query = buildCreatePoiCypher("map-1", [35.72, 139.98], 3, "abc", {
      name: 'North "Gate"',
      category: "station",
    });
    assert.match(query, /name:\s*"North \\"Gate\\""/);
    assert.match(query, /category:\s*"station"/);
    const fallback = buildCreatePoiCypher("map-1", [35.72, 139.98], 3, "", { category: "volcano" });
    assert.match(fallback, /name:\s*"Custom Spot 3"/);
    assert.match(fallback, /category:\s*"pin"/);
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

describe("origin snap helpers", () => {
  const stateless = {
    user_lat: 35.7,
    user_lon: 139.9,
    snap_lat: 35.70002,
    snap_lon: 139.9001,
    snap_dist_m: 9.4,
    nearest_road_m: 9.4,
  };

  it("normalizes the server snap envelope", () => {
    assert.deepEqual(extractOriginSnap(stateless), {
      userLatLng: [35.7, 139.9],
      snapLatLng: [35.70002, 139.9001],
      snapDistM: 9.4,
      nearestRoadM: 9.4,
    });
    assert.equal(extractOriginSnap({ user_lat: 1 }), null);
    assert.equal(extractOriginSnap(null), null);
  });

  it("attaches the origin snap to extracted Cypher routes", () => {
    const route = extractCypherRouteFromResult({
      columns: ["from_poi", "to_poi", "total_dist", "route_coords"],
      rows: [{ from_poi: "Live GPS", to_poi: "Goal", total_dist: 120, route_coords: [[35.7, 139.9], [35.70002, 139.9001], [35.701, 139.901]] }],
      stateless_gps_snap: stateless,
    });
    assert.deepEqual(route.originSnap.snapLatLng, [35.70002, 139.9001]);
  });

  it("describes on-road, near-road, and disconnected origins", () => {
    assert.equal(describeOriginSnap({ snapDistM: 0.4, nearestRoadM: 0.4 }, "Goal"), "on road");
    assert.equal(describeOriginSnap({ snapDistM: 12, nearestRoadM: 12 }, "Goal"), "12 m to road");
    assert.equal(
      describeOriginSnap({ snapDistM: 1784.9, nearestRoadM: 5.4 }, "ヨークフーズ"),
      "nearest road (5 m) isn't connected to ヨークフーズ — joining 1.8 km away",
    );
    assert.equal(describeOriginSnap(null, "Goal"), "");
  });
});

describe("destination route helpers", () => {
  const nodes = [
    { id: "j1", label: "Junction", hidden: true, name: "j1" },
    { id: "p1", label: "POI", name: "行田公園" },
    { id: "p2", label: "POI", name: "Cafe" },
    { id: "p3", label: "POI", name: "Cafe" },
  ];

  it("resolves the selected POI and ignores non-POI selections", () => {
    assert.equal(resolveRouteTargetNode(nodes, "p2").id, "p2");
    assert.equal(resolveRouteTargetNode(nodes, "j1").id, "p1");
    assert.equal(resolveRouteTargetNode([], "p2"), null);
  });

  it("targets ambiguous POI names by node id", () => {
    assert.equal(
      buildRouteFromGpsCypher(nodes, "p3"),
      'CALL trailgraph.route_from_gps($user_lat, $user_lon, "p3")',
    );
    assert.equal(
      buildRouteFromGpsCypher(nodes, "p1"),
      'CALL trailgraph.route_from_gps($user_lat, $user_lon, "行田公園")',
    );
  });

  it("mirrors active route filters as Cypher params", () => {
    assert.deepEqual(buildRouteFilterParams(null, false), {});
    assert.deepEqual(buildRouteFilterParams({ difficulty: ["beginner"] }, true), {
      path_filter: { difficulty: ["beginner"] },
      step_free: true,
    });
  });
});

describe("findPoiNodeForPoint", () => {
  const nodes = [
    { id: "j1", label: "Junction", hidden: true, name: "j1", lat: 35.7, lon: 139.9 },
    { id: "p1", label: "POI", name: "行田公園", lat: 35.71, lon: 139.95 },
    { id: "p2", label: "POI", name: "Cafe", lat: 35.72, lon: 139.96 },
    { id: "p3", label: "POI", name: "Cafe", lat: 35.73, lon: 139.97 },
  ];

  it("prefers the node id a result carried", () => {
    const point = { lat: 0, lon: 0, label: "Cafe", nodeId: "p3" };
    assert.equal(findPoiNodeForPoint(nodes, point).id, "p3");
  });

  it("matches a Snapped POIs row by coordinates, even when names repeat", () => {
    const point = { lat: 35.72, lon: 139.96, label: "Cafe" };
    assert.equal(findPoiNodeForPoint(nodes, point).id, "p2");
  });

  it("falls back to a unique POI name", () => {
    const point = { lat: 35.0, lon: 139.0, label: "行田公園" };
    assert.equal(findPoiNodeForPoint(nodes, point).id, "p1");
  });

  it("returns null for junctions, ambiguous names, and missing input", () => {
    assert.equal(findPoiNodeForPoint(nodes, { lat: 35.7, lon: 139.9, label: "j1" }), null);
    assert.equal(findPoiNodeForPoint(nodes, { lat: 35.0, lon: 139.0, label: "Cafe" }), null);
    assert.equal(findPoiNodeForPoint(nodes, null), null);
    assert.equal(findPoiNodeForPoint(undefined, { lat: 35.72, lon: 139.96, label: "Cafe" }), null);
  });
});

describe("Create POI snapping helpers", () => {
  it("makes ids unique per session with a suffix and numbers the name", () => {
    const query = buildCreatePoiCypher("map-1", [35.72, 139.98], 3, "lz9k2");
    assert.match(query, /id:\s*"poi-custom-3-lz9k2"/);
    assert.match(query, /name:\s*"Custom Spot 3"/);
    assert.match(buildCreatePoiCypher("map-1", [35.72, 139.98], 3, 'x"; DROP'), /id:\s*"poi-custom-3-xDROP"/);
  });

  it("injects the snap threshold only for Create POI queries", () => {
    const createQuery = buildCreatePoiCypher("map-1", [35.72, 139.98], 1);
    assert.equal(isCreatePoiCypher(createQuery), true);
    assert.deepEqual(injectPoiSnapThreshold({ user_lat: 1 }, createQuery, 80), { user_lat: 1, snap_threshold_m: 80 });
    assert.deepEqual(injectPoiSnapThreshold({ snap_threshold_m: 20 }, createQuery, 80), { snap_threshold_m: 20 });
    assert.deepEqual(injectPoiSnapThreshold(null, "MATCH (n) RETURN n", 80), {});
  });

  it("reads the id a Create POI query assigns", () => {
    assert.equal(extractCreatedPoiId(buildCreatePoiCypher("m", [35.7, 139.9], 4, "abc")), "poi-custom-4-abc");
    assert.equal(extractCreatedPoiId('CREATE (p:POI {name: "x", id: "my-poi"}) RETURN p'), "my-poi");
    assert.equal(extractCreatedPoiId("MATCH (p:POI) RETURN p"), null);
  });

  it("describes POIs left unconnected", () => {
    assert.equal(describeUnsnappedPois([], 80), "");
    assert.equal(
      describeUnsnappedPois([{ poi_id: "x", poi_name: "Custom Spot 2", nearest_edge_m: 151.02 }], 80),
      "Custom Spot 2 is 151 m from the nearest road (snap limit 80 m) — not connected",
    );
  });
});

describe("user-origin route rendering helpers", () => {
  it("treats routes with an origin snap as starting at the green dot", () => {
    const gpsRoute = extractCypherRouteFromResult({
      columns: ["from_poi", "to_poi", "route_coords"],
      rows: [{ from_poi: "Live GPS", to_poi: "Goal", route_coords: [[35.7, 139.9], [35.7001, 139.9], [35.701, 139.901]] }],
      stateless_gps_snap: { user_lat: 35.7, user_lon: 139.9, snap_lat: 35.7001, snap_lon: 139.9, snap_dist_m: 11, nearest_road_m: 11 },
    });
    assert.equal(isRouteFromUserPosition(gpsRoute), true);
    const nodeToNodeRoute = extractCypherRouteFromResult({
      columns: ["from_poi", "to_poi", "route_coords"],
      rows: [{ from_poi: "A", to_poi: "B", route_coords: [[35.7, 139.9], [35.701, 139.901]] }],
    });
    assert.equal(isRouteFromUserPosition(nodeToNodeRoute), false);
    assert.equal(isRouteFromUserPosition(null), false);
  });

  it("re-anchors the connector start to the current user position", () => {
    const connector = [[35.7, 139.9], [35.7001, 139.9]];
    assert.deepEqual(anchorConnectorToUserPosition(connector, [35.70003, 139.90002]), [
      [35.70003, 139.90002],
      [35.7001, 139.9],
    ]);
    assert.equal(anchorConnectorToUserPosition(connector, null), connector);
    assert.equal(anchorConnectorToUserPosition([[1, 2]], [3, 4]).length, 1);
  });
});
