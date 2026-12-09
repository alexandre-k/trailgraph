/**
 * Smart Search and its keywords in the RelateDB Cypher drawer, and the active-filter pill in the
 * top bar.
 *
 * Keywords come from the snapped POIs of the map on screen (`poi-keywords.js`): the categories of
 * its places (`station`, `toilet`, `restaurant`…) and their names, read from RelateDB
 * (`POI_KEYWORDS_CYPHER`), else from the graph drawn on the device (standalone scans, offline
 * sample). Each map has its own set (`keywordSetsByMap`): a city map offers its shops and stations,
 * a ski map its lifts and lodges, and nothing of one map is ever shown on another; a reply for a
 * map no longer on screen only fills that map's own set.
 *
 * A chip tap or a typed query lists the matching POIs in the results table (the same search as
 * Cypher against RelateDB when a server answers; rows highlight their POI on touch), and routes to
 * the nearest one. A typed query that names no place but a grade or path type of this map's own
 * paths (`beginner`, `lift` on a ski map) still filters the paths (`appState.pathFilter`): only
 * matching paths are routed and tappable, and they are drawn wide and opaque while the others fade
 * to thin lines, until `Clear Filter`. Each search replaces the previous one: its result points,
 * the route to one of its results and (for a place search) its path filter go.
 */

import { $, appState, setStatusLine, showToast } from "./state.js";
import {
  clearActiveCypherRouteLayer,
  clearCypherResults,
  executeMapCypher,
  loadRoute,
  postJson,
  renderCypherResults,
  selectCypherHitForNode,
} from "./graph-api.js";
import {
  buildMapKeywordSet,
  buildPathFilterCypher,
  describePathFilter,
  parsePathFilterQuery,
  RECURRING_KEYWORDS_CYPHER,
  restrictFilterToMapKeywords,
} from "./path-filter.js";
import {
  buildPoiKeywordSet,
  buildPoiSearchCriteria,
  buildPoiSearchCypher,
  findMatchingPois,
  nearestPoi,
  POI_KEYWORDS_CYPHER,
  poiRecordsFromCypherRows,
  poiRecordsFromGraph,
} from "./poi-keywords.js";
import { clearSearchResultDestination, hasRouteDestination, refreshDestinationRoute } from "./route-sync.js";
import { MAP_CHANGING_EVENT } from "./route-target.js";

const KEYWORD_LIMIT = 10;
/** Fired (on `window`) when another map is about to replace the one on screen (defined in `route-target.js`). */
export { MAP_CHANGING_EVENT };
const SEARCH_PLACEHOLDER_PREFIX = "Smart Search: ";
const LOADING_PLACEHOLDER = SEARCH_PLACEHOLDER_PREFIX + "places on this map";
const NO_PLACES_PLACEHOLDER = SEARCH_PLACEHOLDER_PREFIX + "no places on this map yet";
let keywordRequestId = 0;
/** Map the keywords and the search belong to (`activeScenario`, or `standalone:<scan>`). */
let keywordMapKey = null;
/**
 * Each map's own keyword set, keyed by map key: `{ poiKeywords, pathKeywords, sourceLabel }`, where
 * `poiKeywords` (`buildPoiKeywordSet`) drives the chips and the POI search and `pathKeywords`
 * (`buildMapKeywordSet`) only checks typed path filters. A map opened again shows its own set at
 * once while it is refreshed.
 */
const keywordSetsByMap = new Map();
/** Keyword set of the map in `keywordMapKey`, or null while it loads. */
let activeKeywordSet = null;
/** The query (lower case) whose results or filter are shown, for the active chip. */
let activeSearchQuery = "";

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
  if (source) source.textContent = keywords.length ? sourceLabel : "no snapped POIs on this map yet";
  if (!container) return;
  container.replaceChildren();
  for (const { keyword, count, kind } of keywords) {
    const chip = document.createElement("button");
    chip.type = "button";
    chip.dataset.keyword = keyword;
    chip.dataset.keywordKind = kind;
    chip.className = "ios-glass-btn px-2.5 py-0.5 font-mono text-mono-sm";
    chip.textContent = keyword;
    if (count > 1 || kind === "category") {
      const countBadge = document.createElement("span");
      countBadge.className = "text-ink-muted ml-1";
      countBadge.textContent = String(count);
      chip.appendChild(countBadge);
    }
    chip.onclick = () => {
      const searchInput = $("smart-search-input");
      if (searchInput) searchInput.value = keyword;
      applySmartSearch(keyword);
    };
    container.appendChild(chip);
  }
  refreshKeywordHighlight();
}

