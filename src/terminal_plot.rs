//! Terminal map of Cypher query results.
//!
//! `relate query --mode jsonl` prints one JSON object per result row. Nodes come out as
//! `{"kind": "node", "id", "labels", "properties"}`, relationships as
//! `{"kind": "relationship", "id", "type", "start_node", "end_node", "properties"}`, and a path
//! as a list that alternates node, relationship, node, … in walking order. Junctions and POIs
//! carry `lat` / `lon`, and traced path edges carry their bends in `mid` (flat
//! `[lat, lon, lat, lon, …]` from the start node to the end node).
//!
//! [`collect_query_graph`] gathers every node, relationship and path from those rows (and rows
//! that return `lat` / `lon` columns as plain points), and [`render_query_graph`] draws them on
//! a Braille canvas (2 × 4 dots per character cell), colored by edge type and ski run grade,
//! with numbered POI markers, a scale bar, a legend and a step list for each path. The
//! `trailgraph-plot` binary (`src/bin/trailgraph-plot.rs`) wires it to stdin and the terminal.

use crate::graph::haversine;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// Characters used as map markers, in order. Kept single-width so the canvas stays aligned.
const MARKER_SYMBOLS: &str = "123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Marker for points past the last symbol in [`MARKER_SYMBOLS`].
const OVERFLOW_MARKER: char = '*';
const ANSI_RESET: &str = "\x1b[0m";
const ANSI_BOLD: &str = "\x1b[1m";
const MARKER_COLOR: &str = "\x1b[1;91m";
const PATH_END_COLOR: &str = "\x1b[1;92m";
const CONTEXT_COLOR: &str = "\x1b[90m";
const METERS_PER_DEGREE_LATITUDE: f64 = 111_320.0;

/// A node with its position, when it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotNode {
    pub node_id: i64,
    pub labels: Vec<String>,
    pub geo_coordinate: Option<(f64, f64)>,
    pub properties: Map<String, Value>,
}

impl PlotNode {
    fn is_poi(&self) -> bool {
        self.labels.iter().any(|label| label == "POI")
    }

    /// Name shown in the legend: a POI's `name`, otherwise its `id` property or Relate id.
    fn display_name(&self) -> String {
        let text_property = |key: &str| {
            self.properties
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        if let Some(name) = text_property("name").filter(|_| self.is_poi()) {
            return name;
        }
        let label = self.labels.first().map(String::as_str).unwrap_or("node");
        match text_property("id") {
            Some(identifier) => format!("{label} {identifier}"),
            None => format!("{label} #{}", self.node_id),
        }
    }

    fn category(&self) -> Option<&str> {
        self.properties.get("category").and_then(Value::as_str)
    }
}

/// A relationship between two nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotEdge {
    pub edge_id: i64,
    pub relationship_type: String,
    pub start_node: i64,
    pub end_node: i64,
    pub properties: Map<String, Value>,
}

impl PlotEdge {
    fn distance_meters(&self) -> Option<f64> {
        ["distance_m", "length_m", "dist_m"]
            .iter()
            .find_map(|key| self.properties.get(*key).and_then(Value::as_f64))
    }

    /// Bend points between the end nodes, ordered from `start_node` to `end_node`.
    fn bend_points(&self) -> Vec<(f64, f64)> {
        let Some(flat_coordinates) = self.properties.get("mid").and_then(Value::as_array) else {
            return Vec::new();
        };
        let numbers: Vec<f64> = flat_coordinates.iter().filter_map(Value::as_f64).collect();
        if numbers.len() != flat_coordinates.len() {
            return Vec::new();
        }
        numbers.as_chunks::<2>().0.iter().map(|[latitude, longitude]| (*latitude, *longitude)).collect()
    }
}

/// A path value from one result row: its nodes in walking order and the edges between them.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotPath {
    pub row_number: usize,
    pub column: String,
    pub node_ids: Vec<i64>,
    pub edge_ids: Vec<i64>,
}

/// A row that returned `lat` and `lon` columns rather than a node.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotPoint {
    pub row_number: usize,
    pub label: String,
    pub geo_coordinate: (f64, f64),
}

/// Everything drawable found in a query's result rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryGraph {
    pub row_count: usize,
    pub nodes: BTreeMap<i64, PlotNode>,
    pub edges: BTreeMap<i64, PlotEdge>,
    pub paths: Vec<PlotPath>,
    pub points: Vec<PlotPoint>,
    pub ignored_lines: usize,
}

impl QueryGraph {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty() && self.points.is_empty()
    }
}

/// Reads `relate query --mode jsonl` output. Lines that are not JSON objects (a timings
/// line, an error message) are counted in `ignored_lines` and otherwise skipped.
pub fn collect_query_graph(jsonl_text: &str) -> QueryGraph {
    let mut query_graph = QueryGraph::default();
    for line in jsonl_text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(Value::Object(row)) = serde_json::from_str::<Value>(line) else {
            query_graph.ignored_lines += 1;
            continue;
        };
        query_graph.row_count += 1;
        let row_number = query_graph.row_count;
        for (column, value) in &row {
            collect_value(value, row_number, column, &mut query_graph);
        }
        if let Some(point) = row_point(&row, row_number) {
            query_graph.points.push(point);
        }
    }
    query_graph
}

