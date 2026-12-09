/**
 * Smart Search and Recurring Keywords in the RelateDB Cypher drawer, and the active-filter pill in
 * the top bar. Keywords are the most frequent grades, path types and step-free values of the active
 * map's edges in RelateDB (`RECURRING_KEYWORDS_CYPHER`), else of the graph drawn on the device
 * (standalone scans, offline sample). A chip tap or a typed query sets `appState.pathFilter`, shows
 * the matching edges' Cypher (run against RelateDB when a server answers), and redraws: only
 * matching paths are drawn and routed until `Clear Filter`.
 *
 * Keywords are kept per map, each map in its own container (`keywordSetsByMap`, filled by
 * `buildMapKeywordSet` from that map's edges only): its chips, its grade words (`beginner` on a ski
 * map, `easy` on a park), the search placeholder ("Smart Search: easy road") and the filter pill.
 * The chips are cleared as soon as another map is drawn, a reply for a previous map only fills that
 * map's own container, and a typed query may only use attributes that exist on the current map's
 * paths (`restrictFilterToMapKeywords`).
 */

import { $, appState, setStatusLine, showToast } from "./state.js";
import { clearActiveCypherRouteLayer, executeMapCypher, loadRoute, postJson } from "./graph-api.js";
import {
  buildMapKeywordSet,
  buildPathFilterCypher,
  describePathFilter,
  parsePathFilterQuery,
  RECURRING_KEYWORDS_CYPHER,
  restrictFilterToMapKeywords,
} from "./path-filter.js";
import { hasRouteDestination, refreshDestinationRoute } from "./route-sync.js";

const KEYWORD_LIMIT = 8;
/** Fired (on `window`) when another map is about to replace the one on screen. */
export const MAP_CHANGING_EVENT = "trailgraph:map-changing";
const SEARCH_PLACEHOLDER_PREFIX = "Smart Search: ";
const LOADING_PLACEHOLDER = SEARCH_PLACEHOLDER_PREFIX + "paths on this map";
let keywordRequestId = 0;
/** Map the keywords and the filter belong to (`activeScenario`, or `standalone:<scan>`). */
let keywordMapKey = null;
/**
 * Each map's own keyword set (`{ vocabulary, keywords, exampleQuery, sourceLabel }`), keyed by map
 * key: a map opened again shows its own keywords at once while they are refreshed.
 */
const keywordSetsByMap = new Map();
/** Keyword set of the map in `keywordMapKey`, or null while it loads. */
let activeKeywordSet = null;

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

/** Keyword set from the drawn graph (standalone scan, offline sample, or a RelateDB reply that failed). */
function localKeywordSet() {
  return { ...buildMapKeywordSet(appState.renderedNetwork || []), sourceLabel: "from the graph on this device" };
}

/** The vocabulary the map on screen speaks (`ski` grades or `trail` grades). */
function activeVocabulary() {
  return activeKeywordSet ? activeKeywordSet.vocabulary : undefined;
}

function renderSearchPlaceholder() {
  const searchInput = $("smart-search-input");
  if (!searchInput) return;
  const exampleQuery = activeKeywordSet && activeKeywordSet.exampleQuery;
  searchInput.placeholder = exampleQuery ? SEARCH_PLACEHOLDER_PREFIX + exampleQuery : LOADING_PLACEHOLDER;
}

/** Store `keywordSet` in its map's own container; show it only while that map is on screen. */
function storeMapKeywordSet(mapKey, keywordSet) {
  keywordSetsByMap.set(mapKey, keywordSet);
  if (mapKey !== keywordMapKey) return;
  activeKeywordSet = keywordSet;
  renderKeywordChips(keywordSet.keywords.slice(0, KEYWORD_LIMIT), keywordSet.sourceLabel);
  renderSearchPlaceholder();
  renderActiveFilterPill();
}

/** Show that nothing of another map is left while this map's keywords load. */
function showKeywordsLoading() {
  activeKeywordSet = null;
  renderKeywordChips([], "");
  const source = $("recurring-keywords-source");
  if (source) source.textContent = "loading this map's keywords…";
  renderSearchPlaceholder();
}

