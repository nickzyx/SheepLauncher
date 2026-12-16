use super::{
    Dialog, TextInput, Workspace,
    creation::{CatalogState, archive_import, ftb_app},
    preferences::{shell, translate},
    theme,
};
use crate::{CloseAuxiliaryWindow, macos};
use gpui::{
    Bounds, Context, Entity, FocusHandle, Render, WeakEntity, Window, WindowBackgroundAppearance,
    WindowHandle, div, prelude::*, px, size,
};

pub(super) struct Draft {
    dialog: Dialog,
    pub(super) handle: Option<WindowHandle<CreationWindow>>,
    viewport: [f32; 2],
    pub error: Option<String>,
    pub submitting: bool,
    back: Vec<Page>,
    forward: Vec<Page>,
    navigating: bool,
}

struct Page {
    source: &'static str,
    project_id: Option<String>,
    catalog: Option<CatalogState>,
    loader: Option<crate::backend::Loader>,
}

impl Draft {
    fn page(&self, cx: &Context<Workspace>) -> Page {
        let Dialog::Add { creation, .. } = &self.dialog else {
            unreachable!()
        };
        Page {
            source: creation.source,
            project_id: creation.project.as_ref().map(|project| project.id.clone()),
            catalog: (!matches!(
                creation.source,
                "curseforge" | ftb_app::SOURCE | archive_import::SOURCE
            ))
            .then(|| creation.catalog_state(cx)),
            loader: creation.loader.clone(),
        }
    }

    pub(super) fn can_navigate(&self, forward: bool) -> bool {
        !self.submitting
            && if forward {
                !self.forward.is_empty()
            } else {
                !self.back.is_empty()
            }
    }
}

pub(super) struct CreationWindow {
    owner: WeakEntity<Workspace>,
    name: Entity<TextInput>,
    focus: FocusHandle,
    background: Option<WindowBackgroundAppearance>,
}

