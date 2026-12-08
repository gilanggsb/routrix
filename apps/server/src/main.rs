use std::{net::SocketAddr, path::PathBuf};

use axum::{Router, http::StatusCode, routing::get};
use tower_http::services::ServeDir;

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:20127";

fn frontend_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/build")
}

pub fn app() -> Router {
    let static_files = ServeDir::new(frontend_directory())
        .precompressed_br()
        .precompressed_gzip()
        .not_found_service(get(not_found));

    Router::new()
        .route("/health", get(health))
        .fallback_service(static_files)
}

async fn health() -> &'static str {
    "ok"
}

async fn not_found() -> (StatusCode, &'static str) {
    (StatusCode::NOT_FOUND, "not found")
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let address: SocketAddr = DEFAULT_ADDRESS.parse().expect("valid server address");
    let listener = tokio::net::TcpListener::bind(address).await?;

    println!("Routrix listening on http://{address}");
    axum::serve(listener, app()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_is_loopback_only() {
        let address: SocketAddr = DEFAULT_ADDRESS.parse().expect("valid server address");
        assert!(address.ip().is_loopback());
        assert_eq!(address.port(), 20127);
    }
}
