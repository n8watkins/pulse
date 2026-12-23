//! An update kept ready for the next start (docs/RELEASING.md, "Updates").
//!
//! With "Install automatically" a newer version is downloaded and its
//! signature checked in the background, then kept in Pulse's own folder
//! ([`dir`]) until Pulse starts again. At that start, before the panel does
//! anything else, the kept setup is checked once more, held so no other
//! program can change it, and started silently (`/S /UPDATE /R /ARGS`).
//! Pulse never installs while it runs, so nothing takes the focus.
//!
//! What the updater remembers between starts ([`Memory`]) sits in the same
//! folder: the version handed to its setup at the last start (still there at
//! the next start means that setup ran, or did not), a version whose
//! automatic install failed (never installed automatically again), the
//! version whose "ready" notice was shown, and the version Pulse last ran as
//! (for the "updated" notice).

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use n8_update::{Error, Release, SignedVersion};

use super::{MAX_SETUP_BYTES, fetch_verified};

/// The kept setup's details, written last, so a half-written setup is never
/// taken for a staged one.
const STAGED_FILE: &str = "staged.txt";
const MEMORY_FILE: &str = "state.txt";
/// What the updater did, a line each (a notice can be hidden by Do Not
/// Disturb or a full-screen game, and a start-time install has no window).
pub const LOG_FILE: &str = "update.log";
/// The log is cut to its newer half beyond this.
const LOG_MAX: u64 = 64 * 1024;

/// `FILE_SHARE_READ`: while Pulse holds the kept setup, other programs may
/// read and start it, never write, rename or delete it.
#[cfg(windows)]
const SHARE_READ: u32 = 0x1;

/// The updater's folder: `%LOCALAPPDATA%\Pulse\update`, or
/// `<PULSE_SETTINGS_DIR>\update` in a test run. Not the temp folder, whose
/// download folders are removed after a day (`cleanup_stale`), and not
/// `%APPDATA%`, which can roam to other PCs.
pub fn dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(d) = var("PULSE_SETTINGS_DIR") {
        return PathBuf::from(d).join("update");
    }
    if let Some(local) = var("LOCALAPPDATA") {
        return PathBuf::from(local).join("Pulse").join("update");
    }
    pulse_platform::settings_path()
        .parent()
        .map_or_else(|| PathBuf::from("update"), |p| p.join("update"))
}

fn setup_name(version: &str) -> String {
    format!("Pulse-{version}-setup.exe")
}

/// A setup kept for the next start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub version: String,
    pub setup: PathBuf,
    pub signature: String,
}

/// The setup kept in `dir`, if any.
pub fn staged(dir: &Path) -> Option<Staged> {
    let text = std::fs::read_to_string(dir.join(STAGED_FILE)).ok()?;
    let field = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let version = field("version")?;
    let signature = field("signature")?;
    let setup = dir.join(setup_name(&version));
    Some(Staged {
        version,
        setup,
        signature,
    })
}

/// Removes the kept setup (the memory and the log stay); false when a file
/// is left (a setup still running from it, or a scanner holding it).
pub fn discard(dir: &Path) -> bool {
    let _ = std::fs::remove_file(dir.join(STAGED_FILE));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return true;
    };
    let mut all = true;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("Pulse-")
            && (name.ends_with("-setup.exe") || name.ends_with(".part"))
            && std::fs::remove_file(entry.path()).is_err()
        {
            all = false;
        }
    }
    all
}

