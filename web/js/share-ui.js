/**
 * Export / Import sheet for sharing maps between devices (e.g. with LocalSend).
 *
 * Export builds a `.trailgraph.json` bundle from `GET /api/maps/{id}/export` for the active
 * map or every saved map, as soon as the sheet opens, so the share button can call
 * `navigator.share` straight from the tap (share sheets require a fresh user gesture).
 * Files go to the system share sheet (pick LocalSend): in the Capacitor app through the
 * Filesystem (cache) + Share plugins, in browsers through the Web Share API with the first
 * file variant `canShare` accepts, and otherwise as a download. The clipboard gets the full
 * JSON, or an image-free light copy when images are off or the text is large; in the app it
 * refuses copies beyond Android's clipboard limit and points to Share / Save.
 *
 * The whole RelateDB (`trailgraph.rl`) exports from `GET /api/database/export`: in the app the
 * Filesystem plugin downloads it natively into the cache (no base64 through the bridge) and the
 * Share plugin hands it on; browsers share or download it as a file.
 *
 * Import reads a file or pasted JSON and posts it to `POST /api/maps/import`, which merges
 * into RelateDB and never replaces local data. A chosen `.rl` file (`isDatabaseFile`) is posted
 * as is to `POST /api/database/import`, which merges its maps the same way.
 */

import { $, appState, setStatusLine, showToast } from "./state.js";
import { getJson, postBinary, postJson } from "./graph-api.js";
import { resolveBackendRequestUrl } from "./endpoint-config.js";
import { getBackendBaseUrl, usesEmbeddedBackend } from "./endpoints.js";
import { waitForEmbeddedBackend } from "./embedded-backend.js";
import {
  combineShareBundles,
  describeImportOutcome,
  describeImportResult,
  formatByteSize,
  isDatabaseFile,
  importedMapIds,
  parseShareBundleText,
  prepareClipboardPayload,
  buildShareFileCandidates,
  buildDatabaseFileName,
  buildShareFileName,
  pickShareableFile,
  summarizeShareBundle,
  utf8ByteLength,
  ANDROID_CLIPBOARD_MAX_BYTES,
  DATABASE_EXPORT_PATH,
  DATABASE_FILE_MIME_TYPE,
  DATABASE_IMPORT_PATH,
  FILE_SNIFF_BYTE_COUNT,
  SHARE_FILE_MIME_TYPE,
} from "./share-bundle.js";
import { canReadClipboard, isNativeApp, readClipboardText, writeClipboardText } from "./clipboard.js";

export const MAPS_IMPORTED_EVENT = "trailgraph:maps-imported";

const IMPORT_TIMEOUT_MS = 180000;
const DATABASE_EXPORT_TIMEOUT_MS = 180000;
const EXPORT_SCOPES = Object.freeze({ ACTIVE: "active", ALL: "all" });
const SEGMENT_ACTIVE_CLASS = "ios-glass-pill-active px-3 py-1 font-label text-label-sm";
const SEGMENT_IDLE_CLASS = "px-3 py-1 rounded-full text-ink-secondary font-label text-label-sm";
const TAB_ACTIVE_CLASS = "ios-glass-pill-active px-4 py-1.5 font-label text-label-sm";
const TAB_IDLE_CLASS = "px-4 py-1.5 rounded-full text-ink-secondary font-label text-label-sm";

const shareState = {
  hidHistorySheet: false,
  scope: EXPORT_SCOPES.ACTIVE,
  includeImages: true,
  bundle: null,
  bundleText: "",
  prepareSequence: 0,
  isImporting: false,
  isExportingDatabase: false,
};

function setExportMessage(text) {
  const element = $("share-export-message");
  if (element) element.textContent = text || "";
}

function setDatabaseMessage(text) {
  const element = $("share-database-message");
  if (element) element.textContent = text || "";
}

function setImportMessage(text) {
  const element = $("share-import-message");
  if (element) element.textContent = text || "";
}

function setExportButtonsEnabled(isEnabled) {
  ["btn-share-file", "btn-share-clipboard"].forEach((buttonId) => {
    const button = $(buttonId);
    if (button) button.disabled = !isEnabled;
  });
}

