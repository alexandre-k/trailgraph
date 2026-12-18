/**
 * Floating POI actions on the main map, kept apart from the RelateDB Cypher drawer:
 * - Refresh VLM: re-read the saved map's POIs with the VLM and snap them to the paths
 *   (`CALL trailgraph.refresh_pois()`).
 * - Create: tap the map to drop a draft pin (draggable), name it, pick a category, and
 *   create it; the server splits it onto the nearest road within `$snap_threshold_m`.
 */

import { $, appState, setStatusLine, showToast } from "./state.js";
import { map } from "./map-view.js";
import { executeMapCypher, VLM_REQUEST_TIMEOUT_MS } from "./graph-api.js";
import { SAVE_TEMPORARY_DESTINATION_EVENT } from "./route-sync.js";
import { getOwnVlmEndpoint } from "./endpoints.js";
import { buildVlmRequestOverrides } from "./vlm-settings.js";
import {
  POI_CATEGORIES,
  buildCreatePoiCypher,
  describeUnsnappedPois,
  extractCreatedPoiId,
} from "./cypher-helpers.js";

const REFRESH_POIS_CYPHER = "CALL trailgraph.refresh_pois()";

const POI_CATEGORY_LABELS = {
  pin: "Pin",
  landmark: "Landmark",
  park: "Park",
  station: "Station",
  bus_stop: "Bus stop",
  store: "Store",
  mall: "Mall",
  hospital: "Hospital",
  school: "School",
  shrine: "Shrine",
  bath: "Bath",
};

function isSavedMapActive() {
  return Boolean(appState.activeHistoryId && appState.activeHistoryId === appState.activeScenario);
}

async function refreshVlmPois() {
  if (appState.poiRefreshInFlight) return;
  if (!isSavedMapActive()) {
    showToast("Open a transposed map from History to refresh its POIs");
    return;
  }
  const ownVlmEndpoint = getOwnVlmEndpoint();
  if (ownVlmEndpoint && ownVlmEndpoint.error) {
    showToast(ownVlmEndpoint.error);
    return;
  }
  const button = $("btn-refresh-vlm-pois");
  const icon = $("refresh-vlm-pois-icon");
  appState.poiRefreshInFlight = true;
  if (button) button.disabled = true;
  if (icon) {
    icon.textContent = "progress_activity";
    icon.classList.add("spin");
  }
  try {
    const result = await executeMapCypher(
      appState.activeScenario,
      REFRESH_POIS_CYPHER,
      ownVlmEndpoint ? buildVlmRequestOverrides(ownVlmEndpoint) : null,
      VLM_REQUEST_TIMEOUT_MS,
    );
    if (result && result.refreshed_pois) {
      const refreshedCount =
        typeof result.row_count === "number" ? result.row_count : (result.rows || []).length;
      const message =
        "VLM refreshed " + refreshedCount + " POI" + (refreshedCount === 1 ? "" : "s");
      showToast(message);
      setStatusLine(message + " (" + (result.vlm_status || "live") + ")");
    }
  } finally {
    appState.poiRefreshInFlight = false;
    if (button) button.disabled = false;
    if (icon) {
      icon.textContent = "auto_awesome";
      icon.classList.remove("spin");
    }
  }
}

function renderDraftCoordinates() {
  const coordsLabel = $("poi-create-coords");
  const confirmButton = $("btn-poi-create-confirm");
  const draft = appState.poiDraftLatLng;
  if (coordsLabel) {
    coordsLabel.textContent = draft
      ? draft[0].toFixed(5) + ", " + draft[1].toFixed(5)
      : "tap the map";
  }
  if (confirmButton) confirmButton.disabled = !draft;
}

function removeDraftMarker() {
  if (appState.poiDraftMarker) {
    map.removeLayer(appState.poiDraftMarker);
    appState.poiDraftMarker = null;
  }
}

function setPlacementActive(isActive) {
  appState.poiPlacementActive = isActive;
  const card = $("poi-create-card");
  if (card) {
    card.classList.toggle("hidden", !isActive);
    card.classList.toggle("flex", isActive);
  }
  const createButton = $("btn-create-poi");
  if (createButton) {
    createButton.setAttribute("aria-pressed", isActive ? "true" : "false");
    createButton.classList.toggle("ios-glass-pill-active", isActive);
  }
  map.getContainer().classList.toggle("placing-poi", isActive);
  document.body.classList.toggle("placing-poi", isActive);
  if (!isActive) {
    removeDraftMarker();
    appState.poiDraftLatLng = null;
  }
  renderDraftCoordinates();
}

