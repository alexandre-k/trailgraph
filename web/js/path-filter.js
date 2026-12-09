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

const DIFFICULTY_LABELS = Object.freeze({ beginner: "Beginner", intermediate: "Intermediate", expert: "Advanced" });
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
  for (const word of words) {
    const singular = word.endsWith("s") && !PATH_TYPE_SYNONYMS[word] ? word.slice(0, -1) : word;
    if (DIFFICULTY_SYNONYMS[word]) {
      if (!difficulties.includes(DIFFICULTY_SYNONYMS[word])) difficulties.push(DIFFICULTY_SYNONYMS[word]);
    } else if (PATH_TYPE_SYNONYMS[word] || PATH_TYPE_SYNONYMS[singular]) {
      const pathType = PATH_TYPE_SYNONYMS[word] || PATH_TYPE_SYNONYMS[singular];
      if (!pathTypes.includes(pathType)) pathTypes.push(pathType);
    } else if (STEP_FREE_WORDS.has(word)) {
      stepFreeOnly = true;
    } else if (!FILLER_WORDS.has(word)) {
      unknownWords.push(word);
    }
  }
  const filter = { difficulties, pathTypes, stepFreeOnly };
  return { filter: isEmptyFilter(filter) ? null : filter, unknownWords };
}

/**
 * Keep only the filter terms that exist on the current map: `mapKeywords` are that map's Recurring
 * Keywords (all of them, from `collectRecurringKeywords`). Returns the narrowed filter (null when
 * nothing is left) and the keywords that were asked for but are not on this map, so a search can
 * never select paths by another map's attributes.
 */
export function restrictFilterToMapKeywords(filter, mapKeywords) {
  if (isEmptyFilter(filter)) return { filter: null, absentKeywords: [] };
  const available = new Set((mapKeywords || []).map((entry) => (typeof entry === "string" ? entry : entry.keyword)));
  const absentKeywords = [];
  const difficulties = filter.difficulties.filter((grade) => {
    const isPresent = available.has(grade);
    if (!isPresent) absentKeywords.push(grade);
    return isPresent;
  });
  const pathTypes = filter.pathTypes.filter((pathType) => {
    const keyword = PATH_TYPE_KEYWORDS[pathType] || pathType;
    const isPresent = available.has(keyword);
    if (!isPresent) absentKeywords.push(keyword);
    return isPresent;
  });
  const stepFreeOnly = filter.stepFreeOnly && available.has("step-free");
  if (filter.stepFreeOnly && !stepFreeOnly) absentKeywords.push("step-free");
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

/** Wire object for `path_filter` / `$path_filter`, or null without a filter. */
export function pathFilterToWire(filter) {
  if (isEmptyFilter(filter)) return null;
  const wire = {};
  if (filter.difficulties.length) wire.difficulty = filter.difficulties.slice();
  if (filter.pathTypes.length) wire.path_type = filter.pathTypes.slice();
  if (filter.stepFreeOnly) wire.step_free = true;
  return wire;
}

/** "Beginner · Ski runs · Step-free" */
export function describePathFilter(filter) {
  if (isEmptyFilter(filter)) return "";
  const parts = [];
  if (filter.difficulties.length) parts.push(filter.difficulties.map((grade) => DIFFICULTY_LABELS[grade] || grade).join(" / "));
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
    " RETURN type(r) AS edge_type, r.path_type AS path_type, r.difficulty AS difficulty, r.length_m AS length_m, r.step_free AS step_free LIMIT 200"
  );
}

/** Cypher counting the active map's path edges per type / grade, for the Recurring Keywords. */
export const RECURRING_KEYWORDS_CYPHER =
  "MATCH (a:Junction {map_id: $map_id})-[r]->(b:Junction {map_id: $map_id}) WHERE type(r) <> 'NEAR' RETURN type(r) AS edge_type, r.kind AS kind, r.path_type AS path_type, r.difficulty AS difficulty, r.step_free AS step_free, count(r) AS total";

/**
 * Recurring Keywords from edge records (`{ type | edge_type, kind, path_type, difficulty | grade,
 * step_free, total? }`): the grades (lifts excluded), path types and `step-free` (only when some
 * paths are not step-free), most frequent first. Connectors are skipped.
 */
export function collectRecurringKeywords(edgeRecords, limit = 8) {
  const counts = new Map();
  let stepFreeCount = 0;
  let notStepFreeCount = 0;
  const add = (keyword, weight) => counts.set(keyword, (counts.get(keyword) || 0) + weight);
  for (const record of edgeRecords || []) {
    if (!record) continue;
    const edge = { ...record, type: record.type || record.edge_type };
    if (isConnectorEdge(edge) || NON_PATH_RELATIONSHIPS.has(edge.type)) continue;
    const weight = Number.isFinite(record.total) && record.total > 0 ? record.total : 1;
    const pathType = edgePathType(edge);
    if (PATH_TYPE_KEYWORDS[pathType]) add(PATH_TYPE_KEYWORDS[pathType], weight);
    if (pathType !== "lift") {
      const grade = canonicalDifficulty(edgeDifficulty(edge));
      if (grade) add(grade, weight);
    }
    const stepFree = edgeStepFree(edge);
    if (stepFree === true) stepFreeCount += weight;
    if (stepFree === false) notStepFreeCount += weight;
  }
  if (stepFreeCount && notStepFreeCount) add("step-free", stepFreeCount);
  return Array.from(counts, ([keyword, count]) => ({ keyword, count }))
    .sort((left, right) => right.count - left.count || left.keyword.localeCompare(right.keyword))
    .slice(0, limit);
}
