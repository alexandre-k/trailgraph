/**
 * Records panel of the Edge Mapper tab: the list with status filters and selection, the
 * OpenStreetMap duplicate check, export (.osm, GPX, GeoJSON), publishing one changeset, and the
 * record sheet (photos, position, tags with Auto-Fix, Before / After review of suggestions).
 */

import {
  addRecordPhoto,
  applyAiProposal,
  checkDuplicates,
  checkTags,
  deleteRecord,
  fetchExportText,
  recordPhotoPath,
  requestAiProposal,
  updateRecord,
  uploadToOsm,
} from "./edge-mapper-api.js";
import {
  EXPORT_FORMATS,
  RECORD_FILTERS,
  RECORD_STATUS_LABELS,
  buildApprovalBody,
  buildExportFileName,
  buildExportPath,
  countRecordsByStatus,
  escapeHtml,
  filterRecords,
  formatCoordinate,
  formatTimestamp,
  parseTagText,
  tagsToText,
  uploadFormProblem,
} from "./edge-mapper-format.js";
import {
  EDGE_DATA_CHANGED_EVENT,
  EDGE_OPEN_RECORD_EVENT,
  cancelPlacement,
  clearHighlight,
  edgeState,
  findRecordView,
  highlightRecord,
  photoUploadFromDataUrl,
  readFileAsDataUrl,
  reloadEdgeData,
  setEdgeMessage,
  setFlexVisible,
  showEdgeToast,
  startPlacement,
} from "./edge-mapper-shared.js";
import { getBackendAssetUrl } from "./endpoints.js";
import { writeClipboardText } from "./clipboard.js";
import { saveTextFile } from "./share-ui.js";

const recordsState = {
  filter: "all",
  openRecordId: null,
  /** Diff of the review in progress (`POST …/ai-proposal`), `null` when none. */
  diff: null,
};

const element = (id) => document.getElementById(id);

const DIFF_KIND_STYLES = Object.freeze({
  added: { sign: "+", className: "text-gps-emerald" },
  modified: { sign: "~", className: "text-amber-pin" },
  removed: { sign: "−", className: "text-coral-north" },
  unchanged: { sign: " ", className: "text-ink-muted" },
});

// ---- list ----

function renderFilters() {
  const counts = countRecordsByStatus(edgeState.recordViews);
  const container = element("edge-record-filters");
  container.innerHTML = "";
  for (const filterName of RECORD_FILTERS) {
    const button = document.createElement("button");
    button.type = "button";
    const label = filterName === "all" ? "All" : RECORD_STATUS_LABELS[filterName];
    button.textContent = label + " (" + (counts[filterName] || 0) + ")";
    button.className =
      "ios-glass-btn px-2.5 py-1 font-label text-label-sm" + (recordsState.filter === filterName ? " ios-glass-btn-primary" : "");
    button.addEventListener("click", () => {
      recordsState.filter = filterName;
      renderRecordsPanel();
    });
    container.appendChild(button);
  }
}

function renderRecordsList() {
  const list = element("edge-records-list");
  list.innerHTML = "";
  const views = filterRecords(edgeState.recordViews, recordsState.filter);
  if (!views.length) {
    list.innerHTML =
      '<p class="font-body text-body-sm text-ink-muted">' +
      (edgeState.recordViews.length ? "No record with this status." : "No record yet. Capture a place first.") +
      "</p>";
  }
  for (const view of views) {
    const record = view.record;
    const card = document.createElement("div");
    card.className = "ios-glass-card p-2.5 flex items-center gap-2";
    const noticeCount = (view.notices || []).length;
    card.innerHTML =
      '<input type="checkbox" class="rounded shrink-0" aria-label="Select ' + escapeHtml(view.display_name) + '"' +
      (edgeState.selectedRecordIds.has(record.id) ? " checked" : "") + " />" +
      '<button type="button" class="flex-1 min-w-0 text-left">' +
      '<span class="block truncate font-label text-label-lg">' + escapeHtml(view.display_name) + "</span>" +
      '<span class="block truncate font-mono text-mono-sm ios-metric text-ink-muted">' +
      escapeHtml(view.primary_category || "no category") + " · " + escapeHtml(view.status_label) + " · " +
      escapeHtml(formatTimestamp(record.created_at)) +
      (record.photos.length ? " · " + record.photos.length + " photo" + (record.photos.length === 1 ? "" : "s") : "") +
      (noticeCount ? ' · <span class="text-amber-pin">' + noticeCount + " notice" + (noticeCount === 1 ? "" : "s") + "</span>" : "") +
      "</span></button>";
    card.querySelector("input").addEventListener("change", (event) => {
      if (event.target.checked) edgeState.selectedRecordIds.add(record.id);
      else edgeState.selectedRecordIds.delete(record.id);
      syncSelectionButtons();
    });
    card.querySelector("button").addEventListener("click", () => openRecordSheet(record.id));
    list.appendChild(card);
  }
}

