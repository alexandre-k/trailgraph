/**
 * Pure helpers of the OSM Merge Review (`osm-review.js` draws them): review sections, the
 * Current OSM / Proposed tag table, the tag edits sent back as overrides, the decisions an item
 * allows, the overlay styles of the four states, and the requests to the server
 * (`POST /api/maps/{id}/osm-review`, `…/osm-upload`). Mirrors `src/osm_diff.rs`.
 */

export const OSM_MERGE_STATUSES = Object.freeze({
  NEW: "new",
  MODIFIED: "modified",
  MATCHED: "matched",
  CANDIDATE_REMOVED: "candidate_removed",
  CONFIRMED_REMOVED: "confirmed_removed",
  UPLOADED: "uploaded",
});

export const OSM_REVIEW_DECISIONS = Object.freeze({
  APPROVE: "approve",
  DEPRECATE: "deprecate",
  DELETE: "delete",
  IGNORE: "ignore",
  RESET: "reset",
});

/** Overlay colours: emerald new, warm amber modified, dashed coral candidate, crimson confirmed. */
export const OSM_STATUS_STYLES = Object.freeze({
  new: Object.freeze({ color: "#24A148", fillColor: "#39B84A", dashArray: null, weight: 5, label: "New" }),
  modified: Object.freeze({ color: "#FF9500", fillColor: "#FF9500", dashArray: null, weight: 5, label: "Modified" }),
  candidate_removed: Object.freeze({ color: "#FF7F6E", fillColor: "#FF7F6E", dashArray: "6 6", weight: 3, label: "Missing from map" }),
  confirmed_removed: Object.freeze({ color: "#FF3B30", fillColor: "#FF3B30", dashArray: "2 5", weight: 5, label: "Removal confirmed" }),
  matched: Object.freeze({ color: "#94A3B8", fillColor: "#94A3B8", dashArray: null, weight: 2, label: "Matched" }),
  uploaded: Object.freeze({ color: "#22D3EE", fillColor: "#22D3EE", dashArray: null, weight: 3, label: "Uploaded" }),
});

/** OSM's geometry beside the map's, when they differ. */
export const OSM_REFERENCE_LINE_STYLE = Object.freeze({ color: "#E2E8F0", weight: 2, dashArray: "3 4", opacity: 0.85 });

/** Review sections, in order. */
export const OSM_REVIEW_SECTIONS = Object.freeze([
  Object.freeze({ id: "review", title: "To review" }),
  Object.freeze({ id: "approved", title: "Approved for export" }),
  Object.freeze({ id: "matched", title: "Matched (no difference)" }),
  Object.freeze({ id: "ignored", title: "Ignored (OSM kept as is)" }),
  Object.freeze({ id: "uploaded", title: "Uploaded" }),
]);

/** One-tap tags for closures that still stand (OSM lifecycle and access tagging). */
export const CLOSURE_TAG_PRESETS = Object.freeze([
  Object.freeze({ label: "Closed", key: "access", value: "no" }),
  Object.freeze({ label: "Seasonal", key: "seasonal", value: "yes" }),
  Object.freeze({ label: "Fix me", key: "fixme", value: "check on site" }),
]);

/** Keys whose features gain a lifecycle prefix when deprecated (`src/osm.rs` `LIFECYCLE_KEYS`). */
const LIFECYCLE_KEYS = Object.freeze([
  "amenity",
  "tourism",
  "shop",
  "leisure",
  "aerialway",
  "highway",
  "railway",
  "public_transport",
  "piste:type",
  "historic",
  "office",
]);

export const MIN_CHANGESET_COMMENT_CHARS = 10;

/** Which section an item belongs to. */
export function reviewSectionOf(item) {
  const decision = item.review?.decision || "pending";
  if (decision === "uploaded" || item.effective_status === OSM_MERGE_STATUSES.UPLOADED) return "uploaded";
  if (decision === "ignored") return "ignored";
  if (item.exportable) return "approved";
  if (item.effective_status === OSM_MERGE_STATUSES.MATCHED) return "matched";
  return "review";
}

