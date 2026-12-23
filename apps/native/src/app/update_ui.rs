//! The updater in the panel (`crate::update` has the policy and the
//! mechanism): the install at start, the checks on a timer, the Settings
//! row and the compact line, the click that checks or installs, the notices,
//! and the exit that lets the setup replace Pulse. Everything here runs on
//! the UI thread; the checks, the background download and the install run
//! on short-lived threads of their own and report back through the event
//! loop.

use super::{Panel, with_panel};
use crate::update::stage::{self, Memory, Shown};
use crate::update::{self, Policy, Status};
use crate::update_line::{failed_at_start, ready_notice, updated_notice};
use crate::{notice, win};
use pulse_platform::Updates;
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

/// The first check when a test names its own feed: soon, so CI need not wait.
const FIRST_TEST_CHECK: Duration = Duration::from_secs(2);
/// The "updated" notice waits for the tray icon and the start's own work.
const UPDATED_NOTICE_AFTER: Duration = Duration::from_secs(5);

struct Updater {
    feed: String,
    /// The updater's folder: the kept setup, its memory and its log.
    dir: PathBuf,
    mode: Updates,
    notices: bool,
    status: Status,
    /// A version whose automatic install failed: never kept or installed
    /// automatically again.
    failed: Option<String>,
    /// `--install-update` (test builds): install as soon as a check finds one.
    at_once: bool,
    /// `PULSE_DEMO_UPDATE`: a state on show for pictures; nothing is checked.
    demo: bool,
    /// The first check and the daily one; none with "Updates" Off.
    first: Option<slint::Timer>,
    every: Option<slint::Timer>,
}

thread_local! {
    static UPDATER: RefCell<Option<Updater>> = const { RefCell::new(None) };
}

/// What [`at_start`] found, for [`start`].
pub(super) struct Started {
    policy: Policy,
    plan: stage::Plan,
}

/// Before anything else at start (the panel, the tray, the reader): when
/// "Install automatically" kept a newer setup and it checks out again, it is
/// started silently and this returns `None`; the caller must then exit at
/// once so the setup can replace Pulse, which it starts again afterwards. A
/// kept setup that fails a check is discarded and never run. `installed` is
/// the installed exe with no test hook set.
pub(super) fn at_start(installed: bool, mode: Updates) -> Option<Started> {
    let policy = update::current_policy(installed);
    let mut plan = stage::Plan::default();
    if matches!(policy, Policy::On { .. }) {
        let dir = stage::dir();
        let mut memory = Memory::load(&dir);
        let kept = stage::staged(&dir);
        plan = stage::plan(
            &mut memory,
            update::VERSION,
            kept.as_ref().map(|k| k.version.as_str()),
            mode == Updates::Auto,
        );
        if plan.failed_now
            && let Some(f) = &plan.failed
        {
            stage::log(&dir, &format!("failed at start {f}"));
        }
        if let Some(v) = &plan.updated {
            stage::log(&dir, &format!("updated to {v}"));
        }
        if plan.discard {
            if let Some(k) = &kept {
                stage::log(
                    &dir,
                    &format!("discarded the kept {}: not to be installed", k.version),
                );
            }
            discard(&dir);
        }
        if let Some(version) = plan.install.clone() {
            match stage::hold(&dir, update::VERSION, update::PUBLIC_KEY) {
                Ok(held) => {
                    let version = held.version.clone();
                    memory.attempted = Some(version.clone());
                    if memory.save(&dir).is_ok() {
                        stage::log(&dir, &format!("installing {version} at start"));
                        let restart = update::restart_args(std::env::args_os().skip(1));
                        match held.launch(Shown::Silent, &restart) {
                            Ok(()) => return None,
                            Err(e) => {
                                stage::log(&dir, &format!("failed at start {version}: {e}"));
                                memory.attempted = None;
                                memory.failed = Some(version.clone());
                                plan.failed = Some(version);
                                discard(&dir);
                            }
                        }
                    }
                }
                Err(e) => {
                    stage::log(&dir, &format!("discarded the kept {version}: {e}"));
                    discard(&dir);
                }
            }
            plan.install = None;
        }
        let _ = memory.save(&dir);
    }
    Some(Started { policy, plan })
}

