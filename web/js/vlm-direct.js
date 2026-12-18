/**
 * Pure helpers for standalone transposition against a direct `llama-server`
 * (OpenAI-compatible `/v1/chat/completions`), used when no TrailGraph backend is reachable.
 *
 * Coordinates follow the backend's convention (`src/plan.rs`): the VLM answers on a
 * `[0, 1000]` grid from the image's top-left corner, normalized here to `[0, 1]` UV; the standalone
 * graph (`standalone-graph.js`) projects them to GPS with the two-anchor transform.
 */

import { POI_CATEGORIES } from "./cypher-helpers.js";

/** Same budget as the backend's VLM client (`DEFAULT_VLM_TIMEOUT_SECONDS` = 240 s). */
export const DIRECT_VLM_TIMEOUT_MS = 240 * 1000;
export const DIRECT_VLM_TEMPERATURE = 0.1;
export const DIRECT_VLM_MAX_TOKENS = 4096;
/** Reasoning switched off in every on-device VLM request, like the backend (`VLM_REASONING_EFFORT`). */
export const DIRECT_VLM_REASONING = Object.freeze({ effort: "none" });
const COORDINATE_GRID = 1000;
const MAX_PATHS = 24;
const MAX_POINTS_PER_PATH = 24;
export const DIRECT_PATH_KINDS = Object.freeze(["road", "trail", "walkway", "ski_run", "lift", "rail"]);
/** Longest side of the whole-map image sent to the VLM (`DEFAULT_VLM_IMAGE_MAX_SIDE` on the server). */
export const DIRECT_VLM_IMAGE_MAX_SIDE = 1280;
/** JPEG quality of that image. */
export const DIRECT_VLM_JPEG_QUALITY = 0.85;
/** Context kept around the map artwork when cropping (share of the longer side), as on the server. */
const VLM_CROP_MARGIN_FRACTION = 0.02;
/** Crop only when it removes at least this share of the image. */
const VLM_CROP_MIN_SAVING = 0.1;

/**
 * Where to cut the whole-map VLM image from a `imageWidth` × `imageHeight` source (`prepare_vlm_image`
 * in src/lib.rs): the park region's label bounds (`region` from the on-device analysis, in its own
 * pixel size) plus a 2 % margin when that leaves out at least 10 % of the image, then scaled down
 * to `maxSide`. Returns the source rectangle, the output size and `cropUv` (the kept box in UV of
 * the source) for `uncropDirectPlan`.
 */
export function planVlmImageCrop({ imageWidth, imageHeight, region = null, maxSide = DIRECT_VLM_IMAGE_MAX_SIDE }) {
  let cropUv = [0, 0, 1, 1];
  if (region && region.labelBounds && region.width > 0 && region.height > 0) {
    const [minX, minY, maxX, maxY] = region.labelBounds;
    const longerSide = Math.max(imageWidth, imageHeight);
    const marginU = (VLM_CROP_MARGIN_FRACTION * longerSide) / imageWidth;
    const marginV = (VLM_CROP_MARGIN_FRACTION * longerSide) / imageHeight;
    const candidate = [
      Math.max(0, minX / region.width - marginU),
      Math.max(0, minY / region.height - marginV),
      Math.min(1, maxX / region.width + marginU),
      Math.min(1, maxY / region.height + marginV),
    ];
    const keptShare = (candidate[2] - candidate[0]) * (candidate[3] - candidate[1]);
    if (candidate[2] > candidate[0] && candidate[3] > candidate[1] && keptShare <= 1 - VLM_CROP_MIN_SAVING) cropUv = candidate;
  }
  // Whole pixels, with a hair of tolerance so 0.82 × 1000 stays 820.
  const sourceX = Math.max(0, Math.floor(cropUv[0] * imageWidth + 1e-6));
  const sourceY = Math.max(0, Math.floor(cropUv[1] * imageHeight + 1e-6));
  const sourceWidth = Math.max(1, Math.min(imageWidth, Math.ceil(cropUv[2] * imageWidth - 1e-6)) - sourceX);
  const sourceHeight = Math.max(1, Math.min(imageHeight, Math.ceil(cropUv[3] * imageHeight - 1e-6)) - sourceY);
  const scale = Math.min(1, maxSide / Math.max(sourceWidth, sourceHeight));
  return {
    sourceX,
    sourceY,
    sourceWidth,
    sourceHeight,
    outputWidth: Math.max(1, Math.round(sourceWidth * scale)),
    outputHeight: Math.max(1, Math.round(sourceHeight * scale)),
    cropUv: [sourceX / imageWidth, sourceY / imageHeight, (sourceX + sourceWidth) / imageWidth, (sourceY + sourceHeight) / imageHeight],
  };
}