/** `[{ id, title, items }]` with empty sections left out. */
export function groupReviewItems(items) {
  const bySection = new Map(OSM_REVIEW_SECTIONS.map((section) => [section.id, []]));
  for (const item of items || []) bySection.get(reviewSectionOf(item)).push(item);
  return OSM_REVIEW_SECTIONS.map((section) => ({ ...section, items: bySection.get(section.id) })).filter(
    (section) => section.items.length > 0,
  );
}

/** "OSM toilets" style word for an item. */
export function describeFeature(item) {
  const tags = item.osm_tags && Object.keys(item.osm_tags).length ? item.osm_tags : item.proposed_tags || {};
  for (const key of ["piste:type", "aerialway", "amenity", "tourism", "shop", "leisure", "railway", "highway"]) {
    const value = tags[key];
    if (value && value !== "yes") return value.replace(/_/g, " ");
  }
  return String(item.feature_class || "feature").replace(/_/g, " ");
}

export function statusStyle(status) {
  return OSM_STATUS_STYLES[status] || OSM_STATUS_STYLES.matched;
}

/** Tags of a feature taken out of use (`disused:` / `abandoned:` prefixes), as the server does. */
export function lifecycleTags(tags) {
  const result = {};
  for (const [key, value] of Object.entries(tags || {})) {
    if (LIFECYCLE_KEYS.includes(key)) {
      const prefix = key === "highway" || key === "railway" ? "abandoned" : "disused";
      result[prefix + ":" + key] = value;
    } else {
      result[key] = value;
    }
  }
  return result;
}

/** Tags the edits apply to, for a removal action (`none`, `deprecate`, `delete`). */
export function baseTagsFor(item, removalAction = "none") {
  if (removalAction === "deprecate") return lifecycleTags(item.osm_tags);
  if (removalAction === "delete") return { ...(item.osm_tags || {}) };
  return { ...(item.proposed_tags || {}) };
}

/**
 * Overrides (`{ key: value }`, `""` removes the key) that turn `baseTags` into `editedTags`;
 * keys and values are trimmed and empty keys ignored.
 */
export function tagOverridesFromEdits(baseTags, editedTags) {
  const overrides = {};
  const edited = {};
  for (const [rawKey, rawValue] of Object.entries(editedTags || {})) {
    const key = String(rawKey).trim();
    if (!key) continue;
    edited[key] = String(rawValue ?? "").trim();
  }
  for (const [key, value] of Object.entries(edited)) {
    if (value === "") {
      if (Object.hasOwn(baseTags, key)) overrides[key] = "";
    } else if (baseTags[key] !== value) {
      overrides[key] = value;
    }
  }
  for (const key of Object.keys(baseTags)) {
    if (!Object.hasOwn(edited, key)) overrides[key] = "";
  }
  return overrides;
}

/** Apply overrides as the server does (`final_tags`). */
export function applyTagOverrides(baseTags, overrides) {
  const result = { ...baseTags };
  for (const [key, value] of Object.entries(overrides || {})) {
    if (String(value).trim() === "") delete result[key];
    else result[key] = String(value).trim();
  }
  return result;
}

/**
 * Rows of the Current OSM / Proposed table: every key of either side, changed ones first.
 * `proposedTags` defaults to what the server will write (`final_tags`).
 */
export function buildTagDiffRows(item, proposedTags = item.final_tags || item.proposed_tags || {}) {
  const osmTags = item.osm_tags || {};
  const keys = [...new Set([...Object.keys(osmTags), ...Object.keys(proposedTags)])];
  const rows = keys.map((key) => {
    const osmValue = Object.hasOwn(osmTags, key) ? osmTags[key] : null;
    const proposedValue = Object.hasOwn(proposedTags, key) ? proposedTags[key] : null;
    return { key, osmValue, proposedValue, changed: osmValue !== proposedValue };
  });
  return rows.sort((left, right) => Number(right.changed) - Number(left.changed) || left.key.localeCompare(right.key));
}

