/**
 * OSM Merge Review sheet: compare the open server map with OpenStreetMap, review every proposed
 * change, and export or upload the approved ones.
 *
 * - "Fetch OSM & compare" runs `POST /api/maps/{id}/osm-seed` (the server fetches OSM inside
 *   the map's bounds from Overpass and compares); "Compare" re-runs `…/osm-diff` with the match
 *   distance, keeping decisions.
 * - The list groups items (to review, approved, matched, ignored, uploaded); the overlay draws
 *   them on both views in their state's colour (`OSM_STATUS_STYLES`). Tapping a row or a
 *   shape zooms to it and opens the inspection card: Current OSM vs Proposed tags (editable),
 *   the geometry difference, a survey button for places, and the decisions.
 * - Exports download `.osc`, JOSM `.osm` or GeoJSON; the upload sends one changeset with an
 *   OAuth2 token that is kept only in this sheet's memory.
 * - "Check" in Similarity with OSM runs `POST /api/maps/{id}/osm-similarity`: agreement scores,
 *   the trails to check on the ground (violet) and the OSM ways the photo does not show (dashed
 *   slate). It only reads; tapping a row zooms to it.
 *
 * The sheet sits at the bottom without a backdrop so the map stays usable above it; another
 * map (`MAP_CHANGING_EVENT`) closes it.
 */

import { $, appState, showToast } from "./state.js";
import { getJson, postJson } from "./graph-api.js";
import { clearOsmMergeOverlay, fitLatLngsIntoView, map, showOsmMergeOverlay } from "./map-view.js";
import { MAP_CHANGING_EVENT } from "./route-target.js";
import { saveTextFile } from "./share-ui.js";
import {
  availableDecisions,
  baseTagsFor,
  buildReviewRequest,
  buildTagDiffRows,
  buildUploadRequest,
  CLOSURE_TAG_PRESETS,
  describeFeature,
  describeGeometry,
  describeSeed,
  exportFileName,
  focusLatLngs,
  groupReviewItems,
  overlayShapesFor,
  reviewSectionOf,
  statusStyle,
  summarizeCounts,
  tagOverridesFromEdits,
  validateUploadRequest,
} from "./osm-merge.js";
import {
  describeDetectionCheck,
  describeSimilarity,
  describeTolerance,
  findSimilarityRow,
  SIMILARITY_STYLES,
  similarityOverlayItems,
  similaritySections,
} from "./osm-similarity.js";

const FETCH_TIMEOUT_MS = 180000;
const UPLOAD_TIMEOUT_MS = 240000;
/** A survey position must be at least this good. */
const SURVEY_MAX_ACCURACY_METERS = 15;
const SURVEY_FIX_TIMEOUT_MS = 20000;
/** How long the zoom to a selected item may take before its lift above the sheet is dropped. */
const FOCUS_SETTLE_MS = 1500;
const TARGET_ACTIVE_CLASS = "ios-glass-pill-active px-3 py-1 font-label text-label-sm";
const TARGET_IDLE_CLASS = "px-3 py-1 rounded-full text-ink-secondary font-label text-label-sm";
/** Sections drawn on the map besides the selected item. */
const DRAWN_SECTIONS = new Set(["review", "approved", "uploaded"]);

const reviewState = {
  mapId: null,
  payload: null,
  selectedItemId: null,
  /** Tag rows of the inspection card: `[{ key, value, osmValue, isNew }]`. */
  editRows: [],
  /** Tags of the table when the item was opened, so edits are known for every decision. */
  initialTags: {},
  target: "sandbox",
  /** The last similarity report of this map, and the row zoomed to. */
  similarity: null,
  selectedSimilarityId: null,
  isBusy: false,
  requestSequence: 0,
};

function currentBackendMapId() {
  const mapId = appState.activeHistoryId;
  return mapId && mapId === appState.activeScenario && !appState.standaloneGraph ? mapId : null;
}

function setMessage(text) {
  const element = $("osm-review-message");
  if (element) element.textContent = text || "";
}

function setItemMessage(text) {
  const element = $("osm-item-message");
  if (element) element.textContent = text || "";
}

function mapPath(suffix) {
  return "/api/maps/" + encodeURIComponent(reviewState.mapId) + suffix;
}

