//! Updating Pulse in place, the way Traybay does (`native/src/update.rs` in
//! n8watkins/traybay): the release feed on GitHub, the NSIS setup it names,
//! its minisign signature checked against the key built in, then the setup
//! started with `/P /UPDATE /R /ARGS <this launch's arguments>` and Pulse
//! closed so the setup can replace it. The mechanism is `n8-update`
//! (n8watkins/native-kit); this module is Pulse's policy: which feed, which
//! key, when, and what the panel says.
//!
//! - **When:** [`FIRST_CHECK`] after start, then every [`CHECK_EVERY`], each
//!   check a short-lived thread that reads a feed of a few hundred bytes;
//!   never with "Updates" Off (Check now still looks once).
//! - **What then** (the "Updates" setting): Install automatically downloads
//!   and checks a newer version in the background and keeps it ([`stage`])
//!   for the next start, which installs it silently before the panel does
//!   anything else; Pulse never installs while it runs. Ask me shows it in
//!   Settings and installs it on a click. A failed automatic install is never
//!   tried again by itself.
//! - **Who:** only the installed copy (`Pulse.exe`, no test hook set) checks
//!   and installs, and only when a public key is built in ([`policy`]). Any
//!   other copy (a development build, a test run, a measuring run) does
//!   nothing unless a test names a feed of its own with [`FEED_ENV`]: it must
//!   never run a real signed setup over the real install.
//! - **Test builds** (the `test-updates` feature) trust a throwaway key given
//!   at compile time, accept a feed on this computer over plain HTTP, and
//!   read the test switches `--install-update` (install as soon as a check
//!   finds a newer version, as a click would) and `--check-now` (Check now,
//!   as a click would, 2 s after start). A test build may also be built as
//!   another version (`PULSE_TEST_VERSION` at compile time), so CI can
//!   install a really newer copy over an older one.
#![forbid(unsafe_code)]

pub mod stage;

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use n8_update::{Error, InstallMode, Installer, Limits, Release, SignedVersion, Trust};

/// This build's version, as the feed's is compared with it.
#[cfg(not(feature = "test-updates"))]
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(feature = "test-updates")]
pub const VERSION: &str = match option_env!("PULSE_TEST_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// The feed every installed copy reads: the newest published release's
/// `pulse-windows.json` (docs/RELEASING.md, "Release").
pub const FEED_URL: &str =
    "https://github.com/n8watkins/pulse/releases/latest/download/pulse-windows.json";

/// A test names its own feed here; see [`policy`].
pub const FEED_ENV: &str = "PULSE_UPDATE_FEED";

/// Pulse's updater key: the public half of the key that signs every release
/// (docs/RELEASING.md, "Updates"), as `tauri signer generate` writes it (base64 of
/// minisign's public key file). Every installed copy trusts only this key,
/// so once a release with it is out it must never change.
///
/// Empty until the key is made: then updates are off in every build (see
/// [`policy`]) and `scripts/build-installer.ps1` refuses to build a release
/// setup, so no release can ship without it.
#[cfg_attr(
    feature = "test-updates",
    allow(dead_code, reason = "a test build trusts its throwaway key instead")
)]
pub const PULSE_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDA2QzdDOUY3NTZDNEUzRUUKUldUdTQ4Ulc5OG5IQmwwM1dXVk15TERNdGlPSTVEaFFkVVVnYlk4ejIzcHNOV1REaXdLa3RuRXcK";

/// The key this build trusts: Pulse's, or in a test build the throwaway key
/// CI made for it, fixed at compile time.
#[cfg(not(feature = "test-updates"))]
pub const PUBLIC_KEY: &str = PULSE_KEY;
#[cfg(feature = "test-updates")]
pub const PUBLIC_KEY: &str = env!(
    "PULSE_TEST_UPDATE_PUBKEY",
    "the test-updates feature needs PULSE_TEST_UPDATE_PUBKEY (a throwaway public key) at compile time"
);

/// In every build without a key, and in no other: `build-installer.ps1`
/// looks for it and refuses to build a release setup from such an exe.
pub const NO_KEY_MARKER: &str = "pulse-update: no updater key compiled in";

