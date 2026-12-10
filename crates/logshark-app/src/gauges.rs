//! Gauge strip under the chart: dial, bar and digital gauges showing channel
//! values at the playhead (or at the mouse cursor while paused).

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, FontWeight, Hsla, PathBuilder, Pixels, Subscription,
    Window, canvas, deferred, div, point, px,
};
use logshark_core::{Channel, Log};
use logshark_render::ticks::nice_step;

use crate::actions::ToggleGauges;
use crate::assets::icon as ic;
use crate::chart::ChartPane;
use crate::drag::DraggedChannel;
use crate::playback::Playback;
use crate::settings::{self, GaugeKind, GaugeSpec};
use crate::store::LogStore;
use crate::theme::{Space, Theme, theme};
use crate::ui::{fmt_value, icon, icon_button};

pub const STRIP_H: f32 = 156.0;
const CARD_W: f32 = 172.0;
/// Dial sweep: 240° opening at the bottom, in radians (0 = +x axis, y down).
const DIAL_START: f32 = 150.0 * std::f32::consts::PI / 180.0;
const DIAL_SWEEP: f32 = 240.0 * std::f32::consts::PI / 180.0;

/// Move the element at `from` so it ends up at index `to` (the dropped-on
/// card's position). Out-of-range indices leave the list unchanged.
pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from >= v.len() || to >= v.len() || from == to {
        return;
    }
    let item = v.remove(from);
    v.insert(to, item);
}

/// Drag payload for reordering gauges, rendered as the chip under the pointer.
#[derive(Clone)]
pub struct DraggedGauge {
    index: usize,
    name: String,
}

impl Render for DraggedGauge {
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
            .child(icon(crate::assets::icon::GAUGE, px(13.), c.accent))
            .child(self.name.clone())
    }
}

