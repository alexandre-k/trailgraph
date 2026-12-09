/**
 * Refresh paths (bottom bar): rebuild the open map's path network from its stored photo and
 * calibration with the current extractor (`POST /api/maps/{id}/reextract`: no VLM call, the map's
 * POIs are kept and snapped onto the new paths), then redraw the map. With "OSM Data Merge" on
 * (Transpose a Map), OpenStreetMap's missing paths and places are merged in as in a scan.
 *
 * Only a map saved in RelateDB has a stored photo to re-read: every History map (desktop server or
 * the phone's embedded one). The demo map, the offline sample and an on-device (standalone) scan
 * have none, so the button is disabled there and says why. The rebuild replaces the map's paths, so
 * a first tap arms the button ("Confirm") and only a second tap within
 * `CONFIRM_WINDOW_MILLISECONDS` runs it.
 */

import { $, appState, setStatusLine, showToast } from "./state.js";
import {
  clearCypherHighlightLayer,
  clearEdgeSelection,
  fetchMapDetail,
  loadRoute,
  postJson,
  VLM_REQUEST_TIMEOUT_MS,
} from "./graph-api.js";
import { hasRouteDestination, refreshDestinationRoute } from "./route-sync.js";
import { describePathRefresh } from "./cypher-helpers.js";
import { buildReextractBody, describeOsmMergeResult } from "./osm-merge-setting.js";

const CONFIRM_WINDOW_MILLISECONDS = 4000;
const BUTTON_LABELS = Object.freeze({ idle: "Paths", confirm: "Confirm", busy: "Working" });
const BUTTON_ICONS = Object.freeze({ idle: "sync", confirm: "help", busy: "progress_activity" });

let confirmTimer = null;
let isConfirmPending = false;
/** Map the button state belongs to (`trailgraph:graph-rendered` mapKey). */
let buttonMapKey = null;

/** Why the open map's paths cannot be rebuilt, or "" when they can. */
export function pathRefreshUnavailableReason() {
  if (appState.standaloneGraph) return "This map was scanned on the device and is not saved, so its paths cannot be rebuilt";
  if (appState.isOffline) return "Offline: rebuilding paths needs the TrailGraph server";
  if (!appState.activeHistoryId || appState.activeHistoryId !== appState.activeScenario) {
    return "Open a transposed map from History to rebuild its paths";
  }
  return "";
}

function renderButton(state) {
  const button = $("btn-refresh-paths");
  const label = $("refresh-paths-label");
  const icon = $("refresh-paths-icon");
  if (!button) return;
  const unavailableReason = pathRefreshUnavailableReason();
  // Unavailable stays tappable (dimmed, aria-disabled) so a tap can say why.
  button.disabled = state === "busy";
  button.setAttribute("aria-disabled", unavailableReason ? "true" : "false");
  button.classList.toggle("opacity-50", Boolean(unavailableReason));
  button.classList.toggle("ios-glass-pill-active", state === "confirm");
  button.title = unavailableReason || "Rebuild this map's paths from its photo (POIs are kept)";
  button.setAttribute("aria-label", state === "confirm" ? "Tap again to rebuild this map's paths" : "Refresh paths");
  if (label) label.textContent = BUTTON_LABELS[state];
  if (icon) {
    icon.textContent = BUTTON_ICONS[state];
    icon.classList.toggle("spin", state === "busy");
  }
}

/**
 * Re-evaluate the button for the map on screen after a redraw. Another map cancels a pending
 * confirmation; a redraw of the same map (GPS refresh, filter) keeps it.
 */
export function refreshPathButtonAvailability(mapKey = null) {
  if (appState.pathRefreshInFlight) return;
  if (mapKey !== buttonMapKey) {
    buttonMapKey = mapKey;
    clearTimeout(confirmTimer);
    isConfirmPending = false;
  }
  renderButton(isConfirmPending ? "confirm" : "idle");
}

async function rebuildPaths() {
  const mapId = appState.activeScenario;
  appState.pathRefreshInFlight = true;
  renderButton("busy");
  setStatusLine(
    appState.osmMergeEnabled
      ? "Rebuilding this map's paths from its photo and merging OpenStreetMap…"
      : "Rebuilding this map's paths from its photo…",
  );
  try {
    const response = await postJson(
      "/api/maps/" + encodeURIComponent(mapId) + "/reextract",
      buildReextractBody(appState.osmMergeEnabled),
      VLM_REQUEST_TIMEOUT_MS,
    );
    if (!response || !response.ok) {
      const message = !response
        ? "Server unreachable: paths not rebuilt"
        : "Paths not rebuilt: " + ((response.json && response.json.error) || "error " + response.status);
      setStatusLine(message);
      showToast(message);
      return;
    }
    // The map may have changed while the server worked; only the map it rebuilt is redrawn.
    if (appState.activeScenario !== mapId) return;
    // Old path ids and result rows no longer describe the new network.
    clearEdgeSelection();
    clearCypherHighlightLayer();
    await loadRoute();
    const detail = await fetchMapDetail(mapId);
    if (detail) appState.activeMapDetail = detail;
    if (hasRouteDestination()) refreshDestinationRoute({ immediate: true });
    window.dispatchEvent(new CustomEvent("trailgraph:map-graph-updated", { detail: { mapId, reextractResult: response.json } }));
    const osmMergeNote = describeOsmMergeResult(response.json && response.json.osm_merge);
    const message = describePathRefresh(response.json) + (osmMergeNote ? " · " + osmMergeNote : "");
    setStatusLine(message);
    showToast(message);
  } finally {
    appState.pathRefreshInFlight = false;
    renderButton("idle");
  }
}

function handleRefreshTap() {
  if (appState.pathRefreshInFlight) return;
  const unavailableReason = pathRefreshUnavailableReason();
  if (unavailableReason) {
    showToast(unavailableReason);
    return;
  }
  if (!isConfirmPending) {
    isConfirmPending = true;
    renderButton("confirm");
    clearTimeout(confirmTimer);
    confirmTimer = setTimeout(() => {
      isConfirmPending = false;
      renderButton("idle");
    }, CONFIRM_WINDOW_MILLISECONDS);
    return;
  }
  clearTimeout(confirmTimer);
  isConfirmPending = false;
  rebuildPaths();
}

export function initPathActions() {
  const button = $("btn-refresh-paths");
  if (button) button.onclick = () => handleRefreshTap();
  window.addEventListener("trailgraph:graph-rendered", (renderEvent) =>
    refreshPathButtonAvailability((renderEvent.detail && renderEvent.detail.mapKey) || ""),
  );
  renderButton("idle");
}
