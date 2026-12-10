//! OpenStreetMap seed data for a map: the Overpass query for its bounds, the parser that keeps
//! every element's upstream identity (type, id, version, changeset), its full tags and, for ways,
//! the member nodes with their coordinates, versions and tags, plus the vocabulary that relates
//! TrailGraph features (POI categories, path kinds, ski grades) to OSM tags.
//!
//! The seed is what makes edits in place possible: a `<modify>` must name the element's id and
//! current version and carry every tag it keeps, and moving or deleting a way must know which of
//! its nodes are shared with other ways or held by relations. Pure apart from
//! `fetch_overpass_json` and `build_https_client`; nothing here touches RelateDB.

use crate::graph::GeoBounds;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

/// Public Overpass instance; `OVERPASS_API_URL` overrides it.
pub const DEFAULT_OVERPASS_URL: &str = "https://overpass-api.de/api/interpreter";
/// Server-side limit written into the query (`[timeout:…]`).
pub const OVERPASS_QUERY_TIMEOUT_SECONDS: u64 = 90;
/// Sent with every request to OSM services, as their usage policies ask.
pub const OSM_USER_AGENT: &str = concat!("TrailGraph/", env!("CARGO_PKG_VERSION"));

/// Metres per degree of latitude on the WGS84 mean sphere used for local planes.
const METERS_PER_DEGREE_LATITUDE: f64 = 111_320.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsmElementType {
    Node,
    Way,
}

impl OsmElementType {
    pub fn as_str(self) -> &'static str {
        match self {
            OsmElementType::Node => "node",
            OsmElementType::Way => "way",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "node" => Some(OsmElementType::Node),
            "way" => Some(OsmElementType::Way),
            _ => None,
        }
    }
}

/// What a seed element is to TrailGraph: a place, a walkable path, a ski run or a lift.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsmFeatureClass {
    Poi,
    Path,
    SkiRun,
    Lift,
}

impl OsmFeatureClass {
    pub fn as_str(self) -> &'static str {
        match self {
            OsmFeatureClass::Poi => "poi",
            OsmFeatureClass::Path => "path",
            OsmFeatureClass::SkiRun => "ski_run",
            OsmFeatureClass::Lift => "lift",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "poi" => Some(OsmFeatureClass::Poi),
            "path" => Some(OsmFeatureClass::Path),
            "ski_run" => Some(OsmFeatureClass::SkiRun),
            "lift" => Some(OsmFeatureClass::Lift),
            _ => None,
        }
    }
}

/// One node of a seed way, as OSM has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmNodeRef {
    pub id: i64,
    pub latitude: f64,
    pub longitude: f64,
    pub version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tags: BTreeMap<String, String>,
}

/// A cached OSM node or way inside a map's bounds (`:OsmSeed` in RelateDB).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmSeedElement {
    pub osm_type: OsmElementType,
    pub osm_id: i64,
    pub version: u32,
    pub changeset: i64,
    pub tags: BTreeMap<String, String>,
    pub feature_class: OsmFeatureClass,
    /// The node's position, or a way's centroid (area) / middle vertex (line).
    pub latitude: f64,
    pub longitude: f64,
    /// Member nodes of a way, in order; empty for nodes.
    pub node_refs: Vec<OsmNodeRef>,
    /// Node ids that must survive any edit of this element: for a way, its nodes that another
    /// way also uses or a relation holds; for a node, its own id when it is a vertex of a way.
    pub protected_node_ids: Vec<i64>,
    /// Relations that list this element as a member.
    pub relation_ids: Vec<i64>,
    /// A closed way that is a place (e.g. a park or a station building), not a line.
    pub is_area: bool,
}

impl OsmSeedElement {
    /// `node/123` or `way/456`.
    pub fn key(&self) -> String {
        format!("{}/{}", self.osm_type.as_str(), self.osm_id)
    }

    pub fn name(&self) -> Option<&str> {
        self.tags
            .get("name")
            .or_else(|| self.tags.get("name:ja"))
            .or_else(|| self.tags.get("name:en"))
            .map(String::as_str)
            .filter(|name| !name.trim().is_empty())
    }

    /// `(lat, lon)` vertices of a way, or the single node position.
    pub fn geometry(&self) -> Vec<(f64, f64)> {
        if self.node_refs.is_empty() {
            vec![(self.latitude, self.longitude)]
        } else {
            self.node_refs.iter().map(|node| (node.latitude, node.longitude)).collect()
        }
    }

    /// Why a hard `<delete>` would damage OSM, or `None` when it is safe: a node that is a way
    /// vertex or a relation member, or a way held by a relation, is only ever deprecated.
    pub fn delete_blocker(&self) -> Option<String> {
        if !self.relation_ids.is_empty() {
            let relation_list = self
                .relation_ids
                .iter()
                .map(|relation_id| format!("relation/{relation_id}"))
                .collect::<Vec<_>>()
                .join(", ");
            return Some(format!("it is a member of {relation_list}"));
        }
        if self.osm_type == OsmElementType::Node && self.protected_node_ids.contains(&self.osm_id) {
            return Some("it is a vertex of a way".into());
        }
        None
    }

    /// The first primary feature tag (`amenity=toilets`, `highway=path`, …).
    pub fn primary_tag(&self) -> Option<(&str, &str)> {
        primary_tag_of(&self.tags)
    }
}

/// Keys that say what a feature is, in the order they are tried.
pub const PRIMARY_FEATURE_KEYS: [&str; 13] = [
    "piste:type",
    "aerialway",
    "amenity",
    "tourism",
    "shop",
    "leisure",
    "railway",
    "public_transport",
    "historic",
    "office",
    "healthcare",
    "highway",
    "man_made",
];

pub fn primary_tag_of(tags: &BTreeMap<String, String>) -> Option<(&str, &str)> {
    PRIMARY_FEATURE_KEYS.iter().find_map(|key| {
        tags.get(*key)
            .filter(|value| !value.is_empty())
            .map(|value| (*key, value.as_str()))
    })
}

