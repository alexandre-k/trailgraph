import { before, describe, it } from "node:test";
import assert from "node:assert/strict";

/** Just enough of an element for the picker: value, text, class list, children, handlers. */
function createFakeElement(id = "") {
  const classNames = new Set(id === "vlm-own-fields" ? ["hidden"] : []);
  return {
    id,
    value: "",
    textContent: "",
    placeholder: "",
    children: [],
    onchange: null,
    onclick: null,
    classList: {
      contains: (name) => classNames.has(name),
      toggle: (name, force) => (force ? classNames.add(name) : classNames.delete(name)),
    },
    replaceChildren(...children) {
      this.children = children;
    },
  };
}

const elements = new Map();
const savedItems = new Map();
let picker;

before(async () => {
  globalThis.document = {
    getElementById: (id) => {
      if (!elements.has(id)) elements.set(id, createFakeElement(id));
      return elements.get(id);
    },
    createElement: () => createFakeElement(),
  };
  globalThis.window = {
    location: { origin: "http://localhost:3000" },
    localStorage: {
      getItem: (key) => (savedItems.has(key) ? savedItems.get(key) : null),
      setItem: (key, value) => savedItems.set(key, String(value)),
      removeItem: (key) => savedItems.delete(key),
    },
  };
  picker = await import("../vlm-model-picker.js");
});

const byId = (id) => globalThis.document.getElementById(id);
const change = (id, value) => {
  byId(id).value = value;
  byId(id).onchange();
};

describe("Vision model picker", () => {
  it("starts on the built-in model with the own-model fields hidden", () => {
    picker.initVlmModelPicker();
    assert.equal(byId("vlm-provider-select").children.length, 7);
    assert.equal(byId("vlm-provider-select").value, "built_in");
    assert.equal(byId("vlm-own-fields").classList.contains("hidden"), true);
    assert.equal(byId("vlm-model-summary").textContent, "Model: Built-in model");
    assert.match(byId("vlm-model-hint").textContent, /TrailGraph server/);
  });

  it("saves a provider's model and key and brings them back after a switch", () => {
    change("vlm-provider-select", "openrouter");
    assert.equal(byId("vlm-own-fields").classList.contains("hidden"), false);
    assert.equal(byId("vlm-own-key-input").placeholder, "API key (required)");
    assert.equal(byId("vlm-url-input").value, "https://openrouter.ai/api/v1/chat/completions");
    change("vlm-model-input", "some-org/vision-model");
    change("vlm-own-key-input", "sk-or-test");
    assert.equal(byId("vlm-model-summary").textContent, "Model: OpenRouter · some-org/vision-model");
    const saved = JSON.parse(savedItems.get("trailgraph_vlm_settings_v1"));
    assert.deepEqual(saved.profiles.openrouter, { url: "", model: "some-org/vision-model", apiKey: "sk-or-test" });

    change("vlm-provider-select", "ollama");
    assert.equal(byId("vlm-model-input").value, "");
    assert.equal(byId("vlm-own-key-input").value, "");
    assert.match(byId("vlm-model-hint").textContent, /Ollama on the TrailGraph server/);
    change("vlm-provider-select", "openrouter");
    assert.equal(byId("vlm-model-input").value, "some-org/vision-model");
    assert.equal(byId("vlm-own-key-input").value, "sk-or-test");
  });

  it("loads the provider's vision models with the saved key", async () => {
    let requested = null;
    globalThis.fetch = async (url, options) => {
      requested = { url, authorization: options.headers && options.headers.Authorization };
      const body = JSON.stringify({
        data: [
          { id: "text/only", architecture: { input_modalities: ["text"] } },
          { id: "sees/images", architecture: { input_modalities: ["text", "image"] } },
        ],
      });
      return { status: 200, text: async () => body };
    };
    await byId("btn-load-vlm-models").onclick();
    assert.deepEqual(requested, { url: "https://openrouter.ai/api/v1/models", authorization: "Bearer sk-or-test" });
    assert.deepEqual(byId("vlm-model-options").children.map((option) => option.value), ["sees/images"]);
    assert.match(byId("vlm-model-list-message").textContent, /^1 model reads images/);

    globalThis.fetch = async () => ({ status: 401, text: async () => "bad key" });
    await byId("btn-load-vlm-models").onclick();
    assert.match(byId("vlm-model-list-message").textContent, /Could not list models: HTTP 401: bad key/);
  });
});
