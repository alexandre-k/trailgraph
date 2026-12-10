import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { createPixelToGpsTransform, applyPixelToGpsTransform } from "../coord-math.js";
import {
  dominantHalfWidth,
  euclideanDistanceToBackground,
  fitDimensionsWithin,
  resampleRgbaTriangle,
  fillHoles,
  labelComponents,
  otsuThreshold,
  rgbaToLabPlanes,
} from "../raster-ops.js";
import { detectMapRegion, regionContainsUv } from "../map-region.js";
import { extractParkPaths } from "../path-extract.js";
import { bridgeComponents, largestComponentShare, snapDeadEnds, thinMask, traceSkeletonGraph, vectorizePathMask } from "../skeleton-graph.js";
import { analyzeMapImage } from "../map-analysis.js";
import { findLatticeMembers, labelBoxFitsName, placePoisOnLabels, sanitizeStandalonePois } from "../standalone-pois.js";
import {
  buildStandaloneGraph,
  buildStandaloneRouteJson,
  difficultyRank,
  haversineMeters,
  restoreStandaloneGraph,
  routeStandaloneFromPosition,
  routeStandaloneToPoint,
  serializeStandaloneGraph,
} from "../standalone-graph.js";
import { assembleStandaloneMap } from "../standalone-map.js";
import { COORDINATE_SPACES, buildDirectVlmPrompt, detectCoordinateSpace, normalizeDirectVlmPlan } from "../vlm-direct.js";
import { describeOriginSnap } from "../cypher-helpers.js";
import { fitWithinSide } from "../image-orientation.js";

const BOARD_GREY = [130, 133, 138];
const TEAL_FILL = [105, 165, 150];
const PALE_WALKWAY = [200, 205, 200];
const DARK_INK = [40, 44, 50];

/**
 * Synthetic park signboard (the `src/map_region.rs` / `src/park_paths.rs` test boards, larger):
 * grey board, dark title banner and facility table outside a teal park whose pale walkways form a
 * cross plus a ring road, with a dark two-glyph label printed beside a walkway.
 */
function syntheticSignboard() {
  const width = 400;
  const height = 300;
  const rgba = new Uint8ClampedArray(width * height * 4);
  const paint = (x, y, color) => {
    const offset = (y * width + x) * 4;
    rgba[offset] = color[0];
    rgba[offset + 1] = color[1];
    rgba[offset + 2] = color[2];
    rgba[offset + 3] = 255;
  };
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      let color = BOARD_GREY;
      if (y >= 15 && y < 35 && x >= 100 && x < 330 && x % 14 < 9) color = DARK_INK; // title banner
      if (y >= 230 && y < 285 && x >= 250 && x < 390 && (x % 28 === 0 || y % 9 === 0)) color = DARK_INK; // facility table
      if (y >= 60 && y < 215 && x >= 20 && x < 230) {
        color = TEAL_FILL;
        const onHorizontal = y >= 135 && y < 140 && x >= 30 && x < 220;
        const onVertical = x >= 122 && x < 127 && y >= 70 && y < 205;
        const onRing = (y >= 75 && y < 80 && x >= 40 && x < 210) || (x >= 40 && x < 45 && y >= 75 && y < 135);
        if (onHorizontal || onVertical || onRing) color = PALE_WALKWAY;
        if (y >= 122 && y < 132 && ((x >= 140 && x < 148) || (x >= 151 && x < 159))) color = DARK_INK; // label
      }
      paint(x, y, color);
    }
  }
  return { rgba, width, height };
}

function maskFromRect(width, height, rects) {
  const mask = new Uint8Array(width * height);
  for (const [minX, minY, maxX, maxY] of rects) {
    for (let y = minY; y < maxY; y += 1) for (let x = minX; x < maxX; x += 1) mask[y * width + x] = 1;
  }
  return mask;
}

