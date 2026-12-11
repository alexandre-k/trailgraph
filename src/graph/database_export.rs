//! Whole-database export: a consistent copy of the live `trailgraph.rl` bundle.
//!
//! The server keeps `trailgraph.rl` open for writing, so the file cannot be handed out as-is
//! (a commit may be appending to its embedded WAL) and `Database::clone` refuses a writer-held
//! bundle. The export therefore checkpoints any pending commits, copies the bundle's bytes into a
//! scratch file, and clones that copy read-only into a fresh bundle with an empty WAL. The clone
//! replays whatever WAL the copy holds, so the result opens on any device as a normal `.rl` file.

use super::types_and_helpers::{to_error_string, GraphResult};
use relate::{CloneOptions, Database};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static EXPORT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Removes the scratch files of one export or import, whatever way it ends.
pub(super) struct ScratchFiles {
    pub(super) paths: Vec<PathBuf>,
}

impl Drop for ScratchFiles {
    fn drop(&mut self) {
        for path in &self.paths {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// `{process}-{nanoseconds}-{sequence}`: a file name part no other export or import uses.
pub(super) fn unique_scratch_suffix() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0),
        EXPORT_SEQUENCE.fetch_add(1, Ordering::Relaxed),
    )
}

pub(super) fn path_text(path: &Path) -> GraphResult<&str> {
    path.to_str()
        .ok_or_else(|| format!("database path is not valid UTF-8: {}", path.display()))
}

/// Bytes of a self-contained `.rl` bundle holding everything committed to `database`, which is
/// open on `database_file`. Scratch files go to `scratch_dir` and are removed before returning.
pub fn export_database_bundle(
    database: &Database,
    database_file: &Path,
    scratch_dir: &Path,
) -> GraphResult<Vec<u8>> {
    database.checkpoint_if_pending().map_err(to_error_string)?;
    std::fs::create_dir_all(scratch_dir)
        .map_err(|error| format!("create export scratch dir: {error}"))?;

    let unique_suffix = unique_scratch_suffix();
    let copied_bundle = scratch_dir.join(format!("export-copy-{unique_suffix}.rl"));
    let clean_bundle = scratch_dir.join(format!("export-{unique_suffix}.rl"));
    let _scratch_files = ScratchFiles {
        paths: vec![copied_bundle.clone(), clean_bundle.clone()],
    };

    std::fs::copy(database_file, &copied_bundle)
        .map_err(|error| format!("copy {}: {error}", database_file.display()))?;
    Database::clone(
        path_text(&copied_bundle)?,
        path_text(&clean_bundle)?,
        CloneOptions::default(),
    )
    .map_err(|error| format!("publish database copy: {error}"))?;
    std::fs::read(&clean_bundle).map_err(|error| format!("read database copy: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::types_and_helpers::{query_to_row_maps, row_i64};
    use std::collections::BTreeMap;

    fn unique_test_dir(label: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "trailgraph-{label}-{}-{}",
            std::process::id(),
            EXPORT_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn count_maps(database: &Database) -> i64 {
        let mut connection = database.connect().unwrap();
        let rows = query_to_row_maps(
            &mut connection,
            "MATCH (map:Map) RETURN count(map) AS total",
            &BTreeMap::new(),
        )
        .unwrap();
        rows.first().and_then(|row| row_i64(row, "total")).unwrap_or(0)
    }

    #[test]
    fn exported_bundle_opens_with_every_commit_while_the_source_stays_open() {
        let test_dir = unique_test_dir("database-export");
        let database_file = test_dir.join("trailgraph.rl");
        let database = Database::open(database_file.to_str().unwrap()).unwrap();
        let mut connection = database.connect().unwrap();
        connection.query("CREATE (:Map {id: 'first'})").unwrap();
        database.checkpoint().unwrap();
        // Left in the WAL on purpose: the export must still carry it.
        connection.query("CREATE (:Map {id: 'second'})").unwrap();

        let scratch_dir = test_dir.join("scratch");
        let exported_bytes = export_database_bundle(&database, &database_file, &scratch_dir).unwrap();
        assert!(!exported_bytes.is_empty());
        assert_eq!(std::fs::read_dir(&scratch_dir).unwrap().count(), 0, "scratch files removed");

        let restored_file = test_dir.join("restored.rl");
        std::fs::write(&restored_file, &exported_bytes).unwrap();
        let restored = Database::open(restored_file.to_str().unwrap()).unwrap();
        assert_eq!(count_maps(&restored), 2);

        // The live database keeps working after the export.
        connection.query("CREATE (:Map {id: 'third'})").unwrap();
        assert_eq!(count_maps(&database), 3);

        drop(restored);
        drop(connection);
        drop(database);
        let _ = std::fs::remove_dir_all(&test_dir);
    }
}
