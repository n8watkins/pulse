use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Memory,
    Processor,
}

/// Light or dark: follow the system (the default), or always one of them.
/// The stored words are `system`, `light` and `dark` on every platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Whether the panel is dark, given whether the system is.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// Which size the panel has: the full view (default) or the compact one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelView {
    Expanded,
    Compact,
}

impl PanelView {
    /// The other view (what the header button switches to).
    pub fn other(self) -> Self {
        match self {
            Self::Expanded => Self::Compact,
            Self::Compact => Self::Expanded,
        }
    }

    /// `expanded` or `compact` (any case); used by `PULSE_VIEW`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "expanded" => Some(Self::Expanded),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }
}

/// Which groups of rows (a row with sub items, such as `wsl`) the user has
/// opened or closed, kept per view. A group nobody touched has the view's
/// default: open in the expanded view, closed in the compact one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupsOpen {
    pub expanded: BTreeMap<String, bool>,
    pub compact: BTreeMap<String, bool>,
}

impl GroupsOpen {
    fn map(&self, view: PanelView) -> &BTreeMap<String, bool> {
        match view {
            PanelView::Expanded => &self.expanded,
            PanelView::Compact => &self.compact,
        }
    }

    /// Whether group `id` is open in `view`.
    pub fn is_open(&self, view: PanelView, id: &str) -> bool {
        self.map(view)
            .get(id)
            .copied()
            .unwrap_or(view == PanelView::Expanded)
    }

    /// Remembers group `id` as open or closed in `view`.
    pub fn set(&mut self, view: PanelView, id: &str, open: bool) {
        let map = match view {
            PanelView::Expanded => &mut self.expanded,
            PanelView::Compact => &mut self.compact,
        };
        map.insert(id.to_owned(), open);
    }

    /// The other state of group `id` in `view`.
    pub fn toggle(&mut self, view: PanelView, id: &str) {
        let now = self.is_open(view, id);
        self.set(view, id, !now);
    }

    fn from_value(v: &Value) -> Self {
        let read = |key: &str| -> BTreeMap<String, bool> {
            v.get(key)
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b)))
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            expanded: read("expanded"),
            compact: read("compact"),
        }
    }
}

/// Which of the bottom tiles are shown (the compact view's footer figures
/// follow the same choice). All shown by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TilesShown {
    pub graphics: bool,
    pub drive: bool,
    pub network: bool,
    pub battery: bool,
}

impl Default for TilesShown {
    fn default() -> Self {
        Self {
            graphics: true,
            drive: true,
            network: true,
            battery: true,
        }
    }
}

impl TilesShown {
    fn from_value(v: &Value) -> Self {
        let read = |key: &str| v.get(key).and_then(Value::as_bool).unwrap_or(true);
        Self {
            graphics: read("graphics"),
            drive: read("drive"),
            network: read("network"),
            battery: read("battery"),
        }
    }
}

/// The range a detail card's chart opens on: 3 minutes, 1 hour (the
/// default) or 24 hours. Stored as `3m`, `1h` and `24h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryRange {
    #[serde(rename = "3m")]
    Min3,
    #[serde(rename = "1h")]
    Hour1,
    #[serde(rename = "24h")]
    Hour24,
}

impl HistoryRange {
    /// The ranges in the order the Settings row shows them.
    pub const ALL: [Self; 3] = [Self::Min3, Self::Hour1, Self::Hour24];

    /// Its place in [`Self::ALL`].
    pub fn index(self) -> usize {
        match self {
            Self::Min3 => 0,
            Self::Hour1 => 1,
            Self::Hour24 => 2,
        }
    }

    /// The range at `i` in [`Self::ALL`]; 1 hour for anything else.
    pub fn from_index(i: i32) -> Self {
        usize::try_from(i)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
            .unwrap_or(Self::Hour1)
    }
}

/// "Detail cards" (round 11): how much an open tile shows. Full (the
/// default) is the full card in the expanded panel; Compact is the compact
/// panel's short card in both panels (the compact panel always shows it).
/// Stored as `full` and `compact`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardDetail {
    Full,
    Compact,
}

/// "Long cards" (round 11): Essentials (the default) opens a card with its
/// More row closed; Everything opens it with More open. Stored as
/// `essentials` and `everything`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LongCards {
    Essentials,
    Everything,
}

/// "Compact panel taps" (round 11): a tile in the compact panel opens its
/// card there (`open`, the default), or switches to the expanded panel with
/// that card open (`expand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompactTaps {
    Open,
    Expand,
}

/// "Task Manager link" (round 11): in the cards (the default), as an icon in
/// the header, or nowhere. Stored as `cards`, `header` and `hidden`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskManagerLink {
    Header,
    Cards,
    Hidden,
}

/// "Updates": how a newer version reaches this PC. Install automatically
/// (the default) downloads and checks it in the background and installs it
/// the next time Pulse starts, never while it runs; Ask me shows it in
/// Settings and installs it only on a click; Off never checks (Check now
/// still looks once). Stored as `auto`, `ask` and `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Updates {
    Auto,
    Ask,
    Off,
}

/// The choices of a Settings row of words, in the order the row shows them:
/// its place there and back (anything out of range is the default).
pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    const DEFAULT: Self;
    fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
    fn from_index(i: i32) -> Self {
        usize::try_from(i)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
            .unwrap_or(Self::DEFAULT)
    }
}

impl Choice for CardDetail {
    const ALL: &'static [Self] = &[Self::Full, Self::Compact];
    const DEFAULT: Self = Self::Full;
}