/// Removes the kept setup, and keeps trying for a few seconds on a thread
/// of its own when a file is still held (the setup that just ran from it).
fn discard(dir: &std::path::Path) {
    if !stage::discard(dir) {
        stage::discard_in_background(dir.to_path_buf());
    }
}

/// Starts the checks for this copy, when it updates itself at all
/// (`update::policy`). Otherwise nothing runs: no timer, no thread, no
/// request, and Settings has no update row. The row's button reaches
/// [`clicked`] through the panel (`Host::update_clicked`).
pub(super) fn start(started: Started, mode: Updates, notices: bool) {
    let demo = demo_status();
    let feed = match (started.policy, &demo) {
        (Policy::On { feed }, _) => feed,
        // Pictures of a state in any build: no feed, nothing checked.
        (Policy::Off(_), Some(_)) => String::new(),
        (Policy::Off(_), None) => return,
    };
    let dir = stage::dir();
    let status = demo.clone().unwrap_or_else(|| match &started.plan.failed {
        Some(v) => Status::Failed {
            why: failed_at_start(v),
        },
        None => Status::Idle {
            off: mode == Updates::Off,
        },
    });
    if demo.is_none() {
        update::cleanup_in_background();
    }
    UPDATER.with(|u| {
        *u.borrow_mut() = Some(Updater {
            feed,
            dir,
            mode,
            notices,
            status,
            failed: started.plan.failed.clone(),
            at_once: update::install_at_once(),
            demo: demo.is_some(),
            first: None,
            every: None,
        });
    });
    if demo.is_some() {
        return;
    }
    schedule(true);
    if update::check_at_once() {
        slint::Timer::single_shot(FIRST_TEST_CHECK, clicked);
    }
    if let Some(version) = started.plan.updated {
        slint::Timer::single_shot(UPDATED_NOTICE_AFTER, move || {
            notify(&updated_notice(&version));
        });
    }
}

/// `PULSE_DEMO_UPDATE=<state>`: shows that state of the update row, to
/// picture it (docs/DEVELOPMENT.md, "Test switches").
fn demo_status() -> Option<Status> {
    let v = "0.99.0".to_owned();
    let status = match std::env::var("PULSE_DEMO_UPDATE").ok()?.trim() {
        "idle" => Status::Idle { off: false },
        "off" => Status::Idle { off: true },
        "checking" => Status::Checking,
        "uptodate" => Status::UpToDate {
            version: update::VERSION.into(),
        },
        "checkfailed" => Status::CheckFailed,
        "available" => Status::Available { version: v },
        "staging" => Status::Staging { version: v },
        "staged" => Status::Staged { version: v },
        "downloading" => Status::Downloading {
            version: v,
            percent: Some(45),
        },
        "failed" => Status::Failed {
            why: failed_at_start(&v),
        },
        _ => return None,
    };
    Some(status)
}

/// Starts or stops the timers for the current choice: none with Off; with
/// the others the first check after [`update::FIRST_CHECK`] (soon in a test
/// with a feed of its own), then once a day. `at_start`: the first check is
/// the start's; later (Off switched back on) it is one minute away too.
fn schedule(at_start: bool) {
    let off = with_updater(|u| u.mode == Updates::Off || u.demo).unwrap_or(true);
    if off {
        with_updater(|u| {
            u.first = None;
            u.every = None;
        });
        return;
    }
    if with_updater(|u| u.every.is_some()) == Some(true) {
        return;
    }
    let first = if at_start && std::env::var_os(update::FEED_ENV).is_some() {
        FIRST_TEST_CHECK
    } else {
        update::FIRST_CHECK
    };
    let every = slint::Timer::default();
    every.start(slint::TimerMode::Repeated, update::CHECK_EVERY, || {
        check(false);
    });
    let once = slint::Timer::default();
    once.start(slint::TimerMode::SingleShot, first, || check(false));
    with_updater(|u| {
        u.first = Some(once);
        u.every = Some(every);
    });
}

