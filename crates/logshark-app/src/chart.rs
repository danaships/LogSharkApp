//! A chart pane: several channels over a shared time axis, each with its own
//! auto-scaled Y axis. Rendering goes through GPUI's `canvas` + path APIs;
//! geometry comes from `logshark_render` (min/max decimation per pixel column).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Context, DispatchPhase, Entity, EventEmitter,
    FocusHandle, Focusable, Font, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, PinchEvent, Pixels, ScrollEvent, SharedString, TextAlign, TextRun,
    WeakEntity, Window, canvas, div, fill, font, point, px, size,
};
use logshark_core::{ChannelId, Log, LogId};
use logshark_render::MinMaxPyramid;
use logshark_render::geometry::{Mapping, column_bars, padded, polylines, visible_range};
use logshark_render::pyramid::{Envelope, decimate};
use logshark_render::ticks::{format_time, format_value, ticks_for_pixels};
use rayon::prelude::*;

use crate::actions::{PanLeft, PanRight, ResetZoom, ToggleFrameStats, ZoomIn, ZoomOut};
use crate::assets::icon as ic;
use crate::playback::{Playback, PlaybackEvent};
use crate::store::LogStore;
use crate::theme::{Space, Theme, theme};
use crate::ui::{fmt_value, icon};

const AXIS_W: f32 = 54.0;
const MAX_AXES_PER_SIDE: usize = 2;
const LEGEND_H: f32 = 34.0;
const X_AXIS_H: f32 = 24.0;
const EDGE_PAD: f32 = 12.0;
const FRAME_SAMPLES: usize = 240;

/// One plotted channel.
#[derive(Debug, Clone)]
pub struct Trace {
    pub log: LogId,
    pub channel: ChannelId,
    /// Index into the trace palette.
    pub color: usize,
    added: Instant,
}

enum Drag {
    Pan { origin: Pixels, view: (f64, f64) },
    Box { from: Pixels, to: Pixels },
}

#[derive(Default)]
struct FrameStats {
    paint_ms: VecDeque<f64>,
    intervals_ms: VecDeque<f64>,
    last_paint: Option<Instant>,
}

impl FrameStats {
    fn push(&mut self, paint_ms: f64) {
        let now = Instant::now();
        if let Some(last) = self.last_paint {
            push_capped(&mut self.intervals_ms, (now - last).as_secs_f64() * 1000.0);
        }
        self.last_paint = Some(now);
        push_capped(&mut self.paint_ms, paint_ms);
    }
}

fn push_capped(q: &mut VecDeque<f64>, v: f64) {
    if q.len() == FRAME_SAMPLES {
        q.pop_front();
    }
    q.push_back(v);
}

