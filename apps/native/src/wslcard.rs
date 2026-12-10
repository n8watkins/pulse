//! The WSL card (round 11): what the WSL row in "Top apps" opens. Bars for
//! the VM's memory, processors and swap against its limits, a line that says
//! where the limits come from, and the Linux programs. Plain data, no
//! toolkit types, so it is unit tested on any machine.
//!
//! The sizes here are the ones of `WslCard` in `ui/panel.slint`: change them
//! together.

use crate::view::{self, AppView};
use pulse_platform::Sort;
use pulse_readings::Snapshot;
use pulse_readings::wslconfig::{self, WslConfig, WslLimits};

const GIB: f64 = 1_073_741_824.0;

/// Program lines the full card shows before More (round 11: five).
pub const LINES_SHOWN: usize = 5;

/// The compact card's height with More closed and all three bars: padding 8,
/// three 20 px bar rows, the 18 px source line, the More row 6 + 26, padding
/// 8. The compact panel keeps room for it under the WSL row.
pub const DENSE_H: f32 = 8.0 + 3.0 * 20.0 + 18.0 + 6.0 + 26.0 + 8.0;

/// One bar of the card: "Memory", the bar's share (`bar` false: no bar), and
/// the figure at the right in three parts: a small word before ("up to"),
/// the figure in bold ("11.8 GB") and a small part after ("of 16 GB").
#[derive(Clone, Debug, PartialEq)]
pub struct LimitRow {
    pub name: &'static str,
    pub frac: f32,
    pub bar: bool,
    pub lead: String,
    pub big: String,
    pub tail: String,
}

/// The WSL card, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct WslCard {
    /// Memory, Processors and Swap, each left out when it cannot be told
    /// truthfully.
    pub limits: Vec<LimitRow>,
    /// The line under the bars, in three parts; the middle one is the file's
    /// name, drawn in a code font (".wslconfig").
    pub source: [String; 3],
    /// Every Linux program line (coding-agent sessions first, then the
    /// programs), in the order and with the values of the "Top apps" sort.
    pub lines: Vec<AppView>,
    /// How many of `lines` show before More; the rest are under More.
    pub shown: usize,
    /// More's words ("3 more Linux programs"); empty: no More row.
    pub more_label: String,
    /// What the card says when Linux has no programs to list; else empty.
    pub none: String,
}

/// What the WSL card needs besides the snapshot.
#[derive(Clone, Copy, Debug)]
pub struct WslAsk<'a> {
    /// The compact card ("Detail cards" on Compact, or the compact panel).
    pub dense: bool,
    /// The "Top apps" sort: the program lines follow it.
    pub sort: Sort,
    /// `%UserProfile%\.wslconfig` as Pulse read it.
    pub config: &'a WslConfig,
}

/// A limit in GB as round 11 writes it: "16 GB", "15.5 GB"; "512 MB" under
/// one GB.
#[allow(clippy::cast_precision_loss)]
pub fn limit_size(bytes: u64) -> String {
    let gb = bytes as f64 / GIB;
    if gb < 1.0 {
        return format!("{} MB", (bytes as f64 / 1_048_576.0).round());
    }
    let tenth = (gb * 10.0).round() / 10.0;
    if (tenth - tenth.round()).abs() < 0.05 {
        format!("{} GB", tenth.round())
    } else {
        format!("{tenth:.1} GB")
    }
}

/// Which limits `.wslconfig` sets, as a plain list ("Memory and swap").
fn set_words(l: &WslLimits) -> Vec<&'static str> {
    let mut v = Vec::new();
    if l.memory.is_some() {
        v.push("memory");
    }
    if l.processors.is_some() {
        v.push("processors");
    }
    if l.swap.is_some() {
        v.push("swap");
    }
    v
}

/// The line under the bars: where the limits come from, truthfully for each
/// way the file can be (round 11 has the first two wordings).
pub fn source_line(config: &WslConfig) -> [String; 3] {
    let three = |a: &str, b: &str| [a.to_owned(), ".wslconfig".to_owned(), b.to_owned()];
    match config {
        WslConfig::Missing => three("No ", ": WSL's defaults for this PC"),
        WslConfig::Unreadable => three("", " could not be read: limits not known"),
        WslConfig::Found(l) => {
            let set = set_words(l);
            match set.len() {
                3 => three("Limits set in ", ""),
                0 => three("", " sets no limits: WSL's defaults for this PC"),
                n => {
                    let mut lead = set.join(if n == 2 { " and " } else { ", " });
                    if let Some(first) = lead.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    lead.push_str(" from ");
                    let rest = if n == 2 {
                        "WSL's default for the rest"
                    } else {
                        "WSL's defaults for the rest"
                    };
                    three(&lead, &format!(", {rest}"))
                }
            }
        }
    }
}

