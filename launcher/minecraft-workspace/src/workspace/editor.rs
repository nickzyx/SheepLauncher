mod details;

use std::{
    cell::Cell,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{
    Bounds, ClipboardItem, Context, Div, ElementId, Entity, FocusHandle, FontWeight, MouseButton,
    Pixels, PromptLevel, Render, Role, ScrollHandle, SharedString, Stateful, Task, TitlebarOptions,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
    uniform_list,
};

use crate::{
    CloseAuxiliaryWindow,
    backend::Backend,
    client::Instance,
    icons::{glyph, library_icon},
    launch::console,
    macos,
};

use super::{
    Workspace,
    input::TextInput,
    preferences::translate,
    scrollbar::with_scrollbar,
    theme::{self, color},
};

pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let label = super::preferences::translate(&label.into());
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(29.))
        .px_3()
        .rounded(px(7.))
        .bg(color("controls.button"))
        .when_some(super::theme::role_color("ButtonText"), |b, color| {
            b.text_color(color)
        })
        .border_1()
        .border_color(color("controls.divider"))
        .when(enabled, |b| {
            b.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(|s| s.bg(color("controls.buttonHover")))
                .focus_visible(|s| s.border_color(color("controls.link")))
        })
        .when(!enabled, |b| {
            b.opacity(0.45)
                .capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
        })
        .child(label)
}
#[derive(Clone, Default)]
pub(super) struct SectionScroll {
    pub(super) handle: ScrollHandle,
    anchor: Rc<Cell<Option<SectionAnchor>>>,
}

#[derive(Clone, Copy)]
struct SectionAnchor {
    index: usize,
    offset: Option<Pixels>,
}

impl SectionScroll {
    pub(super) fn jump_to(&self, index: usize) {
        self.anchor.set(Some(SectionAnchor {
            index,
            offset: None,
        }));
    }

    fn anchored_section(&self) -> Option<SectionAnchor> {
        let offset = self.handle.offset().y;
        self.anchor
            .get()
            .filter(|anchor| anchor.offset.is_none_or(|aligned| aligned == offset))
    }

    fn clear_anchor(&self) {
        self.anchor.set(None);
    }

    fn align_after_layout(&self, window: &mut Window) {
        let Some(mut anchor) = self.anchor.get() else {
            return;
        };
        let Some(bounds) = self.handle.bounds_for_item(anchor.index) else {
            self.clear_anchor();
            return;
        };
        let minimum = -self.handle.max_offset().y;
        let target = (self.handle.bounds().top() - bounds.top()).clamp(minimum, px(0.));
        let actual = self.handle.offset().y;
        if actual == target {
            anchor.offset = Some(actual);
            self.anchor.set(Some(anchor));
        } else if anchor
            .offset
            .is_none_or(|previous| previous.max(minimum) == actual)
        {
            // Async content can resize a section above the user's selected heading.
            self.jump_to(anchor.index);
            self.handle.scroll_to_top_of_item(anchor.index);
            window.request_animation_frame();
        } else {
            self.clear_anchor();
        }
    }
}

pub(super) fn active_section_index(scroll: &SectionScroll) -> usize {
    if let Some(anchor) = scroll.anchored_section() {
        return anchor.index;
    }
    visible_section_index(
        scroll.handle.logical_scroll_top(),
        scroll.handle.offset().y,
        scroll.handle.max_offset().y,
        scroll.handle.children_count(),
    )
}

fn visible_section_index(
    (index, distance_from_top): (usize, Pixels),
    offset: Pixels,
    max_offset: Pixels,
    sections: usize,
) -> usize {
    if max_offset > px(0.) && offset <= -max_offset {
        return sections.saturating_sub(1);
    }
    // Keep the preceding section active in the gap before the next heading.
    if distance_from_top > px(0.5) {
        index.saturating_sub(1)
    } else {
        index
    }
}

pub(super) fn section_scroll(id: &'static str, scroll: &SectionScroll) -> Stateful<Div> {
    let anchor = scroll.anchored_section();
    scroll.anchor.set(anchor);
    if let Some(anchor) = anchor {
        scroll.handle.scroll_to_top_of_item(anchor.index);
    }
    let rendered_section = active_section_index(scroll);
    let measured_scroll = scroll.clone();
    let manual_scroll = scroll.clone();
    div()
        .on_children_prepainted(move |_, window, _| {
            measured_scroll.align_after_layout(window);
            if active_section_index(&measured_scroll) != rendered_section {
                window.request_animation_frame();
            }
        })
        .id(id)
        .flex_1()
        .w_full()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&scroll.handle)
        .on_scroll(move |event, window, _| {
            let delta = event.delta.pixel_delta(window.line_height());
            if (delta.x != px(0.) || delta.y != px(0.)) && manual_scroll.anchor.get().is_some() {
                manual_scroll.clear_anchor();
                window.refresh();
            }
        })
        .flex()
        .flex_col()
        .gap(px(28.))
        .px(px(20.))
        .pt(px(11.))
        .pb(px(20.))
}

