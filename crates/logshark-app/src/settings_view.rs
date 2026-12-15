//! Settings panel: a modal over the workspace. Every change is applied and
//! saved immediately.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    SharedString, Subscription, Window, div, px,
};

use crate::actions::CloseSettings;
use crate::assets::icon as ic;
use crate::settings::{self, LINE_WIDTHS, Settings, ThemePreference, select_channels};
use crate::store::LogStore;
use crate::theme::{Space, theme};
use crate::ui::{Callback, Segment, icon, icon_button, segmented};

pub enum SettingsEvent {
    Changed,
    Close,
}

pub struct SettingsView {
    store: Entity<LogStore>,
    tag_input: Entity<InputState>,
    error: Option<String>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl SettingsView {
    pub fn new(store: Entity<LogStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tag_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Add a tag, e.g. Boost or Knock*, then press Enter")
        });
        let subs = vec![
            cx.subscribe_in(
                &tag_input,
                window,
                |this, input, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        let text = input.read(cx).value().to_string();
                        let mut added = false;
                        this.change(cx, |s| added = s.add_tag(&text));
                        if added {
                            input.update(cx, |i, cx| i.set_value("", window, cx));
                        }
                    }
                },
            ),
            cx.observe(&store, |_, _, cx| cx.notify()),
        ];
        Self {
            store,
            tag_input,
            error: None,
            focus: cx.focus_handle(),
            _subs: subs,
        }
    }

    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        self.error = settings::update(cx, f).err();
        cx.emit(SettingsEvent::Changed);
        cx.notify();
    }

    fn on_close(&mut self, _: &CloseSettings, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }

    /// Wrap a settings mutation as a `Fn(&mut Window, &mut App)` callback.
    fn setter(&self, cx: &Context<Self>, f: impl Fn(&mut Settings) + 'static) -> Callback {
        let this = cx.entity().downgrade();
        Box::new(move |_, cx| {
            let _ = this.update(cx, |v, cx| v.change(cx, &f));
        })
    }

    fn section(&self, title: &'static str, cx: &App) -> AnyElement {
        let t = theme(cx);
        div()
            .pt(Space::n(5.))
            .pb(Space::n(1.))
            .text_size(t.text.xs)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.colors.text_faint)
            .child(title.to_uppercase())
            .into_any_element()
    }

    fn row(
        &self,
        label: &'static str,
        description: impl Into<SharedString>,
        control: impl IntoElement,
        cx: &App,
    ) -> AnyElement {
        let t = theme(cx);
        let c = &t.colors;
        div()
            .flex()
            .items_center()
            .gap(Space::n(4.))
            .py(Space::n(2.5))
            .border_b_1()
            .border_color(c.border_subtle)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(t.text.md).text_color(c.text).child(label))
                    .child(
                        div()
                            .text_size(t.text.sm)
                            .text_color(c.text_muted)
                            .child(description.into()),
                    ),
            )
            .child(control)
            .into_any_element()
    }

    fn switch(
        &self,
        id: &'static str,
        checked: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Settings, bool) + 'static,
    ) -> Switch {
        let this = cx.entity().downgrade();
        Switch::new(id)
            .checked(checked)
            .on_click(move |value, _, cx| {
                let value = *value;
                let _ = this.update(cx, |v, cx| v.change(cx, |s| f(s, value)));
            })
    }

    fn render_tags(&self, s: &Settings, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let tags = &s.auto_select.tags;
        let chips: Vec<AnyElement> = tags
            .iter()
            .enumerate()
            .map(|(i, tag)| {
                let is_glob = tag.contains(['*', '?']);
                let first = i == 0;
                div()
                    .id(("tag", i))
                    .flex()
                    .items_center()
                    .gap(Space::n(1.))
                    .h(px(24.))
                    .pl(Space::n(2.))
                    .pr(Space::n(0.5))
                    .rounded(t.layout.radius)
                    .bg(c.raised)
                    .border_1()
                    .border_color(c.border)
                    .text_size(t.text.sm)
                    .child(
                        div()
                            .font_family(t.mono_font.clone())
                            .text_size(t.text.xs)
                            .text_color(c.text_faint)
                            .child(format!("{}", i + 1)),
                    )
                    .child(
                        div()
                            .text_color(if is_glob { c.accent } else { c.text })
                            .child(tag.clone()),
                    )
                    .when(!first, |d| {
                        d.child(chip_button(
                            ("tag-left", i),
                            ic::CHEVRON_LEFT,
                            "Plot earlier",
                            cx,
                            self.setter(cx, move |s| {
                                if i > 0 && i < s.auto_select.tags.len() {
                                    s.auto_select.tags.swap(i - 1, i);
                                }
                            }),
                        ))
                    })
                    .child(chip_button(
                        ("tag-x", i),
                        ic::X,
                        "Remove tag",
                        cx,
                        self.setter(cx, move |s| {
                            if i < s.auto_select.tags.len() {
                                s.auto_select.tags.remove(i);
                            }
                        }),
                    ))
                    .into_any_element()
            })
            .collect();

        // Live preview against the active log.
        let store = self.store.read(cx);
        let preview: AnyElement = match store.active() {
            Some(l) if !tags.is_empty() => {
                let names: Vec<(&str, &str)> = l
                    .log
                    .channels
                    .iter()
                    .map(|ch| (ch.display_name.as_str(), ch.original_name.as_str()))
                    .collect();
                let picked: Vec<String> = select_channels(tags, &names)
                    .into_iter()
                    .filter_map(|i| l.log.channels.get(i).map(|c| c.display_name.clone()))
                    .collect();
                let text = if picked.is_empty() {
                    format!("No channels in {} match these tags.", l.name)
                } else {
                    format!("In {}: {}", l.name, picked.join(", "))
                };
                div()
                    .flex()
                    .items_start()
                    .gap(Space::n(1.5))
                    .text_size(t.text.sm)
                    .text_color(c.text_muted)
                    .child(icon(ic::ACTIVITY, px(13.), c.accent).mt(px(2.)))
                    .child(div().flex_1().child(text))
                    .into_any_element()
            }
            _ => div()
                .text_size(t.text.sm)
                .text_color(c.text_faint)
                .child("Open a log to preview which channels these tags select.")
                .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .gap(Space::n(2.5))
            .py(Space::n(2.5))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(Space::n(1.5))
                    .children(chips)
                    .when(tags.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(t.text.sm)
                                .text_color(c.text_faint)
                                .child("No tags yet."),
                        )
                    }),
            )
            .child(Input::new(&self.tag_input).small())
            .child(div().text_size(t.text.xs).text_color(c.text_faint).child(
                "Each tag picks the best-matching channel (exact name, then starts-with, \
                         then whole word, then any part), so “Boost” picks Boost rather than Boost \
                         Target. Tags with * or ? pick every match, e.g. Knock* or *Temp*. \
                         Channels are plotted in tag order, up to 12.",
            ))
            .child(preview)
            .into_any_element()
    }
}

