//! A trimmed copy of `apps/native/src/app.rs`'s `Panel`: the same calls into
//! the view code and the same property writes, without the window handle,
//! tray, shortcut, autostart, updater, settings file or reader thread. The
//! reader is a `slint::Timer` on the one browser thread.

use crate::alert;
use crate::detail::{self, Card};
use crate::history::{Range, Store};
use crate::logic;
use crate::stars;
use crate::view::{self, AppView, Bottom, Dot, History, Picks, RowKind};
use crate::wslcard;
use pulse_platform::{
    Appearance, CardDetail, Choice, CompactTaps, HistoryRange, LongCards, PanelView, Settings,
    Sort, TaskManagerLink,
};
use pulse_readings::{Sample, Snapshot, Source};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use web_time::Instant;

slint::include_modules!();

const TICK: Duration = Duration::from_secs(2);

/// The browser's clock starts at the page's load, and an `Instant` cannot
/// go before it; the sample's back history (60 readings, 2 minutes) needs
/// room behind "now", so every time here runs an hour ahead.
fn clock() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

struct Latest {
    snap: Snapshot,
    extra: view::Extra,
    hist: History,
    at: Instant,
}

enum CardView {
    Memory(MemCardData, Vec<AppView>, Vec<String>),
    Processor(CpuCardData, Vec<f32>, Vec<AppView>),
    Drives(DrivesCardData, Vec<DriveItem>, f32),
    Graphics(GpuCardData, detail::GraphicsCard),
    Network(NetCardData, Vec<detail::AdapterRow>),
    Wsl(Box<wslcard::WslCard>),
}

pub struct Panel {
    ui: PanelWindow,
    model: Rc<VecModel<AppItem>>,
    alerts: Rc<VecModel<AlertItem>>,
    gpu_tiles: Rc<VecModel<GpuTurn>>,
    drive_tiles: Rc<VecModel<DriveTurn>>,
    gpu_at: Cell<usize>,
    drive_at: Cell<usize>,
    low_heights: Cell<Option<[f32; 3]>>,
    system_drive: Option<String>,
    latest: RefCell<Option<Latest>>,
    pub own_h: Cell<f32>,
    settings: RefCell<Settings>,
    reading_at: Cell<Instant>,
    store: RefCell<Store>,
    card: Cell<Option<Card>>,
    range: Cell<Range>,
    more: Cell<bool>,
    mem_apps: Rc<VecModel<AppItem>>,
    cpu_cores: Rc<VecModel<f32>>,
    cpu_apps: Rc<VecModel<AppItem>>,
    drives_rows: Rc<VecModel<DriveItem>>,
    charted_drive: RefCell<Option<String>>,
    gpu_lines: Rc<VecModel<SharedString>>,
    gpu_legend: Rc<VecModel<SharedString>>,
    gpu_rows: Rc<VecModel<GpuRowItem>>,
    net_adapters: Rc<VecModel<NetAdapterItem>>,
    set_cards: Rc<VecModel<SetCard>>,
    expanded_for_card: Cell<bool>,
    wsl_limits: Rc<VecModel<WslLimit>>,
    wsl_top: Rc<VecModel<AppItem>>,
    wsl_rest: Rc<VecModel<AppItem>>,
    wslconfig: pulse_readings::wslconfig::WslConfig,
    dark: Cell<bool>,
}

thread_local! {
    static PANEL: RefCell<Option<Rc<Panel>>> = const { RefCell::new(None) };
    static READER: RefCell<Option<Reader>> = const { RefCell::new(None) };
}

pub fn with_panel(f: impl FnOnce(&Rc<Panel>)) {
    let p = PANEL.with(|p| p.borrow().clone());
    if let Some(p) = p {
        f(&p);
    }
}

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

/// The reader thread of the native app, as a timer on the browser's thread.
struct Reader {
    src: Sample,
    hist: History,
    _timer: slint::Timer,
}