function errorText(result, fallback) {
  if (!result) return fallback + ": the TrailGraph server is not reachable";
  if (result.timedOut) return fallback + ": " + (result.json?.error || "no reply in time");
  return fallback + ": " + (result.json?.error || "HTTP " + result.status);
}

function findItem(itemId) {
  return (reviewState.payload?.items || []).find((item) => item.item_id === itemId) || null;
}

function setBusy(isBusy) {
  reviewState.isBusy = isBusy;
  for (const id of ["btn-osm-fetch", "btn-osm-compare", "btn-osm-similarity", "btn-osm-upload", "btn-osm-item-approve", "btn-osm-item-deprecate", "btn-osm-item-delete", "btn-osm-item-ignore", "btn-osm-item-survey"]) {
    const button = $(id);
    if (button && isBusy) button.setAttribute("aria-busy", "true");
    if (button && !isBusy) button.removeAttribute("aria-busy");
  }
}

// ------------------------------------------------------------------------------- list

function renderOverview() {
  const payload = reviewState.payload;
  const seedLine = $("osm-review-seed");
  if (seedLine) seedLine.textContent = describeSeed(payload?.seed);
  const countsLine = $("osm-review-counts");
  if (countsLine) countsLine.textContent = payload?.seed ? summarizeCounts(payload.counts) : "";
  const tolerance = $("osm-tolerance");
  if (tolerance && payload?.tolerance_m) tolerance.value = String(Math.round(payload.tolerance_m));
  const approvedLine = $("osm-review-approved");
  if (approvedLine) {
    const approved = payload?.approved || 0;
    approvedLine.textContent = approved + " approved change" + (approved === 1 ? "" : "s") + " ready to export";
  }
  const changeset = payload?.changesets?.[0];
  if (changeset && !$("osm-review-message")?.textContent) {
    setMessage("Last upload: changeset " + changeset.changeset_id + " (" + changeset.target + ")");
  }
  renderSections();
  renderSimilarity();
  redrawOverlay();
}

function renderSections() {
  const container = $("osm-review-sections");
  if (!container) return;
  container.replaceChildren();
  const items = reviewState.payload?.items || [];
  if (!items.length) {
    const empty = document.createElement("p");
    empty.className = "font-body text-body-sm text-ink-muted px-1";
    empty.textContent = reviewState.payload?.seed
      ? "The map and OSM agree: nothing to review."
      : "Fetch OSM to see what this map adds, corrects or no longer shows.";
    container.appendChild(empty);
    return;
  }
  for (const section of groupReviewItems(items)) {
    const details = document.createElement("details");
    details.className = "ios-glass-card px-2 py-1.5";
    details.open = section.id === "review" || section.id === "approved";
    const summary = document.createElement("summary");
    summary.className = "font-label text-label-lg px-1 py-1 cursor-pointer";
    summary.textContent = section.title + " (" + section.items.length + ")";
    details.appendChild(summary);
    const list = document.createElement("div");
    list.className = "flex flex-col gap-1 pt-1";
    for (const item of section.items) list.appendChild(buildItemRow(item));
    details.appendChild(list);
    container.appendChild(details);
  }
}

function buildItemRow(item) {
  const status = item.effective_status || item.status;
  const row = document.createElement("button");
  row.type = "button";
  row.className = "osm-review-row ios-glass";
  row.dataset.status = status;
  row.dataset.itemId = item.item_id;
  row.style.setProperty("--osm-status-color", statusStyle(status).color);
  const dot = document.createElement("span");
  dot.className = "osm-review-dot";
  dot.setAttribute("aria-hidden", "true");
  const body = document.createElement("span");
  body.className = "flex flex-col min-w-0";
  const summary = document.createElement("span");
  summary.className = "osm-review-summary font-body text-body-sm text-ink-primary";
  summary.textContent = item.summary;
  const meta = document.createElement("span");
  meta.className = "font-mono text-mono-sm text-ink-secondary";
  const decision = item.review?.decision || "pending";
  const action = item.review?.removal_action && item.review.removal_action !== "none" ? " · " + item.review.removal_action : "";
  meta.textContent =
    statusStyle(status).label + " · " + describeFeature(item) + (decision === "pending" ? "" : " · " + decision + action);
  body.append(summary, meta);
  row.append(dot, body);
  row.onclick = () => selectItem(item.item_id);
  return row;
}

