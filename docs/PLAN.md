# LogShark — Implementation Plan

Status: **draft for review** · Written 2026-12-09 · No code written yet.

---

## 1. GPUI: where things stand (December 2026)

Findings from crates.io, docs.rs and the downloaded `gpui-pre 0.3.16` source:

| Option | State | Verdict |
|---|---|---|
| `gpui = "0.2.2"` (crates.io, official) | Last published 2025-10-22, 14 months old. Single crate, no `gpui_platform` split. Modern APIs (gestures/`PinchEvent`, AccessKit, newer `PathBuilder`) are missing. | ❌ Too stale |
| `gpui = { git = "zed-industries/zed" }` | Current, but it pulls the whole Zed monorepo, moves every commit, and needs `gpui_platform` as a separate git crate. | ⚠️ Works, but brittle |
| **Official standalone GPUI repo** | On 2026-11-23 Zed announced GPUI is moving to its own repo, with a crates.io release "in the following weeks". Version, packages and date not announced yet. | ⏳ Not available yet. Migrate when it ships |
| `gpui-pre 0.3.x` | Weekly crates.io snapshots of Zed's GPUI. 0.3.16 = `zed@344bcda`, published 2026-12-07. Comes with `gpui-pre-platform`. | ✅ Current, versioned, reproducible |
| `gpui-kit 0.13.0` (longbridge, formerly `gpui-component`) | Published 2026-12-07. Pins `gpui-pre =0.3.16` and re-exports `gpui`, `gpui-base`, `gpui-component` and Lucide assets. Ships weekly, with breaking changes. Optional `gpui-fast` backend. | ✅ **Chosen** |
| Community forks (`gpui-ce`, `gpui-box`, `gpui-fast`) | Independent distributions. | ❌ Not needed. Avoid fragmenting |

### Decision

```toml
# crates/logshark-app/Cargo.toml
gpui-kit = { version = "=0.13.0" }   # pins gpui-pre =0.3.16
```

Reasons:
- **One coherent, pinned pair.** GPUI and the component library always match. There are no git dependencies or `[patch]` sections, and builds work offline once `Cargo.lock` is committed.
- **Exact pin (`=`).** gpui-kit ships a breaking minor release about once a week. Upgrades happen on purpose at milestone boundaries, never by accident.
- **Migration path.** When Zed publishes the standalone GPUI crate, we can switch, as long as gpui-kit follows (likely, since it already abstracts its backend via `gpui-pre`/`gpui-fast` features). All GPUI usage stays in `logshark-app`, so a migration touches one crate.

### API surface we depend on (verified in gpui-pre 0.3.16 source)

| Need | API |
|---|---|
| App/window | `gpui_kit::application().with_assets(..).run(\|cx\| ..)`, `gpui_kit::init(cx)`, `gpui_kit::open_window(WindowOptions, cx, \|w, cx\| cx.new(..))` (mounts the kit `Root`) |
| Views | `impl Render for T { fn render(&mut self, &mut Window, &mut Context<Self>) -> impl IntoElement }`, `Entity<T>`, `cx.notify()`, `cx.observe`, `EventEmitter` |
| Custom title bar | `WindowOptions { titlebar: Some(TitlebarOptions { appears_transparent: true, .. }), window_decorations: Some(WindowDecorations::Client), .. }` plus our own drag region and window controls on Linux/Windows |
| Custom painting | `canvas(prepaint, paint)`; `PathBuilder::stroke(px(w))` / `::fill()` / `.dash_array()` → `Path` → `window.paint_path(path, color)`; `window.paint_quad`; `window.paint_layer`; text via `window.text_system().shape_line(..)` |
| Input | `on_mouse_down/move/up`, `on_scroll_wheel`, `on_pinch(PinchEvent)`, `on_drag`/`on_drop<T>` (sidebar → pane DnD), `FileDropEvent` (`ExternalPaths`) for OS file drops |
| Actions/keys | `actions!(logshark, [..])`, `cx.bind_keys([KeyBinding::new("cmd-k", .., Some("Workspace"))])`, `.key_context()`, `.on_action()` |
| Lists | `uniform_list` (channel browser, virtualized) |
| Async | `cx.background_executor().spawn(..)`, `cx.spawn(async move \|this, cx\| ..)` with `WeakEntity::update` |
| Dialogs | `cx.prompt_for_paths(PathPromptOptions)`, `cx.prompt_for_new_path(..)` |
| Animation | `with_animation(id, Animation::new(dur).with_easing(..), ..)` |

