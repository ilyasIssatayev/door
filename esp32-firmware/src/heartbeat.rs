//! Every 10 s, tell the backend the device is alive, with health figures and the
//! log lines written since the last successful heartbeat.
//!
//! Runs in its own worker so a slow or unreachable backend never delays a call.
//! Heartbeats pause while a call is being handled, to keep heap and the network
//! free for the door's own request.

use crate::config::Mode;
use crate::log_buffer::LogBuffer;
use embedded_svc::{http::client::Client, io::Write};
use esp_idf_svc::http::client::{Configuration, EspHttpConnection};
use esp_idf_svc::sys;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const INTERVAL: Duration = Duration::from_secs(10);
/// Sooner than the interval while a backlog of logs is draining.
const BACKLOG_INTERVAL: Duration = Duration::from_secs(1);
const LINES_PER_HEARTBEAT: usize = 40;
/// Before this (2025-01-01) SNTP has not synced and TLS certificate checks fail.
const CLOCK_VALID_AFTER: u64 = 1_735_689_600;

static BUFFER: OnceLock<Mutex<LogBuffer>> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ack {
    acked_seq: u64,
}

/// Start capturing log lines. Call at boot, before anything worth debugging is logged.
pub fn capture_logs() {
    BUFFER.get_or_init(|| Mutex::new(LogBuffer::default()));
}

/// Queue a log line for the backend. Never blocks for long and never logs.
pub fn record(level: log::Level, target: &str, msg: &str) {
    let Some(buffer) = BUFFER.get() else {
        return;
    };
    let level = match level {
        log::Level::Error => 'E',
        log::Level::Warn => 'W',
        log::Level::Info => 'I',
        _ => 'D',
    };
    // Holders of this lock never log while holding it, so this cannot deadlock.
    if let Ok(mut buffer) = buffer.lock() {
        buffer.push(uptime_ms(), level, short_target(target), msg);
    }
}

/// Pauses heartbeats until dropped. Hold it while a call is being handled.
pub struct Busy;

impl Busy {
    pub fn start() -> Self {
        BUSY.store(true, Ordering::Relaxed);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Relaxed);
    }
}

pub fn start(backend_url: &str, device_token: &str, mode: Mode) -> anyhow::Result<()> {
    let url = format!("{}/device/heartbeat", backend_url.trim_end_matches('/'));
    let auth = format!("Bearer {device_token}");
    let boot_id = format!("{:08x}", unsafe { sys::esp_random() });
    let mode = match mode {
        Mode::Diagnostic => "diagnostic",
        Mode::Door => "door",
        Mode::Open => "open",
    };
    crate::worker::spawn(c"heartbeat", 12 * 1024, move || {
        let mut failing = false;
        let mut waited_for_clock = false;
        loop {
            let backlog = BUFFER
                .get()
                .and_then(|b| b.lock().ok().map(|b| b.len()))
                .unwrap_or(0);
            std::thread::sleep(if backlog > LINES_PER_HEARTBEAT {
                BACKLOG_INTERVAL
            } else {
                INTERVAL
            });
            if BUSY.load(Ordering::Relaxed) {
                continue;
            }
            if !clock_synced() {
                if !waited_for_clock {
                    log::warn!("Heartbeat waiting for clock sync");
                    waited_for_clock = true;
                }
                continue;
            }
            match send(&url, &auth, &boot_id, mode) {
                Ok(()) if failing => {
                    failing = false;
                    log::info!("Heartbeat restored");
                }
                Ok(()) => {}
                // Log the change only, or an outage would fill the buffer with this line.
                Err(e) if !failing => {
                    failing = true;
                    log::warn!("Heartbeat failed: {e:#}");
                }
                Err(_) => {}
            }
        }
    })
}

