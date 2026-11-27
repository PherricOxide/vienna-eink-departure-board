//! SSD1680 panel driver: executes the host-tested op sequence from
//! `departure_board_core::epd_commands` over SPI + GPIO.

// How to send, not what: command sequences belong in core's epd_commands.rs, where they're host-tested.

use departure_board_core::epd_commands::{Op, full_refresh, partial_refresh};
use departure_board_core::framebuffer::{BUFFER_BYTES, Framebuffer};
use embassy_time::{Duration, Instant, Timer};
use esp_hal::Blocking;
use esp_hal::gpio::{Input, Output};
use esp_hal::spi::master::Spi;

/// Time for BUSY to rise after a command starts work.
const BUSY_RISE_MS: u64 = 1;
/// How often BUSY is checked while the controller works.
const BUSY_POLL_MS: u64 = 5;
/// Refreshes per full refresh: the partial ones in between leave a little
/// ghosting, which the full one clears.
const REFRESHES_PER_FULL_REFRESH: u32 = 10;

#[derive(Debug)]
#[allow(dead_code, reason = "fields are logged via Debug")]
pub enum EpdError {
    Spi(esp_hal::spi::Error),
    BusyTimeout,
}

pub struct Epd<'d> {
    spi: Spi<'d, Blocking>,
    cs: Output<'d>,
    dc: Output<'d>,
    rst: Output<'d>,
    busy: Input<'d>,
    /// The frame on the panel, which a partial refresh starts from. Unknown
    /// after power on or a failed update.
    shown_frame: Option<[u8; BUFFER_BYTES]>,
    partial_refreshes_since_full: u32,
}

impl<'d> Epd<'d> {
    pub fn new(
        spi: Spi<'d, Blocking>,
        cs: Output<'d>,
        dc: Output<'d>,
        rst: Output<'d>,
        busy: Input<'d>,
    ) -> Self {
        Self {
            spi,
            cs,
            dc,
            rst,
            busy,
            shown_frame: None,
            partial_refreshes_since_full: 0,
        }
    }

    /// Show `fb`, then deep sleep: a full refresh for the first frame since
    /// power on or a failed update and every [`REFRESHES_PER_FULL_REFRESH`]th
    /// frame, otherwise a partial one.
    pub async fn show(&mut self, fb: &Framebuffer) -> Result<(), EpdError> {
        let full_refresh_due = self.partial_refreshes_since_full + 1 >= REFRESHES_PER_FULL_REFRESH;
        let result = match self.shown_frame.take() {
            Some(shown_frame) if !full_refresh_due => {
                self.partial_refreshes_since_full += 1;
                self.run(partial_refresh(), fb, &shown_frame).await
            }
            _ => {
                self.partial_refreshes_since_full = 0;
                // a full refresh doesn't send the shown frame
                self.run(full_refresh(), fb, fb.as_bytes()).await
            }
        };
        if result.is_ok() {
            self.shown_frame = Some(*fb.as_bytes());
        }
        result
    }

    /// Execute `ops` (~2 s, mostly waiting on BUSY).
    async fn run(
        &mut self,
        ops: impl Iterator<Item = Op>,
        fb: &Framebuffer,
        shown_frame: &[u8],
    ) -> Result<(), EpdError> {
        for op in ops {
            match op {
                Op::ResetHigh => self.rst.set_high(),
                Op::ResetLow => self.rst.set_low(),
                Op::Command(command) => self.send(false, &[command as u8])?,
                Op::Data(data) => self.send(true, data)?,
                Op::FrameBuffer => self.send(true, fb.as_bytes())?,
                Op::ShownFrame => self.send(true, shown_frame)?,
                Op::DelayMs(ms) => Timer::after_millis(ms.into()).await,
                Op::WaitBusy { timeout_ms } => self.wait_busy(timeout_ms).await?,
            }
        }
        Ok(())
    }

    /// Send `bytes` as data (DC high) or as a command (DC low).
    fn send(&mut self, is_data: bool, bytes: &[u8]) -> Result<(), EpdError> {
        if is_data {
            self.dc.set_high();
        } else {
            self.dc.set_low();
        }
        self.cs.set_low();
        let result = self.spi.write(bytes).map_err(EpdError::Spi);
        self.cs.set_high();
        result
    }

    /// BUSY is high while the controller works.
    async fn wait_busy(&mut self, timeout_ms: u32) -> Result<(), EpdError> {
        Timer::after_millis(BUSY_RISE_MS).await;
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.into());
        while self.busy.is_high() {
            if Instant::now() > deadline {
                return Err(EpdError::BusyTimeout);
            }
            Timer::after_millis(BUSY_POLL_MS).await;
        }
        Ok(())
    }
}
