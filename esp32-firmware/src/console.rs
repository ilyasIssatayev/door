//! Line-oriented commands on the ESP32 USB serial console (not the modem USB).

use std::io::Read;
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

#[derive(Debug)]
pub enum Command {
    Help,
    Status,
    Answer,
    Hangup,
    Retry,
}

pub fn start() -> anyhow::Result<Receiver<Command>> {
    let (tx, rx) = sync_channel(8);
    crate::worker::spawn(c"console", 8 * 1024, move || {
        let mut input = std::io::stdin();
        let mut byte = [0];
        let mut line = String::new();
        let mut overflow = false;
        loop {
            match input.read(&mut byte) {
                Ok(1) => match byte[0] {
                    b'\r' | b'\n' => {
                        if overflow {
                            log::warn!("Console command too long");
                        } else if !line.trim().is_empty() {
                            let command = match line.trim().to_ascii_lowercase().as_str() {
                                "help" => Some(Command::Help),
                                "status" => Some(Command::Status),
                                "answer" => Some(Command::Answer),
                                "hangup" => Some(Command::Hangup),
                                "retry" => Some(Command::Retry),
                                _ => {
                                    log::warn!("Unknown command; type help");
                                    None
                                }
                            };
                            if let Some(command) = command {
                                if tx.try_send(command).is_err() {
                                    log::warn!("Console busy; try again");
                                }
                            }
                        }
                        line.clear();
                        overflow = false;
                    }
                    8 | 127 => {
                        line.pop();
                    }
                    b if b.is_ascii_graphic() || b == b' ' => {
                        if line.len() < 32 {
                            line.push(b as char);
                        } else {
                            overflow = true;
                        }
                    }
                    _ => {}
                },
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    })?;
    Ok(rx)
}

pub fn help() {
    log::info!("Console: status, answer, hangup, retry, help");
    log::info!("answer is diagnostic-only; no release tones in diagnostic mode");
}
