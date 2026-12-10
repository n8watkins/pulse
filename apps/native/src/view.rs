//! Turns readings into the strings, colors and sparkline paths the panel shows.
//! No toolkit types here, so it is plain code and unit tested on any machine.

use crate::detail;
use crate::marks::{self, Mark};
use crate::sessions::{self, Line};
use crate::stars;
use pulse_platform::{GroupsOpen, PanelView, Sort, TilesShown};
use pulse_readings::{AppRow, Drive, Gpu, GpuEngine, Snapshot, Wsl, WslProc, WslSession};
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

const GB: f64 = 1_073_741_824.0;

/// The sparklines show this much time, newest at the right.
pub const WINDOW: Duration = Duration::from_secs(180);
/// Samples kept at most (one every 2 s fills the window).
pub const HISTORY: usize = 100;
/// Sparkline box in px, as in the reference (`.fig` inside a 173 px tile).
const FIG_W: f32 = 149.0;
const FIG_H: f32 = 34.0;

/// Logical height of the expanded view when everything fits (380 x 620: the
/// "B Tighter" layout made 40 px taller so a detail card opens whole under
/// its tile), and the vertical pitch of one two-line "Top apps" row.
/// The sizes here and in `ui/panel.slint` (`Metrics`) are the same numbers.
pub const EXPANDED_H: f32 = 620.0;
const ROW_PITCH: f32 = 53.0;
/// The expanded list's top edge, the tiles row (83), the battery strip (one
/// line, 32, as round 11),
/// the gap between the list, the tiles and the strip (9), the gap under the
/// bottom block to the footer line (8, so the block ends 43 px above the
/// panel's bottom) and, with no block at all, the gap from the list to the
/// footer line (6; the footer is 35 px). The same numbers are in `panel.slint`.
/// (The header is one row of 48 px with the alert on the title row, the
/// tiles 118 px under it, "Top apps" 9 px lower and 34 px tall: 209.)
const LIST_Y: f32 = 209.0;
const TILES_H: f32 = 83.0;
const STRIP_H: f32 = 32.0;
const BLOCK_GAP: f32 = 9.0;
const BLOCK_BOTTOM: f32 = 43.0;
const FOOT_H: f32 = 35.0;
const LIST_TO_FOOT: f32 = 6.0;
/// The list never gives up more than this: two rows always stay.
pub const MIN_ROWS: usize = 2;

/// Which of the bottom tiles are on show: Graphics, Drive and Network share
/// one row of tiles, Battery is the strip under it. The battery counts only
/// when the PC has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bottom {
    pub gpu: bool,
    pub drive: bool,
    pub net: bool,
    pub bat: bool,
}

impl Bottom {
    /// Everything shown (the battery strip only when there is a battery).
    #[cfg(test)]
    pub const fn all(battery: bool) -> Self {
        Self {
            gpu: true,
            drive: true,
            net: true,
            bat: battery,
        }
    }

    /// What the settings ask for on this PC.
    pub fn new(shown: TilesShown, has_battery: bool) -> Self {
        Self {
            gpu: shown.graphics,
            drive: shown.drive,
            net: shown.network,
            bat: shown.battery && has_battery,
        }
    }

    /// How many tiles share the row (0 to 3).
    pub fn tiles(self) -> usize {
        usize::from(self.gpu) + usize::from(self.drive) + usize::from(self.net)
    }

    /// Whether the row of tiles exists.
    pub fn row(self) -> bool {
        self.tiles() > 0
    }

    /// Height of the expanded view's bottom block (tiles, strip, gap); 0 with
    /// nothing shown.
    pub fn block_h(self) -> f32 {
        let (row, strip) = (self.row(), self.bat);
        match (row, strip) {
            (false, false) => 0.0,
            (true, false) => TILES_H,
            (false, true) => STRIP_H,
            (true, true) => TILES_H + BLOCK_GAP + STRIP_H,
        }
    }

    /// Rows of small tiles at the compact panel's bottom: Graphics, Drives
    /// and Network share one, the battery has one of its own; 0 when
    /// nothing is shown.
    pub fn compact_lines(self) -> usize {
        usize::from(self.row()) + usize::from(self.bat)
    }

    /// What the compact panel has under its list: its rows of small tiles
    /// (40 px, 6 apart) and the 9 px under them, or only the panel's border.
    #[allow(clippy::cast_precision_loss)]
    pub fn compact_h(self) -> f32 {
        match self.compact_lines() {
            0 => COMPACT_BORDER,
            n => n as f32 * COMPACT_CELL_H + (n - 1) as f32 * COMPACT_CELL_GAP + COMPACT_EDGE,
        }
    }

    /// The tallest compact card the bottom tiles on show open, from the
    /// three heights of [`detail::dense_low_heights`].
    pub fn low_card(self, heights: [f32; 3]) -> f32 {
        [self.gpu, self.drive, self.net]
            .into_iter()
            .zip(heights)
            .filter(|(on, _)| *on)
            .map(|(_, h)| h)
            .fold(0.0, f32::max)
    }

    /// What the expanded view has under its list: the bottom block and its
    /// gaps, or the footer.
    fn below_list(self) -> f32 {
        if self.block_h() > 0.0 {
            BLOCK_BOTTOM + self.block_h() + BLOCK_GAP
        } else {
            FOOT_H + LIST_TO_FOOT
        }
    }

    /// Whole list rows that fit above the bottom block at the full height.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn rows_full(self) -> usize {
        let list = EXPANDED_H - LIST_Y - self.below_list();
        (list / ROW_PITCH).floor() as usize
    }
}

/// The compact view ("A Mini tiles"): the part above the list (header 43,
/// Processor and Memory tiles 49, a gap of 8, the "Top apps" line 34), the
/// 4 px under the list, then round 11's rows of small tiles (40 px each, 6
/// apart, 9 px from the bottom edge), or with none the panel's own border.
const COMPACT_ABOVE_LIST: f32 = 134.0;
const COMPACT_BELOW_LIST: f32 = 4.0;
const COMPACT_CELL_H: f32 = 40.0;
const COMPACT_CELL_GAP: f32 = 6.0;
const COMPACT_EDGE: f32 = 9.0;
const COMPACT_BORDER: f32 = 1.0;
/// Round 11's least room between the header and the small tiles (its
/// compact `.sc` is never under 211 px).
const COMPACT_LEAST_TILES_TOP: f32 = 43.0 + 211.0;
/// A card from the bottom row opens 6 px over its tile and leaves the
/// header and 84 px of the list area above it in view (round 11's
/// `sizeCompact`): the Processor and Memory tiles and some of "Top apps".
const COMPACT_LOW_ABOVE: f32 = 43.0 + 84.0 + 6.0;
/// The compact panel never grows beyond this, then the list scrolls.
pub const COMPACT_MAX_H: f32 = 620.0;
/// The compact view lists at least this many apps before the Linux row.
pub const COMPACT_APPS: usize = 3;
/// The bottom of the compact view's Processor and Memory tiles (header 43,
/// tiles 49), where an open card hangs, and the room kept under the
/// tallest card.
const COMPACT_TILES_BOTTOM: f32 = 92.0;
const CARD_MARGIN: f32 = 12.0;

/// Where the compact panel's small tiles start at the least, so that any
/// card opens whole with no scrollbar (round 11): a top card under the
/// Processor and Memory tiles, with a margin under it (More closed), and a
/// card from the bottom row (`low_card` tall, see [`Bottom::low_card`])
/// over its small tile.
fn compact_tiles_top(low_card: f32) -> f32 {
    (COMPACT_TILES_BOTTOM + detail::dense_height_max() + CARD_MARGIN)
        .max(COMPACT_LEAST_TILES_TOP)
        .max(COMPACT_LOW_ABOVE + low_card)
}

/// The height the compact list fills with whole rows when nothing is open,
/// so the room kept for the cards is not an empty band.
pub fn compact_list_band(low_card: f32) -> f32 {
    compact_tiles_top(low_card) - COMPACT_BELOW_LIST - COMPACT_ABOVE_LIST
}

/// Height of one list row in the given view.
pub fn row_height(kind: RowKind, compact: bool) -> f32 {
    match (kind, compact) {
        (RowKind::App | RowKind::Wsl, false) => ROW_PITCH,
        (RowKind::Sub, false) => 24.0,
        (RowKind::Reading, false) => 40.0,
        (RowKind::App | RowKind::Wsl, true) => 29.0,
        (RowKind::Sub, true) => 22.0,
        (RowKind::Reading, true) => 36.0,
    }
}

/// How the expanded panel fits a work area that may be shorter than [`EXPANDED_H`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// "Top apps" rows that fit at full size (the list scrolls beyond them).
    #[allow(dead_code)]
    pub rows: usize,
    /// Logical px removed from the panel height (the tiles and footer move up
    /// by the same amount).
    pub shrink: f32,
}

impl Layout {
    pub fn height(self) -> f32 {
        EXPANDED_H - self.shrink
    }
}

/// Height of the compact panel: what the rows need and the room the cards
/// need (`low_card`, see [`compact_tiles_top`]), never more than
/// [`COMPACT_MAX_H`] or the room (`avail_h`), never less than two rows. The
/// battery adds a row of its own under the small tiles; with nothing shown
/// at the bottom the rows are gone.
pub fn compact_height(rows: &[AppView], bottom: Bottom, low_card: f32, avail_h: f32) -> f32 {
    let list: f32 = rows.iter().map(|r| row_height(r.kind, true)).sum();
    let below = bottom.compact_h();
    let chrome = COMPACT_ABOVE_LIST + COMPACT_BELOW_LIST + below;
    let least = chrome + MIN_ROWS as f32 * row_height(RowKind::App, true);
    let cards = compact_tiles_top(low_card) + below;
    (chrome + list)
        .max(cards)
        .min(COMPACT_MAX_H)
        .min(avail_h)
        .max(least)
}

/// The height of the view itself (no Settings sheet).
pub fn view_height(
    view: PanelView,
    rows: &[AppView],
    bottom: Bottom,
    low_card: f32,
    avail_h: f32,
) -> f32 {
    match view {
        PanelView::Expanded => fit(avail_h, bottom).height(),
        PanelView::Compact => compact_height(rows, bottom, low_card, avail_h),
    }
}

/// The full height when it fits in `avail_h` logical px; else the tallest
/// panel that ends with a whole list row and fits, never fewer than
/// [`MIN_ROWS`]: header, tiles and footer always stay whole, the list gives
/// up rows instead.
pub fn fit(avail_h: f32, bottom: Bottom) -> Layout {
    let full = bottom.rows_full();
    if EXPANDED_H <= avail_h {
        return Layout {
            rows: full,
            shrink: 0.0,
        };
    }
    let height = |rows: usize| LIST_Y + rows as f32 * ROW_PITCH + bottom.below_list();
    let rows = (MIN_ROWS..=full)
        .rev()
        .find(|&r| height(r) <= avail_h)
        .unwrap_or(MIN_ROWS);
    Layout {
        rows,
        shrink: (EXPANDED_H - height(rows)).round().max(0.0),
    }
}

/// Recent percentages with the time they were read, for the two sparklines.
/// Readings come every 2 to 10 s, so the lines are drawn by time, not by count.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub cpu: VecDeque<(Instant, f32)>,
    pub mem: VecDeque<(Instant, f32)>,
}

impl History {
    pub fn push(&mut self, snap: &Snapshot, at: Instant) {
        push_capped(&mut self.cpu, at, snap.cpu_pct);
        let pct = if snap.mem_total == 0 {
            0.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            {
                (snap.mem_used as f64 / snap.mem_total as f64 * 100.0) as f32
            }
        };
        push_capped(&mut self.mem, at, pct);
    }
}

fn push_capped(q: &mut VecDeque<(Instant, f32)>, at: Instant, v: f32) {
    // Drop what has left the window (one sample beyond it stays, so the line
    // starts at the left edge), and never keep more than HISTORY.
    while q.len() > 1 && at.saturating_duration_since(q[1].0) > WINDOW {
        q.pop_front();
    }
    if q.len() == HISTORY {
        q.pop_front();
    }
    q.push_back((at, v));
}

/// What a "Top apps" row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    App,
    /// The head of a group: the WSL virtual machine, whose Linux programs
    /// follow as `Sub` rows. A head with sub items has a [`Fold`].
    Wsl,
    Sub,
    /// "Reading apps..." before the first scan has finished.
    Reading,
}

/// Whether a row has sub items to open and close, and which way it is now.
/// A row with sub items has a chevron, the toggle and, closed, a summary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fold {
    /// No sub items: no chevron.
    #[default]
    None,
    Closed,
    Open,
}

/// The id of the Linux machine's group, the key of its open state in the
/// settings file.
pub const GROUP_WSL: &str = "wsl";

/// The dot before a Linux row: a coding-agent session is busy or idle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dot {
    #[default]
    None,
    Idle,
    Busy,
}

/// One row of "Top apps", ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct AppView {
    pub kind: RowKind,
    pub letter: String,
    /// Red, green, blue of the icon tile.
    pub rgb: [u8; 3],
    pub name: String,
    pub detail: String,
    pub value: String,
    /// Bar length, 0 to 1, scaled to the top row.
    pub frac: f32,
    /// Executable path, for the real icon; `None` shows the colored letter.
    pub path: Option<String>,
    /// Sub rows: a coding agent.
    pub agent: bool,
    /// Sub rows: "x3" text when more than one process, else empty.
    pub count: String,
    /// Last row of a WSL group: a hairline closes it.
    pub group_end: bool,
    /// Sub rows: the product mark that replaces the letter, when one is known.
    pub mark: Option<Mark>,
    /// Session rows: busy or idle (a folded line is busy when one of them is).
    pub dot: Dot,
    /// Session rows that look like another one (same agent, same folder): how
    /// long the session has run, small, to tell them apart. Else empty.
    pub age: String,
    /// Sub rows that are dev servers: their port, small and muted, for example
    /// ":3000" or ":3000 +1" (the lowest and how many more); else empty.
    pub port: String,
    /// Head rows: the id of the group the following `Sub` rows belong to (the
    /// key of its saved open state); empty on every other row.
    pub group: String,
    /// Head rows: what the closed row says about its sub items, for example
    /// "14 programs \u{b7} 5 agents"; empty when there are none.
    pub summary: String,
    /// Head rows with sub items: closed or open (see [`fold_groups`]).
    pub fold: Fold,
}

/// Everything the panel shows, as plain data.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub alerts: Vec<Alert>,
    pub cpu_big: String,
    pub cpu_sub: String,
    /// Uptime reached a week: " \u{b7} restart?" follows in the warning color.
    pub cpu_restart: bool,
    pub cpu_line: String,
    pub cpu_fill: String,
    pub mem_big: String,
    pub mem_sub: String,
    pub mem_line: String,
    pub mem_fill: String,
    pub apps: Vec<AppView>,
    pub tiles: Tiles,
}

/// One current problem (see [`alerts`]): the alert line's words, also its
/// list row's title; the row's line of detail; its link and the card the
/// link opens (`detail::Card` as a number).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub detail: String,
    pub link: String,
    pub card: i32,
}

/// The bottom row of tiles (and the battery tile when there is a battery).
#[derive(Clone, Debug, PartialEq)]
pub struct Tiles {
    /// What the Graphics tile shows, one entry per starred card on the PC
    /// (see `stars`): the tile takes turns between them. Never empty: with
    /// no card, one entry says "Not reported".
    pub gpu: Vec<GpuTurn>,
    /// What the Drives tile shows, one entry per starred drive on the PC, as
    /// `gpu`; with no drive, one entry says "Not reported".
    pub drives: Vec<DriveTurn>,
    pub net_big: String,
    pub net_sub: String,
    /// The compact Network tile's figure: the down speed ("\u{2193} 1.7")
    /// and its unit, small after it ("MB/s").
    pub net_down: String,
    pub net_down_unit: String,
    pub battery: Option<BatteryView>,
}

/// One graphics card as the Graphics tile shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuTurn {
    /// The title: "Graphics", or with several cards in the PC the card's own
    /// ("RX 7800 XT", or "Built-in" for the processor's graphics).
    pub head: String,
    /// "17%", or "Not reported".
    pub big: String,
    /// Small after the percent: the temperature ("54 \u{b0}C"), "N/A" when
    /// the driver gives none; empty while the reading has no card details
    /// (a reading taken while the panel was hidden).
    pub temp: String,
    /// Video memory: "9.2 of 16 GB".
    pub sub: String,
    /// No reading: smaller text, no bar fill.
    pub missing: bool,
    pub frac: f32,
}

/// One drive as the Drives tile shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct DriveTurn {
    /// "C:" (empty with no drive), and the expanded tile's title ("Drive C:
    /// free", or "Drive" when none could be read).
    pub name: String,
    pub head: String,
    pub big: String,
    /// What the drive moves now ("3.2 MB/s"), or "idle".
    pub sub: String,
    pub missing: bool,
    pub frac: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatteryView {
    /// On battery at or under [`BATTERY_LOW`] percent: the bar takes the warning color.
    pub low: bool,
    pub big: String,
    pub sub: String,
    pub frac: f32,
}

/// Readings beyond the first panel half. Stand-in until `Snapshot` carries them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub gpus: Vec<Gpu>,
    /// The cards' temperatures and more; empty in a hidden reading.
    pub gpu_detail: Vec<pulse_readings::GpuDetail>,
    pub drives: Vec<Drive>,
    pub net_down_bps: u64,
    pub net_up_bps: u64,
    pub battery: Option<pulse_readings::Battery>,
}

impl Extra {
    /// Longest plausible figures, for checking that no tile text is cut off
    /// (PULSE_STRESS=1, a development knob). `drives` (at least one) is how
    /// many drives there are; the shown one has the widest letter.
    pub fn stress(drives: usize) -> Self {
        let gb = 1u64 << 30;
        let mut list = vec![Drive {
            name: "W:".into(),
            label: None,
            free: 999 * gb,
            total: 1000 * gb,
            read_bps: 600 * (1 << 20),
            write_bps: 399 * (1 << 20),
        }];
        // No C: among them: it is where an unset favorite lands on a real
        // PC, and the stress run shows W:, the widest letter.
        for b in (b'A'..=b'Z')
            .filter(|&b| b != b'W' && b != b'C')
            .take(drives.clamp(1, 25) - 1)
        {
            list.push(Drive {
                name: format!("{}:", char::from(b)),
                label: None,
                free: 1000 * gb,
                total: 1000 * gb,
                read_bps: 0,
                write_bps: 0,
            });
        }
        Self {
            gpus: stress_gpus(1),
            gpu_detail: Vec::new(),
            drives: list,
            net_down_bps: 999 * 1024,
            net_up_bps: 99 * (1 << 20) + (1 << 20) * 9 / 10,
            battery: Some(pulse_readings::Battery {
                pct: 100,
                plugged: false,
                mins_left: Some(5999),
            }),
        }
    }