/** A normalized plan for the cropped image (`normalizeDirectVlmPlan`) → the same plan in UV of the whole image. */
export function uncropDirectPlan(plan, cropUv) {
  const [minU, minV, maxU, maxV] = cropUv;
  const toFullUv = (uv) => [minU + uv[0] * (maxU - minU), minV + uv[1] * (maxV - minV)];
  const mapBbox = plan.mapBbox
    ? (() => {
        const [boxMinU, boxMinV] = toFullUv([plan.mapBbox.minU, plan.mapBbox.minV]);
        const [boxMaxU, boxMaxV] = toFullUv([plan.mapBbox.maxU, plan.mapBbox.maxV]);
        return { minU: boxMinU, minV: boxMinV, maxU: boxMaxU, maxV: boxMaxV };
      })()
    : null;
  return {
    ...plan,
    pois: plan.pois.map((poi) => ({ ...poi, uv: toFullUv(poi.uv) })),
    paths: plan.paths.map((path) => ({ ...path, uvPoints: path.uvPoints.map(toFullUv) })),
    mapBbox,
  };
}

/**
 * Prompt for the enabled stages (`{ pois, paths }`); `null` when neither is enabled. Mirrors the
 * backend's rules (`poi_prompt_body!` in `src/plan.rs`): only text printed inside the drawn map
 * artwork, never the title banner, compass, legend or facility tables, never a guessed grid.
 * `map_bbox` (the artwork frame) is always requested: it masks POIs and paths when the photo is
 * not a park signboard the on-device region detector recognises.
 */
export function buildDirectVlmPrompt(vlmStages) {
  const wantsPois = Boolean(vlmStages && vlmStages.pois);
  const wantsPaths = Boolean(vlmStages && vlmStages.paths);
  if (!wantsPois && !wantsPaths) return null;
  const sections = [
    "You are reading a photographed or scanned map (trail, park, ski, station or town map).",
    "Coordinates: integers on a 0-1000 grid, x from the left edge, y from the top edge of the whole image ([0,0] top-left, [1000,1000] bottom-right).",
    "map_bbox: the frame of the drawn map artwork [xmin, ymin, xmax, ymax], excluding the title or header banner, legend box, facility summary tables, photos and the board or brochure margins.",
  ];
  const shape = ['"map_bbox":[0,0,1000,1000]'];
  if (wantsPois) {
    sections.push(
      "POIs: scan the drawn map artwork from top-left to bottom-right and list every named place whose label you can actually read inside the map " +
        "(landmarks, buildings, plazas, lawns, facilities, stations, stops, entrances, parking lots, toilets, numbered markers). " +
        "For each give the label exactly as printed (name), an English name when the label is not English (name_en), " +
        "a category from: " +
        POI_CATEGORIES.join(", ") +
        ", and the centre of the printed label or its symbol (x, y).",
      "Only use text printed inside the map artwork: skip the map's title or header banner (e.g. 県立行田公園 案内図, \"Guide Map\"), area and date notes, " +
        "the compass rose and scale bar, the legend box, and any facility summary table or list beside the map (e.g. 施設概要 with areas or counts); " +
        "ignore margin text outside the map frame. Never invent POIs and never fill a regular grid of guessed positions; leave out labels you cannot read.",
    );
    shape.push('"pois":[{"name":"…","name_en":"…","category":"park","x":0,"y":0}]');
  }
  if (wantsPaths) {
    sections.push(
      "Paths: trace the walkways, roads and trails people can follow inside the map artwork (at most " +
        MAX_PATHS +
        " lines, " +
        MAX_POINTS_PER_PATH +
        " points each, following the drawn line, joining lines where they meet). kind is one of: " +
        DIRECT_PATH_KINDS.join(", ") +
        ".",
    );
    shape.push('"paths":[{"kind":"walkway","points":[[0,0],[0,0]]}]');
  }
  sections.push("Reply with one JSON object only, no markdown: {" + shape.join(",") + "}");
  return sections.join("\n");
}

/** OpenAI-compatible multimodal chat body for llama-server. */
export function buildDirectVlmRequestBody({ model, prompt, imageDataUrl }) {
  return {
    model,
    temperature: DIRECT_VLM_TEMPERATURE,
    max_tokens: DIRECT_VLM_MAX_TOKENS,
    reasoning: { ...DIRECT_VLM_REASONING },
    stream: false,
    messages: [
      {
        role: "user",
        content: [
          { type: "text", text: prompt },
          { type: "image_url", image_url: { url: imageDataUrl } },
        ],
      },
    ],
  };
}