describe("Standalone raster helpers", () => {
  it("thresholds a bimodal histogram between the modes", () => {
    const values = Float32Array.from([...Array(50).fill(2), ...Array(50).fill(20)]);
    const threshold = otsuThreshold(values);
    assert.ok(threshold > 2 && threshold < 20);
    assert.equal(otsuThreshold(Float32Array.from(Array(40).fill(5))), null);
  });

  it("measures exact distances to the background", () => {
    const width = 9;
    const mask = maskFromRect(width, 9, [[1, 1, 8, 8]]);
    const distance = euclideanDistanceToBackground(mask, width, 9);
    assert.equal(distance[4 * width + 4], 4);
    assert.equal(distance[1 * width + 1], 1);
    assert.equal(distance[0], 0);
  });

  it("fills holes and labels 8-connected components", () => {
    const width = 7;
    const ring = maskFromRect(width, 7, [[1, 1, 6, 6]]);
    ring[3 * width + 3] = 0;
    assert.equal(fillHoles(ring, width, 7)[3 * width + 3], 1);
    const diagonal = new Uint8Array(width * 7);
    diagonal[0] = 1;
    diagonal[width + 1] = 1;
    diagonal[5 * width + 5] = 1;
    assert.equal(labelComponents(diagonal, width, 7).components.length, 2);
  });

  it("finds the dominant stroke half-width", () => {
    const width = 120;
    const stripes = maskFromRect(width, 120, [
      [10, 10, 110, 15],
      [10, 40, 110, 45],
      [10, 70, 110, 75],
    ]);
    const halfWidth = dominantHalfWidth(stripes, width, 120, 1.5, 6);
    assert.ok(halfWidth >= 2.5 && halfWidth <= 3.5, "5 px strokes have a ~3 px half-width, got " + halfWidth);
  });
});

describe("Standalone map region and walkways", () => {
  const board = syntheticSignboard();
  const labPlanes = rgbaToLabPlanes(board.rgba, board.width, board.height);
  const region = detectMapRegion(labPlanes, board.width, board.height);

  it("keeps the park artwork and excludes the title banner and the facility table", () => {
    assert.ok(region, "teal park on a grey board is detected");
    assert.ok(regionContainsUv(region, [124 / 400, 137 / 300]), "walkway inside the park");
    assert.ok(!regionContainsUv(region, [200 / 400, 25 / 300]), "title banner");
    assert.ok(!regionContainsUv(region, [320 / 400, 260 / 300]), "facility table");
  });

  it("rejects a board without a coloured map", () => {
    const grey = new Uint8ClampedArray(200 * 150 * 4).map((_, index) => (index % 4 === 3 ? 255 : 130));
    assert.equal(detectMapRegion(rgbaToLabPlanes(grey, 200, 150), 200, 150), null);
  });

  it("extracts the pale walkways as one connected network", () => {
    const paths = extractParkPaths(labPlanes, region);
    assert.ok(paths.halfWidth !== null);
    assert.equal(paths.mask[137 * board.width + 60], 1, "horizontal walkway");
    assert.equal(paths.mask[180 * board.width + 124], 1, "vertical walkway");
    assert.equal(paths.mask[150 * board.width + 60], 0, "teal lawn");
    assert.equal(paths.mask[25 * board.width + 200], 0, "title banner");
    const graph = vectorizePathMask(paths.mask, board.width, board.height, paths.halfWidth);
    assert.ok(graph.edges.length >= 4);
    assert.ok(largestComponentShare(graph) > 0.95);
  });

  it("finds the label box in the analysis pass, inside the map only", () => {
    const analysis = analyzeMapImage(board.rgba, board.width, board.height);
    assert.ok(analysis.region);
    const labelBox = analysis.labelBoxes.find((box) => box.centerY > 120 && box.centerY < 133 && box.centerX > 140 && box.centerX < 158);
    assert.ok(labelBox, "two-glyph label found: " + JSON.stringify(analysis.labelBoxes));
    assert.ok(analysis.labelBoxes.every((box) => box.centerY > 50), "no box on the title banner");
  });
});

