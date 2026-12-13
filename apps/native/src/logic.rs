//! Small decisions of the tray app as plain functions, with no toolkit or
//! Windows types, so they are unit tested on any machine.

use pulse_platform::{Appearance, TilesShown};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
// std's `Instant` on Windows (a re-export); the browser's clock in the web demo.
use web_time::Instant;

/// The panel's forced theme for the UI: 0 follows the system, 1 light, 2 dark.
/// `PULSE_THEME` (a test override, `env` 1 or 2) wins over the setting.
pub fn theme_force(env: i32, appearance: Appearance) -> i32 {
    if env == 1 || env == 2 {
        return env;
    }
    match appearance {
        Appearance::System => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    }
}

/// Runs `save` and, if it fails, once more. True when it ended up saved.
pub fn save_with_retry<E>(mut save: impl FnMut() -> Result<(), E>) -> bool {
    save().is_ok() || save().is_ok()
}

/// What the shortcut does to the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    /// Hidden: open it.
    Open,
    /// Open but not the foreground window: bring it forward.
    Focus,
    /// Open and in front: a second press closes it.
    Close,
}

pub fn shortcut_action(visible: bool, foreground: bool) -> Toggle {
    match (visible, foreground) {
        (false, _) => Toggle::Open,
        (true, false) => Toggle::Focus,
        (true, true) => Toggle::Close,
    }
}

/// Whether a tray click counts the panel as open. The blur arrives at
/// mouse-down and the click is decided at mouse-up, so this is read at
/// mouse-down: the panel is visible, or has only just hidden itself because
/// that very click took its focus.
pub fn open_at_click(visible: bool, since_blur_hide: Option<Duration>, guard: Duration) -> bool {
    visible || since_blur_hide.is_some_and(|t| t < guard)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickAction {
    Open,
    Close,
    Nothing,
}

/// The tray click at mouse-up, from what mouse-down saw (`was_open`) and the
/// panel now.
pub fn click_action(was_open: bool, visible: bool) -> ClickAction {
    match (was_open, visible) {
        (false, false) => ClickAction::Open,
        (true, true) => ClickAction::Close,
        _ => ClickAction::Nothing,
    }
}

/// Turning "Keep open" off hides a panel that is shown but not in front:
/// nothing would ever blur it now.
pub fn hide_on_keep_off(keep_now: bool, visible: bool, foreground: bool, can_blur: bool) -> bool {
    !keep_now && visible && !foreground && can_blur
}

/// Failed icon lookups are tried at most this many times in all...
pub const ICON_TRIES: u8 = 3;
/// ...and no sooner than this after the previous try.
pub const ICON_RETRY_AFTER: Duration = Duration::from_millis(1500);

/// Whether a lookup for a path may start: never asked, or tried fewer than
/// `ICON_TRIES` times and the last try is old enough.
pub fn icon_try_due(tries: u8, since_last: Option<Duration>) -> bool {
    match since_last {
        None => tries == 0,
        Some(t) => tries < ICON_TRIES && t >= ICON_RETRY_AFTER,
    }
}

/// Requests that reach the app before its window exists (a second start or
/// `--quit` while it is starting): kept, and applied once the window is there.
#[derive(Default)]
pub struct Pending {
    show: AtomicBool,
    quit: AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingAction {
    Quit,
    Show,
}

impl Pending {
    pub const fn new() -> Self {
        Self {
            show: AtomicBool::new(false),
            quit: AtomicBool::new(false),
        }
    }

    pub fn request_show(&self) {
        self.show.store(true, Ordering::SeqCst);
    }

    pub fn request_quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
    }

    /// The next request to apply, if `ready` (the window exists). A quit
    /// wins over a show. Requests stay kept while not ready.
    pub fn take(&self, ready: bool) -> Option<PendingAction> {
        if !ready {
            return None;
        }
        if self.quit.swap(false, Ordering::SeqCst) {
            self.show.store(false, Ordering::SeqCst);
            return Some(PendingAction::Quit);
        }
        self.show
            .swap(false, Ordering::SeqCst)
            .then_some(PendingAction::Show)
    }
}

/// Lets an event through at most once per `every`.
pub struct Throttle {
    every: Duration,
    last: Mutex<Option<Instant>>,
}

impl Throttle {
    pub const fn new(every: Duration) -> Self {
        Self {
            every,
            last: Mutex::new(None),
        }
    }

    pub fn allow(&self, now: Instant) -> bool {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|t| now.saturating_duration_since(t) < self.every) {
            return false;
        }
        *last = Some(now);
        true
    }
}