pub(super) fn section_title(label: impl Into<SharedString>) -> Stateful<Div> {
    let label = super::preferences::translate(&label.into());
    div()
        .id(label.clone())
        .role(Role::Heading)
        .aria_level(2)
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

pub(in crate::workspace) fn history_buttons<V: 'static>(
    can_back: bool,
    can_forward: bool,
    cx: &Context<V>,
    navigate: fn(&mut V, bool, &mut gpui::Window, &mut Context<V>),
) -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .h(px(29.))
        .rounded_full()
        .border_1()
        .border_color(color("controls.divider"))
        .bg(color("controls.navigation"))
        .children([false, true].map(|forward| {
            let enabled = if forward { can_forward } else { can_back };
            let title = if forward { "Forward" } else { "Back" };
            div()
                .id(title)
                .aria_label(title)
                .role(Role::Button)
                .w(px(29.))
                .h_full()
                .items_center()
                .justify_center()
                .flex()
                .when(!enabled, |b| b.opacity(0.27))
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .focusable()
                        .tab_stop(true)
                        .rounded_full()
                        .hover(|s| s.bg(color("controls.navHover")))
                        .on_click(cx.listener(move |s, _, window, cx| {
                            navigate(s, forward, window, cx);
                        }))
                })
                .child(
                    glyph(
                        if forward {
                            "chevron-right"
                        } else {
                            "chevron-left"
                        },
                        color("controls.text").into(),
                    )
                    .size(px(14.)),
                )
        }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Overview,
    Notes,
    Content,
    Logs,
}

pub(super) enum ConsoleWindowRequest {
    Show,
    Close,
    Open(Page),
}

pub(super) struct Editor {
    focus: FocusHandle,
    instance: Instance,
    backend: Option<Arc<Backend>>,
    details: details::DetailsView,
    home: gpui::WindowHandle<Workspace>,
    directory: PathBuf,
    page: Page,
    running: bool,
    available: bool,
    log: LogView,
    background: Option<gpui::WindowBackgroundAppearance>,
    _refresh: Task<()>,
}

struct LogView {
    text: String,
    lines: Vec<Range<usize>>,
    revision: Option<u64>,
    live: bool,
    follow: bool,
    hit: Option<usize>,
    status: Option<String>,
    search: Entity<TextInput>,
    scroll: UniformListScrollHandle,
}

impl Workspace {
    pub(super) fn open_instance_editor(
        &mut self,
        id: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editor(id, Some(Page::Overview), cx);
    }

    pub(super) fn open_instance_console(&mut self, id: &str, cx: &mut Context<Self>) {
        if matches!(self.editors.get(id), Some(None)) {
            self.console_window_requests
                .insert(id.to_owned(), ConsoleWindowRequest::Show);
            return;
        }
        self.open_editor(id, Some(Page::Logs), cx);
    }

    pub(super) fn close_instance_console(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.editors.get(id) {
            Some(Some(handle)) => {
                _ = handle.update(cx, |editor, window, cx| {
                    if editor.page == Page::Logs && !editor.details.dirty(cx) {
                        window.remove_window();
                    }
                });
            }
            Some(None) => {
                self.console_window_requests
                    .insert(id.to_owned(), ConsoleWindowRequest::Close);
            }
            None => {}
        }
    }

