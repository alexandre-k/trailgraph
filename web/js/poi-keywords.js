/**
 * Smart Search keywords derived from the snapped POIs of one map (pure).
 *
 * Every map gets its own keywords from its own places: the categories its snapped POIs carry
 * (`station`, `toilet`, `restaurant`…, with counts) and the POIs' names (`マクドナルド 門前仲町店`,
 * `Lift G`). A city map therefore offers its shops and stations, a ski map its lifts and lodges, and
 * no map shows words of another. A query (a chip or typed words) becomes search criteria that are
 * applied the same way on the device (`findMatchingPois`) and in RelateDB (`buildPoiSearchCypher`),
 * so the results table and the route to the nearest match always agree.
 */

/**
 * The snapped POIs of the map in `$map_id` (bound by the server), each once. A POI counts when it
 * has a `SNAPPED_TO` link onto the path network, i.e. it can be routed to.
 */
export const POI_KEYWORDS_CYPHER =
  "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->() " +
  "RETURN DISTINCT p.id AS poi_id, p.name AS name, p.name_en AS name_en, p.category AS category, " +
  "p.lat AS lat, p.lon AS lon ORDER BY name";

/**
 * Keyword shown for each POI category, and the words that also mean it. Categories without a
 * keyword (`pin`, `you_are_here`) say nothing about the place; such POIs are found by name.
 */
const CATEGORY_KEYWORDS = Object.freeze({
  station: { keyword: "station", synonyms: ["stations", "train", "subway", "metro", "駅"] },
  store: { keyword: "shop", synonyms: ["shops", "store", "stores", "convenience store", "コンビニ"] },
  mall: { keyword: "mall", synonyms: ["shopping", "shopping mall"] },
  restaurant: { keyword: "restaurant", synonyms: ["restaurants", "food", "cafe", "eat", "食堂"] },
  toilet: { keyword: "toilet", synonyms: ["toilets", "wc", "restroom", "restrooms", "トイレ"] },
  parking: { keyword: "parking", synonyms: ["car park", "駐車場"] },
  first_aid: { keyword: "first aid", synonyms: ["first_aid", "medical"] },
  hospital: { keyword: "hospital", synonyms: ["hospitals", "clinic", "病院"] },
  school: { keyword: "school", synonyms: ["schools", "ski school", "学校"] },
  shrine: { keyword: "shrine", synonyms: ["shrines", "temple", "temples", "神社", "寺"] },
  bath: { keyword: "bath", synonyms: ["onsen", "hot spring", "温泉"] },
  bus_stop: { keyword: "bus stop", synonyms: ["bus_stop", "bus", "バス停"] },
  park: { keyword: "park", synonyms: ["parks", "garden", "公園"] },
  information: { keyword: "information", synonyms: ["info", "案内所"] },
  ticket: { keyword: "tickets", synonyms: ["ticket", "lift ticket"] },
  rental: { keyword: "rental", synonyms: ["rentals", "rent"] },
  nursery: { keyword: "nursery", synonyms: ["kids", "childcare"] },
  landmark: { keyword: "landmark", synonyms: ["landmarks", "sight"] },
  pin: null,
  you_are_here: null,
});

const MAX_NAME_KEYWORD_LENGTH = 24;

function normalizeText(text) {
  return String(text ?? "")
    .normalize("NFKC")
    .toLowerCase()
    .replace(/\s+/g, " ")
    .trim();
}

/** The chip word for `category`, or null for categories that do not describe the place. */
export function categoryKeyword(category) {
  const normalized = normalizeText(category);
  if (!normalized) return null;
  if (Object.hasOwn(CATEGORY_KEYWORDS, normalized)) {
    const entry = CATEGORY_KEYWORDS[normalized];
    return entry ? entry.keyword : null;
  }
  return normalized.replace(/_/g, " ");
}

/** Every stored category a query word stands for (`food` → `restaurant`, `shop` → `store`). */
function categoriesMeantBy(word) {
  const normalized = normalizeText(word);
  if (!normalized) return [];
  const categories = [];
  for (const [category, entry] of Object.entries(CATEGORY_KEYWORDS)) {
    if (category === normalized) categories.push(category);
    else if (entry && (entry.keyword === normalized || entry.synonyms.includes(normalized))) categories.push(category);
  }
  return categories;
}

