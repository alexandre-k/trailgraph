/**
 * External endpoints baked in at build time. This file holds the defaults the backend serves to
 * browsers as-is (`STATIC_DIR=web`); `npm run build` and `npm run build:apk` replace it in their
 * output (`dist/js/`, the APK's `assets/public/js/`) with values from the environment, rendered by
 * `scripts/endpoint-env.mjs`:
 *
 * - `TRAILGRAPH_BACKEND_URL`: TrailGraph backend base URL. Empty (default) = same origin, the
 *   backend that served the page. In the Android app empty means "no backend": map scans go
 *   straight to the VLM below.
 * - `TRAILGRAPH_VLM_URL`: OpenAI-compatible llama-server endpoint used by the Android app when it
 *   has no backend. Defaults to a llama-server on the LAN (the backend's own `DEFAULT_VLM_URL` in
 *   src/plan.rs is one on the same machine, which a phone does not have).
 * - `TRAILGRAPH_VLM_MODEL`: model name sent with those requests (`DEFAULT_VLM_MODEL` in
 *   src/plan.rs).
 */
export const BUILD_BACKEND_URL = "";
export const BUILD_VLM_URL = "http://192.168.8.176:9931/v1/chat/completions";
export const BUILD_VLM_MODEL = "gemma-3-12b-it-Q4_K_M";
