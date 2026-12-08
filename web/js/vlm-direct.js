/**
 * Pure helpers for standalone transposition against a direct `llama-server`
 * (OpenAI-compatible `/v1/chat/completions`), used when no TrailGraph backend is reachable.
 *
 * Coordinates follow the backend's convention (`src/plan.rs`): the VLM answers on a
 * `[0, 1000]` grid from the image's top-left corner, normalized here to `[0, 1]` UV, then
 * projected to GPS with the two-anchor transform (`createPixelToGpsTransform`).
 */

import { applyPixelToGpsTransform } from "./coord-math.js";
import { POI_CATEGORIES } from "./cypher-helpers.js";

/** Same budget as the backend's VLM client (`DEFAULT_VLM_TIMEOUT_SECONDS` = 240 s). */
export const DIRECT_VLM_TIMEOUT_MS = 240 * 1000;
export const DIRECT_VLM_TEMPERATURE = 0.1;
export const DIRECT_VLM_MAX_TOKENS = 4096;
const COORDINATE_GRID = 1000;
const MAX_PATHS = 24;
const MAX_POINTS_PER_PATH = 24;
export const DIRECT_PATH_KINDS = Object.freeze(["road", "trail", "walkway", "ski_run", "lift", "rail"]);

/** Prompt for the enabled stages (`{ pois, paths }`); `null` when neither is enabled. */
export function buildDirectVlmPrompt(vlmStages) {
  const wantsPois = Boolean(vlmStages && vlmStages.pois);
  const wantsPaths = Boolean(vlmStages && vlmStages.paths);
  if (!wantsPois && !wantsPaths) return null;
  const sections = [
    "You are reading a photographed or scanned map (trail, park, ski, station or town map).",
    "Coordinates: integers on a 0-1000 grid, x from the left edge, y from the top edge of the whole image.",
  ];
  const shape = [];
  if (wantsPois) {
    sections.push(
      "POIs: list every labelled place on the map, scanning from top-left to bottom-right. " +
        "For each give the label exactly as printed (name), an English name when the label is not English (name_en), " +
        "a category from: " +
        POI_CATEGORIES.join(", ") +
        ", and the centre of its symbol or label (x, y). Skip the title, legends, tables and the compass.",
    );
    shape.push('"pois":[{"name":"…","name_en":"…","category":"park","x":0,"y":0}]');
  }
  if (wantsPaths) {
    sections.push(
      "Paths: trace the main roads, trails and walkways people can follow (at most " +
        MAX_PATHS +
        " lines, " +
        MAX_POINTS_PER_PATH +
        " points each, following the drawn line). kind is one of: " +
        DIRECT_PATH_KINDS.join(", ") +
        ".",
    );
    shape.push('"paths":[{"kind":"road","points":[[0,0],[0,0]]}]');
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

function readPoiPoint(rawPoi) {
  if (Array.isArray(rawPoi.coords)) return normalizeGridPoint(rawPoi.coords[0], rawPoi.coords[1]);
  if (Array.isArray(rawPoi.point)) return normalizeGridPoint(rawPoi.point[0], rawPoi.point[1]);
  return normalizeGridPoint(rawPoi.x, rawPoi.y);
}

/**
 * Normalized standalone plan: `{ pois: [{ name, nameEn, category, uv }], paths: [{ kind, uvPoints }] }`.
 * Entries without a usable name or coordinates are dropped; unknown categories become `landmark`,
 * unknown path kinds `path`.
 */
export function normalizeDirectVlmPlan(planValue) {
  const plan = planValue && typeof planValue === "object" ? planValue : {};
  const pois = (Array.isArray(plan.pois) ? plan.pois : [])
    .map((rawPoi) => {
      if (!rawPoi || typeof rawPoi !== "object") return null;
      const name = String(rawPoi.name || rawPoi.name_en || "").trim();
      const uv = readPoiPoint(rawPoi);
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
  const paths = (Array.isArray(plan.paths) ? plan.paths : [])
    .map((rawPath) => {
      if (!rawPath || typeof rawPath !== "object") return null;
      const rawPoints = Array.isArray(rawPath.points) ? rawPath.points : [];
      const uvPoints = rawPoints
        .map((rawPoint) =>
          Array.isArray(rawPoint)
            ? normalizeGridPoint(rawPoint[0], rawPoint[1])
            : rawPoint && typeof rawPoint === "object"
              ? normalizeGridPoint(rawPoint.x, rawPoint.y)
              : null,
        )
        .filter(Boolean);
      if (uvPoints.length < 2) return null;
      const kind = String(rawPath.kind || "").trim().toLowerCase();
      return { kind: DIRECT_PATH_KINDS.includes(kind) ? kind : "path", uvPoints };
    })
    .filter(Boolean);
  return { pois, paths };
}

/** Project a normalized plan to GPS: POIs gain `latLng`, paths gain `latLngs`. */
export function projectDirectVlmPlan(plan, transform, imageWidth, imageHeight) {
  const toLatLng = (uv) => applyPixelToGpsTransform(transform, [uv[0] * imageWidth, uv[1] * imageHeight]);
  return {
    pois: plan.pois
      .map((poi) => ({ ...poi, latLng: toLatLng(poi.uv) }))
      .filter((poi) => poi.latLng && poi.latLng.every(Number.isFinite)),
    paths: plan.paths
      .map((path) => ({ ...path, latLngs: path.uvPoints.map(toLatLng).filter((latLng) => latLng && latLng.every(Number.isFinite)) }))
      .filter((path) => path.latLngs.length >= 2),
  };
}
