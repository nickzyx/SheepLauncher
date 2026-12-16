use gpui::{
    AnyElement, Context, Div, FontWeight, KeyDownEvent, Role, SharedString, Subscription, Window,
    div, prelude::*, px,
};

use super::super::{Dialog, GroupChoice, Workspace};
use super::{color, create::CreateForm, palette_action, palette_field, palette_row};
use crate::workspace::view::{disabled_control, permanent_delete_action};

#[derive(Default)]
pub(super) struct PaletteForm {
    pub(super) create: CreateForm,
    pub(super) _observe_input: Option<Subscription>,
}

impl Workspace {
    pub(super) fn palette_form_title(&self) -> &'static str {
        match &self.dialog {
            Some(Dialog::Add { .. }) => "New Instance",
            Some(Dialog::RenameTab { .. }) => "Rename Tab",
            Some(Dialog::Rename { .. }) => "Rename Instance",
            Some(Dialog::Copy(_)) => "Copy Instance",
            Some(Dialog::Shortcut(_)) => "Create Shortcut",
            Some(Dialog::Remove {
                permanent_token: Some(_),
                ..
            }) => "Permanently Delete Instance",
            Some(Dialog::Remove { .. }) => "Delete Instance",
            Some(Dialog::Edit { .. }) => "Java Memory",
            Some(Dialog::CreateGroup { .. }) => "Create Group",
            Some(Dialog::RenameGroup { .. }) => "Rename Group",
            Some(Dialog::RemoveGroup { .. }) => "Delete Group",
            Some(Dialog::ChangeGroup {
                choice: GroupChoice::Ungrouped,
                ..
            }) => "Remove Instance from Group",
            Some(Dialog::ChangeGroup { .. }) => "Move Instance to Group",
            _ => "Commands",
        }
    }

    pub(super) fn palette_form(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let Some(palette) = self.palette.as_ref() else {
            return div().into_any_element();
        };
        let title = self.palette_form_title();
        let (input, body, action, danger) = match &self.dialog {
            Some(Dialog::Add { .. }) => return self.palette_create(cx),
            Some(Dialog::Rename { value, .. }) => (Some(value), None, title, false),
            Some(Dialog::Copy(copy)) => (
                Some(&copy.name),
                Some(self.copy_body(copy, cx)),
                "Copy Instance",
                false,
            ),
            Some(Dialog::Shortcut(shortcut)) => (
                shortcut.created.is_none().then_some(&shortcut.name),
                Some(self.shortcut_body(shortcut, cx)),
                if shortcut.created.is_some() { "Done" } else { "Create Shortcut" },
                false,
            ),
            Some(Dialog::Edit { minimum, maximum, override_memory, .. }) => (
                None,
                Some(div().flex().flex_col().gap_2()
                    .child(palette_action(
                        palette_row("palette-memory-override", *override_memory)
                            .role(Role::Button)
                            .aria_selected(*override_memory)
                            .child("Override Java memory")
                            .child(if *override_memory { "On" } else { "Off" }),
                        |this, window, cx| {
                            if let Some(Dialog::Edit { minimum, override_memory, .. }) = &mut this.dialog {
                                *override_memory = !*override_memory;
                                if *override_memory {
                                    window.focus(&minimum.read(cx).focus_handle(), cx);
                                } else if let Some(palette) = &this.palette {
                                    window.focus(&palette.editor_focus, cx);
                                }
                                cx.notify();
                            }
                        },
                        cx,
                    ))
                    .when(*override_memory, |form| form
                        .child(div().child("Minimum memory (MiB)").child(minimum.clone()))
                        .child(div().child("Maximum memory (MiB)").child(maximum.clone())))),
                "Save Memory",
                false,
            ),
            Some(
                Dialog::RenameTab { name, .. }
                | Dialog::CreateGroup { name }
                | Dialog::RenameGroup { name, .. },
            ) => (Some(name), None, title, false),
            Some(Dialog::Remove { name, permanent_token: Some(_), .. }) => (
                None,
                Some(div().child(Self::deletion_failure_notice(name))),
                "Permanently Delete",
                true,
            ),
            Some(Dialog::Remove { name, .. }) => (
                None,
                Some(div().child(format!(
                    "Move “{name}” and its worlds, mods, and settings to the Trash?"
                ))),
                "Move to Trash",
                true,
            ),
            Some(Dialog::RemoveGroup { name }) => (
                None,
                Some(div().flex().flex_col().gap_1()
                    .child(format!("Delete the group “{name}”?"))
                    .child(div().text_color(color("commandPalette.mutedText")).child(
                        "Its instances will move to Ungrouped and keep their worlds, mods, and settings.",
                    ))),
                title,
                true,
            ),
            Some(Dialog::ChangeGroup {
                id, choice, name, ..
            }) => {
                let instance = self.instances.iter().find(|instance| &instance.id == id);
                let target = instance.map_or(id, |instance| &instance.name);
                let (input, description, action) = match choice {
                    GroupChoice::New => (
                        Some(name),
                        format!("Move “{target}” into the new group."),
                        "Create Group and Move",
                    ),
                    GroupChoice::Existing(group) => (
                        None,
                        format!("Move “{target}” to “{group}”."),
                        "Move Instance",
                    ),
                    GroupChoice::Ungrouped => (
                        None,
                        format!("Move “{target}” to Ungrouped."),
                        "Remove from Group",
                    ),
                };
                (input, Some(div().child(description)), action, false)
            }
            _ => return div().into_any_element(),
        };
        let accessible_dialog = match &self.dialog {
            Some(Dialog::Shortcut(_)) => Some(("shortcut-dialog", title.to_owned())),
            Some(Dialog::Remove {
                name,
                permanent_token,
                ..
            }) => Some((
                if permanent_token.is_some() {
                    "delete-fallback-dialog"
                } else {
                    "delete-instance-dialog"
                },
                format!("{title}: {name}"),
            )),
            _ => None,
        };
        div()
            .id("palette-form")
            .accessibility_id("palette-form")
            .role(Role::Group)
            .when_some(accessible_dialog, |form, (id, label)| {
                form.accessibility_id(id)
                    .role(Role::Dialog)
                    .aria_label(label)
                    .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
            })
            .track_focus(&palette.editor_focus)
            .flex()
            .flex_col()
            .pt(px(4.))
            .child(self.palette_form_header(
                title,
                div().flex_1().min_w_0().children(input.cloned()),
                cx,
            ))
            .when_some(body, |form, body| {
                let body = palette_form_body().child(body);
                if matches!(self.dialog, Some(Dialog::Copy(_) | Dialog::Shortcut(_))) {
                    form.child(
                        div()
                            .id(if matches!(self.dialog, Some(Dialog::Copy(_))) {
                                "palette-copy-body"
                            } else {
                                "palette-shortcut-body"
                            })
                            .max_h((window.viewport_size().height - px(174.)).max(px(40.)))
                            .overflow_y_scroll()
                            .child(body),
                    )
                } else {
                    form.child(body)
                }
            })
            .child(self.palette_form_footer(
                action,
                match &self.dialog {
                    Some(Dialog::Copy(copy)) => copy.ready(cx),
                    Some(Dialog::Shortcut(shortcut)) => {
                        shortcut.created.is_some() || shortcut.ready(cx)
                    }
                    _ => true,
                },
                danger,
                cx,
            ))
            .into_any_element()
    }

    pub(super) fn palette_form_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        let confirmation_key = matches!(key, "escape" | "enter");
        if self.busy
            && key == "escape"
            && !event.is_held
            && self.palette_archive_import()
            && (self.sheep.archive_download.is_some() || self.archive_can_cancel_extraction())
        {
            self.palette_back(window, cx);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.busy || event.is_held && confirmation_key {
            if confirmation_key {
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        let handled_by_create = matches!(self.dialog, Some(Dialog::Add { .. }))
            && self.palette_create_key(event, window, cx);
        if !handled_by_create {
            match key {
                "escape" => self.palette_back(window, cx),
                "enter"
                    if matches!(
                        self.dialog,
                        Some(Dialog::Remove {
                            permanent_token: Some(_),
                            ..
                        })
                    ) => {}
                "enter" if !stroke.modifiers.modified() => self.submit_dialog(cx),
                _ => return,
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn palette_form_header(
        &self,
        chip: &'static str,
        content: impl IntoElement,
        cx: &Context<Self>,
    ) -> Div {
        palette_field()
            .gap(px(7.))
            .pl(px(4.))
            .pr(px(8.))
            .child(self.palette_back_chip(chip, cx))
            .child(content)
    }

    pub(super) fn palette_form_footer(
        &self,
        label: &'static str,
        enabled: bool,
        danger: bool,
        cx: &Context<Self>,
    ) -> Div {
        let enabled = enabled && !self.busy;
        let label: SharedString = match &self.dialog {
            Some(Dialog::RenameTab { name, .. }) => {
                let title = name.read(cx).value().trim();
                if title.is_empty() {
                    "Restore Default Title".into()
                } else {
                    format!("Rename to “{title}”").into()
                }
            }
            _ => label.into(),
        };
        let secondary_selected = self
            .palette
            .as_ref()
            .and_then(|palette| palette.form.as_ref())
            .is_some_and(|form| form.create.has_selection());
        let (action_id, error_id) = match &self.dialog {
            Some(Dialog::Shortcut(shortcut)) => (
                if shortcut.created.is_some() {
                    "shortcut-close"
                } else {
                    "shortcut-submit"
                },
                "shortcut-error",
            ),
            Some(Dialog::Remove {
                permanent_token: Some(_),
                ..
            }) => ("delete-fallback-confirm", "delete-fallback-error"),
            Some(Dialog::Remove { .. }) => ("delete-instance-confirm", "palette-form-error"),
            Some(Dialog::Add { .. }) if self.palette_archive_import() => {
                ("creation-import-submit", "creation-error")
            }
            Some(Dialog::Add { .. }) => ("palette-form-submit", "creation-error"),
            _ => ("palette-form-submit", "palette-form-error"),
        };
        let fallback = action_id == "delete-fallback-confirm";
        let action = palette_row(action_id, enabled && !secondary_selected && !fallback)
            .accessibility_id(action_id)
            .role(Role::Button)
            .aria_label(label.clone())
            .font_weight(FontWeight::MEDIUM)
            .when(danger && enabled, |row| {
                crate::workspace::theme::ButtonStyle::Danger.interactive(
                    row.bg(color("controls.dangerButton"))
                        .text_color(color("commandPalette.danger")),
                )
            })
            .when(!enabled, |row| {
                row.bg(color("commandPalette.input"))
                    .text_color(color("commandPalette.mutedText"))
            })
            .child(div().min_w_0().truncate().child(if self.busy {
                "Working…".into()
            } else {
                label
            }))
            .when(!fallback, |row| {
                row.child(div().flex_none().opacity(0.8).child(if secondary_selected {
                    "⌘↩"
                } else {
                    "↩"
                }))
            });
        let action = if enabled && fallback {
            permanent_delete_action(action, cx)
        } else if enabled {
            palette_action(action, |this, _, cx| this.submit_dialog(cx), cx)
        } else {
            disabled_control(action)
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .mx(px(4.))
            .mt(px(5.))
            .pb(px(4.))
            .when_some(self.dialog_error.as_ref(), |footer, error| {
                footer.child(
                    div()
                        .id(error_id)
                        .accessibility_id(error_id)
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .a11y_synthetic_children(|tree| {
                            tree.parent_node().set_live(accesskit::Live::Assertive)
                        })
                        .px(px(10.))
                        .text_color(color("commandPalette.danger"))
                        .child(error.clone()),
                )
            })
            .child(action)
    }
}

pub(super) fn palette_form_body() -> Div {
    div().px(px(14.)).py(px(10.)).flex().flex_col().gap_2()
}
