//! Small reusable view pieces. All styling comes from [`crate::theme`].

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Div, ElementId, Hsla, MouseButton, Pixels, SharedString, Stateful, Svg,
    Window, div, px, svg,
};

use crate::theme::{Space, theme};

pub fn icon(path: &'static str, size: Pixels, color: Hsla) -> Svg {
    svg().path(path).size(size).flex_none().text_color(color)
}

/// A square, borderless toolbar button with a hover state and tooltip.
pub fn icon_button(
    id: impl Into<ElementId>,
    path: &'static str,
    tooltip: &'static str,
    active: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme(cx);
    let c = &t.colors;
    let fg = if active { c.text } else { c.text_muted };
    div()
        .id(id.into())
        .size(px(26.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(t.layout.radius)
        .when(active, |d| d.bg(c.active))
        .hover(|s| s.bg(c.hover))
        .active(|s| s.bg(c.active))
        .cursor_pointer()
        // Toolbar buttons sit inside the title bar's window-drag region. Without
        // these two, Windows hit-tests the press as the caption (HTCAPTION) and its
        // move loop swallows the release, so `on_click` never fires.
        // `occlude` hides the drag area beneath the button from hit-testing, and
        // `prevent_default` stops the title bar from starting a move on drag.
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(icon(path, px(15.), fg))
        .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
        .on_click(on_click)
}

/// A boxed UI callback with no event payload.
pub type Callback = Box<dyn Fn(&mut Window, &mut App)>;

/// One option of a [`segmented`] control.
pub struct Segment {
    pub label: SharedString,
    pub active: bool,
    pub on_select: Callback,
}

/// A compact segmented control (mutually exclusive options).
pub fn segmented(id: &'static str, segments: Vec<Segment>, cx: &App) -> Div {
    let t = theme(cx);
    let c = &t.colors;
    div()
        .flex()
        .flex_none()
        .p(px(2.))
        .gap(px(2.))
        .rounded(t.layout.radius)
        .bg(c.bg)
        .border_1()
        .border_color(c.border)
        .children(segments.into_iter().enumerate().map(|(i, seg)| {
            let on_select = seg.on_select;
            div()
                .id((id, i))
                .px(Space::n(2.5))
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(t.layout.radius - px(1.))
                .text_size(t.text.sm)
                .cursor_pointer()
                .when(seg.active, |d| {
                    d.bg(c.raised).text_color(c.text).shadow_sm()
                })
                .when(!seg.active, |d| {
                    d.text_color(c.text_muted)
                        .hover(|s| s.text_color(c.text).bg(c.hover))
                })
                .child(seg.label)
                .on_click(move |_, window, cx| on_select(window, cx))
        }))
}

/// Thin vertical divider for toolbars.
pub fn vdivider(cx: &App) -> Div {
    div()
        .w(px(1.))
        .h(px(16.))
        .mx(Space::n(1.5))
        .bg(theme(cx).colors.border)
}

/// Keyboard shortcut hint, e.g. `⌘O`.
pub fn kbd(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .px(Space::n(1.5))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .border_color(t.colors.border)
        .bg(t.colors.raised)
        .font_family(t.mono_font.clone())
        .text_size(t.text.xs)
        .text_color(t.colors.text_muted)
        .child(text.into())
}

/// Platform-appropriate primary modifier label.
pub fn mod_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl+"
    }
}

/// Format a value for display with precision adapted to its magnitude.
pub fn fmt_value(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let a = v.abs();
    if a >= 1000.0 {
        format!("{v:.0}")
    } else if a >= 100.0 {
        format!("{v:.1}")
    } else if a >= 1.0 {
        format!("{v:.2}")
    } else if a == 0.0 {
        "0".into()
    } else {
        format!("{v:.3}")
    }
}

/// `12345678` → `12,345,678`.
pub fn fmt_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Seconds → `m:ss.s` / `h:mm:ss`.
pub fn fmt_duration(s: f64) -> String {
    logshark_render::ticks::format_time(s, if s < 600.0 { 0.1 } else { 1.0 })
}

pub fn fmt_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_count(1_000_000), "1,000,000");
        assert_eq!(fmt_count(999), "999");
        assert_eq!(fmt_value(6999.6), "7000");
        assert_eq!(fmt_value(14.712), "14.71");
        assert_eq!(fmt_value(0.0123), "0.012");
        assert_eq!(fmt_value(f64::NAN), "—");
        assert_eq!(fmt_bytes(2048), "2.0 KB");
        assert_eq!(fmt_duration(65.25), "1:05.3");
    }
}
