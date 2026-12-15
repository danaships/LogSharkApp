//! Root view: title bar, sidebar, center area, status bar. Owns file loading.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::menu::AppMenuBar;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{TitleBar, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Context, Entity, ExternalPaths, FocusHandle,
    Focusable, FontWeight, PathPromptOptions, SharedString, Subscription, Window, div, px,
    relative,
};
use logshark_core::{ChannelId, LogId};
use logshark_formats::Progress;

use crate::actions::*;
use crate::assets::icon as ic;
use crate::channel_browser::{BrowserEvent, ChannelBrowser};
use crate::chart::{ChartEvent, ChartPane};
use crate::gauges::GaugeStrip;
use crate::menus;
use crate::playback::Playback;
use crate::recent::RecentFiles;
use crate::settings::{self, ThemePreference, select_channels};
use crate::settings_view::{SettingsEvent, SettingsView};
use crate::store::{LoadedLog, LogStore};
use crate::theme::{self, Mode, Space, Theme, theme};
use crate::transport::TransportBar;
use crate::ui::{
    fmt_bytes, fmt_count, fmt_duration, fmt_value, icon, icon_button, kbd, mod_key, vdivider,
};
use crate::update::{self, Update};

/// How newly opened logs relate to the ones already open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// The new log takes the place of everything open (closed once it loads,
    /// so a log that fails to parse doesn't lose your current work).
    Replace,
    /// The new log is added alongside the open ones, for comparison.
    Add,
}

/// Small modal dialogs from the Help menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialog {
    About,
    Shortcuts,
}

struct LoadJob {
    id: LogId,
    name: SharedString,
    progress: Arc<Progress>,
}

