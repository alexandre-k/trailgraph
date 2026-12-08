import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  BACKEND_URL_STORAGE_KEY,
  CONNECTION_TONES,
  DEFAULT_VLM_MODEL,
  TRANSPORT_FAILURE_KINDS,
  classifyTransportFailure,
  describeBackendVlmProblem,
  describeConnectionResult,
  extractModelIds,
  isPrivateNetworkHost,
  normalizeBackendUrl,
  normalizeVlmEndpointUrl,
  parseStoredVlmEndpoint,
  resolveBackendAssetUrl,
  resolveBackendRequestUrl,
  serializeVlmEndpoint,
  shouldUseNativeHttp,
} from "../endpoint-config.js";

describe("Server / VLM endpoint settings", () => {
  it("keeps the existing backend storage key", () => {
    assert.equal(BACKEND_URL_STORAGE_KEY, "tg_api");
  });

  it("normalizes backend URLs and rejects other schemes", () => {
    assert.deepEqual(normalizeBackendUrl("192.168.8.176:3000"), { url: "http://192.168.8.176:3000" });
    assert.deepEqual(normalizeBackendUrl(" https://192.168.8.176:3443/ "), { url: "https://192.168.8.176:3443" });
    assert.deepEqual(normalizeBackendUrl("http://host.local:3000/trailgraph/?x=1"), {
      url: "http://host.local:3000/trailgraph",
    });
    assert.deepEqual(normalizeBackendUrl(""), { url: "" });
    assert.match(normalizeBackendUrl("ftp://192.168.8.176").error, /http:\/\/ or https:\/\//);
  });

  it("accepts a llama-server root, /v1 base or full chat URL", () => {
    const expected = {
      url: "http://192.168.8.176:8080/v1/chat/completions",
      modelsUrl: "http://192.168.8.176:8080/v1/models",
    };
    assert.deepEqual(normalizeVlmEndpointUrl("http://192.168.8.176:8080"), expected);
    assert.deepEqual(normalizeVlmEndpointUrl("192.168.8.176:8080/v1/"), expected);
    assert.deepEqual(normalizeVlmEndpointUrl("http://192.168.8.176:8080/v1/chat/completions"), expected);
    assert.deepEqual(normalizeVlmEndpointUrl(""), { url: "", modelsUrl: "" });
  });

  it("round-trips the stored VLM endpoint and tolerates bad JSON", () => {
    const stored = serializeVlmEndpoint({ url: "http://10.0.0.5:8080/v1/chat/completions", model: "gemma" });
    assert.deepEqual(parseStoredVlmEndpoint(stored), {
      url: "http://10.0.0.5:8080/v1/chat/completions",
      model: "gemma",
    });
    assert.deepEqual(parseStoredVlmEndpoint("{not json"), { url: "", model: "" });
    assert.deepEqual(parseStoredVlmEndpoint(null), { url: "", model: "" });
    assert.equal(DEFAULT_VLM_MODEL, "gemma-3-12b-it-Q4_K_M");
  });

  it("recognizes local network hosts only", () => {
    ["localhost", "127.0.0.1", "10.0.2.2", "172.20.1.1", "192.168.8.176", "169.254.3.4", "nas.local", "[::1]", "fd12:3456::1", "fe80::1"].forEach(
      (host) => assert.equal(isPrivateNetworkHost(host), true, host),
    );
    ["8.8.8.8", "172.32.0.1", "192.169.0.1", "example.com", "256.1.1.1", "2001:db8::1", ""].forEach((host) =>
      assert.equal(isPrivateNetworkHost(host), false, host),
    );
  });

  it("never sends backend requests to the app's own https://localhost origin", () => {
    assert.deepEqual(resolveBackendRequestUrl("/api/maps", { backendBaseUrl: "", isNativeApp: false }), {
      url: "/api/maps",
    });
    const nativeUnset = resolveBackendRequestUrl("/api/maps", { backendBaseUrl: "", isNativeApp: true });
    assert.equal(nativeUnset.kind, TRANSPORT_FAILURE_KINDS.NOT_CONFIGURED);
    assert.match(nativeUnset.error, /backend URL not set/);
    assert.deepEqual(
      resolveBackendRequestUrl("/api/maps", { backendBaseUrl: "http://192.168.8.176:3000", isNativeApp: true }),
      { url: "http://192.168.8.176:3000/api/maps" },
    );
    assert.equal(resolveBackendAssetUrl("/api/maps/a/image", "http://192.168.8.176:3000"), "http://192.168.8.176:3000/api/maps/a/image");
    assert.equal(resolveBackendAssetUrl("data:image/jpeg;base64,AA", "http://x"), "data:image/jpeg;base64,AA");
    assert.equal(resolveBackendAssetUrl(null, "http://x"), null);
  });

  it("uses CapacitorHttp only in the app and only for other origins", () => {
    const appPage = { isNativeApp: true, pageOrigin: "https://localhost" };
    assert.equal(shouldUseNativeHttp("http://192.168.8.176:8080/v1/models", appPage), true);
    assert.equal(shouldUseNativeHttp("https://localhost/sample-graph.json", appPage), false);
    assert.equal(shouldUseNativeHttp("/api/maps", appPage), false);
    assert.equal(
      shouldUseNativeHttp("http://192.168.8.176:8080/v1/models", { isNativeApp: false, pageOrigin: "http://x" }),
      false,
    );
  });

  it("names the endpoint and the cause of transport failures", () => {
    const cleartext = classifyTransportFailure({
      code: "UnknownServiceException",
      message: "CLEARTEXT communication to 192.168.1.9 not permitted by network security policy",
      url: "http://192.168.1.9:8080/v1/models",
    });
    assert.equal(cleartext.kind, TRANSPORT_FAILURE_KINDS.CLEARTEXT_BLOCKED);
    assert.match(cleartext.message, /TRAILGRAPH_LAN_HOSTS=192\.168\.1\.9 /);

    const timeout = classifyTransportFailure({ code: "SocketTimeoutException", message: "Read timed out", url: "http://h:1/x", timeoutMs: 8000 });
    assert.equal(timeout.kind, TRANSPORT_FAILURE_KINDS.TIMEOUT);
    assert.match(timeout.message, /within 8 s/);

    const tls = classifyTransportFailure({ code: "SSLHandshakeException", message: "Trust anchor for certification path not found.", url: "https://192.168.8.176:3443/health" });
    assert.equal(tls.kind, TRANSPORT_FAILURE_KINDS.TLS);

    const refused = classifyTransportFailure({ name: "TypeError", message: "Failed to fetch", url: "http://192.168.8.176:8080" });
    assert.equal(refused.kind, TRANSPORT_FAILURE_KINDS.UNREACHABLE);
    assert.match(refused.message, /^endpoint unreachable at http:\/\/192\.168\.8\.176:8080 /);
  });

  it("describes Test Connection results with latency and models", () => {
    assert.deepEqual(
      describeConnectionResult({ ok: true, status: 200, latencyMs: 41.6, url: "u", modelIds: ["gemma"] }),
      { text: "Connected · HTTP 200 · 42 ms · gemma", tone: CONNECTION_TONES.CONNECTED },
    );
    assert.equal(describeConnectionResult({ ok: false, status: 404, latencyMs: 5, url: "http://h/health" }).tone, CONNECTION_TONES.ERROR);
    assert.equal(
      describeConnectionResult({ failure: { message: "endpoint unreachable at x" } }).text,
      "Error: endpoint unreachable at x",
    );
    assert.deepEqual(extractModelIds({ data: [{ id: "a" }, { id: "b" }] }), ["a", "b"]);
    assert.deepEqual(extractModelIds({ models: [{ name: "c" }] }), ["c"]);
    assert.deepEqual(extractModelIds(null), []);
  });

  it("flags a backend scan whose VLM failed instead of calling it a success", () => {
    const stages = { pois: true, paths: false };
    assert.equal(describeBackendVlmProblem({ vlm_status: "live" }, stages), null);
    assert.equal(describeBackendVlmProblem({ vlm_status: "offline_cv_only" }, { pois: false, paths: false }), null);
    assert.match(
      describeBackendVlmProblem(
        { vlm_status: "offline_cv_only", vlm_detail: "VLM HTTP request to http://192.168.8.176:9931/v1/chat/completions failed: connection refused" },
        stages,
      ),
      /^VLM failed on the backend, map is CV-only — VLM HTTP request to http:\/\/192\.168\.8\.176:9931/,
    );
    assert.match(describeBackendVlmProblem({}, stages), /VLM status unknown \(missing\)/);
  });
});