function startPoiPlacement() {
  const nameInput = $("poi-name-input");
  if (nameInput) nameInput.value = "";
  const categorySelect = $("poi-category-select");
  if (categorySelect) categorySelect.value = "pin";
  setPlacementActive(true);
}

function placeDraftAt(latLng) {
  appState.poiDraftLatLng = [latLng[0], latLng[1]];
  if (appState.poiDraftMarker) {
    appState.poiDraftMarker.setLatLng(appState.poiDraftLatLng);
  } else {
    appState.poiDraftMarker = L.marker(appState.poiDraftLatLng, {
      draggable: true,
      zIndexOffset: 1100,
      icon: L.divIcon({
        className: "",
        html: '<div class="poi-draft-marker" title="New POI"></div>',
        iconSize: [22, 22],
        iconAnchor: [11, 11],
      }),
    }).addTo(map);
    appState.poiDraftMarker.on("dragend", () => {
      const dragged = appState.poiDraftMarker.getLatLng();
      appState.poiDraftLatLng = [dragged.lat, dragged.lng];
      renderDraftCoordinates();
    });
  }
  renderDraftCoordinates();
}

/**
 * Map taps go here first: while placing a POI the tap moves the draft pin and is
 * consumed (returns `true`), so it neither moves the user pin nor edits Cypher.
 */
export function handlePoiPlacementTap(latLng) {
  if (!appState.poiPlacementActive || !latLng) return false;
  placeDraftAt(latLng);
  return true;
}

async function confirmPoiCreation() {
  const draft = appState.poiDraftLatLng;
  if (!draft) return;
  const nameInput = $("poi-name-input");
  const categorySelect = $("poi-category-select");
  const requestedName = nameInput ? nameInput.value.trim() : "";
  const query = buildCreatePoiCypher(
    appState.activeScenario,
    draft,
    appState.customPoiCounter,
    Date.now().toString(36),
    {
      name: requestedName,
      category: categorySelect ? categorySelect.value : "pin",
    },
  );
  const confirmButton = $("btn-poi-create-confirm");
  if (confirmButton) confirmButton.disabled = true;
  const result = await executeMapCypher(appState.activeScenario, query);
  if (!result) {
    renderDraftCoordinates();
    return;
  }
  setPlacementActive(false);
  const createdPoiId = extractCreatedPoiId(query);
  const snapped = (result.auto_snapped || []).find((poi) => poi.poi_id === createdPoiId);
  const unsnapped = (result.unsnapped || []).filter((poi) => poi.poi_id === createdPoiId);
  const displayName = requestedName || "Custom Spot";
  if (snapped) {
    showToast("Created " + displayName + " · snapped to road (" + Math.round(snapped.dist_m) + " m)");
  } else if (unsnapped.length) {
    showToast(
      describeUnsnappedPois(unsnapped, result.snap_threshold_m || appState.poiSnapThresholdMeters) ||
        "Created " + displayName + " (no road in reach)",
    );
  } else {
    showToast("Created " + displayName);
  }
}

export function initPoiActions() {
  const categorySelect = $("poi-category-select");
  if (categorySelect && !categorySelect.options.length) {
    POI_CATEGORIES.forEach((category) => {
      const option = document.createElement("option");
      option.value = category;
      option.textContent = POI_CATEGORY_LABELS[category] || category;
      categorySelect.appendChild(option);
    });
  }
  const refreshButton = $("btn-refresh-vlm-pois");
  if (refreshButton) refreshButton.onclick = () => refreshVlmPois();
  const createButton = $("btn-create-poi");
  if (createButton) {
    createButton.onclick = () =>
      appState.poiPlacementActive ? setPlacementActive(false) : startPoiPlacement();
  }
  const cancelButton = $("btn-poi-create-cancel");
  if (cancelButton) cancelButton.onclick = () => setPlacementActive(false);
  const confirmButton = $("btn-poi-create-confirm");
  if (confirmButton) confirmButton.onclick = () => confirmPoiCreation();
  const nameInput = $("poi-name-input");
  if (nameInput) {
    nameInput.addEventListener("keydown", (keyEvent) => {
      if (keyEvent.key === "Enter" && appState.poiDraftLatLng) confirmPoiCreation();
    });
  }
  // Save POI on a dropped pin's route card: the pin becomes this card's draft, to be named and
  // created (only then is anything written to RelateDB; Cancel keeps nothing).
  window.addEventListener(SAVE_TEMPORARY_DESTINATION_EVENT, (saveEvent) => {
    const latLng = saveEvent.detail && saveEvent.detail.latLng;
    if (!latLng) return;
    startPoiPlacement();
    placeDraftAt(latLng);
    showToast("Name the pin and tap Create to keep it as a POI");
  });
}
