#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Diagnostic,
    Door,
    /// Temporary: opens for every caller, with no caller or backend check.
    Open,
}

/// A Wi-Fi network to join; an empty SSID means not configured.
pub struct WifiNetwork {
    pub ssid: &'static str,
    pub password: &'static str,
}

pub struct Config {
    pub mode: Mode,
    /// Primary first, then the fallback.
    pub wifi: [WifiNetwork; 2],
    pub backend_url: &'static str,
    pub device_token: &'static str,
    pub intercom_number: &'static str,
    /// Azure Table SAS URL for the ESP32logs table; empty disables table logging.
    pub table_link: &'static str,
}

impl Config {
    pub fn load() -> anyhow::Result<Self> {
        let mode = match option_env!("FIRMWARE_MODE").unwrap_or("diagnostic") {
            "diagnostic" => Mode::Diagnostic,
            "door" => Mode::Door,
            "open" => Mode::Open,
            _ => anyhow::bail!("FIRMWARE_MODE must be diagnostic, door or open"),
        };
        let config = Self {
            mode,
            wifi: [
                WifiNetwork {
                    ssid: option_env!("WIFI_SSID").unwrap_or(""),
                    password: option_env!("WIFI_PASS").unwrap_or(""),
                },
                WifiNetwork {
                    ssid: option_env!("WIFI_SSID_2").unwrap_or(""),
                    password: option_env!("WIFI_PASS_2").unwrap_or(""),
                },
            ],
            backend_url: option_env!("BACKEND_URL").unwrap_or(""),
            device_token: option_env!("DEVICE_TOKEN").unwrap_or(""),
            intercom_number: option_env!("INTERCOM_NUMBER").unwrap_or(""),
            table_link: option_env!("TABLE_LINK").unwrap_or(""),
        };
        if mode == Mode::Door {
            anyhow::ensure!(!config.wifi[0].ssid.is_empty(), "Set WIFI_SSID for door mode");
            anyhow::ensure!(
                !config.backend_url.is_empty(),
                "Set BACKEND_URL for door mode"
            );
            anyhow::ensure!(
                !config.device_token.is_empty(),
                "Set DEVICE_TOKEN for door mode"
            );
            anyhow::ensure!(
                config.any_caller() || config.intercom_number.chars().any(|c| c.is_ascii_digit()),
                "Set INTERCOM_NUMBER for door mode (a number, or * for any caller)"
            );
        }
        Ok(config)
    }

    /// `INTERCOM_NUMBER=*`: door mode accepts any caller that shows a caller ID.
    /// The backend arm check still decides whether the door opens.
    pub fn any_caller(&self) -> bool {
        self.intercom_number.trim() == "*"
    }

    /// Whether door mode should consider this caller at all.
    pub fn accepts_caller(&self, caller: &str) -> bool {
        if self.any_caller() {
            caller.chars().any(|c| c.is_ascii_digit())
        } else {
            crate::gsm::same_number(caller, self.intercom_number)
        }
    }
}
