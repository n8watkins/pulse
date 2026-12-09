//! The history behind the detail cards' charts: the last 3 minutes, hour and
//! 24 hours of a reading, in a fixed amount of memory.
//!
//! Every reading goes into three tiers at once, each a ring of time buckets:
//! 2 s buckets for 3 minutes, 30 s buckets for an hour and 10 minute buckets
//! for a day. A bucket keeps the mean and the peak of the readings that fell
//! in it, so older data is kept downsampled, never as single readings.
//! Nothing grows with time: a [`Series`] is [`Series::BYTES`] bytes from its
//! first reading to its millionth. A push is a few additions, so feeding the
//! store while the panel is hidden costs nothing measurable; the charts are
//! only drawn from it while a card is open.
//!
//! The store lives as long as the app (the reader thread feeds it), so it
//! survives the panel closing; it is not saved, so it starts empty with Pulse
//! and the cards say how long Pulse has been running until a range is full.
//!
//! Plain code with no toolkit types, unit tested on any machine.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// A chart's time range. The cards open on [`Range::DEFAULT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Min3,
    Hour1,
    Hour24,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::Min3, Range::Hour1, Range::Hour24];
    /// "Long enough to show a trend, short enough to read."
    pub const DEFAULT: Range = Range::Hour1;

    /// The range button at `i` (0 to 2), the default for anything else.
    pub fn from_index(i: i32) -> Self {
        usize::try_from(i)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
            .unwrap_or(Self::DEFAULT)
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// How much time the chart shows.
    pub fn span(self) -> Duration {
        Duration::from_secs(u64::from(self.tier().span_s()))
    }

    /// The label at the chart's left end.
    pub fn ago(self) -> &'static str {
        match self {
            Range::Min3 => "3 min ago",
            Range::Hour1 => "1 hour ago",
            Range::Hour24 => "24 hours ago",
        }
    }

    fn tier(self) -> TierSpec {
        TIERS[self.index()]
    }
}

/// One tier's shape: bucket length, bucket count, and the longest gap a
/// chart line bridges (a hidden Pulse reads every 2 to 10 s, so a 2 s tier
/// has empty buckets between readings; a longer gap, such as the PC
/// sleeping, breaks the line).
#[derive(Clone, Copy, Debug)]
struct TierSpec {
    bucket_s: u32,
    slots: usize,
    bridge_s: u32,
}

impl TierSpec {
    fn span_s(self) -> u32 {
        self.bucket_s * u32::try_from(self.slots).unwrap_or(u32::MAX)
    }
}

const TIERS: [TierSpec; 3] = [
    TierSpec {
        bucket_s: 2,
        slots: 90,
        bridge_s: 15,
    },
    TierSpec {
        bucket_s: 30,
        slots: 120,
        bridge_s: 95,
    },
    TierSpec {
        bucket_s: 600,
        slots: 144,
        bridge_s: 1_900,
    },
];

/// One time bucket: which bucket it is (0 is empty, else the bucket's number
/// plus one, so a slot left from an earlier lap of the ring is told apart),
/// how many readings fell in it, their sum and their peak.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Slot {
    tag: u32,
    n: u32,
    sum: f32,
    max: f32,
}

#[derive(Clone, Debug)]
struct Tier {
    spec: TierSpec,
    slots: Box<[Slot]>,
}

impl Tier {
    fn new(spec: TierSpec) -> Self {
        Self {
            spec,
            slots: vec![Slot::default(); spec.slots].into_boxed_slice(),
        }
    }

    fn bucket(&self, t: f64) -> u32 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let b = (t.max(0.0) / f64::from(self.spec.bucket_s)) as u32;
        b
    }

    fn push(&mut self, t: f64, v: f32) {
        let b = self.bucket(t);
        let tag = b.saturating_add(1);
        let s = &mut self.slots[b as usize % self.spec.slots];
        if s.tag == tag {
            s.n += 1;
            s.sum += v;
            s.max = s.max.max(v);
        } else {
            *s = Slot {
                tag,
                n: 1,
                sum: v,
                max: v,
            };
        }
    }

    /// The filled buckets of the last `slots` buckets up to time `now`,
    /// oldest first, as (bucket middle in seconds, mean, peak).
    fn points(&self, now: f64) -> Vec<Point> {
        let last = self.bucket(now);
        let n = u32::try_from(self.spec.slots).unwrap_or(u32::MAX);
        let first = last.saturating_sub(n - 1);
        let half = f64::from(self.spec.bucket_s) / 2.0;
        (first..=last)
            .filter_map(|b| {
                let s = self.slots[b as usize % self.spec.slots];
                #[allow(clippy::cast_precision_loss)]
                (s.tag == b + 1 && s.n > 0).then(|| Point {
                    // The newest bucket is still filling: it sits at `now`.
                    t: (f64::from(b) * f64::from(self.spec.bucket_s) + half).min(now),
                    mean: s.sum / s.n as f32,
                    max: s.max,
                })
            })
            .collect()
    }
}

