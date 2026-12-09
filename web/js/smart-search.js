/**
 * Smart Search and Recurring Keywords in the RelateDB Cypher drawer, and the active-filter pill in
 * the top bar. Keywords are the most frequent grades, path types and step-free values of the active
 * map's edges in RelateDB (`RECURRING_KEYWORDS_CYPHER`), else of the graph drawn on the device
 * (standalone scans, offline sample). A chip tap or a typed query sets `appState.pathFilter`, shows
 * the matching edges' Cypher (run against RelateDB when a server answers), and redraws: only
 * matching paths are drawn and routed until `Clear Filter`.
 */

import { $, appState, setStatusLine, showToast } from "./state.js";
import { clearActiveCypherRouteLayer, executeMapCypher, loadRoute, postJson } from "./graph-api.js";
import {
  buildPathFilterCypher,
  collectRecurringKeywords,
  describePathFilter,
  parsePathFilterQuery,
  RECURRING_KEYWORDS_CYPHER,
} from "./path-filter.js";
import { hasRouteDestination, refreshDestinationRoute } from "./route-sync.js";

const KEYWORD_LIMIT = 8;
let keywordRequestId = 0;
/** Map the keywords and the filter belong to (`activeScenario`, or `standalone`). */
let keywordMapKey = null;

/** Rows of a Cypher reply as objects keyed by column name (rows may be arrays or objects). */
function cypherRowsAsObjects(resultJson) {
  const columns = Array.isArray(resultJson && resultJson.columns) ? resultJson.columns : [];
  const rows = Array.isArray(resultJson && resultJson.rows) ? resultJson.rows : [];
  return rows.map((row) => {
    if (!Array.isArray(row)) return row || {};
    const record = {};
    columns.forEach((column, columnIndex) => {
      record[column] = row[columnIndex];
    });
    return record;
  });
}

function renderKeywordChips(keywords, sourceLabel) {
  const container = $("recurring-keywords");
  const source = $("recurring-keywords-source");
  if (source) source.textContent = keywords.length ? sourceLabel : "no paths on this map yet";
  if (!container) return;
  container.replaceChildren();
  const activeQuery = ($("smart-search-input") && $("smart-search-input").value.trim().toLowerCase()) || "";
  for (const { keyword, count } of keywords) {
    const chip = document.createElement("button");
    chip.type = "button";
    const isActive = Boolean(appState.pathFilter) && activeQuery === keyword;
    chip.className =
      "ios-glass-btn px-2.5 py-0.5 font-mono text-mono-sm" + (isActive ? " ios-glass-pill-active" : "");
    chip.setAttribute("aria-pressed", isActive ? "true" : "false");
    chip.textContent = keyword;
    const countBadge = document.createElement("span");
    countBadge.className = "text-ink-muted ml-1";
    countBadge.textContent = String(count);
    chip.appendChild(countBadge);
    chip.onclick = () => {
      const searchInput = $("smart-search-input");
      if (searchInput) searchInput.value = keyword;
      applySmartSearch(keyword);
    };
    container.appendChild(chip);
  }
}

/** Keywords from the drawn graph (standalone scan, offline sample, or a RelateDB reply that failed). */
function localKeywords() {
  return collectRecurringKeywords(appState.renderedNetwork || [], KEYWORD_LIMIT);
}

/** Refresh the Recurring Keywords for the active map: RelateDB first, the drawn graph otherwise. */
export async function refreshRecurringKeywords() {
  const requestId = ++keywordRequestId;
  if (appState.standaloneGraph || appState.isOffline) {
    renderKeywordChips(localKeywords(), "from the graph on this device");
    return;
  }
  const response = await postJson(
    "/api/maps/" + encodeURIComponent(appState.activeScenario || "park") + "/cypher",
    { query: RECURRING_KEYWORDS_CYPHER },
  );
  if (requestId !== keywordRequestId) return;
  const keywords = response && response.ok ? collectRecurringKeywords(cypherRowsAsObjects(response.json), KEYWORD_LIMIT) : [];
  if (keywords.length) renderKeywordChips(keywords, "from RelateDB");
  else renderKeywordChips(localKeywords(), "from the graph on this device");
}

function renderActiveFilterPill() {
  const pill = $("active-filter-pill");
  const label = $("active-filter-label");
  if (!pill) return;
  if (!appState.pathFilter) {
    pill.classList.add("hidden");
    pill.classList.remove("inline-flex");
    return;
  }
  if (label) label.textContent = describePathFilter(appState.pathFilter);
  pill.classList.remove("hidden");
  pill.classList.add("inline-flex");
}