    pub(super) fn open_editor(&mut self, id: &str, page: Option<Page>, cx: &mut Context<Self>) {
        if let Some(handle) = self.editors.get(id) {
            match handle {
                None => {
                    if let Some(page) = page {
                        self.console_window_requests
                            .insert(id.to_owned(), ConsoleWindowRequest::Open(page));
                    }
                    return;
                }
                Some(handle)
                    if handle
                        .update(cx, |editor, window, cx| {
                            if let Some(page) = page {
                                editor.select(page, cx);
                            }
                            window.activate_window();
                        })
                        .is_ok() =>
                {
                    return;
                }
                _ => {}
            }
        }
        let Some(instance) = self
            .instances
            .iter()
            .find(|instance| instance.id == id)
            .cloned()
        else {
            return;
        };
        let directory = instance.path.clone();
        let backend = self.sheep_backend().cloned();
        let owner = cx.entity();
        let home = self.home;
        let title = instance.name.clone();
        let page = page.unwrap_or(Page::Overview);
        self.editors.insert(id.to_owned(), None);
        let bounds = Bounds::centered(None, size(px(900.), px(620.)), cx);
        let pending = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(20.), px(19.))),
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(550.), px(360.))),
                app_owns_titlebar_drag: true,
                ..Default::default()
            },
            move |window, app| {
                macos::configure_settings_window(window);
                app.new(|cx| {
                    cx.observe_in(&owner, window, |editor: &mut Editor, owner, window, cx| {
                        let workspace = owner.read(cx);
                        editor.backend = workspace.sheep_backend().cloned();
                        let Some(current) = workspace
                            .instances
                            .iter()
                            .find(|instance| instance.id == editor.instance.id)
                        else {
                            editor.available = false;
                            if workspace.sheep_backend().is_some() && !editor.details.dirty(cx) {
                                window.remove_window();
                            } else {
                                cx.notify();
                            }
                            return;
                        };
                        editor.available = workspace.sheep_backend().is_some();
                        if current.name != editor.instance.name {
                            window.set_window_title(&current.name);
                        }
                        editor.instance = current.clone();
                        editor.running = workspace.session_for(&editor.instance.id).is_some();
                        cx.notify();
                    })
                    .detach();
                    cx.observe_release_in(&owner, window, |_, _, window, _| window.remove_window())
                        .detach();
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let weak = cx.weak_entity();
                    window.on_window_should_close(cx, move |window, app| {
                        weak.update(app, |editor: &mut Editor, cx| editor.try_close(window, cx))
                            .unwrap_or(true)
                    });
                    let notes = cx.new(|cx| {
                        TextInput::new("", "Add notes for this instance…", cx)
                            .visible_rows(11.)
                            .accessible_label("Instance notes")
                    });
                    cx.observe(&notes, |_, _, cx| cx.notify()).detach();
                    let search = cx.new(|cx| {
                        TextInput::new("", "Find in console", cx)
                            .inline()
                            .accessible_label("Find in console")
                    });
                    cx.observe(&search, |editor: &mut Editor, _, cx| {
                        editor.log.hit = None;
                        editor.log.status = None;
                        cx.notify();
                    })
                    .detach();
                    let refresh = cx.spawn(async move |editor, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(350))
                                .await;
                            if editor
                                .update(cx, |editor, cx| {
                                    if editor.page == Page::Logs {
                                        editor.refresh_log(cx);
                                    }
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    });
                    let running = owner.read(cx).session_for(&instance.id).is_some();
                    let mut editor = Editor {
                        focus,
                        instance,
                        available: backend.is_some(),
                        backend,
                        details: details::DetailsView::new(notes),
                        home,
                        directory,
                        page,
                        running,
                        log: LogView {
                            text: String::new(),
                            lines: Vec::new(),
                            revision: None,
                            live: false,
                            follow: true,
                            search,
                            hit: None,
                            status: None,
                            scroll: Default::default(),
                        },
                        background: None,
                        _refresh: refresh,
                    };
                    editor.select(page, cx);
                    editor
                })
            },
        );
        let id = id.to_owned();
        cx.spawn(async move |workspace, cx| {
            let result = pending.await;
            let _ = workspace.update(cx, |workspace, cx| {
                let request = workspace.console_window_requests.remove(&id);
                match result {
                    Ok(handle) => {
                        workspace.editors.insert(id.clone(), Some(handle));
                        match request {
                            Some(ConsoleWindowRequest::Show) => {
                                workspace.open_instance_console(&id, cx)
                            }
                            Some(ConsoleWindowRequest::Close) => {
                                workspace.close_instance_console(&id, cx)
                            }
                            Some(ConsoleWindowRequest::Open(page)) => {
                                workspace.open_editor(&id, Some(page), cx)
                            }
                            None => {}
                        }
                    }
                    Err(error) => {
                        workspace.editors.remove(&id);
                        workspace.report_error(error.to_string(), cx);
                    }
                }
            });
        })
        .detach();
    }
}

fn session_duration(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{} h {} min", seconds / 3600, seconds / 60 % 60)
    } else if seconds >= 60 {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} sec")
    }
}

