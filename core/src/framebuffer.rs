//! 1-bit framebuffer in the SSD1680's native RAM layout, drawn in landscape.
//!
//! The GDEY0213B74 has 128 x 250 native RAM (122 columns visible). The board
//! is drawn rotated (`GxEPD2` rotation 1): logical (x, y) in 250 x 122 maps to
//! native (121 - y, x). One bit per pixel, MSB first, 1 = white.

use core::convert::Infallible;

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;

/// Logical (landscape) size.
pub const WIDTH_PIXELS: u32 = 250;
pub const HEIGHT_PIXELS: u32 = 122;

/// Native RAM geometry.
pub const NATIVE_WIDTH_PIXELS: usize = 128;
pub const NATIVE_VISIBLE_WIDTH_PIXELS: usize = 122;
pub const NATIVE_HEIGHT_PIXELS: usize = 250;
const PIXELS_PER_BYTE: usize = 8;
pub const BYTES_PER_ROW: usize = NATIVE_WIDTH_PIXELS / PIXELS_PER_BYTE;
pub const BUFFER_BYTES: usize = BYTES_PER_ROW * NATIVE_HEIGHT_PIXELS; // 4000

/// Eight white pixels.
const WHITE_BYTE: u8 = 0xFF;
/// Bit of the leftmost pixel in a byte (MSB first).
const LEFTMOST_PIXEL_BIT: u8 = 0x80;

pub struct Framebuffer {
    buf: [u8; BUFFER_BYTES],
}

impl Default for Framebuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Framebuffer {
    /// All white.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buf: [WHITE_BYTE; BUFFER_BYTES],
        }
    }

    /// Bytes to send to the controller's RAM
    /// ([`Command::WriteCurrentRam`](crate::epd_commands::Command::WriteCurrentRam) and
    /// [`Command::WritePreviousRam`](crate::epd_commands::Command::WritePreviousRam)).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; BUFFER_BYTES] {
        &self.buf
    }

    /// Byte index and bit mask of logical pixel (x, y), if on the panel.
    fn index(x: u32, y: u32) -> Option<(usize, u8)> {
        if x >= WIDTH_PIXELS || y >= HEIGHT_PIXELS {
            return None;
        }
        let native_x = NATIVE_VISIBLE_WIDTH_PIXELS - 1 - y as usize;
        let native_y = x as usize;
        let byte_index = native_y * BYTES_PER_ROW + native_x / PIXELS_PER_BYTE;
        Some((
            byte_index,
            LEFTMOST_PIXEL_BIT >> (native_x % PIXELS_PER_BYTE),
        ))
    }

    /// Whether the logical pixel is black. Out of range reads as white.
    #[must_use]
    pub fn is_black(&self, x: u32, y: u32) -> bool {
        Self::index(x, y).is_some_and(|(byte_index, bit)| self.buf[byte_index] & bit == 0)
    }

    pub fn set(&mut self, x: u32, y: u32, black: bool) {
        if let Some((byte_index, bit)) = Self::index(x, y) {
            if black {
                self.buf[byte_index] &= !bit;
            } else {
                self.buf[byte_index] |= bit;
            }
        }
    }
}

impl OriginDimensions for Framebuffer {
    fn size(&self) -> Size {
        Size::new(WIDTH_PIXELS, HEIGHT_PIXELS)
    }
}

impl DrawTarget for Framebuffer {
    type Color = BinaryColor;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            // negative coordinates are off-panel
            if let (Ok(x), Ok(y)) = (u32::try_from(point.x), u32::try_from(point.y)) {
                self.set(x, y, color.is_on());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Byte holding logical bottom-right (249, 121) = native (0, 249).
    const BOTTOM_RIGHT_BYTE: usize = 249 * BYTES_PER_ROW;
    const MOCK_POINT: Point = Point::new(10, 20);

    fn is_all_white(framebuffer: &Framebuffer) -> bool {
        framebuffer
            .as_bytes()
            .iter()
            .all(|&byte| byte == WHITE_BYTE)
    }

    #[test]
    fn starts_white_at_panel_size() {
        // act
        let framebuffer = Framebuffer::default();

        // assert
        assert!(is_all_white(&framebuffer));
        assert_eq!(framebuffer.size(), Size::new(250, 122));
    }

    #[test]
    fn top_left_maps_to_the_last_visible_native_column() {
        // arrange
        let mut framebuffer = Framebuffer::new();

        // act
        framebuffer.set(0, 0, true);

        // assert
        // logical top-left -> native column 121, row 0 -> byte 15, bit 0x40
        assert_eq!(framebuffer.as_bytes()[15], !0x40);
        assert!(framebuffer.is_black(0, 0));
    }

    #[test]
    fn bottom_right_maps_to_the_first_native_column_of_the_last_row() {
        // arrange
        let mut framebuffer = Framebuffer::new();

        // act
        framebuffer.set(249, 121, true);

        // assert
        assert_eq!(framebuffer.as_bytes()[BOTTOM_RIGHT_BYTE], 0x7F);
    }

    #[test]
    fn set_white_clears_a_black_pixel() {
        // arrange
        let mut framebuffer = Framebuffer::new();
        framebuffer.set(249, 121, true);

        // act
        framebuffer.set(249, 121, false);

        // assert
        assert_eq!(framebuffer.as_bytes()[BOTTOM_RIGHT_BYTE], WHITE_BYTE);
    }

    #[test]
    fn out_of_range_is_ignored() {
        // arrange
        let mut framebuffer = Framebuffer::new();

        // act
        framebuffer.set(250, 0, true);
        framebuffer.set(0, 122, true);
        Pixel(Point::new(-1, 5), BinaryColor::On)
            .draw(&mut framebuffer)
            .unwrap();
        Pixel(Point::new(5, -1), BinaryColor::On)
            .draw(&mut framebuffer)
            .unwrap();

        // assert
        assert!(!framebuffer.is_black(250, 0));
        assert!(is_all_white(&framebuffer));
    }

    #[test]
    fn draw_target_sets_pixels() {
        // arrange
        let mut framebuffer = Framebuffer::new();

        // act
        Pixel(MOCK_POINT, BinaryColor::On)
            .draw(&mut framebuffer)
            .unwrap();

        // assert
        assert!(framebuffer.is_black(10, 20));
    }

    #[test]
    fn draw_target_resets_pixels() {
        // arrange
        let mut framebuffer = Framebuffer::new();
        Pixel(MOCK_POINT, BinaryColor::On)
            .draw(&mut framebuffer)
            .unwrap();

        // act
        Pixel(MOCK_POINT, BinaryColor::Off)
            .draw(&mut framebuffer)
            .unwrap();

        // assert
        assert!(!framebuffer.is_black(10, 20));
    }
}
