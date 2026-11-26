//! Exercise the real modem driver and display model without ESP32 hardware.
#[path = "../../src/dashboard.rs"]
pub mod dashboard;
#[path = "../../src/gsm.rs"]
pub mod gsm;
#[cfg(test)]
#[path = "../../src/modem_uart.rs"]
mod modem_uart;
#[path = "../../src/render.rs"]
pub mod render;