fn last_launch_label(timestamp: u64) -> Option<String> {
    if timestamp == 0 {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let elapsed = now
        .saturating_sub(Duration::from_millis(timestamp))
        .as_secs();
    Some(match elapsed {
        0..=59 => "Just now".into(),
        60..=3599 => format!("{} min ago", elapsed / 60),
        3600..=86399 => format!("{} h ago", elapsed / 3600),
        _ => format!("{} d ago", elapsed / 86400),
    })
}

impl Editor {
    fn select(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        match page {
            Page::Notes | Page::Content => self.refresh_details(cx),
            Page::Logs => {
                self.refresh_log(cx);
                if !self.log.live {
                    self.show_latest_log(cx);
                    self.refresh_details(cx);
                }
            }
            Page::Overview => {}
        }
        cx.notify();
    }

    fn refresh_log(&mut self, cx: &mut Context<Self>) {
        if let Some((revision, text)) =
            console::snapshot_changed(&self.directory, self.log.revision)
        {
            self.log.revision = Some(revision);
            if text.is_empty() {
                self.show_latest_log(cx);
                if self.details.data.is_none() && !self.details.loading {
                    self.refresh_details(cx);
                }
            } else {
                self.set_log_text(text, true, cx);
            }
        }
    }

    fn show_latest_log(&mut self, cx: &mut Context<Self>) {
        let text = self
            .details
            .data
            .as_ref()
            .map(|data| data.latest_log.clone())
            .unwrap_or_default();
        self.set_log_text(text, false, cx);
    }

    fn set_log_text(&mut self, text: String, live: bool, cx: &mut Context<Self>) {
        if self.log.text == text && self.log.live == live {
            return;
        }
        let mut start = 0;
        self.log.lines = text
            .split_inclusive('\n')
            .map(|line| {
                let end = start + line.len();
                let range = start..start + line.trim_end_matches(['\n', '\r']).len();
                start = end;
                range
            })
            .collect();
        if self.log.live != live || !text.starts_with(&self.log.text) {
            self.log.hit = None;
        }
        self.log.text = text;
        self.log.live = live;
        if self.log.follow {
            self.scroll_to_latest();
        }
        cx.notify();
    }

    fn scroll_to_latest(&self) {
        if let Some(index) = self.log.lines.len().checked_sub(1) {
            self.log
                .scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Bottom);
        }
    }

    fn find_log(&mut self, cx: &mut Context<Self>) {
        let query = self.log.search.read(cx).value().trim().to_lowercase();
        if query.is_empty() {
            return;
        }
        let count = self.log.lines.len();
        let from = self.log.hit.map_or(0, |line| line + 1).min(count);
        let hit = (from..count).chain(0..from).find(|&line| {
            self.log.text[self.log.lines[line].clone()]
                .to_lowercase()
                .contains(&query)
        });
        self.log.hit = hit;
        self.log.status = hit.is_none().then(|| "No matching log lines.".into());
        if let Some(index) = hit {
            self.log.follow = false;
            self.log
                .scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Center);
        }
        cx.notify();
    }

    fn clear_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirm = window.prompt(
            PromptLevel::Warning,
            "Clear the live log?",
            Some("The current console output will be lost."),
            &["Cancel", "Clear"],
            cx,
        );
        cx.spawn(async move |editor, cx| {
            if confirm.await == Ok(1) {
                let _ = editor.update(cx, |editor, cx| {
                    console::clear(&editor.directory);
                    editor.refresh_log(cx);
                });
            }
        })
        .detach();
    }

    fn overview(&self, cx: &Context<Self>) -> Div {
        let rows = [
            ("Minecraft version", self.instance.version.clone()),
            ("Group", self.instance.group.clone()),
            (
                "Java memory",
                self.instance
                    .max_mib
                    .map(|max| match self.instance.min_mib {
                        Some(min) if min != max => format!("{min}–{max} MiB"),
                        _ => format!("{max} MiB"),
                    }),
            ),
            (
                "Played",
                (self.instance.play_time > 0).then(|| session_duration(self.instance.play_time)),
            ),
            (
                "Last launched",
                last_launch_label(self.instance.last_launch),
            ),
        ];
        div()
            .p_5()
            .gap_4()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(library_icon(None, &self.instance.icon_key).size(px(48.)))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.instance.name.clone()),
            )
            .children(rows.into_iter().filter_map(|(label, value)| {
                value.filter(|value| !value.is_empty()).map(|value| {
                    div()
                        .flex()
                        .gap_3()
                        .items_center()
                        .child(
                            div()
                                .w(px(160.))
                                .text_color(color("window.mutedText"))
                                .child(translate(label)),
                        )
                        .child(value)
                })
            }))
            .child(
                div()
                    .mt_2()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        button(
                            "launch-from-overview",
                            if self.running { "Show Game" } else { "Launch" },
                            true,
                        )
                        .on_click(cx.listener(|editor, _, _, cx| {
                            let home = editor.home;
                            let id = editor.instance.id.clone();
                            cx.defer(move |cx| {
                                let _ = home.update(cx, |workspace, window, cx| {
                                    window.activate_window();
                                    workspace.launch(&id, window.viewport_size(), cx);
                                });
                            });
                        })),
                    )
                    .child(
                        button("open-overview-folder", "Open Instance Folder", true).on_click(
                            cx.listener(|editor, _, _, cx| cx.open_with_system(&editor.directory)),
                        ),
                    ),
            )
    }

    fn log_panel(&self, cx: &Context<Self>) -> Div {
        let ready = !self.log.text.is_empty();
        let (font, points) = theme::console_font();
        let rows = uniform_list(
            "console-lines",
            self.log.lines.len(),
            cx.processor(move |editor, indices: Range<usize>, _, _| {
                indices
                    .filter_map(|index| {
                        let text = editor
                            .log
                            .lines
                            .get(index)
                            .map(|range| &editor.log.text[range.clone()])?;
                        let (foreground, background) = theme::log_colors(text);
                        Some(
                            div()
                                .h(px(points + 8.))
                                .w_full()
                                .truncate()
                                .px_2()
                                .when_some(foreground, |row, color| row.text_color(color))
                                .when_some(background, |row, color| row.bg(color))
                                .when(editor.log.hit == Some(index), |row| {
                                    row.bg(color("window.selection"))
                                })
                                .child(text.to_owned()),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .size_full()
        .track_scroll(&self.log.scroll)
        .text_size(px(points))
        .font_family(font);
        div()
            .p_3()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(125.))
                            .child(self.log.search.clone()),
                    )
                    .child(
                        button("find-console", "Find Next", ready)
                            .on_click(cx.listener(|editor, _, _, cx| editor.find_log(cx))),
                    )
                    .child(
                        button(
                            "follow-console",
                            if self.log.follow { "Pause" } else { "Follow" },
                            ready,
                        )
                        .on_click(cx.listener(|editor, _, _, cx| {
                            editor.log.follow = !editor.log.follow;
                            if editor.log.follow {
                                editor.scroll_to_latest();
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        button("copy-console", "Copy Log", ready).on_click(cx.listener(
                            |editor, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    editor.log.text.clone(),
                                ))
                            },
                        )),
                    )
                    .child(
                        button("clear-console", "Clear…", ready && self.log.live).on_click(
                            cx.listener(|editor, _, window, cx| editor.clear_log(window, cx)),
                        ),
                    ),
            )
            .when(ready && !self.log.live, |panel| {
                panel.child(
                    div()
                        .text_color(color("window.mutedText"))
                        .child("Latest saved game log"),
                )
            })
            .when_some(self.log.status.clone(), |panel, status| panel.child(status))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(color("controls.logBackground"))
                    .when_else(
                        ready,
                        |body| {
                            body.child(with_scrollbar(
                                "instance-log-scrollbar",
                                &self.log.scroll.0.borrow().base_handle,
                                rows,
                            ))
                        },
                        |body| {
                            body.child(div().p_3().text_color(color("window.mutedText")).child(
                                if self.details.loading {
                                    "Loading the latest game log…"
                                } else {
                                    "No console output available."
                                },
                            ))
                        },
                    ),
            )
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let pages = [
            (Page::Overview, "overview-page", "Overview"),
            (Page::Notes, "notes-page", "Notes"),
            (Page::Content, "content-page", "Content"),
            (Page::Logs, "console-page", "Console"),
        ];
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("AuxiliaryWindow")
            .bg(color("window.settingsBackground"))
            .text_color(color("window.text"))
            .text_size(px(13.))
            .when_some(theme::font_family(), |root, font| root.font_family(font))
            .on_action(cx.listener(|editor, _: &super::CloseTab, window, cx| {
                if editor.try_close(window, cx) {
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(|editor, _: &CloseAuxiliaryWindow, window, cx| {
                if editor.try_close(window, cx) {
                    window.remove_window();
                }
            }))
            .child(
                div()
                    .pt(px(38.))
                    .pb_2()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .children(pages.map(|(page, id, label)| {
                        button(id, label, true)
                            .aria_selected(page == self.page)
                            .when(page == self.page, |button| {
                                button.bg(color("window.selection"))
                            })
                            .on_click(cx.listener(move |editor, _, _, cx| editor.select(page, cx)))
                    }))
                    .child(
                        div()
                            .ml_auto()
                            .text_color(color("window.mutedText"))
                            .child(if self.running { "Active" } else { "Stopped" }),
                    ),
            )
            .child(match self.page {
                Page::Overview => self.overview(cx),
                Page::Notes => self.notes_panel(cx),
                Page::Content => self.content_panel(cx),
                Page::Logs => self.log_panel(cx),
            })
    }
}