fn send(url: &str, auth: &str, boot_id: &str, mode: &str) -> anyhow::Result<()> {
    let (lines, dropped) = match BUFFER.get().and_then(|b| b.lock().ok()) {
        Some(buffer) => (buffer.pending(LINES_PER_HEARTBEAT), buffer.dropped),
        None => (Vec::new(), 0),
    };
    let logs: Vec<_> = lines
        .iter()
        .map(|l| {
            serde_json::json!({
                "seq": l.seq,
                "uptimeMs": l.uptime_ms,
                "level": l.level.to_string(),
                "target": l.target,
                "msg": l.msg,
            })
        })
        .collect();
    let body = serde_json::to_vec(&serde_json::json!({
        "bootId": boot_id,
        "uptimeMs": uptime_ms(),
        "firmware": env!("CARGO_PKG_VERSION"),
        "mode": mode,
        "resetReason": reset_reason(),
        "freeHeap": unsafe { sys::esp_get_free_heap_size() },
        "minFreeHeap": unsafe { sys::esp_get_minimum_free_heap_size() },
        "wifiRssi": wifi_rssi(),
        "status": crate::telemetry::snapshot().status,
        "droppedLogs": dropped,
        "logs": logs,
    }))?;
    let length = body.len().to_string();

    let conn = EspHttpConnection::new(&Configuration {
        timeout: Some(Duration::from_secs(15)),
        crt_bundle_attach: Some(sys::esp_crt_bundle_attach),
        ..Default::default()
    })?;
    let mut client = Client::wrap(conn);
    let headers = [
        ("Authorization", auth),
        ("Content-Type", "application/json"),
        ("Content-Length", length.as_str()),
    ];
    let mut request = client.post(url, &headers)?;
    request.write_all(&body)?;
    let mut response = request.submit()?;
    anyhow::ensure!(
        response.status() == 200,
        "backend returned HTTP {}",
        response.status()
    );
    let mut reply = Vec::new();
    let mut chunk = [0u8; 128];
    loop {
        let n = response.read(&mut chunk)?;
        if n == 0 || reply.len() > 1024 {
            break;
        }
        reply.extend_from_slice(&chunk[..n]);
    }
    let ack: Ack = serde_json::from_slice(&reply)?;
    if let Some(mut buffer) = BUFFER.get().and_then(|b| b.lock().ok()) {
        buffer.ack(ack.acked_seq);
    }
    Ok(())
}

fn uptime_ms() -> u64 {
    (unsafe { sys::esp_timer_get_time() } / 1000) as u64
}

fn clock_synced() -> bool {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .is_ok_and(|d| d.as_secs() >= CLOCK_VALID_AFTER)
}

/// `door_esp32_firmware::gsm` → `gsm`; other crates keep their full target.
fn short_target(target: &str) -> &str {
    match target.strip_prefix("door_esp32_firmware") {
        Some("") => "app",
        Some(rest) => rest.trim_start_matches("::"),
        None => target,
    }
}

fn wifi_rssi() -> Option<i32> {
    let mut info: sys::wifi_ap_record_t = unsafe { std::mem::zeroed() };
    (unsafe { sys::esp_wifi_sta_get_ap_info(&mut info) } == sys::ESP_OK).then_some(info.rssi.into())
}

/// Why the chip last started. Brownout and watchdog resets point at power or hangs.
pub fn reset_reason() -> &'static str {
    #[allow(non_upper_case_globals)]
    match unsafe { sys::esp_reset_reason() } {
        sys::esp_reset_reason_t_ESP_RST_POWERON => "power-on",
        sys::esp_reset_reason_t_ESP_RST_EXT => "external reset",
        sys::esp_reset_reason_t_ESP_RST_SW => "software restart",
        sys::esp_reset_reason_t_ESP_RST_PANIC => "crash (panic)",
        sys::esp_reset_reason_t_ESP_RST_INT_WDT => "interrupt watchdog",
        sys::esp_reset_reason_t_ESP_RST_TASK_WDT => "task watchdog",
        sys::esp_reset_reason_t_ESP_RST_WDT => "watchdog",
        sys::esp_reset_reason_t_ESP_RST_DEEPSLEEP => "deep-sleep wake",
        sys::esp_reset_reason_t_ESP_RST_BROWNOUT => "brownout (power dip)",
        sys::esp_reset_reason_t_ESP_RST_SDIO => "SDIO",
        _ => "unknown",
    }
}
