//! The updater in the panel (`crate::update` has the policy and the
//! mechanism): the checks on a timer, the Settings row and the compact
//! line, the click that installs, and the exit that lets the setup replace
//! Pulse. Everything here runs on the UI thread; the checks and the install
//! run on short-lived threads of their own and report back through the
//! event loop.

use super::{Panel, with_panel};
use crate::update::{self, Policy, Status};
use crate::win;
use std::cell::RefCell;
use std::time::Duration;

/// The first check when a test names its own feed: soon, so CI need not wait.
const FIRST_TEST_CHECK: Duration = Duration::from_secs(2);

struct Updater {
    feed: String,
    status: Status,
    /// `--install-update` (test builds): install as soon as a check finds one.
    at_once: bool,
    /// The periodic check; dropped with the updater.
    _every: slint::Timer,
}

thread_local! {
    static UPDATER: RefCell<Option<Updater>> = const { RefCell::new(None) };
}

/// Starts the checks for this copy, when it updates itself at all
/// (`update::policy`; `installed` is the installed exe with no test hook
/// set). Otherwise nothing runs: no timer, no thread, no request.
pub(super) fn start(installed: bool, panel: &Panel) {
    let Policy::On { feed } = update::current_policy(installed) else {
        return;
    };
    let first = if std::env::var_os(update::FEED_ENV).is_some() {
        FIRST_TEST_CHECK
    } else {
        update::FIRST_CHECK
    };
    update::cleanup_in_background();
    panel.ui.on_update_clicked(clicked);
    let every = slint::Timer::default();
    every.start(slint::TimerMode::Repeated, update::CHECK_EVERY, check_now);
    slint::Timer::single_shot(first, check_now);
    UPDATER.with(|u| {
        *u.borrow_mut() = Some(Updater {
            feed,
            status: Status::None,
            at_once: update::install_at_once(),
            _every: every,
        });
    });
}

fn with_updater<T>(f: impl FnOnce(&mut Updater) -> T) -> Option<T> {
    UPDATER.with(|u| u.borrow_mut().as_mut().map(f))
}

/// Keeps `status` and shows it in the panel when the panel is open; a hidden
/// panel gets it from [`sync`] as it opens. Like the readings, nothing in the
/// window changes while it is hidden: a changed property marks the hidden
/// window for a redraw that never comes, and the event loop then costs
/// processor time on every wake (measured in CI's "Update" workflow).
fn show(status: Status) {
    with_updater(|u| u.status = status);
    with_panel(|p| {
        if p.visible.get() {
            sync(p);
        }
    });
}

/// Puts the kept status into the panel; `Panel::show` calls it as the panel
/// opens.
pub(super) fn sync(panel: &Panel) {
    let Some(line) = with_updater(|u| update::line(&u.status)) else {
        return;
    };
    let ui = &panel.ui;
    ui.set_update_title(line.title.into());
    ui.set_update_note(line.note.into());
    ui.set_update_button(line.button.into());
    ui.set_update_short(line.short.into());
    ui.set_update_state(line.state);
}

fn check_now() {
    // A check never interrupts an install or replaces its outcome.
    let Some(Some(feed)) = with_updater(|u| {
        matches!(u.status, Status::None | Status::Available { .. }).then(|| u.feed.clone())
    }) else {
        return;
    };
    update::check_in_background(feed, |result| {
        let _ = slint::invoke_from_event_loop(move || checked(result));
    });
}

fn checked(result: Result<Option<n8_update::Release>, n8_update::Error>) {
    let idle = with_updater(|u| matches!(u.status, Status::None | Status::Available { .. }));
    if idle == Some(true) {
        match result {
            Ok(Some(release)) => {
                show(Status::Available {
                    version: release.version.to_string(),
                });
                if with_updater(|u| std::mem::take(&mut u.at_once)) == Some(true) {
                    install();
                }
            }
            // Up to date (or the release was taken back).
            Ok(None) => show(Status::None),
            // Offline, or no feed published yet: say nothing, try again later.
            Err(_) => {}
        }
    }
    // The check's buffers are freed: give the pages back while hidden, as
    // a hide does.
    with_panel(|p| {
        if p.trim && !p.visible.get() {
            win::trim_working_set();
        }
    });
}

fn clicked() {
    let ready =
        with_updater(|u| matches!(u.status, Status::Available { .. } | Status::Failed { .. }));
    if ready == Some(true) {
        install();
    }
}

fn install() {
    let Some(feed) = with_updater(|u| u.feed.clone()) else {
        return;
    };
    update::install_in_background(
        feed,
        update::PUBLIC_KEY.to_string(),
        update::restart_args(std::env::args_os().skip(1)),
        update::start_setup,
        |status| {
            let _ = slint::invoke_from_event_loop(move || installing(status));
        },
    );
}

fn installing(status: Status) {
    let restarting = matches!(status, Status::Restarting { .. });
    show(status);
    if restarting {
        // The setup runs: leave now, so it can replace the exe; it starts
        // Pulse again when it is done.
        let _ = slint::quit_event_loop();
    }
}
