//! A7670E AT driver. Responses and unsolicited call events share the same UART.

use anyhow::{anyhow, bail, ensure};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_LINE: usize = 512;
const MAX_EVENTS: usize = 32;

pub trait Transport {
    fn write_all(&mut self, bytes: &[u8]) -> anyhow::Result<()>;
    fn read_byte(&mut self, timeout: Duration) -> anyhow::Result<Option<u8>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Ring,
    Caller(String),
    Ended,
    Restarted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub id: u8,
    pub incoming: bool,
    pub state: u8,
    pub voice: bool,
    pub number: String,
}

pub struct Modem<T> {
    transport: T,
    line: Vec<u8>,
    discarding_line: bool,
    events: VecDeque<Event>,
    pub ended_epoch: u64,
    pub network_status: String,
}

impl<T: Transport> Modem<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            line: Vec::new(),
            discarding_line: false,
            events: VecDeque::new(),
            ended_epoch: 0,
            network_status: "Starting".into(),
        }
    }

    pub fn initialize(&mut self) -> anyhow::Result<()> {
        // USB-powered modem may start later than the ESP32.
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if self
                .command_with_timeout("AT", Duration::from_secs(1))
                .is_ok()
            {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "No modem response: check power, GND, R/T wiring"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
        for command in [
            "ATE0",
            "AT+CMEE=2",
            "ATS0=0",
            "AT+CSCLK=0",
            "AT+CATR=1",
            "AT+CLIP=1",
        ] {
            self.command(command)?;
        }
        self.hang_up()?;
        self.command("AT+CGMM")?;
        self.command("AT+CGMR")?;
        self.diagnostics()?;
        Ok(())
    }

    pub fn diagnostics(&mut self) -> anyhow::Result<()> {
        let mut sim = String::from("unknown");
        let mut signal = String::from("?");
        let mut registered = false;
        for cmd in ["AT+CPIN?", "AT+CSQ", "AT+CREG?", "AT+CEREG?", "AT+CPSI?"] {
            match self.command(cmd) {
                Ok(lines) => {
                    for line in lines {
                        if let Some(value) = line.strip_prefix("+CPIN:") {
                            sim = value.trim().into();
                        }
                        if let Some(value) = line.strip_prefix("+CSQ:") {
                            signal = value.split(',').next().unwrap_or("?").trim().into();
                        }
                        if line.starts_with("+CREG:") || line.starts_with("+CEREG:") {
                            registered |=
                                registration_status(&line).is_some_and(|s| s == 1 || s == 5);
                        }
                    }
                }
                Err(e) => {
                    if cmd == "AT+CPIN?" && e.to_string().contains("SIM not inserted") {
                        sim = "not detected".into();
                    }
                    log::warn!("Status check: {e:#}");
                }
            }
        }
        if sim != "READY" {
            // Read-only checks: some variants have two slots, others reject
            // these optional commands. Do not change the user's SIM selection.
            for cmd in ["AT+BINDSIM?", "AT+SWITCHSIM?"] {
                if let Err(e) = self.command(cmd) {
                    log::warn!("Optional SIM-slot query: {e:#}");
                }
            }
        }
        // An actual link failure must trigger recovery, not claim readiness.
        self.command("AT")?;
        self.network_status = if sim != "READY" {
            format!("SIM {sim}")
        } else if registered {
            format!("Network CSQ:{signal}")
        } else {
            "Searching network".into()
        };
        log::info!("SIM {sim} CSQ:{signal}");
        log::info!("{}", self.network_status);
        Ok(())
    }

    pub fn poll(&mut self, timeout: Duration) -> anyhow::Result<Option<Event>> {
        if let Some(event) = self.events.pop_front() {
            return Ok(Some(event));
        }
        let deadline = Instant::now() + timeout;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            if let Some(line) = self.read_line(remaining)? {
                self.observe(&line);
                if let Some(event) = self.events.pop_front() {
                    return Ok(Some(event));
                }
            }
        }
        Ok(None)
    }

    pub fn calls(&mut self) -> anyhow::Result<Vec<Call>> {
        let lines = self.command("AT+CLCC")?;
        Ok(lines.iter().filter_map(|line| parse_call(line)).collect())
    }

    pub fn incoming_call(&mut self, number: &str) -> anyhow::Result<Option<Call>> {
        Ok(self
            .calls()?
            .into_iter()
            .find(|c| c.incoming && c.voice && c.state == 4 && same_number(&c.number, number)))
    }

    pub fn answer(&mut self) -> anyhow::Result<()> {
        self.command("ATA")?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self
                .calls()?
                .iter()
                .any(|c| c.incoming && c.voice && c.state == 0)
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        bail!("Voice call did not become active")
    }

    /// Verify the same caller and call ID before every door-release tone.
    pub fn send_dtmf(&mut self, digits: &str, expected: &Call, epoch: u64) -> anyhow::Result<()> {
        ensure!(
            !digits.is_empty() && digits.chars().all(|c| "0123456789*#ABCD".contains(c)),
            "Invalid DTMF"
        );
        self.command("AT+VTD=3")?;
        for digit in digits.chars() {
            let calls = self.calls()?;
            ensure!(
                self.ended_epoch == epoch
                    && calls.iter().any(|c| c.id == expected.id
                        && c.incoming
                        && c.voice
                        && c.state == 0
                        && same_number(&c.number, &expected.number)),
                "Original intercom call is no longer active"
            );
            self.command(&format!("AT+VTS=\"{digit}\""))?;
            std::thread::sleep(Duration::from_millis(350));
        }
        Ok(())
    }

    pub fn hang_up(&mut self) -> anyhow::Result<()> {
        self.command("AT+CHUP").map(|_| ())
    }

    fn command(&mut self, cmd: &str) -> anyhow::Result<Vec<String>> {
        self.command_with_timeout(cmd, COMMAND_TIMEOUT)
    }

    fn command_with_timeout(
        &mut self,
        cmd: &str,
        timeout: Duration,
    ) -> anyhow::Result<Vec<String>> {
        log::info!(target: "modem", "> {cmd}");
        self.transport.write_all(format!("{cmd}\r").as_bytes())?;
        let deadline = Instant::now() + timeout;
        let mut response = Vec::new();
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            if let Some(line) = self.read_line(remaining)? {
                self.observe(&line);
                if line == "OK" {
                    return Ok(response);
                }
                if line == "ERROR"
                    || line.starts_with("+CME ERROR:")
                    || line.starts_with("+CMS ERROR:")
                {
                    bail!("{cmd}: {line}");
                }
                if line != cmd && response.len() < 32 {
                    response.push(line);
                }
            }
        }
        Err(anyhow!("{cmd}: UART timeout"))
    }

    fn observe(&mut self, line: &str) {
        let event = if line == "RING" || line.starts_with("+CRING:") {
            Some(Event::Ring)
        } else if let Some(number) = parse_clip(line) {
            Some(Event::Caller(number))
        } else if line == "NO CARRIER" || line.starts_with("VOICE CALL: END") {
            self.ended_epoch += 1;
            Some(Event::Ended)
        } else if line == "RDY" {
            self.ended_epoch += 1;
            Some(Event::Restarted)
        } else {
            None
        };
        if let Some(event) = event {
            if self.events.len() == MAX_EVENTS {
                self.events.pop_front();
            }
            self.events.push_back(event);
        }
    }

    fn read_line(&mut self, timeout: Duration) -> anyhow::Result<Option<String>> {
        let deadline = Instant::now() + timeout;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let Some(byte) = self
                .transport
                .read_byte(remaining.min(Duration::from_millis(20)))?
            else {
                continue;
            };
            match byte {
                b'\n' => {
                    if self.discarding_line {
                        self.discarding_line = false;
                        self.line.clear();
                        log::warn!("Discarded oversized modem line");
                        continue;
                    }
                    let bytes = std::mem::take(&mut self.line);
                    let line = String::from_utf8_lossy(&bytes).trim().to_owned();
                    if !line.is_empty() {
                        log::info!(target: "modem", "< {line}");
                        return Ok(Some(line));
                    }
                }
                b'\r' => {}
                _ if self.discarding_line => {}
                _ if self.line.len() == MAX_LINE => {
                    self.line.clear();
                    self.discarding_line = true;
                }
                b => self.line.push(b),
            }
        }
        Ok(None) // Keep partial lines across polling timeouts.
    }
}

