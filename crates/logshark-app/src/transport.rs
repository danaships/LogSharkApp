//! Transport bar: play/pause, jump to start, playhead time, speed and a
//! scrubber for seeking.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, Context, Entity, MouseButton, Pixels, Point, Subscription, Window, canvas, div, px,
    relative,
};
use logshark_render::ticks::format_time;

use crate::actions::{JumpToStart, ToggleGauges, TogglePlay};
use crate::assets::icon as ic;
use crate::playback::{Playback, SPEEDS};
use crate::theme::{Space, theme};
use crate::ui::{Segment, icon_button, segmented};

pub const TRANSPORT_H: f32 = 40.0;

pub struct TransportBar {
    playback: Entity<Playback>,
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
    scrubbing: bool,
    _subs: Vec<Subscription>,
}

impl TransportBar {
    pub fn new(playback: Entity<Playback>, cx: &mut Context<Self>) -> Self {
        let subs = vec![
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe_global::<crate::settings::Settings>(|_, cx| cx.notify()),
        ];
        Self {
            playback,
            track: Rc::new(Cell::new(None)),
            scrubbing: false,
            _subs: subs,
        }
    }

    fn seek_to(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(b) = self.track.get() else { return };
        let Some((lo, hi)) = self.playback.read(cx).clock().range else {
            return;
        };
        let w = b.size.width.as_f32().max(1.0);
        let frac = f64::from(((pos.x - b.origin.x).as_f32() / w).clamp(0.0, 1.0));
        self.playback
            .update(cx, |p, cx| p.seek(lo + (hi - lo) * frac, cx));
    }
}

impl Render for TransportBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let clock = self.playback.read(cx).clock().clone();
        let enabled = clock.range.is_some();
        let progress = clock.progress();
        let (lo, hi) = clock.range.unwrap_or((0.0, 0.0));
        let time_text = format!(
            "{} / {}",
            format_time(clock.time.unwrap_or(lo) - lo, 0.01),
            format_time(hi - lo, 0.1)
        );

        let speed = segmented(
            "speed",
            SPEEDS
                .iter()
                .map(|&s| {
                    let pb = self.playback.clone();
                    Segment {
                        label: if s < 1.0 {
                            format!("{s}×")
                        } else {
                            format!("{s:.0}×")
                        }
                        .into(),
                        active: (clock.speed - s).abs() < 1e-9,
                        on_select: Box::new(move |_, cx| pb.update(cx, |p, cx| p.set_speed(s, cx))),
                    }
                })
                .collect(),
            cx,
        );

        let track_out = self.track.clone();
        let scrubber = div()
            .id("scrubber")
            .flex_1()
            .h(px(20.))
            .flex()
            .items_center()
            .cursor_pointer()
            .relative()
            .child(
                canvas(
                    move |bounds, _, _| track_out.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div().w_full().h(px(4.)).rounded_full().bg(c.border).child(
                    div()
                        .h_full()
                        .w(relative(progress))
                        .rounded_full()
                        .bg(c.accent),
                ),
            )
            .when(clock.time.is_some(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(relative(progress))
                        .ml(px(-6.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(c.text)
                        .border_2()
                        .border_color(c.accent),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui_kit::MouseDownEvent, _, cx| {
                    this.scrubbing = true;
                    this.seek_to(ev.position, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                if this.scrubbing && ev.pressed_button == Some(MouseButton::Left) {
                    this.seek_to(ev.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.scrubbing = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.scrubbing = false),
            );

        div()
            .h(px(TRANSPORT_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(Space::n(2.))
            .px(Space::n(3.))
            .border_t_1()
            .border_color(c.border)
            .bg(c.panel)
            .when(!enabled, |d| d.opacity(0.5))
            .child(icon_button(
                "tp-start",
                ic::SKIP_BACK,
                "Jump to start (Home)",
                false,
                cx,
                |_, w, cx| w.dispatch_action(Box::new(JumpToStart), cx),
            ))
            .child(
                icon_button(
                    "tp-play",
                    if clock.playing { ic::PAUSE } else { ic::PLAY },
                    if clock.playing {
                        "Pause (Space)"
                    } else {
                        "Play (Space)"
                    },
                    clock.playing,
                    cx,
                    |_, w, cx| w.dispatch_action(Box::new(TogglePlay), cx),
                )
                .size(px(30.)),
            )
            .child(
                div()
                    .w(px(150.))
                    .flex_none()
                    .font_family(t.mono_font.clone())
                    .text_size(t.text.sm)
                    .text_color(c.text_muted)
                    .child(time_text),
            )
            .child(scrubber)
            .child(speed)
            .child(crate::ui::vdivider(cx))
            .child(gauges_toggle(crate::settings::get(cx).show_gauges, cx))
    }
}

/// Labeled button that shows or hides the gauge strip.
fn gauges_toggle(shown: bool, cx: &Context<TransportBar>) -> impl IntoElement + use<> {
    let t = theme(cx);
    let c = &t.colors;
    div()
        .id("tp-gauges")
        .flex()
        .flex_none()
        .items_center()
        .gap(Space::n(1.5))
        .px(Space::n(2.))
        .h(px(26.))
        .rounded(t.layout.radius)
        .text_size(t.text.sm)
        .cursor_pointer()
        .when(shown, |d| d.bg(c.active).text_color(c.text))
        .when(!shown, |d| d.text_color(c.text_muted))
        .hover(|s| s.bg(c.hover).text_color(c.text))
        .child(crate::ui::icon(
            ic::GAUGE,
            px(14.),
            if shown { c.accent } else { c.text_muted },
        ))
        .child("Gauges")
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(if shown {
                "Hide gauges (Ctrl/⌘J)"
            } else {
                "Show gauges (Ctrl/⌘J)"
            })
            .build(window, cx)
        })
        .on_click(|_, w, cx| w.dispatch_action(Box::new(ToggleGauges), cx))
}