describe("Standalone path graph vectorization", () => {
  it("traces a cross into one junction and four edges", () => {
    const width = 60;
    const cross = maskFromRect(width, 60, [
      [5, 28, 55, 33],
      [28, 5, 33, 55],
    ]);
    const graph = traceSkeletonGraph(thinMask(cross, width, 60), width, 60);
    const degrees = new Map();
    for (const edge of graph.edges) {
      degrees.set(edge.from, (degrees.get(edge.from) || 0) + 1);
      degrees.set(edge.to, (degrees.get(edge.to) || 0) + 1);
    }
    assert.ok([...degrees.values()].some((degree) => degree >= 4) || graph.edges.length >= 4);
    const vectorized = vectorizePathMask(cross, width, 60, 2.5);
    assert.equal(largestComponentShare(vectorized), 1);
  });

  it("snaps a dead end across a small gap it faces, and bridges separate components", () => {
    const facing = {
      nodes: [
        { id: 0, x: 0, y: 50 },
        { id: 1, x: 40, y: 50 },
        { id: 2, x: 50, y: 0 },
        { id: 3, x: 50, y: 100 },
      ],
      edges: [
        { id: 0, from: 0, to: 1, points: [[0, 50], [40, 50]], bridged: false },
        { id: 1, from: 2, to: 3, points: [[50, 0], [50, 100]], bridged: false },
      ],
    };
    const snapped = snapDeadEnds(facing, 12);
    assert.equal(largestComponentShare(snapped), 1);
    assert.ok(snapped.edges.some((edge) => edge.bridged));
    const apart = {
      nodes: facing.nodes,
      edges: [
        { id: 0, from: 0, to: 1, points: [[0, 50], [20, 50]], bridged: false },
        facing.edges[1],
      ],
    };
    apart.nodes = [...facing.nodes.slice(0, 1), { id: 1, x: 20, y: 50 }, ...facing.nodes.slice(2)];
    assert.ok(largestComponentShare(bridgeComponents(apart, 20)) < 1, "30 px gap is beyond a 20 px bridge");
    assert.equal(largestComponentShare(bridgeComponents(apart, 40)), 1);
  });
});

describe("Standalone POI clean-up and placement", () => {
  const poi = (name, u, v) => ({ name, nameEn: "", category: "park", uv: [u, v] });

  it("drops a guessed lattice, POIs outside the map and duplicates", () => {
    const lattice = [0.2, 0.4, 0.6].flatMap((u) => [0.3, 0.5].map((v) => poi("Grid " + u + v, u, v)));
    assert.ok(findLatticeMembers(lattice).every(Boolean));
    const { pois, report } = sanitizeStandalonePois(
      [...lattice, poi("Title", 0.5, 0.05), poi("Pond", 0.33, 0.62), poi("Pond East", 0.34, 0.63), poi("Gate", 0.71, 0.52)],
      { mapBbox: { minU: 0.1, minV: 0.15, maxU: 0.9, maxV: 0.9 } },
    );
    assert.deepEqual(report, { gridPattern: 6, outsideMap: 1, duplicates: 1 });
    assert.deepEqual(pois.map((entry) => entry.name), ["Pond East", "Gate"]);
  });

  it("moves POIs onto the label they name and leaves others where the VLM put them", () => {
    const boxes = [
      { minX: 100, minY: 100, maxX: 139, maxY: 109, centerX: 119.5, centerY: 104.5 },
      { minX: 300, minY: 300, maxX: 309, maxY: 309, centerX: 304.5, centerY: 304.5 },
    ];
    assert.ok(labelBoxFitsName(boxes[0], "芝生広場"));
    assert.ok(!labelBoxFitsName(boxes[1], "芝生広場"));
    const placed = placePoisOnLabels([poi("芝生広場", 0.105, 0.108), poi("Far", 0.8, 0.8), poi("芝生広場", 0.31, 0.31)], boxes, 1000, 1000);
    assert.equal(placed[0].placement, "label");
    assert.deepEqual(placed[0].uv, [0.1195, 0.1045]);
    assert.equal(placed[1].placement, "vlm");
    assert.equal(placed[2].placement, "vlm", "a box too short for the name is not used");
  });

  it("detects one coordinate space per reply and reads map_bbox", () => {
    assert.equal(detectCoordinateSpace([[0.2, 0.4], [0.9, 0.1]], 2048, 1536), COORDINATE_SPACES.UNIT);
    assert.equal(detectCoordinateSpace([[200, 400], [1800, 100]], 2048, 1536), COORDINATE_SPACES.PIXELS);
    assert.equal(detectCoordinateSpace([[200, 400], [900, 100]], 2048, 1536), COORDINATE_SPACES.GRID);
    const plan = normalizeDirectVlmPlan(
      { map_bbox: [100, 150, 900, 850], pois: [{ name: "A", x: 1024, y: 768 }, { name: "B", x: 512, y: 384 }] },
      2048,
      1536,
    );
    assert.equal(plan.coordinateSpace, COORDINATE_SPACES.PIXELS);
    assert.deepEqual(plan.pois.map((entry) => entry.uv), [[0.5, 0.5], [0.25, 0.25]]);
    assert.ok(Math.abs(plan.mapBbox.minU - 100 / 2048) < 1e-9, "map_bbox follows the reply's pixel space");
    const gridPlan = normalizeDirectVlmPlan({ map_bbox: [100, 150, 900, 850], pois: [{ name: "A", x: 500, y: 500 }] }, 2048, 1536);
    assert.deepEqual(gridPlan.mapBbox, { minU: 0.1, minV: 0.15, maxU: 0.9, maxV: 0.85 });
  });

  it("asks the VLM to skip the title, tables and guessed grids and to report the map frame", () => {
    const prompt = buildDirectVlmPrompt({ pois: true, paths: false });
    assert.match(prompt, /県立行田公園 案内図/);
    assert.match(prompt, /施設概要/);
    assert.match(prompt, /regular grid/);
    assert.match(prompt, /map_bbox/);
  });
});

