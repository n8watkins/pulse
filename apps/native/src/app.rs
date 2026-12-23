//! The tray app on Windows: window life cycle, tray icon and menu, the
//! reader thread, the global shortcut, start with Windows and the test
//! hooks. What feeds the panel itself is `crate::panel`, shared with the web
//! demo; this file is its Windows [`Host`].

use crate::alert::{self, Alert, Rules};
use crate::detail::{self, Card};
use crate::history::{Range, Store};
use crate::logic::{self, ClickAction, OpenHook, Pending, PendingAction, Throttle, Toggle};
use crate::notice;
use crate::panel::{self, Host, Latest, Start, WslConfigSource};
use crate::record;
use crate::tray;
use crate::ui::{PanelWindow, Theme, Tips};
use crate::view::{self, History};
use crate::win::{self, Hwnd};
use pulse_platform::hotkey::{Combo, HotkeyError, Listener};
use pulse_platform::{PanelView, Settings, autostart, single};
use pulse_readings::{AppRow, IconImage, Sample, Source, Wsl, icon_rgba};
use slint::ComponentHandle;
use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Theme as WinitTheme;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

mod update_ui;

/// The panel as the Windows app runs it.
type Panel = panel::Panel<WinHost>;

/// Reader tick while the panel is shown.
const TICK: Duration = Duration::from_secs(2);
/// A tray click this soon after a blur-hide is the click that caused the blur.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
/// The tooltip is refreshed when the pointer is over the tray icon, at most this often.
const TIP_EVERY: Duration = Duration::from_secs(1);
/// `PULSE_TIP` shows its tip this long after the start: past a card's
/// opening (200 ms) and the first readings.
const TIP_HOOK_AFTER: Duration = Duration::from_millis(1500);

struct Config {
    sample: bool,
    show: bool,
    theme: i32,
    selftest_report: Option<String>,
    /// PULSE_OPEN=settings|alerts|drives|cards|memory|memory-more|processor|processor-more|network:
    /// start with the Settings screen, the alert list, the list of drives or
    /// of cards, or a detail card open.
    open: Option<OpenHook>,
    /// PULSE_RANGE=3m|1h|24h: the range a card opens on (1 hour otherwise).
    range: Option<Range>,
    /// PULSE_HIDE=graphics,drive,network,battery (or all): start with those
    /// tiles hidden, whatever the settings file says.
    hide: Option<String>,
    /// PULSE_VIEW=compact|expanded: start in that view whatever the settings file says.
    view: Option<PanelView>,
    /// PULSE_WSLCONFIG=none|unreadable|<path>: the WSL card's `.wslconfig`
    /// is missing, cannot be read, or is that file (the sample run has its
    /// own limits otherwise).
    wslconfig: Option<String>,
    /// PULSE_DEMO_SHORTCUT=recording|keys|taken|failed|invalid: show that state of the
    /// shortcut field without any key press (for screenshots).
    demo_shortcut: Option<String>,
    /// PULSE_TIP=<key>: show that tip without a pointer, once the panel has
    /// settled (for screenshots; the keys are listed in docs/DEVELOPMENT.md).
    tip: Option<String>,
    /// PULSE_ALERT_HOVER=<n>: draw the alert list's row n (from 1) as if the
    /// pointer were on it, with no pointer (for screenshots).
    alert_hover: Option<i32>,
    /// PULSE_MEM_PCT=0..100: the memory percent the low memory alert sees, in
    /// place of the real one, and shorter waits (for trying the alert).
    mem_pct: Option<u8>,
    /// Any of PULSE_SAMPLE, PULSE_SHOW, PULSE_SELFTEST, PULSE_SETTINGS_DIR or
    /// PULSE_INSTANCE_NAME is set: a test run, which never touches the Run key.
    test_run: bool,
}

impl Config {
    fn from_env() -> Self {
        let on = |k: &str| std::env::var(k).is_ok_and(|v| v == "1");
        let set = |k: &str| std::env::var_os(k).is_some();
        Self {
            sample: on("PULSE_SAMPLE"),
            show: on("PULSE_SHOW"),
            theme: match std::env::var("PULSE_THEME").as_deref() {
                Ok("light") => 1,
                Ok("dark") => 2,
                _ => 0,
            },
            selftest_report: on("PULSE_SELFTEST")
                .then(|| std::env::var("PULSE_REPORT").unwrap_or_default()),
            open: std::env::var("PULSE_OPEN")
                .ok()
                .and_then(|v| logic::parse_open(&v)),
            range: std::env::var("PULSE_RANGE")
                .ok()
                .and_then(|v| logic::parse_range(&v)),
            hide: std::env::var("PULSE_HIDE").ok().filter(|v| !v.is_empty()),
            view: std::env::var("PULSE_VIEW")
                .ok()
                .and_then(|v| PanelView::parse(&v)),
            wslconfig: std::env::var("PULSE_WSLCONFIG")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
            demo_shortcut: std::env::var("PULSE_DEMO_SHORTCUT")
                .ok()
                .filter(|v| !v.is_empty()),
            tip: std::env::var("PULSE_TIP")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
            alert_hover: std::env::var("PULSE_ALERT_HOVER")
                .ok()
                .and_then(|v| v.trim().parse::<i32>().ok())
                .filter(|n| *n >= 1),
            mem_pct: std::env::var("PULSE_MEM_PCT")
                .ok()
                .and_then(|v| alert::parse_forced_pct(&v)),
            test_run: set("PULSE_SAMPLE")
                || set("PULSE_MEM_PCT")
                || set("PULSE_SHOW")
                || set("PULSE_SELFTEST")
                || set("PULSE_SETTINGS_DIR")
                || set("PULSE_INSTANCE_NAME"),
        }
    }
}

