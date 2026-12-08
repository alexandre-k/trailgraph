//! `https.rs` — optional HTTPS listener for testing on phones over the local network.
//!
//! Mobile browsers only expose geolocation and the async clipboard to secure contexts, so
//! the web app needs `https://` when opened from a phone at `http://<laptop-ip>:3000`.
//! Setting `HTTPS_PORT` makes the server listen on that port with TLS, next to the plain
//! HTTP port:
//!
//! - `TLS_CERT_PATH` + `TLS_KEY_PATH` (PEM) use an existing certificate (e.g. from mkcert).
//! - Otherwise a self-signed certificate is created in `$DATA_DIR/tls/` for `localhost`,
//!   `127.0.0.1`, the machine's host name, its primary LAN address and any `TLS_SAN`
//!   names (comma-separated). It is reused across restarts, so the phone's "proceed
//!   anyway" exception stays valid, and recreated when the set of names changes (for
//!   example on another Wi-Fi network).

use axum::Router;
use axum_server::tls_rustls::RustlsConfig;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};

/// Where the certificate came from and which names it covers.
pub struct TlsCertificate {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
    /// Subject alternative names (empty for a user-supplied certificate).
    pub names: Vec<String>,
    pub self_signed: bool,
}

/// The machine's primary LAN address: the source address the OS would use to reach an
/// outside host. `connect` on a UDP socket only selects a route; nothing is sent.
pub fn primary_lan_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // TEST-NET-1 (RFC 5737): never routed, so no traffic leaves even by mistake.
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_unspecified() && !address.is_loopback()).then_some(address)
}

fn host_name() -> Option<String> {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// Names the self-signed certificate must cover, sorted and de-duplicated.
pub fn certificate_names() -> Vec<String> {
    let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    if let Some(name) = host_name() {
        names.push(name.clone());
        if !name.contains('.') {
            names.push(format!("{name}.local"));
        }
    }
    if let Some(address) = primary_lan_address() {
        names.push(address.to_string());
    }
    if let Ok(extra) = std::env::var("TLS_SAN") {
        names.extend(extra.split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_string));
    }
    names.sort();
    names.dedup();
    names
}

/// The certificate to serve: `TLS_CERT_PATH`/`TLS_KEY_PATH` when both are set, otherwise
/// a self-signed one in `<data_dir>/tls/`, created or refreshed as needed.
pub fn load_or_create_certificate(data_dir: &Path) -> Result<TlsCertificate, String> {
    if let (Ok(cert_path), Ok(key_path)) = (std::env::var("TLS_CERT_PATH"), std::env::var("TLS_KEY_PATH")) {
        let (cert_path, key_path) = (PathBuf::from(cert_path), PathBuf::from(key_path));
        for path in [&cert_path, &key_path] {
            if !path.is_file() {
                return Err(format!("TLS file not found: {}", path.display()));
            }
        }
        return Ok(TlsCertificate {
            cert_path,
            key_path,
            names: Vec::new(),
            self_signed: false,
        });
    }

    let tls_dir = data_dir.join("tls");
    let cert_path = tls_dir.join("selfsigned-cert.pem");
    let key_path = tls_dir.join("selfsigned-key.pem");
    let names_path = tls_dir.join("selfsigned-names.txt");
    let names = certificate_names();
    let names_text = names.join("\n");
    let up_to_date = cert_path.is_file()
        && key_path.is_file()
        && std::fs::read_to_string(&names_path).is_ok_and(|stored| stored == names_text);
    if !up_to_date {
        std::fs::create_dir_all(&tls_dir).map_err(|error| format!("create {}: {error}", tls_dir.display()))?;
        let mut params = rcgen::CertificateParams::new(names.clone())
            .map_err(|error| format!("certificate names: {error}"))?;
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "TrailGraph local development");
        let key_pair = rcgen::KeyPair::generate().map_err(|error| format!("generate TLS key: {error}"))?;
        let certificate = params
            .self_signed(&key_pair)
            .map_err(|error| format!("self-sign certificate: {error}"))?;
        std::fs::write(&cert_path, certificate.pem()).map_err(|error| format!("write certificate: {error}"))?;
        write_private_file(&key_path, key_pair.serialize_pem().as_bytes())?;
        std::fs::write(&names_path, &names_text).map_err(|error| format!("write certificate names: {error}"))?;
    }
    Ok(TlsCertificate {
        cert_path,
        key_path,
        names,
        self_signed: true,
    })
}

fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|error| format!("write {}: {error}", path.display()))?;
        file.write_all(contents).map_err(|error| format!("write {}: {error}", path.display()))
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, contents).map_err(|error| format!("write {}: {error}", path.display()))
    }
}

/// Serve `router` over HTTPS on `0.0.0.0:<port>` until the process exits.
pub async fn serve_https(router: Router, port: u16, certificate: &TlsCertificate) -> Result<(), String> {
    // rustls needs one process-wide crypto provider; a second install is a harmless no-op.
    // ring lacks post-quantum key exchange (hence the deprecation), which is irrelevant for a
    // self-signed development certificate and avoids aws-lc-rs's C/CMake build.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tls_config = RustlsConfig::from_pem_file(&certificate.cert_path, &certificate.key_path)
        .await
        .map_err(|error| format!("load TLS certificate: {error}"))?;
    let address = SocketAddr::from(([0, 0, 0, 0], port));
    axum_server::bind_rustls(address, tls_config)
        .serve(router.into_make_service())
        .await
        .map_err(|error| format!("HTTPS server on {address}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_signed_certificate_is_created_once_and_reused() {
        let data_dir = std::env::temp_dir().join(format!("trailgraph-tls-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let first = load_or_create_certificate(&data_dir).expect("create certificate");
        assert!(first.self_signed);
        assert!(first.names.iter().any(|name| name == "localhost"));
        let pem = std::fs::read_to_string(&first.cert_path).unwrap();
        assert!(pem.starts_with("-----BEGIN CERTIFICATE-----"));
        let second = load_or_create_certificate(&data_dir).expect("reuse certificate");
        assert_eq!(std::fs::read_to_string(&second.cert_path).unwrap(), pem, "certificate reused");
        let _ = std::fs::remove_dir_all(&data_dir);
    }
}
