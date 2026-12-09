/**
 * Smart Search path filter (pure). A typed query ("beginner ski paths") or a Recurring Keyword
 * chip becomes `{ difficulties, pathTypes, stepFreeOnly }`:
 *
 * - drawn: `renderRouteGraph` hides every path edge that does not match;
 * - routed: sent as `path_filter` to `GET /api/route` and `$path_filter` to
 *   `CALL trailgraph.route_from_gps(...)` (`src/graph/path_filter.rs` applies the same rules), and
 *   to the standalone router (`isEdgeAllowed`);
 * - shown as Cypher: `buildPathFilterCypher` lists the matching RelateDB edges.
 *
 * Values of one field are alternatives, fields combine with AND. Connectors (`SNAPPED_TO`,
 * `poi_snap`) always pass so POIs stay reachable. Lifts carry the placeholder grade `easy`: a grade
 * never matches a lift unless `lift` is one of the requested path types.
 *
 * Keywords are per map: `buildMapKeywordSet` derives a map's keywords, its grade vocabulary (ski
 * grades on a ski map, walking grades on a park or trail map) and its example query from that map's
 * own edges only. The filter itself stays canonical (`beginner` | `intermediate` | `expert`), so
 * the `path_filter` wire format is the same on every map.
 */

/** Canonical grades and their stored synonyms (`easy` / `moderate` / `hard` on walkways). */
const DIFFICULTY_SYNONYMS = Object.freeze({
  beginner: "beginner",
  easy: "beginner",
  green: "beginner",
  novice: "beginner",
  intermediate: "intermediate",
  moderate: "intermediate",
  medium: "intermediate",
  red: "intermediate",
  blue: "intermediate",
  expert: "expert",
  advanced: "expert",
  hard: "expert",
  difficult: "expert",
  black: "expert",
});

/** Search words for path types (`path_type` wire values). */
const PATH_TYPE_SYNONYMS = Object.freeze({
  ski: "ski_run",
  run: "ski_run",
  runs: "ski_run",
  ski_run: "ski_run",
  piste: "ski_run",
  pistes: "ski_run",
  slope: "ski_run",
  slopes: "ski_run",
  course: "ski_run",
  courses: "ski_run",
  lift: "lift",
  lifts: "lift",
  chairlift: "lift",
  chairlifts: "lift",
  gondola: "lift",
  trail: "hiking_trail",
  trails: "hiking_trail",
  hiking: "hiking_trail",
  hiking_trail: "hiking_trail",
  walkway: "walkway",
  walkways: "walkway",
  footpath: "walkway",
  footpaths: "walkway",
  sidewalk: "walkway",
  road: "road",
  roads: "road",
  street: "road",
  streets: "road",
  exit: "exit",
  exits: "exit",
});

const STEP_FREE_WORDS = new Set(["step-free", "step_free", "stepfree", "accessible", "wheelchair", "barrier-free"]);

/** Words that add nothing to a path search. */
const FILLER_WORDS = new Set([
  "path", "paths", "only", "show", "all", "the", "a", "an", "and", "or", "with", "of", "for",
  "me", "edges", "edge", "level", "grade", "grades", "difficulty", "map", "routes", "route",
]);

/** Chip labels for path types. */
export const PATH_TYPE_KEYWORDS = Object.freeze({
  ski_run: "ski run",
  lift: "lift",
  hiking_trail: "trail",
  walkway: "walkway",
  road: "road",
  exit: "exit",
});

/** Grade vocabularies: a map speaks `ski` when it has ski runs or lifts, `trail` otherwise. */
export const KEYWORD_VOCABULARIES = Object.freeze({ SKI: "ski", TRAIL: "trail" });

/** Chip keyword of each canonical grade, per vocabulary (every one is also a search word). */
const GRADE_KEYWORDS = Object.freeze({
  ski: Object.freeze({ beginner: "beginner", intermediate: "intermediate", expert: "expert" }),
  trail: Object.freeze({ beginner: "easy", intermediate: "moderate", expert: "hard" }),
});