impl Choice for LongCards {
    const ALL: &'static [Self] = &[Self::Essentials, Self::Everything];
    const DEFAULT: Self = Self::Essentials;
}

impl Choice for CompactTaps {
    const ALL: &'static [Self] = &[Self::Open, Self::Expand];
    const DEFAULT: Self = Self::Open;
}

impl Choice for TaskManagerLink {
    const ALL: &'static [Self] = &[Self::Header, Self::Cards, Self::Hidden];
    const DEFAULT: Self = Self::Cards;
}

impl Choice for Updates {
    const ALL: &'static [Self] = &[Self::Auto, Self::Ask, Self::Off];
    const DEFAULT: Self = Self::Auto;
}

/// A graphics card, by what survives a restart: its name, and which of the
/// cards with that name it is (0 for the first in the reader's order). The
/// adapter id changes between boots, so it is not kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardChoice {
    pub name: String,
    pub nth: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The active shortcut, canonical text such as `Alt+Shift+P`; empty means
    /// off. This is the original field, so an older Pulse reads a new file
    /// the same way.
    pub hotkey: String,
    /// The combination to bring back when the shortcut is switched on again.
    /// Always equal to `hotkey` while the shortcut is on; kept while it is off.
    pub hotkey_last: String,
    pub keep_open: bool,
    pub autostart: bool,
    /// Seconds between refreshes while the panel is hidden: 2, 5 or 10.
    pub hidden_refresh_s: u8,
    pub sort: Sort,
    /// Light, dark, or follow the system.
    pub appearance: Appearance,
    /// The panel view, expanded by default.
    pub view: PanelView,
    /// Rows with sub items (the Linux machine, id `wsl`): open or closed per
    /// view. A file from before the views has a single `wsl_open`, which
    /// becomes the compact view's state.
    pub groups_open: GroupsOpen,
    /// Notify when memory stays at or above `low_mem_level`. On by default.
    pub low_mem_alert: bool,
    /// The alert's level in percent: 80, 85, 90 or 95 (90 by default).
    pub low_mem_level: u8,
    /// The bottom tiles that are shown.
    pub tiles: TilesShown,
    /// The drives starred in the Drives card, by name ("C:", "D:"): the
    /// Drives tile takes turns between those that are on the PC. Empty is
    /// the default, the drive Windows runs from. A drive that is away stays
    /// starred, so it comes back with the drive. A file from before the
    /// stars has `favorite_drive`, which becomes the one star.
    pub drive_stars: Vec<String>,
    /// The graphics cards starred in the Graphics card, as `drive_stars`:
    /// empty is the default, the card with the most video memory. A file
    /// from before the stars has `favorite_card`, which becomes the one star.
    pub card_stars: Vec<CardChoice>,
    /// The graphics cards switched off in Settings ("Graphics cards", Show):
    /// they leave the tile, its turns and the Graphics card. Saved as the
    /// stars are; at least one card on the PC always stays shown.
    pub cards_hidden: Vec<CardChoice>,
    /// "Graphics temperature": on the Graphics tile and in its card. On by default.
    pub gpu_temp: bool,
    /// "Detail cards": Full or Compact. A file from before it has the old
    /// switch `detail_cards`: on is Full, and off (tiles opened nothing,
    /// which round 11 has no way to do) is Compact, the least a card shows.
    pub card_detail: CardDetail,
    /// "Long cards": Essentials or Everything (More open).
    pub long_cards: LongCards,
    /// "Compact panel taps": open the card there, or expand the panel.
    pub compact_taps: CompactTaps,
    /// "Task Manager link": in the cards, in the header or hidden.
    pub task_manager: TaskManagerLink,
    /// The range every detail card opens on (1 hour by default).
    pub history_range: HistoryRange,
    /// "Updates": install automatically at the next start (the default),
    /// ask me, or off.
    pub updates: Updates,
    /// "Update notifications": a notice when an update is ready and when
    /// Pulse starts on a new version. On by default.
    pub update_notices: bool,
}

/// The levels the low memory alert offers, and the default.
pub const LOW_MEM_LEVELS: [u8; 4] = [80, 85, 90, 95];
pub const DEFAULT_LOW_MEM_LEVEL: u8 = 90;

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.to_owned(),
            hotkey_last: DEFAULT_HOTKEY.to_owned(),
            keep_open: false,
            autostart: true,
            hidden_refresh_s: DEFAULT_HIDDEN_REFRESH_S,
            sort: Sort::Memory,
            appearance: Appearance::System,
            view: PanelView::Expanded,
            groups_open: GroupsOpen::default(),
            low_mem_alert: true,
            low_mem_level: DEFAULT_LOW_MEM_LEVEL,
            tiles: TilesShown::default(),
            drive_stars: Vec::new(),
            card_stars: Vec::new(),
            cards_hidden: Vec::new(),
            gpu_temp: true,
            card_detail: CardDetail::Full,
            long_cards: LongCards::Essentials,
            compact_taps: CompactTaps::Open,
            task_manager: TaskManagerLink::Cards,
            history_range: HistoryRange::Hour1,
            updates: Updates::Auto,
            update_notices: true,
        }
    }
}

pub const DEFAULT_HOTKEY: &str = "Alt+Shift+P";

/// "Refresh while hidden" for a new install (round 11): 5 s. A saved value
/// (2, 5 or 10) stays as it is.
pub const DEFAULT_HIDDEN_REFRESH_S: u8 = 5;

/// `%APPDATA%\Pulse\settings.json`, or `$PULSE_SETTINGS_DIR/settings.json`.
pub fn settings_path() -> PathBuf {
    let dir = match std::env::var_os("PULSE_SETTINGS_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => base_dir().join("Pulse"),
    };
    dir.join("settings.json")
}