function redrawOverlay() {
  const items = reviewState.payload?.items || [];
  const drawn = items
    .filter((item) => DRAWN_SECTIONS.has(reviewSectionOf(item)) || item.item_id === reviewState.selectedItemId)
    .map((item) => ({ itemId: item.item_id, shapes: overlayShapesFor(item) }));
  // Similarity rows only while the list is open, so an inspected item stands alone.
  const similarityDrawn = reviewState.selectedItemId ? [] : similarityOverlayItems(reviewState.similarity);
  if (!drawn.length && !similarityDrawn.length) {
    clearOsmMergeOverlay();
    return;
  }
  const isSimilarityRow = new Set(similarityDrawn.map((entry) => entry.itemId));
  showOsmMergeOverlay([...drawn, ...similarityDrawn], {
    selectedItemId: reviewState.selectedItemId || reviewState.selectedSimilarityId,
    onSelect: (itemId) => (isSimilarityRow.has(itemId) ? selectSimilarityRow(itemId) : selectItem(itemId)),
  });
}

// ------------------------------------------------------------------------------- similarity

function renderSimilarity() {
  const report = reviewState.similarity;
  const summary = $("osm-similarity-summary");
  if (summary) summary.textContent = report ? describeSimilarity(report) : "";
  const detail = $("osm-similarity-detail");
  if (detail) {
    const lines = report ? [describeTolerance(report), describeDetectionCheck(report.detection_check)].filter(Boolean) : [];
    detail.replaceChildren(
      ...lines.map((text) => {
        const line = document.createElement("p");
        line.textContent = text;
        return line;
      }),
    );
  }
  const container = $("osm-similarity-sections");
  if (!container) return;
  container.replaceChildren();
  for (const section of similaritySections(report)) {
    const details = document.createElement("details");
    details.className = "ios-glass-card px-2 py-1.5";
    details.open = section.id === "check" && section.rows.length > 0;
    const heading = document.createElement("summary");
    heading.className = "font-label text-label-lg px-1 py-1 cursor-pointer";
    heading.textContent = section.title + " (" + section.total + ")";
    details.appendChild(heading);
    const list = document.createElement("div");
    list.className = "flex flex-col gap-1 pt-1";
    if (!section.rows.length) {
      const empty = document.createElement("p");
      empty.className = "font-body text-body-sm text-ink-muted px-1";
      empty.textContent = section.id === "check" ? "None: every stretch OSM lacks has a loose end" : "None";
      list.appendChild(empty);
    }
    for (const row of section.rows) list.appendChild(buildSimilarityRow(row));
    if (section.total > section.rows.length) {
      const more = document.createElement("p");
      more.className = "font-body text-body-sm text-ink-muted px-1";
      more.textContent = "The " + section.rows.length + " longest of " + section.total + " are listed";
      list.appendChild(more);
    }
    details.appendChild(list);
    container.appendChild(details);
  }
}

function buildSimilarityRow(row) {
  const style = SIMILARITY_STYLES[row.section];
  const button = document.createElement("button");
  button.type = "button";
  button.className = "osm-review-row ios-glass";
  button.dataset.itemId = row.id;
  button.style.setProperty("--osm-status-color", style.color);
  const dot = document.createElement("span");
  dot.className = "osm-review-dot";
  dot.setAttribute("aria-hidden", "true");
  const body = document.createElement("span");
  body.className = "flex flex-col min-w-0";
  const summary = document.createElement("span");
  summary.className = "osm-review-summary font-body text-body-sm text-ink-primary";
  summary.textContent = row.summary;
  const meta = document.createElement("span");
  meta.className = "font-mono text-mono-sm text-ink-secondary";
  meta.textContent = style.label + " · " + row.meta;
  body.append(summary, meta);
  button.append(dot, body);
  button.onclick = () => selectSimilarityRow(row.id);
  return button;
}

function selectSimilarityRow(rowId) {
  const row = findSimilarityRow(reviewState.similarity, rowId);
  if (!row) return;
  reviewState.selectedSimilarityId = rowId;
  redrawOverlay();
  focusItem({ item_id: rowId, trailgraph_lines: row.lines }, () => reviewState.selectedSimilarityId === rowId);
}