fn percentile(q: &VecDeque<f64>, p: f64) -> f64 {
    if q.is_empty() {
        return f64::NAN;
    }
    let mut v: Vec<f64> = q.iter().copied().collect();
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// Scripted zoom/pan sweep for measuring frame times (`LOGSHARK_BENCH`).
struct Bench {
    frame: usize,
    frames: usize,
    paint_ms: Vec<f64>,
    intervals_ms: Vec<f64>,
    last: Option<Instant>,
}

pub enum ChartEvent {
    TracesChanged,
    CursorMoved,
}

pub struct ChartPane {
    store: Entity<LogStore>,
    playback: Entity<Playback>,
    traces: Vec<Trace>,
    /// Visible time range; `None` = full extent.
    view: Option<(f64, f64)>,
    cursor_x: Option<Pixels>,
    drag: Option<Drag>,
    /// Plot area from the last paint, in window coordinates.
    plot: Rc<Cell<Option<Bounds<Pixels>>>>,
    stats: Rc<RefCell<FrameStats>>,
    show_stats: bool,
    next_color: usize,
    focus: FocusHandle,
    bench: Option<Bench>,
}

impl EventEmitter<ChartEvent> for ChartPane {}

impl ChartPane {
    pub fn new(
        store: Entity<LogStore>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&playback, |this, pb, _: &PlaybackEvent, cx| {
            let clock = pb.read(cx).clock().clone();
            if let Some(t) = clock.time {
                this.follow(t, clock.playing, cx);
            }
            cx.notify();
        })
        .detach();
        cx.observe_global::<crate::settings::Settings>(|_, cx| cx.notify())
            .detach();
        cx.observe(&store, |this, store, cx| {
            // Drop traces whose log was closed.
            let s = store.read(cx);
            let before = this.traces.len();
            this.traces.retain(|t| s.get(t.log).is_some());
            if this.traces.len() != before {
                cx.emit(ChartEvent::TracesChanged);
            }
            cx.notify();
        })
        .detach();
        Self {
            store,
            playback,
            traces: Vec::new(),
            view: None,
            cursor_x: None,
            drag: None,
            plot: Rc::new(Cell::new(None)),
            stats: Rc::new(RefCell::new(FrameStats::default())),
            show_stats: false,
            next_color: 0,
            focus: cx.focus_handle(),
            bench: None,
        }
    }

    pub fn traces(&self) -> &[Trace] {
        &self.traces
    }

    pub fn has(&self, log: LogId, channel: ChannelId) -> bool {
        self.traces
            .iter()
            .any(|t| t.log == log && t.channel == channel)
    }

    /// Add the channel, or remove it if it's already plotted.
    pub fn toggle(&mut self, log: LogId, channel: ChannelId, cx: &mut Context<Self>) {
        if self.has(log, channel) {
            self.traces
                .retain(|t| !(t.log == log && t.channel == channel));
        } else {
            self.traces.push(Trace {
                log,
                channel,
                color: self.next_color,
                added: Instant::now(),
            });
            self.next_color += 1;
        }
        cx.emit(ChartEvent::TracesChanged);
        cx.notify();
    }

    pub fn remove(&mut self, log: LogId, channel: ChannelId, cx: &mut Context<Self>) {
        self.traces
            .retain(|t| !(t.log == log && t.channel == channel));
        cx.emit(ChartEvent::TracesChanged);
        cx.notify();
    }

    /// Time under the cursor, in seconds.
    pub fn cursor_time(&self, cx: &App) -> Option<f64> {
        let plot = self.plot.get()?;
        let x = self.cursor_x?;
        let (t0, t1) = self.current_view(cx)?;
        let m = mapping_x(plot, t0, t1);
        Some(m.t_at(x.as_f32()))
    }

    pub fn start_bench(&mut self, frames: usize, cx: &mut Context<Self>) {
        self.bench = Some(Bench {
            frame: 0,
            frames,
            paint_ms: Vec::with_capacity(frames),
            intervals_ms: Vec::with_capacity(frames),
            last: None,
        });
        self.show_stats = true;
        cx.notify();
    }

    /// Union of the time ranges of plotted logs (or all logs when nothing is plotted).
    fn extent(&self, cx: &App) -> Option<(f64, f64)> {
        let store = self.store.read(cx);
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let mut any = false;
        let mut visit = |log: &Log| {
            let (a, b) = log.time_range();
            lo = lo.min(a);
            hi = hi.max(b);
            any = true;
        };
        if self.traces.is_empty() {
            store.logs().iter().for_each(|l| visit(&l.log));
        } else {
            for t in &self.traces {
                if let Some(l) = store.get(t.log) {
                    visit(&l.log);
                }
            }
        }
        (any && hi > lo).then_some((lo, hi))
    }

    fn min_span(&self, cx: &App) -> f64 {
        let store = self.store.read(cx);
        self.traces
            .iter()
            .filter_map(|t| store.get(t.log)?.log.median_interval())
            .fold(f64::INFINITY, f64::min)
            .max(1e-4)
            * 8.0
    }

    fn current_view(&self, cx: &App) -> Option<(f64, f64)> {
        let (lo, hi) = self.extent(cx)?;
        Some(self.view.unwrap_or((lo, hi)))
    }

    /// Clamp a proposed view to the extent and minimum zoom.
    fn set_view(&mut self, t0: f64, t1: f64, cx: &mut Context<Self>) {
        let Some((lo, hi)) = self.extent(cx) else {
            return;
        };
        let full = hi - lo;
        let span = (t1 - t0).clamp(self.min_span(cx).min(full), full);
        let mut a = t0 + ((t1 - t0) - span) / 2.0;
        a = a.clamp(lo, hi - span);
        self.view = if (span - full).abs() < full * 1e-9 {
            None
        } else {
            Some((a, a + span))
        };
        cx.notify();
    }

    /// Keep the playhead in view while zoomed in. While playing the view
    /// scrolls continuously once the playhead passes 80% of the width; a seek
    /// outside the view re-centers on it.
    fn follow(&mut self, t: f64, playing: bool, cx: &mut Context<Self>) {
        let Some((t0, t1)) = self.view else { return };
        if self.drag.is_some() {
            return;
        }
        let span = t1 - t0;
        if playing {
            if t > t0 + span * 0.8 {
                self.set_view(t - span * 0.8, t + span * 0.2, cx);
            } else if t < t0 {
                self.set_view(t - span * 0.1, t + span * 0.9, cx);
            }
        } else if t < t0 || t > t1 {
            self.set_view(t - span / 2.0, t + span / 2.0, cx);
        }
    }

    fn zoom_at(&mut self, factor: f64, anchor_t: Option<f64>, cx: &mut Context<Self>) {
        let Some((t0, t1)) = self.current_view(cx) else {
            return;
        };
        let anchor = anchor_t.unwrap_or((t0 + t1) / 2.0);
        let f = factor.clamp(0.05, 20.0);
        self.set_view(anchor - (anchor - t0) * f, anchor + (t1 - anchor) * f, cx);
    }

    fn pan_by(&mut self, frac: f64, cx: &mut Context<Self>) {
        let Some((t0, t1)) = self.current_view(cx) else {
            return;
        };
        let d = (t1 - t0) * frac;
        self.set_view(t0 + d, t1 + d, cx);
    }

    fn anchor_at(&self, x: Pixels, cx: &App) -> Option<f64> {
        let plot = self.plot.get()?;
        let (t0, t1) = self.current_view(cx)?;
        Some(mapping_x(plot, t0, t1).t_at(x.as_f32()))
    }

    // ---- Input -----------------------------------------------------------

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if ev.button != MouseButton::Left {
            return;
        }
        if ev.click_count >= 2 {
            self.drag = None;
            self.view = None;
            cx.notify();
            return;
        }
        let Some(view) = self.current_view(cx) else {
            return;
        };
        self.drag = Some(if ev.modifiers.shift {
            Drag::Box {
                from: ev.position.x,
                to: ev.position.x,
            }
        } else {
            Drag::Pan {
                origin: ev.position.x,
                view,
            }
        });
        cx.notify();
    }

    /// Called for every mouse move while hovering, and window-wide while dragging.
    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.cursor_x = self
            .plot
            .get()
            .filter(|p| p.contains(&ev.position))
            .map(|_| ev.position.x);
        match &mut self.drag {
            Some(Drag::Pan { origin, view }) => {
                let (o, (t0, t1)) = (*origin, *view);
                if let Some(plot) = self.plot.get() {
                    let dt = f64::from((o - ev.position.x).as_f32() / plot.size.width.as_f32())
                        * (t1 - t0);
                    self.set_view(t0 + dt, t1 + dt, cx);
                }
            }
            Some(Drag::Box { to, .. }) => {
                *to = ev.position.x;
            }
            None => {}
        }
        cx.emit(ChartEvent::CursorMoved);
        cx.notify();
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        // A click (press and release without dragging) moves the playhead there.
        if let Some(Drag::Pan { origin, .. }) = &self.drag
            && (*origin - ev.position.x).abs() < px(3.)
            && let Some(t) = self.anchor_at(ev.position.x, cx)
        {
            self.drag = None;
            self.playback.update(cx, |p, cx| p.seek(t, cx));
            cx.notify();
            return;
        }
        if let Some(Drag::Box { from, to }) = self.drag.take()
            && (from - to).abs() > px(4.)
            && let (Some(a), Some(b)) = (self.anchor_at(from, cx), self.anchor_at(to, cx))
        {
            self.set_view(a.min(b), a.max(b), cx);
        }
        self.drag = None;
        cx.notify();
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let d = ev.delta.pixel_delta(window.line_height());
        let (dx, dy) = (d.x.as_f32(), d.y.as_f32());
        if dx.abs() > dy.abs() || ev.modifiers.shift {
            let width = self.plot.get().map_or(800.0, |p| p.size.width.as_f32());
            let amount = if dx.abs() > dy.abs() { dx } else { dy };
            self.pan_by(-f64::from(amount / width), cx);
        } else if dy != 0.0 {
            let anchor = self.anchor_at(ev.position.x, cx);
            self.zoom_at((f64::from(-dy) * 0.0025).exp(), anchor, cx);
        }
    }

    fn on_pinch(&mut self, ev: &PinchEvent, cx: &mut Context<Self>) {
        let anchor = self.anchor_at(ev.position.x, cx);
        self.zoom_at(1.0 / (1.0 + f64::from(ev.delta)).max(0.1), anchor, cx);
    }

    pub(crate) fn on_zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.cursor_time(cx);
        self.zoom_at(0.8, anchor, cx);
    }
    pub(crate) fn on_zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.cursor_time(cx);
        self.zoom_at(1.25, anchor, cx);
    }
    pub(crate) fn on_pan_left(&mut self, _: &PanLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.pan_by(-0.1, cx);
    }
    pub(crate) fn on_pan_right(&mut self, _: &PanRight, _: &mut Window, cx: &mut Context<Self>) {
        self.pan_by(0.1, cx);
    }
    pub(crate) fn on_reset(&mut self, _: &ResetZoom, _: &mut Window, cx: &mut Context<Self>) {
        self.view = None;
        cx.notify();
    }
    pub(crate) fn on_toggle_stats(
        &mut self,
        _: &ToggleFrameStats,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_stats = !self.show_stats;
        cx.notify();
    }

    fn step_bench(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((lo, hi)) = self.extent(cx) else {
            return;
        };
        let Some(b) = self.bench.as_mut() else { return };
        if b.frame >= b.frames {
            let paint: VecDeque<f64> = b.paint_ms.iter().copied().collect();
            let intervals: VecDeque<f64> = b.intervals_ms.iter().copied().collect();
            println!(
                "bench: {} frames, {} traces. chart paint (CPU) p50 {:.2} ms, p95 {:.2} ms, p99 {:.2} ms; \
                 frame interval p50 {:.2} ms, p95 {:.2} ms",
                b.frames,
                self.traces.len(),
                percentile(&paint, 0.5),
                percentile(&paint, 0.95),
                percentile(&paint, 0.99),
                percentile(&intervals, 0.5),
                percentile(&intervals, 0.95),
            );
            self.bench = None;
            cx.quit();
            return;
        }
        let now = Instant::now();
        if let Some(last) = b.last {
            b.intervals_ms.push((now - last).as_secs_f64() * 1000.0);
        }
        b.last = Some(now);
        if let Some(&ms) = self.stats.borrow().paint_ms.back() {
            b.paint_ms.push(ms);
        }
        let f = b.frame as f64 / b.frames as f64;
        b.frame += 1;
        let full = hi - lo;
        let phase = (f * std::f64::consts::TAU).cos() * 0.5 + 0.5;
        let span = (full * 0.0005).max(1.0) + (full - (full * 0.0005).max(1.0)) * phase;
        let center = lo + full * 0.5 + (f * 40.0).sin() * (full - span) * 0.5;
        self.view = Some((center - span / 2.0, center + span / 2.0));
        window.request_animation_frame();
    }

    // ---- Rendering -------------------------------------------------------

    fn render_legend(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let store = self.store.read(cx);
        let multi_log = store.logs().len() > 1;
        let chips: Vec<AnyElement> = self
            .traces
            .iter()
            .enumerate()
            .filter_map(|(i, tr)| {
                let l = store.get(tr.log)?;
                let ch = l.log.channel(tr.channel)?;
                let color = t.trace(tr.color);
                let (log, channel) = (tr.log, tr.channel);
                Some(
                    div()
                        .id(("legend", i))
                        .group("legend-chip")
                        .flex()
                        .items_center()
                        .gap(Space::n(1.5))
                        .h(px(22.))
                        .pl(Space::n(2.))
                        .pr(Space::n(1.))
                        .rounded(t.layout.radius)
                        .bg(c.panel.opacity(0.85))
                        .border_1()
                        .border_color(c.border_subtle)
                        .text_size(t.text.sm)
                        .child(div().w(px(10.)).h(px(2.)).rounded_full().bg(color))
                        .when(multi_log, |d| {
                            d.child(div().size(px(6.)).rounded_full().bg(t.trace(l.accent)))
                        })
                        .child(div().text_color(c.text).child(ch.display_name.clone()))
                        .when(!ch.unit.is_empty(), |d| {
                            d.child(div().text_color(c.text_faint).child(ch.unit.symbol.clone()))
                        })
                        .child(
                            div()
                                .id(("legend-x", i))
                                .size(px(16.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(3.))
                                .cursor_pointer()
                                .opacity(0.5)
                                .hover(|s| s.opacity(1.).bg(c.hover))
                                .child(icon(ic::X, px(11.), c.text_muted))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.remove(log, channel, cx)
                                    }),
                                ),
                        )
                        .into_any_element(),
                )
            })
            .collect();
        div()
            .absolute()
            .top(Space::n(2.))
            .left(Space::n(3.))
            .right(Space::n(3.))
            .flex()
            .flex_wrap()
            .gap(Space::n(1.5))
            .children(chips)
            .into_any_element()
    }

    fn render_readout(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.drag.is_some() || self.traces.is_empty() || !crate::settings::get(cx).show_readout {
            return None;
        }
        let plot = self.plot.get()?;
        let x = self.cursor_x?;
        let t_cur = self.cursor_time(cx)?;
        let t = theme(cx).clone();
        let c = &t.colors;
        let store = self.store.read(cx);
        let rows: Vec<AnyElement> = self
            .traces
            .iter()
            .filter_map(|tr| {
                let l = store.get(tr.log)?;
                let ch = l.log.channel(tr.channel)?;
                let v = l.log.value_at(tr.channel, t_cur);
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::n(2.))
                        .child(
                            div()
                                .size(px(7.))
                                .flex_none()
                                .rounded_full()
                                .bg(t.trace(tr.color)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c.text_muted)
                                .child(ch.display_name.clone()),
                        )
                        .child(
                            div()
                                .font_family(t.mono_font.clone())
                                .text_color(c.text)
                                .child(v.map_or("—".to_string(), |v| fmt_value(f64::from(v)))),
                        )
                        .child(
                            div()
                                .w(px(32.))
                                .text_size(t.text.xs)
                                .text_color(c.text_faint)
                                .child(ch.unit.symbol.clone()),
                        )
                        .into_any_element(),
                )
            })
            .collect();
        const W: f32 = 230.0;
        // Position relative to the pane (plot origin minus pane origin is constant; we
        // store plot in window coords, so convert using the pane-relative offset).
        let local_x = x - plot.origin.x;
        let flip = (local_x + px(W + 24.)) > plot.size.width;
        let left = if flip {
            local_x - px(W + 14.)
        } else {
            local_x + px(14.)
        };
        Some(
            div()
                .absolute()
                .top(px(LEGEND_H + 8.))
                .left(left + px(self.plot_left_offset()))
                .w(px(W))
                .p(Space::n(2.5))
                .flex()
                .flex_col()
                .gap(Space::n(1.))
                .rounded(t.layout.radius_lg)
                .bg(c.raised.opacity(0.94))
                .border_1()
                .border_color(c.border)
                .shadow_lg()
                .text_size(t.text.sm)
                .child(
                    div()
                        .pb(Space::n(1.))
                        .mb(Space::n(0.5))
                        .border_b_1()
                        .border_color(c.border_subtle)
                        .font_family(t.mono_font.clone())
                        .text_size(t.text.xs)
                        .text_color(c.text_muted)
                        .child(format_time(t_cur, 0.001)),
                )
                .children(rows)
                .into_any_element(),
        )
    }

    /// Left inset of the plot area within the pane.
    fn plot_left_offset(&self) -> f32 {
        let n = self.traces.len();
        let left_axes = n.div_ceil(2).min(MAX_AXES_PER_SIDE);
        (left_axes as f32 * AXIS_W).max(EDGE_PAD)
    }

    fn render_stats(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show_stats {
            return None;
        }
        let t = theme(cx).clone();
        let s = self.stats.borrow();
        let fps = 1000.0 / percentile(&s.intervals_ms, 0.5);
        Some(
            div()
                .absolute()
                .bottom(px(X_AXIS_H + 8.))
                .right(Space::n(4.))
                .p(Space::n(2.))
                .rounded(t.layout.radius)
                .bg(t.colors.raised.opacity(0.9))
                .border_1()
                .border_color(t.colors.border)
                .font_family(t.mono_font.clone())
                .text_size(t.text.xs)
                .text_color(t.colors.text_muted)
                .child(format!(
                    "paint p50 {:.2} ms · p95 {:.2} ms · {:.0} fps",
                    percentile(&s.paint_ms, 0.5),
                    percentile(&s.paint_ms, 0.95),
                    if fps.is_finite() { fps } else { 0.0 }
                ))
                .into_any_element(),
        )
    }
}

