//! The code that feeds the panel, with no window, tray or Windows call in
//! it: the panel's state and models, the newest reading put into the Slint
//! properties ([`Panel::apply_latest`]), the detail cards, the Settings rows
//! and the wiring of every callback the panel has.
//!
//! What only a real PC can do goes through [`Host`]: placing the window,
//! opening a program or a link, saving the settings file, Start with
//! Windows, the global shortcut, the programs' icons, the tray and hiding
//! the panel. The Windows app (`app.rs`) implements it with the desktop;
//! the web demo (`apps/pulse-web-demo`) compiles this module unchanged and
//! implements it for a page, on the sample readings.

use crate::clock::Instant;
use crate::detail::{self, Card};
use crate::history::{Range, Store};
use crate::record::{self, Mods, Pressed, Step};
use crate::ui::{
    AlertItem, AppItem, DriveItem, DriveTurn, GpuRowItem, GpuTurn, NetAdapterItem, PanelWindow,
    SetCard, Theme, Tips, WslLimit,
};
use crate::update_line::Line;
use crate::view::{self, AppView, Bottom, Dot, History, Picks, RowKind};
use pulse_platform::hotkey::{Combo, HotkeyError};
use pulse_platform::{CardDetail, PanelView, Settings, autostart};
use pulse_readings::Snapshot;
use slint::winit_030::EventResult;
use slint::winit_030::winit::event::{ElementState, KeyEvent, WindowEvent};
use slint::winit_030::winit::keyboard::{Key, NamedKey, PhysicalKey};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod cards;
mod settings;
mod wire;

/// The choices of "Refresh while hidden", in seconds.
pub const REFRESH_CHOICES: [u8; 3] = [2, 5, 10];

/// What the panel needs from the computer it runs on. Every function gets
/// the panel, so an implementation can reach its own state (`panel.host`)
/// and the window.
pub trait Host: Sized + 'static {
    /// The panel's height changed (logical px): the window follows.
    fn place(panel: &Panel<Self>, height: f32);
    /// Opens a program, a Windows Settings page or a web address
    /// (`detail::TASK_MANAGER`, `detail::GITHUB` and the like).
    fn open(panel: &Panel<Self>, target: &str);
    /// Writes the settings file.
    fn save(panel: &Panel<Self>, settings: &Settings) -> std::io::Result<()>;
    /// Start with Windows on or off.
    fn set_autostart(panel: &Panel<Self>, on: bool);
    /// Where the Run value points now.
    fn autostart(panel: &Panel<Self>) -> autostart::Registered;
    /// The Start with Windows switch now shows `on` (the tray menu follows).
    fn autostart_shown(panel: &Panel<Self>, on: bool);
    /// The saved settings are on show (the tray menu and the reader follow).
    fn settings_shown(panel: &Panel<Self>, settings: &Settings);
    /// Registers the global shortcut, or none.
    fn set_shortcut(panel: &Panel<Self>, combo: Option<Combo>) -> Result<(), HotkeyError>;
    /// A click on the shortcut field: whether it may record new keys here.
    fn record_shortcut(panel: &Panel<Self>) -> bool;
    /// A program's icon, when it is ready (`path` is its executable).
    fn icon(panel: &Panel<Self>, path: &str) -> Option<slint::Image>;
    /// "Keep open when I click away" was switched.
    fn keep_open_changed(panel: &Panel<Self>, keep: bool);
    /// The panel asks to be hidden: the x, Esc with nothing open, the
    /// window's close request.
    fn hide(panel: &Panel<Self>);
    /// The update row's button (Install, Try again).
    fn update_clicked(panel: &Panel<Self>);
}

/// Newest reading, kept by whoever reads (the reader thread on Windows,
/// the sample in the web demo).
pub struct Latest {
    pub snap: Snapshot,
    pub extra: view::Extra,
    pub hist: History,
    pub at: Instant,
    /// Whether this reading listed the network adapters (a shown panel's
    /// reading does; a hidden one leaves them out).
    pub listed: bool,
}

/// Where the WSL card reads `.wslconfig` from.
pub enum WslConfigSource {
    /// `%UserProfile%\.wslconfig`, read each time the open card is drawn (a
    /// small file; an edit shows at once).
    Profile,
    /// A fixed answer (the sample run, `PULSE_WSLCONFIG=none|unreadable`).
    Fixed(pulse_readings::wslconfig::WslConfig),
    /// `PULSE_WSLCONFIG=<path>`.
    File(std::path::PathBuf),
}