/// A bucket of a range, ready to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// The bucket's middle, in seconds since the store started.
    pub t: f64,
    pub mean: f32,
    pub max: f32,
}

/// One reading over time (memory in use, processor use, one card's use...),
/// in the three ranges.
#[derive(Clone, Debug)]
pub struct Series {
    tiers: [Tier; 3],
}

impl Default for Series {
    fn default() -> Self {
        Self {
            tiers: TIERS.map(Tier::new),
        }
    }
}

impl Series {
    /// What one series takes in memory, whatever it has seen: the buckets of
    /// the three tiers (90 + 120 + 144 of 16 bytes) and the tiers themselves.
    #[cfg(test)]
    pub const BYTES: usize = (90 + 120 + 144) * size_of::<Slot>() + size_of::<Series>();

    /// Adds a reading taken `t` seconds after the store started.
    pub fn push(&mut self, t: f64, v: f32) {
        for tier in &mut self.tiers {
            tier.push(t, v);
        }
    }

    /// The range's filled buckets up to `now` (seconds since the start),
    /// oldest first.
    pub fn points(&self, range: Range, now: f64) -> Vec<Point> {
        self.tiers[range.index()].points(now)
    }

    /// The heap and inline bytes this series holds now.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self
                .tiers
                .iter()
                .map(|t| t.slots.len() * size_of::<Slot>())
                .sum::<usize>()
    }
}

/// The longest gap a range's chart line bridges, in seconds.
pub fn bridge_s(range: Range) -> f64 {
    f64::from(range.tier().bridge_s)
}

/// Growth in an app's memory, for "Grew most" in the Memory card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grower {
    /// The executable ("chrome.exe") and the scan's name for it.
    pub exe: String,
    pub name: String,
    /// Bytes gained since its lowest point in the window.
    pub bytes: u64,
    /// Seconds from that lowest point to the newest scan.
    pub secs: u64,
}

/// Growth smaller than this is not named: "No app grew by more than 100 MB".
pub const GROWTH_FLOOR: u64 = 100 << 20;

/// Program memory once a minute for the last hour, from the cheap scan
/// ([`pulse_readings::Source::app_totals`]): at most [`APP_SCANS`] scans of
/// at most [`pulse_readings::APP_TOTALS`] programs, each a key (a hash of the
/// executable's name) and a size in MB, 8 bytes; and the names of the newest
/// scan's programs only. A hash shared by two programs could only mix up two
/// of the 32 biggest programs' histories, never make up a figure.
#[derive(Clone, Debug, Default)]
pub struct AppHistory {
    scans: VecDeque<(f64, Vec<(u32, u32)>)>,
    /// (exe, name) of the newest scan, in its order.
    names: Vec<(String, String)>,
}

/// Scans kept: one an hour ago and one a minute for the hour since.
pub const APP_SCANS: usize = 61;
/// Seconds between scans.
pub const APP_EVERY_S: f64 = 60.0;
const HOUR_S: f64 = 3_600.0;

/// FNV-1a of the lowercase executable name.
fn key(exe: &str) -> u32 {
    exe.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    })
}

impl AppHistory {
    /// Whether a scan is due at `t` (seconds since the start).
    pub fn due(&self, t: f64) -> bool {
        self.scans
            .back()
            .is_none_or(|(last, _)| t - last >= APP_EVERY_S - 1.0)
    }

    /// Adds a scan taken at `t`. The names are kept for this newest scan only
    /// (only a program running now is named), the older scans keep keys.
    pub fn push(&mut self, t: f64, totals: &[pulse_readings::AppTotal]) {
        let list = &totals[..totals.len().min(pulse_readings::APP_TOTALS)];
        let row: Vec<(u32, u32)> = list
            .iter()
            .map(|a| {
                (
                    key(&a.exe),
                    u32::try_from(a.mem_bytes >> 20).unwrap_or(u32::MAX),
                )
            })
            .collect();
        self.names.clear();
        self.names
            .extend(list.iter().map(|a| (a.exe.clone(), a.name.clone())));
        self.scans.push_back((t, row));
        while self.scans.len() > APP_SCANS {
            self.scans.pop_front();
        }
    }