/** Pill labels of each canonical grade, per vocabulary. */
const DIFFICULTY_LABELS = Object.freeze({
  ski: Object.freeze({ beginner: "Beginner", intermediate: "Intermediate", expert: "Advanced" }),
  trail: Object.freeze({ beginner: "Easy", intermediate: "Moderate", expert: "Hard" }),
});

/** Path types that make a map a ski map. */
const SKI_PATH_TYPES = new Set(["ski_run", "lift"]);
const PATH_TYPE_LABELS = Object.freeze({
  ski_run: "Ski runs",
  lift: "Lifts",
  hiking_trail: "Trails",
  walkway: "Walkways",
  road: "Roads",
  exit: "Exits",
});

/** Canonical grade (`beginner` | `intermediate` | `expert`) of a stored value, or null. */
export function canonicalDifficulty(difficulty) {
  if (typeof difficulty !== "string") return null;
  return DIFFICULTY_SYNONYMS[difficulty.trim().toLowerCase()] || null;
}

/** Backend `path_type_for`: path type of an edge without a stored one. */
export function pathTypeForEdge(relationshipType, kind) {
  if (relationshipType === "LIFT_TO" || kind === "lift") return "lift";
  if (relationshipType === "SKI_RUN" || kind === "ski_run") return "ski_run";
  if (relationshipType === "EXIT_TO") return "exit";
  if (kind === "trail" || kind === "hiking_trail") return "hiking_trail";
  if (kind === "poi_snap" || kind === "walkway" || kind === "path") return "walkway";
  return "road";
}

function edgePathType(edge) {
  return edge.path_type || edge.pathType || pathTypeForEdge(edge.type, edge.kind);
}

function edgeDifficulty(edge) {
  return edge.difficulty || edge.grade || "";
}

function edgeStepFree(edge) {
  if (typeof edge.step_free === "boolean") return edge.step_free;
  if (typeof edge.stepFree === "boolean") return edge.stepFree;
  return null;
}

/** Relationships that are not walkable paths (`:NEAR` proximity links); never counted or drawn. */
const NON_PATH_RELATIONSHIPS = new Set(["NEAR"]);

/** Connectors between POIs and paths: never filtered out and never selectable as a trail. */
export function isConnectorEdge(edge) {
  return Boolean(edge) && (edge.type === "SNAPPED_TO" || edge.kind === "poi_snap" || edge.type === "GPS_CONNECTOR");
}

function isEmptyFilter(filter) {
  return !filter || (!filter.difficulties.length && !filter.pathTypes.length && !filter.stepFreeOnly);
}

/**
 * Parse a Smart Search query. Returns `{ filter, unknownWords }`; `filter` is null when no word
 * names a grade, path type or step-free.
 */
export function parsePathFilterQuery(queryText) {
  const words = String(queryText || "")
    .toLowerCase()
    .replace(/step[\s-]+free/g, "step-free")
    .replace(/ski[\s-]+runs?/g, "ski_run")
    .replace(/hiking[\s-]+trails?/g, "hiking_trail")
    .split(/[\s,;/+]+/)
    .map((word) => word.replace(/^[^a-z_-]+|[^a-z_-]+$/g, ""))
    .filter(Boolean);
  const difficulties = [];
  const pathTypes = [];
  let stepFreeOnly = false;
  const unknownWords = [];
  const typedWords = {};
  for (const word of words) {
    const singular = word.endsWith("s") && !PATH_TYPE_SYNONYMS[word] ? word.slice(0, -1) : word;
    const typedWord = word.replace(/_/g, " ");
    if (DIFFICULTY_SYNONYMS[word]) {
      const grade = DIFFICULTY_SYNONYMS[word];
      if (!difficulties.includes(grade)) difficulties.push(grade);
      typedWords[grade] = typedWords[grade] || typedWord;
    } else if (PATH_TYPE_SYNONYMS[word] || PATH_TYPE_SYNONYMS[singular]) {
      const pathType = PATH_TYPE_SYNONYMS[word] || PATH_TYPE_SYNONYMS[singular];
      if (!pathTypes.includes(pathType)) pathTypes.push(pathType);
      typedWords[pathType] = typedWords[pathType] || typedWord;
    } else if (STEP_FREE_WORDS.has(word)) {
      stepFreeOnly = true;
      typedWords["step-free"] = typedWords["step-free"] || typedWord;
    } else if (!FILLER_WORDS.has(word)) {
      unknownWords.push(word);
    }
  }
  const filter = { difficulties, pathTypes, stepFreeOnly };
  return { filter: isEmptyFilter(filter) ? null : filter, unknownWords, typedWords };
}

