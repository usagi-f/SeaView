//! SeaView: a lightweight, fast image viewer for Windows.

#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod folder;
mod i18n;
mod layout;
mod settings;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod bench;
#[cfg(windows)]
mod decode;
#[cfg(windows)]
mod render;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    app::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("SeaView runs on Windows only.");
    std::process::exit(1);
}
