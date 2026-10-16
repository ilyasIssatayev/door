use crate::auth::{self, ClientAuthenticator};
use crate::door::{DoorLatch, ARM_WINDOW, MAX_CALL_WAIT};
use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tower_http::cors::CorsLayer;

#[derive(Clone)]
pub struct AppState {
    pub latch: Arc<DoorLatch>,
    pub auth: Arc<dyn ClientAuthenticator>,
    pub device_token: Arc<str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenDoorResponse {
    armed_until_ms: u64,
}

#[derive(Serialize)]
struct AwaitOpenResponse {
    open: bool,
}

async fn open_door(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<OpenDoorResponse>, StatusCode> {
    let principal = state
        .auth
        .authenticate(&headers)
        .await
        .ok_or(StatusCode::UNAUTHORIZED)?;

    state.latch.arm();
    tracing::info!(principal = %principal.id, "door armed");

    let armed_until_ms = (SystemTime::now() + ARM_WINDOW)
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    Ok(Json(OpenDoorResponse { armed_until_ms }))
}

/// Long-poll used by the ESP32 while the intercom call is ringing.
async fn device_await_open(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<AwaitOpenResponse>, StatusCode> {
    let token = auth::bearer_token(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    if !auth::secrets_equal(token, &state.device_token) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let open = state.latch.await_open(MAX_CALL_WAIT).await;
    tracing::info!(open, "intercom call decision");
    Ok(Json(AwaitOpenResponse { open }))
}

pub fn router(state: AppState, cors_origins: Vec<HeaderValue>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(cors_origins)
        .allow_methods([Method::POST])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);

    Router::new()
        .route("/openDoor", post(open_door))
        .route("/device/awaitOpen", post(device_await_open))
        .route("/healthz", get(|| async { "ok" }))
        .layer(cors)
        .with_state(state)
}
