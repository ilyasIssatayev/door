# door-app

Vue 3 + Vite PWA, installable to a phone's home screen. "Open Door" calls the
backend's `POST /openDoor`, which arms the door for 15 s; the app shows a
countdown during which the intercom call will be accepted.

```bash
npm install
cp .env.example .env   # VITE_API_BASE_URL = backend URL
npm run dev
```

Serve the built `dist/` over HTTPS (e.g. Azure Static Web Apps). PWA install
and service workers require it. Add that origin to the backend's
`CORS_ALLOWED_ORIGINS`.

## Auth is pluggable

`src/auth/index.ts` defines an `AuthProvider` (`headers()`, `onUnauthorized()`).
The default `localTokenAuth` is a placeholder that asks for a bearer token on
401 and keeps it in `localStorage`. To integrate real sign-in (MSAL / Entra ID,
etc.), implement `AuthProvider` and call `setAuthProvider(...)` in `main.ts`.
