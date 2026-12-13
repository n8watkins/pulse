//! The detail cards: what a tile opens, as plain data. The chart geometry is
//! shared by every card; [`memory`] builds the Memory card. No toolkit types,
//! so it is unit tested on any machine.
//!
//! The sizes here are the ones in `ui/panel.slint` (`Card` and the card
//! components): change them together.

use crate::history::{self, Grower, Point, Range, Series, Store};
use crate::stars;
use crate::view::{self, AppView};
use pulse_platform::{CardChoice, Sort};
use pulse_readings::Snapshot;
use std::fmt::Write as _;
// std's `Instant` on Windows (a re-export); the browser's clock in the web demo.
use web_time::Instant;

const GB: f64 = 1_073_741_824.0;

/// Which card is open. The numbers are the panel's `card` property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Memory = 1,
    Processor = 2,
    Graphics = 3,
    Drives = 4,
    Network = 5,
    /// The WSL card, opened by the WSL row of "Top apps" (see `wslcard`).
    Wsl = 6,
}

impl Card {
    /// Every card, for what must hold for all of them.
    pub const ALL: [Card; 6] = [
        Card::Memory,
        Card::Processor,
        Card::Graphics,
        Card::Drives,
        Card::Network,
        Card::Wsl,
    ];

    pub fn from_index(i: i32) -> Option<Self> {
        match i {
            1 => Some(Card::Memory),
            2 => Some(Card::Processor),
            3 => Some(Card::Graphics),
            4 => Some(Card::Drives),
            5 => Some(Card::Network),
            6 => Some(Card::Wsl),
            _ => None,
        }
    }
}

/// The chart's plot area in logical px. The full card (expanded panel) keeps
/// 38 px at the right for the scale and 16 px under it for the time labels;
/// the strip (compact panel) has neither.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plot {
    pub w: f32,
    pub h: f32,
}

/// The full card's plot: 338 px inside the card, less the scale; 78 px tall
/// less the time labels.
pub const PLOT_FULL: Plot = Plot { w: 300.0, h: 62.0 };
/// The compact card's strip: the card's whole inside width, 34 px tall.
pub const PLOT_STRIP: Plot = Plot { w: 342.0, h: 34.0 };

/// The height of a closed card (More closed) in the compact panel, with the
/// 8 px that join it to its tile. The compact panel is always tall enough for
/// the tallest of these, so a card opens with no scrollbar. Each card's
/// components in `panel.slint` add up to the same numbers.
pub fn dense_height(card: Card) -> f32 {
    match card {
        // padding 8, range row 24, strip 6 + 34, bar and legend 8 + 8 + 4 +
        // 18, growth 8 + 20, More row 6 + 26, padding 8, joiner 8.
        Card::Memory => 186.0,
        // padding 8, range row 24, strip 6 + 34, cores 8 + 18, counts
        // 8 + 20, More row 6 + 26, padding 8, joiner 8.
        Card::Processor => 174.0,
        // A card from the bottom row opens above its small tile and needs no
        // room under the top tiles: the room it needs over the row grows
        // with what the PC has (see [`dense_low_heights`]).
        Card::Graphics | Card::Drives | Card::Network => 0.0,
        // The WSL card opens under the WSL row, the first of the compact
        // list: `view::compact_tiles_top` keeps room for it there.
        Card::Wsl => 0.0,
    }
}

/// The tallest closed card in the compact panel (see [`dense_height`]).
pub fn dense_height_max() -> f32 {
    Card::ALL.into_iter().map(dense_height).fold(0.0, f32::max)
}

/// The compact panel's cards from the bottom row (Graphics, Drives and
/// Network) grow with what the PC has: their own heights (no joiner), as
/// `GraphicsCard`, `DrivesCard` and `NetworkCard` in `panel.slint` add them
/// up, for `gpus` cards, drives whose lines are `drive_rows` tall (see
/// [`drive_line_h`]) and `adapters` network adapters, in that order. Round
/// 11 keeps the compact panel tall enough for each to open whole.
#[allow(clippy::cast_precision_loss)]
pub fn dense_low_heights(gpus: usize, drive_rows: &[f32], adapters: usize) -> [f32; 3] {
    // Padding 8, range row 24, strip 6 + 34; padding 8 at the end.
    const TOP: f32 = 8.0 + 24.0 + 6.0 + 34.0;
    const END: f32 = 8.0;
    const CAPTION: f32 = 18.0;
    // Legend 4 + 18 with two cards or more, then 8 and a 24 px row each.
    let graphics = TOP
        + if gpus > 1 { 4.0 + 18.0 } else { 0.0 }
        + 8.0
        + if gpus == 0 {
            CAPTION
        } else {
            24.0 * gpus as f32
        }
        + END;
    // Read and write legend 4 + 18, 2, the list's heading 20, then the list
    // (its first five lines; past them it scrolls).
    let shown: f32 = drive_rows.iter().take(DRIVE_LINES_SHOWN).sum();
    let all: f32 = drive_rows.iter().sum();
    let drives = TOP + 4.0 + 18.0 + 2.0 + 20.0 + all.min(shown.max(DRIVE_ROW_H)) + END;
    // 8, then a 19 px line per adapter 6 apart, or a caption.
    let network = TOP
        + 8.0
        + if adapters == 0 {
            CAPTION
        } else {
            19.0 * adapters as f32 + 6.0 * (adapters - 1) as f32
        }
        + END;
    [graphics, drives, network]
}

/// A drive's line in the Drives card, its health line included: NVMe drives
/// have one (see [`HealthLine`]).
pub fn drive_line_h(info: Option<&pulse_readings::DiskInfo>) -> f32 {
    if info.is_some_and(|i| i.bus == Some(pulse_readings::DriveBus::Nvme)) {
        DRIVE_ROW_H + HEALTH_ROW_H
    } else {
        DRIVE_ROW_H
    }
}

/// A chart: the line and the area under it as path commands in plot px,
/// the dashed alert line (empty for none), and how much of the range has no
/// data yet because Pulse started less than a range ago.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    pub line: String,
    pub fill: String,
    pub dash: String,
    /// Where the dashed line is, px from the plot's top (for its label).
    pub alert_y: f32,
    /// 0 to 1: the share of the width at the left that Pulse has not seen.
    pub empty: f32,
    /// What the empty part says ("Pulse started 12 min ago") and its second
    /// line ("the rest fills in as it runs"); empty when the range is full.
    pub started: String,
    pub started2: String,
}

/// The chart of `series` over `range` at `now` (seconds since the store
/// started), scaled to `max` (the top of the plot), with a dashed line at
/// `alert` (same unit) when given.
pub fn chart(
    series: &Series,
    range: Range,
    now: f64,
    max: f32,
    alert: Option<f32>,
    plot: Plot,
) -> Chart {
    let points = series.points(range, now);
    chart_of(&points, range, now, max, alert, plot)
}

/// The y of value `v` in a plot scaled to `max`, px from the plot's top.
fn plot_y(v: f32, max: f32, plot: Plot) -> f32 {
    let f = if max > 0.0 {
        (v / max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    plot.h - 2.0 - f * (plot.h - 5.0)
}

/// The line's pieces in plot px: a gap longer than the range bridges starts a
/// new piece, and a lone bucket is a short dash so it shows.
#[allow(clippy::cast_possible_truncation)]
fn pieces(points: &[Point], range: Range, now: f64, max: f32, plot: Plot) -> Vec<Vec<(f32, f32)>> {
    let span = range.span().as_secs_f64();
    let x = |t: f64| (plot.w as f64 * (1.0 - (now - t) / span)).clamp(0.0, plot.w as f64) as f32;
    let bridge = history::bridge_s(range);
    let mut segs: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut last_t: Option<f64> = None;
    for p in points {
        if last_t.is_none_or(|lt| p.t - lt > bridge) {
            segs.push(Vec::new());
        }
        if let Some(s) = segs.last_mut() {
            s.push((x(p.t), plot_y(p.mean, max, plot)));
        }
        last_t = Some(p.t);
    }
    segs.into_iter()
        .filter_map(|s| {
            let first = *s.first()?;
            Some(if s.len() == 1 {
                vec![
                    ((first.0 - 1.5).max(0.0), first.1),
                    ((first.0 + 1.5).min(plot.w), first.1),
                ]
            } else {
                s
            })
        })
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
fn chart_of(
    points: &[Point],
    range: Range,
    now: f64,
    max: f32,
    alert: Option<f32>,
    plot: Plot,
) -> Chart {
    let span = range.span().as_secs_f64();
    let y = |v: f32| plot_y(v, max, plot);
    let (mut line, mut fill) = (String::new(), String::new());
    for pts in &pieces(points, range, now, max, plot) {
        for (i, (px, py)) in pts.iter().enumerate() {
            let _ = write!(line, "{}{px:.1} {py:.1} ", if i == 0 { "M" } else { "L" });
        }
        let (fx, lx) = (pts[0].0, pts[pts.len() - 1].0);
        let _ = write!(fill, "M{fx:.1} {:.1} ", plot.h);
        for (px, py) in pts {
            let _ = write!(fill, "L{px:.1} {py:.1} ");
        }
        let _ = write!(fill, "L{lx:.1} {:.1} Z ", plot.h);
    }
    let alert_y = alert.map_or(0.0, y);
    let dash = alert.map_or_else(String::new, |_| dashes(alert_y, plot.w));
    // The part of the range before Pulse started.
    let empty = ((span - now) / span).clamp(0.0, 1.0) as f32;
    let (started, started2) = if empty > 0.0 {
        (
            format!("Pulse started {}", since(now)),
            "the rest fills in as it runs".to_owned(),
        )
    } else {
        (String::new(), String::new())
    };
    Chart {
        line: line.trim_end().to_owned(),
        fill: fill.trim_end().to_owned(),
        dash,
        alert_y,
        empty,
        started,
        started2,
    }
}

/// A dashed horizontal line at `y`: 3 px on, 4 px off.
fn dashes(y: f32, w: f32) -> String {
    let mut s = String::new();
    let mut x = 0.0;
    while x < w {
        let _ = write!(s, "M{x:.1} {y:.1} L{:.1} {y:.1} ", (x + 3.0).min(w));
        x += 7.0;
    }
    s.trim_end().to_owned()
}

/// "just now", "12 min ago", "2 h 5 min ago".
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn since(secs: f64) -> String {
    let m = (secs.max(0.0) / 60.0).floor() as u64;
    match m {
        0 => "just now".to_owned(),
        1..=59 => format!("{m} min ago"),
        _ if m.is_multiple_of(60) => format!("{} h ago", m / 60),
        _ => format!("{} h {} min ago", m / 60, m % 60),
    }
}

/// "in 40 min", "in 1 hour".
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn within(secs: u64) -> String {
    let m = ((secs as f64) / 60.0).round().max(1.0) as u64;
    if m >= 60 {
        "in 1 hour".to_owned()
    } else {
        format!("in {m} min")
    }
}

/// 4870 as "4,870".
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn gb(bytes: u64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    {
        bytes as f64 / GB
    }
}

/// The Memory card, ready to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryCard {
    pub chart: Chart,
    /// The top of the scale ("31 GB") and the alert line's label ("90%",
    /// empty with the alert off).
    pub scale: String,
    pub alert: String,
    /// The label at the chart's left end ("1 hour ago").
    pub ago: String,
    /// The bar: in use and cache as shares of the total (free is the rest),
    /// and the compression store's part of RAM (inside in use, hatched).
    pub used_frac: f32,
    pub comp_frac: f32,
    pub cache_frac: f32,
    /// The legend's figures: "27.9 GB", "2.4", "0.7". Cache and free are
    /// empty when the free list could not be read; `avail` then says
    /// "Available 3.1 GB" instead.
    pub in_use: String,
    pub cache: String,
    pub free: String,
    pub avail: String,
    /// "Compressed 1.6 GB, holding 5.2 GB of app memory" (round 11): under
    /// the legend in the full card, in More in the compact one. Empty when
    /// unknown.
    pub note: String,
    /// "Grew most, last hour" over the growth line (full card only).
    pub grew_head: String,
    /// The growth line: the program, "+3.1 GB" and "in 40 min"; or, when
    /// nothing is named, `grew_note` alone.
    pub grew_name: String,
    pub grew_val: String,
    pub grew_when: String,
    pub grew_note: String,
    /// Under More: the program that grew the second most, as the growth line
    /// (all empty when only one, or none, passed the growth floor).
    pub grew2_name: String,
    pub grew2_val: String,
    pub grew2_when: String,
    /// The More row's muted words.
    pub more_label: String,
    /// Under More: the top programs by memory, each one's memory not in RAM
    /// ("1.3 GB", "-"), and the counts.
    pub apps: Vec<AppView>,
    pub out: Vec<String>,
    pub counts: String,
}

/// What the Memory card needs besides the snapshot and the store.
#[derive(Clone, Copy, Debug)]
pub struct MemoryAsk {
    pub range: Range,
    /// The compact panel's card (a strip chart, shorter labels).
    pub dense: bool,
    /// The low memory alert's level in percent, `None` when it is off.
    pub alert_level: Option<u8>,
}

/// Builds the Memory card from the newest reading and the store.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn memory(snap: &Snapshot, store: &Store, now: Instant, ask: MemoryAsk) -> MemoryCard {
    let total = snap.mem_total;
    let total_gb = gb(total) as f32;
    let plot = if ask.dense { PLOT_STRIP } else { PLOT_FULL };
    let t = store.t(now);
    let alert = ask.alert_level.map(|l| total_gb * f32::from(l) / 100.0);
    let chart = chart(&store.mem, ask.range, t, total_gb, alert, plot);
    let m = &snap.mem;
    let share = |b: u64| {
        if total == 0 {
            0.0
        } else {
            (b as f64 / total as f64).clamp(0.0, 1.0) as f32
        }
    };
    let standby = m.standby();
    let (cache, free, avail) = match (standby, m.free) {
        (Some(s), Some(f)) => (
            format!("{:.1}", gb(s)),
            format!("{:.1}", gb(f)),
            String::new(),
        ),
        _ => (
            String::new(),
            String::new(),
            format!("Available {:.1} GB", gb(m.available)),
        ),
    };
    // Round 11's line: the compression store's part of RAM and the app
    // memory it holds; the first alone when Windows gives only that.
    let compressed = m.compressed.filter(|&c| c > 0);
    let note = match (compressed, m.compressed_holds) {
        (Some(c), Some(h)) => format!(
            "Compressed {}, holding {} of app memory",
            view::format_bytes(c),
            view::format_bytes(h)
        ),
        (Some(c), None) => format!("Compressed {}", view::format_bytes(c)),
        _ => String::new(),
    };
    let covered = store.apps.covered_s();
    let young = covered < 3_540.0;
    let grew_head = if young {
        "Grew most since Pulse started"
    } else {
        "Grew most, last hour"
    }
    .to_owned();
    // The name the open panel already shows for that program, the climb and
    // when it began.
    let line = |g: Grower| {
        let name = snap
            .apps
            .iter()
            .find(|a| a.exe.eq_ignore_ascii_case(&g.exe))
            .map_or(g.name, |a| a.name.clone());
        (
            name,
            format!("+{}", view::format_bytes(g.bytes)),
            within(g.secs),
        )
    };
    let mut growers = store.apps.growers(2).into_iter();
    let first = growers.next();
    // The runner-up, under More, only when it also passed the floor.
    let (grew2_name, grew2_val, grew2_when) = growers.next().map(line).unwrap_or_default();
    let (grew_name, grew_val, grew_when, grew_note) = match first {
        Some(g) => {
            let (name, val, when) = line(g);
            (name, val, when, String::new())
        }
        None => (
            String::new(),
            String::new(),
            String::new(),
            format!(
                "No app grew by more than 100 MB {}.",
                if young {
                    "since Pulse started"
                } else {
                    "in the last hour"
                }
            ),
        ),
    };
    let max = snap.apps.first().map_or(1.0, |a| a.mem_bytes.max(1) as f64);
    let apps: Vec<AppView> = snap
        .apps
        .iter()
        .map(|a| view::app_view(a, Sort::Memory, snap.wsl.as_ref(), max))
        .collect();
    // "Not in RAM" beside each (round 11), "-" for none.
    let out: Vec<String> = snap
        .apps
        .iter()
        .map(|a| {
            if a.out_bytes == 0 {
                "-".to_owned()
            } else {
                view::format_bytes(a.out_bytes)
            }
        })
        .collect();
    let counts = match (m.processes, m.threads) {
        (Some(p), Some(t)) => format!(
            "{} processes \u{b7} {} threads",
            thousands(u64::from(p)),
            thousands(u64::from(t))
        ),
        _ => String::new(),
    };
    MemoryCard {
        chart,
        scale: format!("{} GB", (f64::from(total_gb)).round()),
        alert: ask
            .alert_level
            .map_or_else(String::new, |l| format!("{l}%")),
        ago: ask.range.ago().to_owned(),
        used_frac: share(snap.mem_used),
        comp_frac: compressed.map_or(0.0, share),
        cache_frac: standby.filter(|_| m.free.is_some()).map_or(0.0, share),
        in_use: format!("{:.1} GB", gb(snap.mem_used)),
        cache,
        free,
        avail,
        note,
        grew_head,
        grew_name,
        grew_val,
        grew_when,
        grew_note,
        grew2_name,
        grew2_val,
        grew2_when,
        more_label: if ask.dense {
            "apps in and out of RAM".to_owned()
        } else {
            "apps in and out of RAM, processes".to_owned()
        },
        apps,
        out,
        counts,
    }
}

/// The Processor card, ready to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessorCard {
    pub chart: Chart,
    /// The top of the scale ("100%") and the chart's left end ("1 hour ago").
    pub scale: String,
    pub ago: String,
    /// Each logical processor's use, 0 to 1, for the bars. Empty when
    /// Windows did not give it: the bars are left out.
    pub cores: Vec<f32>,
    /// The bars' label, read to assistive technology: "Each core: 16
    /// logical processors, the busiest at 71%".
    pub cores_label: String,
    /// "312 · 4,870" beside "Processes and threads" (full card), or "312
    /// processes · 4,870 threads" (compact). Empty when unknown.
    pub counts: String,
    /// The More row's muted words.
    pub more_label: String,
    /// Under More: the model ("AMD Ryzen 7 5800X 8-Core Processor"), its
    /// cores ("8 cores · 16 logical processors") and its speed ("Speed 4.2
    /// GHz · base 3.8 GHz"); each empty when unknown.
    pub model: String,
    pub layout: String,
    pub speed: String,
    /// Under More: the top programs by processor.
    pub apps: Vec<AppView>,
}

