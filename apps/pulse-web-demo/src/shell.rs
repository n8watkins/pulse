//! What runs the panel in a page: the web demo's `panel::Host`.
//!
//! On Windows the panel runs beside a reader thread, the tray, the global
//! shortcut and the desktop (`apps/native/src/app.rs`); here it runs on the
//! sample readings, read on a timer on the page's one thread. Everything the
//! panel does is the app's own code (`crate::panel`); this host only does
//! what the Windows one does around it, for a page: it reads the sample,
//! sizes the canvas to the panel as Windows sizes the window, and for what
//! only a real PC can do (open Task Manager or a Settings page, start with
//! Windows, record a shortcut, install an update, hide to the tray) it says
//! so in the panel's own tip, where the click was: "On a real PC, this opens
//! Task Manager."
//!
//! The page reads how the demo is doing from the canvas's `data-`
//! attributes (`data-ready`, `data-failed`, `data-scene`, `data-look`,
//! `data-tip`, and the panel's state: `data-card`, `data-settings`,
//! `data-alerts`, `data-compact`, `data-update` the update row's title and
//! `data-update-row` whether it is whole in view in Settings) and two events (`pulse-demo-ready`,
//! `pulse-demo-error`), not from any function.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pulse_platform::hotkey::{Combo, HotkeyError};
use pulse_platform::{Appearance, CardChoice, HistoryRange, PanelView, Settings, autostart};
use pulse_readings::{Sample, Source};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::event::WindowEvent;
use wasm_bindgen::prelude::*;

use crate::clock::Instant;
use crate::detail::{self, Card};
use crate::history::Store;
use crate::panel::{self, Host, Latest, Start, WslConfigSource};
use crate::ui::{PanelWindow, Theme, Tips};
use crate::update_line::{Status, line};
use crate::view::{self, History};

/// The panel's width, as on Windows.
const WIDTH: f32 = 380.0;
/// A reading every 2 seconds, as the app reads while its panel is open.
const TICK: Duration = Duration::from_secs(2);
/// How long an "On a real PC, this ..." tip stays.
const TIP_FOR: Duration = Duration::from_millis(3500);
/// How long a scene's Settings holds its end in view while the sheet takes
/// its size.
const SCROLL_HOLD: Duration = Duration::from_millis(600);
/// The sample: the CI pictures' `tiles-r11` case (`scripts/shots-cards.json`),
/// whose pictures are the demo's poster. Two drives, C: and a made-up D:
/// that is nearly full (`PULSE_DRIVES=2`), so the alert line has a problem
/// to show; two graphics cards (`PULSE_GPUS=2`), the AMD one starred, so the
/// stars and the Graphics card have two to work with.
const DRIVES: usize = 2;
const CARDS: usize = 2;
const STARRED_CARD: &str = "AMD Radeon RX 7800 XT";
/// Pulse's version, from the root Cargo.toml (`build.rs`).
const VERSION: &str = env!("PULSE_VERSION");

