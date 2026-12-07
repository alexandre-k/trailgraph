//! TrailGraph HTTP server binary entrypoint.
//!
//! Environment:
//! - `PORT` (default 3000)
//! - `DATA_DIR` (default `.`)
//! - `VLM_URL` / `VLM_ENDPOINT`, `VLM_MODEL`, `VLM_API_KEY`, `VLM_FIXTURE_PATH`
//! - `CORS_ORIGINS` optional comma-separated allowed origins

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