/** Keyword set from the drawn graph (standalone scan, offline sample, or a RelateDB reply that failed). */
function localKeywordSet() {
  return {
    poiKeywords: buildPoiKeywordSet(poiRecordsFromGraph(appState.activeMapNodes, appState.renderedNetwork)),
    pathKeywords: buildMapKeywordSet(appState.renderedNetwork || []),
    sourceLabel: "from the graph on this device",
  };
}

/** The grade vocabulary of the map's paths (`ski` or `trail`), for the filter pill. */
function activePathVocabulary() {
  return activeKeywordSet ? activeKeywordSet.pathKeywords.vocabulary : undefined;
}

function renderSearchPlaceholder() {
  const searchInput = $("smart-search-input");
  if (!searchInput) return;
  if (!activeKeywordSet) {
    searchInput.placeholder = LOADING_PLACEHOLDER;
    return;
  }
  const exampleQuery = activeKeywordSet.poiKeywords.exampleQuery;
  searchInput.placeholder = exampleQuery ? SEARCH_PLACEHOLDER_PREFIX + exampleQuery : NO_PLACES_PLACEHOLDER;
}

/** Store `keywordSet` in its map's own container; show it only while that map is on screen. */
function storeMapKeywordSet(mapKey, keywordSet) {
  keywordSetsByMap.set(mapKey, keywordSet);
  if (mapKey !== keywordMapKey) return;
  activeKeywordSet = keywordSet;
  renderKeywordChips(keywordSet.poiKeywords.keywords.slice(0, KEYWORD_LIMIT), keywordSet.sourceLabel);
  renderSearchPlaceholder();
  renderActiveFilterPill();
}

/** Show that nothing of another map is left while this map's keywords load. */
function showKeywordsLoading() {
  activeKeywordSet = null;
  renderKeywordChips([], "");
  const source = $("recurring-keywords-source");
  if (source) source.textContent = "loading this map's places…";
  renderSearchPlaceholder();
}

