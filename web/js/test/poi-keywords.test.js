import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  buildPoiKeywordSet,
  buildPoiSearchCriteria,
  buildPoiSearchCypher,
  categoryKeyword,
  findMatchingPois,
  nearestPoi,
  poiRecordsFromCypherRows,
  poiRecordsFromGraph,
} from "../poi-keywords.js";

const CITY_ROWS = [
  { poi_id: "c1", name: "門前仲町駅", name_en: "Monzen-nakacho Station", category: "station", lat: 35.6717, lon: 139.7963 },
  { poi_id: "c2", name: "マクドナルド 門前仲町店", name_en: null, category: "restaurant", lat: 35.6712, lon: 139.7969 },
  { poi_id: "c3", name: "大衆酒場 坂本商店", name_en: null, category: "restaurant", lat: 35.6709, lon: 139.7948 },
  { poi_id: "c4", name: "ドコモショップ 門前仲町店", name_en: null, category: "store", lat: 35.6714, lon: 139.7951 },
  { poi_id: "c5", name: "Exit 1", name_en: null, category: "pin", lat: 35.6716, lon: 139.7955 },
];
const SKI_ROWS = [
  { poi_id: "s1", name: "Lift G", category: "station", lat: 36.7548, lon: 138.0955 },
  { poi_id: "s2", name: "Lodge", category: "restaurant", lat: 36.7516, lon: 138.0942 },
  { poi_id: "s3", name: "Toilet", category: "toilet", lat: 36.7468, lon: 138.0906 },
  { poi_id: "s4", name: "Course 18", name_en: "Course 18 (beginner)", category: "pin", lat: 36.7501, lon: 138.0999 },
];

const cityKeywords = buildPoiKeywordSet(poiRecordsFromCypherRows(CITY_ROWS));
const skiKeywords = buildPoiKeywordSet(poiRecordsFromCypherRows(SKI_ROWS));
const keywordList = (keywordSet) => keywordSet.keywords.map((entry) => entry.keyword);

describe("Smart Search keywords from a map's snapped POIs", () => {
  it("a city map gets its own categories (most places first) and the names of its places", () => {
    assert.deepEqual(keywordList(cityKeywords), [
      "restaurant",
      "shop",
      "station",
      "Exit 1",
      "ドコモショップ 門前仲町店",
      "マクドナルド 門前仲町店",
      "大衆酒場 坂本商店",
      "門前仲町駅",
    ]);
    assert.deepEqual(cityKeywords.keywords[0], { keyword: "restaurant", count: 2, kind: "category" });
    assert.equal(cityKeywords.exampleQuery, "restaurant");
  });

  it("no path words (easy, trail, step-free) and nothing of another map", () => {
    for (const pathWord of ["easy", "trail", "step-free", "road", "beginner"]) {
      assert.ok(!keywordList(cityKeywords).includes(pathWord), pathWord);
    }
    assert.ok(keywordList(skiKeywords).includes("Lift G"));
    assert.ok(!keywordList(cityKeywords).includes("Lift G"));
    assert.ok(!keywordList(skiKeywords).includes("マクドナルド 門前仲町店"));
  });

  it("generic categories (pin, you are here) give no chip; their POIs are found by name", () => {
    assert.equal(categoryKeyword("pin"), null);
    assert.equal(categoryKeyword("you_are_here"), null);
    assert.equal(categoryKeyword("first_aid"), "first aid");
    assert.equal(categoryKeyword("ski_school"), "ski school");
    assert.ok(!keywordList(skiKeywords).includes("pin"));
    assert.ok(keywordList(skiKeywords).includes("Course 18"));
  });

  it("an empty map has no keywords and no example", () => {
    assert.deepEqual(buildPoiKeywordSet([]), { keywords: [], pois: [], exampleQuery: null });
  });
});