fn collect_value(value: &Value, row_number: usize, column: &str, query_graph: &mut QueryGraph) {
    match value {
        Value::Object(object) => {
            if let Some(node) = parse_node(object) {
                query_graph.nodes.insert(node.node_id, node);
            } else if let Some(edge) = parse_edge(object) {
                query_graph.edges.insert(edge.edge_id, edge);
            } else {
                for nested_value in object.values() {
                    collect_value(nested_value, row_number, column, query_graph);
                }
            }
        }
        Value::Array(elements) => {
            if let Some(path) = parse_path(elements, row_number, column) {
                query_graph.paths.push(path);
            }
            for element in elements {
                collect_value(element, row_number, column, query_graph);
            }
        }
        _ => {}
    }
}

fn graph_kind(object: &Map<String, Value>) -> Option<&str> {
    object.get("kind").and_then(Value::as_str)
}

fn parse_node(object: &Map<String, Value>) -> Option<PlotNode> {
    if graph_kind(object) != Some("node") {
        return None;
    }
    let node_id = object.get("id")?.as_i64()?;
    let labels = object
        .get("labels")
        .and_then(Value::as_array)
        .map(|labels| labels.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let properties = object.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
    let geo_coordinate = match (
        properties.get("lat").and_then(Value::as_f64),
        properties.get("lon").and_then(Value::as_f64),
    ) {
        (Some(latitude), Some(longitude)) => Some((latitude, longitude)),
        _ => None,
    };
    Some(PlotNode { node_id, labels, geo_coordinate, properties })
}

fn parse_edge(object: &Map<String, Value>) -> Option<PlotEdge> {
    if graph_kind(object) != Some("relationship") {
        return None;
    }
    Some(PlotEdge {
        edge_id: object.get("id")?.as_i64()?,
        relationship_type: object.get("type").and_then(Value::as_str).unwrap_or("RELATED").to_string(),
        start_node: object.get("start_node")?.as_i64()?,
        end_node: object.get("end_node")?.as_i64()?,
        properties: object.get("properties").and_then(Value::as_object).cloned().unwrap_or_default(),
    })
}

/// A list is a path when it alternates node, relationship, node, … and holds at least one
/// relationship.
fn parse_path(elements: &[Value], row_number: usize, column: &str) -> Option<PlotPath> {
    if elements.len() < 3 || elements.len().is_multiple_of(2) {
        return None;
    }
    let mut node_ids = Vec::new();
    let mut edge_ids = Vec::new();
    for (position_in_path, element) in elements.iter().enumerate() {
        let object = element.as_object()?;
        let expected_kind = if position_in_path % 2 == 0 { "node" } else { "relationship" };
        if graph_kind(object) != Some(expected_kind) {
            return None;
        }
        let element_id = object.get("id")?.as_i64()?;
        if position_in_path % 2 == 0 {
            node_ids.push(element_id);
        } else {
            edge_ids.push(element_id);
        }
    }
    Some(PlotPath { row_number, column: column.to_string(), node_ids, edge_ids })
}

fn row_point(row: &Map<String, Value>, row_number: usize) -> Option<PlotPoint> {
    let latitude = row.get("lat")?.as_f64()?;
    let longitude = row.get("lon")?.as_f64()?;
    let label = row
        .iter()
        .filter(|(column, _)| column.as_str() != "lat" && column.as_str() != "lon")
        .find_map(|(_, value)| value.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("row {row_number}"));
    Some(PlotPoint { row_number, label, geo_coordinate: (latitude, longitude) })
}

/// How one kind of edge is drawn and named in the legend.
#[derive(Clone, Debug, PartialEq)]
struct EdgeStyle {
    legend_label: String,
    ansi_color: &'static str,
    dotted: bool,
    one_way: bool,
}

fn edge_style(edge: &PlotEdge) -> EdgeStyle {
    let text_property = |key: &str| edge.properties.get(key).and_then(Value::as_str).unwrap_or("");
    let solid = |legend_label: String, ansi_color: &'static str| EdgeStyle {
        legend_label,
        ansi_color,
        dotted: false,
        one_way: false,
    };
    match edge.relationship_type.as_str() {
        "SKI_RUN" => {
            let difficulty = text_property("difficulty");
            let ansi_color = match difficulty {
                "beginner" => "\x1b[92m",
                "intermediate" => "\x1b[94m",
                "expert" | "advanced" => "\x1b[1;97m",
                _ => "\x1b[95m",
            };
            let grade = if difficulty.is_empty() { "ungraded" } else { difficulty };
            solid(format!("{grade} run"), ansi_color)
        }
        "LIFT_TO" => EdgeStyle { legend_label: "lift (uphill)".into(), ansi_color: "\x1b[93m", dotted: false, one_way: true },
        "SNAPPED_TO" => EdgeStyle { legend_label: "POI connector".into(), ansi_color: "\x1b[35m", dotted: true, one_way: false },
        "NEAR" => EdgeStyle { legend_label: "near (not walkable)".into(), ansi_color: "\x1b[90m", dotted: true, one_way: false },
        "PATH_TO" => {
            let path_type = match text_property("path_type") {
                "" => text_property("kind"),
                path_type => path_type,
            };
            let ansi_color = match path_type {
                "road" => "\x1b[37m",
                "walkway" | "sidewalk" | "footway" => "\x1b[92m",
                "hiking_trail" | "trail" => "\x1b[33m",
                "stairs" | "steps" => "\x1b[91m",
                _ => "\x1b[36m",
            };
            let legend_label = if path_type.is_empty() { "path".to_string() } else { path_type.replace('_', " ") };
            solid(legend_label, ansi_color)
        }
        other => solid(other.to_lowercase().replace('_', " "), "\x1b[36m"),
    }
}