enum ReaderCmd {
    /// Read now. The flag forces the per-process scan even while hidden.
    Wake(bool),
}

type Measure = Arc<Mutex<Option<(Instant, Sender<f64>)>>>;

/// Executable icons: `icon_rgba` runs on a worker thread (it touches the shell
/// and can be slow). A found icon is kept for the session; a failed lookup is
/// asked again no sooner than `ICON_RETRY_AFTER` later, `ICON_TRIES` tries in all,
/// before the letter stays.
struct Icons {
    /// Lookups the worker has finished and the UI has not taken yet.
    done: Arc<Mutex<HashMap<String, Option<IconImage>>>>,
    /// Paths with a request in flight (cleared when its result is taken).
    pending: RefCell<HashSet<String>>,
    /// Lookups started per path, and when the last one started.
    tries: RefCell<HashMap<String, (u8, Instant)>>,
    /// Slint images built from found icons, on the UI thread.
    images: RefCell<HashMap<String, slint::Image>>,
    to_worker: Sender<String>,
}

impl Icons {
    fn spawn() -> Self {
        let done: Arc<Mutex<HashMap<String, Option<IconImage>>>> = Arc::default();
        let (to_worker, rx) = mpsc::channel::<String>();
        let shared = done.clone();
        std::thread::spawn(move || {
            // COM once for the worker's life: `icon_rgba` then only re-enters it.
            let _com = pulse_readings::IconThread::init();
            while let Ok(path) = rx.recv() {
                let img = icon_rgba(&path, win::icon_px());
                shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(path, img);
                let _ = slint::invoke_from_event_loop(|| {
                    with_panel(|p| {
                        if p.host.visible.get() {
                            p.apply_latest();
                        }
                    });
                });
            }
        });
        Self {
            done,
            pending: RefCell::default(),
            tries: RefCell::default(),
            images: RefCell::default(),
            to_worker,
        }
    }

    /// The icon if it is ready; otherwise asks the worker (again, if an earlier
    /// try failed and the policy allows) and returns `None`.
    fn get(&self, path: &str) -> Option<slint::Image> {
        if let Some(i) = self.images.borrow().get(path) {
            return Some(i.clone());
        }
        let result = self
            .done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(path);
        if let Some(found) = result {
            // The request is answered: it is no longer in flight.
            self.pending.borrow_mut().remove(path);
            if let Some(img) = found {
                let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &img.rgba, img.width, img.height,
                );
                let image = slint::Image::from_rgba8(buf);
                self.images
                    .borrow_mut()
                    .insert(path.to_owned(), image.clone());
                return Some(image);
            }
        }
        if !self.pending.borrow().contains(path) {
            let (n, since) = self
                .tries
                .borrow()
                .get(path)
                .map_or((0, None), |&(n, at)| (n, Some(at.elapsed())));
            if logic::icon_try_due(n, since) {
                self.tries
                    .borrow_mut()
                    .insert(path.to_owned(), (n + 1, Instant::now()));
                self.pending.borrow_mut().insert(path.to_owned());
                let _ = self.to_worker.send(path.to_owned());
            }
        }
        None
    }
}

struct TrayState {
    icon: TrayIcon,
    /// What the icon currently shows; it is redrawn only when this changes.
    key: Cell<Option<tray::Key>>,
    /// The tooltip text last set; refreshed while the pointer is over the icon.
    tip: RefCell<String>,
    keep: CheckMenuItem,
    auto: CheckMenuItem,
}

/// What the UI thread tells the reader thread, as small shared numbers.
#[derive(Clone)]
struct Knobs {
    /// Seconds between readings while hidden: 2, 5 or 10.
    refresh: Arc<AtomicU8>,
    /// The low memory alert's level; 0 is off.
    alert_level: Arc<AtomicU8>,
    /// The readings in use (see `logic::wanted_bits`).
    wanted: Arc<AtomicU8>,
}

/// The panel's Windows side: the window, the tray, the reader thread, the
/// shortcut and the icons.
struct WinHost {
    hwnd: Cell<Option<Hwnd>>,
    visible: Cell<bool>,
    last_blur_hide: Cell<Option<Instant>>,
    /// Hide when the panel loses focus (off for PULSE_SHOW and PULSE_SELFTEST).
    base_blur: bool,
    shown: Arc<AtomicBool>,
    reader: Sender<ReaderCmd>,
    measure: Measure,
    icons: Icons,
    trim: bool,
    hotkey: Listener,
    /// Read by the reader thread.
    knobs: Knobs,
    tray: RefCell<Option<TrayState>>,
    /// At mouse-down on the tray icon: the panel counted as open.
    click_was_open: Cell<bool>,
}

impl Host for WinHost {
    fn place(p: &Panel, height: f32) {
        if p.host.visible.get()
            && let Some(hwnd) = p.host.hwnd.get()
        {
            win::place(hwnd, height);
        }
    }

