//! The tray app: window life cycle, tray icon and menu, settings, shortcut,
//! reader thread and test hooks.

use crate::alert::{self, Alert, Rules};
use crate::detail::{self, Card};
use crate::history::{Range, Store};
use crate::logic::{self, ClickAction, OpenHook, Pending, PendingAction, Throttle, Toggle};
use crate::notice;
use crate::record::{self, Mods, Pressed, Step};
use crate::stars;
use crate::tray;
use crate::view::{self, AppView, Bottom, Dot, History, Picks, RowKind};
use crate::win::{self, Hwnd};
use crate::wslcard;
use pulse_platform::hotkey::{Combo, Listener};
use pulse_platform::{
    Appearance, CardDetail, Choice, CompactTaps, HistoryRange, LongCards, PanelView, Settings,
    Sort, TaskManagerLink, autostart, single,
};
use pulse_readings::{AppRow, IconImage, Sample, Snapshot, Source, Wsl, icon_rgba};
use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::{Key, NamedKey, PhysicalKey};
use slint::winit_030::winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Theme as WinitTheme;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

slint::include_modules!();

mod update_ui;

/// Reader tick while the panel is shown.
const TICK: Duration = Duration::from_secs(2);
/// A tray click this soon after a blur-hide is the click that caused the blur.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
/// The tooltip is refreshed when the pointer is over the tray icon, at most this often.
const TIP_EVERY: Duration = Duration::from_secs(1);
/// `PULSE_TIP` shows its tip this long after the start: past a card's
/// opening (200 ms) and the first readings.
const TIP_HOOK_AFTER: Duration = Duration::from_millis(1500);
/// The choices of "Refresh while hidden", in seconds.
const REFRESH_CHOICES: [u8; 3] = [2, 5, 10];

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
    /// settled (for screenshots; the keys are listed in the README).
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

