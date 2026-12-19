mod content;
mod details;
mod downloads;
mod live_console;
use live_console::LogView;
mod navigation;
pub(super) mod settings;
mod versions;
use content::Section;

use std::{
    cell::Cell,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{
    ClipboardItem, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Pixels, PromptLevel,
    Render, Role, ScrollHandle, SharedString, Stateful, Task, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};

use crate::{
    CloseAuxiliaryWindow, backend::Backend, client::Instance, icons::glyph, launch::console, macos,
};

use super::{
    Workspace,
    input::TextInput,
    preferences::{shell, translate},
    scrollbar::with_scrollbar,
    theme::{self, color},
};

pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    styled_button(id, label, enabled, super::theme::ButtonStyle::Control)
}

fn styled_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    style: super::theme::ButtonStyle,
) -> Stateful<Div> {
    let label = super::preferences::translate(&label.into());
    let primary = matches!(style, super::theme::ButtonStyle::Primary);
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
        .when(!primary, |b| {
            b.border_1().border_color(color("controls.divider"))
        })
        .when(enabled, |b| {
            style
                .interactive(b.focusable().tab_stop(true).cursor_pointer())
                .focus_visible(move |s| {
                    if primary {
                        s.underline()
                    } else {
                        s.border_color(color("controls.focus"))
                    }
                })
        })
        .when(!enabled, |b| {
            b.opacity(crate::workspace::theme::DISABLED_OPACITY)
                .capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
        })
        .child(label)
}
pub(super) fn primary(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    styled_button(id, label, enabled, super::theme::ButtonStyle::Primary)
        .bg(color("window.accent"))
        .text_color(color("controls.primaryText"))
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
            let control = div()
                .id(title)
                .aria_label(title)
                .role(Role::Button)
                .w(px(29.))
                .h_full()
                .items_center()
                .justify_center()
                .flex()
                .when(!enabled, |b| {
                    b.opacity(crate::workspace::theme::DISABLED_OPACITY)
                })
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .focusable()
                        .tab_stop(true)
                        .rounded_full()
                        .hover(|s| s.bg(color("controls.navHover")))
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
                );
            super::preferences::shell::action(
                control,
                if forward {
                    "history-forward"
                } else {
                    "history-back"
                },
                enabled,
                cx,
                move |this, window, cx| navigate(this, forward, window, cx),
            )
        }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Overview,
    PackVersions,
    Notes,
    Files(Section),
    Downloads,
    ModExport,
    Version,
    InstallLoader(u64),
    ChangeVersion(u64),
    Settings(settings::Tab),
    Logs,
}

impl Page {
    fn catalog_id(self) -> Option<u64> {
        match self {
            Self::InstallLoader(id) | Self::ChangeVersion(id) => Some(id),
            _ => None,
        }
    }

    const MINECRAFT: Self = Self::Settings(settings::Tab::Minecraft);
    const JAVA: Self = Self::Settings(settings::Tab::Java);
    pub(super) const MODS: Self = Self::Files(Section::Mods);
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
    versions: versions::Versions,
    content: content::Content,
    downloads: downloads::Downloads,
    settings: settings::Settings,
    search: Entity<TextInput>,
    navigation: ScrollHandle,
    overview_scroll: ScrollHandle,
    back: Vec<Page>,
    forward: Vec<Page>,
    home: gpui::WindowHandle<Workspace>,
    directory: PathBuf,
    page: Page,
    running: bool,
    available: bool,
    log: LogView,
    background: Option<gpui::WindowBackgroundAppearance>,
    _refresh: Task<()>,
}

