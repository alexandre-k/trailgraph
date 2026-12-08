//! TrailGraph HTTP server binary entrypoint.
//!
//! Environment:
//! - `PORT` (default 3000)
//! - `DATA_DIR` (default `.`)
//! - `VLM_URL` / `VLM_ENDPOINT`, `VLM_MODEL`, `VLM_API_KEY`, `VLM_FIXTURE_PATH`
//! - `CORS_ORIGINS` optional comma-separated allowed origins
//! - `HTTPS_PORT` (e.g. 3443) also serves HTTPS, for phones on the LAN; the certificate is
//!   `TLS_CERT_PATH` + `TLS_KEY_PATH`, or a self-signed one in `$DATA_DIR/tls/` (extra
//!   names via `TLS_SAN`). See `trailgraph::https`.

use std::path::PathBuf;
use trailgraph::server::{build_router, AppState};

#[tokio::main]
async fn main() {
    let data_dir = std::env::var("DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let static_dir = std::env::var("STATIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("web"));

    let app_state = AppState::open_with_dirs(data_dir.clone(), static_dir)
        .expect("initialize TrailGraph RelateDB state");
    let router = build_router(app_state);

    #[cfg(feature = "https")]
    if let Some(https_port) = std::env::var("HTTPS_PORT").ok().filter(|port| !port.trim().is_empty()) {
        let https_port: u16 = https_port.trim().parse().expect("HTTPS_PORT must be a port number");
        let certificate = trailgraph::https::load_or_create_certificate(&data_dir)
            .expect("prepare TLS certificate");
        if certificate.self_signed {
            println!(
                "TLS: self-signed certificate {} for {}",
                certificate.cert_path.display(),
                certificate.names.join(", ")
            );
        } else {
            println!("TLS: certificate {}", certificate.cert_path.display());
        }
        let lan_host = trailgraph::https::primary_lan_address()
            .map(|address| address.to_string())
            .unwrap_or_else(|| "localhost".to_string());
        println!("TrailGraph on https://{lan_host}:{https_port} (HTTPS)");
        let https_router = router.clone();
        tokio::spawn(async move {
            if let Err(error) = trailgraph::https::serve_https(https_router, https_port, &certificate).await {
                eprintln!("{error}");
                std::process::exit(1);
            }
        });
    }

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let listen_address = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&listen_address)
        .await
        .expect("bind TCP listener");
    println!(
        "TrailGraph on http://{listen_address} (data_dir={})",
        data_dir.display()
    );
    axum::serve(listener, router).await.unwrap();
}
