//! SSD1680 command sequences for the GDEY0213B74 (Waveshare 2.13" B/W),
//! ported from `GxEPD2`'s `GxEPD2_213_GDEY0213B74.cpp`.
//!
//! The sequences are data so they can be unit-tested on the host; the
//! firmware's driver just interprets each [`Op`] over SPI + GPIO.

// What to send the panel, not how: SPI, GPIO and timers belong in firmware/src/epd_driver.rs.

use crate::framebuffer::{BYTES_PER_ROW, NATIVE_HEIGHT_PIXELS};

/// SSD1680 command opcodes, named after the command table of the datasheet:
/// <https://cdn-learn.adafruit.com/assets/assets/000/097/631/original/SSD1680_Datasheet.pdf>
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    DriverOutputControl = 0x01,
    DeepSleepMode = 0x10,
    DataEntryMode = 0x11,
    SoftwareReset = 0x12,
    TemperatureSensorControl = 0x18,
    WriteTemperatureRegister = 0x1A,
    /// Run the sequence chosen by [`Command::DisplayUpdateControl2`].
    MasterActivation = 0x20,
    DisplayUpdateControl1 = 0x21,
    DisplayUpdateControl2 = 0x22,
    /// The datasheet's "Write RAM (Black White)": the image to show.
    WriteCurrentRam = 0x24,
    /// The datasheet's "Write RAM (RED)": on a black/white panel, the image
    /// the refresh starts from.
    WritePreviousRam = 0x26,
    BorderWaveform = 0x3C,
    /// RAM x start/end, in bytes.
    RamXRange = 0x44,
    /// RAM y start/end, in rows.
    RamYRange = 0x45,
    RamXCounter = 0x4E,
    RamYCounter = 0x4F,
}

/// One step of talking to the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Drive the RST line (active low) high: controller runs.
    ResetHigh,
    /// Drive the RST line low: controller held in reset.
    ResetLow,
    /// Byte sent with DC low.
    Command(Command),
    /// Bytes sent with DC high.
    Data(&'static [u8]),
    /// Send the whole framebuffer with DC high.
    FrameBuffer,
    /// Send the frame on the panel, the one before the framebuffer, with DC high.
    ShownFrame,
    DelayMs(u32),
    /// Wait until BUSY goes low (at most `timeout_ms`).
    WaitBusy {
        timeout_ms: u32,
    },
}

/// The .ino's `display.init(115200, false, 20, false)` reset duration.
const RESET_PULSE_MS: u32 = 20;
/// `GxEPD2`'s wait after reset and after [`Command::SoftwareReset`]
/// ("10ms according to specs").
const SETTLE_MS: u32 = 10;
/// `GxEPD2` busy timeout.
const BUSY_TIMEOUT_MS: u32 = 10_000;

// Command parameters, from the datasheet's command table.
/// [`Command::DataEntryMode`]: x increments, y decrements (`GxEPD2`'s init
/// value; [`RAM_AREA`] replaces it).
const DATA_ENTRY_X_INCREMENT_Y_DECREMENT: u8 = 0x01;
/// [`Command::DataEntryMode`]: x and y increment.
const DATA_ENTRY_X_INCREMENT_Y_INCREMENT: u8 = 0x03;
/// [`Command::DriverOutputControl`] third byte: default gate scan order.
const GATE_SCAN_DEFAULT: u8 = 0x00;
/// [`Command::BorderWaveform`]: the border follows LUT 1.
const BORDER_FOLLOWS_LUT_1: u8 = 0x05;
/// [`Command::DisplayUpdateControl1`]: RAM contents used as is.
const UPDATE_NORMAL_RAM: u8 = 0x00;
/// [`Command::DisplayUpdateControl1`]: source outputs S8 to S167.
const SOURCE_OUTPUT_S8_TO_S167: u8 = 0x80;
/// [`Command::TemperatureSensorControl`]: the built-in sensor.
const INTERNAL_TEMPERATURE_SENSOR: u8 = 0x80;
/// [`Command::WriteTemperatureRegister`]: claim 100 °C so the controller
/// loads its fastest waveform (`GxEPD2`'s `useFastFullUpdate`).
const FAST_UPDATE_TEMPERATURE_CELSIUS: u8 = 100;
/// [`Command::DisplayUpdateControl2`]: full update with the written
/// temperature instead of the sensor's, then analog and clock off.
const FAST_FULL_UPDATE_SEQUENCE: u8 = 0xD7;
/// [`Command::DisplayUpdateControl2`]: display mode 2 update, which only
/// drives the pixels that differ between previous and current RAM, with the
/// sensor's temperature, then analog and clock off (Waveshare's
/// `EPD_2in13_V4_TurnOnDisplay_Partial`).
const PARTIAL_UPDATE_SEQUENCE: u8 = 0xFF;
/// [`Command::DeepSleepMode`]: deep sleep mode 1.
const DEEP_SLEEP_MODE_1: u8 = 0x01;