function syncSelectionButtons() {
  const count = edgeState.selectedRecordIds.size;
  element("edge-records-remove").textContent = "Remove (" + count + ")";
  element("edge-records-remove").disabled = !count;
  const visible = filterRecords(edgeState.recordViews, recordsState.filter);
  const allSelected = visible.length > 0 && visible.every((view) => edgeState.selectedRecordIds.has(view.record.id));
  element("edge-records-select-all").textContent = allSelected ? "Select none" : "Select all";
}

function renderRecordsPanel() {
  renderFilters();
  renderRecordsList();
  syncSelectionButtons();
}

function toggleSelectAll() {
  const visible = filterRecords(edgeState.recordViews, recordsState.filter);
  const allSelected = visible.length > 0 && visible.every((view) => edgeState.selectedRecordIds.has(view.record.id));
  for (const view of visible) {
    if (allSelected) edgeState.selectedRecordIds.delete(view.record.id);
    else edgeState.selectedRecordIds.add(view.record.id);
  }
  renderRecordsPanel();
}

/** Selected records, or every record when none is selected; selected routes. */
function selectionForAction() {
  const recordIds = edgeState.selectedRecordIds.size
    ? [...edgeState.selectedRecordIds]
    : edgeState.recordViews.map((view) => view.record.id);
  return { recordIds, trailIds: [...edgeState.selectedTrailIds] };
}

async function removeSelectedRecords() {
  const ids = [...edgeState.selectedRecordIds];
  if (!ids.length) return;
  if (!window.confirm("Remove " + ids.length + " record" + (ids.length === 1 ? "" : "s") + " and their photos?")) return;
  try {
    for (const recordId of ids) await deleteRecord(recordId);
    edgeState.selectedRecordIds.clear();
    await reloadEdgeData();
    setEdgeMessage("edge-records-message", "Removed " + ids.length + " record" + (ids.length === 1 ? "" : "s") + ".", "success");
  } catch (error) {
    setEdgeMessage("edge-records-message", error.message, "error");
  }
}

// ---- duplicate check ----

function describeMatch(match) {
  const additions = Object.keys(match.new_tags_available || {});
  const differences = match.differing_tags_available || [];
  return (
    '<li class="font-body text-body-sm text-ink-secondary">' +
    escapeHtml(match.existing_name || match.existing_category || "OSM " + match.existing_osm_type) +
    (match.existing_osm_type !== "local" ? " (" + escapeHtml(match.existing_osm_type + "/" + match.existing_osm_id) + ")" : "") +
    ", " + Math.round(match.distance_meters) + " m, " + Math.round(match.confidence * 100) + "%: " + escapeHtml(match.reason) +
    (additions.length ? ' <span class="text-gps-emerald">· adds ' + escapeHtml(additions.join(", ")) + "</span>" : "") +
    (differences.length ? ' <span class="text-amber-pin">· differs on ' + escapeHtml(differences.map((item) => item.key).join(", ")) + "</span>" : "") +
    "</li>"
  );
}

