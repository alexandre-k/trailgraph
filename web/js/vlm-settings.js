/**
 * Bring-your-own-key model choice (pure: no DOM, no network). The person picks a provider preset
 * (OpenRouter, OpenAI, Ollama, LM Studio, llama.cpp, any OpenAI-compatible URL) or keeps the
 * built-in model of this server / app build. Each preset remembers its own URL, model and key, so
 * switching back and forth never loses a key or a model name.
 *
 * Saved in this browser only (`localStorage`, `VLM_SETTINGS_STORAGE_KEY`). A scan sent to a
 * TrailGraph server carries the choice as `vlm_url`, `vlm_model` and `api_key`
 * (`buildVlmRequestOverrides`); a scan on the device calls the chosen endpoint directly.
 */

import { normalizeVlmEndpointUrl } from "./endpoint-config.js";

export const VLM_SETTINGS_STORAGE_KEY = "trailgraph_vlm_settings_v1";
/** The preset that keeps the server's (or app build's, or site's) own model. */
export const BUILT_IN_PRESET_ID = "built_in";
export const CUSTOM_PRESET_ID = "custom";

/**
 * Provider presets. `url` is the chat completions URL (`""` = typed by the person); `keyRequired`
 * makes a scan stop with a message when no key is saved for it.
 */
export const VLM_PROVIDER_PRESETS = Object.freeze([
  Object.freeze({ id: BUILT_IN_PRESET_ID, label: "Built-in model", url: "", keyRequired: false }),
  Object.freeze({ id: "openrouter", label: "OpenRouter", url: "https://openrouter.ai/api/v1/chat/completions", keyRequired: true }),
  Object.freeze({ id: "openai", label: "OpenAI", url: "https://api.openai.com/v1/chat/completions", keyRequired: true }),
  Object.freeze({ id: "ollama", label: "Ollama", url: "http://localhost:11434/v1/chat/completions", keyRequired: false }),
  Object.freeze({ id: "lmstudio", label: "LM Studio", url: "http://localhost:1234/v1/chat/completions", keyRequired: false }),
  Object.freeze({ id: "llamacpp", label: "llama.cpp server", url: "http://localhost:8080/v1/chat/completions", keyRequired: false }),
  Object.freeze({ id: CUSTOM_PRESET_ID, label: "Other OpenAI-compatible", url: "", keyRequired: false }),
]);

/** The preset with `presetId`, or the built-in one for an unknown id. */
export function findVlmPreset(presetId) {
  return VLM_PROVIDER_PRESETS.find((preset) => preset.id === presetId) || VLM_PROVIDER_PRESETS[0];
}

function cleanText(value) {
  return typeof value === "string" ? value.trim() : "";
}

/** Settings with every field present: `{ presetId, profiles: { [presetId]: { url, model, apiKey } } }`. */
export function emptyVlmSettings() {
  return { presetId: BUILT_IN_PRESET_ID, profiles: {} };
}

/** Saved settings text → clean settings (unknown presets and fields dropped; bad JSON → empty). */
export function parseVlmSettings(savedText) {
  let saved;
  try {
    saved = JSON.parse(savedText || "null");
  } catch {
    saved = null;
  }
  const settings = emptyVlmSettings();
  if (!saved || typeof saved !== "object") return settings;
  settings.presetId = findVlmPreset(saved.presetId).id;
  const savedProfiles = saved.profiles && typeof saved.profiles === "object" ? saved.profiles : {};
  for (const preset of VLM_PROVIDER_PRESETS) {
    if (preset.id === BUILT_IN_PRESET_ID) continue;
    const profile = savedProfiles[preset.id];
    if (!profile || typeof profile !== "object") continue;
    settings.profiles[preset.id] = {
      url: cleanText(profile.url),
      model: cleanText(profile.model),
      apiKey: cleanText(profile.apiKey),
    };
  }
  return settings;
}

export function serializeVlmSettings(settings) {
  return JSON.stringify({ presetId: settings.presetId, profiles: settings.profiles });
}

/** The active preset's profile, with the preset's URL when none was typed. */
export function activeVlmProfile(settings) {
  const preset = findVlmPreset(settings.presetId);
  const profile = settings.profiles[preset.id] || {};
  return {
    preset,
    url: cleanText(profile.url) || preset.url,
    model: cleanText(profile.model),
    apiKey: cleanText(profile.apiKey),
  };
}