pub struct Workspace {
    store: Entity<LogStore>,
    browser: Entity<ChannelBrowser>,
    jobs: Vec<LoadJob>,
    recent: RecentFiles,
    sidebar_open: bool,
    /// Bumped on every sidebar toggle to restart its open transition.
    sidebar_toggles: usize,
    chart: Entity<ChartPane>,
    settings_view: Entity<SettingsView>,
    settings_open: bool,
    dialog: Option<Dialog>,
    dialog_focus: FocusHandle,
    /// In-window menu bar on Windows and Linux (macOS uses the native one).
    menu_bar: Option<Entity<AppMenuBar>>,
    /// A newer release found by the update check, shown as a prompt.
    update: Option<Update>,
    checking_update: bool,
    playback: Entity<Playback>,
    transport: Entity<TransportBar>,
    gauges: Entity<GaugeStrip>,
    /// Frames to run in the scripted benchmark once a log loads (`LOGSHARK_BENCH`).
    bench_frames: Option<usize>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Workspace {
    pub fn new(bench_frames: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = cx.new(|_| LogStore::default());
        let browser = cx.new(|cx| ChannelBrowser::new(store.clone(), window, cx));
        let playback = cx.new(|_| Playback::new());
        let chart = cx.new(|cx| ChartPane::new(store.clone(), playback.clone(), cx));
        let transport = cx.new(|cx| TransportBar::new(playback.clone(), cx));
        let gauges = cx
            .new(|cx| GaugeStrip::new(store.clone(), chart.clone(), playback.clone(), window, cx));
        let settings_view = cx.new(|cx| SettingsView::new(store.clone(), window, cx));
        let subs = vec![
            cx.subscribe_in(
                &settings_view,
                window,
                |this, _, ev: &SettingsEvent, window, cx| match ev {
                    SettingsEvent::Changed => this.apply_theme(window, cx),
                    SettingsEvent::Close => this.close_settings(window, cx),
                },
            ),
            cx.observe_window_appearance(window, |this, window, cx| this.apply_theme(window, cx)),
            cx.subscribe(&browser, |this, _, ev: &BrowserEvent, cx| match ev {
                BrowserEvent::Activated { log, channel } => {
                    let (log, channel) = (*log, *channel);
                    this.chart.update(cx, |c, cx| c.toggle(log, channel, cx));
                }
            }),
            cx.subscribe(&chart, |this, chart, ev: &ChartEvent, cx| match ev {
                ChartEvent::TracesChanged => {
                    let t = theme(cx).clone();
                    let plotted = chart
                        .read(cx)
                        .traces()
                        .iter()
                        .map(|tr| ((tr.log, tr.channel), t.trace(tr.color)))
                        .collect();
                    this.browser.update(cx, |b, cx| b.set_plotted(plotted, cx));
                }
                ChartEvent::CursorMoved => cx.notify(),
            }),
            cx.observe(&store, |this, store, cx| {
                // Playback covers the union of all open logs.
                let range = store.read(cx).logs().iter().fold(None, |acc, l| {
                    let (a, b) = l.log.time_range();
                    Some(match acc {
                        None => (a, b),
                        Some((lo, hi)) => (f64::min(lo, a), f64::max(hi, b)),
                    })
                });
                this.playback.update(cx, |p, cx| p.set_range(range, cx));
                cx.notify();
            }),
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe_global::<settings::Settings>(|_, cx| cx.notify()),
        ];
        let recent = match RecentFiles::load() {
            Ok(r) => r,
            Err(msg) => {
                window.push_notification(Notification::warning(msg), cx);
                RecentFiles::default()
            }
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            store,
            browser,
            jobs: Vec::new(),
            recent,
            sidebar_open: settings::get(cx).show_sidebar_on_start,
            sidebar_toggles: 0,
            chart,
            settings_view,
            settings_open: false,
            dialog: None,
            dialog_focus: cx.focus_handle(),
            menu_bar: None,
            update: None,
            checking_update: false,
            playback,
            transport,
            gauges,
            bench_frames,
            focus,
            _subs: subs,
        };
        this.apply_theme(window, cx);
        menus::install(&this.recent, cx);
        if !cfg!(target_os = "macos") {
            this.menu_bar = Some(AppMenuBar::new(cx));
        }
        // Automatic update check: once a day, a few seconds after launch.
        let s = settings::get(cx);
        if this.bench_frames.is_none()
            && s.check_for_updates
            && update::check_due(s.last_update_check, update::now_secs())
        {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.check_for_updates(false, window, cx)
                });
            })
            .detach();
        }
        this
    }

    /// Ask GitHub for the latest release. `manual` checks (Help menu) report
    /// every outcome and ignore a skipped version; automatic ones stay quiet
    /// unless there's something new.
    fn check_for_updates(&mut self, manual: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        let task = cx
            .background_executor()
            .spawn(async move { update::check() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.checking_update = false;
                if result.is_ok()
                    && let Err(e) =
                        settings::update(cx, |s| s.last_update_check = Some(update::now_secs()))
                {
                    eprintln!("logshark: {e}");
                }
                match result {
                    Ok(Some(found)) => {
                        let skipped = settings::get(cx).skipped_update.as_deref()
                            == Some(found.version.as_str());
                        if manual || !skipped {
                            this.update = Some(found);
                        }
                    }
                    Ok(None) if manual => window.push_notification(
                        Notification::success(format!(
                            "You have the latest version (LogShark {}).",
                            update::CURRENT_VERSION
                        )),
                        cx,
                    ),
                    Ok(None) => {}
                    Err(e) if manual => window.push_notification(
                        Notification::error(e).title("Couldn't check for updates"),
                        cx,
                    ),
                    Err(e) => eprintln!("logshark: update check failed: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn render_update_prompt(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.update.clone()?;
        let t = theme(cx).clone();
        let c = &t.colors;
        let download = found
            .download_url
            .clone()
            .unwrap_or_else(|| found.page_url.clone());
        let page = found.page_url.clone();
        let version = found.version.clone();
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .px(Space::n(2.5))
                .h(px(26.))
                .flex()
                .items_center()
                .gap(Space::n(1.5))
                .rounded(t.layout.radius)
                .text_size(t.text.sm)
                .cursor_pointer()
                .when(primary, |d| {
                    d.bg(c.accent)
                        .text_color(c.accent_text)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|s| s.opacity(0.9))
                })
                .when(!primary, |d| {
                    d.border_1()
                        .border_color(c.border)
                        .text_color(c.text)
                        .hover(|s| s.bg(c.hover))
                })
                .child(label)
        };
        Some(
            div()
                .id("update-prompt")
                .absolute()
                .right(Space::n(4.))
                .bottom(t.layout.status_bar_h + Space::n(3.))
                .w(px(360.))
                .p(Space::n(3.5))
                .flex()
                .flex_col()
                .gap(Space::n(2.5))
                .rounded(t.layout.radius_lg)
                .bg(c.raised)
                .border_1()
                .border_color(c.border)
                .shadow_lg()
                .occlude()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(Space::n(2.5))
                        .child(icon(ic::DOWNLOAD, px(18.), c.accent).mt(px(1.)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(t.text.md)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.text)
                                        .child(format!("LogShark {} is available", found.version)),
                                )
                                .child(div().text_size(t.text.sm).text_color(c.text_muted).child(
                                    format!(
                                        "You have {}. {}",
                                        update::CURRENT_VERSION,
                                        if found.download_url.is_some() {
                                            "Download opens in your browser."
                                        } else {
                                            "Get it from the release page."
                                        }
                                    ),
                                )),
                        )
                        .child(icon_button(
                            "update-close",
                            ic::X,
                            "Remind me later",
                            false,
                            cx,
                            {
                                let this = cx.entity().downgrade();
                                move |_, _, cx| {
                                    let _ = this.update(cx, |this, cx| {
                                        this.update = None;
                                        cx.notify();
                                    });
                                }
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::n(2.))
                        .child(
                            button("update-download", "Download", true).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.open_url(&download);
                                    this.update = None;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button("update-notes", "What's new", false)
                                .on_click(move |_, _, cx| cx.open_url(&page)),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("update-skip")
                                .text_size(t.text.sm)
                                .text_color(c.text_faint)
                                .cursor_pointer()
                                .hover(|s| s.text_color(c.text))
                                .child("Skip this version")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let v = version.clone();
                                    if let Err(e) =
                                        settings::update(cx, |s| s.skipped_update = Some(v))
                                    {
                                        window.push_notification(Notification::warning(e), cx);
                                    }
                                    this.update = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Rebuild menus after the recent-files list changed, and save it.
    fn recent_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.recent.save() {
            window.push_notification(Notification::warning(e), cx);
        }
        menus::install(&self.recent, cx);
        if let Some(bar) = &self.menu_bar {
            bar.update(cx, |b, cx| b.reload(cx));
        }
        cx.notify();
    }

    /// Open launch files, or the most recent log if enabled in settings.
    pub fn open_startup(
        &mut self,
        files: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !files.is_empty() {
            self.open_paths(files, OpenMode::Add, window, cx);
        } else if settings::get(cx).reopen_last_log
            && let Some(last) = self.recent.paths.first().filter(|p| p.is_file()).cloned()
        {
            self.open_paths(vec![last], OpenMode::Add, window, cx);
        }
    }

    // ---- Settings -------------------------------------------------------

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want = match settings::get(cx).theme {
            ThemePreference::Dark => Mode::Dark,
            ThemePreference::Light => Mode::Light,
            ThemePreference::System => match window.appearance() {
                gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark => {
                    Mode::Dark
                }
                _ => Mode::Light,
            },
        };
        if theme(cx).mode != want {
            let next = match want {
                Mode::Dark => Theme::dark(),
                Mode::Light => Theme::light(),
            };
            theme::install(next, Some(window), cx);
        }
        cx.notify();
    }

    fn on_toggle_play(&mut self, _: &TogglePlay, _: &mut Window, cx: &mut Context<Self>) {
        self.playback.update(cx, |p, cx| p.toggle(cx));
    }

    fn on_jump_to_start(&mut self, _: &JumpToStart, _: &mut Window, cx: &mut Context<Self>) {
        self.playback.update(cx, |p, cx| p.jump_to_start(cx));
    }

    fn on_toggle_gauges(&mut self, _: &ToggleGauges, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = settings::update(cx, |s| s.show_gauges = !s.show_gauges) {
            window.push_notification(Notification::warning(e), cx);
        }
        cx.notify();
    }

    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = true;
        let focus = self.settings_view.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Plot the channels selected by the auto-select tags for a newly opened log.
    fn auto_select(&mut self, id: LogId, cx: &mut Context<Self>) {
        let s = settings::get(cx);
        if !s.auto_select.enabled {
            return;
        }
        let tags = s.auto_select.tags.clone();
        let picked: Vec<ChannelId> = {
            let store = self.store.read(cx);
            let Some(l) = store.get(id) else { return };
            let names: Vec<(&str, &str)> = l
                .log
                .channels
                .iter()
                .map(|c| (c.display_name.as_str(), c.original_name.as_str()))
                .collect();
            select_channels(&tags, &names)
                .into_iter()
                .filter_map(|i| l.log.channels.get(i).map(|c| c.id))
                .collect()
        };
        self.chart.update(cx, |chart, cx| {
            for ch in picked {
                if !chart.has(id, ch) {
                    chart.toggle(id, ch, cx);
                }
            }
        });
    }

    // ---- File loading ---------------------------------------------------

    pub fn open_paths(
        &mut self,
        paths: Vec<PathBuf>,
        mode: OpenMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Logs to close once a replacement has loaded successfully.
        let replaces: Arc<Vec<LogId>> = Arc::new(match mode {
            OpenMode::Replace => self
                .store
                .read(cx)
                .logs()
                .iter()
                .map(|l| l.log.id)
                .collect(),
            OpenMode::Add => Vec::new(),
        });
        for path in paths {
            if path.is_dir() {
                window.push_notification(
                    Notification::warning(format!(
                        "{} is a folder, not a log file",
                        path.display()
                    )),
                    cx,
                );
                continue;
            }
            self.load(path, replaces.clone(), window, cx);
        }
    }

    fn load(
        &mut self,
        path: PathBuf,
        replaces: Arc<Vec<LogId>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.store.update(cx, |s, _| s.next_id());
        let progress = Arc::new(Progress::new());
        let name: SharedString = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
            .into();
        self.jobs.push(LoadJob {
            id,
            name: name.clone(),
            progress: progress.clone(),
        });
        cx.notify();

        let task = cx.background_executor().spawn({
            let path = path.clone();
            let progress = progress.clone();
            async move { logshark_formats::load_path(&path, id, &progress).map(LoadedLog::build) }
        });

        // Repaint while the job runs so the progress bar moves.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let still_loading = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.jobs.iter().any(|j| j.id == id)
                    })
                    .unwrap_or(false);
                if !still_loading {
                    break;
                }
            }
        })
        .detach();

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.jobs.retain(|j| j.id != id);
                match result {
                    Ok(loaded) => {
                        let warnings = loaded.log.source.warnings.clone();
                        let channels: Vec<ChannelId> =
                            loaded.log.channels.iter().take(8).map(|c| c.id).collect();
                        this.store.update(cx, |s, cx| {
                            for old in replaces.iter() {
                                s.remove(*old, cx);
                            }
                            s.add(loaded, cx);
                        });
                        if let Some(frames) = this.bench_frames.take() {
                            this.chart.update(cx, |c, cx| {
                                for ch in channels {
                                    c.toggle(id, ch, cx);
                                }
                                c.start_bench(frames, cx);
                            });
                        } else {
                            this.auto_select(id, cx);
                        }
                        this.recent.push(&path);
                        this.recent_changed(window, cx);
                        if !warnings.is_empty() {
                            window.push_notification(
                                Notification::warning(warnings.join("\n"))
                                    .title(format!("Opened {name} with warnings")),
                                cx,
                            );
                        }
                    }
                    Err(logshark_formats::ParseError::Cancelled) => {}
                    Err(e) => {
                        window.push_notification(
                            Notification::error(e.to_string())
                                .title(format!("Couldn't open {name}")),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn prompt_open(&mut self, mode: OpenMode, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = rx.await;
            let _ = this.update_in(cx, |this, window, cx| match picked {
                Ok(Ok(Some(paths))) => this.open_paths(paths, mode, window, cx),
                Ok(Ok(None)) | Err(_) => {}
                Ok(Err(e)) => window.push_notification(
                    Notification::error(e.to_string()).title("Couldn't show the file picker"),
                    cx,
                ),
            });
        })
        .detach();
    }

    // ---- Actions --------------------------------------------------------

    fn on_open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_open(OpenMode::Replace, window, cx);
    }

    fn on_add_log(&mut self, _: &AddLog, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_open(OpenMode::Add, window, cx);
    }

    fn on_open_recent(&mut self, a: &OpenRecent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.recent.paths.get(a.index).cloned() else {
            return;
        };
        if path.is_file() {
            self.open_paths(vec![path], OpenMode::Replace, window, cx);
        } else {
            self.recent.remove(&path);
            window.push_notification(
                Notification::warning(format!("{} no longer exists", path.display())),
                cx,
            );
            self.recent_changed(window, cx);
        }
    }

    fn on_clear_recent(&mut self, _: &ClearRecent, window: &mut Window, cx: &mut Context<Self>) {
        self.recent.paths.clear();
        self.recent_changed(window, cx);
    }

    fn on_close_all(&mut self, _: &CloseAllLogs, _: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<LogId> = self
            .store
            .read(cx)
            .logs()
            .iter()
            .map(|l| l.log.id)
            .collect();
        self.store.update(cx, |s, cx| {
            for id in ids {
                s.remove(id, cx);
            }
        });
    }

    fn on_set_speed(&mut self, a: &SetSpeed, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(&speed) = crate::playback::SPEEDS.get(a.index) {
            self.playback.update(cx, |p, cx| p.set_speed(speed, cx));
        }
    }

    fn open_dialog(&mut self, d: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = Some(d);
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn on_open_website(&mut self, _: &OpenWebsite, _: &mut Window, cx: &mut Context<Self>) {
        cx.open_url(env!("CARGO_PKG_REPOSITORY"));
    }

    fn on_toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_toggles += 1;
        cx.notify();
    }

    fn on_toggle_theme(&mut self, _: &ToggleTheme, window: &mut Window, cx: &mut Context<Self>) {
        let pref = match theme(cx).mode {
            Mode::Dark => ThemePreference::Light,
            Mode::Light => ThemePreference::Dark,
        };
        if let Err(e) = settings::update(cx, |s| s.theme = pref) {
            window.push_notification(Notification::warning(e), cx);
        }
        self.apply_theme(window, cx);
    }

    fn on_close_log(&mut self, _: &CloseLog, _: &mut Window, cx: &mut Context<Self>) {
        let active = self.store.read(cx).active().map(|l| l.log.id);
        if let Some(id) = active {
            self.store.update(cx, |s, cx| s.remove(id, cx));
        }
    }

    fn on_find_channel(&mut self, _: &FindChannel, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_open = true;
        let search = self.browser.read(cx).search_input();
        search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    // ---- Rendering ------------------------------------------------------

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let c = &t.colors;
        let active_name = self.store.read(cx).active().map(|l| l.name.clone());
        let dark = t.mode == Mode::Dark;
        TitleBar::new()
            .h(t.layout.title_bar_h)
            .bg(c.panel)
            .border_color(c.border)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .h_full()
                    .pr(Space::n(2.))
                    .gap(Space::n(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::n(2.))
                            .pl(Space::n(1.))
                            .pr(Space::n(2.))
                            .child(icon(ic::LOGO, px(16.), c.accent))
                            .child(
                                div()
                                    .text_size(t.text.md)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.text)
                                    .child("LogShark"),
                            ),
                    )
                    // File / Edit / View / Playback / Help (Windows and Linux).
                    // `occlude` keeps the title bar's window-drag region from
                    // swallowing clicks on Windows.
                    .when_some(self.menu_bar.clone(), |d, bar| {
                        d.child(
                            div()
                                .h(px(28.))
                                .w(px(232.))
                                .flex_none()
                                .occlude()
                                .child(bar),
                        )
                    })
                    .child(vdivider(cx))
                    .child(icon_button(
                        "tb-open",
                        ic::FOLDER_OPEN,
                        "Open log… (Ctrl/⌘O)",
                        false,
                        cx,
                        |_, w, cx| w.dispatch_action(Box::new(Open), cx),
                    ))
                    .child(icon_button(
                        "tb-sidebar",
                        ic::PANEL_LEFT,
                        "Toggle channel sidebar (Ctrl/⌘B)",
                        self.sidebar_open,
                        cx,
                        |_, w, cx| w.dispatch_action(Box::new(ToggleSidebar), cx),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_center()
                            .text_size(t.text.sm)
                            .text_color(c.text_muted)
                            .when_some(active_name, |d, n| d.child(n)),
                    )
                    .child(icon_button(
                        "tb-theme",
                        if dark { ic::SUN } else { ic::MOON },
                        if dark {
                            "Switch to light theme"
                        } else {
                            "Switch to dark theme"
                        },
                        false,
                        cx,
                        |_, w, cx| w.dispatch_action(Box::new(ToggleTheme), cx),
                    ))
                    .child(icon_button(
                        "tb-settings",
                        ic::SETTINGS,
                        "Settings (Ctrl/⌘,)",
                        self.settings_open,
                        cx,
                        |_, w, cx| w.dispatch_action(Box::new(OpenSettings), cx),
                    )),
            )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let c = &t.colors;
        let store = self.store.read(cx);
        let mut left: Vec<AnyElement> = Vec::new();
        let mut right: Vec<AnyElement> = Vec::new();
        let item = |s: String| div().child(s).into_any_element();

        if let Some(job) = self.jobs.first() {
            left.push(item(if job.progress.is_finished() {
                format!("Preparing {}…", job.name)
            } else {
                format!(
                    "Loading {} — {:.0}%",
                    job.name,
                    job.progress.fraction() * 100.0
                )
            }));
        } else if let Some(l) = store.active() {
            let log = &l.log;
            left.push(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::n(1.5))
                    .child(div().size(px(6.)).rounded_full().bg(t.trace(l.accent)))
                    .child(l.name.clone())
                    .into_any_element(),
            );
            left.push(item(log.source.format.clone()));
            left.push(item(fmt_bytes(log.source.file_size)));
            right.push(item(format!("{} rows", fmt_count(log.rows()))));
            right.push(item(format!("{} ch", log.channels.len())));
            if let Some(hz) = log.sample_rate_hz() {
                right.push(item(format!("{} Hz", fmt_value(hz))));
            }
            right.push(item(fmt_duration(log.duration())));
            let cursor = self.chart.read(cx).cursor_time(cx).or(self
                .playback
                .read(cx)
                .clock()
                .time);
            right.push(item(match cursor {
                Some(t) => format!("cursor {}", logshark_render::ticks::format_time(t, 0.001)),
                None => "cursor —".into(),
            }));
            let warnings = log.source.warnings.len();
            if warnings > 0 {
                let text = log.source.warnings.join("\n");
                right.push(
                    div()
                        .id("sb-warnings")
                        .flex()
                        .items_center()
                        .gap(Space::n(1.))
                        .text_color(c.warning)
                        .cursor_pointer()
                        .child(icon(ic::TRIANGLE_ALERT, px(11.), c.warning))
                        .child(format!("{warnings}"))
                        .on_click(move |_, window, cx| {
                            window.push_notification(
                                Notification::warning(text.clone()).title("Parse warnings"),
                                cx,
                            )
                        })
                        .into_any_element(),
                );
            }
        } else {
            left.push(item("No log open".into()));
        }

        let sep = || div().w(px(1.)).h(px(10.)).bg(c.border_subtle);
        let join = |items: Vec<AnyElement>| {
            let mut out = Vec::new();
            for (i, el) in items.into_iter().enumerate() {
                if i > 0 {
                    out.push(sep().into_any_element());
                }
                out.push(el);
            }
            out
        };
        div()
            .h(t.layout.status_bar_h)
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(Space::n(3.))
            .gap(Space::n(3.))
            .bg(c.panel)
            .border_t_1()
            .border_color(c.border)
            .font_family(t.mono_font.clone())
            .text_size(t.text.xs)
            .text_color(c.text_muted)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::n(2.5))
                    .min_w_0()
                    .children(join(left)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::n(2.5))
                    .flex_none()
                    .children(join(right)),
            )
    }

    fn render_empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let recent: Vec<AnyElement> = self
            .recent
            .paths
            .iter()
            .take(6)
            .enumerate()
            .map(|(i, p)| {
                let path = p.clone();
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = p
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                div()
                    .id(("recent", i))
                    .flex()
                    .items_center()
                    .gap(Space::n(2.5))
                    .px(Space::n(2.5))
                    .h(px(30.))
                    .rounded(t.layout.radius)
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hover))
                    .child(icon(ic::FILE_CHART, px(14.), c.text_muted))
                    .child(div().text_size(t.text.md).text_color(c.text).child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(t.text.xs)
                            .text_color(c.text_faint)
                            .child(dir),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if path.exists() {
                            this.open_paths(vec![path.clone()], OpenMode::Replace, window, cx);
                        } else {
                            this.recent.remove(&path);
                            window.push_notification(
                                Notification::warning(format!(
                                    "{} no longer exists",
                                    path.display()
                                )),
                                cx,
                            );
                            this.recent_changed(window, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let has_recent = !recent.is_empty();

        let fade = t.motion.slow;
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(Space::n(4.))
                    .child(icon(ic::DROP_ZONE, px(160.), c.text_faint).h(px(96.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(Space::n(1.5))
                            .child(
                                div()
                                    .text_size(t.text.xl)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.text)
                                    .child("Drop a log file to get started"),
                            )
                            .child(div().text_size(t.text.md).text_color(c.text_muted).child(
                                "CSV, TSV and tuning-tool exports. Nothing leaves your machine.",
                            )),
                    )
                    .child(
                        div()
                            .id("empty-open")
                            .flex()
                            .items_center()
                            .gap(Space::n(2.))
                            .px(Space::n(3.5))
                            .h(px(32.))
                            .rounded(t.layout.radius)
                            .bg(c.accent)
                            .text_color(c.accent_text)
                            .text_size(t.text.md)
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .active(|s| s.opacity(0.8))
                            .child(icon(ic::FOLDER_OPEN, px(14.), c.accent_text))
                            .child("Open log…")
                            .on_click(|_, w, cx| w.dispatch_action(Box::new(Open), cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::n(1.5))
                            .text_size(t.text.xs)
                            .text_color(c.text_faint)
                            .child("or press")
                            .child(kbd(format!("{}O", mod_key()), cx)),
                    )
                    .when(has_recent, |d| {
                        d.child(
                            div()
                                .w_full()
                                .mt(Space::n(4.))
                                .flex()
                                .flex_col()
                                .gap(Space::n(1.))
                                .child(
                                    div()
                                        .px(Space::n(2.5))
                                        .pb(Space::n(1.))
                                        .text_size(t.text.xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.text_faint)
                                        .child("RECENT"),
                                )
                                .children(recent),
                        )
                    })
                    .with_animation(
                        "empty-fade",
                        Animation::new(fade).with_easing(gpui_kit::ease_out_quint()),
                        |el, delta| el.opacity(delta),
                    ),
            )
            .into_any_element()
    }

    fn render_jobs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.jobs.is_empty() {
            return None;
        }
        let t = theme(cx).clone();
        let c = &t.colors;
        let cards: Vec<AnyElement> =
            self.jobs
                .iter()
                .map(|job| {
                    let frac = job.progress.fraction();
                    let label = if job.progress.is_finished() {
                        "preparing".to_string()
                    } else {
                        format!("{:>3.0}%", frac * 100.0)
                    };
                    let progress = job.progress.clone();
                    div()
                        .w(px(360.))
                        .p(Space::n(3.))
                        .flex()
                        .flex_col()
                        .gap(Space::n(2.))
                        .rounded(t.layout.radius_lg)
                        .bg(c.raised)
                        .border_1()
                        .border_color(c.border)
                        .shadow_lg()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(Space::n(2.))
                                .text_size(t.text.md)
                                .child(icon(ic::FILE_CHART, px(14.), c.accent))
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .text_color(c.text)
                                        .child(job.name.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(t.mono_font.clone())
                                        .text_size(t.text.xs)
                                        .text_color(c.text_muted)
                                        .child(label),
                                )
                                .child(icon_button(
                                    ("job-cancel", job.id.0 as usize),
                                    ic::X,
                                    "Cancel",
                                    false,
                                    cx,
                                    move |_, _, _| progress.cancel(),
                                )),
                        )
                        .child(
                            div().h(px(3.)).w_full().rounded_full().bg(c.border).child(
                                div().h_full().w(relative(frac)).rounded_full().bg(c.accent),
                            ),
                        )
                        .with_animation(
                            ("job-fade", job.id.0 as usize),
                            Animation::new(t.motion.fast).with_easing(gpui_kit::ease_out_quint()),
                            |el, delta| el.opacity(delta),
                        )
                        .into_any_element()
                })
                .collect();
        Some(
            div()
                .absolute()
                .top(Space::n(4.))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(Space::n(2.))
                .children(cards)
                .into_any_element(),
        )
    }
}