async function checkSimilarity() {
  if (reviewState.isBusy || !reviewState.mapId) return;
  setBusy(true);
  const sequence = ++reviewState.requestSequence;
  const hasSeed = Boolean(reviewState.payload?.seed);
  setMessage(hasSeed ? "Comparing the traced trails with OSM…" : "Fetching OpenStreetMap inside this map's bounds (Overpass, up to 2 min)…");
  const result = await postJson(mapPath("/osm-similarity"), {}, FETCH_TIMEOUT_MS);
  setBusy(false);
  if (sequence !== reviewState.requestSequence) return;
  if (!result || !result.ok) {
    setMessage(errorText(result, "Similarity check failed"));
    return;
  }
  reviewState.similarity = result.json;
  reviewState.selectedSimilarityId = null;
  setMessage("");
  renderSimilarity();
  redrawOverlay();
  // A first fetch also set up the review: show it.
  if (result.json.osm_source === "overpass") loadReview();
}

// ------------------------------------------------------------------------------- inspection card

function showListPanel() {
  reviewState.selectedItemId = null;
  reviewState.selectedSimilarityId = null;
  $("osm-review-item-panel")?.classList.add("hidden");
  $("osm-review-item-panel")?.classList.remove("flex");
  $("osm-review-list-panel")?.classList.remove("hidden");
  $("btn-osm-review-back")?.classList.add("hidden");
  const title = $("osm-review-title");
  if (title) title.textContent = "OSM Merge Review";
  redrawOverlay();
}

function selectItem(itemId) {
  const item = findItem(itemId);
  if (!item) return;
  reviewState.selectedItemId = itemId;
  reviewState.selectedSimilarityId = null;
  const proposed = item.final_tags || item.proposed_tags || {};
  reviewState.initialTags = { ...proposed };
  reviewState.editRows = buildTagDiffRows(item, proposed).map((row) => ({
    key: row.key,
    value: row.proposedValue ?? "",
    osmValue: row.osmValue,
    isNew: false,
  }));
  $("osm-review-list-panel")?.classList.add("hidden");
  const panel = $("osm-review-item-panel");
  panel?.classList.remove("hidden");
  panel?.classList.add("flex");
  $("btn-osm-review-back")?.classList.remove("hidden");
  setItemMessage("");
  renderItem(item);
  redrawOverlay();
  focusItem(item);
}

/** Zoom to the item, then lift it above the sheet so it is not hidden under the card. */
function focusItem(item, isStillSelected = () => reviewState.selectedItemId === item.item_id) {
  const points = focusLatLngs(item);
  if (!points.length) return;
  const sheetPanel = $("osm-review-sheet")?.firstElementChild;
  const sheetHeight = sheetPanel ? sheetPanel.getBoundingClientRect().height : 0;
  const liftAboveSheet = () => {
    clearTimeout(liftExpiry);
    if (isStillSelected() && sheetHeight > 0) map.panBy([0, Math.round(sheetHeight / 2)], { animate: true });
  };
  // The view may already fit (no moveend): drop the handler so a later move is not shifted.
  const liftExpiry = setTimeout(() => map.off("moveend", liftAboveSheet), FOCUS_SETTLE_MS);
  map.once("moveend", liftAboveSheet);
  fitLatLngsIntoView(points, { maxZoom: 18, onlyIfHidden: false, paddingFraction: 0.1 });
}