async function runDuplicateCheck() {
  const { recordIds, trailIds } = selectionForAction();
  const panel = element("edge-duplicates");
  if (!recordIds.length && !trailIds.length) {
    setEdgeMessage("edge-records-message", "Nothing to check yet.", "info");
    return;
  }
  setEdgeMessage("edge-records-message", "Checking OpenStreetMap…", "working");
  try {
    const report = await checkDuplicates({ record_ids: recordIds, trail_ids: trailIds });
    const parts = [];
    const headline =
      report.outcome === "passed"
        ? '<p class="font-label text-label-lg text-gps-emerald">Nothing like these is mapped nearby (' + escapeHtml(report.remote_source_label) + ").</p>"
        : report.outcome === "duplicates_found"
          ? '<p class="font-label text-label-lg text-amber-pin">Some of these may already be on OpenStreetMap.</p>'
          : '<p class="font-label text-label-lg text-coral-north">' + escapeHtml(report.warning_message || "OpenStreetMap could not be reached.") + "</p>";
    parts.push(headline);
    for (const status of report.record_statuses) {
      if (!status.matches.length) continue;
      const view = findRecordView(status.record_id);
      parts.push(
        '<p class="font-label text-label-sm">' + escapeHtml(view ? view.display_name : status.record_id) + "</p><ul class=\"pl-3 list-disc\">" +
          status.matches.map(describeMatch).join("") + "</ul>",
      );
    }
    for (const status of report.trail_statuses) {
      if (!status.matches.length) continue;
      parts.push(
        '<p class="font-label text-label-sm">Route ' + escapeHtml(status.trail_id) + ": " + Math.round(status.overlap_fraction * 100) +
          '% runs along mapped ways</p><ul class="pl-3 list-disc">' + status.matches.map(describeMatch).join("") + "</ul>",
      );
    }
    panel.innerHTML = parts.join("");
    setFlexVisible(panel, true);
    setEdgeMessage("edge-records-message", "", "info");
  } catch (error) {
    setEdgeMessage("edge-records-message", error.message, "error");
  }
}

// ---- export and publish ----

async function exportSelection() {
  const formatName = element("edge-records-export-format").value;
  const { recordIds, trailIds } = selectionForAction();
  if (!recordIds.length && !trailIds.length) {
    setEdgeMessage("edge-records-message", "Nothing to export yet.", "info");
    return;
  }
  try {
    const text = await fetchExportText(buildExportPath(formatName, recordIds, trailIds));
    const message = await saveTextFile(buildExportFileName(formatName), text, EXPORT_FORMATS[formatName].mimeType);
    setEdgeMessage("edge-records-message", message, "success");
  } catch (error) {
    setEdgeMessage("edge-records-message", error.message, "error");
  }
}

function syncPublishTarget() {
  const isProduction = element("edge-publish-target").value === "production";
  setFlexVisible(element("edge-publish-confirm-row"), isProduction);
  if (!isProduction) element("edge-publish-confirm").checked = false;
}

function openPublishForm() {
  setFlexVisible(element("edge-publish-form"), true);
  syncPublishTarget();
  const { recordIds, trailIds } = selectionForAction();
  setEdgeMessage(
    "edge-records-message",
    recordIds.length + " record(s) and " + trailIds.length + " route(s) selected. Uploaded and unplaced ones are skipped.",
    "info",
  );
}

async function sendUpload() {
  const { recordIds, trailIds } = selectionForAction();
  const form = {
    accessToken: element("edge-publish-token").value,
    comment: element("edge-publish-comment").value,
    target: element("edge-publish-target").value,
    confirmProduction: element("edge-publish-confirm").checked,
    selectedCount: recordIds.length + trailIds.length,
  };
  const problem = uploadFormProblem(form);
  if (problem) {
    setEdgeMessage("edge-records-message", problem, "error");
    return;
  }
  const sendButton = element("edge-publish-send");
  sendButton.disabled = true;
  setEdgeMessage("edge-records-message", "Uploading one changeset…", "working");
  try {
    const result = await uploadToOsm({
      record_ids: recordIds,
      trail_ids: trailIds,
      access_token: form.accessToken.trim(),
      changeset_comment: form.comment.trim(),
      target: form.target,
      confirm_production: form.confirmProduction,
    });
    element("edge-publish-token").value = "";
    setFlexVisible(element("edge-publish-form"), false);
    edgeState.selectedRecordIds.clear();
    await reloadEdgeData();
    const skipped = result.skipped.length ? ", " + result.skipped.length + " skipped" : "";
    setEdgeMessage(
      "edge-records-message",
      "Changeset " + result.changeset_id + " on " + (result.target === "production" ? "OpenStreetMap" : "the sandbox") + ": " +
        result.uploaded_records + " record(s), " + result.uploaded_trails + " route(s)" + skipped + ".",
      "success",
    );
  } catch (error) {
    setEdgeMessage("edge-records-message", error.message, "error");
  } finally {
    sendButton.disabled = false;
  }
}

