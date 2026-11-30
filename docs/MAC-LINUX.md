# Pulse on macOS and Linux

**Paused (2026-11-29).**
The owner put Pulse on macOS and Linux on hold after reading this plan: Pulse stays Windows only, and a Mac or Linux version is made when people ask for it.
This plan is kept for that day.
Its open choice comes first then: Tauri, as decided below, needs the whole panel written again, while the Slint panel already runs on both systems (see "Surprises" and decision 1).

This is the plan for offering Pulse on macOS and Linux next to the Windows app.
It is a plan, not the build: nothing here is done yet unless it says so.

The owner's decision of 2026-11-29:

- Windows keeps the native Slint Pulse, and it stays the Windows release.
- macOS and Linux get a Tauri version, so there is no separate native Mac or Linux app to build.
- The parked Tauri webview shell (branch `spike/webview`, tag `parked/webview`) is the starting point for the window.
- All three systems are offered, even where a feature has to change shape on the other two ("I don't know how a pulse necessarily translates to the other ones, but it should").

File references are to main as of d92d339 (version 0.6.0).
If main has moved when you start a lane, check the references you rely on first.
The decisions still open are in "Decisions for the owner" at the end, each with a recommendation.

## Where things stand

- `crates/pulse-readings` reads the machine on Windows only.
  `system()` returns the real reader on Windows and the deterministic `Sample` everywhere else (`crates/pulse-readings/src/lib.rs`).
  The pure parts (grouping, the WSL parsing and labelling, the dev server rules, the drive and card choices, network deltas, icon scaling) already build and test on Linux.
- `crates/pulse-platform` has the settings file, the global shortcut, start with Windows and single instance.
  Every piece has a harmless do-nothing fallback off Windows, so the crate builds and its pure parts (settings, shortcut parsing) test on Linux.
- `apps/native` is the Slint shell.
  `main.rs` compiles `app.rs`, `notice.rs` and `win.rs` only on Windows; the rest (`view.rs`, `alert.rs`, `logic.rs`, `sessions.rs`, `record.rs`, `tray.rs`, `marks.rs`) is plain code with no toolkit or Windows types, unit tested on any machine.
  `view.rs` alone is 3,544 lines: it turns a `Snapshot` into every string, color and sparkline the panel shows (`view::build`, `view::View`).
- The parked webview shell (`apps/webview` on `parked/webview`, 7aa3d19, 2026-11-25) is a Tauri 2.11 app: `src/main.rs` (571 lines: tray, show and hide, the reader thread, WebView2 memory trimming) and `ui/` (`app.js` 167 lines, `style.css`, `index.html`, Inter and Space Grotesk as woff2).
  It is from version 0.1 of the panel: it has none of what came after (compact view, Settings, the WSL sessions and dev servers, the low memory alert, several drives and cards, tile choices).
  So it gives the Tauri wiring (config, capabilities, events, the tray) and not the panel.
- CI (`.github/workflows/ci.yml`) runs fmt, clippy, tests and a release build on Windows, and the pure tests plus the dash check on Linux.
  Nothing runs on macOS.

## 1. Feature by feature

Each feature is marked "same", "reduced" (and how) or "not on that system".
"Same" means the panel shows the same thing with the same rules; the figure comes from that system's own source, so it matches that system's own monitor (Activity Monitor, GNOME System Monitor, `free`, `df`), not Task Manager.

### The base crate

`sysinfo` 0.40 (0.40.4 is the newest seen in the local registry) is the base for both systems.
What it covers, checked in its source:

