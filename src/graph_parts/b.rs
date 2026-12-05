pub fn seed_demo(db: &Database) -> GraphResult<Vec<String>> {
    let mut nodes = vec![];
    let mut edges = vec![];

    let p = "park";
    nodes.extend([
        n(p, "UserLocation", "park-gate", "You: South Gate", "gps", 35.66905, 139.69850, false),
        n(p, "Waypoint", "park-plaza", "Central Plaza", "plaza", 35.67000, 139.69770, false),
        n(p, "Waypoint", "park-ramp", "Ramp Junction", "ramp", 35.67060, 139.69720, false),
        n(p, "Waypoint", "park-stairs", "Stair Shortcut", "stairs", 35.67015, 139.69705, false),
        n(p, "Amenity", "park-wc", "Accessible Toilet (Zelkova Grove)", "toilet", 35.67110, 139.69690, true),
    ]);
    edges.extend([
        e(p, "PATH_TO", "park-gate", "park-plaza", vec![(35.66950, 139.69810)], "easy", true, "osm", None),
        e(p, "PATH_TO", "park-plaza", "park-ramp", vec![(35.67030, 139.69745)], "easy", true, "osm", None),
        e(p, "PATH_TO", "park-ramp", "park-wc", vec![(35.67085, 139.69700)], "easy", true, "osm", None),
        e(p, "PATH_TO", "park-plaza", "park-stairs", vec![], "moderate", false, "survey", None),
        e(p, "PATH_TO", "park-stairs", "park-wc", vec![], "moderate", false, "survey", None),
    ]);

    let k = "ski";
    nodes.extend([
        n(k, "UserLocation", "ski-base", "You: Base Gondola (Adam)", "gps", 36.69800, 137.83300, false),
        n(k, "Waypoint", "ski-top", "Gondola Top Station", "lift_top", 36.70620, 137.82350, false),
        n(k, "Waypoint", "ski-mid", "Green Run Junction", "junction", 36.70230, 137.82900, false),
        n(k, "Waypoint", "ski-return", "Base Return", "base", 36.69820, 137.83280, true),
        n(k, "Amenity", "ski-lodge", "Base Lodge Cafe", "cafe", 36.69830, 137.83250, false),
    ]);
    edges.extend([
        eb(k, "LIFT_TO", "ski-base", "ski-top", vec![(36.70200, 137.82820)], "easy", false, "survey", Some("#3B82F6")),
        eb(k, "SKI_RUN", "ski-top", "ski-mid", vec![(36.70500, 137.82550), (36.70380, 137.82740)], "easy", false, "survey", Some("#10B981")),
        eb(k, "SKI_RUN", "ski-mid", "ski-return", vec![(36.70050, 137.83080)], "easy", false, "survey", Some("#10B981")),
        e(k, "PATH_TO", "ski-return", "ski-lodge", vec![], "easy", true, "survey", None),
        e(k, "PATH_TO", "ski-lodge", "ski-base", vec![], "easy", true, "survey", None),
    ]);

    let f = "forest";
    nodes.extend([
        n(f, "UserLocation", "for-head", "You: Trailhead Parking", "gps", 35.78700, 139.02950, false),
        n(f, "Waypoint", "for-view", "Ridge Viewpoint", "viewpoint", 35.79100, 139.03000, false),
        n(f, "Waypoint", "for-spring", "Spring Junction", "junction", 35.78950, 139.02880, false),
        n(f, "Waypoint", "for-end", "Forest Hut", "hut", 35.78780, 139.02820, true),
    ]);
    edges.extend([
        e(f, "PATH_TO", "for-head", "for-view", vec![(35.78900, 139.02980)], "moderate", false, "osm", None),
        e(f, "PATH_TO", "for-view", "for-spring", vec![(35.79020, 139.02920)], "moderate", false, "osm", None),
        e(f, "PATH_TO", "for-spring", "for-end", vec![(35.78830, 139.02860)], "easy", false, "osm", None),
        e(f, "PATH_TO", "for-head", "for-view", vec![], "hard", false, "survey", None),
    ]);

    let w = "subway";
    nodes.extend([
        n(w, "UserLocation", "sub-car", "You: Car #4 Platform", "gps", 35.68925, 139.70010, false),
        n(w, "TransitDoor", "sub-door", "Car #4 Door 3", "train_door", 35.68927, 139.70014, false),
        n(w, "Waypoint", "sub-elev", "Elevator E4", "elevator", 35.68940, 139.70040, false),
        n(w, "Waypoint", "sub-conc", "Concourse B1", "concourse", 35.68960, 139.70060, false),
        n(w, "TransitDoor", "sub-exit", "Exit B2", "exit", 35.68990, 139.70100, true),
    ]);
    edges.extend([
        e(w, "PATH_TO", "sub-car", "sub-door", vec![], "easy", true, "survey", None),
        e(w, "PATH_TO", "sub-door", "sub-elev", vec![(35.68934, 139.70028)], "easy", true, "survey", None),
        eb(w, "LIFT_TO", "sub-elev", "sub-conc", vec![], "easy", true, "survey", None),
        e(w, "EXIT_TO", "sub-conc", "sub-exit", vec![(35.68975, 139.70080)], "easy", true, "survey", None),
        e(w, "PATH_TO", "sub-door", "sub-conc", vec![], "moderate", false, "survey", None),
    ]);

    let mut conn = db.connect().map_err(to_error_string)?;
    let statements = commit(&mut conn, &[], &nodes, &edges)?;
    db.checkpoint().map_err(to_error_string)?;
    Ok(statements)
}