fn mapping_x(plot: Bounds<Pixels>, t0: f64, t1: f64) -> Mapping {
    Mapping {
        t0,
        t1,
        y_min: 0.0,
        y_max: 1.0,
        left: plot.origin.x.as_f32(),
        top: plot.origin.y.as_f32(),
        width: plot.size.width.as_f32(),
        height: plot.size.height.as_f32(),
    }
}

/// Screen geometry for one trace.
enum Shape {
    /// Dense: one min..max bar per device-pixel column (instanced quads).
    Bars(Vec<[f32; 4]>),
    /// Sparse: stroked polylines through the raw samples.
    Lines(Vec<Vec<[f32; 2]>>),
}

/// Everything the paint closure needs, captured by value.
struct PaintTrace {
    log: Arc<Log>,
    pyramids: Arc<Vec<MinMaxPyramid>>,
    channel: usize,
    color: Hsla,
    alpha: f32,
}

struct PaintInput {
    traces: Vec<PaintTrace>,
    view: (f64, f64),
    theme: Theme,
    cursor_x: Option<Pixels>,
    box_sel: Option<(Pixels, Pixels)>,
    plot_out: Rc<Cell<Option<Bounds<Pixels>>>>,
    stats: Rc<RefCell<FrameStats>>,
    entity: WeakEntity<ChartPane>,
    dragging: bool,
    animating: bool,
    line_width: f32,
    playhead: Option<f64>,
}

