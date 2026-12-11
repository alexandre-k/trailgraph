//! Map photos carried inside a `.rl` file.
//!
//! A live server keeps each map's photo under `$DATA_DIR/maps/` and the browser-storage site
//! keeps it in IndexedDB, so the graph database itself holds no image. A `.rl` file handed to
//! someone else must carry them, so every exported `.rl` gets one `:MapImage` node per photo:
//!
//! ```text
//! (:MapImage {image_of: "map-1", role: "photo", mime: "image/jpeg", byte_count: 123456, data_base64: "…"})
//! ```
//!
//! `role` is `photo` (the image the map is drawn on, `image_path` on a server) or `original`
//! (a rectified map's original photo, `original_image_path`). RelateDB stores no byte arrays,
//! so the bytes travel as standard base64 text. The node has no `scn` or `map_id`, so the
//! queries that gather a map's nodes (share bundles, routing, deletes) never see it.

use super::database_export::{export_database_bundle, path_text, unique_scratch_suffix, ScratchFiles};
use super::types_and_helpers::{query_to_row_maps, row_i64, row_string, str_param, to_error_string, GraphResult};
use base64::Engine;
use relate::{Database, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// `role` of the image a map is drawn on.
pub const MAP_IMAGE_ROLE_PHOTO: &str = "photo";
/// `role` of a rectified map's original photo.
pub const MAP_IMAGE_ROLE_ORIGINAL: &str = "original";

/// One photo of one map, as written to or read from a `.rl` file.
#[derive(Clone, Debug, PartialEq)]
pub struct MapImage {
    /// `:MapRecord` id of the map the photo belongs to.
    pub map_id: String,
    /// `MAP_IMAGE_ROLE_PHOTO` or `MAP_IMAGE_ROLE_ORIGINAL`.
    pub role: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// MIME type of stored image bytes, from their signature (JPEG when unknown).
pub fn image_mime_from_bytes(image_bytes: &[u8]) -> &'static str {
    if image_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if image_bytes.len() >= 12 && &image_bytes[0..4] == b"RIFF" && &image_bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

/// Add `images` to `database` as `:MapImage` nodes. Empty images are skipped.
pub fn write_map_images(database: &Database, images: &[MapImage]) -> GraphResult<()> {
    let mut connection = database.connect().map_err(to_error_string)?;
    for image in images.iter().filter(|image| !image.bytes.is_empty()) {
        let mut params = BTreeMap::new();
        params.insert("image_of".into(), str_param(&image.map_id));
        params.insert("role".into(), str_param(&image.role));
        params.insert("mime".into(), str_param(&image.mime));
        params.insert("byte_count".into(), Value::Int(image.bytes.len() as i64));
        params.insert(
            "data_base64".into(),
            str_param(&base64::engine::general_purpose::STANDARD.encode(&image.bytes)),
        );
        connection
            .query_with_params(
                "CREATE (:MapImage {image_of: $image_of, role: $role, mime: $mime, byte_count: $byte_count, \
                 data_base64: $data_base64})",
                params,
            )
            .map_err(to_error_string)?;
    }
    Ok(())
}

/// Every `:MapImage` of `database`, keyed by `(map id, role)`. Unreadable ones are skipped.
pub fn read_map_images(database: &Database) -> GraphResult<HashMap<(String, String), MapImage>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (image:MapImage) RETURN image.image_of AS image_of, image.role AS role, image.mime AS mime, \
         image.byte_count AS byte_count, image.data_base64 AS data_base64",
        &BTreeMap::new(),
    )?;
    let mut images = HashMap::new();
    for row in &rows {
        let (Some(map_id), Some(encoded)) = (row_string(row, "image_of"), row_string(row, "data_base64")) else {
            continue;
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) else {
            continue;
        };
        if bytes.is_empty() || row_i64(row, "byte_count").is_some_and(|count| count != bytes.len() as i64) {
            continue;
        }
        let role = row_string(row, "role").unwrap_or_else(|| MAP_IMAGE_ROLE_PHOTO.to_string());
        let mime = row_string(row, "mime")
            .filter(|mime| mime.starts_with("image/"))
            .unwrap_or_else(|| image_mime_from_bytes(&bytes).to_string());
        images.insert((map_id.clone(), role.clone()), MapImage { map_id, role, mime, bytes });
    }
    Ok(images)
}

/// `(mime, base64 text)` of one photo of `map_id` (`role`), as stored, without decoding it: the
/// browser-site import hands it on as is, so a large photo is never held twice.
pub fn read_map_image_base64(connection: &mut relate::Connection, map_id: &str, role: &str) -> GraphResult<Option<(String, String)>> {
    let mut params = BTreeMap::new();
    params.insert("image_of".into(), str_param(map_id));
    params.insert("role".into(), str_param(role));
    let rows = query_to_row_maps(
        connection,
        "MATCH (image:MapImage {image_of: $image_of, role: $role}) RETURN image.mime AS mime, image.data_base64 AS data_base64",
        &params,
    )?;
    Ok(rows.first().and_then(|row| {
        let encoded = row_string(row, "data_base64").filter(|encoded| !encoded.trim().is_empty())?;
        let mime = row_string(row, "mime").filter(|mime| mime.starts_with("image/")).unwrap_or_else(|| "image/jpeg".to_string());
        Some((mime, encoded))
    }))
}