    pub fn from_snapshot(s: &Snapshot) -> Self {
        Self {
            gpus: s.gpus.clone(),
            gpu_detail: s.gpu_detail.clone(),
            drives: s.drives.clone(),
            net_down_bps: s.net_down_bps,
            net_up_bps: s.net_up_bps,
            battery: s.battery.clone(),
        }
    }
}

/// Very long names in every place a name can outgrow its space: app names and
/// exe lines and Linux program labels (with the agent badge and a count). A development knob
/// (`PULSE_STRESS=1`), to check that every text ends in an ellipsis or wraps.
pub fn stress_snapshot(snap: &mut Snapshot) {
    let long = |name: &str, exe: &str, processes: u32, mem_gb: u64, cpu: f32| AppRow {
        name: name.into(),
        exe: exe.into(),
        processes,
        mem_bytes: mem_gb * (1 << 30),
        // The widest "Not in RAM" figure.
        out_bytes: 999 * (1 << 20),
        cpu_pct: cpu,
        path: None,
    };
    snap.cpu_pct = 92.0;
    // The most bars the Processor card draws, a long model name, wide counts.
    snap.cores = 64;
    snap.cpu = pulse_readings::CpuDetail {
        per_core: (0..64u8).map(|i| f32::from(i % 11) * 10.0).collect(),
        name: Some(
            "Intel Xeon Platinum 8490H 60-Core Processor with a very long model name @ 1.90GHz"
                .into(),
        ),
        physical: Some(32),
        speed_mhz: Some(5_999),
        base_mhz: Some(1_900),
    };
    snap.mem.processes = Some(12_345);
    snap.mem.threads = Some(234_567);
    snap.apps = vec![
        long(
            "Microsoft Visual Studio Code Insiders Extension Host (Preview)",
            "Code - Insiders - Extension Host Helper Renderer.exe",
            24,
            9,
            30.0,
        ),
        long("Chrome", "chrome.exe", 3, 6, 20.0),
        long(
            "Antimalware Service Executable with a very long name",
            "MsMpEng-long-name-for-the-stress-test-run.exe",
            1,
            3,
            10.0,
        ),
        long("Spotify", "Spotify.exe", 7, 2, 5.0),
    ];
    snap.apps_by_cpu = snap.apps.clone();
    snap.wsl = Some(Wsl {
        mem_bytes: 5 * (1 << 30),
        cpu_pct: 8.0,
        procs: vec![
            wsl_proc(&first_label(), false, 12, 900, 3.0),
            wsl_proc(
                "Program with an extremely long label indeed",
                false,
                123,
                800,
                2.0,
            ),
            wsl_proc(
                "python3: /home/user/projects/some/very/long/path/server.py",
                false,
                2,
                400,
                1.0,
            ),
            wsl_proc("rust-analyzer", false, 1, 300, 0.5),
            wsl_proc("chrome-headless-shell", false, 4, 200, 0.3),
        ],
        sessions: stress_sessions(),
        // Three digits, as on a PC with many agents.
        dev_servers: Some(128),
    });
    // Ports: five digits, and several ports on one row.
    for (p, ports) in snap.wsl.iter_mut().flat_map(|w| w.procs.iter_mut()).zip([
        vec![65535, 65534, 3000],
        vec![65535],
        vec![8000, 8001],
        vec![],
    ]) {
        p.ports = ports;
    }
}

/// Fourteen sessions: two busy, two in the same folder, one with a very long
/// folder name, one in the home folder, one without a readable folder, and
/// plenty of idle ones to fold.
fn stress_sessions() -> Vec<WslSession> {
    let make = |label: &str, folder: Option<&str>, mem_mb: u64, cpu: f32, busy: bool, run: u64| {
        WslSession {
            label: label.into(),
            folder: folder.map(Into::into),
            mem_bytes: mem_mb * (1 << 20),
            cpu_pct: cpu,
            busy,
            run_secs: Some(run),
            pid: 0,
        }
    };
    let mut v = vec![
        make("Claude Code", Some("pulse"), 640, 2.4, true, 2 * 3_600),
        make("Claude Code", Some("pulse"), 410, 0.0, false, 14 * 60),
        make(
            "Claude Code",
            Some("a-project-folder-with-an-extremely-long-name-for-the-stress-run"),
            380,
            1.1,
            true,
            50 * 3_600,
        ),
        make("Codex CLI", Some("~"), 300, 0.0, false, 90),
        make("Gemini CLI", None, 250, 0.0, false, 5 * 60),
    ];
    for i in 0..9 {
        v.push(make(
            "Claude Code",
            Some("shop-site"),
            200 - i * 5,
            0.0,
            false,
            (i + 1) * 600,
        ));
    }
    for (i, x) in v.iter_mut().enumerate() {
        x.pid = 100 + u32::try_from(i).unwrap_or(0);
    }
    v
}

/// Graphics cards with the widest figures (`PULSE_STRESS=1`, `PULSE_GPUS`
/// picks 0, 1 or 2 of them): 100% on compute, a long name, "95.9 of 96 GB";
/// the second card is nearly as busy, so the first is the one shown.
pub fn stress_gpus(cards: usize) -> Vec<Gpu> {
    let gb = |tenths: u64| tenths * (1 << 30) / 10;
    let card = |name: &str, busy: f32, lead: GpuEngine, used: u64, total: u64| Gpu {
        // Any distinct key will do.
        luid: name.len().try_into().unwrap_or(0),
        name: name.into(),
        busy_pct: Some(busy),
        lead: Some(lead),
        mem_used: Some(gb(used)),
        mem_total: Some(gb(total)),
    };
    [
        card(
            "NVIDIA GeForce RTX 4090 Laptop GPU with a very long name",
            100.0,
            GpuEngine::Compute,
            959,
            960,
        ),
        card("AMD Radeon RX 7800 XT", 99.0, GpuEngine::Copy, 159, 160),
    ]
    .into_iter()
    .take(cards)
    .collect()
}

/// The stress cards' detail, for the Graphics card's widest rows: the first
/// at 100 °C with a 110 °C hotspot, the second built in, sharing 15.9 GB.
pub fn stress_gpu_detail(gpus: &[Gpu]) -> Vec<pulse_readings::GpuDetail> {
    gpus.iter()
        .enumerate()
        .map(|(i, g)| pulse_readings::GpuDetail {
            luid: g.luid,
            temp_c: Some(if i == 0 { 100.0 } else { 99.0 }),
            hotspot_c: (i == 0).then_some(110.0),
            integrated: Some(i == 1),
            shared_used: Some(159 * (1 << 30) / 10),
        })
        .collect()
}

/// The first Linux label of the stress rows. `PULSE_STRESS_LEN=<n>` cuts or
/// repeats it to n characters, to sweep lengths around the point where the
/// name starts to be cut.
fn first_label() -> String {
    let base = "node: pool_entry-[turbopack-node]_";
    match std::env::var("PULSE_STRESS_LEN")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    {
        Some(n) => base.chars().cycle().take(n).collect(),
        None => base.into(),
    }
}

fn wsl_proc(label: &str, agent: bool, count: u32, mem_mb: u64, cpu: f32) -> WslProc {
    WslProc {
        label: label.into(),
        agent,
        count,
        mem_bytes: mem_mb * (1 << 20),
        cpu_pct: cpu,
        ports: Vec::new(),
    }
}

/// Processor use at or above this is "busy".
const CPU_BUSY: f32 = 85.0;
/// Memory use at or above this (percent) is "nearly full": the level picked
/// for the low memory alert, so the header, the tray icon and the alert all
/// turn at the same point. 90 until the settings are applied, and whenever
/// the alert is switched off.
static MEM_FULL: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(pulse_platform::DEFAULT_LOW_MEM_LEVEL);

/// Whether `MEM_FULL` is the alert's own level ("at your 90% alert level").
static MEM_ALERT_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Follows the low memory alert: its level, or the default when it is off.
pub fn set_mem_full_level(alert_level: Option<u8>) {
    MEM_FULL.store(
        alert_level.unwrap_or(pulse_platform::DEFAULT_LOW_MEM_LEVEL),
        std::sync::atomic::Ordering::Relaxed,
    );
    MEM_ALERT_ON.store(alert_level.is_some(), std::sync::atomic::Ordering::Relaxed);
}
/// A drive under this share free (percent) is "almost full" (round 11).
pub const DISK_LOW: u8 = 5;
/// On battery at or under this charge (percent) the battery bar warns.
const BATTERY_LOW: u8 = 15;
/// Uptime from which a restart is suggested.
const RESTART_AFTER_S: u64 = 7 * 86_400;

/// The current problems, for the alert line on the title row and its list
/// (preview round 11): memory nearly full, then each drive in order, nearly
/// full and then reporting errors. Empty when all is well: the title row
/// then shows only "Pulse".
pub fn alerts(snap: &Snapshot) -> Vec<Alert> {
    let level = MEM_FULL.load(std::sync::atomic::Ordering::Relaxed);
    let on = MEM_ALERT_ON.load(std::sync::atomic::Ordering::Relaxed);
    alerts_at(snap, level, on)
}

/// [`alerts`] with the memory level given, and whether it is the low memory
/// alert's own level (on) or the default (the alert switched off). Memory
/// counts as nearly full at the same rounded percent the alert uses.
#[allow(clippy::cast_precision_loss)]
pub fn alerts_at(snap: &Snapshot, mem_full: u8, alert_on: bool) -> Vec<Alert> {
    let mut out = Vec::new();
    if snap.mem_total > 0 && crate::alert::percent(snap.mem_used, snap.mem_total) >= mem_full {
        out.push(Alert {
            title: "Memory nearly full".into(),
            detail: format!(
                "{:.1} of {} GB in use, at {} {mem_full}% {}",
                snap.mem_used as f64 / GB,
                round_half_up(snap.mem_total as f64 / GB),
                if alert_on { "your" } else { "the" },
                if alert_on { "alert level" } else { "level" },
            ),
            link: "Open Memory \u{203a}".into(),
            card: detail::Card::Memory as i32,
        });
    }
    // Every drive, whether or not the Drive tile is shown.
    for d in &snap.drives {
        if d.free_under(DISK_LOW) {
            out.push(Alert {
                title: format!("Drive {} almost full", d.name),
                detail: format!(
                    "{} free of {}, under the {DISK_LOW}% warning level",
                    drive_size(d.free),
                    drive_size(d.total)
                ),
                link: "Open Drives \u{203a}".into(),
                card: detail::Card::Drives as i32,
            });
        }
        // An NVMe drive that reports a warning (read while the panel is open).
        if let Some(h) = snap
            .drive_detail
            .of(&d.name)
            .and_then(|i| i.health.as_ref())
            .filter(|h| !h.warnings().is_empty())
        {
            out.push(Alert {
                title: format!("Drive {} has errors", d.name),
                detail: format!(
                    "The drive reports {}; it may be failing",
                    lower_first(&detail::health_words(h))
                ),
                link: "Open Drives \u{203a}".into(),
                card: detail::Card::Drives as i32,
            });
        }
    }
    out
}

/// "Spare blocks low" in the middle of a sentence: "spare blocks low".
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_lowercase().chain(c).collect::<String>()
    })
}

/// Whether the tray icon warns: a problem the alert line shows, or the
/// processor busy (which the tray has always shown and the alert line, as
/// round 11 has it, does not).
pub fn warns(snap: &Snapshot) -> bool {
    snap.cpu_pct >= CPU_BUSY || !alerts(snap).is_empty()
}

/// The hover text of the tray icon, up to four lines.
#[allow(clippy::cast_precision_loss)]
pub fn tooltip(snap: &Snapshot) -> String {
    let mut lines = vec![format!(
        "CPU {}%  \u{b7}  RAM {:.1} / {} GB",
        round_half_up(f64::from(snap.cpu_pct)),
        snap.mem_used as f64 / GB,
        round_half_up(snap.mem_total as f64 / GB)
    )];
    if let Some(g) = snap.gpu_pct {
        lines.push(format!("GPU {}%", round_half_up(f64::from(g))));
    }
    lines.push(format!(
        "Net \u{2193} {}/s  \u{2191} {}/s",
        format_bytes(snap.net_down_bps),
        format_bytes(snap.net_up_bps)
    ));
    if let Some(b) = &snap.battery {
        lines.push(format!(
            "Battery {}% ({})",
            b.pct,
            if b.plugged {
                "plugged in"
            } else {
                "on battery"
            }
        ));
    }
    lines.join("\n")
}

/// Footer, left side (round 11): the shortcut's keys, one cap each, the
/// words after them, the tip that names the shortcut, and all of it in words
/// for assistive technology. With the shortcut off: no keys, no tip.
#[derive(Debug, PartialEq, Eq)]
pub struct Footer {
    pub keys: Vec<String>,
    pub words: &'static str,
    pub tip: String,
    pub said: String,
}

pub fn footer(hotkey: &str) -> Footer {
    let keys = shortcut_keys(hotkey);
    if keys.is_empty() {
        let words = "Click the tray icon to open Pulse";
        return Footer {
            keys,
            words,
            tip: String::new(),
            said: words.to_owned(),
        };
    }
    let named = keys_in_words(&keys);
    Footer {
        tip: format!("Press {named} together, from anywhere in Windows"),
        said: format!("{named}: open or close Pulse"),
        words: "open or close Pulse",
        keys,
    }
}

/// "Alt+Shift+P" as its keys: "Alt", "Shift", "P". The modifiers come first
/// and end in "+"; whatever follows is the key, even a "+" of its own.
pub fn shortcut_keys(hotkey: &str) -> Vec<String> {
    let mut rest = hotkey.trim();
    let mut keys = Vec::new();
    while let Some(m) = ["Ctrl+", "Alt+", "Shift+"]
        .into_iter()
        .find(|m| rest.len() > m.len() && rest.starts_with(m))
    {
        keys.push(m.trim_end_matches('+').to_owned());
        rest = &rest[m.len()..];
    }
    if !rest.is_empty() {
        keys.push(rest.to_owned());
    }
    keys
}

