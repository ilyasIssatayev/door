use crate::config::WifiNetwork;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};

/// Tries per network before moving on to the next one.
const ATTEMPTS: u32 = 2;

pub fn connect<'d>(
    modem: Modem<'d>,
    sysloop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
    networks: &[WifiNetwork],
) -> anyhow::Result<BlockingWifi<EspWifi<'d>>> {
    let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, sysloop.clone(), Some(nvs))?, sysloop)?;
    wifi.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
    wifi.start()?;
    join(&mut wifi, networks)?;
    Ok(wifi)
}

pub fn ensure_connected(
    wifi: &mut BlockingWifi<EspWifi<'_>>,
    networks: &[WifiNetwork],
) -> anyhow::Result<()> {
    if !wifi.is_connected()? {
        log::warn!("wifi dropped, reconnecting");
        join(wifi, networks)?;
    }
    Ok(())
}

/// Join the first network that works, in order: the primary always gets the first try.
fn join(wifi: &mut BlockingWifi<EspWifi<'_>>, networks: &[WifiNetwork]) -> anyhow::Result<()> {
    let mut last_error = anyhow::anyhow!("No Wi-Fi network configured");
    for network in networks.iter().filter(|n| !n.ssid.is_empty()) {
        for attempt in 1..=ATTEMPTS {
            match try_network(wifi, network) {
                Ok(()) => {
                    log::info!("wifi connected: {}", network.ssid);
                    return Ok(());
                }
                Err(e) => {
                    log::warn!("wifi {} try {attempt}: {e:#}", network.ssid);
                    last_error = e;
                }
            }
        }
    }
    Err(last_error.context("no Wi-Fi network reachable"))
}

fn try_network(wifi: &mut BlockingWifi<EspWifi<'_>>, network: &WifiNetwork) -> anyhow::Result<()> {
    if wifi.is_connected()? {
        let _ = wifi.disconnect();
    }
    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: network
            .ssid
            .try_into()
            .map_err(|_| anyhow::anyhow!("Wi-Fi SSID too long"))?,
        password: network
            .password
            .try_into()
            .map_err(|_| anyhow::anyhow!("Wi-Fi password too long"))?,
        auth_method: if network.password.is_empty() {
            AuthMethod::None
        } else {
            AuthMethod::WPA2Personal
        },
        ..Default::default()
    }))?;
    wifi.connect()?;
    wifi.wait_netif_up()?;
    Ok(())
}
