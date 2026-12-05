//! Map-scan extraction types and graph insert into a named scenario.

use super::types_and_helpers::{
    commit_graph, make_bidirectional_edge, make_directed_edge, make_hidden_node, make_node,
    to_error_string, AffineTransform, GraphResult,
};
use relate::Database;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Landmark {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Junction {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct PathSegment {
    pub from: String,
    pub to: String,
    pub kind: Option<String>,
    pub difficulty: Option<String>,
    pub color: Option<String>,
    pub step_free: Option<bool>,
    pub points: Option<Vec<[f64; 2]>>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Extraction {
    pub landmarks: Vec<Landmark>,
    #[serde(default)]
    pub junctions: Vec<Junction>,
    pub paths: Vec<PathSegment>,
    #[serde(default)]
    pub you_are_here_px: Option<[f64; 2]>,
}

pub fn insert_scanned_graph(
    database: &Database,
    extraction: &Extraction,
    transform: &AffineTransform,
    _anchor_gps: (f64, f64),
    source: &str,
    goal: Option<&str>,
    scenario: &str,
) -> GraphResult<Vec<String>> {
    let mut nodes = vec![];
    let mut edges = vec![];

    for landmark in &extraction.landmarks {
        let (latitude, longitude) = transform.apply((landmark.x, landmark.y));
        let kind = landmark.kind.clone().unwrap_or_else(|| "waypoint".into());
        let label = match kind.as_str() {
            "platform" | "station" => "Platform",
            "amenity" | "toilet" | "shelter" | "shop" => "Amenity",
            "exit" => "Exit",
            "lift_top" | "lift" => "Waypoint",
            _ => "Waypoint",
        };
        let name = landmark.name.clone().unwrap_or_else(|| landmark.id.clone());
        let is_goal = goal
            .map(|goal_text| {
                name.to_lowercase().contains(&goal_text.to_lowercase()) || landmark.id == goal_text
            })
            .unwrap_or(false);
        nodes.push(make_node(
            scenario,
            label,
            &format!("{}-{}", scenario, landmark.id),
            &name,
            &kind,
            latitude,
            longitude,
            is_goal,
        ));
    }
    for junction in &extraction.junctions {
        let (latitude, longitude) = transform.apply((junction.x, junction.y));
        nodes.push(make_hidden_node(
            scenario,
            "Waypoint",
            &format!("{}-{}", scenario, junction.id),
            &junction.id,
            "junction",
            latitude,
            longitude,
        ));
    }

    if !nodes.iter().any(|node| node.is_goal) {
        if let Some(last) = nodes.iter_mut().filter(|node| !node.is_hidden).last() {
            last.is_goal = true;
        }
    }

    for path in &extraction.paths {
        let from_id = format!("{}-{}", scenario, path.from);
        let to_id = format!("{}-{}", scenario, path.to);
        if from_id == to_id {
            continue;
        }
        if !nodes.iter().any(|node| node.id == from_id)
            || !nodes.iter().any(|node| node.id == to_id)
        {
            continue;
        }
        let intermediate_points: Vec<(f64, f64)> = path
            .points
            .as_ref()
            .map(|points| {
                points
                    .iter()
                    .map(|point| transform.apply((point[0], point[1])))
                    .collect()
            })
            .unwrap_or_default();
        let kind = path.kind.as_deref().unwrap_or("road");
        let edge_type = match kind {
            "lift" => "LIFT_TO",
            "ski_run" => "SKI_RUN",
            "exit" => "EXIT_TO",
            _ => "PATH_TO",
        };
        let difficulty = path.difficulty.as_deref().unwrap_or("easy");
        let is_step_free = path
            .step_free
            .unwrap_or(matches!(kind, "road" | "walkway" | "path") && difficulty == "easy");
        let color = path.color.as_deref();
        let is_bidirectional = edge_type != "LIFT_TO";
        if is_bidirectional {
            edges.push(make_bidirectional_edge(
                scenario,
                edge_type,
                &from_id,
                &to_id,
                intermediate_points,
                difficulty,
                is_step_free,
                source,
                color,
            ));
        } else {
            edges.push(make_directed_edge(
                scenario,
                edge_type,
                &from_id,
                &to_id,
                intermediate_points,
                difficulty,
                is_step_free,
                source,
                color,
            ));
        }
    }

    let mut connection = database.connect().map_err(to_error_string)?;
    let delete_query = format!(
        "MATCH (x {{scn: '{}'}}) DETACH DELETE x",
        scenario.replace('\'', "\\'")
    );
    let statements = commit_graph(
        &mut connection,
        &[delete_query.as_str()],
        &nodes,
        &edges,
    )?;
    database.checkpoint().map_err(to_error_string)?;
    Ok(statements)
}
