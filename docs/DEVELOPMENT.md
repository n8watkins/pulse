# Developing Pulse

How the repository is laid out, how to build, test and measure Pulse, and how to add a card.
What the panel does is in [FEATURES.md](FEATURES.md), releases are in [RELEASING.md](RELEASING.md), and the short version for a returning maintainer is [MAINTAINING.md](MAINTAINING.md).

## Repository layout

- `apps/native`: the tray app (the panel is `apps/native/ui/panel.slint`).
- `apps/pulse-web-demo`: the same panel built for the browser on sample readings, a Cargo workspace of its own (see [Web demo](RELEASING.md#web-demo)).
- `crates/pulse-readings`: the system reader (processor, memory, top apps with icons, graphics, drive, network, battery, WSL).
- `crates/pulse-platform`: settings, start with Windows, the global shortcut and the single instance.
- `installer/pulse.nsi`: the per-user NSIS installer.
- `scripts`: the installer, signing and release scripts, the pictures, click and measure scripts, and the generators for the icon and the third-party notices.
- `release-notes`: one file per version ([format](../release-notes/README.md)).
- `docs/reference/panel-preview.html`: the panel design (the `.pulse` rules and markup).
- `docs/media`: [screenshots and clips](media/README.md), and Slint's badge in `docs/media/slint`.

## Why Pulse is native

The panel is drawn natively with Slint (software Skia renderer), with no webview, because it uses much less memory that way.
Measured on version 0.4.1 with the real reader (private working set, `scripts/measure.ps1`): about 7 MB while hidden in the tray, using about 0.3 percent of one processor core, and about 12 MB while the panel is open.
The Tauri webview shell it was compared with measured about 28 MB hidden at best and about 100 MB open.
Measure hidden memory with the real reader: a run on sample readings gives the low point right after the panel hides, not what an installed copy holds.

The webview shell is parked, not deleted: branch `spike/webview`, tag `parked/webview`.

Pulse is Windows only: nearly everything it reads comes from Windows itself.

## The Slint license and badge

Slint is used under its royalty-free desktop license, which requires an "About Slint" notice in the app or the Slint badge on a public download page.
Pulse shows Slint's own "Made with Slint" badge at the bottom of Settings: the files in `docs/media/slint`, unaltered and only scaled (Slint's logos are CC-BY-ND), the light one on a light panel and the dark one on a dark panel.

## Build

The Rust version is pinned in `rust-toolchain.toml`.

Build with the Windows toolchain: `cargo.exe build --release -p pulse-native`, with `--target-dir` pointing at a Windows folder when the source is inside WSL.

From WSL:

- `cargo fmt --all --check`
- `cargo clippy -p pulse-native -p pulse-readings --all-targets --target x86_64-pc-windows-msvc -- -D warnings`
- `cargo test --workspace`
- The Windows-only reader tests run with `cargo.exe test -p pulse-readings`.

## Lint, tests and CI

- CI (`.github/workflows/ci.yml`, GitHub-hosted runners only) runs fmt, clippy with `-D warnings`, the tests and a release build on Windows, the pure-logic tests on Linux and `scripts/check-dashes.sh` (no em dash in tracked text files), and builds, tests and packs the [web demo](RELEASING.md#web-demo).
- A pull request that changes the native app also gets `.github/workflows/pictures.yml` on a GitHub-hosted Windows runner: the pictures in `scripts/shots-cards.json` (both panels, both themes, the detail cards) taken with `scripts/shots.ps1`, and `scripts/measure.ps1` for the branch and for its base (`-Open memory`, so the shown runs have the Memory card open), side by side in the log.
  The same run clicks the tiles with real mouse input (`scripts/clicks.ps1`, GitHub runners only) and fails when a click on the branch does not do what a user expects.
  The pictures and both reports are in the run's artifact `pulse-pictures-and-memory`.
- A pull request that touches the app, the installer or the release scripts also gets `.github/workflows/update.yml`, the end-to-end test of the updater (see [Updates](RELEASING.md#updates)).
- Tests that need this particular PC (WSL running with a "Claude Code" process, `explorer.exe` icons from the shell icon cache, the live comparison with the PDH counters) do nothing unless `PULSE_LIVE_TESTS=1`.
  Run them locally on Windows with `PULSE_LIVE_TESTS=1 cargo test -p pulse-readings -- --nocapture`.
  `compare_with_pdh_counter` samples the reader and the `Process(*)` counter over the same window (`PULSE_COMPARE_SECS`, default 10) and prints both.

## Measure

`scripts/measure.ps1` measures memory and open time and takes screenshots.
Run it with `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\measure.ps1 -Exe <exe> -Out <folder>`.
It sends no keys, makes no clicks, does not touch the clipboard and never takes focus.
Its hidden figures (`hidden`, `hiddenNoTrim` in `report.json`) use the real reader and include the processor time over the wait; `hiddenSample` and `hiddenSampleNoTrim` use the sample reader and are only for comparing two builds.

## Test switches

Environment hooks, for tests and screenshots:

- `PULSE_SAMPLE=1` uses the sample readings instead of the real reader.
- `PULSE_SHOW=1` shows the panel at start without activating it and keeps it open on blur.
- `PULSE_THEME=light|dark` forces the theme for that run.
  It wins over the Appearance setting (System, Light, Dark, saved as `appearance` in `settings.json`; System follows the window's light or dark state, which winit reports on every platform).
- `PULSE_VIEW=compact|expanded` starts in that view whatever `settings.json` says (the saved field is `view`, expanded by default).
  The header button switches between the views and saves the choice.
- `PULSE_WSL=off|many|noswap`: WSL not running (no WSL row), running the most Linux programs the reader keeps (12), or with its swap in use not read (the limit alone), for the WSL card's cases.
- `PULSE_WSLCONFIG=none|unreadable|<path>`: the WSL card's `.wslconfig` is missing, cannot be read, or is that file.
  Without it the sample run (`PULSE_SAMPLE=1`) has round 11's limits (16 GB, 14 processors, 4 GB of swap) and the real reader reads `%UserProfile%\.wslconfig`.
- `PULSE_SELFTEST=1` with `PULSE_REPORT=<path>` opens and closes the panel five times and writes `{"shell":"native","open_ms":[...]}`.
- `PULSE_NOTRIM=1` turns off the working-set trim on hide.
- `PULSE_RENDERER=skia` uses the GPU renderer (about 108 MB; the default software renderer is the reason memory stays low).
- `PULSE_STRESS=1` feeds worst-case tile values and very long names (64 logical processors with a long model name and wide counts for the Processor card, app names, exe lines, Linux program labels with a count, 14 agent sessions (busy and idle, a long folder name, the home folder, none readable, two in one folder), 128 dev servers with 5-digit and several ports, very long network adapter names and models moving 999 MB/s each way), to check that every text ends in an ellipsis or wraps and nothing is cut.
  `PULSE_STRESS_LEN=<n>` with it cuts or repeats the first Linux label to n characters, to sweep the lengths around the point where it starts to be cut.
- `PULSE_SCALE=<factor>` (1.0 to 4.0) forces the display scale: Slint draws at that factor, the window is sized and placed (12 logical px from the work-area corner) at that factor, the app icons are asked for at the scaled pixel size (36 px at 1.5) and the tray icon size follows it.
  It simulates scaling on a 100% monitor for screenshots; it is not a real scaled monitor, and per-monitor DPI changes when dragging between monitors are untested.
- `PULSE_DRIVES=<count>` adds made-up drives after the real ones (or the sample's C:) until there are that many (taking the free letters from D: to Z:), to see several drives on a PC with one: the first one added, D: "Games", is nearly full, so the alert line says "Drive D: almost full" while the Drives tile stays on its starred drive.
  With `PULSE_STRESS=1` the Drives tile instead gets that many drives with the widest figures ("Drive W: free", "999 GB", "999 MB/s"), and the Drives card long labels and models and every kind of health line (a drive warning about everything, one with "Health not available").
- `PULSE_GPUS=0|1|2` replaces the graphics readings with that many made-up cards: none (the tile says "Not reported"), one, or two (the second one, with more video memory, is the card shown when nothing is starred, named in the title; it is an NVIDIA card, for which the sample reads no temperature: "N/A" on the tile, "Temp not available" in the card).
  It works with `PULSE_SAMPLE=1`, with the real reader, and with `PULSE_STRESS=1`, whose cards carry the widest figures (100% on compute, a very long name, "95.9 of 96 GB"); without it the sample and the stress data have one card.
- `PULSE_BATTERY=<percent>,<plugged 0|1>[,<minutes left>]` replaces the battery reading (for example `12,0`, `80,1` or `64,0,185`), to see the Battery tile on a desktop PC; the minutes left count only on battery.
- `PULSE_WORK_H=<logical px>` pretends the work area is that tall, to check the panel on a short display.
- `PULSE_OPEN=settings|settings-mid|settings-end|alerts|memory|memory-more|processor|processor-more|graphics|drives|network|wsl|wsl-more` starts with the Settings screen, Settings scrolled to its middle or its end, the alert list open (when there is a problem), the Memory, Processor or WSL card open with More closed or open, or the Graphics, Drives or Network card open (none of them has More).
  With `PULSE_STRESS=1` the Graphics card's cards carry the widest rows: 100 °C with a 110 °C hotspot, and a built-in card sharing 15.9 GB.
- `PULSE_NET=ethernet|wifi-off|wifi-weak|wifi-nosignal|none` reshapes the network adapters a shown panel's reading lists, to picture the Network card's cases on any PC (the sample has Ethernet plus a connected Wi-Fi at -58 dBm): `ethernet` keeps the Ethernet adapters only, `wifi-off` disconnects the Wi-Fi ones, `wifi-weak` and `wifi-nosignal` keep only the Wi-Fi ones, connected and carrying all the traffic, at -88 dBm or with no signal from Windows, and `none` lists no adapter.
  It works with the sample and with the real reader.
- `PULSE_RANGE=3m|1h|24h` is the range a detail card opens on, whatever "History opens on" in Settings says.
  With `PULSE_SAMPLE=1` the history starts with a made-up day, the same on every run, so every range is drawn whole.
- `PULSE_HIDE=graphics,drive,network,battery` (or `all`) starts with those tiles hidden, whatever `settings.json` says; it only hides.
- `PULSE_TIP=<key>` shows one tip without a pointer, 1.5 s after the start (after a `PULSE_OPEN` card has opened and the first reading is in), and keeps it until a click, a scroll or Esc, to picture tips.
  The keys: `view`, `settings` and `hide` (the header buttons), `footer-keys` (the shortcut in the footer), `net-icon` (the Network tile's icon, in either panel), `title-<title>` (the Graphics tile's title when cut, `title-RTX 4090 Laptop GPU with a very long name` with `PULSE_STRESS=1 PULSE_GPUS=2`), `this-pc` and `disks` (the Drives card's links), `graphics-settings` and `graphics-task-manager` (the Graphics card's links), `drive-<letter>` and `health-<letter>` (a drive's line and its health line, `drive-C:`), `star-<letter>` (a drive's star) and `star-<card name>` (a graphics card's star, `star-AMD Radeon RX 7800 XT`), `adapter-<name>` (a Network card adapter, `adapter-Wi-Fi`), `alert-detail-<n>` (a problem's line of detail in the alert list, from 0, when cut), `alert-close` (the alert list's close button), and `name-<name>` (a cut name: an app or Linux program in the list, an app in a card's table, a card in the compact Graphics card; it shows only when the name is cut).
  A key that names nothing on show shows nothing.
- `PULSE_ALERT_HOVER=<n>` (with `PULSE_OPEN=alerts`) draws the alert list's row n, from 1, as if the pointer were on it, with no pointer, to picture the rows' hover look.
- `PULSE_DEMO_SHORTCUT=recording|keys|taken|failed|invalid` (with `PULSE_OPEN=settings`) shows one state of the shortcut field without any key press: `recording` (waiting for keys), `keys` (Alt and Shift held, with the "hold two" warning), `taken` (another app has it), `failed`, `invalid`.
  It registers nothing.
  The off state needs no hook: a `settings.json` with `"hotkey": ""` and `"hotkey_last": "Ctrl+Shift+F20"` shows the switch off with the combination dimmed.
  Screenshots of a test copy should use F20 to F24 shortcuts, never the owner's real one.
- `PULSE_WARN=1` makes the reader report 92% processor, 93% memory in use and 9 days of uptime, to see the warning colors, "restart?" and the alert line, and makes the first NVMe drive that reports its health report 8 media errors (the Drives card's warning and "Drive C: has errors"); no low memory notice is sent for it.
- `PULSE_NOAPPS=1` makes the reader report no apps, to see the "Reading apps..." row.
- `PULSE_MEM_PCT=<0 to 100>` replaces the memory percent the low memory alert sees and shortens its waits (3 s of holding, nothing in the first 4 s, 20 s between notifications), so the alert can be triggered on purpose.
  The alert still has to be on in Settings (it is by default) and the level at or below the forced percent.
  It counts as a test run, so it never touches the Run key.
  A notification it sends is also logged as one line (`sent ...` or `refused ...`) in `alert.log` next to `settings.json`, since a toast can be hidden by Do Not Disturb or a full-screen app.
- `PULSE_SETTINGS_DIR=<folder>` keeps `settings.json` in that folder instead of `%APPDATA%\Pulse` (test runs use it).
- `PULSE_INSTANCE_NAME=<name>` gives a test run its own single-instance name, so it never pokes the real panel.
- `PULSE_AUTOSTART_NAME=<name>` names the Run-key value a test run would write.
- `PULSE_UPDATE_FEED=<address>` makes any copy check that feed for updates (2 s after start, then once a day) and act on it as [Updates](RELEASING.md#updates) says; without it only the installed `Pulse.exe` checks.
  A release build accepts only `https:` feeds; a `test-updates` build also accepts `http://127.0.0.1`.
  The updater's folder is then `<PULSE_SETTINGS_DIR>\update` when that is set.
- `PULSE_DEMO_UPDATE=idle|off|checking|uptodate|checkfailed|available|staging|staged|downloading|failed` shows that state of the update row in any build, to picture it; nothing is checked or installed.
- With any of `PULSE_SAMPLE`, `PULSE_SHOW`, `PULSE_SELFTEST`, `PULSE_MEM_PCT`, `PULSE_SETTINGS_DIR` or `PULSE_INSTANCE_NAME` set, the app does not bring the Run key in line with the setting at start.
  Neither does any exe not named `Pulse.exe` (development builds are `pulse-native.exe`).
  The check at start never takes the Run value over from another existing copy of Pulse; the Settings switch and the tray item write it for the running exe.
- `scripts/measure.ps1` gives every start its own `PULSE_SETTINGS_DIR` (with the test shortcut Ctrl+Shift+F20), `PULSE_INSTANCE_NAME` and `PULSE_AUTOSTART_NAME`.
- `--quit` as an argument asks the running app to quit and exits (0 when it is gone, 1 after 5 s); the installer uses it.

## Adding a card

1. The figures: add what the reader must give to `Snapshot` in `crates/pulse-readings` (`None` when Windows does not give it; read panel-only figures only `with_apps`), and a `Series` per charted reading to `history::Store` (pushed in `Store::push`).
2. The model: a function in `apps/native/src/detail.rs` like `memory`, returning plain strings and the chart from `detail::chart`, with unit tests; add the card to `Card` and `Card::ALL`, and its closed compact height to `dense_height` (the compact panel keeps room for the tallest, `dense_height_max`).
3. The view: a component in `ui/panel.slint` like `MemoryCard` or `ProcessorCard`, built from `CardFrame`, `CardHead`, `HistoryChart`, `LegendItem`, `GrowLine`, `CoreBars`, `MoreRow`, `CardTable` and `CardCaption`; its data struct; an instance in the panel's scrolling area next to `mem` and `cpu`, with its `join-x` and `join-w` under its tile; and `card-target` and `card-more-top` taking its height and its More row.
   A card of the bottom row (Graphics 3, Drives 4, Network 5) is built like `GraphicsCard` instead: its `CardFrame` has `join: 0px` (the panel draws its joiner), it goes in `low-scroll` under its own comment, and it sets the three lines of its block (`gpu-low-full`, `-more-top`, `-prev-top`, positions from its own top, gated by its number); its compact height counts the joiner too.
   Its `full-h` is its own height (`body.preferred-height`), and it takes `extra-h: root.low-extra`, the room beyond that height which keeps the list above on whole rows: its body is `body.preferred-height + root.extra-h` tall with `alignment: stretch` (the frame's `body-h`, and the layout's own `height`, which must be set: a layout left alone in a plain rectangle keeps its preferred height), and only its chart stretches (`preferred-height`/`min-height` its own height, `max-height` a large constant (said outright: a box without one takes its chart's own height as its largest, and one made from `extra-h` loops through `full-h`), `HistoryChart.view-h` its own plot height), so the room is never a blank band.
   A low card with More may also give its rows: a `public pure function row-stop(limit: length) -> length` returning the top of its last whole row at or before `limit`, and the fourth line of its block (for example `gpu-low-row-stop: root.card == 3 ? gpu.row-stop(root.low-need) : -1px`); More's reveal then stops on that row with the card's end at its bottom edge and no empty room under it. A card without it keeps the older stop, with room added under its end.
   Two links show as icons through `CardHead`'s `icon1`/`name1` and `icon2`/`name2` (`key1`/`key2` name their tips for `PULSE_TIP`); the second link is `card-link-alt`.
   Anything that needs a tip uses the shared parts (see [Tips](FEATURES.md#tips)), never one of its own.
   A bar in a card draws its empty part in `Theme.track` (so does a legend swatch for that part), never `Theme.line`, which is nearly the card's own color.
4. The tile: `tappable: root.cards-tappable` (off while Settings is open), `open` and `clicked => { root.card-toggled(N) }` (a bottom tile and its compact small tile, a `Cell`, both); in `app.rs`, `card_view` (a `CardView` of its own) and `card_link` (and `card_link_alt`) handle the new `Card`.
5. Pictures: add cases to `scripts/shots-cards.json` (a case may carry a `settings` object, written as `settings.json` before the start) and a `PULSE_OPEN` word in `logic::parse_open`, and add the word to `PULSE_OPEN` in the list under [Test switches](#test-switches).