/// The limits in effect: what `.wslconfig` sets, else WSL's documented
/// defaults for this PC. `None` for each when the file could not be read (or
/// the PC's own figure for the default is missing).
fn limits_in_effect(
    config: &WslConfig,
    total: u64,
    cores: u32,
) -> (Option<u64>, Option<u32>, Option<u64>) {
    let set = match config {
        WslConfig::Unreadable => return (None, None, None),
        WslConfig::Missing => WslLimits::default(),
        WslConfig::Found(l) => *l,
    };
    let known = |v: u64| (v > 0).then_some(v);
    (
        set.memory
            .or_else(|| known(total).map(wslconfig::default_memory)),
        set.processors.or((cores > 0).then_some(cores)),
        set.swap
            .or_else(|| known(total).map(wslconfig::default_swap)),
    )
}

/// The bars: memory, processors and swap against their limits. Swap in use
/// comes from the one Linux query Pulse already runs while the distro runs
/// (`Wsl::swap_used`); without it the swap row shows the limit alone.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn limit_rows(snap: &Snapshot, w: &pulse_readings::Wsl, config: &WslConfig) -> Vec<LimitRow> {
    let (mem, cpus, swap) = limits_in_effect(config, snap.mem_total, snap.cores);
    let mut rows = Vec::new();
    rows.push(LimitRow {
        name: "Memory",
        frac: mem.map_or(0.0, |m| {
            (w.mem_bytes as f64 / m as f64).clamp(0.0, 1.0) as f32
        }),
        bar: mem.is_some(),
        lead: String::new(),
        big: view::format_bytes(w.mem_bytes),
        tail: mem
            .map(|m| format!("of {}", limit_size(m)))
            .unwrap_or_default(),
    });
    // The VM's share of the whole PC, as logical processors kept busy.
    if snap.cores > 0 {
        let busy = f64::from(w.cpu_pct) / 100.0 * f64::from(snap.cores);
        rows.push(LimitRow {
            name: "Processors",
            frac: cpus.map_or(0.0, |c| (busy / f64::from(c)).clamp(0.0, 1.0) as f32),
            bar: cpus.is_some(),
            lead: String::new(),
            big: format!("{busy:.1} busy"),
            tail: cpus.map(|c| format!("of {c}")).unwrap_or_default(),
        });
    }
    let swap_row = |frac: f32, bar: bool, lead: &str, big: String, tail: String| LimitRow {
        name: "Swap",
        frac,
        bar,
        lead: lead.into(),
        big,
        tail,
    };
    match (swap, w.swap_used) {
        // No swap file.
        (Some(0), _) => rows.push(swap_row(0.0, false, "", "Off".into(), String::new())),
        // In use against the limit, as round 11.
        (Some(s), Some(u)) => rows.push(swap_row(
            (u as f64 / s as f64).clamp(0.0, 1.0) as f32,
            true,
            "",
            view::format_bytes(u),
            format!("of {}", limit_size(s)),
        )),
        // The use is not known (the Linux query has not answered, or the
        // distro is stopped): the limit alone.
        (Some(s), None) => rows.push(swap_row(0.0, false, "up to", limit_size(s), String::new())),
        // No limit known: the use alone, as the other rows then.
        (None, Some(u)) => rows.push(swap_row(
            0.0,
            false,
            "",
            view::format_bytes(u),
            String::new(),
        )),
        (None, None) => {}
    }
    rows
}

/// "3 more Linux programs", "1 Linux program".
fn programs(n: usize, more: bool) -> String {
    format!(
        "{n} {}Linux program{}",
        if more { "more " } else { "" },
        if n == 1 { "" } else { "s" }
    )
}

/// Builds the WSL card; `None` when WSL is not running (no VM, no row).
pub fn build(snap: &Snapshot, ask: WslAsk<'_>) -> Option<WslCard> {
    let w = snap.wsl.as_ref()?;
    let lines = view::linux_rows(w, ask.sort);
    let n = lines.len();
    let shown = if ask.dense { 0 } else { n.min(LINES_SHOWN) };
    let more_label = match (ask.dense, n) {
        (_, 0) => String::new(),
        (true, n) => programs(n, false),
        (false, n) if n > LINES_SHOWN => programs(n - LINES_SHOWN, true),
        _ => String::new(),
    };
    Some(WslCard {
        limits: limit_rows(snap, w, ask.config),
        source: source_line(ask.config),
        none: if n == 0 {
            "No Linux programs to list right now".into()
        } else {
            String::new()
        },
        lines,
        shown,
        more_label,
    })
}