/// "Alt, Shift and P": round 11's words for the keys in a tip.
pub fn keys_in_words(keys: &[String]) -> String {
    match keys {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// Footer, right side.
pub fn updated_ago(secs: u64) -> String {
    format!("Updated {secs}s ago")
}

/// A tip's text as it wraps: a unit stays with its figure ("38 °C",
/// "1.9 MB/s") and a speed in one piece ("MB/s"), where the line breaker
/// would otherwise cut after the slash or between the figure and its unit.
pub fn glue_units(text: &str) -> String {
    let mut out = text.replace("/s", "/\u{2060}s");
    for unit in ["\u{b0}C", "B/", "KB/", "MB/", "GB/", "GB ", "GB.", "TB"] {
        out = out.replace(&format!(" {unit}"), &format!("\u{a0}{unit}"));
    }
    out
}

/// Share of the machine the processor bar is scaled against at least.
const CPU_BAR_FLOOR: f64 = 5.0;

/// The WSL machine is `vmmemWSL`; a plain `vmmem` is a Hyper-V or Sandbox
/// machine and stays an ordinary row.
fn is_wsl(a: &AppRow) -> bool {
    let exe = a.exe.strip_suffix(".exe").unwrap_or(&a.exe);
    exe.eq_ignore_ascii_case("vmmemwsl") || a.name == "WSL (Linux)"
}

/// Where the WSL row's penguin comes from.
fn wsl_icon() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\wsl.exe")
}

pub fn app_view(a: &AppRow, sort: Sort, wsl: Option<&Wsl>, max: f64) -> AppView {
    let base = a.exe.strip_suffix(".exe").unwrap_or(&a.exe);
    let wsl_row = wsl.is_some() && is_wsl(a);
    #[allow(clippy::cast_precision_loss)]
    let (value, amount) = match sort {
        Sort::Memory => (format_bytes(a.mem_bytes), a.mem_bytes as f64),
        Sort::Processor => (cpu_text(a.cpu_pct), f64::from(a.cpu_pct)),
    };
    AppView {
        kind: if wsl_row { RowKind::Wsl } else { RowKind::App },
        letter: a.name.chars().next().map(String::from).unwrap_or_default(),
        rgb: hsl_rgb(hue(base), 0.45, 0.45),
        name: a.name.clone(),
        detail: if wsl_row {
            wsl_detail(wsl)
        } else if a.processes > 1 {
            format!("{} \u{b7} {} processes", a.exe, a.processes)
        } else {
            a.exe.clone()
        },
        value,
        frac: (amount / max).clamp(0.0, 1.0) as f32,
        path: if wsl_row {
            Some(wsl_icon())
        } else {
            a.path.clone()
        },
        agent: false,
        count: String::new(),
        group_end: false,
        mark: None,
        dot: Dot::None,
        age: String::new(),
        port: String::new(),
        group: String::new(),
        summary: String::new(),
        fold: Fold::None,
    }
}

/// The head row's detail line when it is open: the dev server count (it is not
/// in the Linux rows, which show some of the programs) and "inside:" when
/// there are rows below. With a count the machine is "Linux VM": the bar
/// takes the right of the line, and the count must stay readable.
fn wsl_detail(wsl: Option<&Wsl>) -> String {
    let mut text = String::from("Linux virtual machine");
    if let Some(w) = wsl {
        if let Some(servers) = servers_text(w.server_count()) {
            text = String::from("Linux VM \u{b7} ");
            text.push_str(&servers);
        }
        if !w.procs.is_empty() {
            text.push_str(" \u{b7} inside:");
        }
    }
    text
}

/// "3 dev servers", or `None` for none (zero is not shown).
fn servers_text(n: u32) -> Option<String> {
    (n > 0).then(|| format!("{n} dev server{}", if n == 1 { "" } else { "s" }))
}

/// The port text of a Linux row: ":3000", or ":3000 +2" for several (the
/// lowest, then how many more). Empty without ports.
fn port_text(ports: &[u16]) -> String {
    match ports.iter().min() {
        None => String::new(),
        Some(low) if ports.len() == 1 => format!(":{low}"),
        Some(low) => format!(":{low} +{}", ports.len() - 1),
    }
}

fn cpu_text(pct: f32) -> String {
    format!("{pct:.1}%")
}

/// The row shown until the first scan of the apps has finished.
fn reading_row() -> AppView {
    AppView {
        kind: RowKind::Reading,
        letter: String::new(),
        rgb: [0, 0, 0],
        name: "Reading apps\u{2026}".into(),
        detail: String::new(),
        value: String::new(),
        frac: 0.0,
        path: None,
        agent: false,
        count: String::new(),
        group_end: false,
        mark: None,
        dot: Dot::None,
        age: String::new(),
        port: String::new(),
        group: String::new(),
        summary: String::new(),
        fold: Fold::None,
    }
}

/// Linux program rows shown under the WSL row.
const SUB_ROWS: usize = 6;

/// Share of the machine the Linux processor bars are scaled against at least.
const SUB_CPU_BAR_FLOOR: f64 = 1.0;

/// The Linux rows for the chosen sort, [`SUB_ROWS`] at most: first the
/// coding-agent sessions (see [`sessions`]: one row each, busy ones first, the
/// rest of many folded into one line), then the programs by memory, or by
/// processor (memory breaks ties), with the same value as the app rows above
/// them.
#[allow(clippy::cast_precision_loss)]
fn sub_rows(w: &Wsl, sort: Sort) -> Vec<AppView> {
    let lines = sessions::plan(&w.sessions, sort);
    let lookalikes = sessions::needs_age(&w.sessions);
    let mut procs: Vec<&WslProc> = w.procs.iter().collect();
    match sort {
        Sort::Memory => procs.sort_by(|a, b| {
            b.mem_bytes
                .cmp(&a.mem_bytes)
                .then_with(|| a.label.cmp(&b.label))
        }),
        Sort::Processor => procs.sort_by(|a, b| {
            b.cpu_pct
                .total_cmp(&a.cpu_pct)
                .then_with(|| b.mem_bytes.cmp(&a.mem_bytes))
                .then_with(|| a.label.cmp(&b.label))
        }),
    }
    procs.truncate(SUB_ROWS.saturating_sub(lines.len()));
    let amount = |bytes: u64, cpu: f32| match sort {
        Sort::Memory => bytes as f64,
        Sort::Processor => f64::from(cpu),
    };
    let text = |bytes: u64, cpu: f32| match sort {
        Sort::Memory => format_bytes(bytes),
        Sort::Processor => cpu_text(cpu),
    };
    let line_amount = |l: &Line<'_>| match l {
        Line::One(x) => amount(x.mem_bytes, x.cpu_pct),
        Line::Fold(f) => amount(f.mem_bytes, f.cpu_pct),
    };
    let top = lines
        .iter()
        .map(line_amount)
        .chain(procs.iter().map(|p| amount(p.mem_bytes, p.cpu_pct)))
        .fold(
            if sort == Sort::Memory {
                1.0
            } else {
                SUB_CPU_BAR_FLOOR
            },
            f64::max,
        );
    let tile = |label: &str| {
        let mark = marks::for_label(label);
        let rgb = mark.map_or_else(|| hsl_rgb(hue(label), 0.45, 0.45), |m| m.rgb);
        (
            mark,
            rgb,
            label.chars().next().map(String::from).unwrap_or_default(),
        )
    };
    let mut rows: Vec<AppView> = lines
        .iter()
        .map(|l| {
            let (name, label, dot, age, value, a) = match l {
                Line::One(x) => (
                    match &x.folder {
                        Some(f) => format!("{} \u{b7} {f}", x.label),
                        None => x.label.clone(),
                    },
                    x.label.as_str(),
                    if x.busy { Dot::Busy } else { Dot::Idle },
                    x.run_secs
                        .filter(|_| lookalikes.contains(&x.pid))
                        .map(sessions::age)
                        .unwrap_or_default(),
                    text(x.mem_bytes, x.cpu_pct),
                    line_amount(l),
                ),
                Line::Fold(f) => (
                    f.title(),
                    f.lead.as_str(),
                    if f.any_busy { Dot::Busy } else { Dot::Idle },
                    String::new(),
                    text(f.mem_bytes, f.cpu_pct),
                    line_amount(l),
                ),
            };
            let (mark, rgb, letter) = tile(label);
            AppView {
                kind: RowKind::Sub,
                letter,
                rgb,
                name,
                detail: String::new(),
                value,
                frac: (a / top).clamp(0.0, 1.0) as f32,
                path: None,
                agent: false,
                count: String::new(),
                group_end: false,
                mark,
                dot,
                age,
                port: String::new(),
                group: String::new(),
                summary: String::new(),
                fold: Fold::None,
            }
        })
        .collect();
    rows.extend(procs.into_iter().map(|p| {
        let (mark, rgb, letter) = tile(&p.label);
        AppView {
            kind: RowKind::Sub,
            letter,
            rgb,
            name: p.label.clone(),
            detail: String::new(),
            value: text(p.mem_bytes, p.cpu_pct),
            frac: (amount(p.mem_bytes, p.cpu_pct) / top).clamp(0.0, 1.0) as f32,
            path: None,
            agent: p.agent,
            count: if p.count > 1 {
                format!("\u{d7}{}", p.count)
            } else {
                String::new()
            },
            group_end: false,
            mark,
            dot: Dot::None,
            age: String::new(),
            port: port_text(&p.ports),
            group: String::new(),
            summary: String::new(),
            fold: Fold::None,
        }
    }));
    rows
}

/// The "Top apps" rows for the chosen sort: the apps, the WSL row when WSL
/// runs (in its sorted place, among the apps or between them) and its Linux
/// rows. Bars are scaled to the biggest row, WSL included.
#[allow(clippy::cast_precision_loss)]
pub fn app_rows(snap: &Snapshot, sort: Sort) -> Vec<AppView> {
    let apps = match sort {
        Sort::Memory => &snap.apps,
        Sort::Processor => &snap.apps_by_cpu,
    };
    if apps.is_empty() {
        return vec![reading_row()];
    }
    let wsl = snap.wsl.as_ref();
    let amount = |a: &AppRow| match sort {
        Sort::Memory => a.mem_bytes as f64,
        Sort::Processor => f64::from(a.cpu_pct),
    };
    let extra = match wsl {
        Some(_) if !apps.iter().any(is_wsl) => wsl.map(|w| AppRow {
            name: "WSL (Linux)".into(),
            exe: "vmmemWSL".into(),
            processes: 1,
            mem_bytes: w.mem_bytes,
            out_bytes: 0,
            cpu_pct: w.cpu_pct,
            path: None,
        }),
        _ => None,
    };
    let mut list: Vec<&AppRow> = apps.iter().collect();
    if let Some(e) = &extra {
        let at = list
            .iter()
            .position(|a| amount(a) < amount(e))
            .unwrap_or(list.len());
        list.insert(at, e);
    }
    let max = list.iter().map(|a| amount(a)).fold(
        if sort == Sort::Memory {
            1.0
        } else {
            CPU_BAR_FLOOR
        },
        f64::max,
    );
    let mut rows = Vec::new();
    for a in list {
        let mut row = app_view(a, sort, wsl, max);
        let is_wsl_row = row.kind == RowKind::Wsl;
        if let (true, Some(w)) = (is_wsl_row, wsl) {
            GROUP_WSL.clone_into(&mut row.group);
            row.summary = wsl_summary(w);
        }
        rows.push(row);
        if let (true, Some(w)) = (is_wsl_row, wsl) {
            rows.extend(sub_rows(w, sort));
            if let Some(last) = rows.last_mut().filter(|r| r.kind == RowKind::Sub) {
                last.group_end = true;
            }
        }
    }
    rows
}

/// What the panel is asked to show: the sort, the view, and which groups of
/// rows are open in that view.
#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub sort: Sort,
    pub view: PanelView,
    pub open: GroupsOpen,
    /// Which bottom tiles are shown.
    pub shown: TilesShown,
    /// The stars and the system drive behind the Drives and Graphics tiles.
    pub picks: Picks,
    /// The tallest compact card the bottom tiles on show open (see
    /// [`Bottom::low_card`]): the compact list fills the room kept for it.
    pub low_card: f32,
}

/// What decides which drives and which cards the tiles show, besides what
/// the PC has: the saved stars (see `stars`) and the drive the system runs
/// from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picks {
    pub drives: Vec<String>,
    pub cards: Vec<pulse_platform::CardChoice>,
    pub system_drive: Option<String>,
    /// The graphics cards switched off in Settings (they leave the tile).
    pub hidden_cards: Vec<pulse_platform::CardChoice>,
    /// "Graphics temperature" in Settings: off, the tile shows none.
    pub gpu_temp: bool,
}

impl Default for Picks {
    fn default() -> Self {
        Self {
            drives: Vec::new(),
            cards: Vec::new(),
            system_drive: None,
            hidden_cards: Vec::new(),
            gpu_temp: true,
        }
    }
}

impl Mode {
    /// Whether group `id` is open in this mode's view.
    pub fn is_open(&self, id: &str) -> bool {
        self.open.is_open(self.view, id)
    }
}

#[cfg(test)]
impl Mode {
    /// The expanded view sorted by `sort`, every group open.
    pub fn expanded(sort: Sort) -> Self {
        Self {
            sort,
            view: PanelView::Expanded,
            open: GroupsOpen::default(),
            shown: TilesShown::default(),
            picks: Picks::default(),
            low_card: 0.0,
        }
    }
}

/// "14 programs \u{b7} 5 agents \u{b7} 3 dev servers": the Linux programs that are not coding agents,
/// counted by their process count, and the coding-agent sessions (each agent
/// is counted once however many helper processes it has, so the two numbers
/// never overlap), and the dev servers (counted from all Linux processes; left
/// out when none or unknown). Parts that are zero are left out; nothing
/// running inside: empty.
pub fn wsl_summary(w: &Wsl) -> String {
    let [programs, agents, servers] = summary_parts(w);
    join_parts([programs, agents, servers])
}

/// The compact row's summary: the same parts, the newest and most useful
/// first, because the row has room for about 30 characters and the end is
/// what ends in an ellipsis ("3 dev servers \u{b7} 5 agents \u{b7} 18 progr...").
fn wsl_summary_compact(w: &Wsl) -> String {
    let [programs, agents, servers] = summary_parts(w);
    join_parts([servers, agents, programs])
}

/// Programs, agents and dev servers as text, each `None` at zero.
fn summary_parts(w: &Wsl) -> [Option<String>; 3] {
    let programs: u32 = w.procs.iter().map(|p| p.count.max(1)).sum();
    let agents = u32::try_from(w.agent_count()).unwrap_or(u32::MAX);
    let noun = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    [
        (programs > 0).then(|| noun(programs, "program", "programs")),
        (agents > 0).then(|| noun(agents, "agent", "agents")),
        servers_text(w.server_count()),
    ]
}

fn join_parts(parts: [Option<String>; 3]) -> String {
    parts
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// Applies the open or closed state of every group: a head row with sub items
/// gets its [`Fold`] and, closed, its summary in place of the detail line
/// and no sub rows below it. `summary_when_open` keeps the summary on an open
/// head too (the compact view has no room for the long detail).
pub fn fold_groups(
    rows: Vec<AppView>,
    is_open: &dyn Fn(&str) -> bool,
    summary_when_open: bool,
) -> Vec<AppView> {
    let mut out = Vec::with_capacity(rows.len());
    let mut hidden = false;
    for mut r in rows {
        if r.kind == RowKind::Sub {
            if !hidden {
                out.push(r);
            }
            continue;
        }
        hidden = false;
        if !r.group.is_empty() && !r.summary.is_empty() {
            let open = is_open(&r.group);
            r.fold = if open { Fold::Open } else { Fold::Closed };
            hidden = !open;
            if hidden || summary_when_open {
                r.detail.clone_from(&r.summary);
            }
        }
        out.push(r);
    }
    out
}

/// The expanded view's rows: every app, the Linux row where its sort puts
/// it and, when its group is open, the Linux programs under it.
pub fn expanded_rows(snap: &Snapshot, sort: Sort, is_open: &dyn Fn(&str) -> bool) -> Vec<AppView> {
    fold_groups(app_rows(snap, sort), is_open, false)
}

/// The compact view's rows, filled: [`compact_rows`] with as many more apps
/// as it takes for the list to reach [`compact_list_band`] (whole rows, the
/// last may end just past it), as long as there are apps left.
pub fn compact_rows_filled(
    snap: &Snapshot,
    sort: Sort,
    is_open: &dyn Fn(&str) -> bool,
    low_card: f32,
) -> Vec<AppView> {
    let band = compact_list_band(low_card);
    let mut n = COMPACT_APPS;
    loop {
        let rows = compact_rows(snap, sort, is_open, n);
        let h: f32 = rows.iter().map(|r| row_height(r.kind, true)).sum();
        let apps = rows.iter().filter(|r| r.kind == RowKind::App).count();
        if h >= band || apps < n {
            return rows;
        }
        n += 1;
    }
}

/// The compact view's rows: the `apps` biggest apps for the sort, then one
/// Linux row (always last, with its counts and a chevron) and, when the list
/// is open, the Linux programs under it. Built from [`app_rows`], so the
/// values, bars and the Linux rows are the same as in the expanded view.
pub fn compact_rows(
    snap: &Snapshot,
    sort: Sort,
    is_open: &dyn Fn(&str) -> bool,
    apps_n: usize,
) -> Vec<AppView> {
    let mut apps = Vec::new();
    let mut head = None;
    let mut subs = Vec::new();
    for r in app_rows(snap, sort) {
        match r.kind {
            RowKind::Wsl => head = Some(r),
            RowKind::Sub => subs.push(r),
            _ => apps.push(r),
        }
    }
    apps.truncate(apps_n.max(1));
    if let Some(mut h) = head {
        if let Some(w) = &snap.wsl {
            h.summary = wsl_summary_compact(w);
        }
        apps.push(h);
        // No closing hairline: the Linux list is the end of the compact list.
        for s in &mut subs {
            s.group_end = false;
        }
        apps.extend(subs);
    }
    fold_groups(apps, is_open, true)
}

#[allow(clippy::cast_precision_loss)]
pub fn build(snap: &Snapshot, extra: &Extra, hist: &History, mode: &Mode, now: Instant) -> View {
    let sort = mode.sort;
    let used = snap.mem_used as f64;
    let total = snap.mem_total as f64;
    let (cpu_line, cpu_fill) = sparkline(&hist.cpu, now);
    let (mem_line, mem_fill) = sparkline(&hist.mem, now);
    View {
        alerts: alerts(snap),
        cpu_big: format!("{}%", round_half_up(f64::from(snap.cpu_pct))),
        // The tile is 149 px wide: with " \u{b7} restart?" after it there is only
        // room for the uptime, so the core count gives way.
        cpu_sub: if snap.uptime_s >= RESTART_AFTER_S {
            format!("up {}", uptime(snap.uptime_s))
        } else {
            // Physical cores, as the Processor card counts them; the logical
            // processors only when the open panel has not read them.
            format!(
                "{} cores \u{b7} up {}",
                snap.cpu.physical.unwrap_or(snap.cores),
                uptime(snap.uptime_s)
            )
        },
        cpu_restart: snap.uptime_s >= RESTART_AFTER_S,
        cpu_line,
        cpu_fill,
        mem_big: format!("{:.1} GB", used / GB),
        mem_sub: format!(
            "of {} GB \u{b7} {}%",
            round_half_up(total / GB),
            round_half_up(if total > 0.0 {
                used / total * 100.0
            } else {
                0.0
            })
        ),
        mem_line,
        mem_fill,
        apps: match mode.view {
            PanelView::Expanded => expanded_rows(snap, sort, &|id| mode.is_open(id)),
            PanelView::Compact => {
                compact_rows_filled(snap, sort, &|id| mode.is_open(id), mode.low_card)
            }
        },
        tiles: tiles(extra, &mode.picks),
    }
}

/// A card's title, as the Graphics card's legend and the tile name it: the
/// processor's own graphics are "Built-in", any other card its short name.
pub fn card_title(g: &Gpu, detail: &[pulse_readings::GpuDetail]) -> String {
    if pulse_readings::gpu_detail(detail, g.luid).is_some_and(|d| d.integrated == Some(true)) {
        "Built-in".to_owned()
    } else if g.name.is_empty() {
        "Graphics card".to_owned()
    } else {
        short_gpu_name(&g.name)
    }
}

/// One graphics card in Settings' "Graphics cards" row (round 11): its name,
/// whether it is built into the processor, shown (its Show switch), on the
/// tile (its star), the last starred one shown (its star stays) and the last
/// card shown (its switch stays on).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetCardView {
    pub name: String,
    pub built_in: bool,
    pub shown: bool,
    pub star: bool,
    pub star_last: bool,
    pub show_last: bool,
}

/// Every graphics card the PC has, for Settings' "Graphics cards" row.
pub fn set_cards(
    gpus: &[Gpu],
    detail: &[pulse_readings::GpuDetail],
    picks: &Picks,
) -> Vec<SetCardView> {
    let visible = stars::visible_cards(gpus, &picks.hidden_cards);
    let on_tile = stars::shown_cards(gpus, &picks.cards, &picks.hidden_cards);
    gpus.iter()
        .enumerate()
        .map(|(i, g)| {
            let shown = visible.contains(&i);
            let star = shown && on_tile.iter().any(|s| std::ptr::eq(*s, g));
            SetCardView {
                name: if g.name.is_empty() {
                    "Graphics card".to_owned()
                } else {
                    g.name.clone()
                },
                built_in: pulse_readings::gpu_detail(detail, g.luid)
                    .is_some_and(|d| d.integrated == Some(true)),
                shown,
                star,
                star_last: star && on_tile.len() == 1,
                show_last: shown && visible.len() == 1,
            }
        })
        .collect()
}

/// A card's temperature for its tile: "54 \u{b0}C", "N/A" when the driver
/// gives none, and nothing while the reading has no card details at all.
pub fn tile_temp(g: &Gpu, detail: &[pulse_readings::GpuDetail]) -> String {
    if detail.is_empty() {
        return String::new();
    }
    pulse_readings::gpu_detail(detail, g.luid)
        .and_then(|d| d.temp_c)
        .map_or_else(|| "N/A".to_owned(), |c| format!("{c:.0} \u{b0}C"))
}

/// One card on the Graphics tile. `many`: more than one card is shown (the
/// title names the card); `temp`: "Graphics temperature" is on.
fn gpu_turn(g: &Gpu, x: &Extra, many: bool, temp: bool) -> GpuTurn {
    let busy = g.busy_pct;
    GpuTurn {
        head: if many {
            card_title(g, &x.gpu_detail)
        } else {
            "Graphics".into()
        },
        big: busy.map_or_else(
            || "Not reported".into(),
            |b| format!("{}%", round_half_up(f64::from(b))),
        ),
        temp: if busy.is_some() && temp {
            tile_temp(g, &x.gpu_detail)
        } else {
            String::new()
        },
        sub: video_memory(g.mem_used, g.mem_total),
        missing: busy.is_none(),
        frac: busy.map_or(0.0, |b| (b / 100.0).clamp(0.0, 1.0)),
    }
}

