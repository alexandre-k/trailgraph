//! Relate graph layer: schema, seed, routing, geo-referencing, and scan insert.
//!
//! Public types use full domain names (`GraphNode`, `GraphEdge`, `AffineTransform`).
//! Cypher property keys and JSON wire fields remain stable.

mod types_and_helpers;
mod seed_demo;
mod routing;
mod scan_insert;

// Public API surface (some symbols are for external consumers / future call sites).
#[allow(unused_imports)]
pub use types_and_helpers::{
    haversine, json_to_relate_value, open, pixel_to_gps, relate_value_to_json, AffineTransform,
    GraphEdge, GraphNode, GraphResult,
};
pub use seed_demo::seed_demo;
pub use routing::route;
#[allow(unused_imports)]
pub use scan_insert::{Extraction, Junction, Landmark, PathSegment, insert_scanned_graph};
