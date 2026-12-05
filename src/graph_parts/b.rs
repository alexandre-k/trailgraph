pub fn seed_demo(db: &Database) -> GraphResult<Vec<String>> {
    let mut nodes = vec![];
    let mut edges = vec![];
    // park
    let sc = "park";
    nodes.push(n(sc, "Waypoint", "park-gate", "Main Entrance", "waypoint", 35.66905, 139.69850, false));
    nodes.push(n(sc, "Waypoint", "park-fountain", "Fountain", "waypoint", 35.66955, 139.69910, false));
    nodes.push(n(sc, "Amenity", "park-wc", "Restroom", "amenity", 35.67005, 139.69940, true));
    nodes.push(n(sc, "Amenity", "park-cafe", "Cafe", "amenity", 35.66970, 139.69980, true));
    edges.push(e(sc, "PATH_TO", "park-gate", "park-fountain", vec![], "easy", true, "demo", None));
    edges.push(e(sc, "PATH_TO", "park-fountain", "park-wc", vec![], "easy", true, "demo", None));
    edges.push(e(sc, "PATH_TO", "park-fountain", "park-cafe", vec![], "easy", true, "demo", None));
    // ski
    let sc = "ski";
    nodes.push(n(sc, "Waypoint", "ski-base", "Base Lodge", "waypoint", 36.69800, 137.83300, false));
    nodes.push(n(sc, "Waypoint", "ski-mid", "Mid Station", "waypoint", 36.70000, 137.83500, false));
    nodes.push(n(sc, "Waypoint", "ski-top", "Summit", "lift_top", 36.70200, 137.83700, false));
    edges.push(eb(sc, "LIFT_TO", "ski-base", "ski-top", vec![(36.70000, 137.83500)], "easy", true, "demo", Some("#3B82F6")));
    edges.push(e(sc, "SKI_RUN", "ski-top", "ski-mid", vec![], "moderate", false, "demo", Some("#10B981")));
    edges.push(e(sc, "SKI_RUN", "ski-mid", "ski-base", vec![], "easy", false, "demo", Some("#10B981")));
    // forest
    let sc = "forest";
    nodes.push(n(sc, "Waypoint", "forest-trailhead", "Trailhead", "waypoint", 35.78700, 139.02950, false));
    nodes.push(n(sc, "Waypoint", "forest-fork", "Trail Fork", "waypoint", 35.78800, 139.03100, false));
    nodes.push(n(sc, "Amenity", "forest-hut", "Lookout Hut", "amenity", 35.78900, 139.03250, true));
    edges.push(e(sc, "PATH_TO", "forest-trailhead", "forest-fork", vec![], "moderate", false, "demo", None));
    edges.push(e(sc, "PATH_TO", "forest-fork", "forest-hut", vec![], "moderate", false, "demo", None));
    // subway
    let sc = "subway";
    nodes.push(n(sc, "Platform", "sub-shibuya", "Shibuya", "platform", 35.65950, 139.70050, false));
    nodes.push(n(sc, "Platform", "sub-omote", "Omotesando", "platform", 35.66520, 139.71230, false));
    nodes.push(n(sc, "Exit", "sub-exit", "Exit A1", "exit", 35.66550, 139.71280, true));
    edges.push(e(sc, "PATH_TO", "sub-shibuya", "sub-omote", vec![], "easy", true, "demo", None));
    edges.push(e(sc, "EXIT_TO", "sub-omote", "sub-exit", vec![], "easy", true, "demo", None));

    let mut conn = db.connect().map_err(to_error_string)?;
    let d = commit(&mut conn, &[], &nodes, &edges)?;
    db.checkpoint().map_err(to_error_string)?;
    Ok(d)
}

// route continues in part c — keep query template fragment available
const ROUTE_QUERY_HINT: &str = "types, total_m, snap_m";
