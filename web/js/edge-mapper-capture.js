/**
 * Capture panel of the Edge Mapper tab: photos, a quick preset or a note and sign text, offline
 * tag suggestions, the ranked tag picker, the distance to the feature (or a pin placed on the
 * map) and saving the record (`POST /api/edge/records`).
 */

import { checkTags, createRecord, inferCapture, rankTags } from "./edge-mapper-api.js";
import { escapeHtml, formatCoordinate, parseTagText, tagsToText } from "./edge-mapper-format.js";
import {
  EDGE_DATA_CHANGED_EVENT,
  cancelPlacement,
  edgeState,
  findTrailView,
  openRecord,
  photoUploadFromDataUrl,
  readFileAsDataUrl,
  reloadEdgeData,
  setEdgeMessage,
  showEdgeToast,
  startPlacement,
} from "./edge-mapper-shared.js";

const TAG_SUGGESTION_LIMIT = 40;
const RANK_DELAY_MS = 250;

const captureState = {
  /** `{ dataUrl, upload }` per picked photo, in order. */
  photos: [],
  presetId: null,
  /** Position tapped on the map, `{ latitude, longitude }`, or `null` for live GPS. */
  manualPin: null,
  /** Distance moved by hand: later suggestions do not overwrite it. */
  distanceSetByHand: false,
  rankTimer: null,
};

const element = (id) => document.getElementById(id);

function currentTags() {
  return parseTagText(element("edge-capture-tags").value).tags;
}

function setTags(tags) {
  element("edge-capture-tags").value = tagsToText(tags);
  refreshTagNotices();
  scheduleRanking();
}

function setDistance(meters, { byHand = false } = {}) {
  const slider = element("edge-capture-distance");
  const clamped = Math.max(0, Math.min(Number(slider.max), Math.round(meters)));
  slider.value = String(clamped);
  element("edge-capture-distance-value").textContent = clamped + " m";
  if (byHand) captureState.distanceSetByHand = true;
}

function renderThumbnails() {
  const container = element("edge-capture-thumbnails");
  container.innerHTML = "";
  captureState.photos.forEach((photo, index) => {
    const wrapper = document.createElement("div");
    wrapper.className = "relative shrink-0";
    const image = document.createElement("img");
    image.src = photo.dataUrl;
    image.alt = "Photo " + (index + 1);
    image.className = "edge-thumbnail" + (index === 0 ? " is-main" : "");
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "absolute -top-1 -right-1 ios-glass-btn w-6 h-6 text-[12px]";
    remove.setAttribute("aria-label", "Remove photo " + (index + 1));
    remove.textContent = "×";
    remove.addEventListener("click", () => {
      captureState.photos.splice(index, 1);
      renderThumbnails();
    });
    wrapper.append(image, remove);
    container.appendChild(wrapper);
  });
}

function renderPresets() {
  const container = element("edge-presets");
  container.innerHTML = "";
  for (const preset of edgeState.catalog.presets || []) {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.presetId = preset.id;
    button.className = "ios-glass-btn px-2.5 py-1 font-label text-label-sm";
    button.textContent = preset.label;
    button.title = preset.summary;
    button.addEventListener("click", () => choosePreset(preset));
    container.appendChild(button);
  }
}

function choosePreset(preset) {
  const isSame = captureState.presetId === preset.id;
  captureState.presetId = isSame ? null : preset.id;
  for (const button of element("edge-presets").children) {
    button.classList.toggle("ios-glass-btn-primary", button.dataset.presetId === captureState.presetId);
  }
  if (isSame) return;
  const tags = { ...currentTags() };
  for (const [key, value] of preset.tags) tags[key] = value;
  setTags(tags);
  if (!captureState.distanceSetByHand) setDistance(preset.default_offset_meters);
  element("edge-capture-summary").textContent = preset.summary;
  if (preset.is_trail_preset && edgeState.activeTrailId) element("edge-capture-on-route").checked = true;
}

function captureSignals() {
  const signText = element("edge-capture-sign").value;
  return {
    text_lines: signText.split(/\r?\n/).map((line) => line.trim()).filter(Boolean),
    user_hint: element("edge-capture-hint").value.trim() || null,
    preset_id: captureState.presetId,
    heading_degrees: Number.isFinite(edgeState.headingDegrees) ? edgeState.headingDegrees : null,
    is_on_trail: element("edge-capture-on-route").checked,
  };
}

function capturePosition() {
  if (captureState.manualPin) return captureState.manualPin;
  if (edgeState.liveFix) return { latitude: edgeState.liveFix.latitude, longitude: edgeState.liveFix.longitude };
  return null;
}

