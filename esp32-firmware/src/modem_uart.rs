#[cfg(not(test))]
use crate::gsm::Transport;
#[cfg(not(test))]
use esp_idf_svc::hal::{delay::TickType, uart::UartDriver};
#[cfg(not(test))]
use std::time::Duration;

#[cfg(not(test))]
impl Transport for UartDriver<'_> {
    fn write_all(&mut self, mut bytes: &[u8]) -> anyhow::Result<()> {
        while !bytes.is_empty() {
            let n = self.write(bytes)?;
            anyhow::ensure!(n != 0, "UART write made no progress");
            bytes = &bytes[n..];
        }
        Ok(())
    }

    fn read_byte(&mut self, timeout: Duration) -> anyhow::Result<Option<u8>> {
        let mut byte = [0];
        let ticks = TickType::new_millis(timeout.as_millis().max(1) as u64).ticks();
        let result = self.read(&mut byte, ticks);
        normalize_read(result, byte[0], |e| {
            e.code() == esp_idf_svc::sys::ESP_ERR_TIMEOUT
        })
        .map_err(Into::into)
    }
}

/// A timed-out idle read is absence of data, not a broken serial connection.
/// Keep genuine driver failures visible to the caller.
fn normalize_read<E>(
    result: Result<usize, E>,
    byte: u8,
    is_timeout: impl FnOnce(&E) -> bool,
) -> Result<Option<u8>, E> {
    match result {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(byte)),
        Err(error) if is_timeout(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gsm::{Event, Modem, Transport};
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
        time::Duration,
    };

    #[derive(Debug, PartialEq, Eq)]
    enum DriverError {
        Timeout,
        Disconnected,
    }

    #[derive(Clone, Default)]
    struct IdleUart(Arc<Mutex<VecDeque<u8>>>);
    impl Transport for IdleUart {
        fn write_all(&mut self, _: &[u8]) -> anyhow::Result<()> {
            Ok(())
        }
        fn read_byte(&mut self, _: Duration) -> anyhow::Result<Option<u8>> {
            let next = self.0.lock().unwrap().pop_front();
            let result = if next.is_some() {
                Ok(1)
            } else {
                Err(DriverError::Timeout)
            };
            normalize_read(result, next.unwrap_or(0), |e| *e == DriverError::Timeout)
                .map_err(|e| anyhow::anyhow!("{e:?}"))
        }
    }

    #[test]
    fn idle_sdk_timeouts_do_not_break_polling_or_lose_next_call() {
        let uart = IdleUart::default();
        let mut modem = Modem::new(uart.clone());
        for _ in 0..3 {
            assert_eq!(modem.poll(Duration::from_millis(1)).unwrap(), None);
        }
        // The same modem must accept its next call without reinitialization.
        uart.0.lock().unwrap().extend(b"RING\r\n".iter().copied());
        assert_eq!(
            modem.poll(Duration::from_millis(10)).unwrap(),
            Some(Event::Ring)
        );
    }

    #[test]
    fn genuine_driver_errors_are_not_suppressed() {
        assert_eq!(
            normalize_read(Err(DriverError::Disconnected), 0, |e| *e
                == DriverError::Timeout),
            Err(DriverError::Disconnected)
        );
    }
}
