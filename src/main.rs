//! TrailGraph HTTP server binary entrypoint.
//!
//! Environment:
//! - `PORT` (default 3000)
//! - `BIND_ADDRESS` (default `0.0.0.0`; the Android app's embedded server uses `127.0.0.1`, so
//!   its RelateDB is reachable only from the app itself)
//! - `DATA_DIR` (default `.`)
//! - `VLM_URL` / `VLM_ENDPOINT`, `VLM_MODEL`, `VLM_API_KEY`, `VLM_FIXTURE_PATH`
//! - `CORS_ORIGINS` optional comma-separated allowed origins
//! - `TRAILGRAPH_MODE=browser`: the public web version. Maps are kept in each visitor's browser;
//!   the server opens no RelateDB and only serves the UI and a VLM proxy to `VLM_URL` that
//!   forwards the visitor's own bearer key (`BILLING_PORTAL_URL` says where to get one).
//!   See `trailgraph::server::browser_site`.
//! - `HTTPS_PORT` (e.g. 3443) also serves HTTPS, for phones on the LAN; the certificate is
//!   `TLS_CERT_PATH` + `TLS_KEY_PATH`, or a self-signed one in `$DATA_DIR/tls/` (extra
//!   names via `TLS_SAN`). See `trailgraph::https`.

use std::path::PathBuf;
use trailgraph::server::{browser_site, build_router, AppState};

#[tokio::main]
async fn main() {
    let data_dir = std::env::var("DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let static_dir = std::env::var("STATIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("web"));

    // Bind before opening RelateDB: a second copy (e.g. the Android app's embedded server
    // started again while the first still runs) exits here instead of opening the same
    // database file twice.
    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let bind_address = std::env::var("BIND_ADDRESS")
        .ok()
        .filter(|address| !address.trim().is_empty())
        .unwrap_or_else(|| "0.0.0.0".into());
    let listen_address = format!("{}:{port}", bind_address.trim());
    let listener = match tokio::net::TcpListener::bind(&listen_address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("bind {listen_address}: {error}");
            std::process::exit(2);
        }
    };

    let router = if browser_site::browser_mode_requested() {
        // Public web version: maps live in each visitor's browser, no RelateDB is opened.
        let site_config = browser_site::BrowserSiteConfig::from_env();
        println!(
            "TrailGraph browser-storage site (TRAILGRAPH_MODE=browser), VLM proxy {}",
            site_config.vlm_upstream_url.as_deref().unwrap_or("off")
        );
        browser_site::build_browser_router(site_config).expect("build browser-storage site")
    } else {
        let app_state = AppState::open_with_dirs(data_dir.clone(), static_dir)
            .expect("initialize TrailGraph RelateDB state");
        build_router(app_state)
    };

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

    println!(
        "TrailGraph on http://{listen_address} (data_dir={})",
        data_dir.display()
    );
    axum::serve(listener, router).await.unwrap();
}