/// [`discard`] until it works, for up to about 20 s, on a thread of its own
/// that ends then: right after an install the setup that ran from the
/// folder may still be closing.
pub fn discard_in_background(dir: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("pulse-update-discard".into())
        .spawn(move || {
            for _ in 0..40 {
                if discard(&dir) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
}

/// Downloads `release`'s setup, checks its signature against `public_key`
/// and that it installs a version newer than `current`, and keeps it in
/// `dir` for the next start, in place of anything kept before. Nothing is
/// started. Runs on a thread of its own (the download, and the removal of
/// its temporary folder, can take a while).
pub fn stage(
    release: &Release,
    current: &str,
    public_key: &str,
    limits: &n8_update::Limits,
    dir: &Path,
) -> Result<String, Error> {
    let version = release.version.to_string();
    // The same checks as a click's install: signature, signed version, a
    // Windows program, newer than this one.
    let installer = fetch_verified(release, current, public_key, limits, Vec::new(), |_| {})?;
    std::fs::create_dir_all(dir)?;
    discard(dir);
    let name = setup_name(&version);
    let part = dir.join(format!("{name}.part"));
    // Read while the download is still held (no other program can change
    // it), then checked once more at the next start anyway.
    std::fs::copy(installer.path(), &part)?;
    drop(installer);
    std::fs::rename(&part, dir.join(&name))?;
    write_atomic(
        &dir.join(STAGED_FILE),
        &format!("version={version}\nsignature={}\n", release.signature),
    )?;
    Ok(version)
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// A kept setup that checked out, held read-only (no other program may
/// write, rename or delete it) until it has started.
#[derive(Debug)]
pub struct Held {
    _file: File,
    pub path: PathBuf,
    pub version: String,
}

/// Opens the setup kept in `dir`, holds it, and checks the held bytes: the
/// signature against `public_key` for the version it was kept as, a Windows
/// program, newer than `current`. A setup that fails any check must be
/// discarded and never started.
pub fn hold(dir: &Path, current: &str, public_key: &str) -> Result<Held, Error> {
    let kept = staged(dir).ok_or_else(|| {
        Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no setup is kept",
        ))
    })?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, SHARE_READ);
    let mut file = options.open(&kept.setup)?;
    if file.metadata()?.len() > MAX_SETUP_BYTES {
        return Err(Error::TooLarge {
            limit: MAX_SETUP_BYTES,
        });
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    n8_update::verify(
        &bytes,
        &kept.signature,
        public_key,
        &kept.version,
        SignedVersion::Required,
    )?;
    if !bytes.starts_with(b"MZ") {
        return Err(Error::NotAnInstaller);
    }
    let offered = n8_update::parse_version(&kept.version)?;
    let running = n8_update::parse_version(current)?;
    if !n8_update::is_newer(&offered, &running) {
        return Err(Error::NotNewer {
            offered: offered.to_string(),
            current: running.to_string(),
        });
    }
    Ok(Held {
        _file: file,
        path: kept.setup,
        version: kept.version,
    })
}

/// How the setup shows itself: `/S` (no window at all, the install at
/// start) or `/P` (a progress bar, after a click on Install now).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Silent,
    Progress,
}

/// The setup's command line: the mode, `/UPDATE`, and `/R /ARGS` with this
/// launch's arguments, quoted as `n8-update` quotes them.
pub fn parameters(shown: Shown, restart: &[OsString]) -> Vec<u16> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let mut parts = vec![
        wide(match shown {
            Shown::Silent => "/S",
            Shown::Progress => "/P",
        }),
        wide("/UPDATE"),
        wide("/R"),
        wide("/ARGS"),
    ];
    parts.extend(
        restart
            .iter()
            .map(|a| n8_update::escape_nsis_arg(&os_wide(a))),
    );
    parts.join(&(' ' as u16))
}

#[cfg(windows)]
fn os_wide(s: &OsString) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().collect()
}

#[cfg(not(windows))]
fn os_wide(s: &OsString) -> Vec<u16> {
    s.to_string_lossy().encode_utf16().collect()
}

impl Held {
    /// Starts the held setup and returns at once; Pulse must then exit so
    /// the setup can replace it. Started while the file is still held, so
    /// the bytes just checked are the bytes Windows runs. Pulse's own rights
    /// (the setup is per-user and never asks for administrator rights).
    pub fn launch(self, shown: Shown, restart: &[OsString]) -> Result<(), Error> {
        let parameters = parameters(shown, restart);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            use std::os::windows::process::CommandExt;
            std::process::Command::new(&self.path)
                .raw_arg(OsString::from_wide(&parameters))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map(drop)
                .map_err(|e| Error::Launch(e.to_string()))
        }
        #[cfg(not(windows))]
        {
            let _ = parameters;
            Err(Error::Unsupported)
        }
    }
}

// ---- what the updater remembers between starts ------------------------------

/// What the updater remembers between starts (`state.txt`, one `key=value`
/// a line).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memory {
    /// The version this copy last started as.
    pub last_run: Option<String>,
    /// The version handed to its setup at a start. Still set at the next
    /// start: that start tells whether it was installed.
    pub attempted: Option<String>,
    /// A version whose automatic install failed: never installed
    /// automatically again, only by a click.
    pub failed: Option<String>,
    /// The version whose "ready" notice was shown.
    pub ready_noticed: Option<String>,
}

