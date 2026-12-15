//! Embedded assets: the LogShark mark, illustrations, a curated Lucide icon
//! subset (ISC license in `assets/icons/LICENSE-LUCIDE`) and the UI fonts
//! (Inter and JetBrains Mono, both SIL OFL; licenses in `assets/fonts`).
//! Unknown paths fall back to gpui-kit's own component icons.

use std::borrow::Cow;

use gpui_kit::{App, AssetSource, Result, SharedString};

macro_rules! embed {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/", $path)) as &[u8])),*]
    };
}

static FILES: &[(&str, &[u8])] = embed!(
    "logo.svg",
    "drop-zone.svg",
    "icons/activity.svg",
    "icons/chart-column.svg",
    "icons/chart-line.svg",
    "icons/chart-scatter.svg",
    "icons/check.svg",
    "icons/chevron-down.svg",
    "icons/download.svg",
    "icons/chevron-left.svg",
    "icons/chevron-right.svg",
    "icons/circle-alert.svg",
    "icons/clock.svg",
    "icons/command.svg",
    "icons/file-chart-line.svg",
    "icons/file-x.svg",
    "icons/flag.svg",
    "icons/folder-open.svg",
    "icons/gauge.svg",
    "icons/gauge.svg",
    "icons/grip-horizontal.svg",
    "icons/grip-vertical.svg",
    "icons/layers.svg",
    "icons/loader-circle.svg",
    "icons/minus.svg",
    "icons/moon.svg",
    "icons/panel-bottom.svg",
    "icons/panel-left.svg",
    "icons/pause.svg",
    "icons/play.svg",
    "icons/plus.svg",
    "icons/ruler-dimension-line.svg",
    "icons/search.svg",
    "icons/settings.svg",
    "icons/skip-back.svg",
    "icons/sigma.svg",
    "icons/sun.svg",
    "icons/table.svg",
    "icons/triangle-alert.svg",
    "icons/upload.svg",
    "icons/x.svg",
    "icons/zoom-in.svg",
    "icons/zoom-out.svg",
);

pub static FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf"),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = FILES.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = FILES
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect();
        out.extend(gpui_kit::assets::Assets.list(path)?);
        out.sort();
        out.dedup();
        Ok(out)
    }
}

/// Register the embedded fonts with the text system.
pub fn load_fonts(cx: &App) -> Result<()> {
    cx.text_system()
        .add_fonts(FONTS.iter().map(|b| Cow::Borrowed(*b)).collect())
}

/// Lucide icon paths used by views.
pub mod icon {
    pub const ACTIVITY: &str = "icons/activity.svg";
    pub const CHECK: &str = "icons/check.svg";
    pub const CHEVRON_DOWN: &str = "icons/chevron-down.svg";
    pub const DOWNLOAD: &str = "icons/download.svg";
    pub const CHEVRON_LEFT: &str = "icons/chevron-left.svg";
    pub const CHEVRON_RIGHT: &str = "icons/chevron-right.svg";
    pub const FILE_CHART: &str = "icons/file-chart-line.svg";
    pub const FOLDER_OPEN: &str = "icons/folder-open.svg";
    pub const GAUGE: &str = "icons/gauge.svg";
    pub const GRIP: &str = "icons/grip-horizontal.svg";
    pub const MOON: &str = "icons/moon.svg";
    pub const PANEL_LEFT: &str = "icons/panel-left.svg";
    pub const PAUSE: &str = "icons/pause.svg";
    pub const PLAY: &str = "icons/play.svg";
    pub const PLUS: &str = "icons/plus.svg";
    pub const SEARCH: &str = "icons/search.svg";
    pub const SETTINGS: &str = "icons/settings.svg";
    pub const SKIP_BACK: &str = "icons/skip-back.svg";
    pub const SUN: &str = "icons/sun.svg";
    pub const TRIANGLE_ALERT: &str = "icons/triangle-alert.svg";
    pub const X: &str = "icons/x.svg";
    pub const LOGO: &str = "logo.svg";
    pub const DROP_ZONE: &str = "drop-zone.svg";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_constant_is_embedded() {
        for p in [
            icon::ACTIVITY,
            icon::CHECK,
            icon::CHEVRON_DOWN,
            icon::DOWNLOAD,
            icon::GRIP,
            icon::CHEVRON_LEFT,
            icon::SETTINGS,
            icon::GAUGE,
            icon::PAUSE,
            icon::PLAY,
            icon::PLUS,
            icon::SKIP_BACK,
            icon::CHEVRON_RIGHT,
            icon::FILE_CHART,
            icon::FOLDER_OPEN,
            icon::MOON,
            icon::PANEL_LEFT,
            icon::SEARCH,
            icon::SUN,
            icon::TRIANGLE_ALERT,
            icon::X,
            icon::LOGO,
            icon::DROP_ZONE,
        ] {
            assert!(FILES.iter().any(|(f, _)| *f == p), "{p} not embedded");
        }
    }
}