/** New settings with `presetId` active (its saved URL, model and key come back with it). */
export function selectVlmPreset(settings, presetId) {
  return { presetId: findVlmPreset(presetId).id, profiles: { ...settings.profiles } };
}

/** New settings with the active preset's `url`, `model` or `apiKey` changed (built-in: unchanged). */
export function updateActiveVlmProfile(settings, changes) {
  const preset = findVlmPreset(settings.presetId);
  if (preset.id === BUILT_IN_PRESET_ID) return settings;
  const current = settings.profiles[preset.id] || { url: "", model: "", apiKey: "" };
  const next = { ...current };
  for (const field of ["url", "model", "apiKey"]) {
    if (field in changes) next[field] = cleanText(changes[field]);
  }
  // A URL equal to the preset's own is not stored, so a fixed preset URL can change later.
  if (next.url === preset.url) next.url = "";
  return { presetId: preset.id, profiles: { ...settings.profiles, [preset.id]: next } };
}

/**
 * The person's own model for this scan: `null` with the built-in preset, else `{ url, model,
 * apiKey, label }` or `{ error }` (no URL, a bad URL, no model, or no key where one is needed).
 */
export function resolveOwnVlmEndpoint(settings) {
  const { preset, url, model, apiKey } = activeVlmProfile(settings);
  if (preset.id === BUILT_IN_PRESET_ID) return null;
  if (!url) return { error: "type the URL of your " + preset.label + " model (Transpose → Vision model)" };
  const normalized = normalizeVlmEndpointUrl(url);
  if (normalized.error) return { error: "Vision model URL: " + normalized.error };
  if (!model) return { error: "type or load a model name for " + preset.label + " (Transpose → Vision model)" };
  if (preset.keyRequired && !apiKey) return { error: preset.label + " needs your API key (Transpose → Vision model)" };
  return { url: normalized.url, model, apiKey, label: preset.label };
}

/** Fields of a backend scan or POI refresh request for the person's own model (`{}` for none). */
export function buildVlmRequestOverrides(ownEndpoint) {
  if (!ownEndpoint || ownEndpoint.error) return {};
  const overrides = { vlm_url: ownEndpoint.url, vlm_model: ownEndpoint.model };
  if (ownEndpoint.apiKey) overrides.api_key = ownEndpoint.apiKey;
  return overrides;
}

/** The `GET …/models` URL next to a chat completions URL (OpenAI, OpenRouter, Ollama, LM Studio, llama.cpp). */
export function modelsUrlFor(chatCompletionsUrl) {
  const normalized = normalizeVlmEndpointUrl(chatCompletionsUrl);
  if (normalized.error || !normalized.url) return "";
  return normalized.url.replace(/\/chat\/completions$/, "/models");
}

/** Model ids from a `/v1/models` reply (`{ data: [{ id }] }` or `{ models: [{ id | name }] }`), sorted. */
export function parseModelList(modelsJson) {
  const entries = (modelsJson && (Array.isArray(modelsJson.data) ? modelsJson.data : modelsJson.models)) || [];
  const ids = entries
    .map((entry) => (typeof entry === "string" ? entry : entry && (entry.id || entry.name)))
    .filter((id) => typeof id === "string" && id.trim())
    .map((id) => id.trim());
  return [...new Set(ids)].sort((left, right) => left.localeCompare(right));
}

/**
 * Model ids that accept images, when the reply says so (OpenRouter's `architecture.input_modalities`
 * or `architecture.modality` such as `text+image->text`); otherwise every id.
 */
export function filterVisionModels(modelsJson) {
  const entries = (modelsJson && Array.isArray(modelsJson.data) ? modelsJson.data : []).filter((entry) => entry && entry.id);
  const describesModalities = entries.some((entry) => entry.architecture && (entry.architecture.input_modalities || entry.architecture.modality));
  if (!describesModalities) return parseModelList(modelsJson);
  const vision = entries.filter((entry) => {
    const architecture = entry.architecture || {};
    if (Array.isArray(architecture.input_modalities)) return architecture.input_modalities.includes("image");
    return /image/.test(String(architecture.modality || "").split("->")[0]);
  });
  return parseModelList({ data: vision });
}

/** One line for the status: `Built-in model` or `OpenRouter · some/model`. */
export function describeVlmChoice(settings) {
  const { preset, model } = activeVlmProfile(settings);
  if (preset.id === BUILT_IN_PRESET_ID) return preset.label;
  return preset.label + (model ? " · " + model : " · no model chosen");
}
