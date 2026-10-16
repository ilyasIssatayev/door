mod backend;
mod gsm;
mod wifi;

use esp_idf_svc::hal::gpio::AnyIOPin;
use esp_idf_svc::hal::prelude::Peripherals;
use esp_idf_svc::hal::uart::{config::Config as UartConfig, UartDriver};
use esp_idf_svc::wifi::{BlockingWifi, EspWifi};
use esp_idf_svc::{eventloop::EspSystemEventLoop, nvs::EspDefaultNvsPartition};
use std::time::Duration;

// Provided as env vars at build time; never commit real values.
const WIFI_SSID: &str = env!("WIFI_SSID");
const WIFI_PASS: &str = env!("WIFI_PASS");
const BACKEND_URL: &str = env!("BACKEND_URL");
const DEVICE_TOKEN: &str = env!("DEVICE_TOKEN");
const INTERCOM_NUMBER: &str = env!("INTERCOM_NUMBER");

/// Keys the intercom expects from the callee to release the door.
const OPEN_DTMF: &str = "1*";

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    let sysloop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    let mut wifi = wifi::connect(peripherals.modem, sysloop, nvs, WIFI_SSID, WIFI_PASS)?;

    let uart = UartDriver::new(
        peripherals.uart1,
        peripherals.pins.gpio17, // TX -> SIM7600 RX
        peripherals.pins.gpio16, // RX <- SIM7600 TX
        Option::<AnyIOPin>::None,
        Option::<AnyIOPin>::None,
        &UartConfig::new().baudrate(115_200.into()),
    )?;
    let mut modem = gsm::Modem::new(uart)?;
    let backend = backend::Backend::new(BACKEND_URL, DEVICE_TOKEN);

    log::info!("ready, waiting for intercom calls");
    loop {
        if let Err(e) = handle_next_call(&mut modem, &backend, &mut wifi) {
            log::error!("call handling failed: {e:#}");
            let _ = modem.hang_up();
        }
        modem.discard_pending();
    }
}

fn handle_next_call(
    modem: &mut gsm::Modem,
    backend: &backend::Backend,
    wifi: &mut BlockingWifi<EspWifi<'static>>,
) -> anyhow::Result<()> {
    let caller = modem.wait_for_call()?;

    if !gsm::same_number(&caller, INTERCOM_NUMBER) {
        log::warn!("declining call from a non-intercom number");
        return modem.hang_up();
    }

    // Leave the call ringing while the backend waits (up to 30 s) for a client.
    log::info!("intercom calling, asking backend");
    wifi::ensure_connected(wifi)?;
    let open = backend.await_open().unwrap_or_else(|e| {
        log::error!("backend unreachable, declining: {e:#}");
        false
    });

    if open {
        log::info!("opening door");
        modem.answer()?;
        modem.send_dtmf(OPEN_DTMF)?;
        std::thread::sleep(Duration::from_secs(2));
    } else {
        log::info!("door not armed, declining");
    }
    modem.hang_up()
}