describe("Standalone routing", () => {
  // A 200 m east-west walkway with a 100 m north branch (trail: intermediate, not step-free).
  const transform = createPixelToGpsTransform([0, 0], [35.72, 139.99], [1000, 0], [35.72, 139.99 + 1000 / 90400]);
  const pixelGraph = {
    nodes: [
      { id: 0, x: 0, y: 500 },
      { id: 1, x: 200, y: 500 },
      { id: 2, x: 100, y: 500 },
      { id: 3, x: 100, y: 400 },
    ],
    edges: [
      { id: 0, from: 0, to: 2, points: [[0, 500], [100, 500]], bridged: false },
      { id: 1, from: 2, to: 1, points: [[100, 500], [200, 500]], bridged: false },
      { id: 2, from: 2, to: 3, points: [[100, 500], [100, 400]], bridged: false, kind: "trail" },
    ],
  };
  const graph = buildStandaloneGraph({
    pixelGraph,
    pixelToUpload: 1,
    transform,
    pois: [
      { name: "East Gate", nameEn: "", category: "landmark", uv: [0.2, 0.505] },
      { name: "Lookout", nameEn: "", category: "landmark", uv: [0.1, 0.4] },
      { name: "Far Shed", nameEn: "", category: "landmark", uv: [0.9, 0.9] },
    ],
    uploadWidth: 1000,
    uploadHeight: 1000,
  });

  it("builds metric edges and snaps POIs onto their nearest walkable edge", () => {
    const pathEdges = graph.edges.filter((edge) => edge.type === "PATH");
    assert.ok(pathEdges.every((edge) => edge.lengthM > 0));
    const eastWest = pathEdges.filter((edge) => edge.kind === "walkway").reduce((sum, edge) => sum + edge.lengthM, 0);
    assert.ok(Math.abs(eastWest - 200) < 3, "200 px ≈ 200 m, got " + eastWest);
    const [eastGate, lookout, farShed] = graph.pois;
    assert.ok(eastGate.snapped && lookout.snapped);
    assert.ok(!farShed.snapped, "a POI ~570 m from every path stays unconnected");
    assert.equal(graph.edges.filter((edge) => edge.type === "SNAPPED_TO").length, 2);
    const routeJson = buildStandaloneRouteJson(graph);
    assert.ok(routeJson.all_nodes.filter((node) => node.label === "POI").length === 3);
    assert.ok(routeJson.network.every((edge) => edge.polyline.length >= 2));
  });

  it("routes from the user's position with a connector to the nearest path", () => {
    const user = applyPixelToGpsTransform(transform, [20, 520]);
    const route = routeStandaloneFromPosition(graph, user, graph.pois[0].id);
    assert.ok(!route.error, route.error);
    assert.deepEqual(route.coordinates[0], user);
    assert.ok(Math.abs(route.originSnap.snapDistM - 20) < 1.5);
    assert.ok(Math.abs(route.totalDist - (20 + 180 + 5)) < 4, "connector + walkway + POI link, got " + route.totalDist);
    assert.equal(describeOriginSnap(route.originSnap, "East Gate", "path"), "20 m to path");
  });

  it("honours the step-free and grade filters", () => {
    const user = applyPixelToGpsTransform(transform, [20, 520]);
    assert.ok(!routeStandaloneFromPosition(graph, user, graph.pois[1].id).error);
    assert.match(routeStandaloneFromPosition(graph, user, graph.pois[1].id, { stepFreeOnly: true }).error, /no walkable path/);
    assert.match(routeStandaloneFromPosition(graph, user, graph.pois[1].id, { maxDifficulty: "beginner" }).error, /no walkable path/);
    assert.ok(!routeStandaloneFromPosition(graph, user, graph.pois[1].id, { maxDifficulty: "intermediate" }).error);
    assert.match(routeStandaloneFromPosition(graph, user, graph.pois[2].id).error, /more than 120 m/);
    assert.equal(difficultyRank("expert"), 3);
    assert.equal(difficultyRank("unknown"), 1);
  });

  it("keeps a graph through serialization (JSON) with the same routes", () => {
    const storedText = JSON.stringify(serializeStandaloneGraph(graph));
    const restored = restoreStandaloneGraph(JSON.parse(storedText));
    assert.equal(restored.nodes.size, graph.nodes.size);
    assert.equal(restored.edges.length, graph.edges.length);
    assert.deepEqual(restored.pois.map((poi) => poi.name), graph.pois.map((poi) => poi.name));
    assert.deepEqual(restored.unsnappedPois.map((poi) => poi.name), ["Far Shed"]);
    assert.ok(restored.pois.every((poi) => restored.nodes.get(poi.id) === poi), "POIs are the node objects");
    const user = applyPixelToGpsTransform(transform, [20, 520]);
    const original = routeStandaloneFromPosition(graph, user, graph.pois[0].id);
    const reloaded = routeStandaloneFromPosition(restored, user, restored.pois[0].id);
    assert.equal(reloaded.totalDist, original.totalDist);
    assert.deepEqual(reloaded.coordinates, original.coordinates);
    const pin = applyPixelToGpsTransform(transform, [150, 470]);
    assert.equal(routeStandaloneToPoint(restored, user, pin).totalDist, routeStandaloneToPoint(graph, user, pin).totalDist);
    assert.deepEqual(buildStandaloneRouteJson(restored), buildStandaloneRouteJson(graph));
    assert.throws(() => restoreStandaloneGraph({ version: 99, nodes: [], edges: [] }), /unsupported stored graph/);
  });

  it("measures haversine distances", () => {
    assert.ok(Math.abs(haversineMeters([35.72, 139.99], [35.721, 139.99]) - 111.2) < 0.5);
  });
});