async function suggestTags() {
  setEdgeMessage("edge-capture-message", "Suggesting tags…", "working");
  try {
    const position = capturePosition();
    const inference = await inferCapture({
      ...captureSignals(),
      latitude: position ? position.latitude : null,
      longitude: position ? position.longitude : null,
    });
    setTags({ ...currentTags(), ...inference.tags });
    if (!captureState.distanceSetByHand) setDistance(inference.estimated_offset_meters);
    element("edge-capture-summary").textContent = [inference.summary, inference.distance_reasoning].filter(Boolean).join(" · ");
    setEdgeMessage("edge-capture-message", "Suggested offline: check the tags before saving.", "success");
  } catch (error) {
    setEdgeMessage("edge-capture-message", error.message, "error");
  }
}

async function refreshTagNotices() {
  const notice = element("edge-capture-tag-notice");
  const tags = currentTags();
  if (!Object.keys(tags).length) {
    notice.textContent = "";
    return;
  }
  try {
    const check = await checkTags(tags);
    notice.textContent = check.notices.length ? check.notices.length + " tag notice" + (check.notices.length === 1 ? "" : "s") : "";
    notice.title = check.notices.map((item) => item.key + "=" + item.value + ": " + item.reason).join("\n");
  } catch {
    notice.textContent = "";
  }
}

function draftRecordForRanking() {
  const position = capturePosition() || { latitude: 0, longitude: 0 };
  const now = Date.now();
  return {
    id: "draft",
    created_at: now,
    updated_at: now,
    latitude: position.latitude,
    longitude: position.longitude,
    heading_degrees: edgeState.headingDegrees,
    osm_type: "node",
    summary: element("edge-capture-hint").value,
    tags: currentTags(),
    detected_labels: [],
    tag_candidates: {},
    ai_source: "manual",
    status: "draft_offline",
    notes: element("edge-capture-sign").value,
    trail_id: element("edge-capture-on-route").checked ? edgeState.activeTrailId : null,
  };
}

function scheduleRanking() {
  clearTimeout(captureState.rankTimer);
  captureState.rankTimer = setTimeout(renderTagSuggestions, RANK_DELAY_MS);
}

async function renderTagSuggestions() {
  const container = element("edge-tag-suggestions");
  try {
    const { ranked } = await rankTags({
      record: draftRecordForRanking(),
      query: element("edge-tag-search").value.trim() || null,
      category: element("edge-tag-category").value || "All",
      limit: TAG_SUGGESTION_LIMIT,
    });
    const tags = currentTags();
    container.innerHTML = "";
    for (const item of ranked) {
      const { key, value, label, requires_custom_value: needsValueInput } = item.entry;
      if (tags[key] === value) continue;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "ios-glass-btn justify-between w-full px-2.5 py-1 text-left";
      button.innerHTML =
        '<span class="min-w-0 truncate font-body text-body-sm">' +
        escapeHtml(label) +
        ' <span class="font-mono text-mono-sm text-accent-cyan">' +
        escapeHtml(key + "=" + value) +
        "</span></span>" +
        '<span class="shrink-0 font-mono text-mono-sm text-ink-muted">' +
        item.probability_percent +
        "%</span>";
      button.title = item.match_reason;
      button.addEventListener("click", () => {
        const nextTags = { ...currentTags(), [key]: value };
        setTags(nextTags);
        if (needsValueInput) showEdgeToast("Replace the example value of " + key + " with what you see");
      });
      container.appendChild(button);
    }
    if (!container.children.length) {
      container.innerHTML = '<p class="font-body text-body-sm text-ink-muted">No other tag matches.</p>';
    }
  } catch (error) {
    container.innerHTML = '<p class="font-body text-body-sm text-coral-north">' + escapeHtml(error.message) + "</p>";
  }
}

/** Refresh the position line and the route checkbox (called on each GPS fix and data change). */
export function refreshCapturePosition() {
  const line = element("edge-capture-position");
  if (!line) return;
  if (captureState.manualPin) {
    line.textContent = "Pin: " + formatCoordinate(captureState.manualPin.latitude, captureState.manualPin.longitude);
  } else if (edgeState.liveFix) {
    line.textContent =
      "GPS: " + formatCoordinate(edgeState.liveFix.latitude, edgeState.liveFix.longitude) + " ±" + Math.round(edgeState.liveFix.accuracy_meters) + " m";
  } else {
    line.textContent = "Waiting for GPS";
  }
  const routeCheckbox = element("edge-capture-on-route");
  const activeTrail = edgeState.activeTrailId ? findTrailView(edgeState.activeTrailId) : null;
  routeCheckbox.disabled = !activeTrail;
  if (!activeTrail) routeCheckbox.checked = false;
  element("edge-capture-on-route-label").textContent = activeTrail
    ? "Attach to " + activeTrail.trail.name
    : "Attach to a route (start one in Routes)";
  element("edge-capture-place").querySelector("span:last-child").textContent = captureState.manualPin
    ? "Use live GPS"
    : "Place on map instead";
}