// ---- record sheet ----

function currentSheetView() {
  return recordsState.openRecordId ? findRecordView(recordsState.openRecordId) : null;
}

function renderSheetPhotos(view) {
  const container = element("edge-record-photos");
  container.innerHTML = "";
  const record = view.record;
  if (!record.photos.length) {
    container.innerHTML = '<p class="font-body text-body-sm text-ink-muted">No photo.</p>';
    return;
  }
  record.photos.forEach((photo, index) => {
    const wrapper = document.createElement("div");
    wrapper.className = "flex flex-col items-center gap-1 shrink-0";
    const image = document.createElement("img");
    image.src = getBackendAssetUrl(recordPhotoPath(record.id, photo.photo_id)) || recordPhotoPath(record.id, photo.photo_id);
    image.alt = "Photo " + (index + 1);
    image.loading = "lazy";
    image.className = "edge-thumbnail" + (index === record.primary_location_photo_index ? " is-main" : "");
    wrapper.appendChild(image);
    const caption = document.createElement("span");
    caption.className = "font-mono text-mono-sm ios-metric text-ink-muted";
    caption.textContent = photo.source_label;
    wrapper.appendChild(caption);
    if (index !== record.primary_location_photo_index && Number.isFinite(photo.latitude)) {
      const useButton = document.createElement("button");
      useButton.type = "button";
      useButton.className = "ios-glass-btn px-2 py-0.5 font-label text-label-sm";
      useButton.textContent = "Use #" + (index + 1) + " as main";
      useButton.addEventListener("click", () => saveRecordChanges({ primary_location_photo_index: index }, "Main photo changed"));
      wrapper.appendChild(useButton);
    }
    container.appendChild(wrapper);
  });
}

function renderSheetNotices(view) {
  const container = element("edge-record-notices");
  container.innerHTML = (view.notices || [])
    .map(
      (notice) =>
        '<p class="font-body text-body-sm ' + (notice.is_invalid_tag ? "text-coral-north" : "text-amber-pin") + '">' +
        escapeHtml(notice.key + "=" + notice.value) + ": " + escapeHtml(notice.reason) +
        (notice.replacement_summary ? " → " + escapeHtml(notice.replacement_summary) : "") + "</p>",
    )
    .join("");
  element("edge-record-autofix").disabled = !(view.notices || []).some((notice) => notice.can_auto_fix);
}

async function renderWikiLinks(tags) {
  const container = element("edge-record-wiki");
  container.innerHTML = "";
  if (!Object.keys(tags).length) return;
  try {
    const check = await checkTags(tags);
    for (const [key, url] of Object.entries(check.wiki_links || {})) {
      const link = document.createElement("a");
      link.href = url;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      link.className = "text-accent-blue underline";
      link.textContent = key;
      container.appendChild(link);
    }
  } catch {
    // The links are a help, not part of the record.
  }
}

function renderRecordSheet() {
  const view = currentSheetView();
  if (!view) return;
  const record = view.record;
  element("edge-record-title").textContent = view.display_name;
  element("edge-record-subtitle").textContent =
    (view.primary_category || "no category") + " · " + view.status_label + " · " + view.ai_source_label +
    (record.osm_element ? " · " + record.osm_element : "");
  renderSheetPhotos(view);
  const uncertainty = view.position_uncertainty;
  element("edge-record-position").textContent = [
    "Feature: " + formatCoordinate(view.effective_latitude, view.effective_longitude) +
      (uncertainty ? " (±" + Math.round(uncertainty.total_combined_error_meters) + " m)" : ""),
    "Camera: " + formatCoordinate(record.latitude, record.longitude) +
      (Number.isFinite(record.accuracy_meters) ? " ±" + Math.round(record.accuracy_meters) + " m" : "") +
      (Number.isFinite(record.heading_degrees) ? " · heading " + Math.round(record.heading_degrees) + "°" : " · no heading"),
    record.is_manual_pin_override ? "Placed by hand on the map" : record.distance_reasoning,
    view.region ? "Region: " + view.region : "",
  ]
    .filter(Boolean)
    .join("\n");
  element("edge-record-distance").value = String(Math.round(record.estimated_offset_meters));
  element("edge-record-distance-value").textContent = Math.round(record.estimated_offset_meters) + " m";
  element("edge-record-tags").value = tagsToText(record.tags);
  element("edge-record-summary").value = record.summary || "";
  element("edge-record-notes").value = record.notes || "";
  element("edge-record-status").value = record.status;
  renderSheetNotices(view);
  renderWikiLinks(record.tags);
  highlightRecord(view);
}

