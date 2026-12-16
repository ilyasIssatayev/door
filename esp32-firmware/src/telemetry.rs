//! Mirror application logs to a small OLED buffer without doing I2C in a logger.

use crate::dashboard::Screen;
use esp_idf_svc::log::EspIdfLogger;
use log::{Log, Metadata, Record};
use std::sync::{Mutex, OnceLock};

static SCREEN: OnceLock<Mutex<Screen>> = OnceLock::new();
static LOGGER: ScreenLogger = ScreenLogger;
static SERIAL: EspIdfLogger = EspIdfLogger::new(());

pub fn initialize() -> anyhow::Result<()> {
    SCREEN.get_or_init(|| Mutex::new(Screen::default()));
    // Boot logs are the most useful when debugging a restart, so queue from the start.
    crate::heartbeat::capture_logs();
    log::set_logger(&LOGGER).map_err(|e| anyhow::anyhow!("logger: {e}"))?;
    log::set_max_level(log::LevelFilter::Info);
    Ok(())
}

pub fn status(text: &str) {
    if let Some(screen) = SCREEN.get() {
        if let Ok(mut screen) = screen.lock() {
            screen.set_status(text);
        }
    }
}

pub fn snapshot() -> Screen {
    SCREEN
        .get()
        .and_then(|s| s.lock().ok().map(|s| s.clone()))
        .unwrap_or_default()
}

struct ScreenLogger;

impl Log for ScreenLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &Record<'_>) {
        SERIAL.log(record);
        self.flush();
        if record.level() == log::Level::Error && record.target().starts_with("door_esp32_firmware")
        {
            crate::table_log::record(&format!("Error: {}", record.args()));
        }
        if !self.enabled(record.metadata()) {
            return;
        }
        let ours = record.target().starts_with("door_esp32_firmware")
            || matches!(record.target(), "modem" | "table_log");
        // The backend gets our logs plus warnings and errors from SDK crates.
        if ours || record.level() <= log::Level::Warn {
            crate::heartbeat::record(record.level(), record.target(), &record.args().to_string());
        }
        // SDK/Wi-Fi internals remain available on USB without flooding the OLED.
        if record.target().starts_with("door_esp32_firmware") || record.target() == "modem" {
            if let Some(screen) = SCREEN.get() {
                if let Ok(mut screen) = screen.lock() {
                    let level = match record.level() {
                        log::Level::Error => 'E',
                        log::Level::Warn => 'W',
                        _ => 'I',
                    };
                    screen.append(level, &record.args().to_string());
                }
            }
        }
    }

    fn flush(&self) {
        // EspIdfLogger writes via newlib FILE, whose buffer can otherwise hide
        // startup messages until a later write or a crash. Flush this task's
        // stdout after the logger has released its recursive FILE lock.
        unsafe {
            let reent = esp_idf_svc::sys::__getreent();
            if let Some(reent) = reent.as_ref() {
                esp_idf_svc::sys::fflush(reent._stdout);
            }
        }
    }
}