fn drive_turn(d: &Drive) -> DriveTurn {
    let moved = d.read_bps.saturating_add(d.write_bps);
    DriveTurn {
        name: d.name.clone(),
        head: format!("Drive {} free", d.name),
        big: drive_size(d.free),
        sub: if moved == 0 {
            "idle".to_owned()
        } else {
            format!("{}/s", format_bytes_at(moved, 10.0))
        },
        missing: false,
        frac: d.used_share(),
    }
}

fn tiles(x: &Extra, picks: &Picks) -> Tiles {
    // The tiles show the starred drives and cards; a nearly full drive is the
    // header line's to report, the tile keeps the Drives color.
    let many = stars::visible_cards(&x.gpus, &picks.hidden_cards).len() > 1;
    let mut gpu: Vec<GpuTurn> = stars::shown_cards(&x.gpus, &picks.cards, &picks.hidden_cards)
        .into_iter()
        .map(|g| gpu_turn(g, x, many, picks.gpu_temp))
        .collect();
    if gpu.is_empty() {
        gpu.push(GpuTurn {
            head: "Graphics".into(),
            big: "Not reported".into(),
            temp: String::new(),
            sub: String::new(),
            missing: true,
            frac: 0.0,
        });
    }
    let mut drives: Vec<DriveTurn> =
        stars::shown_drives(&x.drives, &picks.drives, picks.system_drive.as_deref())
            .into_iter()
            .map(drive_turn)
            .collect();
    if drives.is_empty() {
        drives.push(DriveTurn {
            name: String::new(),
            head: "Drive".into(),
            big: "Not reported".into(),
            sub: String::new(),
            missing: true,
            frac: 0.0,
        });
    }
    let down = format_bytes(x.net_down_bps);
    let (down_n, down_unit) = down.rsplit_once(' ').unwrap_or((down.as_str(), ""));
    Tiles {
        gpu,
        drives,
        net_big: format!("\u{2193} {down}/s"),
        net_sub: format!("\u{2191} {}/s", format_bytes(x.net_up_bps)),
        net_down: format!("\u{2193} {down_n}"),
        net_down_unit: format!("{down_unit}/s"),
        battery: x.battery.as_ref().map(|b| BatteryView {
            low: !b.plugged && b.pct <= BATTERY_LOW,
            big: format!("{}%", b.pct),
            sub: battery_words(b),
            frac: f32::from(b.pct.min(100)) / 100.0,
        }),
    }
}

/// After the battery's percent, as round 11: "plugged in", "on battery", or
/// with Windows' estimate "on battery, 3 h left" (whole hours from an hour
/// on, minutes under it).
pub fn battery_words(b: &pulse_readings::Battery) -> String {
    match (b.plugged, b.mins_left) {
        (true, _) => "plugged in".to_owned(),
        (false, None) => "on battery".to_owned(),
        (false, Some(m)) if m < 60 => format!("on battery, {m} min left"),
        (false, Some(m)) => format!("on battery, {} h left", (m + 30) / 60),
    }
}

/// "9.2 of 16 GB"; under 2 GB of total the total has a decimal too ("0.1 of
/// 0.5 GB"). Only the use when the total is unknown ("9.2 GB used"), empty
/// when neither is known.
#[allow(clippy::cast_precision_loss)]
pub fn video_memory(used: Option<u64>, total: Option<u64>) -> String {
    let gb = |b: u64| b as f64 / GB;
    let one = |v: f64| {
        if v >= 99.95 {
            format!("{}", round_half_up(v))
        } else {
            format!("{v:.1}")
        }
    };
    match (used, total) {
        (Some(u), Some(t)) if t > 0 => {
            let t = gb(t);
            let total = if t >= 2.0 {
                round_half_up(t).to_string()
            } else {
                format!("{t:.1}")
            };
            format!("{} of {total} GB", one(gb(u)))
        }
        (Some(u), _) => format!("{} GB used", one(gb(u))),
        (None, _) => String::new(),
    }
}

/// A card's name without the maker and brand words that every card of that
/// maker shares: "AMD Radeon RX 7800 XT" is "RX 7800 XT", "NVIDIA GeForce
/// RTX 4090" is "RTX 4090", "Intel(R) UHD Graphics 770" is "UHD Graphics 770".
/// A brand stays when only generic words follow ("Radeon Graphics").
pub fn short_gpu_name(name: &str) -> String {
    let clean = name
        .replace("(TM)", "")
        .replace("(tm)", "")
        .replace("(R)", "")
        .replace("(r)", "")
        .replace(['\u{2122}', '\u{ae}'], "");
    let mut words: Vec<&str> = clean.split_whitespace().collect();
    let maker = ["amd", "ati", "nvidia", "intel"];
    if words.len() > 1 && maker.contains(&words[0].to_ascii_lowercase().as_str()) {
        words.remove(0);
    }
    let brand = ["radeon", "geforce"];
    if words.len() > 1
        && brand.contains(&words[0].to_ascii_lowercase().as_str())
        && words[1..]
            .iter()
            .any(|w| w.chars().any(|c| c.is_ascii_digit()))
    {
        words.remove(0);
    }
    if words.is_empty() {
        name.trim().to_owned()
    } else {
        words.join(" ")
    }
}

pub fn round_half_up(v: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    {
        (v + 0.5).floor() as i64
    }
}

/// "3d 4h" like the reference; under a day it is "4h 12m".
pub fn uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs / 3_600 % 24, secs / 60 % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else {
        format!("{h}h {m}m")
    }
}

/// The reference page's `fb`: 1024 steps, one decimal under 100.
#[allow(clippy::cast_precision_loss)]
pub fn format_bytes(bytes: u64) -> String {
    format_bytes_at(bytes, 100.0)
}

/// A drive's size or free space: as [`format_bytes`] under 1,000 GB, and in
/// TB with one decimal from there ("1.8 TB"). The Drive tile, the compact
/// footer and the Drives card all write drive sizes this way.
pub fn drive_size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let gib = bytes as f64 / f64::from(1u32 << 30);
    if gib >= 999.95 {
        format!("{:.1} TB", gib / 1024.0)
    } else {
        format_bytes(bytes)
    }
}

/// Like `format_bytes`, with whole numbers from `whole_from` up (10 for rates).
/// The figure is rounded first and the unit chosen after, so 999.6 KB reads
/// "1.0 MB" and 99.96 MB reads "100 MB", never "1000 KB" or "100.0 MB".
#[allow(clippy::cast_precision_loss)]
fn format_bytes_at(bytes: u64, whole_from: f64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut b = bytes as f64;
    let mut i = 0;
    while b >= 1000.0 && i < 3 {
        b /= 1024.0;
        i += 1;
    }
    loop {
        let whole = round_half_up(b);
        if i > 0 && i < 3 && whole >= 1000 {
            b /= 1024.0;
            i += 1;
            continue;
        }
        let tenth = (b * 10.0 + 0.5).floor() / 10.0;
        return if i == 0 || tenth >= whole_from {
            format!("{whole} {}", UNITS[i])
        } else {
            format!("{tenth:.1} {}", UNITS[i])
        };
    }
}

/// The reference page's `hue`: a 31-multiplier string hash over UTF-16 units.
pub fn hue(name: &str) -> f32 {
    let mut h: u32 = 0;
    for c in name.encode_utf16() {
        h = (h * 31 + u32::from(c)) % 360;
    }
    #[allow(clippy::cast_precision_loss)]
    {
        h as f32
    }
}

pub fn hsl_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let q = |v: f32| ((v + m) * 255.0).round() as u8;
    [q(r), q(g), q(b)]
}