/// What the Processor card needs besides the snapshot and the store.
#[derive(Clone, Copy, Debug)]
pub struct ProcessorAsk {
    pub range: Range,
    /// The compact panel's card (a strip chart, shorter labels).
    pub dense: bool,
}

/// The most logical processors the reader lists (one processor group).
pub const MAX_BARS: usize = 64;

/// "3.8 GHz" from MHz (one decimal, as Task Manager shows it).
fn ghz(mhz: u32) -> String {
    format!("{:.1} GHz", f64::from(mhz) / 1000.0)
}

/// Builds the Processor card from the newest reading and the store.
pub fn processor(snap: &Snapshot, store: &Store, now: Instant, ask: ProcessorAsk) -> ProcessorCard {
    let plot = if ask.dense { PLOT_STRIP } else { PLOT_FULL };
    let chart = chart(&store.cpu, ask.range, store.t(now), 100.0, None, plot);
    let c = &snap.cpu;
    // Right after the panel opens the reader has one reading of each
    // processor, not yet two: the bars keep their place, empty, so the card
    // does not grow a moment later. Past 64 logical processors Windows lists
    // only one group, and the bars are left out.
    let n = snap.cores as usize;
    let (cores, cores_label): (Vec<f32>, String) = if c.per_core.is_empty() {
        if (1..=MAX_BARS).contains(&n) {
            (vec![0.0; n], "Each core: reading".to_owned())
        } else {
            (Vec::new(), String::new())
        }
    } else {
        let top = c.per_core.iter().copied().fold(0.0, f32::max).min(100.0);
        (
            c.per_core
                .iter()
                .map(|p| (p / 100.0).clamp(0.0, 1.0))
                .collect(),
            format!(
                "Each core: {} logical processors, the busiest at {}%",
                c.per_core.len(),
                top.round()
            ),
        )
    };
    let m = &snap.mem;
    let counts = match (m.processes, m.threads) {
        (Some(p), Some(t)) => {
            let (p, t) = (thousands(u64::from(p)), thousands(u64::from(t)));
            if ask.dense {
                format!("{p} processes \u{b7} {t} threads")
            } else {
                format!("{p} \u{b7} {t}")
            }
        }
        _ => String::new(),
    };
    let logical = match snap.cores {
        0 => String::new(),
        1 => "1 logical processor".to_owned(),
        n => format!("{n} logical processors"),
    };
    let layout = match c.physical {
        Some(1) => format!("1 core \u{b7} {logical}"),
        Some(p) => format!("{p} cores \u{b7} {logical}"),
        None => logical,
    }
    .trim_end_matches([' ', '\u{b7}'])
    .to_owned();
    let speed = match (c.speed_mhz, c.base_mhz) {
        (Some(s), Some(b)) => format!("Speed {} \u{b7} base {}", ghz(s), ghz(b)),
        (Some(s), None) => format!("Speed {}", ghz(s)),
        (None, Some(b)) => format!("Base speed {}", ghz(b)),
        (None, None) => String::new(),
    };
    let max = snap
        .apps_by_cpu
        .first()
        .map_or(1.0, |a| f64::from(a.cpu_pct).max(0.1));
    let apps: Vec<AppView> = snap
        .apps_by_cpu
        .iter()
        .map(|a| view::app_view(a, Sort::Processor, snap.wsl.as_ref(), max))
        .collect();
    ProcessorCard {
        chart,
        scale: "100%".to_owned(),
        ago: ask.range.ago().to_owned(),
        cores,
        cores_label,
        counts,
        more_label: if ask.dense {
            "apps by processor, speed".to_owned()
        } else {
            "apps by processor, model and speed".to_owned()
        },
        model: c.name.clone().unwrap_or_default(),
        layout,
        speed,
        apps,
    }
}

/// The Drives card, ready to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrivesCard {
    /// The charted drive's read speed (the line with the area under it) and
    /// its write speed (`write_line`, a second line without an area), both
    /// against the same scale.
    pub chart: Chart,
    pub write_line: String,
    /// The top of the scale ("10 MB/s") and the chart's left end.
    pub scale: String,
    pub ago: String,
    /// The charted drive ("C:"): the one last picked in the list, else the
    /// drive the tile shows. Empty with no drive at all.
    pub chart_name: String,
    /// The charted drive's speeds now ("3.2 MB/s"); both empty when the
    /// speeds were not measured, and `speed_note` says so instead of a 0
    /// that would read as idle.
    pub read: String,
    pub write: String,
    pub speed_note: String,
    /// The list's heading ("2 drives") and whether the lines have stars
    /// (only with more than one drive: one drive is always the tile's).
    pub count: String,
    pub stars: bool,
    pub rows: Vec<DriveRow>,
    /// The list's most height, logical px, before it scrolls inside the
    /// card: its first [`DRIVE_LINES_SHOWN`] lines, so it never ends on half
    /// a line.
    pub list_max: f32,
}

/// What a drive's health line says. Only NVMe drives have one: every other
/// kind of drive reports nothing without administrator rights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HealthLine {
    /// Not NVMe: no line at all.
    #[default]
    None,
    /// The drive reports nothing wrong.
    Good,
    /// The drive warns (`DriveRow::status` names what).
    Warn,
    /// NVMe, but it did not answer: "Health not available".
    Missing,
}

/// One drive of the Drives card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DriveRow {
    /// "C:" and the volume label ("Windows", empty without one).
    pub name: String,
    pub label: String,
    /// The share used (the bar), free space ("296 GB") and whether it is
    /// under the nearly full line.
    pub used_frac: f32,
    pub free: String,
    pub low: bool,
    /// A drive the tile shows (a filled star), the last one it shows (its
    /// star cannot be taken away) and the charted one.
    pub star: bool,
    pub last: bool,
    pub charted: bool,
    pub health: HealthLine,
    /// Life used as a share for the small bar (0 to 1) and in words ("6%"),
    /// the temperature ("38 °C", empty without a sensor) and the status
    /// ("Good", or the warnings: "8 media errors").
    pub life_frac: f32,
    pub life: String,
    pub temp: String,
    pub status: String,
    /// The whole line in words, for assistive technology.
    pub said: String,
    /// The line's tip (round 11 has no More row; what it held is here):
    /// "C: Windows, NVMe SSD, Samsung SSD 990 PRO 1TB. 296 GB free of
    /// 931 GB. Read 3.0 MB/s, write 1.0 MB/s. Reported by the drive: 6% of
    /// its life used, 38 °C, no warnings."
    pub tip: String,
    /// The health line's tip: "Reported by the drive: 6% of its life used,
    /// 38 °C, no warnings"; empty without a health report.
    pub health_tip: String,
}

/// A drive's line and its health line, logical px (`DrivesCard` in
/// `panel.slint`), and how many lines show before the list scrolls.
pub const DRIVE_ROW_H: f32 = 25.0;
pub const HEALTH_ROW_H: f32 = 16.0;
pub const DRIVE_LINES_SHOWN: usize = 5;

impl DriveRow {
    /// The line's height in the list, its health line included.
    pub fn height(&self) -> f32 {
        if self.health == HealthLine::None {
            DRIVE_ROW_H
        } else {
            DRIVE_ROW_H + HEALTH_ROW_H
        }
    }
}

/// What the Drives card needs besides the snapshot and the store.
#[derive(Clone, Copy, Debug)]
pub struct DrivesAsk<'a> {
    pub range: Range,
    pub dense: bool,
    /// The drive picked for the chart, by name; `None` (or a drive that is
    /// gone) charts the first drive the tile shows.
    pub charted: Option<&'a str>,
    /// The saved stars and the system drive, as the tile reads them.
    pub stars: &'a [String],
    pub system: Option<&'a str>,
}

/// The full Drives chart's plot: the card's 338 px less a wider scale
/// ("500 MB/s"), 50 px tall less the time labels. The compact card uses
/// [`PLOT_STRIP`].
pub const PLOT_DRIVES: Plot = Plot { w: 290.0, h: 34.0 };

