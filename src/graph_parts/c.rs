pub fn route(
    db: &Database,
    scn: &str,
    lat: f64,
    lon: f64,
    sf: Option<bool>,
    to: Option<&str>,
    from: Option<&str>,
) -> GraphResult<J> {
    let mut conn = db.connect().map_err(to_error_string)?;

    // Collect all nodes for scenario
    let q_nodes = format!(
        "MATCH (n) WHERE n.scn = '{}' RETURN n.id AS id, n.name AS name, n.kind AS kind, n.lat AS lat, n.lon AS lon, n.goal AS goal, n.hidden AS hidden, labels(n)[0] AS label",
        scn.replace('\'', "\\'")
    );
    let rows = conn.run(&q_nodes, None).map_err(to_error_string)?;
    let mut all_nodes = vec![];
    for row in rows {
        let id = row.get("id").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_default();
        let name = row.get("name").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_else(|| id.clone());
        let kind = row.get("kind").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_default();
        let lat_n = row.get("lat").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
        let lon_n = row.get("lon").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
        let goal = row.get("goal").and_then(|v| match v { Value::Bool(b) => Some(*b), _ => None }).unwrap_or(false);
        let hidden = row.get("hidden").and_then(|v| match v { Value::Bool(b) => Some(*b), _ => None }).unwrap_or(false);
        let label = row.get("label").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_else(|| "Waypoint".into());
        all_nodes.push(json!({
            "id": id, "name": name, "kind": kind, "lat": lat_n, "lon": lon_n,
            "goal": goal, "hidden": hidden, "label": label
        }));
    }

    // Network edges
    let q_net = format!(
        "MATCH (a)-[r]->(b) WHERE a.scn = '{s}' AND b.scn = '{s}' RETURN type(r) AS type, a.id AS from_id, b.id AS to_id, a.lat AS a_lat, a.lon AS a_lon, b.lat AS b_lat, b.lon AS b_lon, r.mid AS mid, r.difficulty AS difficulty, r.step_free AS step_free, r.source AS source, r.color AS color",
        s = scn.replace('\'', "\\'")
    );
    let erows = conn.run(&q_net, None).map_err(to_error_string)?;
    let mut network = vec![];
    for row in erows {
        let typ = row.get("type").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_else(|| "PATH_TO".into());
        let from_id = row.get("from_id").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_default();
        let to_id = row.get("to_id").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_default();
        let a_lat = row.get("a_lat").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
        let a_lon = row.get("a_lon").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
        let b_lat = row.get("b_lat").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
        let b_lon = row.get("b_lon").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
        let mut polyline = vec![[a_lat, a_lon]];
        if let Some(Value::List(mids)) = row.get("mid") {
            for m in mids.iter() {
                if let Value::Map(mm) = m {
                    let la = mm.get("lat").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
                    let lo = mm.get("lon").and_then(|v| match v { Value::Float(f) => Some(*f), Value::Int(i) => Some(*i as f64), _ => None }).unwrap_or(0.0);
                    polyline.push([la, lo]);
                }
            }
        }
        polyline.push([b_lat, b_lon]);
        let difficulty = row.get("difficulty").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_else(|| "easy".into());
        let step_free = row.get("step_free").and_then(|v| match v { Value::Bool(b) => Some(*b), _ => None }).unwrap_or(true);
        let source = row.get("source").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None }).unwrap_or_default();
        let color = row.get("color").and_then(|v| match v { Value::String(s) => Some(s.to_string()), _ => None });
        let mut dist = 0.0;
        for i in 1..polyline.len() {
            dist += haversine((polyline[i-1][0], polyline[i-1][1]), (polyline[i][0], polyline[i][1]));
        }
        network.push(json!({
            "type": typ, "from": from_id, "to": to_id, "polyline": polyline,
            "dist_m": dist.round() as i64, "difficulty": difficulty, "step_free": step_free,
            "source": source, "color": color
        }));
    }

    // Always return network + all_nodes even when path search fails
    let mut result = json!({
        "scenario": scn,
        "all_nodes": all_nodes,
        "network": network,
        "nodes": [],
        "edges": [],
        "total_m": 0,
        "snap_m": 0,
        "cypher": q_nodes,
    });

    // Snap user / from node
    let start_id = if let Some(fid) = from {
        fid.to_string()
    } else {
        // nearest visible node to lat/lon
        let mut best = (f64::MAX, String::new());
        for n in &result["all_nodes"].as_array().cloned().unwrap_or_default() {
            if n["hidden"].as_bool().unwrap_or(false) { continue; }
            let nlat = n["lat"].as_f64().unwrap_or(0.0);
            let nlon = n["lon"].as_f64().unwrap_or(0.0);
            let d = haversine((lat, lon), (nlat, nlon));
            if d < best.0 { best = (d, n["id"].as_str().unwrap_or("").to_string()); }
        }
        result["snap_m"] = json!(best.0.round() as i64);
        best.1
    };

    let goal_id = if let Some(t) = to {
        t.to_string()
    } else {
        // prefer goal=true else any non-hidden non-start
        let arr = result["all_nodes"].as_array().cloned().unwrap_or_default();
        arr.iter()
            .find(|n| n["goal"].as_bool().unwrap_or(false) && n["id"].as_str() != Some(start_id.as_str()))
            .or_else(|| arr.iter().find(|n| !n["hidden"].as_bool().unwrap_or(false) && n["id"].as_str() != Some(start_id.as_str())))
            .and_then(|n| n["id"].as_str().map(str::to_string))
            .unwrap_or_default()
    };

    if start_id.is_empty() || goal_id.is_empty() || start_id == goal_id {
        return Ok(result);
    }

    // Simple BFS on network for path
    use std::collections::{HashMap, VecDeque};
    let mut adj: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    for (idx, e) in network.iter().enumerate() {
        let f = e["from"].as_str().unwrap_or("").to_string();
        let t = e["to"].as_str().unwrap_or("").to_string();
        if sf == Some(true) && e["step_free"].as_bool() == Some(false) { continue; }
        adj.entry(f).or_default().push((t, idx));
    }
    let mut prev: HashMap<String, (String, usize)> = HashMap::new();
    let mut q = VecDeque::new();
    q.push_back(start_id.clone());
    let mut seen = HashSet::new();
    seen.insert(start_id.clone());
    let mut found = false;
    while let Some(cur) = q.pop_front() {
        if cur == goal_id { found = true; break; }
        for (nxt, eidx) in adj.get(&cur).cloned().unwrap_or_default() {
            if seen.insert(nxt.clone()) {
                prev.insert(nxt.clone(), (cur.clone(), eidx));
                q.push_back(nxt);
            }
        }
    }

    if !found {
        return Ok(result);
    }

    // Reconstruct
    let mut path_ids = vec![goal_id.clone()];
    let mut edge_idxs = vec![];
    let mut cur = goal_id.clone();
    while cur != start_id {
        if let Some((p, ei)) = prev.get(&cur) {
            edge_idxs.push(*ei);
            path_ids.push(p.clone());
            cur = p.clone();
        } else { break; }
    }
    path_ids.reverse();
    edge_idxs.reverse();

    let id_to_node: HashMap<String, J> = result["all_nodes"].as_array().unwrap().iter()
        .filter_map(|n| n["id"].as_str().map(|id| (id.to_string(), n.clone())))
        .collect();

    let mut nodes_out = vec![];
    for id in &path_ids {
        if let Some(n) = id_to_node.get(id) { nodes_out.push(n.clone()); }
    }
    // prepend virtual user location if GPS routing
    if from.is_none() {
        nodes_out.insert(0, json!({"id": "user", "name": "You (GPS)", "kind": "user", "lat": lat, "lon": lon, "label": "UserLocation"}));
    }

    let mut edges_out = vec![];
    let mut total = 0.0;
    for ei in edge_idxs {
        let e = &network[ei];
        total += e["dist_m"].as_f64().unwrap_or(0.0);
        edges_out.push(e.clone());
    }

    result["nodes"] = json!(nodes_out);
    result["edges"] = json!(edges_out);
    result["total_m"] = json!(total.round() as i64);
    let _ = ROUTE_QUERY_HINT;
    Ok(result)
}
