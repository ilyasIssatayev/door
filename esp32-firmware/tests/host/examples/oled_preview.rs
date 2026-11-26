//! Generate a PGM from the actual firmware renderer, without hardware.
use door_firmware_host_tests::{dashboard::Screen, render};
use embedded_graphics::{pixelcolor::BinaryColor, prelude::*};

struct Canvas(Vec<u8>);
impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(128, 64)
    }
}
impl DrawTarget for Canvas {
    type Color = BinaryColor;
    type Error = std::convert::Infallible;
    fn draw_iter<I: IntoIterator<Item = Pixel<BinaryColor>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), Self::Error> {
        for Pixel(p, color) in pixels {
            if (0..128).contains(&p.x) && (0..64).contains(&p.y) {
                self.0[p.y as usize * 128 + p.x as usize] =
                    if color == BinaryColor::On { 255 } else { 0 };
            }
        }
        Ok(())
    }
}

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).expect("output.pgm path required");
    let mut screen = Screen::default();
    screen.set_status("Ringing: test call");
    screen.append('I', "SIM READY CSQ:19");
    screen.append('I', "Incoming call");
    screen.append('I', "From +31612345678");
    screen.append('I', "answer / hangup");
    let mut canvas = Canvas(vec![0; 128 * 64]);
    render::draw(&screen, &mut canvas).unwrap();
    let mut output = b"P5\n128 64\n255\n".to_vec();
    output.extend(canvas.0);
    std::fs::write(path, output)
}
