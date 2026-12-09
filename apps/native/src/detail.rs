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
}

impl Card {
    pub fn from_index(i: i32) -> Option<Self> {
        match i {
            1 => Some(Card::Memory),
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
    let x = |t: f64| (plot.w as f64 * (1.0 - (now - t) / span)).clamp(0.0, plot.w as f64) as f32;
    let y = |v: f32| {
        let f = if max > 0.0 {
            (v / max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        plot.h - 2.0 - f * (plot.h - 5.0)
    };
    let bridge = history::bridge_s(range);
    let mut segs: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut last_t: Option<f64> = None;
    for p in points {
        if last_t.is_none_or(|lt| p.t - lt > bridge) {
            segs.push(Vec::new());
        }
        if let Some(s) = segs.last_mut() {
            s.push((x(p.t), y(p.mean)));
        }
        last_t = Some(p.t);
    }
    let (mut line, mut fill) = (String::new(), String::new());
    for s in &segs {
        let Some(first) = s.first() else {
            continue;
        };
        // A lone bucket is drawn as a short dash so it shows.
        let pts: Vec<(f32, f32)> = if s.len() == 1 {
            vec![
                ((first.0 - 1.5).max(0.0), first.1),
                ((first.0 + 1.5).min(plot.w), first.1),
            ]
        } else {
            s.clone()
        };
        for (i, (px, py)) in pts.iter().enumerate() {
            let _ = write!(line, "{}{px:.1} {py:.1} ", if i == 0 { "M" } else { "L" });
        }
        let (fx, lx) = (pts[0].0, pts[pts.len() - 1].0);
        let _ = write!(fill, "M{fx:.1} {:.1} ", plot.h);
        for (px, py) in &pts {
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

/// Task Manager, the Memory card's link. Windows cannot open it on a chosen
/// page; Ctrl+Shift+Esc is its own shortcut.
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
        assert_eq!(Card::from_index(0), None);
    }
}