function renderItem(item) {
  const status = item.effective_status || item.status;
  const style = statusStyle(status);
  const title = $("osm-review-title");
  if (title) title.textContent = item.name || describeFeature(item);
  const chip = $("osm-item-status");
  if (chip) {
    chip.textContent = style.label;
    chip.dataset.status = status;
    chip.style.setProperty("--osm-status-color", style.color);
  }
  const reference = $("osm-item-osm-ref");
  if (reference) {
    reference.textContent = item.osm
      ? item.osm.osm_type + "/" + item.osm.osm_id + " v" + item.osm.version
      : "not in OSM · position from the " + item.position_source;
  }
  const summary = $("osm-item-summary");
  if (summary) summary.textContent = item.summary;

  const geometryText = describeGeometry(item);
  const geometryLine = $("osm-item-geometry");
  if (geometryLine) {
    geometryLine.textContent = geometryText || "";
    geometryLine.classList.toggle("hidden", !geometryText);
  }
  const canApplyGeometry = Boolean(item.geometry && item.osm && !item.is_area && !item.geometry.is_verified);
  const geometryRow = $("osm-item-apply-geometry-row");
  if (geometryRow) {
    geometryRow.classList.toggle("hidden", !canApplyGeometry);
    geometryRow.classList.toggle("flex", canApplyGeometry);
  }
  const geometryToggle = $("osm-item-apply-geometry");
  if (geometryToggle) geometryToggle.checked = Boolean(item.review?.apply_geometry);
  $("btn-osm-item-survey")?.classList.toggle("hidden", !item.item_id.startsWith("poi:"));

  renderTagTable();
  renderPresets();
  $("btn-osm-item-add-tag")?.classList.toggle("hidden", isConfirmedDeletion(item));
  const note = $("osm-item-note");
  if (note) note.value = item.review?.note || "";

  const decisions = availableDecisions(item);
  const setButton = (id, isEnabled, titleText = "") => {
    const button = $(id);
    if (!button) return;
    button.disabled = !isEnabled;
    button.title = titleText;
    button.classList.toggle("opacity-50", !isEnabled);
  };
  setButton("btn-osm-item-approve", decisions.approve, decisions.approve ? "" : "Choose deprecate or delete for a missing feature");
  setButton("btn-osm-item-deprecate", decisions.deprecate, decisions.deprecate ? "" : "Only features in OSM can be deprecated");
  setButton("btn-osm-item-delete", decisions.delete, decisions.deleteBlocker ? "Cannot delete: " + decisions.deleteBlocker : "");
  setButton("btn-osm-item-ignore", decisions.ignore);
  $("btn-osm-item-reset")?.classList.toggle("hidden", !decisions.reset);
  if (decisions.deleteBlocker) setItemMessage("Delete is off: " + decisions.deleteBlocker + ". Deprecate keeps it safe.");
  if (item.review?.decision === "uploaded") setItemMessage("Uploaded to OSM. Fetch OSM again to review it anew.");
}

function isConfirmedDeletion(item) {
  return Boolean(item && item.review?.removal_action === "delete" && item.review?.decision !== "pending" && item.review?.decision !== "ignored");
}

function renderTagTable() {
  const body = $("osm-item-tags");
  if (!body) return;
  body.replaceChildren();
  const deleting = isConfirmedDeletion(findItem(reviewState.selectedItemId));
  reviewState.editRows.forEach((row, rowIndex) => {
    const tableRow = document.createElement("tr");
    const isChanged = (row.osmValue ?? "") !== row.value;
    tableRow.classList.toggle("is-changed", isChanged);
    const keyCell = document.createElement("td");
    if (row.isNew) {
      const keyInput = document.createElement("input");
      keyInput.value = row.key;
      keyInput.placeholder = "key";
      keyInput.setAttribute("aria-label", "Tag key");
      keyInput.oninput = () => {
        reviewState.editRows[rowIndex].key = keyInput.value;
      };
      keyCell.appendChild(keyInput);
    } else {
      keyCell.textContent = row.key;
    }
    const osmCell = document.createElement("td");
    osmCell.textContent = row.osmValue ?? "—";
    const valueCell = document.createElement("td");
    if (deleting) {
      valueCell.textContent = "deleted";
      valueCell.classList.add("is-deleted");
      tableRow.append(keyCell, osmCell, valueCell);
      body.appendChild(tableRow);
      return;
    }
    const valueInput = document.createElement("input");
    valueInput.value = row.value;
    valueInput.placeholder = row.osmValue != null ? "(remove)" : "value";
    valueInput.setAttribute("aria-label", "Proposed value of " + (row.key || "new tag"));
    valueInput.oninput = () => {
      reviewState.editRows[rowIndex].value = valueInput.value;
      tableRow.classList.toggle("is-changed", (row.osmValue ?? "") !== valueInput.value);
    };
    valueCell.appendChild(valueInput);
    tableRow.append(keyCell, osmCell, valueCell);
    body.appendChild(tableRow);
  });
}