fn with_updater<T>(f: impl FnOnce(&mut Updater) -> T) -> Option<T> {
    UPDATER.with(|u| u.borrow_mut().as_mut().map(f))
}

fn log(line: &str) {
    if let Some(dir) = with_updater(|u| u.dir.clone()) {
        stage::log(&dir, line);
    }
}

/// Shows a notice when "Update notifications" is on, and logs it either way
/// it went (a notice can be hidden by Do Not Disturb or a full-screen game).
fn notify(text: &str) {
    if with_updater(|u| u.notices) != Some(true) {
        log(&format!("notice off: {text}"));
        return;
    }
    let sent = notice::show_info(text);
    log(&format!(
        "notice {}: {text}",
        if sent { "sent" } else { "refused" }
    ));
}

/// The settings changed: "Updates" starts or stops the checks, and
/// "Install automatically" keeps a version already known to be newer.
pub(super) fn settings_changed(mode: Updates, notices: bool) {
    let Some(changed) = with_updater(|u| {
        u.notices = notices;
        let changed = u.mode != mode;
        u.mode = mode;
        if let Status::Idle { off } = &mut u.status {
            *off = mode == Updates::Off;
        }
        changed && !u.demo
    }) else {
        return;
    };
    if !changed {
        return;
    }
    schedule(false);
    // Switched to Install automatically with a newer version on show: look
    // again now, which keeps it.
    let known =
        with_updater(|u| u.mode == Updates::Auto && matches!(u.status, Status::Available { .. }));
    if known == Some(true) {
        check(false);
    }
    refresh();
}

/// Keeps `status` and shows it in the panel when the panel is open; a hidden
/// panel gets it from [`sync`] as it opens. Like the readings, nothing in the
/// window changes while it is hidden: a changed property marks the hidden
/// window for a redraw that never comes, and the event loop then costs
/// processor time on every wake (measured in CI's "Update" workflow).
fn show(status: Status) {
    with_updater(|u| u.status = status);
    refresh();
}

fn refresh() {
    with_panel(|p| {
        if p.host.visible.get() {
            sync(p);
        }
    });
}

/// Puts the kept status into the panel; `Panel::show` calls it as the panel
/// opens.
pub(super) fn sync(panel: &Panel) {
    let Some(line) = with_updater(|u| crate::update_line::line(&u.status)) else {
        return;
    };
    panel.show_update(line);
}

/// Whether a check may start now: never during an install, a download or
/// another check.
fn idle(status: &Status) -> bool {
    !matches!(
        status,
        Status::Checking
            | Status::Staging { .. }
            | Status::Downloading { .. }
            | Status::Installing { .. }
            | Status::Restarting { .. }
    )
}

/// A check: `manual` for a click on Check now (the row says it is
/// checking, and says so when the feed cannot be read); the scheduled ones
/// change the row only when there is news.
fn check(manual: bool) {
    let Some(Some(feed)) = with_updater(|u| idle(&u.status).then(|| u.feed.clone())) else {
        return;
    };
    if manual {
        show(Status::Checking);
    }
    update::check_in_background(feed, move |result| {
        let _ = slint::invoke_from_event_loop(move || checked(result, manual));
    });
}

fn checked(result: Result<Option<n8_update::Release>, n8_update::Error>, manual: bool) {
    let busy = with_updater(|u| !idle(&u.status) && u.status != Status::Checking);
    if busy == Some(false) {
        match result {
            Ok(Some(release)) => found(release),
            // Up to date (or the release was taken back).
            Ok(None) => {
                log("up to date");
                show(Status::UpToDate {
                    version: update::VERSION.into(),
                });
            }
            Err(e) => {
                log(&format!("check failed: {e}"));
                if manual {
                    show(Status::CheckFailed);
                }
            }
        }
    }
    trim_if_hidden();
}

