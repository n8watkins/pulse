# Release notes

One file per version, `release-notes/<version>.md` (for example `0.11.0.md`), added in the pull request that raises the version.
It becomes the body of the GitHub Release "Pulse <version>", and the release workflow refuses to run without it.

Write for the person using Pulse, in this shape:

```markdown
## Pulse <version>

### Added

- **A short bold lead.** One or two plain sentences about what it does.

### Changed

- **A short bold lead.** What is different now.

### Fixed

- **A short bold lead.** What was wrong and no longer is.

### Good to know

- Anything that might surprise.

### Install

Pulse 0.7.0 and later can update to this version from Settings.
For a first install, download `Pulse-<version>-setup.exe` below.
The installer is not code signed: if SmartScreen says "Windows protected your PC", choose More info, then Run anyway.
```

Leave out a section with nothing in it.
Keep the Install section, with the new file name.