function renderPresets() {
  const container = $("osm-item-presets");
  if (!container) return;
  container.replaceChildren();
  const item = findItem(reviewState.selectedItemId);
  if (!item || !item.osm || isConfirmedDeletion(item)) return;
  for (const preset of CLOSURE_TAG_PRESETS) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "ios-glass-btn px-2.5 py-1 font-label text-label-sm";
    button.textContent = preset.label + " (" + preset.key + "=" + preset.value + ")";
    button.onclick = () => {
      const existing = reviewState.editRows.find((row) => row.key === preset.key);
      if (existing) existing.value = preset.value;
      else reviewState.editRows.push({ key: preset.key, value: preset.value, osmValue: null, isNew: false });
      renderTagTable();
    };
    container.appendChild(button);
  }
}

function editedTags() {
  const tags = {};
  for (const row of reviewState.editRows) {
    const key = String(row.key || "").trim();
    if (key) tags[key] = String(row.value ?? "").trim();
  }
  return tags;
}

/** Overrides for `removalAction`: approve edits the proposal, deprecate/delete keep only the user's own edits. */
function overridesFor(item, removalAction) {
  const edits = editedTags();
  if (removalAction === "none") return tagOverridesFromEdits(baseTagsFor(item, "none"), edits);
  const userEdits = tagOverridesFromEdits(reviewState.initialTags, edits);
  const base = baseTagsFor(item, removalAction);
  const overrides = {};
  for (const [key, value] of Object.entries(userEdits)) {
    if (value === "" ? Object.hasOwn(base, key) : base[key] !== value) overrides[key] = value;
  }
  return overrides;
}

async function sendDecision(decision, { surveyPosition } = {}) {
  const item = findItem(reviewState.selectedItemId);
  if (!item || reviewState.isBusy) return;
  const removalAction = decision === "deprecate" ? "deprecate" : decision === "delete" ? "delete" : "none";
  const geometryToggle = $("osm-item-apply-geometry");
  const body = buildReviewRequest(item.item_id, decision, {
    tagOverrides: decision === "reset" || decision === "ignore" ? undefined : overridesFor(item, removalAction),
    applyGeometry: geometryToggle && !$("osm-item-apply-geometry-row")?.classList.contains("hidden") ? geometryToggle.checked : undefined,
    note: $("osm-item-note")?.value,
    surveyPosition,
  });
  setBusy(true);
  setItemMessage(surveyPosition ? "Moving the place to your position and comparing again…" : "Saving…");
  const result = await postJson(mapPath("/osm-review"), body, FETCH_TIMEOUT_MS);
  setBusy(false);
  if (!result || !result.ok) {
    setItemMessage(errorText(result, "Not saved"));
    return;
  }
  reviewState.payload = result.json;
  renderOverview();
  const updated = findItem(item.item_id);
  if (!updated) {
    showListPanel();
    setMessage("Saved; the item left the comparison");
    return;
  }
  selectItem(item.item_id);
  const messages = {
    approve: "Approved: it will be in the next export or upload",
    deprecate: "Deprecation confirmed: OSM keeps the feature with lifecycle tags",
    delete: "Deletion confirmed: it will be removed from OSM on upload",
    ignore: "Ignored: OSM stays as it is",
    reset: "Decision reset",
    pending: "Position surveyed",
  };
  setItemMessage(messages[decision] || "Saved");
}

function readSurveyFix() {
  return new Promise((resolve, reject) => {
    if (!navigator.geolocation) {
      reject(new Error("this device has no GPS access"));
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (position) => resolve(position.coords),
      (error) => reject(new Error(error.message || "no GPS fix")),
      { enableHighAccuracy: true, timeout: SURVEY_FIX_TIMEOUT_MS, maximumAge: 0 },
    );
  });
}