/// Size and color choices for [`render_query_graph`].
#[derive(Clone, Copy, Debug)]
pub struct PlotOptions {
    /// Canvas width in character cells, frame excluded.
    pub canvas_columns: usize,
    /// Largest canvas height in character cells; the map's shape may use fewer.
    pub max_canvas_rows: usize,
    pub use_color: bool,
}

impl Default for PlotOptions {
    fn default() -> Self {
        Self { canvas_columns: 100, max_canvas_rows: 40, use_color: false }
    }
}

/// A grid of Braille cells, each 2 dots wide and 4 dots tall, with one color per cell and an
/// optional text marker that replaces the cell's dots.
struct BrailleCanvas {
    columns: usize,
    rows: usize,
    dot_bits: Vec<u8>,
    cell_colors: Vec<Option<&'static str>>,
    markers: Vec<Option<(char, &'static str)>>,
}

impl BrailleCanvas {
    fn new(columns: usize, rows: usize) -> Self {
        let cell_count = columns * rows;
        Self {
            columns,
            rows,
            dot_bits: vec![0; cell_count],
            cell_colors: vec![None; cell_count],
            markers: vec![None; cell_count],
        }
    }

    fn dot_width(&self) -> i64 {
        (self.columns * 2) as i64
    }

    fn dot_height(&self) -> i64 {
        (self.rows * 4) as i64
    }

    fn cell_index(&self, dot_x: i64, dot_y: i64) -> Option<usize> {
        if dot_x < 0 || dot_y < 0 || dot_x >= self.dot_width() || dot_y >= self.dot_height() {
            return None;
        }
        Some((dot_y / 4) as usize * self.columns + (dot_x / 2) as usize)
    }

    fn set_dot(&mut self, dot_x: i64, dot_y: i64, ansi_color: &'static str) {
        let Some(cell) = self.cell_index(dot_x, dot_y) else { return };
        let column_in_cell = (dot_x % 2) as usize;
        let row_in_cell = (dot_y % 4) as usize;
        const BRAILLE_BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        self.dot_bits[cell] |= BRAILLE_BITS[column_in_cell][row_in_cell];
        self.cell_colors[cell] = Some(ansi_color);
    }

    /// Bresenham line between two dots; a dotted line skips every other pair of dots.
    fn draw_line(&mut self, from: (i64, i64), to: (i64, i64), ansi_color: &'static str, dotted: bool) {
        let (mut dot_x, mut dot_y) = from;
        let step_x = if to.0 >= from.0 { 1 } else { -1 };
        let step_y = if to.1 >= from.1 { 1 } else { -1 };
        let delta_x = (to.0 - from.0).abs();
        let delta_y = -(to.1 - from.1).abs();
        let mut error = delta_x + delta_y;
        let mut step_count = 0_u64;
        loop {
            if !dotted || step_count % 4 < 2 {
                self.set_dot(dot_x, dot_y, ansi_color);
            }
            if (dot_x, dot_y) == to {
                break;
            }
            let doubled_error = 2 * error;
            if doubled_error >= delta_y {
                error += delta_y;
                dot_x += step_x;
            }
            if doubled_error <= delta_x {
                error += delta_x;
                dot_y += step_y;
            }
            step_count += 1;
        }
    }

    /// Places a marker unless the cell already has one; returns whether it was placed.
    fn place_marker(&mut self, dot: (i64, i64), symbol: char, ansi_color: &'static str) -> bool {
        let Some(cell) = self.cell_index(dot.0, dot.1) else { return false };
        if self.markers[cell].is_some() {
            return false;
        }
        self.markers[cell] = Some((symbol, ansi_color));
        true
    }