#[wasm_bindgen(inline_js = r#"
export function prefers(query) {
  try { return matchMedia(query).matches; } catch (e) { return false; }
}
export function mark(name, value) {
  const canvas = document.getElementById("canvas");
  if (canvas && canvas.dataset[name] !== value) canvas.dataset[name] = value;
}
export function open_page(url) {
  try { window.open(url, "_blank", "noopener"); } catch (e) {}
}
export function ready() {
  const canvas = document.getElementById("canvas");
  if (!canvas) return;
  canvas.dataset.ready = "true";
  canvas.dispatchEvent(new CustomEvent("pulse-demo-ready", { bubbles: true }));
}
// winit writes the window's layout limits into the canvas's inline style
// (`min-` and `max-` width and height), which can collapse the canvas on a
// host page that does not override them (index.html does). The canvas takes
// no limits: its inline style says so with !important (which beats a page's
// own rules) and ignores later writes of them. The window's size is set from
// Rust (`Demo::fit`).
export function free_canvas() {
  const canvas = document.getElementById("canvas");
  if (!canvas) return;
  const style = canvas.style;
  const free = { "max-width": "none", "max-height": "none", "min-width": "0", "min-height": "0" };
  const set = style.setProperty.bind(style);
  const remove = style.removeProperty.bind(style);
  for (const [name, value] of Object.entries(free)) set(name, value, "important");
  style.setProperty = (name, value, priority) => (name in free ? undefined : set(name, value, priority));
  style.removeProperty = (name) => (name in free ? "" : remove(name));
  true_device_pixels(canvas);
}
// winit sizes the canvas's drawing buffer from the resize observer's
// `devicePixelContentBoxSize`, and the window's scale from
// `devicePixelRatio`. When a browser reports the first in CSS pixels while
// the second is 2.625 (DevTools' device mode, Playwright's
// `deviceScaleFactor`, some embedded views), the buffer stays 380 pixels
// across and the panel is drawn 2.6 times too large and cropped. For this
// canvas only, a size that is not its CSS size times the ratio (within a
// pixel) is replaced by that product.
function true_device_pixels(canvas) {
  const proto = globalThis.ResizeObserverEntry && ResizeObserverEntry.prototype;
  const own = proto && Object.getOwnPropertyDescriptor(proto, "devicePixelContentBoxSize");
  if (!own || !own.get) return;
  Object.defineProperty(proto, "devicePixelContentBoxSize", {
    ...own,
    get() {
      const reported = own.get.call(this);
      if (this.target !== canvas) return reported;
      const css = this.contentBoxSize && this.contentBoxSize[0];
      const device = reported && reported[0];
      if (!css || !device) return reported;
      const ratio = devicePixelRatio;
      const want = { inlineSize: css.inlineSize * ratio, blockSize: css.blockSize * ratio };
      const near = (a, b) => Math.abs(a - b) <= 1;
      if (near(device.inlineSize, want.inlineSize) && near(device.blockSize, want.blockSize)) return reported;
      return [{ inlineSize: Math.round(want.inlineSize), blockSize: Math.round(want.blockSize) }];
    },
  });
}
export function failed(message) {
  const canvas = document.getElementById("canvas");
  if (!canvas) return;
  canvas.style.visibility = "hidden";
  canvas.dataset.failed = "true";
  canvas.dispatchEvent(new CustomEvent("pulse-demo-error", { bubbles: true, detail: message }));
}
"#)]
extern "C" {
    fn prefers(query: &str) -> bool;
    fn mark(name: &str, value: &str);
    fn open_page(url: &str);
    fn ready();
    fn free_canvas();
    fn failed(message: &str);
}

thread_local! {
    static DEMO: RefCell<Option<Demo>> = const { RefCell::new(None) };
    /// Where the pointer last was, in the panel's logical pixels: where a
    /// tip shows.
    static POINTER: Cell<(f32, f32)> = const { Cell::new((WIDTH / 2.0, 40.0)) };
}

/// Runs `f` on the demo, if it runs. Called only at the top of an event
/// loop turn (a timer, an export), so never re-entered.
pub fn with(f: impl FnOnce(&mut Demo)) {
    DEMO.with(|cell| {
        if let Ok(mut demo) = cell.try_borrow_mut()
            && let Some(demo) = demo.as_mut()
        {
            f(demo);
        }
    });
}

/// The panel's `Host` in a page.
pub struct WebHost {
    /// Start with Windows, as the sample's switch shows it.
    autostart: Cell<bool>,
    /// The update the scene offers, for its tip.
    update: RefCell<Option<String>>,
    /// Hides an "On a real PC" tip after a while.
    tip: slint::Timer,
    /// The serial of the tip on show, so the timer hides only its own.
    tip_serial: Cell<i32>,
}

type DemoPanel = panel::Panel<WebHost>;

impl WebHost {
    /// What a click does on a real PC, in the panel's own tip, where the
    /// click was.
    fn on_a_real_pc(panel: &DemoPanel, what: &str) {
        let (x, y) = POINTER.get();
        let tips = panel.ui.global::<Tips>();
        let text = format!("On a real PC, this {what}.");
        let serial = tips.get_serial() + 1;
        tips.set_serial(serial);
        tips.set_text(text.as_str().into());
        tips.set_ax(x - 6.0);
        tips.set_ay(y - 6.0);
        tips.set_aw(12.0);
        tips.set_ah(12.0);
        tips.set_shown(true);
        mark("tip", &text);
        panel.host.tip_serial.set(serial);
        let me = panel.ui.as_weak();
        panel
            .host
            .tip
            .start(slint::TimerMode::SingleShot, TIP_FOR, move || {
                let Some(ui) = me.upgrade() else { return };
                let tips = ui.global::<Tips>();
                with(|d| {
                    if tips.get_serial() == d.panel.host.tip_serial.get() {
                        tips.invoke_hide();
                    }
                });
                mark("tip", "");
            });
    }
}