fn base_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(appdata);
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg);
    }
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".config"),
        None => std::env::temp_dir(),
    }
}

impl Settings {
    /// Whether the open/close shortcut is switched on.
    pub fn shortcut_on(&self) -> bool {
        !self.hotkey.is_empty()
    }

    /// The combination the shortcut has, or would have when switched on.
    pub fn remembered_hotkey(&self) -> &str {
        if self.hotkey.is_empty() {
            &self.hotkey_last
        } else {
            &self.hotkey
        }
    }

    /// Sets a new combination and switches the shortcut on.
    pub fn set_shortcut(&mut self, combo: &str) {
        combo.clone_into(&mut self.hotkey);
        combo.clone_into(&mut self.hotkey_last);
    }

    /// Switches the shortcut off and keeps the combination for later.
    pub fn switch_shortcut_off(&mut self) {
        if self.shortcut_on() {
            self.hotkey_last = std::mem::take(&mut self.hotkey);
        }
    }

    /// Reads the settings file; defaults when it is missing or corrupt.
    pub fn load() -> Settings {
        Self::load_from(&settings_path())
    }

    /// Writes the settings file atomically (temp file, then rename).
    pub fn save(&self) -> io::Result<()> {
        self.save_to(&settings_path())
    }

    pub fn load_from(path: &Path) -> Settings {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_json(&text),
            Err(_) => Settings::default(),
        }
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    /// Lenient parse: each field falls back to its default on its own.
    pub fn from_json(text: &str) -> Settings {
        let mut out = Settings::default();
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
            return out;
        };
        if let Some(s) = map.get("hotkey").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.hotkey);
        }
        // A file from before the switch has only `hotkey`: a combination is
        // on, an empty text is off (and brings back the default when it is
        // switched on again).
        match map
            .get("hotkey_last")
            .and_then(Value::as_str)
            .map(str::trim)
        {
            Some(s) if !s.is_empty() => s.clone_into(&mut out.hotkey_last),
            _ => DEFAULT_HOTKEY.clone_into(&mut out.hotkey_last),
        }
        if !out.hotkey.is_empty() {
            out.hotkey_last.clone_from(&out.hotkey);
        }
        if let Some(b) = map.get("keep_open").and_then(Value::as_bool) {
            out.keep_open = b;
        }
        if let Some(b) = map.get("autostart").and_then(Value::as_bool) {
            out.autostart = b;
        }
        if let Some(n) = map.get("hidden_refresh_s").and_then(Value::as_u64) {
            out.hidden_refresh_s = match n {
                2 | 5 | 10 => n as u8,
                _ => DEFAULT_HIDDEN_REFRESH_S,
            };
        }
        if let Some(v) = map
            .get("sort")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            out.sort = v;
        }
        if let Some(v) = map
            .get("appearance")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            out.appearance = v;
        }
        if let Some(v) = map
            .get("view")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            out.view = v;
        }
        if let Some(b) = map.get("low_mem_alert").and_then(Value::as_bool) {
            out.low_mem_alert = b;
        }
        if let Some(n) = map.get("low_mem_level").and_then(Value::as_u64) {
            out.low_mem_level = match u8::try_from(n) {
                Ok(l) if LOW_MEM_LEVELS.contains(&l) => l,
                _ => DEFAULT_LOW_MEM_LEVEL,
            };
        }
        if let Some(v) = map.get("tiles") {
            out.tiles = TilesShown::from_value(v);
        }
        let drive = |v: &Value| {
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let card = |v: &Value| {
            let name = v.get("name")?.as_str()?.trim();
            let nth = v.get("nth").and_then(Value::as_u64).unwrap_or(0);
            (!name.is_empty()).then(|| CardChoice {
                name: name.to_owned(),
                nth: u32::try_from(nth).unwrap_or(0),
            })
        };
        // The stars, or from a file before them the one favorite (none:
        // the default). A list, even an empty one, wins over the favorite.
        out.drive_stars = match map.get("drive_stars") {
            Some(Value::Array(a)) => {
                dedup(a.iter().filter_map(drive), |a, b| a.eq_ignore_ascii_case(b))
            }
            _ => map
                .get("favorite_drive")
                .and_then(drive)
                .into_iter()
                .collect(),
        };
        out.card_stars = match map.get("card_stars") {
            Some(Value::Array(a)) => dedup(a.iter().filter_map(card), |a, b| a == b),
            _ => map
                .get("favorite_card")
                .and_then(card)
                .into_iter()
                .collect(),
        };
        out.cards_hidden = match map.get("cards_hidden") {
            Some(Value::Array(a)) => dedup(a.iter().filter_map(card), |a, b| a == b),
            _ => Vec::new(),
        };
        if let Some(b) = map.get("gpu_temp").and_then(Value::as_bool) {
            out.gpu_temp = b;
        }
        // "Detail cards" was a switch before round 11's Full and Compact: on
        // is Full, off is Compact. The new field wins when both are there.
        match map
            .get("card_detail")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            Some(v) => out.card_detail = v,
            None => {
                if map.get("detail_cards").and_then(Value::as_bool) == Some(false) {
                    out.card_detail = CardDetail::Compact;
                }
            }
        }
        let pick = |key: &str| map.get(key).cloned();
        if let Some(v) = pick("long_cards").and_then(|v| serde_json::from_value(v).ok()) {
            out.long_cards = v;
        }
        if let Some(v) = pick("compact_taps").and_then(|v| serde_json::from_value(v).ok()) {
            out.compact_taps = v;
        }
        if let Some(v) = pick("task_manager").and_then(|v| serde_json::from_value(v).ok()) {
            out.task_manager = v;
        }
        if let Some(v) = map
            .get("history_range")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            out.history_range = v;
        }
        if let Some(v) = pick("updates").and_then(|v| serde_json::from_value(v).ok()) {
            out.updates = v;
        }
        if let Some(b) = map.get("update_notices").and_then(Value::as_bool) {
            out.update_notices = b;
        }
        // The single field of older files is the compact view's state.
        if let Some(b) = map.get("wsl_open").and_then(Value::as_bool) {
            out.groups_open.set(PanelView::Compact, "wsl", b);
        }
        if let Some(v) = map.get("groups_open") {
            let read = GroupsOpen::from_value(v);
            out.groups_open.expanded.extend(read.expanded);
            out.groups_open.compact.extend(read.compact);
        }
        out
    }
}

