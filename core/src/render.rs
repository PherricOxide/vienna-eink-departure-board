//! Draws [`DisplayReadyData`] onto any 1-bit embedded-graphics target (the panel's
//! [`Framebuffer`](crate::framebuffer::Framebuffer) on the device, the same
//! framebuffer → PNG in the simulator). Layout and typography only: what to
//! show is already decided in the data.

// No wording here beyond fixed row decorations ("-> ", " min", " - ").

use core::fmt::Write;

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use heapless::String;
use u8g2_fonts::types::{FontColor, VerticalPosition};
use u8g2_fonts::{Error, FontRenderer, fonts};

use crate::display_ready_data::{DirectionRow, DisplayReadyData, Header, NIGHT_MODE_TEXT};
use crate::framebuffer::{HEIGHT_PIXELS, WIDTH_PIXELS};

const MARGIN: i32 = 4;
const HEADER_BASELINE: i32 = 16;
const SEPARATOR_Y: i32 = 22;
const ROW_PITCH: i32 = 50;
const LABEL_BASELINE: i32 = 40;
const TIMES_BASELINE: i32 = 68;
const NIGHT_BASELINE: i32 = 55;
/// Message screens: first title baseline, pitch between wrapped lines of
/// text, title → detail pitch.
const MESSAGE_BASELINE: i32 = 40;
const MESSAGE_LINE_PITCH: i32 = 20;
const MESSAGE_GAP: i32 = 30;
const SEPARATOR_THICKNESS_PIXELS: u32 = 1;

/// Widest header clock, for laying out the header title beside it.
const WIDEST_CLOCK: &str = "00:00";
/// Widest minutes field, for aligning the wall-clock column.
const WIDEST_MINUTES: &str = "00 min";
/// Fits "{minutes} min" for any `u32` minutes.
const MINUTES_TEXT_BYTES: usize = 16;

const FONT_HEADER: FontRenderer = font::<fonts::u8g2_font_helvR12_tf>();
const FONT_BOLD: FontRenderer = font::<fonts::u8g2_font_helvB12_tf>();
const FONT_TIMES: FontRenderer = font::<fonts::u8g2_font_helvB24_tf>();

const fn font<F: u8g2_fonts::Font<FontDataType = &'static [u8]>>() -> FontRenderer {
    // characters missing from the font (non-Latin-1) are skipped, not fatal
    FontRenderer::new::<F>().with_ignore_unknown_chars(true)
}

/// Smallest gap between the header title and the clock.
const TITLE_GAP: i32 = 6;

const _: () = assert!(WIDTH_PIXELS <= i32::MAX as u32);
const _: () = assert!(HEIGHT_PIXELS <= i32::MAX as u32);
#[allow(clippy::cast_possible_wrap, reason = "const-asserted above")]
const PANEL_WIDTH: i32 = WIDTH_PIXELS as i32;
#[allow(clippy::cast_possible_wrap, reason = "const-asserted above")]
const PANEL_HEIGHT: i32 = HEIGHT_PIXELS as i32;

// The second row's baseline must stay on the panel.
const _: () = assert!(TIMES_BASELINE + ROW_PITCH < PANEL_HEIGHT);
/// Width available to wrapped message text, inside the margins.
const TEXT_WIDTH: i32 = PANEL_WIDTH - 2 * MARGIN;

/// Draw `data` onto `target`.
///
/// # Errors
///
/// Whatever error the draw target reports.
pub fn render<D>(data: &DisplayReadyData, target: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    target.clear(BinaryColor::Off)?;
    match data {
        DisplayReadyData::UpcomingArrivals { header, rows } => {
            draw_header(target, header)?;
            let row_offsets = (0..).map(|row| row * ROW_PITCH);
            for (direction_row, row_offset) in rows.iter().zip(row_offsets) {
                draw_direction_row(target, direction_row, row_offset)?;
            }
        }
        DisplayReadyData::NightMode { header } => {
            draw_header(target, header)?;
            draw_text(target, &FONT_BOLD, NIGHT_MODE_TEXT, MARGIN, NIGHT_BASELINE)?;
        }
        DisplayReadyData::HeaderOnly { header } => draw_header(target, header)?,
        DisplayReadyData::Message { title, detail } => {
            let title_end = draw_wrapped(target, &FONT_BOLD, title, MESSAGE_BASELINE, TEXT_WIDTH)?;
            let detail_baseline = title_end + MESSAGE_GAP;
            draw_wrapped(target, &FONT_HEADER, detail, detail_baseline, TEXT_WIDTH)?;
        }
    }
    Ok(())
}

