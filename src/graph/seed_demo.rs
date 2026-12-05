//! Demo scenario seed data (park, ski, forest, subway).

use super::types_and_helpers::{
    commit_graph, make_bidirectional_edge, make_directed_edge, make_node, to_error_string,
    GraphResult,
};
use relate::Database;

pub fn seed_demo(database: &Database) -> GraphResult<Vec<String>> {
    let mut nodes = vec![];
    let mut edges = vec![];

    let scenario_park = "park";
    nodes.extend([
        make_node(scenario_park, "UserLocation", "park-gate", "You: South Gate", "gps", 35.66905, 139.69850, false),
        make_node(scenario_park, "Waypoint", "park-plaza", "Central Plaza", "plaza", 35.67000, 139.69770, false),
        make_node(scenario_park, "Waypoint", "park-ramp", "Ramp Junction", "ramp", 35.67060, 139.69720, false),
        make_node(scenario_park, "Waypoint", "park-stairs", "Stair Shortcut", "stairs", 35.67015, 139.69705, false),
        make_node(scenario_park, "Amenity", "park-wc", "Accessible Toilet (Zelkova Grove)", "toilet", 35.67110, 139.69690, true),
    ]);
    edges.extend([
        make_bidirectional_edge(scenario_park, "PATH_TO", "park-gate", "park-plaza", vec![(35.66950, 139.69810)], "easy", true, "osm", None),
        make_bidirectional_edge(scenario_park, "PATH_TO", "park-plaza", "park-ramp", vec![(35.67030, 139.69745)], "easy", true, "osm", None),
        make_bidirectional_edge(scenario_park, "PATH_TO", "park-ramp", "park-wc", vec![(35.67085, 139.69700)], "easy", true, "osm", None),
        make_bidirectional_edge(scenario_park, "PATH_TO", "park-plaza", "park-stairs", vec![], "moderate", false, "survey", None),
        make_bidirectional_edge(scenario_park, "PATH_TO", "park-stairs", "park-wc", vec![], "moderate", false, "survey", None),
    ]);

    let scenario_ski = "ski";
    nodes.extend([
        make_node(scenario_ski, "UserLocation", "ski-base", "You: Base Gondola (Adam)", "gps", 36.69800, 137.83300, false),
        make_node(scenario_ski, "Waypoint", "ski-top", "Gondola Top Station", "lift_top", 36.70620, 137.82350, false),
        make_node(scenario_ski, "Waypoint", "ski-mid", "Green Run Junction", "junction", 36.70230, 137.82900, false),
        make_node(scenario_ski, "Waypoint", "ski-return", "Base Return", "base", 36.69820, 137.83280, true),
        make_node(scenario_ski, "Amenity", "ski-lodge", "Base Lodge Cafe", "cafe", 36.69830, 137.83250, false),
    ]);
    edges.extend([
        make_directed_edge(scenario_ski, "LIFT_TO", "ski-base", "ski-top", vec![(36.70200, 137.82820)], "easy", false, "survey", Some("#3B82F6")),
        make_directed_edge(scenario_ski, "SKI_RUN", "ski-top", "ski-mid", vec![(36.70500, 137.82550), (36.70380, 137.82740)], "easy", false, "survey", Some("#10B981")),
        make_directed_edge(scenario_ski, "SKI_RUN", "ski-mid", "ski-return", vec![(36.70050, 137.83080)], "easy", false, "survey", Some("#10B981")),
        make_bidirectional_edge(scenario_ski, "PATH_TO", "ski-return", "ski-lodge", vec![], "easy", true, "survey", None),
        make_bidirectional_edge(scenario_ski, "PATH_TO", "ski-lodge", "ski-base", vec![], "easy", true, "survey", None),
    ]);

    let scenario_forest = "forest";
    nodes.extend([
        make_node(scenario_forest, "UserLocation", "for-head", "You: Trailhead Parking", "gps", 35.78700, 139.02950, false),
        make_node(scenario_forest, "Waypoint", "for-view", "Ridge Viewpoint", "viewpoint", 35.79100, 139.03000, false),
        make_node(scenario_forest, "Waypoint", "for-spring", "Spring Junction", "junction", 35.78950, 139.02880, false),
        make_node(scenario_forest, "Waypoint", "for-end", "Forest Hut", "hut", 35.78780, 139.02820, true),
    ]);
    edges.extend([
        make_bidirectional_edge(scenario_forest, "PATH_TO", "for-head", "for-view", vec![(35.78900, 139.02980)], "moderate", false, "osm", None),
        make_bidirectional_edge(scenario_forest, "PATH_TO", "for-view", "for-spring", vec![(35.79020, 139.02920)], "moderate", false, "osm", None),
        make_bidirectional_edge(scenario_forest, "PATH_TO", "for-spring", "for-end", vec![(35.78830, 139.02860)], "easy", false, "osm", None),
        make_bidirectional_edge(scenario_forest, "PATH_TO", "for-head", "for-view", vec![], "hard", false, "survey", None),
    ]);

    let scenario_subway = "subway";
    nodes.extend([
        make_node(scenario_subway, "UserLocation", "sub-car", "You: Car #4 Platform", "gps", 35.68925, 139.70010, false),
        make_node(scenario_subway, "TransitDoor", "sub-door", "Car #4 Door 3", "train_door", 35.68927, 139.70014, false),
        make_node(scenario_subway, "Waypoint", "sub-elev", "Elevator E4", "elevator", 35.68940, 139.70040, false),
        make_node(scenario_subway, "Waypoint", "sub-conc", "Concourse B1", "concourse", 35.68960, 139.70060, false),
        make_node(scenario_subway, "TransitDoor", "sub-exit", "Exit B2", "exit", 35.68990, 139.70100, true),
    ]);
    edges.extend([
        make_bidirectional_edge(scenario_subway, "PATH_TO", "sub-car", "sub-door", vec![], "easy", true, "survey", None),
        make_bidirectional_edge(scenario_subway, "PATH_TO", "sub-door", "sub-elev", vec![(35.68934, 139.70028)], "easy", true, "survey", None),
        make_directed_edge(scenario_subway, "LIFT_TO", "sub-elev", "sub-conc", vec![], "easy", true, "survey", None),
        make_bidirectional_edge(scenario_subway, "EXIT_TO", "sub-conc", "sub-exit", vec![(35.68975, 139.70080)], "easy", true, "survey", None),
        make_bidirectional_edge(scenario_subway, "PATH_TO", "sub-door", "sub-conc", vec![], "moderate", false, "survey", None),
    ]);

    let mut connection = database.connect().map_err(to_error_string)?;
    let statements = commit_graph(&mut connection, &[], &nodes, &edges)?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(statements)
}