function resetCaptureForm() {
  captureState.photos = [];
  captureState.presetId = null;
  captureState.manualPin = null;
  captureState.distanceSetByHand = false;
  renderThumbnails();
  for (const button of element("edge-presets").children) button.classList.remove("ios-glass-btn-primary");
  element("edge-capture-hint").value = "";
  element("edge-capture-sign").value = "";
  element("edge-capture-summary").textContent = "";
  setTags({});
  setDistance(6);
  refreshCapturePosition();
}

async function saveCapture() {
  const { tags, invalidLines } = parseTagText(element("edge-capture-tags").value);
  if (invalidLines.length) {
    setEdgeMessage("edge-capture-message", "Fix these tag lines first: " + invalidLines.join(", "), "error");
    return;
  }
  const position = capturePosition();
  const hasPhotoGps = captureState.photos.length > 0;
  if (!position && !hasPhotoGps) {
    setEdgeMessage("edge-capture-message", "No position yet: allow location, add a photo with GPS, or place the pin on the map.", "error");
    return;
  }
  const saveButton = element("edge-capture-save");
  saveButton.disabled = true;
  setEdgeMessage("edge-capture-message", "Saving…", "working");
  try {
    const live = edgeState.liveFix;
    const view = await createRecord({
      latitude: position ? position.latitude : null,
      longitude: position ? position.longitude : null,
      accuracy_meters: captureState.manualPin ? null : live ? live.accuracy_meters : null,
      heading_degrees: Number.isFinite(edgeState.headingDegrees) ? edgeState.headingDegrees : null,
      is_manual_pin: Boolean(captureState.manualPin),
      photos: captureState.photos.map((photo) => photo.upload),
      signals: captureSignals(),
      tags: Object.keys(tags).length ? tags : null,
      trail_id: element("edge-capture-on-route").checked ? edgeState.activeTrailId : null,
      estimated_offset_meters: Number(element("edge-capture-distance").value),
    });
    resetCaptureForm();
    await reloadEdgeData();
    setEdgeMessage("edge-capture-message", "Saved " + view.display_name + ".", "success");
    showEdgeToast("Saved " + view.display_name);
    openRecord(view.record.id);
  } catch (error) {
    setEdgeMessage("edge-capture-message", error.message, "error");
  } finally {
    saveButton.disabled = false;
  }
}

async function addPhotos(fileList) {
  for (const file of Array.from(fileList || [])) {
    try {
      const dataUrl = await readFileAsDataUrl(file);
      captureState.photos.push({ dataUrl, upload: photoUploadFromDataUrl(dataUrl, file.lastModified || Date.now()) });
    } catch (error) {
      setEdgeMessage("edge-capture-message", error.message, "error");
    }
  }
  renderThumbnails();
}

function togglePlacement() {
  if (captureState.manualPin) {
    captureState.manualPin = null;
    refreshCapturePosition();
    scheduleRanking();
    return;
  }
  startPlacement("Tap the map where the feature stands", (latitude, longitude) => {
    captureState.manualPin = { latitude, longitude };
    refreshCapturePosition();
    scheduleRanking();
  });
}

/** Mark the next capture as part of the route being recorded and open the panel. */
export function prepareRouteCapture() {
  if (edgeState.activeTrailId) element("edge-capture-on-route").checked = true;
}

export function initCapturePanel() {
  renderPresets();
  const categorySelect = element("edge-tag-category");
  categorySelect.innerHTML = "";
  for (const category of edgeState.catalog.categories || ["All"]) {
    const option = document.createElement("option");
    option.value = category;
    option.textContent = category;
    categorySelect.appendChild(option);
  }
  element("edge-capture-photos").addEventListener("change", (event) => {
    addPhotos(event.target.files);
    event.target.value = "";
  });
  element("edge-capture-suggest").addEventListener("click", suggestTags);
  element("edge-capture-tags").addEventListener("input", () => {
    refreshTagNotices();
    scheduleRanking();
  });
  element("edge-capture-hint").addEventListener("input", scheduleRanking);
  element("edge-tag-search").addEventListener("input", scheduleRanking);
  categorySelect.addEventListener("change", scheduleRanking);
  element("edge-capture-distance").addEventListener("input", (event) => setDistance(Number(event.target.value), { byHand: true }));
  element("edge-capture-place").addEventListener("click", () => {
    cancelPlacement();
    togglePlacement();
  });
  element("edge-capture-save").addEventListener("click", saveCapture);
  window.addEventListener(EDGE_DATA_CHANGED_EVENT, refreshCapturePosition);
  setDistance(6);
  refreshCapturePosition();
  renderTagSuggestions();
}