impl Host for WebHost {
    fn place(_: &DemoPanel, _: f32) {
        // The canvas follows on the next turn, once Slint has laid the
        // panel out (`Demo::fit`).
        slint::Timer::single_shot(Duration::ZERO, || with(|d| d.fit()));
    }

    fn open(panel: &DemoPanel, target: &str) {
        let what = match target {
            detail::GITHUB => {
                // A web page works in a browser too.
                open_page(target);
                return;
            }
            detail::TASK_MANAGER => "opens Task Manager",
            detail::GRAPHICS_SETTINGS => "opens Graphics in Windows Settings",
            detail::NETWORK_SETTINGS => "opens Network & internet in Windows Settings",
            detail::THIS_PC => "opens This PC in File Explorer",
            detail::DISKS_AND_VOLUMES => "opens Disks & volumes in Windows Settings",
            _ => "opens it in Windows",
        };
        WebHost::on_a_real_pc(panel, what);
    }

    fn save(_: &DemoPanel, _: &Settings) -> std::io::Result<()> {
        // Nothing is kept: a scene or a new visit starts afresh.
        Ok(())
    }

    fn set_autostart(panel: &DemoPanel, on: bool) {
        panel.host.autostart.set(on);
        WebHost::on_a_real_pc(
            panel,
            if on {
                "starts Pulse when you sign in to Windows"
            } else {
                "stops Pulse starting when you sign in to Windows"
            },
        );
    }

    fn autostart(panel: &DemoPanel) -> autostart::Registered {
        if panel.host.autostart.get() {
            autostart::Registered::ThisCopy
        } else {
            autostart::Registered::Missing
        }
    }

    fn autostart_shown(_: &DemoPanel, _: bool) {}

    fn settings_shown(_: &DemoPanel, _: &Settings) {}

    fn set_shortcut(_: &DemoPanel, _: Option<Combo>) -> Result<(), HotkeyError> {
        Ok(())
    }

    fn record_shortcut(panel: &DemoPanel) -> bool {
        WebHost::on_a_real_pc(panel, "takes the new keys that open or close Pulse");
        false
    }

    fn icon(_: &DemoPanel, _: &str) -> Option<slint::Image> {
        // A page has no programs: the rows show their letters.
        None
    }

    fn keep_open_changed(_: &DemoPanel, _: bool) {}

    fn hide(panel: &DemoPanel) {
        WebHost::on_a_real_pc(
            panel,
            "hides Pulse until you click its tray icon or press its shortcut",
        );
    }

    fn update_clicked(panel: &DemoPanel) {
        let version = panel.host.update.borrow().clone().unwrap_or_default();
        WebHost::on_a_real_pc(
            panel,
            &format!("closes Pulse, installs Pulse {version} and starts it again"),
        );
    }
}

/// A scene: the panel in one state, as the build page tells its story. They
/// are data (`scenes.json`, which the test and the release's `demo.json`
/// read too), so the ids can follow the build page while the page keeps
/// calling `set_scene(id)`.
#[derive(Clone)]
struct Scene {
    id: String,
    card: Option<Card>,
    range: Option<HistoryRange>,
    compact: bool,
    alerts: bool,
    settings: bool,
    update: bool,
    /// Settings opens scrolled to its end, where the Updates rows are.
    scroll_end: bool,
    star_drives: bool,
}