fn chip_button(
    id: (&'static str, usize),
    path: &'static str,
    tooltip: &'static str,
    cx: &App,
    on_click: Callback,
) -> AnyElement {
    icon_button(id, path, tooltip, false, cx, move |_, window, cx| {
        on_click(window, cx)
    })
    .size(px(18.))
    .into_any_element()
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let s = settings::get(cx).clone();
        let path = Settings::file()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(no config directory available)".into());

        let theme_ctl = segmented(
            "theme",
            [
                ("System", ThemePreference::System),
                ("Dark", ThemePreference::Dark),
                ("Light", ThemePreference::Light),
            ]
            .into_iter()
            .map(|(label, pref)| Segment {
                label: label.into(),
                active: s.theme == pref,
                on_select: self.setter(cx, move |s| s.theme = pref),
            })
            .collect(),
            cx,
        );
        let width_ctl = segmented(
            "line-width",
            LINE_WIDTHS
                .iter()
                .map(|&w| Segment {
                    label: format!("{w} px").into(),
                    active: (s.line_width - w).abs() < 1e-3,
                    on_select: self.setter(cx, move |s| s.line_width = w),
                })
                .collect(),
            cx,
        );

        let body = div()
            .id("settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(Space::n(6.))
            .pb(Space::n(5.))
            .child(self.section("Appearance", cx))
            .child(self.row(
                "Theme",
                "System follows your operating system's light or dark mode.",
                theme_ctl,
                cx,
            ))
            .child(self.section("Startup", cx))
            .child(self.row(
                "Reopen last log",
                "Open the most recent log when LogShark starts without a file.",
                self.switch("reopen-last", s.reopen_last_log, cx, |s, v| {
                    s.reopen_last_log = v
                }),
                cx,
            ))
            .child(self.row(
                "Show channel sidebar",
                "Start with the channel sidebar open.",
                self.switch("sidebar-start", s.show_sidebar_on_start, cx, |s, v| {
                    s.show_sidebar_on_start = v
                }),
                cx,
            ))
            .child(self.row(
                "Check for updates",
                "Once a day, ask GitHub whether a newer LogShark is available. Nothing is downloaded unless you choose to.",
                self.switch("check-updates", s.check_for_updates, cx, |s, v| {
                    s.check_for_updates = v
                }),
                cx,
            ))
            .child(self.section("Charts", cx))
            .child(self.row("Line width", "Stroke width of chart traces.", width_ctl, cx))
            .child(self.row(
                "Value readout",
                "Show channel values in a floating card next to the crosshair.",
                self.switch("readout", s.show_readout, cx, |s, v| s.show_readout = v),
                cx,
            ))
            .child(self.section("Auto-select channels", cx))
            .child(self.row(
                "Plot channels when a log opens",
                "Channels matching the tags below are added to the chart automatically.",
                self.switch("auto-select", s.auto_select.enabled, cx, |s, v| {
                    s.auto_select.enabled = v
                }),
                cx,
            ))
            .child(self.render_tags(&s, cx));

        let footer = div()
            .flex()
            .items_center()
            .gap(Space::n(3.))
            .px(Space::n(6.))
            .py(Space::n(3.))
            .border_t_1()
            .border_color(c.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(t.text.xs)
                    .text_color(if self.error.is_some() {
                        c.danger
                    } else {
                        c.text_faint
                    })
                    .child(
                        self.error
                            .clone()
                            .unwrap_or_else(|| format!("Saved automatically to {path}")),
                    ),
            )
            .child(
                div()
                    .id("settings-reset")
                    .px(Space::n(2.5))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .rounded(t.layout.radius)
                    .border_1()
                    .border_color(c.border)
                    .text_size(t.text.sm)
                    .text_color(c.text_muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hover).text_color(c.text))
                    .child("Reset to defaults")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.change(cx, |s| *s = Settings::default())),
                    ),
            );

        // Backdrop + centered card.
        div()
            .id("settings-backdrop")
            .key_context("Settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_close))
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.45))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Close)))
            .child(
                div()
                    .id("settings-card")
                    .w(px(640.))
                    .max_h(gpui_kit::relative(0.86))
                    .flex()
                    .flex_col()
                    .rounded(t.layout.radius_lg)
                    .bg(c.panel)
                    .border_1()
                    .border_color(c.border)
                    .shadow_2xl()
                    // Clicks inside the card must not close it.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::n(2.))
                            .px(Space::n(6.))
                            .pt(Space::n(4.))
                            .pb(Space::n(2.))
                            .child(icon(ic::SETTINGS, px(16.), c.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(t.text.xl)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Settings"),
                            )
                            .child(icon_button(
                                "settings-close",
                                ic::X,
                                "Close (Esc)",
                                false,
                                cx,
                                {
                                    let this = cx.entity().downgrade();
                                    move |_, _, cx| {
                                        let _ =
                                            this.update(cx, |_, cx| cx.emit(SettingsEvent::Close));
                                    }
                                },
                            )),
                    )
                    .child(body)
                    .child(footer),
            )
    }
}
