# Maintaining Pulse

For the owner or a new maintainer coming back after a long break.

## What runs by itself

- Dependabot looks every week for newer crates, npm packages and GitHub Actions, and opens a pull request for a security fix as soon as an alert appears (`.github/dependabot.yml`).
- Patch and minor updates merge on their own once every check has passed; a minor update first waits 3 days (`.github/workflows/auto-merge.yml`).
- CI runs on every pull request and on `main` (there without the web demo, unless its cache needs refilling); changes to the app also get pictures, click checks, memory figures and the updater's end-to-end test.
- After a release, its web demo is built, tested and published with no further approval.

Nothing releases by itself: a merged update ships with the next release.

## What waits for a person

- Major updates, because they can break the build or change behavior.
- Minor updates of 0.x crates, because a 0.x minor may break compatibility like a major.
- `slint` and its crates, because they draw every pixel, and `n8-update`, because it installs the updates (the list is in `.release.json`).
- `windows-sys` 0.62 and newer is ignored on purpose; `.github/dependabot.yml` says when to lift that.
- Every release: a person starts it and the owner approves it.

## Shipping a release

1. In a pull request, raise the version in the root `Cargo.toml`, run `cargo update --workspace` in the root and in `apps/pulse-web-demo`, and add `release-notes/<version>.md`.
2. Merge it once CI is green.
3. On GitHub, run the "Release" workflow on `main` with the version and `dry_run` unticked.
4. When the run waits at "Sign with the updater key", check the version and commit, then approve it.

[RELEASING.md](RELEASING.md#release) has the details, the dry run, what to do when a run fails and the fallback by hand.

## Never lose or change

Installed copies and releases depend on each of these.

- **The updater key.** Installed copies accept updates only from it.
  A new key means every user installs by hand again.
  It and its password are in the password store (the entries under `pulse/` that `.env.pass` lists) and in the GitHub environment `release`; back up the password store.
- **The update signer** pinned in `scripts/signer`: releases cannot be signed without it, so do not remove it, even if it looks unused ([its name](RELEASING.md#building-the-installer)).
- **The feed's name and address:** `pulse-windows.json` at `https://github.com/n8watkins/pulse/releases/latest/download/`.
  So the repository keeps its owner and name, stays public, and every latest release carries the file.
- **The installer's identity:** the name "Pulse", the exe `Pulse.exe`, the install folder `%LOCALAPPDATA%\Programs\Pulse`, the uninstall entry `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Pulse` and the Run value "Pulse" (`installer/pulse.nsi`).
  Settings stay in `%APPDATA%\Pulse`.

## What Pulse depends on outside this repository

- [native-kit](https://github.com/n8watkins/native-kit): the `n8-update` crate that does the updating, pinned by tag in `apps/native/Cargo.toml`.
- [release-kit](https://github.com/n8watkins/release-kit): the shared auto-merge workflow, pinned by tag in `auto-merge.yml`.
- GitHub: Actions runners, the `release` and `demo-publish` environments and their secrets, and Releases, which serve the installer and the feed.
- The Cloudflare R2 bucket `n8builds-demos`, which holds the web demo's files.
- [n8builds.dev](https://n8builds.dev), whose Pulse page loads the demo.
- Slint's royalty-free license, which needs the "Made with Slint" badge kept unaltered ([details](DEVELOPMENT.md#the-slint-license-and-badge)).
  Whether it covers the web demo is an open question, noted in [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md).

## When something breaks

| Symptom | Where to look |
| --- | --- |
| A release run fails | The failed step's message, then "When a run fails" in [RELEASING.md](RELEASING.md#release). |
| Installed copies are offered no update | Does the latest release on GitHub have `pulse-windows.json`? |
| "The update was not installed" on a PC | `update.log` in `%LOCALAPPDATA%\Pulse\update` and `%TEMP%\Pulse setup.log`. |
| The web demo is out of date | The "Web demo release" run for the tag; a published version is never overwritten ([Web demo](RELEASING.md#web-demo)). |
| A dependency pull request does not merge | Its checks, and whether it is one that waits for a person (above). |
| The "Web demo" CI job fails after an update | A crate the app and the demo share may be at two versions; both lockfiles move together. |