/// The first check, a minute after start (the panel, the reader and
/// whatever else starts at sign-in come first).
pub const FIRST_CHECK: Duration = Duration::from_secs(60);
/// Then a check once a day.
pub const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// The setup is a few MB; anything near this is not Pulse.
pub(crate) const MAX_SETUP_BYTES: u64 = 64 * 1024 * 1024;
/// Download folders older than this were left by a run that exited
/// mid-download or by a setup that has long finished.
pub const STALE_DOWNLOADS: Duration = Duration::from_secs(24 * 60 * 60);

/// The test switch that installs at once (test builds only).
pub const INSTALL_SWITCH: &str = "--install-update";
/// The test switch that clicks Check now (test builds only).
pub const CHECK_SWITCH: &str = "--check-now";
/// The arguments that never go to the copy the setup starts again: the
/// installer's quit request and the test switches that would act again.
const NOT_RESTARTED: &[&str] = &["--quit", INSTALL_SWITCH, CHECK_SWITCH];

/// Why a copy does not update itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    /// No public key is built in ([`PULSE_KEY`] is empty).
    NoKey,
    /// Not the installed copy, or a test hook is set, and no test feed.
    NotInstalled,
}

/// Whether and where this copy looks for updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Policy {
    Off(Off),
    On { feed: String },
}

/// The policy for a copy: `installed` is the installed exe with no test hook
/// set (the same rule as "Start with Windows", `autostart::auto_sync_allowed`),
/// `test_feed` the feed a test names ([`FEED_ENV`]), `key` the key built in.
/// Without a key nothing is ever checked or installed, test feed or not.
pub fn policy(installed: bool, test_feed: Option<String>, key: &str) -> Policy {
    if key.trim().is_empty() {
        return Policy::Off(Off::NoKey);
    }
    match test_feed {
        Some(feed) => Policy::On { feed },
        None if installed => Policy::On {
            feed: FEED_URL.to_string(),
        },
        None => Policy::Off(Off::NotInstalled),
    }
}

/// [`policy`] for this process.
pub fn current_policy(installed: bool) -> Policy {
    // Decided at compile time, so the marker is in the exe exactly when the
    // key is not (CI's "Update" workflow checks both ways).
    if !KEY_BUILT_IN {
        std::hint::black_box(NO_KEY_MARKER);
        return Policy::Off(Off::NoKey);
    }
    policy(installed, feed_override(), PUBLIC_KEY)
}

/// Whether this build has a key (see [`PULSE_KEY`]).
const KEY_BUILT_IN: bool = !PUBLIC_KEY.trim_ascii().is_empty();