describe("Standalone scan assembly", () => {
  it("masks VLM POIs to the park, places them on labels and routes to them", () => {
    const board = syntheticSignboard();
    const analysis = analyzeMapImage(board.rgba, board.width, board.height);
    const uploadWidth = 800;
    const uploadHeight = 600;
    const transform = createPixelToGpsTransform([0, 0], [35.72, 139.99], [800, 0], [35.72, 139.995]);
    const vlmPlan = normalizeDirectVlmPlan(
      {
        map_bbox: [40, 190, 580, 730],
        pois: [
          { name: "県立行田公園 案内図", category: "park", x: 500, y: 80 },
          { name: "芝生", category: "park", x: 372, y: 428 },
          { name: "Table", category: "landmark", x: 800, y: 860 },
        ],
      },
      uploadWidth,
      uploadHeight,
    );
    const { graph, summary, report } = assembleStandaloneMap({ analysis, vlmPlan, transform, uploadWidth, uploadHeight });
    assert.equal(report.parkRegion, true);
    assert.equal(report.removed.outsideMap, 2, "title banner and facility table removed");
    assert.equal(summary.poiCount, 1);
    assert.equal(report.poisOnLabels, 1);
    assert.ok(summary.edgeCount >= 4);
    const lawn = graph.pois[0];
    assert.ok(Math.abs(lawn.px_x / 2 - 149) < 3 && Math.abs(lawn.px_y / 2 - 126.5) < 3, "POI sits on the printed label");
    const user = applyPixelToGpsTransform(transform, [2 * 60, 2 * 145]);
    const route = routeStandaloneFromPosition(graph, user, lawn.id);
    assert.ok(!route.error, route.error);
    assert.ok(route.coordinates.length >= 3);
  });

  it("fits photos within the normalized size", () => {
    assert.deepEqual(fitWithinSide(4032, 3024, 4096), { width: 4032, height: 3024 });
    assert.deepEqual(fitWithinSide(8064, 6048, 4096), { width: 4096, height: 3072 });
  });

  it("downscales with the backend's Triangle filter (image crate weights)", () => {
    // 4 × 1 → 2 × 1: taps 0.75 / 0.75 / 0.25 around each output centre, normalized.
    const source = new Uint8ClampedArray([0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 255, 255, 255, 255]);
    const output = resampleRgbaTriangle(source, 4, 1, 2, 1);
    assert.deepEqual(Array.from(output), [71, 71, 71, 255, 209, 209, 209, 255]);
    assert.deepEqual(fitDimensionsWithin(2048, 1536, 1280), { width: 1280, height: 960 });
    assert.deepEqual(fitDimensionsWithin(1024, 768, 1280), { width: 1024, height: 768 });
  });

  it("long park bridges continue the walkway instead of cutting sideways", () => {
    // Walkway A runs east and ends at (100, 100). B lies 90 px ahead (east); C 70 px to the side.
    const graph = {
      nodes: [
        { id: 0, x: 0, y: 100 },
        { id: 1, x: 100, y: 100 },
        { id: 2, x: 190, y: 40 },
        { id: 3, x: 190, y: 160 },
        { id: 4, x: 60, y: 170 },
        { id: 5, x: 140, y: 170 },
      ],
      edges: [
        { id: 0, from: 0, to: 1, points: [[0, 100], [100, 100]] },
        { id: 1, from: 2, to: 3, points: [[190, 40], [190, 160]] },
        { id: 2, from: 4, to: 5, points: [[60, 170], [140, 170]] },
      ],
    };
    const facing = { freeDistance: 50, maxAngleDeg: 38 };
    const bridged = bridgeComponents(graph, 200, facing);
    const bridges = bridged.edges.filter((edge) => edge.bridged);
    const fromWalkwayEnd = bridges.filter((edge) => edge.points.some((point) => point[0] === 100 && point[1] === 100));
    assert.equal(fromWalkwayEnd.length, 1, JSON.stringify(bridges));
    assert.deepEqual(fromWalkwayEnd[0].points.find((point) => !(point[0] === 100 && point[1] === 100)), [190, 100]);
    // Without the facing rule the nearer, sideways component wins first.
    const unconstrained = bridgeComponents(graph, 200).edges.filter((edge) => edge.bridged);
    assert.ok(unconstrained.some((edge) => edge.points.some((point) => point[1] === 170 && point[0] === 100)));
  });
});