/** Canonical path type of a chip keyword (`ski run` → `ski_run`), or null. */
function pathTypeOfKeyword(keyword) {
  const entry = Object.entries(PATH_TYPE_KEYWORDS).find(([, label]) => label === keyword);
  return entry ? entry[0] : PATH_TYPE_SYNONYMS[keyword] || null;
}

/** What one map keyword (`{ keyword, grade?, pathType?, stepFree? }` or a bare string) stands for. */
function keywordTerm(entry) {
  const keyword = typeof entry === "string" ? entry : entry.keyword;
  if (entry && typeof entry === "object" && (entry.grade || entry.pathType || entry.stepFree)) {
    return { keyword, grade: entry.grade || null, pathType: entry.pathType || null, stepFree: Boolean(entry.stepFree) };
  }
  if (keyword === "step-free") return { keyword, grade: null, pathType: null, stepFree: true };
  return { keyword, grade: canonicalDifficulty(keyword), pathType: pathTypeOfKeyword(keyword), stepFree: false };
}

/** Grade vocabulary of a map's edges: `ski` when any edge is a ski run or a lift. */
export function keywordVocabularyForEdges(edgeRecords) {
  for (const record of edgeRecords || []) {
    if (!record) continue;
    const edge = { ...record, type: record.type || record.edge_type };
    if (isConnectorEdge(edge) || NON_PATH_RELATIONSHIPS.has(edge.type)) continue;
    if (SKI_PATH_TYPES.has(edgePathType(edge))) return KEYWORD_VOCABULARIES.SKI;
  }
  return KEYWORD_VOCABULARIES.TRAIL;
}

/** Grade vocabulary of a map's keyword list (the same rule, from the keywords). */
export function keywordVocabularyForKeywords(mapKeywords) {
  const isSki = (mapKeywords || []).some((entry) => SKI_PATH_TYPES.has(keywordTerm(entry).pathType));
  return isSki ? KEYWORD_VOCABULARIES.SKI : KEYWORD_VOCABULARIES.TRAIL;
}

/**
 * Keep only the filter terms that exist on the current map: `mapKeywords` are that map's Recurring
 * Keywords (all of them, from `collectRecurringKeywords`). Returns the narrowed filter (null when
 * nothing is left) and the keywords that were asked for but are not on this map, so a search can
 * never select paths by another map's attributes.
 */
export function restrictFilterToMapKeywords(filter, mapKeywords, typedWords = {}) {
  if (isEmptyFilter(filter)) return { filter: null, absentKeywords: [] };
  const terms = (mapKeywords || []).map(keywordTerm);
  const availableGrades = new Set(terms.map((term) => term.grade).filter(Boolean));
  const availablePathTypes = new Set(terms.map((term) => term.pathType).filter(Boolean));
  const hasStepFree = terms.some((term) => term.stepFree);
  const gradeKeywords = GRADE_KEYWORDS[keywordVocabularyForKeywords(mapKeywords)];
  const absentKeywords = [];
  const difficulties = filter.difficulties.filter((grade) => {
    const isPresent = availableGrades.has(grade);
    if (!isPresent) absentKeywords.push(typedWords[grade] || gradeKeywords[grade] || grade);
    return isPresent;
  });
  const pathTypes = filter.pathTypes.filter((pathType) => {
    const isPresent = availablePathTypes.has(pathType);
    if (!isPresent) absentKeywords.push(typedWords[pathType] || PATH_TYPE_KEYWORDS[pathType] || pathType);
    return isPresent;
  });
  const stepFreeOnly = filter.stepFreeOnly && hasStepFree;
  if (filter.stepFreeOnly && !stepFreeOnly) absentKeywords.push(typedWords["step-free"] || "step-free");
  const narrowed = { difficulties, pathTypes, stepFreeOnly };
  return { filter: isEmptyFilter(narrowed) ? null : narrowed, absentKeywords };
}

