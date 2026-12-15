//! Left sidebar: searchable channel list grouped by category, with unit,
//! min/max and a sparkline per row. Virtualized with `uniform_list`.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, Entity, EventEmitter, Hsla, PathBuilder, Pixels, SharedString,
    Subscription, UniformListScrollHandle, Window, canvas, div, point, px, uniform_list,
};
use logshark_core::{Category, ChannelId, LogId};

use crate::assets::icon as ic;
use crate::drag::DraggedChannel;
use crate::store::{LogStore, StoreEvent};
use crate::theme::{Space, theme};
use crate::ui::{fmt_value, icon};

#[derive(Clone)]
enum Row {
    Header {
        category: Category,
        count: usize,
        collapsed: bool,
    },
    Channel {
        id: ChannelId,
    },
}

pub enum BrowserEvent {
    /// User clicked a channel row.
    Activated { log: LogId, channel: ChannelId },
}

pub struct ChannelBrowser {
    store: Entity<LogStore>,
    search: Entity<InputState>,
    query: String,
    collapsed: BTreeSet<Category>,
    selected: Option<(LogId, ChannelId)>,
    /// Channels currently on a chart, with their trace color.
    plotted: HashMap<(LogId, ChannelId), Hsla>,
    rows: Rc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<BrowserEvent> for ChannelBrowser {}

impl ChannelBrowser {
    pub fn new(store: Entity<LogStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Filter channels"));
        let subs = vec![
            cx.subscribe(&search, |this, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.query = input.read(cx).value().trim().to_lowercase();
                    this.rebuild(cx);
                }
            }),
            cx.subscribe(&store, |this, _, ev: &StoreEvent, cx| match ev {
                StoreEvent::Changed => this.rebuild(cx),
            }),
        ];
        let mut this = Self {
            store,
            search,
            query: String::new(),
            collapsed: BTreeSet::new(),
            selected: None,
            plotted: HashMap::new(),
            rows: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            _subs: subs,
        };
        this.rebuild(cx);
        this
    }

    pub fn set_plotted(
        &mut self,
        plotted: HashMap<(LogId, ChannelId), Hsla>,
        cx: &mut Context<Self>,
    ) {
        self.plotted = plotted;
        cx.notify();
    }

    pub fn search_input(&self) -> Entity<InputState> {
        self.search.clone()
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let mut rows = Vec::new();
        if let Some(active) = store.active() {
            let q = self.query.as_str();
            for cat in Category::ALL {
                let matches: Vec<ChannelId> = active
                    .log
                    .channels
                    .iter()
                    .filter(|ch| ch.category == cat)
                    .filter(|ch| {
                        q.is_empty()
                            || ch.display_name.to_lowercase().contains(q)
                            || ch.original_name.to_lowercase().contains(q)
                            || ch.unit.symbol.to_lowercase() == q
                    })
                    .map(|ch| ch.id)
                    .collect();
                if matches.is_empty() {
                    continue;
                }
                // While searching, always show matches.
                let collapsed = q.is_empty() && self.collapsed.contains(&cat);
                rows.push(Row::Header {
                    category: cat,
                    count: matches.len(),
                    collapsed,
                });
                if !collapsed {
                    rows.extend(matches.into_iter().map(|id| Row::Channel { id }));
                }
            }
        }
        self.rows = Rc::new(rows);
        cx.notify();
    }

    fn toggle(&mut self, cat: Category, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&cat) {
            self.collapsed.insert(cat);
        }
        self.rebuild(cx);
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme(cx).clone();
        let c = &t.colors;
        let store = self.store.read(cx);
        let Some(active) = store.active() else {
            return Vec::new();
        };
        let log_id = active.log.id;
        let rows = self.rows.clone();
        let mut out = Vec::with_capacity(range.len());
        for ix in range {
            let Some(row) = rows.get(ix) else { continue };
            match row {
                Row::Header {
                    category,
                    count,
                    collapsed,
                } => {
                    let cat = *category;
                    out.push(
                        div()
                            .id(("hdr", ix))
                            .w_full()
                            .h(t.layout.row_h)
                            .px(Space::n(3.))
                            .pt(Space::n(2.))
                            .flex()
                            .items_center()
                            .gap(Space::n(1.5))
                            .cursor_pointer()
                            .text_size(t.text.xs)
                            .text_color(c.text_muted)
                            .hover(|s| s.text_color(c.text))
                            .child(icon(
                                if *collapsed {
                                    ic::CHEVRON_RIGHT
                                } else {
                                    ic::CHEVRON_DOWN
                                },
                                px(12.),
                                c.text_faint,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(cat.label().to_uppercase()),
                            )
                            .child(
                                div()
                                    .font_family(t.mono_font.clone())
                                    .text_color(c.text_faint)
                                    .child(count.to_string()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle(cat, cx)))
                            .into_any_element(),
                    );
                }
                Row::Channel { id } => {
                    let Some(ch) = active.log.channel(*id) else {
                        continue;
                    };
                    let spark = active
                        .sparks
                        .get(id.0 as usize)
                        .cloned()
                        .unwrap_or_default();
                    let selected = self.selected == Some((log_id, *id));
                    let ch_id = *id;
                    let unit: SharedString = ch.unit.symbol.clone().into();
                    let range_text = if ch.stats.is_empty() {
                        "no data".to_string()
                    } else {
                        format!(
                            "{} … {}",
                            fmt_value(f64::from(ch.stats.min)),
                            fmt_value(f64::from(ch.stats.max))
                        )
                    };
                    let plotted = self.plotted.get(&(log_id, *id)).copied();
                    let spark_color = plotted.unwrap_or(c.text_muted);
                    out.push(
                        div()
                            .w_full()
                            .px(Space::n(1.5))
                            .child(
                                div()
                                    .id(("ch", ix))
                                    .w_full()
                                    .h(t.layout.row_h - px(2.))
                                    .px(Space::n(2.5))
                                    .flex()
                                    .items_center()
                                    .gap(Space::n(2.))
                                    .rounded(t.layout.radius)
                                    .cursor_pointer()
                                    .when(selected, |d| d.bg(c.accent_soft))
                                    .when(!selected, |d| d.hover(|s| s.bg(c.hover)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_baseline()
                                                    .gap(Space::n(1.5))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .text_size(t.text.md)
                                                            .text_color(c.text)
                                                            .child(ch.display_name.clone()),
                                                    )
                                                    .when(!unit.is_empty(), |d| {
                                                        d.child(
                                                            div()
                                                                .flex_none()
                                                                .text_size(t.text.xs)
                                                                .text_color(c.text_faint)
                                                                .child(unit.clone()),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_family(t.mono_font.clone())
                                                    .text_size(t.text.xs)
                                                    .text_color(c.text_muted)
                                                    .child(range_text),
                                            ),
                                    )
                                    .child(sparkline(spark, spark_color))
                                    .tooltip({
                                        let tip = format!(
                                            "{}\nOriginal name: {}",
                                            ch.display_name, ch.original_name
                                        );
                                        move |window, cx| {
                                            gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                                .build(window, cx)
                                        }
                                    })
                                    .on_drag(
                                        DraggedChannel {
                                            log: log_id,
                                            channel: ch_id,
                                            name: ch.display_name.clone().into(),
                                            unit: unit.clone(),
                                            color: plotted,
                                        },
                                        |d, _, _, cx| cx.new(|_| d.clone()),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected = Some((log_id, ch_id));
                                        cx.emit(BrowserEvent::Activated {
                                            log: log_id,
                                            channel: ch_id,
                                        });
                                        cx.notify();
                                    })),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        out
    }

    fn render_log_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let c = &t.colors;
        let store = self.store.read(cx);
        let active_id = store.active().map(|l| l.log.id);
        let tabs: Vec<AnyElement> = store
            .logs()
            .iter()
            .map(|l| {
                let id = l.log.id;
                let is_active = Some(id) == active_id;
                let accent = t.trace(l.accent);
                let store = self.store.clone();
                let close_store = self.store.clone();
                // × closes the log. Always shown on the active tab, on hover
                // for the others. Pressing it must not also activate the tab.
                let close = div()
                    .id(("log-tab-close", id.0 as usize))
                    .size(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(3.))
                    .cursor_pointer()
                    .when(!is_active, |d| {
                        d.invisible().group_hover("log-tab", |s| s.visible())
                    })
                    .hover(|s| s.bg(c.hover))
                    .child(icon(ic::X, px(11.), c.text_muted))
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("Close log").build(window, cx)
                    })
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation()
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        close_store.update(cx, |s, cx| s.remove(id, cx));
                    });
                div()
                    .id(("log-tab", id.0 as usize))
                    .group("log-tab")
                    .flex()
                    .items_center()
                    .gap(Space::n(1.5))
                    .pl(Space::n(2.))
                    .pr(Space::n(0.5))
                    .h(px(24.))
                    .max_w(px(200.))
                    .rounded(t.layout.radius)
                    .cursor_pointer()
                    .text_size(t.text.sm)
                    .when(is_active, |d| d.bg(c.active).text_color(c.text))
                    .when(!is_active, |d| {
                        d.text_color(c.text_muted).hover(|s| s.bg(c.hover))
                    })
                    .child(div().size(px(7.)).flex_none().rounded_full().bg(accent))
                    .child(div().truncate().child(l.name.clone()))
                    .child(close)
                    .on_click(move |_, _, cx| store.update(cx, |s, cx| s.set_active(id, cx)))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_wrap()
            .gap(Space::n(1.))
            .px(Space::n(2.))
            .children(tabs)
    }
}

/// Tiny trace preview from normalized samples.
fn sparkline(points: Vec<f32>, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            if points.len() < 2 {
                return;
            }
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            let n = (points.len() - 1) as f32;
            let mut b = PathBuilder::stroke(px(1.));
            let mut pen_down = false;
            for (i, v) in points.iter().enumerate() {
                if !v.is_finite() {
                    pen_down = false;
                    continue;
                }
                let p = point(
                    bounds.origin.x + px(w * i as f32 / n),
                    bounds.origin.y + px(h - 1.0 - v * (h - 2.0)),
                );
                if pen_down {
                    b.line_to(p);
                } else {
                    b.move_to(p);
                    pen_down = true;
                }
            }
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(44.))
    .h(px(16.))
    .flex_none()
}

impl Render for ChannelBrowser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let has_log = self.store.read(cx).active().is_some();
        let count = self.rows.len();
        let empty_msg = if !has_log {
            Some("Open a log to see its channels")
        } else if count == 0 {
            Some("No channels match")
        } else {
            None
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c.panel)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::n(2.))
                    .pt(Space::n(2.))
                    .pb(Space::n(1.))
                    .child(self.render_log_tabs(cx))
                    .child(
                        div().px(Space::n(2.)).child(
                            Input::new(&self.search)
                                .prefix(icon(ic::SEARCH, px(13.), c.text_faint))
                                .cleanable(true)
                                .small(),
                        ),
                    ),
            )
            .child(match empty_msg {
                Some(msg) => div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(Space::n(4.))
                    .text_size(t.text.sm)
                    .text_color(c.text_faint)
                    .child(msg)
                    .into_any_element(),
                None => uniform_list(
                    "channel-rows",
                    count,
                    cx.processor(|this, range, _window, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .pb(Space::n(2.))
                .into_any_element(),
            })
    }
}