/// Highway values that are walkable lines TrailGraph can draw.
const PATH_HIGHWAY_VALUES: [&str; 17] = [
    "path",
    "footway",
    "track",
    "steps",
    "pedestrian",
    "cycleway",
    "bridleway",
    "living_street",
    "residential",
    "service",
    "unclassified",
    "tertiary",
    "secondary",
    "primary",
    "road",
    "tertiary_link",
    "secondary_link",
];

/// Classify OSM tags; `is_way`/`is_closed` describe the element's geometry.
pub fn classify_osm_tags(tags: &BTreeMap<String, String>, is_way: bool, is_closed: bool) -> Option<OsmFeatureClass> {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    if is_way && tag("piste:type") == Some("downhill") {
        return Some(OsmFeatureClass::SkiRun);
    }
    match tag("aerialway") {
        Some("station") => return Some(OsmFeatureClass::Poi),
        Some("pylon") | Some("goods") | Some("zip_line") => return None,
        Some(_) if is_way => return Some(OsmFeatureClass::Lift),
        _ => {}
    }
    let has_place_tag = ["amenity", "tourism", "shop", "leisure", "historic", "office", "healthcare"]
        .iter()
        .any(|key| tag(key).is_some_and(|value| !value.is_empty()))
        || matches!(tag("railway"), Some("station") | Some("halt"))
        || tag("public_transport") == Some("station");
    if !is_way {
        if has_place_tag || matches!(tag("highway"), Some("bus_stop") | Some("trailhead")) {
            return Some(OsmFeatureClass::Poi);
        }
        return None;
    }
    if is_closed && has_place_tag {
        return Some(OsmFeatureClass::Poi);
    }
    if let Some(highway) = tag("highway")
        && PATH_HIGHWAY_VALUES.contains(&highway)
        && tag("area") != Some("yes")
    {
        return Some(OsmFeatureClass::Path);
    }
    None
}

/// Overpass QL for every OSM feature TrailGraph compares inside `bounds`, with what edits in
/// place need: element versions (`out meta`), the full node list of each way, every other way
/// sharing one of those nodes, and the relations holding any of them.
pub fn build_overpass_query(bounds: &GeoBounds) -> String {
    let bbox = format!(
        "{:.7},{:.7},{:.7},{:.7}",
        bounds.min_lat, bounds.min_lon, bounds.max_lat, bounds.max_lon
    );
    format!(
        "[out:json][timeout:{OVERPASS_QUERY_TIMEOUT_SECONDS}];\n\
         (\n  \
           nwr[\"amenity\"]({bbox});\n  \
           nwr[\"tourism\"]({bbox});\n  \
           nwr[\"shop\"]({bbox});\n  \
           nwr[\"leisure\"]({bbox});\n  \
           nwr[\"historic\"]({bbox});\n  \
           nwr[\"railway\"~\"^(station|halt)$\"]({bbox});\n  \
           node[\"aerialway\"=\"station\"]({bbox});\n  \
           node[\"highway\"~\"^(bus_stop|trailhead)$\"]({bbox});\n  \
           way[\"highway\"]({bbox});\n  \
           way[\"piste:type\"]({bbox});\n  \
           way[\"aerialway\"]({bbox});\n\
         )->.features;\n\
         (node.features; way.features;)->.features;\n\
         (node(w.features); node.features;)->.allNodes;\n\
         way(bn.allNodes)->.parentWays;\n\
         (rel(bn.allNodes); rel(bw.features);)->.parentRelations;\n\
         .features out meta;\n\
         .allNodes out meta;\n\
         .parentWays out meta;\n\
         .parentRelations out skel;\n"
    )
}

struct ParsedNode {
    latitude: f64,
    longitude: f64,
    version: u32,
    changeset: i64,
    tags: BTreeMap<String, String>,
}

struct ParsedWay {
    node_ids: Vec<i64>,
    version: u32,
    changeset: i64,
    tags: BTreeMap<String, String>,
}