/// `PULSE_BATTERY=<percent>,<plugged 0|1>[,<minutes left>]` (a development
/// knob): a pretend battery; the minutes left count only on battery.
pub fn parse_battery(v: &str) -> Option<pulse_readings::Battery> {
    let mut parts = v.split(',').map(str::trim);
    let pct = parts.next()?.parse::<u8>().ok().filter(|p| *p <= 100)?;
    let plugged = match parts.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    let mins_left = match parts.next() {
        None => None,
        Some(m) => Some(m.parse::<u32>().ok()?),
    };
    if parts.next().is_some() {
        return None;
    }
    Some(pulse_readings::Battery {
        pct,
        plugged,
        mins_left: mins_left.filter(|_| !plugged),
    })
}

/// What `PULSE_OPEN` opens at start (a test hook, for screenshots).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenHook {
    Settings,
    /// Settings, scrolled to its middle.
    SettingsMid,
    /// Settings, scrolled to its end.
    SettingsEnd,
    /// A detail card, More closed or (`memory-more`, `processor-more`) open.
    Card {
        card: crate::detail::Card,
        more: bool,
    },
    /// The alert list under the alert line (when there is a problem).
    Alerts,
}

/// `PULSE_OPEN=settings|settings-mid|settings-end|alerts|memory|memory-more|processor|processor-more|graphics|drives|network|wsl|wsl-more`
/// (any case); anything else opens nothing. The Graphics, Drives and Network
/// cards have no More.
pub fn parse_open(v: &str) -> Option<OpenHook> {
    use crate::detail::Card;
    let card = |card, more| Some(OpenHook::Card { card, more });
    match v.trim().to_ascii_lowercase().as_str() {
        "settings" => Some(OpenHook::Settings),
        "settings-mid" => Some(OpenHook::SettingsMid),
        "settings-end" => Some(OpenHook::SettingsEnd),
        "alerts" => Some(OpenHook::Alerts),
        "memory" => card(Card::Memory, false),
        "memory-more" => card(Card::Memory, true),
        "processor" => card(Card::Processor, false),
        "processor-more" => card(Card::Processor, true),
        // The Graphics, Drives and Network cards have no More.
        "drives" => card(Card::Drives, false),
        "graphics" => card(Card::Graphics, false),
        "network" => card(Card::Network, false),
        // The WSL card, More closed or open.
        "wsl" => card(Card::Wsl, false),
        "wsl-more" => card(Card::Wsl, true),
        _ => None,
    }
}

/// `PULSE_RANGE=3m|1h|24h` (a test hook): the range an opened card starts on.
pub fn parse_range(v: &str) -> Option<crate::history::Range> {
    use crate::history::Range;
    match v.trim().to_ascii_lowercase().as_str() {
        "3m" => Some(Range::Min3),
        "1h" => Some(Range::Hour1),
        "24h" => Some(Range::Hour24),
        _ => None,
    }
}

/// `PULSE_HIDE=graphics,drive,network,battery` (a test hook): hides those
/// tiles on top of `shown`, whatever the settings file says. `all` hides all
/// four; unknown words are ignored.
pub fn apply_hide(shown: TilesShown, v: &str) -> TilesShown {
    let mut out = shown;
    for word in v.split([',', ' ', ';']) {
        match word.trim().to_ascii_lowercase().as_str() {
            "graphics" => out.graphics = false,
            "drive" => out.drive = false,
            "network" => out.network = false,
            "battery" => out.battery = false,
            "all" => {
                out = TilesShown {
                    graphics: false,
                    drive: false,
                    network: false,
                    battery: false,
                };
            }
            _ => {}
        }
    }
    out
}

