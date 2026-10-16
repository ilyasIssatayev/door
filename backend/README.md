# door-backend

Decides whether the ESP32 should open the door when the intercom calls.

## Flow

1. A client calls `POST /openDoor`, which arms the door for **15 s**.
2. When the intercom calls the ESP32, the ESP32 long-polls `POST /device/awaitOpen`:
   - armed within the last 15 s → `{"open": true}` immediately;
   - otherwise the request waits up to **30 s** for a client to arm it, then
     returns `{"open": false}`.
3. Answering `open: true` disarms the door, so each arm opens it at most once.

## API

| Method | Path | Auth | Response |
|---|---|---|---|
| POST | `/openDoor` | client (`ClientAuthenticator`) | `{"armedUntilMs": <unix ms>}` / 401 |
| POST | `/device/awaitOpen` | `Authorization: Bearer $DEVICE_TOKEN` | `{"open": bool}` / 401 |
| GET | `/healthz` | none | `ok` |

## Configuration

| Env var | Required | Description |
|---|---|---|
| `DEVICE_TOKEN` | yes | Shared secret the ESP32 sends as a bearer token |
| `CLIENT_TOKENS` | yes (default auth) | `name:token,name2:token2` for the placeholder `StaticTokenAuth` |
| `CORS_ALLOWED_ORIGINS` | for the PWA | Comma-separated origins, e.g. `https://door.example.com` |
| `PORT` | no | Defaults to `8080` |

Keep these in Azure secrets / Key Vault references, never in the repo.

## Client authentication is pluggable

`src/auth.rs` defines:

```rust
#[async_trait]
pub trait ClientAuthenticator: Send + Sync {
    async fn authenticate(&self, headers: &HeaderMap) -> Option<Principal>;
}
```

`StaticTokenAuth` is a placeholder. To integrate a real identity provider
(Entra ID JWT validation, sessions, etc.), implement the trait and replace the
one line in `main.rs` that constructs `client_auth`. `Principal.id` is written
to the audit log on every open request.

## Deploying on Azure

State is **in memory**, so run exactly **one replica** (Container Apps:
`min-replicas = max-replicas = 1`; App Service: one instance, no scale-out).
A restart only loses a pending 15 s arm window. The 30 s long-poll fits
within both platforms' ingress timeouts.

```bash
docker build -t door-backend .
```

## Local dev

```bash
CLIENT_TOKENS=me:dev-token DEVICE_TOKEN=dev-device CORS_ALLOWED_ORIGINS=http://localhost:5173 cargo run
cargo test
```
