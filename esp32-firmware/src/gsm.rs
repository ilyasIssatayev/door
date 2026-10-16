//! Minimal AT-command driver for SIMCom SIM7600 / A7670 voice calls.

use anyhow::{anyhow, bail};
use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::uart::UartDriver;
use std::time::{Duration, Instant};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Modem<'d> {
    uart: UartDriver<'d>,
    line: String,
}

impl<'d> Modem<'d> {
    pub fn new(uart: UartDriver<'d>) -> anyhow::Result<Self> {
        let mut modem = Self {
            uart,
            line: String::new(),
        };
        modem.command("AT")?;
        modem.command("ATE0")?; // no echo
        modem.command("AT+CLIP=1")?; // caller ID on incoming calls
        Ok(modem)
    }

    /// Blocks until an incoming call, returning the caller's number.
    pub fn wait_for_call(&mut self) -> anyhow::Result<String> {
        loop {
            if let Some(line) = self.read_line(Duration::from_secs(60))? {
                if let Some(number) = parse_clip(&line) {
                    return Ok(number);
                }
            }
        }
    }

    pub fn answer(&mut self) -> anyhow::Result<()> {
        self.command("ATA")?;
        // Give the voice path time to connect before sending tones.
        std::thread::sleep(Duration::from_millis(1500));
        Ok(())
    }

    pub fn send_dtmf(&mut self, digits: &str) -> anyhow::Result<()> {
        for digit in digits.chars() {
            self.command(&format!("AT+VTS=\"{digit}\""))?;
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(())
    }

    /// Ends an active call or rejects a ringing one.
    pub fn hang_up(&mut self) -> anyhow::Result<()> {
        self.command("AT+CHUP")
    }

    /// Drops RING/+CLIP lines that queued up while we were deciding.
    pub fn discard_pending(&mut self) {
        let _ = self.uart.clear_rx();
        self.line.clear();
    }

    fn command(&mut self, cmd: &str) -> anyhow::Result<()> {
        self.uart.write(format!("{cmd}\r").as_bytes())?;
        let deadline = Instant::now() + COMMAND_TIMEOUT;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match self.read_line(remaining)?.as_deref() {
                Some("OK") => return Ok(()),
                Some(l) if l.contains("ERROR") => bail!("{cmd} failed: {l}"),
                _ => {} // unsolicited lines (RING, +CLIP, ...) or timeout
            }
        }
        Err(anyhow!("{cmd} timed out"))
    }

    fn read_line(&mut self, timeout: Duration) -> anyhow::Result<Option<String>> {
        let deadline = Instant::now() + timeout;
        let mut byte = [0u8; 1];
        while Instant::now() < deadline {
            if self.uart.read(&mut byte, TickType::new_millis(50).ticks())? == 0 {
                continue;
            }
            match byte[0] {
                b'\n' => {
                    let line = std::mem::take(&mut self.line);
                    let line = line.trim();
                    if !line.is_empty() {
                        return Ok(Some(line.to_string()));
                    }
                }
                b'\r' => {}
                b => self.line.push(b as char),
            }
        }
        Ok(None)
    }
}

/// `+CLIP: "+15551234567",145,,,,0` -> `+15551234567`
fn parse_clip(line: &str) -> Option<String> {
    let rest = line.strip_prefix("+CLIP:")?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// Compares phone numbers ignoring formatting (`+`, spaces, dashes).
pub fn same_number(a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, b) = (digits(a), digits(b));
    !a.is_empty() && a == b
}
