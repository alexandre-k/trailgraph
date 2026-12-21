/**
 * Routes panel of the Edge Mapper tab: recording a walk, hike or ride from the browser's GPS,
 * importing a GPS log (NMEA, APRS, GPX, KML, CSV), naming a route from its location, editing
 * the way's tags and removing or exporting routes.
 */

import {
  appendTrailPoints,
  createTrail,
  deleteTrail,
  fetchExportText,
  finishTrail,
  guessTrailLocation,
  importGpsLog,
  previewGpsImport,
  updateTrail,
} from "./edge-mapper-api.js";
import {
  EXPORT_FORMATS,
  buildExportFileName,
  buildExportPath,
  escapeHtml,
  formatDistance,
  formatDuration,
  formatTimestamp,
} from "./edge-mapper-format.js";
import {
  EDGE_DATA_CHANGED_EVENT,
  edgeState,
  findTrailView,
  readFileAsText,
  reloadEdgeData,
  renderEdgeLayers,
  showEdgeToast,
  showTrailOnMap,
} from "./edge-mapper-shared.js";
import { saveTextFile } from "./share-ui.js";

/** Points are sent in batches so a weak signal does not cost one request per fix. */
const POINT_FLUSH_COUNT = 5;
const POINT_FLUSH_INTERVAL_MS = 15000;
/** A new point only when the walker moved this far, or this much time passed. */
const MIN_POINT_SPACING_METERS = 4;
const MAX_POINT_GAP_MS = 30000;

const routeState = {
  pendingPoints: [],
  lastPoint: null,
  flushTimer: null,
  isFlushing: false,
  importFile: null,
  importContent: "",
  expandedTrailId: null,
};

const element = (id) => document.getElementById(id);

function distanceMeters(first, second) {
  const radius = 6371008.8;
  const toRadians = (degrees) => (degrees * Math.PI) / 180;
  const latitudeDelta = toRadians(second.latitude - first.latitude);
  const longitudeDelta = toRadians(second.longitude - first.longitude);
  const haversine =
    Math.sin(latitudeDelta / 2) ** 2 +
    Math.cos(toRadians(first.latitude)) * Math.cos(toRadians(second.latitude)) * Math.sin(longitudeDelta / 2) ** 2;
  return 2 * radius * Math.asin(Math.min(1, Math.sqrt(haversine)));
}

async function flushPoints() {
  if (routeState.isFlushing || !routeState.pendingPoints.length || !edgeState.activeTrailId) return;
  routeState.isFlushing = true;
  const batch = routeState.pendingPoints.splice(0);
  try {
    const result = await appendTrailPoints(edgeState.activeTrailId, batch);
    const view = findTrailView(edgeState.activeTrailId);
    if (view) {
      view.trail.points = (view.trail.points || []).concat(batch);
      view.statistics = result.statistics;
      renderEdgeLayers();
    }
    renderRecordingStats();
  } catch (error) {
    // Kept for the next try: a lost connection must not lose the walk.
    routeState.pendingPoints.unshift(...batch);
    element("edge-route-stats").textContent = "Points kept on this page until the server answers (" + error.message + ")";
  } finally {
    routeState.isFlushing = false;
  }
}

/** A new browser fix while a route is recording (called by the tab for every fix). */
export function handleRouteFix(point) {
  if (!edgeState.activeTrailId || !point) return;
  const last = routeState.lastPoint;
  if (last && distanceMeters(last, point) < MIN_POINT_SPACING_METERS && point.recorded_at - last.recorded_at < MAX_POINT_GAP_MS) return;
  routeState.lastPoint = point;
  routeState.pendingPoints.push(point);
  if (routeState.pendingPoints.length >= POINT_FLUSH_COUNT) flushPoints();
}

function renderRecordingStats() {
  const view = edgeState.activeTrailId ? findTrailView(edgeState.activeTrailId) : null;
  if (!view) return;
  const statistics = view.statistics;
  const pending = routeState.pendingPoints.length;
  element("edge-route-stats").textContent =
    view.trail.name +
    " · " +
    formatDistance(statistics.total_distance_meters) +
    " · " +
    formatDuration(Date.now() - view.trail.started_at) +
    " · " +
    statistics.point_count +
    " points" +
    (pending ? " (+" + pending + " to send)" : "");
}

