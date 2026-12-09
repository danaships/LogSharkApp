//! Design tokens. Every color, size and duration used by views comes from here.
//! Views read the active theme with [`theme`]; never hardcode colors in views.

use std::time::Duration;

use gpui_kit::component::theme::{Theme as KitTheme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Pixels, Rgba, SharedString, Window, px, rgb, rgba};
use logshark_render::palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

#[derive(Debug, Clone)]
pub struct Colors {
    /// Window background (chart canvas).
    pub bg: Hsla,
    /// Sidebars, title bar, status bar.
    pub panel: Hsla,
    /// Popovers, cards, tooltips.
    pub raised: Hsla,
    pub border: Hsla,
    /// Hairline separators inside panels.
    pub border_subtle: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    pub accent: Hsla,
    /// Accent at low alpha for selection fills and focus halos.
    pub accent_soft: Hsla,
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    /// Chart gridlines. Consumed by chart panes (milestone 3).
    #[allow(dead_code)]
    pub grid: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub drop_overlay: Hsla,
}

/// Type scale (11/12/13/15/18).
#[derive(Debug, Clone, Copy)]
pub struct TypeScale {
    pub xs: Pixels,
    pub sm: Pixels,
    pub md: Pixels,
    pub lg: Pixels,
    pub xl: Pixels,
}

/// 4px spacing grid.
#[derive(Debug, Clone, Copy)]
pub struct Space;

impl Space {
    pub const fn n(steps: f32) -> Pixels {
        px(steps * 4.0)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub fast: Duration,
    pub normal: Duration,
    pub slow: Duration,
}

#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub title_bar_h: Pixels,
    pub status_bar_h: Pixels,
    pub sidebar_w: Pixels,
    pub row_h: Pixels,
    pub radius: Pixels,
    pub radius_lg: Pixels,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub mode: Mode,
    pub colors: Colors,
    pub text: TypeScale,
    pub ui_font: SharedString,
    pub mono_font: SharedString,
    pub motion: Motion,
    pub layout: Layout,
}

impl Global for Theme {}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

fn hexa(v: u32, alpha: f32) -> Hsla {
    let c: Rgba = rgb(v);
    Hsla::from(Rgba { a: alpha, ..c })
}

fn rgb_from(c: palette::Rgb) -> Hsla {
    hex(c.0)
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            mode: Mode::Dark,
            colors: Colors {
                bg: hex(0x0E1013),
                panel: hex(0x15181D),
                raised: hex(0x1B1F25),
                border: hex(0x262B33),
                border_subtle: hex(0x1E2228),
                text: hex(0xE6E9EE),
                text_muted: hex(0x8A93A0),
                text_faint: hex(0x5C6470),
                accent: hex(0x3DD6F5),
                accent_soft: hexa(0x3DD6F5, 0.14),
                accent_text: hex(0x0E1013),
                hover: hexa(0xFFFFFF, 0.045),
                active: hexa(0xFFFFFF, 0.08),
                grid: hexa(0xFFFFFF, 0.055),
                warning: rgb_from(palette::WARNING_AMBER),
                danger: rgb_from(palette::WARNING_RED),
                success: hex(0x5BD49A),
                drop_overlay: hexa(0x3DD6F5, 0.08),
            },
            ..Self::base()
        }
    }

    pub fn light() -> Self {
        Self {
            mode: Mode::Light,
            colors: Colors {
                bg: hex(0xFBFCFD),
                panel: hex(0xF3F5F7),
                raised: hex(0xFFFFFF),
                border: hex(0xDDE2E8),
                border_subtle: hex(0xE8ECF0),
                text: hex(0x15181D),
                text_muted: hex(0x5F6875),
                text_faint: hex(0x98A1AD),
                accent: hex(0x0A9CC2),
                accent_soft: hexa(0x0A9CC2, 0.12),
                accent_text: hex(0xFFFFFF),
                hover: hexa(0x000000, 0.04),
                active: hexa(0x000000, 0.07),
                grid: hexa(0x000000, 0.06),
                warning: hex(0xD97A00),
                danger: hex(0xD92D20),
                success: hex(0x1F9D61),
                drop_overlay: hexa(0x0A9CC2, 0.07),
            },
            ..Self::base()
        }
    }

    fn base() -> Self {
        Self {
            mode: Mode::Dark,
            colors: Colors {
                bg: Hsla::default(),
                panel: Hsla::default(),
                raised: Hsla::default(),
                border: Hsla::default(),
                border_subtle: Hsla::default(),
                text: Hsla::default(),
                text_muted: Hsla::default(),
                text_faint: Hsla::default(),
                accent: Hsla::default(),
                accent_soft: Hsla::default(),
                accent_text: Hsla::default(),
                hover: Hsla::default(),
                active: Hsla::default(),
                grid: Hsla::default(),
                warning: Hsla::default(),
                danger: Hsla::default(),
                success: Hsla::default(),
                drop_overlay: Hsla::default(),
            },
            text: TypeScale {
                xs: px(11.),
                sm: px(12.),
                md: px(13.),
                lg: px(15.),
                xl: px(18.),
            },
            ui_font: "Inter".into(),
            mono_font: "JetBrains Mono".into(),
            motion: Motion {
                fast: Duration::from_millis(120),
                normal: Duration::from_millis(150),
                slow: Duration::from_millis(180),
            },
            layout: Layout {
                title_bar_h: px(38.),
                status_bar_h: px(24.),
                sidebar_w: px(280.),
                row_h: px(40.),
                radius: px(5.),
                radius_lg: px(8.),
            },
        }
    }

    /// Trace color for the n-th channel, from the curated palette.
    pub fn trace(&self, n: usize) -> Hsla {
        rgb_from(palette::trace(n))
    }
}

