//! Relate graph layer: schema, seed, routing, geo-referencing, and scan insert.
//!
//! Prefer `GraphResult`, `GraphNode`, and `GraphEdge` in new code.
//! Implementation is split across `graph_parts/` for maintainability.

include!("graph_parts/a.rs");
include!("graph_parts/b.rs");
include!("graph_parts/c.rs");
include!("graph_parts/d.rs");
