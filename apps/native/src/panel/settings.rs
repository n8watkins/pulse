//! The Settings sheet: the saved settings on show, each row's setter, and
//! the "Open or close Pulse" field that records a new shortcut.

use super::{Host, Panel, REFRESH_CHOICES};
use crate::alert;
use crate::record::{self, Mods};
use crate::ui::Theme;
use crate::view;
use pulse_platform::hotkey::Combo;
use pulse_platform::{
    Appearance, Choice, HistoryRange, PanelView, Settings, Sort, Updates, autostart,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

fn refresh_index(secs: u8) -> i32 {
    REFRESH_CHOICES
        .iter()
        .position(|&s| s == secs)
        .map_or(0, |i| i as i32)
}

impl<H: Host> Panel<H> {
    /// Shows the saved settings on the Settings screen, the footer and the tray menu.
    pub fn sync_settings_ui(&self) {
        let s = self.settings.borrow();
        let ui = &self.ui;
        ui.set_sort_cpu(s.sort == Sort::Processor);
        ui.global::<Theme>()
            .set_force(crate::logic::theme_force(self.theme_override, s.appearance));
        ui.set_appearance(match s.appearance {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        });
        ui.set_compact(s.view == PanelView::Compact && !self.expanded_for_card.get());
        ui.set_keep_open(s.keep_open);
        ui.set_refresh(refresh_index(s.hidden_refresh_s));
        ui.set_low_mem(s.low_mem_alert);
        ui.set_low_mem_level(alert::index_of(s.low_mem_level));
        let at = |i: usize| i32::try_from(i).unwrap_or(0);
        ui.set_card_detail(at(s.card_detail.index()));
        ui.set_long_cards(at(s.long_cards.index()));
        ui.set_compact_taps(at(s.compact_taps.index()));
        ui.set_task_manager(at(s.task_manager.index()));
        ui.set_gpu_temp(s.gpu_temp);
        ui.set_history_range(i32::try_from(s.history_range.index()).unwrap_or(1));
        let updates = s.updates.index();
        ui.set_updates(at(updates));
        ui.set_updates_note(crate::update_line::MODE_NOTES[updates].into());
        ui.set_update_notices(s.update_notices);
        ui.set_tile_gpu(s.tiles.graphics);
        ui.set_tile_drive(s.tiles.drive);
        ui.set_tile_net(s.tiles.network);
        ui.set_tile_bat(s.tiles.battery);
        H::settings_shown(self, &s);
        // The header line and the tray icon warn at the alert's level.
        view::set_mem_full_level(s.low_mem_alert.then_some(s.low_mem_level));
        let shown = if self.hotkey_ok.get() { &s.hotkey } else { "" };
        let foot = view::footer(shown);
        let keys: Vec<SharedString> = foot.keys.iter().map(SharedString::from).collect();
        ui.set_keys(ModelRc::new(VecModel::from(keys)));
        ui.set_foot(foot.words.into());
        ui.set_keys_tip(foot.tip.into());
        ui.set_keys_said(foot.said.into());
        drop(s);
        self.refresh_field();
    }

    /// Shows the "Open or close Pulse" row: its keys, waiting for new ones
    /// (with the modifiers held so far), Reset, and the note under its name.
    pub(super) fn refresh_field(&self) {
        let s = self.settings.borrow();
        let on = s.shortcut_on();
        let recording = self.recording.get();
        let msg = self.note_msg.borrow();
        let keys = s.remembered_hotkey();
        let canonical = Combo::parse(keys).map_or_else(|| keys.to_owned(), |c| c.to_string());
        let caps = view::shortcut_keys(&canonical);
        let ui = &self.ui;
        let to_model = |v: Vec<String>| {
            ModelRc::new(VecModel::from(
                v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
            ))
        };
        ui.set_set_keys(to_model(caps.clone()));
        ui.set_keys_waiting(recording);
        ui.set_keys_held(to_model(
            record::held(self.mods.get())
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ));
        ui.set_keys_off(!on);
        ui.set_keys_changed(!on || canonical != pulse_platform::DEFAULT_HOTKEY);
        let note = record::note(on, recording, &msg);
        ui.set_keys_row_said(
            format!(
                "Change the shortcut that opens or closes Pulse, now {}",
                if on {
                    view::keys_in_words(&caps)
                } else {
                    "off".to_owned()
                }
            )
            .into(),
        );
        ui.set_hotkey_note(note.into());
        ui.set_hotkey_warn(!msg.is_empty() && self.note_warn.get());
    }

    /// Saves, once more if the first try fails; Settings says so when it
    /// still fails, until a save works again.
    pub(super) fn save(&self) {
        let ok = crate::logic::save_with_retry(|| H::save(self, &self.settings.borrow()));
        self.ui.set_save_failed(!ok);
    }

    /// Sets the message under the shortcut field; empty text brings back the
    /// usual help line for the current state.
    pub fn set_note(&self, text: &str, warn: bool) {
        text.clone_into(&mut self.note_msg.borrow_mut());
        self.note_warn.set(warn);
        self.refresh_field();
    }

    pub(super) fn set_sort(&self, sort: Sort) {
        self.settings.borrow_mut().sort = sort;
        self.save();
        self.sync_settings_ui();
        self.apply_latest();
    }

    /// Appearance: follow the system, or always light or dark. Applied at once.
    pub fn set_appearance(&self, a: Appearance) {
        self.settings.borrow_mut().appearance = a;
        self.save();
        self.sync_settings_ui();
    }

    pub fn set_keep_open(&self, v: bool) {
        self.settings.borrow_mut().keep_open = v;
        self.save();
        self.sync_settings_ui();
        H::keep_open_changed(self, v);
    }

    /// Asks the host, then shows what is true now (the Run key can refuse).
    pub fn set_autostart(&self, want: bool) {
        H::set_autostart(self, want);
        self.settings.borrow_mut().autostart = want;
        self.save();
        self.show_real_autostart();
    }

    /// Shows what the Run key says: on only when it starts this exe; when it
    /// starts another existing copy the switch is off and says so.
    fn show_real_autostart(&self) {
        let reg = H::autostart(self);
        let this = reg == autostart::Registered::ThisCopy;
        self.ui.set_autostart(this);
        self.ui
            .set_autostart_other(reg == autostart::Registered::OtherCopy);
        H::autostart_shown(self, this);
    }

    pub(super) fn set_refresh(&self, i: i32) {
        let secs = usize::try_from(i)
            .ok()
            .and_then(|i| REFRESH_CHOICES.get(i))
            .copied()
            .unwrap_or(2);
        self.settings.borrow_mut().hidden_refresh_s = secs;
        self.save();
        // The reader hears of it with the rest of the settings.
        self.sync_settings_ui();
    }

    /// One of round 11's rows of words in Settings ("Detail cards", "Long
    /// cards", "Compact panel taps", "Task Manager link"): saved, shown, and
    /// an open card drawn again for it.
    pub(super) fn set_choice(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        self.save();
        self.sync_settings_ui();
        self.apply_latest();
    }

    /// "Graphics temperature" in Settings.
    pub(super) fn set_gpu_temp(&self, on: bool) {
        self.set_choice(|s| s.gpu_temp = on);
    }

    /// "History opens on" in Settings: the range the next card opens on.
    pub(super) fn set_history_range(&self, i: i32) {
        self.settings.borrow_mut().history_range = HistoryRange::from_index(i);
        self.save();
        self.sync_settings_ui();
    }

    /// "Updates": Install automatically, Ask me or Off. The host hears of it
    /// with the rest of the settings (`Host::settings_shown`).
    pub(super) fn set_updates(&self, i: i32) {
        self.settings.borrow_mut().updates = Updates::from_index(i);
        self.save();
        self.sync_settings_ui();
    }

    /// "Update notifications".
    pub(super) fn set_update_notices(&self, on: bool) {
        self.settings.borrow_mut().update_notices = on;
        self.save();
        self.sync_settings_ui();
    }

    pub(super) fn set_low_mem(&self, on: bool) {
        self.settings.borrow_mut().low_mem_alert = on;
        self.save();
        self.sync_settings_ui();
    }

    pub(super) fn set_low_mem_level(&self, i: i32) {
        self.settings.borrow_mut().low_mem_level = alert::level_at(i);
        self.save();
        self.sync_settings_ui();
    }

    pub fn open_settings(&self) {
        self.show_real_autostart();
        self.ui.set_settings_open(true);
    }

    pub fn close_settings(&self) {
        if self.recording.get() {
            self.cancel_recording();
        }
        self.ui.set_settings_open(false);
    }

    /// The saved combination, if there is a valid one.
    fn saved_combo(&self) -> Option<Combo> {
        Combo::parse(&self.settings.borrow().hotkey)
    }

    /// A click on the shortcut field: start recording, or stop.
    pub(super) fn field_clicked(&self) {
        match record::click(self.recording.get()) {
            record::Click::Start => {
                if H::record_shortcut(self) {
                    self.start_recording();
                }
            }
            record::Click::Cancel => self.cancel_recording(),
        }
    }

    fn start_recording(&self) {
        self.recording.set(true);
        self.mods.set(Mods::default());
        self.set_note("", false);
        // Let the current combination reach the recorder instead of toggling.
        let _ = H::set_shortcut(self, None);
    }

    /// Ends recording and puts the saved shortcut back. When that cannot be
    /// registered any more, returns the note to show (and the footer stops
    /// naming the shortcut).
    fn stop_recording(&self) -> Option<String> {
        self.recording.set(false);
        self.mods.set(Mods::default());
        let mut failed = None;
        let ok = match self.saved_combo() {
            Some(c) => match H::set_shortcut(self, Some(c)) {
                Ok(()) => true,
                Err(e) => {
                    failed = Some(record::error_note(e, c));
                    false
                }
            },
            None => false,
        };
        self.hotkey_ok.set(ok);
        self.sync_settings_ui();
        failed
    }

    pub fn cancel_recording(&self) {
        match self.stop_recording() {
            Some(note) => self.set_note(&note, true),
            None => self.set_note("", false),
        }
    }

    /// PULSE_DEMO_SHORTCUT: puts the shortcut field into one state for a
    /// screenshot. Registers nothing and reads no keys.
    pub fn demo_shortcut(&self, what: &str) {
        let saved = self.settings.borrow().remembered_hotkey().to_owned();
        let combo = Combo::parse(&saved).unwrap_or(Combo {
            ctrl: false,
            alt: true,
            shift: true,
            key: pulse_platform::hotkey::Key::Letter('P'),
        });
        match what {
            "recording" => {
                self.recording.set(true);
                self.set_note("", false);
            }
            "keys" => {
                self.recording.set(true);
                self.mods.set(Mods {
                    ctrl: false,
                    alt: true,
                    shift: true,
                });
                self.set_note(record::HOLD_TWO, true);
            }
            "taken" => self.set_note(&record::in_use(combo), true),
            "failed" => self.set_note(record::FAILED, true),
            "invalid" => self.set_note(record::NOT_VALID, true),
            _ => {}
        }
    }

    /// Reset beside the shortcut's keys (round 11): back to Alt, Shift, P,
    /// switched on (an older Pulse could switch it off), or why not.
    pub(super) fn reset_shortcut(&self) {
        if self.recording.get() {
            self.cancel_recording();
        }
        let Some(c) = Combo::parse(pulse_platform::DEFAULT_HOTKEY) else {
            return;
        };
        match H::set_shortcut(self, Some(c)) {
            Ok(()) => {
                self.settings.borrow_mut().set_shortcut(&c.to_string());
                self.hotkey_ok.set(true);
                self.save();
                self.set_note("", false);
            }
            Err(e) => self.set_note(&record::error_note(e, c), true),
        }
        self.sync_settings_ui();
    }

    pub(super) fn try_combo(&self, combo: Combo) {
        match H::set_shortcut(self, Some(combo)) {
            Ok(()) => {
                self.recording.set(false);
                self.mods.set(Mods::default());
                self.settings.borrow_mut().set_shortcut(&combo.to_string());
                self.hotkey_ok.set(true);
                self.save();
                self.set_note("", false);
                self.sync_settings_ui();
            }
            Err(e) => {
                let mut text = record::error_note(e, combo);
                if self.stop_recording().is_some() {
                    text.push_str(" Saved one is off too.");
                }
                self.set_note(&text, true);
            }
        }
    }
}
