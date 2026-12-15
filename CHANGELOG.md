# Changelog

All notable changes to LogShark are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.0] - 2026-12-15

### Added

- **Close button on log tabs**: each log's tab in the sidebar has an ×
  (always on the active tab, on hover for the others).
- **Update check**: once a day, LogShark asks GitHub whether a newer release
  exists and offers **Download** (the file for your platform), **What's new**
  or **Skip this version**. Check any time with **Help → Check for Updates…**;
  turn the daily check off in Settings. Nothing is downloaded without asking.

## [0.2.0] - 2026-12-13

### Added

- Menu bar with File, Edit, View, Playback and Help: in the title bar on
  Windows and Linux, the native menu bar on macOS.
- **File → Open Log…** (Ctrl/⌘O) now opens a log in place of the open ones;
  they close only once the new log has loaded. **Add Log to Compare…**
  (Ctrl/⌘⇧O) keeps the previous behavior.
- **Open Recent** submenu, **Close All Logs** (Ctrl/⌘⇧W), playback speed
  menu, **Keyboard Shortcuts** (F1) and **About** dialogs.
- Ctrl/⌘ += and Ctrl/⌘ − zoom the chart without clicking it first.

## [0.1.0] - 2026-12-09

First public release.

### Added

- **Opening logs**: File → Open, drag-and-drop onto the window, recent files,
  and file paths on the command line. Several logs can be open at once, each
  with its own accent color. Loading runs in the background with progress and
  cancel.
- **CSV/TSV parser** with delimiter sniffing (`,` `;` tab `|`), preamble,
  header and units-row detection, units read from headers (`Boost (psi)`,
  `RPM [rpm]`), decimal commas, Windows-1252 and UTF-16 files, and time
  columns in s, ms, µs or clock timestamps. Time resets and midnight
  rollovers are repaired. Problems appear as warnings in the app.
- **Channel browser**: grouped by category, filterable, with unit, min/max
  and a sparkline per channel. Click to plot, or drag onto the chart or gauges.
- **Chart**: multiple channels on a shared time axis, each with its own
  auto-scaled Y axis; scroll/pinch zoom, drag to pan, shift-drag box zoom,
  double-click to reset; crosshair with an interpolated value readout. Traces
  are decimated per pixel with a min/max envelope so spikes are never lost.
- **Playback**: play a log in real time at 0.5×–16× with a transport bar,
  scrubber and playhead; the chart follows the playhead when zoomed in.
- **Gauges**: dial, bar and digital gauges in a strip under the chart,
  showing values at the playhead or under the mouse. Add several at once from
  a checklist picker or by dragging channels; drag gauges to reorder them;
  hide and show the strip.
- **Settings**: theme (system, dark, light), reopen last log, sidebar on
  launch, line width, value readout, and auto-select tags that plot matching
  channels when a log opens (with `*` and `?` wildcards).
- **App icon** on every platform: embedded in `logshark.exe` (taskbar, title
  bar, Explorer), in `LogShark.app` (Dock, Finder), and for Linux as an X11
  window icon plus a desktop entry and icons installed by `install.sh`.
- **Performance**: a 1,000,000-row log parses in about 0.3 s, and the chart
  draws 8 traces over 1M samples in about 3 ms of CPU per frame.

[0.1.0]: https://github.com/danaships/LogSharkApp/releases/tag/v0.1.0
[0.2.0]: https://github.com/danaships/LogSharkApp/releases/tag/v0.2.0
[0.3.0]: https://github.com/danaships/LogSharkApp/releases/tag/v0.3.0