// Panel geometry as the controller's byte-wide RAM addresses. The asserts
// make the narrowing casts below provably lossless at compile time.
const _: () = assert!(BYTES_PER_ROW - 1 <= u8::MAX as usize);
const _: () = assert!(NATIVE_HEIGHT_PIXELS - 1 <= u16::MAX as usize);
#[allow(clippy::cast_possible_truncation, reason = "const-asserted above")]
const LAST_COL_BYTE: u8 = (BYTES_PER_ROW - 1) as u8;
#[allow(clippy::cast_possible_truncation, reason = "const-asserted above")]
const LAST_ROW: u16 = (NATIVE_HEIGHT_PIXELS - 1) as u16;
const LAST_ROW_LE: [u8; 2] = LAST_ROW.to_le_bytes();
const FIRST_COL_BYTE: u8 = 0;
const FIRST_ROW_LE: [u8; 2] = 0u16.to_le_bytes();

/// Whole-RAM window, x/y increasing (`_setPartialRamArea(0, 0, WIDTH, HEIGHT)`).
const RAM_AREA: [Op; 10] = [
    Op::Command(Command::DataEntryMode),
    Op::Data(&[DATA_ENTRY_X_INCREMENT_Y_INCREMENT]),
    Op::Command(Command::RamXRange),
    Op::Data(&[FIRST_COL_BYTE, LAST_COL_BYTE]),
    Op::Command(Command::RamYRange),
    Op::Data(&[
        FIRST_ROW_LE[0],
        FIRST_ROW_LE[1],
        LAST_ROW_LE[0],
        LAST_ROW_LE[1],
    ]),
    Op::Command(Command::RamXCounter),
    Op::Data(&[FIRST_COL_BYTE]),
    Op::Command(Command::RamYCounter),
    Op::Data(&FIRST_ROW_LE),
];

/// Reset and configure the controller (`init()` + `_InitDisplay()`). The
/// reset is Waveshare's "clever" one: high, low for the pulse, high again
/// for the pulse (`GxEPD2` waits at least 10 ms; the pulse is longer).
const INIT: [Op; 19] = [
    Op::ResetHigh,
    Op::DelayMs(SETTLE_MS),
    Op::ResetLow,
    Op::DelayMs(RESET_PULSE_MS),
    Op::ResetHigh,
    Op::DelayMs(RESET_PULSE_MS),
    Op::DelayMs(SETTLE_MS),
    Op::Command(Command::SoftwareReset),
    Op::DelayMs(SETTLE_MS),
    // multiplex ratio = gate lines - 1, the same number as the last row
    Op::Command(Command::DriverOutputControl),
    Op::Data(&[LAST_ROW_LE[0], LAST_ROW_LE[1], GATE_SCAN_DEFAULT]),
    Op::Command(Command::DataEntryMode),
    Op::Data(&[DATA_ENTRY_X_INCREMENT_Y_DECREMENT]),
    Op::Command(Command::BorderWaveform),
    Op::Data(&[BORDER_FOLLOWS_LUT_1]),
    Op::Command(Command::DisplayUpdateControl1),
    Op::Data(&[UPDATE_NORMAL_RAM, SOURCE_OUTPUT_S8_TO_S167]),
    Op::Command(Command::TemperatureSensorControl),
    Op::Data(&[INTERNAL_TEMPERATURE_SENSOR]),
];

/// Write the image to both "previous" and "current" RAM so the full refresh
/// has no ghost (`writeImageForFullRefresh`).
const WRITE_BOTH_RAMS: [Op; 2] = [Op::Command(Command::WritePreviousRam), Op::FrameBuffer];
const WRITE_CURRENT_RAM: [Op; 2] = [Op::Command(Command::WriteCurrentRam), Op::FrameBuffer];

/// Fast full refresh (`_Update_Full` with `useFastFullUpdate`), ~1.7 s.
const UPDATE_FULL: [Op; 6] = [
    Op::Command(Command::WriteTemperatureRegister),
    Op::Data(&[FAST_UPDATE_TEMPERATURE_CELSIUS]),
    Op::Command(Command::DisplayUpdateControl2),
    Op::Data(&[FAST_FULL_UPDATE_SEQUENCE]),
    Op::Command(Command::MasterActivation),
    Op::WaitBusy {
        timeout_ms: BUSY_TIMEOUT_MS,
    },
];

/// Partial refresh (`_Update_Part`), without the full refresh's black/white
/// flashing.
const UPDATE_PARTIAL: [Op; 4] = [
    Op::Command(Command::DisplayUpdateControl2),
    Op::Data(&[PARTIAL_UPDATE_SEQUENCE]),
    Op::Command(Command::MasterActivation),
    Op::WaitBusy {
        timeout_ms: BUSY_TIMEOUT_MS,
    },
];

/// Deep sleep (`hibernate()`); panel keeps the image with no power.
/// The full update already powered the analog block off.
const HIBERNATE: [Op; 2] = [
    Op::Command(Command::DeepSleepMode),
    Op::Data(&[DEEP_SLEEP_MODE_1]),
];