/// Points along a circular arc (screen coordinates, y down).
pub fn arc_points(
    cx: f32,
    cy: f32,
    r: f32,
    start: f32,
    sweep: f32,
    segments: usize,
) -> Vec<[f32; 2]> {
    let n = segments.max(1);
    (0..=n)
        .map(|i| {
            let a = start + sweep * i as f32 / n as f32;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// Round a channel's min/max out to nice gauge bounds.
pub fn gauge_range(min: f32, max: f32) -> (f64, f64) {
    let (min, max) = (f64::from(min), f64::from(max));
    if !(min.is_finite() && max.is_finite()) {
        return (0.0, 1.0);
    }
    if max <= min {
        return (min - 1.0, max + 1.0);
    }
    let step = nice_step(max - min, 4);
    ((min / step).floor() * step, (max / step).ceil() * step)
}

/// Fraction of `value` within `range`, clamped to `0..=1`.
pub fn fraction(value: f64, range: (f64, f64)) -> f32 {
    let span = range.1 - range.0;
    if span <= 0.0 || !value.is_finite() {
        return 0.0;
    }
    (((value - range.0) / span) as f32).clamp(0.0, 1.0)
}

pub struct GaugeStrip {
    store: Entity<LogStore>,
    chart: Entity<ChartPane>,
    playback: Entity<Playback>,
    /// Gauges for this session (not persisted).
    gauges: Vec<GaugeSpec>,
    picker_open: bool,
    picker_input: Entity<InputState>,
    picker_query: String,
    _subs: Vec<Subscription>,
}

impl GaugeStrip {
    pub fn new(
        store: Entity<LogStore>,
        chart: Entity<ChartPane>,
        playback: Entity<Playback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let picker_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Filter channels; Enter adds the top match")
        });
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe(&chart, |_, _, cx| cx.notify()),
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe_global::<settings::Settings>(|_, cx| cx.notify()),
            cx.subscribe_in(
                &picker_input,
                window,
                |this, input, ev: &InputEvent, window, cx| {
                    match ev {
                        InputEvent::Change => {
                            this.picker_query = input.read(cx).value().trim().to_lowercase();
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } if this.add_first_match(cx) => {
                            // Added the top match: clear the filter for the next one.
                            input.update(cx, |i, cx| i.set_value("", window, cx));
                            // set_value doesn't emit Change, so reset the filter too.
                            this.picker_query.clear();
                            cx.notify();
                        }
                        _ => {}
                    }
                },
            ),
        ];
        Self {
            store,
            chart,
            playback,
            gauges: Vec::new(),
            picker_open: false,
            picker_input,
            picker_query: String::new(),
            _subs: subs,
        }
    }

    /// Time the gauges show: the playhead while playing; otherwise the mouse
    /// cursor over the chart, falling back to the playhead.
    fn current_time(&self, cx: &App) -> Option<f64> {
        let clock = self.playback.read(cx).clock();
        if clock.playing {
            return clock.time;
        }
        self.chart.read(cx).cursor_time(cx).or(clock.time)
    }

    fn update_gauges(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<GaugeSpec>)) {
        f(&mut self.gauges);
        cx.notify();
    }

    fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_open = true;
        self.picker_input.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
        self.picker_query.clear();
        cx.notify();
    }

    /// Channels offered by the picker: active log, filtered, not already gauges.
    fn candidates(&self, cx: &App) -> Vec<(String, String, bool)> {
        let existing: Vec<String> = self
            .gauges
            .iter()
            .map(|g| g.channel.to_lowercase())
            .collect();
        let q = self.picker_query.as_str();
        let store = self.store.read(cx);
        let Some(l) = store.active() else {
            return Vec::new();
        };
        l.log
            .channels
            .iter()
            .filter(|ch| q.is_empty() || ch.display_name.to_lowercase().contains(q))
            .take(200)
            .map(|ch| {
                let added = existing.contains(&ch.display_name.to_lowercase());
                (ch.display_name.clone(), ch.unit.symbol.clone(), added)
            })
            .collect()
    }

    /// Add a dial gauge for `name` unless one already exists for that channel.
    fn add_gauge(&mut self, name: String, cx: &mut Context<Self>) {
        let exists = self
            .gauges
            .iter()
            .any(|g| g.channel.eq_ignore_ascii_case(&name));
        if !exists {
            self.update_gauges(cx, |g| {
                g.push(GaugeSpec {
                    channel: name,
                    kind: GaugeKind::Dial,
                })
            });
        }
    }

    /// Picker click: add the channel's gauge, or remove it if already added.
    /// The picker stays open so several channels can be picked in a row.
    fn toggle_gauge(&mut self, name: String, cx: &mut Context<Self>) {
        let before = self.gauges.len();
        self.gauges
            .retain(|g| !g.channel.eq_ignore_ascii_case(&name));
        if self.gauges.len() == before {
            self.add_gauge(name, cx);
        } else {
            cx.notify();
        }
    }

    /// Returns true if a gauge was added.
    fn add_first_match(&mut self, cx: &mut Context<Self>) -> bool {
        match self.candidates(cx).into_iter().find(|(_, _, added)| !added) {
            Some((name, _, _)) => {
                self.add_gauge(name, cx);
                true
            }
            None => false,
        }
    }

    fn close_picker(&mut self, cx: &mut Context<Self>) {
        self.picker_open = false;
        cx.notify();
    }

    fn render_gauge(
        &self,
        index: usize,
        spec: &GaugeSpec,
        log: Option<&Log>,
        time: Option<f64>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let channel: Option<&Channel> = log.and_then(|l| find_channel(l, &spec.channel));
        let value = match (log, channel, time) {
            (Some(l), Some(ch), Some(tm)) => l.value_at(ch.id, tm).map(f64::from),
            _ => None,
        };
        let range = channel.map_or((0.0, 1.0), |ch| gauge_range(ch.stats.min, ch.stats.max));
        let color = channel
            .and_then(|ch| {
                let chart = self.chart.read(cx);
                let log_id = log?.id;
                chart
                    .traces()
                    .iter()
                    .find(|tr| tr.log == log_id && tr.channel == ch.id)
                    .map(|tr| t.trace(tr.color))
            })
            .unwrap_or(c.accent);
        let unit = channel.map(|ch| ch.unit.symbol.clone()).unwrap_or_default();
        let kind = spec.kind;
        let value_text = value.map_or("—".to_string(), fmt_value);

        let header = div()
            .flex()
            .items_center()
            .gap(Space::n(1.))
            // Drag handle hint: the whole card is draggable to reorder.
            .child(icon(crate::assets::icon::GRIP, px(12.), c.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(t.text.sm)
                    .text_color(if channel.is_some() {
                        c.text_muted
                    } else {
                        c.text_faint
                    })
                    .child(spec.channel.clone()),
            )
            .child(
                div()
                    .id(("gauge-kind", index))
                    .px(Space::n(1.))
                    .rounded(px(3.))
                    .text_size(t.text.xs)
                    .text_color(c.text_faint)
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hover).text_color(c.text))
                    .child(kind.label())
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("Change gauge style")
                            .build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_gauges(cx, |g| {
                            if let Some(spec) = g.get_mut(index) {
                                spec.kind = spec.kind.next();
                            }
                        })
                    })),
            )
            .child(
                icon_button(("gauge-x", index), ic::X, "Remove gauge", false, cx, {
                    let this = cx.entity().downgrade();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.update_gauges(cx, |g| {
                                if index < g.len() {
                                    g.remove(index);
                                }
                            })
                        });
                    }
                })
                .size(px(18.)),
            );

        let body: AnyElement = if channel.is_none() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(t.text.xs)
                .text_color(c.text_faint)
                .child(if log.is_some() {
                    "Not in this log"
                } else {
                    "No log open"
                })
                .into_any_element()
        } else {
            match kind {
                GaugeKind::Dial => dial(value, range, color, &value_text, &unit, &t),
                GaugeKind::Bar => bar(value, range, color, &value_text, &unit, &t),
                GaugeKind::Digital => digital(&value_text, &unit, range, &t),
            }
        };

        div()
            .id(("gauge-card", index))
            .w(px(CARD_W))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(Space::n(1.))
            .p(Space::n(2.5))
            .rounded(t.layout.radius_lg)
            .bg(c.panel)
            .border_1()
            .border_color(c.border)
            .cursor_grab()
            // Drag a gauge onto another to move it to that position.
            .on_drag(
                DraggedGauge {
                    index,
                    name: spec.channel.clone(),
                },
                |d, _, _, cx| cx.new(|_| d.clone()),
            )
            .drag_over::<DraggedGauge>(move |s, d, _, cx| {
                let c = &theme(cx).colors;
                if d.index == index {
                    s.opacity(0.5)
                } else {
                    s.border_color(c.accent).bg(c.accent_soft)
                }
            })
            .on_drop(cx.listener(move |this, d: &DraggedGauge, _, cx| {
                cx.stop_propagation();
                let from = d.index;
                this.update_gauges(cx, |g| move_item(g, from, index));
            }))
            // Dropping a channel on a gauge swaps its channel, keeping the style.
            .drag_over::<DraggedChannel>(|s, _, _, cx| {
                let c = &theme(cx).colors;
                s.border_color(c.accent).bg(c.accent_soft)
            })
            .on_drop(cx.listener(move |this, d: &DraggedChannel, _, cx| {
                cx.stop_propagation();
                let name = d.name.to_string();
                this.update_gauges(cx, |g| {
                    if let Some(spec) = g.get_mut(index) {
                        spec.channel = name;
                    }
                });
            }))
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn render_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.picker_open {
            return None;
        }
        let t = theme(cx).clone();
        let c = &t.colors;
        let has_log = self.store.read(cx).active().is_some();
        let candidates = self.candidates(cx);
        let rows: Vec<AnyElement> = if !has_log {
            vec![
                div()
                    .p(Space::n(3.))
                    .text_size(t.text.sm)
                    .text_color(c.text_faint)
                    .child("Open a log to pick channels")
                    .into_any_element(),
            ]
        } else {
            candidates
                .into_iter()
                .enumerate()
                .map(|(i, (name, unit, added))| {
                    div()
                        .id(("pick", i))
                        .flex()
                        .items_center()
                        .gap(Space::n(2.))
                        .px(Space::n(2.))
                        .h(px(28.))
                        .rounded(t.layout.radius)
                        .text_size(t.text.md)
                        .cursor_pointer()
                        .hover(|s| s.bg(c.hover))
                        .child(
                            div()
                                .size(px(16.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .border_1()
                                .when(added, |d| d.bg(c.accent).border_color(c.accent))
                                .when(!added, |d| d.border_color(c.border))
                                .when(added, |d| {
                                    d.child(icon(
                                        crate::assets::icon::CHECK,
                                        px(12.),
                                        c.accent_text,
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(if added { c.text } else { c.text_muted })
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_size(t.text.xs)
                                .text_color(c.text_faint)
                                .child(unit),
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.toggle_gauge(name.clone(), cx)),
                        )
                        .into_any_element()
                })
                .collect()
        };
        let count = self.gauges.len();
        let header = div()
            .flex()
            .items_center()
            .gap(Space::n(2.))
            .px(Space::n(1.))
            .child(
                div()
                    .flex_1()
                    .text_size(t.text.sm)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .child("Add gauges"),
            )
            .child(
                div()
                    .text_size(t.text.xs)
                    .text_color(c.text_faint)
                    .child(format!("{count} shown")),
            )
            .child(
                div()
                    .id("picker-done")
                    .px(Space::n(2.5))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .rounded(t.layout.radius)
                    .bg(c.accent)
                    .text_color(c.accent_text)
                    .text_size(t.text.sm)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .child("Done")
                    .on_click(cx.listener(|this, _, _, cx| this.close_picker(cx))),
            );
        Some(
            deferred(
                div()
                    .absolute()
                    .bottom(px(STRIP_H + 4.))
                    .left(Space::n(3.))
                    .w(px(280.))
                    .max_h(px(360.))
                    .flex()
                    .flex_col()
                    .gap(Space::n(1.5))
                    .p(Space::n(2.))
                    .rounded(t.layout.radius_lg)
                    .bg(c.raised)
                    .border_1()
                    .border_color(c.border)
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_picker(cx)))
                    .on_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                        if ev.keystroke.key == "escape" {
                            this.close_picker(cx);
                        }
                    }))
                    .child(header)
                    .child(Input::new(&self.picker_input).small())
                    .child(
                        div()
                            .id("picker-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(rows),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

fn find_channel<'a>(log: &'a Log, name: &str) -> Option<&'a Channel> {
    log.channels
        .iter()
        .find(|c| c.display_name.eq_ignore_ascii_case(name))
        .or_else(|| {
            log.channels
                .iter()
                .find(|c| c.original_name.eq_ignore_ascii_case(name))
        })
}

fn value_block(value_text: &str, unit: &str, size: Pixels, t: &Theme) -> AnyElement {
    div()
        .flex()
        .items_baseline()
        .justify_center()
        .gap(Space::n(1.))
        .child(
            div()
                .font_family(t.mono_font.clone())
                .text_size(size)
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.colors.text)
                .child(value_text.to_string()),
        )
        .child(
            div()
                .text_size(t.text.xs)
                .text_color(t.colors.text_faint)
                .child(unit.to_string()),
        )
        .into_any_element()
}

fn scale_labels(range: (f64, f64), t: &Theme) -> AnyElement {
    div()
        .flex()
        .justify_between()
        .font_family(t.mono_font.clone())
        .text_size(px(10.))
        .text_color(t.colors.text_faint)
        .child(fmt_value(range.0))
        .child(fmt_value(range.1))
        .into_any_element()
}

fn dial(
    value: Option<f64>,
    range: (f64, f64),
    color: Hsla,
    value_text: &str,
    unit: &str,
    t: &Theme,
) -> AnyElement {
    let frac = value.map_or(0.0, |v| fraction(v, range));
    let track = t.colors.border;
    div()
        .flex_1()
        .relative()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let w = bounds.size.width.as_f32();
                    let h = bounds.size.height.as_f32();
                    let r = (w / 2.0 - 18.0).min(h * 0.56).max(4.0);
                    let cx0 = bounds.origin.x.as_f32() + w / 2.0;
                    let cy0 = bounds.origin.y.as_f32() + r + 4.0;
                    let stroke =
                        |pts: &[[f32; 2]], width: f32, color: Hsla, window: &mut Window| {
                            let mut b = PathBuilder::stroke(px(width));
                            for (i, p) in pts.iter().enumerate() {
                                let p = point(px(p[0]), px(p[1]));
                                if i == 0 { b.move_to(p) } else { b.line_to(p) }
                            }
                            if let Ok(path) = b.build() {
                                window.paint_path(path, color);
                            }
                        };
                    stroke(
                        &arc_points(cx0, cy0, r, DIAL_START, DIAL_SWEEP, 64),
                        5.0,
                        track,
                        window,
                    );
                    if frac > 0.0 {
                        let segs = ((64.0 * frac).ceil() as usize).max(1);
                        stroke(
                            &arc_points(cx0, cy0, r, DIAL_START, DIAL_SWEEP * frac, segs),
                            5.0,
                            color,
                            window,
                        );
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(18.))
                .child(value_block(value_text, unit, t.text.lg, t)),
        )
        .child(
            div()
                .absolute()
                .left(px(4.))
                .right(px(4.))
                .bottom_0()
                .child(scale_labels(range, t)),
        )
        .into_any_element()
}

