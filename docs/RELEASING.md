# Releasing and updates

How a release is made, what the installer and the updater do, how the web demo is published, and how dependency updates arrive.

## Release

The version is the workspace version in the root `Cargo.toml`; the exe, its version details, the About line in Settings and the installer name all take it from there.
GitHub builds, signs and publishes a release (`.github/workflows/release.yml`), and nothing is signed with the updater key or published until the owner approves that run.
Every installed Pulse 0.7.0 or later offers whatever is published as the latest release.

Every installer that is handed out has its own version number, so two builds are never told apart by date alone.

1. In a pull request, raise the version (the middle number for a round with new features, the last number for a round of fixes only), run `cargo update --workspace` in the root and in `apps/pulse-web-demo` so both `Cargo.lock` files follow, and add `release-notes/<version>.md` ([format](../release-notes/README.md)).
2. Merge it.
3. On GitHub: Actions, "Release", "Run workflow", branch `main`, the version without a `v`, and `dry_run` unticked.
4. The run checks the request and builds the installer, then waits at "Sign with the updater key".
   The owner checks the version in the run's name and that the commit is the one he expects on `main`, then clicks "Review deployments", ticks `release` and clicks "Approve and deploy".
   "Reject" stops the run with nothing signed or published; a run not approved within 30 days fails.