/// `(map id, image_path, original_image_path)` of every `:MapRecord`, paths relative to `$DATA_DIR`.
pub fn map_image_paths(database: &Database) -> GraphResult<Vec<(String, Option<String>, Option<String>)>> {
    let mut connection = database.connect().map_err(to_error_string)?;
    let rows = query_to_row_maps(
        &mut connection,
        "MATCH (map:MapRecord) RETURN map.id AS id, map.image_path AS image_path, \
         map.original_image_path AS original_image_path",
        &BTreeMap::new(),
    )?;
    let non_empty = |text: Option<String>| text.filter(|path| !path.trim().is_empty());
    Ok(rows
        .iter()
        .filter_map(|row| {
            let map_id = row_string(row, "id").filter(|id| !id.trim().is_empty())?;
            Some((map_id, non_empty(row_string(row, "image_path")), non_empty(row_string(row, "original_image_path"))))
        })
        .collect())
}

/// A copy of the `.rl` bundle `bundle_bytes` with `images` added as `:MapImage` nodes, as a
/// clean self-contained bundle. Scratch files go under `scratch_dir` and are removed.
pub fn add_map_images_to_bundle(bundle_bytes: &[u8], images: &[MapImage], scratch_dir: &Path) -> GraphResult<Vec<u8>> {
    if images.iter().all(|image| image.bytes.is_empty()) {
        return Ok(bundle_bytes.to_vec());
    }
    let work_dir = scratch_dir.join(format!("images-{}", unique_scratch_suffix()));
    std::fs::create_dir_all(&work_dir).map_err(|error| format!("create export scratch dir: {error}"))?;
    let _scratch_files = ScratchFiles { paths: vec![work_dir.clone()] };
    let database_file = work_dir.join("with-images.rl");
    std::fs::write(&database_file, bundle_bytes).map_err(|error| format!("write database copy: {error}"))?;
    let database = Database::open(path_text(&database_file)?).map_err(to_error_string)?;
    write_map_images(&database, images)?;
    let bytes = export_database_bundle(&database, &database_file, &work_dir.join("export"))?;
    drop(database);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_test_dir(label: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!("trailgraph-{label}-{}", unique_scratch_suffix()));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn photos_added_to_a_bundle_come_back_byte_for_byte() {
        let test_dir = unique_test_dir("map-images");
        let source_file = test_dir.join("source.rl");
        let source = Database::open(source_file.to_str().unwrap()).unwrap();
        source.connect().unwrap().query("CREATE (:MapRecord {id: 'map-1', image_path: 'maps/map-1.jpg'})").unwrap();
        let bundle = export_database_bundle(&source, &source_file, &test_dir.join("export")).unwrap();
        assert_eq!(map_image_paths(&source).unwrap(), vec![("map-1".to_string(), Some("maps/map-1.jpg".to_string()), None)]);

        // A few MB, like a real photo, with every byte value.
        let photo_bytes: Vec<u8> = (0..3_000_000u32).map(|index| (index.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let original_bytes = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let images = vec![
            MapImage { map_id: "map-1".into(), role: MAP_IMAGE_ROLE_PHOTO.into(), mime: "image/jpeg".into(), bytes: photo_bytes.clone() },
            MapImage { map_id: "map-1".into(), role: MAP_IMAGE_ROLE_ORIGINAL.into(), mime: "image/png".into(), bytes: original_bytes.clone() },
        ];
        let with_images = add_map_images_to_bundle(&bundle, &images, &test_dir.join("scratch")).unwrap();
        assert_eq!(std::fs::read_dir(test_dir.join("scratch")).unwrap().count(), 0, "scratch files removed");

        let reopened_file = test_dir.join("reopened.rl");
        std::fs::write(&reopened_file, &with_images).unwrap();
        let reopened = Database::open_ephemeral(reopened_file.to_str().unwrap()).unwrap();
        let read_back = read_map_images(&reopened).unwrap();
        assert_eq!(read_back.len(), 2);
        assert_eq!(read_back[&("map-1".to_string(), MAP_IMAGE_ROLE_PHOTO.to_string())].bytes, photo_bytes);
        let original = &read_back[&("map-1".to_string(), MAP_IMAGE_ROLE_ORIGINAL.to_string())];
        assert_eq!((original.mime.as_str(), &original.bytes), ("image/png", &original_bytes));
        drop(reopened);
        drop(source);
        let _ = std::fs::remove_dir_all(&test_dir);
    }

    #[test]
    fn mime_follows_the_image_signature() {
        assert_eq!(image_mime_from_bytes(b"\x89PNG\r\n\x1a\n...."), "image/png");
        assert_eq!(image_mime_from_bytes(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(image_mime_from_bytes(b"\xff\xd8\xff\xe0"), "image/jpeg");
    }
}
