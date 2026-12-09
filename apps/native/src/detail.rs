//! The detail cards: what a tile opens, as plain data. The chart geometry is
//! shared by every card; [`memory`] builds the Memory card. No toolkit types,
//! so it is unit tested on any machine.
//!
//! The sizes here are the ones in `ui/panel.slint` (`Card` and the card
//! components): change them together.

use crate::history::{self, Point, Range, Series, Store};
use crate::view::{self, AppView};
use pulse_platform::Sort;
use pulse_readings::Snapshot;
use std::fmt::Write as _;
use std::time::Instant;

const GB: f64 = 1_073_741_824.0;

/// Which card is open. The numbers are the panel's `card` property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Memory = 1,
    Processor = 2,
    Graphics = 3,
    Network = 5,
}

impl Card {
    /// Every card, for what must hold for all of them.
    pub const ALL: [Card; 4] = [Card::Memory, Card::Processor, Card::Graphics, Card::Network];

    pub fn from_index(i: i32) -> Option<Self> {
        match i {
            1 => Some(Card::Memory),
            2 => Some(Card::Processor),
            3 => Some(Card::Graphics),
            5 => Some(Card::Network),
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
        // With two graphics cards: padding 8, range row 24, strip 6 + 34,
        // legend 4 + 18, rows 8 + 2 x 24, padding 8, joiner 8 (under the
        // card: it opens above its footer figure). More cards scroll inside.
        Card::Graphics => 166.0,
        // padding 8, range row 24, strip 6 + 34, two adapters 8 + 19 + 6 +
        // 19, padding 8, joiner 8 (no More row: the card has nothing more).
        Card::Network => 140.0,
    }
}

/// The tallest closed card in the compact panel (see [`dense_height`]).
pub fn dense_height_max() -> f32 {
    Card::ALL.into_iter().map(dense_height).fold(0.0, f32::max)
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
    /// The bar: in use and cache as shares of the total (free is the rest).
    pub used_frac: f32,
    pub cache_frac: f32,
    /// The legend's figures: "27.9 GB", "2.4", "0.7". Cache and free are
    /// empty when the free list could not be read; `avail` then says
    /// "Available 3.1 GB" instead.
    pub in_use: String,
    pub cache: String,
    pub free: String,
    pub avail: String,
    /// "Committed 30.1 of 47 GB · compressed 1.6 GB": under the legend in
    /// the full card, in More in the compact one. Empty when unknown.
    pub note: String,
    /// "Grew most, last hour" over the growth line (full card only).
    pub grew_head: String,
    /// The growth line: the program, "+3.1 GB" and "in 40 min"; or, when
    /// nothing is named, `grew_note` alone.
    pub grew_name: String,
    pub grew_val: String,
    pub grew_when: String,
    pub grew_note: String,
    /// The More row's muted words.
    pub more_label: String,
    /// Under More: the top programs by memory, and the counts.
    pub apps: Vec<AppView>,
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
    let mut note = String::new();
    if let (Some(c), Some(l)) = (m.committed, m.commit_limit) {
        let _ = write!(note, "Committed {:.1} of {:.1} GB", gb(c), gb(l));
    }
    if let Some(c) = m.compressed.filter(|&c| c > 0) {
        if !note.is_empty() {
            note.push_str(" \u{b7} ");
        }
        let _ = write!(
            note,
            "{} {}",
            if note.is_empty() {
                "Compressed"
            } else {
                "compressed"
            },
            view::format_bytes(c)
        );
    }
    let covered = store.apps.covered_s();
    let young = covered < 3_540.0;
    let grew_head = if young {
        "Grew most since Pulse started"
    } else {
        "Grew most, last hour"
    }
    .to_owned();
    let (grew_name, grew_val, grew_when, grew_note) = match store.apps.grew_most() {
        Some(g) => {
            // The name the open panel already shows for that program.
            let name = snap
                .apps
                .iter()
                .find(|a| a.exe.eq_ignore_ascii_case(&g.exe))
                .map_or(g.name, |a| a.name.clone());
            (
                name,
                format!("+{}", view::format_bytes(g.bytes)),
                within(g.secs),
                String::new(),
            )
        }
        None if covered < 120.0 => (
            String::new(),
            String::new(),
            String::new(),
            "Pulse just started: growth shows in a few minutes.".to_owned(),
        ),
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
        more_label: if ask.dense {
            "apps in RAM".to_owned()
        } else {
            "apps in RAM, processes".to_owned()
        },
        apps,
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

/// The Graphics card's plot: the card's inside width less 48 px for the
/// scale; 56 px tall less the time labels.
pub const PLOT_GPU: Plot = Plot { w: 290.0, h: 40.0 };

/// The most graphics cards that get a line of their own in the chart (the
/// store keeps no more, see [`history::GPU_LINES`]).
pub const GPU_CHART_LINES: usize = history::GPU_LINES;

/// One graphics card's row in the Graphics card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuRow {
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
    /// "54 °C" and "hotspot 69 °C", each empty when the driver gives none.
    pub temp: String,
    pub hotspot: String,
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
    pub rows: Vec<GpuRow>,
}

/// What the Graphics card needs besides the snapshot and the store.
#[derive(Clone, Copy, Debug)]
pub struct GraphicsAsk {
    pub range: Range,
    /// The compact panel's card (a strip chart).
    pub dense: bool,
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
pub fn graphics(snap: &Snapshot, store: &Store, now: Instant, ask: GraphicsAsk) -> GraphicsCard {
    let plot = if ask.dense { PLOT_STRIP } else { PLOT_GPU };
    let t = store.t(now);
    let cards: Vec<&pulse_readings::Gpu> = snap.gpus.iter().take(GPU_CHART_LINES).collect();
    let points: Vec<Vec<Point>> = (0..cards.len())
        .map(|i| {
            let nth = pulse_readings::gpu_ordinal(&snap.gpus, i);
            store
                .gpus
                .get(&history::gpu_key(&cards[i].name, nth))
                .map_or_else(Vec::new, |s| s.points(ask.range, t))
        })
        .collect();
    let peak = points.iter().flatten().map(|p| p.mean).fold(0.0, f32::max);
    let max = if peak <= 24.0 {
        25.0
    } else if peak <= 48.0 {
        50.0
    } else {
        100.0
    };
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
            .map(|g| {
                if built_in(g) {
                    "Built-in".to_owned()
                } else {
                    view::short_gpu_name(&g.name)
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let rows = snap
        .gpus
        .iter()
        .map(|g| {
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
            let deg = |c: Option<f32>| c.map_or_else(String::new, |c| format!("{c:.0} \u{b0}C"));
            GpuRow {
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
                hotspot: d
                    .and_then(|d| d.hotspot_c)
                    .map_or_else(String::new, |h| format!("hotspot {h:.0} \u{b0}C")),
            }
        })
        .collect();
    GraphicsCard {
        chart,
        more_lines,
        scale: format!("{max:.0}%"),
        ago: ask.range.ago().to_owned(),
        legend,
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
    /// After the name, muted (full card only): the model, after the signal
    /// for Wi-Fi ("strong signal, 84% · Intel Wi-Fi 6E AX211 160MHz"). May be
    /// empty.
    pub model: String,
    pub wifi: bool,
    pub connected: bool,
    /// Wi-Fi's lit arcs, 0 to 3: the signal as Windows draws it. 3 for a
    /// connected Wi-Fi whose signal Windows did not give (it is connected, the
    /// icon claims nothing more); 0 while not connected.
    pub bars: i32,
    /// "1.6 MB/s" and "190 KB/s"; empty while not connected.
    pub down: String,
    pub up: String,
    /// The whole line for assistive technology and the tip.
    pub label: String,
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
    let mut signal = String::new();
    if wifi && a.connected {
        bars = 3;
        // The signal only when Windows gave it; nothing is guessed.
        if let Some(pct) = a.signal_pct() {
            let (words, n) = signal_words(pct);
            bars = n;
            signal = format!("{words}, {pct}%");
        }
    }
    // The signal first: the line cuts the end of a long model, never it.
    if !signal.is_empty() {
        if !model.is_empty() {
            signal.push_str(" \u{b7} ");
        }
        model.insert_str(0, &signal);
    }
    let (down, up) = if a.connected {
        (
            format!("{}/s", view::format_bytes(a.down_bps)),
            format!("{}/s", view::format_bytes(a.up_bps)),
        )
    } else {
        (String::new(), String::new())
    };
    let mut label = a.name.clone();
    if !model.is_empty() {
        let _ = write!(label, ": {model}");
    }
    if a.connected {
        let _ = write!(label, ", down {down}, up {up}");
    } else {
        label.push_str(", not connected");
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
        assert_eq!(c.note, "Committed 30.0 of 47.0 GB \u{b7} compressed 1.6 GB");
        assert_eq!(c.counts, "312 processes \u{b7} 4,870 threads");
        assert_eq!(c.more_label, "apps in RAM, processes");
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
        assert_eq!(c.grew_head, "Grew most since Pulse started");
        assert_eq!(
            c.grew_note,
            "Pulse just started: growth shows in a few minutes."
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
        // -58 dBm is 84 in Windows' quality: strong, three arcs.
        assert!(w.wifi);
        assert_eq!(
            w.model,
            "strong signal, 84% \u{b7} Intel Wi-Fi 6E AX211 160MHz"
        );
        assert_eq!(w.bars, 3);
    }

    #[test]
    fn the_signal_is_shown_only_when_windows_gave_it() {
        let mut a = adapter("Wi-Fi", true, true);
        for (dbm, words, bars) in [
            (-60, "strong signal, 80%", 3),
            (-67, "fair signal, 66%", 2),
            (-83, "fair signal, 34%", 2),
            (-84, "weak signal, 32%", 1),
            (-95, "weak signal, 10%", 1),
        ] {
            a.signal_dbm = Some(dbm);
            let r = adapter_row(&a);
            assert!(r.model.starts_with(words), "{dbm}: {}", r.model);
            assert_eq!(r.bars, bars, "{dbm}");
        }
        // Connected, no signal from Windows: no words, the icon claims only
        // that it is connected.
        a.signal_dbm = None;
        let r = adapter_row(&a);
        assert_eq!(r.model, "Intel Wi-Fi 6E AX211 160MHz");
        assert_eq!(r.bars, 3);
        // Not connected: no speeds, no signal, no lit arcs.
        let off = adapter_row(&adapter("Wi-Fi", true, false));
        assert!(off.down.is_empty() && off.up.is_empty());
        assert_eq!(off.bars, 0);
        assert!(!off.connected);
        assert_eq!(
            off.label,
            "Wi-Fi: Intel Wi-Fi 6E AX211 160MHz, not connected"
        );
        // No model and a signal: the signal alone.
        a.model = String::new();
        a.signal_dbm = Some(-75);
        assert_eq!(adapter_row(&a).model, "fair signal, 50%");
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

    const GPU_ASK: GraphicsAsk = GraphicsAsk {
        range: Range::Hour1,
        dense: false,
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
        // Both lines under 24%: the scale stops at 25%; 17% sits 39 px down
        // the 57 px of the plot's height that it uses.
        assert_eq!(c.scale, "25%");
        let y = plot_y(17.0, 25.0, PLOT_GPU);
        assert!(
            c.chart.line.contains(&format!(" {y:.1}")),
            "{}",
            c.chart.line
        );
        assert_eq!(c.legend, vec!["RX 7800 XT", "Built-in"]);
        assert_eq!(c.ago, "1 hour ago");
        // A busier card takes the scale to 50% or 100%.
        let mut busy = Store::new(start);
        for i in 0..=100u64 {
            busy.push(&gpu_snap(40.0, 2.0), start + Duration::from_secs(i * 2));
        }
        let at = start + Duration::from_secs(200);
        assert_eq!(
            graphics(&gpu_snap(40.0, 2.0), &busy, at, GPU_ASK).scale,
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
        assert_eq!(rx.hotspot, "hotspot 69 \u{b0}C");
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
        assert_eq!(Card::from_index(6), None);
        assert_eq!(Card::from_index(5), Some(Card::Network));
        assert_eq!(ghz(3_800), "3.8 GHz");
    }
}