fn read_once() {
    let fresh = READER.with(|r| {
        let mut r = r.borrow_mut();
        let r = r.as_mut()?;
        let snap = r.src.read(true);
        let now = clock();
        r.hist.push(&snap, now);
        let totals_due = with_store(|s| {
            s.push(&snap, now);
            let t = s.t(now);
            s.apps.due(t).then_some(t)
        });
        if let Some(Some(t)) = totals_due {
            let totals = r.src.app_totals();
            with_store(|s| s.apps.push(t, &totals));
        }
        let extra = view::Extra::from_snapshot(&snap);
        Some(Latest {
            snap,
            extra,
            hist: r.hist.clone(),
            at: now,
        })
    });
    with_panel(|p| {
        if let Some(l) = fresh {
            *p.latest.borrow_mut() = Some(l);
        }
        p.apply_latest();
    });
}

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> Option<R> {
    let mut out = None;
    with_panel(|p| out = Some(f(&mut p.store.borrow_mut())));
    out
}

impl Panel {
    pub fn set_dark(&self, dark: bool) {
        self.dark.set(dark);
        self.ui.global::<Theme>().set_system_dark(dark);
    }

    pub fn set_animate(&self, on: bool) {
        self.ui.global::<Theme>().set_animate(on);
    }

    pub fn set_compact(&self, compact: bool) {
        let want = if compact {
            PanelView::Compact
        } else {
            PanelView::Expanded
        };
        if self.view() != want {
            self.toggle_view();
        }
    }