/**
 * What the inspection card offers: approve (new or changed features), deprecate and delete
 * (anything in OSM; delete only when nothing else uses it), ignore, and reset.
 */
export function availableDecisions(item) {
  const decision = item.review?.decision || "pending";
  if (decision === "uploaded") return { approve: false, deprecate: false, delete: false, ignore: false, reset: false, deleteBlocker: null };
  const inOsm = Boolean(item.osm);
  const status = item.status;
  return {
    approve: status !== OSM_MERGE_STATUSES.CANDIDATE_REMOVED,
    deprecate: inOsm,
    delete: inOsm && !item.delete_blocker,
    ignore: true,
    reset: decision !== "pending" || Object.keys(item.review?.tag_overrides || {}).length > 0,
    deleteBlocker: inOsm ? item.delete_blocker || null : null,
  };
}

/** Body of `POST /api/maps/{id}/osm-review`. */
export function buildReviewRequest(itemId, decision, { tagOverrides, applyGeometry, note, surveyPosition } = {}) {
  if (!Object.values(OSM_REVIEW_DECISIONS).includes(decision) && decision !== "pending") {
    throw new Error("unknown OSM review decision " + decision);
  }
  const body = { item_id: itemId, decision };
  if (tagOverrides) body.tag_overrides = tagOverrides;
  if (typeof applyGeometry === "boolean") body.apply_geometry = applyGeometry;
  if (typeof note === "string" && note.trim()) body.note = note.trim();
  if (surveyPosition && Number.isFinite(surveyPosition.lat) && Number.isFinite(surveyPosition.lon)) {
    body.survey_position = { lat: surveyPosition.lat, lon: surveyPosition.lon };
    if (Number.isFinite(surveyPosition.accuracyM)) body.survey_position.accuracy_m = surveyPosition.accuracyM;
  }
  return body;
}

/** Why an upload request cannot be sent yet, or null. */
export function validateUploadRequest({ accessToken, changesetComment, target, confirmProduction }) {
  if (!String(accessToken || "").trim()) return "Paste an OSM OAuth2 access token first";
  if (String(changesetComment || "").trim().length < MIN_CHANGESET_COMMENT_CHARS) {
    return "Describe the changes in the changeset comment (at least " + MIN_CHANGESET_COMMENT_CHARS + " characters)";
  }
  if (target === "production" && !confirmProduction) return "Confirm that this uploads to the live OpenStreetMap";
  return null;
}

/** Body of `POST /api/maps/{id}/osm-upload`. */
export function buildUploadRequest({ accessToken, changesetComment, target = "sandbox", confirmProduction = false }) {
  return {
    access_token: String(accessToken).trim(),
    changeset_comment: String(changesetComment).trim(),
    target,
    confirm_production: target === "production" ? Boolean(confirmProduction) : false,
  };
}

/** "3 new · 1 modified · 2 missing · 1 confirmed" from the review counts. */
export function summarizeCounts(counts) {
  const parts = [];
  const add = (key, word) => {
    if (counts && counts[key]) parts.push(counts[key] + " " + word);
  };
  add("new", "new");
  add("modified", "modified");
  add("candidate_removed", "missing");
  add("confirmed_removed", "confirmed removed");
  add("matched", "matched");
  add("uploaded", "uploaded");
  return parts.length ? parts.join(" · ") : "No differences";
}

/** "OSM data: 120 elements · fetched 5 min ago" */
export function describeSeed(seed, nowSeconds = Date.now() / 1000) {
  if (!seed) return "No OSM data yet: fetch it to compare";
  const elapsedSeconds = Math.max(0, nowSeconds - Number(seed.fetched_at || nowSeconds));
  let age;
  if (elapsedSeconds < 90) age = "just now";
  else if (elapsedSeconds < 5400) age = Math.round(elapsedSeconds / 60) + " min ago";
  else if (elapsedSeconds < 129600) age = Math.round(elapsedSeconds / 3600) + " h ago";
  else age = Math.round(elapsedSeconds / 86400) + " days ago";
  const count = Number(seed.element_count || 0);
  return "OSM data: " + count + " element" + (count === 1 ? "" : "s") + " · fetched " + age;
}

