//! The detail cards: their figures from the newest reading and the history,
//! opening and closing them, their ranges, More, links and stars.

use super::{Host, Panel, fill};
use crate::clock::Instant;
use crate::detail::{self, Card};
use crate::history::Range;
use crate::stars;
use crate::ui::{
    AppItem, CpuCardData, DriveItem, DrivesCardData, GpuCardData, GpuRowItem, MemCardData,
    NetAdapterItem, NetCardData, WslCardData, WslLimit,
};
use crate::view::{self, AppView};
use crate::wslcard;
use pulse_platform::{CompactTaps, LongCards, PanelView, Sort};
use pulse_readings::Snapshot;
use slint::{Model, SharedString};
use std::time::Duration;

/// The open card's figures, built while the newest reading is locked and
/// handed to the panel after.
pub(super) enum CardView {
    Memory(MemCardData, Vec<AppView>, Vec<String>),
    Processor(CpuCardData, Vec<f32>, Vec<AppView>),
    Drives(DrivesCardData, Vec<DriveItem>, f32),
    Graphics(GpuCardData, detail::GraphicsCard),
    Network(NetCardData, Vec<detail::AdapterRow>),
    Wsl(Box<wslcard::WslCard>),
}

impl<H: Host> Panel<H> {
    /// The open card's figures from the newest reading and the store; `None`
    /// with no card open (nothing is built for a closed card).
    /// `listed`: whether the reading listed the network adapters.
    pub(super) fn card_view(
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

    /// Puts the open card's figures into the window.
    pub(super) fn show_card(&self, card: CardView) {
        match card {
            CardView::Memory(data, apps, out) => {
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
            CardView::Processor(data, cores, apps) => {
                self.ui.set_cpu_card(data);
                fill(&self.cpu_cores, cores.into_iter());
                let items: Vec<AppItem> = apps.into_iter().map(|a| self.app_item(a)).collect();
                fill(&self.cpu_apps, items.into_iter());
            }
            CardView::Drives(data, rows, list_max) => {
                self.ui.set_drives_card(data);
                self.ui.set_drives_list_max(list_max);
                fill(&self.drives_rows, rows.into_iter());
            }
            CardView::Graphics(data, c) => {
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
            CardView::Network(data, adapters) => {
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
            CardView::Wsl(c) => {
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
    pub(super) fn chart_drive(&self, index: usize) {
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
    pub fn toggle_card(&self, which: i32) {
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

    /// The range every card opens on: `PULSE_RANGE`, else "History opens on"
    /// in Settings.
    fn first_range(&self) -> Range {
        self.range_hook
            .unwrap_or_else(|| self.settings.borrow().history_range.into())
    }

    pub fn close_card(&self) {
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
            self.later(Duration::ZERO, Self::apply_latest);
        }
    }

    pub(super) fn pick_range(&self, i: i32) {
        let r = Range::from_index(i);
        self.range.set(r);
        self.ui
            .set_card_range(i32::try_from(r.index()).unwrap_or(1));
        self.apply_latest();
    }

    pub fn toggle_more(&self) {
        let open = !self.more.get();
        self.more.set(open);
        // A More opened by hand reveals what it adds.
        self.ui.set_more_from_start(false);
        self.ui.set_card_more(open);
    }

    /// A card's link into Windows. Task Manager takes the focus, so a panel
    /// that hides on blur goes away by itself.
    pub(super) fn card_link(&self, which: i32) {
        match Card::from_index(which) {
            Some(Card::Memory | Card::Processor | Card::Wsl) => {
                H::open(self, detail::TASK_MANAGER);
            }
            Some(Card::Graphics) => {
                H::open(self, detail::GRAPHICS_SETTINGS);
            }
            Some(Card::Drives) => {
                H::open(self, detail::THIS_PC);
            }
            Some(Card::Network) => {
                H::open(self, detail::NETWORK_SETTINGS);
            }
            None => {}
        }
    }

    /// A card's second link (cards with two links show them as icons):
    /// Task Manager on the Graphics card, Disks & volumes on the Drives card.
    pub(super) fn card_link_alt(&self, which: i32) {
        match Card::from_index(which) {
            Some(Card::Graphics) => {
                H::open(self, detail::TASK_MANAGER);
            }
            Some(Card::Drives) => {
                H::open(self, detail::DISKS_AND_VOLUMES);
            }
            _ => {}
        }
    }

    /// A tile was switched on or off in Settings (0 Graphics, 1 Drive, 2
    /// Network, 3 Battery).
    pub(super) fn set_tile(&self, which: i32, on: bool) {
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
    pub(super) fn drive_starred(&self, index: usize) {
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
    pub(super) fn gpu_starred(&self, index: usize) {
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

    /// A Show switch of Settings' "Graphics cards" (the card's place): the
    /// card leaves the tile, its turns and the Graphics card, or comes back;
    /// the last card shown stays.
    pub(super) fn set_card_shown(&self, index: usize) {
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
}
