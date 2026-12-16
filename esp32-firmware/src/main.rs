mod backend;
mod config;
mod console;
mod dashboard;
mod display;
mod gsm;
mod heartbeat;
mod log_buffer;
mod modem_uart;
mod render;
mod table_log;
mod telemetry;
mod wifi;
mod worker;

use config::{Config, Mode};
use esp_idf_svc::hal::{
    gpio::AnyIOPin,
    peripherals::Peripherals,
    uart::{config::Config as UartConfig, UartDriver},
};
use esp_idf_svc::wifi::{BlockingWifi, EspWifi};
use esp_idf_svc::{eventloop::EspSystemEventLoop, nvs::EspDefaultNvsPartition};
use std::time::{Duration, Instant};

type Modem = gsm::Modem<UartDriver<'static>>;
const OPEN_DTMF: &str = "1*";

fn main() {
    esp_idf_svc::sys::link_patches();
    telemetry::initialize().expect("initialize logger");
    log::info!("Door firmware {} started", env!("CARGO_PKG_VERSION"));
    match heartbeat::reset_reason() {
        reason @ ("power-on" | "software restart" | "external reset") => {
            log::info!("Reset reason: {reason}")
        }
        reason => log::warn!("Reset reason: {reason}"),
    }
    if let Err(e) = run() {
        telemetry::status("Startup error");
        log::error!("Startup failed: {e:#}");
    }
    // Keep the error and logs visible rather than exiting into a reset loop.
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn run() -> anyhow::Result<()> {
    log::info!("Initializing peripherals");
    let peripherals = Peripherals::take()?;
    match display::Display::start(
        peripherals.i2c0,
        peripherals.pins.gpio21,
        peripherals.pins.gpio22,
    ) {
        Ok(()) => log::info!("OLED task started"),
        Err(e) => log::warn!("OLED unavailable: {e:#}; use USB logs"),
    }
    let config = Config::load()?;
    log::info!("A7670E {:?} mode", config.mode);
    log::info!("UART 115200 TX17 RX16");
    let commands = console::start()?;
    console::help();

    let uart_config = UartConfig {
        rx_fifo_size: 4096,
        ..UartConfig::new().baudrate(115_200.into())
    };
    let uart = UartDriver::new(
        peripherals.uart1,
        peripherals.pins.gpio17, // ESP TX2 -> modem R
        peripherals.pins.gpio16, // ESP RX2 <- modem T
        Option::<AnyIOPin<'static>>::None,
        Option::<AnyIOPin<'static>>::None,
        &uart_config,
    )?;
    let mut modem = gsm::Modem::new(uart);
    // Door mode needs Wi-Fi; diagnostic mode joins it when configured, to test it and log rows.
    let mut wifi = if config.mode == Mode::Door || !config.wifi[0].ssid.is_empty() {
        telemetry::status("Connecting Wi-Fi");
        log::info!("Connecting Wi-Fi");
        match wifi::connect(
            peripherals.modem,
            EspSystemEventLoop::take()?,
            EspDefaultNvsPartition::take()?,
            &config.wifi,
        ) {
            Ok(wifi) => Some(wifi),
            Err(e) if config.mode != Mode::Door => {
                log::warn!("Wi-Fi unavailable: {e:#}");
                None
            }
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    // HTTPS certificate validation needs a real clock, not the boot-time epoch.
    let _sntp = if wifi.is_some() {
        log::info!("Starting clock sync");
        Some(esp_idf_svc::sntp::EspSntp::new_default()?)
    } else {
        None
    };
    // Table rows need Wi-Fi, so only door mode sends them.
    if wifi.is_some() && !config.table_link.is_empty() {
        match table_log::start(config.table_link) {
            Ok(()) => log::info!("Logging to table {}", table_log::TABLE),
            Err(e) => log::warn!("Table log off: {e:#}"),
        }
    }
    if wifi.is_some() && !config.backend_url.is_empty() && !config.device_token.is_empty() {
        match heartbeat::start(config.backend_url, config.device_token, config.mode) {
            Ok(()) => log::info!("Heartbeat every 10 s"),
            Err(e) => log::warn!("Heartbeat off: {e:#}"),
        }
    }
    let backend = backend::Backend::new(config.backend_url, config.device_token);
    let mut initialized = false;
    let mut ringing_since = None;
    let mut active = false;
    let mut last_status = Instant::now();

    loop {
        if !initialized {
            telemetry::status("Starting modem");
            log::info!("Waiting for modem");
            if let Err(e) = modem.initialize() {
                telemetry::status("Check modem wiring");
                log::error!("{e:#}");
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            initialized = true;
            last_status = Instant::now();
            ringing_since = None;
            active = false;
            listening(config.mode, &modem.network_status);
        }

        if let Ok(command) = commands.try_recv() {
            let result = match command {
                console::Command::Help => {
                    console::help();
                    Ok(())
                }
                console::Command::Status => modem.diagnostics().map(|()| {
                    if !active && ringing_since.is_none() {
                        listening(config.mode, &modem.network_status);
                    }
                }),
                console::Command::Retry => {
                    initialized = false;
                    Ok(())
                }
                console::Command::Hangup => modem.hang_up().map(|()| {
                    active = false;
                    ringing_since = None;
                    listening(config.mode, &modem.network_status);
                }),
                console::Command::Answer if config.mode == Mode::Diagnostic => {
                    modem.calls().and_then(|calls| {
                        if calls.iter().any(|c| c.incoming && c.voice && c.state == 4) {
                            telemetry::status("Answering test call");
                            modem.answer().map(|()| {
                                active = true;
                                ringing_since = None;
                                telemetry::status("Test call connected");
                                log::info!("Connected; hangup to end");
                            })
                        } else {
                            log::warn!("No incoming voice call");
                            Ok(())
                        }
                    })
                }
                console::Command::Answer => {
                    log::warn!("Manual answer disabled in door mode");
                    Ok(())
                }
            };
            if let Err(e) = result {
                telemetry::status("Command error");
                log::error!("Console: {e:#}");
                let _ = modem.hang_up();
                initialized = false;
            }
        }

        let event = match modem.poll(Duration::from_millis(100)) {
            Ok(event) => event,
            Err(e) => {
                log::error!("UART: {e:#}");
                initialized = false;
                continue;
            }
        };
        match event {
            Some(gsm::Event::Ring | gsm::Event::Caller(_)) if !active && config.mode == Mode::Open => {
                let _busy = heartbeat::Busy::start();
                // Answer every incoming call, with or without caller ID.
                if let Err(e) = open_for_anyone(&mut modem) {
                    telemetry::status("Call error");
                    log::error!("Call failed: {e:#}");
                    if modem.hang_up().is_err() {
                        initialized = false;
                    }
                }
                ringing_since = None;
                listening(config.mode, &modem.network_status);
            }
            Some(gsm::Event::Ring) if !active => {
                if ringing_since.is_none() {
                    ringing_since = Some(Instant::now());
                    log::info!("Incoming call");
                }
                telemetry::status("Incoming call");
            }
            Some(gsm::Event::Caller(caller)) if !active => {
                log::info!("From {caller}");
                if config.mode == Mode::Door {
                    let _busy = heartbeat::Busy::start();
                    if let Err(e) = handle_door_call(
                        &mut modem,
                        &backend,
                        wifi.as_mut().unwrap(),
                        &config,
                        &caller,
                    ) {
                        telemetry::status("Call error");
                        log::error!("Call failed: {e:#}");
                        if modem.hang_up().is_err() {
                            initialized = false;
                        }
                    }
                    ringing_since = None;
                    listening(config.mode, &modem.network_status);
                } else {
                    ringing_since.get_or_insert_with(Instant::now);
                    telemetry::status("Ringing: test call");
                    log::info!("answer / hangup");
                }
            }
            Some(gsm::Event::Ended) => {
                active = false;
                ringing_since = None;
                listening(config.mode, &modem.network_status);
                log::info!("Call ended");
            }
            Some(gsm::Event::Restarted) => {
                log::warn!("Modem restarted; reinitializing");
                initialized = false;
            }
            _ => {}
        }
        if ringing_since.is_some_and(|since| since.elapsed() >= Duration::from_secs(20)) {
            log::warn!("Unanswered/no-ID call: declining");
            if modem.hang_up().is_err() {
                initialized = false;
            }
            ringing_since = None;
            listening(config.mode, &modem.network_status);
        }
        if !active && ringing_since.is_none() && last_status.elapsed() >= Duration::from_secs(30) {
            telemetry::status("Checking SIM/network");
            if let Err(e) = modem.diagnostics() {
                log::error!("{e:#}");
                initialized = false;
            }
            // Nothing else reconnects Wi-Fi between calls, and heartbeats need it.
            if let Some(wifi) = wifi.as_mut() {
                if let Err(e) = wifi::ensure_connected(wifi, &config.wifi) {
                    log::warn!("Wi-Fi: {e:#}");
                }
            }
            last_status = Instant::now();
            listening(config.mode, &modem.network_status);
        }
    }
}

fn listening(mode: Mode, network_status: &str) {
    let prefix = match mode {
        Mode::Diagnostic => "DIAG",
        Mode::Door => "DOOR",
        Mode::Open => "OPEN",
    };
    telemetry::status(&format!("{prefix} {network_status}"));
}

fn handle_door_call(
    modem: &mut Modem,
    backend: &backend::Backend,
    wifi: &mut BlockingWifi<EspWifi<'static>>,
    config: &Config,
    caller: &str,
) -> anyhow::Result<()> {
    if !config.accepts_caller(caller) {
        log::warn!("Unknown caller: declining");
        return modem.hang_up();
    }
    let Some(expected) = modem.incoming_call(caller)? else {
        return Ok(());
    };
    let epoch = modem.ended_epoch;
    telemetry::status("Waiting for app");
    log::info!("Intercom: checking arm");
    wifi::ensure_connected(wifi, &config.wifi)?;
    let open = backend.await_open()?;
    if !open {
        log::info!("Not armed: declining");
        return modem.hang_up();
    }

    // HTTP can outlast the ringing call. Do not apply its authorization to a later call.
    let current = modem.incoming_call(caller)?;
    anyhow::ensure!(
        modem.ended_epoch == epoch && current.as_ref() == Some(&expected),
        "Intercom stopped ringing during authorization"
    );
    release(modem, &expected, epoch)
}

/// Open mode: answer any ringing voice call and send the release tones.
/// No caller or backend check. A ring for a call already handled finds nothing.
fn open_for_anyone(modem: &mut Modem) -> anyhow::Result<()> {
    let Some(expected) = modem
        .calls()?
        .into_iter()
        .find(|c| c.incoming && c.voice && c.state == 4)
    else {
        return Ok(());
    };
    let epoch = modem.ended_epoch;
    log::info!("Open mode: releasing");
    release(modem, &expected, epoch)
}

fn release(modem: &mut Modem, expected: &gsm::Call, epoch: u64) -> anyhow::Result<()> {
    telemetry::status("Answering intercom");
    modem.answer()?;
    telemetry::status("Sending release tones");
    log::info!("Sending door DTMF");
    modem.send_dtmf(OPEN_DTMF, expected, epoch)?;
    std::thread::sleep(Duration::from_secs(2));
    modem.hang_up()?;
    log::info!("Release tones sent");
    table_log::record("Door opened");
    Ok(())
}