/** One POI as the keyword set stores it. */
function toPoiRecord({ id, name, nameEn, category, lat, lon }) {
  const trimmedName = String(name ?? "").trim();
  if (!id || !trimmedName) return null;
  return {
    id: String(id),
    name: trimmedName,
    nameEn: nameEn ? String(nameEn).trim() : "",
    category: normalizeText(category) || "landmark",
    lat: Number(lat),
    lon: Number(lon),
  };
}

/** POIs from `POI_KEYWORDS_CYPHER` rows (objects keyed by column). */
export function poiRecordsFromCypherRows(rows) {
  return (Array.isArray(rows) ? rows : [])
    .map((row) =>
      toPoiRecord({
        id: row.poi_id,
        name: row.name,
        nameEn: row.name_en,
        category: row.category,
        lat: row.lat,
        lon: row.lon,
      }),
    )
    .filter(Boolean);
}

/**
 * Snapped POIs of the graph drawn on the device (standalone scan, offline sample): POI nodes marked
 * `snapped` (standalone scans) or that a `SNAPPED_TO` edge of `network` joins to the paths.
 */
export function poiRecordsFromGraph(nodes, network) {
  const snappedIds = new Set();
  for (const edge of Array.isArray(network) ? network : []) {
    if (!edge || edge.type !== "SNAPPED_TO") continue;
    if (edge.from) snappedIds.add(String(edge.from));
    if (edge.to) snappedIds.add(String(edge.to));
  }
  const seenIds = new Set();
  const records = [];
  for (const node of Array.isArray(nodes) ? nodes : []) {
    if (!node || node.label !== "POI") continue;
    if (!(node.snapped === true || snappedIds.has(String(node.id)))) continue;
    if (seenIds.has(String(node.id))) continue;
    seenIds.add(String(node.id));
    const record = toPoiRecord({
      id: node.id,
      name: node.name,
      nameEn: node.name_en ?? node.nameEn,
      category: node.category ?? node.kind,
      lat: node.lat,
      lon: node.lon,
    });
    if (record) records.push(record);
  }
  return records.sort((left, right) => left.name.localeCompare(right.name));
}

/**
 * `{ keywords, pois, exampleQuery }` for one map: category keywords (most POIs first), then the
 * names of its POIs. Each keyword is `{ keyword, count, kind: "category" | "name" }`.
 */
export function buildPoiKeywordSet(poiRecords) {
  const pois = (Array.isArray(poiRecords) ? poiRecords : []).filter(Boolean);
  const categoryCounts = new Map();
  for (const poi of pois) {
    const keyword = categoryKeyword(poi.category);
    if (keyword) categoryCounts.set(keyword, (categoryCounts.get(keyword) || 0) + 1);
  }
  const categoryEntries = [...categoryCounts.entries()]
    .map(([keyword, count]) => ({ keyword, count, kind: "category" }))
    .sort((left, right) => right.count - left.count || left.keyword.localeCompare(right.keyword));
  const takenKeywords = new Set(categoryEntries.map((entry) => entry.keyword));
  const nameCounts = new Map();
  for (const poi of pois) {
    const keyword = poi.name.length <= MAX_NAME_KEYWORD_LENGTH ? poi.name : poi.name.slice(0, MAX_NAME_KEYWORD_LENGTH).trim();
    const normalized = normalizeText(keyword);
    if (!normalized || takenKeywords.has(normalized)) continue;
    const existing = nameCounts.get(normalized);
    if (existing) existing.count += 1;
    else nameCounts.set(normalized, { keyword, count: 1, kind: "name" });
  }
  const nameEntries = [...nameCounts.values()].sort(
    (left, right) => right.count - left.count || left.keyword.localeCompare(right.keyword),
  );
  const keywords = [...categoryEntries, ...nameEntries];
  return { keywords, pois, exampleQuery: keywords.length ? keywords[0].keyword : null };
}