/// `PULSE_NET=ethernet|wifi-off|wifi-weak|wifi-nosignal|none` (a test hook):
/// reshapes the adapters a reading listed, to picture the Network card's
/// cases on any PC. `ethernet` keeps the Ethernet adapters only; `wifi-off`
/// leaves every Wi-Fi adapter disconnected; `wifi-weak` and `wifi-nosignal`
/// keep the Wi-Fi adapters only, connected and carrying all the traffic
/// (`down`, `up`), at -88 dBm or with no signal from Windows; `none` lists
/// nothing. `stress` (from `PULSE_STRESS`) gives every adapter a very long
/// name and model. A reading that listed no adapters (the panel was hidden)
/// is left alone; unknown words change nothing.
pub fn apply_net(net: &mut pulse_readings::NetDetail, v: &str, down: u64, up: u64) {
    use pulse_readings::NetKind;
    if net.adapters.is_empty() {
        return;
    }
    let wifi_only = |net: &mut pulse_readings::NetDetail, dbm: Option<i32>| {
        net.adapters.retain(|a| a.kind == NetKind::WiFi);
        for a in &mut net.adapters {
            a.connected = true;
            a.signal_dbm = dbm;
            (a.down_bps, a.up_bps) = (down, up);
        }
    };
    match v.trim().to_ascii_lowercase().as_str() {
        "ethernet" => {
            net.adapters.retain(|a| a.kind == NetKind::Ethernet);
            for a in &mut net.adapters {
                (a.down_bps, a.up_bps) = (down, up);
            }
        }
        "wifi-off" => {
            for a in net.adapters.iter_mut().filter(|a| a.kind == NetKind::WiFi) {
                a.connected = false;
                a.signal_dbm = None;
                (a.down_bps, a.up_bps) = (0, 0);
            }
        }
        "wifi-weak" => wifi_only(net, Some(-88)),
        "wifi-nosignal" => wifi_only(net, None),
        "none" => net.adapters.clear(),
        "stress" => {
            for (i, a) in net.adapters.iter_mut().enumerate() {
                let kind = if a.kind == NetKind::WiFi {
                    "Wi-Fi"
                } else {
                    "Ethernet"
                };
                a.name = format!("{kind} connection to the upstairs office {}", i + 1);
                a.model = format!("Intel(R) {kind} Controller with a very long model name");
                if a.connected {
                    (a.down_bps, a.up_bps) = (999 * (1 << 20), 999 * (1 << 20));
                }
            }
        }
        _ => {}
    }
}

/// Which readings the reader thread may skip, as the bits it reads: 1 the
/// graphics cards (they are read only while the Graphics tile is shown), 2
/// the drives' speeds (only while the Drive tile is shown).
pub fn wanted_bits(shown: TilesShown) -> u8 {
    u8::from(shown.graphics) | (u8::from(shown.drive) << 1)
}