/**
 * What the overlay draws for one item: the map's geometry in the item's colour (or OSM's for
 * removals), OSM's geometry as a thin reference line when the two differ.
 */
export function overlayShapesFor(item) {
  const status = item.effective_status || item.status;
  const style = statusStyle(status);
  const shapes = [];
  const isRemoval = status === OSM_MERGE_STATUSES.CANDIDATE_REMOVED || status === OSM_MERGE_STATUSES.CONFIRMED_REMOVED;
  const primaryLines = isRemoval || !(item.trailgraph_lines || []).length ? [item.osm_line || []] : item.trailgraph_lines;
  for (const line of primaryLines) {
    if (!line || !line.length) continue;
    shapes.push({ kind: line.length === 1 ? "point" : "line", latLngs: line, style, status, isPrimary: true });
  }
  const hasDistinctOsmGeometry = !isRemoval && (item.osm_line || []).length > 0 && item.geometry;
  if (hasDistinctOsmGeometry) {
    const line = item.osm_line;
    shapes.push({ kind: line.length === 1 ? "point" : "line", latLngs: line, style: OSM_REFERENCE_LINE_STYLE, status, isPrimary: false });
  }
  return shapes;
}

/** Every `[lat, lon]` an item covers, for zooming to it. */
export function itemLatLngs(item) {
  const points = [];
  for (const line of item.trailgraph_lines || []) points.push(...line);
  points.push(...(item.osm_line || []));
  if (!points.length && Number.isFinite(item.latitude)) points.push([item.latitude, item.longitude]);
  return points;
}

const METERS_PER_DEGREE_LATITUDE = 111320;

/**
 * Points to zoom to for an item: its own, widened to at least `minimumSpanMeters` across so a
 * single place opens at street level rather than at the highest zoom.
 */
export function focusLatLngs(item, minimumSpanMeters = 160) {
  const points = itemLatLngs(item);
  if (!points.length) return points;
  const latitudes = points.map((point) => point[0]);
  const longitudes = points.map((point) => point[1]);
  const centerLatitude = (Math.min(...latitudes) + Math.max(...latitudes)) / 2;
  const centerLongitude = (Math.min(...longitudes) + Math.max(...longitudes)) / 2;
  const halfSpanLatitude = minimumSpanMeters / 2 / METERS_PER_DEGREE_LATITUDE;
  const halfSpanLongitude = halfSpanLatitude / Math.max(Math.cos((centerLatitude * Math.PI) / 180), 0.01);
  return [
    ...points,
    [centerLatitude - halfSpanLatitude, centerLongitude - halfSpanLongitude],
    [centerLatitude + halfSpanLatitude, centerLongitude + halfSpanLongitude],
  ];
}

/** Plain-language line about an item's geometry difference, or null. */
export function describeGeometry(item) {
  if (!item.geometry) return null;
  const meters = Math.round(item.geometry.offset_m);
  if (item.is_area) return "Outline differs by about " + meters + " m (areas are never moved)";
  if (item.geometry.is_verified) return "Surveyed position " + meters + " m from OSM's: approving moves OSM's geometry";
  return (
    "The map's position is " +
    meters +
    " m from OSM's but comes from the signboard, not a survey. Apply it only if you are sure"
  );
}

/** File name of a download (`<map>.osc`, `<map>.osm`, `<map>.osm-review.geojson`). */
export function exportFileName(mapId, format) {
  const stem = String(mapId || "map").replace(/[^A-Za-z0-9_-]/g, "_");
  if (format === "osc") return stem + ".osc";
  if (format === "geojson") return stem + ".osm-review.geojson";
  return stem + ".osm";
}