/// The top of the speed scale, MB/s: the smallest of 1, 2 and 5 times a power
/// of ten that holds `peak`, at least 1 MB/s; from 1000 MB/s on, whole GB/s
/// steps of 1, 2 and 5 (1024 MB each), so the label stays short.
fn speed_top(peak: f32) -> (f32, String) {
    let mut step = 1.0_f32;
    loop {
        for m in [1.0, 2.0, 5.0] {
            let top = step * m;
            if top >= 1000.0 {
                let mut g = 1.0_f32;
                loop {
                    for gm in [1.0, 2.0, 5.0] {
                        let t = g * gm * 1024.0;
                        if t >= peak {
                            return (t, format!("{} GB/s", g * gm));
                        }
                    }
                    g *= 10.0;
                }
            }
            if top >= peak {
                return (top, format!("{top} MB/s"));
            }
        }
        step *= 10.0;
    }
}

/// Bytes per second as the tile writes them ("3.2 MB/s").
fn rate(bps: u64) -> String {
    format!("{}/s", view::format_bytes(bps))
}

/// A drive's size: the same rule as the Drive tile ([`view::drive_size`]).
fn size(bytes: u64) -> String {
    view::drive_size(bytes)
}

/// What kind of drive it is, in words: "NVMe SSD", "SATA SSD", "Hard disk",
/// "USB drive"... Empty when nothing is known.
pub fn drive_kind(d: &pulse_readings::DiskInfo) -> String {
    use pulse_readings::DriveBus;
    let by_ssd = |ssd: &str, hdd: &str, unknown: &str| match d.ssd {
        Some(true) => ssd.to_owned(),
        Some(false) => hdd.to_owned(),
        None => unknown.to_owned(),
    };
    match d.bus {
        Some(DriveBus::Nvme) => "NVMe SSD".to_owned(),
        Some(DriveBus::Sata) => by_ssd("SATA SSD", "Hard disk", "SATA drive"),
        Some(DriveBus::Usb) => "USB drive".to_owned(),
        Some(DriveBus::Card) => "Memory card".to_owned(),
        Some(DriveBus::Raid) => "Storage Spaces or RAID".to_owned(),
        Some(DriveBus::Virtual) => "Virtual disk".to_owned(),
        Some(DriveBus::Other) | None => by_ssd("SSD", "Hard disk", ""),
    }
}

/// What an NVMe drive warns about, in words, most serious first.
pub fn health_words(h: &pulse_readings::NvmeHealth) -> String {
    use pulse_readings::NvmeWarning;
    h.warnings()
        .into_iter()
        .map(|w| match w {
            NvmeWarning::ReadOnly => "Read-only".to_owned(),
            NvmeWarning::Degraded => "Reliability degraded".to_owned(),
            NvmeWarning::SpareLow => "Spare blocks low".to_owned(),
            NvmeWarning::BackupFailed => "Backup failed".to_owned(),
            NvmeWarning::MediaErrors(1) => "1 media error".to_owned(),
            NvmeWarning::MediaErrors(n) => format!("{} media errors", thousands(n)),
            NvmeWarning::Temperature => "Temperature warning".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What an NVMe drive reports, in the words of round 11's tips: "Reported by
/// the drive: 6% of its life used, 38 °C, no warnings".
fn health_tip(life: &str, temp: &str, warnings: &str) -> String {
    let mut tip = format!("Reported by the drive: {life} of its life used");
    if !temp.is_empty() {
        let _ = write!(tip, ", {temp}");
    }
    let _ = write!(
        tip,
        ", {}",
        if warnings.is_empty() {
            "no warnings"
        } else {
            warnings
        }
    );
    tip
}

/// A drive line's tip: what the drive is, its size, what it moves now (when
/// speeds are measured) and what it reports about its health.
fn drive_tip(
    row: &DriveRow,
    kind: &str,
    model: &str,
    total: &str,
    speeds: Option<(u64, u64)>,
) -> String {
    let mut tip = row.name.clone();
    let what: Vec<&str> = [row.label.as_str(), kind, model]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if !what.is_empty() {
        let _ = write!(tip, " {}.", what.join(", "));
    }
    let _ = write!(tip, " {} free of {total}.", row.free);
    match speeds {
        Some((0, 0)) => tip.push_str(" Idle."),
        Some((read, write)) => {
            let _ = write!(tip, " Read {}, write {}.", rate(read), rate(write));
        }
        None => {}
    }
    match row.health {
        HealthLine::Good | HealthLine::Warn => {
            let _ = write!(tip, " {}.", row.health_tip);
        }
        HealthLine::Missing => tip.push_str(" This drive does not report its health."),
        HealthLine::None => {}
    }
    tip
}

/// One drive's line. `speeds`: whether the drives' speeds are measured.
fn drive_row(
    d: &pulse_readings::Drive,
    info: Option<&pulse_readings::DiskInfo>,
    star: bool,
    charted: bool,
    speeds: bool,
) -> DriveRow {
    use pulse_readings::DriveBus;
    let label = d.label.clone().unwrap_or_default();
    let kind = info.map(drive_kind).unwrap_or_default();
    let model = info.and_then(|i| i.model.clone()).unwrap_or_default();
    let detail = match (kind.is_empty(), model.is_empty()) {
        (false, false) => format!("{kind} \u{b7} {model}"),
        (false, true) => kind.clone(),
        (true, false) => model.clone(),
        (true, true) => "Kind not reported".to_owned(),
    };
    let nvme = info.is_some_and(|i| i.bus == Some(DriveBus::Nvme));
    let report = info.and_then(|i| i.health.as_ref()).filter(|_| nvme);
    let (health, life_frac, life, temp, status) = match report {
        Some(h) => {
            let words = health_words(h);
            (
                if words.is_empty() {
                    HealthLine::Good
                } else {
                    HealthLine::Warn
                },
                (f32::from(h.life_used_pct) / 100.0).min(1.0),
                format!("{}%", h.life_used_pct),
                h.temp_c
                    .map_or_else(String::new, |t| format!("{t} \u{b0}C")),
                if words.is_empty() {
                    "Good".to_owned()
                } else {
                    words
                },
            )
        }
        None if nvme => (
            HealthLine::Missing,
            0.0,
            String::new(),
            String::new(),
            "Health not available".to_owned(),
        ),
        None => (
            HealthLine::None,
            0.0,
            String::new(),
            String::new(),
            String::new(),
        ),
    };
    let free = size(d.free);
    let total = size(d.total);
    let mut said = d.name.clone();
    if !label.is_empty() {
        let _ = write!(said, " {label}");
    }
    let _ = write!(said, ", {detail}. {free} free of {total}.");
    match health {
        HealthLine::Good | HealthLine::Warn => {
            let _ = write!(said, " {life} of its life used");
            if !temp.is_empty() {
                let _ = write!(said, ", {temp}");
            }
            let _ = write!(said, ", {status}.");
        }
        HealthLine::Missing => said.push_str(" Health not available."),
        HealthLine::None => {}
    }
    if star {
        said.push_str(" Shown on the Drives tile.");
    }
    let health_tip = match health {
        HealthLine::Good => health_tip(&life, &temp, ""),
        HealthLine::Warn => health_tip(&life, &temp, &status),
        HealthLine::Missing | HealthLine::None => String::new(),
    };
    let mut row = DriveRow {
        name: d.name.clone(),
        label,
        used_frac: d.used_share().clamp(0.0, 1.0),
        free,
        low: d.free_under(view::DISK_LOW),
        star,
        last: false,
        charted,
        health,
        life_frac,
        life,
        temp,
        status,
        said,
        tip: String::new(),
        health_tip,
    };
    row.tip = drive_tip(
        &row,
        &kind,
        &model,
        &total,
        speeds.then_some((d.read_bps, d.write_bps)),
    );
    row
}

/// Builds the Drives card: `drives` as the tile lists them, their disks from
/// the snapshot's `drive_detail`, and the speed history from the store.
pub fn drives(
    drives: &[pulse_readings::Drive],
    detail: &pulse_readings::DriveDetail,
    store: &Store,
    now: Instant,
    ask: DrivesAsk<'_>,
) -> DrivesCard {
    let shown = stars::shown_drives(drives, ask.stars, ask.system);
    let charted = ask
        .charted
        .and_then(|n| drives.iter().find(|d| d.name.eq_ignore_ascii_case(n)))
        .or(shown.first().copied());
    let plot = if ask.dense { PLOT_STRIP } else { PLOT_DRIVES };
    let t = store.t(now);
    let empty = Series::default();
    let name = charted.map_or("", |d| d.name.as_str());
    let read_s = store.drive_read.get(name).unwrap_or(&empty);
    let write_s = store.drive_write.get(name).unwrap_or(&empty);
    let (rp, wp) = (read_s.points(ask.range, t), write_s.points(ask.range, t));
    let peak = rp.iter().chain(&wp).map(|p| p.mean).fold(0.0, f32::max);
    let (top, scale) = speed_top(peak);
    let chart = chart_of(&rp, ask.range, t, top, None, plot);
    let write_line = chart_of(&wp, ask.range, t, top, None, plot).line;
    let (read, write, speed_note) = match charted {
        Some(d) if detail.speeds => (rate(d.read_bps), rate(d.write_bps), String::new()),
        Some(_) => (
            String::new(),
            String::new(),
            "Speed not measured".to_owned(),
        ),
        None => (String::new(), String::new(), String::new()),
    };
    let rows: Vec<DriveRow> = drives
        .iter()
        .map(|d| {
            let star = drives.len() > 1 && shown.iter().any(|s| std::ptr::eq(*s, d));
            let mut row = drive_row(
                d,
                detail.of(&d.name),
                star,
                drives.len() > 1 && charted.is_some_and(|c| std::ptr::eq(c, d)),
                detail.speeds,
            );
            row.last = star && shown.len() == 1;
            row
        })
        .collect();
    DrivesCard {
        chart,
        write_line,
        scale,
        ago: ask.range.ago().to_owned(),
        chart_name: name.to_owned(),
        read,
        write,
        speed_note,
        count: match drives.len() {
            0 => "No drives".to_owned(),
            1 => "1 drive".to_owned(),
            n => format!("{n} drives"),
        },
        stars: drives.len() > 1,
        list_max: rows
            .iter()
            .take(DRIVE_LINES_SHOWN)
            .map(DriveRow::height)
            .sum::<f32>()
            .max(DRIVE_ROW_H),
        rows,
    }
}

/// The Drives card's links: This PC in Explorer, and the Settings page with
/// the disks and volumes.
pub const THIS_PC: &str = "shell:MyComputerFolder";
pub const DISKS_AND_VOLUMES: &str = "ms-settings:disks-and-volumes";

/// The stress run's disks (`PULSE_STRESS=1`): the longest model names and
/// every kind of health line, so nothing in the Drives card is cut.
pub fn stress_disks(drives: &[pulse_readings::Drive]) -> Vec<pulse_readings::DiskInfo> {
    use pulse_readings::{DiskInfo, DriveBus, NvmeHealth};
    drives
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let warn = NvmeHealth {
                life_used_pct: 255,
                temp_c: Some(-12 + 100 * i16::from(i % 2 == 0)),
                spare_pct: 3,
                spare_threshold_pct: 10,
                critical_warning: 0x1f,
                media_errors: 123_456_789,
            };
            let (bus, ssd, health) = match i % 5 {
                0 => (Some(DriveBus::Nvme), Some(true), Some(warn)),
                1 => (Some(DriveBus::Nvme), Some(true), None),
                2 => (Some(DriveBus::Sata), Some(false), None),
                3 => (Some(DriveBus::Raid), None, None),
                _ => (None, None, None),
            };
            DiskInfo {
                name: d.name.clone(),
                model: (i % 5 != 4).then(|| {
                    "Samsung SSD 990 PRO with Heatsink 4TB NVMe M.2 2280 PCIe 4.0 x4 Rev B".into()
                }),
                bus,
                ssd,
                health,
            }
        })
        .collect()
}

/// The Graphics card's plot: the card's inside width less 48 px for the
/// scale; 56 px tall less the time labels.
pub const PLOT_GPU: Plot = Plot { w: 290.0, h: 40.0 };

/// The most graphics cards that get a line of their own in the chart (the
/// store keeps no more, see [`history::GPU_LINES`]).
pub const GPU_CHART_LINES: usize = history::GPU_LINES;

/// One graphics card's row in the Graphics card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuRow {
    /// The card's place in the reader's list (a hidden card has no row, so
    /// a row's place in the card is not always the card's).
    pub at: usize,
    /// As the driver names it ("AMD Radeon RX 7800 XT").
    pub name: String,
    /// Built into the processor: AMD's library says so (`integrated`).
    pub built_in: bool,
    /// "17%", or "Not reported"; and the leading kind of work ("compute",
    /// "3D"), empty under 1% or without a reading.
    pub busy: String,
    pub work: String,
    /// 0 to 1, for the bar.
    pub frac: f32,
    /// Video memory: "8.3 of 16 GB", or for a card built into the processor
    /// the shared memory it uses ("0.4 GB shared"); `mem_short` is the
    /// compact row's "8.3/16 GB" or "0.4 GB". Empty when unknown.
    pub mem: String,
    pub mem_short: String,
    /// "54 °C" and "Hotspot 69 °C" (the temperature's tip), each empty when
    /// the driver gives none or "Graphics temperature" is off; `no_temp` when
    /// the driver gives no temperature at all (the full card says "Temp not
    /// available"), never while the setting is off.
    pub temp: String,
    pub hotspot: String,
    pub no_temp: bool,
    /// With several cards: one the Graphics tile shows (a filled star), and
    /// the last one it shows (its star cannot be taken away).
    pub star: bool,
    pub last: bool,
}

