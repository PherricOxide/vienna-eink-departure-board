//! Hardware-independent logic for the Wiener Linien e-ink departure board.

// Only crate attributes and `mod` declarations belong here. Code goes in a module.

#![no_std]

pub mod api;
pub mod config;
#[cfg(feature = "toml")]
pub mod config_file;
pub mod config_validation;
pub mod display_ready_data;
pub mod epd_commands;
pub mod framebuffer;
pub mod http;
pub mod https;
pub mod monitor;
pub mod poll;
pub mod render;
pub mod sntp;
mod text;
pub mod time;
pub mod time_config;
pub mod vienna;