    /// Seconds the scans cover, up to an hour.
    pub fn covered_s(&self) -> f64 {
        match (self.scans.front(), self.scans.back()) {
            (Some((a, _)), Some((b, _))) => (b - a).min(HOUR_S),
            _ => 0.0,
        }
    }

    /// The program whose memory grew the most from its lowest point in the
    /// last hour to the newest scan, when that is at least [`GROWTH_FLOOR`].
    /// The time is from the last scan at that low, when the climb began.
    pub fn grew_most(&self) -> Option<Grower> {
        let (now, newest) = self.scans.back()?;
        let mut best: Option<(u64, u64, usize)> = None;
        for (at, &(id, mb)) in newest.iter().enumerate() {
            let mut low = (mb, *now);
            for (t, row) in &self.scans {
                if now - t > HOUR_S + 1.0 {
                    continue;
                }
                if let Some(&(_, v)) = row.iter().find(|(i, _)| *i == id)
                    && v <= low.0
                {
                    low = (v, *t);
                }
            }
            let gained = u64::from(mb - low.0) << 20;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let secs = (now - low.1).round() as u64;
            if gained >= GROWTH_FLOOR && best.is_none_or(|(b, _, _)| gained > b) {
                best = Some((gained, secs, at));
            }
        }
        let (bytes, secs, at) = best?;
        let (exe, name) = self.names.get(at)?.clone();
        Some(Grower {
            exe,
            name,
            bytes,
            secs,
        })
    }

    /// The bytes held now, inline and on the heap.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.scans.capacity() * size_of::<(f64, Vec<(u32, u32)>)>()
            + self
                .scans
                .iter()
                .map(|(_, r)| r.capacity() * size_of::<(u32, u32)>())
                .sum::<usize>()
            + self.names.capacity() * size_of::<(String, String)>()
            + self
                .names
                .iter()
                .map(|(e, n)| e.capacity() + n.capacity())
                .sum::<usize>()
    }
}

/// The whole store: one series per reading the cards chart, and the program
/// scans. Later cards add their series here.
#[derive(Clone, Debug)]
pub struct Store {
    start: Instant,
    /// Seconds already in the store at `start` (only the sample's made-up
    /// day has any).
    offset: f64,
    /// Memory in use, GB (1024 based, as the panel shows it).
    pub mem: Series,
    /// Processor use, percent.
    pub cpu: Series,
    pub apps: AppHistory,
}

/// The most the store may hold, in bytes: two series (about 5.7 KB each), a
/// full hour of program scans (61 of 32 programs, 8 bytes each, about
/// 16 KB) and the newest scan's 32 names. A test proves it after two
/// simulated days of readings and program churn.
#[cfg(test)]
pub const BUDGET: usize = 40 * 1024;

impl Store {
    pub fn new(start: Instant) -> Self {
        Self {
            start,
            offset: 0.0,
            mem: Series::default(),
            cpu: Series::default(),
            apps: AppHistory::default(),
        }
    }

