/**
 * Transpose → Vision model: pick the built-in model or your own (OpenRouter, OpenAI, Ollama,
 * LM Studio, llama.cpp or any OpenAI-compatible URL) with your own key. Each provider keeps its
 * own URL, model and key in this browser (`vlm-settings.js`), so switching is one tap and nothing
 * has to be typed again. `Load models` lists the provider's models (`GET …/models`) to pick from.
 */

import { $ } from "./state.js";
import { getVlmSettings, isBrowserStorageMode, storeVlmSettings } from "./endpoints.js";
import { isNativeApp, sendHttpRequest } from "./http-client.js";
import {
  BUILT_IN_PRESET_ID,
  CUSTOM_PRESET_ID,
  VLM_PROVIDER_PRESETS,
  activeVlmProfile,
  describeVlmChoice,
  filterVisionModels,
  modelsUrlFor,
  selectVlmPreset,
  updateActiveVlmProfile,
} from "./vlm-settings.js";

const MODEL_LIST_TIMEOUT_MS = 20000;

function builtInHint() {
  if (isBrowserStorageMode()) return "This site's model, paid from the prepaid key below.";
  if (isNativeApp()) return "The model this app was built with.";
  return "The model this TrailGraph server is set up with (VLM_URL on the server).";
}

function ownModelHint(preset) {
  const where = isBrowserStorageMode() || isNativeApp() ? "this device" : "the TrailGraph server";
  const keyNote = "Your key stays in this browser and is sent only with your scans.";
  if (preset.url.startsWith("http://localhost")) {
    return preset.label + " on " + where + " (change the URL for another machine). " + keyNote;
  }
  if (preset.id === CUSTOM_PRESET_ID) return "Any server with an OpenAI-style /v1/chat/completions. " + keyNote;
  return "Pick a model that reads images. " + keyNote;
}

function setHidden(element, hidden) {
  if (!element) return;
  element.classList.toggle("hidden", hidden);
  element.classList.toggle("flex", !hidden);
}

/** Show the active preset's saved fields and the matching hints. */
function renderPicker() {
  const settings = getVlmSettings();
  const { preset, url, model, apiKey } = activeVlmProfile(settings);
  const isBuiltIn = preset.id === BUILT_IN_PRESET_ID;
  const select = $("vlm-provider-select");
  if (select) select.value = preset.id;
  setHidden($("vlm-own-fields"), isBuiltIn);
  if ($("vlm-url-input")) $("vlm-url-input").value = isBuiltIn ? "" : url;
  if ($("vlm-model-input")) $("vlm-model-input").value = model;
  if ($("vlm-own-key-input")) {
    $("vlm-own-key-input").value = apiKey;
    $("vlm-own-key-input").placeholder = preset.keyRequired ? "API key (required)" : "API key (if your server needs one)";
  }
  if ($("vlm-model-hint")) $("vlm-model-hint").textContent = isBuiltIn ? builtInHint() : ownModelHint(preset);
  // The site's prepaid key is only for the site's own model.
  if (isBrowserStorageMode()) setHidden($("vlm-key-row"), !isBuiltIn);
  if ($("vlm-model-summary")) $("vlm-model-summary").textContent = "Model: " + describeVlmChoice(settings);
  if ($("vlm-model-list-message")) $("vlm-model-list-message").textContent = "";
}

function saveField(field, value) {
  storeVlmSettings(updateActiveVlmProfile(getVlmSettings(), { [field]: value }));
  if ($("vlm-model-summary")) $("vlm-model-summary").textContent = "Model: " + describeVlmChoice(getVlmSettings());
}

/** `GET …/models` of the chosen provider into the model suggestions. */
async function loadModelList() {
  const message = $("vlm-model-list-message");
  const options = $("vlm-model-options");
  const { preset, url, apiKey } = activeVlmProfile(getVlmSettings());
  const modelsUrl = modelsUrlFor(url);
  if (!modelsUrl) {
    if (message) message.textContent = "Type the " + preset.label + " URL first";
    return;
  }
  if (message) message.textContent = "Loading models from " + modelsUrl + "…";
  try {
    const reply = await sendHttpRequest({
      url: modelsUrl,
      timeoutMs: MODEL_LIST_TIMEOUT_MS,
      headers: apiKey ? { Authorization: "Bearer " + apiKey } : {},
    });
    if (!reply.ok) throw new Error("HTTP " + reply.status + (reply.text ? ": " + reply.text.slice(0, 120) : ""));
    const modelIds = filterVisionModels(reply.json);
    if (options) {
      options.replaceChildren(
        ...modelIds.map((modelId) => {
          const option = document.createElement("option");
          option.value = modelId;
          return option;
        }),
      );
    }
    if (message) {
      message.textContent = modelIds.length
        ? modelIds.length === 1
          ? "1 model reads images: pick it in the model field"
          : modelIds.length + " models read images: pick one in the model field"
        : "no models listed by " + preset.label;
    }
  } catch (loadError) {
    if (message) message.textContent = "Could not list models: " + ((loadError && loadError.message) || loadError) + " · you can still type a model name";
  }
}

/** Fill the provider list and wire the fields (Transpose → Step 3). */
export function initVlmModelPicker() {
  const select = $("vlm-provider-select");
  if (!select) return;
  select.replaceChildren(
    ...VLM_PROVIDER_PRESETS.map((preset) => {
      const option = document.createElement("option");
      option.value = preset.id;
      option.textContent = preset.label;
      return option;
    }),
  );
  select.onchange = () => {
    storeVlmSettings(selectVlmPreset(getVlmSettings(), select.value));
    if ($("vlm-model-options")) $("vlm-model-options").replaceChildren();
    renderPicker();
  };
  const fieldInputs = [
    ["vlm-url-input", "url"],
    ["vlm-model-input", "model"],
    ["vlm-own-key-input", "apiKey"],
  ];
  for (const [inputId, field] of fieldInputs) {
    const input = $(inputId);
    if (input) input.onchange = () => saveField(field, input.value);
  }
  const loadButton = $("btn-load-vlm-models");
  if (loadButton) loadButton.onclick = () => loadModelList();
  renderPicker();
}
