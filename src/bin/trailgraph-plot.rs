//! `trailgraph-plot`: draws `relate query --mode jsonl` results as a map in the terminal.
//!
//! ```text
//! echo "MATCH walk = shortestPath((a:POI {name: '…'})-[:SNAPPED_TO|PATH_TO*..80]-(b:POI {name: '…'})) RETURN walk" \
//!   | relate query --database trailgraph.rl --read-only --mode jsonl | trailgraph-plot
//! ```
//!
//! Reads stdin (or the file named as the argument). See `trailgraph::terminal_plot`.

use std::io::{IsTerminal, Read};
use std::process::ExitCode;
use trailgraph::terminal_plot::{collect_query_graph, render_query_graph, PlotOptions};

const USAGE: &str = "\
Usage: relate query … --mode jsonl | trailgraph-plot [OPTIONS] [FILE]

Draws the paths, relationships, nodes and lat/lon rows of Cypher query results as a map:
edges colored by path type or ski run grade, POIs and path ends as numbered markers, and a
step list for every returned path. Reads FILE, or stdin when FILE is absent or `-`.

Options:
  --width N      Map width in terminal columns (default: terminal width)
  --height N     Largest map height in terminal rows (default: fits the terminal, at most 40)
  --color        Always use ANSI colors
  --no-color     Never use ANSI colors (also when NO_COLOR is set)
  -h, --help     Show this help";

struct CommandLine {
    input_path: Option<String>,
    width_columns: Option<usize>,
    height_rows: Option<usize>,
    color_choice: Option<bool>,
}

fn parse_command_line() -> Result<CommandLine, String> {
    let mut command_line = CommandLine { input_path: None, width_columns: None, height_rows: None, color_choice: None };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut size_value = |flag: &str| -> Result<usize, String> {
            let text = arguments.next().ok_or_else(|| format!("{flag} needs a number"))?;
            text.parse::<usize>().ok().filter(|size| *size > 0).ok_or_else(|| format!("{flag}: not a positive number: {text}"))
        };
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--width" => command_line.width_columns = Some(size_value("--width")?),
            "--height" => command_line.height_rows = Some(size_value("--height")?),
            "--color" => command_line.color_choice = Some(true),
            "--no-color" => command_line.color_choice = Some(false),
            "-" => command_line.input_path = None,
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            path if command_line.input_path.is_none() => command_line.input_path = Some(path.to_string()),
            extra => return Err(format!("unexpected argument {extra}")),
        }
    }
    Ok(command_line)
}

/// Terminal (columns, rows): `COLUMNS` / `LINES`, else `stty size` on the controlling terminal
/// (stdin is the query pipe, so it is asked about `/dev/tty`).
fn terminal_size() -> Option<(usize, usize)> {
    let from_environment = |name: &str| std::env::var(name).ok().and_then(|value| value.trim().parse::<usize>().ok());
    if let (Some(columns), Some(rows)) = (from_environment("COLUMNS"), from_environment("LINES")) {
        return Some((columns, rows));
    }
    let controlling_terminal = std::fs::File::open("/dev/tty").ok()?;
    let stty_output = std::process::Command::new("stty").arg("size").stdin(controlling_terminal).output().ok()?;
    let size_text = String::from_utf8(stty_output.stdout).ok()?;
    let mut sizes = size_text.split_whitespace().filter_map(|value| value.parse::<usize>().ok());
    let rows = sizes.next()?;
    let columns = sizes.next()?;
    (columns > 0 && rows > 0).then_some((columns, rows))
}

fn main() -> ExitCode {
    let command_line = match parse_command_line() {
        Ok(command_line) => command_line,
        Err(message) => {
            eprintln!("trailgraph-plot: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let mut jsonl_text = String::new();
    let read_result = match &command_line.input_path {
        Some(path) => std::fs::read_to_string(path).map(|text| jsonl_text = text),
        None => {
            if std::io::stdin().is_terminal() {
                eprintln!("trailgraph-plot: pipe `relate query … --mode jsonl` output in, or name a file.\n\n{USAGE}");
                return ExitCode::from(2);
            }
            std::io::stdin().read_to_string(&mut jsonl_text).map(|_| ())
        }
    };
    if let Err(error) = read_result {
        eprintln!("trailgraph-plot: cannot read input: {error}");
        return ExitCode::from(2);
    }

    let detected_size = terminal_size();
    // Two columns go to the frame; the header, frame, scale bar and a short legend need ~12 rows.
    let canvas_columns = command_line
        .width_columns
        .unwrap_or_else(|| detected_size.map(|(columns, _)| columns).unwrap_or(102))
        .saturating_sub(2)
        .clamp(10, 400);
    let max_canvas_rows = command_line
        .height_rows
        .unwrap_or_else(|| detected_size.map(|(_, rows)| rows.saturating_sub(12).clamp(10, 40)).unwrap_or(40));
    let use_color = command_line
        .color_choice
        .unwrap_or_else(|| std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal());

    let query_graph = collect_query_graph(&jsonl_text);
    let options = PlotOptions { canvas_columns, max_canvas_rows, use_color };
    print!("{}", render_query_graph(&query_graph, &options));
    if query_graph.is_empty() {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