async function surveyHere() {
  const item = findItem(reviewState.selectedItemId);
  if (!item || reviewState.isBusy) return;
  setItemMessage("Waiting for a fresh GPS fix…");
  let coords;
  try {
    coords = await readSurveyFix();
  } catch (error) {
    setItemMessage("No survey position: " + error.message);
    return;
  }
  if (!(coords.accuracy <= SURVEY_MAX_ACCURACY_METERS)) {
    setItemMessage(
      "GPS accuracy ±" + Math.round(coords.accuracy) + " m is too coarse for a survey (needs ±" + SURVEY_MAX_ACCURACY_METERS + " m): step into the open and try again",
    );
    return;
  }
  await sendDecision("pending", {
    surveyPosition: { lat: coords.latitude, lon: coords.longitude, accuracyM: coords.accuracy },
  });
}

// ------------------------------------------------------------------------------- server calls

async function loadReview() {
  const sequence = ++reviewState.requestSequence;
  setMessage("Loading the OSM review…");
  const result = await getJson(mapPath("/osm-review"));
  if (sequence !== reviewState.requestSequence) return;
  if (!result || !result.ok) {
    setMessage(errorText(result, "Could not load the review"));
    return;
  }
  reviewState.payload = result.json;
  setMessage("");
  renderOverview();
}

function toleranceMeters() {
  const value = Number($("osm-tolerance")?.value);
  return Number.isFinite(value) && value > 0 ? value : undefined;
}

async function fetchAndCompare() {
  if (reviewState.isBusy) return;
  setBusy(true);
  const sequence = ++reviewState.requestSequence;
  setMessage("Fetching OpenStreetMap inside this map's bounds (Overpass, up to 2 min)…");
  const result = await postJson(mapPath("/osm-seed"), { tolerance_m: toleranceMeters() }, FETCH_TIMEOUT_MS);
  setBusy(false);
  if (sequence !== reviewState.requestSequence) return;
  if (!result || !result.ok) {
    setMessage(errorText(result, "OSM fetch failed"));
    return;
  }
  reviewState.payload = result.json;
  setMessage("Compared with " + (result.json.seed?.element_count ?? 0) + " OSM elements");
  renderOverview();
}

async function compareAgain() {
  if (reviewState.isBusy) return;
  setBusy(true);
  const sequence = ++reviewState.requestSequence;
  setMessage("Comparing…");
  const result = await postJson(mapPath("/osm-diff"), { tolerance_m: toleranceMeters() }, FETCH_TIMEOUT_MS);
  setBusy(false);
  if (sequence !== reviewState.requestSequence) return;
  if (!result || !result.ok) {
    setMessage(errorText(result, "Comparison failed"));
    return;
  }
  reviewState.payload = result.json;
  setMessage("Compared again; your decisions were kept");
  renderOverview();
}

async function exportFile(format) {
  if (!reviewState.mapId) return;
  if (!(reviewState.payload?.approved > 0) && format !== "geojson") {
    setMessage("Nothing approved yet: the file would change nothing");
    return;
  }
  const path = format === "osc" ? mapPath("/export-osc") : mapPath("/export-osm?format=" + (format === "geojson" ? "geojson" : "josm"));
  setMessage("Preparing " + exportFileName(reviewState.mapId, format) + "…");
  const result = await getJson(path);
  if (!result || !result.ok) {
    setMessage(errorText(result, "Export failed"));
    return;
  }
  const mimeType = format === "geojson" ? "application/geo+json" : "application/xml";
  setMessage(await saveTextFile(exportFileName(reviewState.mapId, format), result.text, mimeType));
}

function renderTarget() {
  const isProduction = reviewState.target === "production";
  const sandbox = $("osm-target-sandbox");
  const production = $("osm-target-production");
  if (sandbox) sandbox.className = isProduction ? TARGET_IDLE_CLASS : TARGET_ACTIVE_CLASS;
  if (production) production.className = isProduction ? TARGET_ACTIVE_CLASS : TARGET_IDLE_CLASS;
  const confirmRow = $("osm-confirm-production-row");
  if (confirmRow) {
    confirmRow.classList.toggle("hidden", !isProduction);
    confirmRow.classList.toggle("flex", isProduction);
  }
  if (!isProduction && $("osm-confirm-production")) $("osm-confirm-production").checked = false;
}