/**
 * Search criteria for `queryText`: a list of terms that must all hold; a term holds for a POI whose
 * category is one of `term.categories` or whose name (or English name) contains `term.text`. The
 * whole query is one term when it is a keyword or part of a POI name; otherwise each word is a term.
 */
export function buildPoiSearchCriteria(queryText, keywordSet) {
  const query = normalizeText(queryText);
  if (!query) return [];
  const pois = (keywordSet && keywordSet.pois) || [];
  const wholeQueryTerm = { categories: categoriesMeantBy(query), text: query };
  const wholeQueryMatches = pois.some((poi) => poiMatchesTerm(poi, wholeQueryTerm));
  const words = query.split(" ");
  if (wholeQueryMatches || words.length === 1) return [wholeQueryTerm];
  return words.map((word) => ({ categories: categoriesMeantBy(word), text: word }));
}

function poiMatchesTerm(poi, term) {
  if (term.categories.includes(poi.category)) return true;
  if (!term.text) return false;
  return normalizeText(poi.name).includes(term.text) || normalizeText(poi.nameEn).includes(term.text);
}

/** POIs of `keywordSet` meeting every term of `criteria`. */
export function findMatchingPois(criteria, keywordSet) {
  if (!Array.isArray(criteria) || !criteria.length) return [];
  const pois = (keywordSet && keywordSet.pois) || [];
  return pois.filter((poi) => criteria.every((term) => poiMatchesTerm(poi, term)));
}

function cypherString(text) {
  return "'" + String(text).replace(/\\/g, "\\\\").replace(/'/g, "\\'") + "'";
}

/** The same search as Cypher over the snapped POIs of `$map_id`, for the results table. */
export function buildPoiSearchCypher(criteria) {
  const termConditions = (Array.isArray(criteria) ? criteria : []).map((term) => {
    const alternatives = [];
    if (term.categories.length) {
      alternatives.push("toLower(coalesce(p.category, '')) IN [" + term.categories.map(cypherString).join(", ") + "]");
    }
    if (term.text) {
      alternatives.push("toLower(p.name) CONTAINS " + cypherString(term.text));
      alternatives.push("toLower(coalesce(p.name_en, '')) CONTAINS " + cypherString(term.text));
    }
    return "(" + alternatives.join(" OR ") + ")";
  });
  return (
    "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->()" +
    (termConditions.length ? " WHERE " + termConditions.join(" AND ") : "") +
    " RETURN DISTINCT p.id AS poi_id, p.name AS name, p.category AS category, p.lat AS lat, p.lon AS lon ORDER BY name"
  );
}

/** Great-circle distance (m) between `[lat, lon]` points. */
function distanceMeters(from, to) {
  const toRadians = (degrees) => (degrees * Math.PI) / 180;
  const deltaLat = toRadians(to[0] - from[0]);
  const deltaLon = toRadians(to[1] - from[1]);
  const chord =
    Math.sin(deltaLat / 2) ** 2 + Math.cos(toRadians(from[0])) * Math.cos(toRadians(to[0])) * Math.sin(deltaLon / 2) ** 2;
  return 2 * 6371008.8 * Math.asin(Math.min(1, Math.sqrt(chord)));
}

/**
 * The POI of `pois` nearest to `position` (`{ lat, lng }` or `[lat, lon]`) with its straight-line
 * distance, or the first POI (distance null) when no position is known.
 */
export function nearestPoi(pois, position) {
  const candidates = (Array.isArray(pois) ? pois : []).filter(
    (poi) => Number.isFinite(poi.lat) && Number.isFinite(poi.lon),
  );
  if (!candidates.length) return null;
  const origin = Array.isArray(position)
    ? position
    : position && Number.isFinite(position.lat)
      ? [position.lat, Number.isFinite(position.lng) ? position.lng : position.lon]
      : null;
  if (!origin || !origin.every(Number.isFinite)) return { poi: candidates[0], distanceMeters: null };
  let best = null;
  for (const poi of candidates) {
    const distance = distanceMeters(origin, [poi.lat, poi.lon]);
    if (!best || distance < best.distanceMeters) best = { poi, distanceMeters: distance };
  }
  return best;
}