export function openRecordSheet(recordId) {
  recordsState.openRecordId = recordId;
  recordsState.diff = null;
  setFlexVisible(element("edge-ai-review"), false);
  setEdgeMessage("edge-record-message", "", "info");
  if (!currentSheetView()) {
    showEdgeToast("This record is no longer saved");
    return;
  }
  setFlexVisible(element("edge-record-sheet"), true);
  renderRecordSheet();
}

function closeRecordSheet() {
  recordsState.openRecordId = null;
  recordsState.diff = null;
  setFlexVisible(element("edge-record-sheet"), false);
  clearHighlight();
}

async function saveRecordChanges(changes, successText) {
  const recordId = recordsState.openRecordId;
  if (!recordId) return;
  setEdgeMessage("edge-record-message", "Saving…", "working");
  try {
    await updateRecord(recordId, changes);
    await reloadEdgeData();
    renderRecordSheet();
    setEdgeMessage("edge-record-message", successText, "success");
  } catch (error) {
    setEdgeMessage("edge-record-message", error.message, "error");
  }
}

function saveRecordForm() {
  const { tags, invalidLines } = parseTagText(element("edge-record-tags").value);
  if (invalidLines.length) {
    setEdgeMessage("edge-record-message", "Fix these tag lines first: " + invalidLines.join(", "), "error");
    return;
  }
  saveRecordChanges(
    {
      tags,
      summary: element("edge-record-summary").value,
      notes: element("edge-record-notes").value,
      status: element("edge-record-status").value,
    },
    "Saved",
  );
}

async function copyRecordTags() {
  const view = currentSheetView();
  if (!view) return;
  try {
    await writeClipboardText(tagsToText(view.publishable_tags || view.record.tags));
    setEdgeMessage("edge-record-message", "OSM tags copied", "success");
  } catch (error) {
    setEdgeMessage("edge-record-message", "Could not copy: " + error.message, "error");
  }
}

async function addPhotoToRecord(file) {
  const recordId = recordsState.openRecordId;
  if (!file || !recordId) return;
  setEdgeMessage("edge-record-message", "Adding the photo…", "working");
  try {
    const dataUrl = await readFileAsDataUrl(file);
    await addRecordPhoto(recordId, photoUploadFromDataUrl(dataUrl, file.lastModified || Date.now()));
    await reloadEdgeData();
    renderRecordSheet();
    setEdgeMessage("edge-record-message", "Photo added: review suggestions to use it", "success");
  } catch (error) {
    setEdgeMessage("edge-record-message", error.message, "error");
  }
}

function moveRecordPin() {
  const sheet = element("edge-record-sheet");
  setFlexVisible(sheet, false);
  startPlacement("Tap the feature's real position", (latitude, longitude) => {
    setFlexVisible(sheet, true);
    saveRecordChanges({ manual_pin: { latitude, longitude } }, "Position corrected");
  });
}

async function exportOpenRecord() {
  const recordId = recordsState.openRecordId;
  if (!recordId) return;
  try {
    const text = await fetchExportText(buildExportPath("osm", [recordId]));
    setEdgeMessage("edge-record-message", await saveTextFile(buildExportFileName("osm"), text, EXPORT_FORMATS.osm.mimeType), "success");
  } catch (error) {
    setEdgeMessage("edge-record-message", error.message, "error");
  }
}