impl Workspace {
    pub(super) fn dismiss_creation_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() else {
            return false;
        };
        if std::mem::take(&mut creation.choosing_root) || creation.dismiss_pack_menu() {
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn record_creation_navigation(&mut self, cx: &Context<Self>) {
        if let Some(draft) = &mut self.creation_window
            && !draft.navigating
        {
            let current = draft.page(cx);
            if draft.back.last().is_some_and(|last| {
                last.source == current.source && last.project_id == current.project_id
            }) {
                draft.back.pop();
            }
            if draft.back.len() >= 24 {
                draft.back.remove(0);
            }
            draft.back.push(current);
            draft.forward.clear();
        }
    }

    pub(super) fn navigate_creation(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.creation_window else {
            return;
        };
        if self.busy || !draft.can_navigate(forward) {
            return;
        }
        let current = draft.page(cx);
        let (from, to) = if forward {
            (&mut draft.forward, &mut draft.back)
        } else {
            (&mut draft.back, &mut draft.forward)
        };
        let Some(next) = from.pop() else { return };
        to.push(current);
        draft.navigating = true;
        if let Dialog::Add { creation, .. } = &mut draft.dialog {
            creation.icon_picker = None;
            creation.choosing_group = false;
            creation.choosing_root = false;
            creation.dismiss_pack_menu();
        }
        self.restore_source(next.source, next.catalog, cx);
        if next.source == "custom" && next.loader.is_some() {
            self.set_loader(next.loader, cx);
        }
        if let Some(draft) = &mut self.creation_window {
            draft.navigating = false;
        }
        cx.notify();
    }

    pub(super) fn creation_dialog(&self) -> Option<&Dialog> {
        self.creation_window
            .as_ref()
            .map(|draft| &draft.dialog)
            .or(self.dialog.as_ref())
    }

    pub(super) fn creation_dialog_mut(&mut self) -> Option<&mut Dialog> {
        self.creation_window
            .as_mut()
            .map(|draft| &mut draft.dialog)
            .or(self.dialog.as_mut())
    }

    pub(super) fn clear_creation_error(&mut self) {
        if let Some(draft) = &mut self.creation_window {
            draft.error = None;
        } else {
            self.dialog_error = None;
        }
    }

    pub(super) fn creation_error(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.creation_window {
            draft.error = Some(error);
            draft.submitting = false;
            cx.notify();
        } else {
            self.report_error(error, cx);
        }
    }

    pub(super) fn creation_size(&self) -> [f32; 2] {
        self.creation_window
            .as_ref()
            .map_or(self.pane_size, |draft| draft.viewport)
    }

    pub(super) fn activate_creation_window(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(draft) = &self.creation_window else {
            return false;
        };
        if draft.handle.is_none_or(|handle| {
            handle
                .update(cx, |_, window, cx| {
                    cx.activate(true);
                    window.activate_window();
                })
                .is_ok()
        }) {
            return true;
        }
        self.creation_window = None;
        false
    }

    pub(super) fn present_creation_window(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        let name = dialog.input().expect("creation name").clone();
        let owner = cx.weak_entity();
        let viewport = [1040., 720.];
        let bounds = Bounds::centered(None, size(px(viewport[0]), px(viewport[1])), cx);
        self.sheep.archive_cancelled = false;
        self.creation_window = Some(Draft {
            dialog,
            viewport,
            handle: None,
            error: None,
            submitting: false,
            back: Vec::new(),
            forward: Vec::new(),
            navigating: false,
        });
        let input = name.clone();
        let pending = cx.open_window(
            shell::options(
                translate("Create Instance"),
                bounds,
                size(px(850.), px(565.)),
            ),
            move |window, app| {
                macos::configure_settings_window(window);
                app.new(|cx| CreationWindow::new(owner, input, window, cx))
            },
        );
        cx.spawn(async move |workspace, cx| {
            let result = pending.await;
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(draft) = &mut workspace.creation_window else {
                    return;
                };
                if draft.dialog.input() != Some(&name) {
                    return;
                }
                match result {
                    Ok(handle) => draft.handle = Some(handle),
                    Err(error) => {
                        workspace.creation_window = None;
                        workspace.report_error(error.to_string(), cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn cancel_creation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &self.creation_window else {
            return;
        };
        if draft.submitting && !self.cancel_archive_download() {
            self.cancel_archive_extraction(cx);
            return;
        }
        self.creation_window = None;
        window.remove_window();
        cx.notify();
    }
}

impl CreationWindow {
    fn new(
        owner: WeakEntity<Workspace>,
        name: Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        if let Some(workspace) = owner.upgrade() {
            let mut page = ("custom", false, false);
            cx.observe_in(&workspace, window, move |this, workspace, window, cx| {
                let workspace = workspace.read(cx);
                if this.current(workspace) {
                    if let Some(Dialog::Add { creation, .. }) = workspace.creation_dialog() {
                        let importing = creation.source == archive_import::SOURCE
                            && workspace
                                .creation_window
                                .as_ref()
                                .is_some_and(|draft| draft.submitting);
                        let next = (creation.source, creation.project.is_some(), importing);
                        if page != next {
                            page = next;
                            let focus = if creation.source == archive_import::SOURCE && !importing {
                                creation.archive_import.input.read(cx).focus_handle()
                            } else {
                                this.focus.clone()
                            };
                            window.focus(&focus, cx);
                        }
                    }
                    cx.notify();
                } else {
                    window.remove_window();
                }
            })
            .detach();
            cx.observe_release_in(&workspace, window, |_, _, window, _| window.remove_window())
                .detach();
        } else {
            window.remove_window();
        }
        let weak = owner.clone();
        let close_name = name.clone();
        window.on_window_should_close(cx, move |_, app| {
            weak.update(app, |workspace, cx| {
                let submitting = workspace.creation_window.as_ref().is_some_and(|draft| {
                    draft.dialog.input() == Some(&close_name) && draft.submitting
                });
                if !submitting {
                    return true;
                }
                let cancelled = workspace.cancel_archive_download();
                if cancelled {
                    cx.notify();
                } else {
                    workspace.cancel_archive_extraction(cx);
                }
                cancelled
            })
            .unwrap_or(true)
        });
        cx.on_release(|this, app| {
            let name = this.name.clone();
            let owner = this.owner.clone();
            app.defer(move |app| {
                let _ = owner.update(app, |workspace, cx| {
                    if workspace
                        .creation_window
                        .as_ref()
                        .is_some_and(|draft| draft.dialog.input() == Some(&name))
                    {
                        workspace.creation_window = None;
                        cx.notify();
                    }
                });
            });
        })
        .detach();
        let initial_focus =
            owner
                .upgrade()
                .and_then(|workspace| match workspace.read(cx).creation_dialog() {
                    Some(Dialog::Add { creation, .. })
                        if creation.source == archive_import::SOURCE =>
                    {
                        Some(creation.archive_import.input.read(cx).focus_handle())
                    }
                    _ => None,
                });
        window.focus(
            &initial_focus.unwrap_or_else(|| name.read(cx).focus_handle()),
            cx,
        );
        cx.activate(true);
        window.activate_window();
        Self {
            owner,
            name,
            focus,
            background: None,
        }
    }

    fn current(&self, workspace: &Workspace) -> bool {
        workspace
            .creation_window
            .as_ref()
            .is_some_and(|draft| draft.dialog.input() == Some(&self.name))
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.owner.update(cx, |workspace, cx| {
            if self.current(workspace) {
                workspace.cancel_creation(window, cx);
            }
        });
    }
}

impl Render for CreationWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let viewport = window.viewport_size();
        let content = self
            .owner
            .update(cx, |workspace, cx| {
                if !self.current(workspace) {
                    return div().into_any_element();
                }
                if let Some(draft) = &mut workspace.creation_window {
                    draft.viewport = [viewport.width.into(), viewport.height.into()];
                }
                if let Some(prompt) = workspace.packwiz_warning(true, cx) {
                    prompt.into_any_element()
                } else {
                    workspace.creation_body(cx).into_any_element()
                }
            })
            .ok();
        shell::root(&self.focus)
            .on_action(cx.listener(|this, _: &super::CloseTab, window, cx| this.close(window, cx)))
            .on_action(
                cx.listener(|this, _: &CloseAuxiliaryWindow, window, cx| this.close(window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let _ = this.owner.update(cx, |workspace, cx| {
                    if !this.current(workspace) || workspace.sheep.packwiz_prompt.is_some() {
                        return;
                    }
                    let key = event.keystroke.key.as_str();
                    if event.keystroke.modifiers.platform && matches!(key, "[" | "]") {
                        workspace.navigate_creation(key == "]", cx);
                    } else if !(key == "escape"
                        && (workspace.finish_creation_icon(false, cx)
                            || workspace.dismiss_creation_menu(cx))
                        || workspace.creation_key(event, window, cx))
                    {
                        match key {
                            "escape" => workspace.cancel_creation(window, cx),
                            "enter" if workspace.pack_search_enter(window, cx) => {}
                            "enter" if !event.is_held && !workspace.busy => {
                                workspace.submit_creation(cx)
                            }
                            _ => return,
                        }
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                });
            }))
            .children(content)
    }
}