    fn open(_: &Panel, target: &str) {
        win::open_program(target);
    }

    fn save(_: &Panel, settings: &Settings) -> std::io::Result<()> {
        settings.save()
    }

    fn set_autostart(_: &Panel, on: bool) {
        let _ = autostart::set(on);
    }

    fn autostart(_: &Panel) -> autostart::Registered {
        autostart::registered()
    }

    fn autostart_shown(p: &Panel, on: bool) {
        if let Some(t) = p.host.tray.borrow().as_ref() {
            t.auto.set_checked(on);
        }
    }

    fn settings_shown(p: &Panel, s: &Settings) {
        let knobs = &p.host.knobs;
        knobs.refresh.store(s.hidden_refresh_s, Ordering::Relaxed);
        knobs
            .wanted
            .store(logic::wanted_bits(s.tiles), Ordering::Relaxed);
        knobs.alert_level.store(
            if s.low_mem_alert { s.low_mem_level } else { 0 },
            Ordering::Relaxed,
        );
        if let Some(t) = p.host.tray.borrow().as_ref() {
            t.keep.set_checked(s.keep_open);
        }
        update_ui::settings_changed(s.updates, s.update_notices);
    }

    fn set_shortcut(p: &Panel, combo: Option<Combo>) -> Result<(), HotkeyError> {
        p.host.hotkey.set(combo)
    }

    fn record_shortcut(_: &Panel) -> bool {
        true
    }

    fn icon(p: &Panel, path: &str) -> Option<slint::Image> {
        p.host.icons.get(path)
    }

    fn keep_open_changed(p: &Panel, keep: bool) {
        // Shown but not in front: nothing would ever blur it now.
        if logic::hide_on_keep_off(
            keep,
            p.host.visible.get(),
            p.is_foreground(),
            p.host.base_blur,
        ) {
            p.hide(false);
        }
    }

    fn hide(p: &Panel) {
        p.hide(false);
    }

    fn update_clicked(_: &Panel) {
        update_ui::clicked();
    }
}

/// A second start or `--quit` that arrived before the window existed.
static PENDING: Pending = Pending::new();
/// Throttles the tooltip refresh while the pointer moves over the tray icon.
static TIP_THROTTLE: Throttle = Throttle::new(TIP_EVERY);

thread_local! {
    static PANEL: RefCell<Option<Rc<Panel>>> = const { RefCell::new(None) };
}

fn with_panel(f: impl FnOnce(&Rc<Panel>)) {
    let p = PANEL.with(|p| p.borrow().clone());
    if let Some(p) = p {
        f(&p);
    }
}

/// `PULSE_OPEN=wsl` (or `wsl-more`): opens the WSL card as a person would,
/// once its row is on the list (the first readings may come before the app
/// list), checking every 100 ms for up to 10 s. Without WSL nothing opens.
fn open_wsl_when_listed(more: bool, tries: u32) {
    with_panel(|p| {
        let listed = p
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|l| l.snap.wsl.is_some());
        if listed {
            p.toggle_card(Card::Wsl as i32);
            if more {
                slint::Timer::single_shot(Duration::from_millis(400), || {
                    with_panel(|p| p.toggle_more());
                });
            }
        } else if tries < 100 {
            slint::Timer::single_shot(Duration::from_millis(100), move || {
                open_wsl_when_listed(more, tries + 1);
            });
        }
    });
}

/// Applies a request that arrived before the window existed, once it does.
fn apply_pending() {
    with_panel(|p| match PENDING.take(p.host.hwnd.get().is_some()) {
        Some(PendingAction::Quit) => {
            let _ = slint::quit_event_loop();
        }
        Some(PendingAction::Show) => p.present(),
        None => {}
    });
}