/// A newer release is out: kept for the next start ("Install
/// automatically", unless its automatic install failed before) or shown
/// (Ask me, Off, or that failed version).
fn found(release: n8_update::Release) {
    let version = release.version.to_string();
    log(&format!("available {version}"));
    let Some((mode, failed, kept)) = with_updater(|u| {
        (
            u.mode,
            u.failed.clone(),
            matches!(&u.status, Status::Staged { version: v } if *v == version),
        )
    }) else {
        return;
    };
    if kept {
        return;
    }
    if with_updater(|u| std::mem::take(&mut u.at_once)) == Some(true) {
        show(Status::Available { version });
        install();
        return;
    }
    if mode == Updates::Auto {
        if failed.as_deref() == Some(version.as_str()) {
            log(&format!(
                "not keeping {version}: its install at start failed before"
            ));
            if let Some(dir) = with_updater(|u| u.dir.clone()) {
                discard(&dir);
            }
            show(Status::Failed {
                why: failed_at_start(&version),
            });
        } else {
            keep(release);
        }
        return;
    }
    show(Status::Available { version });
}

/// Downloads and checks `release` in the background and keeps it for the
/// next start.
fn keep(release: n8_update::Release) {
    let Some(Some(dir)) = with_updater(|u| idle(&u.status).then(|| u.dir.clone())) else {
        return;
    };
    show(Status::Staging {
        version: release.version.to_string(),
    });
    update::stage_in_background(release, dir, |kept| {
        let _ = slint::invoke_from_event_loop(move || staged(kept));
    });
}

fn staged(result: Result<String, n8_update::Error>) {
    match result {
        Ok(version) => {
            log(&format!("staged {version}"));
            show(Status::Staged {
                version: version.clone(),
            });
            let dir = with_updater(|u| u.dir.clone());
            if let Some(dir) = dir {
                let mut memory = Memory::load(&dir);
                if memory.ready_noticed.as_deref() != Some(version.as_str()) {
                    memory.ready_noticed = Some(version.clone());
                    let _ = memory.save(&dir);
                    notify(&ready_notice(&version));
                }
            }
        }
        Err(e) => {
            log(&format!("not kept: {e}"));
            show(Status::Failed {
                why: update::reason(&e),
            });
        }
    }
    trim_if_hidden();
}

/// The check's or the download's buffers are freed: give the pages back
/// while hidden, as a hide does.
fn trim_if_hidden() {
    with_panel(|p| {
        if p.host.trim && !p.host.visible.get() {
            win::trim_working_set();
        }
    });
}

/// The update row's button: Check now, Install, Install now, Try again.
pub(super) fn clicked() {
    let Some(status) = with_updater(|u| u.status.clone()) else {
        return;
    };
    match status {
        Status::Idle { .. } | Status::UpToDate { .. } | Status::CheckFailed => check(true),
        Status::Staged { version } => install_kept(version),
        Status::Available { .. } | Status::Failed { .. } => install(),
        _ => {}
    }
}

/// Install now on a kept setup: checked once more and started with a
/// progress bar (a click, so a window is expected); Pulse closes.
fn install_kept(version: String) {
    let Some(dir) = with_updater(|u| u.dir.clone()) else {
        return;
    };
    match stage::hold(&dir, update::VERSION, update::PUBLIC_KEY) {
        Ok(held) => {
            // What is started, which is what the next start compares with.
            let version = held.version.clone();
            let mut memory = Memory::load(&dir);
            memory.attempted = Some(version.clone());
            let _ = memory.save(&dir);
            log(&format!("installing {version} on a click"));
            show(Status::Installing {
                version: version.clone(),
            });
            let restart = update::restart_args(std::env::args_os().skip(1));
            match held.launch(Shown::Progress, &restart) {
                Ok(()) => installing(Status::Restarting { version }),
                Err(e) => {
                    memory.attempted = None;
                    let _ = memory.save(&dir);
                    log(&format!("could not start {version}: {e}"));
                    show(Status::Failed {
                        why: update::reason(&e),
                    });
                }
            }
        }
        // Changed or gone since it was kept: fetch it again, as a click on
        // Install does.
        Err(e) => {
            log(&format!("discarded the kept {version}: {e}"));
            discard(&dir);
            install();
        }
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
