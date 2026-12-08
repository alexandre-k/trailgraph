import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { createPixelToGpsTransform } from "../coord-math.js";
import {
  buildDirectVlmPrompt,
  buildDirectVlmRequestBody,
  extractChatCompletionText,
  normalizeDirectVlmPlan,
  normalizeGridPoint,
  parseVlmJsonReply,
  projectDirectVlmPlan,
} from "../vlm-direct.js";

describe("Standalone llama-server transposition", () => {
  it("asks only for the enabled stages", () => {
    assert.equal(buildDirectVlmPrompt({ pois: false, paths: false }), null);
    const poisOnly = buildDirectVlmPrompt({ pois: true, paths: false });
    assert.match(poisOnly, /"pois"/);
    assert.doesNotMatch(poisOnly, /"paths"/);
    const both = buildDirectVlmPrompt({ pois: true, paths: true });
    assert.match(both, /"pois".*"paths"/s);
    assert.match(both, /0-1000 grid/);
  });

  it("builds an OpenAI-compatible multimodal request", () => {
    const body = buildDirectVlmRequestBody({ model: "gemma", prompt: "read", imageDataUrl: "data:image/jpeg;base64,AA" });
    assert.equal(body.model, "gemma");
    assert.equal(body.stream, false);
    assert.deepEqual(body.messages[0].content[1], { type: "image_url", image_url: { url: "data:image/jpeg;base64,AA" } });
  });

  it("reads assistant text as a string or as parts", () => {
    assert.equal(extractChatCompletionText({ choices: [{ message: { content: "{}" } }] }), "{}");
    assert.equal(
      extractChatCompletionText({ choices: [{ message: { content: [{ type: "text", text: "{\"a\"" }, { type: "text", text: ":1}" }] } }] }),
      '{"a":1}',
    );
    assert.equal(extractChatCompletionText({}), "");
  });

  it("parses fenced replies and repairs a reply cut off by max_tokens", () => {
    assert.deepEqual(parseVlmJsonReply('```json\n{"pois":[]}\n```'), { pois: [] });
    const truncated = '{"pois":[{"name":"North Gate","x":100,"y":200},{"name":"Pond","x":5';
    assert.deepEqual(parseVlmJsonReply(truncated), { pois: [{ name: "North Gate", x: 100, y: 200 }] });
    const truncatedPaths = '{"paths":[{"kind":"road","points":[[0,0],[10,10]]},{"kind":"trail","points":[[1,1],[2';
    assert.deepEqual(parseVlmJsonReply(truncatedPaths), {
      paths: [{ kind: "road", points: [[0, 0], [10, 10]] }, { kind: "trail", points: [[1, 1]] }],
    });
    assert.equal(parseVlmJsonReply("I cannot read this map."), null);
  });

  it("normalizes grid and unit coordinates", () => {
    assert.deepEqual(normalizeGridPoint(500, 250), [0.5, 0.25]);
    assert.deepEqual(normalizeGridPoint(0.5, 0.25), [0.5, 0.25]);
    assert.deepEqual(normalizeGridPoint(1, 1), [0.001, 0.001]);
    assert.equal(normalizeGridPoint(1200, 10), null);
    assert.equal(normalizeGridPoint("x", 10), null);
  });

  it("keeps usable POIs and paths only", () => {
    const plan = normalizeDirectVlmPlan({
      pois: [
        { name: "行田公園", name_en: "Gyoda Park", category: "PARK", x: 170, y: 305 },
        { name: "Mystery", category: "volcano", coords: [10, 20] },
        { name: "", x: 1, y: 1 },
        { name: "Off map", x: 1500, y: 10 },
      ],
      paths: [
        { kind: "road", points: [[0, 0], [1000, 1000]] },
        { kind: "canal", points: [{ x: 10, y: 10 }, { x: 20, y: 20 }] },
        { kind: "trail", points: [[5, 5]] },
      ],
    });
    assert.deepEqual(plan.pois.map((poi) => [poi.name, poi.nameEn, poi.category]), [
      ["行田公園", "Gyoda Park", "park"],
      ["Mystery", "", "landmark"],
    ]);
    assert.deepEqual(plan.paths.map((path) => path.kind), ["road", "path"]);
  });

  it("projects UV through the two calibration anchors", () => {
    const transform = createPixelToGpsTransform([0, 0], [35.7, 139.9], [1000, 0], [35.7, 139.91]);
    const projected = projectDirectVlmPlan(
      { pois: [{ name: "Mid", nameEn: "", category: "pin", uv: [0.5, 0] }], paths: [{ kind: "road", uvPoints: [[0, 0], [1, 0]] }] },
      transform,
      1000,
      500,
    );
    assert.ok(Math.abs(projected.pois[0].latLng[0] - 35.7) < 1e-9);
    assert.ok(Math.abs(projected.pois[0].latLng[1] - 139.905) < 1e-9);
    assert.ok(Math.abs(projected.paths[0].latLngs[1][1] - 139.91) < 1e-9);
  });
});