    /// For the sample readings (`PULSE_SAMPLE=1`): a made-up full day before
    /// `start`, so every range of a sample panel is drawn whole, the same on
    /// every run. Memory climbs from about 9 to 10.5 GB of 32 over the day,
    /// then to about 13.5 GB in the last hour; Chrome grows in the scans.
    #[allow(clippy::cast_possible_truncation)]
    pub fn sample(start: Instant) -> Self {
        let mut s = Self::new(start);
        let day = Range::Hour24.span().as_secs_f64();
        s.offset = day;
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            f64::from((seed >> 16) & 0x7fff) / 32_768.0 - 0.5
        };
        let mut t = 0.0;
        while t < day {
            let f = t / day;
            let base = if f < 0.3 {
                9.0
            } else if f < 0.96 {
                9.0 + 1.5 * ((f - 0.3) / 0.66)
            } else {
                // The last hour: a climb of about 3 GB, the kind "Grew most" names.
                10.5 + 3.0 * ((f - 0.96) / 0.04).min(0.9) / 0.9
            };
            let step = if day - t > 3_600.0 { 30.0 } else { 2.0 };
            s.mem.push(t, (base + 0.25 * rnd()) as f32);
            s.cpu.push(t, (22.0 + 30.0 * rnd().abs()) as f32);
            t += step;
        }
        for m in 0..=60u64 {
            #[allow(clippy::cast_precision_loss)]
            let at = day - 3_600.0 + m as f64 * 60.0;
            let chrome = 1_400 + if m < 20 { 0 } else { (m - 20) * 22 };
            let list = [
                ("vmmemWSL", "WSL (Linux)", 3_400),
                ("chrome.exe", "chrome", chrome),
                ("Code.exe", "Code", 1_300),
                ("Discord.exe", "Discord", 622),
            ]
            .map(|(exe, name, mb)| pulse_readings::AppTotal {
                exe: exe.into(),
                name: name.into(),
                mem_bytes: mb << 20,
            });
            s.apps.push(at, &list);
        }
        s
    }

    /// Seconds from the start to `at`.
    pub fn t(&self, at: Instant) -> f64 {
        self.offset + at.saturating_duration_since(self.start).as_secs_f64()
    }

    /// Adds one reading taken at `at`.
    #[allow(clippy::cast_precision_loss)]
    pub fn push(&mut self, snap: &pulse_readings::Snapshot, at: Instant) {
        let t = self.t(at);
        self.mem.push(t, (snap.mem_used as f64 / GB) as f32);
        self.cpu.push(t, snap.cpu_pct);
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        size_of::<Self>() - 2 * size_of::<Series>() - size_of::<AppHistory>()
            + self.mem.bytes()
            + self.cpu.bytes()
            + self.apps.bytes()
    }
}

