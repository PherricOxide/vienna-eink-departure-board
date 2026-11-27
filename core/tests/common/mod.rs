//! Shared by the screenshot and live API tests.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use departure_board_core::framebuffer::{Framebuffer, HEIGHT_PIXELS, WIDTH_PIXELS};

/// 8-bit grayscale PNG values.
const BLACK_GRAY: u8 = 0;
const WHITE_GRAY: u8 = 255;

/// Save `framebuffer` as the panel shows it, black on white.
pub fn write_png(framebuffer: &Framebuffer, file_path: &Path) {
    let file = BufWriter::new(
        File::create(file_path).unwrap_or_else(|error| panic!("{}: {error}", file_path.display())),
    );
    let mut encoder = png::Encoder::new(file, WIDTH_PIXELS, HEIGHT_PIXELS);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = (0..HEIGHT_PIXELS)
        .flat_map(|y| (0..WIDTH_PIXELS).map(move |x| (x, y)))
        .map(|(x, y)| {
            if framebuffer.is_black(x, y) {
                BLACK_GRAY
            } else {
                WHITE_GRAY
            }
        })
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}