fn bar(
    value: Option<f64>,
    range: (f64, f64),
    color: Hsla,
    value_text: &str,
    unit: &str,
    t: &Theme,
) -> AnyElement {
    let frac = value.map_or(0.0, |v| fraction(v, range));
    div()
        .flex_1()
        .flex()
        .flex_col()
        .justify_center()
        .gap(Space::n(2.))
        .child(value_block(value_text, unit, t.text.xl, t))
        .child(
            div()
                .h(px(8.))
                .w_full()
                .rounded_full()
                .bg(t.colors.border)
                .child(
                    div()
                        .h_full()
                        .w(gpui_kit::relative(frac))
                        .rounded_full()
                        .bg(color),
                ),
        )
        .child(scale_labels(range, t))
        .into_any_element()
}

fn digital(value_text: &str, unit: &str, range: (f64, f64), t: &Theme) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .justify_center()
        .gap(Space::n(1.))
        .child(value_block(value_text, unit, px(30.), t))
        .child(
            div()
                .flex()
                .justify_center()
                .font_family(t.mono_font.clone())
                .text_size(px(10.))
                .text_color(t.colors.text_faint)
                .child(format!("{} … {}", fmt_value(range.0), fmt_value(range.1))),
        )
        .into_any_element()
}

impl Render for GaugeStrip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let specs = self.gauges.clone();
        let time = self.current_time(cx);
        let log = self.store.read(cx).active().map(|l| l.log.clone());
        let cards: Vec<AnyElement> = specs
            .iter()
            .enumerate()
            .map(|(i, spec)| self.render_gauge(i, spec, log.as_deref(), time, cx))
            .collect();
        let empty = cards.is_empty();
        let picker = self.render_picker(cx);

        div()
            .id("gauge-strip")
            .relative()
            .h(px(STRIP_H))
            .flex_none()
            .border_t_1()
            .border_color(c.border)
            .bg(c.bg)
            // Dropping a channel anywhere else on the strip adds a gauge.
            .drag_over::<DraggedChannel>(|s, _, _, cx| s.bg(theme(cx).colors.drop_overlay))
            .on_drop(
                cx.listener(|this, d: &DraggedChannel, _, cx| {
                    this.add_gauge(d.name.to_string(), cx)
                }),
            )
            // Dropping a gauge on empty strip space moves it to the end.
            .on_drop(cx.listener(|this, d: &DraggedGauge, _, cx| {
                let from = d.index;
                this.update_gauges(cx, |g| {
                    let last = g.len().saturating_sub(1);
                    move_item(g, from, last);
                });
            }))
            .child(
                div()
                    .absolute()
                    .top(Space::n(1.5))
                    .right(Space::n(2.))
                    .child(icon_button(
                        "gauges-hide",
                        crate::assets::icon::CHEVRON_DOWN,
                        "Hide gauges (Ctrl/⌘J)",
                        false,
                        cx,
                        |_, w, cx| w.dispatch_action(Box::new(ToggleGauges), cx),
                    )),
            )
            .child(
                div()
                    .id("gauge-scroll")
                    .size_full()
                    .flex()
                    .gap(Space::n(2.))
                    .p(Space::n(3.))
                    .pr(px(44.))
                    .overflow_x_scroll()
                    .children(cards)
                    .child(
                        div()
                            .id("gauge-add")
                            .w(px(if empty { 150. } else { 120. }))
                            .h_full()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(Space::n(1.5))
                            .rounded(t.layout.radius_lg)
                            .border_1()
                            .border_dashed()
                            .border_color(c.border)
                            .text_size(t.text.sm)
                            .text_color(c.text_muted)
                            .cursor_pointer()
                            .hover(|s| s.bg(c.hover).text_color(c.text).border_color(c.accent))
                            .child(icon(crate::assets::icon::PLUS, px(16.), c.text_muted))
                            .child("Add gauge")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_picker(window, cx)),
                            ),
                    )
                    .when(empty, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .px(Space::n(3.))
                                .text_size(t.text.sm)
                                .text_color(c.text_faint)
                                .child(
                                    "Drag channels here from the sidebar, or click Add gauge. \
                                     Gauges show values at the playhead during playback, \
                                     or under the mouse when paused.",
                                ),
                        )
                    }),
            )
            .children(picker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_endpoints() {
        let pts = arc_points(0.0, 0.0, 10.0, 0.0, std::f32::consts::PI, 2);
        assert_eq!(pts.len(), 3);
        assert!((pts[0][0] - 10.0).abs() < 1e-4 && pts[0][1].abs() < 1e-4);
        assert!(pts[1][0].abs() < 1e-4 && (pts[1][1] - 10.0).abs() < 1e-4);
        assert!((pts[2][0] + 10.0).abs() < 1e-4);
    }

    #[test]
    fn dial_is_symmetric_about_vertical() {
        let pts = arc_points(0.0, 0.0, 1.0, DIAL_START, DIAL_SWEEP, 8);
        let (a, b) = (pts[0], pts[8]);
        assert!((a[0] + b[0]).abs() < 1e-4, "start/end mirror in x");
        assert!((a[1] - b[1]).abs() < 1e-4, "start/end at same height");
        assert!(a[1] > 0.0, "opening at the bottom (y down)");
    }

    #[test]
    fn nice_gauge_ranges() {
        assert_eq!(gauge_range(836.0, 6995.0), (0.0, 8000.0));
        assert_eq!(gauge_range(-11.3, 22.3), (-20.0, 30.0));
        assert_eq!(gauge_range(5.0, 5.0), (4.0, 6.0));
        assert_eq!(gauge_range(f32::NAN, 1.0), (0.0, 1.0));
    }

    #[test]
    fn move_item_reorders() {
        let mut v = vec!['a', 'b', 'c', 'd'];
        move_item(&mut v, 0, 2); // drag a onto c
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        move_item(&mut v, 3, 0); // drag d onto b
        assert_eq!(v, ['d', 'b', 'c', 'a']);
        move_item(&mut v, 1, 1);
        move_item(&mut v, 9, 0);
        move_item(&mut v, 0, 9);
        assert_eq!(v, ['d', 'b', 'c', 'a'], "no-ops leave the order unchanged");
    }

    #[test]
    fn fraction_clamps() {
        assert_eq!(fraction(5.0, (0.0, 10.0)), 0.5);
        assert_eq!(fraction(-1.0, (0.0, 10.0)), 0.0);
        assert_eq!(fraction(99.0, (0.0, 10.0)), 1.0);
        assert_eq!(fraction(f64::NAN, (0.0, 10.0)), 0.0);
    }
}