fn parse_tags(value: Option<&JsonValue>) -> BTreeMap<String, String> {
    value
        .and_then(JsonValue::as_object)
        .map(|object| {
            object
                .iter()
                .filter_map(|(key, tag_value)| tag_value.as_str().map(|text| (key.clone(), text.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Parse an Overpass JSON reply (`build_overpass_query`) into seed elements, ordered by
/// (type, id). Ways whose nodes are not all in the reply are skipped: they could not be
/// edited safely.
pub fn parse_overpass_json(text: &str) -> Result<Vec<OsmSeedElement>, String> {
    let root: JsonValue = serde_json::from_str(text).map_err(|error| format!("Overpass reply is not JSON: {error}"))?;
    if let Some(remark) = root.get("remark").and_then(JsonValue::as_str)
        && remark.contains("runtime error")
    {
        return Err(format!("Overpass: {remark}"));
    }
    let elements = root
        .get("elements")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "Overpass reply has no `elements` list".to_string())?;

    let mut nodes: HashMap<i64, ParsedNode> = HashMap::new();
    let mut ways: BTreeMap<i64, ParsedWay> = BTreeMap::new();
    let mut relation_members: HashMap<(OsmElementType, i64), BTreeSet<i64>> = HashMap::new();

    for element in elements {
        let Some(element_id) = element.get("id").and_then(JsonValue::as_i64) else {
            continue;
        };
        let version = element.get("version").and_then(JsonValue::as_u64).unwrap_or(0) as u32;
        let changeset = element.get("changeset").and_then(JsonValue::as_i64).unwrap_or(0);
        match element.get("type").and_then(JsonValue::as_str) {
            Some("node") => {
                let (Some(latitude), Some(longitude)) = (
                    element.get("lat").and_then(JsonValue::as_f64),
                    element.get("lon").and_then(JsonValue::as_f64),
                ) else {
                    continue;
                };
                if !latitude.is_finite() || !longitude.is_finite() {
                    continue;
                }
                let tags = parse_tags(element.get("tags"));
                let entry = nodes.entry(element_id).or_insert(ParsedNode {
                    latitude,
                    longitude,
                    version,
                    changeset,
                    tags: BTreeMap::new(),
                });
                if entry.tags.is_empty() {
                    entry.tags = tags;
                }
                entry.version = entry.version.max(version);
                entry.changeset = entry.changeset.max(changeset);
            }
            Some("way") => {
                let node_ids: Vec<i64> = element
                    .get("nodes")
                    .and_then(JsonValue::as_array)
                    .map(|items| items.iter().filter_map(JsonValue::as_i64).collect())
                    .unwrap_or_default();
                if node_ids.len() < 2 {
                    continue;
                }
                let tags = parse_tags(element.get("tags"));
                ways.entry(element_id).or_insert(ParsedWay {
                    node_ids,
                    version,
                    changeset,
                    tags,
                });
            }
            Some("relation") => {
                for member in element.get("members").and_then(JsonValue::as_array).into_iter().flatten() {
                    let member_type = member.get("type").and_then(JsonValue::as_str).and_then(OsmElementType::parse);
                    let member_id = member.get("ref").and_then(JsonValue::as_i64);
                    if let (Some(member_type), Some(member_id)) = (member_type, member_id) {
                        relation_members.entry((member_type, member_id)).or_default().insert(element_id);
                    }
                }
            }
            _ => {}
        }
    }

    let mut ways_per_node: HashMap<i64, usize> = HashMap::new();
    for way in ways.values() {
        let distinct: BTreeSet<i64> = way.node_ids.iter().copied().collect();
        for node_id in distinct {
            *ways_per_node.entry(node_id).or_default() += 1;
        }
    }
    let relations_of = |element_type: OsmElementType, element_id: i64| -> Vec<i64> {
        relation_members
            .get(&(element_type, element_id))
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default()
    };

    let mut seed = Vec::new();
    let mut node_ids: Vec<i64> = nodes.keys().copied().collect();
    node_ids.sort_unstable();
    for node_id in node_ids {
        let node = &nodes[&node_id];
        let Some(feature_class) = classify_osm_tags(&node.tags, false, false) else {
            continue;
        };
        let protected_node_ids = if ways_per_node.get(&node_id).copied().unwrap_or(0) > 0 {
            vec![node_id]
        } else {
            Vec::new()
        };
        seed.push(OsmSeedElement {
            osm_type: OsmElementType::Node,
            osm_id: node_id,
            version: node.version,
            changeset: node.changeset,
            tags: node.tags.clone(),
            feature_class,
            latitude: node.latitude,
            longitude: node.longitude,
            node_refs: Vec::new(),
            protected_node_ids,
            relation_ids: relations_of(OsmElementType::Node, node_id),
            is_area: false,
        });
    }

    for (way_id, way) in &ways {
        let is_closed = way.node_ids.first() == way.node_ids.last();
        let Some(feature_class) = classify_osm_tags(&way.tags, true, is_closed) else {
            continue;
        };
        let Some(node_refs) = way
            .node_ids
            .iter()
            .map(|node_id| {
                nodes.get(node_id).map(|node| OsmNodeRef {
                    id: *node_id,
                    latitude: node.latitude,
                    longitude: node.longitude,
                    version: node.version,
                    tags: node.tags.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let protected_node_ids: Vec<i64> = way
            .node_ids
            .iter()
            .copied()
            .collect::<BTreeSet<i64>>()
            .into_iter()
            .filter(|node_id| {
                ways_per_node.get(node_id).copied().unwrap_or(0) > 1
                    || relation_members.contains_key(&(OsmElementType::Node, *node_id))
            })
            .collect();
        let is_area = is_closed && feature_class == OsmFeatureClass::Poi;
        let (latitude, longitude) = if is_area {
            ring_centroid(&node_refs)
        } else {
            let middle = &node_refs[node_refs.len() / 2];
            (middle.latitude, middle.longitude)
        };
        seed.push(OsmSeedElement {
            osm_type: OsmElementType::Way,
            osm_id: *way_id,
            version: way.version,
            changeset: way.changeset,
            tags: way.tags.clone(),
            feature_class,
            latitude,
            longitude,
            node_refs,
            protected_node_ids,
            relation_ids: relations_of(OsmElementType::Way, *way_id),
            is_area,
        });
    }
    Ok(seed)
}

/// Vertex average of a closed ring (the repeated closing node counted once).
fn ring_centroid(node_refs: &[OsmNodeRef]) -> (f64, f64) {
    let ring = if node_refs.len() > 1 && node_refs.first().map(|node| node.id) == node_refs.last().map(|node| node.id) {
        &node_refs[..node_refs.len() - 1]
    } else {
        node_refs
    };
    let count = ring.len().max(1) as f64;
    (
        ring.iter().map(|node| node.latitude).sum::<f64>() / count,
        ring.iter().map(|node| node.longitude).sum::<f64>() / count,
    )
}

// ---------------------------------------------------------------------------------------------
// TrailGraph ↔ OSM vocabulary
// ---------------------------------------------------------------------------------------------

/// POI categories that are not places in OSM (stamp-rally pins, the you-are-here marker).
pub fn is_non_osm_poi_category(category: &str) -> bool {
    matches!(category.trim().to_lowercase().as_str(), "pin" | "you_are_here" | "")
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// OSM tags for a TrailGraph POI (primary tag first), or empty when its category has no
/// unambiguous OSM equivalent. Facilities the VLM files as `landmark` are recognised by name.
pub fn osm_tags_for_poi(category: &str, name: &str, name_en: Option<&str>) -> Vec<(String, String)> {
    if is_non_osm_poi_category(category) {
        return Vec::new();
    }
    let words = format!("{} {}", name, name_en.unwrap_or_default()).to_lowercase();
    let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
    if contains_any(&words, &["トイレ", "便所", "お手洗", "toilet", "restroom", " wc"]) || words.trim() == "wc" {
        return vec![pair("amenity", "toilets")];
    }
    if contains_any(&words, &["駐車場", "parking"]) {
        return vec![pair("amenity", "parking")];
    }
    if contains_any(&words, &["四阿", "東屋", "あずまや", "shelter"]) {
        return vec![pair("amenity", "shelter")];
    }
    if contains_any(&words, &["展望", "viewpoint", "observation"]) {
        return vec![pair("tourism", "viewpoint")];
    }
    if contains_any(&words, &["博物館", "資料館", "美術館", "museum"]) {
        return vec![pair("tourism", "museum")];
    }
    if contains_any(&words, &["案内所", "インフォメーション", "information"]) {
        return vec![pair("tourism", "information"), pair("information", "office")];
    }
    if contains_any(&words, &["リフト", "ゴンドラ", "ロープウェイ", "lift", "gondola"])
        && contains_any(&words, &["乗り場", "乗場", "山頂", "山麓", "bottom", "top", "station", "base"])
    {
        return vec![pair("aerialway", "station")];
    }
    match category.trim().to_lowercase().as_str() {
        "park" => vec![pair("leisure", "park")],
        "mall" => vec![pair("shop", "mall")],
        "store" | "shop" => vec![pair("shop", "yes")],
        "station" => vec![pair("railway", "station"), pair("public_transport", "station")],
        "hospital" => vec![pair("amenity", "hospital")],
        "school" => vec![pair("amenity", "school")],
        "shrine" => {
            let religion = if contains_any(&words, &["寺", "院", "temple"]) {
                "buddhist"
            } else {
                "shinto"
            };
            vec![pair("amenity", "place_of_worship"), pair("religion", religion)]
        }
        "bath" => vec![pair("amenity", "public_bath")],
        "bus_stop" => vec![pair("highway", "bus_stop")],
        "restaurant" => vec![pair("amenity", "restaurant")],
        "cafe" => vec![pair("amenity", "cafe")],
        "toilet" | "toilets" => vec![pair("amenity", "toilets")],
        "parking" => vec![pair("amenity", "parking")],
        _ => Vec::new(),
    }
}

/// How an OSM place becomes a TrailGraph POI when it is imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportedPlaceKind {
    /// TrailGraph POI category.
    pub category: &'static str,
    /// Label of an unnamed one, or `None` when an unnamed one is not worth a pin.
    pub unnamed_label: Option<&'static str>,
    /// Import order when a map has more places than it can show: lower first.
    pub priority: u8,
    /// Small street furniture never becomes a pin, named or not.
    pub is_importable: bool,
}

/// What an OSM place becomes on a TrailGraph map (the reverse of `osm_tags_for_poi`).
pub fn imported_place_kind(tags: &BTreeMap<String, String>) -> ImportedPlaceKind {
    let kind = |category, unnamed_label, priority| ImportedPlaceKind {
        category,
        unnamed_label,
        priority,
        is_importable: true,
    };
    let tag = |key: &str| tags.get(key).map(String::as_str);
    if tag("aerialway") == Some("station") {
        return kind("station", Some("Lift station"), 0);
    }
    if matches!(tag("railway"), Some("station") | Some("halt")) || tag("public_transport") == Some("station") {
        return kind("station", None, 0);
    }
    match tag("amenity") {
        Some("toilets") => return kind("toilet", Some("Toilet"), 0),
        Some("parking") => return kind("parking", Some("Parking"), 1),
        Some("shelter") => return kind("landmark", Some("Shelter"), 1),
        Some("hospital") | Some("clinic") => return kind("hospital", None, 1),
        Some("place_of_worship") => return kind("shrine", None, 2),
        Some("public_bath") => return kind("bath", None, 2),
        Some("school") | Some("university") | Some("college") | Some("kindergarten") => return kind("school", None, 3),
        Some("restaurant") | Some("fast_food") | Some("food_court") => return kind("restaurant", None, 4),
        Some("cafe") => return kind("cafe", None, 4),
        Some(
            "bench" | "waste_basket" | "vending_machine" | "atm" | "post_box" | "bicycle_parking" | "motorcycle_parking"
            | "parking_space" | "parking_entrance" | "telephone" | "recycling" | "clock" | "charging_station"
            | "waste_disposal" | "smoking_area",
        ) => {
            return ImportedPlaceKind {
                is_importable: false,
                ..kind("landmark", None, 9)
            };
        }
        _ => {}
    }
    match tag("tourism") {
        Some("viewpoint") => return kind("landmark", Some("Viewpoint"), 1),
        Some("information") if matches!(tag("information"), Some("office") | Some("visitor_centre")) => {
            return kind("information", Some("Information"), 1);
        }
        Some("information") => return kind("information", None, 5),
        Some(_) => return kind("landmark", None, 2),
        None => {}
    }
    if tag("highway") == Some("bus_stop") {
        return kind("bus_stop", None, 3);
    }
    if tag("highway") == Some("trailhead") {
        return kind("landmark", Some("Trailhead"), 1);
    }
    if tag("healthcare").is_some() {
        return kind("hospital", None, 3);
    }
    match tag("leisure") {
        Some("park") | Some("garden") => return kind("park", None, 2),
        Some(_) => return kind("landmark", None, 4),
        None => {}
    }
    match tag("shop") {
        Some("mall") | Some("department_store") => return kind("mall", None, 3),
        Some(_) => return kind("store", None, 5),
        None => {}
    }
    if tag("historic").is_some() {
        return kind("landmark", None, 2);
    }
    kind("landmark", None, 5)
}

/// Values of one key that describe the same kind of place.
const EQUIVALENT_VALUE_GROUPS: [&[&str]; 4] = [
    &["station", "halt"],
    &["park", "garden"],
    &["restaurant", "fast_food", "food_court"],
    &["cafe", "restaurant"],
];

/// Whether an OSM element with `osm_tags` is the kind of place `proposed` describes.
pub fn poi_tags_compatible(proposed: &[(String, String)], osm_tags: &BTreeMap<String, String>) -> bool {
    let Some((key, value)) = proposed.first() else {
        return false;
    };
    if key == "railway" && osm_tags.get("public_transport").map(String::as_str) == Some("station") {
        return true;
    }
    let Some(osm_value) = osm_tags.get(key) else {
        return false;
    };
    osm_value == value
        || value == "yes"
        || EQUIVALENT_VALUE_GROUPS
            .iter()
            .any(|group| group.contains(&value.as_str()) && group.contains(&osm_value.as_str()))
}

/// OSM tags for a new TrailGraph path edge; empty for edges that are not features
/// (connectors, exits).
pub fn osm_tags_for_path(edge_type: &str, kind: &str, difficulty: &str) -> Vec<(String, String)> {
    let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
    match edge_type {
        "SKI_RUN" => vec![
            pair("piste:type", "downhill"),
            pair("piste:difficulty", osm_piste_difficulty(difficulty)),
        ],
        "LIFT_TO" => vec![
            pair("aerialway", "chair_lift"),
            pair("fixme", "check the lift type (chair_lift, gondola, drag_lift, …)"),
        ],
        "PATH_TO" | "PATH" => match kind {
            "trail" | "hiking_trail" => vec![pair("highway", "path")],
            "walkway" | "path" => vec![pair("highway", "footway")],
            "steps" => vec![pair("highway", "steps")],
            "road" => vec![pair("highway", "road")],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Feature class of a TrailGraph edge, when it is one OSM maps.
pub fn feature_class_for_edge(edge_type: &str, kind: &str) -> Option<OsmFeatureClass> {
    match edge_type {
        "SKI_RUN" => Some(OsmFeatureClass::SkiRun),
        "LIFT_TO" => Some(OsmFeatureClass::Lift),
        "PATH_TO" | "PATH" if kind != "poi_snap" => Some(OsmFeatureClass::Path),
        _ => None,
    }
}

/// OSM highway values a TrailGraph path kind can stand for (removal candidates are only
/// looked for among these, so a signboard that draws walkways never "misses" the roads).
pub fn highway_values_for_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        "road" => &[
            "residential",
            "unclassified",
            "tertiary",
            "secondary",
            "primary",
            "living_street",
            "road",
            "tertiary_link",
            "secondary_link",
        ],
        "walkway" | "path" => &["footway", "path", "pedestrian", "steps", "cycleway"],
        "trail" | "hiking_trail" => &["path", "track", "footway", "bridleway", "steps"],
        "steps" => &["steps"],
        _ => &[],
    }
}

/// TrailGraph wire difficulty → OSM `piste:difficulty` (Japanese green / red / black).
pub fn osm_piste_difficulty(difficulty: &str) -> &'static str {
    match difficulty {
        "beginner" | "easy" | "novice" => "easy",
        "intermediate" => "intermediate",
        _ => "advanced",
    }
}

/// Coarse grade group (`beginner` / `intermediate` / `expert`) of either vocabulary.
pub fn difficulty_group(difficulty: &str) -> &'static str {
    match difficulty.trim().to_lowercase().as_str() {
        "beginner" | "easy" | "novice" => "beginner",
        "intermediate" => "intermediate",
        _ => "expert",
    }
}

/// Keys whose features end with a lifecycle prefix (`disused:` / `abandoned:`) when deprecated.
const LIFECYCLE_KEYS: [&str; 11] = [
    "amenity",
    "tourism",
    "shop",
    "leisure",
    "aerialway",
    "highway",
    "railway",
    "public_transport",
    "piste:type",
    "historic",
    "office",
];

/// Tags of a feature that no longer works but still stands (OSM lifecycle prefixes): roads and
/// rails become `abandoned:`, everything else `disused:`. Other tags are kept unchanged.
pub fn lifecycle_tags(tags: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    for (key, value) in tags {
        if LIFECYCLE_KEYS.contains(&key.as_str()) {
            let prefix = if matches!(key.as_str(), "highway" | "railway") {
                "abandoned"
            } else {
                "disused"
            };
            result.insert(format!("{prefix}:{key}"), value.clone());
        } else {
            result.insert(key.clone(), value.clone());
        }
    }
    result
}

/// Lower-case, whitespace-free, full-width ASCII folded: for comparing names.
pub fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_whitespace() && !matches!(character, '・' | '·' | '-' | '‐' | '_'))
        .map(|character| {
            let code = character as u32;
            if (0xFF01..=0xFF5E).contains(&code) {
                char::from_u32(code - 0xFEE0).unwrap_or(character)
            } else {
                character
            }
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Labels that say what a place is rather than what it is called (`トイレ`, `WC`, `P`, `3`):
/// OSM keeps such words out of `name`.
pub fn is_generic_place_label(name: &str) -> bool {
    const GENERIC_LABELS: [&str; 26] = [
        "トイレ", "便所", "お手洗い", "wc", "toilet", "toilets", "restroom", "駐車場", "parking", "p",
        "四阿", "東屋", "あずまや", "shelter", "展望台", "viewpoint", "入口", "出口", "entrance", "exit",
        "売店", "shop", "案内所", "information", "休憩所", "ベンチ",
    ];
    let normalized = normalize_name(name);
    normalized.is_empty()
        || normalized.chars().all(|character| character.is_ascii_digit())
        || GENERIC_LABELS.iter().any(|label| normalize_name(label) == normalized)
}

/// Whether two names are the same place's name: equal after normalisation, or one contains
/// the other (signboards abbreviate: 行田公園 vs 県立行田公園).
pub fn names_agree(left: &str, right: &str) -> bool {
    let left = normalize_name(left);
    let right = normalize_name(right);
    !left.is_empty() && !right.is_empty() && (left == right || left.contains(&right) || right.contains(&left))
}

pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(character as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F)
    })
}

// ---------------------------------------------------------------------------------------------
// Local metric plane
// ---------------------------------------------------------------------------------------------

/// Equirectangular plane around a map's centre: metres east and north. Over a few kilometres
/// the error is far below the 10 m thresholds it is used for.
#[derive(Clone, Copy, Debug)]
pub struct LocalPlane {
    origin_latitude: f64,
    origin_longitude: f64,
    meters_per_degree_longitude: f64,
}

/// Where a point falls on a polyline.
#[derive(Clone, Copy, Debug)]
pub struct PolylineProjection {
    pub distance_m: f64,
    /// The foot in plane metres.
    pub foot: (f64, f64),
    /// False when the foot is clamped to the polyline's first or last vertex.
    pub is_interior: bool,
}

impl LocalPlane {
    pub fn new(origin_latitude: f64, origin_longitude: f64) -> Self {
        Self {
            origin_latitude,
            origin_longitude,
            meters_per_degree_longitude: METERS_PER_DEGREE_LATITUDE * origin_latitude.to_radians().cos(),
        }
    }

    pub fn to_plane(&self, latitude: f64, longitude: f64) -> (f64, f64) {
        (
            (longitude - self.origin_longitude) * self.meters_per_degree_longitude,
            (latitude - self.origin_latitude) * METERS_PER_DEGREE_LATITUDE,
        )
    }

    pub fn to_geo(&self, point: (f64, f64)) -> (f64, f64) {
        (
            self.origin_latitude + point.1 / METERS_PER_DEGREE_LATITUDE,
            self.origin_longitude + point.0 / self.meters_per_degree_longitude,
        )
    }

    pub fn distance_m(&self, from: (f64, f64), to: (f64, f64)) -> f64 {
        let from_point = self.to_plane(from.0, from.1);
        let to_point = self.to_plane(to.0, to.1);
        (from_point.0 - to_point.0).hypot(from_point.1 - to_point.1)
    }

    pub fn polyline_to_plane(&self, polyline: &[(f64, f64)]) -> Vec<(f64, f64)> {
        polyline.iter().map(|&(latitude, longitude)| self.to_plane(latitude, longitude)).collect()
    }
}

/// Perpendicular foot of `point` on `polyline` (plane metres), §18.1 of the guide.
pub fn project_onto_polyline(point: (f64, f64), polyline: &[(f64, f64)]) -> Option<PolylineProjection> {
    if polyline.is_empty() {
        return None;
    }
    if polyline.len() == 1 {
        let only = polyline[0];
        return Some(PolylineProjection {
            distance_m: (point.0 - only.0).hypot(point.1 - only.1),
            foot: only,
            is_interior: false,
        });
    }
    let last_segment = polyline.len() - 2;
    let mut best: Option<PolylineProjection> = None;
    for (segment_index, pair) in polyline.windows(2).enumerate() {
        let (start, end) = (pair[0], pair[1]);
        let direction = (end.0 - start.0, end.1 - start.1);
        let length_squared = direction.0 * direction.0 + direction.1 * direction.1;
        let raw_parameter = if length_squared < 1e-9 {
            0.0
        } else {
            ((point.0 - start.0) * direction.0 + (point.1 - start.1) * direction.1) / length_squared
        };
        let parameter = raw_parameter.clamp(0.0, 1.0);
        let foot = (start.0 + parameter * direction.0, start.1 + parameter * direction.1);
        let distance_m = (point.0 - foot.0).hypot(point.1 - foot.1);
        let clamped_at_start = segment_index == 0 && raw_parameter <= 0.0;
        let clamped_at_end = segment_index == last_segment && raw_parameter >= 1.0;
        let candidate = PolylineProjection {
            distance_m,
            foot,
            is_interior: !(clamped_at_start || clamped_at_end),
        };
        if best.is_none_or(|current| candidate.distance_m.total_cmp(&current.distance_m).is_lt()) {
            best = Some(candidate);
        }
    }
    best
}

/// Points every `step_m` along a plane polyline, both ends included.
pub fn sample_polyline(polyline: &[(f64, f64)], step_m: f64) -> Vec<(f64, f64)> {
    let mut samples = Vec::new();
    let Some(&first) = polyline.first() else {
        return samples;
    };
    samples.push(first);
    for pair in polyline.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let length = (end.0 - start.0).hypot(end.1 - start.1);
        let steps = (length / step_m).floor() as usize;
        for step in 1..=steps {
            let fraction = (step as f64 * step_m) / length;
            if fraction < 1.0 {
                samples.push((start.0 + fraction * (end.0 - start.0), start.1 + fraction * (end.1 - start.1)));
            }
        }
        samples.push(end);
    }
    samples
}

pub fn polyline_length_m(polyline: &[(f64, f64)]) -> f64 {
    polyline
        .windows(2)
        .map(|pair| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1))
        .sum()
}

// ---------------------------------------------------------------------------------------------
// HTTPS
// ---------------------------------------------------------------------------------------------

/// A finished HTTP exchange with an OSM service.
#[derive(Clone, Debug, PartialEq)]
pub struct OsmHttpReply {
    pub status: u16,
    pub body: String,
}

impl OsmHttpReply {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// HTTP(S) client for Overpass and the OSM API (`http_client::client_builder`: reqwest over
/// rustls with the `ring` provider and the Mozilla roots, so the Android server reaches OSM
/// without platform TLS). Plain `http://` is accepted too (local mirrors, tests).
#[derive(Clone)]
pub struct OsmHttpClient {
    client: reqwest::Client,
}

impl OsmHttpClient {
    pub fn new(total_timeout: Duration) -> Result<Self, String> {
        let client = crate::http_client::client_builder()?
            .connect_timeout(Duration::from_secs(10))
            .timeout(total_timeout)
            .user_agent(OSM_USER_AGENT)
            .build()
            .map_err(|error| format!("build HTTP client: {error}"))?;
        Ok(Self { client })
    }

    /// Send one request; `bearer_token` becomes `Authorization: Bearer …`.
    pub async fn send(
        &self,
        method: &str,
        url: &str,
        bearer_token: Option<&str>,
        content_type: Option<&str>,
        body: String,
    ) -> Result<OsmHttpReply, String> {
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|error| format!("HTTP method: {error}"))?;
        let mut request = self.client.request(method, url).body(body);
        if let Some(token) = bearer_token {
            request = request.bearer_auth(token);
        }
        if let Some(content_type) = content_type {
            request = request.header(reqwest::header::CONTENT_TYPE, content_type);
        }
        let response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                format!("{url}: no reply in time")
            } else {
                format!("{url}: {error}")
            }
        })?;
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .map_err(|error| format!("{url}: reading the reply: {error}"))?;
        Ok(OsmHttpReply { status, body })
    }
}

/// `application/x-www-form-urlencoded` encoding of one value.
pub fn form_url_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(byte as char),
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// Waits before the second and third try when Overpass answers that it is busy. A busy public
/// instance refuses at once (it has no free query slot), so these waits are most of the cost.
pub const OVERPASS_BUSY_RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(15)];