function savedMapIdsForScope() {
  const historyIds = (appState.mapHistory || []).map((item) => item.id).filter(Boolean);
  if (shareState.scope === EXPORT_SCOPES.ALL) return historyIds;
  const activeId = appState.activeHistoryId;
  return activeId && historyIds.includes(activeId) ? [activeId] : [];
}

function renderExportControls() {
  const activeButton = $("share-scope-active");
  const allButton = $("share-scope-all");
  if (activeButton) {
    activeButton.className =
      shareState.scope === EXPORT_SCOPES.ACTIVE ? SEGMENT_ACTIVE_CLASS : SEGMENT_IDLE_CLASS;
  }
  if (allButton) {
    allButton.className =
      shareState.scope === EXPORT_SCOPES.ALL ? SEGMENT_ACTIVE_CLASS : SEGMENT_IDLE_CLASS;
  }
  const imagesToggle = $("share-include-images");
  if (imagesToggle) imagesToggle.checked = shareState.includeImages;
}

/** Fetch and combine the export bundles for the current scope and image choice. */
async function prepareExportBundle() {
  const sequence = ++shareState.prepareSequence;
  shareState.bundle = null;
  shareState.bundleText = "";
  setExportButtonsEnabled(false);
  setExportMessage("");
  const summaryLine = $("share-export-summary");
  const mapIds = savedMapIdsForScope();
  if (!mapIds.length) {
    if (summaryLine) {
      summaryLine.textContent =
        shareState.scope === EXPORT_SCOPES.ACTIVE
          ? "No transposed map is open — open one from History or choose All maps"
          : "No transposed maps to export yet";
    }
    return;
  }
  if (summaryLine) {
    summaryLine.textContent =
      "Preparing " + mapIds.length + " map" + (mapIds.length === 1 ? "" : "s") + "…";
  }

  const imageQuery = shareState.includeImages ? "true" : "false";
  const responses = await Promise.all(
    mapIds.map((mapId) =>
      getJson("/api/maps/" + encodeURIComponent(mapId) + "/export?image=" + imageQuery),
    ),
  );
  if (sequence !== shareState.prepareSequence) return;
  if (responses.every((response) => !response)) {
    if (summaryLine) summaryLine.textContent = "Server unreachable — exports come from RelateDB";
    return;
  }
  const bundles = responses.filter((response) => response && response.ok).map((response) => response.json);
  const missingCount = mapIds.length - bundles.length;
  const bundle = combineShareBundles(bundles, Math.floor(Date.now() / 1000));
  if (!bundle.maps.length) {
    if (summaryLine) summaryLine.textContent = "These maps are not on the server (local-only entries)";
    return;
  }
  shareState.bundle = bundle;
  shareState.bundleText = JSON.stringify(bundle);
  const summary = summarizeShareBundle(bundle);
  if (summaryLine) {
    summaryLine.textContent =
      summary.maps +
      " map" +
      (summary.maps === 1 ? "" : "s") +
      " · " +
      summary.pois +
      " POIs · " +
      summary.junctions +
      " nodes · " +
      summary.relationships +
      " edges · " +
      (summary.images ? summary.images + " image" + (summary.images === 1 ? "" : "s") + " · " : "") +
      formatByteSize(utf8ByteLength(shareState.bundleText)) +
      (missingCount ? " · " + missingCount + " not on server" : "");
  }
  setExportButtonsEnabled(true);
}

function downloadBundleFile(fileName, text) {
  const blobUrl = URL.createObjectURL(new Blob([text], { type: SHARE_FILE_MIME_TYPE }));
  const link = document.createElement("a");
  link.href = blobUrl;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(blobUrl), 30000);
}

/** Capacitor Share + Filesystem plugins inside the Android app, else null. */
function nativeSharePlugins() {
  if (!isNativeApp()) return null;
  const plugins = window.Capacitor.Plugins || {};
  return plugins.Share && plugins.Filesystem
    ? { share: plugins.Share, filesystem: plugins.Filesystem }
    : null;
}