/** Assistant text from a chat completion (`content` as a string or as text parts), or `""`. */
export function extractChatCompletionText(completionJson) {
  const choice = completionJson && Array.isArray(completionJson.choices) ? completionJson.choices[0] : null;
  const content = choice && choice.message ? choice.message.content : null;
  if (typeof content === "string") return content;
  if (Array.isArray(content)) {
    return content
      .map((part) => (part && typeof part.text === "string" ? part.text : ""))
      .join("");
  }
  return "";
}

/**
 * Close a JSON object the model cut off (max_tokens): keep everything up to the last complete
 * value inside it and append the closers that were open there. `null` when nothing is usable.
 */
function repairTruncatedJson(jsonText) {
  const openStack = [];
  let insideString = false;
  let escaped = false;
  let lastSafeEnd = -1;
  let stackAtLastSafeEnd = [];
  for (let charIndex = 0; charIndex < jsonText.length; charIndex += 1) {
    const character = jsonText[charIndex];
    if (insideString) {
      if (escaped) escaped = false;
      else if (character === "\\") escaped = true;
      else if (character === '"') insideString = false;
      continue;
    }
    if (character === '"') insideString = true;
    else if (character === "{" || character === "[") openStack.push(character);
    else if (character === "}" || character === "]") {
      openStack.pop();
      lastSafeEnd = charIndex + 1;
      stackAtLastSafeEnd = openStack.slice();
    }
  }
  if (lastSafeEnd < 0) return null;
  const closers = stackAtLastSafeEnd
    .reverse()
    .map((opener) => (opener === "{" ? "}" : "]"))
    .join("");
  const candidate = jsonText.slice(0, lastSafeEnd).replace(/,\s*$/, "") + closers;
  try {
    return JSON.parse(candidate);
  } catch {
    return null;
  }
}

