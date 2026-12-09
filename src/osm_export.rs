//! Reviewed OSM merge proposals as files and as an OSM API v0.6 changeset.
//!
//! - `build_change_set` turns the approved items (`osm_diff::ReviewedItem::is_exportable`) into
//!   creates, modifies and deletes against the cached `:OsmSeed` elements: new features get
//!   negative placeholder ids, modified ones keep their id and version and every untouched tag,
//!   way geometry fixes move only nodes no other way or relation uses, and deleting a way also
//!   deletes the untagged nodes only it used.
//! - `to_osmchange_xml` writes OsmChange 0.6 (`.osc`), `to_josm_xml` a JOSM `.osm` file with
//!   `action` attributes, and `to_geojson` the review as RFC 7946 GeoJSON.
//! - `upload_osm_change` runs the changeset lifecycle: create, upload the `.osc`, close.
//!
//! Only serde_json and hand-written XML: nothing heavy for the Android server.

use crate::osm::{project_onto_polyline, LocalPlane, OsmElementType, OsmHttpClient, OsmHttpReply, OsmNodeRef, OsmSeedElement};
use crate::osm_diff::{MergeStatus, RemovalAction, ReviewedItem};
use serde::Serialize;
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The OSM development server: changes there never reach the real map.
pub const OSM_SANDBOX_API_URL: &str = "https://master.apis.dev.openstreetmap.org";
pub const OSM_PRODUCTION_API_URL: &str = "https://api.openstreetmap.org";
/// `source` tag of the changesets TrailGraph opens.
pub const CHANGESET_SOURCE: &str = "survey;signboard";
/// A new way's end joins an existing OSM way node this close instead of ending beside it.
pub const JOIN_EXISTING_NODE_METERS: f64 = 3.0;
/// A geometry fix never moves an OSM node farther than this.
pub const MAX_NODE_SHIFT_METERS: f64 = 60.0;
/// Shifts smaller than this are noise and leave the node where it is.
pub const MIN_NODE_SHIFT_METERS: f64 = 0.5;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChangeNode {
    pub id: i64,
    /// `None` for created nodes.
    pub version: Option<u32>,
    pub latitude: f64,
    pub longitude: f64,
    pub tags: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChangeWay {
    pub id: i64,
    pub version: Option<u32>,
    pub node_ids: Vec<i64>,
    pub tags: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkippedItem {
    pub item_id: String,
    pub reason: String,
}

/// Everything one upload (or file) changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct OsmChangeSet {
    pub created_nodes: Vec<ChangeNode>,
    pub created_ways: Vec<ChangeWay>,
    pub modified_nodes: Vec<ChangeNode>,
    pub modified_ways: Vec<ChangeWay>,
    pub deleted_ways: Vec<ChangeWay>,
    pub deleted_nodes: Vec<ChangeNode>,
    /// Unchanged OSM nodes that changed or new ways use (a JOSM file must contain them).
    pub context_nodes: Vec<ChangeNode>,
    /// Items in this change set.
    pub item_ids: Vec<String>,
    /// Approved items left out, with the reason.
    pub skipped: Vec<SkippedItem>,
    /// Item id → the element it created (`node`/`way`, placeholder id).
    pub created_elements: BTreeMap<String, (OsmElementType, i64)>,
}

impl OsmChangeSet {
    pub fn is_empty(&self) -> bool {
        self.created_nodes.is_empty()
            && self.created_ways.is_empty()
            && self.modified_nodes.is_empty()
            && self.modified_ways.is_empty()
            && self.deleted_ways.is_empty()
            && self.deleted_nodes.is_empty()
    }

    pub fn counts(&self) -> JsonValue {
        json!({
            "create": self.created_nodes.len() + self.created_ways.len(),
            "modify": self.modified_nodes.len() + self.modified_ways.len(),
            "delete": self.deleted_nodes.len() + self.deleted_ways.len(),
            "items": self.item_ids.len(),
            "skipped": self.skipped.len(),
        })
    }
}

fn node_from_ref(node: &OsmNodeRef) -> ChangeNode {
    ChangeNode {
        id: node.id,
        version: Some(node.version),
        latitude: node.latitude,
        longitude: node.longitude,
        tags: node.tags.clone(),
    }
}

/// Build the change set of every exportable item of `items` against `seed`.
pub fn build_change_set(items: &[ReviewedItem], seed: &[OsmSeedElement]) -> OsmChangeSet {
    let mut change_set = OsmChangeSet::default();
    let seed_by_key: HashMap<(OsmElementType, i64), &OsmSeedElement> =
        seed.iter().map(|element| ((element.osm_type, element.osm_id), element)).collect();
    let mut seed_way_nodes: BTreeMap<i64, &OsmNodeRef> = BTreeMap::new();
    for element in seed {
        for node in &element.node_refs {
            seed_way_nodes.entry(node.id).or_insert(node);
        }
    }
    let plane = match items.first() {
        Some(first) => LocalPlane::new(first.item.latitude, first.item.longitude),
        None => return change_set,
    };

    let mut next_placeholder_id: i64 = -1;
    let mut allocate_id = || {
        let id = next_placeholder_id;
        next_placeholder_id -= 1;
        id
    };
    let mut junction_node_ids: HashMap<String, i64> = HashMap::new();
    let mut context_node_ids: BTreeSet<i64> = BTreeSet::new();
    let mut ordered: Vec<&ReviewedItem> = items.iter().filter(|reviewed| reviewed.is_exportable()).collect();
    ordered.sort_by(|left, right| left.item.item_id.cmp(&right.item.item_id));

    for reviewed in ordered {
        let item = &reviewed.item;
        let tags = reviewed.final_tags();
        let mut skip = |reason: &str| {
            change_set.skipped.push(SkippedItem {
                item_id: item.item_id.clone(),
                reason: reason.to_string(),
            });
        };
        match reviewed.effective_status() {
            MergeStatus::New => {
                if item.trailgraph_endpoints.is_none() {
                    let node_id = allocate_id();
                    change_set.created_nodes.push(ChangeNode {
                        id: node_id,
                        version: None,
                        latitude: item.latitude,
                        longitude: item.longitude,
                        tags,
                    });
                    change_set.created_elements.insert(item.item_id.clone(), (OsmElementType::Node, node_id));
                    change_set.item_ids.push(item.item_id.clone());
                    continue;
                }
                let Some(line) = item.trailgraph_lines.first().filter(|line| line.len() >= 2) else {
                    skip("the path has no geometry");
                    continue;
                };
                let endpoints = item.trailgraph_endpoints.clone().unwrap_or_default();
                let mut way_node_ids: Vec<i64> = Vec::with_capacity(line.len());
                for (vertex_index, vertex) in line.iter().enumerate() {
                    let junction_id = if vertex_index == 0 {
                        Some(&endpoints[0])
                    } else if vertex_index == line.len() - 1 {
                        Some(&endpoints[1])
                    } else {
                        None
                    };
                    let node_id = if let Some(junction_id) = junction_id {
                        if let Some(&existing) = junction_node_ids.get(junction_id) {
                            existing
                        } else {
                            let nearest_existing = seed_way_nodes
                                .values()
                                .map(|node| (node, plane.distance_m((vertex[0], vertex[1]), (node.latitude, node.longitude))))
                                .filter(|(_, distance_m)| *distance_m <= JOIN_EXISTING_NODE_METERS)
                                .min_by(|left, right| left.1.total_cmp(&right.1));
                            let node_id = match nearest_existing {
                                Some((node, _)) => {
                                    context_node_ids.insert(node.id);
                                    node.id
                                }
                                None => {
                                    let node_id = allocate_id();
                                    change_set.created_nodes.push(ChangeNode {
                                        id: node_id,
                                        version: None,
                                        latitude: vertex[0],
                                        longitude: vertex[1],
                                        tags: BTreeMap::new(),
                                    });
                                    node_id
                                }
                            };
                            junction_node_ids.insert(junction_id.clone(), node_id);
                            node_id
                        }
                    } else {
                        let node_id = allocate_id();
                        change_set.created_nodes.push(ChangeNode {
                            id: node_id,
                            version: None,
                            latitude: vertex[0],
                            longitude: vertex[1],
                            tags: BTreeMap::new(),
                        });
                        node_id
                    };
                    if way_node_ids.last() != Some(&node_id) {
                        way_node_ids.push(node_id);
                    }
                }
                if way_node_ids.len() < 2 {
                    skip("both ends of the path join the same OSM node");
                    continue;
                }
                let way_id = allocate_id();
                change_set.created_ways.push(ChangeWay {
                    id: way_id,
                    version: None,
                    node_ids: way_node_ids,
                    tags,
                });
                change_set.created_elements.insert(item.item_id.clone(), (OsmElementType::Way, way_id));
                change_set.item_ids.push(item.item_id.clone());
            }
            MergeStatus::Modified | MergeStatus::ConfirmedRemoved => {
                let Some(reference) = &item.osm else {
                    skip("no OSM element to change");
                    continue;
                };
                let Some(element) = seed_by_key.get(&(reference.osm_type, reference.osm_id)) else {
                    skip("the OSM element is not in the cached OSM data any more: fetch OSM again");
                    continue;
                };
                if element.version != reference.version {
                    skip("the OSM element changed since the comparison: compare again");
                    continue;
                }
                if reviewed.review.removal_action == RemovalAction::Delete {
                    if let Some(blocker) = element.delete_blocker() {
                        skip(&format!("cannot delete: {blocker}"));
                        continue;
                    }
                    match element.osm_type {
                        OsmElementType::Node => change_set.deleted_nodes.push(ChangeNode {
                            id: element.osm_id,
                            version: Some(element.version),
                            latitude: element.latitude,
                            longitude: element.longitude,
                            tags: element.tags.clone(),
                        }),
                        OsmElementType::Way => {
                            change_set.deleted_ways.push(ChangeWay {
                                id: element.osm_id,
                                version: Some(element.version),
                                node_ids: element.node_refs.iter().map(|node| node.id).collect(),
                                tags: element.tags.clone(),
                            });
                            let mut seen = HashSet::new();
                            for node in &element.node_refs {
                                if !seen.insert(node.id) {
                                    continue;
                                }
                                if element.protected_node_ids.contains(&node.id) || !node.tags.is_empty() {
                                    context_node_ids.insert(node.id);
                                } else {
                                    change_set.deleted_nodes.push(node_from_ref(node));
                                }
                            }
                        }
                    }
                    change_set.item_ids.push(item.item_id.clone());
                    continue;
                }

                let tags_changed = tags != element.tags;
                let applies_geometry = reviewed.applies_geometry();
                let mut changed_anything = false;
                match element.osm_type {
                    OsmElementType::Node => {
                        let (latitude, longitude) = if applies_geometry {
                            (item.latitude, item.longitude)
                        } else {
                            (element.latitude, element.longitude)
                        };
                        if tags_changed || applies_geometry {
                            change_set.modified_nodes.push(ChangeNode {
                                id: element.osm_id,
                                version: Some(element.version),
                                latitude,
                                longitude,
                                tags,
                            });
                            changed_anything = true;
                        }
                    }
                    OsmElementType::Way => {
                        if applies_geometry {
                            let map_lines: Vec<Vec<(f64, f64)>> = item
                                .trailgraph_lines
                                .iter()
                                .map(|line| line.iter().map(|vertex| plane.to_plane(vertex[0], vertex[1])).collect())
                                .collect();
                            let last_index = element.node_refs.len() - 1;
                            let mut moved = HashSet::new();
                            for (node_index, node) in element.node_refs.iter().enumerate() {
                                let is_fixed = node_index == 0
                                    || node_index == last_index
                                    || element.protected_node_ids.contains(&node.id)
                                    || !node.tags.is_empty();
                                if is_fixed || moved.contains(&node.id) {
                                    continue;
                                }
                                let point = plane.to_plane(node.latitude, node.longitude);
                                let best = map_lines
                                    .iter()
                                    .filter_map(|line| project_onto_polyline(point, line))
                                    .filter(|projection| projection.is_interior)
                                    .min_by(|left, right| left.distance_m.total_cmp(&right.distance_m));
                                let Some(projection) = best else {
                                    continue;
                                };
                                if projection.distance_m < MIN_NODE_SHIFT_METERS || projection.distance_m > MAX_NODE_SHIFT_METERS {
                                    continue;
                                }
                                let (latitude, longitude) = plane.to_geo(projection.foot);
                                moved.insert(node.id);
                                change_set.modified_nodes.push(ChangeNode {
                                    id: node.id,
                                    version: Some(node.version),
                                    latitude,
                                    longitude,
                                    tags: node.tags.clone(),
                                });
                                changed_anything = true;
                            }
                        }
                        if tags_changed {
                            change_set.modified_ways.push(ChangeWay {
                                id: element.osm_id,
                                version: Some(element.version),
                                node_ids: element.node_refs.iter().map(|node| node.id).collect(),
                                tags,
                            });
                            changed_anything = true;
                        }
                        if changed_anything {
                            context_node_ids.extend(element.node_refs.iter().map(|node| node.id));
                        }
                    }
                }
                if changed_anything {
                    change_set.item_ids.push(item.item_id.clone());
                } else {
                    skip("nothing left to change after the review");
                }
            }
            MergeStatus::Matched | MergeStatus::CandidateRemoved | MergeStatus::Uploaded => {}
        }
    }

    // A node another exported way still uses is never deleted.
    let referenced: HashSet<i64> = change_set
        .created_ways
        .iter()
        .chain(change_set.modified_ways.iter())
        .flat_map(|way| way.node_ids.iter().copied())
        .collect();
    let (kept, deleted): (Vec<ChangeNode>, Vec<ChangeNode>) =
        change_set.deleted_nodes.drain(..).partition(|node| referenced.contains(&node.id));
    change_set.deleted_nodes = deleted;
    context_node_ids.extend(kept.iter().map(|node| node.id));

    let listed: HashSet<i64> = change_set
        .modified_nodes
        .iter()
        .chain(change_set.deleted_nodes.iter())
        .map(|node| node.id)
        .collect();
    change_set.context_nodes = context_node_ids
        .into_iter()
        .filter(|node_id| !listed.contains(node_id))
        .filter_map(|node_id| seed_way_nodes.get(&node_id).map(|node| node_from_ref(node)))
        .collect();
    change_set
}

/// XML attribute / text escaping, including line breaks in tag values.
pub fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\n' => escaped.push_str("&#10;"),
            '\r' => escaped.push_str("&#13;"),
            '\t' => escaped.push_str("&#9;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn write_tags(output: &mut String, tags: &BTreeMap<String, String>, indent: &str) {
    for (key, value) in tags {
        output.push_str(&format!("{indent}<tag k=\"{}\" v=\"{}\"/>\n", escape_xml(key), escape_xml(value)));
    }
}

fn identity_attributes(id: i64, version: Option<u32>, changeset_id: Option<i64>) -> String {
    let mut attributes = format!("id=\"{id}\"");
    match version {
        Some(version) => attributes.push_str(&format!(" version=\"{version}\"")),
        None => attributes.push_str(" version=\"0\""),
    }
    if let Some(changeset_id) = changeset_id {
        attributes.push_str(&format!(" changeset=\"{changeset_id}\""));
    }
    attributes
}

fn write_node(output: &mut String, node: &ChangeNode, attributes: &str, indent: &str) {
    let position = format!("lat=\"{:.7}\" lon=\"{:.7}\"", node.latitude, node.longitude);
    if node.tags.is_empty() {
        output.push_str(&format!("{indent}<node {attributes} {position}/>\n"));
    } else {
        output.push_str(&format!("{indent}<node {attributes} {position}>\n"));
        write_tags(output, &node.tags, &format!("{indent}  "));
        output.push_str(&format!("{indent}</node>\n"));
    }
}

fn write_way(output: &mut String, way: &ChangeWay, attributes: &str, indent: &str) {
    output.push_str(&format!("{indent}<way {attributes}>\n"));
    for node_id in &way.node_ids {
        output.push_str(&format!("{indent}  <nd ref=\"{node_id}\"/>\n"));
    }
    write_tags(output, &way.tags, &format!("{indent}  "));
    output.push_str(&format!("{indent}</way>\n"));
}

/// OsmChange 0.6 (`.osc`). With `changeset_id` every element names the changeset, as an
/// upload requires; files leave it out.
pub fn to_osmchange_xml(change_set: &OsmChangeSet, changeset_id: Option<i64>) -> String {
    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<osmChange version=\"0.6\" generator=\"TrailGraph\">\n");
    if !change_set.created_nodes.is_empty() || !change_set.created_ways.is_empty() {
        output.push_str("  <create>\n");
        for node in &change_set.created_nodes {
            write_node(&mut output, node, &identity_attributes(node.id, None, changeset_id), "    ");
        }
        for way in &change_set.created_ways {
            write_way(&mut output, way, &identity_attributes(way.id, None, changeset_id), "    ");
        }
        output.push_str("  </create>\n");
    }
    if !change_set.modified_nodes.is_empty() || !change_set.modified_ways.is_empty() {
        output.push_str("  <modify>\n");
        for node in &change_set.modified_nodes {
            write_node(&mut output, node, &identity_attributes(node.id, node.version, changeset_id), "    ");
        }
        for way in &change_set.modified_ways {
            write_way(&mut output, way, &identity_attributes(way.id, way.version, changeset_id), "    ");
        }
        output.push_str("  </modify>\n");
    }
    if !change_set.deleted_ways.is_empty() || !change_set.deleted_nodes.is_empty() {
        // Ways first: a node can only go once no way uses it.
        output.push_str("  <delete>\n");
        for way in &change_set.deleted_ways {
            output.push_str(&format!("    <way {}/>\n", identity_attributes(way.id, way.version, changeset_id)));
        }
        for node in &change_set.deleted_nodes {
            output.push_str(&format!(
                "    <node {} lat=\"{:.7}\" lon=\"{:.7}\"/>\n",
                identity_attributes(node.id, node.version, changeset_id),
                node.latitude,
                node.longitude
            ));
        }
        output.push_str("  </delete>\n");
    }
    output.push_str("</osmChange>\n");
    output
}

