/**
 * Where this page keeps its maps, and the VLM it uses in that case. This static file is the
 * default for every build that talks to a TrailGraph server (`cargo run`, the Android app,
 * `npm run build`): maps live in the server's RelateDB.
 *
 * The public web version (`TRAILGRAPH_MODE=browser`, `src/server/browser_site.rs`) serves its
 * own `/js/runtime-config.js` instead, with `storage: "browser"`: maps are kept in the visitor's
 * browser (`local-maps.js`) and map scans run on the device, with the VLM reached through
 * `vlmUrl` (same origin) using the visitor's own API key.
 */
export const RUNTIME_CONFIG = Object.freeze({
  storage: "server",
  vlmUrl: "",
  vlmModel: "",
  vlmKeyRequired: false,
  billingPortalUrl: "",
});
