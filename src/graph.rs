//! Relate graph layer: schema, seed, routing, geo-referencing, and scan insert.
//!
//! Public types use full domain names (`GraphNode`, `GraphEdge`, `AffineTransform`).
//! Cypher property keys and JSON wire fields remain stable.

mod query;
mod routing;
mod scan_insert;
mod seed_demo;
mod types_and_helpers;

// Public API surface (some symbols are for external consumers / future call sites).
pub use query::{
    StoredEdge, StoredGraph, StoredNode, load_scenario_graph, load_scenario_graph_from_path,
};
pub use routing::route;
#[allow(unused_imports)]
pub use scan_insert::{Extraction, Junction, Landmark, PathSegment, insert_scanned_graph};
pub use seed_demo::seed_demo;
#[allow(unused_imports)]
pub use types_and_helpers::{
    AffineTransform, GeoAnchor, GeoTransform, GraphEdge, GraphNode, GraphResult, PixelTransform,
    haversine, json_to_relate_value, open, pixel_to_gps, relate_value_to_json,
};