async function removeOpenRecord() {
  const view = currentSheetView();
  if (!view || !window.confirm('Remove "' + view.display_name + '" and its photos?')) return;
  try {
    await deleteRecord(view.record.id);
    edgeState.selectedRecordIds.delete(view.record.id);
    closeRecordSheet();
    await reloadEdgeData();
    showEdgeToast('Removed "' + view.display_name + '"');
  } catch (error) {
    setEdgeMessage("edge-record-message", error.message, "error");
  }
}

// ---- Before / After review ----

function reviewCheckbox(name, label, checked) {
  return (
    '<label class="flex items-start gap-2 font-body text-body-sm text-ink-secondary">' +
    '<input type="checkbox" data-review="' + name + '" class="rounded mt-0.5"' + (checked ? " checked" : "") + " />" +
    "<span>" + label + "</span></label>"
  );
}

function renderReview(result) {
  const container = element("edge-ai-review");
  const diff = result.diff;
  recordsState.diff = diff;
  const engineText =
    result.engine === "vlm"
      ? "Suggested by the VLM from " + Math.min(diff.before.photos.length, 4) + " photo(s)."
      : "Suggested offline" + (result.vlm_error ? " (VLM: " + escapeHtml(result.vlm_error) + ")" : "") + ".";
  if (!diff.has_any_change) {
    container.innerHTML = '<p class="font-body text-body-sm text-ink-muted">' + engineText + " Nothing to change.</p>";
    setFlexVisible(container, true);
    return;
  }
  const rows = diff.tag_diffs
    .filter((item) => item.kind !== "unchanged")
    .map((item) => {
      const style = DIFF_KIND_STYLES[item.kind];
      const before = item.before_value == null ? "" : escapeHtml(item.before_value);
      const after = item.after_value == null ? "" : escapeHtml(item.after_value);
      const text =
        '<span class="font-mono text-mono-sm ' + style.className + '">' + style.sign + " " + escapeHtml(item.key) + "</span> " +
        (item.kind === "modified" ? before + " → " + after : item.kind === "removed" ? before : after);
      return reviewCheckbox("tag:" + item.key, text, item.kind !== "removed");
    });
  const extras = [];
  if (diff.summary_changed) extras.push(reviewCheckbox("summary", "Summary: " + escapeHtml(diff.proposed.summary), true));
  if (diff.notes_changed) extras.push(reviewCheckbox("notes", "Notes: " + escapeHtml(diff.proposed.notes), false));
  if (diff.distance_changed) {
    extras.push(
      reviewCheckbox(
        "distance",
        "Distance: " + Math.round(diff.before.estimated_offset_meters) + " m → " + Math.round(diff.proposed.estimated_offset_meters) + " m",
        !diff.before.is_manual_pin_override,
      ),
    );
  }
  if (diff.osm_type_changed || diff.language_changed) {
    extras.push(
      reviewCheckbox("metadata", "Type " + escapeHtml(diff.proposed.osm_type) + ", language " + escapeHtml(diff.proposed.detected_language), true),
    );
  }
  container.innerHTML =
    '<p class="font-body text-body-sm text-ink-muted">' + engineText + " Untick what you did not see.</p>" +
    '<div class="flex flex-col gap-1">' + rows.join("") + extras.join("") + "</div>" +
    '<div class="flex gap-2"><button data-review-action="cancel" type="button" class="ios-glass-btn flex-1 px-3 py-1.5 font-label text-label-sm">Cancel</button>' +
    '<button data-review-action="apply" type="button" class="ios-glass-btn ios-glass-btn-primary flex-1 px-3 py-1.5 font-label text-label-sm">Apply</button></div>';
  container.querySelector('[data-review-action="cancel"]').addEventListener("click", () => {
    recordsState.diff = null;
    setFlexVisible(container, false);
  });
  container.querySelector('[data-review-action="apply"]').addEventListener("click", applyReview);
  setFlexVisible(container, true);
}