const GB: f64 = 1_073_741_824.0;

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_readings::AppTotal;

    fn total(exe: &str, mb: u64) -> AppTotal {
        AppTotal {
            exe: exe.into(),
            name: exe.trim_end_matches(".exe").into(),
            mem_bytes: mb << 20,
        }
    }

    #[test]
    fn a_slot_is_16_bytes_and_a_series_has_a_fixed_size() {
        assert_eq!(size_of::<Slot>(), 16);
        let mut s = Series::default();
        let before = s.bytes();
        assert_eq!(before, Series::BYTES);
        // Ten days of a reading every 2 s.
        for i in 0..432_000u32 {
            s.push(f64::from(i) * 2.0, (i % 97) as f32);
        }
        assert_eq!(s.bytes(), before);
        assert!(s.bytes() < 6 * 1024, "{}", s.bytes());
    }

    #[test]
    fn each_range_keeps_its_span_downsampled() {
        let mut s = Series::default();
        // Two days, one reading every 5 s (a hidden Pulse), value = minute.
        let end = 2.0 * 86_400.0;
        let mut t = 0.0;
        while t <= end {
            #[allow(clippy::cast_possible_truncation)]
            s.push(t, (t / 60.0).floor() as f32);
            t += 5.0;
        }
        for r in Range::ALL {
            let p = s.points(r, end);
            let span = r.span().as_secs_f64();
            assert!(!p.is_empty(), "{r:?}");
            assert!(
                p.iter().all(|x| x.t > end - span - 1.0 && x.t <= end),
                "{r:?}"
            );
            assert!(p.windows(2).all(|w| w[0].t < w[1].t), "{r:?}");
        }
        // 3 min of 2 s buckets with a reading every 5 s: 36 to 37 filled.
        assert!((36..=37).contains(&s.points(Range::Min3, end).len()));
        assert_eq!(s.points(Range::Hour1, end).len(), 120);
        assert_eq!(s.points(Range::Hour24, end).len(), 144);
        // A 10 minute bucket holds the mean and the peak of its readings.
        let day = s.points(Range::Hour24, end);
        let last_full = day[day.len() - 2];
        assert!(last_full.max - last_full.mean > 4.0 && last_full.max - last_full.mean < 5.5);
    }

    #[test]
    fn a_young_store_has_only_what_it_saw_and_old_laps_do_not_come_back() {
        let mut s = Series::default();
        for i in 0..30 {
            s.push(f64::from(i) * 2.0, 1.0);
        }
        // An hour later the 3 min ring has laps of old slots: none may show.
        assert!(s.points(Range::Min3, 3_600.0).is_empty());
        assert_eq!(s.points(Range::Hour1, 58.0).len(), 2);
        s.push(3_600.0, 5.0);
        let p = s.points(Range::Min3, 3_600.0);
        assert_eq!(p.len(), 1);
        assert!((p[0].mean - 5.0).abs() < f32::EPSILON);
    }

    #[test]
    fn ranges_from_buttons() {
        assert_eq!(Range::from_index(0), Range::Min3);
        assert_eq!(Range::from_index(2), Range::Hour24);
        assert_eq!(Range::from_index(-1), Range::DEFAULT);
        assert_eq!(Range::from_index(9), Range::Hour1);
        assert_eq!(Range::Hour24.span(), Duration::from_secs(86_400));
        assert_eq!(Range::Hour1.span(), Duration::from_secs(3_600));
        assert_eq!(Range::Min3.span(), Duration::from_secs(180));
    }

    #[test]
    fn grew_most_names_the_biggest_climb_from_its_low() {
        let mut a = AppHistory::default();
        assert!(a.due(0.0));
        assert_eq!(a.grew_most(), None);
        for m in 0..=60u32 {
            let t = f64::from(m) * 60.0;
            // chrome dips to 500 MB at minute 20, then climbs to 1,500 MB;
            // code climbs 300 MB; wsl shrinks.
            let chrome = if m <= 20 {
                900 - u64::from(m) * 20
            } else {
                500 + u64::from(m - 20) * 25
            };
            a.push(
                t,
                &[
                    total("chrome.exe", chrome),
                    total("code.exe", 1000 + u64::from(m) * 5),
                    total("vmmemwsl", 4000 - u64::from(m)),
                ],
            );
            assert!(!a.due(t + 30.0));
        }
        let g = a.grew_most().expect("a grower");
        assert_eq!(g.exe, "chrome.exe");
        assert_eq!(g.bytes, 1000 << 20);
        assert_eq!(g.secs, 40 * 60);
        assert!((a.covered_s() - 3_600.0).abs() < 1e-9);
    }

    #[test]
    fn small_growth_is_not_named() {
        let mut a = AppHistory::default();
        a.push(0.0, &[total("a.exe", 500)]);
        a.push(60.0, &[total("a.exe", 599)]);
        assert_eq!(a.grew_most(), None);
        a.push(120.0, &[total("a.exe", 600)]);
        assert_eq!(a.grew_most().map(|g| g.bytes), Some(100 << 20));
    }

    #[test]
    fn the_store_stays_inside_its_budget() {
        let start = Instant::now();
        let mut store = Store::new(start);
        let snap = pulse_readings::Snapshot {
            mem_used: 12 << 30,
            cpu_pct: 30.0,
            ..Default::default()
        };
        // Two days of a reading every 2 s, a scan every minute, and programs
        // that come and go (new names every scan) to churn the name table.
        let mut n = 0u64;
        for i in 0..86_400u64 {
            let at = start + Duration::from_secs(i * 2);
            store.push(&snap, at);
            let t = store.t(at);
            if store.apps.due(t) {
                let list: Vec<AppTotal> = (0..32)
                    .map(|k| {
                        n += 1;
                        total(&format!("program-with-a-long-name-{}.exe", n + k), 100 + k)
                    })
                    .collect();
                store.apps.push(t, &list);
            }
        }
        let bytes = store.bytes();
        assert!(bytes <= BUDGET, "{bytes} bytes");
        assert_eq!(store.apps.scans.len(), APP_SCANS);
        assert_eq!(store.apps.names.len(), pulse_readings::APP_TOTALS);
        println!("store after two days: {bytes} bytes (budget {BUDGET})");
    }

    #[test]
    fn the_sample_day_fills_every_range_and_names_a_grower() {
        let start = Instant::now();
        let s = Store::sample(start);
        let t = s.t(start);
        assert!((t - 86_400.0).abs() < 1e-9);
        // Every bucket but the newest, which the first real reading fills.
        assert_eq!(s.mem.points(Range::Hour24, t).len(), 143);
        assert_eq!(s.mem.points(Range::Hour1, t).len(), 119);
        assert_eq!(s.mem.points(Range::Min3, t).len(), 89);
        let g = s.apps.grew_most().expect("chrome grew");
        assert_eq!((g.exe.as_str(), g.secs), ("chrome.exe", 40 * 60));
        assert_eq!(g.bytes, 880 << 20);
        // Twice the same: the pictures are the same on every run.
        let again = Store::sample(start);
        assert_eq!(
            again.mem.points(Range::Hour1, t),
            s.mem.points(Range::Hour1, t)
        );
    }

    #[test]
    fn keys_ignore_case() {
        assert_eq!(key("Chrome.EXE"), key("chrome.exe"));
        assert_ne!(key("chrome.exe"), key("code.exe"));
    }
}
