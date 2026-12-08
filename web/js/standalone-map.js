/**
 * Pure assembly of a standalone scan (app without a backend): on-device analysis
 * (`map-analysis.js`) + the VLM plan (`vlm-direct.js`) → a routable GPS graph.
 *
 * 1. POIs: label-strip readings sit on their label box already; whole-image ones are moved onto
 *    the printed label they name (`placePoisOnLabels`). Both are sanitized like the backend
 *    (`sanitizeStandalonePois`: guessed lattices, outside the map artwork or `map_bbox`, duplicates).
 * 2. Paths: the CV path graph (kept inside `map_bbox` when no park region was found), plus VLM
 *    traces where the CV found nothing (`mergeVlmTraces`).
 * 3. `buildStandaloneGraph`: GPS edges with `length_m` / `grade` / `step_free`, POIs snapped onto
 *    their nearest walkable edge.
 */

import { PATH_MASK_SOURCES } from "./path-extract.js";
import { compactGraph } from "./skeleton-graph.js";
import { isInsideMap, placePoisOnLabels, sanitizeStandalonePois } from "./standalone-pois.js";
import { PATH_KIND_ATTRIBUTES, buildStandaloneGraph, mergeVlmTraces, summarizeStandaloneGraph } from "./standalone-graph.js";

export const VLM_TRACE_PARAMS = Object.freeze({
  coverageFraction: 0.03,
  snapFraction: 0.02,
  bridgeFraction: 0.05,
});

/** Edges with at least half of their points inside the map area. */
function keepEdgesInsideMap(pixelGraph, width, height, mapArea) {
  return compactGraph({
    nodes: pixelGraph.nodes,
    edges: pixelGraph.edges.filter((edge) => {
      const insideCount = edge.points.filter((point) => isInsideMap([point[0] / width, point[1] / height], mapArea)).length;
      return insideCount * 2 >= edge.points.length;
    }),
  });
}

/**
 * `{ graph, summary, report }` for one standalone scan. `analysis` comes from `analyzeMapImage`
 * on a downscaled copy of the upload image (`uploadWidth × uploadHeight`, the pixel space of
 * `transform`); `vlmPlan` from `normalizeDirectVlmPlan`, or `null` without a VLM.
 */
export function assembleStandaloneMap({ analysis, vlmPlan, transform, uploadWidth, uploadHeight }) {
  const { width, height } = analysis;
  const longerSide = Math.max(width, height);
  const mapArea = { region: analysis.region, mapBbox: vlmPlan ? vlmPlan.mapBbox : null };

  const sanitized = sanitizeStandalonePois(vlmPlan ? vlmPlan.pois : [], mapArea);
  const placedPois = placePoisOnLabels(sanitized.pois, analysis.labelBoxes, width, height);

  const cvGraph = analysis.region ? analysis.pathGraph : keepEdgesInsideMap(analysis.pathGraph, width, height, mapArea);
  const vlmLines = (vlmPlan ? vlmPlan.paths : [])
    .filter((path) => PATH_KIND_ATTRIBUTES[path.kind])
    .map((path) => ({ kind: path.kind, points: path.uvPoints.map((uv) => [uv[0] * width, uv[1] * height]) }));
  const merged = mergeVlmTraces(cvGraph, vlmLines, {
    coverageDistance: longerSide * VLM_TRACE_PARAMS.coverageFraction,
    snapDistance: longerSide * VLM_TRACE_PARAMS.snapFraction,
    bridgeDistance: longerSide * VLM_TRACE_PARAMS.bridgeFraction,
    isInsideMap: (x, y) => isInsideMap([x / width, y / height], mapArea),
  });

  const graph = buildStandaloneGraph({
    pixelGraph: merged.graph,
    pixelToUpload: uploadWidth / width,
    transform,
    defaultKind: analysis.pathSource === PATH_MASK_SOURCES.PARK_WALKWAYS ? "walkway" : "road",
    pois: placedPois,
    uploadWidth,
    uploadHeight,
  });
  return {
    graph,
    summary: summarizeStandaloneGraph(graph),
    report: {
      parkRegion: Boolean(analysis.region),
      mapBbox: Boolean(mapArea.mapBbox),
      pathSource: analysis.pathSource,
      connectedShare: analysis.connectedShare,
      poiSource: vlmPlan ? vlmPlan.poiSource || "whole_image" : "none",
      labelsDetected: vlmPlan && vlmPlan.labelsDetected ? vlmPlan.labelsDetected : 0,
      poisFromVlm: vlmPlan ? vlmPlan.pois.length : 0,
      removed: sanitized.report,
      poisOnLabels: placedPois.filter((poi) => poi.placement === "label").length,
      labelBoxes: analysis.labelBoxes.length,
      addedVlmLines: merged.addedVlmLines,
    },
  };
}