/// JOSM `.osm`: new elements with negative ids and `action="modify"`, changed ones with their
/// id, version and `action="modify"`, removed ones with `action="delete"`, and the unchanged
/// nodes their ways need, so JOSM opens a complete layer ready for its validator and upload.
pub fn to_josm_xml(change_set: &OsmChangeSet) -> String {
    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<osm version=\"0.6\" generator=\"TrailGraph\" upload=\"true\">\n");
    let attributes = |id: i64, version: Option<u32>, action: Option<&str>| {
        let mut text = format!("id=\"{id}\" visible=\"true\"");
        if let Some(version) = version {
            text.push_str(&format!(" version=\"{version}\""));
        }
        if let Some(action) = action {
            text.push_str(&format!(" action=\"{action}\""));
        }
        text
    };
    for node in &change_set.context_nodes {
        write_node(&mut output, node, &attributes(node.id, node.version, None), "  ");
    }
    for node in &change_set.created_nodes {
        write_node(&mut output, node, &attributes(node.id, None, Some("modify")), "  ");
    }
    for node in &change_set.modified_nodes {
        write_node(&mut output, node, &attributes(node.id, node.version, Some("modify")), "  ");
    }
    for node in &change_set.deleted_nodes {
        write_node(&mut output, node, &attributes(node.id, node.version, Some("delete")), "  ");
    }
    for way in &change_set.created_ways {
        write_way(&mut output, way, &attributes(way.id, None, Some("modify")), "  ");
    }
    for way in &change_set.modified_ways {
        write_way(&mut output, way, &attributes(way.id, way.version, Some("modify")), "  ");
    }
    for way in &change_set.deleted_ways {
        write_way(&mut output, way, &attributes(way.id, way.version, Some("delete")), "  ");
    }
    output.push_str("</osm>\n");
    output
}

