# Pulse

Pulse is a native Windows tray app that shows live system health in a small panel.

<p>
  <img src="docs/media/pulse-window-dark.png" alt="The Pulse panel in the dark theme, on sample data." width="380">
  <img src="docs/media/pulse-top-apps.gif" alt="Pulse's Top apps list switching between memory and processor, on sample data." width="380">
</p>

It lives only in the system tray: no taskbar button and no Alt+Tab entry.
Click its tray icon or press Alt+Shift+P to open the panel.
It is light: version 0.4.1 measured about 7 MB of memory while hidden and 12 MB with the panel open.

## What it shows and does

- Processor and memory use, with charts over 3 minutes, 1 hour or 24 hours.
- The top apps by memory or processor, with their icons.
- Graphics cards, drives, network and battery, each on a tile that can be hidden.
- WSL: what the Linux VM uses against its limits, its dev servers, and coding-agent sessions (Claude Code, Codex CLI and others).
- A Windows notification when memory stays nearly full, on by default at 90 percent.
- Problems such as a nearly full drive on the panel's title row.
- A light, dark or system theme, an expanded and a compact view, and a shortcut you can change.

[FEATURES.md](docs/FEATURES.md) describes every part of the panel.

## Install

1. Download `Pulse-<version>-setup.exe` from the [latest release](https://github.com/n8watkins/pulse/releases/latest).
2. Run it.

The installer is not code signed, so Windows SmartScreen may say "Windows protected your PC": choose "More info", then "Run anyway".
It installs for the current user only, and Pulse starts with Windows unless you switch that off in Settings.

To remove Pulse, use "Installed apps" in Windows Settings.
Your Pulse settings are kept unless you answer yes to removing them.

## Requirements

- Windows 10 or 11, x64.
- No administrator rights: Pulse never asks for them.
- There is no macOS or Linux version and none is planned: nearly everything Pulse reads comes from Windows itself.

## Updates

Pulse 0.7.0 and later update themselves from this repository's GitHub releases, and accept only setups signed with Pulse's updater key.
The **Updates** setting chooses how:

- **Install automatically** (the default): a newer version is downloaded in the background and installed the next time Pulse starts, never while it runs.
- **Ask me**: Settings shows that a version is available, and nothing is downloaded until you click Install.
- **Off**: Pulse never checks by itself; Check now still looks once.

## What it reads, and the network

Pulse reads figures about this PC from Windows: processor, memory, running programs, graphics cards, drives, network adapters and battery.
With WSL, it also asks a distro that is already running for its programs, ports and swap, and reads `.wslconfig` for the VM's limits; it never starts or wakes WSL.
The charts are kept in memory only, and your settings are saved in `%APPDATA%\Pulse`.

The only thing Pulse itself fetches over the network is its update: the installed copy asks GitHub a minute after it starts and then once a day, and downloads a newer setup from there.
With Updates set to Off it makes no request unless you click Check now.

## Build from source

On Windows, with [rustup](https://rustup.rs) and the Microsoft C++ build tools:

```sh
cargo build --release -p pulse-native
```

The app is `target\release\pulse-native.exe`; a build like this does not check for updates.
[DEVELOPMENT.md](docs/DEVELOPMENT.md) covers tests, measuring and building from WSL.

## Documentation

| Document | What is in it |
| --- | --- |
| [FEATURES.md](docs/FEATURES.md) | How every part of the panel behaves, and what each figure is read from. |
| [DEVELOPMENT.md](docs/DEVELOPMENT.md) | Repository layout, build, tests, measuring, test switches, adding a card. |
| [RELEASING.md](docs/RELEASING.md) | Releases, the installer, the updater, the web demo, dependency updates. |
| [MAINTAINING.md](docs/MAINTAINING.md) | One page for coming back after a long break. |
| [HARDWARE-READINGS.md](docs/HARDWARE-READINGS.md) | Which hardware readings work without a driver. |
| [Release notes](release-notes/README.md) | The format of the notes, one file per version. |

## Built with

Pulse's interface is built with [Slint](https://slint.dev), used under the Slint Royalty-free Desktop, Mobile, and Web Applications License v2.0.
See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<a href="https://slint.dev">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/slint/MadeWithSlint-logo-dark.svg">
    <img src="docs/media/slint/MadeWithSlint-logo-light.svg" alt="#MadeWithSlint" width="160">
  </picture>
</a>

## License

[MIT](LICENSE).