impl Panel {
    fn find_hwnd(&self) -> Option<Hwnd> {
        self.ui
            .window()
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(Hwnd(h.hwnd.get())),
                _ => None,
            })
            .flatten()
    }

    fn is_foreground(&self) -> bool {
        self.host.hwnd.get().is_some_and(win::is_foreground)
    }

    fn blur_hides(&self) -> bool {
        self.host.base_blur && !self.settings.borrow().keep_open
    }

    /// A new reading while the panel is shown: the panel and the tray follow it.
    fn on_reading(&self) {
        self.update_tray();
        if self.host.visible.get() {
            self.apply_latest();
        }
    }

    /// Redraws the tray icon when its picture changes. The tooltip is not
    /// touched here (see `refresh_tooltip`).
    fn update_tray(&self) {
        let guard = self
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(l) = guard.as_ref() else { return };
        let tray = self.host.tray.borrow();
        let Some(t) = tray.as_ref() else { return };
        let key = tray::key_for(&l.snap, win::system_dpi());
        if t.key.get() != Some(key)
            && let Ok(icon) = Icon::from_rgba(tray::render(&key), key.size, key.size)
            && t.icon.set_icon(Some(icon)).is_ok()
        {
            t.key.set(Some(key));
        }
    }

    /// Puts the newest figures into the tooltip, when the pointer is over the
    /// tray icon (the text includes network rates, so it is not kept fresh on
    /// every reading).
    fn refresh_tooltip(&self) {
        let guard = self
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(l) = guard.as_ref() else { return };
        let tray = self.host.tray.borrow();
        let Some(t) = tray.as_ref() else { return };
        let tip = view::tooltip(&l.snap);
        if *t.tip.borrow() != tip && t.icon.set_tooltip(Some(&tip)).is_ok() {
            *t.tip.borrow_mut() = tip;
        }
    }

    /// Reads the system's light or dark state from the window (winit's theme,
    /// the same on every platform) into the UI. Called at start and on every change.
    fn sync_system_theme(&self, reported: Option<WinitTheme>) {
        let theme =
            reported.or_else(|| self.ui.window().with_winit_window(|w| w.theme()).flatten());
        self.set_system_dark(theme == Some(WinitTheme::Dark));
    }

    fn toggle_keep_open(&self) {
        let v = !self.settings.borrow().keep_open;
        self.set_keep_open(v);
    }

    fn toggle_autostart(&self) {
        let v = !autostart::is_enabled();
        self.set_autostart(v);
    }

    fn show(&self, activate: bool, measure: Option<Sender<f64>>) {
        let Some(h) = self.host.hwnd.get() else {
            return;
        };
        if self.host.visible.get() {
            return;
        }
        let t0 = Instant::now();
        self.host.visible.set(true);
        self.host.shown.store(true, Ordering::Relaxed);
        self.ui.set_live(true);
        self.avail_h.set(win::avail_height(h));
        self.apply_latest();
        update_ui::sync(self);
        win::place(h, self.height.get());
        if let Some(tx) = measure {
            *self
                .host
                .measure
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((t0, tx));
        }
        if activate {
            win::show_active(h);
        } else {
            win::show_inactive(h);
        }
        // Moving between monitors of different scale can resize the window
        // behind our back; place it once more now that it is shown.
        win::place(h, self.height.get());
        // The footer's age counts up once a second, only while shown.
        self.ago
            .start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
                with_panel(|p| p.update_ago())
            });
        let _ = self.host.reader.send(ReaderCmd::Wake(false));
    }

    /// Called as a redraw starts. The first one after an armed `show` ends the
    /// open measurement; the timer runs once the draw and present have returned.
    fn frame_drawn(&self) {
        let m = self
            .host
            .measure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some((t0, tx)) = m {
            slint::Timer::single_shot(Duration::ZERO, move || {
                let _ = tx.send(t0.elapsed().as_secs_f64() * 1000.0);
            });
        }
    }

    fn hide(&self, from_blur: bool) {
        let Some(h) = self.host.hwnd.get() else {
            return;
        };
        if !self.host.visible.get() {
            return;
        }
        self.host.visible.set(false);
        self.host.shown.store(false, Ordering::Relaxed);
        self.ago.stop();
        self.ui.set_live(false);
        self.ui.set_alert_open(false);
        self.ui.global::<Tips>().invoke_hide();
        self.close_settings();
        // The panel opens again as it was before any card.
        self.close_card();
        if from_blur {
            self.host.last_blur_hide.set(Some(Instant::now()));
        }
        win::hide(h);
        if self.host.trim {
            win::trim_working_set();
        }
    }

    /// Opens the panel, or brings an open one to the foreground.
    fn present(&self) {
        if !self.host.visible.get() {
            self.show(true, None);
        } else if let Some(h) = self.host.hwnd.get()
            && !win::is_foreground(h)
        {
            win::show_active(h);
        }
    }

    /// The global shortcut: opens, focuses an open panel that is not in
    /// front, or (a second press) closes it.
    fn on_shortcut(&self) {
        match logic::shortcut_action(self.host.visible.get(), self.is_foreground()) {
            Toggle::Open => self.show(true, None),
            Toggle::Focus => self.present(),
            Toggle::Close => self.hide(false),
        }
    }

    /// Mouse-down on the tray icon: note whether the panel counts as open.
    /// The blur that this click causes arrives before the click is released.
    fn click_down(&self) {
        let since = self.host.last_blur_hide.get().map(|t| t.elapsed());
        self.host.click_was_open.set(logic::open_at_click(
            self.host.visible.get(),
            since,
            REOPEN_GUARD,
        ));
    }

    /// Mouse-up on the tray icon: open or close, as decided at mouse-down.
    fn click_up(&self) {
        match logic::click_action(
            self.host.click_was_open.replace(false),
            self.host.visible.get(),
        ) {
            ClickAction::Open => self.present(),
            ClickAction::Close => self.hide(false),
            ClickAction::Nothing => {}
        }
    }
}

type CachedRows = (Vec<AppRow>, Vec<AppRow>, Option<Wsl>);

