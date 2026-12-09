/**
 * "OSM Data Merge" (Transpose a Map, Step 3): whether a scan and the Paths refresh fold
 * OpenStreetMap's missing paths and places into the map (`use_osm_merge` on `POST /api/maps`,
 * `osm_merge` on `POST /api/maps/{id}/reextract`). On unless the user turned it off.
 * Pure: storage access is injected so it runs under `node --test`.
 */

export const OSM_MERGE_STORAGE_KEY = "trailgraph_osm_merge_v1";

export const DEFAULT_OSM_MERGE_ENABLED = true;

export function loadOsmMergeEnabled(storage) {
  try {
    const raw = storage && storage.getItem(OSM_MERGE_STORAGE_KEY);
    if (raw === "true") return true;
    if (raw === "false") return false;
  } catch {
    /* private mode */
  }
  return DEFAULT_OSM_MERGE_ENABLED;
}

export function saveOsmMergeEnabled(storage, isEnabled) {
  try {
    if (storage) storage.setItem(OSM_MERGE_STORAGE_KEY, isEnabled ? "true" : "false");
  } catch {
    /* quota or private mode */
  }
}

/** Payload field for the scan request. */
export function buildOsmMergeFlag(isEnabled) {
  return { use_osm_merge: Boolean(isEnabled) };
}

/** Body of the Paths refresh request. */
export function buildReextractBody(isEnabled) {
  return { osm_merge: Boolean(isEnabled) };
}

/** Short state line under the toggle. */
export function describeOsmMergeSetting(isEnabled) {
  return isEnabled
    ? "OSM: missing paths and places merged in"
    : "OSM: off · map shows only what was traced";
}

function plural(count, word) {
  return count + " " + word + (count === 1 ? "" : "s");
}

/**
 * One line for the `osm_merge` member of a scan or refresh reply, or "" when the merge was
 * not asked for. A failed merge says why; the map itself was saved either way.
 */
export function describeOsmMergeResult(report) {
  if (!report || typeof report !== "object") return "";
  if (report.status === "failed") {
    const reason = String(report.error || "unknown error");
    return "OSM merge skipped: " + (reason.length > 120 ? reason.slice(0, 117) + "…" : reason);
  }
  if (report.status !== "merged") return "";
  const pathsAdded = Number(report.paths_added) || 0;
  const poisAdded = Number(report.pois_added) || 0;
  const poisNamed = Number(report.pois_named) || 0;
  if (!pathsAdded && !poisAdded && !poisNamed) return "OSM: nothing missing";
  const parts = [];
  if (pathsAdded) {
    const lengthM = Number(report.path_length_m) || 0;
    parts.push(plural(pathsAdded, "path") + " (" + (lengthM >= 1000 ? (lengthM / 1000).toFixed(1) + " km" : Math.round(lengthM) + " m") + ")");
  }
  if (poisAdded) parts.push(plural(poisAdded, "place"));
  const added = parts.length ? "OSM added " + parts.join(" + ") : "OSM";
  return poisNamed ? added + " · named " + plural(poisNamed, "POI") : added;
}