/** App: write the bundle to the cache and hand it to Android's share sheet (LocalSend). */
async function shareBundleNatively(plugins, fileName) {
  setExportMessage("Preparing " + fileName + "…");
  try {
    const written = await plugins.filesystem.writeFile({
      path: "exports/" + fileName,
      data: shareState.bundleText,
      directory: "CACHE",
      encoding: "utf8",
      recursive: true,
    });
    await plugins.share.share({ files: [written.uri], dialogTitle: "Send " + fileName });
    setExportMessage("Shared " + fileName);
  } catch (error) {
    const reason = String((error && (error.message || error.code)) || error || "unknown error");
    if (/cancel/i.test(reason)) {
      setExportMessage("Share cancelled");
      return;
    }
    setExportMessage(
      "Could not share the file (" + reason + ") — turn images off for a smaller file, or copy it",
    );
  }
}

/**
 * Hand a text file to the user: in the app through the cache and Android's share sheet, in
 * browsers as a download. Resolves to a short message saying what happened.
 */
export async function saveTextFile(fileName, text, mimeType = "text/plain") {
  const plugins = nativeSharePlugins();
  if (plugins) {
    try {
      const written = await plugins.filesystem.writeFile({
        path: "exports/" + fileName,
        data: text,
        directory: "CACHE",
        encoding: "utf8",
        recursive: true,
      });
      await plugins.share.share({ files: [written.uri], dialogTitle: "Send " + fileName });
      return "Shared " + fileName;
    } catch (error) {
      const reason = String((error && (error.message || error.code)) || error || "unknown error");
      return /cancel/i.test(reason) ? "Share cancelled" : "Could not share " + fileName + " (" + reason + ")";
    }
  }
  const blobUrl = URL.createObjectURL(new Blob([text], { type: mimeType }));
  const link = document.createElement("a");
  link.href = blobUrl;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(blobUrl), 30000);
  return "Saved " + fileName;
}

async function shareBundleAsFile() {
  if (!shareState.bundle) return;
  const fileName = buildShareFileName(shareState.bundle);
  const plugins = nativeSharePlugins();
  if (plugins) {
    await shareBundleNatively(plugins, fileName);
    return;
  }

  // Runs synchronously from the tap, so the share call still has the user gesture.
  const shareable =
    typeof navigator.share === "function"
      ? pickShareableFile(
          buildShareFileCandidates(fileName),
          (candidate) =>
            new File([shareState.bundleText], candidate.fileName, { type: candidate.mimeType }),
          typeof navigator.canShare === "function" ? (data) => navigator.canShare(data) : null,
        )
      : null;
  if (shareable) {
    try {
      // Files only: extra title/text arrives in LocalSend as a second, text-only item.
      await navigator.share({ files: [shareable.file] });
      setExportMessage("Shared " + shareable.candidate.fileName);
      return;
    } catch (error) {
      if (error && error.name === "AbortError") {
        setExportMessage("Share cancelled");
        return;
      }
      // NotAllowedError (gesture expired, permissions policy) or a rejected file: save instead.
      console.warn("Web Share failed, saving the file instead", error);
    }
  }
  downloadBundleFile(fileName, shareState.bundleText);
  setExportMessage("Saved " + fileName + " — send it with LocalSend");
}

function describeShareError(error) {
  return String((error && (error.message || error.errorMessage || error.code)) || error || "unknown error");
}

/** Absolute (or same-origin) URL of the database export, or `{ error }` when there is no server. */
async function resolveDatabaseExportUrl() {
  const target = resolveBackendRequestUrl(DATABASE_EXPORT_PATH, {
    backendBaseUrl: getBackendBaseUrl(),
    isNativeApp: isNativeApp(),
  });
  if (target.error) return { error: target.error };
  if (usesEmbeddedBackend() && !(await waitForEmbeddedBackend())) {
    return { error: "the TrailGraph server inside the app did not start" };
  }
  return { url: target.url };
}