/// The feed a test names ([`FEED_ENV`]).
fn feed_override() -> Option<String> {
    std::env::var(FEED_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Whether this launch asked to install at once (`--install-update`, test
/// builds only; other builds never read it).
pub fn install_at_once() -> bool {
    cfg!(feature = "test-updates") && std::env::args_os().any(|a| a == INSTALL_SWITCH)
}

/// Whether this launch asked to click Check now (`--check-now`, test builds
/// only; other builds never read it).
pub fn check_at_once() -> bool {
    cfg!(feature = "test-updates") && std::env::args_os().any(|a| a == CHECK_SWITCH)
}

/// The rules every request follows.
pub fn limits() -> Limits {
    Limits {
        max_bytes: MAX_SETUP_BYTES,
        user_agent: format!("pulse/{VERSION}"),
        ..Limits::default()
    }
}

/// What an update must prove: a signature by `public_key` that names the
/// version the feed announces (`tauri signer sign --app-version`), so an
/// older signed setup can never be offered as a newer version.
pub fn trust(public_key: &str) -> Trust<'_> {
    Trust {
        public_key,
        signed_version: SignedVersion::Required,
        file_prefix: None,
    }
}

/// This launch's arguments for the copy the setup starts again, without
/// [`NOT_RESTARTED`].
pub fn restart_args(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    args.into_iter()
        .filter(|a| !NOT_RESTARTED.iter().any(|n| a == n))
        .collect()
}

/// The newer release `feed` names for this computer, if any.
pub fn check(feed: &str, current: &str, limits: &Limits) -> Result<Option<Release>, Error> {
    let target = n8_update::target().ok_or(Error::Unsupported)?;
    n8_update::check(feed, current, target, limits)
}

/// Downloads `release`'s setup, checks its signature against `public_key`
/// and that it installs a version newer than `current`, and returns it ready
/// to start in passive mode (a progress bar, no questions), restarted with
/// `restart`. `progress` hears the percentage whenever it changes (`None`
/// while the size is unknown).
pub fn fetch_verified(
    release: &Release,
    current: &str,
    public_key: &str,
    limits: &Limits,
    restart: Vec<OsString>,
    mut progress: impl FnMut(Option<u8>),
) -> Result<Installer, Error> {
    let name = format!("Pulse-{}-setup.exe", release.version);
    let mut shown = None;
    let file = n8_update::download(&release.url, limits, &name, |p| {
        let percent = percent(p.downloaded, p.total);
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    })?;
    let verified = file.verify(release, &trust(public_key))?;
    Ok(Installer::nsis(verified, InstallMode::Passive, current)?.restart_with(restart))
}

/// Whole percent of `total`, when the size is known.
pub fn percent(done: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|t| *t > 0)?;
    Some((done.min(total).saturating_mul(100) / total) as u8)
}

// ---- what the panel says ------------------------------------------------------

pub use crate::update_line::Status;

/// Why nothing was installed, for the panel.
pub fn reason(error: &Error) -> String {
    match error {
        Error::BadSignature(_)
        | Error::InvalidSignatureFormat(_)
        | Error::MissingSignedVersion
        | Error::SignedVersionMismatch { .. }
        | Error::WrongFile { .. } => {
            "The download is not signed with Pulse's key, so nothing was installed.".into()
        }
        Error::NotAnInstaller => {
            "The download is not a Pulse setup, so nothing was installed.".into()
        }
        Error::Http(_)
        | Error::Stalled { .. }
        | Error::Incomplete { .. }
        | Error::TooLarge { .. }
        | Error::InsecureUrl(_) => {
            "The download did not finish. Check the connection and try again.".into()
        }
        Error::Launch(_) | Error::Unsupported => "The setup could not start.".into(),
        other => {
            let text = other.to_string();
            let mut chars = text.chars();
            match chars.next() {
                Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
                None => "The update could not be installed.".into(),
            }
        }
    }
}

// ---- checking and installing ------------------------------------------------------

/// Checks `feed` on a thread of its own, which ends with the check, and
/// hands the outcome to `done` on that thread.
pub fn check_in_background(
    feed: String,
    done: impl FnOnce(Result<Option<Release>, Error>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("pulse-update-check".into())
        .spawn(move || done(check(&feed, VERSION, &limits())));
}

/// Keeps `release` in `dir` for the next start ([`stage::stage`]) on a thread
/// of its own, which ends with it, and hands the outcome (the version kept)
/// to `done` on that thread.
pub fn stage_in_background(
    release: Release,
    dir: std::path::PathBuf,
    done: impl FnOnce(Result<String, Error>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("pulse-update-stage".into())
        .spawn(move || done(stage::stage(&release, VERSION, PUBLIC_KEY, &limits(), &dir)));
}

/// One install at a time.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// Clears [`INSTALLING`] however the install ends.
struct Busy;

impl Drop for Busy {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// On a thread of its own: reads `feed`, downloads the newer setup it names,
/// verifies it against `public_key` and starts it, reporting each step to
/// `report` (on that thread). The last report is [`Status::Restarting`]
/// once the setup runs (the caller must then exit at once),
/// [`Status::Failed`] when nothing was installed, or [`Status::None`] when
/// the feed no longer names a newer version. `start` starts the verified
/// setup ([`start_setup`] outside tests). Returns false, doing nothing, while
/// another install runs.
pub fn install_in_background(
    feed: String,
    public_key: String,
    restart: Vec<OsString>,
    start: impl FnOnce(Installer) -> Result<(), Error> + Send + 'static,
    report: impl Fn(Status) + Send + 'static,
) -> bool {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return false;
    }
    let spawned = std::thread::Builder::new()
        .name("pulse-updater".into())
        .spawn(move || {
            let _busy = Busy;
            report(install(&feed, &public_key, restart, start, &report));
        });
    if spawned.is_err() {
        INSTALLING.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

/// The install's steps, in order; returns the last status.
fn install(
    feed: &str,
    public_key: &str,
    restart: Vec<OsString>,
    start: impl FnOnce(Installer) -> Result<(), Error>,
    report: &impl Fn(Status),
) -> Status {
    let limits = limits();
    let release = match check(feed, VERSION, &limits) {
        Ok(Some(release)) => release,
        Ok(None) => return Status::None,
        Err(e) => return Status::Failed { why: reason(&e) },
    };
    let version = release.version.to_string();
    report(Status::Downloading {
        version: version.clone(),
        percent: None,
    });
    let installer =
        match fetch_verified(&release, VERSION, public_key, &limits, restart, |percent| {
            report(Status::Downloading {
                version: version.clone(),
                percent,
            })
        }) {
            Ok(installer) => installer,
            Err(e) => return Status::Failed { why: reason(&e) },
        };
    report(Status::Installing {
        version: version.clone(),
    });
    match start(installer) {
        Ok(()) => Status::Restarting { version },
        Err(e) => Status::Failed { why: reason(&e) },
    }
}

/// Starts the setup (its signature is checked once more first); on success
/// Pulse must exit at once so the setup can replace it.
pub fn start_setup(installer: Installer) -> Result<(), Error> {
    installer.launch().map(|_| ())
}

/// Removes download folders an earlier run left, on a thread of its own.
pub fn cleanup_in_background() {
    let _ = std::thread::Builder::new()
        .name("pulse-update-cleanup".into())
        .spawn(|| {
            n8_update::cleanup_stale(STALE_DOWNLOADS);
        });
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    /// A throwaway key pair in Tauri's form (the public key as base64 of
    /// minisign's public key file), as `tauri signer generate` makes one.
    struct Key {
        public: String,
        pair: minisign::KeyPair,
    }

    impl Key {
        fn new() -> Key {
            let pair =
                minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
                    .unwrap();
            let public = STANDARD.encode(pair.pk.to_box().unwrap().to_string().as_bytes());
            Key { public, pair }
        }

        /// What `tauri signer sign --app-version <version>` writes (without a
        /// version when `version` is `None`).
        fn sign(&self, data: &[u8], version: Option<&str>) -> String {
            let mut comment = "timestamp:1796000000\tfile:Pulse-setup.exe".to_string();
            if let Some(version) = version {
                comment.push_str(&format!("\tversion:{version}"));
            }
            let signature = minisign::sign(
                Some(&self.pair.pk),
                &self.pair.sk,
                data,
                Some(&comment),
                Some("signature from tauri secret key"),
            )
            .unwrap();
            STANDARD.encode(signature.to_string().as_bytes())
        }
    }

    /// A setup: Windows programs start with MZ.
    fn setup_bytes() -> Vec<u8> {
        let mut bytes = b"MZ".to_vec();
        bytes.extend((0..4096u32).map(|i| (i % 251) as u8));
        bytes
    }

    /// Serves `feed` at `/pulse-windows.json` and `setup` at `/setup.exe` on
    /// 127.0.0.1; returns the server's address.
    fn serve_raw(feed: impl Fn(&str) -> Vec<u8> + Send + 'static, setup: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let feed = feed(&base);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                if reader.read_line(&mut request).is_err() {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if line == "\r\n" => break,
                        Ok(_) => {}
                    }
                }
                let body = match request.split(' ').nth(1) {
                    Some("/pulse-windows.json") => Some(&feed),
                    Some("/setup.exe") => Some(&setup),
                    _ => None,
                };
                let _ = match body {
                    Some(body) => stream
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .and_then(|()| stream.write_all(body)),
                    None => stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    ),
                };
            }
        });
        format!("{base}/pulse-windows.json")
    }

    /// A feed in the release's form (docs/RELEASING.md, "Release"), naming `/setup.exe`
    /// on this server for every target this test may run on.
    fn serve(version: &str, signature: &str, setup: Vec<u8>) -> String {
        let (version, signature) = (version.to_string(), signature.to_string());
        serve_raw(
            move |base| {
                let platforms: Vec<String> = [
                    "windows-x86_64",
                    "linux-x86_64",
                    "linux-aarch64",
                    "darwin-aarch64",
                    "darwin-x86_64",
                ]
                .iter()
                .map(|t| format!(r#""{t}":{{"url":"{base}/setup.exe","signature":"{signature}"}}"#))
                .collect();
                format!(
                    r#"{{"version":"{version}","notes":"Test.","pub_date":"2026-12-08T00:00:00Z","platforms":{{{}}}}}"#,
                    platforms.join(",")
                )
                .into_bytes()
            },
            setup,
        )
    }

    /// A version newer than this build's.
    fn newer() -> String {
        let mut v = n8_update::parse_version(VERSION).unwrap();
        v.minor += 1;
        v.patch = 0;
        v.to_string()
    }

    /// Checks, downloads and verifies from `feed` as a click does.
    fn prepare(feed: &str, key: &str) -> Result<Option<Installer>, Error> {
        let limits = limits();
        match check(feed, VERSION, &limits)? {
            Some(release) => fetch_verified(
                &release,
                VERSION,
                key,
                &limits,
                vec!["--from-sign-in".into()],
                |_| {},
            )
            .map(Some),
            None => Ok(None),
        }
    }

    #[test]
    fn a_newer_version_is_downloaded_verified_and_started_passively_with_this_launchs_arguments() {
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(&version, &key.sign(&setup, Some(&version)), setup.clone());
        let found = check(&feed, VERSION, &limits()).unwrap().unwrap();
        assert_eq!(found.version.to_string(), version);
        let installer = prepare(&feed, &key.public)
            .unwrap()
            .expect("a newer version");
        assert_eq!(installer.parameters(), "/P /UPDATE /R /ARGS --from-sign-in");
        assert_eq!(std::fs::read(installer.path()).unwrap(), setup);
        let name = installer.path().file_name().unwrap().to_string_lossy();
        assert_eq!(name, format!("Pulse-{version}-setup.exe"));
        // Starting a setup is Windows' alone; elsewhere it is refused and the
        // download removed.
        if !cfg!(windows) {
            let folder = installer.path().parent().unwrap().to_path_buf();
            assert!(matches!(start_setup(installer), Err(Error::Unsupported)));
            assert!(!folder.exists());
        }
    }

    #[test]
    fn a_feed_that_is_not_newer_installs_nothing() {
        let key = Key::new();
        let setup = setup_bytes();
        for version in [VERSION.to_string(), "0.0.1".to_string()] {
            let feed = serve(&version, &key.sign(&setup, Some(&version)), setup.clone());
            assert!(
                check(&feed, VERSION, &limits()).unwrap().is_none(),
                "{version}"
            );
            assert!(prepare(&feed, &key.public).unwrap().is_none(), "{version}");
        }
    }

    #[test]
    fn a_malformed_or_missing_feed_is_an_error_never_an_update() {
        type Expected = fn(&Error) -> bool;
        let cases: [(&str, Expected); 4] = [
            ("not json", |e| matches!(e, Error::InvalidFeed(_))),
            (r#"{"version":"99.0","platforms":{}}"#, |e| {
                matches!(e, Error::InvalidVersion(_))
            }),
            (r#"{"version":"99.0.0"}"#, |e| {
                matches!(e, Error::InvalidFeed(_))
            }),
            (
                r#"{"version":"99.0.0","platforms":{"none-x":{"url":"u","signature":"s"}}}"#,
                |e| matches!(e, Error::TargetNotFound(_)),
            ),
        ];
        for (body, expected) in cases {
            let body = body.as_bytes().to_vec();
            let feed = serve_raw(move |_| body.clone(), setup_bytes());
            let error = check(&feed, VERSION, &limits()).unwrap_err();
            assert!(expected(&error), "{error}");
        }
        // A feed that is not there (a release without one).
        let feed = serve_raw(|_| Vec::new(), setup_bytes()).replace("pulse-windows", "missing");
        assert!(matches!(
            check(&feed, VERSION, &limits()),
            Err(Error::Http(_))
        ));
        // Nothing listening (a port just freed, so the refusal is immediate).
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let nobody = format!("http://127.0.0.1:{port}/pulse-windows.json");
        assert!(matches!(
            check(&nobody, VERSION, &limits()),
            Err(Error::Http(_))
        ));
    }

    #[test]
    fn a_bad_signature_installs_nothing() {
        let key = Key::new();
        let other = Key::new();
        let setup = setup_bytes();
        let version = newer();

        // Signed by another key.
        let feed = serve(&version, &other.sign(&setup, Some(&version)), setup.clone());
        let error = prepare(&feed, &key.public).unwrap_err();
        assert!(
            matches!(
                error,
                Error::BadSignature(_) | Error::InvalidSignatureFormat(_)
            ),
            "{error}"
        );
        assert!(reason(&error).contains("nothing was installed"));

        // One byte changed after signing.
        let signature = key.sign(&setup, Some(&version));
        let mut changed = setup.clone();
        changed[100] ^= 1;
        let feed = serve(&version, &signature, changed);
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::BadSignature(_))
        ));

        // Not a signature at all, and none.
        for signature in ["bm90IGEgc2lnbmF0dXJl", ""] {
            let feed = serve(&version, signature, setup.clone());
            assert!(
                matches!(
                    prepare(&feed, &key.public),
                    Err(Error::InvalidSignatureFormat(_))
                ),
                "{signature:?}"
            );
        }

        // An older signed setup offered as a newer version, or one signed
        // without a version.
        let feed = serve(&version, &key.sign(&setup, Some(VERSION)), setup.clone());
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::SignedVersionMismatch { .. })
        ));
        let feed = serve(&version, &key.sign(&setup, None), setup.clone());
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::MissingSignedVersion)
        ));

        // Correctly signed, but not a Windows program.
        let text = b"not a program".to_vec();
        let feed = serve(&version, &key.sign(&text, Some(&version)), text);
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::NotAnInstaller)
        ));
    }

    fn stage_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pulse-staged-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Keeps what `feed` names in `dir`, as a check under "Install
    /// automatically" does.
    fn stage_from(feed: &str, key: &str, dir: &std::path::Path) -> Result<String, Error> {
        let release = check(feed, VERSION, &limits())?.expect("a newer version");
        stage::stage(&release, VERSION, key, &limits(), dir)
    }

    #[test]
    fn a_newer_version_is_kept_for_the_next_start_and_checks_out_again_then() {
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(&version, &key.sign(&setup, Some(&version)), setup.clone());
        let dir = stage_dir("good");
        assert_eq!(stage_from(&feed, &key.public, &dir).unwrap(), version);
        let kept = stage::staged(&dir).expect("kept");
        assert_eq!(kept.version, version);
        assert_eq!(std::fs::read(&kept.setup).unwrap(), setup);
        // Kept outside the temp folder's download folders, which are
        // removed after a day.
        assert!(!kept.setup.to_string_lossy().contains("n8-update-"));
        let held = stage::hold(&dir, VERSION, &key.public).unwrap();
        assert_eq!(held.version, version);
        // Not on this computer's own version once it is in.
        drop(held);
        assert!(matches!(
            stage::hold(&dir, &version, &key.public),
            Err(Error::NotNewer { .. })
        ));
        // Staging again replaces it, and discarding leaves nothing to start.
        assert_eq!(stage_from(&feed, &key.public, &dir).unwrap(), version);
        stage::discard(&dir);
        assert_eq!(stage::staged(&dir), None);
        assert!(!kept.setup.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_setup_that_changed_or_is_signed_by_another_key_never_starts() {
        let key = Key::new();
        let other = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(&version, &key.sign(&setup, Some(&version)), setup.clone());
        let dir = stage_dir("tampered");
        stage_from(&feed, &key.public, &dir).unwrap();
        // One byte changed while it waited for the next start.
        let kept = stage::staged(&dir).unwrap();
        let mut bytes = std::fs::read(&kept.setup).unwrap();
        bytes[100] ^= 1;
        std::fs::write(&kept.setup, &bytes).unwrap();
        assert!(matches!(
            stage::hold(&dir, VERSION, &key.public),
            Err(Error::BadSignature(_))
        ));
        // Another build's key.
        std::fs::write(&kept.setup, &setup).unwrap();
        assert!(stage::hold(&dir, VERSION, &other.public).is_err());
        assert!(stage::hold(&dir, VERSION, &key.public).is_ok());
        // A bad download is never kept.
        let bad = serve(&version, &other.sign(&setup, Some(&version)), setup.clone());
        let dir2 = stage_dir("bad");
        assert!(stage_from(&bad, &key.public, &dir2).is_err());
        assert_eq!(stage::staged(&dir2), None);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn pulse_and_its_setup_never_ask_for_administrator_rights() {
        let manifest = include_str!("../assets/pulse.manifest");
        assert!(manifest.contains(r#"level="asInvoker""#));
        assert!(!manifest.contains("requireAdministrator"));
        assert!(!manifest.contains("highestAvailable"));
        let setup = include_str!("../../../installer/pulse.nsi");
        assert!(
            setup
                .lines()
                .any(|l| l.trim() == "RequestExecutionLevel user"),
            "the setup is per-user"
        );
        assert!(!setup.contains("RequestExecutionLevel admin"));
        assert!(!setup.contains("RequestExecutionLevel highest"));
    }

    #[test]
    fn checks_are_daily_and_start_a_minute_in() {
        assert_eq!(FIRST_CHECK, Duration::from_secs(60));
        assert_eq!(CHECK_EVERY, Duration::from_secs(24 * 60 * 60));
    }

    #[test]
    fn a_feed_must_be_https_outside_this_computer() {
        assert!(matches!(
            check("http://example.com/pulse-windows.json", VERSION, &limits()),
            Err(Error::InsecureUrl(_))
        ));
    }

    /// The tests that install through `install_in_background` share
    /// `INSTALLING`.
    static ONE_INSTALL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// One install to its end: every status reported, and whether the setup
    /// was handed to `start` (which here never really starts it).
    fn install_once(feed: &str, key: &str, started: Result<(), ()>) -> (Vec<Status>, bool) {
        let (tx, rx) = mpsc::channel();
        let (start_tx, start_rx) = mpsc::channel();
        assert!(install_in_background(
            feed.to_string(),
            key.to_string(),
            vec!["--from-sign-in".into()],
            move |installer| {
                let _ = start_tx.send(installer.parameters());
                started.map_err(|()| Error::Launch("test".into()))
            },
            move |status| {
                let _ = tx.send(status);
            },
        ));
        // Every report, until the worker ended (and dropped the sender).
        let reports: Vec<Status> = rx.iter().collect();
        let handed = start_rx.try_recv().ok();
        if let Some(parameters) = &handed {
            assert_eq!(parameters, "/P /UPDATE /R /ARGS --from-sign-in");
        }
        (reports, handed.is_some())
    }

    #[test]
    fn a_click_downloads_installs_and_restarts() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(&version, &key.sign(&setup, Some(&version)), setup);
        let (reports, handed) = install_once(&feed, &key.public, Ok(()));
        assert!(handed);
        assert!(
            matches!(reports.first(), Some(Status::Downloading { version: v, .. }) if *v == version),
            "{reports:?}"
        );
        assert!(reports.contains(&Status::Installing {
            version: version.clone()
        }));
        assert_eq!(reports.last(), Some(&Status::Restarting { version }));
        assert!(!INSTALLING.load(Ordering::SeqCst));
    }

    #[test]
    fn a_refused_install_says_why_and_clears_the_way_for_the_next_click() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let key = Key::new();
        let other = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(&version, &other.sign(&setup, Some(&version)), setup);
        for click in 1..=2 {
            let (reports, handed) = install_once(&feed, &key.public, Ok(()));
            assert!(!handed, "click {click}: a refused setup is never started");
            assert!(
                matches!(reports.last(), Some(Status::Failed { why }) if why.contains("not signed")),
                "click {click}: {reports:?}"
            );
            assert!(!INSTALLING.load(Ordering::SeqCst), "click {click}");
        }
    }

    #[test]
    fn a_setup_that_does_not_start_is_a_failure() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(&version, &key.sign(&setup, Some(&version)), setup);
        let (reports, handed) = install_once(&feed, &key.public, Err(()));
        assert!(handed);
        assert_eq!(
            reports.last(),
            Some(&Status::Failed {
                why: "The setup could not start.".into()
            })
        );
    }

    #[test]
    fn a_click_after_the_release_went_away_shows_nothing() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let key = Key::new();
        let setup = setup_bytes();
        let feed = serve(VERSION, &key.sign(&setup, Some(VERSION)), setup);
        let (reports, handed) = install_once(&feed, &key.public, Ok(()));
        assert!(!handed);
        assert_eq!(reports, vec![Status::None]);
    }

    #[test]
    fn one_install_at_a_time() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        INSTALLING.store(true, Ordering::SeqCst);
        let refused = !install_in_background(
            "http://127.0.0.1:9/pulse-windows.json".into(),
            String::new(),
            Vec::new(),
            |_| Ok(()),
            |_| {},
        );
        INSTALLING.store(false, Ordering::SeqCst);
        assert!(refused);
    }

    #[test]
    fn the_restarted_copy_gets_this_launchs_arguments_but_no_quit_or_test_switch() {
        let args =
            |line: &str| -> Vec<OsString> { line.split_whitespace().map(Into::into).collect() };
        assert_eq!(restart_args(args("")), args(""));
        assert_eq!(restart_args(args("--from-sign-in")), args("--from-sign-in"));
        assert_eq!(
            restart_args(args(
                "--install-update --a --quit b --install-update --check-now"
            )),
            args("--a b")
        );
        // Arguments with spaces stay one argument (the setup quotes them).
        let spaced = vec![OsString::from("two words"), OsString::from("--quit")];
        assert_eq!(restart_args(spaced), vec![OsString::from("two words")]);
    }

    /// Only the installed copy updates itself, a test copy only from a feed
    /// of its own, and nothing ever without a key.
    #[test]
    fn who_checks_and_installs() {
        let key = "a key";
        let test_feed = || Some("http://127.0.0.1:1/pulse-windows.json".to_string());
        assert_eq!(
            policy(true, None, key),
            Policy::On {
                feed: FEED_URL.into()
            }
        );
        assert_eq!(policy(false, None, key), Policy::Off(Off::NotInstalled));
        for installed in [true, false] {
            assert_eq!(
                policy(installed, test_feed(), key),
                Policy::On {
                    feed: test_feed().unwrap()
                }
            );
            for test_feed in [None, test_feed()] {
                for no_key in ["", "  "] {
                    assert_eq!(
                        policy(installed, test_feed.clone(), no_key),
                        Policy::Off(Off::NoKey)
                    );
                }
            }
        }
    }

    /// The key built in is empty (updates off) or a minisign public key in
    /// Tauri's form, and a release build trusts exactly it.
    #[test]
    fn the_key_built_in_is_a_minisign_public_key_or_none() {
        if !cfg!(feature = "test-updates") {
            assert_eq!(PUBLIC_KEY, PULSE_KEY);
        }
        if !PULSE_KEY.is_empty() {
            let text = String::from_utf8(STANDARD.decode(PULSE_KEY).unwrap()).unwrap();
            assert!(
                text.starts_with("untrusted comment: minisign public key: "),
                "{text}"
            );
        }
    }

    #[test]
    fn the_feed_is_the_latest_releases() {
        assert_eq!(
            FEED_URL,
            "https://github.com/n8watkins/pulse/releases/latest/download/pulse-windows.json"
        );
    }

    #[test]
    fn reasons_read_as_sentences() {
        assert_eq!(
            reason(&Error::NotNewer {
                offered: "1.0.0".into(),
                current: "1.0.0".into()
            }),
            "The update is 1.0.0, not newer than the running 1.0.0."
        );
        assert!(reason(&Error::Http("x".into())).starts_with("The download did not finish"));
    }

    #[test]
    fn percent_of_a_download() {
        assert_eq!(percent(0, None), None);
        assert_eq!(percent(5, Some(0)), None);
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
    }

    /// Release step (docs/RELEASING.md, "Release"): the signed setup verifies against
    /// the key built into this build, for the version it is published as.
    /// Runs only when asked: `PULSE_VERIFY_SETUP=<setup> PULSE_VERIFY_SIG=<sig>
    /// PULSE_VERIFY_VERSION=<version> cargo test -p pulse-native --
    /// --ignored release_setup_verifies`.
    #[test]
    #[ignore = "a release step; needs PULSE_VERIFY_SETUP, PULSE_VERIFY_SIG and PULSE_VERIFY_VERSION"]
    fn release_setup_verifies() {
        assert!(
            !PUBLIC_KEY.is_empty(),
            "this build has no updater key (PULSE_KEY in apps/native/src/update.rs)"
        );
        // Paths are read as given; cargo runs tests in apps/native, so give
        // them absolute.
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
        let read = |k: &str| {
            let path = var(k);
            std::fs::read(&path).unwrap_or_else(|e| panic!("{k}={path}: {e}"))
        };
        let setup = read("PULSE_VERIFY_SETUP");
        let signature = String::from_utf8(read("PULSE_VERIFY_SIG")).expect("the .sig is text");
        let version = var("PULSE_VERIFY_VERSION");
        let verified = n8_update::verify(
            &setup,
            signature.trim(),
            PUBLIC_KEY,
            &version,
            SignedVersion::Required,
        )
        .unwrap_or_else(|e| panic!("the setup does not verify: {e}"));
        assert!(setup.starts_with(b"MZ"), "not a Windows program");
        println!("verified: {}", verified.trusted_comment.replace('\t', " "));
    }
}
