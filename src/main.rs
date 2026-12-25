//! SeaView: a lightweight, fast image viewer for Windows.

#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod book;
mod gesture;
mod i18n;
mod layout;
mod settings;
mod shelf;
mod spread;
mod svg;
mod view;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod archive;
#[cfg(windows)]
mod bench;
#[cfg(windows)]
mod dark;
#[cfg(windows)]
mod decode;
#[cfg(windows)]
mod loader;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod pdf;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod sevenzip;
#[cfg(windows)]
mod temp;
#[cfg(windows)]
mod video;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    std::process::exit(app::run()?)
}

#[cfg(not(windows))]
fn main() {
    eprintln!("SeaView runs on Windows only.");
    std::process::exit(1);
}
