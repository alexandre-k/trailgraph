import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  BUILT_IN_PRESET_ID,
  VLM_PROVIDER_PRESETS,
  activeVlmProfile,
  buildVlmRequestOverrides,
  describeVlmChoice,
  emptyVlmSettings,
  filterVisionModels,
  modelsUrlFor,
  parseModelList,
  parseVlmSettings,
  resolveOwnVlmEndpoint,
  selectVlmPreset,
  serializeVlmSettings,
  updateActiveVlmProfile,
} from "../vlm-settings.js";

describe("bring-your-own-key model settings", () => {
  it("starts on the built-in model, which sends nothing extra", () => {
    const settings = parseVlmSettings(null);
    assert.equal(settings.presetId, BUILT_IN_PRESET_ID);
    assert.equal(resolveOwnVlmEndpoint(settings), null);
    assert.deepEqual(buildVlmRequestOverrides(resolveOwnVlmEndpoint(settings)), {});
    assert.equal(describeVlmChoice(settings), "Built-in model");
    assert.deepEqual(parseVlmSettings("{not json"), emptyVlmSettings());
  });

  it("keeps each provider's model and key when switching back and forth", () => {
    let settings = selectVlmPreset(emptyVlmSettings(), "openrouter");
    settings = updateActiveVlmProfile(settings, { model: " some-org/vision-model ", apiKey: "sk-or-1" });
    settings = selectVlmPreset(settings, "ollama");
    settings = updateActiveVlmProfile(settings, { model: "llava" });
    settings = selectVlmPreset(settings, "openrouter");
    const restored = parseVlmSettings(serializeVlmSettings(settings));
    assert.deepEqual(resolveOwnVlmEndpoint(restored), {
      url: "https://openrouter.ai/api/v1/chat/completions",
      model: "some-org/vision-model",
      apiKey: "sk-or-1",
      label: "OpenRouter",
    });
    assert.equal(describeVlmChoice(restored), "OpenRouter · some-org/vision-model");
    const ollama = resolveOwnVlmEndpoint(selectVlmPreset(restored, "ollama"));
    assert.equal(ollama.url, "http://localhost:11434/v1/chat/completions");
    assert.equal(ollama.model, "llava");
    assert.equal(ollama.apiKey, "");
  });

  it("explains what is missing instead of using another model", () => {
    const openai = selectVlmPreset(emptyVlmSettings(), "openai");
    assert.match(resolveOwnVlmEndpoint(openai).error, /model name for OpenAI/);
    assert.match(resolveOwnVlmEndpoint(updateActiveVlmProfile(openai, { model: "vision-1" })).error, /OpenAI needs your API key/);
    const custom = selectVlmPreset(emptyVlmSettings(), "custom");
    assert.match(resolveOwnVlmEndpoint(custom).error, /type the URL/);
    assert.match(resolveOwnVlmEndpoint(updateActiveVlmProfile(custom, { url: "ftp://x", model: "m" })).error, /http:\/\/ or https:\/\//);
    // An error is never sent to the server as an override.
    assert.deepEqual(buildVlmRequestOverrides(resolveOwnVlmEndpoint(openai)), {});
  });

  it("accepts a server root or /v1 base and sends the backend fields", () => {
    let settings = selectVlmPreset(emptyVlmSettings(), "custom");
    settings = updateActiveVlmProfile(settings, { url: "192.168.1.20:8080/v1", model: "qwen-vl" });
    const ownEndpoint = resolveOwnVlmEndpoint(settings);
    assert.equal(ownEndpoint.url, "http://192.168.1.20:8080/v1/chat/completions");
    assert.deepEqual(buildVlmRequestOverrides(ownEndpoint), {
      vlm_url: "http://192.168.1.20:8080/v1/chat/completions",
      vlm_model: "qwen-vl",
    });
    const withKey = updateActiveVlmProfile(settings, { apiKey: "secret" });
    assert.equal(buildVlmRequestOverrides(resolveOwnVlmEndpoint(withKey)).api_key, "secret");
  });

  it("stores no URL equal to the preset's own and ignores edits to the built-in model", () => {
    let settings = selectVlmPreset(emptyVlmSettings(), "lmstudio");
    settings = updateActiveVlmProfile(settings, { url: "http://localhost:1234/v1/chat/completions" });
    assert.equal(settings.profiles.lmstudio.url, "");
    settings = updateActiveVlmProfile(settings, { url: "http://studio.lan:1234" });
    assert.equal(activeVlmProfile(settings).url, "http://studio.lan:1234");
    const builtIn = emptyVlmSettings();
    assert.equal(updateActiveVlmProfile(builtIn, { model: "x" }), builtIn);
    assert.deepEqual(parseVlmSettings(JSON.stringify({ presetId: "nope", profiles: { nope: { model: "x" } } })), emptyVlmSettings());
  });

  it("lists models, and only vision models when the provider says which", () => {
    assert.equal(modelsUrlFor("https://openrouter.ai/api/v1/chat/completions"), "https://openrouter.ai/api/v1/models");
    assert.equal(modelsUrlFor("http://localhost:11434"), "http://localhost:11434/v1/models");
    assert.equal(modelsUrlFor(""), "");
    assert.deepEqual(parseModelList({ data: [{ id: "b" }, { id: "a" }, { id: "a" }, {}] }), ["a", "b"]);
    assert.deepEqual(parseModelList({ models: [{ name: "llava:13b" }] }), ["llava:13b"]);
    assert.deepEqual(parseModelList(null), []);
    const openRouterReply = {
      data: [
        { id: "text/only", architecture: { input_modalities: ["text"] } },
        { id: "sees/images", architecture: { input_modalities: ["text", "image"] } },
        { id: "older/format", architecture: { modality: "text+image->text" } },
      ],
    };
    assert.deepEqual(filterVisionModels(openRouterReply), ["older/format", "sees/images"]);
    assert.deepEqual(filterVisionModels({ data: [{ id: "gpt-x" }, { id: "llava" }] }), ["gpt-x", "llava"]);
  });

  it("offers the usual providers once each", () => {
    const presetIds = VLM_PROVIDER_PRESETS.map((preset) => preset.id);
    assert.deepEqual(presetIds, ["built_in", "openrouter", "openai", "ollama", "lmstudio", "llamacpp", "custom"]);
    assert.equal(new Set(presetIds).size, presetIds.length);
  });
});