/** Refresh the Recurring Keywords for the active map: RelateDB first, the drawn graph otherwise. */
export async function refreshRecurringKeywords() {
  const requestId = ++keywordRequestId;
  const requestedMapKey = keywordMapKey;
  if (requestedMapKey === null) return;
  if (appState.standaloneGraph || appState.isOffline) {
    storeMapKeywordSet(requestedMapKey, localKeywordSet());
    return;
  }
  const response = await postJson(
    "/api/maps/" + encodeURIComponent(appState.activeScenario || "park") + "/cypher",
    { query: RECURRING_KEYWORDS_CYPHER },
  );
  const relateDbSet = response && response.ok ? buildMapKeywordSet(cypherRowsAsObjects(response.json)) : null;
  // A reply for a map that is no longer on screen only fills that map's own container.
  if (requestId !== keywordRequestId || requestedMapKey !== keywordMapKey) {
    if (relateDbSet && relateDbSet.keywords.length) {
      keywordSetsByMap.set(requestedMapKey, { ...relateDbSet, sourceLabel: "from RelateDB · this map" });
    }
    return;
  }
  if (relateDbSet && relateDbSet.keywords.length) {
    storeMapKeywordSet(requestedMapKey, { ...relateDbSet, sourceLabel: "from RelateDB · this map" });
  } else {
    storeMapKeywordSet(requestedMapKey, localKeywordSet());
  }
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
  if (label) label.textContent = describePathFilter(appState.pathFilter, activeVocabulary());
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
  const parsed = parsePathFilterQuery(queryText);
  const unknownWords = parsed.unknownWords;
  const message = $("smart-search-message");
  if (!parsed.filter) {
    const exampleQuery = activeKeywordSet && activeKeywordSet.exampleQuery;
    const text = unknownWords.length
      ? "No path attribute matches “" + unknownWords.join(" ") + "”. Try a keyword below."
      : "Type a grade or path type" + (exampleQuery ? ", e.g. “" + exampleQuery + "”." : ".");
    if (message) message.textContent = text;
    return;
  }
  if (!activeKeywordSet) {
    if (message) message.textContent = "Loading this map's keywords… try again in a moment.";
    refreshRecurringKeywords();
    return;
  }
  // Only attributes of this map's own paths can be searched.
  const mapKeywords = activeKeywordSet.keywords;
  const { filter, absentKeywords } = restrictFilterToMapKeywords(parsed.filter, mapKeywords, parsed.typedWords);
  if (!filter) {
    const onThisMap = mapKeywords.map((entry) => entry.keyword).join(", ");
    if (message) {
      message.textContent =
        "“" + absentKeywords.join(", ") + "” is not on this map." + (onThisMap ? " This map has: " + onThisMap + "." : "");
    }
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
  const summary = describePathFilter(filter, activeVocabulary()) + ": " + drawnCount + " path(s) shown, " + (appState.hiddenEdgeCount || 0) + " hidden";
  const ignoredWords = [...absentKeywords.map((keyword) => keyword + " (not on this map)"), ...unknownWords];
  if (message) {
    message.textContent = summary + (ignoredWords.length ? " (ignored: " + ignoredWords.join(", ") + ")" : "");
  }
  setStatusLine("Filter " + summary);
  if (!drawnCount) showToast("No path matches " + describePathFilter(filter, activeVocabulary()));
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
    // The previous map's chips go at once: they must never be tappable on this map. A map seen
    // before shows its own stored keywords while they are refreshed.
    showKeywordsLoading();
    if (appState.pathFilter) clearSmartSearchFilter();
    const storedSet = keywordSetsByMap.get(mapKey);
    if (storedSet) storeMapKeywordSet(mapKey, storedSet);
    refreshRecurringKeywords();
  });
  // Another map is being opened (History, scan): its predecessor's chips and filter go before it
  // is even drawn, so no keyword of the previous map is ever tappable on the new one.
  window.addEventListener(MAP_CHANGING_EVENT, () => {
    keywordMapKey = null;
    keywordRequestId += 1;
    showKeywordsLoading();
    if (appState.pathFilter) {
      appState.pathFilter = null;
      const searchInput = $("smart-search-input");
      if (searchInput) searchInput.value = "";
      const message = $("smart-search-message");
      if (message) message.textContent = "";
      renderActiveFilterPill();
    }
  });
  // Edits (Create POI, Cypher mutations, Sync) can change the counts.
  window.addEventListener("trailgraph:map-graph-updated", () => refreshRecurringKeywords());
  window.addEventListener("trailgraph:map-graph-synced", () => refreshRecurringKeywords());
  renderActiveFilterPill();
}
