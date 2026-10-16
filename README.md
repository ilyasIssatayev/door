# door

Remote door opener built around a building intercom that calls a phone number.

```
 phone (PWA) ──POST /openDoor──▶ backend (Azure) ◀──long-poll /device/awaitOpen── ESP32 + SIM7600 ◀──call── intercom
                                  arms for 15 s       (waits ≤30 s while ringing)     answers + DTMF "1*"
```

- A client arms the door; the arm is valid for **15 s**.
- When the intercom calls, the ESP32 asks the backend while the call keeps
  ringing. It opens if armed (now, or within the next **30 s**), otherwise it
  declines. Opening consumes the arm.
- Only the configured intercom number is considered; other callers are
  rejected. Any failure fails closed.

| Folder | What |
|---|---|
| [`esp32-firmware/`](esp32-firmware/README.md) | Rust (esp-idf): SIM7600 call handling, Wi-Fi, backend long-poll |
| [`backend/`](backend/README.md) | Rust (axum): arm/await-open API, pluggable client auth, Docker for Azure |
| [`app/`](app/README.md) | Vue 3 PWA with pluggable auth provider |

Client identity/auth is intentionally a placeholder on both backend
(`ClientAuthenticator`) and app (`AuthProvider`), to be replaced by the
integrator.