**Important constraint found:** `Window::render_to_image` exists only behind GPUI's `test-support` feature, so it can't be used for **PNG export** in release builds. Plan: export re-renders the chart offscreen with **tiny-skia**. It uses the same decimated geometry, axis ticks and theme as the on-screen view (see §6). That also makes export resolution-independent (for example 2× for retina-quality PNGs).

### gpui-component (gpui-kit) evaluation

| Need | Use from gpui-kit? | Notes |
|---|---|---|
| Text input (search, math editor, marker names) | ✅ `Input` | Includes validation states. The math editor may use its code-editor component for highlighting later |
| Menus / context menus / popovers / tooltips | ✅ | |
| Dock panels (analysis views as tabs/splits) | ✅ `Dock` | Serializable. Its layout state goes into our session file |
| Resizable splits (stacked chart panes, sidebars) | ✅ `Resizable` | |
| Command palette | ⚠️ Build our own on `Input` + `List` + fuzzy matcher | Few palette primitives exist, so we own the ranking and UX |
| Icons | ✅ Lucide bundled (`gpui-kit-assets`) | Matches the spec |
| Theme | ✅ but **driven by our tokens** | We build gpui-kit's `Theme` from our `logshark::Theme` at startup and on theme switch, so views never hardcode colors |
| Charts | ❌ Built-in charts aren't designed for 1M points, synced cursors or min/max envelopes | Custom `canvas` renderer |
| Accessibility | ✅ AccessKit roles in kit components | Our custom canvas gets manual a11y labels in M10 |

**Fallback:** if gpui-kit's styling fights the design spec, we drop to `gpui-base` (unstyled behavior: focus, popover positioning, list state) and style everything ourselves. Same dependency, different feature set.

**Toolchain:** Rust stable, edition 2024. The container has 1.97.0. `rust-toolchain.toml` pins the stable channel with `clippy` and `rustfmt`.

---

## 2. Workspace layout

```
logshark/
  Cargo.toml                 # [workspace], shared lints, profiles
  rust-toolchain.toml
  crates/
    logshark-core/           # data model (no deps beyond std + serde + thiserror)
    logshark-formats/        # sniffing, CSV/TSV parsing, profiles, normalization
    logshark-math/           # expression lexer/parser/typechecker/evaluator
    logshark-render/         # decimation, ticks, palette, scales, chart geometry, tiny-skia export
    logshark-app/            # GPUI binary (the only crate that depends on gpui-kit)
  tools/
    gen-samples/             # binary: deterministic synthetic log generator
  samples/                   # small committed samples; 1M-row file generated, git-ignored
  benches/ (per crate)       # criterion: parse, decimate, frame-geometry
  assets/                    # fonts (Inter, JetBrains Mono — OFL), logo SVG, icons
  .github/workflows/ci.yml
```

Workspace lints: `clippy::unwrap_used = "deny"` and `expect_used = "deny"` for non-test code (allowed in `#[cfg(test)]`). `unsafe_code = "forbid"` everywhere except where memmap2 needs it, which is isolated in one function with a SAFETY note.

### Dependency choices