fn paint_chart(bounds: Bounds<Pixels>, input: PaintInput, window: &mut Window, cx: &mut App) {
    let started = Instant::now();
    let th = &input.theme;
    let c = &th.colors;
    let n = input.traces.len();
    let left_axes = n.div_ceil(2).min(MAX_AXES_PER_SIDE);
    let right_axes = (n / 2).min(MAX_AXES_PER_SIDE);
    let left = bounds.origin.x + px((left_axes as f32 * AXIS_W).max(EDGE_PAD));
    let right =
        bounds.origin.x + bounds.size.width - px((right_axes as f32 * AXIS_W).max(EDGE_PAD));
    let top = bounds.origin.y + px(LEGEND_H);
    let bottom = bounds.origin.y + bounds.size.height - px(X_AXIS_H);
    if right <= left || bottom <= top {
        return;
    }
    let plot = Bounds {
        origin: point(left, top),
        size: size(right - left, bottom - top),
    };
    input.plot_out.set(Some(plot));

    // Window-wide listeners so drags keep tracking outside the pane.
    if input.dragging {
        let e = input.entity.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                let _ = e.update(cx, |this, cx| this.on_mouse_move(ev, cx));
            }
        });
        let e = input.entity.clone();
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                let _ = e.update(cx, |this, cx| this.on_mouse_up(ev, cx));
            }
        });
    }

    let (t0, t1) = input.view;
    let mono: Font = font(th.mono_font.clone());
    let label_size = th.text.xs;
    let line_h = px(14.);
    let shape = |text: String, color: Hsla, window: &mut Window| {
        let len = text.len();
        window.text_system().shape_line(
            SharedString::from(text),
            label_size,
            &[TextRun {
                len,
                font: mono.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        )
    };

    // Per-trace Y ranges (visible data, padded) and decimated geometry, in parallel.
    let columns = ((plot.size.width.as_f32() * window.scale_factor()).ceil() as usize).max(1);
    let base = Mapping {
        t0,
        t1,
        y_min: 0.0,
        y_max: 1.0,
        left: plot.origin.x.as_f32(),
        top: plot.origin.y.as_f32(),
        width: plot.size.width.as_f32(),
        height: plot.size.height.as_f32(),
    };
    let line_width = input.line_width;
    let geometry: Vec<(Mapping, Shape)> = input
        .traces
        .par_iter()
        .map(|tr| {
            let Some(ch) = tr.log.channels.get(tr.channel) else {
                return (base, Shape::Lines(Vec::new()));
            };
            let Some(p) = tr.pyramids.get(tr.channel) else {
                return (base, Shape::Lines(Vec::new()));
            };
            let (lo, hi) = visible_range(p, &tr.log.time, &ch.data, t0, t1)
                .map_or((0.0, 1.0), |(a, b)| (f64::from(a), f64::from(b)));
            let (y_min, y_max) = padded(lo, hi, 0.06);
            let m = Mapping {
                y_min,
                y_max,
                ..base
            };
            let env = decimate(p, &tr.log.time, &ch.data, t0, t1, columns);
            let shape = match &env {
                Envelope::Columns(cols) => Shape::Bars(column_bars(cols, &m, line_width)),
                Envelope::Points(_) => Shape::Lines(polylines(&env, &m)),
            };
            (m, shape)
        })
        .collect();

    // Grid: vertical lines at time ticks, horizontal at the first trace's ticks.
    let x_ticks = ticks_for_pixels(t0, t1, plot.size.width.as_f32(), 110.0);
    for &tv in &x_ticks.values {
        let x = px(base.x(tv));
        window.paint_quad(fill(
            Bounds::new(point(x, top), size(px(1.), plot.size.height)),
            c.grid,
        ));
        let line = shape(format_time(tv, x_ticks.step), c.text_muted, window);
        let w = line.width;
        let _ = line.paint(
            point(x - w / 2.0, bottom + px(5.)),
            line_h,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
    let y_px = 46.0;
    if let Some((m0, _)) = geometry.first() {
        let ticks = ticks_for_pixels(m0.y_min, m0.y_max, plot.size.height.as_f32(), y_px);
        for &v in &ticks.values {
            let y = px(m0.y(v));
            window.paint_quad(fill(
                Bounds::new(point(left, y), size(plot.size.width, px(1.))),
                c.grid,
            ));
        }
    }
    // Plot frame (bottom axis line).
    window.paint_quad(fill(
        Bounds::new(point(left, bottom), size(plot.size.width, px(1.))),
        c.border,
    ));

    // Y axis labels: alternate left/right, nearest the plot first.
    for (i, (tr, (m, _))) in input.traces.iter().zip(&geometry).enumerate() {
        let slot = i / 2;
        if slot >= MAX_AXES_PER_SIDE {
            continue;
        }
        let on_left = i % 2 == 0;
        let ticks = ticks_for_pixels(m.y_min, m.y_max, plot.size.height.as_f32(), y_px);
        let color = tr.color.opacity(0.9 * tr.alpha);
        for &v in &ticks.values {
            let y = px(m.y(v)) - line_h / 2.0;
            let line = shape(format_value(v, ticks.step), color, window);
            let w = line.width;
            let x = if on_left {
                left - px(8. + slot as f32 * AXIS_W) - w
            } else {
                right + px(8. + slot as f32 * AXIS_W)
            };
            let _ = line.paint(point(x, y), line_h, TextAlign::Left, None, window, cx);
        }
    }

    // Traces.
    window.with_content_mask(Some(ContentMask { bounds: plot }), |window| {
        for (tr, (_, shape)) in input.traces.iter().zip(&geometry) {
            let color = tr.color.opacity(tr.alpha);
            let lines = match shape {
                Shape::Bars(bars) => {
                    for b in bars {
                        window.paint_quad(fill(
                            Bounds::new(point(px(b[0]), px(b[1])), size(px(b[2]), px(b[3]))),
                            color,
                        ));
                    }
                    continue;
                }
                Shape::Lines(lines) => lines,
            };
            for line in lines {
                match line.as_slice() {
                    [] => {}
                    [p] => {
                        // Isolated sample: draw a dot so it isn't invisible.
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(p[0] - 1.0), px(p[1] - 1.0)),
                                size(px(2.), px(2.)),
                            ),
                            color,
                        ));
                    }
                    [first, rest @ ..] => {
                        let mut b = PathBuilder::stroke(px(input.line_width));
                        b.move_to(point(px(first[0]), px(first[1])));
                        for p in rest {
                            b.line_to(point(px(p[0]), px(p[1])));
                        }
                        if let Ok(path) = b.build() {
                            window.paint_path(path, color);
                        }
                    }
                }
            }
        }
    });

    // Box-zoom selection.
    if let Some((a, b)) = input.box_sel {
        let (x0, x1) = (a.min(b).max(left), a.max(b).min(right));
        if x1 > x0 {
            window.paint_quad(fill(
                Bounds::new(point(x0, top), size(x1 - x0, plot.size.height)),
                c.accent_soft,
            ));
            for x in [x0, x1 - px(1.)] {
                window.paint_quad(fill(
                    Bounds::new(point(x, top), size(px(1.), plot.size.height)),
                    c.accent,
                ));
            }
        }
    }

    // Crosshair + markers at the interpolated values.
    if let Some(x) = input.cursor_x.filter(|x| *x >= left && *x <= right) {
        window.paint_quad(fill(
            Bounds::new(point(x, top), size(px(1.), plot.size.height)),
            c.text_muted.opacity(0.6),
        ));
        let tc = base.t_at(x.as_f32());
        for (tr, (m, _)) in input.traces.iter().zip(&geometry) {
            if let Some(v) = logshark_core::interpolate(
                &tr.log.time,
                tr.log.channels.get(tr.channel).map_or(&[][..], |c| &c.data),
                tc,
            ) {
                let y = px(m.y(f64::from(v)));
                window.paint_quad(
                    fill(
                        Bounds::new(point(x - px(3.5), y - px(3.5)), size(px(7.), px(7.))),
                        tr.color,
                    )
                    .corner_radii(px(3.5))
                    .border_widths(px(1.5))
                    .border_color(c.bg),
                );
            }
        }
    }

    // Playhead: accent line with a small head, plus value dots.
    if let Some(tp) = input.playhead.filter(|tp| *tp >= t0 && *tp <= t1) {
        let x = px(base.x(tp));
        window.paint_quad(fill(
            Bounds::new(point(x - px(0.75), top), size(px(1.5), plot.size.height)),
            c.accent,
        ));
        let mut head = PathBuilder::fill();
        head.move_to(point(x - px(5.), top - px(7.)));
        head.line_to(point(x + px(5.), top - px(7.)));
        head.line_to(point(x, top));
        head.close();
        if let Ok(path) = head.build() {
            window.paint_path(path, c.accent);
        }
        for (tr, (m, _)) in input.traces.iter().zip(&geometry) {
            if let Some(v) = logshark_core::interpolate(
                &tr.log.time,
                tr.log.channels.get(tr.channel).map_or(&[][..], |c| &c.data),
                tp,
            ) {
                let y = px(m.y(f64::from(v)));
                window.paint_quad(
                    fill(
                        Bounds::new(point(x - px(4.), y - px(4.)), size(px(8.), px(8.))),
                        c.bg,
                    )
                    .corner_radii(px(4.))
                    .border_widths(px(2.))
                    .border_color(tr.color),
                );
            }
        }
    }

    if input.animating {
        window.request_animation_frame();
    }
    input
        .stats
        .borrow_mut()
        .push(started.elapsed().as_secs_f64() * 1000.0);
}

