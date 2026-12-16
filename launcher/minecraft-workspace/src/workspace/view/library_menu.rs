use std::{cell::Cell, rc::Rc};

use gpui::{
    AccessibleAction, AnyElement, Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent,
    Pixels, Point, Role, Stateful, Window, anchored, deferred, div, prelude::*, px,
};

use super::{Tab, Workspace, color, glyph, theme, workspace_action};
use crate::workspace::preferences::translate;

const MENU_WIDTH: f32 = 216.;
const MENU_ITEM_HEIGHT: f32 = 30.;

pub(crate) struct LibraryMenu {
    pane: u64,
    position: Point<Pixels>,
    previous_focus: FocusHandle,
    options: Vec<FocusHandle>,
}

impl Workspace {
    fn clear_metadata(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        self.busy = true;
        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("metadata.clear", serde_json::json!({}))
                .await;
            let _ = workspace.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    this.report_error(error, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn undo_trash(&mut self, cx: &mut Context<Self>) {
        if self.sheep.can_undo_trash {
            self.mutate_sheep("instances.undoTrash", serde_json::json!({}), false, cx);
        }
    }

    pub(super) fn can_open_library_menu(&self) -> bool {
        self.sheep_backend().is_some()
            && !self.busy
            && self.game_only.is_none()
            && self.tab_drag.is_none()
            && !self.game_overlay_open()
    }

    pub(super) fn library_menu_target(
        &self,
        pane: u64,
        target: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let anchor = bounds.clone();
        let target = target
            .on_children_prepainted(move |children, _, _| anchor.set(children[0]))
            .id(("library-menu-target", pane))
            .accessibility_id(format!("pane/{pane}/library"))
            .role(Role::Group)
            .aria_label(translate("Installed instances"))
            .aria_expanded(
                self.library_menu
                    .as_ref()
                    .is_some_and(|menu| menu.pane == pane),
            )
            .when(self.can_drop_pack(), |target| {
                target
                    .drag_over(|style, _: &gpui::ExternalPaths, _, _| {
                        style.bg(color("window.hover"))
                    })
                    .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                        this.drop_pack(paths, cx);
                    }))
            });
        if !self.can_open_library_menu() {
            return target;
        }
        let description = if self.can_drop_pack() {
            "Drop a modpack archive or URL. Show library actions."
        } else {
            "Show library actions"
        };
        let mouse_bounds = bounds.clone();
        let keyboard_bounds = bounds.clone();
        let mut target = target
            .aria_description(translate(description))
            .focusable()
            .tab_stop(true)
            .aria_keyshortcuts("Shift+F10")
            .focus_visible(|style| style.bg(color("window.hover")))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.is_right_click() {
                    this.show_library_menu(
                        pane,
                        mouse_bounds.get(),
                        Some(event.position()),
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if !event.is_held
                    && key.key == "f10"
                    && key.modifiers.shift
                    && !key.modifiers.control
                    && !key.modifiers.alt
                    && !key.modifiers.platform
                {
                    this.show_library_menu(pane, keyboard_bounds.get(), None, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }));
        for action in [AccessibleAction::ShowContextMenu, AccessibleAction::Click] {
            let workspace = cx.weak_entity();
            let anchor = bounds.clone();
            target = target.on_a11y_action(action, move |_, window, cx| {
                let _ = workspace.update(cx, |this, cx| {
                    this.show_library_menu(pane, anchor.get(), None, window, cx);
                });
            });
        }
        target
    }

    fn show_library_menu(
        &mut self,
        pane: u64,
        bounds: Bounds<Pixels>,
        pointer: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_open_library_menu() || self.library_menu.is_some() {
            return;
        }
        self.select_tab(Tab::Library(pane), cx);
        let at = pointer.unwrap_or_else(|| bounds.origin + gpui::point(px(8.), px(32.)));
        let count = 3 + usize::from(self.sheep.can_undo_trash);
        let height = MENU_ITEM_HEIGHT * count as f32 + 10.;
        let position = gpui::point(
            at.x.min((bounds.right() - px(MENU_WIDTH)).max(bounds.origin.x)),
            at.y.min((bounds.bottom() - px(height)).max(bounds.origin.y)),
        );
        let menu = LibraryMenu {
            pane,
            position,
            previous_focus: window.focused(cx).unwrap_or_else(|| self.focus.clone()),
            options: (0..count).map(|_| cx.focus_handle()).collect(),
        };
        window.focus(&menu.options[0], cx);
        self.library_menu = Some(menu);
        cx.notify();
    }