/// The review as an RFC 7946 FeatureCollection (`[lon, lat]`), ignored items left out.
pub fn to_geojson(items: &[ReviewedItem]) -> JsonValue {
    let features: Vec<JsonValue> = items
        .iter()
        .filter(|reviewed| reviewed.review.decision != crate::osm_diff::ReviewDecision::Ignored)
        .filter(|reviewed| reviewed.effective_status() != MergeStatus::Matched || !reviewed.review.tag_overrides.is_empty())
        .map(|reviewed| {
            let item = &reviewed.item;
            let to_position = |vertex: &[f64; 2]| json!([vertex[1], vertex[0]]);
            let uses_map_geometry = item.osm.is_none() || reviewed.applies_geometry();
            let geometry = if item.feature_class == crate::osm::OsmFeatureClass::Poi && !item.is_area {
                // The node where it ends up: the map's position for new or moved nodes, else OSM's.
                let position = if uses_map_geometry {
                    [item.latitude, item.longitude]
                } else {
                    item.osm_line.first().copied().unwrap_or([item.latitude, item.longitude])
                };
                json!({"type": "Point", "coordinates": to_position(&position)})
            } else {
                let lines: Vec<Vec<[f64; 2]>> = if uses_map_geometry || item.osm_line.is_empty() {
                    item.trailgraph_lines.clone()
                } else {
                    vec![item.osm_line.clone()]
                };
                if lines.len() == 1 {
                    json!({"type": "LineString", "coordinates": lines[0].iter().map(to_position).collect::<Vec<_>>()})
                } else {
                    json!({
                        "type": "MultiLineString",
                        "coordinates": lines.iter().map(|line| line.iter().map(to_position).collect::<Vec<_>>()).collect::<Vec<_>>(),
                    })
                }
            };
            json!({
                "type": "Feature",
                "id": item.item_id,
                "geometry": geometry,
                "properties": {
                    "item_id": item.item_id,
                    "osm_status": reviewed.effective_status().as_str(),
                    "review": reviewed.review.decision.as_str(),
                    "removal_action": reviewed.review.removal_action.as_str(),
                    "osm_type": item.osm.as_ref().map(|reference| reference.osm_type.as_str()),
                    "osm_id": item.osm.as_ref().map(|reference| reference.osm_id),
                    "osm_version": item.osm.as_ref().map(|reference| reference.version),
                    "osm_tags": item.osm_tags,
                    "proposed_tags": reviewed.final_tags(),
                    "summary": item.summary,
                    "position_source": item.position_source,
                },
            })
        })
        .collect();
    json!({"type": "FeatureCollection", "features": features})
}