async function requestReview() {
  const recordId = recordsState.openRecordId;
  if (!recordId) return;
  const button = element("edge-ai-request");
  button.disabled = true;
  const useVlm = element("edge-ai-use-vlm").checked;
  setEdgeMessage("edge-record-message", useVlm ? "Asking the VLM, this can take a minute…" : "Suggesting offline…", "working");
  try {
    const result = await requestAiProposal(recordId, { mode: element("edge-ai-mode").value, offline: !useVlm });
    renderReview(result);
    setEdgeMessage("edge-record-message", "", "info");
  } catch (error) {
    setEdgeMessage("edge-record-message", error.message, "error");
  } finally {
    button.disabled = false;
  }
}

async function applyReview() {
  const diff = recordsState.diff;
  const recordId = recordsState.openRecordId;
  if (!diff || !recordId) return;
  const checked = (name) => {
    const input = element("edge-ai-review").querySelector('[data-review="' + name + '"]');
    return Boolean(input && input.checked);
  };
  const acceptedTagKeys = new Set();
  for (const input of element("edge-ai-review").querySelectorAll('[data-review^="tag:"]')) {
    if (input.checked) acceptedTagKeys.add(input.dataset.review.slice(4));
  }
  try {
    await applyAiProposal(
      recordId,
      buildApprovalBody(diff, {
        acceptedTagKeys,
        acceptSummary: checked("summary"),
        acceptNotes: checked("notes"),
        acceptDistance: checked("distance"),
        acceptMetadata: checked("metadata"),
      }),
    );
    recordsState.diff = null;
    setFlexVisible(element("edge-ai-review"), false);
    await reloadEdgeData();
    renderRecordSheet();
    setEdgeMessage("edge-record-message", "Applied the changes you kept", "success");
  } catch (error) {
    setEdgeMessage("edge-record-message", error.message, "error");
  }
}

// ---- wiring ----

export function initRecordsPanel() {
  const formatSelect = element("edge-records-export-format");
  formatSelect.innerHTML = Object.entries(EXPORT_FORMATS)
    .map(([name, format]) => '<option value="' + name + '">' + escapeHtml(format.label) + "</option>")
    .join("");
  element("edge-records-select-all").addEventListener("click", toggleSelectAll);
  element("edge-records-remove").addEventListener("click", removeSelectedRecords);
  element("edge-records-check").addEventListener("click", runDuplicateCheck);
  element("edge-records-export").addEventListener("click", exportSelection);
  element("edge-records-publish").addEventListener("click", openPublishForm);
  element("edge-publish-target").addEventListener("change", syncPublishTarget);
  element("edge-publish-cancel").addEventListener("click", () => setFlexVisible(element("edge-publish-form"), false));
  element("edge-publish-send").addEventListener("click", sendUpload);

  element("edge-record-close").addEventListener("click", closeRecordSheet);
  element("edge-record-sheet").addEventListener("click", (event) => {
    if (event.target === element("edge-record-sheet")) closeRecordSheet();
  });
  element("edge-record-save").addEventListener("click", saveRecordForm);
  element("edge-record-autofix").addEventListener("click", () =>
    saveRecordChanges({ modernize_tags: true }, "Updated tags to current OpenStreetMap Wiki standards"),
  );
  element("edge-record-copy-tags").addEventListener("click", copyRecordTags);
  element("edge-record-distance").addEventListener("input", (event) => {
    element("edge-record-distance-value").textContent = event.target.value + " m";
  });
  element("edge-record-distance").addEventListener("change", (event) =>
    saveRecordChanges({ estimated_offset_meters: Number(event.target.value) }, "Distance saved"),
  );
  element("edge-record-move-pin").addEventListener("click", () => {
    cancelPlacement();
    moveRecordPin();
  });
  element("edge-record-add-photo").addEventListener("change", (event) => {
    const file = event.target.files && event.target.files[0];
    event.target.value = "";
    addPhotoToRecord(file);
  });
  element("edge-ai-request").addEventListener("click", requestReview);
  element("edge-record-export").addEventListener("click", exportOpenRecord);
  element("edge-record-remove").addEventListener("click", removeOpenRecord);

  window.addEventListener(EDGE_OPEN_RECORD_EVENT, (event) => openRecordSheet(event.detail.recordId));
  window.addEventListener(EDGE_DATA_CHANGED_EVENT, renderRecordsPanel);
  renderRecordsPanel();
}
