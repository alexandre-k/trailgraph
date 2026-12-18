//! TrailGraph HTTP server binary entrypoint.
//!
//! Environment:
//! - `PORT` (default 3000)
//! - `BIND_ADDRESS` (default `0.0.0.0`; the Android app's embedded server uses `127.0.0.1`, so
//!   its RelateDB is reachable only from the app itself)
//! - `DATA_DIR` (default `.`)
//! - `VLM_URL` / `VLM_ENDPOINT` (full URL, `/v1` base or server root; `off` for none), or
//!   `VLM_PROVIDER` (`openrouter`, `openai`, `ollama`, `lmstudio`, `llamacpp`); `VLM_MODEL`,
//!   `VLM_API_KEY`, `VLM_FIXTURE_PATH`
//! - `CORS_ORIGINS` optional comma-separated allowed origins
//! - `TRAILGRAPH_MODE=browser`: the public web version. Maps are kept in each visitor's browser;
//!   the server opens no RelateDB and only serves the UI and a VLM proxy to `VLM_URL` that
//!   forwards the visitor's own bearer key (`BILLING_PORTAL_URL` says where to get one).
//!   See `trailgraph::server::browser_site`.
//! - `--demo` or `TRAILGRAPH_DEMO=1`: a demo that needs no vision model. The store (default
//!   `DATA_DIR` `demo-data`) starts with the maps of `demo/trailgraph-20261211-1333.rl`
//!   (`TRAILGRAPH_DEMO_FILE` to use another file), and without `VLM_URL` no VLM is called.
//!   See `trailgraph::server::demo`.
//! - `HTTPS_PORT` (e.g. 3443) also serves HTTPS, for phones on the LAN; the certificate is
//!   `TLS_CERT_PATH` + `TLS_KEY_PATH`, or a self-signed one in `$DATA_DIR/tls/` (extra
//!   names via `TLS_SAN`). See `trailgraph::https`.

use std::path::PathBuf;
use trailgraph::server::{browser_site, build_router, demo, AppState};

#[tokio::main]
async fn main() {
    if let Ok(provider) = std::env::var("VLM_PROVIDER") {
        if !provider.trim().is_empty() && trailgraph::plan::vlm_provider_url(&provider).is_none() {
            let known: Vec<&str> = trailgraph::plan::VLM_PROVIDER_URLS.iter().map(|(name, _)| *name).collect();
            eprintln!("VLM_PROVIDER={provider} is not one of {}: ignored", known.join(", "));
        }
    }
    let demo_mode = demo::demo_mode_requested(std::env::args(), std::env::var("TRAILGRAPH_DEMO").ok().as_deref());
    let data_dir = std::env::var("DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(if demo_mode { demo::DEMO_DATA_DIR } else { "." }));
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

    let browser_mode = browser_site::browser_mode_requested();
    if demo_mode && browser_mode {
        println!("Demo mode is for the server version: TRAILGRAPH_MODE=browser keeps maps in each browser, so no demo maps are loaded");
    }
    let router = if browser_mode {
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
        if demo_mode {
            start_demo(&app_state);
        }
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

/// Demo mode: no built-in VLM endpoint, and the demo maps in an empty store. The import runs
/// in the background (a few minutes the first time), so the page opens at once and the maps
/// appear in History when they are in.
fn start_demo(app_state: &AppState) {
    let vlm_configured = ["VLM_URL", "VLM_ENDPOINT", "VLM_PROVIDER", "VLM_FIXTURE_PATH"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|value| !value.trim().is_empty()));
    if vlm_configured {
        println!("Demo mode: scans use the configured vision model");
    } else {
        trailgraph::plan::disable_built_in_vlm_url();
        println!("Demo mode: no vision model configured, so new scans trace paths only (set VLM_URL to read labels)");
    }
    let demo_file = demo::demo_database_path(std::env::var("TRAILGRAPH_DEMO_FILE").ok().as_deref());
    let app_state = app_state.clone();
    tokio::spawn(async move {
        match demo::seed_demo_maps(&app_state, &demo_file, || {
            println!("Demo mode: loading the demo maps from {} (a few minutes the first time)", demo_file.display())
        })
        .await
        {
            Ok(demo::DemoSeed::Imported(map_count)) => println!("Demo mode: {map_count} demo maps loaded, open History"),
            Ok(demo::DemoSeed::StoreHadMaps(map_count)) => {
                println!("Demo mode: the store already has {map_count} maps, demo maps not loaded again")
            }
            Err(error) => eprintln!("Demo mode: {error}; starting with an empty store"),
        }
    });
}
