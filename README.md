# Pulse

A native Windows tray app that shows live system health in a small panel.
It lives only in the system tray: no taskbar button and no Alt+Tab entry.

<p>
  <img src="docs/media/pulse-window-dark.png" alt="The Pulse panel in the dark theme, on sample data." width="380">
  <img src="docs/media/pulse-top-apps.gif" alt="Pulse's Top apps list switching between memory and processor, on sample data." width="380">
</p>

## Install

Download `Pulse-<version>-setup.exe` from the [latest release](https://github.com/n8watkins/pulse/releases/latest) and run it.
It installs for the current user only and needs no administrator rights.
The installer is not code signed, so Windows SmartScreen may say "Windows protected your PC": choose "More info", then "Run anyway".
Pulse then sits in the system tray; click its icon or press Alt+Shift+P to open the panel.
To remove it, use "Installed apps" in Windows Settings.

## Where Pulse runs

Pulse is a Windows app, for Windows 10 and 11 (x64).
There is no macOS or Linux version and none is planned: nearly everything Pulse reads comes from Windows itself.
Pulse is native on Windows because it uses much less memory that way: about 7 MB hidden and 12 MB open, against about 28 MB and 100 MB for the webview build it was compared with.

## Status

The panel is drawn natively with Slint (software Skia renderer), with no webview.
The owner chose this on 2026-11-25 after comparing it with a Tauri webview shell, for memory.
Measured on version 0.4.1 with the real reader (private working set, `scripts/measure.ps1`): about 7 MB while hidden in the tray, using about 0.3 percent of one processor core, and about 12 MB while the panel is open.
The webview shell measured about 28 MB hidden at best and about 100 MB open.
Earlier notes and the 0.2.0 release said "about 1 MB hidden": that figure came from a run on sample readings and is the low point right after the panel hides, not what an installed copy holds.

- `apps/native`: the tray app.
- `crates/pulse-readings`: the system reader (processor, memory, top apps with icons, graphics, drive, network, battery).
- `scripts/measure.ps1`: measures memory, open time and takes screenshots without touching input or focus.
- `docs/reference/panel-preview.html`: the panel design (the `.pulse` rules and markup).

The webview shell is parked, not deleted: branch `spike/webview`, tag `parked/webview`.

Two views: the expanded one (380 x 620, the "B Tighter" layout with room for a detail card) and a compact one (380 wide, about 360 to 400 tall: Processor and Memory as mini tiles, one-line apps under the WSL row, which opens the WSL card, and round 11's small Graphics, Drives and Network tiles at the bottom, with the battery's on a row of its own).
The compact panel keeps room under its tiles for the tallest detail card and fills that room with app rows while no card is open.
The Settings sheet has a one-line-per-setting form in the compact view and never changes the panel's height.

## Settings

Settings is round 11's, in both panels: the expanded sheet has a muted note under each name and Done at the bottom, the compact one a line per row with no notes (a shortcut that did not register still says why).
Its header keeps the view button, the gear (drawn pressed in) and the x, in that order for Tab too: round 11 hid the view button while Settings is open, and the owner wants it there, working (it switches the panel and Settings stays open).
The rows, in round 11's order (with the owner's View row added), with what `settings.json` keeps:

- Appearance: System, Light or Dark (`appearance`).
- Keep open when I click away (`keep_open`) and Start with Windows (`autostart`).
- Open or close Pulse: the keys as caps; click the row and press the new keys together (Esc cancels); Reset, beside the keys once they differ, goes back to Alt, Shift, P (`hotkey`).
  Round 11 has no way to switch the shortcut off, so the switch is gone; a shortcut switched off in an older Pulse stays off (its keys dimmed, "Off. Click to set new keys, or Reset.") until new keys or Reset.
- Refresh while hidden: 2, 5 or 10 s, 5 s on a new install (`hidden_refresh_s`; a saved value stays).
- Detail cards: Full or Compact, how much an open tile shows; Compact is the compact panel's short card in the expanded panel too (`card_detail`, `full` or `compact`).
  A file from before it has the old switch `detail_cards`: on becomes Full, and off, which made the tiles open nothing (round 11 has no such choice), becomes Compact.
- Long cards: Essentials, or Everything, which opens every card with its More open (`long_cards`, `essentials` or `everything`).
- View: Expanded or Compact, the same choice as the header's view button and saved the same way (`view`); the owner added it over round 11, which has no such row.
  Changing either one switches the panel at once and keeps Settings open, in that panel's form (notes under each name in the expanded sheet, a line per row in the compact one), scrolled about the same share of the way down.
- Compact panel taps: Open there, or Expand, where a tap in the compact panel shows the expanded panel with that card open, and closing the card goes back (`compact_taps`, `open` or `expand`; the view itself is not saved by it).
- Task Manager link: Header (an icon left of the view button that names itself in a tip, "Open Task Manager"; the alert line ends sooner), Cards (the default: "Open Task Manager" in the Processor and Memory cards, the second icon in the Graphics card) or Hidden (`task_manager`).
  Without it the Graphics card has one link, "Graphics settings", named.
- History opens on: 3 min, 1 hour or 24 hours (`history_range`).
- Graphics cards, with more than one card: a star (the same as in the Graphics card) and a small Show switch per card.
  A card switched off leaves the Graphics tile, its turns and the Graphics card (`cards_hidden`, saved by name and order as the stars are); its star fades; the last card shown keeps its switch on, with the tip "At least one card stays shown".
- Graphics temperature: on the Graphics tile and in its card, on by default (`gpu_temp`); off, neither shows a temperature or "N/A".
- Show battery: always listed, dimmed with "No battery found on this PC." on a PC without one (`tiles.battery`).

Pulse's own rows follow, which round 11 does not have: Low memory alert, Show (the Graphics, Drive and Network tiles), Updates (Install automatically, Ask me or Off, `updates`; the choices under the name in the expanded sheet), Update notifications (`update_notices`) and, in the copy that updates itself, where the update stands with Check now, Install, Install now or Try again (see "Updates").
At the very bottom: "Pulse 0.7.1 · GitHub" (a link to the repository), whose version names where the licenses are in its tip, and Slint's "Made with Slint" badge.
Switches are round 7's: blue, Traybay's accent (`#2563eb` light, `#3b82f6` dark), with a white knob at the right when on, a muted track and knob at the left when off.

Built: tray icon with live bars and a tooltip, open and close by click or a global shortcut, Processor and Memory tiles with sparklines, Top apps with real icons sorted by memory or processor, the WSL breakdown with coding agents marked, Graphics, Drive, Network and Battery tiles, Settings, a low memory alert (a notification, on at 90 percent by default), start with Windows, a light, dark or system appearance, and a per-user installer (`scripts/build-installer.ps1`).

Slint is used under its royalty-free desktop license, which requires an "About Slint" notice in the app or the Slint badge on a public download page.
Pulse shows Slint's own "Made with Slint" badge at the bottom of Settings: the files in `docs/media/slint`, unaltered and only scaled (Slint's logos are CC-BY-ND), the light one on a light panel and the dark one on a dark panel.

## Low memory alert

Pulse shows a Windows notification when memory in use stays at or above a level you pick, for example "Memory is 92% full" with "Google Chrome is using the most: 6.1 GB" (the top app by memory, or "WSL (Linux)" when that is the top).
It works while the panel is hidden, and clicking the notification opens the panel.
Settings has one row, "Low memory alert", with a switch and a level of 80, 85, 90 or 95 percent.
The default is on at 90 percent; a `settings.json` from before the alert loads with that default (the saved fields are `low_mem_alert` and `low_mem_level`).
The alert line on the title row ("Memory nearly full") and the tray icon's warning color turn at the same level, with the same rounding, so they never disagree with the alert; with the alert switched off they turn at 90 percent.

## Alert line