/// Body of `PUT /api/0.6/changeset/create`.
pub fn changeset_create_xml(comment: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<osm>\n  <changeset>\n    <tag k=\"created_by\" v=\"{}\"/>\n    <tag k=\"comment\" v=\"{}\"/>\n    <tag k=\"source\" v=\"{}\"/>\n  </changeset>\n</osm>\n",
        escape_xml(crate::osm::OSM_USER_AGENT),
        escape_xml(comment),
        CHANGESET_SOURCE
    )
}

/// One line of an upload's `<diffResult>`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DiffResultEntry {
    pub osm_type: OsmElementType,
    pub old_id: i64,
    /// `None` for a deleted element.
    pub new_id: Option<i64>,
    pub new_version: Option<u32>,
}

fn attribute_value<'a>(tag_text: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!(" {name}=\"");
    let start = tag_text.find(&pattern)? + pattern.len();
    let end = tag_text[start..].find('"')? + start;
    Some(&tag_text[start..end])
}

/// Parse `<diffResult>`: `<node old_id="-1" new_id="123" new_version="1"/>` per element.
pub fn parse_diff_result(xml: &str) -> Vec<DiffResultEntry> {
    let mut entries = Vec::new();
    let mut remaining = xml;
    while let Some(open_index) = remaining.find('<') {
        remaining = &remaining[open_index + 1..];
        let Some(close_index) = remaining.find('>') else {
            break;
        };
        let tag_text = &remaining[..close_index];
        remaining = &remaining[close_index + 1..];
        let element_name = tag_text.split_whitespace().next().unwrap_or_default();
        let Some(osm_type) = OsmElementType::parse(element_name) else {
            continue;
        };
        let Some(old_id) = attribute_value(tag_text, "old_id").and_then(|value| value.parse().ok()) else {
            continue;
        };
        entries.push(DiffResultEntry {
            osm_type,
            old_id,
            new_id: attribute_value(tag_text, "new_id").and_then(|value| value.parse().ok()),
            new_version: attribute_value(tag_text, "new_version").and_then(|value| value.parse().ok()),
        });
    }
    entries
}