impl Memory {
    const KEYS: [&'static str; 4] = ["last_run", "attempted", "failed", "ready_noticed"];

    fn slot(&mut self, key: &str) -> Option<&mut Option<String>> {
        match key {
            "last_run" => Some(&mut self.last_run),
            "attempted" => Some(&mut self.attempted),
            "failed" => Some(&mut self.failed),
            "ready_noticed" => Some(&mut self.ready_noticed),
            _ => None,
        }
    }

    pub fn load(dir: &Path) -> Memory {
        let mut m = Memory::default();
        let Ok(text) = std::fs::read_to_string(dir.join(MEMORY_FILE)) else {
            return m;
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            if let Some(slot) = m.slot(k.trim())
                && !v.is_empty()
            {
                *slot = Some(v.to_owned());
            }
        }
        m
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut copy = self.clone();
        let mut text = String::new();
        for k in Self::KEYS {
            if let Some(Some(v)) = copy.slot(k).map(Option::take) {
                text.push_str(&format!("{k}={v}\n"));
            }
        }
        write_atomic(&dir.join(MEMORY_FILE), &text)
    }
}

/// What a start does about updates, decided before the panel exists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Install this kept version now (after it checks out again).
    pub install: Option<String>,
    /// Remove the kept setup: installed already, not newer, failed before,
    /// or not "Install automatically".
    pub discard: bool,
    /// This is the first start of a newer version: "Pulse updated to ...".
    pub updated: Option<String>,
    /// A version whose automatic install failed (now or at an earlier
    /// start) and is still newer: Settings says so, with Try again.
    pub failed: Option<String>,
    /// This start found that failure: the setup handed over at the last
    /// start did not install.
    pub failed_now: bool,
}

fn newer(a: &str, b: &str) -> bool {
    match (n8_update::parse_version(a), n8_update::parse_version(b)) {
        (Ok(a), Ok(b)) => n8_update::is_newer(&a, &b),
        _ => false,
    }
}

/// Decides a start: `current` is this copy's version, `kept` the version of
/// the kept setup, `auto` whether "Install automatically" is chosen.
/// Updates `memory` (the caller saves it).
pub fn plan(memory: &mut Memory, current: &str, kept: Option<&str>, auto: bool) -> Plan {
    let mut plan = Plan::default();
    // The last start handed a setup over: this start tells how it went.
    if let Some(v) = memory.attempted.take()
        && newer(&v, current)
    {
        memory.failed = Some(v);
        plan.failed_now = true;
    }
    if memory
        .last_run
        .as_deref()
        .is_some_and(|prev| newer(current, prev))
    {
        plan.updated = Some(current.to_owned());
    }
    memory.last_run = Some(current.to_owned());
    // A failed version that is in now (or older) is forgotten.
    if memory.failed.as_deref().is_some_and(|f| !newer(f, current)) {
        memory.failed = None;
    }
    plan.failed.clone_from(&memory.failed);
    if let Some(v) = kept {
        if auto && newer(v, current) && memory.failed.as_deref() != Some(v) {
            plan.install = Some(v.to_owned());
        } else {
            plan.discard = true;
        }
    }
    plan
}

