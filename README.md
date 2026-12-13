<p align="center">
  <img src="assets/icon/png/logshark-128.png" width="96" alt="LogShark app icon">
</p>

<h1 align="center">LogShark</h1>

<p align="center">
  A fast, native, offline viewer for engine ECU data logs.<br>
  Open a CSV export from your tuning tool, plot it, play it back, and watch it on gauges.
</p>

<p align="center">
  <a href="https://github.com/your-username/logshark/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/your-username/logshark/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/your-username/logshark/actions/workflows/windows.yml"><img alt="Windows build" src="https://github.com/your-username/logshark/actions/workflows/windows.yml/badge.svg"></a>
  <a href="https://github.com/your-username/logshark/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/your-username/logshark"></a>
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue">
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
</p>

![LogShark: a zoomed-in WOT pull with the playhead, value readout and gauges](docs/screenshots/hero.png)

LogShark is a desktop app written in Rust on [GPUI](https://gpui.rs), the GPU UI
framework behind the Zed editor. It handles million-row logs without stutter,
works with no internet connection, and never uploads your data anywhere.

> **Status: 0.1, early release.** The core viewer works well. Analysis tools,
> log comparison and tool-specific import profiles are on the
> [roadmap](#roadmap).

## Contents

- [Features](#features)
- [Download](#download)
- [Quick start](#quick-start)
- [Examples](#examples)
- [Supported log formats](#supported-log-formats)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Settings](#settings)
- [Performance](#performance)
- [Building from source](#building-from-source)
- [Roadmap](#roadmap)
- [License](#license)

## Features

### Charts that keep every spike

Plot any number of channels on a shared time axis. Each channel gets its own
auto-scaled Y axis, so RPM, boost and AFR all fill the chart. Traces are drawn
with a per-pixel min/max envelope: a single-sample knock spike in a
million-row log still shows up when you're fully zoomed out.

- Scroll or pinch to zoom around the cursor, drag to pan, **shift-drag** to
  box-zoom, double-click to reset.
- A crosshair readout shows every channel's interpolated value under the mouse.

![Ten-minute street session, fully zoomed out](docs/screenshots/overview.png)

### Real-time playback and gauges

Press **Space** to play the log in real time, or at up to 16× speed. The
playhead moves across the chart, the view follows it when you're zoomed in,
and the gauges underneath show live values: dial, bar or digital.

![Playback at 4× with gauges](docs/screenshots/playback.gif)

### Drag and drop

Drag a channel from the sidebar onto the chart to plot it. Drop it on an
empty part of the gauge strip to add a gauge, or on an existing gauge to swap
its channel. Drag gauges by their card to reorder them.

**Add gauge** opens a checklist of channels: tick as many as you like and
they're added straight away (untick to remove). Type to filter, and Enter adds
the top match.

![Dragging the IAT channel onto the gauge strip](docs/screenshots/drag.png)

### Auto-select tags

Tell LogShark which channels you always look at. When a log opens, channels
matching your tags are plotted automatically, in tag order. The settings
panel shows a live preview of what each tag matches in the open log.

![Settings panel with auto-select tags](docs/screenshots/settings.png)

### Light and dark themes

Dark by default, with a light theme, or follow your operating system.

![Light theme](docs/screenshots/light.png)

### Also

- **Menu bar** with File, Edit, View, Playback and Help (the native menu bar
  on macOS). **File → Open Log** replaces what's open; **Add Log to Compare**
  opens a log alongside; **Open Recent** lists your last ten logs.
- **Multiple logs** open at once, each with its own accent color.
- **Channel browser** grouped by category (Engine, Boost, Fueling, Ignition,
  Temps, Other) with filter, units, min/max and sparklines.
- **Forgiving parser**: delimiter and header detection, units from headers,
  decimal commas, legacy encodings, repaired time resets. Problems are shown
  as warnings, never crashes.
- **Background loading** with progress and cancel, so the window never freezes.

## Download

Grab the latest build for your platform from the
[**Releases** page](https://github.com/your-username/logshark/releases/latest).

| Platform | File | Notes |
|---|---|---|
| macOS (Apple Silicon) | `LogShark-<version>-macos-arm64.zip` | Unzip and move **LogShark.app** to Applications. The app isn't notarized yet, so the first time, right-click it and choose **Open**. |
| macOS (Intel) | `LogShark-<version>-macos-x86_64.zip` | Same as above. |
| Windows (64-bit) | `LogShark-<version>-windows-x86_64.zip` | Unzip and run `logshark.exe`. If SmartScreen warns about an unknown publisher, choose **More info → Run anyway**. |
| Linux (x86_64) | `LogShark-<version>-linux-x86_64.tar.gz` | Extract, then run `./install.sh` to add LogShark to your app menu with its icon (or just run `./logshark`). Needs Vulkan, Wayland or X11, and `libxkbcommon` (present on most desktops). |

Every archive includes a few sample logs in `samples/` to try right away.

**Latest Windows build:** every push to `main` also produces a Windows build.
Open the latest successful
[Windows build run](https://github.com/your-username/logshark/actions/workflows/windows.yml)
and download the `LogShark-windows-x86_64-…` artifact at the bottom (requires
a GitHub login; kept for 30 days).
Each release also lists SHA-256 checksums.

## Quick start

1. Launch LogShark.
2. Use **File → Open Log…** (**Ctrl+O**, **⌘O** on macOS), or drop a log file
   onto the window. To compare, use **File → Add Log to Compare…** or drop a
   second file.
3. Channels matching the default tags (`RPM`, `Engine Speed`, `Boost`, `AFR`,
   `Lambda`) are plotted automatically. Click any other channel in the
   sidebar to add it.
4. **Shift-drag** across a pull to zoom in, then press **Space** to play it back.
5. Click **Add gauge** (or drag channels down) to watch values on gauges.

## Examples

### Open logs from the command line

```sh
# Open one log
logshark pull_3rd_gear.csv

# Open several logs at once; each gets its own color and sidebar tab
logshark baseline.csv new_tune.csv
```

On macOS, the binary is inside the app bundle:

```sh
/Applications/LogShark.app/Contents/MacOS/logshark ~/logs/pull.csv
```

### Auto-select tags

Each plain tag picks the **single best match** (exact name, then starts with,
then whole word, then any substring), so overlapping names stay predictable.
Tags with `*` or `?` pick **every** match.

| Tag | Matches in a typical log | Why |
|---|---|---|
| `Boost` | Boost | Exact match beats "Boost Target" |
| `RPM` | Engine Speed | Matches the original header `Engine Speed (rpm)` |
| `Knock*` | Knock Retard Cyl 1, Knock Retard Cyl 2, … | Wildcard picks all matches |
| `*Temp*` | Coolant Temp, Oil Temp, … | Wildcard anywhere in the name |
| `IAT` | IAT | Exact match |

Tags are matched case-insensitively against both the cleaned-up channel name
and the original column header. Up to 12 channels are auto-plotted.

### Inspect a pull, step by step

1. Plot RPM, boost, AFR and timing (or let your tags do it).
2. **Shift-drag** from just before the pull to just after it.
3. Click where the pull starts to put the playhead there.
4. Choose **0.5×** and press **Space** to watch it in slow motion with the gauges.
5. Hover anywhere to read exact values; the gauges follow the mouse while paused.

### Try the bundled samples

```sh
logshark samples/street_session.csv     # 10-minute drive with several WOT pulls
logshark samples/pull_3rd_gear.csv      # one-minute session with two pulls
logshark samples/euro_semicolon.csv     # semicolon-delimited, decimal commas, metric units
logshark samples/timestamped_ms.tsv     # tab-separated, millisecond time column, units row
```

The samples are synthetic, produced by the deterministic generator in
`tools/gen-samples`.

## Supported log formats

LogShark 0.1 reads **delimited text logs**: CSV, TSV, and semicolon- or
pipe-delimited files. Most tuning tools can export one of these.

What the parser handles automatically:

| Feature | Example |
|---|---|
| Delimiter detection | `,` `;` tab `\|` |
| Metadata lines above the header | `Vehicle: WRX` / `Firmware: 1.2` |
| Units in the header | `Boost (psi)`, `RPM [rpm]` |
| A separate units row under the header | `Time,RPM,MAP` then `s,rpm,kPa` |
| Decimal commas | `0,05;850;1013,2` |
| Time columns | seconds, milliseconds, microseconds, `12:34:56.789`, `2024-03-01 12:00:00` |
| Text encodings | UTF-8, UTF-16, Windows-1252 |
| Messy data | empty cells, `N/A`, `ON`/`OFF`, footer lines, short rows |

A minimal log that works:

```csv
Time (s),Engine Speed (rpm),Boost (psi),AFR
0.00,2510,-3.2,14.7
0.05,2580,-1.1,14.6
0.10,2690,1.8,12.9
```

Tool-specific profiles that rename channels and fill in units automatically
(COBB Accessport, HP Tuners, EcuTek, MHD, bootmod3, JB4, VCDS, MegaLogViewer,
Haltech, Link) are planned. Until then, their CSV exports open through the
generic parser. If one of your logs doesn't load correctly, please
[open an issue](https://github.com/your-username/logshark/issues) and attach
the file if you can.

## Keyboard shortcuts

| Action | macOS | Windows / Linux |
|---|---|---|
| Open log (replaces the open ones) | ⌘O | Ctrl+O |
| Add log to compare | ⌘⇧O | Ctrl+Shift+O |
| Close active log | ⌘W | Ctrl+W |
| Close all logs | ⌘⇧W | Ctrl+Shift+W |
| Filter channels | ⌘F | Ctrl+F |
| Toggle sidebar | ⌘B | Ctrl+B |
| Toggle gauges | ⌘J | Ctrl+J |
| Settings | ⌘, | Ctrl+, |
| Toggle theme | ⌘⇧T | Ctrl+Shift+T |
| Play / pause ¹ | Space | Space |
| Jump to start ¹ | Home | Home |
| Zoom in / out | ⌘= / ⌘−, or = / − ¹ | Ctrl+= / Ctrl+−, or = / − ¹ |
| Pan left / right ¹ | ← / → | ← / → |
| Reset zoom | 0 ¹ or ⌘0 | 0 ¹ or Ctrl+0 |
| Frame-time overlay ¹ | ⌘⇧F | Ctrl+Shift+F |
| Keyboard shortcuts | F1 | F1 |
| Quit | ⌘Q | Ctrl+Q |

¹ When the chart has focus (click it first).

## Settings

Open settings with the gear icon or **Ctrl+,** / **⌘,**. Changes apply
immediately and are saved to:

| Platform | Location |
|---|---|
| macOS | `~/Library/Application Support/dev.LogShark.LogShark/settings.json` |
| Windows | `%APPDATA%\LogShark\LogShark\config\settings.json` |
| Linux | `~/.config/logshark/settings.json` |

| Setting | Default |
|---|---|
| Theme | Dark (or System / Light) |
| Reopen last log on launch | Off |
| Show channel sidebar on launch | On |
| Line width | 1.25 px |
| Value readout next to the crosshair | On |
| Auto-select channels when a log opens | On, tags `RPM`, `Engine Speed`, `Boost`, `AFR`, `Lambda` |

The file is plain JSON and safe to edit by hand. Missing or invalid values
fall back to defaults.

## Performance

Measured on a 2-core Linux machine, so expect better on a typical desktop:

| What | Result |
|---|---|
| Parse a 1,000,000-row × 14-channel CSV (80 MB) | ~0.3 s |
| Build decimation pyramids, 8 channels × 1M samples | ~27 ms |
| Chart paint (CPU), 8 traces × 1M samples, zoom/pan sweep | p50 3.3 ms, p95 5.6 ms |

How: data is stored column-wise as `f32`, parsing runs in parallel, and each
frame draws one min/max bar per pixel column (instanced on the GPU) instead
of millions of line segments.

Reproduce:

```sh
cargo run -p gen-samples --release -- --large    # writes samples/large_1m.csv
cargo run -p logshark-formats --release --example parse_timing -- samples/large_1m.csv
cargo run -p logshark-render --release --example frame_geometry
LOGSHARK_BENCH=600 cargo run --release -- samples/large_1m.csv   # in-app sweep, prints frame times
```

Press **Ctrl+Shift+F** over a chart for a live frame-time overlay.

## Building from source

Requires a current **stable Rust** toolchain ([rustup.rs](https://rustup.rs)).
The first build takes a few minutes.

```sh
git clone https://github.com/your-username/logshark.git
cd logshark
cargo run --release                                  # launch
cargo run --release -- samples/street_session.csv    # launch with a log
```

Platform prerequisites:

- **macOS**: Xcode command-line tools (`xcode-select --install`).
- **Windows**: Visual Studio Build Tools with "Desktop development with C++".
- **Linux** (Debian/Ubuntu):

  ```sh
  sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
    libwayland-dev libx11-xcb-dev libvulkan-dev libfontconfig-dev libfreetype-dev
  ```

Development checks (the same ones CI runs):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Project layout

```
crates/
  logshark-core/      data model: logs, columnar channels, time base, units
  logshark-formats/   parsers and format detection
  logshark-math/      math channel expressions (planned)
  logshark-render/    decimation, chart geometry, axis ticks, palette (no UI)
  logshark-app/       the GPUI desktop application
tools/gen-samples/    deterministic synthetic log generator
samples/              small sample logs
assets/               logo, app icons (assets/icon), Linux desktop entry, UI icons, fonts
docs/                 screenshots and the design plan
```

### Releasing

Releases are automatic. Whenever `main` gets a version that hasn't been
released yet, the [release workflow](.github/workflows/release.yml) builds
macOS (Apple Silicon and Intel), Windows and Linux packages, tags `v<version>`
and publishes a GitHub release. The notes are that version's section of
[CHANGELOG.md](CHANGELOG.md), followed by GitHub's list of merged changes.
Pushes that don't change the version don't create a release.

1. As you work, add notes under `## [Unreleased]` in `CHANGELOG.md`.
2. When you're ready to ship, bump the version. This updates `Cargo.toml`,
   `Cargo.lock` and the changelog heading:

   ```sh
   scripts/bump-version.sh 0.2.0
   ```

3. Commit and push:

   ```sh
   git commit -am "Release v0.2.0"
   git push
   ```

About 20 minutes later, the release is published with downloads for every
platform. To build the packages without releasing, run the **Release**
workflow manually from the Actions tab.

## Roadmap

From the [design plan](docs/PLAN.md):

- Stacked, synced chart panes, range statistics and named markers
- Overlaying and time-aligning multiple logs
- Tool-specific import profiles and channel-name normalization
- Scatter plots, histograms and ECU-style heatmap tables
- Math channels (`boost_psi * 0.0689`, `derivative(rpm)`, …) and unit conversion
- Saved sessions, PNG and CSV export, and a command palette
- Signed and notarized builds

Ideas and bug reports are welcome in
[Issues](https://github.com/your-username/logshark/issues).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Bundled third-party assets keep their own licenses: the
[Inter](https://rsms.me/inter/) and
[JetBrains Mono](https://www.jetbrains.com/lp/mono/) fonts (SIL Open Font
License, see `assets/fonts/`) and [Lucide](https://lucide.dev) icons (ISC, see
`assets/icons/LICENSE-LUCIDE`).
