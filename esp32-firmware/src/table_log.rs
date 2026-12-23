//! Send door events and errors as rows to the Azure table in TABLE_LINK.
//!
//! TABLE_LINK is a SAS URL for the storage account's table endpoint. Rows are
//! queued and sent by a worker, so a slow or failed upload never delays the door.
//! Only fixed event text and error messages are sent, never caller numbers.
//!
//! Sends wait for the shared HTTPS slot (`net`) to be free, like the
//! heartbeat, so a door check always wins; rows stay queued rather than
//! being dropped while they wait.

use crate::net;
use embedded_svc::{http::client::Client, io::Write};
use esp_idf_svc::http::client::{Configuration, EspHttpConnection};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Azure table names allow only letters and digits, so "ESP32 logs" cannot have its space.
pub const TABLE: &str = "ESP32logs";
const PARTITION: &str = "door";
/// Before this (2025-01-01) the clock has not synced: TLS fails and times are wrong.
const CLOCK_VALID_AFTER: u64 = 1_735_689_600;

static QUEUE: OnceLock<SyncSender<Row>> = OnceLock::new();

struct Row {
    time: SystemTime,
    log: String,
}

pub fn start(link: &str) -> anyhow::Result<()> {
    let (base, sas) = link
        .split_once('?')
        .filter(|(base, sas)| base.starts_with("https://") && sas.contains("sig="))
        .ok_or_else(|| anyhow::anyhow!("TABLE_LINK must be an https SAS URL"))?;
    let host_end = base["https://".len()..]
        .find('/')
        .map_or(base.len(), |i| i + "https://".len());
    let url = format!("{}/{TABLE}?{sas}", &base[..host_end]);

    let (tx, rx) = sync_channel::<Row>(16);
    QUEUE
        .set(tx)
        .map_err(|_| anyhow::anyhow!("table log already started"))?;
    crate::worker::spawn(c"table_log", 12 * 1024, move || {
        for row in rx {
            wait_for_clock();
            let sent = send_with_slot(&url, &row).or_else(|_| {
                std::thread::sleep(Duration::from_secs(5));
                send_with_slot(&url, &row)
            });
            if let Err(e) = sent {
                // Warn, not error: errors are forwarded here and would loop.
                log::warn!(target: "table_log", "Table row not sent: {e:#}");
            }
        }
    })
}

/// Queue a row. Never blocks; drops the row if the table log is off or backed up.
pub fn record(log: &str) {
    if let Some(queue) = QUEUE.get() {
        let _ = queue.try_send(Row {
            time: SystemTime::now(),
            log: log.to_owned(),
        });
    }
}

fn unix(time: SystemTime) -> Option<Duration> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .filter(|d| d.as_secs() >= CLOCK_VALID_AFTER)
}

fn wait_for_clock() {
    for _ in 0..60 {
        if unix(SystemTime::now()).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Waits for the shared HTTPS slot, checking `Busy` first, then sends.
fn send_with_slot(url: &str, row: &Row) -> anyhow::Result<()> {
    loop {
        if !net::is_busy() {
            if let Some(_slot) = net::try_lock() {
                return send(url, row);
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn send(url: &str, row: &Row) -> anyhow::Result<()> {
    let mut entity = serde_json::json!({
        "PartitionKey": PARTITION,
        "RowKey": row_key(row.time),
        "Log": row.log,
    });
    // Rows queued before clock sync get no Time; Azure's Timestamp still records arrival.
    if let Some(time) = unix(row.time) {
        entity["Time"] = rfc3339(time).into();
        entity["Time@odata.type"] = "Edm.DateTime".into();
    }
    let body = serde_json::to_vec(&entity)?;
    let length = body.len().to_string();

    let conn = EspHttpConnection::new(&Configuration {
        // Short: a background request, so a waiting door check never waits long.
        timeout: Some(Duration::from_secs(5)),
        crt_bundle_attach: Some(esp_idf_svc::sys::esp_crt_bundle_attach),
        ..Default::default()
    })?;
    let mut client = Client::wrap(conn);
    let headers = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json;odata=nometadata"),
        ("x-ms-version", "2019-02-02"),
        ("Prefer", "return-no-content"),
        ("Content-Length", length.as_str()),
    ];
    let mut request = client.post(url, &headers)?;
    request.write_all(&body)?;
    let response = request.submit()?;
    anyhow::ensure!(
        matches!(response.status(), 201 | 204),
        "Azure returned HTTP {}",
        response.status()
    );
    Ok(())
}

/// Newest rows sort first in Azure's table viewers; the random suffix keeps keys unique.
fn row_key(time: SystemTime) -> String {
    let millis = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let random = unsafe { esp_idf_svc::sys::esp_random() };
    format!(
        "{:013}-{random:08x}",
        9_999_999_999_999u64.saturating_sub(millis)
    )
}

/// UTC time as 2026-12-07T09:30:00.000Z.
fn rfc3339(since_epoch: Duration) -> String {
    let secs = since_epoch.as_secs();
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's days-to-civil conversion.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60,
        since_epoch.subsec_millis()
    )
}