fn parse_clip(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("+CLIP:")?
        .trim_start()
        .strip_prefix('"')?;
    let number = &rest[..rest.find('"')?];
    (!number.is_empty()).then(|| number.to_owned())
}

fn parse_call(line: &str) -> Option<Call> {
    let mut fields = line.strip_prefix("+CLCC:")?.split(',').map(str::trim);
    let id = fields.next()?.parse().ok()?;
    let incoming = fields.next()? == "1";
    let state = fields.next()?.parse().ok()?;
    let voice = fields.next()? == "0";
    fields.next()?;
    let number = fields.next().unwrap_or("").trim_matches('"').to_owned();
    Some(Call {
        id,
        incoming,
        state,
        voice,
        number,
    })
}

fn registration_status(line: &str) -> Option<u8> {
    // Queries: +CEREG: <report-mode>,<status>[,...]
    line.split_once(':')?
        .1
        .split(',')
        .nth(1)?
        .trim()
        .parse()
        .ok()
}

pub fn same_number(a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, b) = (digits(a), digits(b));
    !a.is_empty() && a == b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake {
        rx: VecDeque<u8>,
        writes: Vec<String>,
        replies: VecDeque<String>,
    }
    impl Transport for Fake {
        fn write_all(&mut self, bytes: &[u8]) -> anyhow::Result<()> {
            self.writes.push(String::from_utf8(bytes.to_vec())?);
            if let Some(reply) = self.replies.pop_front() {
                self.rx.extend(reply.bytes());
            }
            Ok(())
        }
        fn read_byte(&mut self, _: Duration) -> anyhow::Result<Option<u8>> {
            Ok(self.rx.pop_front())
        }
    }

    #[test]
    fn incoming_events_survive_interleaved_command_response() {
        let fake = Fake {
            replies: ["\r\nRING\r\n+CLIP: \"+31612345678\",145,,,,0\r\nOK\r\n".into()].into(),
            ..Fake::default()
        };
        let mut modem = Modem::new(fake);
        modem.command("AT").unwrap();
        assert_eq!(
            modem.poll(Duration::from_millis(1)).unwrap(),
            Some(Event::Ring)
        );
        assert_eq!(
            modem.poll(Duration::from_millis(1)).unwrap(),
            Some(Event::Caller("+31612345678".into()))
        );
    }

    #[test]
    fn partial_lines_survive_timeouts_and_oversized_lines_are_discarded() {
        let mut modem = Modem::new(Fake {
            rx: b"RI".iter().copied().collect(),
            ..Fake::default()
        });
        assert_eq!(modem.poll(Duration::from_millis(1)).unwrap(), None);
        modem.transport.rx.extend(b"NG\r\n".iter().copied());
        assert_eq!(
            modem.poll(Duration::from_millis(1)).unwrap(),
            Some(Event::Ring)
        );
        modem
            .transport
            .rx
            .extend(format!("{}\nRING\n", "x".repeat(MAX_LINE + 1)).bytes());
        assert_eq!(
            modem.poll(Duration::from_millis(20)).unwrap(),
            Some(Event::Ring)
        );
    }

    #[test]
    fn unknown_and_hidden_caller_cannot_match_intercom() {
        assert!(!same_number("", ""));
        assert!(!same_number("anonymous", "+31612345678"));
        assert!(!same_number("0612345678", "+31612345678"));
        assert!(same_number("+31 6-12345678", "31612345678"));
        assert_eq!(parse_clip("+CLIP: \"\",128"), None);
    }

    #[test]
    fn parses_voice_call_state_without_confusing_sms_or_data() {
        let call = parse_call("+CLCC: 2,1,4,0,0,\"+31612345678\",145").unwrap();
        assert_eq!(call.id, 2);
        assert!(call.voice && call.incoming);
        assert_eq!(call.state, 4);
        assert_eq!(parse_call("garbage"), None);
    }

    #[test]
    fn no_tones_when_call_ended_or_changed_during_backend_wait() {
        let expected = parse_call("+CLCC: 1,1,4,0,0,\"+31612345678\",145").unwrap();
        for response in [
            "\r\nNO CARRIER\r\n+CLCC: 1,1,0,0,0,\"+31612345678\",145\r\nOK\r\n",
            "\r\n+CLCC: 1,1,0,0,0,\"+31999999999\",145\r\nOK\r\n",
            "\r\nOK\r\n",
        ] {
            let fake = Fake {
                replies: ["\r\nOK\r\n".into(), response.into()].into(),
                ..Fake::default()
            };
            let mut modem = Modem::new(fake);
            assert!(modem.send_dtmf("1*", &expected, 0).is_err());
            assert!(!modem
                .transport
                .writes
                .iter()
                .any(|c| c.starts_with("AT+VTS=")));
        }
    }

    #[test]
    fn command_reports_modem_error_instead_of_claiming_success() {
        let fake = Fake {
            replies: ["\r\n+CME ERROR: SIM not inserted\r\n".into()].into(),
            ..Fake::default()
        };
        let mut modem = Modem::new(fake);
        assert!(modem
            .command("AT+CPIN?")
            .unwrap_err()
            .to_string()
            .contains("SIM not inserted"));
    }

    #[test]
    fn registration_uses_status_not_reporting_mode() {
        assert_eq!(registration_status("+CEREG: 0,5"), Some(5));
        assert_eq!(registration_status("+CREG: 1,2"), Some(2));
        assert_eq!(registration_status("+CEREG: 0,1,\"ABCD\",\"123\""), Some(1));
    }

    #[test]
    fn release_tones_are_sent_only_on_verified_active_call() {
        let expected = parse_call("+CLCC: 1,1,4,0,0,\"+31612345678\",145").unwrap();
        let active = "\r\n+CLCC: 1,1,0,0,0,\"+31612345678\",145\r\nOK\r\n";
        let fake = Fake {
            replies: ["OK\r\n", active, "OK\r\n", active, "OK\r\n"]
                .map(str::to_owned)
                .into(),
            ..Fake::default()
        };
        let mut modem = Modem::new(fake);
        modem.send_dtmf("1*", &expected, 0).unwrap();
        assert_eq!(
            modem.transport.writes,
            [
                "AT+VTD=3\r",
                "AT+CLCC\r",
                "AT+VTS=\"1\"\r",
                "AT+CLCC\r",
                "AT+VTS=\"*\"\r"
            ]
        );
    }

    #[test]
    fn missing_sim_does_not_claim_network_readiness() {
        let fake = Fake {
            replies: [
                "+CME ERROR: SIM not inserted\r\n",
                "+CSQ: 99,99\r\nOK\r\n",
                "+CREG: 0,0\r\nOK\r\n",
                "+CEREG: 0,0\r\nOK\r\n",
                "OK\r\n",
                "+BINDSIM: 0\r\nOK\r\n",
                "ERROR\r\n",
                "OK\r\n",
            ]
            .map(str::to_owned)
            .into(),
            ..Fake::default()
        };
        let mut modem = Modem::new(fake);
        modem.diagnostics().unwrap();
        assert_eq!(modem.network_status, "SIM not detected");
    }
}
