//! Drag-and-drop payload for channels dragged out of the sidebar, plus the
//! chip that follows the pointer while dragging.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Hsla, SharedString, Window, div, px};
use logshark_core::{ChannelId, LogId};

use crate::theme::{Space, theme};

#[derive(Debug, Clone)]
pub struct DraggedChannel {
    pub log: LogId,
    pub channel: ChannelId,
    pub name: SharedString,
    pub unit: SharedString,
    /// Trace color if the channel is plotted, for the preview dot.
    pub color: Option<Hsla>,
}

impl Render for DraggedChannel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let c = &t.colors;
        div()
            .flex()
            .items_center()
            .gap(Space::n(1.5))
            .px(Space::n(2.5))
            .h(px(26.))
            .rounded(t.layout.radius)
            .bg(c.raised)
            .border_1()
            .border_color(c.accent)
            .shadow_lg()
            .text_size(t.text.sm)
            .text_color(c.text)
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(self.color.unwrap_or(c.accent)),
            )
            .child(self.name.clone())
            .when(!self.unit.is_empty(), |d| {
                d.child(div().text_color(c.text_faint).child(self.unit.clone()))
            })
    }
}
