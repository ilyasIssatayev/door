mod auth;
mod door;
mod http;

use auth::{ClientAuthenticator, StaticTokenAuth};
use axum::http::HeaderValue;
use std::sync::Arc;

fn required_env(name: &str) -> anyhow::Result<String> {
    std::env::var(name).map_err(|_| anyhow::anyhow!("{name} must be set"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    // Swap this for your own ClientAuthenticator implementation.
    let client_auth: Arc<dyn ClientAuthenticator> = Arc::new(StaticTokenAuth::from_env()?);

    let cors_origins = std::env::var("CORS_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().parse::<HeaderValue>())
        .collect::<Result<Vec<_>, _>>()?;

    let state = http::AppState {
        latch: Arc::new(door::DoorLatch::new()),
        auth: client_auth,
        device_token: required_env("DEVICE_TOKEN")?.into(),
    };

    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await?;
    tracing::info!(%port, "listening");

    axum::serve(listener, http::router(state, cors_origins))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