async function uploadChangeset() {
  if (reviewState.isBusy) return;
  const fields = {
    accessToken: $("osm-access-token")?.value,
    changesetComment: $("osm-changeset-comment")?.value,
    target: reviewState.target,
    confirmProduction: Boolean($("osm-confirm-production")?.checked),
  };
  const problem = validateUploadRequest(fields);
  if (problem) {
    setMessage(problem);
    return;
  }
  if (!(reviewState.payload?.approved > 0)) {
    setMessage("Nothing approved to upload");
    return;
  }
  setBusy(true);
  setMessage("Uploading " + reviewState.payload.approved + " change(s) to the " + (fields.target === "production" ? "live OpenStreetMap" : "OSM sandbox") + "…");
  const result = await postJson(mapPath("/osm-upload"), buildUploadRequest(fields), UPLOAD_TIMEOUT_MS);
  setBusy(false);
  if (!result || !result.ok) {
    setMessage(errorText(result, "Upload failed"));
    return;
  }
  const tokenInput = $("osm-access-token");
  if (tokenInput) tokenInput.value = "";
  reviewState.payload = result.json.review;
  const counts = result.json.counts || {};
  setMessage(
    "Changeset " +
      result.json.changeset_id +
      " uploaded (" +
      counts.create +
      " created, " +
      counts.modify +
      " modified, " +
      counts.delete +
      " deleted)" +
      (result.json.skipped?.length ? "; " + result.json.skipped.length + " skipped" : "") +
      (result.json.url ? " · " + result.json.url : ""),
  );
  showToast("OSM changeset " + result.json.changeset_id + " uploaded");
  renderOverview();
}

// ------------------------------------------------------------------------------- open / close

export function openOsmReview() {
  const mapId = currentBackendMapId();
  if (!mapId) {
    showToast("Open a saved server map to compare it with OpenStreetMap");
    return;
  }
  const sheet = $("osm-review-sheet");
  if (!sheet) return;
  if (reviewState.mapId !== mapId) {
    reviewState.payload = null;
    reviewState.similarity = null;
    reviewState.mapId = mapId;
  }
  $("history-sheet")?.classList.add("hidden");
  sheet.classList.remove("hidden");
  showListPanel();
  setMessage("");
  renderTarget();
  renderOverview();
  loadReview();
}

export function closeOsmReview() {
  $("osm-review-sheet")?.classList.add("hidden");
  reviewState.selectedItemId = null;
  reviewState.selectedSimilarityId = null;
  reviewState.requestSequence += 1;
  const tokenInput = $("osm-access-token");
  if (tokenInput) tokenInput.value = "";
  clearOsmMergeOverlay();
}

export function initOsmReview() {
  const bind = (id, handler) => {
    const element = $(id);
    if (element) element.onclick = handler;
  };
  bind("btn-open-osm-review", openOsmReview);
  bind("btn-close-osm-review", closeOsmReview);
  bind("btn-osm-review-back", showListPanel);
  bind("btn-osm-fetch", fetchAndCompare);
  bind("btn-osm-compare", compareAgain);
  bind("btn-osm-similarity", checkSimilarity);
  bind("btn-osm-export-osc", () => exportFile("osc"));
  bind("btn-osm-export-josm", () => exportFile("josm"));
  bind("btn-osm-export-geojson", () => exportFile("geojson"));
  bind("btn-osm-upload", uploadChangeset);
  bind("osm-target-sandbox", () => {
    reviewState.target = "sandbox";
    renderTarget();
  });
  bind("osm-target-production", () => {
    reviewState.target = "production";
    renderTarget();
  });
  bind("btn-osm-item-approve", () => sendDecision("approve"));
  bind("btn-osm-item-deprecate", () => sendDecision("deprecate"));
  bind("btn-osm-item-delete", () => sendDecision("delete"));
  bind("btn-osm-item-ignore", () => sendDecision("ignore"));
  bind("btn-osm-item-reset", () => sendDecision("reset"));
  bind("btn-osm-item-survey", surveyHere);
  bind("btn-osm-item-add-tag", () => {
    reviewState.editRows.push({ key: "", value: "", osmValue: null, isNew: true });
    renderTagTable();
  });
  window.addEventListener(MAP_CHANGING_EVENT, () => {
    if (!$("osm-review-sheet")?.classList.contains("hidden")) closeOsmReview();
    reviewState.mapId = null;
    reviewState.payload = null;
    reviewState.similarity = null;
  });
}
