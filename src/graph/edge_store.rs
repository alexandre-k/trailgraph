//! Edge Mapper persistence in RelateDB: one `:EdgeRecord` node per field record and one
//! `:EdgeTrail` node per track, each holding the item as JSON (`record_json` / `trail_json`)
//! beside the few properties lists sort and filter on, and one `:EdgeMapperSettings` node
//! with the mapper's languages. They carry no `scn` / `map_id`, so no map reader (routing, map
//! details, share bundles, `:NEAR` links) ever sees them, and deleting maps leaves them alone.

use super::types_and_helpers::{query_to_row_maps, row_string, str_param, to_error_string, GraphResult};
use crate::edge_mapper::heuristic_mapper::LanguagePreferences;
use crate::edge_mapper::models::{HikeTrail, OsmRecord};
use relate::{Database, Value};
use std::collections::BTreeMap;

fn id_params(id: &str) -> BTreeMap<String, Value> {
    let mut params = BTreeMap::new();
    params.insert("id".into(), str_param(id));
    params
}

fn exists(connection: &mut relate::Connection, label: &str, id: &str) -> GraphResult<bool> {
    let rows = query_to_row_maps(connection, &format!("MATCH (item:{label} {{id: $id}}) RETURN item.id AS id"), &id_params(id))?;
    Ok(!rows.is_empty())
}

/// Create or replace the node `label` with `id` and `properties`.
fn upsert(database: &Database, label: &str, id: &str, properties: BTreeMap<String, Value>) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let mut params = id_params(id);
    let assignments: Vec<String> = properties.keys().map(|key| format!("item.{key} = ${key}")).collect();
    let property_list: Vec<String> = properties.keys().map(|key| format!("{key}: ${key}")).collect();
    params.extend(properties);
    let cypher = if exists(&mut connection, label, id)? {
        format!("MATCH (item:{label} {{id: $id}}) SET {}", assignments.join(", "))
    } else {
        format!("CREATE (item:{label} {{id: $id, {}}})", property_list.join(", "))
    };
    connection.query_with_params(&cypher, params).map_err(to_error_string)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(())
}

fn delete(database: &Database, label: &str, id: &str) -> GraphResult<bool> {
    let mut connection = database.connect().map_err(to_error_string)?;
    if !exists(&mut connection, label, id)? {
        return Ok(false);
    }
    connection
        .query_with_params(&format!("MATCH (item:{label} {{id: $id}}) DETACH DELETE item"), id_params(id))
        .map_err(to_error_string)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(true)
}

fn load_json_column<T: serde::de::DeserializeOwned>(database: &Database, cypher: &str, params: &BTreeMap<String, Value>, column: &str) -> GraphResult<Vec<T>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(&mut connection, cypher, params)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(json_text) = row_string(&row, column) else {
            continue;
        };
        items.push(serde_json::from_str(&json_text).map_err(|error| format!("stored {column}: {error}"))?);
    }
    Ok(items)
}

pub fn save_edge_record(database: &Database, record: &OsmRecord) -> GraphResult<()> {
    let mut properties = BTreeMap::new();
    properties.insert("record_json".into(), str_param(&serde_json::to_string(record).map_err(to_error_string)?));
    properties.insert("created_at".into(), Value::Int(record.created_at));
    properties.insert("updated_at".into(), Value::Int(record.updated_at));
    properties.insert("trail_id".into(), record.trail_id.as_deref().map(str_param).unwrap_or(Value::Null));
    upsert(database, "EdgeRecord", &record.id, properties)
}

/// Every record, most recently changed first.
pub fn list_edge_records(database: &Database) -> GraphResult<Vec<OsmRecord>> {
    let mut records: Vec<OsmRecord> =
        load_json_column(database, "MATCH (item:EdgeRecord) RETURN item.record_json AS record_json", &BTreeMap::new(), "record_json")?;
    records.sort_by(|left, right| right.updated_at.cmp(&left.updated_at).then_with(|| right.id.cmp(&left.id)));
    Ok(records)
}

pub fn load_edge_record(database: &Database, record_id: &str) -> GraphResult<Option<OsmRecord>> {
    let records: Vec<OsmRecord> = load_json_column(
        database,
        "MATCH (item:EdgeRecord {id: $id}) RETURN item.record_json AS record_json",
        &id_params(record_id),
        "record_json",
    )?;
    Ok(records.into_iter().next())
}

pub fn delete_edge_record(database: &Database, record_id: &str) -> GraphResult<bool> {
    delete(database, "EdgeRecord", record_id)
}

pub fn save_edge_trail(database: &Database, trail: &HikeTrail) -> GraphResult<()> {
    let mut properties = BTreeMap::new();
    properties.insert("trail_json".into(), str_param(&serde_json::to_string(trail).map_err(to_error_string)?));
    properties.insert("started_at".into(), Value::Int(trail.started_at));
    properties.insert("is_active".into(), Value::Bool(trail.is_active));
    upsert(database, "EdgeTrail", &trail.id, properties)
}

