//! Every callback of the panel, wired to the panel's code. A callback holds
//! the panel weakly: the window it belongs to is the panel's own.

use super::{Host, Panel};
use crate::detail::{self, Card};
use pulse_platform::{
    Appearance, CardDetail, Choice, CompactTaps, LongCards, Sort, TaskManagerLink,
};
use slint::{CloseRequestResponse, ComponentHandle};
use std::rc::Rc;

/// `f` on the panel `weak` names, if it is still there.
fn on<H: Host>(weak: &std::rc::Weak<Panel<H>>, f: impl FnOnce(&Panel<H>)) {
    if let Some(p) = weak.upgrade() {
        f(&p);
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn wire<H: Host>(panel: &Rc<Panel<H>>) {
    let ui = &panel.ui;
    let w = Rc::downgrade(panel);
    let p = w.clone();
    ui.window().on_close_requested(move || {
        on(&p, |p| H::hide(p));
        CloseRequestResponse::KeepWindowShown
    });
    let p = w.clone();
    ui.on_close_clicked(move || on(&p, |p| H::hide(p)));
    let p = w.clone();
    ui.on_settings_shown(move || on(&p, Panel::open_settings));
    let p = w.clone();
    ui.on_settings_hidden(move || on(&p, Panel::close_settings));
    let p = w.clone();
    ui.on_view_toggled(move || on(&p, Panel::toggle_view));
    let p = w.clone();
    ui.on_sort_picked(move |i| {
        on(&p, |p| {
            p.set_sort(if i == 1 {
                Sort::Processor
            } else {
                Sort::Memory
            });
        });
    });
    let p = w.clone();
    ui.on_appearance_picked(move |i| {
        on(&p, |p| {
            p.set_appearance(match i {
                1 => Appearance::Light,
                2 => Appearance::Dark,
                _ => Appearance::System,
            });
        });
    });
    let p = w.clone();
    ui.on_keep_toggled(move |v| on(&p, |p| p.set_keep_open(v)));
    let p = w.clone();
    ui.on_autostart_toggled(move |v| on(&p, |p| p.set_autostart(v)));
    let p = w.clone();
    ui.on_refresh_picked(move |i| on(&p, |p| p.set_refresh(i)));
    let p = w.clone();
    ui.on_card_detail_picked(move |i| {
        on(&p, |p| {
            p.set_choice(|s| s.card_detail = CardDetail::from_index(i))
        });
    });
    let p = w.clone();
    ui.on_long_cards_picked(move |i| {
        on(&p, |p| {
            p.set_choice(|s| s.long_cards = LongCards::from_index(i))
        });
    });
    let p = w.clone();
    ui.on_compact_taps_picked(move |i| {
        on(&p, |p| {
            p.set_choice(|s| s.compact_taps = CompactTaps::from_index(i))
        });
    });
    let p = w.clone();
    ui.on_task_manager_picked(move |i| {
        on(&p, |p| {
            p.set_choice(|s| s.task_manager = TaskManagerLink::from_index(i))
        });
    });
    let p = w.clone();
    ui.on_gpu_temp_toggled(move |v| on(&p, |p| p.set_gpu_temp(v)));
    let p = w.clone();
    ui.on_set_card_starred(move |i| {
        on(&p, |p| p.gpu_starred(usize::try_from(i).unwrap_or(0)));
    });
    let p = w.clone();
    ui.on_set_card_shown(move |i, _| {
        on(&p, |p| p.set_card_shown(usize::try_from(i).unwrap_or(0)));
    });
    let p = w.clone();
    ui.on_github_clicked(move || on(&p, |p| H::open(p, detail::GITHUB)));
    let p = w.clone();
    ui.on_task_manager_clicked(move || on(&p, |p| H::open(p, detail::TASK_MANAGER)));
    let p = w.clone();
    ui.on_keys_reset(move || on(&p, Panel::reset_shortcut));
    let p = w.clone();
    ui.on_history_range_picked(move |i| on(&p, |p| p.set_history_range(i)));
    let p = w.clone();
    ui.on_low_mem_toggled(move |v| on(&p, |p| p.set_low_mem(v)));
    let p = w.clone();
    ui.on_low_mem_level_picked(move |i| on(&p, |p| p.set_low_mem_level(i)));
    let p = w.clone();
    ui.on_tile_toggled(move |which, v| on(&p, |p| p.set_tile(which, v)));
    let p = w.clone();
    ui.on_field_clicked(move || on(&p, Panel::field_clicked));
    let p = w.clone();
    ui.on_card_toggled(move |i| on(&p, |p| p.toggle_card(i)));
    // A problem's link in the alert list: its card, unless it is open already.
    let p = w.clone();
    ui.on_alert_go(move |i| {
        on(&p, |p| {
            if p.card.get() != Card::from_index(i) {
                p.toggle_card(i);
            }
        });
    });
    let p = w.clone();
    ui.on_card_range_picked(move |i| on(&p, |p| p.pick_range(i)));
    let p = w.clone();
    ui.on_card_more_toggled(move || on(&p, Panel::toggle_more));
    let p = w.clone();
    ui.on_card_link(move |i| on(&p, |p| p.card_link(i)));
    let p = w.clone();
    ui.on_drive_charted(move |i| {
        on(&p, |p| p.chart_drive(usize::try_from(i).unwrap_or(0)));
    });
    let p = w.clone();
    ui.on_drive_starred(move |i| {
        on(&p, |p| p.drive_starred(usize::try_from(i).unwrap_or(0)));
    });
    let p = w.clone();
    ui.on_gpu_starred(move |i| {
        on(&p, |p| p.gpu_starred(usize::try_from(i).unwrap_or(0)));
    });
    let p = w.clone();
    ui.on_tiles_turned(move || on(&p, Panel::turn_tiles));
    let p = w.clone();
    ui.on_card_link_alt(move |i| on(&p, |p| p.card_link_alt(i)));
    let p = w.clone();
    ui.on_update_clicked(move || on(&p, |p| H::update_clicked(p)));
    let p = w.clone();
    ui.on_updates_picked(move |i| on(&p, |p| p.set_updates(i)));
    let p = w.clone();
    ui.on_update_notices_toggled(move |v| on(&p, |p| p.set_update_notices(v)));
}