/// Sparkline as two SVG path strings (line, and the closed area under it).
/// Each sample sits at its age: the right edge is `now`, the left edge is
/// [`WINDOW`] ago, so samples taken every 10 s are spread, not bunched.
#[allow(clippy::cast_precision_loss)]
pub fn sparkline(values: &VecDeque<(Instant, f32)>, now: Instant) -> (String, String) {
    let x_of = |at: Instant| {
        let age = now.saturating_duration_since(at).as_secs_f32();
        (1.0 - age / WINDOW.as_secs_f32()) * FIG_W
    };
    let points: Vec<(f32, f32)> = values
        .iter()
        .filter(|(at, _)| x_of(*at) >= 0.0)
        .map(|&(at, v)| {
            let y = FIG_H - 2.0 - (v / 100.0).clamp(0.0, 1.0) * (FIG_H - 5.0);
            (x_of(at), y)
        })
        .collect();
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return (String::new(), String::new());
    };
    let mut line = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        let _ = write!(line, "{}{x:.2} {y:.2} ", if i == 0 { "M" } else { "L" });
    }
    let mut fill = line.clone();
    let _ = write!(fill, "L{:.2} {FIG_H} L{:.2} {FIG_H} Z", last.0, first.0);
    (line.trim_end().to_owned(), fill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_readings::{Sample, Source};

    #[test]
    fn bytes_match_the_reference_page() {
        assert_eq!(format_bytes(2100 * (1 << 20)), "2.1 GB");
        assert_eq!(format_bytes(622 * (1 << 20)), "622 MB");
        assert_eq!(format_bytes(184 * (1 << 20)), "184 MB");
        assert_eq!(format_bytes(900), "900 B");
        assert_eq!(format_bytes(5 << 30), "5.0 GB");
    }

    #[test]
    fn hue_matches_the_reference_page() {
        // JS: for (const c of 'chrome') h = (h * 31 + c.charCodeAt(0)) % 360
        assert!((hue("chrome") - 98.0).abs() < f32::EPSILON);
        assert_eq!(hsl_rgb(0.0, 0.0, 0.5), [128, 128, 128]);
    }

    #[test]
    fn uptime_reads_like_the_design() {
        assert_eq!(uptime(3 * 86_400 + 4 * 3_600 + 5), "3d 4h");
        assert_eq!(uptime(3_600 * 2 + 60 * 7), "2h 7m");
    }

    fn at(t0: Instant, secs: u64) -> Instant {
        t0 + Duration::from_secs(secs)
    }

    #[test]
    fn sparkline_right_aligns_a_short_history() {
        let t0 = Instant::now();
        let v: VecDeque<(Instant, f32)> = [(t0, 0.0), (at(t0, 2), 100.0)].into();
        let (line, fill) = sparkline(&v, at(t0, 2));
        assert!(line.starts_with("M147.34 32.00 L149.00 3.00"), "{line}");
        assert!(fill.ends_with("L149.00 34 L147.34 34 Z"), "{fill}");
        assert_eq!(
            sparkline(&VecDeque::new(), t0),
            (String::new(), String::new())
        );
    }

    #[test]
    fn sparkline_is_drawn_by_time_not_by_count() {
        let t0 = Instant::now();
        // Samples 10 s apart (hidden refresh) are 10/180 of the width apart.
        let slow: VecDeque<(Instant, f32)> =
            [(t0, 50.0), (at(t0, 10), 50.0), (at(t0, 20), 50.0)].into();
        let (line, _) = sparkline(&slow, at(t0, 20));
        let xs: Vec<f32> = line
            .split(['M', 'L'])
            .filter(|p| !p.is_empty())
            .map(|p| p.split_whitespace().next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(xs.len(), 3);
        let gap = FIG_W * 10.0 / 180.0;
        assert!((xs[2] - FIG_W).abs() < 0.01);
        assert!((xs[2] - xs[1] - gap).abs() < 0.02, "{xs:?}");
        assert!((xs[1] - xs[0] - gap).abs() < 0.02, "{xs:?}");
        // Samples older than three minutes are not drawn.
        let old: VecDeque<(Instant, f32)> = [(t0, 50.0), (at(t0, 200), 50.0)].into();
        let (line, _) = sparkline(&old, at(t0, 200));
        assert_eq!(line.matches('L').count(), 0, "{line}");
        assert!(line.starts_with("M149.00"), "{line}");
        // The left edge is exactly three minutes ago.
        let edge: VecDeque<(Instant, f32)> = [(t0, 50.0), (at(t0, 180), 50.0)].into();
        assert!(sparkline(&edge, at(t0, 180)).0.starts_with("M0.00"));
    }

    #[test]
    fn history_is_capped_and_forgets_what_left_the_window() {
        let mut h = History::default();
        let snap = Sample::default().read(true);
        let t0 = Instant::now();
        for i in 0..HISTORY as u64 + 10 {
            h.push(&snap, at(t0, i));
        }
        assert_eq!(h.cpu.len(), HISTORY);
        assert_eq!(h.mem.len(), HISTORY);
        // Slow samples: only the window (plus one beyond it) is kept.
        let mut h = History::default();
        for i in 0..40 {
            h.push(&snap, at(t0, i * 10));
        }
        assert!(h.cpu.len() <= 20, "{}", h.cpu.len());
        let newest = h.cpu.back().unwrap().0;
        let oldest = h.cpu.front().unwrap().0;
        assert!(newest - oldest >= WINDOW);
        assert!(newest - oldest <= WINDOW + Duration::from_secs(10));
    }

    fn sample() -> Snapshot {
        Sample::default().read(true)
    }

    #[test]
    fn view_of_the_sample_lists_apps_then_the_wsl_group() {
        let snap = sample();
        let mut h = History::default();
        let now = Instant::now();
        h.push(&snap, now);
        let v = build(
            &snap,
            &Extra::from_snapshot(&snap),
            &h,
            &Mode::expanded(Sort::Memory),
            now,
        );
        // 6 apps, the WSL row (biggest, so first), then its Linux rows.
        assert_eq!(v.apps.len(), 6 + 1 + SUB_ROWS);
        assert_eq!(v.apps[0].kind, RowKind::Wsl);
        assert!((v.apps[0].frac - 1.0).abs() < f32::EPSILON);
        let chrome = v.apps.iter().find(|a| a.name == "Google Chrome").unwrap();
        assert_eq!(chrome.detail, "chrome.exe \u{b7} 24 processes");
        assert!(chrome.frac < 1.0);
        assert!(v.apps.iter().any(|a| a.detail == "obs64.exe"));
        assert_eq!(v.mem_sub, "of 32 GB \u{b7} 43%");
        // 8 cores, 16 logical processors: the tile counts cores.
        assert_eq!(v.cpu_sub, "8 cores \u{b7} up 3d 4h");
        assert!(!v.cpu_restart);
        assert_eq!(v.tiles.drives[0].big, "296 GB");
        assert!(
            v.tiles.net_big.starts_with("\u{2193} ") && v.tiles.net_sub.starts_with("\u{2191} ")
        );
        assert!(!v.tiles.gpu[0].missing);
    }

    #[test]
    fn memory_sort_shows_sizes_and_processor_sort_shows_percent() {
        let snap = sample();
        let mem = app_rows(&snap, Sort::Memory);
        assert!(mem[0].value.ends_with("GB"), "{}", mem[0].value);
        let first_app = mem.iter().find(|r| r.kind == RowKind::App).unwrap();
        assert_eq!(first_app.name, snap.apps[0].name);
        let cpu = app_rows(&snap, Sort::Processor);
        assert_eq!(cpu[0].name, snap.apps_by_cpu[0].name);
        assert!(cpu[0].value.ends_with('%') && cpu[0].value.contains('.'));
        assert!((cpu[0].frac - 1.0).abs() < 1e-6 || cpu[0].frac > 0.0);
    }

    #[test]
    fn processor_bars_are_scaled_against_at_least_five_percent() {
        let mut snap = sample();
        for a in &mut snap.apps_by_cpu {
            a.cpu_pct *= 0.1;
        }
        snap.wsl = None;
        let top = snap.apps_by_cpu[0].cpu_pct;
        assert!(top < 5.0);
        let rows = app_rows(&snap, Sort::Processor);
        assert!((rows[0].frac - top / 5.0).abs() < 1e-5, "{}", rows[0].frac);
    }

    #[test]
    fn wsl_is_listed_once_with_its_linux_rows() {
        let snap = sample();
        let rows = app_rows(&snap, Sort::Memory);
        let wsl_rows: Vec<_> = rows.iter().filter(|r| r.kind == RowKind::Wsl).collect();
        assert_eq!(wsl_rows.len(), 1);
        let w = wsl_rows[0];
        assert_eq!(w.name, "WSL (Linux)");
        assert_eq!(w.detail, "Linux VM \u{b7} 3 dev servers \u{b7} inside:");
        assert!(w.path.as_deref().is_some_and(|p| p.ends_with("wsl.exe")));
        let subs: Vec<_> = rows.iter().filter(|r| r.kind == RowKind::Sub).collect();
        // Sessions first (3 rows and a fold), then the biggest programs.
        assert_eq!(subs.len(), SUB_ROWS);
        assert!(subs[..4].iter().all(|r| r.dot != Dot::None && !r.agent));
        assert!(subs[4..].iter().all(|r| r.dot == Dot::None && !r.agent));
        assert_eq!(subs[4].name, "VS Code server");
        assert_eq!(subs[4].count, "\u{d7}6");
        assert_eq!(rows.iter().filter(|r| r.group_end).count(), 1);
        // Sub rows come right after the WSL row, the last one closes the group.
        let at = rows.iter().position(|r| r.kind == RowKind::Wsl).unwrap();
        let n = subs.len();
        assert!(rows[at + 1..=at + n].iter().all(|r| r.kind == RowKind::Sub));
        assert!(rows[at + n].group_end);
    }

    #[test]
    fn wsl_already_among_the_apps_is_not_added_twice_and_stays_in_place() {
        let mut snap = sample();
        snap.apps[1] = AppRow {
            name: "WSL (Linux)".into(),
            exe: "vmmemWSL".into(),
            mem_bytes: snap.apps[1].mem_bytes,
            ..snap.apps[1].clone()
        };
        let rows = app_rows(&snap, Sort::Memory);
        assert_eq!(rows.iter().filter(|r| r.kind == RowKind::Wsl).count(), 1);
        assert_eq!(rows[1].kind, RowKind::Wsl);
        assert_eq!(rows[2].kind, RowKind::Sub);
        assert_eq!(rows.iter().filter(|r| r.name == "WSL (Linux)").count(), 1);
    }

    #[test]
    fn no_wsl_means_no_wsl_rows_and_a_bare_vm_has_no_inside_label() {
        let mut snap = sample();
        snap.wsl = None;
        assert!(
            app_rows(&snap, Sort::Memory)
                .iter()
                .all(|r| r.kind == RowKind::App)
        );
        snap.wsl = Some(Wsl {
            mem_bytes: 1 << 30,
            cpu_pct: 0.5,
            ..Wsl::default()
        });
        let rows = app_rows(&snap, Sort::Memory);
        let w = rows.iter().find(|r| r.kind == RowKind::Wsl).unwrap();
        assert_eq!(w.detail, "Linux virtual machine");
        assert!(rows.iter().all(|r| !r.group_end));
    }

    fn subs(rows: &[AppView]) -> Vec<&AppView> {
        rows.iter().filter(|r| r.kind == RowKind::Sub).collect()
    }

    #[test]
    fn linux_rows_follow_the_sort_like_every_other_row() {
        let mut snap = sample();
        snap.wsl.as_mut().unwrap().sessions.clear();
        // The sample's figures move with its clock: pin them.
        for p in &mut snap.wsl.as_mut().unwrap().procs {
            p.cpu_pct = match p.label.as_str() {
                "next-server (v16.4.6)" => 0.9,
                "chrome-headless-shell" => 0.6,
                "VS Code server" => 0.4,
                _ => 0.05,
            };
        }
        let w = snap.wsl.as_ref().unwrap();
        // Memory sort: sizes, biggest first (unchanged).
        let mem = app_rows(&snap, Sort::Memory);
        let m = subs(&mem);
        assert!(m.iter().all(|r| r.value.ends_with("MB")), "{m:?}");
        let by_mem: Vec<&str> = {
            let mut p: Vec<_> = w.procs.iter().collect();
            p.sort_by_key(|p| std::cmp::Reverse(p.mem_bytes));
            p.iter().map(|p| p.label.as_str()).collect()
        };
        assert_eq!(
            m.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            by_mem
        );
        // Processor sort: percent with one decimal, busiest first.
        let cpu = app_rows(&snap, Sort::Processor);
        let c = subs(&cpu);
        assert_eq!(c.len(), w.procs.len());
        assert!(c.iter().all(|r| r.value.ends_with('%')), "{c:?}");
        let by_cpu: Vec<&str> = {
            let mut p: Vec<_> = w.procs.iter().collect();
            p.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct));
            p.iter().map(|p| p.label.as_str()).collect()
        };
        assert_eq!(
            c.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            by_cpu
        );
        assert_eq!(c[0].name, "next-server (v16.4.6)");
        assert_eq!(c[0].value, "0.9%");
        assert_eq!(c[1].value, "0.6%");
        // Bars are scaled to at least 1% of the machine.
        assert!((c[0].frac - 0.9).abs() < 1e-5, "{}", c[0].frac);
        // The group still closes with its hairline.
        assert!(c.last().unwrap().group_end);
    }

    #[test]
    fn linux_processor_ties_fall_back_to_memory_and_bars_have_a_floor() {
        let mut snap = sample();
        let w = snap.wsl.as_mut().unwrap();
        w.sessions.clear();
        for p in &mut w.procs {
            p.cpu_pct = 0.0;
        }
        let rows = app_rows(&snap, Sort::Processor);
        let c = subs(&rows);
        assert_eq!(c[0].name, "VS Code server");
        assert!(c.iter().all(|r| r.value == "0.0%" && r.frac == 0.0));
        // A busy 2% program fills the bar by itself; 0.5% against it is a quarter.
        let w = snap.wsl.as_mut().unwrap();
        w.procs[0].cpu_pct = 2.0;
        w.procs[1].cpu_pct = 0.5;
        let rows = app_rows(&snap, Sort::Processor);
        let c = subs(&rows);
        assert!((c[0].frac - 1.0).abs() < 1e-6);
        assert!((c[1].frac - 0.25).abs() < 1e-6);
    }

    #[test]
    fn only_six_linux_rows_are_shown_in_either_sort() {
        let mut snap = sample();
        let w = snap.wsl.as_mut().unwrap();
        w.sessions.clear();
        for i in 0..4u8 {
            w.procs.push(WslProc {
                label: format!("tool{i}"),
                mem_bytes: 1 << 20,
                // The smallest in memory but the busiest.
                cpu_pct: 5.0 + f32::from(i),
                ..WslProc::default()
            });
        }
        let mem = app_rows(&snap, Sort::Memory);
        assert_eq!(subs(&mem).len(), SUB_ROWS);
        assert!(subs(&mem).iter().all(|r| !r.name.starts_with("tool")));
        let cpu = app_rows(&snap, Sort::Processor);
        let c = subs(&cpu);
        assert_eq!(c.len(), SUB_ROWS);
        assert_eq!(
            c.iter()
                .take(4)
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            ["tool3", "tool2", "tool1", "tool0"]
        );
    }

    #[test]
    fn linux_rows_get_their_mark_or_keep_the_letter() {
        let mut snap = sample();
        snap.wsl.as_mut().unwrap().sessions.clear();
        snap.wsl.as_mut().unwrap().procs = [
            "Claude Code",
            "VS Code server",
            "Codex CLI",
            "next-server (v16.4.6)",
            "chrome-headless-shell",
            "rust-analyzer",
            "Editor server",
        ]
        .iter()
        .enumerate()
        .map(|(i, l)| WslProc {
            label: (*l).into(),
            mem_bytes: (100 - i as u64) << 20,
            ..WslProc::default()
        })
        .collect();
        let rows = app_rows(&snap, Sort::Memory);
        let find = |n: &str| rows.iter().find(|r| r.name == n).unwrap().clone();
        let claude = find("Claude Code");
        assert_eq!(claude.mark.map(|m| m.slug), Some("claude"));
        assert_eq!(claude.rgb, [0xD9, 0x77, 0x57]);
        assert_eq!(
            find("next-server (v16.4.6)").mark.map(|m| m.slug),
            Some("nextdotjs")
        );
        assert_eq!(
            find("chrome-headless-shell").mark.map(|m| m.slug),
            Some("googlechrome")
        );
        for (name, slug) in [
            ("VS Code server", "visualstudiocode"),
            ("Codex CLI", "openai"),
            ("rust-analyzer", "rust"),
        ] {
            assert_eq!(find(name).mark.map(|m| m.slug), Some(slug), "{name}");
        }
        // Cursor's and Windsurf's server has no mark: the letter tile stays,
        // in the hashed color. (Only the first six rows by memory are shown.)
        snap.wsl.as_mut().unwrap().procs[0].mem_bytes = 1;
        let rows2 = app_rows(&snap, Sort::Memory);
        let r = rows2.iter().find(|r| r.name == "Editor server").unwrap();
        assert!(r.mark.is_none());
        assert_eq!(r.rgb, hsl_rgb(hue("Editor server"), 0.45, 0.45));
        assert_eq!(r.letter, "E");
        // App rows never carry one, and the sort does not change the marks.
        assert!(
            rows.iter()
                .filter(|r| r.kind != RowKind::Sub)
                .all(|r| r.mark.is_none())
        );
        let cpu = app_rows(&snap, Sort::Processor);
        assert_eq!(
            subs(&cpu).iter().filter(|r| r.mark.is_some()).count(),
            subs(&rows2).iter().filter(|r| r.mark.is_some()).count()
        );
    }

    fn titles(s: &Snapshot) -> Vec<String> {
        alerts_at(s, 90, true)
            .into_iter()
            .map(|a| a.title)
            .collect()
    }

    #[test]
    fn every_problem_is_an_alert_in_the_preview_order_and_all_well_is_none() {
        let mut s = sample();
        // All well (and sample data): no alert, the title row shows only
        // "Pulse"; a busy processor is not an alert (round 11), the tray
        // still warns for it.
        assert!(alerts_at(&s, 90, true).is_empty());
        s.cpu_pct = 95.0;
        assert!(alerts_at(&s, 90, true).is_empty());
        assert!(crate::tray::key_for(&s, 96).warn);
        s.cpu_pct = 10.0;
        // Memory first, then each drive: nearly full, then its errors.
        s.drives[0].free = s.drives[0].total / 25;
        s.mem_used = s.mem_total * 91 / 100;
        s.drive_detail
            .drives
            .iter_mut()
            .find(|d| d.name == "C:")
            .and_then(|d| d.health.as_mut())
            .unwrap()
            .media_errors = 8;
        assert_eq!(
            titles(&s),
            [
                "Memory nearly full",
                "Drive C: almost full",
                "Drive C: has errors"
            ]
        );
        let a = alerts_at(&s, 90, true);
        assert_eq!(
            a[0].detail,
            format!(
                "{:.1} of 32 GB in use, at your 90% alert level",
                s.mem_used as f64 / GB
            )
        );
        assert_eq!(
            (a[0].link.as_str(), a[0].card),
            ("Open Memory \u{203a}", detail::Card::Memory as i32)
        );
        assert_eq!(
            a[1].detail,
            format!(
                "{} free of 953 GB, under the 5% warning level",
                drive_size(s.drives[0].free)
            )
        );
        assert_eq!(
            a[2].detail,
            "The drive reports 8 media errors; it may be failing"
        );
        assert_eq!(
            (a[2].link.as_str(), a[2].card),
            ("Open Drives \u{203a}", detail::Card::Drives as i32)
        );
        // With the low memory alert switched off, the level is not "yours".
        assert!(
            alerts_at(&s, 90, false)[0]
                .detail
                .ends_with("at the 90% level")
        );
        // Back under every line: nothing.
        s.mem_used = s.mem_total * 89 / 100;
        s.drives[0].free = s.drives[0].total * 5 / 100 + 1;
        for d in &mut s.drive_detail.drives {
            if let Some(h) = d.health.as_mut() {
                h.media_errors = 0;
            }
        }
        assert!(alerts_at(&s, 90, true).is_empty());
    }

    fn drive(name: &str, free_gb: u64, total_gb: u64, bps: u64) -> Drive {
        Drive {
            name: name.into(),
            label: None,
            free: free_gb << 30,
            total: total_gb << 30,
            read_bps: bps,
            write_bps: bps,
        }
    }

    #[test]
    fn each_low_drive_is_its_own_alert_in_drive_order() {
        let mut s = sample();
        // C: is fine; D: is not.
        s.drives = vec![
            drive("C:", 300, 1000, 0),
            drive("D:", 40, 1000, 0),
            drive("E:", 400, 500, 0),
        ];
        assert_eq!(titles(&s), ["Drive D: almost full"]);
        assert!(crate::tray::key_for(&s, 96).warn, "the tray warns too");
        // Several low: one alert each, in the drives' order.
        s.drives[2].free = 10 << 30;
        s.drives.push(drive("F:", 10, 1000, 0));
        assert_eq!(
            titles(&s),
            [
                "Drive D: almost full",
                "Drive E: almost full",
                "Drive F: almost full"
            ]
        );
        // Exactly 5 percent free is not under the line (round 11), 7 percent
        // (under the old line of 8) is not either.
        s.drives = vec![drive("E:", 50, 1000, 0)];
        assert!(titles(&s).is_empty());
        s.drives[0].free = 70 << 30;
        assert!(titles(&s).is_empty());
        s.drives[0].free = 49 << 30;
        assert_eq!(titles(&s), ["Drive E: almost full"]);
        // The old single-drive fields no longer decide it; no drives read,
        // no drive alert.
        s.disk_free = 0;
        s.drives.clear();
        assert!(titles(&s).is_empty());
        // Memory comes before a drive.
        s.drives = vec![drive("D:", 1, 1000, 0)];
        s.mem_used = s.mem_total * 91 / 100;
        assert_eq!(titles(&s), ["Memory nearly full", "Drive D: almost full"]);
    }

    #[test]
    fn a_hidden_drive_tile_does_not_silence_the_nearly_full_alert() {
        // The alert is built from the snapshot, not from the tile.
        let mut s = sample();
        s.drives = vec![drive("C:", 300, 1000, 0), drive("D:", 20, 1000, 0)];
        let extra = Extra::from_snapshot(&s);
        let mut mode = Mode::expanded(Sort::Memory);
        mode.shown.drive = false;
        let v = build(&s, &extra, &History::default(), &mode, Instant::now());
        let t: Vec<_> = v.alerts.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(t, ["Drive D: almost full"]);
        // And the tray icon warns too.
        assert!(crate::tray::key_for(&s, 96).warn);
    }

    #[test]
    fn a_drive_health_warning_in_words_mid_sentence() {
        assert_eq!(
            lower_first("Spare blocks low, 8 media errors"),
            "spare blocks low, 8 media errors"
        );
        assert_eq!(lower_first("8 media errors"), "8 media errors");
        assert_eq!(lower_first(""), "");
    }

    #[test]
    fn the_drives_tile_shows_the_starred_drives_in_turn() {
        // One drive: the tile shows it.
        let one = tiles(&Extra::from_snapshot(&sample()), &Picks::default());
        assert_eq!(one.drives.len(), 1);
        let d = &one.drives[0];
        assert_eq!((d.head.as_str(), d.name.as_str()), ("Drive C: free", "C:"));
        assert_eq!(d.big, "296 GB");
        assert!(!d.missing);
        assert!((d.frac - (953.0 - 296.0) / 953.0).abs() < 1e-4);
        // Three drives, all with room: no star is the system drive, here C:.
        let x = Extra {
            drives: vec![
                drive("C:", 300, 1000, 5 << 20),
                drive("D:", 400, 931, 21 << 20),
                drive("E:", 1100, 1863, 0),
            ],
            ..Extra::default()
        };
        let auto = Picks {
            system_drive: Some("C:".into()),
            ..Picks::default()
        };
        let t = tiles(&x, &auto);
        assert_eq!(t.drives.len(), 1);
        assert_eq!(t.drives[0].head, "Drive C: free");
        assert_eq!(t.drives[0].big, "300 GB");
        assert_eq!(t.drives[0].sub, "10 MB/s");
        // A system drive that is not C: wins over C: when nothing is starred.
        let on_d = Picks {
            system_drive: Some("D:".into()),
            ..Picks::default()
        };
        assert_eq!(tiles(&x, &on_d).drives[0].name, "D:");
        // Starred drives, in the list's order; free space past 1,000 GB is
        // in TB, as in the Drives card, and a drive moving nothing is idle.
        let starred = Picks {
            drives: vec!["E:".into(), "C:".into()],
            ..auto.clone()
        };
        let t = tiles(&x, &starred);
        let shown: Vec<(&str, &str, &str)> = t
            .drives
            .iter()
            .map(|d| (d.name.as_str(), d.big.as_str(), d.sub.as_str()))
            .collect();
        assert_eq!(
            shown,
            [("C:", "300 GB", "10 MB/s"), ("E:", "1.1 TB", "idle")]
        );
        // Stars of drives that are away: the system drive.
        let gone = Picks {
            drives: vec!["Q:".into()],
            ..auto.clone()
        };
        assert_eq!(tiles(&x, &gone).drives[0].name, "C:");
        // A nearly full drive does not take the tile: the header line is
        // what warns about it, and the tile keeps the Drives color.
        let mut crowded = x.clone();
        crowded.drives[1] = drive("D:", 40, 931, 21 << 20);
        assert_eq!(tiles(&crowded, &starred).drives[1].name, "E:");
        let on_d = Picks {
            drives: vec!["D:".into()],
            ..auto.clone()
        };
        let t = tiles(&crowded, &on_d);
        assert_eq!(t.drives[0].head, "Drive D: free");
        assert_eq!(t.drives[0].big, "40.0 GB");
        assert_eq!(t.drives[0].sub, "42 MB/s");
        assert!((t.drives[0].frac - 891.0 / 931.0).abs() < 1e-4);
        // None read: says so, with no bar.
        let none = tiles(&Extra::default(), &Picks::default());
        assert_eq!(none.drives.len(), 1);
        let n = &none.drives[0];
        assert_eq!((n.head.as_str(), n.big.as_str()), ("Drive", "Not reported"));
        assert!(n.missing && n.frac == 0.0);
        assert_eq!(n.sub, "");
    }

    #[test]
    fn the_stress_drives_have_the_longest_figures() {
        let t = tiles(&Extra::stress(1), &Picks::default());
        assert_eq!(t.drives[0].head, "Drive W: free");
        assert_eq!(
            (t.drives[0].big.as_str(), t.drives[0].sub.as_str()),
            ("999 GB", "999 MB/s")
        );
        let t = tiles(&Extra::stress(25), &Picks::default());
        assert_eq!(t.drives.len(), 1);
        assert_eq!(t.drives[0].head, "Drive W: free");
        // Asking for more than 25 is capped, and there is never a C: to take the tile.
        assert_eq!(Extra::stress(99).drives.len(), 25);
        assert!(Extra::stress(99).drives.iter().all(|d| d.name != "C:"));
        assert_eq!(Extra::stress(0).drives.len(), 1);
    }

    #[test]
    fn memory_is_nearly_full_at_the_alert_level() {
        let mut s = sample();
        s.cpu_pct = 10.0;
        s.disk_free = s.disk_total / 2;
        for level in pulse_platform::LOW_MEM_LEVELS {
            let at = |pct: u64, s: &mut Snapshot| {
                s.mem_used = s.mem_total * pct / 100;
                alerts_at(s, level, true)
            };
            assert!(at(u64::from(level) - 2, &mut s).is_empty(), "{level}");
            let over = at(u64::from(level), &mut s);
            assert_eq!(over[0].title, "Memory nearly full", "{level}");
            assert!(
                over[0]
                    .detail
                    .ends_with(&format!("at your {level}% alert level"))
            );
        }
        // The same rounding as the alert: 89.6 percent counts as 90.
        s.mem_used = s.mem_total * 896 / 1000;
        assert_eq!(alerts_at(&s, 90, true).len(), 1);
        assert_eq!(crate::alert::percent(s.mem_used, s.mem_total), 90);
    }

    #[test]
    fn a_week_of_uptime_asks_for_a_restart() {
        let mut snap = sample();
        snap.uptime_s = 7 * 86_400 - 1;
        assert!(
            !build(
                &snap,
                &Extra::default(),
                &History::default(),
                &Mode::expanded(Sort::Memory),
                Instant::now(),
            )
            .cpu_restart
        );
        snap.uptime_s = 7 * 86_400;
        let v = build(
            &snap,
            &Extra::default(),
            &History::default(),
            &Mode::expanded(Sort::Memory),
            Instant::now(),
        );
        assert!(v.cpu_restart);
        assert_eq!(v.cpu_sub, "up 7d 0h");
    }

    #[test]
    fn tooltip_has_up_to_four_lines() {
        let mut s = sample();
        s.cpu_pct = 24.0;
        s.mem_used = 13_800_000_000;
        s.mem_total = 32 * (1 << 30);
        s.gpu_pct = Some(13.0);
        s.net_down_bps = 1_800_000;
        s.net_up_bps = 286 * 1024;
        s.battery = Some(pulse_readings::Battery {
            pct: 80,
            plugged: true,
            mins_left: None,
        });
        let t = tooltip(&s);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "CPU 24%  \u{b7}  RAM 12.9 / 32 GB");
        assert_eq!(lines[1], "GPU 13%");
        assert_eq!(lines[2], "Net \u{2193} 1.7 MB/s  \u{2191} 286 KB/s");
        assert_eq!(lines[3], "Battery 80% (plugged in)");
        s.gpu_pct = None;
        s.battery = Some(pulse_readings::Battery {
            pct: 40,
            plugged: false,
            mins_left: Some(95),
        });
        let t = tooltip(&s);
        assert_eq!(t.lines().count(), 3);
        assert!(t.ends_with("Battery 40% (on battery)"));
        s.battery = None;
        assert_eq!(tooltip(&s).lines().count(), 2);
        assert!(tooltip(&s).len() < 127);
    }

    #[test]
    fn footer_texts() {
        assert_eq!(
            footer("Alt+Shift+P"),
            Footer {
                keys: vec!["Alt".into(), "Shift".into(), "P".into()],
                words: "open or close Pulse",
                tip: "Press Alt, Shift and P together, from anywhere in Windows".into(),
                said: "Alt, Shift and P: open or close Pulse".into(),
            }
        );
        assert_eq!(
            footer(""),
            Footer {
                keys: Vec::new(),
                words: "Click the tray icon to open Pulse",
                tip: String::new(),
                said: "Click the tray icon to open Pulse".into(),
            }
        );
        assert_eq!(
            footer("Ctrl+F12").tip,
            "Press Ctrl and F12 together, from anywhere in Windows"
        );
        assert_eq!(
            shortcut_keys("Ctrl+Alt+Shift+F20"),
            ["Ctrl", "Alt", "Shift", "F20"]
        );
        // A key that is itself "+" stays a key; a lone key is one cap.
        assert_eq!(shortcut_keys("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(shortcut_keys("F9"), ["F9"]);
        assert_eq!(shortcut_keys("  "), Vec::<String>::new());
        assert_eq!(
            glue_units("Read 3.0 MB/s, 38 \u{b0}C."),
            "Read 3.0\u{a0}MB/\u{2060}s, 38\u{a0}\u{b0}C."
        );
        assert_eq!(
            glue_units("296 GB free of 1.8 TB. Read 0 B/s."),
            "296\u{a0}GB free of 1.8\u{a0}TB. Read 0\u{a0}B/\u{2060}s."
        );
        assert_eq!(updated_ago(0), "Updated 0s ago");
        assert_eq!(updated_ago(7), "Updated 7s ago");
    }

    #[test]
    fn a_tall_work_area_shows_everything() {
        let l = fit(1000.0, Bottom::all(false));
        assert_eq!((l.rows, l.shrink, l.height()), (5, 0.0, 620.0));
        assert_eq!(fit(620.0, Bottom::all(false)).rows, 5);
        assert_eq!(fit(1000.0, Bottom::all(true)).rows, 4);
        assert_eq!(fit(620.0, Bottom::all(true)).height(), 620.0);
    }

    #[test]
    fn a_short_work_area_gives_up_rows_and_keeps_the_footer() {
        // Short of 620, the panel ends with the last whole row that fits:
        // five rows are 609 px, each row less frees 53 px.
        let l = fit(619.0, Bottom::all(false));
        assert_eq!((l.rows, l.height()), (5, 609.0));
        let l = fit(600.0, Bottom::all(false));
        assert_eq!((l.rows, l.height()), (4, 556.0));
        let l = fit(550.0, Bottom::all(false));
        assert_eq!((l.rows, l.height()), (3, 503.0));
        let l = fit(500.0, Bottom::all(false));
        assert_eq!((l.rows, l.height()), (2, 450.0));
        let l = fit(400.0, Bottom::all(false));
        assert_eq!((l.rows, l.height()), (2, 450.0), "two rows always stay");
        for h in (300..900).map(|h| h as f32) {
            let bottom = Bottom::all(h as i32 % 2 == 0);
            let l = fit(h, bottom);
            assert!(l.rows >= MIN_ROWS && l.rows <= bottom.rows_full());
            // Either it fits, or it is at the minimum.
            assert!(l.height() <= h || l.rows == MIN_ROWS, "{h}");
        }
    }

    #[test]
    fn the_one_line_battery_strip_costs_one_row() {
        // Round 11's strip is 32 px: with its gap it costs 41 px, one row
        // of the five.
        assert_eq!(fit(1000.0, Bottom::all(true)).rows, 4);
        assert_eq!(fit(620.0, Bottom::all(true)).rows, 4);
        assert_eq!(fit(597.0, Bottom::all(true)).rows, 4);
        assert_eq!(fit(596.0, Bottom::all(true)).rows, 3);
        let l = fit(300.0, Bottom::all(true));
        assert_eq!(l.rows, MIN_ROWS);
    }

    fn only(gpu: bool, drive: bool, net: bool, bat: bool) -> Bottom {
        Bottom {
            gpu,
            drive,
            net,
            bat,
        }
    }

    #[test]
    fn hidden_tiles_give_their_room_to_the_list() {
        // The block under the list, and how many 53 px rows fit above it.
        let cases = [
            (only(true, true, true, false), 83.0, 5),
            (only(true, true, true, true), 124.0, 4),
            (only(true, false, false, false), 83.0, 5),
            (only(false, false, false, true), 32.0, 6),
            (only(false, false, false, false), 0.0, 6),
        ];
        for (b, block, rows) in cases {
            assert_eq!(b.block_h(), block, "{b:?}");
            assert_eq!(b.rows_full(), rows, "{b:?}");
            // The full height is always the same; a short screen drops rows.
            assert_eq!(fit(1000.0, b).height(), 620.0, "{b:?}");
        }
        // Tiles in the row: three share it, one or none.
        assert_eq!(only(true, true, true, false).tiles(), 3);
        assert_eq!(only(false, true, false, true).tiles(), 1);
        assert!(!only(false, false, false, true).row());
        // Settings off, a PC without a battery: the strip is not there either.
        let t = TilesShown {
            battery: true,
            ..TilesShown::default()
        };
        assert!(!Bottom::new(t, false).bat && Bottom::new(t, true).bat);
        let t = TilesShown {
            battery: false,
            ..TilesShown::default()
        };
        assert!(!Bottom::new(t, true).bat);
        let none = TilesShown {
            graphics: false,
            drive: false,
            network: false,
            battery: false,
        };
        assert_eq!(Bottom::new(none, true), only(false, false, false, false));
    }

    #[test]
    fn the_tiles_row_shares_its_width_and_the_layout_sums_up() {
        // The row is 358 wide with 8 between tiles: 114, 175 or 358 each.
        let w = |n: f32| (358.0 - (n - 1.0) * 8.0) / n;
        assert_eq!(w(3.0), 114.0);
        assert_eq!(w(2.0), 175.0);
        assert_eq!(w(1.0), 358.0);
        // The bottom block ends 43 px above the bottom, the footer line is
        // 35 px up, so a tile row never touches the footer, and with nothing
        // below the list there are 6 px before the footer line.
        assert_eq!(BLOCK_BOTTOM - FOOT_H, 8.0);
        assert_eq!(LIST_TO_FOOT, 6.0);
    }

    #[test]
    fn the_compact_panel_has_a_row_of_small_tiles_and_one_for_the_battery() {
        assert_eq!(only(true, true, true, false).compact_lines(), 1);
        assert_eq!(only(true, true, true, true).compact_lines(), 2);
        assert_eq!(only(false, true, false, false).compact_lines(), 1);
        // No Graphics, Drives or Network: the battery's row is the only one.
        assert_eq!(only(false, false, false, true).compact_lines(), 1);
        // Nothing at all: the rows are gone.
        assert_eq!(only(false, false, false, false).compact_lines(), 0);
        // Round 11: 40 px tiles, 6 apart, 9 px over the bottom edge.
        assert_eq!(only(true, true, true, false).compact_h(), 49.0);
        assert_eq!(only(true, true, true, true).compact_h(), 95.0);
        assert_eq!(only(false, false, false, true).compact_h(), 49.0);
        assert_eq!(only(false, false, false, false).compact_h(), 1.0);
        // The room kept for a bottom card counts only the tiles on show.
        let h = [158.0, 206.0, 164.0];
        assert_eq!(only(true, true, true, false).low_card(h), 206.0);
        assert_eq!(only(true, false, true, true).low_card(h), 164.0);
        assert_eq!(only(false, false, false, true).low_card(h), 0.0);
    }

    #[test]
    fn the_compact_panel_is_as_tall_as_round_11_for_the_same_cards() {
        // Round 11's normal case: two NVMe drives (206 px card), two cards
        // (158), two adapters (164); the rendered preview is 390 px tall
        // idle: the list area ends on whole rows past the room the Drives
        // card needs (43 + 84 + 6 + 206 = 339), then the 49 px row.
        let heights = detail::dense_low_heights(2, &[41.0, 41.0], 2);
        assert_eq!(heights[0], 158.0);
        assert_eq!(heights[1], 206.0);
        let b = Bottom::all(false);
        let low = b.low_card(heights);
        assert_eq!(compact_tiles_top(low), 339.0);
        let snap = sample();
        let rows = compact_rows_filled(&snap, Sort::Memory, &|_| false, low);
        let h = compact_height(&rows, b, low, 1000.0);
        // Whole 29 px rows from y 134 to at or past 335, then 4 + 49.
        let list: f32 = rows.iter().map(|r| row_height(r.kind, true)).sum();
        assert!((335.0 - 134.0..335.0 - 134.0 + 29.0).contains(&list));
        assert_eq!(h, 134.0 + list + 4.0 + 49.0);
        assert!((385.0..=420.0).contains(&h), "{h}");
        // The battery adds its own 46 px row; nothing else changes.
        let hb = compact_height(&rows, Bottom::all(true), low, 1000.0);
        assert_eq!(hb - h, 46.0);
        // Fewer drives: a shorter card, a shorter panel, never under the
        // room the Memory card needs under the top tiles.
        let one = Bottom::all(false).low_card(detail::dense_low_heights(1, &[41.0], 1));
        assert!(compact_tiles_top(one) < compact_tiles_top(low));
        assert!(compact_tiles_top(0.0) >= 92.0 + detail::dense_height_max() + 12.0);
    }

    fn compact_of(snap: &Snapshot, sort: Sort, open: bool) -> Vec<AppView> {
        compact_rows(snap, sort, &|_| open, COMPACT_APPS)
    }

    #[test]
    fn compact_lists_three_apps_then_one_closed_linux_row() {
        let snap = sample();
        for sort in [Sort::Memory, Sort::Processor] {
            let rows = compact_of(&snap, sort, false);
            assert_eq!(rows.len(), COMPACT_APPS + 1, "{sort:?}");
            assert!(rows[..COMPACT_APPS].iter().all(|r| r.kind == RowKind::App));
            let head = rows.last().unwrap();
            assert_eq!(head.kind, RowKind::Wsl);
            assert_eq!(head.fold, Fold::Closed);
            assert_eq!(head.group, GROUP_WSL);
            assert_eq!(head.name, "WSL (Linux)");
            assert!(head.path.as_deref().is_some_and(|p| p.ends_with("wsl.exe")));
        }
        // The apps are the biggest ones for the sort, in the sort's order.
        let by_mem = compact_of(&snap, Sort::Memory, false);
        let names: Vec<&str> = snap
            .apps
            .iter()
            .take(COMPACT_APPS)
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(
            by_mem[..COMPACT_APPS]
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            names
        );
        let by_cpu = compact_of(&snap, Sort::Processor, false);
        assert_eq!(by_cpu[0].name, snap.apps_by_cpu[0].name);
        assert!(by_cpu[0].value.ends_with('%') && by_mem[0].value.ends_with('B'));
        // The Linux row's value follows the sort too.
        assert!(by_cpu.last().unwrap().value.ends_with('%'));
        assert!(by_mem.last().unwrap().value.ends_with('B'));
    }

    #[test]
    fn the_closed_linux_row_counts_programs_and_agents() {
        let snap = sample();
        let w = snap.wsl.as_ref().unwrap();
        let programs: u32 = w.procs.iter().map(|p| p.count.max(1)).sum();
        let agents = u32::try_from(w.agent_count()).unwrap();
        let rows = compact_of(&snap, Sort::Memory, false);
        let head = rows.last().unwrap();
        // The compact row has little room: the servers come first.
        assert_eq!(
            head.detail,
            format!("3 dev servers \u{b7} {agents} agents \u{b7} {programs} programs")
        );
        // The sample: five agent sessions, and 18 processes of other programs.
        assert_eq!((programs, agents), (18, 5));
        // Open or closed, the compact row keeps its summary.
        let open = compact_of(&snap, Sort::Memory, true);
        let open_head = open.iter().find(|r| r.kind == RowKind::Wsl).unwrap();
        assert_eq!(open_head.detail, head.detail);
        // The expanded row keeps the long order.
        assert_eq!(
            wsl_summary(w),
            "18 programs \u{b7} 5 agents \u{b7} 3 dev servers"
        );
    }

    #[test]
    fn the_summary_handles_one_none_and_no_agents() {
        // Programs (by process count) and agent sessions: (counts, sessions).
        let w = |procs: Vec<u32>, agents: u32| Wsl {
            mem_bytes: 1 << 30,
            cpu_pct: 1.0,
            procs: procs
                .into_iter()
                .map(|count| wsl_proc("x", false, count, 10, 0.0))
                .collect(),
            sessions: (0..agents)
                .map(|pid| session("Claude Code", Some("p"), 10, 0.0, false, pid))
                .collect(),
            dev_servers: None,
        };
        assert_eq!(wsl_summary(&w(vec![], 0)), "");
        assert_eq!(wsl_summary(&w(vec![1], 0)), "1 program");
        assert_eq!(wsl_summary(&w(vec![1], 1)), "1 program \u{b7} 1 agent");
        assert_eq!(wsl_summary(&w(vec![4, 2], 0)), "6 programs");
        assert_eq!(wsl_summary(&w(vec![9], 5)), "9 programs \u{b7} 5 agents");
        // Only agents running: no "0 programs".
        assert_eq!(wsl_summary(&w(vec![], 3)), "3 agents");
    }

    #[test]
    fn the_summary_and_detail_count_dev_servers_and_omit_zero() {
        let mut w = Wsl {
            procs: vec![wsl_proc("x", false, 9, 10, 0.0)],
            sessions: (0..5)
                .map(|pid| session("Claude Code", Some("p"), 10, 0.0, false, pid))
                .collect(),
            dev_servers: Some(3),
            ..Wsl::default()
        };
        assert_eq!(
            wsl_summary(&w),
            "9 programs \u{b7} 5 agents \u{b7} 3 dev servers"
        );
        assert_eq!(
            wsl_detail(Some(&w)),
            "Linux VM \u{b7} 3 dev servers \u{b7} inside:"
        );
        w.dev_servers = Some(1);
        assert_eq!(
            wsl_summary(&w),
            "9 programs \u{b7} 5 agents \u{b7} 1 dev server"
        );
        // Zero and unknown leave the count out.
        for none in [Some(0), None] {
            w.dev_servers = none;
            assert_eq!(wsl_summary(&w), "9 programs \u{b7} 5 agents");
            assert_eq!(wsl_detail(Some(&w)), "Linux virtual machine \u{b7} inside:");
        }
        // Servers alone, nothing else running in Linux.
        let only = Wsl {
            dev_servers: Some(2),
            ..Wsl::default()
        };
        assert_eq!(wsl_summary(&only), "2 dev servers");
        assert_eq!(wsl_detail(Some(&only)), "Linux VM \u{b7} 2 dev servers");
        assert_eq!(wsl_detail(None), "Linux virtual machine");
    }

    #[test]
    fn a_dev_server_row_shows_its_lowest_port_and_how_many_more() {
        assert_eq!(port_text(&[]), "");
        assert_eq!(port_text(&[3000]), ":3000");
        assert_eq!(port_text(&[8001, 8000]), ":8000 +1");
        assert_eq!(port_text(&[5173, 9229, 24678]), ":5173 +2");
        let rows = app_rows(&sample(), Sort::Memory);
        let next = rows.iter().find(|r| r.name.starts_with("next-server"));
        assert_eq!(next.map(|r| r.port.as_str()), Some(":3000"));
        let others = rows
            .iter()
            .filter(|r| r.kind == RowKind::Sub && !r.name.starts_with("next-server"));
        assert!(others.into_iter().all(|r| r.port.is_empty()));
        // A worker with two ports, where the rows have room for it.
        let mut snap = sample();
        snap.wsl.as_mut().unwrap().sessions.clear();
        let rows = app_rows(&snap, Sort::Processor);
        assert!(rows.iter().any(|r| r.port == ":8000 +1"));
    }

    #[test]
    fn opening_the_linux_row_adds_its_programs_below_it() {
        let snap = sample();
        // The same Linux rows as the expanded view: sessions, then programs.
        let n = SUB_ROWS;
        let closed = compact_of(&snap, Sort::Memory, false);
        let open = compact_of(&snap, Sort::Memory, true);
        assert_eq!(open.len(), closed.len() + n);
        assert_eq!(open[COMPACT_APPS].kind, RowKind::Wsl);
        assert_eq!(open[COMPACT_APPS].fold, Fold::Open);
        assert!(
            open[COMPACT_APPS + 1..]
                .iter()
                .all(|r| r.kind == RowKind::Sub)
        );
        assert_eq!(open[..COMPACT_APPS], closed[..COMPACT_APPS]);
        // No closing hairline: the Linux list is the end of the compact list.
        assert!(open.iter().all(|r| !r.group_end));
        // The expanded rows are not changed by any of this: its own state rules there.
        let full = expanded_rows(&snap, Sort::Memory, &|_| true);
        assert!(full.iter().any(|r| r.kind == RowKind::Sub));
    }

    #[test]
    fn compact_keeps_the_linux_row_last_even_when_it_is_the_biggest() {
        let mut snap = sample();
        snap.wsl.as_mut().unwrap().mem_bytes = 20 << 30;
        let rows = compact_of(&snap, Sort::Memory, false);
        assert_eq!(rows.len(), COMPACT_APPS + 1);
        assert_eq!(rows.last().unwrap().fold, Fold::Closed);
        assert!(rows[..COMPACT_APPS].iter().all(|r| r.kind == RowKind::App));
    }

    #[test]
    fn compact_without_linux_or_apps() {
        let mut snap = sample();
        snap.wsl = None;
        let rows = compact_of(&snap, Sort::Memory, true);
        assert_eq!(rows.len(), COMPACT_APPS);
        assert!(rows.iter().all(|r| r.kind == RowKind::App));
        // A machine with nothing running inside has no chevron and no list.
        snap.wsl = Some(Wsl {
            mem_bytes: 1 << 30,
            cpu_pct: 0.5,
            ..Wsl::default()
        });
        let rows = compact_of(&snap, Sort::Memory, true);
        assert_eq!(rows.last().unwrap().kind, RowKind::Wsl);
        assert_eq!(rows.last().unwrap().fold, Fold::None);
        assert_eq!(rows.len(), COMPACT_APPS + 1);
        // Reading apps.
        snap.apps.clear();
        snap.apps_by_cpu.clear();
        snap.wsl = None;
        let rows = compact_of(&snap, Sort::Memory, false);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, RowKind::Reading);
    }

    #[test]
    fn the_compact_panel_keeps_room_for_a_whole_card_and_fills_it_with_rows() {
        let snap = sample();
        // Three apps and the Linux row (116 px) would make 303 px; the panel
        // keeps room for the Memory card under its tile: the small tiles
        // start at 92 + 186 + 12, then their 49 px row.
        let rows = compact_of(&snap, Sort::Memory, false);
        let h = compact_height(&rows, Bottom::all(false), 0.0, 1000.0);
        assert!((h - 339.0).abs() < 0.5, "{h}");
        // The battery adds its own row of 40 px, 6 under the others.
        let hb = compact_height(&rows, Bottom::all(true), 0.0, 1000.0);
        assert!((hb - h - 46.0).abs() < 0.01);
        // That room is filled with whole rows: two more apps (5 and the
        // Linux row, 174 px, just past the 152 px band), no empty band.
        assert!((compact_list_band(0.0) - 152.0).abs() < 0.01);
        let filled = compact_rows_filled(&snap, Sort::Memory, &|_| false, 0.0);
        assert_eq!(filled.len(), COMPACT_APPS + 3);
        assert_eq!(filled.last().map(|r| r.kind), Some(RowKind::Wsl));
        let fh = compact_height(&filled, Bottom::all(false), 0.0, 1000.0);
        assert!((fh - 361.0).abs() < 0.5, "{fh}");
        // With the Linux list open the list is long enough: no extra apps.
        let open = compact_rows_filled(&snap, Sort::Memory, &|_| true, 0.0);
        assert_eq!(
            open.iter().filter(|r| r.kind == RowKind::App).count(),
            COMPACT_APPS
        );
    }

    #[test]
    fn the_compact_panel_is_shorter_with_no_small_tiles_and_the_same_with_fewer() {
        let snap = sample();
        let rows = compact_of(&snap, Sort::Memory, false);
        let full = compact_height(&rows, Bottom::all(false), 0.0, 1000.0);
        // Fewer tiles still make one row.
        let two = compact_height(&rows, only(true, false, true, false), 0.0, 1000.0);
        assert_eq!(two, full);
        // No tiles and no battery: the 49 px row is gone, the border stays.
        let none = compact_height(&rows, only(false, false, false, false), 0.0, 1000.0);
        assert_eq!(full - none, 48.0);
        // Only the battery: one row, as the tiles alone.
        let bat = compact_height(&rows, only(false, false, false, true), 0.0, 1000.0);
        assert_eq!(bat, full);
        // Tiles and battery: two rows.
        let both = compact_height(&rows, only(true, true, true, true), 0.0, 1000.0);
        assert_eq!(both - full, 46.0);
    }

    #[test]
    fn the_compact_panel_grows_with_the_linux_list_up_to_its_cap_and_the_room() {
        let snap = sample();
        let nb = Bottom::all(false);
        // Closed, the rows alone would make 303 px (the panel keeps 339).
        let closed = 303.0;
        let open_rows = compact_of(&snap, Sort::Memory, true);
        let open = compact_height(&open_rows, nb, 0.0, 1000.0);
        let n = snap.wsl.as_ref().unwrap().procs.len() as f32;
        assert!((open - closed - n * row_height(RowKind::Sub, true)).abs() < 0.01);
        // A long list stops at the cap, then scrolls.
        let mut long = open_rows.clone();
        long.extend(open_rows.iter().cloned().cycle().take(40));
        assert_eq!(compact_height(&long, nb, 0.0, 1000.0), COMPACT_MAX_H);
        // A short screen limits it as well, but never below two rows.
        assert_eq!(compact_height(&long, nb, 0.0, 400.0), 400.0);
        let least = compact_height(&long, nb, 0.0, 10.0);
        assert!(least > 150.0 && least < 260.0, "{least}");
        assert_eq!(compact_height(&[], nb, 0.0, 10.0), least);
    }

    #[test]
    fn each_view_has_its_own_height_and_settings_never_changes_it() {
        let snap = sample();
        let rows = compact_of(&snap, Sort::Memory, false);
        let nb = Bottom::all(false);
        assert_eq!(
            view_height(PanelView::Expanded, &[], nb, 0.0, 1000.0),
            620.0
        );
        let c = view_height(PanelView::Compact, &rows, nb, 0.0, 1000.0);
        assert!((c - 339.0).abs() < 0.5);
        // The Settings sheet has a compact form for the compact panel, so there is
        // no separate height for it: the panel keeps the height of its view.
        // A short screen limits both.
        assert_eq!(view_height(PanelView::Expanded, &[], nb, 0.0, 540.0), 503.0);
        assert_eq!(
            view_height(PanelView::Compact, &rows, nb, 0.0, 250.0),
            250.0
        );
    }

    #[test]
    fn expanded_closed_hides_the_programs_and_says_how_many() {
        let snap = sample();
        let open = expanded_rows(&snap, Sort::Memory, &|_| true);
        let closed = expanded_rows(&snap, Sort::Memory, &|_| false);
        assert_eq!(open.len(), closed.len() + SUB_ROWS);
        let head = |rows: &[AppView]| rows.iter().find(|r| r.kind == RowKind::Wsl).cloned();
        let (o, c) = (head(&open).unwrap(), head(&closed).unwrap());
        assert_eq!((o.fold, c.fold), (Fold::Open, Fold::Closed));
        assert_eq!(o.detail, "Linux VM \u{b7} 3 dev servers \u{b7} inside:");
        assert_eq!(c.detail, "18 programs \u{b7} 5 agents \u{b7} 3 dev servers");
        assert!(closed.iter().all(|r| r.kind != RowKind::Sub));
        // Every app row is still there, in the same order.
        let apps = |rows: &[AppView]| {
            rows.iter()
                .filter(|r| r.kind != RowKind::Sub)
                .map(|r| r.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(apps(&open), apps(&closed));
        // The list height shrinks by exactly the Linux rows.
        let h = |rows: &[AppView]| rows.iter().map(|r| row_height(r.kind, false)).sum::<f32>();
        assert_eq!(h(&open) - h(&closed), SUB_ROWS as f32 * 24.0);
    }

    #[test]
    fn a_machine_with_nothing_inside_has_no_fold_in_either_view() {
        let mut snap = sample();
        snap.wsl = Some(Wsl {
            mem_bytes: 1 << 30,
            cpu_pct: 0.5,
            ..Wsl::default()
        });
        for open in [true, false] {
            let rows = expanded_rows(&snap, Sort::Memory, &|_| open);
            assert!(rows.iter().all(|r| r.fold == Fold::None));
            assert!(rows.iter().all(|r| r.kind != RowKind::Sub));
        }
    }

    #[test]
    fn only_the_asked_group_folds() {
        let snap = sample();
        let rows = expanded_rows(&snap, Sort::Memory, &|id| id != "other");
        assert!(rows.iter().any(|r| r.kind == RowKind::Sub));
        let rows = expanded_rows(&snap, Sort::Memory, &|id| id != GROUP_WSL);
        assert!(rows.iter().all(|r| r.kind != RowKind::Sub));
    }

    #[test]
    fn each_view_reads_its_own_saved_state() {
        let snap = sample();
        let mut open = GroupsOpen::default();
        open.set(PanelView::Compact, GROUP_WSL, true);
        open.set(PanelView::Expanded, GROUP_WSL, false);
        let subs = |view| {
            let mode = Mode {
                sort: Sort::Memory,
                view,
                open: open.clone(),
                shown: TilesShown::default(),
                picks: Picks::default(),
                low_card: 0.0,
            };
            let (hist, extra) = (History::default(), Extra::default());
            let now = Instant::now();
            build(&snap, &extra, &hist, &mode, now)
                .apps
                .iter()
                .filter(|r| r.kind == RowKind::Sub)
                .count()
        };
        assert_eq!(subs(PanelView::Expanded), 0);
        assert_eq!(subs(PanelView::Compact), SUB_ROWS);
    }

    #[test]
    fn row_heights_are_the_ones_the_panel_draws() {
        // These are the Metrics of ui/panel.slint.
        assert_eq!(row_height(RowKind::App, false), 53.0);
        assert_eq!(row_height(RowKind::Wsl, false), 53.0);
        assert_eq!(row_height(RowKind::Sub, false), 24.0);
        assert_eq!(row_height(RowKind::App, true), 29.0);
        assert_eq!(row_height(RowKind::Wsl, true), 29.0);
        assert_eq!(row_height(RowKind::Sub, true), 22.0);
    }

    #[test]
    fn the_compact_network_tile_has_its_unit_small_and_the_battery_only_when_there_is_one() {
        let x = Extra::stress(1);
        let t = tiles(&x, &Picks::default());
        assert_eq!(
            (t.net_down.as_str(), t.net_down_unit.as_str()),
            ("\u{2193} 999", "KB/s")
        );
        assert_eq!(t.net_big, "\u{2193} 999 KB/s");
        assert_eq!(t.net_sub, "\u{2191} 99.9 MB/s");
        assert!(t.battery.is_some());
        assert!(
            tiles(&Extra::default(), &Picks::default())
                .battery
                .is_none()
        );
    }

    #[test]
    fn rates_drop_the_decimal_from_ten_up() {
        assert_eq!(format_bytes_at(77 * (1 << 20), 10.0), "77 MB");
        assert_eq!(format_bytes_at(4_400_000, 10.0), "4.2 MB");
        assert_eq!(format_bytes_at(110 * (1 << 20), 10.0), "110 MB");
    }

    #[test]
    fn missing_gpu_says_so_and_battery_shows_when_present() {
        let bat = |pct, plugged, mins_left| {
            Some(pulse_readings::Battery {
                pct,
                plugged,
                mins_left,
            })
        };
        let x = Extra {
            battery: bat(86, true, None),
            ..Extra::default()
        };
        let t = tiles(&x, &Picks::default());
        assert_eq!(t.gpu[0].big, "Not reported");
        assert!(t.gpu[0].missing && t.gpu[0].frac == 0.0);
        let b = t.battery.unwrap();
        assert_eq!((b.big.as_str(), b.sub.as_str()), ("86%", "plugged in"));
        assert_eq!(tiles(&Extra::default(), &Picks::default()).battery, None);
        // Round 11's words on battery: whole hours from an hour on.
        let words = |b: Option<pulse_readings::Battery>| battery_words(&b.unwrap());
        assert_eq!(words(bat(64, false, None)), "on battery");
        assert_eq!(words(bat(64, false, Some(185))), "on battery, 3 h left");
        assert_eq!(words(bat(64, false, Some(89))), "on battery, 1 h left");
        assert_eq!(words(bat(64, false, Some(90))), "on battery, 2 h left");
        assert_eq!(words(bat(9, false, Some(45))), "on battery, 45 min left");
        assert_eq!(words(bat(9, true, Some(45))), "plugged in");
        let low = |pct, plugged| {
            tiles(
                &Extra {
                    battery: bat(pct, plugged, None),
                    ..Extra::default()
                },
                &Picks::default(),
            )
            .battery
            .unwrap()
            .low
        };
        assert!(low(15, false) && low(12, false) && low(0, false));
        assert!(!low(16, false), "above the line");
        assert!(!low(12, true), "plugged in is not a warning");
    }

    fn card(name: &str, busy: Option<f32>, lead: GpuEngine, used: u64, total: u64) -> Gpu {
        Gpu {
            luid: name.len().try_into().unwrap(),
            name: name.into(),
            busy_pct: busy,
            lead: busy.map(|_| lead),
            mem_used: Some(used),
            mem_total: Some(total),
        }
    }

    fn gpu_tiles(gpus: Vec<Gpu>) -> Tiles {
        tiles(
            &Extra {
                gpus,
                ..Extra::default()
            },
            &Picks::default(),
        )
    }

    fn detail(luid: u64, temp: Option<f32>, integrated: bool) -> pulse_readings::GpuDetail {
        pulse_readings::GpuDetail {
            luid,
            temp_c: temp,
            hotspot_c: None,
            integrated: Some(integrated),
            shared_used: None,
        }
    }

    #[test]
    fn one_card_shows_its_use_temperature_and_video_memory() {
        let gb = 1u64 << 30;
        let rx = card(
            "AMD Radeon RX 7800 XT",
            Some(12.4),
            GpuEngine::Compute,
            gb * 92 / 10,
            16_368 << 20,
        );
        let x = Extra {
            gpu_detail: vec![detail(rx.luid, Some(54.4), false)],
            gpus: vec![rx],
            ..Extra::default()
        };
        let t = tiles(&x, &Picks::default());
        assert_eq!(t.gpu.len(), 1);
        let g = &t.gpu[0];
        assert_eq!(g.head, "Graphics");
        // The temperature beside the percent; the kind of work ("Compute")
        // is the Graphics card's, never the tile's.
        assert_eq!((g.big.as_str(), g.temp.as_str()), ("12%", "54 \u{b0}C"));
        assert_eq!(g.sub, "9.2 of 16 GB");
        assert!(!g.missing && (g.frac - 0.124).abs() < 1e-6);
    }

    #[test]
    fn a_missing_temperature_is_na_on_the_tile_and_unread_details_say_nothing() {
        let x = |detail: Vec<pulse_readings::GpuDetail>| Extra {
            gpus: vec![card("X", Some(40.0), GpuEngine::ThreeD, 0, 1 << 30)],
            gpu_detail: detail,
            ..Extra::default()
        };
        let luid = card("X", None, GpuEngine::ThreeD, 0, 0).luid;
        let temp = |e: &Extra| tiles(e, &Picks::default()).gpu[0].temp.clone();
        // The driver gives no temperature: "N/A".
        assert_eq!(temp(&x(vec![detail(luid, None, false)])), "N/A");
        // The details list other cards only: no temperature for this one.
        assert_eq!(temp(&x(vec![detail(luid + 9, Some(50.0), false)])), "N/A");
        // A reading taken while the panel was hidden has no details at all:
        // the tile says nothing rather than "N/A".
        assert_eq!(temp(&x(Vec::new())), "");
        assert_eq!(
            temp(&x(vec![detail(luid, Some(71.6), false)])),
            "72 \u{b0}C"
        );
        assert_eq!(
            tile_temp(&card("Y", None, GpuEngine::ThreeD, 0, 0), &[]),
            ""
        );
    }

    #[test]
    fn video_memory_reads_used_of_total() {
        let (gb, mb) = (1u64 << 30, 1u64 << 20);
        assert_eq!(
            video_memory(Some(gb * 92 / 10), Some(16 * gb)),
            "9.2 of 16 GB"
        );
        assert_eq!(video_memory(Some(0), Some(16_368 * mb)), "0.0 of 16 GB");
        assert_eq!(
            video_memory(Some(100 * mb), Some(512 * mb)),
            "0.1 of 0.5 GB"
        );
        assert_eq!(
            video_memory(Some(gb * 959 / 10), Some(96 * gb)),
            "95.9 of 96 GB"
        );
        assert_eq!(
            video_memory(Some(120 * gb), Some(128 * gb)),
            "120 of 128 GB"
        );
        assert_eq!(video_memory(Some(gb * 3), None), "3.0 GB used");
        assert_eq!(video_memory(Some(gb * 3), Some(0)), "3.0 GB used");
        assert_eq!(video_memory(None, Some(gb)), "");
    }

    #[test]
    fn an_idle_built_in_card_never_takes_the_tile_and_stars_take_turns() {
        let gb = 1u64 << 30;
        let built_in = || {
            card(
                "AMD Radeon(TM) Graphics",
                Some(90.0),
                GpuEngine::ThreeD,
                gb / 4,
                gb / 2,
            )
        };
        let big = || {
            card(
                "AMD Radeon RX 7800 XT",
                Some(2.0),
                GpuEngine::ThreeD,
                6 * gb,
                16 * gb,
            )
        };
        let x = Extra {
            gpus: vec![built_in(), big()],
            ..Extra::default()
        };
        // No star: the most video memory, even when the other is busier.
        let t = tiles(&x, &Picks::default());
        let heads = |t: &Tiles| t.gpu.iter().map(|g| g.head.clone()).collect::<Vec<_>>();
        assert_eq!(heads(&t), ["RX 7800 XT"]);
        assert_eq!(t.gpu[0].big, "2%");
        let id = |name: &str| pulse_platform::CardChoice {
            name: name.into(),
            nth: 0,
        };
        // The built-in one starred: its short name, or "Built-in" once the
        // details say it is the processor's own.
        let fav = Picks {
            cards: vec![id("AMD Radeon(TM) Graphics")],
            ..Picks::default()
        };
        let t = tiles(&x, &fav);
        assert_eq!(heads(&t), ["Radeon Graphics"]);
        assert_eq!(t.gpu[0].big, "90%");
        let mut known = x.clone();
        known.gpu_detail = vec![detail(known.gpus[0].luid, Some(46.0), true)];
        assert_eq!(heads(&tiles(&known, &fav)), ["Built-in"]);
        // Both starred: the tile takes turns, in the reader's order.
        let both = Picks {
            cards: vec![id("AMD Radeon RX 7800 XT"), id("AMD Radeon(TM) Graphics")],
            ..Picks::default()
        };
        assert_eq!(heads(&tiles(&x, &both)), ["Radeon Graphics", "RX 7800 XT"]);
        // A starred card that is away: the default.
        let gone = Picks {
            cards: vec![id("Gone")],
            ..Picks::default()
        };
        assert_eq!(heads(&tiles(&x, &gone)), ["RX 7800 XT"]);
        // One card keeps the plain title, whatever is starred.
        let one = Extra {
            gpus: vec![big()],
            ..Extra::default()
        };
        assert_eq!(heads(&tiles(&one, &fav)), ["Graphics"]);
        // The big card switched off in Settings: the built-in one is the
        // only card, so the tile says "Graphics", starred or not.
        let off = Picks {
            hidden_cards: vec![id("AMD Radeon RX 7800 XT")],
            ..both.clone()
        };
        let t = tiles(&x, &off);
        assert_eq!(heads(&t), ["Graphics"]);
        assert_eq!(t.gpu[0].big, "90%");
    }

    #[test]
    fn graphics_temperature_off_leaves_the_tile_without_one() {
        let rx = card("RX", Some(12.0), GpuEngine::ThreeD, 1 << 30, 16 << 30);
        let x = Extra {
            gpu_detail: vec![detail(rx.luid, Some(54.0), false)],
            gpus: vec![rx],
            ..Extra::default()
        };
        let off = Picks {
            gpu_temp: false,
            ..Picks::default()
        };
        assert_eq!(tiles(&x, &off).gpu[0].temp, "");
        assert_eq!(tiles(&x, &Picks::default()).gpu[0].temp, "54 \u{b0}C");
        // Not "N/A" either, when the driver gives none.
        let mut cold = x.clone();
        cold.gpu_detail[0].temp_c = None;
        assert_eq!(tiles(&cold, &off).gpu[0].temp, "");
    }

    #[test]
    fn settings_lists_every_card_with_its_star_and_show_switch() {
        let gb = 1u64 << 30;
        let igp = card(
            "AMD Radeon(TM) Graphics",
            Some(1.0),
            GpuEngine::ThreeD,
            gb / 4,
            gb / 2,
        );
        let rx = card(
            "AMD Radeon RX 7800 XT",
            Some(5.0),
            GpuEngine::ThreeD,
            6 * gb,
            16 * gb,
        );
        let gpus = vec![rx, igp];
        let detail = vec![detail(gpus[1].luid, Some(46.0), true)];
        let id = |name: &str| pulse_platform::CardChoice {
            name: name.into(),
            nth: 0,
        };
        let flags = |c: &[SetCardView]| {
            c.iter()
                .map(|c| (c.shown, c.star, c.star_last, c.show_last))
                .collect::<Vec<_>>()
        };
        // Round 11's default: both shown, the big card starred and alone on
        // the tile, so its star stays.
        let c = set_cards(&gpus, &detail, &Picks::default());
        assert_eq!(c[0].name, "AMD Radeon RX 7800 XT");
        assert!(!c[0].built_in && c[1].built_in);
        assert_eq!(
            flags(&c),
            [(true, true, true, false), (true, false, false, false)]
        );
        // The big card switched off: the built-in one is on the tile, alone
        // and the last shown, so neither its star nor its switch can go.
        let off = Picks {
            hidden_cards: vec![id("AMD Radeon RX 7800 XT")],
            ..Picks::default()
        };
        assert_eq!(
            flags(&set_cards(&gpus, &detail, &off)),
            [(false, false, false, false), (true, true, true, true)]
        );
        // Both starred: either star can go.
        let both = Picks {
            cards: vec![id("AMD Radeon RX 7800 XT"), id("AMD Radeon(TM) Graphics")],
            ..Picks::default()
        };
        assert_eq!(
            flags(&set_cards(&gpus, &detail, &both)),
            [(true, true, false, false), (true, true, false, false)]
        );
        assert!(set_cards(&[], &[], &Picks::default()).is_empty());
    }

    #[test]
    fn two_identical_cards_are_told_apart_by_order() {
        let gb = 1u64 << 30;
        let twin = |busy| {
            card(
                "NVIDIA GeForce RTX 3060",
                Some(busy),
                GpuEngine::ThreeD,
                gb,
                12 * gb,
            )
        };
        let x = Extra {
            gpus: vec![twin(10.0), twin(70.0)],
            ..Extra::default()
        };
        let star = |nth| Picks {
            cards: vec![pulse_platform::CardChoice {
                name: "NVIDIA GeForce RTX 3060".into(),
                nth,
            }],
            ..Picks::default()
        };
        assert_eq!(tiles(&x, &star(1)).gpu[0].big, "70%");
        assert_eq!(tiles(&x, &star(0)).gpu[0].big, "10%");
    }

    #[test]
    fn several_cards_show_the_one_with_the_most_memory_by_its_short_name() {
        let gb = 1u64 << 30;
        let t = gpu_tiles(vec![
            card(
                "AMD Radeon(TM) Graphics",
                Some(1.0),
                GpuEngine::ThreeD,
                0,
                gb / 2,
            ),
            card(
                "NVIDIA GeForce RTX 4090",
                Some(64.0),
                GpuEngine::Compute,
                20 * gb,
                24 * gb,
            ),
        ]);
        assert_eq!(t.gpu[0].head, "RTX 4090");
        assert_eq!(t.gpu[0].big, "64%");
        assert_eq!(t.gpu[0].sub, "20.0 of 24 GB");
        // Both idle: the card with more memory, not the integrated graphics.
        let t = gpu_tiles(vec![
            card(
                "AMD Radeon(TM) Graphics",
                Some(0.0),
                GpuEngine::ThreeD,
                0,
                gb / 2,
            ),
            card(
                "AMD Radeon RX 7800 XT",
                Some(0.0),
                GpuEngine::ThreeD,
                gb,
                16 * gb,
            ),
        ]);
        assert_eq!(t.gpu[0].head, "RX 7800 XT");
        // A card without a name says what it is.
        let t = gpu_tiles(vec![
            card("", Some(5.0), GpuEngine::ThreeD, 0, gb),
            card("", Some(1.0), GpuEngine::ThreeD, 0, gb),
        ]);
        assert_eq!(t.gpu[0].head, "Graphics card");
    }

    #[test]
    fn card_names_lose_the_shared_maker_words() {
        for (name, short) in [
            ("AMD Radeon RX 7800 XT", "RX 7800 XT"),
            ("NVIDIA GeForce RTX 4090", "RTX 4090"),
            ("NVIDIA RTX A6000", "RTX A6000"),
            ("AMD Radeon(TM) Graphics", "Radeon Graphics"),
            ("Intel(R) UHD Graphics 770", "UHD Graphics 770"),
            ("Intel(R) Arc(TM) A770 Graphics", "Arc A770 Graphics"),
            ("Intel(R) Iris(R) Xe Graphics", "Iris Xe Graphics"),
            ("NVIDIA", "NVIDIA"),
            (
                "Qualcomm(R) Adreno(TM) X1-85 GPU",
                "Qualcomm Adreno X1-85 GPU",
            ),
            ("  AMD   Radeon RX 6600  ", "RX 6600"),
        ] {
            assert_eq!(short_gpu_name(name), short, "{name}");
        }
    }

    #[test]
    fn no_reading_stays_not_reported() {
        // No card at all.
        let t = gpu_tiles(Vec::new());
        assert_eq!(t.gpu.len(), 1);
        let g = &t.gpu[0];
        assert_eq!(
            (g.head.as_str(), g.big.as_str()),
            ("Graphics", "Not reported")
        );
        assert!(g.missing && g.frac == 0.0);
        assert_eq!((g.temp.as_str(), g.sub.as_str()), ("", ""));
        // A card without an engine reading: still "Not reported", never 0%,
        // with its memory when that is known, and no temperature after it.
        let c = card("X", None, GpuEngine::Compute, 1 << 30, 4 << 30);
        let t = tiles(
            &Extra {
                gpu_detail: vec![detail(c.luid, Some(50.0), false)],
                gpus: vec![c],
                ..Extra::default()
            },
            &Picks::default(),
        );
        assert_eq!(t.gpu[0].big, "Not reported");
        assert!(t.gpu[0].missing && t.gpu[0].temp.is_empty());
        assert_eq!(t.gpu[0].sub, "1.0 of 4 GB");
    }

    #[test]
    fn the_stress_cards_are_the_widest_figures() {
        let t = gpu_tiles(stress_gpus(2));
        assert_eq!(t.gpu[0].head, "RTX 4090 Laptop GPU with a very long name");
        assert_eq!(t.gpu[0].big, "100%");
        assert_eq!(t.gpu[0].sub, "95.9 of 96 GB");
        let t = gpu_tiles(stress_gpus(1));
        assert_eq!(t.gpu[0].head, "Graphics");
        assert!(stress_gpus(0).is_empty());
    }

    fn row(name: &str, exe: &str, mem_mb: u64, cpu: f32) -> AppRow {
        AppRow {
            name: name.into(),
            exe: exe.into(),
            processes: 1,
            mem_bytes: mem_mb * (1 << 20),
            out_bytes: 0,
            cpu_pct: cpu,
            path: None,
        }
    }

    #[test]
    fn a_hyper_v_vmmem_row_is_not_the_wsl_row() {
        for sort in [Sort::Memory, Sort::Processor] {
            let mut snap = sample();
            let vm = row("Virtual machine", "vmmem", 900, 3.0);
            let wsl = row("WSL (Linux)", "vmmemWSL", 3400, 4.0);
            snap.apps = vec![wsl.clone(), vm.clone()];
            snap.apps_by_cpu = vec![wsl, vm];
            let rows = app_rows(&snap, sort);
            assert_eq!(
                rows.iter().filter(|r| r.kind == RowKind::Wsl).count(),
                1,
                "{sort:?}"
            );
            let vm_row = rows.iter().find(|r| r.name == "Virtual machine").unwrap();
            assert_eq!(vm_row.kind, RowKind::App);
            assert_eq!(vm_row.detail, "vmmem");
            assert!(vm_row.path.is_none());
            // Only the WSL row is followed by Linux rows.
            let at = rows.iter().position(|r| r.kind == RowKind::Wsl).unwrap();
            assert!(rows[at + 1].kind == RowKind::Sub);
            assert!(
                rows.iter().filter(|r| r.kind == RowKind::Sub).count()
                    == snap.wsl.as_ref().unwrap().procs.len()
            );
        }
        let mut snap = sample();
        snap.apps = vec![row("Virtual machine", "vmmem", 900, 3.0)];
        snap.apps_by_cpu = snap.apps.clone();
        // A vmmem row alone does not stop the WSL row from being added.
        let rows = app_rows(&snap, Sort::Memory);
        assert_eq!(rows.iter().filter(|r| r.kind == RowKind::Wsl).count(), 1);
        assert!(is_wsl(&row("x", "VMMEMWSL.exe", 1, 0.0)));
        assert!(!is_wsl(&row("x", "vmmemwsl2", 1, 0.0)));
    }

    #[test]
    fn the_added_wsl_row_sets_the_bars_and_sits_in_its_sorted_place() {
        let mut snap = sample();
        snap.apps = vec![
            row("Google Chrome", "chrome.exe", 2100, 6.0),
            row("Code", "code.exe", 800, 2.0),
            row("Notes", "notes.exe", 100, 0.1),
        ];
        snap.apps_by_cpu = vec![
            snap.apps[0].clone(),
            snap.apps[1].clone(),
            snap.apps[2].clone(),
        ];
        snap.wsl.as_mut().unwrap().mem_bytes = 3400 * (1 << 20);
        let rows = app_rows(&snap, Sort::Memory);
        assert_eq!(rows[0].kind, RowKind::Wsl, "3.4 GB beats Chrome 2.1 GB");
        assert!((rows[0].frac - 1.0).abs() < 1e-6);
        let chrome = rows.iter().find(|r| r.name == "Google Chrome").unwrap();
        assert!(
            (chrome.frac - 2100.0 / 3400.0).abs() < 1e-4,
            "{}",
            chrome.frac
        );
        // A smaller WSL lands between the apps.
        snap.wsl.as_mut().unwrap().mem_bytes = 500 * (1 << 20);
        let rows = app_rows(&snap, Sort::Memory);
        let order: Vec<&str> = rows
            .iter()
            .filter(|r| r.kind != RowKind::Sub)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(order, ["Google Chrome", "Code", "WSL (Linux)", "Notes"]);
        // The biggest app is still full.
        assert!((rows[0].frac - 1.0).abs() < 1e-6);
        // Smallest of all goes last.
        snap.wsl.as_mut().unwrap().mem_bytes = 10 * (1 << 20);
        let rows = app_rows(&snap, Sort::Memory);
        let last_app = rows.iter().rev().find(|r| r.kind != RowKind::Sub).unwrap();
        assert_eq!(last_app.kind, RowKind::Wsl);
    }

    #[test]
    fn processor_sort_places_wsl_by_its_processor_use() {
        let mut snap = sample();
        snap.apps_by_cpu = vec![
            row("Google Chrome", "chrome.exe", 2100, 6.0),
            row("Code", "code.exe", 800, 2.0),
        ];
        snap.wsl.as_mut().unwrap().cpu_pct = 4.0;
        let rows = app_rows(&snap, Sort::Processor);
        let order: Vec<&str> = rows
            .iter()
            .filter(|r| r.kind != RowKind::Sub)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(order, ["Google Chrome", "WSL (Linux)", "Code"]);
        snap.wsl.as_mut().unwrap().cpu_pct = 40.0;
        let rows = app_rows(&snap, Sort::Processor);
        assert_eq!(rows[0].kind, RowKind::Wsl);
        assert!((rows[0].frac - 1.0).abs() < 1e-6);
        assert!(rows.iter().find(|r| r.name == "Code").unwrap().frac < 0.1);
    }

    #[test]
    fn the_first_open_says_the_apps_are_being_read() {
        let mut snap = sample();
        snap.apps.clear();
        snap.apps_by_cpu.clear();
        snap.wsl = None;
        for sort in [Sort::Memory, Sort::Processor] {
            let rows = app_rows(&snap, sort);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, RowKind::Reading);
            assert_eq!(rows[0].name, "Reading apps\u{2026}");
        }
    }

    #[test]
    fn rounding_never_leaves_a_figure_that_needs_a_bigger_unit() {
        let mb = |x: f64| (x * 1_048_576.0) as u64;
        let kb = |x: f64| (x * 1024.0) as u64;
        assert_eq!(format_bytes(mb(99.96)), "100 MB");
        assert_eq!(format_bytes(mb(99.94)), "99.9 MB");
        assert_eq!(format_bytes(kb(999.6)), "1.0 MB");
        assert_eq!(format_bytes(kb(999.4)), "999 KB");
        assert_eq!(format_bytes(mb(999.7)), "1.0 GB");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1000), "1.0 KB");
        assert_eq!(format_bytes_at(mb(9.96), 10.0), "10 MB");
        assert_eq!(format_bytes_at(mb(9.94), 10.0), "9.9 MB");
        assert_eq!(format_bytes_at(kb(999.6), 10.0), "1.0 MB");
        assert_eq!(format_bytes_at(mb(999.7), 10.0), "1.0 GB");
        assert_eq!(format_bytes(100 * (1 << 30) - 1), "100 GB");
        assert_eq!(format_bytes(2100 * (1 << 20)), "2.1 GB");
    }

    fn session(
        label: &str,
        folder: Option<&str>,
        mem_mb: u64,
        cpu: f32,
        busy: bool,
        pid: u32,
    ) -> WslSession {
        WslSession {
            label: label.into(),
            folder: folder.map(Into::into),
            mem_bytes: mem_mb << 20,
            cpu_pct: cpu,
            busy,
            run_secs: Some(u64::from(pid) * 60),
            pid,
        }
    }

    fn with_sessions(sessions: Vec<WslSession>) -> Snapshot {
        let mut snap = sample();
        snap.wsl.as_mut().unwrap().sessions = sessions;
        snap
    }

    #[test]
    fn a_session_row_is_the_agent_its_folder_a_dot_and_the_value_of_the_sort() {
        let snap = with_sessions(vec![
            session("Claude Code", Some("pulse"), 640, 2.6, true, 1),
            session("Codex CLI", None, 236, 0.0, false, 2),
        ]);
        let mem = app_rows(&snap, Sort::Memory);
        let m = subs(&mem);
        assert_eq!(m[0].name, "Claude Code \u{b7} pulse");
        assert_eq!((m[0].dot, m[0].value.as_str()), (Dot::Busy, "640 MB"));
        assert_eq!(m[0].mark.map(|x| x.slug), Some("claude"));
        assert!(!m[0].agent && m[0].count.is_empty());
        // No readable folder: the agent's name alone.
        assert_eq!(m[1].name, "Codex CLI");
        assert_eq!((m[1].dot, m[1].value.as_str()), (Dot::Idle, "236 MB"));
        // Programs follow the sessions, with no dot.
        assert!(m[2..].iter().all(|r| r.dot == Dot::None));
        assert_eq!(m.len(), SUB_ROWS);
        let cpu = app_rows(&snap, Sort::Processor);
        let c = subs(&cpu);
        assert_eq!(c[0].value, "2.6%");
        assert_eq!(c[1].value, "0.0%");
        assert_eq!(c[0].dot, Dot::Busy);
    }

    #[test]
    fn sessions_that_look_alike_show_how_long_they_run() {
        let snap = with_sessions(vec![
            session("Claude Code", Some("pulse"), 640, 0.0, false, 130),
            session("Claude Code", Some("pulse"), 400, 0.0, false, 14),
            session("Claude Code", Some("shop-site"), 300, 0.0, false, 5),
        ]);
        let rows = app_rows(&snap, Sort::Memory);
        let m = subs(&rows);
        assert_eq!(
            m.iter().take(3).map(|r| r.age.as_str()).collect::<Vec<_>>(),
            ["2h 10m", "14m", ""]
        );
    }

    #[test]
    fn many_sessions_fold_and_leave_room_for_the_programs() {
        let many: Vec<WslSession> = (0..14)
            .map(|i| {
                session(
                    "Claude Code",
                    Some("shop-site"),
                    100 + u64::from(i),
                    0.0,
                    false,
                    10 + i,
                )
            })
            .collect();
        let snap = with_sessions(many);
        for sort in [Sort::Memory, Sort::Processor] {
            let rows = app_rows(&snap, sort);
            let m = subs(&rows);
            assert_eq!(m.len(), SUB_ROWS, "{sort:?}");
            // Three sessions, the fold, then two programs.
            assert!(
                m[..3]
                    .iter()
                    .all(|r| r.name == "Claude Code \u{b7} shop-site")
            );
            assert_eq!(m[3].name, "Claude Code \u{b7} 11 idle");
            assert_eq!(m[3].dot, Dot::Idle);
            assert!(m[3].age.is_empty());
            assert!(m[4..].iter().all(|r| r.dot == Dot::None));
        }
        let mem = app_rows(&snap, Sort::Memory);
        // 100..=113 MB: the fold holds the 11 smallest, 100 to 110 MB.
        assert_eq!(
            subs(&mem)[3].value,
            format_bytes((100..=110u64).sum::<u64>() << 20)
        );
        // The group still closes after the last row.
        assert!(
            mem.iter()
                .rev()
                .find(|r| r.kind == RowKind::Sub)
                .unwrap()
                .group_end
        );
    }

    #[test]
    fn a_busy_fold_has_a_busy_dot_and_the_stress_data_fits() {
        let mut snap = sample();
        stress_snapshot(&mut snap);
        let w = snap.wsl.as_ref().unwrap();
        assert_eq!(w.agent_count(), 14);
        for sort in [Sort::Memory, Sort::Processor] {
            let rows = app_rows(&snap, sort);
            let m = subs(&rows);
            assert_eq!(m.len(), SUB_ROWS);
            assert_eq!(m.iter().filter(|r| r.dot != Dot::None).count(), 4);
            // Busy sessions lead.
            assert_eq!(m[0].dot, Dot::Busy);
            assert_eq!(m[1].dot, Dot::Busy);
            assert_eq!(m[2].dot, Dot::Idle);
        }
    }

    #[test]
    fn no_sessions_leave_the_programs_alone() {
        let snap = with_sessions(Vec::new());
        let rows = app_rows(&snap, Sort::Memory);
        assert!(subs(&rows).iter().all(|r| r.dot == Dot::None));
        assert_eq!(subs(&rows).len(), SUB_ROWS);
    }
}