/// The scenes in `scenes.json`, the first the one `reset` shows.
fn scenes() -> Vec<Scene> {
    let doc: serde_json::Value =
        serde_json::from_str(include_str!("../scenes.json")).expect("scenes.json reads");
    let flag = |s: &serde_json::Value, key: &str| s[key].as_bool().unwrap_or(false);
    doc["scenes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Scene {
            id: s["id"].as_str().unwrap_or_default().to_owned(),
            card: match s["card"].as_str() {
                Some("memory") => Some(Card::Memory),
                Some("processor") => Some(Card::Processor),
                Some("graphics") => Some(Card::Graphics),
                Some("drives") => Some(Card::Drives),
                Some("network") => Some(Card::Network),
                Some("wsl") => Some(Card::Wsl),
                _ => None,
            },
            range: match s["range"].as_str() {
                Some("3m") => Some(HistoryRange::Min3),
                Some("1h") => Some(HistoryRange::Hour1),
                Some("24h") => Some(HistoryRange::Hour24),
                _ => None,
            },
            compact: flag(s, "compact"),
            alerts: flag(s, "alerts"),
            settings: flag(s, "settings"),
            update: flag(s, "update"),
            scroll_end: flag(s, "scroll_end"),
            star_drives: flag(s, "star_drives"),
        })
        .collect()
}

/// The look the page asked for.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Light,
    Dark,
    /// The browser's light or dark.
    System,
}

impl Look {
    fn name(self) -> &'static str {
        match self {
            Look::Light => "light",
            Look::Dark => "dark",
            Look::System => "system",
        }
    }

    fn appearance(self) -> Appearance {
        match self {
            Look::Light => Appearance::Light,
            Look::Dark => Appearance::Dark,
            Look::System => Appearance::System,
        }
    }
}

/// The sample readings, as the app's reader thread takes them with
/// `PULSE_SAMPLE=1 PULSE_GPUS=2 PULSE_DRIVES=2`.
struct Reader {
    src: Sample,
    hist: History,
}

impl Reader {
    /// A new sample, with the two minutes of readings the app starts with.
    fn new(latest: &Mutex<Option<Latest>>, store: &Mutex<Store>) -> Self {
        let mut r = Reader {
            src: Sample::with_cards(CARDS),
            hist: History::default(),
        };
        // Like the app's sample run: 60 readings, 2 s apart, before now.
        let now = Instant::now();
        for i in 0..60u32 {
            let at = now.checked_sub(TICK * (60 - i)).unwrap_or(now);
            r.hist.push(&r.src.read(false), at);
        }
        r.read(latest, store);
        r
    }

    /// One reading into `latest` and the cards' history.
    fn read(&mut self, latest: &Mutex<Option<Latest>>, store: &Mutex<Store>) {
        let mut snap = self.src.read(true);
        let mut drives = std::mem::take(&mut snap.drives);
        pulse_readings::simulate_drives(&mut drives, DRIVES);
        snap.set_drives(drives);
        let now = Instant::now();
        self.hist.push(&snap, now);
        let scan_due = {
            let mut s = store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            s.push(&snap, now);
            let t = s.t(now);
            s.apps.due(t).then_some(t)
        };
        if let Some(t) = scan_due {
            let totals = self.src.app_totals();
            store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .apps
                .push(t, &totals);
        }
        let extra = view::Extra::from_snapshot(&snap);
        *latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Latest {
            snap,
            extra,
            hist: self.hist.clone(),
            at: now,
            listed: true,
        });
    }
}

pub struct Demo {
    panel: Rc<DemoPanel>,
    reader: Reader,
    scenes: Vec<Scene>,
    look: Look,
    /// The browser asks for less motion: no animations, and the readings
    /// stand still.
    still: bool,
    ticker: slint::Timer,
    /// Keeps the canvas's `data-` attributes in step with the panel.
    marker: slint::Timer,
}

