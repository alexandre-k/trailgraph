/**
 * Pure helpers for `.trailgraph.json` share bundles (export to a file or the clipboard,
 * import from either). The server produces one bundle per map
 * (`GET /api/maps/{id}/export`) and merges bundles on `POST /api/maps/import`.
 *
 * Bundle layout (`format: "trailgraph.share"`, `version: 1`):
 *   { format, version, exported_at, maps: [{ map, counts, nodes, relationships, image }] }
 * `map` holds the `:MapRecord` properties (name, created_at, bounds, `transform_json`
 * similarity transform, …), `nodes` / `relationships` the RelateDB subgraph (POIs,
 * junctions, path edges) and `image` the optional `{ mime, base64 }` map picture.
 */

export const SHARE_BUNDLE_FORMAT = "trailgraph.share";
export const SHARE_BUNDLE_VERSION = 1;
export const SHARE_FILE_EXTENSION = ".trailgraph.json";
export const SHARE_FILE_MIME_TYPE = "application/json";

/** Clipboard text above this size is copied without images (mobile clipboards choke). */
export const CLIPBOARD_COMPACT_THRESHOLD_BYTES = 512 * 1024;

/**
 * Android's clipboard travels through one Binder transaction (about 1 MB, shared with
 * everything else in flight); larger text fails or is silently dropped. In the app the
 * clipboard refuses anything above this, and Share / Save carries the file instead.
 */
export const ANDROID_CLIPBOARD_MAX_BYTES = 900 * 1024;

/**
 * File variants to offer the Web Share API, best first. Chrome on Android only shares
 * allowlisted types (`text/plain` with a `.txt`/`.text` extension, images, PDF, media),
 * so `.json` files fail `canShare` there; Safari and Firefox take `application/json`.
 * The `.txt` variant keeps the `.trailgraph.json` stem and imports like any other copy.
 */
export function buildShareFileCandidates(fileName) {
  return [
    { fileName, mimeType: SHARE_FILE_MIME_TYPE },
    { fileName, mimeType: "text/plain" },
    { fileName: fileName + ".txt", mimeType: "text/plain" },
  ];
}

/**
 * First candidate the browser says it can share: `createFile(candidate)` builds the `File`,
 * `canShareData({ files })` is `navigator.canShare`. Returns `{ candidate, file }` or null.
 */
export function pickShareableFile(candidates, createFile, canShareData) {
  if (typeof canShareData !== "function") return null;
  for (const candidate of candidates) {
    const file = createFile(candidate);
    let isShareable = false;
    try {
      isShareable = Boolean(canShareData({ files: [file] }));
    } catch {
      isShareable = false;
    }
    if (isShareable) return { candidate, file };
  }
  return null;
}

/** UTF-8 byte length of a string. */
export function utf8ByteLength(text) {
  if (typeof TextEncoder !== "undefined") return new TextEncoder().encode(text).length;
  return unescape(encodeURIComponent(text)).length;
}

/** `640 B`, `12.4 KB`, `3.1 MB`. */
export function formatByteSize(byteCount) {
  if (!Number.isFinite(byteCount) || byteCount < 0) return "—";
  if (byteCount < 1024) return byteCount + " B";
  if (byteCount < 1024 * 1024) return (byteCount / 1024).toFixed(1) + " KB";
  return (byteCount / (1024 * 1024)).toFixed(1) + " MB";
}

/** One bundle holding the maps of every per-map bundle, in order, without duplicates. */
export function combineShareBundles(bundles, exportedAtSeconds) {
  const seenMapIds = new Set();
  const maps = [];
  (bundles || []).forEach((bundle) => {
    ((bundle && bundle.maps) || []).forEach((entry) => {
      const mapId = entry && entry.map && entry.map.id;
      if (mapId && seenMapIds.has(mapId)) return;
      if (mapId) seenMapIds.add(mapId);
      maps.push(entry);
    });
  });
  return {
    format: SHARE_BUNDLE_FORMAT,
    version: SHARE_BUNDLE_VERSION,
    exported_at: exportedAtSeconds,
    maps,
  };
}

function entryHasImage(entry) {
  return Boolean(entry && entry.image && typeof entry.image.base64 === "string" && entry.image.base64);
}