/// Whether an Overpass HTTP status means "busy, ask again later": rate limited (429) or no free
/// query slot / gateway gave up (502, 503, 504). Other failures are not retried.
pub fn is_overpass_busy_status(status: u16) -> bool {
    matches!(status, 429 | 502 | 503 | 504)
}

/// Plain text of an Overpass error page: tags dropped, whitespace collapsed, at most
/// `max_chars` characters (an ellipsis marks a cut).
pub fn summarize_overpass_error_body(body: &str, max_chars: usize) -> String {
    let mut plain_text = String::with_capacity(body.len());
    let mut inside_tag = false;
    for character in body.chars() {
        match character {
            '<' => {
                inside_tag = true;
                plain_text.push(' ');
            }
            '>' if inside_tag => inside_tag = false,
            _ if !inside_tag => plain_text.push(character),
            _ => {}
        }
    }
    let collapsed = plain_text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let mut shortened: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
    shortened.push('…');
    shortened
}

/// The error message for a failed Overpass reply: what happened first, then the server's own
/// words without HTML.
pub fn describe_overpass_failure(status: u16, body: &str, attempt_count: usize) -> String {
    let server_text = summarize_overpass_error_body(body, 160);
    let detail = if server_text.is_empty() { String::new() } else { format!(" ({server_text})") };
    if is_overpass_busy_status(status) {
        let tries = if attempt_count == 1 { "1 try".to_string() } else { format!("{attempt_count} tries") };
        format!("Overpass server is busy (HTTP {status}, {tries}); try again in a few minutes{detail}")
    } else {
        format!("Overpass answered HTTP {status}{detail}")
    }
}

