//! `vlm_cache.rs` — VLM replies kept on disk, so the same request is never paid for twice.
//!
//! The key is the SHA-256 of the endpoint URL and the exact request body (model, prompt, image
//! bytes, temperature, token budget), so a reply is reused only for the same image read the same
//! way by the same model. The API key is not part of it: it decides who pays, not what the model
//! answers. Only replies that parse as the JSON the prompts ask for are kept, so a cut-off or
//! garbled answer is asked again next time.
//!
//! One file per reply (`<key>.json` holding the reply text) under the cache directory. The server
//! keeps it in `$DATA_DIR/vlm-cache` (`VLM_CACHE_DIR` to move it, `VLM_CACHE=off` to switch it
//! off, see [`reply_cache_directory_from_env`]); a re-scan or **Refresh VLM** of the same photo
//! then costs no request. Delete the directory to forget every reply.

use ring::digest::{digest, SHA256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Directory name of the cache inside `$DATA_DIR`.
pub const VLM_CACHE_DIR_NAME: &str = "vlm-cache";

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Where the server keeps VLM replies: `None` when `VLM_CACHE` is `off` / `0` / `false` / `no`,
/// else `VLM_CACHE_DIR`, else `<data_dir>/vlm-cache`.
pub fn reply_cache_directory_from_env(data_dir: &Path) -> Option<PathBuf> {
    reply_cache_directory(
        data_dir,
        std::env::var("VLM_CACHE").ok().as_deref(),
        std::env::var("VLM_CACHE_DIR").ok().as_deref(),
    )
}

/// [`reply_cache_directory_from_env`] with the variables given.
pub fn reply_cache_directory(data_dir: &Path, cache_switch: Option<&str>, cache_dir: Option<&str>) -> Option<PathBuf> {
    let switched_off = cache_switch
        .map(|value| value.trim().to_ascii_lowercase())
        .is_some_and(|value| matches!(value.as_str(), "off" | "0" | "false" | "no"));
    if switched_off {
        return None;
    }
    Some(
        cache_dir
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join(VLM_CACHE_DIR_NAME)),
    )
}

/// Hex SHA-256 of the endpoint and the request body: the name of the reply's file.
pub fn reply_cache_key(endpoint: &str, request_body: &[u8]) -> String {
    let mut keyed = Vec::with_capacity(endpoint.len() + 1 + request_body.len());
    keyed.extend_from_slice(endpoint.as_bytes());
    keyed.push(b'\n');
    keyed.extend_from_slice(request_body);
    digest(&SHA256, &keyed)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn reply_path(directory: &Path, key: &str) -> PathBuf {
    directory.join(format!("{key}.json"))
}

/// The kept reply for `key`, if any. (Plain file I/O: replies are a few kilobytes.)
pub fn read_cached_reply(directory: &Path, key: &str) -> Option<String> {
    let bytes = std::fs::read(reply_path(directory, key)).ok()?;
    let text: String = serde_json::from_slice(&bytes).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

/// Keep `reply_text` for `key`. Written to a temporary file and renamed, so a reader never sees
/// half a reply. A failure only costs the next request, so it is logged, not returned.
pub fn store_cached_reply(directory: &Path, key: &str, reply_text: &str) {
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(directory)?;
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(".{key}.{}.{sequence}.tmp", std::process::id()));
        let encoded = serde_json::to_vec(reply_text).map_err(std::io::Error::other)?;
        std::fs::write(&temporary, encoded)?;
        std::fs::rename(&temporary, reply_path(directory, key))
    })();
    if let Err(error) = result {
        eprintln!("[vlm] could not keep the reply in {}: {error}", directory.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_directory_follows_the_environment() {
        let data_dir = Path::new("/data");
        assert_eq!(reply_cache_directory(data_dir, None, None), Some(PathBuf::from("/data/vlm-cache")));
        assert_eq!(reply_cache_directory(data_dir, Some("on"), Some(" /cache ")), Some(PathBuf::from("/cache")));
        for switched_off in ["off", "0", " FALSE ", "no"] {
            assert_eq!(reply_cache_directory(data_dir, Some(switched_off), Some("/cache")), None);
        }
    }

    #[test]
    fn key_depends_on_the_endpoint_and_every_byte_of_the_request() {
        let body = br#"{"model":"m","messages":[]}"#;
        let key = reply_cache_key("http://a/v1/chat/completions", body);
        assert_eq!(key.len(), 64);
        assert!(key.chars().all(|character| character.is_ascii_hexdigit()));
        assert_eq!(key, reply_cache_key("http://a/v1/chat/completions", body));
        assert_ne!(key, reply_cache_key("http://b/v1/chat/completions", body));
        assert_ne!(key, reply_cache_key("http://a/v1/chat/completions", br#"{"model":"n","messages":[]}"#));
    }

    #[test]
    fn stored_replies_come_back_unchanged() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("trailgraph_vlm_cache_test_{nanos}"));
        let key = reply_cache_key("http://a", b"body");
        assert_eq!(read_cached_reply(&directory, &key), None);
        let reply = "{\"pois\": [{\"name\": \"行田公園\"}]}\n";
        store_cached_reply(&directory, &key, reply);
        assert_eq!(read_cached_reply(&directory, &key).as_deref(), Some(reply));
        let leftovers: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
