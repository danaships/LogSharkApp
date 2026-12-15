//! Application actions and their default key bindings.

use gpui_kit::{Action, App, KeyBinding, actions};

actions!(
    logshark,
    [
        /// Open a log in place of the open ones (they close once it loads).
        Open,
        /// Open a log alongside the open ones, to compare.
        AddLog,
        /// Close every open log.
        CloseAllLogs,
        /// Forget the recent-files list.
        ClearRecent,
        /// Show the keyboard shortcuts.
        ShowShortcuts,
        /// Show version and license information.
        About,
        /// Open the project page in the browser.
        OpenWebsite,
        /// Ask GitHub whether a newer LogShark is available.
        CheckForUpdates,
        /// Quit the application.
        Quit,
        /// Show/hide the channel sidebar.
        ToggleSidebar,
        /// Switch between dark and light themes.
        ToggleTheme,
        /// Close the active log.
        CloseLog,
        /// Focus the channel filter.
        FindChannel,
        /// Zoom the chart in around the cursor.
        ZoomIn,
        /// Zoom the chart out around the cursor.
        ZoomOut,
        /// Pan the chart left by 10%.
        PanLeft,
        /// Pan the chart right by 10%.
        PanRight,
        /// Show the full time range.
        ResetZoom,
        /// Show/hide the frame-time overlay.
        ToggleFrameStats,
        /// Open the settings panel.
        OpenSettings,
        /// Close the settings panel.
        CloseSettings,
        /// Play or pause log playback.
        TogglePlay,
        /// Move the playhead to the start of the log.
        JumpToStart,
        /// Show/hide the gauge strip.
        ToggleGauges,
    ]
);

/// Open the n-th recent file (File → Open Recent).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = logshark, no_json)]
pub struct OpenRecent {
    pub index: usize,
}

/// Set the playback speed to `playback::SPEEDS[index]`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = logshark, no_json)]
pub struct SetSpeed {
    pub index: usize,
}

/// `primary!("o")` → `"cmd-o"` on macOS, `"ctrl-o"` elsewhere. Resolved at
/// compile time because `KeyBinding::new` does not accept the `secondary-` alias.
#[cfg(target_os = "macos")]
macro_rules! primary {
    ($k:literal) => {
        concat!("cmd-", $k)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! primary {
    ($k:literal) => {
        concat!("ctrl-", $k)
    };
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(primary!("o"), Open, None),
        KeyBinding::new(primary!("shift-o"), AddLog, None),
        KeyBinding::new(primary!("shift-w"), CloseAllLogs, Some("Workspace")),
        KeyBinding::new("f1", ShowShortcuts, Some("Workspace")),
        KeyBinding::new("escape", CloseSettings, Some("Dialog")),
        KeyBinding::new(primary!("q"), Quit, None),
        KeyBinding::new(primary!("b"), ToggleSidebar, Some("Workspace")),
        KeyBinding::new(primary!("w"), CloseLog, Some("Workspace")),
        KeyBinding::new(primary!("f"), FindChannel, Some("Workspace")),
        KeyBinding::new(primary!("shift-t"), ToggleTheme, Some("Workspace")),
        KeyBinding::new("=", ZoomIn, Some("ChartPane")),
        KeyBinding::new("+", ZoomIn, Some("ChartPane")),
        KeyBinding::new("-", ZoomOut, Some("ChartPane")),
        KeyBinding::new("left", PanLeft, Some("ChartPane")),
        KeyBinding::new("right", PanRight, Some("ChartPane")),
        KeyBinding::new("0", ResetZoom, Some("ChartPane")),
        KeyBinding::new(primary!("0"), ResetZoom, Some("Workspace")),
        KeyBinding::new(primary!("="), ZoomIn, Some("Workspace")),
        KeyBinding::new(primary!("-"), ZoomOut, Some("Workspace")),
        KeyBinding::new(primary!("shift-f"), ToggleFrameStats, Some("ChartPane")),
        KeyBinding::new(primary!(","), OpenSettings, Some("Workspace")),
        KeyBinding::new("escape", CloseSettings, Some("Settings")),
        KeyBinding::new("space", TogglePlay, Some("ChartPane")),
        KeyBinding::new("home", JumpToStart, Some("ChartPane")),
        KeyBinding::new(primary!("j"), ToggleGauges, Some("Workspace")),
    ]);
}
