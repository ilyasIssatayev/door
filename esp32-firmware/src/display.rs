//! Status display for the 128x64 I²C SSD1306 OLED.
//!
//! The display is intentionally informational: opening the door never depends
//! on a message being visible on it.

use esp_idf_svc::hal::{
    delay::TickType,
    gpio::{InputPin, OutputPin},
    i2c::{config::Config as I2cConfig, I2cDriver, I2cError, I2C0},
};
use ssd1306::{
    mode::{BufferedGraphicsMode, DisplayConfig},
    prelude::{DisplayRotation, DisplaySize128x64, I2CInterface},
    I2CDisplayInterface, Ssd1306,
};

type Driver<'d> =
    Ssd1306<I2CInterface<OledBus<'d>>, DisplaySize128x64, BufferedGraphicsMode<DisplaySize128x64>>;

pub struct Display<'d> {
    driver: Driver<'d>,
}

/// The HAL's default embedded-hal adapter uses an infinite transaction timeout.
/// A missing or stuck OLED must return an error instead of blocking startup.
struct OledBus<'d>(I2cDriver<'d>);

impl embedded_hal::i2c::ErrorType for OledBus<'_> {
    type Error = I2cError;
}

impl embedded_hal::i2c::I2c for OledBus<'_> {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        self.0
            .transaction(address, operations, TickType::new_millis(250).ticks())
            .map_err(I2cError::other)
    }
}

impl<'d> Display<'d> {
    /// Creates the OLED driver. The display from `esp-heyo` uses I²C0 at
    /// 400 kHz, with GPIO21 as SDA and GPIO22 as SCL.
    pub fn new(
        i2c: I2C0<'d>,
        sda: impl esp_idf_svc::hal::gpio::InputPin + esp_idf_svc::hal::gpio::OutputPin + 'd,
        scl: impl esp_idf_svc::hal::gpio::InputPin + esp_idf_svc::hal::gpio::OutputPin + 'd,
    ) -> anyhow::Result<Self> {
        let i2c = I2cDriver::new(i2c, sda, scl, &I2cConfig::new().baudrate(400_000.into()))?;
        let interface = I2CDisplayInterface::new(OledBus(i2c));
        let mut driver = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
            .into_buffered_graphics_mode();
        driver
            .init()
            .map_err(|e| anyhow::anyhow!("OLED init: {e:?}"))?;
        Ok(Self { driver })
    }

    /// One status line and five wrapped log rows, all within 128x64 pixels.
    pub fn show(&mut self, screen: &crate::dashboard::Screen) -> anyhow::Result<()> {
        self.driver.clear_buffer();
        crate::render::draw(screen, &mut self.driver).unwrap();
        self.driver
            .flush()
            .map_err(|e| anyhow::anyhow!("OLED flush: {e:?}"))?;
        Ok(())
    }
}

impl Display<'static> {
    /// Own all OLED setup in the worker so even initialization cannot block calls.
    pub fn start(
        i2c: I2C0<'static>,
        sda: impl InputPin + OutputPin + 'static,
        scl: impl InputPin + OutputPin + 'static,
    ) -> anyhow::Result<()> {
        // The framebuffer, driver initialization and formatted logging need
        // more stack than the previous 4 KiB worker allocation.
        crate::worker::spawn(c"oled", 16 * 1024, move || {
            log::info!("OLED init: SDA21 SCL22 addr 0x3C");
            let mut display = match Self::new(i2c, sda, scl) {
                Ok(display) => display,
                Err(e) => {
                    log::warn!("OLED unavailable: {e:#}; use USB logs");
                    return;
                }
            };
            log::info!("OLED log ready");
            let mut previous = None;
            loop {
                let screen = crate::telemetry::snapshot();
                if previous.as_ref() != Some(&screen) {
                    if let Err(e) = display.show(&screen) {
                        log::warn!("OLED unavailable: {e:#}; logs continue on USB");
                        return;
                    }
                    previous = Some(screen);
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        })?;
        Ok(())
    }
}