impl WslConfigSource {
    pub fn new(hook: Option<&str>, sample: bool) -> Self {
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

/// How a host starts the panel.
pub struct Start {
    pub settings: Settings,
    /// Pulse's version, for the About line in Settings.
    pub version: &'static str,
    pub latest: Arc<Mutex<Option<Latest>>>,
    pub store: Arc<Mutex<Store>>,
    /// The drive Windows runs from, the Drives tile's default.
    pub system_drive: Option<String>,
    /// PULSE_THEME (1 light, 2 dark), which wins over the Appearance setting.
    pub theme_override: i32,
    /// `PULSE_RANGE`: the range every card opens on, over the setting.
    pub range_hook: Option<Range>,
    pub wslconfig: WslConfigSource,
    /// The saved shortcut is registered.
    pub hotkey_ok: bool,
}

pub struct Panel<H: Host> {
    pub ui: PanelWindow,
    pub host: H,
    /// This panel, for timers and callbacks (they never keep it alive).
    me: Weak<Panel<H>>,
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
    pub latest: Arc<Mutex<Option<Latest>>>,
    /// Logical height the panel may use on the monitor it opens on.
    pub avail_h: Cell<f32>,
    /// PULSE_THEME (1 light, 2 dark), which wins over the Appearance setting.
    theme_override: i32,
    /// Height of the view itself (no Settings sheet), from the newest reading.
    pub own_h: Cell<f32>,
    /// Height the window has now: `own_h`, or taller while Settings is open.
    pub height: Cell<f32>,
    pub settings: RefCell<Settings>,
    /// The saved shortcut is registered (the footer only names a working one).
    hotkey_ok: Cell<bool>,
    pub recording: Cell<bool>,
    mods: Cell<Mods>,
    /// The message under the shortcut field (empty: the usual help line) and
    /// whether it is a warning.
    note_msg: RefCell<String>,
    note_warn: Cell<bool>,
    reading_at: Cell<Instant>,
    /// Counts the footer's "Updated Ns ago"; runs only while the panel is shown.
    pub ago: slint::Timer,
    /// The history behind the cards' charts.
    pub store: Arc<Mutex<Store>>,
    /// The open card, its range and whether its More is open.
    pub card: Cell<Option<Card>>,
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

/// A model of `T` that `set` hands to the window.
fn model_of<T: Clone + 'static>(set: impl FnOnce(ModelRc<T>)) -> Rc<VecModel<T>> {
    let m = Rc::new(VecModel::<T>::default());
    set(ModelRc::from(m.clone()));
    m
}

/// What one key press means to the recorder: the physical key (so digit rows
/// and non-Latin layouts work) plus the layout's letter, see
/// [`record::pressed_from_code`].
fn pressed_from(ev: &KeyEvent) -> Pressed {
    let PhysicalKey::Code(code) = ev.physical_key else {
        return Pressed::Other;
    };
    let latin = match layout_key(ev) {
        Key::Character(s) => s.chars().next().filter(char::is_ascii_alphabetic),
        _ => None,
    };
    // winit's `KeyCode` names are the variant names (`KeyA`, `Digit1`, `F5`).
    record::pressed_from_code(&format!("{code:?}"), latin)
}

/// The layout's key with no modifiers applied (Shift+P is still `p`).
#[cfg(not(target_arch = "wasm32"))]
fn layout_key(ev: &KeyEvent) -> Key {
    use slint::winit_030::winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    ev.key_without_modifiers()
}

/// A browser has no key without modifiers; the web demo records no keys
/// (its `Host::record_shortcut` says so), so the key as typed will do.
#[cfg(target_arch = "wasm32")]
fn layout_key(ev: &KeyEvent) -> Key {
    ev.logical_key.clone()
}

impl<H: Host> Panel<H> {
    /// The panel in `ui`, on `host`, with the settings and the readings in
    /// `start`, every callback wired. It shows nothing until the first
    /// reading is applied.
    pub fn new(ui: PanelWindow, host: H, start: Start) -> Rc<Self> {
        let Start {
            settings,
            version,
            latest,
            store,
            system_drive,
            theme_override,
            range_hook,
            wslconfig,
            hotkey_ok,
        } = start;
        ui.set_version(version.into());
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
        let panel = Rc::new_cyclic(|me| Panel {
            model: model_of(|m| ui.set_apps(m)),
            alerts: model_of(|m| ui.set_alerts(m)),
            gpu_tiles: model_of(|m| ui.set_gpu_tiles(m)),
            drive_tiles: model_of(|m| ui.set_drive_tiles(m)),
            mem_apps: model_of(|m| ui.set_mem_apps(m)),
            cpu_cores: model_of(|m| ui.set_cpu_cores(m)),
            cpu_apps: model_of(|m| ui.set_cpu_apps(m)),
            drives_rows: model_of(|m| ui.set_drives_rows(m)),
            gpu_lines: model_of(|m| ui.set_gpu_lines(m)),
            gpu_legend: model_of(|m| ui.set_gpu_legend(m)),
            gpu_rows: model_of(|m| ui.set_gpu_rows(m)),
            net_adapters: model_of(|m| ui.set_net_adapters(m)),
            set_cards: model_of(|m| ui.set_set_cards(m)),
            wsl_limits: model_of(|m| ui.set_wsl_limits(m)),
            wsl_top: model_of(|m| ui.set_wsl_top(m)),
            wsl_rest: model_of(|m| ui.set_wsl_rest(m)),
            ui,
            host,
            me: me.clone(),
            gpu_at: Cell::new(0),
            drive_at: Cell::new(0),
            low_heights: Cell::new(None),
            system_drive,
            latest,
            avail_h: Cell::new(f32::MAX),
            theme_override,
            own_h: Cell::new(first_h),
            height: Cell::new(first_h),
            settings: RefCell::new(settings),
            hotkey_ok: Cell::new(hotkey_ok),
            recording: Cell::new(false),
            mods: Cell::new(Mods::default()),
            note_msg: RefCell::default(),
            note_warn: Cell::new(false),
            reading_at: Cell::new(Instant::now()),
            ago: slint::Timer::default(),
            store,
            card: Cell::new(None),
            range: Cell::new(Range::DEFAULT),
            more: Cell::new(false),
            range_hook,
            charted_drive: RefCell::new(None),
            expanded_for_card: Cell::new(false),
            wslconfig,
        });
        wire::wire(&panel);
        panel.sync_settings_ui();
        panel
    }

    /// Runs `f` on this panel after `delay`, on the event loop, if the panel
    /// is still there.
    fn later(&self, delay: Duration, f: impl FnOnce(&Self) + 'static) {
        let me = self.me.clone();
        slint::Timer::single_shot(delay, move || {
            if let Some(p) = me.upgrade() {
                f(&p);
            }
        });
    }

    pub fn apply_latest(&self) {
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
        if let Some(card) = card {
            self.show_card(card);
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
        let icon = a.path.as_deref().and_then(|p| H::icon(self, p));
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

    /// The view on show: the saved one, or the expanded one while a card
    /// opened from the compact panel shows there ("Compact panel taps").
    pub fn view(&self) -> PanelView {
        if self.expanded_for_card.get() {
            PanelView::Expanded
        } else {
            self.settings.borrow().view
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

    /// The tiles with several starred items moved on (`tiles-turned`, every
    /// 5 s while the panel is shown): each one to its next item.
    fn turn_tiles(&self) {
        let (g, d) = (self.gpu_tiles.row_count(), self.drive_tiles.row_count());
        self.gpu_at
            .set(crate::stars::next_turn(self.gpu_at.get(), g));
        self.drive_at
            .set(crate::stars::next_turn(self.drive_at.get(), d));
        self.show_turns();
    }

    /// The items the tiles show now, kept in range of their lists.
    fn show_turns(&self) {
        let g = crate::stars::turn_index(self.gpu_at.get(), self.gpu_tiles.row_count());
        let d = crate::stars::turn_index(self.drive_at.get(), self.drive_tiles.row_count());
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
        H::place(self, h);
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

    pub fn update_ago(&self) {
        let secs = self.reading_at.get().elapsed().as_secs();
        self.ui.set_ago(view::updated_ago(secs).into());
    }

    /// Puts an update's status into the Settings row and the compact line.
    pub fn show_update(&self, line: Line) {
        let ui = &self.ui;
        ui.set_update_title(line.title.into());
        ui.set_update_note(line.note.into());
        ui.set_update_button(line.button.into());
        ui.set_update_short(line.short.into());
        ui.set_update_state(line.state);
    }

    /// Esc: a tip first (as round 11), then the alert list, then Settings,
    /// then an open card; with nothing open the panel hides.
    pub fn escape(&self) {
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
            H::hide(self);
        }
    }

    /// A key press while the panel has focus. True when it was used.
    pub fn on_key(&self, ev: &KeyEvent) -> bool {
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
            self.escape();
            return true;
        }
        false
    }

    /// The window's events the panel itself answers, whatever runs it: the
    /// modifiers and keys (the shortcut field, Esc), the close request, and
    /// a click or a turn of the wheel taking a tip away.
    pub fn window_event(&self, ev: &WindowEvent) -> EventResult {
        match ev {
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                self.mods.set(Mods {
                    ctrl: s.control_key(),
                    alt: s.alt_key(),
                    shift: s.shift_key(),
                });
                // The field shows the modifiers held so far.
                if self.recording.get() {
                    self.refresh_field();
                }
                EventResult::Propagate
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                if self.on_key(event) {
                    EventResult::PreventDefault
                } else {
                    EventResult::Propagate
                }
            }
            WindowEvent::CloseRequested => {
                H::hide(self);
                EventResult::PreventDefault
            }
            // A click or a turn of the wheel anywhere takes a tip away
            // (before Slint sees it, so the click still works).
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
            | WindowEvent::MouseWheel { .. } => {
                self.ui.global::<Tips>().invoke_hide();
                EventResult::Propagate
            }
            _ => EventResult::Propagate,
        }
    }

    /// The Appearance setting and the PULSE_THEME hook, as the window's
    /// theme asks.
    fn theme_force(&self) -> i32 {
        crate::logic::theme_force(self.theme_override, self.settings.borrow().appearance)
    }

    /// Whether the window shows the dark look for the system's light or
    /// dark state.
    pub fn set_system_dark(&self, dark: bool) {
        self.ui.global::<Theme>().set_system_dark(dark);
    }
}