/// Newest reading, kept by the reader thread whether or not the panel is shown.
struct Latest {
    snap: Snapshot,
    extra: view::Extra,
    hist: History,
    at: Instant,
    /// Whether this reading listed the network adapters (a shown panel's
    /// reading does; a hidden one leaves them out).
    listed: bool,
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
                        if p.visible.get() {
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

struct Panel {
    ui: PanelWindow,
    model: Rc<VecModel<AppItem>>,
    /// The current problems, for the alert line on the title row.
    alerts: Rc<VecModel<AlertItem>>,
    /// What the Graphics and Drives tiles show, one entry per starred card
    /// or drive, and which of them is on show now (they take turns).
    gpu_tiles: Rc<VecModel<GpuTurn>>,
    drive_tiles: Rc<VecModel<DriveTurn>>,
    gpu_at: Cell<usize>,
    drive_at: Cell<usize>,
    /// The compact cards from the bottom row, their heights for what the PC
    /// has (see `detail::dense_low_heights`), from the newest reading that
    /// listed the adapters and disks (a hidden reading lists neither).
    low_heights: Cell<Option<[f32; 3]>>,
    /// The drive Windows runs from, the Drives tile's default.
    system_drive: Option<String>,
    hwnd: Cell<Option<Hwnd>>,
    visible: Cell<bool>,
    last_blur_hide: Cell<Option<Instant>>,
    /// Hide when the panel loses focus (off for PULSE_SHOW and PULSE_SELFTEST).
    base_blur: bool,
    latest: Arc<Mutex<Option<Latest>>>,
    shown: Arc<AtomicBool>,
    reader: Sender<ReaderCmd>,
    measure: Measure,
    icons: Icons,
    trim: bool,
    /// Logical height the panel may use on the monitor it opens on.
    avail_h: Cell<f32>,
    /// PULSE_THEME (1 light, 2 dark), which wins over the Appearance setting.
    theme_override: i32,
    /// Height of the view itself (no Settings sheet), from the newest reading.
    own_h: Cell<f32>,
    /// Height the window has now: `own_h`, or taller while Settings is open.
    height: Cell<f32>,
    settings: RefCell<Settings>,
    hotkey: Listener,
    /// The saved shortcut is registered (the footer only names a working one).
    hotkey_ok: Cell<bool>,
    recording: Cell<bool>,
    mods: Cell<Mods>,
    /// The message under the shortcut field (empty: the usual help line) and
    /// whether it is a warning.
    note_msg: RefCell<String>,
    note_warn: Cell<bool>,
    reading_at: Cell<Instant>,
    /// Counts the footer's "Updated Ns ago"; runs only while the panel is shown.
    ago: slint::Timer,
    /// Read by the reader thread.
    knobs: Knobs,
    tray: RefCell<Option<TrayState>>,
    /// At mouse-down on the tray icon: the panel counted as open.
    click_was_open: Cell<bool>,
    /// The history behind the cards' charts, fed by the reader thread.
    store: Arc<Mutex<Store>>,
    /// The open card, its range and whether its More is open.
    card: Cell<Option<Card>>,
    range: Cell<Range>,
    more: Cell<bool>,
    /// `PULSE_RANGE`: the range every card opens on, over the setting.
    range_hook: Option<Range>,
    /// The Memory card's programs under More.
    mem_apps: Rc<VecModel<AppItem>>,
    /// The Processor card's bars and its programs under More.
    cpu_cores: Rc<VecModel<f32>>,
    cpu_apps: Rc<VecModel<AppItem>>,
    /// The Drives card's drives, and the drive picked for its chart (`None`:
    /// the drive the tile shows).
    drives_rows: Rc<VecModel<DriveItem>>,
    charted_drive: RefCell<Option<String>>,
    /// The Graphics card's dashed lines, legend and rows.
    gpu_lines: Rc<VecModel<SharedString>>,
    gpu_legend: Rc<VecModel<SharedString>>,
    gpu_rows: Rc<VecModel<GpuRowItem>>,
    /// The Network card's adapters.
    net_adapters: Rc<VecModel<NetAdapterItem>>,
    /// Settings' "Graphics cards": every card on the PC.
    set_cards: Rc<VecModel<SetCard>>,
    /// "Compact panel taps" on Expand: a tap in the compact panel shows the
    /// expanded one with that card, until the card closes. Not saved.
    expanded_for_card: Cell<bool>,
    /// The WSL card's bars and its Linux programs, before More and under it.
    wsl_limits: Rc<VecModel<WslLimit>>,
    wsl_top: Rc<VecModel<AppItem>>,
    wsl_rest: Rc<VecModel<AppItem>>,
    /// Where the WSL card's limits come from: `PULSE_WSLCONFIG`, else the
    /// sample's own (`PULSE_SAMPLE=1`), else `%UserProfile%\.wslconfig`.
    wslconfig: WslConfigSource,
}

/// Where the WSL card reads `.wslconfig` from.
enum WslConfigSource {
    /// `%UserProfile%\.wslconfig`, read each time the open card is drawn (a
    /// small file; an edit shows at once).
    Profile,
    /// A fixed answer (the sample run, `PULSE_WSLCONFIG=none|unreadable`).
    Fixed(pulse_readings::wslconfig::WslConfig),
    /// `PULSE_WSLCONFIG=<path>`.
    File(std::path::PathBuf),
}

impl WslConfigSource {
    fn new(hook: Option<&str>, sample: bool) -> Self {
        use pulse_readings::wslconfig::{WslConfig, parse};
        match hook {
            Some(v) if v.eq_ignore_ascii_case("none") => Self::Fixed(WslConfig::Missing),
            Some(v) if v.eq_ignore_ascii_case("unreadable") => Self::Fixed(WslConfig::Unreadable),
            Some(path) => Self::File(path.into()),
            None if sample => Self::Fixed(WslConfig::Found(parse(crate::wslcard::SAMPLE_CONFIG))),
            None => Self::Profile,
        }
    }

    fn read(&self) -> pulse_readings::wslconfig::WslConfig {
        match self {
            Self::Profile => pulse_readings::wslconfig::read(),
            Self::Fixed(c) => c.clone(),
            Self::File(p) => pulse_readings::wslconfig::read_at(p),
        }
    }
}

/// The open card's figures, built while the newest reading is locked and
/// handed to the panel after.
enum CardView {
    Memory(MemCardData, Vec<AppView>, Vec<String>),
    Processor(CpuCardData, Vec<f32>, Vec<AppView>),
    Drives(DrivesCardData, Vec<DriveItem>, f32),
    Graphics(GpuCardData, detail::GraphicsCard),
    Network(NetCardData, Vec<detail::AdapterRow>),
    Wsl(Box<wslcard::WslCard>),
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

/// Puts `items` into `model`: rows are rewritten in place while the count is
/// the same (a redraw of every row each reading is avoided), else replaced.
fn fill<T: Clone + 'static>(model: &VecModel<T>, items: impl Iterator<Item = T>) {
    let items: Vec<T> = items.collect();
    if model.row_count() == items.len() {
        for (i, r) in items.into_iter().enumerate() {
            model.set_row_data(i, r);
        }
    } else {
        model.set_vec(items);
    }
}

fn refresh_index(secs: u8) -> i32 {
    REFRESH_CHOICES
        .iter()
        .position(|&s| s == secs)
        .map_or(0, |i| i as i32)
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

/// What one key press means to the recorder: the physical key (so digit rows
/// and non-Latin layouts work) plus the layout's letter, see
/// [`record::pressed_from_code`].
fn pressed_from(ev: &slint::winit_030::winit::event::KeyEvent) -> Pressed {
    let PhysicalKey::Code(code) = ev.physical_key else {
        return Pressed::Other;
    };
    let latin = match ev.key_without_modifiers() {
        Key::Character(s) => s.chars().next().filter(char::is_ascii_alphabetic),
        _ => None,
    };
    // winit's `KeyCode` names are the variant names (`KeyA`, `Digit1`, `F5`).
    record::pressed_from_code(&format!("{code:?}"), latin)
}

/// Applies a request that arrived before the window existed, once it does.
fn apply_pending() {
    with_panel(|p| match PENDING.take(p.hwnd.get().is_some()) {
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
        self.hwnd.get().is_some_and(win::is_foreground)
    }

    fn blur_hides(&self) -> bool {
        self.base_blur && !self.settings.borrow().keep_open
    }

    fn apply_latest(&self) {
        let guard = self
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(l) = guard.as_ref() else { return };
        let mut mode = self.mode();
        let has_battery = l.extra.battery.is_some();
        let bottom = Bottom::new(mode.shown, has_battery);
        // The compact panel keeps room for its bottom-row cards at the size
        // they have on this PC: measured from a reading that listed the
        // adapters and disks (the first reading stands in until one does).
        if l.listed || self.low_heights.get().is_none() {
            let rows: Vec<f32> = l
                .extra
                .drives
                .iter()
                .map(|d| detail::drive_line_h(l.snap.drive_detail.of(&d.name)))
                .collect();
            self.low_heights.set(Some(detail::dense_low_heights(
                l.extra.gpus.len(),
                &rows,
                l.snap.net_detail.adapters.len(),
            )));
        }
        mode.low_card = bottom.low_card(self.low_heights.get().unwrap_or_default());
        let v = view::build(&l.snap, &l.extra, &l.hist, &mode, Instant::now());
        self.reading_at.set(l.at);
        // A card opened from a bottom tile closes when its tile is hidden.
        if self.card.get() == Some(Card::Graphics) && !bottom.gpu {
            self.close_card();
        }
        if self.card.get() == Some(Card::Drives) && !bottom.drive {
            self.close_card();
        }
        if self.card.get() == Some(Card::Network) && !bottom.net {
            self.close_card();
        }
        // The WSL card closes when WSL stops (its row is gone). A reading
        // with no app list yet (the first one, taken before the panel shows)
        // does not say WSL stopped.
        if self.card.get() == Some(Card::Wsl) && l.snap.wsl.is_none() && !l.snap.apps.is_empty() {
            self.close_card();
        }
        // "Detail cards" on Compact: the short cards in either panel.
        let dense = mode.view == PanelView::Compact
            || self.settings.borrow().card_detail == CardDetail::Compact;
        let card = self.card_view(&l.snap, &l.extra, l.listed, dense, mode.sort);
        // The WSL row's place in the list: the rows above it are apps.
        let wsl_at = v.apps.iter().position(|r| r.kind == RowKind::Wsl);
        let set_cards = view::set_cards(&l.snap.gpus, &l.snap.gpu_detail, &mode.picks);
        let net_icon = detail::tile_icon(&l.snap.net_detail, l.listed);
        drop(guard);
        fill(
            &self.set_cards,
            set_cards.into_iter().map(|c| SetCard {
                name: c.name.into(),
                built_in: c.built_in,
                shown: c.shown,
                star: c.star,
                star_last: c.star_last,
                show_last: c.show_last,
            }),
        );
        match card {
            Some(CardView::Memory(data, apps, out)) => {
                self.ui.set_mem_card(data);
                // Each app with its memory not in RAM beside it.
                let items: Vec<AppItem> = apps
                    .into_iter()
                    .zip(out)
                    .map(|(a, o)| AppItem {
                        extra: o.into(),
                        ..self.app_item(a)
                    })
                    .collect();
                fill(&self.mem_apps, items.into_iter());
            }
            Some(CardView::Processor(data, cores, apps)) => {
                self.ui.set_cpu_card(data);
                fill(&self.cpu_cores, cores.into_iter());
                let items: Vec<AppItem> = apps.into_iter().map(|a| self.app_item(a)).collect();
                fill(&self.cpu_apps, items.into_iter());
            }
            Some(CardView::Drives(data, rows, list_max)) => {
                self.ui.set_drives_card(data);
                self.ui.set_drives_list_max(list_max);
                fill(&self.drives_rows, rows.into_iter());
            }
            Some(CardView::Graphics(data, c)) => {
                self.ui.set_gpu_card(data);
                self.ui.set_gpu_stars(c.stars);
                self.ui.set_gpu_turns(c.turns);
                fill(
                    &self.gpu_lines,
                    c.more_lines.into_iter().map(SharedString::from),
                );
                fill(
                    &self.gpu_legend,
                    c.legend.into_iter().map(SharedString::from),
                );
                fill(
                    &self.gpu_rows,
                    c.rows.into_iter().map(|r| GpuRowItem {
                        at: i32::try_from(r.at).unwrap_or(0),
                        name: r.name.into(),
                        built_in: r.built_in,
                        busy: r.busy.into(),
                        work: r.work.into(),
                        frac: r.frac,
                        mem: r.mem.into(),
                        mem_short: r.mem_short.into(),
                        temp: r.temp.into(),
                        hotspot: r.hotspot.into(),
                        no_temp: r.no_temp,
                        star: r.star,
                        last: r.last,
                    }),
                );
            }
            Some(CardView::Network(data, adapters)) => {
                self.ui.set_net_card(data);
                fill(
                    &self.net_adapters,
                    adapters.into_iter().map(|a| NetAdapterItem {
                        name: a.name.into(),
                        model: a.model.into(),
                        wifi: a.wifi,
                        connected: a.connected,
                        bars: a.bars,
                        down: a.down.into(),
                        up: a.up.into(),
                        label: a.label.into(),
                        tip: a.tip.into(),
                    }),
                );
            }
            Some(CardView::Wsl(c)) => {
                let c = *c;
                let [a, code, b] = c.source;
                self.ui.set_wsl_card(WslCardData {
                    source_a: a.into(),
                    source_code: code.into(),
                    source_b: b.into(),
                    more_label: c.more_label.into(),
                    none: c.none.into(),
                });
                fill(
                    &self.wsl_limits,
                    c.limits.into_iter().map(|r| WslLimit {
                        name: r.name.into(),
                        frac: r.frac,
                        bar: r.bar,
                        lead: r.lead.into(),
                        big: r.big.into(),
                        tail: r.tail.into(),
                    }),
                );
                let mut lines = c.lines.into_iter().map(|a| self.app_item(a));
                let top: Vec<AppItem> = lines.by_ref().take(c.shown).collect();
                fill(&self.wsl_top, top.into_iter());
                fill(&self.wsl_rest, lines);
            }
            None => {}
        }
        self.ui
            .set_wsl_at(wsl_at.and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
        let ui = &self.ui;
        // The view, the Linux list and the tiles that are shown set the
        // height; the window follows (the panel grows or shrinks upward from
        // the corner).
        self.own_h.set(view::view_height(
            mode.view,
            &v.apps,
            bottom,
            mode.low_card,
            self.avail_h.get(),
        ));
        self.set_height();
        fill(
            &self.alerts,
            v.alerts.into_iter().map(|a| AlertItem {
                title: a.title.into(),
                detail: a.detail.into(),
                link: a.link.into(),
                card: a.card,
                level: a.level,
            }),
        );
        ui.set_cpu_big(v.cpu_big.into());
        ui.set_cpu_sub(v.cpu_sub.into());
        ui.set_cpu_restart(v.cpu_restart);
        ui.set_cpu_line(v.cpu_line.into());
        ui.set_cpu_fill(v.cpu_fill.into());
        ui.set_mem_big(v.mem_big.into());
        ui.set_mem_sub(v.mem_sub.into());
        ui.set_mem_line(v.mem_line.into());
        ui.set_mem_fill(v.mem_fill.into());
        let t = v.tiles;
        fill(
            &self.gpu_tiles,
            t.gpu.into_iter().map(|g| GpuTurn {
                head: g.head.into(),
                big: g.big.into(),
                temp: g.temp.into(),
                sub: g.sub.into(),
                missing: g.missing,
                frac: g.frac,
            }),
        );
        fill(
            &self.drive_tiles,
            t.drives.into_iter().map(|d| DriveTurn {
                name: d.name.into(),
                head: d.head.into(),
                big: d.big.into(),
                sub: d.sub.into(),
                missing: d.missing,
                frac: d.frac,
            }),
        );
        self.show_turns();
        ui.set_has_battery(has_battery);
        ui.set_show_gpu(bottom.gpu);
        ui.set_show_drive(bottom.drive);
        ui.set_show_net(bottom.net);
        ui.set_show_bat(bottom.bat);
        ui.set_net_big(t.net_big.into());
        ui.set_net_sub(t.net_sub.into());
        ui.set_net_down(t.net_down.into());
        ui.set_net_down_unit(t.net_down_unit.into());
        if let Some((kind, bars, words)) = net_icon {
            ui.set_net_icon(kind);
            ui.set_net_icon_bars(bars);
            ui.set_net_icon_label(words.into());
        }
        if let Some(b) = t.battery {
            ui.set_bat_big(b.big.into());
            ui.set_bat_sub(b.sub.into());
            ui.set_bat_frac(b.frac);
            ui.set_bat_low(b.low);
        }
        let rows: Vec<AppItem> = v.apps.into_iter().map(|a| self.app_item(a)).collect();
        if self.model.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                self.model.set_row_data(i, r);
            }
        } else {
            self.model.set_vec(rows);
        }
        self.update_ago();
    }

    /// One row as the panel draws it, with its icon when it is ready.
    fn app_item(&self, a: AppView) -> AppItem {
        let icon = a.path.as_deref().and_then(|p| self.icons.get(p));
        AppItem {
            kind: match a.kind {
                RowKind::App => 0,
                RowKind::Wsl => 1,
                RowKind::Sub => 2,
                RowKind::Reading => 3,
            },
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
            letter: SharedString::from(a.letter),
            color: slint::Color::from_rgb_u8(a.rgb[0], a.rgb[1], a.rgb[2]),
            name: a.name.into(),
            detail: a.detail.into(),
            value: a.value.into(),
            frac: a.frac,
            state: match a.dot {
                Dot::None => 0,
                Dot::Idle => 1,
                Dot::Busy => 2,
            },
            age: a.age.into(),
            port: a.port.into(),
            has_mark: a.mark.is_some(),
            mark_path: a.mark.map(|m| m.path).unwrap_or_default().into(),
            mark_dark_ink: a.mark.is_some_and(|m| m.dark_ink),
            mark_ring: a.mark.is_some_and(|m| m.ring),
            extra: SharedString::new(),
        }
    }

    /// The open card's figures from the newest reading and the store; `None`
    /// with no card open (nothing is built for a closed card).
    /// `listed`: whether the reading listed the network adapters.
    fn card_view(
        &self,
        snap: &Snapshot,
        extra: &view::Extra,
        listed: bool,
        dense: bool,
        sort: Sort,
    ) -> Option<CardView> {
        match self.card.get()? {
            Card::Memory => Some(self.memory_view(snap, dense)),
            Card::Processor => Some(self.processor_view(snap, dense)),
            Card::Graphics => Some(self.graphics_view(snap, dense)),
            Card::Drives => Some(self.drives_view(snap, extra, dense)),
            Card::Network => Some(self.network_view(snap, listed, dense)),
            Card::Wsl => {
                let config = self.wslconfig.read();
                let ask = wslcard::WslAsk {
                    dense,
                    sort,
                    config: &config,
                };
                wslcard::build(snap, ask).map(|c| CardView::Wsl(Box::new(c)))
            }
        }
    }

    /// The Drives card lists the drives as the tile sees them (`extra`, which
    /// the stress run replaces) with the disks the snapshot read.
    fn drives_view(&self, snap: &Snapshot, extra: &view::Extra, dense: bool) -> CardView {
        let charted = self.charted_drive.borrow().clone();
        let starred = self.settings.borrow().drive_stars.clone();
        let ask = detail::DrivesAsk {
            range: self.range.get(),
            dense,
            charted: charted.as_deref(),
            stars: &starred,
            system: self.system_drive.as_deref(),
        };
        let c = {
            let store = self
                .store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            detail::drives(
                &extra.drives,
                &snap.drive_detail,
                &store,
                Instant::now(),
                ask,
            )
        };
        let data = DrivesCardData {
            line: c.chart.line.into(),
            fill: c.chart.fill.into(),
            write_line: c.write_line.into(),
            empty: c.chart.empty,
            started: c.chart.started.into(),
            started2: c.chart.started2.into(),
            scale: c.scale.into(),
            ago: c.ago.into(),
            chart_name: c.chart_name.into(),
            read: c.read.into(),
            write: c.write.into(),
            speed_note: c.speed_note.into(),
            count: c.count.into(),
            stars: c.stars,
        };
        let rows = c
            .rows
            .into_iter()
            .map(|r| DriveItem {
                name: r.name.into(),
                label: r.label.into(),
                used_frac: r.used_frac,
                free: r.free.into(),
                low: r.low,
                star: r.star,
                last: r.last,
                charted: r.charted,
                health: match r.health {
                    detail::HealthLine::None => 0,
                    detail::HealthLine::Good => 1,
                    detail::HealthLine::Warn => 2,
                    detail::HealthLine::Missing => 3,
                },
                life_frac: r.life_frac,
                life: r.life.into(),
                temp: r.temp.into(),
                status: r.status.into(),
                said: r.said.into(),
                tip: view::glue_units(&r.tip).into(),
                health_tip: view::glue_units(&r.health_tip).into(),
            })
            .collect();
        CardView::Drives(data, rows, c.list_max)
    }

    /// A drive's line in the Drives card was picked: chart that drive.
    fn chart_drive(&self, index: usize) {
        let Some(row) = self.drives_rows.row_data(index) else {
            return;
        };
        *self.charted_drive.borrow_mut() = Some(row.name.to_string());
        self.apply_latest();
    }

    fn graphics_view(&self, snap: &Snapshot, dense: bool) -> CardView {
        let (starred, hidden, temp) = {
            let s = self.settings.borrow();
            (s.card_stars.clone(), s.cards_hidden.clone(), s.gpu_temp)
        };
        let ask = detail::GraphicsAsk {
            range: self.range.get(),
            dense,
            stars: &starred,
            hidden: &hidden,
            temp,
        };
        let mut c = {
            let store = self
                .store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            detail::graphics(snap, &store, Instant::now(), ask)
        };
        let chart = std::mem::take(&mut c.chart);
        let data = GpuCardData {
            line: chart.line.into(),
            fill: chart.fill.into(),
            empty: chart.empty,
            started: chart.started.into(),
            started2: chart.started2.into(),
            scale: std::mem::take(&mut c.scale).into(),
            ago: std::mem::take(&mut c.ago).into(),
        };
        CardView::Graphics(data, c)
    }

    fn network_view(&self, snap: &Snapshot, listed: bool, dense: bool) -> CardView {
        let ask = detail::NetworkAsk {
            range: self.range.get(),
            dense,
            listed,
        };
        let c = {
            let store = self
                .store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            detail::network(snap, &store, Instant::now(), ask)
        };
        let data = NetCardData {
            line: c.chart.line.into(),
            fill: c.chart.fill.into(),
            up_line: c.up_line.into(),
            empty: c.chart.empty,
            started: c.chart.started.into(),
            started2: c.chart.started2.into(),
            scale: c.scale.into(),
            ago: c.ago.into(),
            none: c.none.into(),
        };
        CardView::Network(data, c.adapters)
    }

    fn processor_view(&self, snap: &Snapshot, dense: bool) -> CardView {
        let ask = detail::ProcessorAsk {
            range: self.range.get(),
            dense,
        };
        let c = {
            let store = self
                .store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            detail::processor(snap, &store, Instant::now(), ask)
        };
        let data = CpuCardData {
            line: c.chart.line.into(),
            fill: c.chart.fill.into(),
            empty: c.chart.empty,
            started: c.chart.started.into(),
            started2: c.chart.started2.into(),
            scale: c.scale.into(),
            ago: c.ago.into(),
            cores_label: c.cores_label.into(),
            counts: c.counts.into(),
            more_label: c.more_label.into(),
            model: c.model.into(),
            layout: c.layout.into(),
            speed: c.speed.into(),
        };
        CardView::Processor(data, c.cores, c.apps)
    }

    fn memory_view(&self, snap: &Snapshot, dense: bool) -> CardView {
        let alert_level = {
            let s = self.settings.borrow();
            s.low_mem_alert.then_some(s.low_mem_level)
        };
        let ask = detail::MemoryAsk {
            range: self.range.get(),
            dense,
            alert_level,
        };
        let m = {
            let store = self
                .store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            detail::memory(snap, &store, Instant::now(), ask)
        };
        let data = MemCardData {
            line: m.chart.line.into(),
            fill: m.chart.fill.into(),
            dash: m.chart.dash.into(),
            alert_y: m.chart.alert_y,
            empty: m.chart.empty,
            started: m.chart.started.into(),
            started2: m.chart.started2.into(),
            scale: m.scale.into(),
            alert: m.alert.into(),
            ago: m.ago.into(),
            used_frac: m.used_frac,
            comp_frac: m.comp_frac,
            cache_frac: m.cache_frac,
            in_use: m.in_use.into(),
            cache: m.cache.into(),
            free: m.free.into(),
            avail: m.avail.into(),
            note: m.note.into(),
            grew_head: m.grew_head.into(),
            grew_name: m.grew_name.into(),
            grew_val: m.grew_val.into(),
            grew_when: m.grew_when.into(),
            grew_note: m.grew_note.into(),
            grew2_name: m.grew2_name.into(),
            grew2_val: m.grew2_val.into(),
            grew2_when: m.grew2_when.into(),
            more_label: m.more_label.into(),
            counts: m.counts.into(),
        };
        CardView::Memory(data, m.apps, m.out)
    }

    /// A tile asked for its card (`which`, see [`Card`]): open it on the
    /// first range with More closed, or close it when it is the open one.
    fn toggle_card(&self, which: i32) {
        let asked = Card::from_index(which);
        if asked.is_none() || self.card.get() == asked {
            self.close_card();
            return;
        }
        // "Compact panel taps" on Expand: the tap shows the expanded panel
        // with its card (round 11); closing the card goes back.
        let (taps, everything) = {
            let s = self.settings.borrow();
            (s.compact_taps, s.long_cards == LongCards::Everything)
        };
        if self.view() == PanelView::Compact && taps == CompactTaps::Expand {
            self.expanded_for_card.set(true);
            self.ui.set_compact(false);
        }
        let first = self.first_range();
        self.card.set(asked);
        self.range.set(first);
        // "Long cards" on Everything: More is open from the start.
        self.more.set(everything);
        // The Drives card opens charting the tile's drive.
        *self.charted_drive.borrow_mut() = None;
        self.ui
            .set_card_range(i32::try_from(first.index()).unwrap_or(1));
        self.ui.set_more_from_start(everything);
        self.ui.set_card_more(everything);
        // The figures first, so the card opens at its real height. They may
        // close it again (its tile or row is gone): the panel shows the card
        // the reader side holds, never one it has no figures for.
        self.apply_latest();
        self.ui.set_card(self.card.get().map_or(0, |c| c as i32));
    }

    /// The view on show: the saved one, or the expanded one while a card
    /// opened from the compact panel shows there ("Compact panel taps").
    fn view(&self) -> PanelView {
        if self.expanded_for_card.get() {
            PanelView::Expanded
        } else {
            self.settings.borrow().view
        }
    }

    /// The range every card opens on: `PULSE_RANGE`, else "History opens on"
    /// in Settings.
    fn first_range(&self) -> Range {
        self.range_hook
            .unwrap_or_else(|| self.settings.borrow().history_range.into())
    }

    fn close_card(&self) {
        self.card.set(None);
        self.more.set(false);
        self.ui.set_card(0);
        self.ui.set_card_more(false);
        // A card opened from the compact panel closes back into it. The
        // panel's size follows once this call is done (it may come from
        // `apply_latest`, which holds the newest reading).
        if self.expanded_for_card.replace(false) {
            self.ui
                .set_compact(self.settings.borrow().view == PanelView::Compact);
            slint::Timer::single_shot(Duration::ZERO, || with_panel(|p| p.apply_latest()));
        }
    }

    fn pick_range(&self, i: i32) {
        let r = Range::from_index(i);
        self.range.set(r);
        self.ui
            .set_card_range(i32::try_from(r.index()).unwrap_or(1));
        self.apply_latest();
    }

    fn toggle_more(&self) {
        let open = !self.more.get();
        self.more.set(open);
        // A More opened by hand reveals what it adds.
        self.ui.set_more_from_start(false);
        self.ui.set_card_more(open);
    }

    /// A card's link into Windows. Task Manager takes the focus, so a panel
    /// that hides on blur goes away by itself.
    fn card_link(&self, which: i32) {
        match Card::from_index(which) {
            Some(Card::Memory | Card::Processor | Card::Wsl) => {
                win::open_program(detail::TASK_MANAGER);
            }
            Some(Card::Graphics) => {
                win::open_program(detail::GRAPHICS_SETTINGS);
            }
            Some(Card::Drives) => {
                win::open_program(detail::THIS_PC);
            }
            Some(Card::Network) => {
                win::open_program(detail::NETWORK_SETTINGS);
            }
            None => {}
        }
    }

    /// A card's second link (cards with two links show them as icons):
    /// Task Manager on the Graphics card, Disks & volumes on the Drives card.
    fn card_link_alt(&self, which: i32) {
        match Card::from_index(which) {
            Some(Card::Graphics) => {
                win::open_program(detail::TASK_MANAGER);
            }
            Some(Card::Drives) => {
                win::open_program(detail::DISKS_AND_VOLUMES);
            }
            _ => {}
        }
    }

    /// What the panel shows now: the sort, the view and the tiles.
    fn mode(&self) -> view::Mode {
        let view = self.view();
        let s = self.settings.borrow();
        view::Mode {
            sort: s.sort,
            view,
            shown: s.tiles,
            picks: Picks {
                drives: s.drive_stars.clone(),
                cards: s.card_stars.clone(),
                system_drive: self.system_drive.clone(),
                hidden_cards: s.cards_hidden.clone(),
                gpu_temp: s.gpu_temp,
            },
            low_card: 0.0,
        }
    }

    /// A tile was switched on or off in Settings (0 Graphics, 1 Drive, 2
    /// Network, 3 Battery).
    fn set_tile(&self, which: i32, on: bool) {
        {
            let mut s = self.settings.borrow_mut();
            match which {
                0 => s.tiles.graphics = on,
                1 => s.tiles.drive = on,
                2 => s.tiles.network = on,
                3 => s.tiles.battery = on,
                _ => return,
            }
        }
        self.save();
        self.sync_settings_ui();
        self.apply_latest();
    }

    /// A drive's star in the Drives card was clicked (the line's index): the
    /// drive joins the tile's turns or leaves them; the last one stays.
    fn drive_starred(&self, index: usize) {
        let after = {
            let guard = self
                .latest
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(l) = guard.as_ref() else { return };
            let Some(d) = l.extra.drives.get(index) else {
                return;
            };
            let s = self.settings.borrow();
            let shown: Vec<String> = stars::shown_drives(
                &l.extra.drives,
                &s.drive_stars,
                self.system_drive.as_deref(),
            )
            .into_iter()
            .map(|d| d.name.clone())
            .collect();
            stars::toggle(&s.drive_stars, &shown, &d.name, stars::same_drive)
        };
        if let Some(list) = after {
            self.settings.borrow_mut().drive_stars = list;
            self.drive_at.set(0);
            self.after_stars();
        }
    }

    /// A graphics card's star in the Graphics card was clicked (the row's
    /// index), as [`Panel::drive_starred`].
    fn gpu_starred(&self, index: usize) {
        let after = {
            let guard = self
                .latest
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(l) = guard.as_ref() else { return };
            let gpus = &l.snap.gpus;
            let Some(id) = stars::card_id(gpus, index) else {
                return;
            };
            let s = self.settings.borrow();
            let on = stars::shown_cards(gpus, &s.card_stars, &s.cards_hidden);
            let shown: Vec<pulse_platform::CardChoice> = (0..gpus.len())
                .filter(|&i| on.iter().any(|g| std::ptr::eq(*g, &gpus[i])))
                .filter_map(|i| stars::card_id(gpus, i))
                .collect();
            stars::toggle(&s.card_stars, &shown, &id, |a, b| a == b)
        };
        if let Some(list) = after {
            self.settings.borrow_mut().card_stars = list;
            self.gpu_at.set(0);
            self.after_stars();
        }
    }

    fn after_stars(&self) {
        self.save();
        self.apply_latest();
    }

    /// The tiles with several starred items moved on (`tiles-turned`, every
    /// 5 s while the panel is shown): each one to its next item.
    fn turn_tiles(&self) {
        let (g, d) = (self.gpu_tiles.row_count(), self.drive_tiles.row_count());
        self.gpu_at.set(stars::next_turn(self.gpu_at.get(), g));
        self.drive_at.set(stars::next_turn(self.drive_at.get(), d));
        self.show_turns();
    }

    /// The items the tiles show now, kept in range of their lists.
    fn show_turns(&self) {
        let g = stars::turn_index(self.gpu_at.get(), self.gpu_tiles.row_count());
        let d = stars::turn_index(self.drive_at.get(), self.drive_tiles.row_count());
        self.gpu_at.set(g);
        self.drive_at.set(d);
        self.ui.set_gpu_at(i32::try_from(g).unwrap_or(0));
        self.ui.set_drive_at(i32::try_from(d).unwrap_or(0));
    }

    /// Gives the window the height for the view (Settings has a compact form
    /// too, so it never changes the height). The property is set before the window is moved, so the content
    /// and the window change in the same turn of the event loop.
    fn set_height(&self) {
        let h = self.own_h.get();
        if (h - self.height.replace(h)).abs() < f32::EPSILON {
            return;
        }
        self.ui.set_panel_h(h);
        if self.visible.get()
            && let Some(hwnd) = self.hwnd.get()
        {
            win::place(hwnd, h);
        }
    }

    /// The header button: the other view, kept in the settings file.
    fn toggle_view(&self) {
        // From a card opened in the compact panel's stead: the view on show
        // is the expanded one, so the button goes to the compact one.
        let now = self.view();
        if self.expanded_for_card.get() {
            self.close_card();
        }
        self.settings.borrow_mut().view = now.other();
        self.save();
        self.sync_settings_ui();
        self.apply_latest();
    }

    fn update_ago(&self) {
        let secs = self.reading_at.get().elapsed().as_secs();
        self.ui.set_ago(view::updated_ago(secs).into());
    }

    /// A new reading while the panel is shown: the panel and the tray follow it.
    fn on_reading(&self) {
        self.update_tray();
        if self.visible.get() {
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
        let tray = self.tray.borrow();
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
        let tray = self.tray.borrow();
        let Some(t) = tray.as_ref() else { return };
        let tip = view::tooltip(&l.snap);
        if *t.tip.borrow() != tip && t.icon.set_tooltip(Some(&tip)).is_ok() {
            *t.tip.borrow_mut() = tip;
        }
    }

    /// Shows the saved settings on the Settings screen, the footer and the tray menu.
    fn sync_settings_ui(&self) {
        let s = self.settings.borrow();
        let ui = &self.ui;
        ui.set_sort_cpu(s.sort == Sort::Processor);
        ui.global::<Theme>()
            .set_force(logic::theme_force(self.theme_override, s.appearance));
        ui.set_appearance(match s.appearance {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        });
        ui.set_compact(s.view == PanelView::Compact && !self.expanded_for_card.get());
        ui.set_keep_open(s.keep_open);
        ui.set_refresh(refresh_index(s.hidden_refresh_s));
        ui.set_low_mem(s.low_mem_alert);
        ui.set_low_mem_level(alert::index_of(s.low_mem_level));
        let at = |i: usize| i32::try_from(i).unwrap_or(0);
        ui.set_card_detail(at(s.card_detail.index()));
        ui.set_long_cards(at(s.long_cards.index()));
        ui.set_compact_taps(at(s.compact_taps.index()));
        ui.set_task_manager(at(s.task_manager.index()));
        ui.set_gpu_temp(s.gpu_temp);
        ui.set_history_range(i32::try_from(s.history_range.index()).unwrap_or(1));
        ui.set_tile_gpu(s.tiles.graphics);
        ui.set_tile_drive(s.tiles.drive);
        ui.set_tile_net(s.tiles.network);
        ui.set_tile_bat(s.tiles.battery);
        self.knobs
            .wanted
            .store(logic::wanted_bits(s.tiles), Ordering::Relaxed);
        self.knobs.alert_level.store(
            if s.low_mem_alert { s.low_mem_level } else { 0 },
            Ordering::Relaxed,
        );
        // The header line and the tray icon warn at the alert's level.
        view::set_mem_full_level(s.low_mem_alert.then_some(s.low_mem_level));
        let shown = if self.hotkey_ok.get() { &s.hotkey } else { "" };
        let foot = view::footer(shown);
        let keys: Vec<SharedString> = foot.keys.iter().map(SharedString::from).collect();
        ui.set_keys(ModelRc::new(VecModel::from(keys)));
        ui.set_foot(foot.words.into());
        ui.set_keys_tip(foot.tip.into());
        ui.set_keys_said(foot.said.into());
        if let Some(t) = self.tray.borrow().as_ref() {
            t.keep.set_checked(s.keep_open);
        }
        drop(s);
        self.refresh_field();
    }

    /// Shows the "Open or close Pulse" row: its keys, waiting for new ones
    /// (with the modifiers held so far), Reset, and the note under its name.
    fn refresh_field(&self) {
        let s = self.settings.borrow();
        let on = s.shortcut_on();
        let recording = self.recording.get();
        let msg = self.note_msg.borrow();
        let keys = s.remembered_hotkey();
        let canonical = Combo::parse(keys).map_or_else(|| keys.to_owned(), |c| c.to_string());
        let caps = view::shortcut_keys(&canonical);
        let ui = &self.ui;
        let to_model = |v: Vec<String>| {
            ModelRc::new(VecModel::from(
                v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
            ))
        };
        ui.set_set_keys(to_model(caps.clone()));
        ui.set_keys_waiting(recording);
        ui.set_keys_held(to_model(
            record::held(self.mods.get())
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ));
        ui.set_keys_off(!on);
        ui.set_keys_changed(!on || canonical != pulse_platform::DEFAULT_HOTKEY);
        let note = record::note(on, recording, &msg);
        ui.set_keys_row_said(
            format!(
                "Change the shortcut that opens or closes Pulse, now {}",
                if on {
                    view::keys_in_words(&caps)
                } else {
                    "off".to_owned()
                }
            )
            .into(),
        );
        ui.set_hotkey_note(note.into());
        ui.set_hotkey_warn(!msg.is_empty() && self.note_warn.get());
    }

    /// Saves, once more if the first try fails; Settings says so when it
    /// still fails, until a save works again.
    fn save(&self) {
        let ok = logic::save_with_retry(|| self.settings.borrow().save());
        self.ui.set_save_failed(!ok);
    }

    /// Sets the message under the shortcut field; empty text brings back the
    /// usual help line for the current state.
    fn set_note(&self, text: &str, warn: bool) {
        text.clone_into(&mut self.note_msg.borrow_mut());
        self.note_warn.set(warn);
        self.refresh_field();
    }

    fn set_sort(&self, sort: Sort) {
        self.settings.borrow_mut().sort = sort;
        self.save();
        self.sync_settings_ui();
        self.apply_latest();
    }

    /// Appearance: follow the system, or always light or dark. Applied at once.
    fn set_appearance(&self, a: Appearance) {
        self.settings.borrow_mut().appearance = a;
        self.save();
        self.sync_settings_ui();
    }

    /// Reads the system's light or dark state from the window (winit's theme,
    /// the same on every platform) into the UI. Called at start and on every change.
    fn sync_system_theme(&self, reported: Option<WinitTheme>) {
        let theme =
            reported.or_else(|| self.ui.window().with_winit_window(|w| w.theme()).flatten());
        self.ui
            .global::<Theme>()
            .set_system_dark(theme == Some(WinitTheme::Dark));
    }

    fn set_keep_open(&self, v: bool) {
        self.settings.borrow_mut().keep_open = v;
        self.save();
        self.sync_settings_ui();
        // Shown but not in front: nothing would ever blur it now.
        if logic::hide_on_keep_off(v, self.visible.get(), self.is_foreground(), self.base_blur) {
            self.hide(false);
        }
    }

    fn toggle_keep_open(&self) {
        let v = !self.settings.borrow().keep_open;
        self.set_keep_open(v);
    }

    /// Asks Windows, then shows what is true now (the Run key can refuse).
    fn set_autostart(&self, want: bool) {
        let _ = autostart::set(want);
        self.settings.borrow_mut().autostart = want;
        self.save();
        self.show_real_autostart();
    }

    fn toggle_autostart(&self) {
        let v = !autostart::is_enabled();
        self.set_autostart(v);
    }

    /// Shows what the Run key says: on only when it starts this exe; when it
    /// starts another existing copy the switch is off and says so.
    fn show_real_autostart(&self) {
        let reg = autostart::registered();
        let this = reg == autostart::Registered::ThisCopy;
        self.ui.set_autostart(this);
        self.ui
            .set_autostart_other(reg == autostart::Registered::OtherCopy);
        if let Some(t) = self.tray.borrow().as_ref() {
            t.auto.set_checked(this);
        }
    }

    fn set_refresh(&self, i: i32) {
        let secs = usize::try_from(i)
            .ok()
            .and_then(|i| REFRESH_CHOICES.get(i))
            .copied()
            .unwrap_or(2);
        self.settings.borrow_mut().hidden_refresh_s = secs;
        self.knobs.refresh.store(secs, Ordering::Relaxed);
        self.save();
        self.sync_settings_ui();
    }

    /// One of round 11's rows of words in Settings ("Detail cards", "Long
    /// cards", "Compact panel taps", "Task Manager link"): saved, shown, and
    /// an open card drawn again for it.
    fn set_choice(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        self.save();
        self.sync_settings_ui();
        self.apply_latest();
    }

    /// "Graphics temperature" in Settings.
    fn set_gpu_temp(&self, on: bool) {
        self.set_choice(|s| s.gpu_temp = on);
    }

    /// A Show switch of Settings' "Graphics cards" (the card's place): the
    /// card leaves the tile, its turns and the Graphics card, or comes back;
    /// the last card shown stays.
    fn set_card_shown(&self, index: usize) {
        let after = {
            let guard = self
                .latest
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(l) = guard.as_ref() else { return };
            stars::toggle_hidden(&l.snap.gpus, &self.settings.borrow().cards_hidden, index)
        };
        if let Some(list) = after {
            self.settings.borrow_mut().cards_hidden = list;
            self.gpu_at.set(0);
            self.after_stars();
        }
    }

    /// "History opens on" in Settings: the range the next card opens on.
    fn set_history_range(&self, i: i32) {
        self.settings.borrow_mut().history_range = HistoryRange::from_index(i);
        self.save();
        self.sync_settings_ui();
    }

    fn set_low_mem(&self, on: bool) {
        self.settings.borrow_mut().low_mem_alert = on;
        self.save();
        self.sync_settings_ui();
    }

    fn set_low_mem_level(&self, i: i32) {
        self.settings.borrow_mut().low_mem_level = alert::level_at(i);
        self.save();
        self.sync_settings_ui();
    }

    fn open_settings(&self) {
        self.show_real_autostart();
        self.ui.set_settings_open(true);
    }

    fn close_settings(&self) {
        if self.recording.get() {
            self.cancel_recording();
        }
        self.ui.set_settings_open(false);
    }

    /// The saved combination, if there is a valid one.
    fn saved_combo(&self) -> Option<Combo> {
        Combo::parse(&self.settings.borrow().hotkey)
    }

    fn start_recording(&self) {
        self.recording.set(true);
        self.mods.set(Mods::default());
        self.set_note("", false);
        // Let the current combination reach the recorder instead of toggling.
        let _ = self.hotkey.set(None);
    }

    /// Ends recording and puts the saved shortcut back. When that cannot be
    /// registered any more, returns the note to show (and the footer stops
    /// naming the shortcut).
    fn stop_recording(&self) -> Option<String> {
        self.recording.set(false);
        self.mods.set(Mods::default());
        let mut failed = None;
        let ok = match self.saved_combo() {
            Some(c) => match self.hotkey.set(Some(c)) {
                Ok(()) => true,
                Err(e) => {
                    failed = Some(record::error_note(e, c));
                    false
                }
            },
            None => false,
        };
        self.hotkey_ok.set(ok);
        self.sync_settings_ui();
        failed
    }

    fn cancel_recording(&self) {
        match self.stop_recording() {
            Some(note) => self.set_note(&note, true),
            None => self.set_note("", false),
        }
    }

    /// PULSE_DEMO_SHORTCUT: puts the shortcut field into one state for a
    /// screenshot. Registers nothing and reads no keys.
    fn demo_shortcut(&self, what: &str) {
        let saved = self.settings.borrow().remembered_hotkey().to_owned();
        let combo = Combo::parse(&saved).unwrap_or(Combo {
            ctrl: false,
            alt: true,
            shift: true,
            key: pulse_platform::hotkey::Key::Letter('P'),
        });
        match what {
            "recording" => {
                self.recording.set(true);
                self.set_note("", false);
            }
            "keys" => {
                self.recording.set(true);
                self.mods.set(Mods {
                    ctrl: false,
                    alt: true,
                    shift: true,
                });
                self.set_note(record::HOLD_TWO, true);
            }
            "taken" => self.set_note(&record::in_use(combo), true),
            "failed" => self.set_note(record::FAILED, true),
            "invalid" => self.set_note(record::NOT_VALID, true),
            _ => {}
        }
    }

    /// Reset beside the shortcut's keys (round 11): back to Alt, Shift, P,
    /// switched on (an older Pulse could switch it off), or why not.
    fn reset_shortcut(&self) {
        if self.recording.get() {
            self.cancel_recording();
        }
        let Some(c) = Combo::parse(pulse_platform::DEFAULT_HOTKEY) else {
            return;
        };
        match self.hotkey.set(Some(c)) {
            Ok(()) => {
                self.settings.borrow_mut().set_shortcut(&c.to_string());
                self.hotkey_ok.set(true);
                self.save();
                self.set_note("", false);
            }
            Err(e) => self.set_note(&record::error_note(e, c), true),
        }
        self.sync_settings_ui();
    }

    /// A key press while the panel has focus. True when it was used.
    fn on_key(&self, ev: &slint::winit_030::winit::event::KeyEvent) -> bool {
        if self.recording.get() {
            match record::step(self.mods.get(), pressed_from(ev)) {
                Step::Ignore => {}
                Step::Cancel => self.cancel_recording(),
                Step::NeedTwo => self.set_note(record::HOLD_TWO, true),
                Step::BadKey => self.set_note(record::BAD_KEY, true),
                Step::CtrlAlt => self.set_note(record::CTRL_ALT, true),
                Step::Try(combo) => self.try_combo(combo),
            }
            return true;
        }
        if ev.logical_key == Key::Named(NamedKey::Escape) {
            // A tip first (as round 11), then the alert list, then
            // Settings, then an open card.
            let tips = self.ui.global::<Tips>();
            if tips.get_shown() {
                tips.invoke_hide();
            } else if self.ui.get_alert_open() {
                self.ui.set_alert_open(false);
            } else if self.ui.get_settings_open() {
                self.close_settings();
            } else if self.card.get().is_some() {
                // Then an open card.
                self.close_card();
            } else {
                self.hide(false);
            }
            return true;
        }
        false
    }

    fn try_combo(&self, combo: Combo) {
        match self.hotkey.set(Some(combo)) {
            Ok(()) => {
                self.recording.set(false);
                self.mods.set(Mods::default());
                self.settings.borrow_mut().set_shortcut(&combo.to_string());
                self.hotkey_ok.set(true);
                self.save();
                self.set_note("", false);
                self.sync_settings_ui();
            }
            Err(e) => {
                let mut text = record::error_note(e, combo);
                if self.stop_recording().is_some() {
                    text.push_str(" Saved one is off too.");
                }
                self.set_note(&text, true);
            }
        }
    }

    fn show(&self, activate: bool, measure: Option<Sender<f64>>) {
        let Some(h) = self.hwnd.get() else { return };
        if self.visible.get() {
            return;
        }
        let t0 = Instant::now();
        self.visible.set(true);
        self.shown.store(true, Ordering::Relaxed);
        self.ui.set_live(true);
        self.avail_h.set(win::avail_height(h));
        self.apply_latest();
        update_ui::sync(self);
        win::place(h, self.height.get());
        if let Some(tx) = measure {
            *self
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
        let _ = self.reader.send(ReaderCmd::Wake(false));
    }

    /// Called as a redraw starts. The first one after an armed `show` ends the
    /// open measurement; the timer runs once the draw and present have returned.
    fn frame_drawn(&self) {
        let m = self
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
        let Some(h) = self.hwnd.get() else { return };
        if !self.visible.get() {
            return;
        }
        self.visible.set(false);
        self.shown.store(false, Ordering::Relaxed);
        self.ago.stop();
        self.ui.set_live(false);
        self.ui.set_alert_open(false);
        self.ui.global::<Tips>().invoke_hide();
        self.close_settings();
        // The panel opens again as it was before any card.
        self.close_card();
        if from_blur {
            self.last_blur_hide.set(Some(Instant::now()));
        }
        win::hide(h);
        if self.trim {
            win::trim_working_set();
        }
    }

    /// Opens the panel, or brings an open one to the foreground.
    fn present(&self) {
        if !self.visible.get() {
            self.show(true, None);
        } else if let Some(h) = self.hwnd.get()
            && !win::is_foreground(h)
        {
            win::show_active(h);
        }
    }

    /// The global shortcut: opens, focuses an open panel that is not in
    /// front, or (a second press) closes it.
    fn on_shortcut(&self) {
        match logic::shortcut_action(self.visible.get(), self.is_foreground()) {
            Toggle::Open => self.show(true, None),
            Toggle::Focus => self.present(),
            Toggle::Close => self.hide(false),
        }
    }

    /// Mouse-down on the tray icon: note whether the panel counts as open.
    /// The blur that this click causes arrives before the click is released.
    fn click_down(&self) {
        let since = self.last_blur_hide.get().map(|t| t.elapsed());
        self.click_was_open.set(logic::open_at_click(
            self.visible.get(),
            since,
            REOPEN_GUARD,
        ));
    }

    /// Mouse-up on the tray icon: open or close, as decided at mouse-down.
    fn click_up(&self) {
        match logic::click_action(self.click_was_open.replace(false), self.visible.get()) {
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
    // Start with Windows follows the setting only for the installed exe
    // (`Pulse.exe`; development builds are `pulse-native.exe`) and never in a
    // test run; it never takes the value over from another existing copy.
    let exe = std::env::current_exe().unwrap_or_default();
    if autostart::auto_sync_allowed(&exe, cfg.test_run) {
        let _ = autostart::sync(settings.autostart);
    }

    let ui = PanelWindow::new()?;
    ui.global::<Theme>()
        .set_animate(pulse_platform::animations_enabled());
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    let model = Rc::new(VecModel::<AppItem>::default());
    ui.set_apps(model.clone().into());
    let alerts = Rc::new(VecModel::<AlertItem>::default());
    ui.set_alerts(alerts.clone().into());
    if let Some(n) = cfg.alert_hover {
        ui.set_alert_hover(n - 1);
    }
    // Until the first reading: the panel as high as the view is with no rows.
    let first_h = view::view_height(
        settings.view,
        &[],
        Bottom::new(settings.tiles, false),
        0.0,
        f32::MAX,
    );
    ui.set_panel_h(first_h);
    ui.set_compact(settings.view == PanelView::Compact);
    let gpu_tiles = Rc::new(VecModel::<GpuTurn>::default());
    let drive_tiles = Rc::new(VecModel::<DriveTurn>::default());
    ui.set_gpu_tiles(ModelRc::from(gpu_tiles.clone()));
    ui.set_drive_tiles(ModelRc::from(drive_tiles.clone()));

    let latest = Arc::new(Mutex::new(None));
    // The sample readings come with a made-up day, so every range is drawn.
    let store = Arc::new(Mutex::new(if cfg.sample {
        Store::sample(Instant::now())
    } else {
        Store::new(Instant::now())
    }));
    let mem_apps = Rc::new(VecModel::<AppItem>::default());
    ui.set_mem_apps(ModelRc::from(mem_apps.clone()));
    let cpu_cores = Rc::new(VecModel::<f32>::default());
    ui.set_cpu_cores(ModelRc::from(cpu_cores.clone()));
    let cpu_apps = Rc::new(VecModel::<AppItem>::default());
    ui.set_cpu_apps(ModelRc::from(cpu_apps.clone()));
    let drives_rows = Rc::new(VecModel::<DriveItem>::default());
    ui.set_drives_rows(ModelRc::from(drives_rows.clone()));
    let gpu_lines = Rc::new(VecModel::<SharedString>::default());
    ui.set_gpu_lines(ModelRc::from(gpu_lines.clone()));
    let gpu_legend = Rc::new(VecModel::<SharedString>::default());
    ui.set_gpu_legend(ModelRc::from(gpu_legend.clone()));
    let gpu_rows = Rc::new(VecModel::<GpuRowItem>::default());
    ui.set_gpu_rows(ModelRc::from(gpu_rows.clone()));
    let net_adapters = Rc::new(VecModel::<NetAdapterItem>::default());
    ui.set_net_adapters(ModelRc::from(net_adapters.clone()));
    let set_cards = Rc::new(VecModel::<SetCard>::default());
    ui.set_set_cards(ModelRc::from(set_cards.clone()));
    let wsl_limits = Rc::new(VecModel::<WslLimit>::default());
    ui.set_wsl_limits(ModelRc::from(wsl_limits.clone()));
    let wsl_top = Rc::new(VecModel::<AppItem>::default());
    ui.set_wsl_top(ModelRc::from(wsl_top.clone()));
    let wsl_rest = Rc::new(VecModel::<AppItem>::default());
    ui.set_wsl_rest(ModelRc::from(wsl_rest.clone()));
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
    let panel = Rc::new(Panel {
        ui,
        model,
        alerts,
        gpu_tiles,
        drive_tiles,
        gpu_at: Cell::new(0),
        drive_at: Cell::new(0),
        low_heights: Cell::new(None),
        system_drive: pulse_readings::system_drive(),
        hwnd: Cell::new(None),
        visible: Cell::new(false),
        last_blur_hide: Cell::new(None),
        base_blur: !cfg.show && cfg.selftest_report.is_none(),
        latest,
        shown,
        reader: tx.clone(),
        measure: measure.clone(),
        icons: Icons::spawn(),
        trim: std::env::var_os("PULSE_NOTRIM").is_none(),
        avail_h: Cell::new(f32::MAX),
        theme_override: cfg.theme,
        own_h: Cell::new(first_h),
        height: Cell::new(first_h),
        settings: RefCell::new(settings.clone()),
        hotkey,
        hotkey_ok: Cell::new(hotkey_ok),
        recording: Cell::new(false),
        mods: Cell::new(Mods::default()),
        note_msg: RefCell::default(),
        note_warn: Cell::new(false),
        reading_at: Cell::new(Instant::now()),
        ago: slint::Timer::default(),
        knobs,
        tray: RefCell::new(None),
        click_was_open: Cell::new(false),
        store,
        card: Cell::new(None),
        range: Cell::new(Range::DEFAULT),
        more: Cell::new(false),
        range_hook: cfg.range,
        mem_apps,
        cpu_cores,
        cpu_apps,
        drives_rows,
        charted_drive: RefCell::new(None),
        gpu_lines,
        gpu_legend,
        gpu_rows,
        net_adapters,
        set_cards,
        expanded_for_card: Cell::new(false),
        wsl_limits,
        wsl_top,
        wsl_rest,
        wslconfig: WslConfigSource::new(cfg.wslconfig.as_deref(), cfg.sample),
    });
    PANEL.with(|p| *p.borrow_mut() = Some(panel.clone()));
    panel.sync_settings_ui();
    panel.ui.set_autostart(settings.autostart);
    if let Some(note) = hotkey_note {
        panel.set_note(&note, true);
    }
    // Updates: the installed copy only, by the same rule as Start with Windows.
    update_ui::start(autostart::auto_sync_allowed(&exe, cfg.test_run), &panel);

    panel.ui.window().on_close_requested(|| {
        with_panel(|p| p.hide(false));
        CloseRequestResponse::KeepWindowShown
    });
    panel.ui.on_close_clicked(|| with_panel(|p| p.hide(false)));
    panel
        .ui
        .on_settings_shown(|| with_panel(|p| p.open_settings()));
    panel
        .ui
        .on_settings_hidden(|| with_panel(|p| p.close_settings()));
    panel.ui.on_view_toggled(|| with_panel(|p| p.toggle_view()));
    panel.ui.on_sort_picked(|i| {
        with_panel(|p| {
            p.set_sort(if i == 1 {
                Sort::Processor
            } else {
                Sort::Memory
            });
        });
    });
    panel.ui.on_appearance_picked(|i| {
        with_panel(|p| {
            p.set_appearance(match i {
                1 => Appearance::Light,
                2 => Appearance::Dark,
                _ => Appearance::System,
            });
        });
    });
    panel
        .ui
        .on_keep_toggled(|v| with_panel(|p| p.set_keep_open(v)));
    panel
        .ui
        .on_autostart_toggled(|v| with_panel(|p| p.set_autostart(v)));
    panel
        .ui
        .on_refresh_picked(|i| with_panel(|p| p.set_refresh(i)));
    panel.ui.on_card_detail_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.card_detail = CardDetail::from_index(i)));
    });
    panel.ui.on_long_cards_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.long_cards = LongCards::from_index(i)));
    });
    panel.ui.on_compact_taps_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.compact_taps = CompactTaps::from_index(i)));
    });
    panel.ui.on_task_manager_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.task_manager = TaskManagerLink::from_index(i)));
    });
    panel
        .ui
        .on_gpu_temp_toggled(|v| with_panel(|p| p.set_gpu_temp(v)));
    panel.ui.on_set_card_starred(|i| {
        with_panel(|p| p.gpu_starred(usize::try_from(i).unwrap_or(0)));
    });
    panel.ui.on_set_card_shown(|i, _| {
        with_panel(|p| p.set_card_shown(usize::try_from(i).unwrap_or(0)));
    });
    panel.ui.on_github_clicked(|| {
        win::open_program(detail::GITHUB);
    });
    panel.ui.on_task_manager_clicked(|| {
        win::open_program(detail::TASK_MANAGER);
    });
    panel
        .ui
        .on_keys_reset(|| with_panel(|p| p.reset_shortcut()));
    panel
        .ui
        .on_history_range_picked(|i| with_panel(|p| p.set_history_range(i)));
    panel
        .ui
        .on_low_mem_toggled(|v| with_panel(|p| p.set_low_mem(v)));
    panel
        .ui
        .on_low_mem_level_picked(|i| with_panel(|p| p.set_low_mem_level(i)));
    panel
        .ui
        .on_tile_toggled(|which, on| with_panel(|p| p.set_tile(which, on)));
    panel.ui.on_field_clicked(|| {
        with_panel(|p| match record::click(p.recording.get()) {
            record::Click::Start => p.start_recording(),
            record::Click::Cancel => p.cancel_recording(),
        });
    });
    panel
        .ui
        .on_card_toggled(|i| with_panel(|p| p.toggle_card(i)));
    // A problem's link in the alert list: its card, unless it is open already.
    panel.ui.on_alert_go(|i| {
        with_panel(|p| {
            if p.card.get() != Card::from_index(i) {
                p.toggle_card(i);
            }
        });
    });
    panel
        .ui
        .on_card_range_picked(|i| with_panel(|p| p.pick_range(i)));
    panel
        .ui
        .on_card_more_toggled(|| with_panel(|p| p.toggle_more()));
    panel.ui.on_card_link(|i| with_panel(|p| p.card_link(i)));
    panel.ui.on_drive_charted(|i| {
        with_panel(|p| p.chart_drive(usize::try_from(i).unwrap_or(0)));
    });
    panel.ui.on_drive_starred(|i| {
        with_panel(|p| p.drive_starred(usize::try_from(i).unwrap_or(0)));
    });
    panel.ui.on_gpu_starred(|i| {
        with_panel(|p| p.gpu_starred(usize::try_from(i).unwrap_or(0)));
    });
    panel.ui.on_tiles_turned(|| with_panel(|p| p.turn_tiles()));
    panel
        .ui
        .on_card_link_alt(|i| with_panel(|p| p.card_link_alt(i)));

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
    // A click on the low memory notice opens the panel.
    notice::attach(tray_icon.window_handle(), || {
        let _ = slint::invoke_from_event_loop(|| with_panel(|p| p.present()));
    });
    *panel.tray.borrow_mut() = Some(TrayState {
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
                p.hwnd.set(Some(h));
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
                    WindowEvent::ModifiersChanged(m) => {
                        let s = m.state();
                        with_panel(|p| {
                            p.mods.set(Mods {
                                ctrl: s.control_key(),
                                alt: s.alt_key(),
                                shift: s.shift_key(),
                            });
                            // The field shows the modifiers held so far.
                            if p.recording.get() {
                                p.refresh_field();
                            }
                        });
                        EventResult::Propagate
                    }
                    WindowEvent::KeyboardInput { event, .. }
                        if event.state == ElementState::Pressed && !event.repeat =>
                    {
                        let mut used = false;
                        with_panel(|p| used = p.on_key(event));
                        if used {
                            EventResult::PreventDefault
                        } else {
                            EventResult::Propagate
                        }
                    }
                    WindowEvent::CloseRequested => {
                        with_panel(|p| p.hide(false));
                        EventResult::PreventDefault
                    }
                    // A click or a turn of the wheel anywhere takes a tip
                    // away (before Slint sees it, so the click still works).
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        ..
                    }
                    | WindowEvent::MouseWheel { .. } => {
                        with_panel(|p| p.ui.global::<Tips>().invoke_hide());
                        EventResult::Propagate
                    }
                    _ => EventResult::Propagate,
                });
                if start_shown {
                    p.show(false, None);
                } else if p.trim {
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
    drop(panel.tray.borrow_mut().take());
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