/// The Graphics card, ready to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphicsCard {
    /// The first card's line with the area under it, and the started notes.
    pub chart: Chart,
    /// The other cards' lines, dashed (path commands, one per card).
    pub more_lines: Vec<String>,
    /// The top of the scale ("25%", "50%" or "100%": the smallest that holds
    /// every line over the range) and the chart's left end ("1 hour ago").
    pub scale: String,
    pub ago: String,
    /// The legend's names, one per line ("RX 7800 XT", "Built-in"); empty
    /// with one card, whose line needs no name.
    pub legend: Vec<String>,
    /// More than one card: each row has a star, and the legend ends in
    /// "on the tile", with ", taking turns" when more than one is starred
    /// (`turns`).
    pub stars: bool,
    pub turns: bool,
    pub rows: Vec<GpuRow>,
}

/// What the Graphics card needs besides the snapshot and the store.
#[derive(Clone, Copy, Debug)]
pub struct GraphicsAsk<'a> {
    pub range: Range,
    /// The compact panel's card (a strip chart).
    pub dense: bool,
    /// The saved stars, as the tile reads them.
    pub stars: &'a [CardChoice],
    /// The cards switched off in Settings: no line, no row.
    pub hidden: &'a [CardChoice],
    /// "Graphics temperature" in Settings: off, no temperature at all.
    pub temp: bool,
}

/// A polyline as dashes, 5 px on and 3 px off along its length (the chart
/// draws no dashed strokes of its own).
fn dashed(pts: &[(f32, f32)], out: &mut String) {
    const ON: f32 = 5.0;
    const OFF: f32 = 3.0;
    // Where along the current dash or gap the walk is, and whether drawing.
    let (mut left, mut on) = (ON, true);
    let mut pen_down = false;
    for w in pts.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let len = (x1 - x0).hypot(y1 - y0);
        let mut at = 0.0;
        while at < len {
            let step = left.min(len - at);
            let p = |d: f32| (x0 + (x1 - x0) * d / len, y0 + (y1 - y0) * d / len);
            if on {
                if !pen_down {
                    let (px, py) = p(at);
                    let _ = write!(out, "M{px:.1} {py:.1} ");
                    pen_down = true;
                }
                let (px, py) = p(at + step);
                let _ = write!(out, "L{px:.1} {py:.1} ");
            }
            at += step;
            left -= step;
            if left <= 1e-3 {
                on = !on;
                left = if on { ON } else { OFF };
                pen_down = false;
            }
        }
    }
}

/// The kind of work leading on a card, for its row: as on the tile, but
/// drawing says "3D" too (the row has the room).
fn gpu_work(g: &pulse_readings::Gpu) -> &'static str {
    use pulse_readings::GpuEngine;
    if g.busy_pct.is_none_or(|b| b.round() < 1.0) {
        return "";
    }
    match g.lead {
        None => "",
        Some(GpuEngine::ThreeD) => "3D",
        Some(GpuEngine::Compute) => "compute",
        Some(GpuEngine::Copy) => "copying",
        Some(GpuEngine::VideoDecode | GpuEngine::VideoEncode | GpuEngine::Video) => "video",
        Some(GpuEngine::Other) => "other",
    }
}

/// Builds the Graphics card from the newest reading and the store: one line
/// per card in one chart, and one row per card with only what the PC reads.
#[allow(clippy::cast_precision_loss)]
pub fn graphics(
    snap: &Snapshot,
    store: &Store,
    now: Instant,
    ask: GraphicsAsk<'_>,
) -> GraphicsCard {
    let plot = if ask.dense { PLOT_STRIP } else { PLOT_GPU };
    let t = store.t(now);
    // Only the cards Settings shows, in the reader's order, each with its
    // place in the full list (stars and history go by that place).
    let visible = stars::visible_cards(&snap.gpus, ask.hidden);
    let charted: Vec<usize> = visible.iter().copied().take(GPU_CHART_LINES).collect();
    let cards: Vec<&pulse_readings::Gpu> = charted.iter().map(|&i| &snap.gpus[i]).collect();
    let points: Vec<Vec<Point>> = charted
        .iter()
        .map(|&i| {
            let nth = pulse_readings::gpu_ordinal(&snap.gpus, i);
            store
                .gpus
                .get(&history::gpu_key(&snap.gpus[i].name, nth))
                .map_or_else(Vec::new, |s| s.points(ask.range, t))
        })
        .collect();
    // Round 11's scale is 50%; a line that passes it gets 100% rather than
    // being cut at the top.
    let peak = points.iter().flatten().map(|p| p.mean).fold(0.0, f32::max);
    let max = if peak <= 50.0 { 50.0 } else { 100.0 };
    let chart = chart_of(
        points.first().map_or(&[][..], Vec::as_slice),
        ask.range,
        t,
        max,
        None,
        plot,
    );
    let more_lines = points
        .iter()
        .skip(1)
        .map(|p| {
            let mut s = String::new();
            for piece in pieces(p, ask.range, t, max, plot) {
                dashed(&piece, &mut s);
            }
            s.trim_end().to_owned()
        })
        .collect();
    let detail = |g: &pulse_readings::Gpu| pulse_readings::gpu_detail(&snap.gpu_detail, g.luid);
    let built_in = |g: &pulse_readings::Gpu| detail(g).is_some_and(|d| d.integrated == Some(true));
    let legend = if cards.len() > 1 {
        cards
            .iter()
            .map(|g| view::card_title(g, &snap.gpu_detail))
            .collect()
    } else {
        Vec::new()
    };
    let many = visible.len() > 1;
    let shown = stars::shown_cards(&snap.gpus, ask.stars, ask.hidden);
    let rows = visible
        .iter()
        .map(|&at| {
            let g = &snap.gpus[at];
            let star = many && shown.iter().any(|s| std::ptr::eq(*s, g));
            let d = detail(g);
            let built = built_in(g);
            let shared = d.and_then(|d| d.shared_used);
            let (mem, mem_short) = match shared {
                // A built-in card's video memory is the system memory it shares.
                Some(s) if built => {
                    let v = format!("{:.1} GB", s as f64 / GB);
                    (format!("{v} shared"), v)
                }
                _ => {
                    let long = view::video_memory(g.mem_used, g.mem_total);
                    let short = long.replacen(" of ", "/", 1).replace(" used", "");
                    (long, short)
                }
            };
            let deg = |c: Option<f32>| match c {
                Some(c) if ask.temp => format!("{c:.0} \u{b0}C"),
                _ => String::new(),
            };
            GpuRow {
                at,
                name: if g.name.is_empty() {
                    "Graphics card".to_owned()
                } else {
                    g.name.clone()
                },
                built_in: built,
                busy: g.busy_pct.map_or_else(
                    || "Not reported".to_owned(),
                    |b| format!("{}%", view::round_half_up(f64::from(b))),
                ),
                work: gpu_work(g).to_owned(),
                frac: g.busy_pct.map_or(0.0, |b| (b / 100.0).clamp(0.0, 1.0)),
                mem,
                mem_short,
                temp: deg(d.and_then(|d| d.temp_c)),
                // Round 11 has no hotspot on the line; it is the temperature's tip.
                hotspot: d
                    .and_then(|d| d.hotspot_c)
                    .filter(|_| ask.temp)
                    .map_or_else(String::new, |h| format!("Hotspot {h:.0} \u{b0}C")),
                no_temp: ask.temp && d.and_then(|d| d.temp_c).is_none(),
                star,
                last: star && shown.len() == 1,
            }
        })
        .collect();
    GraphicsCard {
        chart,
        more_lines,
        scale: format!("{max:.0}%"),
        ago: ask.range.ago().to_owned(),
        legend,
        stars: many,
        turns: many && shown.len() > 1,
        rows,
    }
}

/// Windows' Graphics settings page (per-app graphics preferences), the
/// Graphics card's first link; Task Manager is its second.
pub const GRAPHICS_SETTINGS: &str = "ms-settings:display-advancedgraphics";

/// The Network card's plot: 8 px shorter than the others (the adapters need
/// the room), and 20 px narrower so the scale's widest label ("500 KB/s")
/// fits at its right.
pub const PLOT_NET: Plot = Plot { w: 280.0, h: 54.0 };

/// The Network card, ready to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetworkCard {
    /// Download speed over the range: the line and the area under it.
    pub chart: Chart,
    /// Upload speed over the range, on the same scale: a line only.
    pub up_line: String,
    /// The top of the scale ("2 MB/s") and the chart's left end.
    pub scale: String,
    pub ago: String,
    /// Every Ethernet and Wi-Fi adapter, in the order Windows lists them.
    pub adapters: Vec<AdapterRow>,
    /// Said in place of the adapters when there are none ("No Ethernet or
    /// Wi-Fi adapter found"); empty otherwise.
    pub none: String,
}

/// One adapter's line in the Network card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AdapterRow {
    /// The connection's name in Windows ("Ethernet", "Wi-Fi").
    pub name: String,
    /// After the name, muted (full card only): the model, then the Wi-Fi
    /// signal or that it is not connected ("Intel Wi-Fi 6E AX211 160MHz ·
    /// strong signal"). May be empty.
    pub model: String,
    pub wifi: bool,
    pub connected: bool,
    /// Wi-Fi's lit arcs, 0 to 3: the signal as Windows draws it. 3 for a
    /// connected Wi-Fi whose signal Windows did not give (it is connected, the
    /// icon claims nothing more); 0 while not connected.
    pub bars: i32,
    /// "1.6 MB/s" and "190 KB/s"; "0 MB/s" and "0 KB/s" while not connected.
    pub down: String,
    pub up: String,
    /// The whole line for assistive technology.
    pub label: String,
    /// The line's tip: "Wi-Fi: Intel Wi-Fi 6E AX211 160MHz · strong signal";
    /// empty without a model.
    pub tip: String,
}

/// What the Network card needs besides the snapshot and the store.
#[derive(Clone, Copy, Debug)]
pub struct NetworkAsk {
    pub range: Range,
    /// The compact panel's card (a strip chart).
    pub dense: bool,
    /// Whether the reading listed the adapters (it does only while the panel
    /// is shown): right after the panel opens the newest reading may be a
    /// hidden one, which says nothing about them.
    pub listed: bool,
}

const KB_IN_MB: f32 = 1.0 / 1024.0;

/// The top of the network chart's scale, in MB/s: the first step of 100,
/// 200, 500 KB/s, 1, 2, 5, 10, 20, 50 MB/s and so on at or above `peak`.
fn net_scale(peak: f32) -> f32 {
    let mut base = 100.0 * KB_IN_MB;
    loop {
        for m in [1.0, 2.0, 5.0] {
            let step = base * m;
            if peak <= step || step >= 1_048_576.0 {
                return step;
            }
        }
        // 100 KB/s times ten is 1000 KB/s; from there the steps are whole MB.
        base = if base < 1.0 { 1.0 } else { base * 10.0 };
    }
}

/// "500 KB/s", "2 MB/s", "1 GB/s" for a scale step in MB/s.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn net_scale_label(mb: f32) -> String {
    if mb < 1.0 {
        format!("{} KB/s", (mb * 1024.0).round() as u32)
    } else if mb >= 1024.0 {
        format!("{} GB/s", (mb / 1024.0).round() as u32)
    } else {
        format!("{} MB/s", mb.round() as u32)
    }
}

