use embedded_svc::http::client::Client;
use esp_idf_svc::http::client::{Configuration, EspHttpConnection};
use std::time::Duration;

#[derive(serde::Deserialize)]
struct AwaitOpenResponse {
    open: bool,
}

pub struct Backend {
    url: String,
    auth_header: String,
}

impl Backend {
    pub fn new(base_url: &str, device_token: &str) -> Self {
        Self {
            url: format!("{}/device/awaitOpen", base_url.trim_end_matches('/')),
            auth_header: format!("Bearer {device_token}"),
        }
    }

    /// Blocks up to ~30 s while the backend waits for a client to arm the door.
    ///
    /// Always goes first for the shared HTTPS slot, waiting for it if a
    /// background request is using it, so background requests never make a
    /// door check wait out their own timeout.
    pub fn await_open(&self) -> anyhow::Result<bool> {
        let _slot = crate::net::lock();
        let conn = EspHttpConnection::new(&Configuration {
            timeout: Some(Duration::from_secs(40)),
            crt_bundle_attach: Some(esp_idf_svc::sys::esp_crt_bundle_attach),
            ..Default::default()
        })?;
        let mut client = Client::wrap(conn);

        let headers = [
            ("Authorization", self.auth_header.as_str()),
            ("Content-Length", "0"),
        ];
        let mut response = client.post(&self.url, &headers)?.submit()?;
        anyhow::ensure!(
            response.status() == 200,
            "backend returned HTTP {}",
            response.status()
        );

        let mut body = Vec::new();
        let mut buf = [0u8; 64];
        loop {
            let n = response.read(&mut buf)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        Ok(serde_json::from_slice::<AwaitOpenResponse>(&body)?.open)
    }
}