function syncRecordingControls() {
  const isRecording = Boolean(edgeState.activeTrailId);
  const recording = element("edge-route-recording");
  recording.classList.toggle("hidden", !isRecording);
  recording.classList.toggle("flex", isRecording);
  element("edge-route-start").classList.toggle("hidden", isRecording);
  element("edge-route-activity").disabled = isRecording;
  element("edge-route-name").disabled = isRecording;
  clearInterval(routeState.flushTimer);
  routeState.flushTimer = isRecording ? setInterval(flushPoints, POINT_FLUSH_INTERVAL_MS) : null;
  if (isRecording) renderRecordingStats();
}

async function startRoute() {
  const button = element("edge-route-start");
  button.disabled = true;
  try {
    const name = element("edge-route-name").value.trim();
    const view = await createTrail({
      name: name || null,
      activity_type: element("edge-route-activity").value,
      needs_location_guess: !name,
    });
    routeState.pendingPoints = [];
    routeState.lastPoint = null;
    await reloadEdgeData();
    edgeState.activeTrailId = view.trail.id;
    syncRecordingControls();
    showEdgeToast("Recording " + view.trail.name);
  } catch (error) {
    showEdgeToast(error.message, 6000);
  } finally {
    button.disabled = false;
  }
}

async function finishRoute() {
  const trailId = edgeState.activeTrailId;
  if (!trailId) return;
  const button = element("edge-route-finish");
  button.disabled = true;
  try {
    await flushPoints();
    const finished = await finishTrail(trailId);
    edgeState.activeTrailId = null;
    if (finished.trail.needs_location_guess && finished.trail.points.length) {
      try {
        const guessed = await guessTrailLocation(trailId, true);
        showEdgeToast("Saved " + guessed.trail.trail.name);
      } catch {
        showEdgeToast("Saved " + finished.trail.name + " (name it later from its card)");
      }
    } else {
      showEdgeToast("Saved " + finished.trail.name);
    }
    element("edge-route-name").value = "";
    await reloadEdgeData();
  } catch (error) {
    showEdgeToast(error.message, 6000);
  } finally {
    button.disabled = false;
    syncRecordingControls();
  }
}

function optionList(pairs, selected, emptyLabel) {
  const options = ['<option value="">' + escapeHtml(emptyLabel) + "</option>"];
  for (const [value, label] of pairs || []) {
    options.push(
      '<option value="' + escapeHtml(value) + '"' + (value === selected ? " selected" : "") + ">" + escapeHtml(label) + "</option>",
    );
  }
  return options.join("");
}

const WAY_TAG_PICKERS = Object.freeze([
  ["highway", "highway_values", "highway: not set"],
  ["surface", "surface_values", "surface: not set"],
  ["smoothness", "smoothness_values", "smoothness: not set"],
  ["sac_scale", "sac_scale_values", "sac_scale: not set"],
  ["trail_visibility", "trail_visibility_values", "trail_visibility: not set"],
]);

function renderTrailEditor(view) {
  const tags = view.trail.tags || {};
  const pickers = WAY_TAG_PICKERS.map(
    ([key, catalogField, emptyLabel]) =>
      '<select data-way-tag="' + key + '" aria-label="' + key + '" class="ios-glass-input px-2 py-1.5 font-label text-label-sm">' +
      optionList(edgeState.catalog[catalogField], tags[key], emptyLabel) +
      "</select>",
  ).join("");
  return (
    '<div class="flex flex-col gap-2 pt-2">' +
    '<input data-trail-name type="text" value="' + escapeHtml(view.trail.name) + '" aria-label="Route name" class="ios-glass-input px-3 py-1.5 font-body text-body-sm" />' +
    '<div class="grid grid-cols-2 gap-1.5">' + pickers + "</div>" +
    '<p class="font-mono text-mono-sm ios-metric text-ink-muted">' +
    (view.suspect_point_indices.length ? view.suspect_point_indices.length + " GPS jump(s) look wrong. " : "") +
    (view.trail.location_context ? escapeHtml(view.trail.location_context) : "") +
    "</p>" +
    '<div class="flex flex-wrap gap-1.5">' +
    '<button data-trail-action="save" type="button" class="ios-glass-btn ios-glass-btn-primary px-2.5 py-1 font-label text-label-sm">Save</button>' +
    (view.suspect_point_indices.length
      ? '<button data-trail-action="drop-jumps" type="button" class="ios-glass-btn px-2.5 py-1 font-label text-label-sm">Remove GPS jumps</button>'
      : "") +
    '<button data-trail-action="guess" type="button" class="ios-glass-btn px-2.5 py-1 font-label text-label-sm">Name from location</button>' +
    '<button data-trail-action="export" type="button" class="ios-glass-btn px-2.5 py-1 font-label text-label-sm">Export GPX</button>' +
    "</div></div>"
  );
}

