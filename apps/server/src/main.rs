use std::{net::SocketAddr, path::PathBuf};

use axum::{Router, http::StatusCode, routing::get};
use server::api;
#[cfg(not(feature = "e2e-fixture"))]
use server::api::DashboardAuthVerifier;
use tower_http::services::{ServeDir, ServeFile};

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:20127";

fn frontend_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/build")
}

pub fn app() -> Router {
    let frontend = frontend_directory();
    let static_files = ServeDir::new(&frontend)
        .precompressed_br()
        .precompressed_gzip()
        .not_found_service(get(not_found));
    let dashboard_refresh = ServeFile::new(frontend.join("dashboard/chat.html"));

    api_router()
        .route("/health", get(health))
        .route_service("/dashboard/chat", dashboard_refresh)
        .fallback_service(static_files)
}

fn api_router() -> Router {
    #[cfg(feature = "e2e-fixture")]
    {
        api::e2e_fixture_router()
    }
    #[cfg(not(feature = "e2e-fixture"))]
    {
        // Default production wiring has no configured dashboard credential and
        // no fixture responder. API requests therefore fail closed.
        api::router(DashboardAuthVerifier::unconfigured())
    }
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
    fn default_address_is_loopback_only() {
        let address: SocketAddr = DEFAULT_ADDRESS.parse().unwrap();
        assert!(address.ip().is_loopback());
        assert_eq!(address.port(), 20127);
    }
}