/** App: download the bundle natively into the cache, then hand it to Android's share sheet. */
async function shareDatabaseNatively(plugins, exportUrl, fileName) {
  const cachePath = "exports/" + fileName;
  try {
    await plugins.filesystem.mkdir({ path: "exports", directory: "CACHE", recursive: true });
  } catch {
    // Already there.
  }
  try {
    await plugins.filesystem.downloadFile({
      url: exportUrl,
      path: cachePath,
      directory: "CACHE",
      recursive: true,
      connectTimeout: 10000,
      readTimeout: DATABASE_EXPORT_TIMEOUT_MS,
    });
  } catch (error) {
    return "Could not export the database (" + describeShareError(error) + ")";
  }
  try {
    const { uri } = await plugins.filesystem.getUri({ path: cachePath, directory: "CACHE" });
    await plugins.share.share({ files: [uri], dialogTitle: "Send " + fileName });
    return "Shared " + fileName;
  } catch (error) {
    const reason = describeShareError(error);
    return /cancel/i.test(reason) ? "Share cancelled" : "Could not share " + fileName + " (" + reason + ")";
  }
}

/** Browser: fetch the bundle, offer it to the Web Share API, else download it. */
async function shareDatabaseFromBrowser(exportUrl, fileName) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), DATABASE_EXPORT_TIMEOUT_MS);
  let databaseBlob;
  try {
    const response = await fetch(exportUrl, { signal: controller.signal });
    if (!response.ok) {
      const errorBody = await response.json().catch(() => ({}));
      return "Database export failed (" + (errorBody.error || "HTTP " + response.status) + ")";
    }
    databaseBlob = await response.blob();
  } catch (error) {
    return controller.signal.aborted
      ? "Database export timed out"
      : "Server unreachable — the database lives on the server (" + describeShareError(error) + ")";
  } finally {
    clearTimeout(timer);
  }

  const databaseFile = new File([databaseBlob], fileName, { type: DATABASE_FILE_MIME_TYPE });
  const canShareFile =
    typeof navigator.share === "function" &&
    typeof navigator.canShare === "function" &&
    navigator.canShare({ files: [databaseFile] });
  if (canShareFile) {
    try {
      await navigator.share({ files: [databaseFile] });
      return "Shared " + fileName + " (" + formatByteSize(databaseBlob.size) + ")";
    } catch (error) {
      if (error && error.name === "AbortError") return "Share cancelled";
      // The fetch used up the tap's user gesture, or the browser refused the file: save instead.
      console.warn("Web Share failed, saving the database instead", error);
    }
  }
  const blobUrl = URL.createObjectURL(databaseFile);
  const link = document.createElement("a");
  link.href = blobUrl;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(blobUrl), 30000);
  return "Saved " + fileName + " (" + formatByteSize(databaseBlob.size) + ")";
}

async function shareDatabaseFile() {
  if (shareState.isExportingDatabase) return;
  shareState.isExportingDatabase = true;
  const databaseButton = $("btn-share-database");
  if (databaseButton) databaseButton.disabled = true;
  const fileName = buildDatabaseFileName();
  setDatabaseMessage("Preparing " + fileName + "…");
  try {
    const target = await resolveDatabaseExportUrl();
    if (target.error) {
      setDatabaseMessage("Server unreachable — " + target.error);
      return;
    }
    const plugins = nativeSharePlugins();
    const message = plugins
      ? await shareDatabaseNatively(plugins, target.url, fileName)
      : await shareDatabaseFromBrowser(target.url, fileName);
    setDatabaseMessage(message);
  } finally {
    shareState.isExportingDatabase = false;
    if (databaseButton) databaseButton.disabled = false;
  }
}

