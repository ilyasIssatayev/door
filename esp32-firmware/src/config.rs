#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Diagnostic,
    Door,
}

pub struct Config {
    pub mode: Mode,
    pub ssid: &'static str,
    pub password: &'static str,
    pub backend_url: &'static str,
    pub device_token: &'static str,
    pub intercom_number: &'static str,
}

impl Config {
    pub fn load() -> anyhow::Result<Self> {
        let mode = match option_env!("FIRMWARE_MODE").unwrap_or("diagnostic") {
            "diagnostic" => Mode::Diagnostic,
            "door" => Mode::Door,
            _ => anyhow::bail!("FIRMWARE_MODE must be diagnostic or door"),
        };
        let config = Self {
            mode,
            ssid: option_env!("WIFI_SSID").unwrap_or(""),
            password: option_env!("WIFI_PASS").unwrap_or(""),
            backend_url: option_env!("BACKEND_URL").unwrap_or(""),
            device_token: option_env!("DEVICE_TOKEN").unwrap_or(""),
            intercom_number: option_env!("INTERCOM_NUMBER").unwrap_or(""),
        };
        if mode == Mode::Door {
            anyhow::ensure!(!config.ssid.is_empty(), "Set WIFI_SSID for door mode");
            anyhow::ensure!(
                !config.backend_url.is_empty(),
                "Set BACKEND_URL for door mode"
            );
            anyhow::ensure!(
                !config.device_token.is_empty(),
                "Set DEVICE_TOKEN for door mode"
            );
            anyhow::ensure!(
                config.intercom_number.chars().any(|c| c.is_ascii_digit()),
                "Set INTERCOM_NUMBER for door mode"
            );
        }
        Ok(config)
    }
}