/// "-> {towards}", and below it "{minutes} min - {HH:MM}" with the wall
/// clock in [`time_column`], `row_offset` px below the first row.
fn draw_direction_row<D>(
    target: &mut D,
    direction_row: &DirectionRow,
    row_offset: i32,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let label_baseline = LABEL_BASELINE + row_offset;
    let towards_x = draw_text(target, &FONT_BOLD, "-> ", MARGIN, label_baseline)?;
    draw_text(
        target,
        &FONT_BOLD,
        &direction_row.towards,
        towards_x,
        label_baseline,
    )?;
    if let Some(next_departure) = &direction_row.next_departure {
        let times_baseline = TIMES_BASELINE + row_offset;
        let mut minutes_text: String<MINUTES_TEXT_BYTES> = String::new();
        let _ = write!(minutes_text, "{} min", next_departure.minutes); // u32 always fits
        draw_text(target, &FONT_TIMES, &minutes_text, MARGIN, times_baseline)?;
        let departs_at_x = draw_text(target, &FONT_TIMES, " - ", time_column(), times_baseline)?;
        draw_text(
            target,
            &FONT_TIMES,
            &next_departure.departs_at,
            departs_at_x,
            times_baseline,
        )?;
    }
    Ok(())
}

/// x of the wall-clock column: just past the widest minutes field, so rows
/// align for 1- and 2-digit minutes.
fn time_column() -> i32 {
    MARGIN + advance(&FONT_TIMES, WIDEST_MINUTES)
}

/// Horizontal advance of `text` in `font`.
fn advance(font: &FontRenderer, text: &str) -> i32 {
    font.get_rendered_dimensions(text, Point::zero(), VerticalPosition::Baseline)
        .map_or(0, |dimensions| dimensions.advance.x)
}

/// Whether `header_title` leaves [`TITLE_GAP`] before the widest header
/// clock ([`WIDEST_CLOCK`]) on the panel.
#[must_use]
pub fn title_fits(header_title: &str) -> bool {
    MARGIN + advance(&FONT_HEADER, header_title) + TITLE_GAP <= clock_start_x(WIDEST_CLOCK)
}

/// x where the right-aligned clock starts.
fn clock_start_x(clock: &str) -> i32 {
    PANEL_WIDTH - advance(&FONT_BOLD, clock) - MARGIN
}

fn draw_header<D>(target: &mut D, header: &Header) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    draw_text(target, &FONT_HEADER, header.title, MARGIN, HEADER_BASELINE)?;
    let clock_start = clock_start_x(&header.clock);
    draw_text(
        target,
        &FONT_BOLD,
        &header.clock,
        clock_start,
        HEADER_BASELINE,
    )?;
    Rectangle::new(
        Point::new(0, SEPARATOR_Y),
        Size::new(WIDTH_PIXELS, SEPARATOR_THICKNESS_PIXELS),
    )
    .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
    .draw(target)
}

/// Draw `text` word-wrapped to `max_width` px, the first displayed line on
/// `first_baseline` and each further one [`MESSAGE_LINE_PITCH`] below;
/// returns the last displayed line's baseline. A word wider than
/// `max_width` gets a displayed line of its own.
fn draw_wrapped<D>(
    target: &mut D,
    font: &FontRenderer,
    text: &str,
    first_baseline: i32,
    max_width: i32,
) -> Result<i32, D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let mut rest = text.trim_start();
    let mut baseline = first_baseline;
    loop {
        let line_len = displayed_line_len(font, rest, max_width);
        draw_text(target, font, &rest[..line_len], MARGIN, baseline)?;
        rest = rest[line_len..].trim_start();
        if rest.is_empty() {
            return Ok(baseline);
        }
        baseline += MESSAGE_LINE_PITCH;
    }
}