/** Whether `edge` (backend network edge or standalone edge) is drawn and routed under `filter`. */
export function edgeMatchesPathFilter(edge, filter) {
  if (isEmptyFilter(filter) || isConnectorEdge(edge)) return true;
  const pathType = edgePathType(edge);
  if (filter.pathTypes.length && !filter.pathTypes.includes(pathType)) return false;
  if (filter.stepFreeOnly && edgeStepFree(edge) === false) return false;
  if (filter.difficulties.length) {
    if (pathType === "lift") return filter.pathTypes.includes("lift");
    const grade = canonicalDifficulty(edgeDifficulty(edge)) || "beginner";
    if (!filter.difficulties.includes(grade)) return false;
  }
  return true;
}

/**
 * How a drawn edge shows while `filter` is active: `match` paths are drawn wide and opaque (the
 * ones the search is about), `context` paths stay as thin faded lines (not tappable, not routed) so the map still
 * reads, and `normal` covers connectors and every edge when no filter is active.
 */
export const PATH_FOCUS_ROLES = Object.freeze({ MATCH: "match", CONTEXT: "context", NORMAL: "normal" });

export function pathFocusRole(edge, filter) {
  if (isEmptyFilter(filter) || isConnectorEdge(edge)) return PATH_FOCUS_ROLES.NORMAL;
  return edgeMatchesPathFilter(edge, filter) ? PATH_FOCUS_ROLES.MATCH : PATH_FOCUS_ROLES.CONTEXT;
}

/** Wire object for `path_filter` / `$path_filter`, or null without a filter. */
export function pathFilterToWire(filter) {
  if (isEmptyFilter(filter)) return null;
  const wire = {};
  if (filter.difficulties.length) wire.difficulty = filter.difficulties.slice();
  if (filter.pathTypes.length) wire.path_type = filter.pathTypes.slice();
  if (filter.stepFreeOnly) wire.step_free = true;
  return wire;
}

/** "Beginner · Ski runs · Step-free" on a ski map, "Easy · Roads" on a park or trail map. */
export function describePathFilter(filter, vocabulary = KEYWORD_VOCABULARIES.SKI) {
  if (isEmptyFilter(filter)) return "";
  const gradeLabels = DIFFICULTY_LABELS[vocabulary] || DIFFICULTY_LABELS.ski;
  const parts = [];
  if (filter.difficulties.length) parts.push(filter.difficulties.map((grade) => gradeLabels[grade] || grade).join(" / "));
  if (filter.pathTypes.length) parts.push(filter.pathTypes.map((pathType) => PATH_TYPE_LABELS[pathType] || pathType).join(" / "));
  if (filter.stepFreeOnly) parts.push("Step-free");
  return parts.join(" · ");
}