async function copyBundleToClipboard() {
  if (!shareState.bundle) return;
  const payload = prepareClipboardPayload(shareState.bundle, {
    forceCompact: !shareState.includeImages,
    maxBytes: isNativeApp() ? ANDROID_CLIPBOARD_MAX_BYTES : Infinity,
  });
  if (payload.tooLarge) {
    setExportMessage(
      "Too large for the phone clipboard (" +
        formatByteSize(payload.byteLength) +
        ") — use Share / Save .trailgraph.json",
    );
    return;
  }
  try {
    await writeClipboardText(payload.text);
  } catch {
    setExportMessage("The clipboard refused the copy — use Share / Save instead");
    return;
  }
  const message = payload.compacted
    ? "Copied light JSON without images (" +
      formatByteSize(payload.fullByteLength) +
      " → " +
      formatByteSize(payload.byteLength) +
      ")"
    : "Copied " + formatByteSize(payload.byteLength) + " of JSON";
  setExportMessage(message);
  showToast(message);
}

async function importBundleText(text, sourceLabel) {
  if (shareState.isImporting) return;
  let bundle;
  try {
    bundle = parseShareBundleText(text);
  } catch (error) {
    setImportMessage(error.message);
    return;
  }
  const summary = summarizeShareBundle(bundle);
  shareState.isImporting = true;
  setImportMessage(
    "Merging " + summary.maps + " map" + (summary.maps === 1 ? "" : "s") + " from " + sourceLabel + "…",
  );
  try {
    const response = await postJson("/api/maps/import", bundle, IMPORT_TIMEOUT_MS);
    if (reportImportResponse(response)) {
      const textArea = $("share-import-text");
      if (textArea) textArea.value = "";
    }
  } finally {
    shareState.isImporting = false;
  }
}

/** Merge the maps of a whole-database `.rl` file (`POST /api/database/import`). */
async function importDatabaseFile(file) {
  if (shareState.isImporting) return;
  const fileName = file.name || "the database file";
  shareState.isImporting = true;
  setImportMessage("Merging the maps of " + fileName + " (" + formatByteSize(file.size) + ")…");
  try {
    reportImportResponse(await postBinary(DATABASE_IMPORT_PATH, file, IMPORT_TIMEOUT_MS));
  } finally {
    shareState.isImporting = false;
  }
}

/**
 * Show an import reply (`POST /api/maps/import` or `/api/database/import`) and, when it worked,
 * tell the page which maps arrived (`MAPS_IMPORTED_EVENT`). Returns whether it worked.
 */
function reportImportResponse(response) {
  if (!response) {
    setImportMessage("Server unreachable — nothing was imported");
    return false;
  }
  if (!response.ok) {
    setImportMessage((response.json && response.json.error) || "Import failed (" + response.status + ")");
    return false;
  }
  const resultText = describeImportResult(response.json);
  setImportMessage(describeImportOutcome(response.json));
  showToast(resultText);
  setStatusLine(resultText);
  window.dispatchEvent(
    new CustomEvent(MAPS_IMPORTED_EVENT, {
      detail: { mapIds: importedMapIds(response.json), importResult: response.json },
    }),
  );
  return true;
}

async function pasteAndImport() {
  const textArea = $("share-import-text");
  if (!canReadClipboard()) {
    if (textArea) textArea.focus();
    setImportMessage("Long-press the box and choose Paste, then Merge Pasted JSON");
    return;
  }
  try {
    const text = await readClipboardText();
    if (!text || !text.trim()) {
      setImportMessage("The clipboard is empty");
      return;
    }
    if (textArea) textArea.value = text;
    await importBundleText(text, "the clipboard");
  } catch {
    if (textArea) textArea.focus();
    setImportMessage("Clipboard access was refused — long-press the box and choose Paste");
  }
}

function showTab(tabName) {
  const isExport = tabName !== "import";
  const exportTab = $("share-tab-export");
  const importTab = $("share-tab-import");
  if (exportTab) {
    exportTab.className = isExport ? TAB_ACTIVE_CLASS : TAB_IDLE_CLASS;
    exportTab.setAttribute("aria-selected", isExport ? "true" : "false");
  }
  if (importTab) {
    importTab.className = isExport ? TAB_IDLE_CLASS : TAB_ACTIVE_CLASS;
    importTab.setAttribute("aria-selected", isExport ? "false" : "true");
  }
  const exportPanel = $("share-export-panel");
  const importPanel = $("share-import-panel");
  if (exportPanel) {
    exportPanel.classList.toggle("hidden", !isExport);
    exportPanel.classList.toggle("flex", isExport);
  }
  if (importPanel) {
    importPanel.classList.toggle("hidden", isExport);
    importPanel.classList.toggle("flex", !isExport);
  }
  if (isExport) prepareExportBundle();
}

