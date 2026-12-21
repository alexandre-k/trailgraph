//! Exports of records (nodes / waypoints / points) and tracks (ways / tracks / lines): JOSM
//! `.osm`, GPX 1.1 and GeoJSON, plus the `OsmChangeSet` that uploads them to the OSM API with
//! TrailGraph's changeset uploader.
//!
//! Port of edge-mapper's `services/osm_export_service.dart`; the upload reuses
//! `osm_export::upload_osm_change` in place of edge-mapper's own OAuth changeset client.

use super::models::{has_valid_gps, HikeTrail, OsmRecord, TagMap};
use super::tag_standards::{filter_publishable_tags, recommended_source};
use crate::osm::OsmElementType;
use crate::osm_export::{escape_xml, ChangeNode, ChangeWay, OsmChangeSet, SkippedItem};
use chrono::{SecondsFormat, TimeZone, Utc};
use serde_json::{json, Value as JsonValue};

pub const GENERATOR: &str = concat!("TrailGraph Edge Mapper ", env!("CARGO_PKG_VERSION"));

/// RFC 3339 UTC time of Unix milliseconds.
pub fn iso_utc(milliseconds: i64) -> String {
    Utc.timestamp_millis_opt(milliseconds)
        .single()
        .map(|date_time| date_time.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_default()
}

/// The tags a record publishes: OSM-ready, with `source=survey` when it has none.
pub fn record_publishable_tags(record: &OsmRecord) -> TagMap {
    let mut tags = filter_publishable_tags(&record.tags);
    tags.entry("source".into()).or_insert_with(|| recommended_source().into());
    tags
}

/// The tags a track publishes as a way: OSM-ready, its name when the tags lack one, `source=survey`.
pub fn trail_publishable_tags(trail: &HikeTrail) -> TagMap {
    let mut tags = filter_publishable_tags(&trail.tags);
    tags.entry("source".into()).or_insert_with(|| recommended_source().into());
    if !trail.name.trim().is_empty() {
        tags.entry("name".into()).or_insert_with(|| trail.name.trim().to_string());
    }
    tags
}

fn push_tags(output: &mut String, tags: &TagMap) {
    for (key, value) in tags {
        output.push_str(&format!("    <tag k=\"{}\" v=\"{}\" />\n", escape_xml(key), escape_xml(value)));
    }
}

/// JOSM / Vespucci `.osm`: every record a new node, every track of two points or more a new way.
pub fn build_osm_xml(records: &[OsmRecord], trails: &[HikeTrail]) -> String {
    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    output.push_str(&format!("<osm version=\"0.6\" generator=\"{}\">\n", escape_xml(GENERATOR)));
    let mut next_node_id = -1i64;
    let mut next_way_id = -1i64;
    for record in records {
        output.push_str(&format!(
            "  <node id=\"{next_node_id}\" action=\"modify\" visible=\"true\" lat=\"{:.7}\" lon=\"{:.7}\">\n",
            record.effective_latitude(),
            record.effective_longitude()
        ));
        next_node_id -= 1;
        push_tags(&mut output, &record_publishable_tags(record));
        output.push_str("  </node>\n");
    }
    for trail in trails.iter().filter(|trail| trail.points.len() >= 2) {
        let mut node_ids = Vec::with_capacity(trail.points.len());
        for point in &trail.points {
            output.push_str(&format!(
                "  <node id=\"{next_node_id}\" action=\"modify\" visible=\"true\" lat=\"{:.7}\" lon=\"{:.7}\" />\n",
                point.latitude, point.longitude
            ));
            node_ids.push(next_node_id);
            next_node_id -= 1;
        }
        output.push_str(&format!("  <way id=\"{next_way_id}\" action=\"modify\" visible=\"true\">\n"));
        next_way_id -= 1;
        for node_id in node_ids {
            output.push_str(&format!("    <nd ref=\"{node_id}\" />\n"));
        }
        push_tags(&mut output, &trail_publishable_tags(trail));
        output.push_str("  </way>\n");
    }
    output.push_str("</osm>\n");
    output
}

/// GPX 1.1: records as waypoints (name, tags in the description), tracks as `trk`.
pub fn build_gpx(records: &[OsmRecord], trails: &[HikeTrail]) -> String {
    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    output.push_str(&format!(
        "<gpx version=\"1.1\" creator=\"{}\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n",
        escape_xml(GENERATOR)
    ));
    for record in records {
        output.push_str(&format!("  <wpt lat=\"{:.7}\" lon=\"{:.7}\">\n", record.effective_latitude(), record.effective_longitude()));
        if let Some(altitude) = record.altitude_meters {
            output.push_str(&format!("    <ele>{altitude:.1}</ele>\n"));
        }
        output.push_str(&format!("    <time>{}</time>\n", iso_utc(record.created_at)));
        output.push_str(&format!("    <name>{}</name>\n", escape_xml(&record.display_name())));
        let tag_summary = record.tags.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join("; ");
        output.push_str(&format!("    <desc>{}</desc>\n", escape_xml(&tag_summary)));
        output.push_str("  </wpt>\n");
    }
    for trail in trails.iter().filter(|trail| !trail.points.is_empty()) {
        output.push_str("  <trk>\n");
        output.push_str(&format!("    <name>{}</name>\n", escape_xml(&trail.name)));
        output.push_str("    <trkseg>\n");
        for point in &trail.points {
            output.push_str(&format!("      <trkpt lat=\"{:.7}\" lon=\"{:.7}\">\n", point.latitude, point.longitude));
            if let Some(altitude) = point.altitude_meters {
                output.push_str(&format!("        <ele>{altitude:.1}</ele>\n"));
            }
            output.push_str(&format!("        <time>{}</time>\n", iso_utc(point.recorded_at)));
            output.push_str("      </trkpt>\n");
        }
        output.push_str("    </trkseg>\n  </trk>\n");
    }
    output.push_str("</gpx>\n");
    output
}

/// RFC 7946 FeatureCollection: records as points (feature position, camera position and
/// heading in the properties), tracks as lines.
pub fn build_geojson(records: &[OsmRecord], trails: &[HikeTrail]) -> JsonValue {
    let mut features = Vec::new();
    for record in records {
        let mut coordinates = vec![json!(record.effective_longitude()), json!(record.effective_latitude())];
        if let Some(altitude) = record.altitude_meters {
            coordinates.push(json!(altitude));
        }
        features.push(json!({
            "type": "Feature",
            "geometry": { "type": "Point", "coordinates": coordinates },
            "properties": {
                "id": record.id,
                "summary": record.summary,
                "ai_source": record.ai_source,
                "status": record.status,
                "detected_language": record.detected_language,
                "heading_degrees": record.heading_degrees,
                "camera_latitude": record.latitude,
                "camera_longitude": record.longitude,
                "estimated_offset_meters": record.estimated_offset_meters,
                "created_at": iso_utc(record.created_at),
                "osm_tags": record.tags,
            }
        }));
    }
    for trail in trails.iter().filter(|trail| trail.points.len() >= 2) {
        let coordinates: Vec<JsonValue> = trail
            .points
            .iter()
            .map(|point| match point.altitude_meters {
                Some(altitude) => json!([point.longitude, point.latitude, altitude]),
                None => json!([point.longitude, point.latitude]),
            })
            .collect();
        features.push(json!({
            "type": "Feature",
            "geometry": { "type": "LineString", "coordinates": coordinates },
            "properties": {
                "id": trail.id,
                "name": trail.name,
                "activity_type": trail.activity_type,
                "started_at": iso_utc(trail.started_at),
                "ended_at": trail.ended_at.map(iso_utc),
                "distance_meters": trail.total_distance_meters(),
                "osm_tags": trail.tags,
            }
        }));
    }
    json!({ "type": "FeatureCollection", "features": features })
}

/// The change set creating `records` as nodes and `trails` as ways. Records without a real
/// position, already uploaded, or with no tag but `source` are skipped with the reason.
pub fn build_change_set(records: &[OsmRecord], trails: &[HikeTrail]) -> OsmChangeSet {
    let mut change_set = OsmChangeSet::default();
    let mut next_placeholder_id = -1i64;
    for record in records {
        let item_id = format!("record:{}", record.id);
        if record.osm_element.is_some() {
            change_set.skipped.push(SkippedItem { item_id, reason: "already uploaded".into() });
            continue;
        }
        let (latitude, longitude) = (record.effective_latitude(), record.effective_longitude());
        if !has_valid_gps(latitude, longitude) {
            change_set.skipped.push(SkippedItem { item_id, reason: "no GPS position".into() });
            continue;
        }
        let tags = record_publishable_tags(record);
        if tags.keys().all(|key| key == "source") {
            change_set.skipped.push(SkippedItem { item_id, reason: "no OSM tags".into() });
            continue;
        }
        change_set.created_nodes.push(ChangeNode { id: next_placeholder_id, version: None, latitude, longitude, tags });
        change_set.created_elements.insert(item_id.clone(), (OsmElementType::Node, next_placeholder_id));
        change_set.item_ids.push(item_id);
        next_placeholder_id -= 1;
    }
    let mut next_way_id = -1i64;
    for trail in trails {
        let item_id = format!("trail:{}", trail.id);
        if trail.points.len() < 2 {
            change_set.skipped.push(SkippedItem { item_id, reason: "fewer than 2 points".into() });
            continue;
        }
        if trail.is_active {
            change_set.skipped.push(SkippedItem { item_id, reason: "still recording".into() });
            continue;
        }
        if trail.osm_element.is_some() {
            change_set.skipped.push(SkippedItem { item_id, reason: "already uploaded".into() });
            continue;
        }
        let mut node_ids = Vec::with_capacity(trail.points.len());
        for point in &trail.points {
            change_set.created_nodes.push(ChangeNode {
                id: next_placeholder_id,
                version: None,
                latitude: point.latitude,
                longitude: point.longitude,
                tags: TagMap::new(),
            });
            node_ids.push(next_placeholder_id);
            next_placeholder_id -= 1;
        }
        change_set.created_ways.push(ChangeWay { id: next_way_id, version: None, node_ids, tags: trail_publishable_tags(trail) });
        change_set.created_elements.insert(item_id.clone(), (OsmElementType::Way, next_way_id));
        change_set.item_ids.push(item_id);
        next_way_id -= 1;
    }
    change_set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edge_mapper::models::{ActivityType, AiSource, RecordStatus, TrailPoint};
    use crate::osm_export::to_osmchange_xml;
    use std::collections::BTreeMap;

    fn record() -> OsmRecord {
        OsmRecord {
            id: "r1".into(),
            created_at: 1_700_000_000_000,
            updated_at: 1_700_000_000_000,
            photos: Vec::new(),
            primary_location_photo_index: 0,
            is_manual_pin_override: false,
            latitude: 35.0,
            longitude: 139.0,
            accuracy_meters: Some(4.0),
            altitude_meters: Some(12.34),
            heading_degrees: Some(90.0),
            extrapolated_latitude: Some(35.0),
            extrapolated_longitude: Some(139.0001),
            estimated_offset_meters: 9.0,
            distance_reasoning: String::new(),
            osm_type: "node".into(),
            summary: "Cafe".into(),
            detected_language: "en".into(),
            tags: [("amenity", "cafe"), ("name", "Café & Co"), ("camera:direction", "90"), ("source", "GPS")]
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            detected_labels: Vec::new(),
            tag_candidates: BTreeMap::new(),
            ai_source: AiSource::Manual,
            status: RecordStatus::DraftOffline,
            trail_id: None,
            notes: String::new(),
            osm_element: None,
        }
    }

    fn trail() -> HikeTrail {
        HikeTrail {
            id: "t1".into(),
            name: "Ridge walk".into(),
            started_at: 1_700_000_000_000,
            ended_at: Some(1_700_000_600_000),
            is_active: false,
            activity_type: ActivityType::Hiking,
            tags: ActivityType::Hiking.default_tags(),
            points: vec![
                TrailPoint { latitude: 35.0, longitude: 139.0, altitude_meters: Some(100.0), accuracy_meters: None, recorded_at: 1_700_000_000_000 },
                TrailPoint { latitude: 35.001, longitude: 139.0, altitude_meters: None, accuracy_meters: None, recorded_at: 1_700_000_060_000 },
            ],
            needs_location_guess: false,
            location_context: String::new(),
            osm_element: None,
        }
    }

    #[test]
    fn osm_xml_has_publishable_tags_only() {
        let xml = build_osm_xml(&[record()], &[trail()]);
        assert!(xml.contains("<node id=\"-1\" action=\"modify\" visible=\"true\" lat=\"35.0000000\" lon=\"139.0001000\">"));
        assert!(xml.contains("<tag k=\"name\" v=\"Café &amp; Co\" />"));
        assert!(xml.contains("<tag k=\"source\" v=\"survey\" />"));
        assert!(!xml.contains("camera:direction"));
        assert!(xml.contains("<way id=\"-1\""));
        assert!(xml.contains("<nd ref=\"-2\" />"));
        assert!(xml.contains("<tag k=\"name\" v=\"Ridge walk\" />"));
        assert!(xml.contains("<tag k=\"sac_scale\" v=\"hiking\" />"));
    }

    #[test]
    fn gpx_and_geojson() {
        let gpx = build_gpx(&[record()], &[trail()]);
        assert!(gpx.contains("<ele>12.3</ele>"));
        assert!(gpx.contains("<time>2023-11-14T22:13:20.000Z</time>"));
        assert!(gpx.contains("<name>Café &amp; Co</name>"));
        assert!(gpx.contains("<trkpt lat=\"35.0010000\" lon=\"139.0000000\">"));
        let geojson = build_geojson(&[record()], &[trail()]);
        assert_eq!(geojson["features"].as_array().unwrap().len(), 2);
        assert_eq!(geojson["features"][0]["geometry"]["coordinates"][2], 12.34);
        assert_eq!(geojson["features"][1]["geometry"]["type"], "LineString");
    }

    #[test]
    fn change_set_creates_nodes_and_ways() {
        let mut uploaded = record();
        uploaded.id = "r2".into();
        uploaded.osm_element = Some("node/42".into());
        let change_set = build_change_set(&[record(), uploaded], &[trail()]);
        assert_eq!(change_set.created_nodes.len(), 3);
        assert_eq!(change_set.created_ways.len(), 1);
        assert_eq!(change_set.created_ways[0].node_ids, vec![-2, -3]);
        assert_eq!(change_set.skipped.len(), 1);
        assert_eq!(change_set.item_ids, vec!["record:r1".to_string(), "trail:t1".to_string()]);
        let osc = to_osmchange_xml(&change_set, Some(7));
        assert!(osc.contains("changeset=\"7\""));
        assert!(osc.contains("amenity"));
    }
}