impl Workspace {
    pub(super) fn open_instance_editor(
        &mut self,
        id: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editor(id, Some(Page::MINECRAFT), cx);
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
                    if editor.page == Page::Logs && !editor.has_drafts(cx) {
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
        let title = format!("Edit Instance — {}", instance.name);
        let page = page.unwrap_or(Page::Overview);
        self.editors.insert(id.to_owned(), None);
        let options = shell::standard_settings_options(title, px(720.), px(510.), cx);
        #[rustfmt::skip]
        let pending = cx.open_window(
            options,
            move |window, app| {
                macos::configure_positioned_settings_window(window);
                app.new(|cx| {
                    let mut show_mod_issues = owner.read(cx).sheep.show_mod_issues;
                    Editor::observe_resource_columns(cx);
                    cx.observe_in(
                        &owner,
                        window,
                        move |editor: &mut Editor, owner, window, cx| {
                            let workspace = owner.read(cx);
                            editor.backend = workspace.sheep_backend().cloned();
                            let Some(current) = workspace
                                .instances
                                .iter()
                                .find(|instance| instance.id == editor.instance.id)
                            else {
                                editor.available = false;
                                if workspace.sheep_backend().is_some()
                                    && !editor.has_drafts(cx)
                                    && !editor.holds_resource_update_outcome()
                                {
                                    window.remove_window();
                                } else {
                                    cx.notify();
                                }
                                return;
                            };
                            editor.available = workspace.sheep_backend().is_some();
                            if current.name != editor.instance.name {
                                window
                                    .set_window_title(&format!("Edit Instance — {}", current.name));
                            }
                            editor.instance = current.clone();
                            editor.running = workspace.session_for(&editor.instance.id).is_some();
                            if show_mod_issues != workspace.sheep.show_mod_issues {
                                show_mod_issues = workspace.sheep.show_mod_issues;
                                if let Page::Files(section) = editor.page
                                    && section.is_mod()
                                    && !editor.content.saving
                                    && !editor.holds_resource_update_outcome()
                                {
                                    editor.load_content(section, false, cx);
                                }
                            }
                            cx.notify();
                        },
                    )
                    .detach();
                    cx.observe_release_in(&owner, window, |editor, _, window, _| {
                        if !editor.holds_resource_update_outcome() {
                            window.remove_window();
                        }
                    })
                    .detach();
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let weak = cx.weak_entity();
                    window.on_window_should_close(cx, move |window, app| {
                        weak.update(app, |editor: &mut Editor, cx| editor.try_close(window, cx))
                            .unwrap_or(true)
                    });
                    let navigation_search = cx.new(|cx| {
                        TextInput::new("", "Search Settings", cx)
                            .inline()
                            .accessible_label("Search instance settings")
                            .accessible_id("editor-settings-search")
                    });
                    cx.observe(&navigation_search, |editor: &mut Editor, _, cx| {
                        editor.navigation.scroll_to_item(0);
                        cx.notify();
                    })
                    .detach();
                    let notes = cx.new(|cx| {
                        TextInput::new("", "Add notes for this instance…", cx)
                            .visible_rows(11.)
                            .accessible_label("Instance notes")
                            .accessible_id("instance-notes-field")
                    });
                    cx.observe(&notes, |_, _, cx| cx.notify()).detach();
                    let log = LogView::new(&directory, cx);
                    let refresh = cx.spawn(async move |editor, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(350))
                                .await;
                            if editor
                                .update(cx, |editor, cx| {
                                    if editor.page == Page::Logs {
                                        editor.refresh_log(cx);
                                    } else if editor.page == Page::Files(Section::Logs) {
                                        editor.poll_archived_log(cx);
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
                        versions: versions::Versions::new(cx),
                        settings: settings::Settings::new(cx),
                        content: content::Content::new(cx),
                        downloads: downloads::Downloads::new(cx),
                        search: navigation_search,
                        navigation: ScrollHandle::new(),
                        overview_scroll: ScrollHandle::new(),
                        back: Vec::new(),
                        forward: Vec::new(),
                        home,
                        directory,
                        page,
                        running,
                        log,
                        background: None,
                        _refresh: refresh,
                    };
                    editor.reveal_page(cx);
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
    fn notification_position(&self, cx: &Context<Self>) -> super::notification::Position {
        use super::notification::{POSITION_KEY, Position};

        self.home
            .read(cx)
            .ok()
            .and_then(|workspace| workspace.launcher.as_ref())
            .and_then(|launcher| launcher.read_preferences().ok())
            .and_then(|config| crate::client::setting(&config, POSITION_KEY))
            .map_or_else(Position::default, |value| Position::from_key(&value))
    }

    fn editable(&self) -> bool {
        self.available && self.backend.is_some() && !self.running && !self.instance.locked
    }

    fn has_drafts(&self, cx: &Context<Self>) -> bool {
        self.details.dirty(cx) || self.settings.dirty(cx) || self.content.dirty(cx)
    }

    fn rediscover(&self, cx: &mut Context<Self>) {
        let home = self.home;
        cx.defer(move |cx| {
            let _ = home.update(cx, |workspace, _, cx| workspace.discover_sheep(cx));
        });
    }

    fn select(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.applying_resource_updates()
            || self.resolving_loader_conflicts()
            || self.mod_version_popup_busy()
        {
            return;
        }
        if self.page != page {
            if matches!(page, Page::Downloads | Page::ModExport) {
                self.back.retain(|p| *p != page);
            }
            self.back.push(self.page);
            self.versions.discard_catalog_pages(&self.forward);
            self.forward.clear();
        }
        self.show_page(page, cx);
    }

    fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let previous = self.page;
        let changed = previous != page;
        if changed && previous == Page::Version && !matches!(page, Page::InstallLoader(_)) {
            self.downloads.resume_after_loader = false;
        }
        if changed {
            self.close_mod_version_popup();
            self.dismiss_mod_edit_prompt();
            self.dismiss_mod_row_menu(cx);
            self.switch_catalog_page(previous, page, cx);
            self.cancel_upload_confirmation(cx);
            self.log.cancel_pending_upload();
        }
        self.page = page;
        if changed {
            self.reveal_page(cx);
        }
        match page {
            Page::Overview | Page::PackVersions => self.load_overview_pack(cx),
            Page::Notes => self.refresh_details(cx),
            Page::Version if previous.catalog_id().is_none() => self.open_version_profile(cx),
            Page::Settings(_) => {
                if changed {
                    self.reset_settings_scroll();
                }
                if !changed || !matches!(previous, Page::Settings(_)) {
                    self.load_settings(cx);
                }
            }
            Page::Files(section) => self.load_content(section, changed, cx),
            Page::Logs => {
                self.refresh_log(cx);
                if self.log.follows_saved_log() {
                    self.show_latest_log(cx);
                    self.refresh_details(cx);
                }
            }
            Page::Downloads
            | Page::ModExport
            | Page::Version
            | Page::InstallLoader(_)
            | Page::ChangeVersion(_) => {}
        }
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let loader_conflicts = self.loader_conflict_popup(window, cx);
        let mod_popup = self.mod_content_popup(window, cx);
        shell::shortcuts(
            shell::root(&self.focus).relative(),
            cx,
            if self.page == Page::Logs {
                self.log.search.clone()
            } else {
                self.search.clone()
            },
            Self::navigate_history,
        )
        .on_key_down(
            cx.listener(|editor, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && editor.dismiss_mod_row_menu(cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if editor.page == Page::Logs && key.modifiers.platform && key.key == "g" {
                    editor.find_log(key.modifiers.shift, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }),
        )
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
        .child(theme::dim_inactive_chrome(
            self.sidebar(cx),
            window,
            color("sidebar.background"),
            theme::number("sidebar.borderRadius"),
        ))
        .child(shell::page(
            theme::dim_inactive_chrome(
                self.page_bar(cx),
                window,
                color("window.settingsBackground"),
                0.,
            ),
            {
                let body = match self.page {
                    Page::Overview => self.overview(cx),
                    Page::PackVersions => self.pack_versions_page(cx),
                    Page::Notes => self.notes_panel(cx),
                    Page::Version => self.version_panel(cx),
                    Page::InstallLoader(_) | Page::ChangeVersion(_) => self.catalog_page(cx),
                    Page::Settings(tab) => self.settings_panel(tab, cx),
                    Page::Downloads => div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .px_5()
                        .pt(px(11.))
                        .pb_4()
                        .child(self.download_panel(cx)),
                    Page::ModExport => self.mod_export_page(cx),
                    Page::Files(section) => self.content_panel(
                        section,
                        f32::from(window.viewport_size().width) - 276.,
                        cx,
                    ),
                    Page::Logs => self.log_panel(window, cx),
                };
                if matches!(self.page, Page::Settings(_)) {
                    body
                } else {
                    shell::with_header_fade(body, color("window.settingsBackground"))
                }
            },
        ))
        .children(
            self.mod_row_menu(cx)
                .map(|menu| gpui::deferred(menu).with_priority(2)),
        )
        .children(self.version_notification_popup(cx).map(gpui::deferred))
        .children(self.metadata_reset_notification(cx).map(gpui::deferred))
        .children(self.empty_component_popup(cx).map(gpui::deferred))
        .children(loader_conflicts.map(gpui::deferred))
        .children(mod_popup.map(|popup| gpui::deferred(popup).with_priority(2)))
    }
}