fn spawn_reader(
    sample: bool,
    latest: Arc<Mutex<Option<Latest>>>,
    store: Arc<Mutex<Store>>,
    shown: Arc<AtomicBool>,
    knobs: Knobs,
    forced_pct: Option<u8>,
    rx: mpsc::Receiver<ReaderCmd>,
) {
    std::thread::spawn(move || {
        let Knobs {
            refresh,
            alert_level,
            wanted,
        } = knobs;
        // A development knob: 0, 1 or 2 made-up graphics cards.
        let cards = std::env::var("PULSE_GPUS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .map(|n| n.min(2));
        let mut src: Box<dyn Source> = if sample {
            Box::new(Sample::with_cards(cards.unwrap_or(1)))
        } else {
            pulse_readings::system()
        };
        let stress = std::env::var_os("PULSE_STRESS").is_some();
        let warn = std::env::var_os("PULSE_WARN").is_some();
        let no_apps = std::env::var_os("PULSE_NOAPPS").is_some();
        // A development knob: WSL not running (`off`), running many Linux
        // programs (`many`), or with its swap in use not read (`noswap`),
        // for the WSL card's cases.
        let wsl_knob = std::env::var("PULSE_WSL").ok();
        // A development knob: the Network card's cases (see `logic::apply_net`).
        let net_knob = std::env::var("PULSE_NET").ok();
        let drives_sim = std::env::var("PULSE_DRIVES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok());
        let battery = std::env::var("PULSE_BATTERY")
            .ok()
            .and_then(|v| logic::parse_battery(&v));
        let mut hist = History::default();
        let rules = if forced_pct.is_some() {
            Rules::TEST
        } else {
            Rules::NORMAL
        };
        let mut low_mem = Alert::new(Instant::now());
        // Rows from the last scan, kept for readings taken while hidden.
        let mut rows: CachedRows = Default::default();
        let mut force_apps = false;
        // The tray picture last sent to the UI thread.
        let mut tray_key: Option<tray::Key> = None;
        if sample {
            // Like the reference page, which starts with 60 samples, 2 s apart.
            let now = Instant::now();
            for i in 0..60u32 {
                let at = now.checked_sub(TICK * (60 - i)).unwrap_or(now);
                hist.push(&src.read(false), at);
            }
        }
        loop {
            let visible = shown.load(Ordering::Relaxed);
            // A reading nobody looks at is not taken (a hidden tile).
            src.want(logic::wanted_from(wanted.load(Ordering::Relaxed)));
            let listed = visible || force_apps;
            let mut snap = src.read(listed);
            if snap.apps.is_empty() {
                snap.apps.clone_from(&rows.0);
                snap.apps_by_cpu.clone_from(&rows.1);
                snap.wsl.clone_from(&rows.2);
            } else {
                rows = (
                    snap.apps.clone(),
                    snap.apps_by_cpu.clone(),
                    snap.wsl.clone(),
                );
            }
            let pct = forced_pct.unwrap_or_else(|| alert::percent(snap.mem_used, snap.mem_total));
            if low_mem.observe(
                Instant::now(),
                pct,
                alert_level.load(Ordering::Relaxed),
                &rules,
            ) {
                // The one extra per-process scan the alert asks for, taken only
                // when a notice is due (a hidden reading skips the scan).
                let apps = if visible {
                    snap.apps.clone()
                } else {
                    src.read(true).apps
                };
                let body = alert::body(&apps)
                    .unwrap_or_else(|| "Close a few programs to free some.".to_owned());
                let sent = notice::show(&alert::title(pct), &body);
                if forced_pct.is_some() {
                    // PULSE_MEM_PCT runs leave a line next to the settings file,
                    // so a test can tell the shell took the notice.
                    let line = format!("{} {}\n", if sent { "sent" } else { "refused" }, body);
                    let path = pulse_platform::settings_path().with_file_name("alert.log");
                    let _ = std::fs::write(path, line);
                }
            }
            if no_apps {
                // A development knob: shows the "Reading apps" row.
                snap.apps.clear();
                snap.apps_by_cpu.clear();
                snap.wsl = None;
            }
            match wsl_knob.as_deref().map(str::trim) {
                Some("off") => snap.wsl = None,
                Some("many") => {
                    if let Some(w) = snap.wsl.as_mut() {
                        view::many_linux_programs(w);
                    }
                }
                Some("noswap") => {
                    if let Some(w) = snap.wsl.as_mut() {
                        w.swap_used = None;
                    }
                }
                _ => {}
            }
            if let Some(b) = &battery {
                // A development knob: a pretend battery.
                snap.battery = Some(b.clone());
            }
            if stress {
                // A development knob: very long names everywhere.
                view::stress_snapshot(&mut snap);
                snap.set_gpus(view::stress_gpus(cards.unwrap_or(1)));
                snap.gpu_detail = view::stress_gpu_detail(&snap.gpus);
            } else if let Some(n) = cards.filter(|_| !sample) {
                // The real reader with made-up cards in place of the real ones.
                snap.set_gpus(pulse_readings::sample_gpus(n, 0.5));
            }
            if warn {
                // A development knob: shows the warning colors.
                snap.cpu_pct = 92.0;
                snap.uptime_s = 9 * 86_400;
                // Memory nearly full (the alert line; no notice is sent).
                snap.mem_used = snap.mem_total / 100 * 93;
                // And the first NVMe drive that reports its health warns.
                if let Some(h) = snap
                    .drive_detail
                    .drives
                    .iter_mut()
                    .find_map(|d| d.health.as_mut())
                {
                    h.media_errors = 8;
                }
            }
            if let Some(n) = drives_sim {
                // A development knob: made-up drives after the real ones.
                let mut drives = std::mem::take(&mut snap.drives);
                pulse_readings::simulate_drives(&mut drives, n);
                snap.set_drives(drives);
            }
            if let Some(v) = &net_knob {
                // A development knob: the Network card's cases.
                let (down, up) = (snap.net_down_bps, snap.net_up_bps);
                logic::apply_net(&mut snap.net_detail, v, down, up);
            }
            if stress {
                logic::apply_net(&mut snap.net_detail, "stress", 0, 0);
            }
            force_apps = false;
            let now = Instant::now();
            hist.push(&snap, now);
            // The cards' history: a few additions per reading, shown or not.
            // Once a minute, the cheap program scan behind "Grew most" (taken
            // outside the lock, so the panel never waits on it).
            let scan_due = {
                let mut s = store
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                s.push(&snap, now);
                let t = s.t(now);
                s.apps.due(t).then_some(t)
            };
            if let Some(t) = scan_due {
                let totals = src.app_totals();
                store
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .apps
                    .push(t, &totals);
            }
            let key = tray::key_for(&snap, win::system_dpi());
            let mut extra = view::Extra::from_snapshot(&snap);
            if stress {
                extra = view::Extra::stress(snap.drives.len());
                extra.gpus.clone_from(&snap.gpus);
                extra.gpu_detail.clone_from(&snap.gpu_detail);
                // The Drives card: long labels and models, every health line.
                for d in extra.drives.iter_mut().step_by(2) {
                    d.label = Some("Games, photos and everything else I keep".into());
                }
                snap.drive_detail.drives = detail::stress_disks(&extra.drives);
            }
            *latest
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Latest {
                snap,
                extra,
                hist: hist.clone(),
                at: now,
                listed,
            });
            // Shown: the UI thread hears of every reading. Hidden: only of a
            // change of the tray picture, so a hidden Pulse wakes the UI
            // thread as rarely as it can.
            if visible {
                let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.on_reading()));
            } else if tray_key != Some(key) {
                let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.update_tray()));
            }
            tray_key = Some(key);
            let wait = if visible {
                TICK
            } else {
                Duration::from_secs(u64::from(refresh.load(Ordering::Relaxed).max(2)))
            };
            match rx.recv_timeout(wait) {
                Ok(ReaderCmd::Wake(f)) => force_apps = f,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

fn initial_tray_icon() -> Icon {
    let key = tray::Key::new(tray::size_for_dpi(win::system_dpi()), 0.0, 0.0, false);
    Icon::from_rgba(tray::render(&key), key.size, key.size).expect("valid icon buffer")
}

#[allow(clippy::too_many_lines)]
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // `--quit` (the installer): ask the running app to quit, do not start one.
    if std::env::args_os().any(|a| a == "--quit") {
        let gone = single::request_quit(Duration::from_secs(5));
        std::process::exit(i32::from(!gone));
    }
    if let Some(f) = win::scale_override() {
        // SAFETY: nothing else runs yet; this is the first thing the process does.
        unsafe { std::env::set_var("SLINT_SCALE_FACTOR", f.to_string()) };
    }
    let cfg = Config::from_env();
    let mut settings = Settings::load();
    // Test hooks: the view and the Linux list, whatever the file says.
    if let Some(v) = cfg.view {
        settings.view = v;
    }
    if let Some(hide) = cfg.hide.as_deref() {
        settings.tiles = logic::apply_hide(settings.tiles, hide);
    }

    // Owns the panel so it is never a taskbar or Alt+Tab window, not even
    // while Slint shows it once to create it (see `win::create_owner`).
    let owner = win::create_owner();
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(std::env::var("PULSE_RENDERER").unwrap_or_else(|_| "skia-software".into()))
        .with_winit_window_attributes_hook(move |a| {
            // Offscreen, never activated, fixed size, no taskbar button: the
            // real position and visibility come from `Panel::show`. Slint
            // makes the window visible itself when it is shown, so it cannot
            // be created invisible here (`with_visible(false)` is overridden
            // by `Window::show`); the timer below hides it as soon as it exists.
            let a = a
                .with_active(false)
                .with_resizable(false)
                .with_transparent(true)
                .with_skip_taskbar(true)
                .with_position(PhysicalPosition::new(-32000, -32000));
            if owner == 0 {
                a
            } else {
                a.with_owner_window(owner)
            }
        })
        .select()?;

    // One running copy. Taken once the backend is selected, so a second start
    // or `--quit` that arrives from here on is kept (`PENDING`) until the
    // window exists, not dropped. A second start opens the first one's panel
    // and exits quietly.
    let Some(instance) = single::Instance::acquire_with(
        || {
            PENDING.request_show();
            let _ = slint::invoke_from_event_loop(apply_pending);
        },
        // The same path as the tray's Exit: the loop ends and `run` removes the icon.
        || {
            PENDING.request_quit();
            let _ = slint::invoke_from_event_loop(apply_pending);
        },
    ) else {
        return Ok(());
    };
    let exe = std::env::current_exe().unwrap_or_default();
    // Updates check and install only for the installed copy, by the same
    // rule as Start with Windows. An update kept for this start ("Install
    // automatically") installs now, silently, before the panel, the tray or
    // the reader exist, and only now that no other Pulse runs: Pulse leaves,
    // and the setup starts it again when it is done.
    let installed = autostart::auto_sync_allowed(&exe, cfg.test_run);
    let Some(updates) = update_ui::at_start(installed, settings.updates) else {
        drop(instance);
        std::process::exit(0);
    };
    // Start with Windows follows the setting only for the installed exe
    // (`Pulse.exe`; development builds are `pulse-native.exe`) and never in a
    // test run; it never takes the value over from another existing copy.
    if installed {
        let _ = autostart::sync(settings.autostart);
    }

    let ui = PanelWindow::new()?;
    ui.global::<Theme>()
        .set_animate(pulse_platform::animations_enabled());
    if let Some(n) = cfg.alert_hover {
        ui.set_alert_hover(n - 1);
    }

    let latest = Arc::new(Mutex::new(None));
    // The sample readings come with a made-up day, so every range is drawn.
    let store = Arc::new(Mutex::new(if cfg.sample {
        Store::sample(Instant::now())
    } else {
        Store::new(Instant::now())
    }));
    let shown = Arc::new(AtomicBool::new(false));
    let knobs = Knobs {
        refresh: Arc::new(AtomicU8::new(settings.hidden_refresh_s)),
        alert_level: Arc::new(AtomicU8::new(0)),
        wanted: Arc::new(AtomicU8::new(logic::wanted_bits(settings.tiles))),
    };
    let (tx, rx) = mpsc::channel();
    spawn_reader(
        cfg.sample,
        latest.clone(),
        store.clone(),
        shown.clone(),
        knobs.clone(),
        cfg.mem_pct,
        rx,
    );

    // The global shortcut: registered from the saved settings; if it is
    // taken or invalid the app still starts and Settings says so.
    let hotkey = Listener::spawn(|| {
        let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.on_shortcut()));
    });
    let mut hotkey_note = None;
    let mut hotkey_ok = false;
    if settings.shortcut_on() {
        match Combo::parse(&settings.hotkey) {
            Some(c) => match hotkey.set(Some(c)) {
                Ok(()) => hotkey_ok = true,
                Err(e) => hotkey_note = Some(record::error_note(e, c)),
            },
            None => {
                hotkey_note = Some(record::NOT_VALID.to_owned());
            }
        }
    }

    let measure: Measure = Arc::new(Mutex::new(None));
    let host = WinHost {
        hwnd: Cell::new(None),
        visible: Cell::new(false),
        last_blur_hide: Cell::new(None),
        base_blur: !cfg.show && cfg.selftest_report.is_none(),
        shown,
        reader: tx.clone(),
        measure: measure.clone(),
        icons: Icons::spawn(),
        trim: std::env::var_os("PULSE_NOTRIM").is_none(),
        hotkey,
        knobs,
        tray: RefCell::new(None),
        click_was_open: Cell::new(false),
    };
    let panel = Panel::new(
        ui,
        host,
        Start {
            settings: settings.clone(),
            version: crate::update::VERSION,
            latest,
            store,
            system_drive: pulse_readings::system_drive(),
            theme_override: cfg.theme,
            range_hook: cfg.range,
            wslconfig: WslConfigSource::new(cfg.wslconfig.as_deref(), cfg.sample),
            hotkey_ok,
        },
    );
    PANEL.with(|p| *p.borrow_mut() = Some(panel.clone()));
    panel.ui.set_autostart(settings.autostart);
    if let Some(note) = hotkey_note {
        panel.set_note(&note, true);
    }
    // The checks on a timer, as "Updates" says.
    update_ui::start(updates, settings.updates, settings.update_notices);

    // Tray: left click toggles, right click opens the menu.
    let menu = Menu::new();
    let open = MenuItem::new("Open Pulse", true, None);
    let keep = CheckMenuItem::new(
        "Keep open when I click away",
        true,
        settings.keep_open,
        None,
    );
    let auto = CheckMenuItem::new(
        "Start with Windows",
        true,
        if cfg.test_run {
            settings.autostart
        } else {
            autostart::is_enabled()
        },
        None,
    );
    let settings_item = MenuItem::new("Settings", true, None);
    let exit = MenuItem::new("Exit", true, None);
    menu.append_items(&[
        &open,
        &PredefinedMenuItem::separator(),
        &keep,
        &auto,
        &settings_item,
        &PredefinedMenuItem::separator(),
        &exit,
    ])?;
    let ids: [MenuId; 5] = [
        open.id().clone(),
        keep.id().clone(),
        auto.id().clone(),
        settings_item.id().clone(),
        exit.id().clone(),
    ];
    let _ = MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let Some(which) = ids.iter().position(|id| *id == e.id) else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            with_panel(|p| match which {
                0 => p.present(),
                1 => p.toggle_keep_open(),
                2 => p.toggle_autostart(),
                3 => {
                    p.present();
                    p.open_settings();
                }
                _ => {
                    let _ = slint::quit_event_loop();
                }
            });
        });
    })));
    TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| match e {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Down,
            ..
        } => {
            let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.click_down()));
        }
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => {
            let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.click_up()));
        }
        // The tooltip is brought up to date when the pointer reaches the icon.
        TrayIconEvent::Enter { .. } | TrayIconEvent::Move { .. }
            if TIP_THROTTLE.allow(Instant::now()) =>
        {
            let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.refresh_tooltip()));
        }
        _ => {}
    }));
    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Pulse")
        .with_icon(initial_tray_icon())
        .build()?;
    // A click on a notice (low memory, an update) opens the panel.
    notice::attach(tray_icon.window_handle(), || {
        let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.present()));
    });
    *panel.host.tray.borrow_mut() = Some(TrayState {
        icon: tray_icon,
        key: Cell::new(None),
        tip: RefCell::default(),
        keep,
        auto,
    });

    // The native window exists once the event loop runs: finish setting it up
    // then, keep it hidden, and show it at once for PULSE_SHOW.
    panel.ui.window().show()?;
    let timer = Rc::new(slint::Timer::default());
    let t2 = timer.clone();
    let start_shown = cfg.show;
    let open_hook = cfg.open;
    let demo_shortcut = cfg.demo_shortcut.clone();
    let tip_hook = cfg.tip.clone();
    let selftest = cfg.selftest_report.clone();
    let selftest_tx = tx;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(5),
        move || {
            with_panel(|p| {
                let Some(h) = p.find_hwnd() else { return };
                t2.stop();
                win::hide(h);
                win::style_tool_window(h);
                win::no_system_corners(h);
                p.host.hwnd.set(Some(h));
                p.sync_system_theme(None);
                p.ui.window().on_winit_window_event(|_, ev| match ev {
                    WindowEvent::RedrawRequested => {
                        with_panel(|p| p.frame_drawn());
                        EventResult::Propagate
                    }
                    WindowEvent::Focused(false) => {
                        with_panel(|p| {
                            // Recording ends when the panel loses focus, and the
                            // saved shortcut comes back.
                            if p.recording.get() {
                                p.cancel_recording();
                            }
                            if p.blur_hides() {
                                p.hide(true);
                            }
                        });
                        EventResult::Propagate
                    }
                    WindowEvent::ThemeChanged(t) => {
                        let t = *t;
                        with_panel(|p| p.sync_system_theme(Some(t)));
                        EventResult::Propagate
                    }
                    // The keys, the close request and a click or a turn of
                    // the wheel taking a tip away: the panel's own.
                    ev => {
                        let mut result = EventResult::Propagate;
                        with_panel(|p| result = p.window_event(ev));
                        result
                    }
                });
                if start_shown {
                    p.show(false, None);
                } else if p.host.trim {
                    win::trim_working_set();
                }
                match open_hook {
                    Some(OpenHook::Settings) => {
                        p.open_settings();
                        if let Some(demo) = demo_shortcut.as_deref() {
                            p.demo_shortcut(demo);
                        }
                    }
                    Some(OpenHook::SettingsMid) => {
                        p.open_settings();
                        p.ui.set_scroll_hold(0.5);
                    }
                    Some(OpenHook::SettingsEnd) => {
                        p.open_settings();
                        // The sheet stays scrolled to its end as rows come in.
                        p.ui.set_scroll_end(true);
                    }
                    Some(OpenHook::Card {
                        card: Card::Wsl,
                        more,
                    }) => open_wsl_when_listed(more, 0),
                    Some(OpenHook::Card { card, more }) => {
                        p.toggle_card(card as i32);
                        if more {
                            // As a person would: once the card has opened.
                            slint::Timer::single_shot(Duration::from_millis(400), || {
                                with_panel(|p| p.toggle_more());
                            });
                        }
                    }
                    Some(OpenHook::Alerts) => p.ui.set_alert_open(true),
                    None => {}
                }
                if let Some(key) = tip_hook.clone() {
                    // Once a card has opened and the first reading is in.
                    slint::Timer::single_shot(TIP_HOOK_AFTER, move || {
                        with_panel(|p| p.ui.global::<Tips>().set_force(key.as_str().into()));
                    });
                }
                if let Some(report) = selftest.clone() {
                    spawn_selftest(report, selftest_tx.clone());
                }
                // A second start or `--quit` that came in while starting.
                apply_pending();
            });
        },
    );

    slint::run_event_loop_until_quit()?;
    // Take the panel apart here, while the other threads are alive: the tray
    // icon leaves the notification area, the shortcut listener and the single
    // instance thread are joined. Left to the thread-local's destructor at
    // process exit it would join them during teardown, where that can panic
    // (and a panic aborts). Then leave without running destructors.
    drop(panel.host.tray.borrow_mut().take());
    let in_tls = PANEL.with(|p| p.borrow_mut().take());
    drop(in_tls);
    drop(panel);
    drop(instance);
    std::process::exit(0);
}

/// PULSE_SELFTEST: after 3 s open and close the panel five times without
/// activating, one second apart, and write how long each open took.
fn spawn_selftest(report: String, reader: Sender<ReaderCmd>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        // One scan with apps so the first open has rows to draw, like any
        // open after the first one does.
        let _ = reader.send(ReaderCmd::Wake(true));
        std::thread::sleep(Duration::from_millis(500));
        let mut times = Vec::new();
        for _ in 0..5 {
            let (tx, rx) = mpsc::channel();
            let _ = slint::invoke_from_event_loop(move || with_panel(|p| p.show(false, Some(tx))));
            times.push(rx.recv_timeout(Duration::from_secs(5)).unwrap_or(-1.0));
            std::thread::sleep(Duration::from_millis(500));
            let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.hide(false)));
            std::thread::sleep(Duration::from_millis(500));
        }
        let list: Vec<String> = times.iter().map(|t| format!("{t:.1}")).collect();
        let json = format!("{{\"shell\":\"native\",\"open_ms\":[{}]}}", list.join(","));
        if !report.is_empty() {
            let _ = std::fs::write(&report, json);
        }
    });
}
