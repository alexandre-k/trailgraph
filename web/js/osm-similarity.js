/**
 * Pure helpers of the similarity check in the OSM Merge Review sheet
 * (`POST /api/maps/{id}/osm-similarity`, `src/osm_similarity.rs`): the summary lines, the two
 * lists (trails to check on the ground, OSM ways the photo does not show) and the shapes the
 * overlay draws for them.
 *
 * The check only reads. OpenStreetMap does not accept lines traced from copyrighted maps, so a
 * trail the photo shows and OSM lacks is something to walk and check, never an upload.
 */

export const SIMILARITY_SECTIONS = Object.freeze([
  Object.freeze({ id: "check", title: "Trails to check on the ground" }),
  Object.freeze({ id: "osm", title: "OSM ways the photo does not show" }),
]);

/** Overlay colours: violet for a trail to check, dashed slate for an OSM way the photo lacks. */
export const SIMILARITY_STYLES = Object.freeze({
  check: Object.freeze({ color: "#A855F7", fillColor: "#A855F7", dashArray: null, weight: 5, label: "To check on the ground" }),
  osm: Object.freeze({ color: "#CBD5E1", fillColor: "#CBD5E1", dashArray: "4 6", weight: 3, label: "Only in OSM" }),
});

const ERROR_SOURCE_WORDS = Object.freeze({
  estimated: "estimated from this map",
  given: "as given",
  default: "default: too little overlap to estimate",
});

/** `0.8123` → `"81 %"`; `null` → `"–"`. */
export function formatShare(share) {
  if (!Number.isFinite(share)) return "–";
  return Math.round(share * 100) + " %";
}

/** Metres as `"640 m"` or `"3.2 km"`. */
export function formatLength(meters) {
  if (!Number.isFinite(meters)) return "–";
  if (meters >= 1000) return (meters / 1000).toFixed(1) + " km";
  return Math.round(meters) + " m";
}

/** Headline of a report: how far the traced trails and OSM agree. */
export function describeSimilarity(report) {
  if (!report) return "";
  if (!Number.isFinite(report.precision)) return "No traced trails to compare with OSM";
  const parts = ["Agreement " + formatShare(report.agreement)];
  parts.push("OSM has " + formatShare(report.precision) + " of the traced trails");
  if (Number.isFinite(report.recall)) parts.push("the photo shows " + formatShare(report.recall) + " of OSM's");
  return parts.join(" · ");
}

/** The match distance and where the georeference error came from. */
export function describeTolerance(report) {
  if (!report || !Number.isFinite(report.tolerance_m)) return "";
  const source = ERROR_SOURCE_WORDS[report.georeference_error_source] || report.georeference_error_source || "";
  return (
    "Georeference error ≈ " +
    Math.round(report.georeference_error_m) +
    " m (" +
    source +
    ") · match distance " +
    Math.round(report.tolerance_m) +
    " m"
  );
}

/** How well the check finds trails OSM lacks on this map, or null when it could not be measured. */
export function describeDetectionCheck(check) {
  if (!check || !(check.hidden > 0)) return null;
  return (
    "Test: " +
    check.found +
    " of " +
    check.hidden +
    " OSM way" +
    (check.hidden === 1 ? "" : "s") +
    " hidden from the comparison came back as trails to check (" +
    formatShare(check.recall) +
    ")"
  );
}

/** Rows of the two lists: `[{ id, title, total, rows: [{ id, summary, meta, lines }] }]`. */
export function similaritySections(report) {
  if (!report) return [];
  const checkRows = (report.trails_to_check || []).map((trail) => ({
    id: trail.id,
    section: "check",
    summary: trail.summary,
    meta: formatLength(trail.length_m) + " · " + trail.path_ids.length + " edge" + (trail.path_ids.length === 1 ? "" : "s"),
    lines: trail.lines || [],
  }));
  const osmRows = (report.osm_ways_not_on_map || []).map((way) => ({
    id: way.id,
    section: "osm",
    summary: way.summary,
    meta: formatLength(way.length_m) + " · " + formatShare(way.coverage) + " traced · way/" + way.osm_id,
    lines: way.line && way.line.length ? [way.line] : [],
  }));
  const totals = { check: report.trails_to_check_count ?? checkRows.length, osm: report.osm_ways_not_on_map_count ?? osmRows.length };
  const rowsBySection = { check: checkRows, osm: osmRows };
  return SIMILARITY_SECTIONS.map((section) => ({
    id: section.id,
    title: section.title,
    total: totals[section.id],
    rows: rowsBySection[section.id],
  }));
}

/** Overlay entries (`showOsmMergeOverlay` in map-view.js) for every listed row. */
export function similarityOverlayItems(report) {
  const items = [];
  for (const section of similaritySections(report)) {
    const style = SIMILARITY_STYLES[section.id];
    for (const row of section.rows) {
      const shapes = row.lines
        .filter((line) => line.length >= 2)
        .map((line) => ({ kind: "line", latLngs: line, style, status: "similarity_" + section.id, isPrimary: true }));
      if (shapes.length) items.push({ itemId: row.id, shapes });
    }
  }
  return items;
}

/** The row with `rowId`, or null. */
export function findSimilarityRow(report, rowId) {
  for (const section of similaritySections(report)) {
    const row = section.rows.find((candidate) => candidate.id === rowId);
    if (row) return row;
  }
  return null;
}
