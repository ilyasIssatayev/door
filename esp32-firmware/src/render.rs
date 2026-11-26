//! Shared OLED renderer, also exercised with an in-memory 128x64 target.
use crate::dashboard::Screen;
use embedded_graphics::{
    mono_font::{ascii::FONT_6X10, MonoTextStyle},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle},
    text::{Baseline, Text},
};

pub fn draw<D: DrawTarget<Color = BinaryColor>>(
    screen: &Screen,
    target: &mut D,
) -> Result<(), D::Error> {
    let style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    Text::with_baseline(&screen.status, Point::zero(), style, Baseline::Top).draw(target)?;
    Line::new(Point::new(0, 11), Point::new(127, 11))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(target)?;
    for (row, text) in screen.rows.iter().enumerate() {
        Text::with_baseline(
            text,
            Point::new(0, 14 + row as i32 * 10),
            style,
            Baseline::Top,
        )
        .draw(target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct BoundsChecked;
    impl OriginDimensions for BoundsChecked {
        fn size(&self) -> Size {
            Size::new(128, 64)
        }
    }
    impl DrawTarget for BoundsChecked {
        type Color = BinaryColor;
        type Error = (i32, i32);
        fn draw_iter<I: IntoIterator<Item = Pixel<BinaryColor>>>(
            &mut self,
            pixels: I,
        ) -> Result<(), Self::Error> {
            for Pixel(p, _) in pixels {
                if !(0..128).contains(&p.x) || !(0..64).contains(&p.y) {
                    return Err((p.x, p.y));
                }
            }
            Ok(())
        }
    }

    #[test]
    fn full_screen_including_descenders_fits_without_clipping() {
        let mut screen = Screen::default();
        screen.set_status("DIAG Searching network");
        for _ in 0..5 {
            screen.append('W', "gjpqy_gjpqy_gjpqy_gj");
        }
        draw(&screen, &mut BoundsChecked).unwrap();
    }
}
