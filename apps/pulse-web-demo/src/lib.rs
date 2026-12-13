//! Pulse's real panel in the browser, on the sample readings.
//!
//! The panel is the app's own `apps/native/ui/panel.slint` (compiled by
//! `build.rs`), and everything that fills it and answers its clicks is the
//! app's own code, compiled here from `apps/native/src` by path, not
//! copied: the panel's state, models, cards, Settings rows and callback
//! wiring (`panel`, behind its `Host` trait) and the view code under it.
//!
//! What this crate adds is what runs the panel in a page (`shell`): a `Host`
//! with no window, tray, files or shortcut, the sample readings on a timer,
//! the scenes the build page asks for, and tips that say what a control does
//! on a real PC.
//!
//! The page gets three functions and nothing else (the Slint license allows
//! no Slint API to be exposed): `set_scene`, `reset` and `set_look`.
#![cfg(target_arch = "wasm32")]
// The app's modules are compiled here as they are: what only the Windows
// app calls (the tray's, the reader thread's, the test hooks') has no caller
// in the demo.
#![allow(dead_code)]

/// Slint's generated code for `apps/native/ui/panel.slint`, as `crate::ui`
/// in the app.
#[allow(unsafe_code, clippy::all)]
mod ui {
    slint::include_modules!();
}

// The app's own modules.
#[path = "../../native/src/alert.rs"]
mod alert;
#[path = "../../native/src/clock.rs"]
mod clock;
#[path = "../../native/src/detail.rs"]
mod detail;
#[path = "../../native/src/history.rs"]
mod history;
#[path = "../../native/src/logic.rs"]
mod logic;
#[path = "../../native/src/marks.rs"]
mod marks;
#[path = "../../native/src/panel/mod.rs"]
mod panel;
#[path = "../../native/src/record.rs"]
mod record;
#[path = "../../native/src/sessions.rs"]
mod sessions;
#[path = "../../native/src/stars.rs"]
mod stars;
#[path = "../../native/src/update_line.rs"]
mod update_line;
#[path = "../../native/src/view.rs"]
mod view;
#[path = "../../native/src/wslcard.rs"]
mod wslcard;

// What runs the panel in a page.
mod shell;

use wasm_bindgen::prelude::*;

/// Starts the panel in `<canvas id="canvas">`, on the first scene.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    shell::run().map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Shows a scene: the panel in one state, as the build page tells its
/// story; the ids are in `scenes.json` (and the release's `demo.json`). An
/// unknown id shows the first scene. The readings start again, so a scene
/// looks the same every time.
#[wasm_bindgen]
pub fn set_scene(id: &str) {
    shell::with(|d| d.set_scene(id));
}

/// The first scene again, as the page first showed it, in the look the
/// page last asked for.
#[wasm_bindgen]
pub fn reset() {
    shell::with(shell::Demo::reset);
}

/// The look: `light`, `dark`, or `system` (the browser's light or dark).
/// It is Pulse's own Appearance setting, so Settings shows the same choice.
#[wasm_bindgen]
pub fn set_look(look: &str) {
    shell::with(|d| d.set_look(look));
}