Current problems show on the title row, right of "Pulse", in both panels (preview round 11); the expanded header is one row, and with nothing wrong the title row shows only "Pulse" and its buttons.
The problems are, in this order: "Memory nearly full", then for each drive "Drive D: almost full" (under 5 percent free, round 11) and "Drive D: has errors" (an NVMe drive that reports a health warning, read while the panel is open).
The line shows one problem in the warning color with its dot; with several it adds "2/3" and takes them in turn, fading to the next every 5 seconds while the panel is shown, Settings and the list are closed and the pointer is not on the line.
It ends in "..." before it would reach the header buttons.
A click (or Enter or Space) opens the list of problems, a layer of its own over the panel: the rest of the panel is dimmed under a scrim, the line is drawn above it in its open look (the list's surface and edge, the chevron up), and the list hangs under it across the panel's width with a clear edge and a strong shadow.
The list has a header ("2 problems", "1 problem") with a close button, then one row per problem: a mark for its level, its title, a link to its card ("Open Memory ›", "Open Drives ›") and its detail in the muted color on up to two lines (longer, it ends in "..." and shows whole in a tip).
A row's mark comes from the problem's own level: a warning (memory or a drive nearly full) is a triangle in the warning color (the line's), an error (a drive reporting errors) a red circled cross, each on a tint of its color; every row has the same background at rest.
All of a row opens its card and closes the list: it lights under the pointer, darkens while pressed and shows a focus ring only for the keyboard (Tab, then Enter or Space); the link is the visible cue.
More rows than fit (four in the compact panel) scroll inside the list.
Clicking the line again, the close button, anywhere on the dimmed panel (that click does nothing more, also on the title row's other buttons) or Esc closes the list.
A busy processor is not an alert (round 11 has none), but it still turns the tray icon to the warning color (`view::warns`).
The logic is `view::alerts` in `apps/native/src/view.rs`; the line and the list are `AlertLine`, `AlertList` and `AlertRow` in `apps/native/ui/panel.slint`, in the layer `AlertLayer`.

Rules (the logic is `apps/native/src/alert.rs`, tested with an injected clock):

- Memory must stay at or above the level for 30 seconds before the first notification.
- Nothing is shown in the first minute after Pulse starts.
- After a notification the next one waits until memory has dropped at least 3 points below the level and risen to it again, and is never sooner than 10 minutes after the last one.
- Switching the alert on or changing the level starts the wait afresh.

The notification is the tray icon's own (`Shell_NotifyIconW`, shown by Windows 10 and 11 as a toast, silenced by Do Not Disturb), so it carries Pulse's name and icon and needs nothing from the installer.
The alert runs on the reader that already refreshes while the panel is hidden; the per-process scan for the top app happens once, when a notification is due.
The Windows call lives in `apps/native/src/notice.rs`.

## Detail cards

Tapping a tile opens its detail card under it: a chart over 3 minutes, 1 hour or 24 hours, rows of figures, a More row for the rest (Graphics, Drives and Network have none), and one or two links into Windows at the top right (one as words, two as icons that name themselves in a tip).
The tile takes the open look (`Theme.sel`) and a joiner ties it to the card; tapping it again, Esc or hiding the panel closes the card.
Every card opens on the range chosen in Settings with More closed, and opens whole with no scrollbar in both panels at their full height.
Settings has four rows for the cards, in both panels (see "Settings"): "Detail cards" (Full, or Compact, the compact panel's short cards in the expanded panel too), "Long cards" (Essentials, or Everything, which opens More with the card), "Compact panel taps" (Open there, or Expand) and "History opens on" (3 min, 1 hour or 24 hours; 1 hour by default).
A file from before them loads with the defaults.
The open card, the "Top apps" heading and the list scroll as one area under the Processor and Memory tiles, which stay in place; the thumb sits in the side margin.
A card opened from the bottom row (Graphics, Drives, Network) opens above that row instead, standing on its tile with the joiner under it (8 px; 6 px over the compact panel's small tiles, as round 11).
It takes its room from the list above and never grows past the room left under the Processor and Memory tiles; past that its own content scrolls inside it, and when less than the "Top apps" line would be left of the list, the card takes the whole room.
The compact panel is as tall as round 11 makes it: its small tiles start low enough for the Memory and Processor cards to open whole under their tiles with 12 px to spare, for the tallest bottom card on this PC (its height grows with the cards, drives and adapters, `detail::dense_low_heights`) to open whole 6 px over its small tile with the header and 84 px above it in view, and never above y 254; the list fills that room with whole rows (`view::compact_tiles_top`).
With WSL running, its small tiles also start low enough for the WSL row (the first of the list) and its whole compact card to show, with 12 px to spare (see "The WSL card").
There are six cards: one per tile, Memory, Processor, Graphics, Drives and Network (the battery strip has none), and the WSL card, which the WSL row of "Top apps" opens under it.
The hooks that picture them (`PULSE_OPEN`, `PULSE_RANGE`, `PULSE_GPUS`, `PULSE_DRIVES`, `PULSE_NET`, `PULSE_WARN`, `PULSE_STRESS`) are described in one place, the list under "Build and measure".

The Graphics card shows one chart with a line per graphics card (the first in the Graphics color with its area, the others dashed in a darker or paler shade), scaled to round 11's 50% (100% when a line passes 50% over the range, so no line is cut at the top), with a legend naming the cards ("RX 7800 XT", "Built-in") when there are several.
Under it each card has a row: its name (muted, 12.5 px, as round 11), "built in" when it is part of the processor, its use and the kind of work leading ("compute", "video", "copying", "3D" for drawing; the tile no longer shows it), a bar, its video memory (for a built-in card, the system memory it shares) and its temperature, or "Temp not available" when the driver gives none.
Round 11's line has no hotspot: the hotspot is the temperature's tip ("Hotspot 67 °C").
A card switched off in Settings ("Graphics cards") has no line, row or star; with "Graphics temperature" off no temperature shows at all.
The compact card has one line per card: name, use, video memory and temperature (blank when there is none).
With several cards each row starts with a star (round 11): a filled star in the Graphics color puts the card on the Graphics tile, and the legend ends in "★ on the tile", with ", taking turns" when more than one is starred (see "Graphics").
Its two links are icons that name themselves in a tip: "Graphics settings" (Windows' per-app graphics page, `ms-settings:display-advancedgraphics`) and "Open Task Manager".
It shows only what is read (see `GpuDetail` in `crates/pulse-readings` and `docs/HARDWARE-READINGS.md`):

- Use, the kind of work and video memory: the same counters as the tile (see "Graphics"); the history is each card's use, kept per card by name and which of that name it is.
- Temperature and hotspot: AMD's own library (ADLX), only on AMD cards and only where it answers; any other card says "Temp not available" in the full card and "N/A" on the tile (round 8 and 11).
- "Built in" and the shared memory: from the same library, so only an AMD card says it is built in.
- No power figure: the built-in Radeon's is the whole chip's, so none is shown for any card.

The chart has a line for up to 4 cards (the store keeps no more); every card has its row.

The Processor card shows processor use over the range (scaled to 100%), a bar for each logical processor ("Each core"), the process and thread counts, and under More the top apps by processor, the model, its cores and logical processors, and its speed now against its base speed.
Its link is "Open Task Manager", as on Memory.
Every figure is one Windows gives without administrator rights, and all of them are read only while the panel is open:

- Each core: `NtQuerySystemInformation(SystemProcessorPerformanceInformation)`, the idle and busy time of each logical processor between two readings, the same way the tile's figure comes from `GetSystemTimes`.
  Right after the panel opens there is one reading, not two, so the bars keep their place empty until the next one.
  Windows lists one processor group (at most 64 logical processors) this way; on a PC with more, the bars are left out.
- The model: `ProcessorNameString` under `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0`, without "(R)" and "(TM)", read once.
  Physical cores: `GetLogicalProcessorInformationEx(RelationProcessorCore)`, read once; the Processor tile's "8 cores" counts these too (the logical processors only before the open panel has read them).
- Speed: the `\Processor Information(_Total)\% Processor Performance` counter times `\Processor Information(_Total)\Processor Frequency` (the base speed), as Task Manager works it out.
  Some virtual machines have no such counter; the line then says what is known or is left out.
- Processes and threads: `GetPerformanceInfo`, as on the Memory card.

The processor's temperature is not shown: Windows gives it only through a kernel driver.

The Drives card opens from the Drives tile (in the compact panel, from its small tile).
It charts one drive's read speed (the line with the area) and write speed (the muted line) over the range, on a scale of 1, 2 or 5 times a power of ten in MB/s, and in whole GB/s from 1 GB/s.
The legend under the chart names the charted drive and its speeds now; when the speeds were not measured it says "Speed not measured" instead of showing 0 as if the drive were idle.
Under it is one line per drive: its letter and label, a bar of the space used and the space free (sizes of 1,000 GB or more in TB with one decimal, in the warning color when under 5 percent is free).
With more than one drive each line has two controls side by side: a star that puts the drive on the Drives tile (a filled star in the Drives color; several can be starred, and the tile takes turns between them), and the line itself, a button that charts that drive and marks its line.
The card opens charting the first starred drive.
Five lines show before the list scrolls inside the card.
The card has no More row (round 11): pointing at a drive's line shows its kind, model, size, speeds and health in a tip ("C: Windows, NVMe SSD, Samsung SSD 990 PRO 1TB. 296 GB free of 931 GB. Read 3.2 MB/s, write 1.1 MB/s. Reported by the drive: 6% of its life used, 38 °C, no warnings."), and pointing at a health line what the drive reports ("Reported by the drive: 6% of its life used, 38 °C, no warnings").
A star's tip says "Show on the tile", "Shown on the tile. Click to stop" on a starred drive, or "The tile always shows at least one" on the last one, which a click does not change (round 11; the Graphics card's stars say the same).
Its two links are icons at the top right that name themselves in a tip, as on the Graphics card: "Open This PC" (`shell:MyComputerFolder`) and "Disks & volumes" in Settings (`ms-settings:disks-and-volumes`).
Past five lines the list's edges fade in the card's color while it scrolls; it has no thumb of its own beside the card's.
Where the figures come from (no administrator rights; `crates/pulse-readings/src/drives.rs` and `health.rs`, read only while the panel is open, except the speeds and free space):

- Speeds: the drive's `\LogicalDisk(<letter>:)` counters, as on the tile, kept in the history while they are measured (only while the Drive tile is shown).
- Kind and model: `IOCTL_STORAGE_QUERY_PROPERTY` (the bus and the model) and the seek penalty (solid state or a spinning disk) of the disk under the drive.
  Kinds: NVMe SSD, SATA SSD, hard disk, USB drive, memory card, Storage Spaces or RAID, virtual disk.
- Health, NVMe drives only: the drive's own health log, read on a handle that asks for no access.
  The line under the label shows life used as a small bar and in percent (it can pass 100), the drive's temperature, and "Good" or what the drive warns about (read-only, reliability degraded, spare blocks low, backup failed, media errors, temperature).
  An NVMe drive that does not answer (for example behind a RAID controller) says "Health not available"; any other kind of drive gets no health line, since it reports nothing without administrator rights.

The Network card opens from the Network tile (expanded) or its small tile (compact), above the bottom row.
It shows download speed (an area) and upload speed (a muted line) over the range on one scale, which steps through 100, 200, 500 KB/s, 1, 2, 5, 10 MB/s and on to fit the busier of the two, and under it each Ethernet and Wi-Fi adapter: an icon (a small monitor with a plug for Ethernet, a Wi-Fi fan whose lit arcs show the signal), its name in Windows, in the full card its model after the name, and at the right what it moves now, all on one line (round 11).
The model is cut with an ellipsis when it does not fit, and pointing at the name shows the whole of it in a tip ("Wi-Fi: Intel Wi-Fi 6E AX211 160MHz · strong signal").
A connected Wi-Fi adapter ends the model with its signal ("· strong signal"): Windows' 0 to 100 signal quality from the received strength in dBm, strong from 67, fair from 34, weak below, with three, two or one arcs lit.
An adapter that is not connected ends it with "· not connected" and moves "0 MB/s" and "0 KB/s", as round 11 shows it.
When Windows gives no signal, nothing is said and all three arcs are drawn: the icon claims only that it is connected.
Its link is "Network settings", Windows' Network & internet page (`ms-settings:network`).
The card has no More: the one thing past what it shows, the programs using the network, needs a network event trace that only an administrator can start, and Pulse never asks for administrator rights.
Where the figures come from, all without administrator rights:

- The history: the same per-adapter counters as the tile (`GetIfTable2`, physical Ethernet and Wi-Fi adapters only), summed and kept in `history::Store`, read hidden or not.
- The adapters (name, model, kind, connected, speeds): the same table, listed only while the panel is open; right after it opens, before the first such reading, the card says "Reading the adapters".
- The Wi-Fi signal: `WlanQueryInterface(wlan_intf_opcode_rssi)` from Windows' Wi-Fi service.
  It has not yet been tried on a PC connected over Wi-Fi.

The Network tile (expanded) shows the same icon after its title for the connection in use: the connected adapter moving the most, Ethernet on a tie (`NetDetail::in_use`); with nothing connected it shows none.
The icons are drawn for Pulse in `NetIcon` in `ui/panel.slint`; they are not taken from any icon set.

The Memory card shows memory in use over the range (scaled to the RAM, with the low memory alert's level as a dashed line when the alert is on), a bar of in use, cache and free with their figures (the part of in use that the compression store takes hatched), round 11's line "Compressed 355 MB, holding 1.3 GB of app memory", the program whose memory grew the most in the last hour, and under More ("apps in and out of RAM, processes") the one that grew the second most (only when it also grew at least 100 MB), the top apps by memory with what each has in RAM and not in RAM, and the process and thread counts.
Its link, "Open Task Manager", starts Task Manager through the shell (Windows cannot open it on a chosen page; its own shortcut is Ctrl+Shift+Esc).
Every figure is one Windows gives without administrator rights:

- In use and available: `GlobalMemoryStatusEx`; the commit charge and limit come from the same call (its page file fields).
- Free: the `\Memory\Free & Zero Page List Bytes` counter; cache is available minus free (the standby list).
  Without the counter, the bar shows in use only and the legend says "Available".
- Compressed: the private working set of the Memory Compression process, from the same process scan as the app list: the store's part of RAM.
- Holding: the store manager's own figures (`NtQuerySystemInformation(SystemStoreInformation)`, `MemCompressionInfoRequest`), which a standard user can read (tried on Windows 11): app memory taken in and the store's whole compressed size, most of which can be paged out (for example a 3.7 GB store with 351 MB of it in RAM, holding 13.7 GB).
  The line gives that ratio applied to the part in RAM, the estimate Task Manager's "In use (Compressed)" tip gives; without the store's figures it says the size alone.
- Not in RAM, per app: each process's private commit (`PagefileUsage`) less its private working set, from the same process scan, summed per app; pages paged out to disk or held compressed count, "-" for none.
- Processes and threads: `GetPerformanceInfo`.
- "Grew most": a scan of every process's private working set once a minute (one `NtQuerySystemInformation` call, no paths, icons or Linux query), kept for an hour; the program with the biggest climb from its lowest point, when it is at least 100 MB.
  Before Pulse has run an hour the heading is "Grew most since Pulse started" (round 11); when nothing grew that much, one line says so ("No app grew by more than 100 MB since Pulse started", or "in the last hour").

The free counter, the counts and the compressed figure are read only while the panel is open.

### History

The charts come from `apps/native/src/history.rs`, fed by the reader thread on every reading, hidden or not, and kept for as long as Pulse runs (not saved; before a range is full, the chart says how long ago Pulse started).
Each reading goes into three rings of time buckets at once: 2 s buckets for 3 minutes (90), 30 s for an hour (120) and 10 minutes for 24 hours (144).
A bucket holds the mean and the peak of the readings in it, 16 bytes, so a series is a fixed 5.7 KB however long Pulse runs.
The store (memory and processor series and an hour of program scans) is at most 40 KB; a unit test proves it after two simulated days with programs coming and going.
A push is a few additions; the chart paths are only built while a card is open.

### Adding a card

1. The figures: add what the reader must give to `Snapshot` in `crates/pulse-readings` (`None` when Windows does not give it; read panel-only figures only `with_apps`), and a `Series` per charted reading to `history::Store` (pushed in `Store::push`).
2. The model: a function in `apps/native/src/detail.rs` like `memory`, returning plain strings and the chart from `detail::chart`, with unit tests; add the card to `Card` and `Card::ALL`, and its closed compact height to `dense_height` (the compact panel keeps room for the tallest, `dense_height_max`).
3. The view: a component in `ui/panel.slint` like `MemoryCard` or `ProcessorCard`, built from `CardFrame`, `CardHead`, `HistoryChart`, `LegendItem`, `GrowLine`, `CoreBars`, `MoreRow`, `CardTable` and `CardCaption`; its data struct; an instance in the panel's scrolling area next to `mem` and `cpu`, with its `join-x` and `join-w` under its tile; and `card-target` and `card-more-top` taking its height and its More row.
   A card of the bottom row (Graphics 3, Drives 4, Network 5) is built like `GraphicsCard` instead: its `CardFrame` has `join: 0px` (the panel draws its joiner), it goes in `low-scroll` under its own comment, and it sets the three lines of its block (`gpu-low-full`, `-more-top`, `-prev-top`, positions from its own top, gated by its number); its compact height counts the joiner too.
   Its `full-h` is its own height (`body.preferred-height`), and it takes `extra-h: root.low-extra`, the room beyond that height which keeps the list above on whole rows: its body is `body.preferred-height + root.extra-h` tall with `alignment: stretch` (the frame's `body-h`, and the layout's own `height`, which must be set: a layout left alone in a plain rectangle keeps its preferred height), and only its chart stretches (`preferred-height`/`min-height` its own height, `max-height` a large constant (said outright: a box without one takes its chart's own height as its largest, and one made from `extra-h` loops through `full-h`), `HistoryChart.view-h` its own plot height), so the room is never a blank band.
   A low card with More may also give its rows: a `public pure function row-stop(limit: length) -> length` returning the top of its last whole row at or before `limit`, and the fourth line of its block (for example `gpu-low-row-stop: root.card == 3 ? gpu.row-stop(root.low-need) : -1px`); More's reveal then stops on that row with the card's end at its bottom edge and no empty room under it. A card without it keeps the older stop, with room added under its end.
   Two links show as icons through `CardHead`'s `icon1`/`name1` and `icon2`/`name2` (`key1`/`key2` name their tips for `PULSE_TIP`); the second link is `card-link-alt`.
   Anything that needs a tip uses the shared parts (see "Tips"), never one of its own.
   A bar in a card draws its empty part in `Theme.track` (so does a legend swatch for that part), never `Theme.line`, which is nearly the card's own color.
4. The tile: `tappable: root.cards-tappable` (off while Settings is open), `open` and `clicked => { root.card-toggled(N) }` (a bottom tile and its compact small tile, a `Cell`, both); in `app.rs`, `card_view` (a `CardView` of its own) and `card_link` (and `card_link_alt`) handle the new `Card`.
5. Pictures: add cases to `scripts/shots-cards.json` (a case may carry a `settings` object, written as `settings.json` before the start) and a `PULSE_OPEN` word in `logic::parse_open`, and add the word to `PULSE_OPEN` in the hook list under "Build and measure".

## Drives

The reader lists every fixed local drive with a letter, for example C: and D:.
Network drives, removable drives (USB sticks, card readers), optical and RAM drives are left out, since asking a sleeping or disconnected one for its size can stall the reader: `GetDriveTypeW` decides, and no size is asked of a drive that is not fixed.
Volumes without a letter are left out, and so is a drive whose size cannot be read (for example a locked BitLocker drive); it is skipped, never shown as an empty drive.
The list and the free space are read again every 30 seconds (a volume label once, when its drive shows up), so a drive that is plugged in or removed shows up or goes away within 30 seconds, without a restart.
The speed of each drive comes from its own `\LogicalDisk(<letter>:)\Disk Read Bytes/sec` and `Disk Write Bytes/sec` counters, read on every refresh; a drive that goes away has its counters closed.

The Drives tile shows a starred drive with its own free space and speed ("idle" when it moves nothing), titled with its letter, for example "Drive D: free" ("D: free" on the compact panel's small tile).
Free space of 1,000 GB or more is in TB with one decimal ("1.1 TB"), on both tiles and in the Drives card alike (`view::drive_size`).
Which drives it shows is chosen with the stars in the Drives card (round 11, see "Detail cards"): with no star, the drive Windows runs from (the `SystemDrive` variable, normally C:).
Several drives can be starred: the tile then takes turns between them, in the list's order, every 5 seconds with a fade (the same clock as the alert line's turns), only while the panel is shown and Settings is closed, so a hidden Pulse runs no timer for it.
The last star cannot be taken away (its tip says "The tile always shows at least one"), so the tile always shows something.
The stars are saved by the drives' names (`drive_stars` in `settings.json`, for example `["C:", "D:"]`); a starred drive that is not there (removed) is left out of the turns and stays saved, so it comes back with the drive, and with none of the starred drives there the tile shows the system drive.
A file from before the stars has `favorite_drive` (Settings' old "Drive" picker and the single star): that drive becomes the one star, and Automatic (no favorite) the default; the picker is gone, as round 11 has none.
The tile shows the starred drives also when another drive is nearly full, and keeps the Drives color: the alert line is what reports a nearly full drive (round 11).
The tile opens the Drives card on every PC, also with one drive.
"Drive D: almost full" (the alert line and the warning color of the tray icon) shows for each drive under 5 percent free (round 11; it was 8), one alert per drive (see "Alert line").
With every drive above the line nothing is said.
The alert does not depend on the Drive tile: it still shows when that tile is hidden (its list row then has no link, as the Drives card stands on that tile).
Processor and memory warnings still come first.

## Graphics

The Graphics tile shows how busy the graphics card is, the way Task Manager's GPU page does: each engine's use is summed over the processes, and the busiest engine of any kind is the figure.
A card running a local model is busy on its compute engines while its 3D engine idles, so reading only 3D (as Pulse used to) showed about 1% on a card that was really working.
As round 11: the title is "Graphics", or with several cards the shown card's own ("RX 7800 XT", or "Built-in" for the processor's graphics, as in the Graphics card's legend), ending in "..." with the whole name in a tip when it does not fit; then the percent with the card's temperature small beside it ("17%" "54 °C", or "N/A" when the driver gives none); then dedicated video memory in use and the card's total, for example "2.7 of 16 GB".
The kind of work leading ("compute") is only in the Graphics card (round 9).
The compact panel's small tile has the title and the percent with the temperature.

Where the figures come from (Windows, `crates/pulse-readings/src/cards.rs`, the pure rules in `gpu.rs`):

- `\GPU Engine(*)\Utilization Percentage` for use, one instance per process and engine, keyed by the adapter's LUID.
- `\GPU Adapter Memory(*)\Dedicated Usage` for memory in use, matched to the card by LUID.
- DXGI for each card's name, total dedicated memory and whether it is a software adapter.
  `dxgi.dll` is loaded once at start and released, and again only when the counters name a card the list does not have (a new card, or a driver restart that gave a card a new LUID), at most once a minute.
- Software adapters (such as "Microsoft Basic Render Driver") are left out; the processor's integrated graphics is a card like any other.

`Snapshot::gpus` lists every card and `Snapshot::gpu_pct` stays the busiest card's figure.
With several cards, the stars in the Graphics card choose what the tile shows, as the Drives tile's stars do: several starred take turns every 5 seconds, the last star stays.
With no star the tile shows the card with the most dedicated video memory (a tie goes to the busier one, then to the first listed), so the processor's built-in graphics, which sits near 0 percent and has little memory of its own, never takes the tile from the discrete card.
The stars are saved by the card's name and which of that name it is (`card_stars`, `[{"name": "AMD Radeon RX 7800 XT", "nth": 0}]`; two identical cards are told apart by their order): the adapter id changes between boots, so it is never saved.
A starred card that is not there is left out of the turns and stays saved.
A file from before the stars has `favorite_card` (Settings' old "Graphics card" picker), which becomes the one star; the picker is gone, as round 11 has none; Settings' "Graphics cards" row shows the same stars, and a Show switch per card (see "Settings").
No reading at all stays "Not reported", never 0%.

## Tips

A tip is a small label that names an icon, explains a line, or shows a cut name in full, in round 11's look: dark on the light panel and light on the dark one, 12.5 px, at most 300 px wide (a longer text wraps), centered over what it names, under it when there is no room above, and never closer than 8 px to the panel's edges.
Slint has no tip of its own, and the panel is a small borderless window, so a tip is drawn inside the panel, never as a window of its own.
The parts, in `ui/panel.slint`:

- `Tips`, a global: the one tip on show (its text and the place of what it names), and `hide()`.
- `TipLayer`: draws that tip over everything, the last element of `PanelWindow`; nothing exists while no tip is on show.
- `Tip`: put it over the element (its place and size, by default its parent's) and give it the element's `hover`, `focused` and `pressed` (from the element's own `TouchArea` and `FocusScope`), its `text` and a `key` for `PULSE_TIP`.
  It shows after 400 ms of pointing (`at-once` for a cut name, as round 11), at once on keyboard focus, hides when the pointer leaves or the focus goes, and stays away after a press until the pointer has left.
  It takes no clicks and no focus; the element sets its `accessible-description` to the same text.
  An element inside a bigger button (a part of a row) passes the button's pointer for its own place (see `AppRow`'s `over` and the drive lines).
- `TipText`: a one-line text that ends in an ellipsis and shows its whole text in a tip, only while it is actually cut.

A click anywhere, a turn of the wheel, scrolling, Esc (before it closes anything else) and hiding the panel take the tip away (`app.rs` hides it on the window's mouse and wheel events).
The tips round 11 has: the header buttons ("Compact view" or "Expanded view", "Settings", "Hide Pulse"), the footer's shortcut ("Press Alt, Shift and P together, from anywhere in Windows"), the Network tile's icon ("Ethernet", "Wi-Fi, strong signal", in both panels), a cut title on the Graphics tile, the cards' icon links, the Drives and Graphics cards' stars, the Drives card's lines and health lines, the Network card's adapters, every cut name in the list and the cards' tables, and in Settings Reset ("Back to Alt, Shift, P"), the last shown card's switch ("At least one card stays shown") and the header's Task Manager icon ("Open Task Manager").
The Graphics tile's title (and the compact small tile's) is a `TipText` made anew for each title (an element over a one-title list): a measured text that began empty, before the first reading, kept that width in the built app, so the tip of a cut card name never showed.

The footer shows the shortcut as key caps ("Alt", "Shift", "P") followed by "open or close Pulse", or "Click the tray icon to open Pulse" with the shortcut off.
The expanded panel's battery strip is one line, 32 px tall ("Battery", the percent, then "plugged in", "on battery" or with Windows' estimate "on battery, 3 h left" (`BatteryLifeTime` of `GetSystemPowerStatus`; whole hours from an hour on, minutes under it), and a bar), so the cards still open whole with a battery shown.

## Tile choices

Settings has a "Show" row with three toggles (a circuit board for Graphics, a hard drive and a network); the battery is round 11's "Show battery" row.
The expanded sheet shows them as labeled pills on a line of their own (a filled pill is on, an outlined muted one is off); the compact sheet keeps small icon toggles.
They are all on by default, and a settings file from before this keeps every tile (`tiles` in `settings.json`: `graphics`, `drive`, `network`, `battery`).
In the expanded view the tiles that are shown share the row's width evenly (114 px each for three, 175 for two, the whole 358 for one); with none shown the row is gone and the apps list takes the space, and the battery strip under it goes the same way.
The compact panel's small tiles do the same: the ones shown share the 362 px row evenly, 6 px apart; the battery's tile has a row of its own under them; with nothing shown the rows are gone and the panel is that much shorter.

The Graphics tile opens the Graphics card and the Drives tile the Drives card (see "Detail cards"), whose stars choose what the tiles show.

A hidden tile's reading is skipped where that is cheap and safe (`pulse_readings::Wanted`): with Graphics hidden the card counters (both PDH queries, which expand over every process) are not read; with Drive hidden the drives' speed counters are closed.
The drives' free space is always read (the alert line reports a nearly full drive whether or not the tile is shown), and the network and battery readings are one cheap call each, kept, so the tray tooltip and the Settings row for a battery stay right.

## The WSL card

The "WSL (Linux)" row of Top apps opens the WSL card under it (round 11), in both panels: one click opens it, a second click or Esc closes it, and Space or Enter does the same while the row has the keyboard focus.
In the expanded panel the row sits where its sort puts it and reads "Linux VM · 3 dev servers · 4 agents" (parts that are zero, or a count that could not be read, are left out; with neither it reads "Linux virtual machine").
In the compact panel it is always the first row, with a short word after its name: "3 servers", or with no dev servers the agents ("4 agents"), else the programs.
Opened, the row takes the open look and the card hangs from it; the list moves down with the card, and the area scrolls just enough to show the whole card, never past the WSL row.
The compact panel is tall enough for the WSL row and its whole compact card under the tiles.

The card shows, from the top:

- Memory: the VM's memory in use (the `vmmemWSL` process, the same figure as the row) against the VM's memory limit, as a bar and "11.8 GB of 16 GB".
- Processors: how many of the PC's logical processors the VM keeps busy (its share of the whole PC times their number, "3.1 busy") against the VM's processor limit ("of 14").
- Swap: the VM's swap in use against its swap limit, as a bar and "1.2 GB of 4 GB" ("Off" with `swap=0`).
  The figure in use is `SwapTotal` less `SwapFree` from the VM's `/proc/meminfo`, read by the same single Linux query that lists the programs (see "Coding-agent sessions in the WSL card"): no second call, and only while the default distro runs, so it never starts or wakes the VM.
  Until that query has answered (or when it fails), the row shows the limit alone, "up to 4 GB", with no bar.
- Where the limits come from: "Limits set in .wslconfig", "No .wslconfig: WSL's defaults for this PC", ".wslconfig sets no limits: WSL's defaults for this PC", or, with some keys set, "Memory from .wslconfig, WSL's defaults for the rest".
  When the file is there but cannot be read, the bars and the limits are left out ("... could not be read: limits not known") and only the figures in use show.
- The Linux programs (see below): the first five, then "More" with how many more; the compact card ("Detail cards" on Compact, and the compact panel) lists them all under More ("8 Linux programs").
  "Long cards" on Everything opens More from the start.
  With nothing to list, the card says "No Linux programs to list right now".
- "Open Task Manager" in the More row, or on a line of its own when there is no More, following the "Task Manager link" setting.

The limits come from `%UserProfile%\.wslconfig`, its `[wsl2]` keys `memory`, `processors` and `swap` (`crates/pulse-readings/src/wslconfig.rs`).
Reading it needs no administrator rights and never starts or wakes WSL; it is read again each time the open card is drawn, so an edit shows at once (WSL itself applies it only at its next start).
Section names and keys are matched in any case, `#` and `;` start a comment, sizes are bytes or have a unit (`8GB`, `512MB`, binary units, as WSL reads them), the last of a repeated key wins, and a value that cannot be used counts as not set.
A key that is not set takes WSL's documented default ("Advanced settings configuration in WSL" on learn.microsoft.com, updated 2026-10-16): memory 50% of the PC's memory, processors every logical processor of the PC, swap 25% of the PC's memory rounded up to the nearest GB.

The card's program list is what the WSL row used to open in place: every coding-agent session, the idle ones folded, and every program the reader keeps (at most 12), each with its mark or letter, its dot, run time, port and the value of the active sort.
A program of several processes says how many after its name ("VS Code server ×6", as round 11).

## Coding-agent sessions in the WSL card

Inside the WSL card, each coding-agent session (Claude Code, Codex CLI, Gemini CLI, Cursor Agent, Aider, opencode and the other agents the labeller marks) is one row: the product mark, the agent, "·" and the name of the folder it runs in, a dot (green when busy, grey when idle) and the value of the active sort (memory in Memory sort, percent in Processor sort).
Programs that are not agents stay grouped by name, as before.
Pulse reads this from outside, so it shows only what it can know: which sessions exist, the folder name (never the full path, `~` for the home folder), busy or idle, processor, memory and how long the session has run.
It cannot know what an agent is thinking or which step it is on, and shows nothing that implies it.

What a session is:

- The root process of an agent plus its helpers: agent processes whose direct parent is an agent of the same kind (Claude Code's spare process, a native binary under a script wrapper).
- Programs the agent started (a dev server, a test run, a headless browser) are no part of it.
  They keep their own rows and are not counted in the session's memory or processor.
  Another agent started by an agent is a session of its own.
- `Wsl::sessions` replaces the agent groups that used to be in `Wsl::procs`, so the number of agents is `Wsl::agent_count()` (the number of sessions); `procs` holds only non-agent programs and `WslProc::agent` is always false there.

Busy and idle:

- A session is busy when it and everything it started (all descendants, except other agents' sessions) used at least 10 percent of one processor core since the last query, and stays busy until that falls under 4 percent of a core.
A waiting session with its helper servers measured 0 to 6 percent of a core on the owner's PC, a working one far more.
- The gap between 10 and 4 percent is the hysteresis that keeps the dot from flickering.
  The first query after WSL starts has nothing to compare with, so all sessions read idle for one round.

Which lines are shown:

1. Sessions are ordered busy first, then by the value of the active sort, then by name, folder and process id.
2. Up to 4 sessions are one line each.
3. With more than 4, the first 3 are lines and all the others fold into one line: "Claude Code · 9 idle" with their memory or processor summed ("9 idle agents" when they are not all one agent, "more" in place of "idle" when one of them is busy; the dot is green then).
4. Every program follows, by the value of the active sort.

The agents are counted once each however many helper processes they have; the WSL row's "4 agents" is the number of sessions.
Before round 11 the WSL row opened in place, with a saved open state per view (`groups_open` in `settings.json`); that row and the `PULSE_WSL_OPEN` hook are gone, and an old file's `groups_open` is kept but no longer read.

Two sessions of the same agent in the same folder show how long each has run ("2h 10m", "14m"), small, after the name.
Long folder names end in an ellipsis.
Without a readable folder, the row shows the agent alone.

How it is read: the same single `wsl.exe -e sh -c "..."` call as before (WSL is never started by Pulse), now also printing the parent and start of every process (`/proc/<pid>/stat`), the working folder of every process (`ls -l /proc/[0-9]*/cwd`, at most 400 lines), the home folder, the uptime and the swap lines of `/proc/meminfo`.
The `ps` part is cut to the 120 biggest processes by memory with each line cut to 240 characters, so the output stays bounded and an agent, being big, is not cut off.

## Dev servers in the WSL card

Many agents leave dev servers running, so the WSL row counts them ("3 dev servers", "3 servers" in the compact panel) and the WSL card's line of a program that is a dev server shows its port, small and muted, after the name: ":3000", or the lowest port and how many more (":8000 +1").
A dev server that is not among the programs the reader keeps (at most 12) is still counted.

### What counts

A dev server is a Linux process that

1. listens on a TCP port and belongs to the user running the query (the sockets of other users, and of the system's services, come without a process and are never counted), and
2. is a development program: Node, Bun, Deno, Python, Ruby or PHP running code from a project folder; a dev tool known by name wherever it runs (`next-server`, `next`, `vite`, `webpack`, `wrangler`, `workerd`, `esbuild`, `storybook`, `uvicorn`, `gunicorn`, `rails`, `puma`, `hugo` and a few more, the list is `DEV_TOOLS` in `crates/pulse-readings/src/wsl/servers.rs`); or a compiled program (Go, Rust and others) run from a project folder (a path under the working folder, `./name`, a Cargo `target/debug` or `target/release` folder, `go run`'s temporary build folder).
   A project folder is any working folder that is not `/`, not the home folder itself and not a system folder (`/usr`, `/var`, `/etc`, `/snap`, `/run`, `/lib` and so on), and
3. is not a coding agent, not an editor's server (VS Code server and the like), not Docker or Ollama, and not a tool installed on the machine: a script under a global `lib/node_modules`, `.nvm/versions`, an `npx` download (`.npm/_npx`), `.cache`, pnpm or pipx folders, `/usr/lib` or `/usr/share` is a tool, not the project's server (this is what keeps an agent's own helper bridge or an MCP server run through `npx` out of the count).

Not counted on purpose: databases (`postgres`, `redis-server`, `mysqld`, `mongod`), because they are services that stay up by design and not what agents leave behind; Java programs, because language servers and build daemons listen on ports; `sshd`, `systemd-resolved`, the WSL relay and every other system service (no project folder, and they belong to root).
A plain script run by Node or Python needs its working folder to be known (it is read for every listening process); if it cannot be read, the whole count is dropped instead of guessing.

Processes of one server count once: the same port (several workers, IPv4 and IPv6), or a parent and its child that both listen.
Ports are attached to the Linux program line of the same label as the process that holds them.

The table below is the one used to check the definition (program, folder, result).
The first rows are what this PC's live list looked like when it was built; the folder names are made up.
The rest are the unit-test cases in `servers.rs`.

| Program | Port | Working folder | Counted | Why |
| --- | --- | --- | --- | --- |
| `node src/serve-dashboards.js` | 7665 | `~/projects/reports` | yes | Node, script in a project folder |
| `python3 -m http.server 18731` | 18731 | `/tmp/site-a` | yes | Python in a project folder |
| `node serve.js` | 18732 | `/tmp/site-b` | yes | Node, script in a project folder |
| `node .../lib/node_modules/chrome-bridge/dist/bridge.js` | 9224 | `/tmp/prev` | no | script of a globally installed tool (an agent's helper) |
| `sccache` | 4226 | `/` | no | not a dev program, no project folder |
| systemd-resolved, tailscaled | 53, 443 | n/a | no | other users' sockets: no process to count |
| `next-server (v16.4.6)` | 3000 | `~/projects/shop-site` | yes | dev tool by name |
| `node .../node_modules/.bin/vite` | 5173 | `~/projects/shop-site` | yes | dev tool by name |
| `wrangler dev` / `workerd` | 8787 | `~/projects/edge` | yes (once) | dev tool by name, wrapper and worker share a port |
| `uvicorn main:app` | 8000 | `~/projects/api` | yes | dev tool by name |
| `bun --hot server.ts`, `deno run -A server.ts`, `ruby bin/rails server`, `php -S` | any | project folder | yes | runtimes running project code |
| `api-server` (Cargo `target/debug`), `./main`, `go run` build | any | project folder | yes | compiled program run from a project |
| `claude`, other coding agents | any | any | no | coding agent |
| VS Code server | any | any | no | editor server |
| `dockerd`, `ollama` | any | any | no | Docker, Ollama |
| `node .../.npm/_npx/.../mcp-server` | any | project folder | no | `npx` download, a tool |
| `python3 /usr/bin/unattended-upgrade-shutdown` | any | project folder | no | system script |
| `python3 worker.py` | any | `~` | no | home folder is not a project |
| `node server.js` | any | `/var/lib/x` | no | system folder |
| `postgres`, `redis-server`, `java -jar` | any | any | no | databases and Java are not counted (see above) |

### How the ports are read

The same single `wsl.exe -e sh -c "..."` call (no extra spawn, WSL never started by Pulse) also runs `ss -ltnpH` once (at most 300 lines), then `ps -p` and `pwdx` for the processes that own the sockets (at most 100), because a small dev server is not among the 120 biggest processes that the main `ps` lists.
`ss` was chosen over reading `/proc/net/tcp` and the socket links under `/proc/<pid>/fd`: one program, IPv4 and IPv6 in one list, the process of every socket of the user in one answer.
The `/proc` route needs the fd listing of every process (about 75 KB here) and a second pass to match socket numbers, and its output is not bounded without a filter that cannot be written without quote characters (which `wsl.exe` mangles).
Without `ss` (or when it fails) the part says so and no count is shown; so is it when listening processes cannot be read, or when a script's working folder is unknown.
Another user's server (run with `sudo`, say) has no visible process and is not counted: the count is of the user's own servers.
The coding-agent session rows do not show "1 server": that would need each server tied to the session that started it, and it is left out.

Measured on this PC through `wsl.exe` (median of 30 runs each, the machine busy with other agents, so compare the pairs and not the absolute numbers): the call took about 100 to 170 ms before and about 160 to 210 ms after, and printed about the same number of bytes plus 1 to 2 KB.
Most of the added time is `ss` itself (about 30 ms inside Linux here, whatever flags it gets).
The query runs on its own thread every 6 seconds and never blocks the panel.

## Build and measure

Build with the Windows toolchain: `cargo.exe build --release -p pulse-native`, with `--target-dir` pointing at a Windows folder when the source is inside WSL.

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
- `PULSE_UPDATE_FEED=<address>` makes any copy check that feed for updates (2 s after start, then once a day) and act on it as "Updates" says; without it only the installed `Pulse.exe` checks (see "Updates").
  A release build accepts only `https:` feeds; a `test-updates` build also accepts `http://127.0.0.1`.
  The updater's folder is then `<PULSE_SETTINGS_DIR>\update` when that is set.
- `PULSE_DEMO_UPDATE=idle|off|checking|uptodate|checkfailed|available|staging|staged|downloading|failed` shows that state of the update row in any build, to picture it; nothing is checked or installed.
- With any of `PULSE_SAMPLE`, `PULSE_SHOW`, `PULSE_SELFTEST`, `PULSE_MEM_PCT`, `PULSE_SETTINGS_DIR` or `PULSE_INSTANCE_NAME` set, the app does not bring the Run key in line with the setting at start.
  Neither does any exe not named `Pulse.exe` (development builds are `pulse-native.exe`).
  The check at start never takes the Run value over from another existing copy of Pulse; the Settings switch and the tray item write it for the running exe.
- `scripts/measure.ps1` gives every start its own `PULSE_SETTINGS_DIR` (with the test shortcut Ctrl+Shift+F20), `PULSE_INSTANCE_NAME` and `PULSE_AUTOSTART_NAME`.
- `--quit` as an argument asks the running app to quit and exits (0 when it is gone, 1 after 5 s); the installer uses it.

Measure with `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\measure.ps1 -Exe <exe> -Out <folder>`.
It sends no keys, makes no clicks, does not touch the clipboard and never takes focus.
Its hidden figures (`hidden`, `hiddenNoTrim` in `report.json`) use the real reader and include the processor time over the wait; `hiddenSample` and `hiddenSampleNoTrim` use the sample reader and are only for comparing two builds.

Lint and tests:

- CI (`.github/workflows/ci.yml`, GitHub-hosted runners only) runs fmt, clippy with `-D warnings`, the tests and a release build on Windows, the pure-logic tests on Linux and `scripts/check-dashes.sh` (no em dash in tracked text files).
- A pull request that changes the native app also gets `.github/workflows/pictures.yml` on a GitHub-hosted Windows runner: the pictures in `scripts/shots-cards.json` (both panels, both themes, the detail cards) taken with `scripts/shots.ps1`, and `scripts/measure.ps1` for the branch and for its base (`-Open memory`, so the shown runs have the Memory card open), side by side in the log.
  The pictures and both reports are the run's artifact `pulse-pictures-and-memory`.
- Tests that need this particular PC (WSL running with a "Claude Code" process, `explorer.exe` icons from the shell icon cache, the live comparison with the PDH counters) do nothing unless `PULSE_LIVE_TESTS=1`.
  Run them locally on Windows with `PULSE_LIVE_TESTS=1 cargo test -p pulse-readings -- --nocapture`.
  `compare_with_pdh_counter` samples the reader and the `Process(*)` counter over the same window (`PULSE_COMPARE_SECS`, default 10) and prints both.

From WSL:

- `cargo fmt --all --check`
- `cargo clippy -p pulse-native -p pulse-readings --all-targets --target x86_64-pc-windows-msvc -- -D warnings`
- `cargo test --workspace`
- The Windows-only reader tests run with `cargo.exe test -p pulse-readings`.

## Dependency updates

Dependabot (`.github/dependabot.yml`) looks once a week for newer crates, npm packages and GitHub Actions, and opens a pull request at once for a security fix.
The app and the web demo move together in one pull request, because the demo's test fails when a crate they share is at two versions.
`.github/workflows/auto-merge.yml` merges patch and minor updates once every check has passed.
Major updates, minor updates of crates below 1.0, Slint and `n8-update` wait for a person; `.release.json` holds only that list.
A merged update never releases anything: it ships with the next release.

## Release

The version is the workspace version in the root `Cargo.toml`; the exe, its version details, the About line in Settings and the installer name all take it from there.
GitHub builds, signs and publishes a release (`.github/workflows/release.yml`), and nothing is signed with the updater key or published until the owner approves that run.
Every installed Pulse 0.7.0 or later offers whatever is published as the latest release.

Every installer that is handed out has its own version number, so two builds are never told apart by date alone.

1. In a pull request, raise the version (the middle number for a round with new features, the last number for a round of fixes only), run `cargo update --workspace` so `Cargo.lock` follows, and add `release-notes/<version>.md` ([format](release-notes/README.md)).
2. Merge it.
3. On GitHub: Actions, "Release", "Run workflow", branch `main`, the version without a `v`, and `dry_run` unticked.
4. The run checks the request and builds the installer, then waits at "Sign with the updater key".
   The owner checks the version in the run's name and that the commit is the one he expects on `main`, then clicks "Review deployments", ticks `release` and clicks "Approve and deploy".
   "Reject" stops the run with nothing signed or published; a run not approved within 30 days fails.
5. The run signs, checks the signature with Pulse's own code against the key built into that commit, writes the feed and the checksums, and publishes "Pulse <version>" with its tag as the latest release.
   It then checks that the public addresses serve the new files, and starts the web demo release, which needs no second approval ("Web demo" below).

A run refuses before building when the version is not the one in `Cargo.toml`, is not newer than the latest release, already has a tag or release, or has no notes; when it is not on `main`; or when the environment `release` is not set up as below.
An agent never approves a release, publishes one or creates a tag.

The release holds `Pulse-<version>-setup.exe`, its signature `.sig`, `pulse-windows.json` (the update feed) and `Pulse-<version>-SHA256SUMS.txt`.

**Dry run.** With `dry_run` ticked (the default), from any branch, the same run signs with a throwaway key made on the spot, waits for no one, publishes nothing and leaves the files as the artifact `release-files`.

**When a run fails.**
Before "Publish the GitHub Release" nothing is public: fix the cause and start a new run.
If publishing stopped and left a draft, delete the draft on the Releases page, then "Re-run failed jobs" (the signature is reused).
If only "The public addresses serve it" failed, GitHub was slow: "Re-run failed jobs" asks again and then starts the web demo.
If GitHub refuses to publish because workflow files on `main` changed while the run waited, start a new run.

### One-time setup (the owner)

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

### By hand, if GitHub cannot

1. On Windows, at the merged commit: `cargo.exe build --release --locked -p pulse-native` (with `--target-dir` in a Windows folder when the source is inside WSL), then `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1 -Exe <pulse-native.exe> -Out <folder>`.
2. In WSL, from the repository root at the same commit: `pass-env run -- scripts/sign-release.sh <folder>/Pulse-<version>-setup.exe` signs the setup, checks the signature and writes `pulse-windows.json`.
3. `gh release create v<version> --draft --target <commit> --title "Pulse <version>" --notes-file release-notes/<version>.md` with the setup, its `.sig` and `pulse-windows.json`; the owner reviews the draft and publishes it.

### Building the installer

- `apps/native/build.rs` embeds the icon (`apps/native/assets/pulse.ico`), the version details (ProductName and FileDescription "Pulse", company "n8builds.dev") and a manifest (per-monitor-v2 DPI, Windows 10 and 11) through `rc.exe`.
  The resource step runs only when the build host is Windows, so `cargo clippy --target x86_64-pc-windows-msvc` from WSL needs no resource tools.
- The icon is generated, not drawn by hand: `python3 scripts/make-icon.py` (needs Python 3 and Pillow) rewrites `apps/native/assets/pulse.ico` with 16, 20, 24, 32, 48, 64 and 256 px images in the style of `apps/native/ui/logo.svg`.
- `THIRD-PARTY-NOTICES.md` is generated from `cargo metadata` for the Windows target: `python3 scripts/gen-notices.py` (hand-written part in `scripts/notices-head.md`).
  Regenerate it after dependency changes; the script prints any crate whose license is copyleft-only or unclear.
- `scripts\build-installer.ps1` writes `Pulse-<version>-setup.exe`.
  It uses the `makensis.exe` of the NSIS that Tauri downloaded (`%LOCALAPPDATA%\tauri\NSIS`), or one on PATH, or `-Makensis <path>`.
  `-TestName "Pulse Test"` builds an installer that uses that name for the folder, shortcut, uninstall entry, Run-key value and settings folder, so it never touches a real Pulse install.
  Without `-TestName` it refuses an exe that has no updater key or was built with the `test-updates` feature (see "Updates" below), so a release can never ship either.
- The signer is the Tauri CLI locked in `scripts/signer` (`npm ci --ignore-scripts`), run by `scripts/sign-setup.sh`; CI tests the same version (`TAURI_CLI` in `update.yml`), and `scripts/test_release.py` keeps the two equal.

### Updates

Pulse 0.7.0 and later update themselves, as Traybay does (`apps/native/src/update.rs` and `update/stage.rs`, on `n8-update` from [native-kit](https://github.com/n8watkins/native-kit)).
From 0.10.0 the owner's policy decides how, with one setting, **Updates**, at the end of Settings (`updates` in `settings.json`):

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
  The public half is `PULSE_KEY` in `apps/native/src/update.rs` (base64 of minisign's public key file, as `tauri signer generate` writes the `.pub` file); the private half and its password live in the password store and, for releases, as secrets of the GitHub environment `release`.
  The pair was made once with `scripts/make-updater-key.sh`, which refuses to run again while the entry exists; back up the password store, because a lost private key cannot be replaced.
- `.github/workflows/update.yml` tests all of this on GitHub's runners with a throwaway key made in the run: the signing steps above, and on Windows a test build (`--features test-updates`, which trusts the throwaway key and a feed on `127.0.0.1`, and reads the test switches `--install-update` and `--check-now`) installed as "Pulse Test", with the same code built as a newer version (`PULSE_TEST_VERSION` at compile time, test builds only).
  `scripts/update-e2e.ps1` then runs every case: a bad signature installs nothing; Off makes no request and Check now looks once; Ask me only shows; Install automatically keeps the newer setup without installing while Pulse runs and asks for the "ready" notice; a kept setup changed on disk is discarded; an install at start that fails (the installed exe held open) brings the old Pulse back and is never tried again, at that start or the next; a click installs with a progress bar; and the install at the next start is silent, comes before the panel shows (checked with `PULSE_SHOW=1`), brings Pulse back with its arguments and asks for the "updated" notice once.
  The workflow also takes pictures of the update rows, checks that no updater thread is alive while Pulse sits hidden, and measures processor time and memory with and without a feed.

The installer is per-user (no administrator rights): it installs to `%LOCALAPPDATA%\Programs\Pulse`, adds a Start menu shortcut and an Add/Remove Programs entry under HKCU, and closes a running Pulse from that folder first: it runs the installed `Pulse.exe --quit` (only when that exe is version 0.1.0 or later; waits up to 10 s, and ends that one launched process if it is still there), then, as a last resort only, ends any process still running from that exact folder (matched by full path, so a copy running from another folder is left alone).
Silent install: `/S` (starts Pulse at the end unless `/NORUN` is given).
Passive install: `/P` (a progress bar, no questions, no finish page; starts Pulse at the end the same way).
The updater adds `/UPDATE /R /ARGS <arguments>`: an update starts Pulse again only with `/R`, with the arguments after `/ARGS`, and keeps the Start menu shortcut as it is.
The exe is replaced by renaming (the old one is set aside as `Pulse.exe.old` until the new one is in place), so a locked file never raises a dialog; a passive or silent install that cannot close Pulse or replace it leaves with exit code 2 and, with `/R`, starts the Pulse that was there again.
Every run appends what it did to `%TEMP%\Pulse setup.log`.
Uninstall keeps the settings in `%APPDATA%\Pulse` unless you answer yes (a silent uninstall always keeps them).
"Start with Windows" is owned by the app; the uninstaller only removes its Run value when it points into the install folder.

The installer and the exe are not code signed, so Windows SmartScreen will warn ("Windows protected your PC") on first run; choose "More info", then "Run anyway".

### Web demo

The demo on Pulse's build page at [n8builds.dev](https://n8builds.dev) is Pulse's own panel compiled to WebAssembly on sample readings (`apps/pulse-web-demo`); it is a demo, never a product, and Pulse itself stays Windows-only.
For a release tag, `.github/workflows/web-demo-release.yml` builds it from the tag's source, runs its headless Chromium test, takes the posters (the CI pictures of the expanded panel, light and dark) on a Windows runner, and packs it with `apps/pulse-web-demo/scripts/package-demo.mjs` as the workflow artifact `pulse-web-demo-<tag>`.
The pack is `pkg/` (the wasm after `wasm-opt -Oz` and its JavaScript glue), `poster-light.png` and `poster-dark.png`, `demo.json` (version, commit, Slint's version, every file's size and SHA-256, the functions, scenes, looks, `data-` attributes and events) and `notices/` (a Slint attribution note, Slint's badge files unchanged, and the SIL Open Font License texts of Inter and Space Grotesk).
It changes no installer, updater feed, release file or version.
The release workflow starts it on the new tag once the release is served; it can also be run by hand ("Run workflow", choosing the tag under "Use workflow from"), and it refuses anything but a `v*` tag whose release is public and has `pulse-windows.json`.

The demo always matches the version people can install (the owner's policy of 2026-12-22, the same for Traybay):

- One approval releases the app, and its demo follows by itself; a rejected or failed release leaves the live demo as it was.
- Pull requests build and test the demo and publish nothing, so the page never shows a feature nobody can download.
- A pull request that adds a feature people see also shows it in the demo, or says why it cannot (it needs real Windows data, say).
  CI fails when the demo breaks, not when a feature is missing from it, so this is for the author and the reviewer.
- A fix to the demo alone ships in a patch release, so the two versions never differ.

Where it is published (the owner's decision of 2026-12-13, the same for every desktop app's demo):

- Job `publish` needs the pack job, downloads its artifact and runs `apps/pulse-web-demo/scripts/publish-demo.mjs --app pulse`, the same script as Traybay's.
  It uploads to the Cloudflare R2 bucket `n8builds-demos`, from which the website loads the demo.
- It runs in the GitHub environment `demo-publish`, which only `v*` tags may use and which asks for no approval (the owner's decision of 2026-12-21: approving the release covers its demo), with the environment secrets `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY` (an R2 API token with Object Read & Write on `n8builds-demos` only) and `CLOUDFLARE_ACCOUNT_ID`, and `contents: read`.
- It uploads with the AWS CLI already on GitHub's ubuntu runners (`s3api put-object`) to R2's S3-compatible API at `https://<account id>.r2.cloudflarestorage.com`, region `auto`.
  A token limited to one bucket is an object-level token, and Cloudflare documents those as working only with the S3-compatible API, not the REST API that `wrangler r2 object put` uses.
  Checksums are sent only when an operation requires them (`AWS_REQUEST_CHECKSUM_CALCULATION=when_required`), as Cloudflare does not document R2 support for the checksum trailer recent AWS CLI versions add.
- The keys are `pulse/<version>/<pack files>` (the version without its leading `v`), then `pulse/latest.json` last: `{ "version", "path", "demo" }` with the pack's `demo.json` inside.
  Versioned files are sent with `Cache-Control: public, max-age=31536000, immutable`, `latest.json` with `public, max-age=300`, and each file's content type by its extension (an unknown extension fails the job).
- A version is never overwritten: the script stops when `head-object` finds `pulse/<version>/demo.json`, and when `head-object` fails with anything but a 404 (a 403 or a network error never counts as free).
  It also stops when the tag's version differs from the pack's.
  `demo.json` is the last versioned file uploaded, so a run cut short can be run again.
- Every pull request's "Web demo" CI job packs the demo and runs the script with `--dry-run` on that pack, printing each key, content type and cache header without calling anything, and runs `npm run test:publish`.

## Built with

Pulse's interface is built with [Slint](https://slint.dev), used under the Slint Royalty-free Desktop, Mobile, and Web Applications License v2.0.
See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<a href="https://slint.dev">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/slint/MadeWithSlint-logo-dark.svg">
    <img src="docs/media/slint/MadeWithSlint-logo-light.svg" alt="#MadeWithSlint" width="160">
  </picture>
</a>