impl Workspace {
    fn render_dialog(&self, dialog: Dialog, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let c = &t.colors;
        let macos = cfg!(target_os = "macos");
        let (title, body): (&str, AnyElement) = match dialog {
            Dialog::Shortcuts => {
                let rows: Vec<AnyElement> = menus::SHORTCUTS
                    .iter()
                    .map(|(what, mac, other)| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .py(Space::n(1.5))
                            .border_b_1()
                            .border_color(c.border_subtle)
                            .child(div().text_size(t.text.md).text_color(c.text).child(*what))
                            .child(kbd(if macos { *mac } else { *other }, cx))
                            .into_any_element()
                    })
                    .collect();
                (
                    "Keyboard shortcuts",
                    div()
                        .flex()
                        .flex_col()
                        .children(rows)
                        .child(
                            div()
                                .pt(Space::n(2.))
                                .text_size(t.text.xs)
                                .text_color(c.text_faint)
                                .child("¹ While the chart has focus (click it first)."),
                        )
                        .into_any_element(),
                )
            }
            Dialog::About => (
                "About LogShark",
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(Space::n(2.))
                    .py(Space::n(2.))
                    .child(icon(ic::LOGO, px(48.), c.accent))
                    .child(
                        div()
                            .text_size(t.text.xl)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.text)
                            .child("LogShark"),
                    )
                    .child(
                        div()
                            .font_family(t.mono_font.clone())
                            .text_size(t.text.sm)
                            .text_color(c.text_muted)
                            .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(
                        div()
                            .text_size(t.text.md)
                            .text_color(c.text_muted)
                            .child("A fast, native, offline viewer for engine ECU data logs."),
                    )
                    .child(
                        div()
                            .pt(Space::n(2.))
                            .text_size(t.text.xs)
                            .text_color(c.text_faint)
                            .child(
                                "Built with Rust and GPUI. Licensed MIT OR Apache-2.0. \
                                 Inter and JetBrains Mono fonts (OFL), Lucide icons (ISC).",
                            ),
                    )
                    .child(
                        div()
                            .id("about-website")
                            .mt(Space::n(2.))
                            .px(Space::n(3.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .rounded(t.layout.radius)
                            .border_1()
                            .border_color(c.border)
                            .text_size(t.text.sm)
                            .text_color(c.text)
                            .cursor_pointer()
                            .hover(|s| s.bg(c.hover))
                            .child("LogShark on GitHub")
                            .on_click(|_, w, cx| w.dispatch_action(Box::new(OpenWebsite), cx)),
                    )
                    .into_any_element(),
            ),
        };
        div()
            .id("dialog-backdrop")
            .key_context("Dialog")
            .track_focus(&self.dialog_focus)
            .on_action(
                cx.listener(|this, _: &CloseSettings, window, cx| this.close_dialog(window, cx)),
            )
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.45))
            .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)))
            .child(
                div()
                    .id("dialog-card")
                    .w(px(440.))
                    .max_h(relative(0.86))
                    .flex()
                    .flex_col()
                    .rounded(t.layout.radius_lg)
                    .bg(c.panel)
                    .border_1()
                    .border_color(c.border)
                    .shadow_2xl()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px(Space::n(5.))
                            .pt(Space::n(4.))
                            .pb(Space::n(2.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(t.text.lg)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.text)
                                    .child(title),
                            )
                            .child(icon_button(
                                "dialog-close",
                                ic::X,
                                "Close (Esc)",
                                false,
                                cx,
                                {
                                    let this = cx.entity().downgrade();
                                    move |_, window, cx| {
                                        let _ = this
                                            .update(cx, |this, cx| this.close_dialog(window, cx));
                                    }
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("dialog-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(Space::n(5.))
                            .pb(Space::n(5.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = self.dialog.map(|d| self.render_dialog(d, cx));
        let update_prompt = self.render_update_prompt(cx);
        let t = theme(cx).clone();
        let c = &t.colors;
        let empty = self.store.read(cx).is_empty();
        let nothing_open = empty && self.jobs.is_empty();
        let show_gauges = settings::get(cx).show_gauges;
        let center = if nothing_open {
            self.render_empty_state(cx)
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().flex_1().min_h_0().child(self.chart.clone()))
                .child(self.transport.clone())
                .when(show_gauges, |d| d.child(self.gauges.clone()))
                .into_any_element()
        };
        let jobs = self.render_jobs(cx);

        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_add_log))
            .on_action(cx.listener(Self::on_open_recent))
            .on_action(cx.listener(Self::on_clear_recent))
            .on_action(cx.listener(Self::on_close_all))
            .on_action(cx.listener(Self::on_set_speed))
            .on_action(cx.listener(Self::on_open_website))
            .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                this.check_for_updates(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                this.open_dialog(Dialog::Shortcuts, window, cx)
            }))
            .on_action(cx.listener(|this, _: &About, window, cx| {
                this.open_dialog(Dialog::About, window, cx)
            }))
            // Chart commands from the menu work even when the chart isn't focused
            // (when it is, the chart handles them first).
            .on_action(cx.listener(|this, a: &ZoomIn, w, cx| {
                this.chart.update(cx, |c, cx| c.on_zoom_in(a, w, cx))
            }))
            .on_action(cx.listener(|this, a: &ZoomOut, w, cx| {
                this.chart.update(cx, |c, cx| c.on_zoom_out(a, w, cx))
            }))
            .on_action(cx.listener(|this, a: &PanLeft, w, cx| {
                this.chart.update(cx, |c, cx| c.on_pan_left(a, w, cx))
            }))
            .on_action(cx.listener(|this, a: &PanRight, w, cx| {
                this.chart.update(cx, |c, cx| c.on_pan_right(a, w, cx))
            }))
            .on_action(cx.listener(|this, a: &ResetZoom, w, cx| {
                this.chart.update(cx, |c, cx| c.on_reset(a, w, cx))
            }))
            .on_action(cx.listener(|this, a: &ToggleFrameStats, w, cx| {
                this.chart.update(cx, |c, cx| c.on_toggle_stats(a, w, cx))
            }))
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_toggle_theme))
            .on_action(cx.listener(Self::on_close_log))
            .on_action(cx.listener(Self::on_find_channel))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::on_toggle_play))
            .on_action(cx.listener(Self::on_jump_to_start))
            .on_action(cx.listener(Self::on_toggle_gauges))
            .size_full()
            .flex()
            .flex_col()
            .bg(c.bg)
            .text_color(c.text)
            .font_family(t.ui_font.clone())
            .text_size(t.text.md)
            .child(self.render_title_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.sidebar_open && !nothing_open, |d| {
                        let w = t.layout.sidebar_w;
                        d.child(
                            div()
                                .w(w)
                                .flex_none()
                                .h_full()
                                .overflow_hidden()
                                .border_r_1()
                                .border_color(c.border)
                                .child(div().w(w).h_full().child(self.browser.clone()))
                                .with_animation(
                                    ("sidebar", self.sidebar_toggles),
                                    Animation::new(t.motion.normal)
                                        .with_easing(gpui_kit::ease_out_quint()),
                                    move |el, delta| el.w(w * delta),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("center")
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(center)
                            .children(jobs)
                            .drag_over::<ExternalPaths>(move |s, _, _, cx| {
                                let c = &theme(cx).colors;
                                s.bg(c.drop_overlay).border_2().border_color(c.accent)
                            })
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                                this.open_paths(paths.paths().to_vec(), OpenMode::Add, window, cx);
                            })),
                    ),
            )
            .child(self.render_status_bar(cx))
            .when(self.settings_open, |d| d.child(self.settings_view.clone()))
            .children(update_prompt)
            .children(dialog)
    }
}
