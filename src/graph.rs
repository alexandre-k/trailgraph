//! Relate graph layer: schema, seed, routing, geo-referencing, and scan insert.
//!
//! Prefer `GraphResult`, `GraphNode`, and `GraphEdge` in new code.
//! Internal structs remain `N` / `E` for compact seed builders; Cypher property keys stay stable.
//!
//! Implementation is assembled from complete `graph_parts/*` units (not stubs).
include!("graph_parts/a.rs");
include!("graph_parts/b.rs");
include!("graph_parts/c.rs");
include!("graph_parts/d.rs");