/// Every track, most recently started first.
pub fn list_edge_trails(database: &Database) -> GraphResult<Vec<HikeTrail>> {
    let mut trails: Vec<HikeTrail> =
        load_json_column(database, "MATCH (item:EdgeTrail) RETURN item.trail_json AS trail_json", &BTreeMap::new(), "trail_json")?;
    trails.sort_by(|left, right| right.started_at.cmp(&left.started_at).then_with(|| right.id.cmp(&left.id)));
    Ok(trails)
}

pub fn load_edge_trail(database: &Database, trail_id: &str) -> GraphResult<Option<HikeTrail>> {
    let trails: Vec<HikeTrail> = load_json_column(
        database,
        "MATCH (item:EdgeTrail {id: $id}) RETURN item.trail_json AS trail_json",
        &id_params(trail_id),
        "trail_json",
    )?;
    Ok(trails.into_iter().next())
}

pub fn delete_edge_trail(database: &Database, trail_id: &str) -> GraphResult<bool> {
    delete(database, "EdgeTrail", trail_id)
}

const SETTINGS_ID: &str = "edge-mapper-settings";

pub fn load_edge_languages(database: &Database) -> GraphResult<LanguagePreferences> {
    let languages: Vec<LanguagePreferences> = load_json_column(
        database,
        "MATCH (item:EdgeMapperSettings {id: $id}) RETURN item.languages_json AS languages_json",
        &id_params(SETTINGS_ID),
        "languages_json",
    )?;
    Ok(languages.into_iter().next().unwrap_or_default())
}

pub fn save_edge_languages(database: &Database, languages: &LanguagePreferences) -> GraphResult<()> {
    let mut properties = BTreeMap::new();
    properties.insert("languages_json".into(), str_param(&serde_json::to_string(languages).map_err(to_error_string)?));
    upsert(database, "EdgeMapperSettings", SETTINGS_ID, properties)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edge_mapper::models::{ActivityType, AiSource, RecordStatus, TrailPoint};

    fn record(id: &str, updated_at: i64) -> OsmRecord {
        OsmRecord {
            id: id.into(),
            created_at: updated_at,
            updated_at,
            photos: Vec::new(),
            primary_location_photo_index: 0,
            is_manual_pin_override: false,
            latitude: 35.0,
            longitude: 139.0,
            accuracy_meters: Some(5.0),
            altitude_meters: None,
            heading_degrees: Some(45.0),
            extrapolated_latitude: None,
            extrapolated_longitude: None,
            estimated_offset_meters: 6.0,
            distance_reasoning: String::new(),
            osm_type: "node".into(),
            summary: "Bench — \"quoted\" ✓".into(),
            detected_language: "en".into(),
            tags: [("amenity".to_string(), "bench".to_string())].into_iter().collect(),
            detected_labels: Vec::new(),
            tag_candidates: BTreeMap::new(),
            ai_source: AiSource::Manual,
            status: RecordStatus::DraftOffline,
            trail_id: None,
            notes: String::new(),
            osm_element: None,
        }
    }

    #[test]
    fn records_trails_and_languages_round_trip() {
        let directory = std::env::temp_dir().join(format!("edge-store-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let database = crate::graph::open(directory.join("test.rl").to_str().unwrap()).unwrap();

        save_edge_record(&database, &record("a", 1)).unwrap();
        save_edge_record(&database, &record("b", 2)).unwrap();
        let mut changed = record("a", 3);
        changed.notes = "moved".into();
        save_edge_record(&database, &changed).unwrap();
        let records = list_edge_records(&database).unwrap();
        assert_eq!(records.iter().map(|record| record.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(records[0].notes, "moved");
        assert_eq!(records[1].summary, "Bench — \"quoted\" ✓");
        assert!(delete_edge_record(&database, "b").unwrap());
        assert!(!delete_edge_record(&database, "b").unwrap());
        assert!(load_edge_record(&database, "b").unwrap().is_none());

        let trail = HikeTrail {
            id: "t".into(),
            name: "Loop".into(),
            started_at: 5,
            ended_at: None,
            is_active: true,
            activity_type: ActivityType::ParkStroll,
            tags: ActivityType::ParkStroll.default_tags(),
            points: vec![TrailPoint { latitude: 35.0, longitude: 139.0, altitude_meters: None, accuracy_meters: Some(4.0), recorded_at: 5 }],
            needs_location_guess: false,
            location_context: String::new(),
            osm_element: None,
        };
        save_edge_trail(&database, &trail).unwrap();
        assert_eq!(load_edge_trail(&database, "t").unwrap().unwrap(), trail);
        assert_eq!(list_edge_trails(&database).unwrap().len(), 1);

        assert_eq!(load_edge_languages(&database).unwrap(), LanguagePreferences::default());
        let languages = LanguagePreferences { primary_language: "ja".into(), secondary_language: "en".into() };
        save_edge_languages(&database, &languages).unwrap();
        assert_eq!(load_edge_languages(&database).unwrap(), languages);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
