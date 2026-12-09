//! The one HTTP(S) client of the crate: reqwest, with rustls on the `ring` provider and the
//! Mozilla root store (`webpki-roots`).
//!
//! reqwest's `rustls-no-provider` build panics when a client is built without a TLS config and
//! no process-wide crypto provider is installed, and its `rustls` feature pulls aws-lc-rs, whose
//! C/CMake build the Android server cannot do. So every client starts from `client_builder()`,
//! which hands reqwest a finished `rustls::ClientConfig`: HTTPS works everywhere (Overpass, the
//! OSM API, a remote VLM) and nothing depends on a global provider.

use std::sync::Arc;

/// The TLS configuration every client uses.
fn tls_config() -> Result<rustls::ClientConfig, String> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // ring lacks post-quantum key exchange (hence the deprecation); classic X25519 is what the
    // services negotiate anyway, and ring avoids aws-lc-rs's C/CMake build on Android.
    #[allow(deprecated)]
    let crypto_provider = rustls::crypto::ring::default_provider();
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(crypto_provider))
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("TLS setup: {error}"))?
        .with_root_certificates(root_store)
        .with_no_client_auth())
}

/// A reqwest builder with the crate's TLS configuration; add timeouts and headers, then build.
pub fn client_builder() -> Result<reqwest::ClientBuilder, String> {
    Ok(reqwest::Client::builder().tls_backend_preconfigured(tls_config()?))
}

/// A client with reqwest's defaults otherwise (no timeouts): for tests and one-off calls.
pub fn default_client() -> Result<reqwest::Client, String> {
    client_builder()?
        .build()
        .map_err(|error| format!("build HTTP client: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_build_without_a_process_wide_crypto_provider() {
        assert!(rustls::crypto::CryptoProvider::get_default().is_none());
        default_client().expect("plain client");
        client_builder()
            .unwrap()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("client with a timeout");
    }
}