/** Parse the model's JSON reply: strips markdown fences and repairs a truncated tail. */
export function parseVlmJsonReply(replyText) {
  const text = String(replyText || "")
    .replace(/```(?:json)?/gi, "")
    .trim();
  const objectStart = text.indexOf("{");
  if (objectStart < 0) return null;
  const jsonText = text.slice(objectStart);
  const objectEnd = jsonText.lastIndexOf("}");
  if (objectEnd >= 0) {
    try {
      return JSON.parse(jsonText.slice(0, objectEnd + 1));
    } catch {
      /* fall through to the repair */
    }
  }
  return repairTruncatedJson(jsonText);
}

/** `[0, 1000]` grid (or already-unit `[0, 1]`) point → UV `[u, v]`, or `null` when invalid. */
export function normalizeGridPoint(rawX, rawY) {
  const x = Number(rawX);
  const y = Number(rawY);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  // Fractions such as 0.25 are already UV; integers (and anything above 1) are on the grid.
  const isUnitSpace = x <= 1 && y <= 1 && !(Number.isInteger(x) && Number.isInteger(y));
  const scale = isUnitSpace ? 1 : COORDINATE_GRID;
  const uv = [x / scale, y / scale];
  return uv.every((value) => value >= 0 && value <= 1) ? uv : null;
}

export const COORDINATE_SPACES = Object.freeze({ UNIT: "unit", GRID: "grid", PIXELS: "pixels" });

/**
 * One coordinate space for a whole reply (`detect_coord_space`): all points within `[0, 1]` →
 * unit floats; any point above 1000 with known image size → raw image pixels (some models answer
 * in the pixels of the image they were sent); otherwise the requested `[0, 1000]` grid. Mixing
 * spaces inside one reply is what put whole rows of POIs on the wrong place.
 */
export function detectCoordinateSpace(rawPoints, imageWidth, imageHeight) {
  const finitePoints = rawPoints.filter((point) => Number.isFinite(point[0]) && Number.isFinite(point[1]));
  if (!finitePoints.length) return COORDINATE_SPACES.GRID;
  if (finitePoints.every((point) => point[0] >= 0 && point[0] <= 1 && point[1] >= 0 && point[1] <= 1)) return COORDINATE_SPACES.UNIT;
  const exceedsGrid = finitePoints.some((point) => point[0] > COORDINATE_GRID || point[1] > COORDINATE_GRID);
  if (exceedsGrid && imageWidth > 1 && imageHeight > 1) return COORDINATE_SPACES.PIXELS;
  return COORDINATE_SPACES.GRID;
}

/** Raw point → UV in a detected space, `null` outside the image (`apply_coord_space`). */
export function applyCoordinateSpace(rawPoint, coordinateSpace, imageWidth, imageHeight) {
  const x = Number(rawPoint[0]);
  const y = Number(rawPoint[1]);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  let uv;
  if (coordinateSpace === COORDINATE_SPACES.UNIT) uv = [x, y];
  else if (coordinateSpace === COORDINATE_SPACES.PIXELS) uv = [x / imageWidth, y / imageHeight];
  else uv = [x / COORDINATE_GRID, y / COORDINATE_GRID];
  return uv.every((value) => value >= 0 && value <= 1) ? uv : null;
}

function readRawPoint(rawValue) {
  if (Array.isArray(rawValue)) return [Number(rawValue[0]), Number(rawValue[1])];
  if (rawValue && typeof rawValue === "object") return [Number(rawValue.x), Number(rawValue.y)];
  return null;
}

function readRawPoiPoint(rawPoi) {
  if (Array.isArray(rawPoi.coords)) return readRawPoint(rawPoi.coords);
  if (Array.isArray(rawPoi.point)) return readRawPoint(rawPoi.point);
  return [Number(rawPoi.x), Number(rawPoi.y)];
}

/** `map_bbox` `[xmin, ymin, xmax, ymax]` → UV box `{ minU, minV, maxU, maxV }` or `null`. */
function readMapBbox(rawBbox, coordinateSpace, imageWidth, imageHeight) {
  if (!Array.isArray(rawBbox) || rawBbox.length !== 4) return null;
  const topLeft = applyCoordinateSpace([rawBbox[0], rawBbox[1]], coordinateSpace, imageWidth, imageHeight);
  const bottomRight = applyCoordinateSpace([rawBbox[2], rawBbox[3]], coordinateSpace, imageWidth, imageHeight);
  if (!topLeft || !bottomRight) return null;
  const box = {
    minU: Math.min(topLeft[0], bottomRight[0]),
    minV: Math.min(topLeft[1], bottomRight[1]),
    maxU: Math.max(topLeft[0], bottomRight[0]),
    maxV: Math.max(topLeft[1], bottomRight[1]),
  };
  // A frame covering almost nothing (or the whole image) carries no information.
  const area = (box.maxU - box.minU) * (box.maxV - box.minV);
  return area >= 0.05 && area < 0.995 ? box : null;
}

/**
 * Normalized standalone plan: `{ pois: [{ name, nameEn, category, uv }], paths: [{ kind, uvPoints }],
 * mapBbox: { minU, minV, maxU, maxV } | null, coordinateSpace }`. One coordinate space is detected
 * for the whole reply (`imageWidth` / `imageHeight` of the image sent, for pixel replies). Entries
 * without a usable name or coordinates are dropped; unknown categories become `landmark`,
 * unknown path kinds `path`.
 */
export function normalizeDirectVlmPlan(planValue, imageWidth = 0, imageHeight = 0) {
  const plan = planValue && typeof planValue === "object" ? planValue : {};
  const rawPois = (Array.isArray(plan.pois) ? plan.pois : []).filter((rawPoi) => rawPoi && typeof rawPoi === "object");
  const rawPaths = (Array.isArray(plan.paths) ? plan.paths : []).filter((rawPath) => rawPath && typeof rawPath === "object");
  const allRawPoints = rawPois
    .map(readRawPoiPoint)
    .concat(...rawPaths.map((rawPath) => (Array.isArray(rawPath.points) ? rawPath.points.map(readRawPoint) : [])))
    .filter(Boolean);
  const coordinateSpace = detectCoordinateSpace(allRawPoints, imageWidth, imageHeight);
  const toUv = (rawPoint) => (rawPoint ? applyCoordinateSpace(rawPoint, coordinateSpace, imageWidth, imageHeight) : null);
  const pois = rawPois
    .map((rawPoi) => {
      const name = String(rawPoi.name || rawPoi.name_en || "").trim();
      const uv = toUv(readRawPoiPoint(rawPoi));
      if (!name || !uv) return null;
      const category = String(rawPoi.category || "").trim().toLowerCase();
      const nameEn = String(rawPoi.name_en || "").trim();
      return {
        name,
        nameEn: nameEn && nameEn !== name ? nameEn : "",
        category: POI_CATEGORIES.includes(category) ? category : "landmark",
        uv,
      };
    })
    .filter(Boolean);
  const paths = rawPaths
    .map((rawPath) => {
      const uvPoints = (Array.isArray(rawPath.points) ? rawPath.points : []).map((rawPoint) => toUv(readRawPoint(rawPoint))).filter(Boolean);
      if (uvPoints.length < 2) return null;
      const kind = String(rawPath.kind || "").trim().toLowerCase();
      return { kind: DIRECT_PATH_KINDS.includes(kind) ? kind : "path", uvPoints };
    })
    .filter(Boolean);
  return { pois, paths, mapBbox: readMapBbox(plan.map_bbox, coordinateSpace, imageWidth, imageHeight), coordinateSpace };
}