/// Which OSM API an upload goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OsmApiTarget {
    Sandbox,
    Production,
}

impl OsmApiTarget {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "" | "sandbox" | "dev" => Some(OsmApiTarget::Sandbox),
            "production" | "live" => Some(OsmApiTarget::Production),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            OsmApiTarget::Sandbox => "sandbox",
            OsmApiTarget::Production => "production",
        }
    }

    /// API root; `OSM_SANDBOX_API_URL` / `OSM_PRODUCTION_API_URL` override the defaults.
    pub fn api_base_url(self) -> String {
        let (variable, default_url) = match self {
            OsmApiTarget::Sandbox => ("OSM_SANDBOX_API_URL", OSM_SANDBOX_API_URL),
            OsmApiTarget::Production => ("OSM_PRODUCTION_API_URL", OSM_PRODUCTION_API_URL),
        };
        std::env::var(variable)
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| default_url.to_string())
    }
}

/// A finished upload.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OsmUploadOutcome {
    pub changeset_id: i64,
    pub api_base_url: String,
    pub diff_result: Vec<DiffResultEntry>,
}

fn excerpt(text: &str) -> String {
    let trimmed: String = text.trim().chars().take(400).collect();
    if trimmed.is_empty() {
        "(empty reply)".into()
    } else {
        trimmed
    }
}

fn describe_refusal(step: &str, reply: &OsmHttpReply) -> String {
    match reply.status {
        401 => format!("{step}: OSM refused the access token (HTTP 401); sign in again for a new token"),
        403 => format!("{step}: the token may not write map data (HTTP 403): {}", excerpt(&reply.body)),
        409 => format!("{step}: conflict (HTTP 409): {}; fetch OSM again and compare", excerpt(&reply.body)),
        status => format!("{step}: OSM answered HTTP {status}: {}", excerpt(&reply.body)),
    }
}

