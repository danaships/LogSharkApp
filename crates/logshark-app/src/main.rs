//! LogShark desktop application.

// Release builds on Windows are GUI apps: no console window behind them.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod assets;
mod channel_browser;
mod chart;
mod drag;
mod gauges;
mod playback;
mod recent;
mod settings;
mod settings_view;
mod store;
mod theme;
mod transport;
mod ui;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Menu, MenuItem, WindowBounds, WindowOptions, px, size};

use crate::actions::{Open, OpenSettings, Quit, ToggleSidebar, ToggleTheme};
use crate::workspace::Workspace;

/// Window icon for X11 (other platforms take the icon from the exe, app
/// bundle or desktop entry). `None` if the embedded PNG can't be decoded.
fn window_icon() -> Option<Arc<image::RgbaImage>> {
    let png = include_bytes!("../../../assets/icon/png/logshark-128.png");
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()
        .map(|img| Arc::new(img.to_rgba8()))
}

fn main() {
    // Only explicit file paths open at launch. Launchers can append their own
    // flags (macOS Finder passes `-psn_…`), which must not be treated as files.
    let files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|a| !a.to_string_lossy().starts_with('-'))
        .map(PathBuf::from)
        .collect();
    // `LOGSHARK_BENCH=600 logshark big.csv` plots 8 channels, runs a scripted
    // zoom/pan sweep for that many frames, prints frame timings and quits.
    let bench_frames: Option<usize> = std::env::var("LOGSHARK_BENCH")
        .ok()
        .and_then(|v| v.parse().ok());

    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            if let Err(e) = assets::load_fonts(cx) {
                eprintln!("logshark: couldn't load bundled fonts, using system fonts: {e}");
            }
            let (user_settings, settings_error) = settings::Settings::load();
            cx.set_global(user_settings);
            theme::install(theme::Theme::dark(), None, cx);
            actions::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_menus(vec![
                Menu::new("LogShark").items([
                    MenuItem::action("Settings…", OpenSettings),
                    MenuItem::action("Quit LogShark", Quit),
                ]),
                Menu::new("File").items([MenuItem::action("Open…", Open)]),
                Menu::new("View").items([
                    MenuItem::action("Toggle Sidebar", ToggleSidebar),
                    MenuItem::action("Toggle Theme", ToggleTheme),
                ]),
            ]);

            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.), px(480.))),
                app_id: Some("dev.logshark.LogShark".into()),
                icon: window_icon(),
                ..TitleBar::window_options()
            };
            let files = files.clone();
            let settings_error = settings_error.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("LogShark");
                let ws = cx.new(|cx| Workspace::new(bench_frames, window, cx));
                if let Some(e) = settings_error {
                    use gpui_kit::component::WindowExt as _;
                    window.push_notification(
                        gpui_kit::component::notification::Notification::warning(e),
                        cx,
                    );
                }
                ws.update(cx, |ws, cx| ws.open_startup(files, window, cx));
                ws
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_window_icon_decodes() {
        let icon = super::window_icon().expect("icon PNG should decode");
        assert_eq!((icon.width(), icon.height()), (128, 128));
    }
}
