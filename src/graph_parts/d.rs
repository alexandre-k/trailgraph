#[derive(Deserialize, Clone, Debug)]
pub struct Lm {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Jn {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Pa {
    pub from: String,
    pub to: String,
    pub kind: Option<String>,
    pub difficulty: Option<String>,
    pub color: Option<String>,
    pub step_free: Option<bool>,
    pub points: Option<Vec<[f64; 2]>>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Extraction {
    pub landmarks: Vec<Lm>,
    #[serde(default)]
    pub junctions: Vec<Jn>,
    pub paths: Vec<Pa>,
    #[serde(default)]
    pub you_are_here_px: Option<[f64; 2]>,
}

pub fn insert_scanned_graph(
    db: &Database,
    extraction: &Extraction,
    aff: &Affine,
    _a1_gps: (f64, f64),
    source: &str,
    goal: Option<&str>,
) -> GraphResult<Vec<String>> {
    let sc = "scan";
    let mut nodes = vec![];
    let mut edges = vec![];

    for landmark in &extraction.landmarks {
        let (lat, lon) = aff.apply((landmark.x, landmark.y));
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
            .map(|g| name.to_lowercase().contains(&g.to_lowercase()) || landmark.id == g)
            .unwrap_or(false);
        nodes.push(n(
            sc,
            label,
            &format!("scan-{}", landmark.id),
            &name,
            &kind,
            lat,
            lon,
            is_goal,
        ));
    }
    for junction in &extraction.junctions {
        let (lat, lon) = aff.apply((junction.x, junction.y));
        nodes.push(nh(
            sc,
            "Waypoint",
            &format!("scan-{}", junction.id),
            &junction.id,
            "junction",
            lat,
            lon,
        ));
    }

    if !nodes.iter().any(|node| node.goal) {
        if let Some(last) = nodes.iter_mut().filter(|node| !node.hidden).last() {
            last.goal = true;
        }
    }

    for path in &extraction.paths {
        let from = format!("scan-{}", path.from);
        let to = format!("scan-{}", path.to);
        if from == to {
            continue;
        }
        if !nodes.iter().any(|node| node.id == from) || !nodes.iter().any(|node| node.id == to) {
            continue;
        }
        let mid: Vec<(f64, f64)> = path
            .points
            .as_ref()
            .map(|pts| pts.iter().map(|pt| aff.apply((pt[0], pt[1]))).collect())
            .unwrap_or_default();
        let kind = path.kind.as_deref().unwrap_or("road");
        let typ = match kind {
            "lift" => "LIFT_TO",
            "ski_run" => "SKI_RUN",
            "exit" => "EXIT_TO",
            _ => "PATH_TO",
        };
        let diff = path.difficulty.as_deref().unwrap_or("easy");
        let sf = path
            .step_free
            .unwrap_or(matches!(kind, "road" | "walkway" | "path") && diff == "easy");
        let color = path.color.as_deref();
        let bidirectional = typ != "LIFT_TO";
        if bidirectional {
            edges.push(e(sc, typ, &from, &to, mid, diff, sf, source, color));
        } else {
            edges.push(eb(sc, typ, &from, &to, mid, diff, sf, source, color));
        }
    }

    let mut conn = db.connect().map_err(to_error_string)?;
    let statements = commit(
        &mut conn,
        &["MATCH (x {scn: 'scan'}) DETACH DELETE x"],
        &nodes,
        &edges,
    )?;
    db.checkpoint().map_err(to_error_string)?;
    Ok(statements)
}