/**
 * Copy of `bundle` without embedded images. Calibration (`transform_json`, bounds), POIs
 * and the path graph are kept; each stripped entry is marked `image_omitted: true`.
 */
export function stripBundleImages(bundle) {
  return {
    ...bundle,
    maps: ((bundle && bundle.maps) || []).map((entry) =>
      entryHasImage(entry) ? { ...entry, image: null, image_omitted: true } : { ...entry },
    ),
  };
}

/**
 * Text to put on the clipboard: the full bundle, or the image-free one when
 * `forceCompact` is set or the full text exceeds `thresholdBytes`.
 * Returns `{ text, compacted, byteLength, fullByteLength }`.
 */
export function prepareClipboardPayload(
  bundle,
  {
    forceCompact = false,
    thresholdBytes = CLIPBOARD_COMPACT_THRESHOLD_BYTES,
    maxBytes = Infinity,
  } = {},
) {
  const fullText = JSON.stringify(bundle);
  const fullByteLength = utf8ByteLength(fullText);
  const hasImages = ((bundle && bundle.maps) || []).some(entryHasImage);
  const shouldCompact = hasImages && (forceCompact || fullByteLength > thresholdBytes);
  let text = fullText;
  let byteLength = fullByteLength;
  if (shouldCompact) {
    text = JSON.stringify(stripBundleImages(bundle));
    byteLength = utf8ByteLength(text);
  }
  // `tooLarge`: even the light copy exceeds what this clipboard can carry (`maxBytes`).
  return { text, compacted: shouldCompact, byteLength, fullByteLength, tooLarge: byteLength > maxBytes };
}

/** Counts for the export/import dialog. */
export function summarizeShareBundle(bundle) {
  const entries = (bundle && bundle.maps) || [];
  return entries.reduce(
    (summary, entry) => {
      const counts = (entry && entry.counts) || {};
      const nodes = Array.isArray(entry && entry.nodes) ? entry.nodes : [];
      const countLabel = (label) =>
        nodes.filter((node) => Array.isArray(node.labels) && node.labels.includes(label)).length;
      summary.maps += 1;
      summary.pois += Number.isFinite(counts.pois) ? counts.pois : countLabel("POI");
      summary.junctions += Number.isFinite(counts.junctions) ? counts.junctions : countLabel("Junction");
      summary.relationships += Array.isArray(entry && entry.relationships)
        ? entry.relationships.length
        : counts.relationships || 0;
      if (entryHasImage(entry)) summary.images += 1;
      return summary;
    },
    { maps: 0, pois: 0, junctions: 0, relationships: 0, images: 0 },
  );
}

/**
 * Parse pasted or loaded text into a bundle. Accepts a full bundle or a single
 * `{ map, nodes, relationships }` entry. Throws an `Error` with a user-facing message.
 */
export function parseShareBundleText(text) {
  const trimmed = String(text || "").trim();
  if (!trimmed) throw new Error("Nothing to import — the text is empty");
  let parsed;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    throw new Error("Not valid JSON — paste the whole .trailgraph.json text");
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Not a TrailGraph share bundle");
  }
  if (parsed.format && parsed.format !== SHARE_BUNDLE_FORMAT) {
    throw new Error("Unsupported bundle format: " + parsed.format);
  }
  const maps = Array.isArray(parsed.maps) ? parsed.maps : parsed.map ? [parsed] : null;
  if (!maps) throw new Error("Not a TrailGraph share bundle (no maps)");
  const validMaps = maps.filter(
    (entry) => entry && entry.map && typeof entry.map.id === "string" && entry.map.id,
  );
  if (!validMaps.length) throw new Error("The bundle contains no maps");
  return {
    format: SHARE_BUNDLE_FORMAT,
    version: Number.isFinite(parsed.version) ? parsed.version : SHARE_BUNDLE_VERSION,
    exported_at: parsed.exported_at || null,
    maps: validMaps,
  };
}

function slugify(text) {
  return String(text || "")
    .normalize("NFKD")
    .replace(/[^\w\s-]/g, "")
    .trim()
    .replace(/[\s_]+/g, "-")
    .toLowerCase()
    .slice(0, 40);
}