/// Starts the panel, on the first scene, in the browser's look.
pub fn run() -> Result<(), slint::PlatformError> {
    // A panic aborts: the page hides the canvas and keeps its poster.
    std::panic::set_hook(Box::new(|info| {
        failed(&format!("The Pulse demo stopped: {info}"));
    }));
    free_canvas();
    let ui = PanelWindow::new()?;
    hear_window(&ui);
    let latest = Arc::new(Mutex::new(None));
    let store = Arc::new(Mutex::new(Store::sample(Instant::now())));
    let reader = Reader::new(&latest, &store);
    let host = WebHost {
        autostart: Cell::new(false),
        update: RefCell::new(None),
        tip: slint::Timer::default(),
        tip_serial: Cell::new(-1),
    };
    let panel = DemoPanel::new(
        ui,
        host,
        Start {
            settings: Settings::default(),
            version: VERSION,
            latest,
            store,
            system_drive: Some("C:".into()),
            theme_override: 0,
            range_hook: None,
            wslconfig: WslConfigSource::new(None, true),
            hotkey_ok: true,
        },
    );
    panel.ui.set_live(true);
    let demo = Demo {
        panel,
        reader,
        scenes: scenes(),
        look: Look::System,
        still: false,
        ticker: slint::Timer::default(),
        marker: slint::Timer::default(),
    };
    DEMO.with(|cell| *cell.borrow_mut() = Some(demo));
    let mut shown = Ok(());
    with(|d| {
        d.apply_look();
        d.reset();
        d.ticker
            .start(slint::TimerMode::Repeated, TICK, || with(Demo::tick));
        d.marker.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(100),
            || with(Demo::mark_state),
        );
        shown = d.panel.ui.show();
    });
    shown?;
    ready_after_first_frame();
    slint::run_event_loop()
}

/// The first frame tells the page the demo is ready; every frame after a
/// change lets the canvas fit the panel again.
fn ready_after_first_frame() {
    with(|d| {
        let first = Cell::new(true);
        let set = d.panel.ui.window().set_rendering_notifier(move |state, _| {
            if let slint::RenderingState::AfterRendering = state
                && first.replace(false)
            {
                slint::Timer::single_shot(Duration::ZERO, || {
                    with(Demo::fit);
                    ready();
                });
            }
        });
        if let Err(e) = set {
            failed(&format!("The Pulse demo cannot draw: {e}"));
        }
    });
}

/// What the panel hears from the browser before Slint does: where the
/// pointer is (for tips), then the events the panel itself answers (the
/// keys, a click taking a tip away), as on Windows.
fn hear_window(ui: &PanelWindow) {
    ui.window().on_winit_window_event(|window, event| {
        let scale = window.scale_factor();
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                POINTER.set((position.x as f32 / scale, position.y as f32 / scale));
            }
            WindowEvent::Touch(touch) => {
                POINTER.set((
                    touch.location.x as f32 / scale,
                    touch.location.y as f32 / scale,
                ));
            }
            _ => {}
        }
        let mut result = slint::winit_030::EventResult::Propagate;
        with(|d| result = d.panel.window_event(event));
        result
    });
}

impl Demo {
    /// The first scene, its readings new (`crate::reset`).
    pub fn reset(&mut self) {
        if let Some(first) = self.scenes.first().map(|s| s.id.clone()) {
            self.set_scene(&first);
        }
    }

    /// Shows a scene from the panel as a new install has it, its readings
    /// new (`crate::set_scene`); an unknown id shows the first.
    pub fn set_scene(&mut self, id: &str) {
        let Some(scene) = self
            .scenes
            .iter()
            .find(|s| s.id == id)
            .or(self.scenes.first())
            .cloned()
        else {
            return;
        };
        let p = &self.panel;
        // Out of whatever the visitor had open.
        p.ui.global::<Tips>().invoke_hide();
        mark("tip", "");
        p.ui.set_alert_open(false);
        p.close_settings();
        p.ui.set_scroll_end(false);
        p.close_card();
        // The settings a new install has, in the look the page asked for.
        let mut settings = Settings {
            appearance: self.look.appearance(),
            card_stars: vec![CardChoice {
                name: STARRED_CARD.into(),
                nth: 0,
            }],
            ..Settings::default()
        };
        if scene.compact {
            settings.view = PanelView::Compact;
        }
        if let Some(range) = scene.range {
            settings.history_range = range;
        }
        // The readings start again, with the store's made-up day.
        *p.store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Store::sample(Instant::now());
        self.reader = Reader::new(&p.latest, &p.store);
        if scene.star_drives {
            settings.drive_stars = p
                .latest
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map(|l| l.extra.drives.iter().map(|d| d.name.clone()).collect())
                .unwrap_or_default();
        }
        *p.settings.borrow_mut() = settings;
        p.host.autostart.set(false);
        p.sync_settings_ui();
        // An update kept ready, as "Install automatically" (the default)
        // has it: the next minor version, as a release names it.
        let update = scene.update.then(next_version);
        p.show_update(line(&match &update {
            Some(version) => Status::Staged {
                version: version.clone(),
            },
            None => Status::None,
        }));
        *p.host.update.borrow_mut() = update;
        p.apply_latest();
        mark("scene", &scene.id);
        // On the next turn, once the closed card has given its rows back to
        // the list: the list at its top, as a new panel has it (a card that
        // opened inside the list scrolled it), then the scene's own state.
        slint::Timer::single_shot(Duration::ZERO, move || {
            with(|d| {
                let p = &d.panel;
                list_to_top(&p.ui);
                if let Some(card) = scene.card {
                    p.toggle_card(card as i32);
                }
                if scene.alerts {
                    p.ui.set_alert_open(true);
                }
                if scene.settings {
                    // The panel's own hook for Settings at its end (the
                    // app's `PULSE_OPEN=settings-end`): it keeps the end in
                    // view whatever the sheet's height, then lets go so a
                    // visitor's scrolling and the View switch are their own.
                    p.ui.set_scroll_end(scene.scroll_end);
                    p.open_settings();
                    if scene.scroll_end {
                        slint::Timer::single_shot(SCROLL_HOLD, || {
                            with(|d| d.panel.ui.set_scroll_end(false));
                        });
                    }
                }
                d.mark_state();
                d.fit();
            })
        });
    }