/// The items in their order, each once (`same` tells two apart).
fn dedup<T>(items: impl Iterator<Item = T>, same: impl Fn(&T, &T) -> bool) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for i in items {
        if !out.iter().any(|o| same(o, &i)) {
            out.push(i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pulse-platform-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn defaults() {
        let s = Settings::default();
        assert_eq!(s.hotkey, "Alt+Shift+P");
        assert!(!s.keep_open);
        assert!(s.autostart);
        assert_eq!(s.hidden_refresh_s, 5);
        assert_eq!(s.sort, Sort::Memory);
        assert_eq!(s.view, PanelView::Expanded);
        assert!(!s.groups_open.is_open(PanelView::Compact, "wsl"));
        assert!(s.groups_open.is_open(PanelView::Expanded, "wsl"));
        assert!(s.low_mem_alert);
        assert_eq!(s.low_mem_level, 90);
        assert_eq!(s.card_detail, CardDetail::Full);
        assert_eq!(s.long_cards, LongCards::Essentials);
        assert_eq!(s.compact_taps, CompactTaps::Open);
        assert_eq!(s.task_manager, TaskManagerLink::Cards);
        assert!(s.gpu_temp);
        assert!(s.cards_hidden.is_empty());
        assert_eq!(s.history_range, HistoryRange::Hour1);
        assert_eq!(s.updates, Updates::Auto);
        assert!(s.update_notices);
    }

    /// "Updates": install automatically (the default), ask me, or off; and
    /// "Update notifications", on by default. Each falls back on its own.
    #[test]
    fn update_choices() {
        for (text, want) in [
            ("auto", Updates::Auto),
            ("ask", Updates::Ask),
            ("off", Updates::Off),
        ] {
            let s = Settings::from_json(&format!(r#"{{"updates":"{text}"}}"#));
            assert_eq!(s.updates, want, "{text}");
            let back = serde_json::to_value(&s).unwrap();
            assert_eq!(back["updates"], text);
        }
        assert_eq!(
            Settings::from_json(r#"{"updates":"sometimes"}"#).updates,
            Updates::Auto
        );
        assert_eq!(Settings::from_json("{}").updates, Updates::Auto);
        assert!(!Settings::from_json(r#"{"update_notices":false}"#).update_notices);
        assert!(Settings::from_json(r#"{"update_notices":"no"}"#).update_notices);
        assert_eq!(
            Updates::ALL,
            &[Updates::Auto, Updates::Ask, Updates::Off],
            "the Settings row's order"
        );
        assert_eq!(Updates::from_index(2), Updates::Off);
        assert_eq!(Updates::from_index(9), Updates::Auto);
    }

    #[test]
    fn the_card_settings_round_trip_and_odd_values_keep_the_defaults() {
        let s = Settings::from_json(r#"{"card_detail":"compact","history_range":"24h"}"#);
        assert_eq!(s.card_detail, CardDetail::Compact);
        assert_eq!(s.history_range, HistoryRange::Hour24);
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""history_range":"24h""#));
        assert!(json.contains(r#""card_detail":"compact""#));
        assert!(!json.contains("detail_cards"));
        assert_eq!(Settings::from_json(&json), s);
        // A file from before these settings, or odd values: the defaults.
        for old in [
            r#"{"hotkey":"Alt+Shift+P"}"#,
            r#"{"detail_cards":"no","history_range":"2h"}"#,
            r#"{"card_detail":"tiny","history_range":3}"#,
            r#"{"detail_cards":true}"#,
        ] {
            let s = Settings::from_json(old);
            assert_eq!(s.card_detail, CardDetail::Full, "{old}");
            assert_eq!(s.history_range, HistoryRange::Hour1, "{old}");
        }
        assert_eq!(HistoryRange::from_index(0), HistoryRange::Min3);
        assert_eq!(HistoryRange::from_index(2), HistoryRange::Hour24);
        assert_eq!(HistoryRange::from_index(7), HistoryRange::Hour1);
        assert_eq!(HistoryRange::Hour24.index(), 2);
    }

    #[test]
    fn an_old_detail_cards_switch_becomes_full_or_compact() {
        // On (or a file from before it): Full. Off, which opened no card at
        // all and which round 11 cannot do: Compact, the least a card shows.
        assert_eq!(
            Settings::from_json(r#"{"detail_cards":true}"#).card_detail,
            CardDetail::Full
        );
        assert_eq!(
            Settings::from_json(r#"{"detail_cards":false}"#).card_detail,
            CardDetail::Compact
        );
        // The new field wins over the old switch.
        assert_eq!(
            Settings::from_json(r#"{"detail_cards":false,"card_detail":"full"}"#).card_detail,
            CardDetail::Full
        );
        // Saved again: only the new field, and it reads back the same.
        let s = Settings::from_json(r#"{"detail_cards":false}"#);
        let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(v.get("detail_cards").is_none());
        assert_eq!(v["card_detail"], "compact");
        assert_eq!(Settings::from_json(&v.to_string()), s);
    }

    #[test]
    fn the_round_11_rows_read_their_words_and_odd_values_keep_the_defaults() {
        let s = Settings::from_json(
            r#"{"long_cards":"everything","compact_taps":"expand","task_manager":"header","gpu_temp":false}"#,
        );
        assert_eq!(s.long_cards, LongCards::Everything);
        assert_eq!(s.compact_taps, CompactTaps::Expand);
        assert_eq!(s.task_manager, TaskManagerLink::Header);
        assert!(!s.gpu_temp);
        let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(v["long_cards"], "everything");
        assert_eq!(v["compact_taps"], "expand");
        assert_eq!(v["task_manager"], "header");
        assert_eq!(v["gpu_temp"], false);
        assert_eq!(Settings::from_json(&v.to_string()), s);
        assert_eq!(
            Settings::from_json(r#"{"task_manager":"hidden"}"#).task_manager,
            TaskManagerLink::Hidden
        );
        let odd = Settings::from_json(
            r#"{"long_cards":"all","compact_taps":1,"task_manager":"Header","gpu_temp":"no"}"#,
        );
        assert_eq!(odd.long_cards, LongCards::Essentials);
        assert_eq!(odd.compact_taps, CompactTaps::Open);
        assert_eq!(odd.task_manager, TaskManagerLink::Cards);
        assert!(odd.gpu_temp);
    }

    #[test]
    fn the_choices_go_by_their_place_in_the_row() {
        assert_eq!(TaskManagerLink::Header.index(), 0);
        assert_eq!(TaskManagerLink::Hidden.index(), 2);
        assert_eq!(TaskManagerLink::from_index(1), TaskManagerLink::Cards);
        assert_eq!(TaskManagerLink::from_index(9), TaskManagerLink::Cards);
        assert_eq!(TaskManagerLink::from_index(-1), TaskManagerLink::Cards);
        assert_eq!(CardDetail::from_index(1), CardDetail::Compact);
        assert_eq!(CardDetail::Compact.index(), 1);
        assert_eq!(LongCards::from_index(1), LongCards::Everything);
        assert_eq!(LongCards::from_index(5), LongCards::Essentials);
        assert_eq!(CompactTaps::from_index(1), CompactTaps::Expand);
        assert_eq!(CompactTaps::Open.index(), 0);
    }

    #[test]
    fn hidden_cards_are_saved_by_name_and_skip_odd_or_repeated_entries() {
        let s = Settings::from_json(
            r#"{"cards_hidden":[{"name":"AMD Radeon Graphics"},{"name":"AMD Radeon Graphics","nth":0},{"name":""},"X",{"name":"Twin","nth":1}]}"#,
        );
        let ids: Vec<(&str, u32)> = s
            .cards_hidden
            .iter()
            .map(|c| (c.name.as_str(), c.nth))
            .collect();
        assert_eq!(ids, [("AMD Radeon Graphics", 0), ("Twin", 1)]);
        let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(Settings::from_json(&v.to_string()), s);
        for odd in [r#"{"cards_hidden":"X"}"#, r#"{"cards_hidden":null}"#, "{}"] {
            assert!(Settings::from_json(odd).cards_hidden.is_empty(), "{odd}");
        }
    }

    #[test]
    fn refresh_while_hidden_is_5_s_new_and_a_saved_value_stays() {
        assert_eq!(Settings::default().hidden_refresh_s, 5);
        assert_eq!(Settings::from_json("{}").hidden_refresh_s, 5);
        // Every older Pulse wrote the field, so an existing install keeps
        // what it has, the old default of 2 s included.
        for n in [2, 5, 10] {
            let s = Settings::from_json(&format!(r#"{{"hidden_refresh_s":{n}}}"#));
            assert_eq!(u64::from(s.hidden_refresh_s), n);
        }
    }

    #[test]
    fn an_old_file_loads_with_every_tile_shown_and_both_favorites_automatic() {
        for old in [
            r#"{"hotkey":"Alt+Shift+P","sort":"processor"}"#,
            r#"{"hotkey":"Alt+Shift+P","view":"compact","low_mem_level":85}"#,
            "{}",
            "not json at all",
        ] {
            let s = Settings::from_json(old);
            assert_eq!(s.tiles, TilesShown::default(), "{old}");
            assert!(s.tiles.graphics && s.tiles.drive && s.tiles.network && s.tiles.battery);
            assert!(s.drive_stars.is_empty(), "{old}");
            assert!(s.card_stars.is_empty(), "{old}");
        }
    }

    #[test]
    fn the_tile_choices_read_their_fields_and_keep_the_rest_shown() {
        let s = Settings::from_json(r#"{"tiles":{"graphics":false,"network":false}}"#);
        assert_eq!(
            s.tiles,
            TilesShown {
                graphics: false,
                drive: true,
                network: false,
                battery: true
            }
        );
        // Odd values fall back to shown, field by field.
        let s = Settings::from_json(r#"{"tiles":{"graphics":"no","drive":false,"battery":3}}"#);
        assert!(s.tiles.graphics && !s.tiles.drive && s.tiles.battery);
        let s = Settings::from_json(r#"{"tiles":7}"#);
        assert_eq!(s.tiles, TilesShown::default());
    }

    #[test]
    fn an_old_favorite_becomes_the_one_star_and_odd_ones_mean_the_default() {
        let s = Settings::from_json(
            r#"{"favorite_drive":" D: ","favorite_card":{"name":"NVIDIA GeForce RTX 4090","nth":2}}"#,
        );
        assert_eq!(s.drive_stars, ["D:"]);
        assert_eq!(
            s.card_stars,
            [CardChoice {
                name: "NVIDIA GeForce RTX 4090".into(),
                nth: 2
            }]
        );
        // No order given: the first card of that name.
        let s = Settings::from_json(r#"{"favorite_card":{"name":"X"}}"#);
        assert_eq!(s.card_stars.first().map(|c| c.nth), Some(0));
        for odd in [
            r#"{"favorite_drive":"","favorite_card":{"name":""}}"#,
            r#"{"favorite_drive":5,"favorite_card":"X"}"#,
            r#"{"favorite_drive":null,"favorite_card":null}"#,
            r#"{"favorite_card":{"nth":1}}"#,
        ] {
            let s = Settings::from_json(odd);
            assert!(s.drive_stars.is_empty(), "{odd}");
            assert!(s.card_stars.is_empty(), "{odd}");
        }
    }

    #[test]
    fn the_stars_win_over_an_old_favorite_and_skip_odd_or_repeated_entries() {
        let s = Settings::from_json(
            r#"{"favorite_drive":"D:","drive_stars":["C:"," e: ","",7,"c:"],
                "favorite_card":{"name":"Old"},"card_stars":[{"name":"A"},{"name":"A","nth":1},{"name":"A"},{"nth":3},"B"]}"#,
        );
        assert_eq!(s.drive_stars, ["C:", "e:"]);
        let names: Vec<(&str, u32)> = s
            .card_stars
            .iter()
            .map(|c| (c.name.as_str(), c.nth))
            .collect();
        assert_eq!(names, [("A", 0), ("A", 1)]);
        // An empty list is the default, whatever the old favorite said.
        let s = Settings::from_json(r#"{"favorite_drive":"D:","drive_stars":[]}"#);
        assert!(s.drive_stars.is_empty());
        // Not a list: the old favorite, as in a file from before the stars.
        let s = Settings::from_json(r#"{"favorite_drive":"D:","drive_stars":"C:"}"#);
        assert_eq!(s.drive_stars, ["D:"]);
    }

    #[test]
    fn saved_stars_survive_save_and_load_by_name_only() {
        let dir = temp("stars");
        let path = dir.join("settings.json");
        let s = Settings {
            drive_stars: vec!["E:".into(), "C:".into()],
            card_stars: vec![CardChoice {
                name: "Card".into(),
                nth: 0,
            }],
            ..Settings::default()
        };
        s.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"drive_stars\"") && text.contains("\"E:\""));
        assert!(text.contains("\"card_stars\"") && text.contains("\"Card\""));
        assert!(!text.contains("favorite"));
        assert!(!text.to_ascii_lowercase().contains("luid"));
        assert_eq!(Settings::load_from(&path), s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_file_gets_the_low_memory_alert_on_at_90() {
        let s = Settings::from_json(r#"{"hotkey":"Alt+Shift+P","sort":"processor"}"#);
        assert!(s.low_mem_alert);
        assert_eq!(s.low_mem_level, 90);
    }

    #[test]
    fn the_low_memory_alert_reads_its_fields_and_rejects_odd_levels() {
        let s = Settings::from_json(r#"{"low_mem_alert":false,"low_mem_level":85}"#);
        assert!(!s.low_mem_alert);
        assert_eq!(s.low_mem_level, 85);
        for bad in ["70", "91", "300", "-5", "\"90\"", "null"] {
            let s = Settings::from_json(&format!(r#"{{"low_mem_level":{bad}}}"#));
            assert_eq!(s.low_mem_level, 90, "{bad}");
        }
    }

    #[test]
    fn round_trip() {
        let dir = temp("roundtrip");
        let path = dir.join("settings.json");
        let s = Settings {
            hotkey: String::new(),
            hotkey_last: "Ctrl+Shift+K".to_owned(),
            keep_open: true,
            autostart: false,
            hidden_refresh_s: 10,
            sort: Sort::Processor,
            appearance: Appearance::Dark,
            view: PanelView::Compact,
            groups_open: GroupsOpen {
                expanded: BTreeMap::from([("wsl".to_owned(), false)]),
                compact: BTreeMap::from([("wsl".to_owned(), true)]),
            },
            low_mem_alert: false,
            low_mem_level: 95,
            tiles: TilesShown {
                graphics: false,
                drive: true,
                network: false,
                battery: true,
            },
            drive_stars: vec!["D:".to_owned()],
            card_stars: vec![CardChoice {
                name: "AMD Radeon RX 7800 XT".to_owned(),
                nth: 1,
            }],
            cards_hidden: vec![CardChoice {
                name: "AMD Radeon Graphics".to_owned(),
                nth: 0,
            }],
            gpu_temp: false,
            card_detail: CardDetail::Compact,
            long_cards: LongCards::Everything,
            compact_taps: CompactTaps::Expand,
            task_manager: TaskManagerLink::Hidden,
            history_range: HistoryRange::Min3,
            updates: Updates::Ask,
            update_notices: false,
        };
        s.save_to(&path).unwrap();
        assert!(!dir.join("settings.json.tmp").exists());
        assert_eq!(Settings::load_from(&path), s);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"dark\"") && text.contains("\"compact\""));
        assert!(
            !text.contains("theme"),
            "the removed color theme is not written"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_removed_color_theme_in_an_old_file_is_ignored_and_dropped_on_save() {
        for old in [
            r#"{"hotkey":"Alt+Shift+P","theme":"mint","sort":"processor"}"#,
            r#"{"hotkey":"Alt+Shift+P","theme":"neutral","sort":"processor"}"#,
            r#"{"hotkey":"Alt+Shift+P","theme":42,"sort":"processor"}"#,
        ] {
            let s = Settings::from_json(old);
            assert_eq!(s.sort, Sort::Processor, "{old}");
            assert_eq!(s.hotkey, "Alt+Shift+P");
            let dir = temp("oldtheme");
            let path = dir.join("settings.json");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, old).unwrap();
            let loaded = Settings::load_from(&path);
            assert_eq!(loaded, s);
            loaded.save_to(&path).unwrap();
            assert!(!std::fs::read_to_string(&path).unwrap().contains("theme"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = temp("missing").join("settings.json");
        assert_eq!(Settings::load_from(&path), Settings::default());
    }

    #[test]
    fn corrupt_file_gives_defaults() {
        let dir = temp("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        std::fs::write(&path, "[1,2]").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_ignored_missing_defaulted() {
        let s = Settings::from_json(r#"{"theme":"neutral","future":{"a":1}}"#);
        assert_eq!(s.hotkey, "Alt+Shift+P");
        assert_eq!(s.hidden_refresh_s, 5);
    }

    #[test]
    fn bad_field_values_fall_back_individually() {
        let s = Settings::from_json(r#"{"theme":"pink","sort":"processor","keep_open":"yes"}"#);
        assert_eq!(s.sort, Sort::Processor);
        assert!(!s.keep_open);
    }

    #[test]
    fn a_file_from_before_the_views_loads_expanded_with_wsl_closed() {
        // The exact shape older Pulse versions wrote.
        let old = r#"{"hotkey":"Alt+Shift+P","hotkey_last":"Alt+Shift+P","theme":"neutral","keep_open":true,"autostart":false,"hidden_refresh_s":5,"sort":"processor"}"#;
        let s = Settings::from_json(old);
        assert_eq!(s.view, PanelView::Expanded);
        assert!(!s.groups_open.is_open(PanelView::Compact, "wsl"));
        assert!(s.groups_open.is_open(PanelView::Expanded, "wsl"));
        assert_eq!(s.sort, Sort::Processor);
        assert_eq!(s.hidden_refresh_s, 5);
        assert!(s.keep_open && !s.autostart);
    }

    #[test]
    fn the_view_is_read_and_a_bad_value_falls_back() {
        let s = Settings::from_json(r#"{"view":"compact"}"#);
        assert_eq!(s.view, PanelView::Compact);
        let s = Settings::from_json(r#"{"view":"huge","wsl_open":"yes","sort":"processor"}"#);
        assert_eq!(s.view, PanelView::Expanded);
        assert!(!s.groups_open.is_open(PanelView::Compact, "wsl"));
        assert_eq!(s.sort, Sort::Processor);
    }

    #[test]
    fn an_old_wsl_open_becomes_the_compact_state_and_expanded_stays_open() {
        for old in [true, false] {
            let s = Settings::from_json(&format!(r#"{{"view":"compact","wsl_open":{old}}}"#));
            assert_eq!(s.groups_open.is_open(PanelView::Compact, "wsl"), old);
            assert!(s.groups_open.is_open(PanelView::Expanded, "wsl"));
            // Saved again, the old field is gone and the state is kept.
            let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert!(v.get("wsl_open").is_none());
            assert_eq!(Settings::from_json(&v.to_string()), s);
        }
    }

    #[test]
    fn groups_are_remembered_per_view_by_id() {
        let mut s = Settings::default();
        s.groups_open.toggle(PanelView::Expanded, "wsl");
        assert!(!s.groups_open.is_open(PanelView::Expanded, "wsl"));
        assert!(!s.groups_open.is_open(PanelView::Compact, "wsl"));
        s.groups_open.toggle(PanelView::Compact, "wsl");
        assert!(s.groups_open.is_open(PanelView::Compact, "wsl"));
        // Another group needs no new setting and has its own state.
        assert!(s.groups_open.is_open(PanelView::Expanded, "docker"));
        s.groups_open.set(PanelView::Expanded, "docker", false);
        let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(v["groups_open"]["expanded"]["wsl"], false);
        assert_eq!(v["groups_open"]["expanded"]["docker"], false);
        assert_eq!(v["groups_open"]["compact"]["wsl"], true);
        assert_eq!(Settings::from_json(&v.to_string()), s);
        // Bad entries are skipped, good ones kept.
        let s = Settings::from_json(
            r#"{"groups_open":{"expanded":{"wsl":"no","a":false},"compact":7}}"#,
        );
        assert!(s.groups_open.is_open(PanelView::Expanded, "wsl"));
        assert!(!s.groups_open.is_open(PanelView::Expanded, "a"));
        assert!(!s.groups_open.is_open(PanelView::Compact, "wsl"));
    }

    #[test]
    fn an_old_file_follows_the_system_and_the_words_are_platform_neutral() {
        assert_eq!(Settings::from_json("{}").appearance, Appearance::System);
        let old = r#"{"hotkey":"Alt+Shift+P","theme":"neutral","sort":"memory"}"#;
        assert_eq!(Settings::from_json(old).appearance, Appearance::System);
        for (word, want) in [
            ("system", Appearance::System),
            ("light", Appearance::Light),
            ("dark", Appearance::Dark),
        ] {
            let s = Settings::from_json(&format!(r#"{{"appearance":"{word}"}}"#));
            assert_eq!(s.appearance, want);
            let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(v["appearance"], word);
        }
        // A bad value falls back on its own, the rest of the file still loads.
        let s = Settings::from_json(r#"{"appearance":"sepia","theme":"neutral"}"#);
        assert_eq!(s.appearance, Appearance::System);
    }

    #[test]
    fn which_theme_follows_from_the_setting_and_the_system() {
        for system_dark in [false, true] {
            assert_eq!(Appearance::System.is_dark(system_dark), system_dark);
            assert!(!Appearance::Light.is_dark(system_dark));
            assert!(Appearance::Dark.is_dark(system_dark));
        }
    }

    #[test]
    fn views_switch_and_parse() {
        assert_eq!(PanelView::Expanded.other(), PanelView::Compact);
        assert_eq!(PanelView::Compact.other(), PanelView::Expanded);
        assert_eq!(PanelView::parse(" Compact "), Some(PanelView::Compact));
        assert_eq!(PanelView::parse("expanded"), Some(PanelView::Expanded));
        assert_eq!(PanelView::parse("tiny"), None);
    }

    #[test]
    fn refresh_forced_to_allowed_values() {
        for (given, want) in [(2, 2), (5, 5), (10, 10), (0, 5), (3, 5), (11, 5), (300, 5)] {
            let s = Settings::from_json(&format!(r#"{{"hidden_refresh_s":{given}}}"#));
            assert_eq!(s.hidden_refresh_s, want, "given {given}");
        }
    }

    #[test]
    fn empty_hotkey_means_off() {
        assert_eq!(Settings::from_json(r#"{"hotkey":""}"#).hotkey, "");
    }

    #[test]
    fn old_file_with_a_combination_loads_as_on() {
        let s = Settings::from_json(r#"{"hotkey":"Ctrl+Shift+K","theme":"neutral"}"#);
        assert!(s.shortcut_on());
        assert_eq!(s.hotkey, "Ctrl+Shift+K");
        assert_eq!(s.hotkey_last, "Ctrl+Shift+K");
        assert_eq!(s.remembered_hotkey(), "Ctrl+Shift+K");
    }

    #[test]
    fn old_file_with_an_empty_hotkey_loads_as_off_with_the_default_remembered() {
        let s = Settings::from_json(r#"{"hotkey":""}"#);
        assert!(!s.shortcut_on());
        assert_eq!(s.hotkey, "");
        assert_eq!(s.remembered_hotkey(), DEFAULT_HOTKEY);
    }

    #[test]
    fn a_file_without_any_hotkey_is_the_default_on() {
        let s = Settings::from_json("{}");
        assert!(s.shortcut_on());
        assert_eq!(s.hotkey, DEFAULT_HOTKEY);
    }

    #[test]
    fn off_keeps_the_combination_and_on_restores_it() {
        let mut s = Settings::from_json(r#"{"hotkey":"Ctrl+Alt+Shift+F12"}"#);
        s.switch_shortcut_off();
        assert!(!s.shortcut_on());
        assert_eq!(s.hotkey, "");
        assert_eq!(s.remembered_hotkey(), "Ctrl+Alt+Shift+F12");
        // Through the file and back: still off, still remembered.
        let again = Settings::from_json(&serde_json::to_string(&s).unwrap());
        assert_eq!(again, s);
        assert!(!again.shortcut_on());
        assert_eq!(again.remembered_hotkey(), "Ctrl+Alt+Shift+F12");
        // Switching on is setting the remembered combination.
        let mut on = again;
        let combo = on.remembered_hotkey().to_owned();
        on.set_shortcut(&combo);
        assert!(on.shortcut_on());
        assert_eq!(on.hotkey, "Ctrl+Alt+Shift+F12");
    }

    #[test]
    fn off_twice_does_not_lose_the_combination() {
        let mut s = Settings::default();
        s.switch_shortcut_off();
        s.switch_shortcut_off();
        assert_eq!(s.remembered_hotkey(), DEFAULT_HOTKEY);
    }

    #[test]
    fn a_new_combination_replaces_the_remembered_one() {
        let mut s = Settings::default();
        s.switch_shortcut_off();
        s.set_shortcut("Alt+Shift+Q");
        assert!(s.shortcut_on());
        assert_eq!(s.hotkey_last, "Alt+Shift+Q");
    }

    #[test]
    fn the_active_combination_wins_over_a_stale_remembered_one() {
        let s = Settings::from_json(r#"{"hotkey":"Alt+Shift+Q","hotkey_last":"Ctrl+Shift+K"}"#);
        assert_eq!(s.hotkey_last, "Alt+Shift+Q");
    }

    #[test]
    fn the_file_keeps_the_original_hotkey_field_for_an_older_pulse() {
        let mut s = Settings::default();
        s.switch_shortcut_off();
        let v: Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(v["hotkey"], "");
        assert_eq!(v["hotkey_last"], DEFAULT_HOTKEY);
    }

    #[test]
    fn env_overrides_path() {
        let dir = temp("env");
        // SAFETY: the only test that touches this variable.
        unsafe { std::env::set_var("PULSE_SETTINGS_DIR", &dir) };
        assert_eq!(settings_path(), dir.join("settings.json"));
        let s = Settings {
            sort: Sort::Processor,
            ..Settings::default()
        };
        s.save().unwrap();
        assert_eq!(Settings::load(), s);
        // SAFETY: as above.
        unsafe { std::env::remove_var("PULSE_SETTINGS_DIR") };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
