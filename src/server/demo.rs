//! Demo mode (`trailgraph --demo` or `TRAILGRAPH_DEMO=1`): a TrailGraph anyone can try with one
//! command, with no vision model and no LAN server.
//!
//! - The store starts with the three maps of [`DEMO_DATABASE_FILE`] (a park, a ski resort and a
//!   town, scanned with a VLM), imported once when the store has no map yet. Routing, Smart
//!   Search, the Cypher drawer and OSM review work on them at once.
//! - Without `DATA_DIR` the store is [`DEMO_DATA_DIR`], so a demo never mixes with your own
//!   `./trailgraph.rl`.
//! - Without `VLM_URL` / `VLM_ENDPOINT` no vision model is called (`plan::disable_built_in_vlm_url`):
//!   new scans trace paths with computer vision on this machine and say that no labels were read.
//!   Set `VLM_URL` (and `VLM_API_KEY`) to read labels as usual.

use super::{import_database_bytes, AppState};
use crate::graph;
use axum::body::{to_bytes, Bytes};
use serde_json::Value as JsonValue;
use std::path::{Path, PathBuf};

/// The `.rl` file whose maps a demo starts with (relative to the working directory, as in the
/// repository and in the container image's `/app`).
pub const DEMO_DATABASE_FILE: &str = "demo/trailgraph-20261211-1333.rl";
/// Data directory of a demo when `DATA_DIR` is not set.
pub const DEMO_DATA_DIR: &str = "demo-data";
/// Largest import reply read back for the start-up summary.
const IMPORT_REPLY_LIMIT_BYTES: usize = 4 * 1024 * 1024;

/// True when the command line has `--demo` or `TRAILGRAPH_DEMO` is `1`, `true`, `yes` or `on`.
pub fn demo_mode_requested(arguments: impl IntoIterator<Item = String>, env_value: Option<&str>) -> bool {
    arguments.into_iter().any(|argument| argument == "--demo") || env_flag_enabled(env_value)
}

fn env_flag_enabled(value: Option<&str>) -> bool {
    matches!(
        value.map(|text| text.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// The `.rl` file to seed from: `TRAILGRAPH_DEMO_FILE` when set, else [`DEMO_DATABASE_FILE`].
pub fn demo_database_path(env_value: Option<&str>) -> PathBuf {
    env_value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEMO_DATABASE_FILE))
}

/// What [`seed_demo_maps`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum DemoSeed {
    /// The store already had maps; nothing was imported.
    StoreHadMaps(usize),
    /// The demo maps were imported (count of maps in the file).
    Imported(usize),
}

/// Import the maps of `demo_file` when the store has no map yet. A store with maps is left
/// as it is, so restarting a demo keeps what you scanned. `on_import_start` runs just before an
/// import (to say it may take a while).
pub async fn seed_demo_maps(
    app_state: &AppState,
    demo_file: &Path,
    on_import_start: impl FnOnce(),
) -> Result<DemoSeed, String> {
    let database = app_state.database.clone();
    let existing = tokio::task::spawn_blocking(move || graph::list_map_records(&database))
        .await
        .map_err(|error| format!("list maps: {error}"))?
        .map_err(|error| format!("list maps: {error}"))?;
    if !existing.is_empty() {
        return Ok(DemoSeed::StoreHadMaps(existing.len()));
    }
    let file_bytes = tokio::fs::read(demo_file)
        .await
        .map_err(|error| format!("read demo maps {}: {error}", demo_file.display()))?;
    on_import_start();
    let reply = import_database_bytes(app_state, Bytes::from(file_bytes)).await;
    let status = reply.status();
    let reply_bytes = to_bytes(reply.into_body(), IMPORT_REPLY_LIMIT_BYTES)
        .await
        .map_err(|error| format!("read import reply: {error}"))?;
    let reply_json: JsonValue = serde_json::from_slice(&reply_bytes).unwrap_or(JsonValue::Null);
    if !status.is_success() {
        let message = reply_json["error"].as_str().unwrap_or("import failed");
        return Err(format!("import demo maps {}: {message}", demo_file.display()));
    }
    Ok(DemoSeed::Imported(reply_json["totals"]["maps"].as_u64().unwrap_or(0) as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_mode_comes_from_the_flag_or_the_environment() {
        let arguments = |list: &[&str]| list.iter().map(|text| text.to_string()).collect::<Vec<_>>();
        assert!(demo_mode_requested(arguments(&["trailgraph", "--demo"]), None));
        assert!(!demo_mode_requested(arguments(&["trailgraph"]), None));
        assert!(!demo_mode_requested(arguments(&["trailgraph", "--demonstrate"]), None));
        for enabled in ["1", "true", " YES ", "on"] {
            assert!(demo_mode_requested(arguments(&["trailgraph"]), Some(enabled)), "{enabled}");
        }
        for disabled in ["", "0", "false", "off", "no"] {
            assert!(!demo_mode_requested(arguments(&["trailgraph"]), Some(disabled)), "{disabled}");
        }
    }

    #[test]
    fn demo_file_defaults_to_the_bundled_maps() {
        assert_eq!(demo_database_path(None), PathBuf::from(DEMO_DATABASE_FILE));
        assert_eq!(demo_database_path(Some("  ")), PathBuf::from(DEMO_DATABASE_FILE));
        assert_eq!(demo_database_path(Some("/data/mine.rl")), PathBuf::from("/data/mine.rl"));
    }
}
