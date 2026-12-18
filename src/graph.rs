//! Relate graph layer: schema, routing, geo-referencing, and scan insert.
//!
//! Public types use full domain names (`GraphNode`, `GraphEdge`, `AffineTransform`).
//! Cypher property keys and JSON wire fields remain stable.

mod browser_export;
mod browser_query;
mod database_export;
mod database_import;
mod edge_store;
mod map_images;
mod osm_store;
mod path_filter;
mod poi_snap;
mod proximity;
mod routing;
mod scan_insert;
mod share;
mod types_and_helpers;

// Public API surface (some symbols are for external consumers / future call sites).
#[allow(unused_imports)]
pub use poi_snap::{
    is_mutating_cypher, is_refresh_pois_procedure_call, load_map_pois, replace_and_snap_map_pois,
    restore_and_snap_map_pois, AutoSnappedPoiRecord, PoiRefreshResult, PoiRestoreSummary,
    RefreshedPoiRecord, RetainedPoi, UnsnappedPoiRecord,
};
#[allow(unused_imports)]
pub use types_and_helpers::{
    delete_all_map_records, delete_map_record, execute_map_cypher, get_map_image_path, haversine, json_to_relate_value, list_map_records,
    load_map_rectification, load_map_record, load_map_record_and_graph, load_original_image, open, persist_merged_graph, pixel_to_gps,
    relate_value_to_json, store_original_image, AffineTransform, DeletedMapRecord, GeoBounds, GraphEdge, GraphNode,
    GraphResult, MapRecord, StoredOriginalImage,
};
#[allow(unused_imports)]
pub use routing::{
    is_route_from_gps_procedure_call, route, route_from_gps_cypher, route_to_point, route_with_options, route_with_path_filter,
    DESTINATION_CONNECTOR_EDGE_TYPE, TEMPORARY_DESTINATION_NAME, TEMPORARY_DESTINATION_NODE_ID,
};
#[allow(unused_imports)]
pub use proximity::{
    is_traversable_relationship, line_style_for, path_type_for, DEFAULT_NEAR_RADIUS_METERS,
    NEAR_LINKS_PER_NODE, NEAR_RELATIONSHIP_TYPE, TRAVERSABLE_RELATIONSHIP_TYPES,
};
pub use osm_store::{
    list_osm_changesets, load_conflation_features, load_merge_review, load_osm_seed, merge_osm_pois_into_map, move_poi_to_survey_position,
    osm_seed_summary, record_osm_upload, save_merge_review, save_reviewed_items, store_osm_seed, stored_osm_tolerance,
};
pub use edge_store::{
    delete_edge_record, delete_edge_trail, list_edge_records, list_edge_trails, load_edge_languages, load_edge_record, load_edge_trail,
    save_edge_languages, save_edge_record, save_edge_trail,
};
pub use browser_export::{
    browser_graph_element_count, build_database_file_from_browser_maps, BrowserMap, BROWSER_DATABASE_FILE_NAME,
    MAX_BROWSER_GRAPH_ELEMENTS, MAX_BROWSER_MAPS,
};
pub use browser_query::{run_browser_map_cypher, BROWSER_QUERY_READ_ONLY_MESSAGE};
pub use database_export::export_database_bundle;
pub use database_import::{
    database_maps_to_browser_maps, open_uploaded_database, read_database_map_exports, BrowserMapsImport,
    DatabaseMapExport,
};
pub use map_images::{
    add_map_images_to_bundle, image_mime_from_bytes, map_image_paths, read_map_images, MapImage, MAP_IMAGE_ROLE_ORIGINAL,
    MAP_IMAGE_ROLE_PHOTO,
};
pub use path_filter::{canonical_difficulty, PathFilter};
pub use share::{
    export_map_bundle_entry, import_map_bundle_entry, ImportedMapSummary, MapExport, SHARE_BUNDLE_FORMAT,
    SHARE_BUNDLE_VERSION,
};
#[allow(unused_imports)]
pub use scan_insert::{insert_scanned_graph, Extraction, Junction, Landmark, PathSegment};
