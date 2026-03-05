use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tower_http::trace::TraceLayer;
use tracing::info;

// ---------------------------------------------------------------------------
// Shared application state
// ---------------------------------------------------------------------------

/// Counters that persist for the lifetime of the process.
/// Useful for verifying that requests actually made it through Traefik.
struct AppState {
    request_count: AtomicU64,
    start_time: Instant,
}

// ---------------------------------------------------------------------------
// Request / response types
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    uptime_secs: f64,
    total_requests: u64,
}

#[derive(Serialize)]
struct EchoResponse {
    message: String,
    request_number: u64,
}

#[derive(Deserialize)]
struct EchoPayload {
    message: String,
}

#[derive(Deserialize)]
struct DelayParams {
    /// Delay in milliseconds (capped at 30 000).
    ms: Option<u64>,
}

#[derive(Serialize)]
struct DelayResponse {
    delayed_ms: u64,
    request_number: u64,
}

#[derive(Serialize)]
struct PayloadResponse {
    size_bytes: usize,
    request_number: u64,
    /// The generated payload — just random alphanumeric bytes.
    data: String,
}

#[derive(Serialize)]
struct StatsResponse {
    total_requests: u64,
    uptime_secs: f64,
    requests_per_second: f64,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /health — lightweight health-check for Traefik.
async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    let count = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    Json(HealthResponse {
        status: "ok",
        uptime_secs: state.start_time.elapsed().as_secs_f64(),
        total_requests: count,
    })
}

/// GET /echo/:message — minimal latency path, returns the path segment.
async fn echo_get(
    State(state): State<Arc<AppState>>,
    Path(message): Path<String>,
) -> Json<EchoResponse> {
    let n = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    Json(EchoResponse {
        message,
        request_number: n,
    })
}

/// POST /echo — accepts a JSON body and echoes it back.
async fn echo_post(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<EchoPayload>,
) -> Json<EchoResponse> {
    let n = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    Json(EchoResponse {
        message: payload.message,
        request_number: n,
    })
}

/// GET /delay?ms=500 — sleeps for the requested duration then responds.
/// Great for testing Traefik's timeout and buffering behaviour.
async fn delay(
    State(state): State<Arc<AppState>>,
    Query(params): Query<DelayParams>,
) -> Json<DelayResponse> {
    let ms = params.ms.unwrap_or(100).min(30_000);
    tokio::time::sleep(Duration::from_millis(ms)).await;
    let n = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    Json(DelayResponse {
        delayed_ms: ms,
        request_number: n,
    })
}

/// GET /payload/:size_kb — returns a response body of roughly `size_kb` KiB.
/// Useful for testing Traefik's buffering and throughput limits.
async fn payload(
    State(state): State<Arc<AppState>>,
    Path(size_kb): Path<usize>,
) -> Json<PayloadResponse> {
    let capped = size_kb.min(10_240); // cap at 10 MiB
    let byte_count = capped * 1024;

    let data: String = rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(byte_count)
        .map(char::from)
        .collect();

    let n = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    Json(PayloadResponse {
        size_bytes: byte_count,
        request_number: n,
        data,
    })
}

/// GET /stats — report cumulative request stats.
async fn stats(State(state): State<Arc<AppState>>) -> Json<StatsResponse> {
    let total = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    let uptime = state.start_time.elapsed().as_secs_f64();
    Json(StatsResponse {
        total_requests: total,
        uptime_secs: uptime,
        requests_per_second: if uptime > 0.0 {
            total as f64 / uptime
        } else {
            0.0
        },
    })
}

/// GET /status/:code — returns whatever HTTP status code you ask for.
/// Handy for testing Traefik error-page middleware / retry behaviour.
async fn status_code(Path(code): Path<u16>) -> impl IntoResponse {
    let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
    (status, format!("Responding with status {code}"))
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() {
    // Initialise tracing — honours RUST_LOG env var (default: info).
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "traefik_test_api=info,tower_http=info".into()),
        )
        .init();

    let state = Arc::new(AppState {
        request_count: AtomicU64::new(0),
        start_time: Instant::now(),
    });

    let app = Router::new()
        .route("/health", get(health))
        .route("/echo/{message}", get(echo_get))
        .route("/echo", post(echo_post))
        .route("/delay", get(delay))
        .route("/payload/{size_kb}", get(payload))
        .route("/stats", get(stats))
        .route("/status/{code}", get(status_code))
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .expect("failed to bind");

    info!("Listening on {bind_addr}");
    info!("Endpoints:");
    info!("  GET  /health             — health check");
    info!("  GET  /echo/:message      — echo path param");
    info!("  POST /echo               — echo JSON body");
    info!("  GET  /delay?ms=<n>       — artificial latency");
    info!("  GET  /payload/:size_kb   — large response body");
    info!("  GET  /stats              — cumulative request stats");
    info!("  GET  /status/:code       — return arbitrary HTTP status");

    axum::serve(listener, app).await.unwrap();
}