| Crate | Where | Why |
|---|---|---|
| `gpui-kit =0.13.0` | app | See §1 |
| `serde`, `serde_json`, `ron` | core/app | Sessions (RON by default, since it's human-editable; JSON also supported) |
| `thiserror` | core libs | Typed errors that surface in the UI. `anyhow` only at the app boundary |
| `memchr` | formats | Fast line/delimiter scanning |
| `lexical-core` (or `fast-float2`) | formats | 3–5× faster float parsing than `str::parse`. Decided by benchmark in M2 |
| `memmap2` | formats | Zero-copy reads for 100 MB+ files |
| `encoding_rs` + `chardetng` | formats | VCDS and some EU tools export Windows-1252/UTF-16 |
| `jiff` | formats | Absolute-timestamp time columns (timezone-correct, modern) |
| `rayon` | formats/render | Parallel column parsing after row splitting, plus pyramid building |
| `tiny-skia`, `png`, `ab_glyph` | render | Offscreen PNG export with embedded fonts |
| `nucleo-matcher` | app | Fuzzy matching for the command palette and channel search |
| `directories` | app | Config dir for recent files and preferences |
| `proptest`, `criterion`, `insta` | dev | Property tests (decimation, math), benchmarks, parser snapshot tests |

The math parser is **hand-written** (Pratt parser, no parser-generator dependency). The grammar is tiny, and a hand-written parser gives precise error spans for live validation.

The CSV reader is **hand-written** rather than `csv`. We need sniffing, decimal-comma handling, ragged rows and junk preambles (EcuTek and VCDS put metadata above the header), plus direct-to-columnar output without allocating per record. The `csv` crate stays as a test oracle for differential tests.

---

## 3. Data model (`logshark-core`)

```rust
pub struct Log {
    pub id: LogId,
    pub source: SourceInfo,          // path, detected format/profile, encoding, file size, parse warnings
    pub time: Vec<f64>,              // seconds from log start, monotonic (see below)
    pub channels: Vec<Channel>,
    pub meta: BTreeMap<String, String>, // vehicle, ECU, tool version...
    pub offset_s: f64,               // comparison alignment offset (session state)
}

pub struct Channel {
    pub id: ChannelId,
    pub original_name: String,       // always kept
    pub canonical: Option<CanonicalChannel>, // Rpm, Boost, Lambda, Afr, Timing, Knock, Iat, Tps, Load, Speed...
    pub display_name: String,
    pub unit: Unit,                  // parsed unit + quantity (Pressure, Temperature, Ratio...)
    pub category: Category,          // Engine, Boost, Fueling, Ignition, Temps, Other
    pub data: Vec<f32>,              // NaN = missing
    pub stats: ChannelStats,         // min/max/mean/count_valid, computed once
    pub origin: Origin,              // File | Math { expr }
}
```

- **Time base.** Non-monotonic time (logger resets, wrapped ms counters) is detected and repaired, and the repair shows up as a parse warning in the UI. Lookup at X is a binary search on `time`. Interpolation is linear, and a NaN neighbour means no value.
- **Sample-rate estimate.** The median of Δt, shown in the status bar.
- **Units.** `Unit { symbol, quantity, to_si: Affine }` makes conversion an affine transform applied at **display time**. Stored data is never rewritten. Per-channel override and global preference resolve to a `DisplayUnit`.
- **Memory.** 1M rows × 40 channels × 4 B ≈ 160 MB of f32 plus 8 MB of time. That's acceptable. Pyramids add about ⅓ more (see §5).

---

## 4. Parsing (`logshark-formats`)

Pipeline: `bytes → decode (encoding) → sniff → locate header → profile match → split rows → parse columns (parallel) → normalize → Log`.

1. **Sniff.** Score candidate delimiters (`, ; \t |`) by column-count consistency over the first ~200 non-empty lines. Decimal comma is detected when `;` is the delimiter and numeric fields match `\d+,\d+`.
2. **Header detection.** Choose the first row where most cells are non-numeric and the next N rows are mostly numeric at the same width. Rows above it become `meta` (`key: value` / `key,value` patterns).
3. **Units from headers.** Regexes for `Name (unit)`, `Name [unit]`, `Name - unit` and `Name_unit` suffixes, plus a separate units row (MegaLogViewer and HP Tuners put units on line 2).
4. **Time column.** Found by name (`Time`, `Timestamp`, `Offset`, `Time (s)`, `Time (msec)`...) plus monotonicity. Units can be s, ms, µs or an absolute timestamp (`jiff`, several formats). If there's no time column, we synthesize time from the sample index and flag it.
5. **Profiles** are data, not code. One `const` table or embedded RON per tool:
   ```ron
   Profile(
     id: "cobb_accessport", name: "COBB Accessport",
     signature: [HeaderContains("AP Info:"), HeaderContains("(RPM)")],
     time: Column("Time (sec)"),
     renames: { "Boost (psi)": "Boost", "Ign Timing (°)": "Timing" },
     units: { ... },
   )
   ```
   Planned profiles: COBB Accessport, HP Tuners VCM Scanner CSV, EcuTek, MHD, bootmod3, JB4, VCDS, MegaLogViewer CSV/`.msl` (tab-delimited text), Haltech NSP CSV, Link G4+/G4X CSV. Detection picks the highest signature score, with the generic CSV parser as fallback.
   **Honesty note:** I don't have real export files from these tools. Signatures come from public documentation and community samples. Each profile ships with a synthetic fixture that mimics the documented layout, and parser tests run against those fixtures. **Real-world sample files from you would make these much more reliable.** MegaLogViewer binary `.mlg` is **out of scope** unless you want it.
6. **Normalization.** An alias table maps names to canonical channels (`Engine Speed`, `RPM`, `EngSpd`, `Engine RPM` → `Rpm`) with confidence levels. Only exact or high-confidence matches are mapped. Ambiguous names (`Load`, `AFR` vs. `Lambda` units) stay unmapped. The original name is always kept and shown in tooltips.
7. **Progress and cancellation.** The parser takes a `&dyn Progress` (an atomic bytes-processed counter) and a cancel flag. The app polls them from `cx.spawn` to drive a progress bar. Errors come back as `ParseError { line, column, kind }` plus non-fatal `warnings`, and both appear in the UI.

---

## 5. Rendering math (`logshark-render`, UI-agnostic)

- **Min/max pyramid** per channel. Level 0 holds blocks of 64 samples, and each level above merges 2:1 (`[min, max, first_idx, last_idx]`). NaN-aware (a block that's all NaN is a gap).
- **Per-frame decimation.** For a pane of width W px at device scale, find the pyramid level where one block covers ≤ 1 pixel column, then merge blocks per column. Cost: **O(W · log N)** regardless of row count. When samples per pixel ≤ ~2, emit the raw polyline instead.
- **Geometry.** Each column produces one vertical segment (min→max), joined to the next column, which gives an envelope polyline that never drops spikes. Gaps (NaN) break the path.
- **Spike guarantee (tested).** For any input and any viewport, the global max and min inside the viewport appear in the decimated output (proptest).
- **LTTB** is used only for sparklines and the scatter-plot preview, where visual shape matters more than extremes.
- **Ticks.** "Nice numbers" (1/2/5 × 10ⁿ) targeting a pixel spacing. Time axis uses mm:ss.s formatting. Tested for monotonicity, bounds and no duplicate labels.
- **Palette.** 12 trace colors tuned for `#0E1013`, checked for ΔE separation and simulated deuteranopia/protanopia in a unit test. Red/amber are reserved for warnings and excluded from the trace palette (enforced by test).
- **`ChartScene`.** A UI-independent description of a pane: polylines, quads and text runs in logical pixels. Both the GPUI canvas and the tiny-skia exporter consume it, so PNG export matches the screen.

### 60 fps on 1M rows: frame budget strategy

- Decimation is O(W log N), so about 2000 columns × 10 traces ≈ 20k vertices per pane.
- **Tessellated `Path`s are cached** per pane, keyed by (viewport, size, scale, channel set). Crosshair moves and hover only repaint the overlay layer and clone cached paths (the pattern used by GPUI's own `paths_bench` example).
- If lyon stroke tessellation is still too slow during continuous zoom, the fallback is to draw dense regions as 1-px `paint_quad` column bars and only stroke sparse regions. **Profile first, then decide** (frame-time harness, below).
- **Measurement.** A built-in frame-time HUD (toggle with a hidden action) records p50/p95/p99 frame times during a scripted zoom/pan sweep over the 1M-row sample, plus a criterion bench for `decimate + build ChartScene`. The milestone 3 exit criterion is p95 < 16.6 ms at 2560×1440 on a mid-range laptop.

---

## 6. App architecture (`logshark-app`)

```
Workspace (Entity, root view)
├── TitleBar          shark-fin mark, toolbar, window controls
├── Sidebar           ChannelBrowser (search, groups, uniform_list rows + sparklines)
├── ChartWorkspace    Resizable vertical stack of ChartPane entities, shared XAxisState
│   └── ChartPane     canvas() renderer + overlay (crosshair, selection, markers)
├── Dock (right/bottom) Scatter | Histogram | Heatmap | Math editor | Range stats
├── StatusBar         file · sample rate · rows · cursor time · parse warnings
└── CommandPalette    modal overlay
```

- **State.** `AppState` (global): open `Log`s (`Arc<Log>`, immutable after load), recent files, preferences, theme. `ViewState` (session-serializable): pane layout, channel assignments, axis locks, X-axis source, markers, math channels, log offsets, dock layout.
- **Shared cursor/zoom.** One `Entity<XAxisState>` observed by every pane, so all panes stay synced by construction.
- **Background work.** Parsing, pyramid building, math evaluation over 1M rows and heatmap binning all run on `background_executor`. Results are applied via `WeakEntity::update`. The UI shows progress and stays interactive.
- **Errors.** Every fallible user-data path returns `Result` and surfaces as a toast or inline banner (gpui-kit notifications). No panics on bad input. Fuzz-ish proptests feed garbage bytes to the parser.
- **Theme.** `logshark::Theme { colors, space (4px grid), type_scale (11/12/13/15/18), radii, motion (120/150/180 ms) }` lives in one module. A `ThemeExt` lets views write `theme.colors.panel`. A lint-like test greps `crates/logshark-app/src/views` for `rgb(`/`hsla(` literals to enforce "no hardcoded colors".
- **Fonts.** Inter (UI) and JetBrains Mono (all numbers, tabular figures) are embedded via assets, with OFL licenses included.

---

## 7. Milestones

Each milestone ends with: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, the app launching, and a short summary from me covering what changed and what's stubbed.

| # | Milestone | Deliverables | Exit criteria |
|---|---|---|---|
| 1 | **Skeleton** | Workspace, toolchain, lints. GPUI window via gpui-kit. `Theme` tokens (dark). Custom title bar with shark-fin SVG mark. Three regions (sidebar / workspace / dock placeholder) + status bar. Drop-zone empty state. | Window opens on Linux in CI (headless build). Empty state renders. No hardcoded colors |
| 2 | **Data** | `logshark-core` model. Generic CSV/TSV parser (sniffing, header/units/time detection, decimal comma, encodings). Background load + progress + cancel. Channel browser (search, groups, unit, min/max, sparkline). `gen-samples` tool + committed small samples; the 1M-row file is generated, not committed (~120 MB). File→Open, drag-drop, recent files. | Parser unit + snapshot tests. 1M-row parse time benchmarked (target < 1.5 s on 8 cores) |
| 3 | **Charting** | Pyramid decimation, ticks, palette. Single pane, multiple channels, per-channel auto Y axes. Wheel/pinch zoom, drag pan, shift-drag box zoom, double-click reset. Crosshair + interpolated readout. Frame-time HUD + harness. | Spike-preservation proptests. **p95 frame < 16.6 ms on the 1M sample**, with measured numbers reported |
| 4 | **Workspace** | Stacked resizable panes on a shared X. Drag channel → pane. X axis = time or any channel (RPM). Locked/shared Y. Range selection + stats (min/max/avg/Δ). Named markers + annotations. | Range-stats tests, marker navigation |
| 5 | **Comparison** | Multi-log overlay (per-log accent + dash style). Drag-to-offset. Auto-align on trigger expressions (`throttle > 95`, `rpm crosses 3000`), reusing the M8 math parser in a minimal subset. | Alignment tests on synthetic shifted logs |
| 6 | **Formats** | 10 tool profiles + auto-detection + canonical normalization with confidence. Per-format fixture tests. | Each profile: detection test + parse snapshot |
| 7 | **Analysis** | Scatter (X vs Y, colored by Z, with a colormap legend). Histogram. Binned table/heatmap with editable breakpoints, presented like an ECU map with numeric cells. Hosted in the dock. | Binning tests (edges, NaN, empty bins) |
| 8 | **Math + units** | Expression editor with live validation and error spans. Functions: arithmetic, comparison, `if`, `nan`, `abs/min/max/clamp`, `derivative`, `integral`, `smooth(x, n)`, `delay`, unit-aware constants. Unit conversion psi/bar/kPa, °F/°C, AFR↔λ (fuel-stoichiometry setting), mph/km/h. Per-channel overrides + global imperial/metric. | Evaluator + conversion unit tests and proptests (round trips) |
| 9 | **Sessions, export, keyboard** | RON/JSON sessions (logs by path + hash, with relink on missing). PNG export (tiny-skia, 1×/2×). CSV export of the range. Command palette (Cmd/Ctrl+K). Full shortcut map. | Session round-trip test. PNG golden-image test |
| 10 | **Polish + release** | Light theme. Animations (fade-in traces, panel easing). Accessibility review (focus order, contrast, AccessKit labels for chart summary). App icon (.icns/.ico/.png). README with screenshots. CI: fmt, clippy, tests and release builds on macOS/Windows/Linux, with artifacts uploaded. | CI green on 3 OSes |

### Keyboard map (initial)

| Action | macOS | Win/Linux |
|---|---|---|
| Command palette | ⌘K | Ctrl+K |
| Open | ⌘O | Ctrl+O |
| Zoom in / out | ⌘= / ⌘- (or `=`/`-`) | Ctrl+= / Ctrl+- |
| Pan left/right | ← / → (⇧ for large steps) | same |
| Reset zoom | ⌘0 | Ctrl+0 |
| Add marker | M | M |
| Next / prev marker | ] / [ | ] / [ |
| Toggle sidebar / dock | ⌘B / ⌘J | Ctrl+B / Ctrl+J |
| Focus pane 1–9 | ⌥1…9 | Alt+1…9 |
| Save session | ⌘S | Ctrl+S |

---

## 8. Testing and quality

- **Unit tests:** sniffing, header/unit/time detection, every profile, decimation (spike preservation, NaN gaps, level choice), ticks, palette constraints, expression lexer/parser/evaluator, unit conversion round trips, binning, session round trip.
- **Property tests:** decimation extremes ⊆ output. Math `parse(print(ast)) == ast`. The parser never panics on arbitrary bytes.
- **Benchmarks:** `cargo bench -p logshark-formats` (parse 1M rows), `-p logshark-render` (pyramid build, decimate, scene build). An in-app frame-time harness reports p50/p95/p99.
- **Profile before optimizing.** `cargo flamegraph` / samply on the 1M sample before any optimization PR, with numbers recorded in `docs/perf.md`.

---

## 9. Risks and open questions

| Risk | Mitigation |
|---|---|
| gpui-kit/gpui-pre weekly breaking changes | Exact pin, deliberate upgrades, GPUI confined to one crate |
| Official GPUI release changes crate names/APIs | Migrate once gpui-kit supports it. Small API surface (§1) |
| Stroke tessellation cost at 60 fps | Path caching + overlay layer + quad-column fallback, decided by profiling in M3 |
| Profile accuracy without real tool exports | Data-driven profiles, easy to fix. **Please share real logs if you have them** |
| Linux CI can't open a GPU window | CI builds and runs core tests. GPUI UI tests use `gpui-kit`'s headless test harness where available. Real-window checks are manual per milestone |
| 1M-row sample size | Generated by `cargo run -p gen-samples`, git-ignored. Small samples committed |
| This environment has no display | I can build, test, lint and benchmark the non-UI crates here, but I **can't visually verify or measure on-screen fps** in this sandbox. Frame-time numbers for M3 need a run on your machine (the harness prints them), or I measure geometry-building cost headlessly as a proxy and say so clearly |

### Decisions I'd like you to confirm

1. **gpui-kit `=0.13.0` (gpui-pre snapshot)** vs. waiting for, or tracking, the official standalone GPUI release.
2. **Styled `gpui-component` themed from our tokens** (faster) vs. **`gpui-base` + fully custom styling** (more control and more work).
3. **Session format default:** RON (proposed) with JSON import/export.
4. **MegaLogViewer `.mlg` binary:** out of scope?
5. Do you have **real export files** from any of the listed tools?