/// Upload `change_set` as one changeset: create it (tagged `created_by`, `comment`, `source`),
/// upload the `.osc`, close it. A failed upload still closes the changeset it opened.
pub async fn upload_osm_change(
    client: &OsmHttpClient,
    api_base_url: &str,
    access_token: &str,
    changeset_comment: &str,
    change_set: &OsmChangeSet,
) -> Result<OsmUploadOutcome, String> {
    const XML: Option<&str> = Some("text/xml; charset=utf-8");
    let api_base_url = api_base_url.trim_end_matches('/');
    let created = client
        .send(
            "PUT",
            &format!("{api_base_url}/api/0.6/changeset/create"),
            Some(access_token),
            XML,
            changeset_create_xml(changeset_comment),
        )
        .await
        .map_err(|error| format!("could not reach the OSM API: {error}"))?;
    if !created.is_success() {
        return Err(describe_refusal("opening the changeset", &created));
    }
    let changeset_id: i64 = created
        .body
        .trim()
        .parse()
        .map_err(|_| format!("opening the changeset: unexpected reply {}", excerpt(&created.body)))?;
    let close_url = format!("{api_base_url}/api/0.6/changeset/{changeset_id}/close");

    let uploaded = match client
        .send(
            "POST",
            &format!("{api_base_url}/api/0.6/changeset/{changeset_id}/upload"),
            Some(access_token),
            XML,
            to_osmchange_xml(change_set, Some(changeset_id)),
        )
        .await
    {
        Ok(reply) => reply,
        Err(error) => {
            let _ = client.send("PUT", &close_url, Some(access_token), None, String::new()).await;
            return Err(format!("uploading changeset {changeset_id}: {error} (the changeset was closed)"));
        }
    };
    if !uploaded.is_success() {
        let _ = client.send("PUT", &close_url, Some(access_token), None, String::new()).await;
        return Err(format!(
            "{} (changeset {changeset_id} was closed without changes)",
            describe_refusal("uploading the changes", &uploaded)
        ));
    }
    let diff_result = parse_diff_result(&uploaded.body);

    let closed = client
        .send("PUT", &close_url, Some(access_token), None, String::new())
        .await
        .map_err(|error| format!("changeset {changeset_id} was uploaded but could not be closed: {error}"))?;
    if !closed.is_success() {
        return Err(format!("changeset {changeset_id} was uploaded; {}", describe_refusal("closing it", &closed)));
    }
    Ok(OsmUploadOutcome {
        changeset_id,
        api_base_url: api_base_url.to_string(),
        diff_result,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::OsmFeatureClass;
    use crate::osm_diff::{
        carry_over_reviews, conflate, ConflationInput, ItemReview, ReviewDecision, TrailGraphPath, TrailGraphPoi,
        DEFAULT_TOLERANCE_METERS,
    };
    use crate::graph::GeoBounds;

    fn bounds() -> GeoBounds {
        GeoBounds {
            min_lat: 36.740,
            max_lat: 36.760,
            min_lon: 138.090,
            max_lon: 138.120,
            center_lat: 36.750,
            center_lon: 138.105,
        }
    }

    fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }

    fn way(osm_id: i64, class: OsmFeatureClass, vertices: &[(i64, f64, f64)], tag_pairs: &[(&str, &str)]) -> OsmSeedElement {
        let node_refs: Vec<OsmNodeRef> = vertices
            .iter()
            .map(|&(id, latitude, longitude)| OsmNodeRef {
                id,
                latitude,
                longitude,
                version: 3,
                tags: BTreeMap::new(),
            })
            .collect();
        OsmSeedElement {
            osm_type: OsmElementType::Way,
            osm_id,
            version: 12,
            changeset: 1,
            tags: tags(tag_pairs),
            feature_class: class,
            latitude: node_refs[0].latitude,
            longitude: node_refs[0].longitude,
            node_refs,
            protected_node_ids: Vec::new(),
            relation_ids: Vec::new(),
            is_area: false,
        }
    }

    fn path(id: &str, edge_type: &str, kind: &str, difficulty: &str, polyline: &[(f64, f64)]) -> TrailGraphPath {
        TrailGraphPath {
            id: id.into(),
            edge_type: edge_type.into(),
            kind: kind.into(),
            difficulty: difficulty.into(),
            is_step_free: Some(true),
            is_bridged: false,
            from_id: format!("{id}-a"),
            to_id: format!("{id}-b"),
            polyline: polyline.to_vec(),
            source: Some("scan".into()),
        }
    }

    fn reviewed(input: &ConflationInput) -> Vec<ReviewedItem> {
        carry_over_reviews(conflate(input), &[])
    }

    fn approve(items: &mut [ReviewedItem], item_id: &str, review: ItemReview) {
        let entry = items.iter_mut().find(|entry| entry.item.item_id == item_id).expect(item_id);
        entry.review = review;
    }

    #[test]
    fn unconfirmed_removals_never_reach_an_export() {
        let seed = [way(
            71,
            OsmFeatureClass::Path,
            &[(1, 36.7520, 138.1000), (2, 36.7520, 138.1040)],
            &[("highway", "footway")],
        )];
        let paths = [path("e1", "PATH_TO", "walkway", "easy", &[(36.7480, 138.1000), (36.7480, 138.1040)])];
        let input = ConflationInput { bounds: bounds(), pois: &[], paths: &paths, seed: &seed, tolerance_m: DEFAULT_TOLERANCE_METERS };
        let mut items = reviewed(&input);
        assert!(items.iter().any(|entry| entry.item.item_id == "osm:way/71"));
        let pending = build_change_set(&items, &seed);
        assert!(pending.is_empty(), "nothing approved: {pending:?}");
        assert!(!to_osmchange_xml(&pending, None).contains("<delete>"));
        assert!(!to_josm_xml(&pending).contains("action="));

        approve(&mut items, "osm:way/71", ItemReview { decision: ReviewDecision::Ignored, ..ItemReview::default() });
        assert!(build_change_set(&items, &seed).is_empty());

        approve(
            &mut items,
            "osm:way/71",
            ItemReview { decision: ReviewDecision::Approved, removal_action: RemovalAction::Delete, ..ItemReview::default() },
        );
        let confirmed = build_change_set(&items, &seed);
        let osc = to_osmchange_xml(&confirmed, None);
        assert!(osc.contains("<delete>\n    <way id=\"71\" version=\"12\"/>"), "{osc}");
        assert!(osc.contains("<node id=\"1\" version=\"3\""));
        let josm = to_josm_xml(&confirmed);
        assert!(josm.contains("<way id=\"71\" visible=\"true\" version=\"12\" action=\"delete\">"), "{josm}");
    }

    #[test]
    fn approved_tag_fix_keeps_identity_version_and_every_other_tag() {
        let seed = [way(
            50,
            OsmFeatureClass::SkiRun,
            &[(1, 36.74501, 138.10001), (2, 36.74601, 138.10101), (3, 36.74701, 138.10201)],
            &[("piste:type", "downhill"), ("piste:difficulty", "intermediate"), ("name", "第3コース"), ("piste:grooming", "classic")],
        )];
        let paths = [path("run", "SKI_RUN", "ski_run", "expert", &[(36.7450, 138.1000), (36.7460, 138.1010), (36.7470, 138.1020)])];
        let input = ConflationInput { bounds: bounds(), pois: &[], paths: &paths, seed: &seed, tolerance_m: DEFAULT_TOLERANCE_METERS };
        let mut items = reviewed(&input);
        approve(&mut items, "way:50", ItemReview { decision: ReviewDecision::Approved, ..ItemReview::default() });
        let change_set = build_change_set(&items, &seed);
        assert_eq!(change_set.modified_ways.len(), 1);
        assert!(change_set.modified_nodes.is_empty(), "unsurveyed geometry is not moved");
        let osc = to_osmchange_xml(&change_set, Some(4242));
        assert!(osc.contains("<modify>\n    <way id=\"50\" version=\"12\" changeset=\"4242\">"), "{osc}");
        for expected in [
            "<nd ref=\"1\"/>",
            "<nd ref=\"3\"/>",
            "<tag k=\"piste:difficulty\" v=\"advanced\"/>",
            "<tag k=\"name\" v=\"第3コース\"/>",
            "<tag k=\"piste:grooming\" v=\"classic\"/>",
            "<tag k=\"piste:type\" v=\"downhill\"/>",
        ] {
            assert!(osc.contains(expected), "missing {expected} in {osc}");
        }
        assert!(!osc.contains("intermediate"));
    }

    #[test]
    fn wheelchair_fix_on_a_matched_path() {
        let seed = [way(
            80,
            OsmFeatureClass::Path,
            &[(1, 36.7480, 138.1000), (2, 36.7480, 138.1040)],
            &[("highway", "footway"), ("wheelchair", "yes"), ("surface", "paved")],
        )];
        let mut stairs = path("stairs", "PATH_TO", "walkway", "easy", &[(36.74801, 138.1000), (36.74801, 138.1040)]);
        stairs.is_step_free = Some(false);
        let paths = [stairs];
        let input = ConflationInput { bounds: bounds(), pois: &[], paths: &paths, seed: &seed, tolerance_m: DEFAULT_TOLERANCE_METERS };
        let mut items = reviewed(&input);
        approve(&mut items, "way:80", ItemReview { decision: ReviewDecision::Approved, ..ItemReview::default() });
        let osc = to_osmchange_xml(&build_change_set(&items, &seed), None);
        assert!(osc.contains("<tag k=\"wheelchair\" v=\"no\"/>") && osc.contains("<tag k=\"surface\" v=\"paved\"/>"), "{osc}");
    }

    #[test]
    fn deprecating_a_closed_lift_prefixes_it_and_delete_removes_it() {
        let seed = [way(
            60,
            OsmFeatureClass::Lift,
            &[(11, 36.7450, 138.1000), (12, 36.7500, 138.1000), (13, 36.7550, 138.1000)],
            &[("aerialway", "chair_lift"), ("name", "第5リフト"), ("aerialway:occupancy", "2")],
        )];
        // A ski map that draws lifts, but not this one.
        let paths = [path("other-lift", "LIFT_TO", "lift", "beginner", &[(36.7450, 138.1150), (36.7550, 138.1150)])];
        let input = ConflationInput { bounds: bounds(), pois: &[], paths: &paths, seed: &seed, tolerance_m: DEFAULT_TOLERANCE_METERS };
        let mut items = reviewed(&input);
        approve(
            &mut items,
            "osm:way/60",
            ItemReview {
                decision: ReviewDecision::Approved,
                removal_action: RemovalAction::Deprecate,
                note: Some("Lift closed; towers still standing".into()),
                ..ItemReview::default()
            },
        );
        let deprecated = to_osmchange_xml(&build_change_set(&items, &seed), None);
        assert!(deprecated.contains("<modify>\n    <way id=\"60\" version=\"12\">"), "{deprecated}");
        assert!(deprecated.contains("<tag k=\"disused:aerialway\" v=\"chair_lift\"/>"));
        assert!(!deprecated.contains("<tag k=\"aerialway\" "));
        assert!(deprecated.contains("<tag k=\"aerialway:occupancy\" v=\"2\"/>"));
        assert!(deprecated.contains("<tag k=\"note\" v=\"Lift closed; towers still standing\"/>"));
        assert!(!deprecated.contains("<delete>"));

        approve(
            &mut items,
            "osm:way/60",
            ItemReview { decision: ReviewDecision::Approved, removal_action: RemovalAction::Delete, ..ItemReview::default() },
        );
        let deleted = to_osmchange_xml(&build_change_set(&items, &seed), Some(9));
        assert!(deleted.contains("<delete>\n    <way id=\"60\" version=\"12\" changeset=\"9\"/>"), "{deleted}");
        for node_id in [11, 12, 13] {
            assert!(deleted.contains(&format!("<node id=\"{node_id}\" version=\"3\" changeset=\"9\"")), "{deleted}");
        }
    }

    #[test]
    fn new_paths_share_junctions_join_osm_nodes_and_pois_become_nodes() {
        let seed = [way(90, OsmFeatureClass::Path, &[(21, 36.7500, 138.1000), (22, 36.7500, 138.1001)], &[("highway", "residential")])];
        let first = path("a", "PATH_TO", "trail", "easy", &[(36.75001, 138.1000), (36.7520, 138.1010), (36.7540, 138.1010)]);
        let mut second = path("b", "PATH_TO", "trail", "easy", &[(36.7540, 138.1010), (36.7540, 138.1060)]);
        second.from_id = first.to_id.clone();
        let paths = [first, second];
        let pois = [TrailGraphPoi {
            id: "poi-hut".into(),
            name: "大池ヒュッテ".into(),
            name_en: Some("Oike Hut".into()),
            category: "landmark".into(),
            latitude: 36.7540,
            longitude: 138.1062,
            source: Some("survey".into()),
        }];
        let input = ConflationInput { bounds: bounds(), pois: &pois, paths: &paths, seed: &seed, tolerance_m: DEFAULT_TOLERANCE_METERS };
        let mut items = reviewed(&input);
        for item_id in ["path:a", "path:b"] {
            approve(&mut items, item_id, ItemReview { decision: ReviewDecision::Approved, ..ItemReview::default() });
        }
        // The hut has no OSM tag of its own; the user names one in the review.
        assert!(!items.iter().any(|entry| entry.item.item_id == "poi:poi-hut"));
        let change_set = build_change_set(&items, &seed);
        assert_eq!(change_set.created_ways.len(), 2);
        let (way_a, way_b) = (&change_set.created_ways[0], &change_set.created_ways[1]);
        assert_eq!(way_a.node_ids[0], 21, "joins the OSM node 1 m away");
        assert_eq!(way_a.node_ids.last(), way_b.node_ids.first(), "shares the map junction");
        assert!(way_b.node_ids.iter().all(|node_id| *node_id < 0));
        assert_eq!(way_a.tags.get("highway").map(String::as_str), Some("path"));
        assert_eq!(way_a.tags.get("source").map(String::as_str), Some("survey;signboard"));
        let osc = to_osmchange_xml(&change_set, None);
        let first_way = osc.find("<way").unwrap();
        assert!(osc[..first_way].matches("<node").count() == change_set.created_nodes.len(), "nodes come first");
        let josm = to_josm_xml(&change_set);
        assert!(josm.contains("<node id=\"21\" visible=\"true\" version=\"3\""), "context node present: {josm}");
        assert!(josm.contains("action=\"modify\""));
    }

    #[test]
    fn diff_result_and_changeset_xml() {
        let entries = parse_diff_result(
            "<diffResult version=\"0.6\">\n <node old_id=\"-1\" new_id=\"1001\" new_version=\"1\"/>\n <way old_id=\"60\"/>\n <way old_id=\"50\" new_id=\"50\" new_version=\"13\"/>\n</diffResult>",
        );
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], DiffResultEntry { osm_type: OsmElementType::Node, old_id: -1, new_id: Some(1001), new_version: Some(1) });
        assert_eq!(entries[1].new_id, None);
        let body = changeset_create_xml("Fix <grades> & \"names\"");
        assert!(body.contains("v=\"Fix &lt;grades&gt; &amp; &quot;names&quot;\""));
        assert!(body.contains("k=\"created_by\" v=\"TrailGraph/"));
        assert_eq!(OsmApiTarget::parse(""), Some(OsmApiTarget::Sandbox));
        assert_eq!(OsmApiTarget::parse("prod"), None);
    }
}