    pub(super) fn dismiss_unavailable_library_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.library_menu.as_ref().is_some_and(|menu| {
            !self.can_open_library_menu()
                || (menu.options.len() == 4) != self.sheep.can_undo_trash
                || self.tabs.selected() != &Tab::Library(menu.pane)
        }) {
            self.dismiss_library_menu(window, cx);
        }
    }

    fn dismiss_library_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.library_menu.take() {
            if menu.options.iter().any(|option| option.is_focused(window)) {
                window.focus(&menu.previous_focus, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn library_context_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.library_menu.as_ref()?;
        let id = format!("pane/{}/library-menu", menu.pane);
        let popup = div()
            .id(("library-menu", menu.pane))
            .accessibility_id(id.clone())
            .role(Role::Menu)
            .aria_label(translate("Library actions"))
            .w(px(MENU_WIDTH))
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(8.))
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.surface"))
            .when(theme::shadows(), |popup| popup.shadow_lg())
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.dismiss_library_menu(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let Some(menu) = this.library_menu.as_ref() else {
                    return;
                };
                match event.keystroke.key.as_str() {
                    "escape" => this.dismiss_library_menu(window, cx),
                    "up" | "down" | "tab" => {
                        let current = menu
                            .options
                            .iter()
                            .position(|item| item.is_focused(window))
                            .unwrap_or(0);
                        let backwards = event.keystroke.key == "up"
                            || (event.keystroke.key == "tab" && event.keystroke.modifiers.shift);
                        let count = menu.options.len();
                        let next = (current + if backwards { count - 1 } else { 1 }) % count;
                        window.focus(&menu.options[next], cx);
                    }
                    "home" => window.focus(&menu.options[0], cx),
                    "end" => window.focus(&menu.options[menu.options.len() - 1], cx),
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .children(
                [
                    (
                        "new-instance",
                        "New Instance",
                        Workspace::open_add as fn(&mut Workspace, &mut Context<Workspace>),
                    ),
                    ("new-group", "New Group", Workspace::open_create_group),
                    (
                        "clear-metadata",
                        "Clear Metadata Cache",
                        Workspace::clear_metadata,
                    ),
                    (
                        "undo-instance-trash",
                        "Undo Move to Trash",
                        Workspace::undo_trash,
                    ),
                ]
                .into_iter()
                .zip(&menu.options)
                .map(|((key, title, run), focus)| {
                    let label = translate(title);
                    workspace_action(
                        div()
                            .id(key)
                            .accessibility_id(format!("{id}/{key}"))
                            .role(Role::MenuItem)
                            .aria_label(label.clone())
                            .track_focus(focus)
                            .flex()
                            .items_center()
                            .gap_2()
                            .h(px(MENU_ITEM_HEIGHT))
                            .px_2()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|row| row.bg(color("window.hover")))
                            .focus_visible(|row| row.bg(color("window.selection")))
                            .child(
                                glyph(
                                    match key {
                                        "clear-metadata" => "refresh",
                                        "undo-instance-trash" => "chevron-left",
                                        _ => "new-tab",
                                    },
                                    color("window.text").into(),
                                )
                                .size(px(14.)),
                            )
                            .child(label),
                        move |this, window, cx| {
                            this.dismiss_library_menu(window, cx);
                            if this.can_open_library_menu() {
                                run(this, cx);
                            }
                        },
                        cx,
                    )
                }),
            );
        Some(
            div()
                .absolute()
                .child(
                    deferred(
                        anchored()
                            .position(menu.position)
                            .snap_to_window_with_margin(px(4.))
                            .child(popup),
                    )
                    .with_priority(2),
                )
                .into_any_element(),
        )
    }
}