/// Run `query` on the Overpass instance at `overpass_url` and return the JSON text. A busy reply
/// (`is_overpass_busy_status`) is retried after each of `OVERPASS_BUSY_RETRY_DELAYS`; a network
/// error or timeout is not, because one try can already take `OVERPASS_QUERY_TIMEOUT_SECONDS`.
pub async fn fetch_overpass_json(overpass_url: &str, query: &str) -> Result<String, String> {
    let client = OsmHttpClient::new(Duration::from_secs(OVERPASS_QUERY_TIMEOUT_SECONDS + 30))?;
    let form_body = format!("data={}", form_url_encode(query));
    let mut attempt_count = 0;
    loop {
        attempt_count += 1;
        let reply = client
            .send("POST", overpass_url, None, Some("application/x-www-form-urlencoded"), form_body.clone())
            .await
            .map_err(|error| format!("Overpass request failed: {error}"))?;
        if reply.is_success() {
            return Ok(reply.body);
        }
        let retry_delay = OVERPASS_BUSY_RETRY_DELAYS.get(attempt_count - 1).copied();
        match retry_delay {
            Some(delay) if is_overpass_busy_status(reply.status) => {
                eprintln!(
                    "[overpass] HTTP {} (busy), try {attempt_count}; trying again in {} s",
                    reply.status,
                    delay.as_secs()
                );
                tokio::time::sleep(delay).await;
            }
            _ => return Err(describe_overpass_failure(reply.status, &reply.body, attempt_count)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_REPLY: &str = r#"{
      "version": 0.6,
      "elements": [
        {"type": "node", "id": 10, "lat": 36.7500, "lon": 138.1000, "version": 3, "changeset": 900,
         "tags": {"amenity": "toilets", "wheelchair": "no"}},
        {"type": "node", "id": 11, "lat": 36.7510, "lon": 138.1010, "version": 1, "changeset": 901},
        {"type": "node", "id": 12, "lat": 36.7520, "lon": 138.1020, "version": 2, "changeset": 902},
        {"type": "node", "id": 13, "lat": 36.7530, "lon": 138.1030, "version": 1, "changeset": 903,
         "tags": {"aerialway": "pylon"}},
        {"type": "way", "id": 100, "nodes": [11, 12, 13], "version": 7, "changeset": 950,
         "tags": {"aerialway": "chair_lift", "name": "第1リフト"}},
        {"type": "way", "id": 101, "nodes": [12, 99], "version": 1, "changeset": 951,
         "tags": {"highway": "path"}},
        {"type": "way", "id": 102, "nodes": [12, 11], "version": 2, "changeset": 952,
         "tags": {"highway": "service"}},
        {"type": "relation", "id": 500, "members": [{"type": "way", "ref": 100, "role": ""}]}
      ]
    }"#;

    #[test]
    fn overpass_reply_keeps_identity_versions_tags_and_shared_nodes() {
        let seed = parse_overpass_json(SAMPLE_REPLY).expect("parse");
        let keys: Vec<String> = seed.iter().map(OsmSeedElement::key).collect();
        // way/101 references node 99, which is not in the reply: skipped, never half-edited.
        assert_eq!(keys, ["node/10", "way/100", "way/102"]);

        let toilet = &seed[0];
        assert_eq!((toilet.version, toilet.changeset), (3, 900));
        assert_eq!(toilet.tags.get("wheelchair").map(String::as_str), Some("no"));
        assert_eq!(toilet.feature_class, OsmFeatureClass::Poi);
        assert!(toilet.delete_blocker().is_none());

        let lift = &seed[1];
        assert_eq!(lift.feature_class, OsmFeatureClass::Lift);
        assert_eq!(lift.version, 7);
        assert_eq!(lift.node_refs.iter().map(|node| node.id).collect::<Vec<_>>(), [11, 12, 13]);
        assert_eq!(lift.node_refs[1].version, 2);
        assert_eq!(lift.node_refs[2].tags.get("aerialway").map(String::as_str), Some("pylon"));
        // Nodes 11 and 12 are also used by way/102 (and 12 by way/101).
        assert_eq!(lift.protected_node_ids, [11, 12]);
        assert_eq!(lift.relation_ids, [500]);
        assert!(lift.delete_blocker().unwrap().contains("relation/500"));
    }

    #[test]
    fn busy_overpass_error_page_becomes_one_short_sentence() {
        let page = "<?xml version=\"1.0\"?>\n<html><head><title>Gateway Timeout</title></head>\n<body><h1>Gateway Timeout</h1>\n<p>This Overpass API server is currently at capacity.   All query workers are busy.</p></body></html>";
        assert_eq!(
            summarize_overpass_error_body(page, 200),
            "Gateway Timeout Gateway Timeout This Overpass API server is currently at capacity. All query workers are busy."
        );
        let message = describe_overpass_failure(504, page, 3);
        assert!(message.starts_with("Overpass server is busy (HTTP 504, 3 tries); try again in a few minutes ("));
        assert!(!message.contains('<'));
        assert!(is_overpass_busy_status(429) && is_overpass_busy_status(502));
        assert!(!is_overpass_busy_status(400) && !is_overpass_busy_status(500));
        assert_eq!(describe_overpass_failure(400, "", 1), "Overpass answered HTTP 400");
    }

    #[test]
    fn long_overpass_error_text_is_cut_with_an_ellipsis() {
        let shortened = summarize_overpass_error_body(&"word ".repeat(100), 20);
        assert_eq!(shortened.chars().count(), 20);
        assert!(shortened.ends_with('…'));
    }

    #[test]
    fn overpass_query_asks_for_versions_and_sharing_context() {
        let bounds = GeoBounds {
            min_lat: 36.74,
            max_lat: 36.76,
            min_lon: 138.09,
            max_lon: 138.12,
            center_lat: 36.75,
            center_lon: 138.105,
        };
        let query = build_overpass_query(&bounds);
        assert!(query.contains("(36.7400000,138.0900000,36.7600000,138.1200000)"));
        assert!(query.contains("out meta"));
        assert!(query.contains("way(bn.allNodes)"));
        assert!(query.contains("rel(bw.features)"));
    }

    #[test]
    fn lifecycle_prefixes_keep_other_tags() {
        let tags: BTreeMap<String, String> = [("aerialway", "chair_lift"), ("name", "第3リフト"), ("highway", "path")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let deprecated = lifecycle_tags(&tags);
        assert_eq!(deprecated.get("disused:aerialway").map(String::as_str), Some("chair_lift"));
        assert_eq!(deprecated.get("abandoned:highway").map(String::as_str), Some("path"));
        assert_eq!(deprecated.get("name").map(String::as_str), Some("第3リフト"));
        assert!(!deprecated.contains_key("aerialway"));
    }

    #[test]
    fn poi_vocabulary_maps_categories_and_facility_names() {
        assert_eq!(osm_tags_for_poi("landmark", "トイレ", None)[0], ("amenity".into(), "toilets".into()));
        assert_eq!(osm_tags_for_poi("landmark", "Lift 5 bottom", None)[0], ("aerialway".into(), "station".into()));
        assert_eq!(osm_tags_for_poi("shrine", "諏訪稲荷神社", None)[1], ("religion".into(), "shinto".into()));
        assert!(osm_tags_for_poi("landmark", "Lodge", None).is_empty());
        assert!(osm_tags_for_poi("pin", "3", None).is_empty());
        let station_tags: BTreeMap<String, String> =
            [("public_transport".to_string(), "station".to_string())].into_iter().collect();
        assert!(poi_tags_compatible(&osm_tags_for_poi("station", "塚田駅", None), &station_tags));
        assert!(names_agree("県立行田公園", "行田 公園"));
        assert!(!names_agree("行田公園", "塚田駅"));
        assert_eq!(normalize_name("ＷＣ"), "wc");
    }

    #[test]
    fn polyline_projection_reports_interior_feet() {
        let line = [(0.0, 0.0), (100.0, 0.0)];
        let inside = project_onto_polyline((40.0, 7.0), &line).unwrap();
        assert!((inside.distance_m - 7.0).abs() < 1e-9 && inside.is_interior);
        let beyond = project_onto_polyline((130.0, 0.0), &line).unwrap();
        assert!(!beyond.is_interior && (beyond.distance_m - 30.0).abs() < 1e-9);
        assert_eq!(sample_polyline(&line, 25.0).len(), 5);
    }
}
