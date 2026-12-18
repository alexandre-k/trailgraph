//! Edge Mapper: field mapping for OpenStreetMap, merged into TrailGraph from the Flutter app
//! edge-mapper and ported to Rust. A capture is a photo with the camera's GPS fix and compass
//! heading; the mapped feature is placed in front of the camera at an estimated distance and
//! tagged (offline heuristics or TrailGraph's VLM, sanitized against the OSM Wiki, reviewed in a
//! Before / After diff). Tracks are recorded in the browser or imported from ham-radio and GPS
//! logs. Records and tracks are checked for duplicates against OSM and exported (`.osm`, GPX,
//! GeoJSON) or uploaded as one changeset.
//!
//! - `models`: records, tracks, photos, position math
//! - `tag_catalog`, `tag_standards`: the tag catalog and ranker, OSM tagging rules
//! - `heuristic_mapper`: offline tagging
//! - `enrichment`: VLM prompt and reply, Before / After diff
//! - `gps_quality`, `exif_gps`, `gps_import`: fixes, photo EXIF, GPS logs
//! - `duplicates`: pre-upload duplicate check, nearby OSM places
//! - `location_context`: country language, Nominatim route guess
//! - `export`: `.osm`, GPX, GeoJSON, upload change set
//! - `gamification`: explorer XP, level, badges
//!
//! Persistence is `graph::edge_store` (RelateDB), the HTTP API `server::edge_mapper_routes`,
//! the UI the Edge Mapper tab (`web/js/edge-mapper*.js`).

pub mod duplicates;
pub mod enrichment;
pub mod exif_gps;
pub mod export;
pub mod gamification;
pub mod gps_import;
pub mod gps_quality;
pub mod heuristic_mapper;
pub mod location_context;
pub mod models;
pub mod tag_catalog;
pub mod tag_standards;
