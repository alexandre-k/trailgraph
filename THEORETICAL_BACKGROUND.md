# Theoretical Background of TrailGraph

TrailGraph integrates five mathematical layers to reconstruct navigable geospatial property graphs from photographs of illustrated maps without training task-specific neural segmentation models:

1. **Pixel-to-GPS Planar Similarity Registration (`src/graph/types_and_helpers.rs`)**:
   Maps image pixel coordinates $(x, -y) \in \mathbb{C}$ onto a mid-latitude equirectangular tangent plane $(\lambda \cos\bar{\phi}, \phi) \in \mathbb{C}$ via two landmark anchors (`pixel_to_gps`), yielding closed-form scale, rotation, translation (`AffineTransform`), inverse mapping (`inverse`), ground sampling distance (`meters_per_pixel`), image bounds (`GeoBounds`), and spherical geodesic segment lengths (`haversine`).

2. **Perceptual Chromaticity & Multi-Scale Ridge Detection (`src/classical.rs`)**:
   Converts sRGB pixels into perceptually uniform CIE $L^*a^*b^*$ (`srgb_to_lab`), evaluates the second-order Hessian eigensystem across six Gaussian scales $\sigma \in \{1.2, 2.0, 3.2, 5.0, 8.0, 12.0\}$ (`compute`), suppresses lighting gradients via CFAR local ridge normalization, thins ridges via sub-pixel non-maximum suppression (`NMS`), and applies ski-specific domain priors (`compute_ski_priors` & `detect_snowy_pine_trees`) separating wide colored slope ribbons, dashed orange lifts, dark legend boxes, and incoherent blue-shadowed pine clutter.

3. **Metric Distance Transform & Topological Skeletonization (`src/trace.rs`)**:
   Applies double-threshold hysteresis, two-pass 3-4 chamfer Euclidean Distance Transform (`chamfer_edt`), EDT-ordered topology-preserving simple-pixel thinning, degree-based junction graph extraction (`TraceGraph`), spur pruning, polyline smoothing, Ramer-Douglas-Peucker simplification (`rdp`), and outward endpoint tangents.

4. **Edge Appearance & Geodesic Gap Bridging (`src/style.rs`, `src/solve.rs`)**:
   Samples local background-contrasted ink Lab medians along each polyline (`style::classify`), assigns semantic categories and wire attributes (`EdgeStyle::to_wire_attributes`), and launches bounded 8-connected Dijkstra searches (`solve::solve`) over an evidence-weighted cost field (cheaper across text, lift corridors, and colored slope interiors than blank background) gated by style compatibility, tangent alignment, crossing guards, transverse T-junction snaps, and Kruskal Union-Find selection.

5. **POI Edge-Splitting Merge & RelateDB Graph Routing (`src/plan.rs`, `src/merge.rs`, `src/graph/`)**:
   Queries an OpenAI-compatible VLM (`VLM_URL`) or JSON fixture/offline fallback for semantic POIs (`plan_map_with_fallback`), projects each POI orthogonally onto the nearest polyline segment (`merge_graph`), coalesces nearby projections into split `:Junction` nodes while subdividing edges into distance-preserving sub-edges, attaches `:POI` vertices via `-[:SNAPPED_TO]->`, persists everything into RelateDB (`persist_merged_graph`), and answers both declarative Cypher `shortestPath` (`execute_map_cypher`) and distance-weighted Dijkstra (`route_with_options`) queries.

## The TrailGraph Guide

All of the above, derived in full with worked examples, proofs, figures and an annotated bibliography, is in one document: [docs/TRAILGRAPH_GUIDE.md](docs/TRAILGRAPH_GUIDE.md). It reads at three levels through its callouts (*The Big Picture* for everyone, *Under the Hood* for developers, *The Math Room* for undergraduates) and replaces the earlier tiered notes (`MATH_FOR_10YO.md`, `MATH_FOR_UNDERGRAD.md`, `MATH_FOR_DEVELOPERS.md`, `transposition-math.md`, `skeleton.md`); the retired seed-driven extractor of `skeleton.md` is kept in its History chapter.