    fn apply_latest(&self) {
        let guard = self.latest.borrow();
        let Some(l) = guard.as_ref() else { return };
        let mut mode = self.mode();
        let has_battery = l.extra.battery.is_some();
        let bottom = Bottom::new(mode.shown, has_battery);
        if self.low_heights.get().is_none() {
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
        let v = view::build(&l.snap, &l.extra, &l.hist, &mode, clock());
        self.reading_at.set(l.at);
        let dense = mode.view == PanelView::Compact
            || self.settings.borrow().card_detail == CardDetail::Compact;
        let card = self.card_view(&l.snap, &l.extra, dense, mode.sort);
        let wsl_at = v.apps.iter().position(|r| r.kind == RowKind::Wsl);
        let set_cards = view::set_cards(&l.snap.gpus, &l.snap.gpu_detail, &mode.picks);
        let net_icon = detail::tile_icon(&l.snap.net_detail, true);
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
        let h = view::view_height(mode.view, &v.apps, bottom, mode.low_card, f32::MAX);
        self.own_h.set(h);
        ui.set_panel_h(h);
        fill(
            &self.alerts,
            v.alerts.into_iter().map(|a| AlertItem {
                title: a.title.into(),
                detail: a.detail.into(),
                link: a.link.into(),
                card: a.card,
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
        fill(&self.model, rows.into_iter());
        self.update_ago();
    }

    fn app_item(&self, a: AppView) -> AppItem {
        AppItem {
            kind: match a.kind {
                RowKind::App => 0,
                RowKind::Wsl => 1,
                RowKind::Sub => 2,
                RowKind::Reading => 3,
            },
            // Program icons come from Windows' shell; the demo shows the letters
            // and the brand marks (`marks.rs`), as a first reading does.
            has_icon: false,
            icon: slint::Image::default(),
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

    fn card_view(
        &self,
        snap: &Snapshot,
        extra: &view::Extra,
        dense: bool,
        sort: Sort,
    ) -> Option<CardView> {
        let store = self.store.borrow();
        let now = clock();
        let range = self.range.get();
        let s = self.settings.borrow();
        Some(match self.card.get()? {
            Card::Memory => {
                let m = detail::memory(
                    snap,
                    &store,
                    now,
                    detail::MemoryAsk {
                        range,
                        dense,
                        alert_level: s.low_mem_alert.then_some(s.low_mem_level),
                    },
                );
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
            Card::Processor => {
                let c = detail::processor(snap, &store, now, detail::ProcessorAsk { range, dense });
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
            Card::Graphics => {
                let mut c = detail::graphics(
                    snap,
                    &store,
                    now,
                    detail::GraphicsAsk {
                        range,
                        dense,
                        stars: &s.card_stars,
                        hidden: &s.cards_hidden,
                        temp: s.gpu_temp,
                    },
                );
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
            Card::Drives => {
                let charted = self.charted_drive.borrow().clone();
                let c = detail::drives(
                    &extra.drives,
                    &snap.drive_detail,
                    &store,
                    now,
                    detail::DrivesAsk {
                        range,
                        dense,
                        charted: charted.as_deref(),
                        stars: &s.drive_stars,
                        system: self.system_drive.as_deref(),
                    },
                );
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
            Card::Network => {
                let c = detail::network(
                    snap,
                    &store,
                    now,
                    detail::NetworkAsk {
                        range,
                        dense,
                        listed: true,
                    },
                );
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
            Card::Wsl => {
                let ask = wslcard::WslAsk {
                    dense,
                    sort,
                    config: &self.wslconfig,
                };
                CardView::Wsl(Box::new(wslcard::build(snap, ask)?))
            }
        })
    }

    pub fn toggle_card(&self, which: i32) {
        let asked = Card::from_index(which);
        if asked.is_none() || self.card.get() == asked {
            self.close_card();
            return;
        }
        let (taps, everything) = {
            let s = self.settings.borrow();
            (s.compact_taps, s.long_cards == LongCards::Everything)
        };
        if self.view() == PanelView::Compact && taps == CompactTaps::Expand {
            self.expanded_for_card.set(true);
            self.ui.set_compact(false);
        }
        let first: Range = self.settings.borrow().history_range.into();
        self.card.set(asked);
        self.range.set(first);
        self.more.set(everything);
        *self.charted_drive.borrow_mut() = None;
        self.ui
            .set_card_range(i32::try_from(first.index()).unwrap_or(1));
        self.ui.set_more_from_start(everything);
        self.ui.set_card_more(everything);
        self.apply_latest();
        self.ui.set_card(self.card.get().map_or(0, |c| c as i32));
    }

    fn view(&self) -> PanelView {
        if self.expanded_for_card.get() {
            PanelView::Expanded
        } else {
            self.settings.borrow().view
        }
    }

    pub fn close_card(&self) {
        self.card.set(None);
        self.more.set(false);
        self.ui.set_card(0);
        self.ui.set_card_more(false);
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
        self.ui.set_more_from_start(false);
        self.ui.set_card_more(open);
    }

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
        self.sync_settings_ui();
        self.apply_latest();
    }

    fn drive_starred(&self, index: usize) {
        let after = {
            let guard = self.latest.borrow();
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
            self.apply_latest();
        }
    }

    fn gpu_starred(&self, index: usize) {
        let after = {
            let guard = self.latest.borrow();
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
            self.apply_latest();
        }
    }

    fn turn_tiles(&self) {
        let (g, d) = (self.gpu_tiles.row_count(), self.drive_tiles.row_count());
        self.gpu_at.set(stars::next_turn(self.gpu_at.get(), g));
        self.drive_at.set(stars::next_turn(self.drive_at.get(), d));
        self.show_turns();
    }

    fn show_turns(&self) {
        let g = stars::turn_index(self.gpu_at.get(), self.gpu_tiles.row_count());
        let d = stars::turn_index(self.drive_at.get(), self.drive_tiles.row_count());
        self.gpu_at.set(g);
        self.drive_at.set(d);
        self.ui.set_gpu_at(i32::try_from(g).unwrap_or(0));
        self.ui.set_drive_at(i32::try_from(d).unwrap_or(0));
    }

    fn toggle_view(&self) {
        let now = self.view();
        if self.expanded_for_card.get() {
            self.close_card();
        }
        self.settings.borrow_mut().view = now.other();
        self.sync_settings_ui();
        self.apply_latest();
    }

    fn update_ago(&self) {
        let secs = clock()
            .saturating_duration_since(self.reading_at.get())
            .as_secs();
        self.ui.set_ago(view::updated_ago(secs).into());
    }

    fn sync_settings_ui(&self) {
        let s = self.settings.borrow();
        let ui = &self.ui;
        ui.set_sort_cpu(s.sort == Sort::Processor);
        ui.global::<Theme>()
            .set_force(logic::theme_force(0, s.appearance));
        ui.set_appearance(match s.appearance {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        });
        ui.set_compact(s.view == PanelView::Compact && !self.expanded_for_card.get());
        ui.set_keep_open(s.keep_open);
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
        view::set_mem_full_level(s.low_mem_alert.then_some(s.low_mem_level));
        let foot = view::footer(&s.hotkey);
        let keys: Vec<SharedString> = foot.keys.iter().map(SharedString::from).collect();
        ui.set_keys(ModelRc::new(VecModel::from(keys)));
        ui.set_foot(foot.words.into());
        ui.set_keys_tip(foot.tip.into());
        ui.set_keys_said(foot.said.into());
        let caps = view::shortcut_keys(s.remembered_hotkey());
        let to_model = |v: Vec<String>| {
            ModelRc::new(VecModel::from(
                v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
            ))
        };
        ui.set_set_keys(to_model(caps));
    }

    fn set_choice(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        self.sync_settings_ui();
        self.apply_latest();
    }

    pub fn open_settings(&self) {
        self.ui.set_settings_open(true);
    }

    pub fn close_settings(&self) {
        self.ui.set_settings_open(false);
    }
}

pub fn run() -> Result<(), slint::PlatformError> {
    // Settings as a new install has them; nothing is read or saved.
    let settings = Settings::default();
    let ui = PanelWindow::new()?;
    ui.global::<Theme>().set_animate(true);
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    // The demo has no updater: the panel shows its "no update" state.
    let model = Rc::new(VecModel::<AppItem>::default());
    ui.set_apps(model.clone().into());
    let alerts = Rc::new(VecModel::<AlertItem>::default());
    ui.set_alerts(alerts.clone().into());
    let first_h = view::view_height(
        settings.view,
        &[],
        Bottom::new(settings.tiles, false),
        0.0,
        f32::MAX,
    );
    ui.set_panel_h(first_h);
    let gpu_tiles = Rc::new(VecModel::<GpuTurn>::default());
    let drive_tiles = Rc::new(VecModel::<DriveTurn>::default());
    ui.set_gpu_tiles(ModelRc::from(gpu_tiles.clone()));
    ui.set_drive_tiles(ModelRc::from(drive_tiles.clone()));
    let mk = || Rc::new(VecModel::<AppItem>::default());
    let (mem_apps, cpu_apps, wsl_top, wsl_rest) = (mk(), mk(), mk(), mk());
    ui.set_mem_apps(ModelRc::from(mem_apps.clone()));
    ui.set_cpu_apps(ModelRc::from(cpu_apps.clone()));
    ui.set_wsl_top(ModelRc::from(wsl_top.clone()));
    ui.set_wsl_rest(ModelRc::from(wsl_rest.clone()));
    let cpu_cores = Rc::new(VecModel::<f32>::default());
    ui.set_cpu_cores(ModelRc::from(cpu_cores.clone()));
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
    ui.set_live(true);

    let now = clock();
    let panel = Rc::new(Panel {
        ui,
        model,
        alerts,
        gpu_tiles,
        drive_tiles,
        gpu_at: Cell::new(0),
        drive_at: Cell::new(0),
        low_heights: Cell::new(None),
        system_drive: Some("C:".into()),
        latest: RefCell::new(None),
        own_h: Cell::new(first_h),
        settings: RefCell::new(settings),
        reading_at: Cell::new(now),
        store: RefCell::new(Store::sample(now)),
        card: Cell::new(None),
        range: Cell::new(Range::DEFAULT),
        more: Cell::new(false),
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
        wslconfig: pulse_readings::wslconfig::WslConfig::Found(pulse_readings::wslconfig::parse(
            wslcard::SAMPLE_CONFIG,
        )),
        dark: Cell::new(false),
    });
    PANEL.with(|p| *p.borrow_mut() = Some(panel.clone()));
    panel.sync_settings_ui();

    let ui = &panel.ui;
    ui.on_settings_shown(|| with_panel(|p| p.open_settings()));
    ui.on_settings_hidden(|| with_panel(|p| p.close_settings()));
    ui.on_view_toggled(|| with_panel(|p| p.toggle_view()));
    ui.on_sort_picked(|i| {
        with_panel(|p| {
            p.set_choice(|s| {
                s.sort = if i == 1 {
                    Sort::Processor
                } else {
                    Sort::Memory
                }
            })
        });
    });
    ui.on_appearance_picked(|i| {
        with_panel(|p| {
            p.set_choice(|s| {
                s.appearance = match i {
                    1 => Appearance::Light,
                    2 => Appearance::Dark,
                    _ => Appearance::System,
                }
            })
        });
    });
    ui.on_keep_toggled(|v| with_panel(|p| p.set_choice(|s| s.keep_open = v)));
    ui.on_card_detail_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.card_detail = CardDetail::from_index(i)));
    });
    ui.on_long_cards_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.long_cards = LongCards::from_index(i)));
    });
    ui.on_compact_taps_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.compact_taps = CompactTaps::from_index(i)));
    });
    ui.on_task_manager_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.task_manager = TaskManagerLink::from_index(i)));
    });
    ui.on_gpu_temp_toggled(|v| with_panel(|p| p.set_choice(|s| s.gpu_temp = v)));
    ui.on_gpu_starred(|i| with_panel(|p| p.gpu_starred(usize::try_from(i).unwrap_or(0))));
    ui.on_set_card_starred(|i| with_panel(|p| p.gpu_starred(usize::try_from(i).unwrap_or(0))));
    ui.on_history_range_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.history_range = HistoryRange::from_index(i)));
    });
    ui.on_low_mem_toggled(|v| with_panel(|p| p.set_choice(|s| s.low_mem_alert = v)));
    ui.on_low_mem_level_picked(|i| {
        with_panel(|p| p.set_choice(|s| s.low_mem_level = alert::level_at(i)));
    });
    ui.on_tile_toggled(|which, on| with_panel(|p| p.set_tile(which, on)));
    ui.on_card_toggled(|i| with_panel(|p| p.toggle_card(i)));
    ui.on_alert_go(|i| {
        with_panel(|p| {
            if p.card.get() != Card::from_index(i) {
                p.toggle_card(i);
            }
        });
    });
    ui.on_card_range_picked(|i| with_panel(|p| p.pick_range(i)));
    ui.on_card_more_toggled(|| with_panel(|p| p.toggle_more()));
    ui.on_drive_charted(|i| {
        with_panel(|p| {
            if let Some(row) = p.drives_rows.row_data(usize::try_from(i).unwrap_or(0)) {
                *p.charted_drive.borrow_mut() = Some(row.name.to_string());
                p.apply_latest();
            }
        });
    });
    ui.on_drive_starred(|i| with_panel(|p| p.drive_starred(usize::try_from(i).unwrap_or(0))));
    ui.on_tiles_turned(|| with_panel(|p| p.turn_tiles()));
    // Links into Windows (Task Manager, This PC, settings pages), the
    // shortcut recorder, Start with Windows, the updater and close: nothing
    // to do in a browser.

    // The reader: 60 samples of history first (as the native sample run),
    // then one reading every 2 s.
    let mut src = Sample::with_cards(1);
    let mut hist = History::default();
    for i in 0..60u32 {
        let at = now.checked_sub(TICK * (60 - i)).unwrap_or(now);
        hist.push(&src.read(false), at);
    }
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, TICK, read_once);
    READER.with(|r| {
        *r.borrow_mut() = Some(Reader {
            src,
            hist,
            _timer: timer,
        })
    });
    read_once();
    let ago = slint::Timer::default();
    ago.start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
        with_panel(|p| p.update_ago())
    });
    std::mem::forget(ago);

    panel.ui.run()
}