/// Byte length of the longest run of whole words of `text` that fits
/// `max_width` on one displayed line, or the first word if none does.
fn displayed_line_len(font: &FontRenderer, text: &str, max_width: i32) -> usize {
    let mut word_ends = text.match_indices(' ').map(|(i, _)| i).chain([text.len()]);
    let first_word_end = word_ends.next().unwrap_or(text.len());
    word_ends
        .take_while(|&i| advance(font, &text[..i]) <= max_width)
        .last()
        .unwrap_or(first_word_end)
}

/// Draw `text` with its baseline at `baseline`, starting at `x`; returns the
/// x where following text goes.
fn draw_text<D>(
    target: &mut D,
    font: &FontRenderer,
    text: &str,
    x: i32,
    baseline: i32,
) -> Result<i32, D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let color = FontColor::Transparent(BinaryColor::On);
    match font.render(
        text,
        Point::new(x, baseline),
        VerticalPosition::Baseline,
        color,
        target,
    ) {
        Ok(dimensions) => Ok(x + dimensions.advance.x),
        Err(Error::DisplayError(error)) => Err(error),
        // unknown glyphs are ignored and the color is transparent, so the
        // other variants can't happen; draw nothing rather than fail
        Err(_) => Ok(x),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::display_ready_data::NextDeparture;
    use crate::framebuffer::Framebuffer;
    use crate::text::truncated;
    use embedded_graphics::primitives::Rectangle;

    /// Lowest pixel row of the header.
    const HEADER_BOTTOM: i32 = 20;

    const MOCK_HEADER_TITLE: &str = "U1 Stephansplatz";
    const MOCK_OTHER_HEADER_TITLE: &str = "13A Kliebergasse";
    const MOCK_CLOCK: &str = "15:50";
    const MOCK_TOWARDS: &str = "A";
    /// A direction row: destination, and next departure's minutes and wall clock.
    type MockRow<'a> = (&'a str, Option<(u32, &'a str)>);
    /// One direction, one departure in a minute.
    const MOCK_ONE_DEPARTURE: &[MockRow] = &[(MOCK_TOWARDS, Some((1, "15:51")))];
    const MOCK_BOTH_DIRECTIONS: &[MockRow] = &[
        ("Leopoldau", Some((2, "15:52"))),
        ("Oberlaa", Some((12, "16:02"))),
    ];
    const MOCK_MESSAGE_TITLE: &str = "x";
    const MOCK_MESSAGE_DETAIL: &str = "y";

    fn mock_upcoming_arrivals<'a>(header_title: &'a str, rows: &[MockRow]) -> DisplayReadyData<'a> {
        DisplayReadyData::UpcomingArrivals {
            header: Header {
                title: header_title,
                clock: truncated(MOCK_CLOCK),
            },
            rows: rows
                .iter()
                .map(|&(towards, next_departure)| DirectionRow {
                    towards: truncated(towards),
                    next_departure: next_departure.map(|(minutes, departs_at)| NextDeparture {
                        minutes,
                        departs_at: truncated(departs_at),
                    }),
                })
                .collect(),
        }
    }

    /// `data` rendered onto a fresh framebuffer.
    fn rendered(data: &DisplayReadyData) -> Framebuffer {
        let mut framebuffer = Framebuffer::new();
        render(data, &mut framebuffer).unwrap();
        framebuffer
    }

    fn black_pixels_in(framebuffer: &Framebuffer, region: Rectangle) -> usize {
        region
            .points()
            .filter(|point| {
                let pixel_x = u32::try_from(point.x).unwrap();
                let pixel_y = u32::try_from(point.y).unwrap();
                framebuffer.is_black(pixel_x, pixel_y)
            })
            .count()
    }

    /// Full-width band of pixel rows `top..=bottom`.
    fn band(top: i32, bottom: i32) -> Rectangle {
        Rectangle::with_corners(Point::new(0, top), Point::new(PANEL_WIDTH - 1, bottom))
    }

    /// Target whose writes fail, to prove errors propagate.
    struct Broken;
    impl OriginDimensions for Broken {
        fn size(&self) -> Size {
            Size::new(WIDTH_PIXELS, HEIGHT_PIXELS)
        }
    }
    impl DrawTarget for Broken {
        type Color = BinaryColor;
        type Error = ();
        fn draw_iter<I: IntoIterator<Item = Pixel<BinaryColor>>>(
            &mut self,
            _: I,
        ) -> Result<(), ()> {
            Err(())
        }
        fn clear(&mut self, _: BinaryColor) -> Result<(), ()> {
            Ok(())
        }
    }

    #[test]
    fn test_constants_match_panel() {
        // assert
        assert_eq!(PANEL_WIDTH, 250);
        assert_eq!(u32::try_from(PANEL_WIDTH), Ok(WIDTH_PIXELS));
        assert_eq!(u32::try_from(PANEL_HEIGHT), Ok(HEIGHT_PIXELS));
    }

    // ---- upcoming arrivals --------------------------------------------------------------------

    #[test]
    fn upcoming_arrivals_layout_fits_and_draws_both_rows() {
        // arrange
        let data = mock_upcoming_arrivals(MOCK_HEADER_TITLE, MOCK_BOTH_DIRECTIONS);

        // act
        let framebuffer = rendered(&data);

        // assert
        // separator is a full-width line
        assert_eq!(
            black_pixels_in(&framebuffer, band(SEPARATOR_Y, SEPARATOR_Y)),
            250
        );
        assert!(black_pixels_in(&framebuffer, band(SEPARATOR_Y + 1, TIMES_BASELINE)) > 100);
        assert!(black_pixels_in(&framebuffer, band(TIMES_BASELINE + 1, PANEL_HEIGHT - 1)) > 100);
        // wall-clock column has ink in both rows
        let first_row_clock = Rectangle::with_corners(
            Point::new(time_column(), TIMES_BASELINE - 20),
            Point::new(PANEL_WIDTH - 1, TIMES_BASELINE),
        );
        let second_row_clock = first_row_clock.translate(Point::new(0, ROW_PITCH));
        assert!(black_pixels_in(&framebuffer, first_row_clock) > 50);
        assert!(black_pixels_in(&framebuffer, second_row_clock) > 50);
    }

    #[test]
    fn time_column_aligns_one_and_two_digit_minutes() {
        // act
        let column = time_column();

        // assert
        assert!(advance(&FONT_TIMES, "2 min") < column - MARGIN);
        assert_eq!(column, MARGIN + advance(&FONT_TIMES, "00 min"));
        // wide enough for " - HH:MM" to fit on the panel
        assert!(column + advance(&FONT_TIMES, " - 23:59") <= PANEL_WIDTH);
    }

    #[test]
    fn clock_ends_at_the_right_margin() {
        // act
        let framebuffer = rendered(&mock_upcoming_arrivals(
            MOCK_HEADER_TITLE,
            MOCK_ONE_DEPARTURE,
        ));

        // assert
        let margin = Rectangle::with_corners(
            Point::new(PANEL_WIDTH - MARGIN, 0),
            Point::new(PANEL_WIDTH - 1, HEADER_BOTTOM),
        );
        let clock_end = Rectangle::with_corners(
            Point::new(PANEL_WIDTH - MARGIN - 3, 0),
            Point::new(PANEL_WIDTH - MARGIN - 1, HEADER_BOTTOM),
        );
        assert_eq!(black_pixels_in(&framebuffer, margin), 0);
        assert!(black_pixels_in(&framebuffer, clock_end) > 0);
    }

    #[test]
    fn title_changes_only_the_title_area() {
        // arrange
        let default_data = mock_upcoming_arrivals(MOCK_HEADER_TITLE, MOCK_ONE_DEPARTURE);
        let other_data = mock_upcoming_arrivals(MOCK_OTHER_HEADER_TITLE, MOCK_ONE_DEPARTURE);

        // act
        let default_title = rendered(&default_data);
        let other_title = rendered(&other_data);

        // assert
        let differs = |region: Rectangle| {
            region.points().any(|point| {
                let pixel_x = u32::try_from(point.x).unwrap();
                let pixel_y = u32::try_from(point.y).unwrap();
                default_title.is_black(pixel_x, pixel_y) != other_title.is_black(pixel_x, pixel_y)
            })
        };
        let title_area = Rectangle::with_corners(Point::new(0, 0), Point::new(150, HEADER_BOTTOM));
        let clock_area = Rectangle::with_corners(
            Point::new(190, 0),
            Point::new(PANEL_WIDTH - 1, HEADER_BOTTOM),
        );
        assert!(differs(title_area));
        assert!(!differs(clock_area));
    }

    #[test]
    fn row_without_next_departure_draws_only_the_label() {
        // arrange
        let data = mock_upcoming_arrivals(MOCK_HEADER_TITLE, &[(MOCK_TOWARDS, None)]);

        // act
        let framebuffer = rendered(&data);

        // assert
        assert!(black_pixels_in(&framebuffer, band(SEPARATOR_Y + 1, LABEL_BASELINE)) > 0);
        assert_eq!(
            black_pixels_in(&framebuffer, band(LABEL_BASELINE + 4, PANEL_HEIGHT - 1)),
            0
        );
    }

    #[test]
    fn unknown_glyphs_are_skipped() {
        // arrange
        let data = mock_upcoming_arrivals(MOCK_HEADER_TITLE, &[("Grätzl ☃", Some((1, "15:51")))]);

        // act
        rendered(&data);

        // assert
        assert_eq!(advance(&FONT_BOLD, "☃"), 0);
    }

    // ---- title fit ------------------------------------------------------------------

    #[test]
    fn default_and_empty_titles_fit() {
        // act
        let fits = [title_fits(MOCK_HEADER_TITLE), title_fits("")];

        // assert
        assert_eq!(fits, [true, true]);
    }

    #[test]
    fn title_fits_exactly_while_within_room() {
        // arrange
        let room = clock_start_x(WIDEST_CLOCK) - TITLE_GAP - MARGIN;
        let mut header_title = std::string::String::new();

        // grow a header title one glyph at a time
        while advance(&FONT_HEADER, &header_title) <= room {
            // act
            let fits = title_fits(&header_title);

            // assert
            assert!(fits, "{header_title}");
            header_title.push('m');
        }

        // act
        let fits = title_fits(&header_title);

        // assert
        assert!(!fits, "{header_title}");
    }

    #[test]
    fn clock_is_right_aligned() {
        // act
        let clock_start = clock_start_x(WIDEST_CLOCK);

        // assert
        assert_eq!(
            clock_start,
            PANEL_WIDTH - MARGIN - advance(&FONT_BOLD, "00:00")
        );
    }

    // ---- night mode and messages -------------------------------------------------

    #[test]
    fn night_mode_has_a_header_and_one_line_of_text() {
        // act
        let framebuffer = rendered(&DisplayReadyData::night_mode(MOCK_HEADER_TITLE));

        // assert
        assert_eq!(
            black_pixels_in(&framebuffer, band(SEPARATOR_Y, SEPARATOR_Y)),
            250
        );
        assert!(black_pixels_in(&framebuffer, band(40, 60)) > 50);
        assert_eq!(black_pixels_in(&framebuffer, band(70, PANEL_HEIGHT - 1)), 0);
        // the text stays inside the right margin
        let margin = Rectangle::with_corners(
            Point::new(PANEL_WIDTH - MARGIN, SEPARATOR_Y + 1),
            Point::new(PANEL_WIDTH - 1, PANEL_HEIGHT - 1),
        );
        assert_eq!(black_pixels_in(&framebuffer, margin), 0);
    }

    #[test]
    fn header_only_draws_nothing_below_the_separator() {
        // act
        let framebuffer = rendered(&DisplayReadyData::header_only(MOCK_HEADER_TITLE));

        // assert
        assert!(black_pixels_in(&framebuffer, band(0, HEADER_BOTTOM)) > 50);
        assert_eq!(
            black_pixels_in(&framebuffer, band(SEPARATOR_Y, SEPARATOR_Y)),
            250
        );
        assert_eq!(
            black_pixels_in(&framebuffer, band(SEPARATOR_Y + 1, PANEL_HEIGHT - 1)),
            0
        );
    }

    #[test]
    fn message_has_no_header_and_two_lines_of_text() {
        // arrange
        let data = DisplayReadyData::message("WiFi", "connecting...");

        // act
        let framebuffer = rendered(&data);

        // assert
        assert_eq!(
            black_pixels_in(&framebuffer, band(SEPARATOR_Y, SEPARATOR_Y)),
            0,
            "no header on messages"
        );
        assert!(black_pixels_in(&framebuffer, band(25, 42)) > 20);
        assert!(black_pixels_in(&framebuffer, band(55, 72)) > 20);
    }

    #[test]
    fn displayed_lines_break_at_the_last_word_that_fits() {
        // arrange
        let font = &FONT_BOLD;
        let text = "aa bb cc";
        let width = |words: &str| advance(font, words);
        let cases = [
            (text, width("aa bb cc"), 8),
            (text, width("aa bb cc") - 1, 5),
            (text, width("aa bb"), 5),
            (text, width("aa bb") - 1, 2),
            // nothing fits: the first word anyway
            (text, 0, 2),
            ("abc", 0, 3),
            ("", 0, 0),
        ];

        for (text, max_width, expected_len) in cases {
            // act
            let line_len = displayed_line_len(font, text, max_width);

            // assert
            assert_eq!(line_len, expected_len, "{text:?} in {max_width} px");
        }
    }

    #[test]
    fn long_message_titles_wrap_onto_more_displayed_lines() {
        // arrange
        let data =
            DisplayReadyData::message("Connection attempt 99999 failed.", "Retrying in 30 seconds");

        // act
        let framebuffer = rendered(&data);

        // assert
        // nothing touches the margins
        let bottom = PANEL_HEIGHT - 1;
        let margins = [
            Rectangle::with_corners(Point::new(0, 0), Point::new(MARGIN - 1, bottom)),
            Rectangle::with_corners(
                Point::new(PANEL_WIDTH - MARGIN, 0),
                Point::new(PANEL_WIDTH - 1, bottom),
            ),
        ];
        assert!(
            margins
                .iter()
                .all(|&margin| black_pixels_in(&framebuffer, margin) == 0)
        );
        assert_eq!(TEXT_WIDTH, PANEL_WIDTH - 2 * MARGIN);
        // title on two displayed lines, detail one further down
        let displayed_line = |baseline: i32| band(baseline - 12, baseline);
        assert!(black_pixels_in(&framebuffer, displayed_line(MESSAGE_BASELINE)) > 20);
        let second_title_line = MESSAGE_BASELINE + MESSAGE_LINE_PITCH;
        assert!(black_pixels_in(&framebuffer, displayed_line(second_title_line)) > 20);
        let detail = second_title_line + MESSAGE_GAP;
        assert!(black_pixels_in(&framebuffer, displayed_line(detail)) > 20);
        assert_eq!(black_pixels_in(&framebuffer, band(detail + 4, bottom)), 0);
    }

    #[test]
    fn redraw_clears_previous_content() {
        // arrange
        let message = DisplayReadyData::message(MOCK_MESSAGE_TITLE, MOCK_MESSAGE_DETAIL);
        let mut framebuffer = rendered(&mock_upcoming_arrivals(
            MOCK_HEADER_TITLE,
            MOCK_ONE_DEPARTURE,
        ));

        // act
        render(&message, &mut framebuffer).unwrap();

        // assert
        let fresh = rendered(&message);
        assert_eq!(framebuffer.as_bytes(), fresh.as_bytes());
    }

    // ---- draw errors ----------------------------------------------------------------

    #[test]
    fn render_errors_propagate() {
        // act
        let result = render(
            &DisplayReadyData::night_mode(MOCK_HEADER_TITLE),
            &mut Broken,
        );

        // assert
        assert_eq!(result, Err(()));
    }

    #[test]
    fn draw_text_errors_propagate() {
        // act
        let result = draw_text(&mut Broken, &FONT_BOLD, "x", 0, 10);

        // assert
        assert_eq!(result, Err(()));
    }

    #[test]
    fn whitespace_draws_nothing_so_it_cannot_fail() {
        // act
        let result = draw_text(&mut Broken, &FONT_BOLD, " ", 0, 10);

        // assert
        assert_eq!(result, Ok(advance(&FONT_BOLD, " ")));
    }
}