/** `trailgraph-gyoda-park-20261208.trailgraph.json` / `trailgraph-3-maps-20261208…`. */
export function buildShareFileName(bundle, date = new Date()) {
  const entries = (bundle && bundle.maps) || [];
  const datePart =
    date.getFullYear().toString() +
    String(date.getMonth() + 1).padStart(2, "0") +
    String(date.getDate()).padStart(2, "0");
  let namePart = entries.length === 1 ? slugify(entries[0].map && entries[0].map.name) : "";
  if (!namePart) namePart = entries.length === 1 ? "map" : entries.length + "-maps";
  return "trailgraph-" + namePart + "-" + datePart + SHARE_FILE_EXTENSION;
}

/** MIME type and endpoint of the whole-database export (`GET /api/database/export`). */
export const DATABASE_FILE_MIME_TYPE = "application/octet-stream";
export const DATABASE_EXPORT_PATH = "/api/database/export";
/** Endpoint that merges the maps of an uploaded `.rl` file (`POST /api/database/import`). */
export const DATABASE_IMPORT_PATH = "/api/database/import";
/** How many leading bytes of a chosen file `isDatabaseFile` looks at. */
export const FILE_SNIFF_BYTE_COUNT = 64;

const UTF8_BYTE_ORDER_MARK = [0xef, 0xbb, 0xbf];
const JSON_WHITESPACE_BYTES = new Set([0x20, 0x09, 0x0a, 0x0d]);
const JSON_OPENING_BYTES = new Set([0x7b, 0x5b]); // `{` and `[`

/**
 * True when a chosen file is a RelateDB `.rl` database rather than a `.trailgraph.json` bundle:
 * its name ends in `.rl`, or it does not start like JSON text (a phone's file picker or a
 * messaging app may rename the file). `leadingBytes` is a `Uint8Array` of its first bytes.
 */
export function isDatabaseFile(fileName, leadingBytes) {
  if (/\.rl$/i.test(String(fileName || "").trim())) return true;
  const bytes = leadingBytes || new Uint8Array(0);
  let index = UTF8_BYTE_ORDER_MARK.every((byte, offset) => bytes[offset] === byte) ? UTF8_BYTE_ORDER_MARK.length : 0;
  while (index < bytes.length && JSON_WHITESPACE_BYTES.has(bytes[index])) index += 1;
  // An empty or blank file goes to the JSON import, which explains that it is empty.
  if (index >= bytes.length) return false;
  return !JSON_OPENING_BYTES.has(bytes[index]);
}

/** `trailgraph-20261208-1530.rl`: the whole RelateDB bundle, stamped with local date and time. */
export function buildDatabaseFileName(date = new Date()) {
  const twoDigits = (value) => String(value).padStart(2, "0");
  return (
    "trailgraph-" +
    date.getFullYear() +
    twoDigits(date.getMonth() + 1) +
    twoDigits(date.getDate()) +
    "-" +
    twoDigits(date.getHours()) +
    twoDigits(date.getMinutes()) +
    ".rl"
  );
}

/** Toast text for a `POST /api/maps/import` response. */
export function describeImportResult(importResponse) {
  const totals = (importResponse && importResponse.totals) || {};
  const plural = (count, word) => count + " " + word + (count === 1 ? "" : "s");
  const parts = [];
  if (totals.maps_added) parts.push(plural(totals.maps_added, "new map"));
  if (totals.maps_merged) parts.push(plural(totals.maps_merged, "map") + " merged");
  parts.push(plural(totals.pois_added || 0, "POI"));
  const pathCount = (totals.junctions_added || 0) + (totals.relationships_added || 0);
  parts.push(plural(pathCount, "path element"));
  let text = "Imported " + parts.join(" · ");
  if (totals.nodes_kept) text += " · " + totals.nodes_kept + " local kept";
  return text;
}

/** Status line for an import response: the result, the first skipped map and any note. */
export function describeImportOutcome(importResponse) {
  const errors = (importResponse && importResponse.errors) || [];
  const notes = (importResponse && importResponse.notes) || [];
  let text = describeImportResult(importResponse);
  if (errors.length) text += " · " + errors.length + " skipped: " + errors[0];
  if (notes.length) text += " · " + notes[0];
  return text;
}

/** Local map ids from an import response, in bundle order. */
export function importedMapIds(importResponse) {
  return ((importResponse && importResponse.imported) || [])
    .map((summary) => summary && summary.map_id)
    .filter((mapId) => typeof mapId === "string" && mapId);
}
