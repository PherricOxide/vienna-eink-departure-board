# Vienna E-Ink Departure Board

## What is this application?

The best information is actionable and in the right place at the right time. This is the firmware for a ~€30 device that hangs on my door and tells me when the bus arrives, so we know if we can casually get ready or need to grab the coats and make a dash for the door. This is possible because Wiener Linien provides a public API that returns realtime transportation status for the busses, u-bahns, and trams in Vienna, Austria. The device connects to Wi-Fi, gets the current wall clock time, polls the Wiener Linien API, and displays when the configured bus, u-bahn, or tram arrives.

![Device front](photos/device_front.jpeg)

## Where did the idea come from?

To give credit where it's due, it was inspired after seeing a similar project  [coppermilk/wiener_linien_esp32_monitor](https://github.com/coppermilk/wiener_linien_esp32_monitor). This project differentiates itself through using an e-ink display for lower power consumption, using a display format that I found more functional, and writing the firmware in Rust.

## What hardware is used?

* Development board: ESP32-C6 Super Mini [amazon.de/dp/B0FKH2M99L](https://www.amazon.de/dp/B0FKH2M99L)
* Display: Waveshare 2.13" GDEY0213B74 SSD1680 250x122 [amazon.de/dp/B07J3FHJVP](https://www.amazon.de/-/en/dp/B07J3FHJVP) 
* A USB-C power supply, cable, and an enclosure.

These choices were made mostly out of convenience to acquire and alternative choices could be better, especially for mounting it nicely.

ESP32 chips are either RISC-V or Xtensa instruction sets. The ESP32-C6 is RISC-V, which is convenient since it's supported better by the official Rust compiler. The Xtensa chips currently (in 2026) require more Espressif provided tooling.

## How do you mount it in a case?

Neither the development board nor the display have any mounting holes, which is mildly annoying. I 3D printed a box with the exact dimensions to fit the display snugly using a Bambu Lab P2S, with a dab of glue to hold it on. I just tucked the development board behind it with a little tape.

The .3mf file for the case is in 3d_printed_box.3mf.

![Device back](photos/device_back.jpeg)

## How do you wire the display to the ESP32 board?

Solder. The wiring from the display to the board is:

* VCC <-> 3v3 
* GND <-> GND
* DIN <-> 7
* CLK <-> 6
* DC <-> 19
* CS <-> 20
* RST <-> 18
* BUSY <-> 3

## What tech stack is it implemented in?

* Language: Rust
* Operating system: None - chose to do this bare metal.
* Library - esp-hal: Espressif hardware layer for GPIO pins, timers, etc.
* Library - esp-radio: Wi-Fi support. 
* Library - embedded-graphics + u8g2-fonts: for drawing an in-memory framebuffer to the panel over SPI.
* Library - embassy: async/await for microcontroller, TCP stack, timers, etc.
* Library - serde-json-core: for parsing the Wiener Linien API response.
* Library - chrono + chrono-tz: to display a daylight savings time aware clock on the device.

## How general purpose and mature is this?

This is a bespoke project tested with only my own hardware and usecase.

## What's the architecture?

* Firmware: contains code that's only compiled for and testable on the ESP32 chip. As little logic and complexity as possible should go here.
* Core: contains code compiled for a Mac and the ESP32, to make fast testing on laptop easier.

# Usage

### What do I need to install before I get started?

Run these first time installations.

```
rustup target add riscv32imac-unknown-none-elf
cargo install espflash cargo-llvm-cov cargo-mutants
```

### How do I configure required things?

You must configure your Wi-Fi credentials and transit stop you're interested in monitoring in the file config.toml. First copy the example configuration and then replace values inside as needed.

```
cp config.example.toml config.toml
```

### How do I figure out what line and stop configuration to use?

Given a stop name, the script at scripts/find-stop.sh can help you with the configuration for the line and stop number. Stops in the Wiener Linien API are identified by RBL (Rechnergesteuertes Betriebs-Leitsystem) numbers. Running the script with something like "scripts/find-stop.sh stephansplatz" will give you example configuration such as:

```
[stop]
title  = "U1 Stephansplatz"
line   = "U1"
stopId = [4111, 4118]
```

### How do I compile this?

```
cd firmware/
cargo build --release
```

### How do I flash the device?

```
espflash flash --chip esp32c6 target/riscv32imac-unknown-none-elf/release/departure-board-firmware
```

Add --monitor to see the serial output. 

Add --port /dev/cu.usbmodem101 with the appropriate port if it asks to specify a port.

# Development

## How do I run the tests?

```
scripts/check.sh                 # fmt, clippy pedantic, tests, coverage
scripts/mutants.sh               # mutation testing (~2 min)
```

## How can I run the tests on every commit?

Optionally if you're making code changes and plan to send in a PR, you can add this git commit hook to run all the tests before git commits.

```
git config core.hooksPath .githooks
```

## How do I run the integration tests?

You can test against the real Wiener Linien API response using:

```
CONFIG_TOML=config.example.toml SAVE_FIXTURE=api_output.json cargo test -p departure-board-core --test live_api -- --ignored --nocapture
```

This mocks out wifi, time sync, and display code, but makes a real call to the API and gives you a screenshot of what the device would look like.

Avoid calling this too frequently so you don't get throttled by the real API.

## How do I update failing screenshot tests after a desired change?

To update the golden/expected screenshots run:

```
UPDATE_SCREENSHOTS=1 cargo test -p departure-board-core --test screenshots
```

Beware UPDATE_SCREENSHOTS=0 will also work, because it just checks if UPDATE_SCREENSHOTS is set at all.