    fn render_row(&self, row: usize, use_color: bool) -> String {
        let mut line = String::new();
        let mut active_color: Option<&str> = None;
        for column in 0..self.columns {
            let cell = row * self.columns + column;
            let (symbol, cell_color) = match self.markers[cell] {
                Some((symbol, ansi_color)) => (symbol, Some(ansi_color)),
                None if self.dot_bits[cell] == 0 => (' ', None),
                None => (
                    char::from_u32(0x2800 + u32::from(self.dot_bits[cell])).unwrap_or(' '),
                    self.cell_colors[cell],
                ),
            };
            if use_color && cell_color != active_color && symbol != ' ' {
                if active_color.is_some() {
                    line.push_str(ANSI_RESET);
                }
                if let Some(ansi_color) = cell_color {
                    line.push_str(ansi_color);
                }
                active_color = cell_color;
            }
            line.push(symbol);
        }
        if use_color && active_color.is_some() {
            line.push_str(ANSI_RESET);
        }
        line
    }
}

/// Maps latitude / longitude to canvas dots: equirectangular, with longitude shrunk by the
/// cosine of the middle latitude so meters east and north are the same length on screen.
struct MapProjection {
    min_east: f64,
    max_north: f64,
    dots_per_unit: f64,
    offset_x: f64,
    offset_y: f64,
    longitude_scale: f64,
    /// False when every coordinate is the same spot (no scale to show).
    has_extent: bool,
}

impl MapProjection {
    fn project(&self, geo_coordinate: (f64, f64)) -> (i64, i64) {
        let east = geo_coordinate.1 * self.longitude_scale;
        let dot_x = self.offset_x + (east - self.min_east) * self.dots_per_unit;
        let dot_y = self.offset_y + (self.max_north - geo_coordinate.0) * self.dots_per_unit;
        (dot_x.round() as i64, dot_y.round() as i64)
    }
}

/// Projection that fits every coordinate in `canvas_columns` × at most `max_canvas_rows`
/// cells, and the number of rows the map actually needs.
fn fit_projection(geo_coordinates: &[(f64, f64)], canvas_columns: usize, max_canvas_rows: usize) -> (MapProjection, usize) {
    let min_latitude = geo_coordinates.iter().map(|coordinate| coordinate.0).fold(f64::INFINITY, f64::min);
    let max_latitude = geo_coordinates.iter().map(|coordinate| coordinate.0).fold(f64::NEG_INFINITY, f64::max);
    let longitude_scale = ((min_latitude + max_latitude) / 2.0).to_radians().cos().max(0.01);
    let min_east = geo_coordinates.iter().map(|coordinate| coordinate.1 * longitude_scale).fold(f64::INFINITY, f64::min);
    let max_east = geo_coordinates.iter().map(|coordinate| coordinate.1 * longitude_scale).fold(f64::NEG_INFINITY, f64::max);
    let span_east = max_east - min_east;
    let span_north = max_latitude - min_latitude;
    let usable_dot_width = (canvas_columns * 2).saturating_sub(1).max(1) as f64;
    let usable_dot_height = (max_canvas_rows * 4).saturating_sub(1).max(1) as f64;

    let dots_per_unit = match (span_east > 0.0, span_north > 0.0) {
        (true, true) => (usable_dot_width / span_east).min(usable_dot_height / span_north),
        (true, false) => usable_dot_width / span_east,
        (false, true) => usable_dot_height / span_north,
        (false, false) => 1.0,
    };
    let used_dot_height = span_north * dots_per_unit;
    let canvas_rows = ((used_dot_height + 1.0) / 4.0).ceil().clamp(1.0, max_canvas_rows.max(1) as f64) as usize;
    let used_dot_width = span_east * dots_per_unit;
    let projection = MapProjection {
        min_east,
        max_north: max_latitude,
        dots_per_unit,
        offset_x: ((canvas_columns * 2) as f64 - 1.0 - used_dot_width) / 2.0,
        offset_y: ((canvas_rows * 4) as f64 - 1.0 - used_dot_height) / 2.0,
        longitude_scale,
        has_extent: span_east > 0.0 || span_north > 0.0,
    };
    (projection, canvas_rows)
}

/// A round scale-bar length (1, 2 or 5 × 10ⁿ meters) of at most `max_meters`.
fn round_scale_meters(max_meters: f64) -> f64 {
    if max_meters <= 0.0 || !max_meters.is_finite() {
        return 0.0;
    }
    let magnitude = 10_f64.powf(max_meters.log10().floor());
    [5.0, 2.0, 1.0]
        .iter()
        .map(|factor| factor * magnitude)
        .find(|candidate| *candidate <= max_meters)
        .unwrap_or(magnitude)
}

fn format_meters(meters: f64) -> String {
    if meters >= 10_000.0 || (meters >= 1000.0 && (meters / 1000.0).fract() == 0.0) {
        format!("{:.0} km", meters / 1000.0)
    } else if meters >= 1000.0 {
        format!("{:.1} km", meters / 1000.0)
    } else {
        format!("{meters:.0} m")
    }
}

fn paint(text: &str, ansi_color: &str, use_color: bool) -> String {
    if use_color {
        format!("{ansi_color}{text}{ANSI_RESET}")
    } else {
        text.to_string()
    }
}

/// One edge's run of dots from its start node through its bends to its end node, or `None`
/// when an end node is missing from the results or has no position.
fn edge_geo_line(edge: &PlotEdge, nodes: &BTreeMap<i64, PlotNode>) -> Option<Vec<(f64, f64)>> {
    let start = nodes.get(&edge.start_node)?.geo_coordinate?;
    let end = nodes.get(&edge.end_node)?.geo_coordinate?;
    let mut line = vec![start];
    line.extend(edge.bend_points());
    line.push(end);
    Some(line)
}

/// Length of an edge: its stored distance, or the straight line between its end nodes.
fn edge_length_meters(edge: &PlotEdge, nodes: &BTreeMap<i64, PlotNode>) -> f64 {
    edge.distance_meters().unwrap_or_else(|| {
        edge_geo_line(edge, nodes)
            .map(|line| line.windows(2).map(|pair| haversine(pair[0], pair[1])).sum())
            .unwrap_or(0.0)
    })
}

/// A marker on the map and its legend line.
struct MarkerEntry {
    symbol: char,
    ansi_color: &'static str,
    description: String,
    shares_cell: bool,
}

/// Draws the query graph: a framed Braille map, scale bar, edge legend, marker legend and one
/// step list per path. Returns an explanation instead when nothing in the results has a
/// position.
pub fn render_query_graph(query_graph: &QueryGraph, options: &PlotOptions) -> String {
    let use_color = options.use_color;
    let canvas_columns = options.canvas_columns.max(10);
    let max_canvas_rows = options.max_canvas_rows.max(3);
    let mut output = String::new();

    let drawable_edges: Vec<(&PlotEdge, Vec<(f64, f64)>)> = query_graph
        .edges
        .values()
        .filter_map(|edge| edge_geo_line(edge, &query_graph.nodes).map(|line| (edge, line)))
        .collect();
    let skipped_edge_count = query_graph.edges.len() - drawable_edges.len();

    let mut geo_coordinates: Vec<(f64, f64)> =
        query_graph.nodes.values().filter_map(|node| node.geo_coordinate).collect();
    geo_coordinates.extend(drawable_edges.iter().flat_map(|(_, line)| line.iter().copied()));
    geo_coordinates.extend(query_graph.points.iter().map(|point| point.geo_coordinate));
    geo_coordinates.retain(|coordinate| coordinate.0.is_finite() && coordinate.1.is_finite());

    let _ = writeln!(
        output,
        "{} rows · {} nodes · {} relationships · {} paths",
        query_graph.row_count,
        query_graph.nodes.len(),
        query_graph.edges.len(),
        query_graph.paths.len()
    );
    if geo_coordinates.is_empty() {
        output.push_str(
            "Nothing to draw: no node, relationship or lat/lon column in the results has a position.\n\
             Return paths, nodes or relationships with their end nodes, for example\n  \
             MATCH walk = shortestPath((from:POI {name: '…'})-[:SNAPPED_TO|PATH_TO*..80]-(to:POI {name: '…'})) RETURN walk\n",
        );
        return output;
    }

    let (projection, canvas_rows) = fit_projection(&geo_coordinates, canvas_columns, max_canvas_rows);
    let mut canvas = BrailleCanvas::new(canvas_columns, canvas_rows);

    // Edges on a returned path are drawn last, so their color wins shared cells.
    let path_edge_ids: std::collections::HashSet<i64> =
        query_graph.paths.iter().flat_map(|path| path.edge_ids.iter().copied()).collect();
    let mut draw_order: Vec<&(&PlotEdge, Vec<(f64, f64)>)> = drawable_edges.iter().collect();
    draw_order.sort_by_key(|(edge, _)| (path_edge_ids.contains(&edge.edge_id), edge.relationship_type == "SNAPPED_TO"));
    let mut legend_totals: Vec<(EdgeStyle, usize, f64)> = Vec::new();
    // With paths in the results, every other edge is context (e.g. the whole network from a
    // second statement) and is drawn in gray so the paths stand out.
    let has_paths = !path_edge_ids.is_empty();
    for (edge, line) in &draw_order {
        let mut style = edge_style(edge);
        if has_paths && !path_edge_ids.contains(&edge.edge_id) {
            style.legend_label = "other edges (context)".into();
            style.ansi_color = CONTEXT_COLOR;
        }
        for pair in line.windows(2) {
            canvas.draw_line(projection.project(pair[0]), projection.project(pair[1]), style.ansi_color, style.dotted);
        }
        let length_meters = edge_length_meters(edge, &query_graph.nodes);
        match legend_totals.iter_mut().find(|(known_style, _, _)| known_style.legend_label == style.legend_label) {
            Some((_, edge_count, total_meters)) => {
                *edge_count += 1;
                *total_meters += length_meters;
            }
            None => legend_totals.push((style, 1, length_meters)),
        }
    }
    // Nodes no drawn edge reaches still show as a dot.
    let mut nodes_on_edges = std::collections::HashSet::new();
    for (edge, _) in &drawable_edges {
        nodes_on_edges.insert(edge.start_node);
        nodes_on_edges.insert(edge.end_node);
    }
    for node in query_graph.nodes.values() {
        if let (Some(geo_coordinate), false) = (node.geo_coordinate, nodes_on_edges.contains(&node.node_id)) {
            let (dot_x, dot_y) = projection.project(geo_coordinate);
            canvas.set_dot(dot_x, dot_y, "\x1b[37m");
        }
    }

    // Markers: path ends first, then every other POI, then lat/lon rows.
    let mut marker_symbols = MARKER_SYMBOLS.chars();
    let mut marker_entries: Vec<MarkerEntry> = Vec::new();
    let mut node_markers: HashMap<i64, char> = HashMap::new();
    let mut path_end_ids: Vec<i64> = Vec::new();
    for path in &query_graph.paths {
        for end_id in [path.node_ids.first(), path.node_ids.last()].into_iter().flatten() {
            if !path_end_ids.contains(end_id) {
                path_end_ids.push(*end_id);
            }
        }
    }
    let poi_ids = query_graph.nodes.values().filter(|node| node.is_poi()).map(|node| node.node_id);
    let marked_node_ids: Vec<i64> = path_end_ids
        .iter()
        .copied()
        .chain(poi_ids.filter(|node_id| !path_end_ids.contains(node_id)))
        .collect();
    for node_id in marked_node_ids {
        let Some(node) = query_graph.nodes.get(&node_id) else { continue };
        let Some(geo_coordinate) = node.geo_coordinate else { continue };
        let symbol = marker_symbols.next().unwrap_or(OVERFLOW_MARKER);
        let marker_color = if path_end_ids.contains(&node_id) { PATH_END_COLOR } else { MARKER_COLOR };
        let placed = canvas.place_marker(projection.project(geo_coordinate), symbol, marker_color);
        node_markers.insert(node_id, symbol);
        let description = match node.category() {
            Some(category) if !category.is_empty() => format!("{} ({category})", node.display_name()),
            _ => node.display_name(),
        };
        marker_entries.push(MarkerEntry { symbol, ansi_color: marker_color, description, shares_cell: !placed });
    }
    for point in &query_graph.points {
        let symbol = marker_symbols.next().unwrap_or(OVERFLOW_MARKER);
        let placed = canvas.place_marker(projection.project(point.geo_coordinate), symbol, MARKER_COLOR);
        marker_entries.push(MarkerEntry {
            symbol,
            ansi_color: MARKER_COLOR,
            description: format!("{} (row {})", point.label, point.row_number),
            shares_cell: !placed,
        });
    }

    // Frame with a north arrow, then the scale bar under it.
    let north_label = " N↑ ";
    let top_fill = canvas_columns.saturating_sub(north_label.chars().count() + 1);
    let _ = writeln!(output, "┌{}{}─┐", "─".repeat(top_fill), paint(north_label, ANSI_BOLD, use_color));
    for row in 0..canvas.rows {
        let _ = writeln!(output, "│{}│", canvas.render_row(row, use_color));
    }
    let _ = writeln!(output, "└{}┘", "─".repeat(canvas_columns));

    // Projected units are degrees of latitude (longitude already shrunk), ~111.32 km each.
    let meters_per_column = 2.0 * METERS_PER_DEGREE_LATITUDE / projection.dots_per_unit;
    let scale_meters = round_scale_meters(meters_per_column * (canvas_columns as f64 / 4.0));
    if projection.has_extent && scale_meters > 0.0 {
        let bar_columns = ((scale_meters / meters_per_column).round() as usize).clamp(1, canvas_columns);
        let _ = writeln!(output, " ├{}┤ {}", "─".repeat(bar_columns.saturating_sub(2)), format_meters(scale_meters));
    }

    // Edge legend, longest total first.
    if !legend_totals.is_empty() {
        legend_totals.sort_by(|left, right| right.2.total_cmp(&left.2));
        let label_width = legend_totals.iter().map(|(style, _, _)| style.legend_label.chars().count()).max().unwrap_or(0);
        output.push('\n');
        for (style, edge_count, total_meters) in &legend_totals {
            let sample = if style.dotted { "⠒ ⠒" } else { "━━━" };
            let plural = if *edge_count == 1 { "" } else { "s" };
            let _ = writeln!(
                output,
                "  {} {:label_width$}  {edge_count:>5} segment{plural:1}  {:>8}",
                paint(sample, style.ansi_color, use_color),
                style.legend_label,
                format_meters(*total_meters),
            );
        }
    }
    if skipped_edge_count > 0 {
        let _ = writeln!(
            output,
            "  {skipped_edge_count} relationships not drawn: an end node is not in the results (RETURN the path, or the nodes with the relationship)."
        );
    }

    if !marker_entries.is_empty() {
        output.push('\n');
        for entry in &marker_entries {
            let same_spot = if entry.shares_cell { "  (same spot as another marker)" } else { "" };
            let _ = writeln!(
                output,
                "  {} {}{same_spot}",
                paint(&entry.symbol.to_string(), entry.ansi_color, use_color),
                entry.description
            );
        }
    }

    for path in &query_graph.paths {
        output.push('\n');
        output.push_str(&describe_path(path, query_graph, &node_markers, use_color));
    }
    if query_graph.ignored_lines > 0 {
        let _ = writeln!(output, "\n{} input lines were not JSON rows and were skipped.", query_graph.ignored_lines);
    }
    output
}

/// One path as text: its total, then its stops with consecutive edges of one kind merged,
/// e.g. `1 Shrine ─POI connector 16 m→ ● ─road 296 m→ ● ─POI connector 16 m→ 2 Bath`.
fn describe_path(path: &PlotPath, query_graph: &QueryGraph, node_markers: &HashMap<i64, char>, use_color: bool) -> String {
    let path_edges: Vec<&PlotEdge> = path.edge_ids.iter().filter_map(|edge_id| query_graph.edges.get(edge_id)).collect();
    let total_meters: f64 = path_edges.iter().map(|edge| edge_length_meters(edge, &query_graph.nodes)).sum();
    let mut description = String::new();
    let _ = writeln!(
        description,
        "{} · {} segments · {}",
        paint(&format!("row {} `{}`", path.row_number, path.column), ANSI_BOLD, use_color),
        path.edge_ids.len(),
        format_meters(total_meters)
    );

    let stop_label = |node_id: i64| -> String {
        let Some(node) = query_graph.nodes.get(&node_id) else { return format!("#{node_id}") };
        match node_markers.get(&node_id) {
            Some(symbol) => format!("{} {}", paint(&symbol.to_string(), MARKER_COLOR, use_color), node.display_name()),
            None => node.display_name(),
        }
    };

    let mut text = format!("  {}", stop_label(path.node_ids[0]));
    let mut group: Option<(EdgeStyle, usize, f64, bool)> = None;
    let flush_group = |text: &mut String, group: &mut Option<(EdgeStyle, usize, f64, bool)>| {
        if let Some((style, edge_count, meters, against_lift)) = group.take() {
            let count_note = if edge_count > 1 { format!(" ×{edge_count}") } else { String::new() };
            let direction_note = if against_lift { " (downhill against the lift!)" } else { "" };
            let label = format!("─{} {}{count_note}{direction_note}→", style.legend_label, format_meters(meters));
            let _ = write!(text, " {}", paint(&label, style.ansi_color, use_color));
        }
    };
    for (step, edge_id) in path.edge_ids.iter().enumerate() {
        let next_node_id = path.node_ids[step + 1];
        if let Some(edge) = query_graph.edges.get(edge_id) {
            let style = edge_style(edge);
            let meters = edge_length_meters(edge, &query_graph.nodes);
            let against_lift = style.one_way && edge.start_node == next_node_id;
            match &mut group {
                Some((group_style, edge_count, group_meters, group_against))
                    if group_style.legend_label == style.legend_label && *group_against == against_lift =>
                {
                    *edge_count += 1;
                    *group_meters += meters;
                }
                _ => {
                    flush_group(&mut text, &mut group);
                    group = Some((style, 1, meters, against_lift));
                }
            }
        }
        let is_last = step + 1 == path.edge_ids.len();
        let is_named_stop = query_graph.nodes.get(&next_node_id).is_some_and(PlotNode::is_poi);
        if is_last || is_named_stop {
            flush_group(&mut text, &mut group);
            let _ = write!(text, " {}", stop_label(next_node_id));
        }
    }
    description.push_str(&text);
    description.push('\n');
    description
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node_json(node_id: i64, label: &str, name: &str, latitude: f64, longitude: f64) -> String {
        format!(
            r#"{{"kind":"node","id":{node_id},"labels":["{label}"],"properties":{{"name":"{name}","lat":{latitude},"lon":{longitude},"category":"shrine"}}}}"#
        )
    }

    fn edge_json(edge_id: i64, relationship_type: &str, start_node: i64, end_node: i64, extra: &str) -> String {
        format!(
            r#"{{"kind":"relationship","id":{edge_id},"type":"{relationship_type}","start_node":{start_node},"end_node":{end_node},"properties":{{{extra}}}}}"#
        )
    }

    fn sample_walk() -> String {
        let elements = [
            node_json(1, "POI", "Shrine", 35.7217, 139.9776),
            edge_json(10, "SNAPPED_TO", 1, 2, r#""distance_m":16.0"#),
            node_json(2, "Junction", "j_2", 35.7215, 139.9776),
            edge_json(11, "PATH_TO", 2, 3, r#""distance_m":150.0,"path_type":"road","mid":[35.7210,139.9772]"#),
            node_json(3, "Junction", "j_3", 35.7205, 139.9770),
            edge_json(12, "PATH_TO", 3, 4, r#""distance_m":146.0,"path_type":"road""#),
            node_json(4, "Junction", "j_4", 35.7199, 139.9768),
            edge_json(13, "SNAPPED_TO", 5, 4, r#""distance_m":16.0"#),
            node_json(5, "POI", "Bath", 35.7197, 139.9767),
        ];
        format!(r#"{{"walk":[{}],"meters":328.0}}"#, elements.join(","))
    }

    #[test]
    fn collects_path_nodes_and_edges_from_jsonl() {
        let query_graph = collect_query_graph(&format!("{}\n\nnot json\n", sample_walk()));
        assert_eq!(query_graph.row_count, 1);
        assert_eq!(query_graph.ignored_lines, 1);
        assert_eq!(query_graph.nodes.len(), 5);
        assert_eq!(query_graph.edges.len(), 4);
        assert_eq!(query_graph.paths.len(), 1);
        assert_eq!(query_graph.paths[0].node_ids, vec![1, 2, 3, 4, 5]);
        assert_eq!(query_graph.paths[0].edge_ids, vec![10, 11, 12, 13]);
        assert_eq!(query_graph.edges[&11].bend_points(), vec![(35.7210, 139.9772)]);
    }

    #[test]
    fn plain_lists_are_not_paths_and_lat_lon_rows_are_points() {
        let query_graph = collect_query_graph(
            r#"{"names":["a","b","c"],"first_aid":"poi_6","lat":42.8778,"lon":140.6645,"on_runs":["beginner"]}"#,
        );
        assert!(query_graph.paths.is_empty());
        assert_eq!(query_graph.points.len(), 1);
        assert_eq!(query_graph.points[0].label, "poi_6");
        assert!(!query_graph.is_empty());
    }

    #[test]
    fn renders_map_legend_and_merged_path_steps() {
        let query_graph = collect_query_graph(&sample_walk());
        let rendered = render_query_graph(&query_graph, &PlotOptions { canvas_columns: 40, max_canvas_rows: 12, use_color: false });
        assert!(rendered.contains("1 rows · 5 nodes · 4 relationships · 1 paths"));
        assert!(rendered.contains("N↑"));
        assert!(rendered.chars().any(|symbol| ('\u{2801}'..='\u{28FF}').contains(&symbol)), "{rendered}");
        assert!(rendered.contains("road"));
        assert!(rendered.contains("1 Shrine (shrine)"));
        assert!(rendered.contains("2 Bath (shrine)"));
        assert!(
            rendered.contains("1 Shrine ─POI connector 16 m→ ─road 296 m ×2→ ─POI connector 16 m→ 2 Bath"),
            "{rendered}"
        );
        assert!(rendered.contains("4 segments · 328 m"));
        assert!(!rendered.contains('\x1b'));
    }

    #[test]
    fn colored_output_resets_every_line() {
        let query_graph = collect_query_graph(&sample_walk());
        let rendered = render_query_graph(&query_graph, &PlotOptions { canvas_columns: 30, max_canvas_rows: 8, use_color: true });
        for line in rendered.lines().filter(|line| line.contains('\x1b')) {
            let last_escape = line.rfind('\x1b').expect("line has an escape");
            assert!(line[last_escape..].starts_with(ANSI_RESET), "color left on: {line:?}");
        }
    }

    #[test]
    fn edges_off_the_path_are_gray_context() {
        let context_row = format!(
            r#"{{"a":{},"r":{},"b":{}}}"#,
            node_json(6, "Junction", "j_6", 35.7230, 139.9790),
            edge_json(30, "PATH_TO", 6, 2, r#""distance_m":200.0,"path_type":"road""#),
            node_json(2, "Junction", "j_2", 35.7215, 139.9776),
        );
        let query_graph = collect_query_graph(&format!("{}\n{context_row}\n", sample_walk()));
        assert_eq!(query_graph.row_count, 2);
        let rendered = render_query_graph(&query_graph, &PlotOptions { canvas_columns: 40, max_canvas_rows: 12, use_color: true });
        assert!(rendered.contains(&format!("{CONTEXT_COLOR}━━━{ANSI_RESET} other edges (context)")), "{rendered}");
        assert!(rendered.contains("road 296 m ×2"), "{rendered}");
    }

    #[test]
    fn edges_without_end_nodes_are_reported_not_drawn() {
        let row = format!(r#"{{"r":{}}}"#, edge_json(7, "SKI_RUN", 1, 2, r#""difficulty":"expert""#));
        let rendered = render_query_graph(&collect_query_graph(&row), &PlotOptions::default());
        assert!(rendered.contains("Nothing to draw"), "{rendered}");
    }

    #[test]
    fn lift_ridden_backwards_is_flagged() {
        let elements = [
            node_json(1, "POI", "Summit", 42.87, 140.66),
            edge_json(20, "LIFT_TO", 2, 1, r#""distance_m":900.0"#),
            node_json(2, "POI", "Base", 42.86, 140.67),
        ];
        let row = format!(r#"{{"ride":[{}]}}"#, elements.join(","));
        let rendered = render_query_graph(&collect_query_graph(&row), &PlotOptions::default());
        assert!(rendered.contains("lift (uphill) 900 m (downhill against the lift!)"), "{rendered}");
    }

    #[test]
    fn scale_bar_lengths_are_round() {
        assert_eq!(round_scale_meters(730.0), 500.0);
        assert_eq!(round_scale_meters(199.0), 100.0);
        assert_eq!(round_scale_meters(2600.0), 2000.0);
        assert_eq!(format_meters(1758.0), "1.8 km");
        assert_eq!(format_meters(2000.0), "2 km");
        assert_eq!(format_meters(328.4), "328 m");
    }

    #[test]
    fn braille_dots_combine_in_one_cell() {
        let mut canvas = BrailleCanvas::new(1, 1);
        canvas.set_dot(0, 0, "");
        canvas.set_dot(1, 3, "");
        assert_eq!(canvas.render_row(0, false), "\u{2881}");
    }
}