/** Refresh the keywords of the active map: its snapped POIs in RelateDB first, the drawn graph otherwise. */
export async function refreshRecurringKeywords() {
  const requestId = ++keywordRequestId;
  const requestedMapKey = keywordMapKey;
  if (requestedMapKey === null) return;
  if (appState.standaloneGraph || appState.isOffline) {
    storeMapKeywordSet(requestedMapKey, localKeywordSet());
    return;
  }
  // Taken now: by the time RelateDB answers, the graph drawn may be another map's.
  const fallbackSet = localKeywordSet();
  const cypherUrl = "/api/maps/" + encodeURIComponent(appState.activeScenario || "park") + "/cypher";
  const [poiResponse, pathResponse] = await Promise.all([
    postJson(cypherUrl, { query: POI_KEYWORDS_CYPHER }),
    postJson(cypherUrl, { query: RECURRING_KEYWORDS_CYPHER }),
  ]);
  const keywordSet = {
    poiKeywords:
      poiResponse && poiResponse.ok
        ? buildPoiKeywordSet(poiRecordsFromCypherRows(cypherRowsAsObjects(poiResponse.json)))
        : fallbackSet.poiKeywords,
    pathKeywords:
      pathResponse && pathResponse.ok ? buildMapKeywordSet(cypherRowsAsObjects(pathResponse.json)) : fallbackSet.pathKeywords,
    sourceLabel: poiResponse && poiResponse.ok ? "from RelateDB · this map's places" : fallbackSet.sourceLabel,
  };
  // A reply for a map that is no longer on screen only fills that map's own container.
  if (requestId !== keywordRequestId || requestedMapKey !== keywordMapKey) {
    keywordSetsByMap.set(requestedMapKey, keywordSet);
    return;
  }
  storeMapKeywordSet(requestedMapKey, keywordSet);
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
  if (label) label.textContent = describePathFilter(appState.pathFilter, activePathVocabulary());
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

function setSearchMessage(text) {
  const message = $("smart-search-message");
  if (message) message.textContent = text;
}

function showCypherInInput(queryText) {
  const cypherInput = $("cypher-input");
  if (!cypherInput) return;
  cypherInput.value = queryText;
  appState.cypherInputDirty = true;
}

/**
 * List the POIs matching `queryText` in the results table (RelateDB when a server answers, else
 * from the device's graph), mark them on the map and route to the nearest one.
 */
async function showPoiSearchResults(queryText, criteria, matchingPois) {
  activeSearchQuery = queryText.trim().toLowerCase();
  refreshKeywordHighlight();
  const nearest = nearestPoi(matchingPois, appState.userPosition);
  const searchCypher = buildPoiSearchCypher(criteria);
  showCypherInInput(searchCypher);
  if (!appState.standaloneGraph && !appState.isOffline) {
    await executeMapCypher(appState.activeScenario, searchCypher);
  } else {
    renderCypherResults({
      columns: ["poi_id", "name", "category", "lat", "lon"],
      rows: matchingPois.map((poi) => [poi.id, poi.name, poi.category, poi.lat, poi.lon]),
      row_count: matchingPois.length,
    });
  }
  const placeCount = matchingPois.length + " place" + (matchingPois.length === 1 ? "" : "s");
  if (!nearest) {
    setSearchMessage(placeCount + " match “" + queryText.trim() + "”");
    return;
  }
  const distanceLabel = nearest.distanceMeters === null ? "" : " (" + Math.round(nearest.distanceMeters) + " m)";
  const summary =
    placeCount + " match “" + queryText.trim() + "” · route to the nearest: " + nearest.poi.name + distanceLabel;
  setSearchMessage(summary);
  setStatusLine("Smart Search: " + summary);
  selectCypherHitForNode(nearest.poi.id);
  window.dispatchEvent(
    new CustomEvent("trailgraph:destination-selected", {
      detail: { nodeId: nearest.poi.id, fromCypherHit: true },
    }),
  );
}

/**
 * Filter the paths by a typed grade or path type of this map's own paths. Returns false when the
 * query names none.
 */
async function applyPathFilterQuery(queryText) {
  const parsed = parsePathFilterQuery(queryText);
  if (!parsed.filter) return false;
  const { filter, absentKeywords } = restrictFilterToMapKeywords(
    parsed.filter,
    activeKeywordSet.pathKeywords.keywords,
    parsed.typedWords,
  );
  if (!filter) return false;
  appState.pathFilter = filter;
  activeSearchQuery = queryText.trim().toLowerCase();
  const filterCypher = buildPathFilterCypher(filter);
  showCypherInInput(filterCypher);
  renderActiveFilterPill();
  await redrawForFilter();
  const drawnCount = countDrawnPaths();
  const filterLabel = describePathFilter(filter, activePathVocabulary());
  const summary = filterLabel + ": " + drawnCount + " path(s) highlighted, " + (appState.hiddenEdgeCount || 0) + " dimmed";
  const ignoredWords = [...absentKeywords.map((keyword) => keyword + " (not on this map)"), ...parsed.unknownWords];
  setSearchMessage(summary + (ignoredWords.length ? " (ignored: " + ignoredWords.join(", ") + ")" : ""));
  setStatusLine("Filter " + summary);
  if (!drawnCount) showToast("No path matches " + filterLabel);
  // The same filter as Cypher against RelateDB: the matching edges fill the results table.
  if (!appState.standaloneGraph && !appState.isOffline) {
    executeMapCypher(appState.activeScenario, filterCypher);
  }
  refreshKeywordHighlight();
  return true;
}

/**
 * Apply a Smart Search query (typed or a chip): places of this map first, then a grade or path
 * type of its paths; otherwise say what the map has.
 */
export async function applySmartSearch(queryText) {
  const query = String(queryText || "").trim();
  if (!activeKeywordSet) {
    setSearchMessage("Loading this map's places… try again in a moment.");
    refreshRecurringKeywords();
    return;
  }
  const poiKeywords = activeKeywordSet.poiKeywords;
  if (!query) {
    setSearchMessage(
      poiKeywords.exampleQuery
        ? "Type a place or category of this map, e.g. “" + poiKeywords.exampleQuery + "”."
        : "This map has no snapped places yet.",
    );
    return;
  }
  // A new search replaces the previous one: its result points, its selected row and the route to
  // one of its results go, so only what this search found stays highlighted.
  clearCypherResults();
  clearSearchResultDestination();
  const criteria = buildPoiSearchCriteria(query, poiKeywords);
  const matchingPois = findMatchingPois(criteria, poiKeywords);
  if (matchingPois.length) {
    // Places replace a previous path filter too: every path is drawn (and routed) again.
    if (appState.pathFilter) {
      appState.pathFilter = null;
      renderActiveFilterPill();
      await redrawForFilter();
    }
    await showPoiSearchResults(query, criteria, matchingPois);
    return;
  }
  if (await applyPathFilterQuery(query)) return;
  const onThisMap = poiKeywords.keywords
    .slice(0, KEYWORD_LIMIT)
    .map((entry) => entry.keyword)
    .join(", ");
  setSearchMessage(
    "No place on this map matches “" + query + "”." + (onThisMap ? " This map has: " + onThisMap + "." : ""),
  );
}

/** Clear the search: the query, the active chip, and a path filter (every path drawn and routed again). */
export async function clearSmartSearchFilter() {
  activeSearchQuery = "";
  const searchInput = $("smart-search-input");
  if (searchInput) searchInput.value = "";
  setSearchMessage("");
  refreshKeywordHighlight();
  if (!appState.pathFilter) return;
  appState.pathFilter = null;
  renderActiveFilterPill();
  await redrawForFilter();
  setStatusLine("Filter cleared: " + countDrawnPaths() + " path(s) shown");
}

function refreshKeywordHighlight() {
  const container = $("recurring-keywords");
  if (!container) return;
  container.querySelectorAll("button").forEach((chip) => {
    const isActive = Boolean(activeSearchQuery) && (chip.dataset.keyword || "").toLowerCase() === activeSearchQuery;
    chip.classList.toggle("ios-glass-pill-active", isActive);
    chip.setAttribute("aria-pressed", isActive ? "true" : "false");
  });
}

/** Forget the previous map's search, results and filter at once (another map is being drawn). */
function resetSearchForNewMap() {
  activeSearchQuery = "";
  clearCypherResults();
  const searchInput = $("smart-search-input");
  if (searchInput) searchInput.value = "";
  setSearchMessage("");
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
  // Another map (History, scan, standalone scan) gets its own keywords, and a search or filter of
  // the previous map is cleared. Redraws of the same map keep both.
  window.addEventListener("trailgraph:graph-rendered", (renderEvent) => {
    const mapKey = (renderEvent.detail && renderEvent.detail.mapKey) || "";
    if (mapKey === keywordMapKey) return;
    keywordMapKey = mapKey;
    // The previous map's chips go at once: they must never be tappable on this map. A map seen
    // before shows its own stored keywords while they are refreshed.
    showKeywordsLoading();
    resetSearchForNewMap();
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
    resetSearchForNewMap();
    if (appState.pathFilter) {
      appState.pathFilter = null;
      renderActiveFilterPill();
    }
  });
  // Edits (Create POI, Refresh VLM, Cypher mutations, Sync, Refresh paths) change the places.
  window.addEventListener("trailgraph:map-graph-updated", () => refreshRecurringKeywords());
  window.addEventListener("trailgraph:map-graph-synced", () => refreshRecurringKeywords());
  renderActiveFilterPill();
}
