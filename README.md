# traefik-test-api

A minimal Rust HTTP server built with [axum](https://github.com/tokio-rs/axum), designed to sit behind Traefik and help you explore both Rust and the performance envelope of your reverse proxy.

## Endpoints

| Method | Path | Purpose |
|--------|------|---------|
| GET | `/health` | Health check — returns uptime & request count |
| GET | `/echo/:message` | Echo back a path parameter (near-zero work) |
| POST | `/echo` | Echo back a JSON body `{"message": "..."}` |
| GET | `/delay?ms=500` | Sleep for *n* ms then respond (max 30 s) |
| GET | `/payload/:size_kb` | Return a response body of ~*n* KiB (max 10 MiB) |
| GET | `/stats` | Cumulative request count & avg req/s |
| GET | `/status/:code` | Return an arbitrary HTTP status code |

## Running locally

```bash
# Build and run (debug)
cargo run

# Or in release mode for realistic perf numbers
cargo run --release

# Override bind address
BIND_ADDR=127.0.0.1:8080 cargo run --release
```

## Running with Docker

```bash
docker compose up --build -d
```

Edit the Traefik labels in `docker-compose.yml` to match your setup (router rule, entrypoint, TLS config, network).

## Load testing ideas

Once the API is running behind Traefik, try hammering it with
[`hey`](https://github.com/rakyll/hey), [`wrk`](https://github.com/wg/wrk),
or [`oha`](https://github.com/hatoo/oha):

```bash
# Sustained small-request throughput (find Traefik's req/s ceiling)
hey -z 30s -c 200 https://testapi.mcgaunn.com/echo/ping

# Large response bodies (stress buffering / memory)
hey -z 30s -c 50 https://testapi.mcgaunn.com/payload/512

# Slow backends (test timeout / retry behaviour)
hey -z 30s -c 100 https://testapi.mcgaunn.com/delay?ms=2000

# Mixed status codes (see how Traefik error pages react)
hey -z 10s -c 20 https://testapi.mcgaunn.com/status/503
```

After a run, hit `/stats` to see what the backend actually processed vs. what the client sent — the delta tells you what Traefik dropped or rejected.

## Rust learning notes

Things worth exploring in the source:

- **`Arc<AppState>` with `AtomicU64`** — shared mutable state without a `Mutex`. Atomics are lock-free and perfect for simple counters.
- **Axum extractors** (`Path`, `Query`, `State`, `Json`) — the type system drives how request data is parsed. Change a type and the compiler tells you what broke.
- **`tokio::time::sleep`** — cooperative async; the runtime can serve other requests while this one sleeps.
- **`impl IntoResponse`** — axum's trait for anything that can become an HTTP response. The `status_code` handler returns a tuple of `(StatusCode, String)` which axum converts automatically.
- **The release profile** in `Cargo.toml` — `lto = true` and `codegen-units = 1` produce a smaller, faster binary at the cost of slower compilation.