function cypherList(values) {
  return "[" + values.map((value) => "'" + String(value).replace(/['\\]/g, "") + "'").join(", ") + "]";
}

/** Stored grade values that count as each canonical grade. */
const STORED_DIFFICULTIES = Object.freeze({
  beginner: ["beginner", "easy"],
  intermediate: ["intermediate", "moderate"],
  expert: ["expert", "hard"],
});

/** Cypher listing the RelateDB path edges of the active map that `filter` keeps. */
export function buildPathFilterCypher(filter) {
  const conditions = [];
  if (filter && filter.pathTypes.length) conditions.push("r.path_type IN " + cypherList(filter.pathTypes));
  if (filter && filter.difficulties.length) {
    const storedValues = filter.difficulties.flatMap((grade) => STORED_DIFFICULTIES[grade] || [grade]);
    const gradeCondition = "(r.difficulty IN " + cypherList(storedValues) + " AND r.path_type <> 'lift')";
    conditions.push(filter.pathTypes.includes("lift") ? "(" + gradeCondition + " OR r.path_type = 'lift')" : gradeCondition);
  }
  if (filter && filter.stepFreeOnly) conditions.push("r.step_free = true");
  return (
    "MATCH (a:Junction {map_id: $map_id})-[r]->(b:Junction {map_id: $map_id})" +
    (conditions.length ? " WHERE " + conditions.join(" AND ") : "") +
    " RETURN r.id AS edge_id, type(r) AS edge_type, r.path_type AS path_type, r.difficulty AS difficulty, r.length_m AS length_m, r.step_free AS step_free LIMIT 200"
  );
}

/** Cypher counting the active map's path edges per type / grade, to check typed path filters against the map's own paths. */
export const RECURRING_KEYWORDS_CYPHER =
  "MATCH (a:Junction {map_id: $map_id})-[r]->(b:Junction {map_id: $map_id}) WHERE type(r) <> 'NEAR' RETURN type(r) AS edge_type, r.kind AS kind, r.path_type AS path_type, r.difficulty AS difficulty, r.step_free AS step_free, count(r) AS total";

/**
 * Path keywords (typed path filters, not shown as chips) from one map's edge records (`{ type | edge_type, kind, path_type,
 * difficulty | grade, step_free, total? }`): the grades (lifts excluded) in that map's vocabulary,
 * path types and `step-free` (only when some paths are not step-free), most frequent first. Each
 * entry is `{ keyword, count }` plus what it stands for (`grade`, `pathType` or `stepFree`).
 * Connectors are skipped.
 */
export function collectRecurringKeywords(edgeRecords, limit = 8) {
  const gradeKeywords = GRADE_KEYWORDS[keywordVocabularyForEdges(edgeRecords)];
  const entries = new Map();
  let stepFreeCount = 0;
  let notStepFreeCount = 0;
  const add = (keyword, weight, term) => {
    const entry = entries.get(keyword) || { keyword, count: 0, ...term };
    entry.count += weight;
    entries.set(keyword, entry);
  };
  for (const record of edgeRecords || []) {
    if (!record) continue;
    const edge = { ...record, type: record.type || record.edge_type };
    if (isConnectorEdge(edge) || NON_PATH_RELATIONSHIPS.has(edge.type)) continue;
    const weight = Number.isFinite(record.total) && record.total > 0 ? record.total : 1;
    const pathType = edgePathType(edge);
    if (PATH_TYPE_KEYWORDS[pathType]) add(PATH_TYPE_KEYWORDS[pathType], weight, { pathType });
    if (pathType !== "lift") {
      const grade = canonicalDifficulty(edgeDifficulty(edge));
      if (grade) add(gradeKeywords[grade], weight, { grade });
    }
    const stepFree = edgeStepFree(edge);
    if (stepFree === true) stepFreeCount += weight;
    if (stepFree === false) notStepFreeCount += weight;
  }
  if (stepFreeCount && notStepFreeCount) add("step-free", stepFreeCount, { stepFree: true });
  return Array.from(entries.values())
    .sort((left, right) => right.count - left.count || left.keyword.localeCompare(right.keyword))
    .slice(0, limit);
}

/**
 * Example query built from a map's own keywords: its most frequent grade and its most frequent
 * path type other than lifts ("easy road" on a park, "beginner ski run" on a ski map); "" when the
 * map has neither.
 */
export function exampleSearchQuery(mapKeywords) {
  const terms = (mapKeywords || []).map(keywordTerm);
  const topGrade = terms.find((term) => term.grade);
  const topPathType = terms.find((term) => term.pathType && term.pathType !== "lift") || terms.find((term) => term.pathType);
  return [topGrade, topPathType].filter(Boolean).map((term) => term.keyword).join(" ");
}

/**
 * One map's Smart Search keyword set, derived from that map's edges only: `{ vocabulary, keywords,
 * exampleQuery }`. Nothing in it comes from another map.
 */
export function buildMapKeywordSet(edgeRecords) {
  const keywords = collectRecurringKeywords(edgeRecords, Number.POSITIVE_INFINITY);
  return { vocabulary: keywordVocabularyForEdges(edgeRecords), keywords, exampleQuery: exampleSearchQuery(keywords) };
}