describe("Smart Search over the map's POIs", () => {
  const search = (query, keywordSet) =>
    findMatchingPois(buildPoiSearchCriteria(query, keywordSet), keywordSet).map((poi) => poi.id);

  it("a category chip or its synonyms find every place of that category", () => {
    assert.deepEqual(search("restaurant", cityKeywords), ["c2", "c3"]);
    assert.deepEqual(search("food", cityKeywords), ["c2", "c3"]);
    assert.deepEqual(search("shop", cityKeywords), ["c4"]);
    assert.deepEqual(search("Train", cityKeywords), ["c1"]);
  });

  it("a name chip or part of a name (also the English name) finds that place", () => {
    assert.deepEqual(search("マクドナルド 門前仲町店", cityKeywords), ["c2"]);
    assert.deepEqual(search("門前仲町", cityKeywords).sort(), ["c1", "c2", "c4"]);
    assert.deepEqual(search("monzen-nakacho", cityKeywords), ["c1"]);
    assert.deepEqual(search("beginner", skiKeywords), ["s4"]);
  });

  it("several words must all hold (a category and a name word)", () => {
    assert.deepEqual(search("restaurant 坂本", cityKeywords), ["c3"]);
    assert.deepEqual(search("shop マクドナルド", cityKeywords), []);
  });

  it("nothing matches words that are not on this map", () => {
    assert.deepEqual(search("toilet", cityKeywords), []);
    assert.deepEqual(search("toilet", skiKeywords), ["s3"]);
  });

  it("the same criteria as Cypher over the snapped POIs of $map_id, quotes escaped", () => {
    assert.equal(
      buildPoiSearchCypher(buildPoiSearchCriteria("food", cityKeywords)),
      "MATCH (p:POI {map_id: $map_id})-[:SNAPPED_TO]->() WHERE (toLower(coalesce(p.category, '')) IN ['restaurant'] " +
        "OR toLower(p.name) CONTAINS 'food' OR toLower(coalesce(p.name_en, '')) CONTAINS 'food') " +
        "RETURN DISTINCT p.id AS poi_id, p.name AS name, p.category AS category, p.lat AS lat, p.lon AS lon ORDER BY name",
    );
    assert.match(buildPoiSearchCypher([{ categories: [], text: "o'neill" }]), /CONTAINS 'o\\'neill'/);
  });

  it("routes to the nearest match from the user's position", () => {
    const restaurants = findMatchingPois(buildPoiSearchCriteria("restaurant", cityKeywords), cityKeywords);
    const nearest = nearestPoi(restaurants, [35.6710, 139.7949]);
    assert.equal(nearest.poi.id, "c3");
    assert.ok(nearest.distanceMeters < 20);
    assert.equal(nearestPoi(restaurants, null).distanceMeters, null);
  });
});

describe("Snapped POIs of the graph drawn on the device", () => {
  it("a standalone scan (no server): its snapped POIs, not the unsnapped one", () => {
    const routeJson = {
      network: [{ id: "s-snap-0", type: "SNAPPED_TO", kind: "poi_snap", polyline: [] }],
      all_nodes: [
        { id: "s-poi-0", label: "POI", name: "Kiosk", category: "store", lat: 1, lon: 2, snapped: true },
        { id: "s-poi-1", label: "POI", name: "Far away", category: "toilet", lat: 1, lon: 2, snapped: false },
        { id: "s-j-0", label: "Junction", lat: 1, lon: 2 },
      ],
    };
    const keywordSet = buildPoiKeywordSet(poiRecordsFromGraph(routeJson.all_nodes, routeJson.network));
    assert.deepEqual(keywordList(keywordSet), ["shop", "Kiosk"]);
  });

  it("only POIs with a SNAPPED_TO edge, each once", () => {
    const nodes = [
      { id: "p1", label: "POI", name: "Gate", category: "landmark", lat: 1, lon: 2 },
      { id: "p2", label: "POI", name: "Lonely kiosk", category: "store", lat: 1, lon: 2 },
      { id: "j1", label: "Junction", name: "j1", hidden: false, lat: 1, lon: 2 },
    ];
    const network = [
      { type: "SNAPPED_TO", from: "p1", to: "j1" },
      { type: "SNAPPED_TO", from: "p1", to: "j1" },
      { type: "PATH_TO", from: "j1", to: "j2" },
    ];
    assert.deepEqual(
      poiRecordsFromGraph(nodes, network).map((poi) => poi.id),
      ["p1"],
    );
  });
});