/// The sample `.wslconfig` (`PULSE_SAMPLE=1`): the owner's limits in round
/// 11, 16 GB, 14 processors and 4 GB of swap.
pub const SAMPLE_CONFIG: &str = "[wsl2]\nmemory=16GB\nprocessors=14\nswap=4GB\n";

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_readings::{Sample, Source, Wsl, WslProc};

    const GB: u64 = 1 << 30;

    fn snap() -> Snapshot {
        let mut s = Sample::default().read(true);
        s.mem_total = 31 * GB;
        s.cores = 16;
        let w = s.wsl.as_mut().unwrap();
        w.mem_bytes = 11 * GB + 819 * (1 << 20);
        w.cpu_pct = 3.1 / 16.0 * 100.0;
        s
    }

    fn found(text: &str) -> WslConfig {
        WslConfig::Found(wslconfig::parse(text))
    }

    fn ask(config: &WslConfig, dense: bool) -> WslAsk<'_> {
        WslAsk {
            dense,
            sort: Sort::Memory,
            config,
        }
    }

    #[test]
    fn limits_set_in_wslconfig_as_round_11() {
        let c = found(SAMPLE_CONFIG);
        let card = build(&snap(), ask(&c, false)).unwrap();
        let [m, p, s] = &card.limits[..] else {
            panic!("{:?}", card.limits)
        };
        assert_eq!(
            (m.name, m.big.as_str(), m.tail.as_str()),
            ("Memory", "11.8 GB", "of 16 GB")
        );
        assert!((m.frac - 11.8 / 16.0).abs() < 0.01, "{}", m.frac);
        assert_eq!((p.big.as_str(), p.tail.as_str()), ("3.1 busy", "of 14"));
        assert!((p.frac - 3.1 / 14.0).abs() < 0.01);
        // Swap: in use against the limit, with its bar.
        assert_eq!(
            (s.lead.as_str(), s.big.as_str(), s.tail.as_str(), s.bar),
            ("", "1.2 GB", "of 4 GB", true)
        );
        assert!((s.frac - 1.2 / 4.0).abs() < 0.01, "{}", s.frac);
        assert_eq!(
            card.source,
            [
                "Limits set in ".to_owned(),
                ".wslconfig".into(),
                String::new()
            ]
        );
    }

    #[test]
    fn no_wslconfig_uses_wsls_documented_defaults() {
        let card = build(&snap(), ask(&WslConfig::Missing, false)).unwrap();
        // Half of 31 GB, every logical processor, a quarter of 31 GB rounded up.
        assert_eq!(card.limits[0].tail, "of 15.5 GB");
        assert_eq!(card.limits[1].tail, "of 16");
        assert_eq!(card.limits[2].tail, "of 8 GB");
        assert_eq!(card.source[0], "No ");
        assert_eq!(card.source[2], ": WSL's defaults for this PC");
    }

    #[test]
    fn some_keys_set_say_which() {
        let c = found("[wsl2]\nmemory=8GB\n");
        let card = build(&snap(), ask(&c, false)).unwrap();
        assert_eq!(card.limits[0].tail, "of 8 GB");
        assert_eq!(card.limits[1].tail, "of 16");
        assert_eq!(card.source[0], "Memory from ");
        assert_eq!(card.source[2], ", WSL's defaults for the rest");
        let two = found("[wsl2]\nprocessors=4\nswap=0\n");
        let card = build(&snap(), ask(&two, false)).unwrap();
        assert_eq!(card.source[0], "Processors and swap from ");
        assert_eq!(card.source[2], ", WSL's default for the rest");
        // No swap file.
        assert_eq!(
            (card.limits[2].lead.as_str(), card.limits[2].big.as_str()),
            ("", "Off")
        );
        let none = found("[wsl2]\nkernel=x\n");
        let card = build(&snap(), ask(&none, false)).unwrap();
        assert_eq!(
            card.source[2],
            " sets no limits: WSL's defaults for this PC"
        );
    }

    #[test]
    fn an_unreadable_file_claims_no_limit() {
        let card = build(&snap(), ask(&WslConfig::Unreadable, false)).unwrap();
        // The figures in use, with no limit and no bar.
        assert_eq!(card.limits.len(), 3);
        assert!(card.limits.iter().all(|r| !r.bar && r.tail.is_empty()));
        assert_eq!(card.limits[0].big, "11.8 GB");
        assert_eq!(card.limits[2].big, "1.2 GB");
        assert_eq!(card.source[2], " could not be read: limits not known");
        // Neither the limit nor the use: no swap row.
        let mut s = snap();
        s.wsl.as_mut().unwrap().swap_used = None;
        let card = build(&s, ask(&WslConfig::Unreadable, false)).unwrap();
        assert_eq!(card.limits.len(), 2);
    }

    #[test]
    fn swap_in_use_missing_falls_back_to_the_limit_alone() {
        let c = found(SAMPLE_CONFIG);
        let mut s = snap();
        s.wsl.as_mut().unwrap().swap_used = None;
        let card = build(&s, ask(&c, false)).unwrap();
        let sw = &card.limits[2];
        assert_eq!(
            (sw.lead.as_str(), sw.big.as_str(), sw.tail.as_str(), sw.bar),
            ("up to", "4 GB", "", false)
        );
        // More in use than the limit (a limit changed since WSL started):
        // the bar is full, never past its end.
        s.wsl.as_mut().unwrap().swap_used = Some(6 * GB);
        let card = build(&s, ask(&c, false)).unwrap();
        assert!((card.limits[2].frac - 1.0).abs() < f32::EPSILON);
        // No swap file: "Off", whatever the query says.
        let off = found("[wsl2]\nswap=0\n");
        let card = build(&s, ask(&off, false)).unwrap();
        assert_eq!(
            (card.limits[2].big.as_str(), card.limits[2].bar),
            ("Off", false)
        );
    }

    #[test]
    fn a_use_past_its_limit_fills_the_bar_and_no_more() {
        let c = found("[wsl2]\nmemory=4GB\nprocessors=2\n");
        let mut s = snap();
        s.wsl.as_mut().unwrap().cpu_pct = 50.0;
        let card = build(&s, ask(&c, false)).unwrap();
        assert!((card.limits[0].frac - 1.0).abs() < f32::EPSILON);
        assert!((card.limits[1].frac - 1.0).abs() < f32::EPSILON);
        assert_eq!(card.limits[1].big, "8.0 busy");
    }

    #[test]
    fn the_full_card_shows_five_lines_then_more_and_the_compact_one_all_under_more() {
        let c = found(SAMPLE_CONFIG);
        let s = snap();
        let full = build(&s, ask(&c, false)).unwrap();
        let n = full.lines.len();
        assert!(n > LINES_SHOWN, "{n}");
        assert_eq!(full.shown, LINES_SHOWN);
        assert_eq!(
            full.more_label,
            format!("{} more Linux programs", n - LINES_SHOWN)
        );
        let dense = build(&s, ask(&c, true)).unwrap();
        assert_eq!(dense.shown, 0);
        assert_eq!(dense.more_label, format!("{n} Linux programs"));
        assert!(dense.none.is_empty());
    }

    #[test]
    fn few_programs_have_no_more_and_none_says_so() {
        let c = found(SAMPLE_CONFIG);
        let mut s = snap();
        let w = s.wsl.as_mut().unwrap();
        w.sessions.clear();
        w.procs.truncate(1);
        let card = build(&s, ask(&c, false)).unwrap();
        assert_eq!((card.shown, card.more_label.as_str()), (1, ""));
        let dense = build(&s, ask(&c, true)).unwrap();
        assert_eq!(dense.more_label, "1 Linux program");
        s.wsl = Some(Wsl {
            mem_bytes: GB,
            ..Wsl::default()
        });
        let empty = build(&s, ask(&c, false)).unwrap();
        assert!(empty.lines.is_empty() && empty.more_label.is_empty());
        assert_eq!(empty.none, "No Linux programs to list right now");
    }

    #[test]
    fn no_wsl_no_card() {
        let mut s = snap();
        s.wsl = None;
        assert!(build(&s, ask(&WslConfig::Missing, false)).is_none());
    }

    #[test]
    fn many_programs_all_come_through_in_the_card() {
        let c = found(SAMPLE_CONFIG);
        let mut s = snap();
        let w = s.wsl.as_mut().unwrap();
        for i in 0..6u64 {
            w.procs.push(WslProc {
                label: format!("tool{i}"),
                mem_bytes: (i + 1) << 20,
                ..WslProc::default()
            });
        }
        let lines = w.procs.len() + crate::sessions::plan(&w.sessions, Sort::Memory).len();
        let card = build(&s, ask(&c, false)).unwrap();
        assert_eq!(card.lines.len(), lines);
        assert_eq!(
            card.more_label,
            format!("{} more Linux programs", lines - LINES_SHOWN)
        );
    }

    #[test]
    fn limit_sizes() {
        assert_eq!(limit_size(16 * GB), "16 GB");
        assert_eq!(limit_size(31 * GB / 2), "15.5 GB");
        assert_eq!(limit_size(512 << 20), "512 MB");
        assert_eq!(limit_size(8 * GB + 1), "8 GB");
    }

    #[test]
    fn the_dense_height_adds_up() {
        assert!((DENSE_H - 126.0).abs() < f32::EPSILON);
    }
}