/// "Intel(R) Wi-Fi 6E AX211 160MHz" without the "(R)" and "(TM)" marks.
fn clean_model(model: &str) -> String {
    model
        .replace("(TM)", "")
        .replace("(tm)", "")
        .replace("(R)", "")
        .replace("(r)", "")
        .replace(['\u{2122}', '\u{ae}'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The Wi-Fi signal in words, from Windows' 0 to 100 quality, and the arcs
/// it lights: 67 and up strong (3), 34 and up fair (2), below weak (1).
fn signal_words(pct: u8) -> (&'static str, i32) {
    match pct {
        67.. => ("strong signal", 3),
        34..=66 => ("fair signal", 2),
        _ => ("weak signal", 1),
    }
}

fn adapter_row(a: &pulse_readings::NetAdapter) -> AdapterRow {
    use pulse_readings::NetKind;
    let wifi = a.kind == NetKind::WiFi;
    let mut model = clean_model(&a.model);
    let mut bars = 0;
    // After the model, as round 11: the Wi-Fi signal in words (only when
    // Windows gave it; nothing is guessed), or that it is not connected.
    let mut state = "";
    if wifi && a.connected {
        bars = 3;
        if let Some(pct) = a.signal_pct() {
            let (words, n) = signal_words(pct);
            bars = n;
            state = words;
        }
    } else if !a.connected {
        state = "not connected";
    }
    if !state.is_empty() {
        if !model.is_empty() {
            model.push_str(" \u{b7} ");
        }
        model.push_str(state);
    }
    // An adapter that is not connected moves nothing: round 11 shows zeros.
    let (down, up) = if a.connected {
        (
            format!("{}/s", view::format_bytes(a.down_bps)),
            format!("{}/s", view::format_bytes(a.up_bps)),
        )
    } else {
        ("0 MB/s".to_owned(), "0 KB/s".to_owned())
    };
    let tip = if model.is_empty() {
        String::new()
    } else {
        format!("{}: {model}", a.name)
    };
    let mut label = a.name.clone();
    if !model.is_empty() {
        let _ = write!(label, ": {model}");
    }
    if a.connected {
        let _ = write!(label, ", down {down}, up {up}");
    }
    AdapterRow {
        name: a.name.clone(),
        model,
        wifi,
        connected: a.connected,
        bars,
        down,
        up,
        label,
        tip,
    }
}

/// Builds the Network card from the newest reading and the store.
pub fn network(snap: &Snapshot, store: &Store, now: Instant, ask: NetworkAsk) -> NetworkCard {
    let plot = if ask.dense { PLOT_STRIP } else { PLOT_NET };
    let t = store.t(now);
    // The scale fits the busier direction over the range (the drawn means),
    // so a quiet hour is not a flat line at the bottom.
    let peak = [&store.net_down, &store.net_up]
        .into_iter()
        .flat_map(|s| s.points(ask.range, t))
        .map(|p| p.mean)
        .fold(0.0, f32::max);
    let max = net_scale(peak);
    let chart = chart(&store.net_down, ask.range, t, max, None, plot);
    let up_line = self::chart(&store.net_up, ask.range, t, max, None, plot).line;
    let adapters: Vec<AdapterRow> = snap.net_detail.adapters.iter().map(adapter_row).collect();
    let none = match (adapters.is_empty(), ask.listed) {
        (false, _) => String::new(),
        (true, true) => "No Ethernet or Wi-Fi adapter found".to_owned(),
        (true, false) => "Reading the adapters".to_owned(),
    };
    NetworkCard {
        chart,
        up_line,
        scale: net_scale_label(max),
        ago: ask.range.ago().to_owned(),
        adapters,
        none,
    }
}

/// The Network tile's icon: the connection in use (see
/// [`pulse_readings::NetDetail::in_use`]) as the panel's `net-icon` (0 none,
/// 1 Ethernet, 2 Wi-Fi) and its lit arcs, with the words a screen reader
/// says. `None` when the reading did not list the adapters: the tile keeps
/// what it showed.
pub fn tile_icon(net: &pulse_readings::NetDetail, listed: bool) -> Option<(i32, i32, String)> {
    if !listed {
        return None;
    }
    Some(match net.in_use() {
        None => (0, 0, String::new()),
        Some(a) if a.kind == pulse_readings::NetKind::WiFi => {
            let r = adapter_row(a);
            let words = a
                .signal_pct()
                .map_or(String::new(), |p| format!(", {}", signal_words(p).0));
            (2, r.bars, format!("Wi-Fi{words}"))
        }
        Some(_) => (1, 0, "Ethernet".to_owned()),
    })
}

/// The Network card's link: Windows' Settings page "Network & internet".
pub const NETWORK_SETTINGS: &str = "ms-settings:network";

/// Task Manager, the Memory and Processor cards' link. Windows cannot open
/// it on a chosen page; Ctrl+Shift+Esc is its own shortcut.
pub const TASK_MANAGER: &str = "taskmgr.exe";

/// Pulse on GitHub, the link at the bottom of Settings (round 8).
pub const GITHUB: &str = "https://github.com/n8watkins/pulse";

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_readings::{AppTotal, MemDetail};
    use std::time::Duration;

    fn snap(used_gb: u64) -> Snapshot {
        Snapshot {
            mem_used: used_gb << 30,
            mem_total: 32 << 30,
            mem: MemDetail {
                available: (32 - used_gb) << 30,
                free: Some(1 << 30),
                committed: Some(30 << 30),
                commit_limit: Some(47 << 30),
                compressed: Some(1600 << 20),
                compressed_holds: Some(5300 << 20),
                processes: Some(312),
                threads: Some(4870),
            },
            ..Snapshot::default()
        }
    }

    const ASK: MemoryAsk = MemoryAsk {
        range: Range::Hour1,
        dense: false,
        alert_level: Some(90),
    };

    #[test]
    fn a_full_hour_draws_edge_to_edge_inside_the_plot() {
        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..=1_800u64 {
            store.push(&snap(20), start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(3_600);
        let c = memory(&snap(20), &store, now, ASK);
        assert_eq!(c.chart.empty, 0.0);
        assert!(c.chart.started.is_empty());
        assert!(c.chart.line.starts_with('M') && c.chart.line.matches('M').count() == 1);
        let nums: Vec<f32> = c
            .chart
            .line
            .split(['M', 'L', ' '])
            .filter_map(|s| s.parse().ok())
            .collect();
        let xs: Vec<f32> = nums.iter().step_by(2).copied().collect();
        let ys: Vec<f32> = nums.iter().skip(1).step_by(2).copied().collect();
        assert!(xs.iter().all(|&x| (0.0..=PLOT_FULL.w).contains(&x)));
        assert!(*xs.first().unwrap() < 15.0 && *xs.last().unwrap() > PLOT_FULL.w - 1.0);
        // 20 of 32 GB: 62 - 2 - 0.625 * 57 = 24.4 px from the top.
        assert!(ys.iter().all(|&y| (y - 24.4).abs() < 0.11), "{ys:?}");
        assert!(c.chart.fill.ends_with('Z'));
        // The alert at 90%: dashes across the plot.
        assert!(c.chart.dash.starts_with("M0.0 8.7 L3.0 8.7"));
        assert_eq!((c.scale.as_str(), c.alert.as_str()), ("32 GB", "90%"));
        assert_eq!(c.ago, "1 hour ago");
    }

    #[test]
    fn a_young_pulse_says_so_and_draws_only_the_right_part() {
        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..=360u64 {
            store.push(&snap(10), start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(720);
        let c = memory(&snap(10), &store, now, ASK);
        assert!((c.chart.empty - 0.8).abs() < 1e-4, "{}", c.chart.empty);
        assert_eq!(c.chart.started, "Pulse started 12 min ago");
        assert_eq!(c.chart.started2, "the rest fills in as it runs");
        let first_x: f32 = c.chart.line[1..]
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(first_x >= PLOT_FULL.w * 0.8 - 0.1, "{first_x}");
        // 3 min is full after 12 minutes.
        let c3 = memory(
            &snap(10),
            &store,
            now,
            MemoryAsk {
                range: Range::Min3,
                ..ASK
            },
        );
        assert_eq!(c3.chart.empty, 0.0);
        assert!(c3.chart.started.is_empty());
    }

    #[test]
    fn a_gap_breaks_the_line() {
        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..100u64 {
            store.push(&snap(8), start + Duration::from_secs(i * 5));
        }
        // The PC slept 20 minutes.
        for i in 0..100u64 {
            store.push(&snap(9), start + Duration::from_secs(1_700 + i * 5));
        }
        let now = start + Duration::from_secs(2_200);
        let c = memory(&snap(9), &store, now, ASK);
        assert_eq!(c.chart.line.matches('M').count(), 2);
        assert_eq!(c.chart.fill.matches('Z').count(), 2);
    }

    #[test]
    fn the_parts_of_memory_and_the_note() {
        let store = Store::new(Instant::now());
        let c = memory(&snap(28), &store, Instant::now(), ASK);
        assert_eq!(c.in_use, "28.0 GB");
        // Available 4 GB of which 1 GB free: 3 GB cache.
        assert_eq!((c.cache.as_str(), c.free.as_str()), ("3.0", "1.0"));
        assert!(c.avail.is_empty());
        assert!((c.used_frac - 0.875).abs() < 1e-6);
        assert!((c.cache_frac - 3.0 / 32.0).abs() < 1e-6);
        // The compression store: a share of RAM inside in use (hatched), and
        // round 11's line.
        assert!((c.comp_frac - 1600.0 / 1024.0 / 32.0).abs() < 1e-6);
        assert_eq!(c.note, "Compressed 1.6 GB, holding 5.2 GB of app memory");
        assert_eq!(c.counts, "312 processes \u{b7} 4,870 threads");
        assert_eq!(c.more_label, "apps in and out of RAM, processes");
        let dense = memory(
            &snap(28),
            &store,
            Instant::now(),
            MemoryAsk { dense: true, ..ASK },
        );
        assert_eq!(dense.more_label, "apps in and out of RAM");
        // Without the held figure, the store's size alone.
        let mut s = snap(28);
        s.mem.compressed_holds = None;
        let c = memory(&s, &store, Instant::now(), ASK);
        assert_eq!(c.note, "Compressed 1.6 GB");
    }

    #[test]
    fn each_app_says_how_much_of_it_is_not_in_ram() {
        let mut s = snap(20);
        let row = |exe: &str, out: u64| pulse_readings::AppRow {
            name: exe.into(),
            exe: exe.into(),
            processes: 1,
            mem_bytes: 1 << 30,
            out_bytes: out,
            cpu_pct: 0.0,
            path: None,
        };
        s.apps = vec![row("chrome.exe", 1300 << 20), row("vmmemWSL", 0)];
        let c = memory(&s, &Store::new(Instant::now()), Instant::now(), ASK);
        assert_eq!(c.out, ["1.3 GB", "-"]);
        assert_eq!(c.apps.len(), c.out.len());
    }

    #[test]
    fn what_cannot_be_read_is_left_out() {
        let mut s = snap(28);
        s.mem = MemDetail {
            available: 4 << 30,
            ..MemDetail::default()
        };
        let c = memory(&s, &Store::new(Instant::now()), Instant::now(), ASK);
        assert!(c.cache.is_empty() && c.free.is_empty());
        assert_eq!(c.avail, "Available 4.0 GB");
        assert_eq!(c.cache_frac, 0.0);
        assert!(c.note.is_empty() && c.counts.is_empty());
        let off = memory(
            &s,
            &Store::new(Instant::now()),
            Instant::now(),
            MemoryAsk {
                alert_level: None,
                ..ASK
            },
        );
        assert!(off.chart.dash.is_empty() && off.alert.is_empty());
    }

    #[test]
    fn growth_lines() {
        let start = Instant::now();
        let mut store = Store::new(start);
        let s = snap(20);
        let c = memory(&s, &store, start, ASK);
        // Just after the start, round 11's words: nothing has grown since.
        assert_eq!(c.grew_head, "Grew most since Pulse started");
        assert_eq!(
            c.grew_note,
            "No app grew by more than 100 MB since Pulse started."
        );
        let total = |mb: u64| {
            vec![AppTotal {
                exe: "chrome.exe".into(),
                name: "chrome".into(),
                mem_bytes: mb << 20,
            }]
        };
        for m in 0..5u64 {
            store.apps.push(m as f64 * 60.0, &total(1000));
        }
        let c = memory(&s, &store, start, ASK);
        assert_eq!(
            c.grew_note,
            "No app grew by more than 100 MB since Pulse started."
        );
        for m in 5..=61u64 {
            store
                .apps
                .push(m as f64 * 60.0, &total(1000 + (m - 4) * 40));
        }
        let mut s2 = s.clone();
        s2.apps = vec![pulse_readings::AppRow {
            name: "Google Chrome".into(),
            exe: "chrome.exe".into(),
            mem_bytes: 3 << 30,
            processes: 24,
            ..Default::default()
        }];
        let c = memory(&s2, &store, start, ASK);
        assert_eq!(c.grew_head, "Grew most, last hour");
        assert!(c.grew_note.is_empty());
        assert_eq!(c.grew_name, "Google Chrome");
        assert_eq!(c.grew_val, "+2.2 GB");
        assert_eq!(c.grew_when, "in 57 min");
        // Under 1 GB it reads in MB, as everywhere else in the panel.
        let mut small = Store::new(start);
        small.apps.push(0.0, &total(1000));
        small.apps.push(60.0, &total(1150));
        assert_eq!(memory(&s2, &small, start, ASK).grew_val, "+150 MB");
        // One grower: no runner-up line.
        assert_eq!((c.grew2_name.as_str(), c.grew2_val.as_str()), ("", ""));
        // A second program past the floor is the runner-up, under More.
        let two = |a: u64, b: u64| {
            vec![
                AppTotal {
                    exe: "chrome.exe".into(),
                    name: "chrome".into(),
                    mem_bytes: a << 20,
                },
                AppTotal {
                    exe: "code.exe".into(),
                    name: "Visual Studio Code".into(),
                    mem_bytes: b << 20,
                },
            ]
        };
        let mut both = Store::new(start);
        both.apps.push(0.0, &two(1000, 800));
        both.apps.push(600.0, &two(2000, 1200));
        let c = memory(&s2, &both, start, ASK);
        assert_eq!(c.grew_name, "Google Chrome");
        assert_eq!(
            (
                c.grew2_name.as_str(),
                c.grew2_val.as_str(),
                c.grew2_when.as_str()
            ),
            ("Visual Studio Code", "+400 MB", "in 10 min")
        );
        let c = memory(&s2, &small, start, ASK);
        assert_eq!(c.apps.len(), 1);
        assert_eq!(c.apps[0].value, "3.0 GB");
    }

    fn cpu_snap(pct: f32) -> Snapshot {
        let mut s = snap(20);
        s.cpu_pct = pct;
        s.cores = 4;
        s.cpu = pulse_readings::CpuDetail {
            per_core: vec![10.0, 71.4, 0.0, 120.0],
            name: Some("AMD Ryzen 7 5800X 8-Core Processor".into()),
            physical: Some(2),
            speed_mhz: Some(4_215),
            base_mhz: Some(3_800),
        };
        s
    }

    const CPU_ASK: ProcessorAsk = ProcessorAsk {
        range: Range::Hour1,
        dense: false,
    };

    #[test]
    fn the_processor_chart_is_scaled_to_100_percent_with_no_alert_line() {
        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..=1_800u64 {
            store.push(&cpu_snap(50.0), start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(3_600);
        let c = processor(&cpu_snap(50.0), &store, now, CPU_ASK);
        assert_eq!(c.chart.empty, 0.0);
        assert!(c.chart.dash.is_empty());
        let ys: Vec<f32> = c
            .chart
            .line
            .split(['M', 'L', ' '])
            .filter_map(|s| s.parse().ok())
            .skip(1)
            .step_by(2)
            .collect();
        // 50%: 62 - 2 - 0.5 * 57 = 31.5 px from the top.
        assert!(ys.iter().all(|&y| (y - 31.5).abs() < 0.11), "{ys:?}");
        assert_eq!((c.scale.as_str(), c.ago.as_str()), ("100%", "1 hour ago"));
        // The compact strip: the whole width, 34 px tall.
        let d = processor(
            &cpu_snap(50.0),
            &store,
            now,
            ProcessorAsk {
                dense: true,
                ..CPU_ASK
            },
        );
        assert!(d.chart.line.contains(&format!("{:.1}", PLOT_STRIP.w)));
    }

    #[test]
    fn the_processor_figures_and_words() {
        let c = processor(
            &cpu_snap(30.0),
            &Store::new(Instant::now()),
            Instant::now(),
            CPU_ASK,
        );
        assert_eq!(c.cores, vec![0.1, 0.714, 0.0, 1.0]);
        assert_eq!(
            c.cores_label,
            "Each core: 4 logical processors, the busiest at 100%"
        );
        assert_eq!(c.counts, "312 \u{b7} 4,870");
        assert_eq!(c.model, "AMD Ryzen 7 5800X 8-Core Processor");
        assert_eq!(c.layout, "2 cores \u{b7} 4 logical processors");
        assert_eq!(c.speed, "Speed 4.2 GHz \u{b7} base 3.8 GHz");
        assert_eq!(c.more_label, "apps by processor, model and speed");
        let d = processor(
            &cpu_snap(30.0),
            &Store::new(Instant::now()),
            Instant::now(),
            ProcessorAsk {
                dense: true,
                ..CPU_ASK
            },
        );
        assert_eq!(d.counts, "312 processes \u{b7} 4,870 threads");
        assert_eq!(d.more_label, "apps by processor, speed");
    }

    #[test]
    fn what_windows_did_not_give_is_left_out_of_the_processor_card() {
        let mut s = cpu_snap(30.0);
        s.cpu = pulse_readings::CpuDetail::default();
        s.mem.processes = None;
        let c = processor(&s, &Store::new(Instant::now()), Instant::now(), CPU_ASK);
        assert!(c.model.is_empty() && c.speed.is_empty() && c.counts.is_empty());
        assert_eq!(c.layout, "4 logical processors");
        // Before the second reading: the bars keep their place, empty.
        assert_eq!(c.cores, vec![0.0; 4]);
        assert_eq!(c.cores_label, "Each core: reading");
        // Past one processor group: no bars at all.
        s.cores = 128;
        let big = processor(&s, &Store::new(Instant::now()), Instant::now(), CPU_ASK);
        assert!(big.cores.is_empty() && big.cores_label.is_empty());
        // Only the base speed, or only the speed now.
        s.cpu.base_mhz = Some(3_800);
        assert_eq!(
            processor(&s, &Store::new(Instant::now()), Instant::now(), CPU_ASK).speed,
            "Base speed 3.8 GHz"
        );
        s.cpu = pulse_readings::CpuDetail {
            speed_mhz: Some(980),
            physical: Some(1),
            ..Default::default()
        };
        s.cores = 1;
        let one = processor(&s, &Store::new(Instant::now()), Instant::now(), CPU_ASK);
        assert_eq!(one.speed, "Speed 1.0 GHz");
        assert_eq!(one.layout, "1 core \u{b7} 1 logical processor");
    }

    #[test]
    fn the_processor_apps_are_ranked_by_processor() {
        let mut s = cpu_snap(30.0);
        let row = |name: &str, cpu: f32| pulse_readings::AppRow {
            name: name.into(),
            exe: format!("{name}.exe"),
            cpu_pct: cpu,
            processes: 1,
            ..Default::default()
        };
        s.apps_by_cpu = vec![row("obs", 12.5), row("chrome", 3.0)];
        let c = processor(&s, &Store::new(Instant::now()), Instant::now(), CPU_ASK);
        assert_eq!(c.apps.len(), 2);
        assert_eq!(c.apps[0].name, "obs");
        assert!((c.apps[0].frac - 1.0).abs() < 1e-6);
        assert!(c.apps[1].frac < c.apps[0].frac);
        assert!(c.apps[0].value.ends_with('%'), "{}", c.apps[0].value);
    }

    fn drive(
        name: &str,
        label: Option<&str>,
        free_gb: u64,
        total_gb: u64,
    ) -> pulse_readings::Drive {
        pulse_readings::Drive {
            name: name.into(),
            label: label.map(Into::into),
            free: free_gb << 30,
            total: total_gb << 30,
            read_bps: 3 << 20,
            write_bps: 1 << 20,
        }
    }

    fn disk(
        name: &str,
        bus: pulse_readings::DriveBus,
        ssd: Option<bool>,
    ) -> pulse_readings::DiskInfo {
        pulse_readings::DiskInfo {
            name: name.into(),
            model: Some(format!("Model {name}")),
            bus: Some(bus),
            ssd,
            health: None,
        }
    }

    fn health(life: u8, temp: Option<i16>) -> pulse_readings::NvmeHealth {
        pulse_readings::NvmeHealth {
            life_used_pct: life,
            temp_c: temp,
            spare_pct: 100,
            spare_threshold_pct: 10,
            critical_warning: 0,
            media_errors: 0,
        }
    }

    const DRV_ASK: DrivesAsk<'static> = DrivesAsk {
        range: Range::Hour1,
        dense: false,
        charted: None,
        stars: &[],
        system: Some("C:"),
    };

    fn two_drives() -> (Vec<pulse_readings::Drive>, pulse_readings::DriveDetail) {
        use pulse_readings::DriveBus;
        let list = vec![
            drive("C:", Some("Windows"), 296, 931),
            drive("D:", None, 38, 931),
        ];
        let mut c = disk("C:", DriveBus::Nvme, Some(true));
        c.health = Some(health(6, Some(38)));
        let detail = pulse_readings::DriveDetail {
            speeds: true,
            drives: vec![c, disk("D:", DriveBus::Sata, Some(true))],
        };
        (list, detail)
    }

    #[test]
    fn the_drives_card_lists_every_drive_with_what_it_is() {
        let (list, detail) = two_drives();
        let c = drives(
            &list,
            &detail,
            &Store::new(Instant::now()),
            Instant::now(),
            DRV_ASK,
        );
        assert_eq!(c.count, "2 drives");
        assert!(c.stars);
        assert_eq!(c.chart_name, "C:");
        assert_eq!(
            (c.read.as_str(), c.write.as_str()),
            ("3.0 MB/s", "1.0 MB/s")
        );
        assert!(c.speed_note.is_empty());
        let (a, b) = (&c.rows[0], &c.rows[1]);
        assert_eq!((a.name.as_str(), a.label.as_str()), ("C:", "Windows"));
        assert!(a.star && a.charted && !b.star && !b.charted);
        // C: is the only one on the tile: its star cannot be taken away.
        assert!(a.last && !b.last);
        assert_eq!(a.free, "296 GB");
        assert!((a.used_frac - 635.0 / 931.0).abs() < 1e-4);
        assert!(!a.low && b.low, "38 of 931 GB is under 5% free");
        assert_eq!(a.health, HealthLine::Good);
        assert_eq!(
            (a.life.as_str(), a.temp.as_str(), a.status.as_str()),
            ("6%", "38 \u{b0}C", "Good")
        );
        assert!((a.life_frac - 0.06).abs() < 1e-6);
        assert_eq!(
            a.said,
            "C: Windows, NVMe SSD \u{b7} Model C:. 296 GB free of 931 GB. 6% of its life used, \
             38 \u{b0}C, Good. Shown on the Drives tile."
        );
        // The line's tip holds what round 10's More row did (kind, model,
        // size), the speeds and the health; the health line's tip the
        // health alone, in round 11's words.
        assert_eq!(
            a.tip,
            "C: Windows, NVMe SSD, Model C:. 296 GB free of 931 GB. Read 3.0 MB/s, write \
             1.0 MB/s. Reported by the drive: 6% of its life used, 38 \u{b0}C, no warnings."
        );
        assert_eq!(
            a.health_tip,
            "Reported by the drive: 6% of its life used, 38 \u{b0}C, no warnings"
        );
        // SATA: no health line at all, and no label: the kind follows the letter.
        assert_eq!(b.health, HealthLine::None);
        assert!(b.status.is_empty() && b.life.is_empty() && b.health_tip.is_empty());
        assert_eq!(
            b.tip,
            "D: SATA SSD, Model D:. 38.0 GB free of 931 GB. Read 3.0 MB/s, write 1.0 MB/s."
        );
    }

    #[test]
    fn a_drive_tip_says_idle_and_leaves_out_what_is_not_known() {
        let (mut list, mut detail) = two_drives();
        list[1].read_bps = 0;
        list[1].write_bps = 0;
        let store = Store::new(Instant::now());
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        assert_eq!(
            c.rows[1].tip,
            "D: SATA SSD, Model D:. 38.0 GB free of 931 GB. Idle."
        );
        // Speeds not measured, kind and model unknown: only what is known.
        detail.speeds = false;
        detail.drives.clear();
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        assert_eq!(c.rows[0].tip, "C: Windows. 296 GB free of 931 GB.");
        assert_eq!(c.rows[1].tip, "D: 38.0 GB free of 931 GB.");
    }

    #[test]
    fn nvme_health_says_good_warns_or_is_not_available() {
        use pulse_readings::DriveBus;
        let (list, mut detail) = two_drives();
        let h = detail.drives[0].health.as_mut().unwrap();
        h.media_errors = 8;
        h.critical_warning = 0x01;
        h.temp_c = None;
        h.life_used_pct = 130;
        let store = Store::new(Instant::now());
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        let a = &c.rows[0];
        assert_eq!(a.health, HealthLine::Warn);
        assert_eq!(a.status, "Spare blocks low, 8 media errors");
        assert_eq!(a.life, "130%");
        assert_eq!(a.life_frac, 1.0);
        assert!(a.temp.is_empty());
        assert_eq!(
            a.health_tip,
            "Reported by the drive: 130% of its life used, Spare blocks low, 8 media errors"
        );
        assert!(a.tip.ends_with(&format!(" {}.", a.health_tip)), "{}", a.tip);
        // NVMe that did not answer.
        detail.drives[0].health = None;
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        assert_eq!(c.rows[0].health, HealthLine::Missing);
        assert_eq!(c.rows[0].status, "Health not available");
        assert!(c.rows[0].health_tip.is_empty());
        assert!(
            c.rows[0]
                .tip
                .ends_with(" This drive does not report its health."),
            "{}",
            c.rows[0].tip
        );
        // A health report on a drive that is not NVMe is never shown.
        detail.drives[1].health = Some(health(10, Some(30)));
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        assert_eq!(c.rows[1].health, HealthLine::None);
        // No detail yet (right after the panel opens): no line, no kind.
        detail.drives.clear();
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        assert!(c.rows.iter().all(|r| r.health == HealthLine::None));
        assert!(c.rows[0].said.contains("Kind not reported"));
        let one = health(1, None);
        assert_eq!(health_words(&one), "");
        let all = pulse_readings::NvmeHealth {
            critical_warning: 0x1f,
            media_errors: 1,
            ..one
        };
        assert_eq!(
            health_words(&all),
            "Read-only, Reliability degraded, Spare blocks low, Backup failed, 1 media error, \
             Temperature warning"
        );
        let kind = |bus, ssd| drive_kind(&disk("X:", bus, ssd));
        assert_eq!(kind(DriveBus::Sata, Some(false)), "Hard disk");
        assert_eq!(kind(DriveBus::Sata, None), "SATA drive");
        assert_eq!(kind(DriveBus::Usb, Some(true)), "USB drive");
        assert_eq!(kind(DriveBus::Card, None), "Memory card");
        assert_eq!(kind(DriveBus::Raid, None), "Storage Spaces or RAID");
        assert_eq!(kind(DriveBus::Virtual, None), "Virtual disk");
        assert_eq!(kind(DriveBus::Other, Some(true)), "SSD");
        assert_eq!(kind(DriveBus::Other, None), "");
    }

    #[test]
    fn unmeasured_speeds_are_not_shown_as_idle() {
        let (list, mut detail) = two_drives();
        detail.speeds = false;
        let c = drives(
            &list,
            &detail,
            &Store::new(Instant::now()),
            Instant::now(),
            DRV_ASK,
        );
        assert!(c.read.is_empty() && c.write.is_empty());
        assert_eq!(c.speed_note, "Speed not measured");
    }

    #[test]
    fn the_chart_follows_the_picked_drive_and_the_tile_otherwise() {
        let (list, detail) = two_drives();
        let start = Instant::now();
        let mut store = Store::new(start);
        let mut s = Snapshot::default();
        s.drive_detail.speeds = true;
        s.drives = list.clone();
        s.drives[1].read_bps = 300 << 20;
        s.drives[1].write_bps = 0;
        for i in 0..=1_800u64 {
            store.push(&s, start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(3_600);
        let c = drives(&list, &detail, &store, now, DRV_ASK);
        // C: reads 3 MB/s: the scale's top is 5 MB/s.
        assert_eq!(c.scale, "5 MB/s");
        assert!(!c.chart.line.is_empty() && !c.write_line.is_empty());
        // D: is the one starred: the tile and the chart show it.
        let starred = ["d:".to_owned()];
        let fav = DrivesAsk {
            stars: &starred,
            ..DRV_ASK
        };
        let c = drives(&list, &detail, &store, now, fav);
        assert_eq!(c.chart_name, "D:");
        assert!(c.rows[1].star && c.rows[1].charted && c.rows[1].last);
        assert_eq!(c.scale, "500 MB/s");
        // A picked drive wins for the chart; the star stays on the tile's.
        let picked = DrivesAsk {
            charted: Some("C:"),
            ..fav
        };
        let c = drives(&list, &detail, &store, now, picked);
        assert_eq!(c.chart_name, "C:");
        assert!(c.rows[0].charted && !c.rows[0].star && c.rows[1].star);
        // Both starred: both stars filled, neither the last; the chart opens
        // on the first starred drive of the list.
        let both = ["D:".to_owned(), "C:".to_owned()];
        let c = drives(
            &list,
            &detail,
            &store,
            now,
            DrivesAsk {
                stars: &both,
                ..DRV_ASK
            },
        );
        assert!(c.rows.iter().all(|r| r.star && !r.last));
        assert_eq!(c.chart_name, "C:");
        // A picked drive that is gone falls back to the tile's.
        let gone = DrivesAsk {
            charted: Some("Q:"),
            ..DRV_ASK
        };
        assert_eq!(drives(&list, &detail, &store, now, gone).chart_name, "C:");
        // A drive with no history yet: no line, the smallest scale.
        let mut more = list.clone();
        more.push(drive("E:", None, 10, 20));
        let new = DrivesAsk {
            charted: Some("E:"),
            ..DRV_ASK
        };
        let c = drives(&more, &detail, &store, now, new);
        assert!(c.chart.line.is_empty() && c.write_line.is_empty());
        assert_eq!(c.scale, "1 MB/s");
    }

    #[test]
    fn one_drive_has_no_stars_and_none_says_so() {
        let (mut list, detail) = two_drives();
        list.truncate(1);
        let store = Store::new(Instant::now());
        let c = drives(&list, &detail, &store, Instant::now(), DRV_ASK);
        assert!(!c.stars && !c.rows[0].star && !c.rows[0].charted);
        assert_eq!(c.count, "1 drive");
        assert!(!c.rows[0].said.contains("tile"));
        let none = drives(&[], &detail, &store, Instant::now(), DRV_ASK);
        assert_eq!(none.count, "No drives");
        assert!(none.rows.is_empty() && none.chart_name.is_empty() && none.read.is_empty());
    }

    #[test]
    fn speed_scale_and_sizes() {
        assert_eq!(speed_top(0.0), (1.0, "1 MB/s".to_owned()));
        assert_eq!(speed_top(1.2).1, "2 MB/s");
        assert_eq!(speed_top(4.9).1, "5 MB/s");
        assert_eq!(speed_top(5.1).1, "10 MB/s");
        assert_eq!(speed_top(480.0).1, "500 MB/s");
        assert_eq!(speed_top(501.0), (1024.0, "1 GB/s".to_owned()));
        assert_eq!(speed_top(1500.0), (2048.0, "2 GB/s".to_owned()));
        assert_eq!(speed_top(6800.0).1, "10 GB/s");
        assert_eq!(size(296 << 30), "296 GB");
        assert_eq!(size(1863 << 30), "1.8 TB");
        assert_eq!(size(1000 << 30), "1.0 TB");
        assert_eq!(size(999 << 30), "999 GB");
        assert_eq!(rate(0), "0 B/s");
    }

    #[test]
    fn the_stress_disks_cover_every_line() {
        let list: Vec<_> = (0..5)
            .map(|i| drive(&format!("{}:", char::from(b'D' + i)), None, 1, 2))
            .collect();
        let d = pulse_readings::DriveDetail {
            speeds: true,
            drives: stress_disks(&list),
        };
        let c = drives(
            &list,
            &d,
            &Store::new(Instant::now()),
            Instant::now(),
            DRV_ASK,
        );
        let kinds: Vec<_> = c.rows.iter().map(|r| r.health).collect();
        assert_eq!(
            kinds,
            [
                HealthLine::Warn,
                HealthLine::Missing,
                HealthLine::None,
                HealthLine::None,
                HealthLine::None
            ]
        );
        assert_eq!(c.rows[0].life, "255%");
        // Five lines, two with a health line: the list's room before it scrolls.
        assert_eq!(c.list_max, 5.0 * 25.0 + 2.0 * 16.0);
        let mut six = list.clone();
        six.push(drive("J:", None, 1, 2));
        let c6 = drives(
            &six,
            &d,
            &Store::new(Instant::now()),
            Instant::now(),
            DRV_ASK,
        );
        assert_eq!(c6.list_max, c.list_max);
        assert!(c.rows[4].said.contains("Kind not reported"));
    }

    fn adapter(name: &str, wifi: bool, connected: bool) -> pulse_readings::NetAdapter {
        pulse_readings::NetAdapter {
            name: name.into(),
            model: if wifi {
                "Intel(R) Wi-Fi 6E AX211 160MHz".into()
            } else {
                "Realtek PCIe 2.5GbE Family Controller".into()
            },
            kind: if wifi {
                pulse_readings::NetKind::WiFi
            } else {
                pulse_readings::NetKind::Ethernet
            },
            connected,
            down_bps: if connected { 1_677_722 } else { 0 },
            up_bps: if connected { 190 * 1024 } else { 0 },
            signal_dbm: (wifi && connected).then_some(-58),
        }
    }

    fn net_snap(adapters: Vec<pulse_readings::NetAdapter>) -> Snapshot {
        let mut s = snap(20);
        s.net_down_bps = 3 << 20;
        s.net_up_bps = 300 << 10;
        s.net_detail.adapters = adapters;
        s
    }

    const NET_ASK: NetworkAsk = NetworkAsk {
        range: Range::Hour1,
        dense: false,
        listed: true,
    };

    #[test]
    fn the_network_scale_steps_up_to_fit_the_busier_direction() {
        let kb = |k: f32| k / 1024.0;
        assert_eq!(net_scale(0.0), kb(100.0));
        assert_eq!(net_scale(kb(150.0)), kb(200.0));
        assert_eq!(net_scale(kb(450.0)), kb(500.0));
        assert_eq!(net_scale(kb(600.0)), 1.0);
        assert_eq!(net_scale(1.7), 2.0);
        assert_eq!(net_scale(3.0), 5.0);
        assert_eq!(net_scale(11.0), 20.0);
        assert_eq!(net_scale(900.0), 1000.0);
        assert_eq!(net_scale_label(kb(100.0)), "100 KB/s");
        assert_eq!(net_scale_label(kb(500.0)), "500 KB/s");
        assert_eq!(net_scale_label(2.0), "2 MB/s");
        assert_eq!(net_scale_label(2048.0), "2 GB/s");

        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..=1_800u64 {
            store.push(&net_snap(Vec::new()), start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(3_600);
        let c = network(&net_snap(Vec::new()), &store, now, NET_ASK);
        // 3 MB/s down: the 5 MB/s step, the line at 3/5 of the plot.
        assert_eq!(c.scale, "5 MB/s");
        assert_eq!(c.ago, "1 hour ago");
        let ys = |path: &str| -> Vec<f32> {
            path.split(['M', 'L', ' '])
                .filter_map(|s| s.parse().ok())
                .skip(1)
                .step_by(2)
                .collect()
        };
        // 54 - 2 - 0.6 * 49 = 22.6 px from the top.
        assert!(ys(&c.chart.line).iter().all(|&y| (y - 22.6).abs() < 0.11));
        // Up, 300 KB/s on the same scale: a line, no area.
        let up = 54.0 - 2.0 - (300.0 / 1024.0 / 5.0) * 49.0;
        assert!(ys(&c.up_line).iter().all(|&y| (y - up).abs() < 0.11));
        assert!(!c.up_line.is_empty() && c.chart.fill.ends_with('Z'));
        // The strip: the compact panel's whole width.
        let d = network(
            &net_snap(Vec::new()),
            &store,
            now,
            NetworkAsk {
                dense: true,
                ..NET_ASK
            },
        );
        assert!(d.chart.line.contains(&format!("{:.1}", PLOT_STRIP.w)));
        assert!(d.up_line.contains(&format!("{:.1}", PLOT_STRIP.w)));
    }

    #[test]
    fn each_adapter_says_what_it_is_and_what_it_moves() {
        let s = net_snap(vec![
            adapter("Ethernet", false, true),
            adapter("Wi-Fi", true, true),
        ]);
        let c = network(&s, &Store::new(Instant::now()), Instant::now(), NET_ASK);
        assert!(c.none.is_empty());
        let [e, w] = &c.adapters[..] else {
            panic!("{:?}", c.adapters)
        };
        assert_eq!(e.name, "Ethernet");
        assert_eq!(e.model, "Realtek PCIe 2.5GbE Family Controller");
        assert!(!e.wifi && e.connected);
        assert_eq!((e.down.as_str(), e.up.as_str()), ("1.6 MB/s", "190 KB/s"));
        assert_eq!(
            e.label,
            "Ethernet: Realtek PCIe 2.5GbE Family Controller, down 1.6 MB/s, up 190 KB/s"
        );
        // One line, name then model; the whole of it in the tip.
        assert_eq!(e.tip, "Ethernet: Realtek PCIe 2.5GbE Family Controller");
        // -58 dBm is 84 in Windows' quality: strong, three arcs; the words
        // after the model, as round 11.
        assert!(w.wifi);
        assert_eq!(w.model, "Intel Wi-Fi 6E AX211 160MHz \u{b7} strong signal");
        assert_eq!(
            w.tip,
            "Wi-Fi: Intel Wi-Fi 6E AX211 160MHz \u{b7} strong signal"
        );
        assert_eq!(w.bars, 3);
    }

    #[test]
    fn the_signal_is_shown_only_when_windows_gave_it() {
        let mut a = adapter("Wi-Fi", true, true);
        for (dbm, words, bars) in [
            (-60, "strong signal", 3),
            (-67, "fair signal", 2),
            (-83, "fair signal", 2),
            (-84, "weak signal", 1),
            (-95, "weak signal", 1),
        ] {
            a.signal_dbm = Some(dbm);
            let r = adapter_row(&a);
            assert!(r.model.ends_with(words), "{dbm}: {}", r.model);
            assert_eq!(r.bars, bars, "{dbm}");
        }
        // Connected, no signal from Windows: no words, the icon claims only
        // that it is connected.
        a.signal_dbm = None;
        let r = adapter_row(&a);
        assert_eq!(r.model, "Intel Wi-Fi 6E AX211 160MHz");
        assert_eq!(r.bars, 3);
        // Not connected: zero speeds and no lit arcs, as round 11, and the
        // line says why.
        let off = adapter_row(&adapter("Wi-Fi", true, false));
        assert_eq!((off.down.as_str(), off.up.as_str()), ("0 MB/s", "0 KB/s"));
        assert_eq!(off.bars, 0);
        assert!(!off.connected);
        assert_eq!(
            off.model,
            "Intel Wi-Fi 6E AX211 160MHz \u{b7} not connected"
        );
        assert_eq!(
            off.label,
            "Wi-Fi: Intel Wi-Fi 6E AX211 160MHz \u{b7} not connected"
        );
        assert_eq!(off.tip, off.label);
        // No model and a signal: the signal alone.
        a.model = String::new();
        a.signal_dbm = Some(-75);
        let bare = adapter_row(&a);
        assert_eq!(bare.model, "fair signal");
        assert_eq!(bare.tip, "Wi-Fi: fair signal");
        // No model at all: no tip (the name says it all).
        a.signal_dbm = None;
        assert!(adapter_row(&a).tip.is_empty());
    }

    #[test]
    fn the_tile_shows_how_the_pc_is_connected() {
        let mut n = pulse_readings::NetDetail {
            adapters: vec![
                adapter("Ethernet", false, true),
                adapter("Wi-Fi", true, true),
            ],
        };
        // Both move the same: Ethernet on a tie.
        assert_eq!(tile_icon(&n, true), Some((1, 0, "Ethernet".to_owned())));
        n.adapters[0].connected = false;
        assert_eq!(
            tile_icon(&n, true),
            Some((2, 3, "Wi-Fi, strong signal".to_owned()))
        );
        n.adapters[1].signal_dbm = None;
        assert_eq!(tile_icon(&n, true), Some((2, 3, "Wi-Fi".to_owned())));
        n.adapters[1].connected = false;
        assert_eq!(tile_icon(&n, true), Some((0, 0, String::new())));
        // A hidden reading: keep what the tile shows.
        assert_eq!(tile_icon(&n, false), None);
    }

    #[test]
    fn no_adapters_says_why() {
        let s = net_snap(Vec::new());
        let store = Store::new(Instant::now());
        let c = network(&s, &store, Instant::now(), NET_ASK);
        assert!(c.adapters.is_empty());
        assert_eq!(c.none, "No Ethernet or Wi-Fi adapter found");
        let hidden = network(
            &s,
            &store,
            Instant::now(),
            NetworkAsk {
                listed: false,
                ..NET_ASK
            },
        );
        assert_eq!(hidden.none, "Reading the adapters");
        // Before any reading: the smallest step, and the chart says so.
        assert_eq!(c.scale, "100 KB/s");
        assert!(c.chart.line.is_empty() && c.up_line.is_empty());
    }

    #[test]
    fn the_compact_panel_keeps_room_for_the_tallest_card() {
        assert_eq!(dense_height_max(), dense_height(Card::Memory));
        assert!(dense_height(Card::Processor) <= dense_height_max());
        assert_eq!(dense_height(Card::Drives), 0.0);
        assert!(dense_height(Card::Graphics) <= dense_height_max());
        assert!(dense_height(Card::Network) <= dense_height_max());
    }

    fn gpu(luid: u64, name: &str, busy: Option<f32>) -> pulse_readings::Gpu {
        pulse_readings::Gpu {
            luid,
            name: name.into(),
            busy_pct: busy,
            lead: busy.map(|_| pulse_readings::GpuEngine::Compute),
            mem_used: Some(8_900 << 20),
            mem_total: Some(16 << 30),
        }
    }

    fn gpu_snap(a: f32, b: f32) -> Snapshot {
        let mut s = snap(20);
        s.gpus = vec![
            gpu(1, "AMD Radeon RX 7800 XT", Some(a)),
            gpu(2, "AMD Radeon(TM) Graphics", Some(b)),
        ];
        s.gpu_detail = vec![
            pulse_readings::GpuDetail {
                luid: 1,
                temp_c: Some(54.0),
                hotspot_c: Some(69.0),
                integrated: Some(false),
                shared_used: Some(310 << 20),
            },
            pulse_readings::GpuDetail {
                luid: 2,
                temp_c: Some(46.0),
                hotspot_c: None,
                integrated: Some(true),
                shared_used: Some(430 << 20),
            },
        ];
        s
    }

    const GPU_ASK: GraphicsAsk<'static> = GraphicsAsk {
        range: Range::Hour1,
        dense: false,
        stars: &[],
        hidden: &[],
        temp: true,
    };

    #[test]
    fn one_chart_with_a_line_per_card_and_a_legend() {
        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..=1_800u64 {
            store.push(&gpu_snap(17.0, 2.0), start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(3_600);
        let c = graphics(&gpu_snap(17.0, 2.0), &store, now, GPU_ASK);
        assert_eq!(c.chart.empty, 0.0);
        assert!(c.chart.fill.ends_with('Z'));
        // The second card is dashed: many short pieces across the plot.
        assert_eq!(c.more_lines.len(), 1);
        assert!(c.more_lines[0].matches('M').count() > 30);
        // Round 11's scale: 50%, where 17% sits a third of the way up.
        assert_eq!(c.scale, "50%");
        let y = plot_y(17.0, 50.0, PLOT_GPU);
        assert!(
            c.chart.line.contains(&format!(" {y:.1}")),
            "{}",
            c.chart.line
        );
        assert_eq!(c.legend, vec!["RX 7800 XT", "Built-in"]);
        assert_eq!(c.ago, "1 hour ago");
        // Up to 50% the scale stays; past it, 100% (a line is never cut).
        let mut busy = Store::new(start);
        for i in 0..=100u64 {
            busy.push(&gpu_snap(50.0, 2.0), start + Duration::from_secs(i * 2));
        }
        let at = start + Duration::from_secs(200);
        assert_eq!(
            graphics(&gpu_snap(50.0, 2.0), &busy, at, GPU_ASK).scale,
            "50%"
        );
        for i in 101..=200u64 {
            busy.push(&gpu_snap(90.0, 2.0), start + Duration::from_secs(i * 2));
        }
        let at = start + Duration::from_secs(400);
        assert_eq!(
            graphics(&gpu_snap(90.0, 2.0), &busy, at, GPU_ASK).scale,
            "100%"
        );
    }

    #[test]
    fn one_card_has_one_line_and_no_legend() {
        let mut s = gpu_snap(17.0, 2.0);
        s.gpus.truncate(1);
        let c = graphics(&s, &Store::new(Instant::now()), Instant::now(), GPU_ASK);
        assert!(c.legend.is_empty() && c.more_lines.is_empty());
        assert_eq!(c.rows.len(), 1);
        // No history yet: nothing drawn, and the chart says Pulse just started.
        assert!(c.chart.line.is_empty());
        assert_eq!(c.chart.started, "Pulse started just now");
    }

    #[test]
    fn the_rows_show_only_what_is_read() {
        let c = graphics(
            &gpu_snap(17.4, 2.0),
            &Store::new(Instant::now()),
            Instant::now(),
            GPU_ASK,
        );
        let (rx, igp) = (&c.rows[0], &c.rows[1]);
        assert_eq!(rx.name, "AMD Radeon RX 7800 XT");
        assert!(!rx.built_in);
        assert_eq!((rx.busy.as_str(), rx.work.as_str()), ("17%", "compute"));
        assert!((rx.frac - 0.174).abs() < 1e-6);
        assert_eq!(rx.mem, "8.7 of 16 GB");
        assert_eq!(rx.mem_short, "8.7/16 GB");
        assert_eq!(rx.temp, "54 \u{b0}C");
        assert_eq!(rx.hotspot, "Hotspot 69 \u{b0}C");
        assert_eq!((rx.at, igp.at), (0, 1));
        // Built in: the shared memory, and no hotspot where none is read.
        assert!(igp.built_in);
        assert_eq!(igp.mem, "0.4 GB shared");
        assert_eq!(igp.mem_short, "0.4 GB");
        assert_eq!(igp.temp, "46 \u{b0}C");
        assert!(igp.hotspot.is_empty());
        // A card the driver tells nothing more about: no temperature, no
        // "built in", no placeholder; no reading of use is "Not reported".
        let mut s = gpu_snap(17.0, 2.0);
        s.gpu_detail.clear();
        s.gpus[1] = gpu(2, "NVIDIA GeForce RTX 4090", None);
        let c = graphics(&s, &Store::new(Instant::now()), Instant::now(), GPU_ASK);
        for r in &c.rows {
            assert!(
                r.temp.is_empty() && r.hotspot.is_empty() && !r.built_in,
                "{r:?}"
            );
            // The full card says "Temp not available" for it.
            assert!(r.no_temp, "{r:?}");
        }
        assert_eq!(c.rows[1].busy, "Not reported");
        assert!(c.rows[1].work.is_empty());
        assert_eq!(c.rows[1].frac, 0.0);
        assert_eq!(c.legend, vec!["RX 7800 XT", "RTX 4090"]);
        // Under 1% the kind of work is not named; drawing is "3D".
        let mut s = gpu_snap(0.4, 2.0);
        s.gpus[1].lead = Some(pulse_readings::GpuEngine::ThreeD);
        let c = graphics(&s, &Store::new(Instant::now()), Instant::now(), GPU_ASK);
        assert!(c.rows[0].work.is_empty());
        assert_eq!(c.rows[1].work, "3D");
    }

    #[test]
    fn each_card_has_a_star_and_the_legend_says_when_the_tile_takes_turns() {
        let s = gpu_snap(17.0, 2.0);
        let now = Instant::now();
        let store = Store::new(now);
        // No star saved: the card with the most video memory is on the tile,
        // alone, so its star cannot be taken away.
        let c = graphics(&s, &store, now, GPU_ASK);
        assert!(c.stars && !c.turns);
        let flags: Vec<(bool, bool)> = c.rows.iter().map(|r| (r.star, r.last)).collect();
        assert_eq!(flags, [(true, true), (false, false)]);
        assert!(c.rows.iter().all(|r| !r.no_temp));
        // Both starred: the tile takes turns, and either star can go.
        let both = [
            CardChoice {
                name: "AMD Radeon(TM) Graphics".into(),
                nth: 0,
            },
            CardChoice {
                name: "AMD Radeon RX 7800 XT".into(),
                nth: 0,
            },
        ];
        let ask = GraphicsAsk {
            stars: &both,
            ..GPU_ASK
        };
        let c = graphics(&s, &store, now, ask);
        assert!(c.stars && c.turns);
        assert!(c.rows.iter().all(|r| r.star && !r.last));
        // One card: no stars at all.
        let mut one = s.clone();
        one.gpus.truncate(1);
        let c = graphics(&one, &store, now, ask);
        assert!(!c.stars && !c.turns);
        assert!(!c.rows[0].star && !c.rows[0].last);
        // A driver that gives no temperature for one card.
        let mut cold = s.clone();
        cold.gpu_detail[1].temp_c = None;
        let c = graphics(&cold, &store, now, GPU_ASK);
        assert!(!c.rows[0].no_temp && c.rows[1].no_temp);
        assert!(c.rows[1].temp.is_empty());
    }

    #[test]
    fn a_card_switched_off_has_no_line_no_row_and_no_star() {
        let s = gpu_snap(17.0, 2.0);
        let start = Instant::now();
        let mut store = Store::new(start);
        for i in 0..=60u64 {
            store.push(&s, start + Duration::from_secs(i * 2));
        }
        let now = start + Duration::from_secs(120);
        let off = [CardChoice {
            name: "AMD Radeon RX 7800 XT".into(),
            nth: 0,
        }];
        let ask = GraphicsAsk {
            hidden: &off,
            ..GPU_ASK
        };
        let c = graphics(&s, &store, now, ask);
        // One card left: one line, no legend, no stars, its row keeps its
        // place in the reader's list for the star and the history.
        assert!(c.more_lines.is_empty() && c.legend.is_empty());
        assert!(!c.stars && !c.turns);
        assert_eq!(c.rows.len(), 1);
        assert_eq!(c.rows[0].name, "AMD Radeon(TM) Graphics");
        assert_eq!(c.rows[0].at, 1);
        // Its own history is charted, not the hidden card's.
        let y = plot_y(2.0, 50.0, PLOT_GPU);
        assert!(
            c.chart.line.contains(&format!(" {y:.1}")),
            "{}",
            c.chart.line
        );
    }

    #[test]
    fn graphics_temperature_off_leaves_out_every_temperature() {
        let ask = GraphicsAsk {
            temp: false,
            ..GPU_ASK
        };
        let mut s = gpu_snap(17.0, 2.0);
        s.gpu_detail[1].temp_c = None;
        let c = graphics(&s, &Store::new(Instant::now()), Instant::now(), ask);
        for r in &c.rows {
            // No figure, no hotspot, and no "Temp not available" either.
            assert!(
                r.temp.is_empty() && r.hotspot.is_empty() && !r.no_temp,
                "{r:?}"
            );
        }
    }

    #[test]
    fn the_compact_bottom_cards_grow_with_what_the_pc_has() {
        // Round 11's normal PC: two cards 158, two NVMe drives 206, two
        // adapters (the app's lines are 19 px, round 11's were taller).
        let h = dense_low_heights(2, &[41.0, 41.0], 2);
        assert_eq!(h, [158.0, 206.0, 132.0]);
        // One card has no legend; a SATA drive has no health line.
        let h = dense_low_heights(1, &[25.0], 1);
        assert_eq!(h, [112.0, 149.0, 107.0]);
        // Past five lines the Drives list scrolls: it stops at five.
        let seven = [41.0; 7];
        assert_eq!(dense_low_heights(1, &seven, 1)[1], 124.0 + 5.0 * 41.0);
        // Nothing at all: a caption in place of the rows.
        assert_eq!(dense_low_heights(0, &[], 0), [106.0, 124.0, 106.0]);
        let nvme = pulse_readings::DiskInfo {
            bus: Some(pulse_readings::DriveBus::Nvme),
            ..pulse_readings::DiskInfo::default()
        };
        assert_eq!(drive_line_h(Some(&nvme)), 41.0);
        assert_eq!(drive_line_h(None), 25.0);
    }

    #[test]
    fn a_dashed_line_is_5_on_and_3_off() {
        let mut s = String::new();
        dashed(&[(0.0, 10.0), (20.0, 10.0)], &mut s);
        assert_eq!(
            s.trim_end(),
            "M0.0 10.0 L5.0 10.0 M8.0 10.0 L13.0 10.0 M16.0 10.0 L20.0 10.0"
        );
        // A dash goes on round a corner.
        let mut s = String::new();
        dashed(&[(0.0, 0.0), (3.0, 0.0), (3.0, 4.0)], &mut s);
        assert_eq!(s.trim_end(), "M0.0 0.0 L3.0 0.0 L3.0 2.0");
    }

    #[test]
    fn words() {
        assert_eq!(since(30.0), "just now");
        assert_eq!(since(720.0), "12 min ago");
        assert_eq!(since(7_200.0), "2 h ago");
        assert_eq!(since(7_500.0), "2 h 5 min ago");
        assert_eq!(within(2_400), "in 40 min");
        assert_eq!(within(3_600), "in 1 hour");
        assert_eq!(thousands(4_870), "4,870");
        assert_eq!(thousands(312), "312");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(Card::from_index(1), Some(Card::Memory));
        assert_eq!(Card::from_index(2), Some(Card::Processor));
        assert_eq!(Card::from_index(0), None);
        assert_eq!(Card::from_index(3), Some(Card::Graphics));
        assert_eq!(Card::from_index(4), Some(Card::Drives));
        assert_eq!(Card::from_index(6), Some(Card::Wsl));
        assert_eq!(Card::from_index(7), None);
        assert_eq!(Card::from_index(5), Some(Card::Network));
        assert_eq!(ghz(3_800), "3.8 GHz");
    }
}