function renderRoutesList() {
  const list = element("edge-routes-list");
  list.innerHTML = "";
  if (!edgeState.trailViews.length) {
    list.innerHTML = '<p class="font-body text-body-sm text-ink-muted">No route yet. Start one, or import a GPS log.</p>';
  }
  for (const view of edgeState.trailViews) {
    const trail = view.trail;
    const card = document.createElement("div");
    card.className = "ios-glass-card p-2.5 flex flex-col";
    const uploaded = trail.osm_element ? ' · <span class="text-gps-emerald">on OSM</span>' : "";
    const recording = trail.is_active ? ' · <span class="text-route-orange">recording</span>' : "";
    card.innerHTML =
      '<div class="flex items-center gap-2">' +
      '<input data-trail-select type="checkbox" class="rounded shrink-0" aria-label="Select ' + escapeHtml(trail.name) + '"' +
      (edgeState.selectedTrailIds.has(trail.id) ? " checked" : "") + " />" +
      '<button data-trail-action="toggle" type="button" class="flex-1 min-w-0 text-left">' +
      '<span class="block truncate font-label text-label-lg">' + escapeHtml(trail.name) + "</span>" +
      '<span class="block truncate font-mono text-mono-sm ios-metric text-ink-muted">' +
      escapeHtml(view.activity_label) + " · " + formatDistance(view.statistics.total_distance_meters) + " · " +
      formatDuration(view.statistics.duration_seconds * 1000) + " · " + escapeHtml(formatTimestamp(trail.started_at)) +
      recording + uploaded + "</span></button>" +
      '<button data-trail-action="show" type="button" aria-label="Show on map" class="ios-glass-btn w-8 h-8 shrink-0"><span class="material-symbols-outlined text-[16px]" aria-hidden="true">map</span></button>' +
      "</div>" +
      (routeState.expandedTrailId === trail.id ? renderTrailEditor(view) : "");
    card.querySelector("[data-trail-select]").addEventListener("change", (event) => {
      if (event.target.checked) edgeState.selectedTrailIds.add(trail.id);
      else edgeState.selectedTrailIds.delete(trail.id);
      syncRemoveButton();
    });
    for (const button of card.querySelectorAll("[data-trail-action]")) {
      button.addEventListener("click", () => handleTrailAction(button.dataset.trailAction, view, card));
    }
    list.appendChild(card);
  }
  syncRemoveButton();
}

async function handleTrailAction(action, view, card) {
  const trailId = view.trail.id;
  try {
    if (action === "toggle") {
      routeState.expandedTrailId = routeState.expandedTrailId === trailId ? null : trailId;
      renderRoutesList();
    } else if (action === "show") {
      showTrailOnMap(view);
    } else if (action === "save") {
      const tags = { ...view.trail.tags };
      for (const select of card.querySelectorAll("[data-way-tag]")) {
        if (select.value) tags[select.dataset.wayTag] = select.value;
        else delete tags[select.dataset.wayTag];
      }
      await updateTrail(trailId, { name: card.querySelector("[data-trail-name]").value, tags });
      await reloadEdgeData();
      showEdgeToast("Route saved");
    } else if (action === "drop-jumps") {
      await updateTrail(trailId, { remove_point_indices: view.suspect_point_indices });
      await reloadEdgeData();
      showEdgeToast("Removed " + view.suspect_point_indices.length + " GPS jump(s)");
    } else if (action === "guess") {
      const result = await guessTrailLocation(trailId, true);
      await reloadEdgeData();
      showEdgeToast("Named " + result.trail.trail.name);
    } else if (action === "export") {
      const text = await fetchExportText(buildExportPath("gpx", [], [trailId]));
      showEdgeToast(await saveTextFile(buildExportFileName("gpx"), text, EXPORT_FORMATS.gpx.mimeType));
    }
  } catch (error) {
    showEdgeToast(error.message, 6000);
  }
}

function syncRemoveButton() {
  element("edge-routes-remove").textContent = "Remove (" + edgeState.selectedTrailIds.size + ")";
  element("edge-routes-remove").disabled = !edgeState.selectedTrailIds.size;
}

