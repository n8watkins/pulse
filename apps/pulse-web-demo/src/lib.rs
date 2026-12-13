//! Spike: Pulse's real panel in the browser.
//!
//! The UI is the native app's own `apps/native/ui/panel.slint` (compiled by
//! `build.rs`, fonts and icons embedded), and the figures come from the native
//! app's own view code (`view.rs`, `detail.rs`, `history.rs` and friends,
//! included below by path, not copied) fed by `pulse_readings::Sample`.
//!
//! What is NOT shared yet: the glue in `apps/native/src/app.rs` that pushes a
//! built view into the Slint properties (`Panel::apply_latest`, the card
//! views, the settings sync). It is Windows-only today because the same
//! struct also owns the window handle, the tray, the shortcut and the reader
//! thread. `glue.rs` here is a trimmed copy of it; moving it into a shared,
//! platform-free module is the refactor the spike report sizes.
#![cfg(target_arch = "wasm32")]
#![allow(dead_code, clippy::all)]

// The native app's toolkit-free modules, compiled here as they are.
#[path = "../../native/src/alert.rs"]
mod alert;
#[path = "../../native/src/detail.rs"]
mod detail;
#[path = "../../native/src/history.rs"]
mod history;
#[path = "../../native/src/logic.rs"]
mod logic;
#[path = "../../native/src/marks.rs"]
mod marks;
#[path = "../../native/src/sessions.rs"]
mod sessions;
#[path = "../../native/src/stars.rs"]
mod stars;
#[path = "../../native/src/tray.rs"]
mod tray;
#[path = "../../native/src/view.rs"]
mod view;
#[path = "../../native/src/wslcard.rs"]
mod wslcard;

mod glue;

use wasm_bindgen::prelude::*;

/// Starts the panel in `<canvas id="canvas">`.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    glue::run().map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Light (false) or dark (true), as the page asks (its own toggle or
/// `prefers-color-scheme`).
#[wasm_bindgen]
pub fn set_dark(dark: bool) {
    glue::with_panel(|p| p.set_dark(dark));
}

/// Animations on or off (`prefers-reduced-motion`).
#[wasm_bindgen]
pub fn set_animate(on: bool) {
    glue::with_panel(|p| p.set_animate(on));
}

/// The compact (true) or expanded (false) panel.
#[wasm_bindgen]
pub fn set_compact(compact: bool) {
    glue::with_panel(|p| p.set_compact(compact));
}

/// Opens a detail card (1 Memory, 2 Processor, ... as `detail::Card`), 0 closes.
#[wasm_bindgen]
pub fn open_card(which: i32) {
    glue::with_panel(|p| {
        if which == 0 {
            p.close_card();
        } else {
            p.toggle_card(which);
        }
    });
}

/// Opens or closes the Settings sheet.
#[wasm_bindgen]
pub fn set_settings(open: bool) {
    glue::with_panel(|p| {
        if open {
            p.open_settings();
        } else {
            p.close_settings();
        }
    });
}

/// The panel's logical height now (the page sizes its frame to it).
#[wasm_bindgen]
pub fn panel_height() -> f32 {
    let mut h = 0.0;
    glue::with_panel(|p| h = p.own_h.get());
    h
}