- Processor: whole-machine use (`global_cpu_usage`) and per process (`cpu_usage`, a percent of one core, so it is divided by the logical cores to match Pulse's share of the machine), logical cores, uptime.
- Memory: total and used.
  On Linux used is `MemTotal - MemAvailable` (what `free` shows).
  On macOS it is app memory plus wired plus compressed (`internal - purgeable + wire + compressor` pages), which is Activity Monitor's "Memory Used".
- Processes: name, exe, command line, parent, start time, working folder, memory, processor.
  Memory is the resident size on both systems (`statm` on Linux, `pti_resident_size` on macOS), which is not Windows' private working set (see "Top apps").
- Disks: mount point, file system, total and available space, removable or not, and read and write bytes since the last refresh (`/proc/diskstats` on Linux, `IOBlockStorageDriver` statistics on macOS).
- Networks: bytes in and out per interface (no interface type, so Pulse filters them itself).
- GPUs (the `gpu` feature): name, vendor, busy percent and dedicated video memory.
  Linux: AMD from sysfs (`gpu_busy_percent`, `mem_info_vram_used`, `mem_info_vram_total`), NVIDIA through NVML (`libnvidia-ml.so.1`, loaded at run time), other cards through Vulkan with no busy figure.
  macOS: busy percent from `IOAccelerator`'s `PerformanceStatistics` ("Device Utilization %"); video memory is always `None` (shared memory).
- No battery: Pulse reads it itself (see "Battery").

`sysinfo` is a dependency only under `cfg(not(windows))`, so the Windows reader keeps its own calls ("no process handles, no sysinfo", `win.rs`) and its memory.

### Processor

- macOS: same, from `sysinfo` (`host_processor_info` deltas).
- Linux: same, from `sysinfo` (`/proc/stat` deltas).
- The sparkline, the "restart?" hint after 9 days of uptime and the warning colors use the shared view code unchanged.

### Memory

- macOS: same figure as Activity Monitor's "Memory Used" over physical memory.
  macOS keeps memory full on purpose (file cache, compression), so a high percent is normal there; see decision 9 for the alert.
- Linux: same, from `MemTotal - MemAvailable` over `MemTotal`, as `free` and GNOME System Monitor show it.

### Top apps with icons

- macOS: reduced.
  - Grouping: a process inside an app bundle belongs to the outermost `.app` in its exe path, so "Google Chrome Helper (Renderer)" counts towards Google Chrome, as on Windows where the group is the exe name.
    A command-line program (node, python, a shell) is grouped by exe name.
  - Name: the bundle's `CFBundleDisplayName` or `CFBundleName` from its `Info.plist`; the exe name otherwise.
  - Memory: `phys_footprint` from `proc_pid_rusage` (what Activity Monitor's "Memory" column shows, the closest match to a private working set), readable for the user's own processes.
    Other users' and the system's processes fall back to the resident size where it can be read and are left out where it cannot.
    So system daemons can be missing or larger than Activity Monitor shows; the user's apps are right.
  - Icons: the bundle icon through `NSWorkspace iconForFile:` (the `objc2-app-kit` crate), drawn at the panel's pixel size into RGBA, cached per path as on Windows (`known.rs`).
    A program without a bundle takes the product mark from `apps/native/assets/marks` when it has one (node, python, bun, deno, docker), else the colored letter tile.
- Linux: reduced.
  - Grouping: first by the app's systemd scope or cgroup, which names the desktop entry on GNOME and KDE (`app-gnome-firefox-12345.scope`, `app-flatpak-<id>-<n>.scope`, `snap.<name>.<app>`), then by exe name.
  - Name: the desktop entry's `Name` (`/usr/share/applications`, `~/.local/share/applications`, the Flatpak and Snap export folders); the exe name otherwise.
  - Memory: USS (`Private_Clean + Private_Dirty` from `/proc/<pid>/smaps_rollup`), the same idea as Windows' private working set, read for the user's own processes and only while the panel is open (`with_apps`).
    Other users' processes, whose `smaps_rollup` cannot be read, use the resident size from `statm`.
    Summed resident sizes overcount programs with many processes (a browser), which is why USS is used where it can be.
  - Icons: the desktop entry's `Icon`, looked up in the current icon theme (the `freedesktop-icons` crate), PNG or SVG.
    The webview draws an SVG itself, so nothing rasterizes it in Rust.
    A program with no desktop entry gets a product mark or the letter tile, as on macOS.
- Processor sort and memory sort: same on both.

### The WSL row

- macOS and Linux: not on that system.
  There is no virtual machine whose memory hides the Linux programs: on Linux and macOS the agents, dev servers and their helpers are ordinary processes of the machine.
- What replaces it: a "Coding agents" row in Top apps (group id `dev`), shown only while at least one coding-agent session or dev server runs.
  - It is a row with sub items exactly like "WSL (Linux)" today: a chevron, open and closed per view, kept in `groups_open` under its own id (no new setting).
  - Closed, it reads "5 agents · 3 dev servers"; zero parts are left out, as on Windows.
  - Open, it lists the sessions (the same session rows, folding into "Claude Code · 9 idle" past four, busy dot, folder name, run time) and then the dev servers (the program's label with its port, ":3000" or ":8000 +1").
  - Its figure is the sum of what it lists, and those processes are taken out of the other Top apps groups, so nothing is counted twice (a dev server run by `node` is in this row, not in a "node" row).
  - The terminal or editor the agent runs in keeps its own row.
- On Windows nothing changes: the WSL row stays as it is.
  The same rules could later mark coding agents that run natively on Windows (outside WSL), which Pulse does not show today; that is out of scope here.

### Coding-agent sessions and dev servers

- Linux: same rules, from local sources.
  The WSL query reads `ps`, `/proc/<pid>/stat`, the working folders and `ss -ltnpH` inside WSL; on Linux the reader reads the same facts directly: `sysinfo` for parent, start time, command line and working folder, and `/proc/net/tcp`, `/proc/net/tcp6` and `/proc/<pid>/fd` for listening sockets and their processes.
  No shell is started, so the quoting limits that made `ss` the choice for `wsl.exe` do not apply.
  As in WSL, only the user's own processes and sockets are seen, so the count is of the user's own servers.
- macOS: same rules.
  Parent, start, command line and working folder from `sysinfo` (`proc_pidinfo`); listening TCP sockets and their processes from `libproc` (`proc_pidfdinfo` with `PROC_PIDFDSOCKETINFO`, what `lsof` uses), for the user's own processes.
- The labeller (`AGENTS`, `AGENT_PACKAGES`, `EDITOR_DIRS` in `wsl.rs`), the session rule, the busy hysteresis (10 and 4 percent of a core) and the dev server rule (`servers.rs`) are the same code on all three systems.
  `SYSTEM_FOLDERS` and `TOOL_HOMES` gain the macOS folders (`/System`, `/Library`, `/Applications`, `/opt/homebrew`, `~/Library`) so a daemon or an installed tool is never counted.

### Graphics and video memory

- macOS: reduced.
  - Busy percent: `IOAccelerator` "Device Utilization %" through `sysinfo`; one card on Apple silicon, the discrete card (and the built-in one) on an Intel Mac.
  - Video memory: Apple silicon has no dedicated video memory, so the second line shows what the card has in use from `PerformanceStatistics` ("In use system memory"), for example "2.1 GB in use", with no total.
    The `Gpu` fields allow this already (`mem_used` set, `mem_total` `None`); the view's text for it is new (`video_memory` in `view.rs`).
  - Kind of work: not reported, so no muted word after the percent (the view already omits it when `lead` is `None`).
- Linux: reduced.
  - AMD (amdgpu): busy percent and video memory, same as Windows apart from the kind of work.
  - NVIDIA (proprietary driver): busy percent and video memory through NVML; without the driver's library, "Not reported".
  - Intel and others: no busy figure from `sysinfo`, so "Not reported" (never 0%).
  - Kind of work: the DRM `fdinfo` keys (`drm-engine-render`, `drm-engine-compute`, `drm-engine-video`, `drm-engine-copy` and amdgpu's `gfx`, `compute`, `dec`, `enc`, `dma`, in `/proc/<pid>/fdinfo`) give per-engine use per process, the same model as Windows' engine counters, and they would also give Intel cards a busy figure.
    Reading them walks every process's open files on every refresh, the cost the README already accepts for Windows' engine counters; it is a lane of its own after the first release (`linux-gpu-engines`), skipped when the Graphics tile is hidden (`Wanted::graphics`).
- Favorite card, Automatic choice (most video memory) and the card list: same; on a Mac with no total memory every card counts as having none, so Automatic picks the busier one, then the first.

### Drives

- macOS: reduced.
  - Which drives: local volumes that are not removable, network or read-only system snapshots: the system volume (named by its volume name, "Macintosh HD") and other internal or external fixed disks under `/Volumes`.
    APFS shows the system and its data volume (`/` and `/System/Volumes/Data`) as two mounts of one container: Pulse shows one drive.
    The other system volumes (`/System/Volumes/VM`, `Preboot`, `Update`, `xarts`, `iSCPreboot`, `Hardware`) and disk images are left out.
  - Free space: the space available for important use (`NSURLVolumeAvailableCapacityForImportantUsageKey`, which counts purgeable space as free, as Finder does), not `statfs`'s smaller figure.
  - Speed: per physical disk (`IOBlockStorageDriver`), so volumes of one disk show that disk's speed.
- Linux: reduced.
  - Which drives: mounted local block-device file systems (ext4, btrfs, xfs, f2fs, ntfs, exfat, vfat and the like) that are not removable (`/sys/block/<dev>/removable`).
    Left out: `tmpfs`, `overlay`, `squashfs` (every Snap is one), network file systems (nfs, cifs, sshfs and other FUSE mounts), bind mounts, and a second mount of one device (btrfs subvolumes such as `/` and `/home` on one disk show once, by device id).
  - Name: the mount point ("/", "/home", "/mnt/data") and the file system label as the label.
  - Speed: per block device from `/proc/diskstats`.
- The drive list is read again every 30 seconds, the favorite is saved by name, Automatic is the system drive (`/` on Linux, the system volume on macOS, from `system_drive()`, which returns `None` off Windows today), and a nearly full drive overrides the favorite: same, from the shared code.

### Network

- macOS: same, from `sysinfo` byte counters over real adapters: `en*` interfaces that are up, leaving out `lo0`, `utun*` (VPNs, iCloud Private Relay), `awdl*`, `llw*`, `bridge*`, `gif*`, `stf*`, `anpi*`.
- Linux: same, from interfaces with a device behind them (`/sys/class/net/<if>/device`), leaving out `lo` and virtual ones (`/sys/devices/virtual/net`: docker, veth, bridges, tun and tap, WireGuard, Tailscale).
- The rule which interfaces count is a pure function per system next to `net.rs`, tested with interface lists.

### Battery

- macOS: same, from `IOPSCopyPowerSourcesInfo` (IOKit power sources: charge and whether the charger is connected) through `objc2-io-kit`, which `sysinfo` already brings in.
- Linux: same, from `/sys/class/power_supply`: batteries (`type` "Battery", `scope` not "Device", so a wireless mouse is not a battery) with `energy_now` and `energy_full` (or `charge_*`) summed when there are two, and `online` of the mains supply.
- A desktop with no battery has no Battery tile, as on Windows.

### Low memory alert

- The rules (`alert.rs`: 30 seconds above the level, nothing in the first minute, 3 points below and 10 minutes between) are the same code everywhere.
- macOS: reduced.
  - The notice goes through `UNUserNotificationCenter` (the `objc2-user-notifications` crate); macOS asks the user once to allow notifications, and Focus modes silence it as Do Not Disturb does on Windows.
    It needs the app to run from its bundle with an identifier; an ad-hoc signature is expected to be enough, to be confirmed on a real Mac.
  - A click on the notice reaches the app through the notification center's delegate, which opens the panel.
  - The level itself needs a different rule on macOS (decision 9).
- Linux: same, as a desktop notification over D-Bus (the `notify-rust` crate, the freedesktop notification spec) with a default action, so a click opens the panel on GNOME, KDE and the others that support actions; where actions are not supported the notice still shows and the click does nothing.
  Do Not Disturb on GNOME and KDE hides it, as on Windows.
- `apps/native/src/notice.rs` is already the one place that shows a notice, so each system supplies its own `show` and `on_click`.

### Start at sign-in

- macOS: same, as a login item through `SMAppService.mainApp` (`objc2-service-management`, macOS 13 and later), which appears in System Settings, General, Login Items.
  For an ad-hoc signed app that registration may be refused; the fallback is a LaunchAgent (`~/Library/LaunchAgents/dev.n8builds.pulse.plist`).
  The Settings row says "Open at login", Apple's wording.
- Linux: same, as an XDG autostart entry (`~/.config/autostart/pulse.desktop`) honored by GNOME, KDE, XFCE, Cinnamon and the others.
  For an AppImage the entry names the AppImage's own path (`$APPIMAGE`), so moving the file breaks it; Pulse checks it at start and offers to fix it, the way the Windows check compares the Run value with the running exe (`autostart::registered`, `ThisCopy` or `OtherCopy`).
  The Settings row says "Start at sign-in".

### Global shortcut

- macOS: same, through the `global-hotkey` crate (Carbon `RegisterEventHotKey`), which needs no accessibility permission.
  The default stays Alt+Shift+P, shown as ⌥⇧P (decision 10).
- Linux on X11: same, from `global-hotkey` (`XGrabKey`).
- Linux on Wayland: reduced.
  Wayland lets no app grab keys; the GlobalShortcuts portal (`org.freedesktop.portal.GlobalShortcuts`, through the `ashpd` crate) is the way, on KDE Plasma 5.27 and later, GNOME 48 and later and Hyprland.
  With the portal the system asks the user to confirm or pick the keys in its own dialog, so Settings shows "Change in system settings" in place of the recorder.
  Without the portal, Settings shows the command to bind by hand (`pulse --toggle`, sent to the running copy through single instance) and where the desktop's custom shortcuts are.
- Parsing, the recorder's rules (`record.rs`) and the saved `hotkey` and `hotkey_last` fields are shared.

### Tray icon with live bars

- The picture is `tray.rs` (two bars on a dark rounded square, quantized so it is redrawn only when it changes), shared.
- macOS: same, as a menu bar status item; a click opens the panel under it, placed from the icon's rectangle in the click event.
  Pulse runs as an accessory app: no Dock icon, no entry in the app switcher, like the Windows tool window.
  The tooltip shows on hover as on Windows.
- Linux: reduced.
  - The tray is a StatusNotifierItem, which KDE, XFCE, Cinnamon, MATE, Budgie and Ubuntu's GNOME (its AppIndicator extension is on by default) show.
    Stock GNOME (Fedora Workstation, Debian's GNOME) shows no tray icons without the "AppIndicator and KStatusNotifierItem Support" extension; see "With no tray" below and decision 7.
  - A left click opens the panel where the host sends the SNI `Activate` call (KDE and the AppIndicator extension do); elsewhere the icon's menu has "Open Pulse" first.
  - The tooltip shows on KDE; GNOME's extension shows none.
  - Placement: on X11 the panel is placed by the click position `Activate` carries, else at the corner of the work area nearest the panel's edge of the screen; on Wayland the compositor places it (see "Wayland").
- The tray uses `tray-icon` 0.27, the crate and version the Windows shell already uses, with its `ksni` backend on Linux (StatusNotifierItem straight over D-Bus): it sends the picture as pixels, gives click events and a tooltip, and needs no GTK or appindicator library.
  Tauri's own tray (`tray-icon` 0.25 on libappindicator, which raises no click events, shows no tooltip and writes every icon change to a PNG file) is not used: the Tauri `tray-icon` feature stays off.

#### With no tray

When no StatusNotifierItem host is on the bus (`org.kde.StatusNotifierWatcher` missing), Pulse opens the panel as an ordinary window from its launcher entry, keeps running in the background, and shows once a notice naming the extension.
The shortcut and `pulse --toggle` still open and close it.

#### Wayland

- On Wayland an app cannot place its own window or show it without focus.
- Pulse runs through XWayland when it is there (it sets `GDK_BACKEND=x11` before GTK starts), so placement, show without activating and hide on blur work as on X11.
  The global shortcut still needs the portal there, because an X11 grab sees keys only while an X11 window has focus.
- Without XWayland it runs as a Wayland window, the compositor places it (usually centered), and it hides on blur.
- WebKitGTK on some Wayland and NVIDIA setups draws a blank window; the known workaround (`WEBKIT_DISABLE_DMABUF_RENDERER=1`) is set when Pulse detects the NVIDIA driver, and the risk is in "Risks".

### Compact view

- macOS and Linux: same; the compact layout, its heights (`view::compact_height`, `COMPACT_MAX_H`) and its one-line Settings form come from the shared view code; the page draws them.

### Settings

- macOS and Linux: same rows, with these differences:
  - "Start with Windows" says "Open at login" on macOS and "Start at sign-in" on Linux.
  - The shortcut row on Wayland is reduced as above.
  - "About Slint" is only in the Windows build, the only one that uses Slint.
  - Appearance (System, Light, Dark): System follows macOS's appearance, and on Linux the portal's color scheme (GNOME 42 and later, KDE), which WebKitGTK passes to `prefers-color-scheme`.
    On a desktop with neither, System means light.
- The settings file: `~/Library/Application Support/Pulse/settings.json` on macOS, `$XDG_CONFIG_HOME/pulse/settings.json` (normally `~/.config/pulse`) on Linux, with the same fields and the same `PULSE_SETTINGS_DIR` override.

### The test hooks

The `PULSE_*` hooks in the README (`PULSE_SAMPLE`, `PULSE_SHOW`, `PULSE_THEME`, `PULSE_VIEW`, `PULSE_OPEN`, `PULSE_STRESS`, `PULSE_DRIVES`, `PULSE_GPUS`, `PULSE_SELFTEST` and the rest) work the same in the Tauri shell, because most of them act on the snapshot or the view model, which are shared.
`PULSE_SELFTEST` writes `{"shell":"tauri",...}`.
`PULSE_WSL_OPEN` also sets the "Coding agents" row.
`PULSE_RENDERER` and `PULSE_NOTRIM` are Windows only.

### The verdicts

| Feature | macOS | Linux |
|---|---|---|
| Processor | same | same |
| Memory | same (Activity Monitor's "Memory Used") | same (`free`) |
| Top apps | reduced: bundle grouping; own processes by footprint, system ones may be missing | reduced: scope grouping; own processes by USS, others by resident size |
| App icons | same for apps; marks or letter tiles for command-line programs | reduced: only apps with a desktop entry and a theme icon |
| WSL row | not on that system; "Coding agents" row instead | not on that system; "Coding agents" row instead |
| Coding-agent sessions and dev servers | same rules, own processes | same rules, own processes |
| Graphics | reduced: busy only, memory in use with no total, no kind of work | reduced: AMD and NVIDIA busy and memory, Intel "Not reported", no kind of work until `linux-gpu-engines` |
| Drives | reduced: volumes, one APFS system drive, speed per disk | reduced: mount points, speed per block device |
| Network | same | same |
| Battery | same | same |
| Low memory alert | reduced: a level rule of its own (decision 9), click to be confirmed | same (click where the desktop supports actions) |
| Start at sign-in | same (login item, LaunchAgent fallback) | same (XDG autostart) |
| Global shortcut | same | same on X11; reduced on Wayland (portal, or a command to bind) |
| Tray icon with live bars | same | reduced: needs an SNI host (stock GNOME needs an extension); click and tooltip vary |
| Panel placement and hide on blur | same | same on X11 and XWayland; reduced on pure Wayland |
| Compact view | same | same |
| Settings | same, with Mac wording | same; shortcut row reduced on Wayland |
| Light, dark, system | same | reduced: System needs the portal's color scheme |

## 2. Architecture

### The shape

```
crates/pulse-readings    Snapshot, Source, the pure rules; readers: win (today), macos, linux (new)
crates/pulse-platform    settings, shortcut, sign-in, single instance, notices; win (today), macos, linux (new)
crates/pulse-view        the view model and the pure app logic, moved from apps/native/src (new)
apps/native              the Slint shell, Windows only, unchanged in behavior
apps/tauri               the Tauri shell, macOS and Linux only (new, from parked/webview)
```

The three crates are shared by both shells.
Each shell only draws the view model, carries the user's clicks back, and owns its window and event loop.

### The readings: one layer, one reader per system

- `pulse-readings` keeps `Snapshot`, `Source`, `Wanted`, `Sample` and every pure rule where they are.
- New modules `macos/` and `linux/` are compiled only on their systems (`#[cfg(target_os = ...)]`), as `win.rs`, `perf.rs`, `cards.rs` and `icon.rs` are only on Windows.
  `system()` gains one arm per system; Windows' arm is unchanged.
- The part both new readers share (the `sysinfo` calls for processor, memory, processes, disks and networks) is one module, `unix/`, used by both.
  What differs (process memory, grouping, names and icons, which drives and interfaces count, graphics, battery, listening sockets) is in each system's folder.
- The WSL code is split into what reads WSL and what decides.
  Today `wsl::build` takes `ps` text and `/proc` dumps (`wsl::Reading`).
  The split adds a neutral process table (`ProcRow`: pid, parent, start, memory, processor share, `comm`, command line, working folder) and a neutral listener list; the WSL query parses its output into them, and the macOS and Linux readers fill them directly.
  `build`, `find_servers` and the labeller then work on the table, the same code for all three.
  The new module name is `agents` (the sessions and dev servers); `wsl` keeps only the query and its parsing.
- `Wsl` stays the WSL type, and a new `Snapshot::dev: Option<Dev>` (sessions plus dev servers, with ports) carries the "Coding agents" row on macOS and Linux.
  On Windows `dev` is always `None` and `wsl` is filled as today.
- Every new reader honors `with_apps` (no per-process scan while hidden) and `Wanted` (no graphics counters while the tile is hidden), as the Windows reader does.

What keeps Windows the same:

- No Windows file changes behavior: the readers are new files, and the WSL split is checked by a golden test that feeds recorded WSL output (from the owner's PC, with names made up as in the README's table) through the old and the new code and compares the `Wsl` they return, field by field.
- `sysinfo`, `objc2-*`, `libproc`, `freedesktop-icons`, `notify-rust`, `ashpd` and `global-hotkey` are dependencies only under `cfg(not(windows))`, so the Windows build compiles none of them.
- A CI check compares `cargo tree -p pulse-native --target x86_64-pc-windows-msvc -e normal` with main's, so a lane that changes the Windows dependency tree fails unless it says why.
- The lanes that touch Windows code end with `scripts/measure.ps1` and `scripts/shots.ps1` runs on the owner's PC (by the orchestrating session, which may run them; agents do not touch his desktop) showing the same memory within noise (about 7 MB hidden, about 12 MB open) and pixel-identical screenshots on the sample readings.

### The view model: one source of the figures

- `crates/pulse-view` takes the pure modules out of `apps/native/src`: `view.rs`, `alert.rs`, `logic.rs`, `sessions.rs`, `record.rs`, `tray.rs` and `marks.rs`, with their tests.
  The move is a move: the code and its tests stay as they are, `apps/native` imports them from the crate, and nothing in the Windows exe changes but the crate it comes from.
- The view types (`View`, `AppView`, `Tiles`, `ListRow`, `Status`, `Bottom`, `BatteryView` and the rest) derive `serde::Serialize`.
  A derive that is never called adds nothing to the Windows exe.
- The words that differ by system ("Start with Windows", the shortcut's key names, "WSL (Linux)" or "Coding agents") come from one `Os` value the shell passes in, so a Windows build passes `Os::Windows` and gets today's strings, checked by the existing tests.
- Each shell then does only this:
  - the Slint shell copies `View` into Slint properties (what `app.rs` does today, unchanged);
  - the Tauri shell sends `View` as JSON to the page on every refresh while the panel is shown, and the page sets text, classes and widths from it, computing nothing.
- Because both shells take every figure, string, color choice, row order, fold and height from `view::build`, the screens show the same figures by construction, and a change to a rule is made once.
- The TypeScript types of the page are generated from the Rust types (`ts-rs`) into `apps/tauri/ui/view.d.ts`, and CI fails when the generated file is not current, so the page and the model cannot drift.

### The platform pieces

`pulse-platform` gains `macos` and `linux` arms for each piece, behind the same functions the Windows shell calls today:

| Piece | macOS | Linux |
|---|---|---|
| `settings_path` | `~/Library/Application Support/Pulse` | `$XDG_CONFIG_HOME/pulse` |
| `single` (one copy, `--quit`, `--toggle`, show) | a lock file with `flock` plus a Unix socket in the user's temporary folder | the same, in `$XDG_RUNTIME_DIR` |
| `autostart` | `SMAppService`, LaunchAgent fallback | `~/.config/autostart/pulse.desktop` |
| `hotkey` | `global-hotkey` | `global-hotkey` on X11, the GlobalShortcuts portal on Wayland |
| `notice` (moved from `apps/native/src/notice.rs`) | `UNUserNotificationCenter` | D-Bus notifications |

These are written against the system, not against Tauri, so the Tauri shell stays thin and the pieces would serve any other shell too.
Tauri's plugins for the same jobs (`autostart`, `global-shortcut`, `notification`, `single-instance`) are not used: they lack what Pulse already does on Windows (telling this copy's sign-in entry from another copy's, click-to-open notices on macOS, a `--quit` the installer can call, the Wayland portal).
The one ordering rule: on macOS the hotkey manager and the tray are created on the main thread, inside the event loop's start.

### Bringing back the Tauri shell

1. Take `apps/webview` from `parked/webview` (`git checkout parked/webview -- apps/webview`), renamed `apps/tauri`, and nothing else from that branch: its changes to `crates/pulse-readings` are older than main's and are dropped.
2. Remove what was only for WebView2: `memory_target`, `suspend_webview`, `trim_host`, `make_tool_window` and the `webview2-com`, `windows-core` and `windows-sys` dependencies.
3. Make the whole app compile only off Windows: its `main` prints a line on Windows, as `apps/native` does off Windows, and every Tauri dependency is under `cfg(not(windows))`.
   The Windows CI job and Windows builds then never compile Tauri or WebView2.
4. Give it a Cargo workspace and lockfile of its own (`apps/tauri/Cargo.toml` as a workspace root, excluded from the root workspace, path dependencies on the three crates).
   Tauri's large dependency tree then never moves a version in the root `Cargo.lock` that the Windows exe uses; N8 Tray's native shell took the same step for the same reason (its D-entry on `tray-icon` and GTK).
5. Update Tauri to the current 2.x (2.12.7 is the newest in the local registry), turn its `tray-icon` feature off, and use `tray-icon` 0.27 directly (`ksni` on Linux).
6. Replace the page (`ui/`) with the full panel drawn from `View` (see "Look").
7. The window: 380 wide, the height from `view::view_height`, no decorations, transparent with rounded corners (on macOS a transparent window needs Tauri's `macOSPrivateApi`, acceptable outside the Mac App Store), hidden from the taskbar, shown without activation where the system allows, hidden on blur with the same 300 ms reopen guard as the Windows shell (`REOPEN_GUARD` in `app.rs`).
8. Memory while hidden: WebView2's trimming is gone, and WKWebView and WebKitGTK keep their web processes.
   The shell destroys the webview after the panel has been hidden for a while and builds it again on the next open; the delay is set from measurements (decision 11).
9. The page talks to Rust only through Tauri events and commands with ids and indexes, never paths or URLs, as the parked shell did (`capabilities/main.json`); the CSP stays `default-src 'self'`.

The commands mirror the Slint callbacks one for one (`sort-picked`, `view-toggled`, `group-toggled`, `tile-toggled`, `drive-picked`, `card-picked`, `star-clicked`, `low-mem-toggled`, `low-mem-level-picked`, `autostart-toggled`, `refresh-picked`, `shortcut-toggled`, `appearance-picked`, `close-clicked`, `settings-shown`, `settings-hidden`, in `apps/native/ui/panel.slint`), and each calls the same handler logic.
That logic (what a click does to the settings, the picks and the alert) lives partly in `logic.rs` and partly in `app.rs`; the parts of `app.rs` with no Slint or Win32 in them move into `pulse-view` as a `Controller` in lane `controller`, so both shells call one implementation.

### What is shared and what is duplicated

Shared, written once:

- the snapshot, every reading rule, the WSL-or-local agent and dev server rules;
- the view model: every string, number format, color choice, row, fold, height and the tray picture;
- the app's decisions: the alert, the recorder, the click and reopen rules, the settings and their file;
- the platform pieces behind one interface.

Duplicated, once per shell:

- the drawing: `apps/native/ui/panel.slint` (3,357 lines) and `apps/tauri/ui` (HTML, CSS and TypeScript);
- the wiring of events, the window's life and placement, and the tray's menu;
- the Windows-only code (`win.rs`, the Skia renderer setup) and the macOS and Linux window code.

The drawing is the one real duplicate: every visual change to the panel is made twice from then on, and the picture comparison (below) is what keeps the two in line.

## 3. Look

The goal: the Mac and Linux panel looks like the Windows one as closely as the webview allows.

### Same inputs

- Tokens: the colors of `Theme` and the sizes of `Metrics` in `panel.slint` become CSS custom properties.
  A test parses both files and fails when a color or a size differs, so a change to one without the other is caught (no generated file is added to the Windows build).
- Fonts: Inter 400, 500 and 600 and Space Grotesk 700, the same files as `apps/native/fonts`, embedded in the page as woff2 (the parked shell already did this), never the system's.
- Icons: the same SVGs as `apps/native/ui/*.svg` and `apps/native/assets/marks`, used as files.
- Sizes: 380 px wide, rows, gaps and the expanded height (580) from `Metrics`, heights from `view::view_height`.

### What cannot match exactly

- Text is rasterized by Skia on Windows, Core Text on macOS and FreeType on Linux, so glyph edges and a pixel of baseline will differ.
- The window's rounded corners and shadow come from the system's compositor on macOS and Linux; on an X11 desktop with no compositor the corners are square.
- The tray picture differs by size (the macOS menu bar is about 22 points tall).

### How pictures are compared

1. Fixtures: a small tool in `pulse-view` (`examples/dump-views.rs`) builds `View` JSON from `Sample` for every screenshot case the README lists (light and dark, expanded and compact, Settings and its end, the drive and card lists, `PULSE_STRESS`, several drives and cards, the warning colors, a battery).
   The sample is deterministic, so every run gives the same files.
2. Windows reference: a Windows CI job builds the native exe and runs `scripts/shots.ps1` with the same cases on `PULSE_SAMPLE=1` at a scale of 1.0, and uploads the PNGs.
   The runner's pictures, not the owner's PC, are the reference, so they are the same on every run.
3. The page: a Linux CI job loads the panel page in Playwright with each case's JSON in place of the Tauri events, in WebKit (the engine of both WKWebView and WebKitGTK) and Chromium, at 380 px and a scale of 1.0, with the embedded fonts, and saves the PNGs.
4. The real windows: the Linux job also starts the Tauri app under Xvfb with the same hooks and captures its window; the macOS job does the same with `screencapture -l <window id>` where the runner allows it, else it keeps only the page pictures.
5. The comparison (`pixelmatch`, with antialiasing ignored): per case, the share of pixels that differ and a diff image.
   The job fails when a case passes a threshold set from the first clean run (expected to be a few percent, all of it text edges), and always uploads a side-by-side page (Windows, page, real window, diff) for review.
6. For the owner, the side-by-side page is published as a hosted page he can open on his phone, never a local file.

## 4. Builds and releases

### CI

- The existing Windows job stays as it is; it gains the `cargo tree` check.
- The existing Linux job keeps testing the root workspace and gains the new readers' tests (fixture trees for `/proc` and `/sys`).
- A new macOS job (`macos-latest`, Apple silicon) runs fmt, clippy with `-D warnings` and the tests of the root workspace, so the macOS readers and platform pieces compile and test there.
- A new Tauri job on `ubuntu-latest` and `macos-latest` builds and tests `apps/tauri`.
  On Ubuntu it installs WebKitGTK and its build packages (`libwebkit2gtk-4.1-dev`, `libsoup-3.0-dev`, `libjavascriptcoregtk-4.1-dev`, `librsvg2-dev`, `libxdo-dev`, `libdbus-1-dev`); N8 Tray's first Linux release failed on exactly these.
  It runs the app's selftest (`PULSE_SAMPLE=1 PULSE_SELFTEST=1`) under Xvfb on Linux and on the runner's desktop on macOS.
- The look job (section 3) runs on pull requests that touch the page, the view crate or `panel.slint`.
- All on GitHub-hosted runners, as now; the repo is public, so they cost nothing.
- A measuring script for macOS and Linux (`scripts/measure.sh`): the panel's memory hidden and open, summed over the app and its web processes (Linux: PSS from `smaps_rollup`; macOS: `footprint`), and its open time; CI reports it and never fails on it, because runners are not the user's machine.

### Installers

- macOS: a universal `.dmg` (Apple silicon and Intel in one app, Tauri's `universal-apple-darwin` target), the app named `Pulse.app`, identifier `dev.n8builds.pulse`.
- Linux: an AppImage (one file, any distribution, and the format Tauri's updater replaces in place) and a `.deb` for Debian and Ubuntu.
  An `.rpm` costs one more bundle target and can come when someone asks (decision 4).
  The `.deb` declares its run-time packages (WebKitGTK 4.1); the AppImage bundles them.
- Built by Tauri's bundler in the release workflow below; the Windows installer stays `scripts/build-installer.ps1`.

### Signing

The owner has no Apple Developer membership or certificates for now.

- macOS: the app is ad-hoc signed (Tauri's `signingIdentity: "-"`), which Apple silicon needs before it runs any code at all, and is not notarized.
  What a Mac user sees: after download, opening Pulse shows "Apple could not verify 'Pulse' is free of malware".
  Since macOS 15 the right-click Open way round it is gone: the user opens System Settings, Privacy and Security, and clicks "Open Anyway" under the message, then confirms once with their password.
  The other way is `xattr -dr com.apple.quarantine /Applications/Pulse.app` in Terminal.
  The README says both, with the exact wording, as it does for SmartScreen on Windows.
  Without the ad-hoc signature the message is "Pulse is damaged and can't be opened", which reads like a broken download, so the ad-hoc signature is not optional.
  Each build's ad-hoc signature differs, so macOS may ask again for notifications or the login item after an update; to be checked on a real Mac.
- Linux: nothing to sign for users; the AppImage and `.deb` come with a SHA-256 checksum file on the release.

### Auto-update

- macOS and Linux: Tauri's updater (`tauri-plugin-updater`), which downloads, checks a minisign signature against the public key built into the app, and replaces the app bundle or the AppImage.
  The key pair is ours: created with `tauri signer generate` and piped straight into `pass-env set pulse/TAURI_SIGNING_PRIVATE_KEY` (and its password), never printed; the release workflow reads it in a job with no other write access.
  The feed is `latest.json` on the latest release (`https://github.com/n8watkins/pulse/releases/latest/download/latest.json`), with entries for `darwin-aarch64`, `darwin-x86_64` and `linux-x86_64` only.
  An app installed from the `.deb` is not replaced by the updater (to be confirmed against the plugin's current Linux support); it shows "Pulse <version> is available" with a link to the release.
  The app's own download carries no quarantine flag, so an update on macOS does not show the Gatekeeper message again.
- Windows: unchanged (no updater today); the Windows app never reads this feed, because `latest.json` has no Windows entry.

### Versions and releases

- One version line (decision 2): the root workspace version stays the only version, `apps/tauri` takes it from `../../Cargo.toml` (its `tauri.conf.json` names no version of its own), and one GitHub release `v<version>` carries all the files: `Pulse-<version>-setup.exe`, `Pulse_<version>_universal.dmg`, `Pulse_<version>_amd64.AppImage`, `Pulse_<version>_amd64.deb`, checksums, signatures and `latest.json`.
- A round that changes only macOS or Linux still raises the shared version, and the release notes say which systems changed, so a Windows user who updates for nothing is told so.
- The release workflow (`.github/workflows/release.yml`, new) runs when a `v*` tag is pushed: it builds the macOS and Linux bundles, signs the updates, and uploads them to the release with that tag, never replacing a file.
  The owner still creates the release (agents cannot run `gh release create`) and attaches the Windows installer as today.
  Moving the Windows installer build into the same workflow is a separate, later choice and not part of this plan.

## 5. Lanes

One lane is one pull request.
Order and scope only, no time estimates.
Every lane follows the agent-brief playbook's rules, changes no Windows behavior, and ends with the root workspace's fmt, clippy and tests green locally and every CI check green.
Lanes that touch Windows code (`view-crate`, `controller`, `agents-split`, `platform-unix`) also end with the orchestrating session's `measure.ps1` and `shots.ps1` comparison against main.

| Step | Lane | Owns | Runs with | Done when |
|---|---|---|---|---|
| 1 | `view-crate` | `crates/pulse-view` (new), the moved files from `apps/native/src`, `apps/native/Cargo.toml`, the `Os` value | 2, 3 | the moved modules' tests all run in the new crate with the same counts; the Windows exe's `cargo tree` changes only by the new path crate; `shots.ps1` pictures on the sample are identical to main's; `measure.ps1` within noise |
| 2 | `agents-split` | `crates/pulse-readings/src/wsl.rs`, `wsl/servers.rs`, a new `agents` module, `Snapshot::dev`, `Dev` | 1, 3 | the golden test (recorded WSL output through old and new code) gives equal `Wsl` values; `ProcRow` and the listener list are filled by the WSL parser; every existing test passes unchanged |
| 3 | `ci-mac` | `.github/workflows/ci.yml` (a macOS job, the `cargo tree` check) | 1, 2 | the macOS job runs fmt, clippy and the tests of the root workspace and is green; the tree check fails on a test branch that adds a Windows dependency |
| 4 | `controller` | the Slint-free parts of `apps/native/src/app.rs` into `pulse-view` (`Controller`), `app.rs` calling it | 5a, 5b, 5c, 6 | after 1; every Slint callback goes through `Controller`; unit tests cover each handler; Windows pictures and memory as main |
| 5a | `linux-reader` | `crates/pulse-readings/src/{unix,linux}/**`, fixture trees under `tests/fixtures/linux` | 4, 5b, 5c, 6 | after 2; tests over fixture `/proc` and `/sys` trees cover memory, USS, scopes, desktop entries, drives, interfaces, battery, GPU files and listening sockets; a live test on the Linux runner prints a snapshot whose memory, drives and network agree with `free`, `df` and `/proc/net/dev` within stated margins |
| 5b | `mac-reader` | `crates/pulse-readings/src/macos/**`, the `unix` module shared with 5a (5a lands it first, 5b rebases) | 4, 5a, 5c, 6 | after 2; tests over recorded inputs (a recorded `IOAccelerator` dictionary, mount lists, power source dictionaries); a live test on the macOS runner prints a snapshot whose memory and drives agree with `vm_stat` and `df` |
| 5c | `platform-unix` | `crates/pulse-platform/src/{macos,linux}/**`, `notice` moved from `apps/native/src` | 4, 5a, 5b, 6 | single instance (second start shows the first, `--quit`, `--toggle`), autostart (in a temporary home) and settings paths tested on both runners; Wayland portal and notifications behind traits with test doubles |
| 6 | `tauri-shell` | `apps/tauri/**` except `ui/`, its own workspace and lockfile | 5a, 5b, 5c, 7 | after 1 and 4; restored from `parked/webview` as in "Bringing back"; on both runners the app starts on the sample, `PULSE_SELFTEST=1` opens and closes it five times and writes its report, and the tray icon is created (or the no-tray path is taken, logged); `view.d.ts` generated and checked |
| 7 | `panel-web` | `apps/tauri/ui/**` | 6, 8 | after 1; every screen and state of the Slint panel drawn from `View` JSON: both views, Settings in both forms, the drive and card lists, tile choices, rows with sub items, keyboard (Tab, Space, Enter, Esc, focus rings) and screen reader names as in `panel.slint` |
| 8 | `look-compare` | `crates/pulse-view/examples/dump-views.rs`, the look job in `ci.yml`, `scripts/compare-looks.mjs` | 7 | after 1; the job produces the side-by-side page and fails above the threshold; the first clean run's figures are recorded in this file |
| 9a | `linux-shell` | the Linux parts of `apps/tauri/src` (XWayland start, NVIDIA workaround, no-tray path, portal shortcut UI, notice clicks) | 9b | after 5a, 5c, 6; the real reader in the panel on the runner; Wayland and no-tray paths tested by forcing them with hooks; a hands-on pass in a Linux VM (decision 8) |
| 9b | `mac-shell` | the macOS parts of `apps/tauri/src` (accessory app, placement under the menu bar icon, notice clicks, login item) | 9a | after 5b, 5c, 6; the real reader in the panel on the runner; the list of what only a real Mac can confirm is in the PR |
| 10 | `release` | `apps/tauri/tauri.conf.json` bundles, `.github/workflows/release.yml`, the updater key's public half, `README.md` (install on macOS and Linux, unsigned steps) | none | after 9a, 9b, 8; a dry run on a test tag (in a fork or with uploads off) builds the dmg, AppImage and deb with the shared version and a valid `latest.json`; the AppImage and deb install and start on an Ubuntu runner and the dmg on a macOS runner; an update from a lower test build to a higher one passes on Linux and macOS |
| 11 | `linux-gpu-engines` | `crates/pulse-readings/src/linux/gpu_engines.rs` | anything | after 10; the kind of work and an Intel busy figure from DRM `fdinfo`, skipped with the Graphics tile hidden, tested over fixture `fdinfo` files |

Merge order: `view-crate`, `agents-split` and `ci-mac` in any order; then `controller`; then `linux-reader` (it lands the shared `unix` module) before `mac-reader`; `platform-unix` and `tauri-shell` in any order after `controller`; then `panel-web`, then `look-compare`; then `linux-shell` and `mac-shell` in any order; then `release`; then the first Mac and Linux release (owner steps below); `linux-gpu-engines` after it.
`controller` and `tauri-shell` both read `app.rs` and `pulse-view`; `controller` merges first and `tauri-shell` rebases.
Tell running lanes when main moves under them.

### Owner steps

1. Answer the decisions below (each has a default).
2. After `release`'s dry run: create the release for the first version with Mac and Linux files, as today with the Windows installer, and the workflow attaches the rest.
3. When a Mac is at hand: install the dmg and go through the "only a real Mac can confirm" list from `mac-shell`.

## 6. Risks

| Risk | What it would do | What keeps it from happening |
|---|---|---|
| The view crate move or the controller changes the Windows app | A regression in the app the owner uses all day | Moves, not rewrites; the same tests; `cargo tree`, pixel-identical shots and `measure.ps1` before merge |
| Tauri's dependencies move a version the Windows exe uses | A Windows build that differs from what was tested | `apps/tauri` has its own workspace and lockfile; the `cargo tree` check |
| The two panels drift apart | Mac and Linux look older or different | One view model; token test; the look job on every PR that touches either panel |
| Every panel change costs twice | Slower feature rounds for all three systems | Accepted with the Tauri choice; decision 1 names the alternative |
| No one tries it on a real Mac | Notifications, login item, Gatekeeper wording and placement ship unconfirmed | Runner tests for what can run there; a written list of what only a Mac can confirm; decision 8 |
| Stock GNOME shows no tray icon | Linux users on Fedora or Debian GNOME think Pulse did not start | The no-tray path opens a normal window and says which extension to add |
| Wayland blocks placement and the shortcut | The panel appears centered and the shortcut does nothing | XWayland by default; the portal; the command to bind by hand |
| WebKitGTK draws blank on some NVIDIA and Wayland setups | An empty panel | The known variable set on NVIDIA; the issue named in the README's troubleshooting |
| The webview costs far more memory than the native panel | Mac and Linux Pulse is heavier than Windows Pulse (the Windows webview measured about 28 MB hidden and 100 MB open) | Dropping the webview while hidden (decision 11); `measure.sh` figures reported in CI and in this file |
| Process memory reads differently from Windows | "Chrome uses 6 GB" on one system and 3 GB on another | Each system's own measure (footprint, USS), matching its own monitor; the README says which |
| macOS forgets permissions after an ad-hoc signed update | The notification or login item asks again or stops | Checked on a real Mac; an Apple Developer membership fixes it if it bites (decision 3) |
| The unsigned dmg scares users off | Few Mac users get past the first message | Clear README steps with screenshots of the real messages; decision 3 |
| The updater signing key is lost | Mac and Linux copies can never update again | The key lives in `pass` with its backup, created once and only read by the release job |
| The release workflow fails on a tag | A release with only the Windows installer | The dry run in lane `release`; the workflow never replaces a file, so a rerun is safe |

## Decisions for the owner

Reply with the number and "yes" to take the recommendation, or your choice.

1. **The window toolkit on macOS and Linux.**
   You chose Tauri, and this plan is written for it.
   One fact to weigh before lane 6 starts: the Slint panel itself is not Windows-only.
   Slint, its Skia renderer, winit and `tray-icon` all run on macOS and Linux; what makes `apps/native` Windows-only today is its Win32 window code (`win.rs`, `notice.rs` and the Win32 and winit-on-Windows calls in `app.rs`) plus the Windows readers and platform pieces, and every one of those has to be written for macOS and Linux in this plan anyway, whichever toolkit draws the window.
   With Slint there would be one panel instead of two, no picture comparison to keep up, and the low memory of the Windows build on every system; Tauri would still be useful only for its bundler and updater, which `cargo-packager` gives a non-Tauri app as well.
   Recommendation: keep lanes 1 to 5 as they are (they are the same either way), and decide between Tauri and Slint for macOS and Linux before lane 6, with Slint as my pick for one panel and lower memory; if you want Tauri, the plan stands as written.
2. **One version line or two.**
   Recommendation: one, the workspace version for all three systems and one release per version, because it is one app with one settings file and one README, and a user on two systems sees one number; the cost is a version raise for Windows on a Mac-only fix, said in the notes.
3. **Signing on macOS.**
   Recommendation: ship ad-hoc signed and not notarized now, with the "Open Anyway" steps in the README, and take the Apple Developer Program (99 US dollars a year) when Pulse is shared beyond people who can follow those steps.
4. **Linux formats.**
   Recommendation: AppImage (it updates itself) and `.deb` (Ubuntu and Debian users expect it); `.rpm` and the AUR when someone asks.
5. **Auto-update on macOS and Linux.**
   Recommendation: yes, Tauri's updater with a key we create and keep in `pass`; Windows stays as it is for now.
6. **What replaces the WSL row.**
   Recommendation: the "Coding agents" row described in section 1, with sessions and dev servers, shown only when there is something to show.
7. **Stock GNOME with no tray.**
   Recommendation: open Pulse as an ordinary window there, keep the shortcut and `pulse --toggle`, and show once which extension adds the tray; do not ship a GNOME extension of our own.
8. **Where it is tried by hand.**
   Recommendation: Linux in a virtual machine on the PC (Ubuntu 24.04 with GNOME and Fedora with KDE, on Wayland and X11), run by the orchestrating session, which never touches your desktop; macOS is runner-tested and marked "not tried on a real Mac" until you have one at hand.
   Do you have a Mac you could try it on?
9. **The low memory alert on macOS.**
   Recommendation: the same switch and level, plus one rule: on macOS it fires only when the system's memory pressure is also raised (warning or critical), because macOS keeps memory near full by design and a percent alone would fire on a healthy Mac.
10. **The shortcut on macOS.**
    Recommendation: the same default as Windows, Alt+Shift+P (⌥⇧P), so one README line covers both.
11. **Memory while hidden on macOS and Linux.**
    Recommendation: drop the webview after 30 seconds hidden and rebuild it on the next open, then set the delay from `measure.sh` (open time against memory) in lane `tauri-shell`; you said you want Pulse light enough to leave running all day.