impl Focusable for ChartPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ChartPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.bench.is_some() {
            self.step_bench(window, cx);
        }
        let t = theme(cx).clone();
        let c = t.colors.clone();
        let fade = t.motion.slow;
        let now = Instant::now();
        let view = self.current_view(cx);

        let store = self.store.read(cx);
        let mut animating = false;
        let traces: Vec<PaintTrace> = self
            .traces
            .iter()
            .filter_map(|tr| {
                let l = store.get(tr.log)?;
                let age = now.saturating_duration_since(tr.added);
                let alpha = (age.as_secs_f32() / fade.as_secs_f32().max(1e-3)).min(1.0);
                if alpha < 1.0 {
                    animating = true;
                }
                Some(PaintTrace {
                    log: l.log.clone(),
                    pyramids: l.pyramids.clone(),
                    channel: tr.channel.0 as usize,
                    color: t.trace(tr.color),
                    alpha: ease_out(alpha),
                })
            })
            .collect();
        let has_traces = !traces.is_empty();
        let box_sel = match &self.drag {
            Some(Drag::Box { from, to }) => Some((*from, *to)),
            _ => None,
        };
        let input = view.map(|view| PaintInput {
            traces,
            view,
            theme: t.clone(),
            cursor_x: self.cursor_x,
            box_sel,
            plot_out: self.plot.clone(),
            stats: self.stats.clone(),
            entity: cx.entity().downgrade(),
            dragging: self.drag.is_some(),
            animating,
            line_width: crate::settings::get(cx).line_width,
            playhead: self.playback.read(cx).clock().time,
        });

        let legend = self.render_legend(cx);
        let readout = self.render_readout(cx);
        let stats = self.render_stats(cx);
        let cursor_style = match self.drag {
            Some(Drag::Pan { .. }) => gpui_kit::CursorStyle::ClosedHand,
            Some(Drag::Box { .. }) => gpui_kit::CursorStyle::ResizeLeftRight,
            None => gpui_kit::CursorStyle::Crosshair,
        };

        div()
            .id("chart-pane")
            .key_context("ChartPane")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_pan_left))
            .on_action(cx.listener(Self::on_pan_right))
            .on_action(cx.listener(Self::on_reset))
            .on_action(cx.listener(Self::on_toggle_stats))
            .relative()
            .size_full()
            .bg(c.bg)
            .cursor(cursor_style)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(|this, ev, _, cx| this.on_mouse_move(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, ev, _, cx| this.on_mouse_up(ev, cx)))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(|this, ev, _, cx| this.on_pinch(ev, cx)))
            // Dropping a channel from the sidebar plots it.
            .drag_over::<crate::drag::DraggedChannel>(|s, _, _, cx| {
                s.bg(theme(cx).colors.drop_overlay)
            })
            .on_drop(cx.listener(|this, d: &crate::drag::DraggedChannel, _, cx| {
                if !this.has(d.log, d.channel) {
                    this.toggle(d.log, d.channel, cx);
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && this.drag.is_none() {
                    this.cursor_x = None;
                    cx.emit(ChartEvent::CursorMoved);
                    cx.notify();
                }
            }))
            .when_some(input, |d, input| {
                d.child(
                    canvas(|_, _, _| {}, move |bounds, (), window, cx| {
                        paint_chart(bounds, input, window, cx)
                    })
                    .absolute()
                    .size_full(),
                )
            })
            .when(!has_traces, |d| {
                d.child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(Space::n(2.))
                        .child(icon(ic::ACTIVITY, px(28.), c.text_faint))
                        .child(
                            div()
                                .text_size(t.text.lg)
                                .text_color(c.text)
                                .font_weight(FontWeight::MEDIUM)
                                .child("Click a channel to plot it"),
                        )
                        .child(
                            div()
                                .text_size(t.text.md)
                                .text_color(c.text_muted)
                                .child("Scroll to zoom · drag to pan · shift-drag to box zoom · double-click to reset · click to set the playhead"),
                        ),
                )
            })
            .child(legend)
            .children(readout)
            .children(stats)
    }
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}