/// The inverse of [`wanted_bits`].
pub fn wanted_from(bits: u8) -> pulse_readings::Wanted {
    pulse_readings::Wanted {
        graphics: bits & 1 != 0,
        drive_speed: bits & 2 != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_hook_parses() {
        assert_eq!(parse_open("settings"), Some(OpenHook::Settings));
        assert_eq!(parse_open("Settings-End"), Some(OpenHook::SettingsEnd));
        assert_eq!(parse_open("settings-mid"), Some(OpenHook::SettingsMid));
        use crate::detail::Card;
        let card = |card, more| Some(OpenHook::Card { card, more });
        assert_eq!(parse_open(" Drives "), card(Card::Drives, false));
        assert_eq!(parse_open("drives-MORE"), None);
        assert_eq!(parse_open("memory"), card(Card::Memory, false));
        assert_eq!(parse_open("Memory-More"), card(Card::Memory, true));
        assert_eq!(parse_open("processor"), card(Card::Processor, false));
        assert_eq!(parse_open(" PROCESSOR-more"), card(Card::Processor, true));
        assert_eq!(parse_open("Graphics"), card(Card::Graphics, false));
        assert_eq!(parse_open("Network"), card(Card::Network, false));
        assert_eq!(parse_open("network-more"), None);
        assert_eq!(parse_open(" WSL "), card(Card::Wsl, false));
        assert_eq!(parse_open("wsl-More"), card(Card::Wsl, true));
        use crate::history::Range;
        assert_eq!(parse_range("24h"), Some(Range::Hour24));
        assert_eq!(parse_range(" 3M "), Some(Range::Min3));
        assert_eq!(parse_range("1h"), Some(Range::Hour1));
        assert_eq!(parse_range("day"), None);
        for bad in ["", "1", "list", "cards", "drive", "cpu", "processor-less"] {
            assert_eq!(parse_open(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_net_hook_reshapes_only_listed_adapters() {
        use pulse_readings::{NetAdapter, NetDetail, NetKind};
        let two = || NetDetail {
            adapters: vec![
                NetAdapter {
                    name: "Ethernet".into(),
                    kind: NetKind::Ethernet,
                    connected: true,
                    down_bps: 90,
                    ..NetAdapter::default()
                },
                NetAdapter {
                    name: "Wi-Fi".into(),
                    kind: NetKind::WiFi,
                    connected: true,
                    down_bps: 10,
                    signal_dbm: Some(-58),
                    ..NetAdapter::default()
                },
            ],
        };
        let mut n = two();
        apply_net(&mut n, "Ethernet", 100, 7);
        assert_eq!(n.adapters.len(), 1);
        assert_eq!((n.adapters[0].down_bps, n.adapters[0].up_bps), (100, 7));
        let mut n = two();
        apply_net(&mut n, "wifi-off", 100, 7);
        assert!(n.adapters[0].connected && !n.adapters[1].connected);
        assert_eq!(
            (n.adapters[1].down_bps, n.adapters[1].signal_dbm),
            (0, None)
        );
        let mut n = two();
        apply_net(&mut n, "wifi-weak", 100, 7);
        assert_eq!(n.adapters.len(), 1);
        assert_eq!(n.adapters[0].signal_dbm, Some(-88));
        assert_eq!(n.adapters[0].down_bps, 100);
        let mut n = two();
        apply_net(&mut n, "wifi-nosignal", 100, 7);
        assert_eq!(n.adapters[0].signal_dbm, None);
        let mut n = two();
        apply_net(&mut n, "stress", 100, 7);
        assert!(n.adapters[1].name.starts_with("Wi-Fi connection"));
        assert_eq!(n.adapters[0].up_bps, 999 << 20);
        let mut n = two();
        apply_net(&mut n, "none", 100, 7);
        assert!(n.adapters.is_empty());
        let mut n = two();
        apply_net(&mut n, "nonsense", 100, 7);
        assert_eq!(n, two());
        // A hidden reading listed nothing: nothing is made up.
        let mut empty = NetDetail::default();
        apply_net(&mut empty, "ethernet", 100, 7);
        assert!(empty.adapters.is_empty());
    }

    #[test]
    fn the_hide_hook_hides_what_it_names_and_nothing_else() {
        let all = TilesShown::default();
        assert_eq!(apply_hide(all, ""), all);
        assert_eq!(apply_hide(all, "nonsense"), all);
        let t = apply_hide(all, "graphics, Network");
        assert!(!t.graphics && t.drive && !t.network && t.battery);
        let t = apply_hide(all, "drive;battery");
        assert!(t.graphics && !t.drive && t.network && !t.battery);
        let t = apply_hide(all, "all");
        assert!(!t.graphics && !t.drive && !t.network && !t.battery);
        // It only hides: a tile the file hid stays hidden.
        let file = TilesShown {
            drive: false,
            ..all
        };
        assert!(!apply_hide(file, "graphics").drive);
    }

    #[test]
    fn the_reader_is_told_what_is_used() {
        let all = TilesShown::default();
        assert_eq!(wanted_bits(all), 3);
        assert_eq!(wanted_from(3), pulse_readings::Wanted::default());
        let t = TilesShown {
            graphics: false,
            ..all
        };
        let w = wanted_from(wanted_bits(t));
        assert!(!w.graphics && w.drive_speed);
        let t = TilesShown {
            drive: false,
            ..all
        };
        let w = wanted_from(wanted_bits(t));
        assert!(w.graphics && !w.drive_speed);
        // Network and Battery have nothing to skip.
        let t = TilesShown {
            network: false,
            battery: false,
            ..all
        };
        assert_eq!(wanted_bits(t), 3);
    }

    #[test]
    fn the_test_override_wins_over_the_appearance_setting() {
        for a in [Appearance::System, Appearance::Light, Appearance::Dark] {
            assert_eq!(theme_force(1, a), 1);
            assert_eq!(theme_force(2, a), 2);
        }
        assert_eq!(theme_force(0, Appearance::System), 0);
        assert_eq!(theme_force(0, Appearance::Light), 1);
        assert_eq!(theme_force(0, Appearance::Dark), 2);
        // Anything else is no override.
        assert_eq!(theme_force(7, Appearance::Dark), 2);
    }

    #[test]
    fn the_battery_hook_parses() {
        let bat = |pct, plugged, mins_left| {
            Some(pulse_readings::Battery {
                pct,
                plugged,
                mins_left,
            })
        };
        assert_eq!(parse_battery("12,0"), bat(12, false, None));
        assert_eq!(parse_battery(" 80 , 1 "), bat(80, true, None));
        assert_eq!(parse_battery("64,0,185"), bat(64, false, Some(185)));
        // Plugged in, no time left is shown.
        assert_eq!(parse_battery("64,1,185"), bat(64, true, None));
        for bad in [
            "", "12", "101,0", "x,1", "12,2", "-1,0", "12,", "64,0,x", "64,0,1,2",
        ] {
            assert_eq!(parse_battery(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_failed_save_is_tried_once_more() {
        let mut calls = 0;
        assert!(save_with_retry(|| {
            calls += 1;
            if calls == 1 { Err("busy") } else { Ok(()) }
        }));
        assert_eq!(calls, 2);
        let mut calls = 0;
        assert!(!save_with_retry(|| {
            calls += 1;
            Err::<(), _>("locked")
        }));
        assert_eq!(calls, 2);
        let mut calls = 0;
        assert!(save_with_retry(|| {
            calls += 1;
            Ok::<(), ()>(())
        }));
        assert_eq!(calls, 1);
    }

    #[test]
    fn the_shortcut_focuses_before_it_hides() {
        assert_eq!(shortcut_action(false, false), Toggle::Open);
        assert_eq!(shortcut_action(true, false), Toggle::Focus);
        assert_eq!(shortcut_action(true, true), Toggle::Close);
    }

    #[test]
    fn a_slow_tray_click_still_closes_the_panel() {
        let guard = Duration::from_millis(300);
        // Blur hid it at mouse-down; the click ends 2 s later.
        let was_open = open_at_click(false, Some(Duration::from_millis(20)), guard);
        assert!(was_open);
        assert_eq!(click_action(was_open, false), ClickAction::Nothing);
        // Blur did not hide it (Keep open): the click closes it.
        let was_open = open_at_click(true, None, guard);
        assert_eq!(click_action(was_open, true), ClickAction::Close);
        // Hidden a while ago: the click opens it, however long it is held.
        let was_open = open_at_click(false, Some(Duration::from_secs(5)), guard);
        assert!(!was_open);
        assert_eq!(click_action(was_open, false), ClickAction::Open);
        assert_eq!(
            click_action(open_at_click(false, None, guard), false),
            ClickAction::Open
        );
        // Opened by the shortcut while the button was down: leave it.
        assert_eq!(click_action(false, true), ClickAction::Nothing);
    }

    #[test]
    fn keep_open_off_hides_a_panel_nobody_is_in() {
        assert!(hide_on_keep_off(false, true, false, true));
        assert!(!hide_on_keep_off(false, true, true, true));
        assert!(!hide_on_keep_off(false, false, false, true));
        assert!(!hide_on_keep_off(true, true, false, true));
        // Test runs that keep the panel open on blur stay open.
        assert!(!hide_on_keep_off(false, true, false, false));
    }

    #[test]
    fn icon_lookups_retry_at_most_three_times_a_second_and_a_half_apart() {
        assert!(icon_try_due(0, None));
        let ms = |n| Some(Duration::from_millis(n));
        assert!(!icon_try_due(1, ms(1499)));
        assert!(icon_try_due(1, ms(1500)));
        assert!(icon_try_due(2, ms(9000)));
        assert!(!icon_try_due(3, ms(60_000)));
        // Asked for, but the count is not known to be zero: no stacking.
        assert!(!icon_try_due(1, None));
    }

    #[test]
    fn requests_before_the_window_exists_are_kept() {
        let p = Pending::new();
        assert_eq!(p.take(true), None);
        p.request_show();
        assert_eq!(p.take(false), None);
        assert_eq!(p.take(true), Some(PendingAction::Show));
        assert_eq!(p.take(true), None);
        p.request_show();
        p.request_quit();
        assert_eq!(p.take(false), None);
        assert_eq!(p.take(true), Some(PendingAction::Quit));
        assert_eq!(p.take(true), None, "a quit drops the show");
    }

    #[test]
    fn the_throttle_lets_one_event_through_per_interval() {
        let t = Throttle::new(Duration::from_secs(1));
        let t0 = Instant::now();
        assert!(t.allow(t0));
        assert!(!t.allow(t0 + Duration::from_millis(999)));
        assert!(t.allow(t0 + Duration::from_millis(1000)));
        assert!(!t.allow(t0 + Duration::from_millis(1500)));
        assert!(t.allow(t0 + Duration::from_millis(2100)));
    }
}