/// Appends `line` to the updater's log in `dir`, keeping it small.
pub fn log(dir: &Path, line: &str) {
    let path = dir.join(LOG_FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX)
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        let keep = text.len() / 2;
        let cut = text[keep..].find('\n').map_or(keep, |i| keep + i + 1);
        let _ = std::fs::write(&path, &text[cut..]);
    }
    let _ = std::fs::create_dir_all(dir);
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{secs} {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pulse-stage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn mem(last: Option<&str>, attempted: Option<&str>, failed: Option<&str>) -> Memory {
        Memory {
            last_run: last.map(Into::into),
            attempted: attempted.map(Into::into),
            failed: failed.map(Into::into),
            ready_noticed: None,
        }
    }

    #[test]
    fn a_kept_newer_version_installs_at_the_next_start_only_with_install_automatically() {
        let mut m = mem(Some("0.10.0"), None, None);
        let p = plan(&mut m, "0.10.0", Some("0.11.0"), true);
        assert_eq!(p.install.as_deref(), Some("0.11.0"));
        assert!(!p.discard);
        // Ask me or Off: nothing installs at start; the kept file goes.
        let p = plan(&mut m, "0.10.0", Some("0.11.0"), false);
        assert_eq!((p.install, p.discard), (None, true));
        // Not newer (it is in already): it goes.
        let p = plan(&mut m, "0.11.0", Some("0.11.0"), true);
        assert_eq!((p.install, p.discard), (None, true));
    }

    #[test]
    fn the_first_start_of_a_newer_version_says_so_once() {
        let mut m = mem(Some("0.10.0"), Some("0.11.0"), None);
        let p = plan(&mut m, "0.11.0", Some("0.11.0"), true);
        assert_eq!(p.updated.as_deref(), Some("0.11.0"));
        assert_eq!(p.failed, None);
        assert!(p.discard, "the setup that ran is removed");
        assert_eq!(m, mem(Some("0.11.0"), None, None));
        let p = plan(&mut m, "0.11.0", None, true);
        assert_eq!(p.updated, None, "only the first start");
        // A fresh install has no earlier version: no notice.
        let mut fresh = Memory::default();
        assert_eq!(plan(&mut fresh, "0.10.0", None, true).updated, None);
    }

    #[test]
    fn a_failed_automatic_install_is_never_tried_again_by_itself() {
        // The setup ran at the last start, and Pulse is still the old one.
        let mut m = mem(Some("0.10.0"), Some("0.11.0"), None);
        let p = plan(&mut m, "0.10.0", Some("0.11.0"), true);
        assert_eq!(p.failed.as_deref(), Some("0.11.0"));
        assert!(p.failed_now);
        assert_eq!((p.install, p.discard), (None, true));
        assert_eq!(m.failed.as_deref(), Some("0.11.0"));
        assert_eq!(m.attempted, None);
        // Every later start: still not installed, still said.
        for _ in 0..3 {
            let p = plan(&mut m, "0.10.0", Some("0.11.0"), true);
            assert_eq!(p.install, None);
            assert_eq!(p.failed.as_deref(), Some("0.11.0"));
            assert!(!p.failed_now);
        }
        // A newer version than the failed one installs as usual.
        let p = plan(&mut m, "0.10.0", Some("0.12.0"), true);
        assert_eq!(p.install.as_deref(), Some("0.12.0"));
        // Once a click has put it in, it is forgotten.
        let p = plan(&mut m, "0.11.0", None, true);
        assert_eq!(p.failed, None);
        assert_eq!(m.failed, None);
    }

    #[test]
    fn memory_round_trips_and_ignores_junk() {
        let dir = temp("memory");
        assert_eq!(Memory::load(&dir), Memory::default());
        let m = Memory {
            last_run: Some("0.10.0".into()),
            attempted: None,
            failed: Some("0.11.0".into()),
            ready_noticed: Some("0.11.0".into()),
        };
        m.save(&dir).unwrap();
        assert_eq!(Memory::load(&dir), m);
        std::fs::write(
            dir.join(MEMORY_FILE),
            "junk\nfailed=\nnope=1\nlast_run= 0.9.0 \n",
        )
        .unwrap();
        assert_eq!(Memory::load(&dir), mem(Some("0.9.0"), None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_install_at_start_is_silent_and_restarts_with_this_launchs_arguments() {
        let args: Vec<OsString> = vec!["--from-sign-in".into(), "two words".into()];
        assert_eq!(
            String::from_utf16_lossy(&parameters(Shown::Silent, &args)),
            "/S /UPDATE /R /ARGS --from-sign-in \"two words\""
        );
        assert_eq!(
            String::from_utf16_lossy(&parameters(Shown::Progress, &[])),
            "/P /UPDATE /R /ARGS"
        );
    }

    #[test]
    fn the_log_stays_small() {
        let dir = temp("log");
        let long = "x".repeat(1000);
        for _ in 0..200 {
            log(&dir, &long);
        }
        let len = std::fs::metadata(dir.join(LOG_FILE)).unwrap().len();
        assert!(len <= LOG_MAX + 2048, "{len}");
        let text = std::fs::read_to_string(dir.join(LOG_FILE)).unwrap();
        assert!(text.lines().all(|l| l.ends_with(&long)), "whole lines only");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