    /// `light`, `dark` or `system` (`crate::set_look`): Pulse's own
    /// Appearance setting.
    pub fn set_look(&mut self, look: &str) {
        self.look = match look {
            "light" => Look::Light,
            "dark" => Look::Dark,
            _ => Look::System,
        };
        self.panel.set_appearance(self.look.appearance());
        self.apply_look();
    }

    /// The browser's light or dark (what Appearance's System follows), and
    /// less motion when the browser asks for it.
    fn apply_look(&mut self) {
        self.panel
            .set_system_dark(prefers("(prefers-color-scheme: dark)"));
        self.still = prefers("(prefers-reduced-motion: reduce)");
        self.panel.ui.global::<Theme>().set_animate(!self.still);
        mark("look", self.look.name());
    }

    /// A reading: the sample moves on (unless the browser asks for less
    /// motion), and the System look follows the browser's.
    fn tick(&mut self) {
        self.apply_look();
        if self.still {
            return;
        }
        let p = &self.panel;
        self.reader.read(&p.latest, &p.store);
        p.apply_latest();
    }

    /// The canvas as the window: 380 wide, as tall as the panel is.
    fn fit(&mut self) {
        let window = self.panel.ui.window();
        let size = slint::LogicalSize::new(WIDTH, self.panel.height.get());
        if window.size().to_logical(window.scale_factor()) != size {
            window.set_size(size);
        }
    }

    /// The panel's state on the canvas, for the page and the tests.
    fn mark_state(&mut self) {
        let ui = &self.panel.ui;
        let card = match ui.get_card() {
            1 => "memory",
            2 => "processor",
            3 => "graphics",
            4 => "drives",
            5 => "network",
            6 => "wsl",
            _ => "",
        };
        mark("card", card);
        mark("settings", bool_text(ui.get_settings_open()));
        mark("update", &ui.get_update_title());
        mark("updateRow", bool_text(ui.get_update_row_in_view()));
        mark("alerts", bool_text(ui.get_alert_open()));
        mark("compact", bool_text(ui.get_compact()));
        let has_focus = ui
            .window()
            .with_winit_window(|w| w.has_focus())
            .unwrap_or(false);
        mark("focus", bool_text(has_focus));
    }
}

/// Scrolls the panel's list to its top, as a wheel turned all the way up
/// over it would, and takes the pointer away again so nothing stays hovered.
fn list_to_top(ui: &PanelWindow) {
    use slint::platform::WindowEvent as Event;
    let window = ui.window();
    let position = slint::LogicalPosition::new(WIDTH / 2.0, 300.0);
    window.dispatch_event(Event::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: 100_000.0,
    });
    window.dispatch_event(Event::PointerExited);
}

fn bool_text(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

/// The version an update scene offers: the next minor one.
fn next_version() -> String {
    let mut parts = VERSION.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    format!("{major}.{}.0", minor + 1)
}