5. The run signs, checks the signature with Pulse's own code against the key built into that commit, writes the feed and the checksums, and publishes "Pulse <version>" with its tag as the latest release.
   It then checks that the public addresses serve the new files, and starts the web demo release, which needs no second approval ([Web demo](#web-demo) below).

A run refuses before building when the version is not the one in `Cargo.toml`, is not newer than the latest release, already has a tag or release, or has no notes; when it is not on `main`; or when the environment `release` is not set up as below.
An agent never approves a release, publishes one or creates a tag.

The release holds `Pulse-<version>-setup.exe`, its signature `.sig`, `pulse-windows.json` (the update feed) and `Pulse-<version>-SHA256SUMS.txt`.

**Dry run.** With `dry_run` ticked (the default), from any branch, the same run signs with a throwaway key made on the spot, waits for no one, publishes nothing and leaves the files as the artifact `release-files`.

**When a run fails.**
Before "Publish the GitHub Release" nothing is public: fix the cause and start a new run.
If publishing stopped and left a draft, delete the draft on the Releases page, then "Re-run failed jobs" (the signature is reused).
If only "The public addresses serve it" failed, GitHub was slow: "Re-run failed jobs" asks again and then starts the web demo.
If GitHub refuses to publish because workflow files on `main` changed while the run waited, start a new run.

## One-time setup (the owner)

These are the owner's own steps; agents do not change environments or secrets.
In the repository's Settings, Environments:

1. "New environment" (or open it, if it is there already), named `release`.
2. Tick "Required reviewers", add `n8watkins` and nobody else, and leave "Prevent self-review" unticked (the owner starts the runs he approves).
3. Untick "Allow administrators to bypass configured protection rules".
4. Under "Deployment branches and tags" choose "Selected branches and tags", "Add deployment branch or tag rule", type Branch, name `main`, and add no other rule.
5. Press "Save protection rules".
6. Under "Environment secrets" add `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, the values of the password store entries of the same names under `pulse/`.
   Keep them out of the repository's own secrets, where any workflow could read them.

The run checks steps 1 to 5 (`scripts/release-environment.sh`) and refuses until they match.
The web demo keeps its own environment, `demo-publish`, with no reviewer and one deployment rule: tags `v*`.

## By hand, if GitHub cannot

1. On Windows, at the merged commit: `cargo.exe build --release --locked -p pulse-native` (with `--target-dir` in a Windows folder when the source is inside WSL), then `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1 -Exe <pulse-native.exe> -Out <folder>`.
2. In WSL, from the repository root at the same commit: `pass-env run -- scripts/sign-release.sh <folder>/Pulse-<version>-setup.exe` signs the setup, checks the signature and writes `pulse-windows.json`.
3. `gh release create v<version> --draft --target <commit> --title "Pulse <version>" --notes-file release-notes/<version>.md` with the setup, its `.sig` and `pulse-windows.json`; the owner reviews the draft and publishes it.

## Building the installer

- `apps/native/build.rs` embeds the icon (`apps/native/assets/pulse.ico`), the version details (ProductName and FileDescription "Pulse", company "n8builds.dev") and a manifest (per-monitor-v2 DPI, Windows 10 and 11) through `rc.exe`.
  The resource step runs only when the build host is Windows, so `cargo clippy --target x86_64-pc-windows-msvc` from WSL needs no resource tools.
- The icon is generated, not drawn by hand: `python3 scripts/make-icon.py` (needs Python 3 and Pillow) rewrites `apps/native/assets/pulse.ico` with 16, 20, 24, 32, 48, 64 and 256 px images in the style of `apps/native/ui/logo.svg`.
- `THIRD-PARTY-NOTICES.md` is generated from `cargo metadata` for the Windows target: `python3 scripts/gen-notices.py` (hand-written part in `scripts/notices-head.md`).
  Regenerate it after dependency changes; the script prints any crate whose license is copyleft-only or unclear.
- `scripts\build-installer.ps1` writes `Pulse-<version>-setup.exe`.
  It uses the `makensis.exe` of the NSIS in `%LOCALAPPDATA%\tauri\NSIS`, of an installed NSIS in `Program Files (x86)`, or one on PATH, or `-Makensis <path>`.
  The release workflow installs NSIS 3.11 itself (`.github/actions/nsis`).
  `-TestName "Pulse Test"` builds an installer that uses that name for the folder, shortcut, uninstall entry, Run-key value and settings folder, so it never touches a real Pulse install.
  Without `-TestName` it refuses an exe that has no updater key or was built with the `test-updates` feature (see [Updates](#updates) below), so a release can never ship either.
- The update signer is the package `@tauri-apps/cli`, pinned by version and hash in `scripts/signer` (`npm ci --ignore-scripts`) and run by `scripts/sign-setup.sh`.
  Do not remove it: releases cannot be signed without it.
  CI tests the same version (set in `.github/workflows/update.yml`), and `scripts/test_release.py` keeps the two equal.

## What the installer does

The installer is per-user (no administrator rights): it installs to `%LOCALAPPDATA%\Programs\Pulse`, adds a Start menu shortcut and an Add/Remove Programs entry under HKCU, and closes a running Pulse from that folder first: it runs the installed `Pulse.exe --quit` (only when that exe is version 0.1.0 or later; waits up to 10 s, and ends that one launched process if it is still there), then, as a last resort only, ends any process still running from that exact folder (matched by full path, so a copy running from another folder is left alone).
Silent install: `/S` (starts Pulse at the end unless `/NORUN` is given).
Passive install: `/P` (a progress bar, no questions, no finish page; starts Pulse at the end the same way).
The updater adds `/UPDATE /R /ARGS <arguments>`: an update starts Pulse again only with `/R`, with the arguments after `/ARGS`, and keeps the Start menu shortcut as it is.
The exe is replaced by renaming (the old one is set aside as `Pulse.exe.old` until the new one is in place), so a locked file never raises a dialog; a passive or silent install that cannot close Pulse or replace it leaves with exit code 2 and, with `/R`, starts the Pulse that was there again.
Every run appends what it did to `%TEMP%\Pulse setup.log`.
Uninstall keeps the settings in `%APPDATA%\Pulse` unless you answer yes (a silent uninstall always keeps them).
It always removes the updater's folder, `%LOCALAPPDATA%\Pulse\update`.
"Start with Windows" is owned by the app; the uninstaller only removes its Run value when it points into the install folder.

The installer and the exe are not code signed, so Windows SmartScreen will warn ("Windows protected your PC") on first run; choose "More info", then "Run anyway".

## Updates

Pulse 0.7.0 and later update themselves, as Traybay does (`apps/native/src/update.rs` and `update/stage.rs`, on `n8-update` from [native-kit](https://github.com/n8watkins/native-kit)).
From 0.10.0 one setting decides how, **Updates**, at the end of Settings (`updates` in `settings.json`):

- **Install automatically** (the default): after a check finds a newer signed version, Pulse downloads it and checks its signature in the background, and keeps it in `%LOCALAPPDATA%\Pulse\update`.
  The next time Pulse starts (at sign-in or by hand), before the panel, the tray icon or the reader exist, it checks the kept setup once more, holds it so no other program can change it, starts it silently (`/S /UPDATE /R /ARGS <Pulse's own arguments>`, no window at all) and leaves; the setup installs and starts Pulse again with the same arguments.
- **Ask me**: a newer version puts a dot on the Settings gear and a row in Settings ("Pulse x.y.z is available", Install); nothing is downloaded or installed without that click.
- **Off**: Pulse never checks by itself: no timer, no thread, no request.

Why it works this way:

- Pulse never installs while it runs, only at a start.
  An install closes Pulse and runs a setup, and nothing may take the focus while the owner plays a full-screen game; at a start nothing of Pulse is on screen yet, and the setup runs silently.
- A failed automatic install is never tried again by itself.
  If the setup cannot install (it cannot close or replace Pulse, say), it starts the Pulse that was there again, which says so in Settings ("The update was not installed", with Try again) and remembers that version: it is never kept or installed automatically again, at that start or any later one, only by a click.
  A newer version than the failed one is kept and installed as usual.
  So a broken release, or a PC where installing fails, can never put Pulse in a loop of installs at every sign-in.
- A kept setup that fails its check at start (changed on disk, another key, not newer) is discarded and never run, and Pulse starts as usual.
- Pulse never asks for administrator rights: the setup is per-user.

The rest, in every mode:

- The installed copy reads `https://github.com/n8watkins/pulse/releases/latest/download/pulse-windows.json` a minute after it starts and then once a day, each time on a short-lived thread (a few hundred bytes; the working set is trimmed again afterwards while the panel is hidden).
  The background download is a short-lived thread too: no updater thread stays alive while Pulse sits idle.
- The last row of the update part of Settings says where it stands, with one button: Check now (nothing newer known yet, also with Off, where it looks once), Install (Ask me), Install now (a kept update: it starts the kept setup at once with a progress bar and closes Pulse) or Try again.
  The compact view has the same rows, one line each.
- **Update notifications** (`update_notices`, on by default): a notice when an update is kept ("Pulse x.y.z is ready. It installs the next time Pulse starts.") and on the first start of the new version ("Pulse updated to x.y.z."), each once.
  They are the tray icon's own notifications, like the low memory alert, so Do Not Disturb and full-screen games hold them back.
- Every download is checked the same way: its minisign signature against the public key built into the exe (`PULSE_KEY`), signed for the version the feed announces, a Windows program, newer than the running Pulse.
  A click on Install reads the feed again, downloads, checks, starts the setup with `/P /UPDATE /R /ARGS <Pulse's own arguments>` (a progress bar, no questions) and closes Pulse; the setup closes any Pulse still running from its folder, installs, and starts Pulse again with the same arguments.
  A bad or missing signature installs nothing, and the row says so with Try again.
- What the updater did is logged, a line each, in `update.log` next to the kept setup (cut to its newer half beyond 64 KB), notices included, since a notice can be held back; its memory between starts (`state.txt`: the version last run, the version handed to the setup at start, a failed version, the version whose notice was shown) sits there too.
- Pulse stays on the stable releases only; there is no beta channel.
- Only `Pulse.exe` with no test hook set checks or installs (the same rule as "Start with Windows").
  Development builds, test runs and measuring runs do nothing, unless a test names a feed of its own with `PULSE_UPDATE_FEED`.
- A build whose `PULSE_KEY` is empty checks and installs nothing at all, and `build-installer.ps1` refuses to make a release setup from it.
  The key must be in place before 0.7.0 is built: a copy that ships without it can never update itself, and its users would need another hand install.
- Every release from 0.7.0 on must carry `pulse-windows.json`; a latest release without one means installed copies see no update (they say nothing and look again later).
  A draft or pre-release is never "latest", so it is never offered.
- The updater key is permanent: every installed copy trusts only the public key it was built with, so a new key pair means a hand install for everyone.
  The public half is `PULSE_KEY` in `apps/native/src/update.rs` (the minisign key format: base64 of minisign's public key file); the private half and its password live in the password store and, for releases, as secrets of the GitHub environment `release`.
  The pair was made once with `scripts/make-updater-key.sh`, which refuses to run again while the entry exists; back up the password store, because a lost private key cannot be replaced.
- `.github/workflows/update.yml` tests all of this on GitHub's runners with a throwaway key made in the run: the signing steps above, and on Windows a test build (`--features test-updates`, which trusts the throwaway key and a feed on `127.0.0.1`, and reads the test switches `--install-update` and `--check-now`) installed as "Pulse Test", with the same code built as a newer version (`PULSE_TEST_VERSION` at compile time, test builds only).
  `scripts/update-e2e.ps1` then runs every case: a bad signature installs nothing; Off makes no request and Check now looks once; Ask me only shows; Install automatically keeps the newer setup without installing while Pulse runs and asks for the "ready" notice; a kept setup changed on disk is discarded; an install at start that fails (the installed exe held open) brings the old Pulse back and is never tried again, at that start or the next; a click installs with a progress bar; and the install at the next start is silent, comes before the panel shows (checked with `PULSE_SHOW=1`), brings Pulse back with its arguments and asks for the "updated" notice once.
  The workflow also takes pictures of the update rows, checks that no updater thread is alive while Pulse sits hidden, and measures processor time and memory with and without a feed.

## Web demo

The demo on Pulse's build page at [n8builds.dev](https://n8builds.dev) is Pulse's own panel compiled to WebAssembly on sample readings (`apps/pulse-web-demo`); it is a demo, never a product, and Pulse itself stays Windows-only.
For a release tag, `.github/workflows/web-demo-release.yml` builds it from the tag's source, runs its headless Chromium test, takes the posters (the CI pictures of the expanded panel, light and dark) on a Windows runner, and packs it with `apps/pulse-web-demo/scripts/package-demo.mjs` as the workflow artifact `pulse-web-demo-<tag>`.
The pack is `pkg/` (the wasm after `wasm-opt -Oz` and its JavaScript glue), `poster-light.png` and `poster-dark.png`, `demo.json` (version, commit, Slint's version, every file's size and SHA-256, the functions, scenes, looks, `data-` attributes and events) and `notices/` (a Slint attribution note, Slint's badge files unchanged, and the SIL Open Font License texts of Inter and Space Grotesk).
It changes no installer, updater feed, release file or version.
The release workflow starts it on the new tag once the release is served; it can also be run by hand ("Run workflow", choosing the tag under "Use workflow from"), and it refuses anything but a `v*` tag whose release is public and has `pulse-windows.json`.

The demo always matches the version people can install (the same rule as Traybay's):

- One approval releases the app, and its demo follows by itself; a rejected or failed release leaves the live demo as it was.
- Pull requests build and test the demo and publish nothing, so the page never shows a feature nobody can download.
- A pull request that adds a feature people see also shows it in the demo, or says why it cannot (it needs real Windows data, say).
  CI fails when the demo breaks, not when a feature is missing from it, so this is for the author and the reviewer.
- A fix to the demo alone ships in a patch release, so the two versions never differ.

Where it is published (the same for every desktop app's demo):

- Job `publish` needs the pack job, downloads its artifact and runs `apps/pulse-web-demo/scripts/publish-demo.mjs --app pulse`, the same script as Traybay's.
  It uploads to the Cloudflare R2 bucket `n8builds-demos`, from which the website loads the demo.
- It runs in the GitHub environment `demo-publish`, which only `v*` tags may use and which asks for no approval (approving the release covers its demo), with the environment secrets `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY` (an R2 API token with Object Read & Write on `n8builds-demos` only) and `CLOUDFLARE_ACCOUNT_ID`, and `contents: read`.
- It uploads with the AWS CLI already on GitHub's ubuntu runners (`s3api put-object`) to R2's S3-compatible API at `https://<account id>.r2.cloudflarestorage.com`, region `auto`.
  A token limited to one bucket is an object-level token, and Cloudflare documents those as working only with the S3-compatible API, not the REST API that `wrangler r2 object put` uses.
  Checksums are sent only when an operation requires them (`AWS_REQUEST_CHECKSUM_CALCULATION=when_required`), as Cloudflare does not document R2 support for the checksum trailer recent AWS CLI versions add.
- The keys are `pulse/<version>/<pack files>` (the version without its leading `v`), then `pulse/latest.json` last: `{ "version", "path", "demo" }` with the pack's `demo.json` inside.
  Versioned files are sent with `Cache-Control: public, max-age=31536000, immutable`, `latest.json` with `public, max-age=300`, and each file's content type by its extension (an unknown extension fails the job).
- A version is never overwritten: the script stops when `head-object` finds `pulse/<version>/demo.json`, and when `head-object` fails with anything but a 404 (a 403 or a network error never counts as free).
  It also stops when the tag's version differs from the pack's.
  `demo.json` is the last versioned file uploaded, so a run cut short can be run again.
- Every pull request's "Web demo" CI job packs the demo and runs the script with `--dry-run` on that pack, printing each key, content type and cache header without calling anything, and runs `npm run test:publish`.

## Dependency updates

Dependabot (`.github/dependabot.yml`) looks once a week for newer crates, npm packages and GitHub Actions, and opens a pull request at once for a security fix.
The app and the web demo move together in one pull request, because the demo's test fails when a crate they share is at two versions.
`.github/workflows/auto-merge.yml` merges patch and minor updates once every check has passed.
A minor update first waits 3 days.
Major updates, minor updates of crates below 1.0, Slint and `n8-update` wait for a person.
The held packages are listed in `.release.json` (`autoMerge.hold`); the rest of the policy is the shared workflow from [release-kit](https://github.com/n8watkins/release-kit), pinned by tag in `auto-merge.yml`.
A merged update never releases anything: it ships with the next release.
