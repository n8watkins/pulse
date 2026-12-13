//! Pulse, native shell: the same panel as the web design, drawn by Slint
//! (Skia renderer), with no browser engine.

#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod alert;
#[cfg(windows)]
mod app;
mod clock;
mod detail;
mod history;
mod logic;
mod marks;
#[cfg(windows)]
mod notice;
#[cfg(windows)]
mod panel;
mod record;
mod sessions;
mod stars;
mod tray;
mod update;
mod update_line;
mod view;
#[cfg(windows)]
mod win;
mod wslcard;

/// Slint's generated code for `ui/panel.slint` (the web demo has the same
/// module, so `crate::panel` names the same types in both).
#[cfg(windows)]
#[allow(clippy::all)]
mod ui {
    slint::include_modules!();
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("pulse-native draws a Windows tray panel; build it for Windows.");
}
