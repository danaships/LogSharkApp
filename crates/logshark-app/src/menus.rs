//! The application menus: File, Edit, View, Playback, Help.
//!
//! One definition serves both the native macOS menu bar (`cx.set_menus`) and
//! the in-window menu bar on Windows and Linux (gpui-kit's `AppMenuBar`, which
//! reads the same list). Rebuild with [`install`] when the recent files change.

use gpui_kit::component::GlobalState;
use gpui_kit::{App, Menu, MenuItem};

use crate::actions::*;
use crate::playback::SPEEDS;
use crate::recent::RecentFiles;

/// Recent files listed under File → Open Recent.
const MAX_RECENT_ITEMS: usize = 10;

/// Build the menus. On macOS the first menu is the application menu.
pub fn build(recent: &RecentFiles, macos: bool) -> Vec<Menu> {
    let mut recent_items: Vec<MenuItem> = recent
        .paths
        .iter()
        .take(MAX_RECENT_ITEMS)
        .enumerate()
        .map(|(index, path)| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            MenuItem::action(name, OpenRecent { index })
        })
        .collect();
    if recent_items.is_empty() {
        recent_items.push(MenuItem::action("No Recent Logs", ClearRecent));
    } else {
        recent_items.push(MenuItem::separator());
        recent_items.push(MenuItem::action("Clear Recent", ClearRecent));
    }

    let mut file = vec![
        MenuItem::action("Open Log…", Open),
        MenuItem::action("Add Log to Compare…", AddLog),
        MenuItem::submenu(Menu::new("Open Recent").items(recent_items)),
        MenuItem::separator(),
        MenuItem::action("Close Log", CloseLog),
        MenuItem::action("Close All Logs", CloseAllLogs),
    ];
    if !macos {
        file.push(MenuItem::separator());
        file.push(MenuItem::action("Exit", Quit));
    }

    let mut edit = vec![MenuItem::action("Find Channel", FindChannel)];
    if !macos {
        edit.push(MenuItem::separator());
        edit.push(MenuItem::action("Settings…", OpenSettings));
    }

    let view = vec![
        MenuItem::action("Channel Sidebar", ToggleSidebar),
        MenuItem::action("Gauges", ToggleGauges),
        MenuItem::action("Toggle Light/Dark Theme", ToggleTheme),
        MenuItem::separator(),
        MenuItem::action("Zoom In", ZoomIn),
        MenuItem::action("Zoom Out", ZoomOut),
        MenuItem::action("Show Whole Log", ResetZoom),
        MenuItem::action("Pan Left", PanLeft),
        MenuItem::action("Pan Right", PanRight),
        MenuItem::separator(),
        MenuItem::action("Frame-Time Overlay", ToggleFrameStats),
    ];

    let speeds: Vec<MenuItem> = SPEEDS
        .iter()
        .enumerate()
        .map(|(index, s)| MenuItem::action(speed_label(*s), SetSpeed { index }))
        .collect();
    let playback = vec![
        MenuItem::action("Play / Pause", TogglePlay),
        MenuItem::action("Jump to Start", JumpToStart),
        MenuItem::separator(),
        MenuItem::submenu(Menu::new("Speed").items(speeds)),
    ];

    let mut help = vec![
        MenuItem::action("Keyboard Shortcuts", ShowShortcuts),
        MenuItem::action("LogShark on GitHub", OpenWebsite),
        MenuItem::action("Check for Updates…", CheckForUpdates),
    ];
    if !macos {
        help.push(MenuItem::separator());
        help.push(MenuItem::action("About LogShark", About));
    }

    let mut menus = Vec::new();
    if macos {
        menus.push(Menu::new("LogShark").items([
            MenuItem::action("About LogShark", About),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Quit LogShark", Quit),
        ]));
    }
    menus.push(Menu::new("File").items(file));
    menus.push(Menu::new("Edit").items(edit));
    menus.push(Menu::new("View").items(view));
    menus.push(Menu::new("Playback").items(playback));
    menus.push(Menu::new("Help").items(help));
    menus
}

pub fn speed_label(speed: f64) -> String {
    if speed < 1.0 {
        format!("{speed}×")
    } else {
        format!("{speed:.0}×")
    }
}

/// Install the menus natively (macOS) and for the in-window menu bar.
pub fn install(recent: &RecentFiles, cx: &mut App) {
    let macos = cfg!(target_os = "macos");
    cx.set_menus(build(recent, macos));
    let owned = build(recent, macos).into_iter().map(Menu::owned).collect();
    GlobalState::global_mut(cx).set_app_menus(owned);
}

/// Shortcuts listed in Help → Keyboard Shortcuts: (action, macOS, others).
/// "¹" marks keys that apply while the chart has focus.
pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("Open log (replace)", "⌘O", "Ctrl+O"),
    ("Add log to compare", "⌘⇧O", "Ctrl+Shift+O"),
    ("Close log", "⌘W", "Ctrl+W"),
    ("Close all logs", "⌘⇧W", "Ctrl+Shift+W"),
    ("Filter channels", "⌘F", "Ctrl+F"),
    ("Toggle sidebar", "⌘B", "Ctrl+B"),
    ("Toggle gauges", "⌘J", "Ctrl+J"),
    ("Settings", "⌘,", "Ctrl+,"),
    ("Toggle theme", "⌘⇧T", "Ctrl+Shift+T"),
    ("Play / pause ¹", "Space", "Space"),
    ("Jump to start ¹", "Home", "Home"),
    (
        "Zoom in / out",
        "⌘= / ⌘−, or = / − ¹",
        "Ctrl+= / Ctrl+−, or = / − ¹",
    ),
    ("Pan left / right ¹", "← / →", "← / →"),
    ("Show whole log", "0 ¹ or ⌘0", "0 ¹ or Ctrl+0"),
    ("Frame-time overlay ¹", "⌘⇧F", "Ctrl+Shift+F"),
    ("Keyboard shortcuts", "F1", "F1"),
    ("Quit", "⌘Q", "Ctrl+Q"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn names(menus: &[Menu]) -> Vec<String> {
        menus.iter().map(|m| m.name.to_string()).collect()
    }

    #[test]
    fn menu_order_per_platform() {
        let r = RecentFiles::default();
        assert_eq!(
            names(&build(&r, false)),
            ["File", "Edit", "View", "Playback", "Help"]
        );
        assert_eq!(
            names(&build(&r, true)),
            ["LogShark", "File", "Edit", "View", "Playback", "Help"]
        );
    }

    #[test]
    fn recent_submenu_lists_file_names() {
        let mut r = RecentFiles::default();
        r.push(&PathBuf::from("/logs/a.csv"));
        r.push(&PathBuf::from("/logs/b.csv"));
        let menus = build(&r, false);
        let Some(MenuItem::Submenu(recent)) = menus[0]
            .items
            .iter()
            .find(|i| matches!(i, MenuItem::Submenu(m) if m.name == "Open Recent"))
        else {
            panic!("no Open Recent submenu");
        };
        let labels: Vec<String> = recent
            .items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(labels, ["b.csv", "a.csv", "Clear Recent"]);
    }

    #[test]
    fn speed_labels() {
        assert_eq!(speed_label(0.5), "0.5×");
        assert_eq!(speed_label(16.0), "16×");
    }
}