/// Everything needed to put one frame on the panel and go back to sleep:
/// reset/init → RAM area → previous RAM → RAM area → current RAM → full
/// refresh → deep sleep. Matches one `drawBoard()` of the Arduino version.
pub fn full_refresh() -> impl Iterator<Item = Op> {
    INIT.into_iter()
        .chain(RAM_AREA) // end of _InitDisplay
        .chain(RAM_AREA)
        .chain(WRITE_BOTH_RAMS)
        .chain(RAM_AREA)
        .chain(WRITE_CURRENT_RAM)
        .chain(UPDATE_FULL)
        .chain(HIBERNATE)
}

/// The frame on the panel as the image the refresh starts from. Written on
/// every partial refresh, because previous RAM doesn't survive deep sleep and
/// reset: the old frame's black pixels were left on the panel.
const WRITE_PREVIOUS_RAM_SHOWN_FRAME: [Op; 2] =
    [Op::Command(Command::WritePreviousRam), Op::ShownFrame];

/// Like [`full_refresh`], but only changes the pixels that differ between the
/// shown frame and the framebuffer, without the black/white flashing.
pub fn partial_refresh() -> impl Iterator<Item = Op> {
    INIT.into_iter()
        .chain(RAM_AREA)
        .chain(WRITE_PREVIOUS_RAM_SHOWN_FRAME)
        .chain(RAM_AREA)
        .chain(WRITE_CURRENT_RAM)
        .chain(UPDATE_PARTIAL)
        .chain(HIBERNATE)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    /// Index of the first `wanted` op.
    fn position(ops: &[Op], wanted: Op) -> usize {
        ops.iter().position(|op| *op == wanted).unwrap()
    }

    #[test]
    fn sequence_starts_with_the_reset_pulse() {
        // act
        let ops: Vec<Op> = full_refresh().collect();

        // assert
        assert_eq!(
            ops[..6],
            [
                Op::ResetHigh,
                Op::DelayMs(10),
                Op::ResetLow,
                Op::DelayMs(20),
                Op::ResetHigh,
                Op::DelayMs(20),
            ]
        );
    }

    #[test]
    fn sequences_end_in_deep_sleep() {
        for ops in [
            full_refresh().collect::<Vec<Op>>(),
            partial_refresh().collect(),
        ] {
            // assert
            assert_eq!(
                ops[ops.len() - 2..],
                [Op::Command(Command::DeepSleepMode), Op::Data(&[0x01])]
            );
        }
    }

    #[test]
    fn ram_window_covers_16_bytes_by_250_rows() {
        // act
        let ops: Vec<Op> = full_refresh().collect();

        // assert
        let ram_row_window = position(&ops, Op::Command(Command::RamYRange));
        assert_eq!(ops[ram_row_window + 1], Op::Data(&[0, 0, 249, 0]));
        let ram_column_window = position(&ops, Op::Command(Command::RamXRange));
        assert_eq!(ops[ram_column_window + 1], Op::Data(&[0, 15]));
    }

    #[test]
    fn both_rams_are_written_previous_first_after_a_ram_reset() {
        // act
        let ops: Vec<Op> = full_refresh().collect();

        // assert
        let previous_ram_write = position(&ops, Op::Command(Command::WritePreviousRam));
        let current_ram_write = position(&ops, Op::Command(Command::WriteCurrentRam));
        assert!(previous_ram_write < current_ram_write);
        assert_eq!(ops.iter().filter(|op| **op == Op::FrameBuffer).count(), 2);
        let ram_y_resets = ops
            .iter()
            .filter(|op| **op == Op::Command(Command::RamYCounter));
        assert_eq!(ram_y_resets.count(), 3);
    }

    #[test]
    fn fast_full_update_then_wait() {
        // act
        let ops: Vec<Op> = full_refresh().collect();

        // assert
        let fast_update = position(&ops, Op::Data(&[0xD7]));
        assert_eq!(ops[fast_update + 1], Op::Command(Command::MasterActivation));
        assert_eq!(ops[fast_update + 2], Op::WaitBusy { timeout_ms: 10_000 });
    }

    #[test]
    fn partial_refresh_starts_from_the_shown_frame() {
        // act
        let ops: Vec<Op> = partial_refresh().collect();

        // assert
        let previous_ram_write = position(&ops, Op::Command(Command::WritePreviousRam));
        assert_eq!(ops[previous_ram_write + 1], Op::ShownFrame);
        let current_ram_write = position(&ops, Op::Command(Command::WriteCurrentRam));
        assert_eq!(ops[current_ram_write + 1], Op::FrameBuffer);
        assert!(previous_ram_write < current_ram_write);
        let ram_y_resets = ops
            .iter()
            .filter(|op| **op == Op::Command(Command::RamYCounter));
        assert_eq!(ram_y_resets.count(), 2);
    }

    #[test]
    fn partial_update_then_wait() {
        // act
        let ops: Vec<Op> = partial_refresh().collect();

        // assert
        let partial_update = position(&ops, Op::Data(&[0xFF]));
        assert_eq!(
            ops[partial_update - 1],
            Op::Command(Command::DisplayUpdateControl2)
        );
        assert_eq!(
            ops[partial_update + 1],
            Op::Command(Command::MasterActivation)
        );
        assert_eq!(ops[partial_update + 2], Op::WaitBusy { timeout_ms: 10_000 });
    }
}
