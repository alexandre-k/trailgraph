/**
 * Transpose-time VLM stage selection (`use_vlm_pois` / `use_vlm_paths` on `POST /api/maps`).
 * Pure: storage access is injected so it runs under `node --test`.
 */

export const VLM_STAGES_STORAGE_KEY = "trailgraph_vlm_stages_v1";

export const DEFAULT_VLM_STAGES = Object.freeze({ pois: true, paths: true });

/** `{ pois, paths }` with booleans, defaulting each missing stage to on. */
export function normalizeVlmStages(rawStages) {
  const stages = rawStages && typeof rawStages === "object" ? rawStages : {};
  return {
    pois: typeof stages.pois === "boolean" ? stages.pois : DEFAULT_VLM_STAGES.pois,
    paths: typeof stages.paths === "boolean" ? stages.paths : DEFAULT_VLM_STAGES.paths,
  };
}

export function loadVlmStages(storage) {
  try {
    const raw = storage && storage.getItem(VLM_STAGES_STORAGE_KEY);
    return normalizeVlmStages(raw ? JSON.parse(raw) : null);
  } catch {
    return normalizeVlmStages(null);
  }
}

export function saveVlmStages(storage, stages) {
  try {
    if (storage) storage.setItem(VLM_STAGES_STORAGE_KEY, JSON.stringify(normalizeVlmStages(stages)));
  } catch {
    /* quota or private mode */
  }
}

/** Payload fields for the scan request. */
export function buildVlmStageFlags(stages) {
  const normalized = normalizeVlmStages(stages);
  return { use_vlm_pois: normalized.pois, use_vlm_paths: normalized.paths };
}

export function usesAnyVlmStage(stages) {
  const normalized = normalizeVlmStages(stages);
  return normalized.pois || normalized.paths;
}

/** Short description for the Transpose sheet and scan progress. */
export function describeVlmStages(stages) {
  const { pois, paths } = normalizeVlmStages(stages);
  if (pois && paths) return "VLM: POIs + paths";
  if (pois) return "VLM: POIs only · CV paths";
  if (paths) return "VLM: paths only · no POIs";
  return "No VLM · anchors + CV only (instant, no credit)";
}