export function openShareSheet(tabName = "export") {
  const sheet = $("share-sheet");
  if (!sheet) return;
  shareState.scope = appState.activeHistoryId ? EXPORT_SCOPES.ACTIVE : EXPORT_SCOPES.ALL;
  renderExportControls();
  setExportMessage("");
  setDatabaseMessage("");
  setImportMessage("");
  // One sheet at a time: History steps aside and comes back when this sheet closes.
  const historySheet = $("history-sheet");
  shareState.hidHistorySheet = Boolean(historySheet && !historySheet.classList.contains("hidden"));
  if (shareState.hidHistorySheet) historySheet.classList.add("hidden");
  sheet.classList.remove("hidden");
  showTab(tabName);
}

/** Close the sheet; `{ restoreHistory: false }` keeps History closed (e.g. after an import). */
export function closeShareSheet({ restoreHistory = true } = {}) {
  const sheet = $("share-sheet");
  if (sheet) sheet.classList.add("hidden");
  shareState.prepareSequence += 1;
  const historySheet = $("history-sheet");
  if (restoreHistory && shareState.hidHistorySheet && historySheet) {
    historySheet.classList.remove("hidden");
  }
  shareState.hidHistorySheet = false;
}

export function initShareSheet() {
  const sheet = $("share-sheet");
  if (sheet) {
    sheet.addEventListener("click", (event) => {
      if (event.target === sheet) closeShareSheet();
    });
  }
  const closeButton = $("btn-close-share");
  if (closeButton) closeButton.onclick = () => closeShareSheet();
  const exportTab = $("share-tab-export");
  if (exportTab) exportTab.onclick = () => showTab("export");
  const importTab = $("share-tab-import");
  if (importTab) importTab.onclick = () => showTab("import");

  const scopeActive = $("share-scope-active");
  if (scopeActive) {
    scopeActive.onclick = () => {
      shareState.scope = EXPORT_SCOPES.ACTIVE;
      renderExportControls();
      prepareExportBundle();
    };
  }
  const scopeAll = $("share-scope-all");
  if (scopeAll) {
    scopeAll.onclick = () => {
      shareState.scope = EXPORT_SCOPES.ALL;
      renderExportControls();
      prepareExportBundle();
    };
  }
  const imagesToggle = $("share-include-images");
  if (imagesToggle) {
    imagesToggle.onchange = () => {
      shareState.includeImages = imagesToggle.checked;
      prepareExportBundle();
    };
  }
  const fileButton = $("btn-share-file");
  if (fileButton) fileButton.onclick = () => shareBundleAsFile();
  const clipboardButton = $("btn-share-clipboard");
  if (clipboardButton) clipboardButton.onclick = () => copyBundleToClipboard();
  const databaseButton = $("btn-share-database");
  if (databaseButton) databaseButton.onclick = () => shareDatabaseFile();

  const fileInput = $("share-import-file");
  if (fileInput) {
    fileInput.onchange = async (event) => {
      const file = event.target.files && event.target.files[0];
      event.target.value = "";
      if (!file) return;
      try {
        const leadingBytes = new Uint8Array(await file.slice(0, FILE_SNIFF_BYTE_COUNT).arrayBuffer());
        if (isDatabaseFile(file.name, leadingBytes)) {
          await importDatabaseFile(file);
        } else {
          await importBundleText(await file.text(), file.name || "the file");
        }
      } catch {
        setImportMessage("Could not read " + (file.name || "the file"));
      }
    };
  }
  const pasteButton = $("btn-share-paste");
  if (pasteButton) pasteButton.onclick = () => pasteAndImport();
  const importTextButton = $("btn-share-import-text");
  if (importTextButton) {
    importTextButton.onclick = () => {
      const textArea = $("share-import-text");
      importBundleText(textArea ? textArea.value : "", "the pasted text");
    };
  }
}