async function removeSelectedRoutes() {
  const ids = [...edgeState.selectedTrailIds];
  if (!ids.length) return;
  if (!window.confirm("Remove " + ids.length + " route" + (ids.length === 1 ? "" : "s") + "? Records stay.")) return;
  try {
    for (const trailId of ids) await deleteTrail(trailId);
    edgeState.selectedTrailIds.clear();
    await reloadEdgeData();
    showEdgeToast("Removed " + ids.length + " route" + (ids.length === 1 ? "" : "s"));
  } catch (error) {
    showEdgeToast(error.message, 6000);
  }
}

async function exportRoutes() {
  const ids = [...edgeState.selectedTrailIds];
  try {
    const text = await fetchExportText(buildExportPath("gpx", [], ids));
    showEdgeToast(await saveTextFile(buildExportFileName("gpx"), text, EXPORT_FORMATS.gpx.mimeType));
  } catch (error) {
    showEdgeToast(error.message, 6000);
  }
}

function importBody() {
  return {
    content: routeState.importContent,
    file_name: routeState.importFile ? routeState.importFile.name : null,
    callsign_filter: element("edge-import-callsign").value.trim() || null,
    deduplicate_close_points: true,
    activity_type: element("edge-route-activity").value,
  };
}

async function previewImport() {
  const preview = element("edge-import-preview");
  const saveButton = element("edge-import-save");
  saveButton.disabled = true;
  if (!routeState.importContent) {
    preview.textContent = "";
    return;
  }
  preview.textContent = "Reading…";
  try {
    const result = await previewGpsImport(importBody());
    const lines = [
      result.format_label + ": " + result.point_count + " points, " + formatDistance(result.total_distance_meters),
      result.suggested_name ? "Name: " + result.suggested_name : "",
      result.callsigns.length ? "Callsigns: " + result.callsigns.join(", ") : "",
      result.skipped_entries ? result.skipped_entries + " entries skipped" : "",
      result.removed_duplicates ? result.removed_duplicates + " repeated points dropped" : "",
      ...result.warnings,
    ];
    preview.textContent = lines.filter(Boolean).join("\n");
    saveButton.disabled = result.point_count < 2;
  } catch (error) {
    preview.textContent = error.message;
  }
}

async function saveImport() {
  const saveButton = element("edge-import-save");
  saveButton.disabled = true;
  try {
    const name = element("edge-route-name").value.trim();
    const result = await importGpsLog({ ...importBody(), name: name || null });
    routeState.importContent = "";
    routeState.importFile = null;
    element("edge-import-preview").textContent = "";
    await reloadEdgeData();
    const view = findTrailView(result.trail.trail.id);
    if (view) showTrailOnMap(view);
    showEdgeToast("Imported " + result.trail.trail.name);
  } catch (error) {
    element("edge-import-preview").textContent = error.message;
    saveButton.disabled = false;
  }
}

export function initRoutesPanel() {
  const activitySelect = element("edge-route-activity");
  activitySelect.innerHTML = (edgeState.catalog.activity_types || [])
    .map((activity) => '<option value="' + escapeHtml(activity.value) + '">' + escapeHtml(activity.label) + "</option>")
    .join("");
  const syncStartLabel = () => {
    const option = activitySelect.selectedOptions[0];
    element("edge-route-start").textContent = "Start " + (option ? option.textContent : "route");
  };
  activitySelect.addEventListener("change", syncStartLabel);
  syncStartLabel();
  element("edge-route-start").addEventListener("click", startRoute);
  element("edge-route-finish").addEventListener("click", finishRoute);
  element("edge-routes-remove").addEventListener("click", removeSelectedRoutes);
  element("edge-routes-export").addEventListener("click", exportRoutes);
  element("edge-import-file").addEventListener("change", async (event) => {
    const file = event.target.files && event.target.files[0];
    event.target.value = "";
    if (!file) return;
    routeState.importFile = file;
    routeState.importContent = await readFileAsText(file);
    previewImport();
  });
  element("edge-import-callsign").addEventListener("change", previewImport);
  element("edge-import-save").addEventListener("click", saveImport);
  window.addEventListener(EDGE_DATA_CHANGED_EVENT, () => {
    renderRoutesList();
    syncRecordingControls();
  });
  // Points still on the page are sent before it goes away, where the browser allows it.
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") flushPoints();
  });
  renderRoutesList();
  syncRecordingControls();
}