/// The active LogShark theme.
pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

/// Install `t` as the active theme and project it onto gpui-kit's theme so
/// kit components (inputs, menus, notifications) match.
pub fn install(t: Theme, window: Option<&mut Window>, cx: &mut App) {
    let mode = match t.mode {
        Mode::Dark => ThemeMode::Dark,
        Mode::Light => ThemeMode::Light,
    };
    KitTheme::change(mode, window, cx);
    {
        let c = &t.colors;
        let k = KitTheme::global_mut(cx);
        k.font_family = t.ui_font.clone();
        k.mono_font_family = t.mono_font.clone();
        k.font_size = t.text.md;
        k.mono_font_size = t.text.sm;
        k.radius = t.layout.radius;
        k.radius_lg = t.layout.radius_lg;
        k.shadow = true;

        let kc = &mut k.colors;
        kc.background = c.bg;
        kc.foreground = c.text;
        kc.border = c.border;
        kc.muted = c.raised;
        kc.muted_foreground = c.text_muted;
        kc.accent = c.hover;
        kc.accent_foreground = c.text;
        kc.primary = c.accent;
        kc.primary_hover = c.accent.opacity(0.88);
        kc.primary_active = c.accent.opacity(0.76);
        kc.primary_foreground = c.accent_text;
        kc.secondary = c.raised;
        kc.secondary_hover = c.raised.blend(c.hover);
        kc.secondary_active = c.raised.blend(c.active);
        kc.secondary_foreground = c.text;
        kc.input = c.border;
        kc.ring = c.accent;
        kc.caret = c.accent;
        kc.selection = c.accent_soft;
        kc.popover = c.raised;
        kc.popover_foreground = c.text;
        kc.list = c.panel;
        kc.list_hover = c.hover;
        kc.list_active = c.accent_soft;
        kc.list_active_border = c.accent;
        kc.sidebar = c.panel;
        kc.sidebar_border = c.border;
        kc.sidebar_foreground = c.text;
        kc.title_bar = c.panel;
        kc.title_bar_border = c.border;
        kc.status_bar = c.panel;
        kc.status_bar_border = c.border;
        kc.scrollbar = Hsla::transparent_black();
        kc.scrollbar_thumb = c.text_faint.opacity(0.45);
        kc.scrollbar_thumb_hover = c.text_muted.opacity(0.6);
        kc.danger = c.danger;
        kc.warning = c.warning;
        kc.success = c.success;
        kc.info = c.accent;
        kc.window_border = c.border;
        kc.overlay = rgba(0x0000_0066).into();
        kc.drop_target = c.drop_overlay;
        kc.drag_border = c.accent;
        kc.tab_bar = c.panel;
        kc.tab = c.panel;
        kc.tab_active = c.bg;
        kc.tab_foreground = c.text_muted;
        kc.tab_active_foreground = c.text;
    }
    cx.set_global(t);
    cx.refresh_windows();
}