async function redrawForFilter() {
  if (hasRouteDestination()) {
    await loadRoute();
    refreshDestinationRoute({ immediate: true });
  } else {
    clearActiveCypherRouteLayer();
    await loadRoute();
  }
}

function countDrawnPaths() {
  return (appState.edgeTapTargets || []).length;
}

/**
 * Apply a Smart Search query (typed or a chip). Unknown words are reported; a query with no
 * filter word leaves the current filter in place.
 */
export async function applySmartSearch(queryText) {
  const { filter, unknownWords } = parsePathFilterQuery(queryText);
  const message = $("smart-search-message");
  if (!filter) {
    const text = unknownWords.length
      ? "No path attribute matches “" + unknownWords.join(" ") + "”. Try a keyword below."
      : "Type a grade or path type, e.g. “beginner ski runs”.";
    if (message) message.textContent = text;
    return;
  }
  appState.pathFilter = filter;
  const filterCypher = buildPathFilterCypher(filter);
  const cypherInput = $("cypher-input");
  if (cypherInput) {
    cypherInput.value = filterCypher;
    appState.cypherInputDirty = true;
  }
  renderActiveFilterPill();
  await redrawForFilter();
  const drawnCount = countDrawnPaths();
  const summary = describePathFilter(filter) + ": " + drawnCount + " path(s) shown, " + (appState.hiddenEdgeCount || 0) + " hidden";
  if (message) {
    message.textContent = summary + (unknownWords.length ? " (ignored: " + unknownWords.join(", ") + ")" : "");
  }
  setStatusLine("Filter " + summary);
  if (!drawnCount) showToast("No path matches " + describePathFilter(filter));
  // The same filter as Cypher against RelateDB: the matching edges fill the results table.
  if (!appState.standaloneGraph && !appState.isOffline) {
    executeMapCypher(appState.activeScenario, filterCypher);
  }
  refreshKeywordHighlight();
}

/** Remove the filter: every path is drawn and routed again. */
export async function clearSmartSearchFilter() {
  if (!appState.pathFilter) return;
  appState.pathFilter = null;
  const searchInput = $("smart-search-input");
  if (searchInput) searchInput.value = "";
  const message = $("smart-search-message");
  if (message) message.textContent = "";
  renderActiveFilterPill();
  await redrawForFilter();
  setStatusLine("Filter cleared: " + countDrawnPaths() + " path(s) shown");
  refreshKeywordHighlight();
}

function refreshKeywordHighlight() {
  const container = $("recurring-keywords");
  if (!container) return;
  const activeQuery = ($("smart-search-input") && $("smart-search-input").value.trim().toLowerCase()) || "";
  container.querySelectorAll("button").forEach((chip) => {
    const keyword = chip.firstChild ? chip.firstChild.textContent : "";
    const isActive = Boolean(appState.pathFilter) && keyword === activeQuery;
    chip.classList.toggle("ios-glass-pill-active", isActive);
    chip.setAttribute("aria-pressed", isActive ? "true" : "false");
  });
}

export function initSmartSearch() {
  const form = $("smart-search-form");
  const searchInput = $("smart-search-input");
  if (form && searchInput) {
    form.onsubmit = (submitEvent) => {
      submitEvent.preventDefault();
      applySmartSearch(searchInput.value);
    };
  }
  const clearButton = $("btn-clear-filter");
  if (clearButton) clearButton.onclick = () => clearSmartSearchFilter();
  const drawerClearButton = $("btn-smart-search-clear");
  if (drawerClearButton) drawerClearButton.onclick = () => clearSmartSearchFilter();
  // Another map (History, scan, standalone scan) gets its own keywords, and a filter set on the
  // previous map is cleared. Redraws of the same map keep both.
  window.addEventListener("trailgraph:graph-rendered", (renderEvent) => {
    const mapKey = (renderEvent.detail && renderEvent.detail.mapKey) || "";
    if (mapKey === keywordMapKey) return;
    keywordMapKey = mapKey;
    if (appState.pathFilter) clearSmartSearchFilter();
    refreshRecurringKeywords();
  });
  // Edits (Create POI, Cypher mutations, Sync) can change the counts.
  window.addEventListener("trailgraph:map-graph-updated", () => refreshRecurringKeywords());
  window.addEventListener("trailgraph:map-graph-synced", () => refreshRecurringKeywords());
  renderActiveFilterPill();
}
