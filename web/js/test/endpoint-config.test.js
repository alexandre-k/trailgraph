import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  BACKEND_URL_STORAGE_KEY,
  SCAN_UPLOAD_FORMAT_JPEG,
  SCAN_UPLOAD_FORMAT_PNG,
  TRANSPORT_FAILURE_KINDS,
  chooseScanUploadFormat,
  classifyTransportFailure,
  describeBackendVlmProblem,
  isLocalNetworkHostname,
  normalizeBackendUrl,
  normalizeVlmEndpointUrl,
  resolveBackendAssetUrl,
  resolveBackendRequestUrl,
  shouldUseNativeHttp,
} from "../endpoint-config.js";
import {
  describeBuildEndpoints,
  listCleartextHosts,
  renderBuildEndpointsModule,
  resolveBuildEndpoints,
} from "../../../scripts/endpoint-env.mjs";

describe("external endpoints", () => {
  it("keeps the existing backend override key", () => {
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
    const expected = { url: "http://192.168.8.176:8080/v1/chat/completions" };
    assert.deepEqual(normalizeVlmEndpointUrl("http://192.168.8.176:8080"), expected);
    assert.deepEqual(normalizeVlmEndpointUrl("192.168.8.176:8080/v1/"), expected);
    assert.deepEqual(normalizeVlmEndpointUrl("http://192.168.8.176:8080/v1/chat/completions"), expected);
    assert.deepEqual(normalizeVlmEndpointUrl(""), { url: "" });
  });

  it("never sends backend requests to the app's own https://localhost origin", () => {
    assert.deepEqual(resolveBackendRequestUrl("/api/maps", { backendBaseUrl: "", isNativeApp: false }), {
      url: "/api/maps",
    });
    const nativeUnset = resolveBackendRequestUrl("/api/maps", { backendBaseUrl: "", isNativeApp: true });
    assert.equal(nativeUnset.kind, TRANSPORT_FAILURE_KINDS.NOT_CONFIGURED);
    assert.match(nativeUnset.error, /TRAILGRAPH_BACKEND_URL unset/);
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
    assert.match(cleartext.message, /TRAILGRAPH_VLM_URL .*TRAILGRAPH_LAN_HOSTS=192\.168\.1\.9\)/);

    const timeout = classifyTransportFailure({ code: "SocketTimeoutException", message: "Read timed out", url: "http://h:1/x", timeoutMs: 8000 });
    assert.equal(timeout.kind, TRANSPORT_FAILURE_KINDS.TIMEOUT);
    assert.match(timeout.message, /within 8 s/);

    const tls = classifyTransportFailure({ code: "SSLHandshakeException", message: "Trust anchor for certification path not found.", url: "https://192.168.8.176:3443/health" });
    assert.equal(tls.kind, TRANSPORT_FAILURE_KINDS.TLS);

    const refused = classifyTransportFailure({ name: "TypeError", message: "Failed to fetch", url: "http://192.168.8.176:8080" });
    assert.equal(refused.kind, TRANSPORT_FAILURE_KINDS.UNREACHABLE);
    assert.match(refused.message, /^endpoint unreachable at http:\/\/192\.168\.8\.176:8080 /);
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

describe("build-time endpoints (TRAILGRAPH_* environment variables)", () => {
  it("defaults to same-origin backend and the backend's default VLM", () => {
    assert.deepEqual(resolveBuildEndpoints({}), {
      backendUrl: "",
      vlmUrl: "http://192.168.8.176:9931/v1/chat/completions",
      vlmModel: "gemma-3-12b-it-Q4_K_M",
    });
  });

  it("reads, normalizes and clears values from the environment", () => {
    const endpoints = resolveBuildEndpoints({
      TRAILGRAPH_BACKEND_URL: "192.168.1.20:3000/",
      TRAILGRAPH_VLM_URL: "https://vlm.example.org/v1",
      TRAILGRAPH_VLM_MODEL: " qwen2.5-vl ",
    });
    assert.deepEqual(endpoints, {
      backendUrl: "http://192.168.1.20:3000",
      vlmUrl: "https://vlm.example.org/v1/chat/completions",
      vlmModel: "qwen2.5-vl",
    });
    assert.equal(resolveBuildEndpoints({ TRAILGRAPH_VLM_URL: "" }).vlmUrl, "");
    assert.equal(resolveBuildEndpoints({ TRAILGRAPH_VLM_MODEL: "" }).vlmModel, "gemma-3-12b-it-Q4_K_M");
    assert.throws(() => resolveBuildEndpoints({ TRAILGRAPH_VLM_URL: "ftp://x" }), /^Error: TRAILGRAPH_VLM_URL: /);
    assert.throws(() => resolveBuildEndpoints({ TRAILGRAPH_BACKEND_URL: "ftp://x" }), /^Error: TRAILGRAPH_BACKEND_URL: /);
    assert.deepEqual(listCleartextHosts(endpoints), ["192.168.1.20"]);
    assert.match(describeBuildEndpoints(endpoints), /backend http:\/\/192\.168\.1\.20:3000 · VLM https:/);
  });

  it("renders an importable module with the resolved values", async () => {
    const source = renderBuildEndpointsModule({ backendUrl: "", vlmUrl: "http://10.0.0.5:8080/v1/chat/completions", vlmModel: "gemma" });
    const loaded = await import("data:text/javascript," + encodeURIComponent(source));
    assert.equal(loaded.BUILD_BACKEND_URL, "");
    assert.equal(loaded.BUILD_VLM_URL, "http://10.0.0.5:8080/v1/chat/completions");
    assert.equal(loaded.BUILD_VLM_MODEL, "gemma");
  });
});

describe("scan upload format", () => {
  it("treats loopback, private IPv4, link-local, unique-local IPv6 and .local as local", () => {
    for (const hostname of ["localhost", "127.0.0.1", "10.0.0.5", "192.168.8.176", "172.16.0.1", "172.31.255.1", "169.254.1.1", "[::1]", "fd12:3456::1", "trailgraph.local"]) {
      assert.equal(isLocalNetworkHostname(hostname), true, hostname);
    }
  });

  it("treats public hosts as remote", () => {
    for (const hostname of ["", "trailgraph.fly.dev", "8.8.8.8", "172.32.0.1", "192.169.0.1", "2001:db8::1"]) {
      assert.equal(isLocalNetworkHostname(hostname), false, hostname);
    }
  });

  it("uploads PNG to the server embedded in the app or on the LAN", () => {
    assert.equal(chooseScanUploadFormat({ backendBaseUrl: "http://127.0.0.1:39731", pageOrigin: "https://localhost" }), SCAN_UPLOAD_FORMAT_PNG);
    assert.equal(chooseScanUploadFormat({ backendBaseUrl: "http://192.168.8.176:3000", pageOrigin: "https://localhost" }), SCAN_UPLOAD_FORMAT_PNG);
    assert.equal(chooseScanUploadFormat({ backendBaseUrl: "", pageOrigin: "http://localhost:3000" }), SCAN_UPLOAD_FORMAT_PNG);
    assert.equal(SCAN_UPLOAD_FORMAT_PNG.mimeType, "image/png");
  });

  it("uploads JPEG to a server across the internet", () => {
    assert.equal(chooseScanUploadFormat({ backendBaseUrl: "https://trailgraph.fly.dev", pageOrigin: "https://localhost" }), SCAN_UPLOAD_FORMAT_JPEG);
    assert.equal(chooseScanUploadFormat({ backendBaseUrl: "", pageOrigin: "https://trailgraph.fly.dev" }), SCAN_UPLOAD_FORMAT_JPEG);
    assert.equal(SCAN_UPLOAD_FORMAT_JPEG.mimeType, "image/jpeg");
  });
});
