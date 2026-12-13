use gpui::{
    Context, Div, KeyDownEvent, Role, SharedString, Stateful, Toggled, Window, div, prelude::*, px,
};

use super::{color, field, form, glyph, library_icon, section_title, workspace_action};
use crate::workspace::{
    Dialog, GroupChoice, Workspace,
    copy::{CONTENT, CopyDialog, CopyMode},
};

const MODES: [(CopyMode, &str, &str); 4] = [
    (CopyMode::Files, "copy-files", "Copy files"),
    (CopyMode::Clone, "copy-clone", "Clone instead of copying"),
    (
        CopyMode::SymbolicLinks,
        "copy-symbolic-links",
        "Use symbolic links",
    ),
    (CopyMode::HardLinks, "copy-hard-links", "Use hard links"),
];

impl Workspace {
    pub(in crate::workspace) fn copy_body(&self, copy: &CopyDialog, cx: &Context<Self>) -> Div {
        let enabled = !self.busy;
        let all = copy.all_contents();
        let group: SharedString = match &copy.group {
            GroupChoice::Ungrouped => "Ungrouped".into(),
            GroupChoice::Existing(name) => name.clone().into(),
            GroupChoice::New => "New Group…".into(),
        };
        let icon = copy.icon.as_ref().unwrap_or(&copy.source.icon_key);
        let group_trigger = copy_disclosure(
            "copy-group",
            "Group",
            group.clone(),
            copy.choosing_group,
            enabled,
            cx,
            div().min_w_0().truncate().child(group),
            |copy| copy.choosing_group = !copy.choosing_group,
        );
        let icon_trigger = copy_disclosure(
            "copy-icon",
            "Icon",
            "Choose an instance icon".into(),
            copy.choosing_icon,
            enabled,
            cx,
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(
                    library_icon(self.launcher.as_ref(), icon)
                        .size(px(17.))
                        .flex_none(),
                )
                .child(div().truncate().child("Change Icon")),
            |copy| copy.choosing_icon = !copy.choosing_icon,
        );
        form()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(field("Group", group_trigger))
                    .child(field("Icon", icon_trigger)),
            )
            .when(copy.choosing_group, |form| {
                form.child(self.copy_group_choices(copy, cx))
            })
            .when(copy.group == GroupChoice::New, |form| {
                form.child(field("Group name", copy.new_group.clone()))
            })
            .when(copy.choosing_icon, |form| {
                form.child(
                    self.icon_strip(icon, enabled, &copy.icon_scroll, cx, |this, icon, cx| {
                        this.update_copy(cx, |copy| copy.icon = Some(icon.to_owned()));
                    })
                    .on_key_down(|event, _, cx| {
                        if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                        }
                    }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(section_title("Contents"))
                            .child(copy_option(
                                "copy-select-all",
                                "Select all".into(),
                                all,
                                false,
                                enabled,
                                cx,
                                move |this, _, cx| {
                                    this.update_copy(cx, |copy| copy.content.fill(!all))
                                },
                            )),
                    )
                    .children(CONTENT.chunks_exact(2).enumerate().map(|(row, pair)| {
                        let options = pair.iter().enumerate().map(|(column, &(key, label))| {
                            let index = row * 2 + column;
                            copy_option(
                                format!("copy-content/{key}"),
                                label.into(),
                                copy.content[index],
                                false,
                                enabled,
                                cx,
                                move |this, _, cx| {
                                    this.update_copy(cx, |copy| {
                                        copy.content[index] = !copy.content[index]
                                    });
                                },
                            )
                            .flex_1()
                            .min_w_0()
                        });
                        div().flex().gap_2().children(options)
                    })),
            )
            .child(copy_method(copy, enabled, cx))
    }

    fn copy_group_choices(&self, copy: &CopyDialog, cx: &Context<Self>) -> Stateful<Div> {
        let choices = std::iter::once((GroupChoice::Ungrouped, "Ungrouped".into()))
            .chain(
                self.groups
                    .keys()
                    .map(|name| (GroupChoice::Existing(name.clone()), name.clone().into())),
            )
            .chain(std::iter::once((GroupChoice::New, "New Group…".into())));
        let rows = choices.map(|(choice, label)| {
            let id = match &choice {
                GroupChoice::Ungrouped => "copy-ungrouped".into(),
                GroupChoice::Existing(name) => format!("copy-group/{name}"),
                GroupChoice::New => "copy-new-group".into(),
            };
            copy_option(
                id,
                label,
                copy.group == choice,
                true,
                !self.busy,
                cx,
                move |this, window, cx| {
                    this.update_copy(cx, |copy| {
                        copy.group = choice.clone();
                        copy.choosing_group = false;
                    });
                    if let Some(Dialog::Copy(copy)) = &this.dialog {
                        let input = if choice == GroupChoice::New {
                            &copy.new_group
                        } else {
                            &copy.name
                        };
                        window.focus(&input.read(cx).focus_handle(), cx);
                    }
                },
            )
        });
        div()
            .id("copy-group-choices")
            .role(Role::RadioGroup)
            .aria_label("Destination group")
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .max_h(px(124.))
            .overflow_y_scroll()
            .rounded(px(6.))
            .border_1()
            .border_color(color("window.border"))
            .children(rows)
    }

    fn update_copy(&mut self, cx: &mut Context<Self>, update: impl FnOnce(&mut CopyDialog)) {
        if !self.busy
            && let Some(Dialog::Copy(copy)) = &mut self.dialog
        {
            update(copy);
            self.dialog_error = None;
            cx.notify();
        }
    }
}

fn copy_method(copy: &CopyDialog, enabled: bool, cx: &Context<Workspace>) -> Div {
    let mode_rows = MODES.chunks_exact(2).map(|pair| {
        let options = pair.iter().map(|&(mode, id, label)| {
            copy_option(
                id,
                label.into(),
                copy.mode == mode,
                true,
                enabled && mode.supported(&copy.source),
                cx,
                move |this, _, cx| this.update_copy(cx, |copy| copy.mode = mode),
            )
            .flex_1()
            .min_w_0()
        });
        div().flex().gap_2().children(options)
    });
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(section_title("Copy method"))
        .child(
            div()
                .id("copy-method")
                .role(Role::RadioGroup)
                .aria_label("Copy method")
                .flex()
                .flex_col()
                .gap_1()
                .children(mode_rows),
        )
        .when(!copy.source.can_clone || !copy.source.can_link, |group| {
            let unavailable = match (copy.source.can_clone, copy.source.can_link) {
                (false, false) => "Reflinks and links are unavailable",
                (false, true) => "Reflinks are unavailable",
                _ => "Symbolic and hard links are unavailable",
            };
            let message = if copy.source.file_system.is_empty() {
                format!("{unavailable} for this instance.")
            } else {
                format!("{unavailable} on {}.", copy.source.file_system)
            };
            group.child(copy_caption(message))
        })
        .when(
            copy.source.can_link && !copy.source.can_hard_link,
            |group| group.child(copy_caption("Hard links require the same volume.")),
        )
        .when(copy.mode == CopyMode::Clone, |group| {
            group.child(copy_caption(
                "Cloned files share disk space until they change.",
            ))
        })
        .when(copy.mode.uses_links(), |group| {
            let shares_saves = copy.including_saves() && !copy.protected_saves();
            let warning = if shares_saves {
                copy_caption(
                    "Changes to linked files, including world saves, can affect both instances.",
                )
                .text_color(color("window.danger"))
            } else {
                copy_caption("Changes to linked files can affect both instances.")
            };
            group.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .mt_1()
                    .child(copy_option(
                        "copy-protect-saves",
                        "Don't link saves".into(),
                        copy.protected_saves(),
                        false,
                        enabled && copy.including_saves(),
                        cx,
                        |this, _, cx| {
                            this.update_copy(cx, |copy| copy.protect_saves = !copy.protect_saves)
                        },
                    ))
                    .child(copy_option(
                        "copy-recursive",
                        "Link files recursively".into(),
                        copy.recursive || copy.requires_recursion(),
                        false,
                        enabled && !copy.requires_recursion(),
                        cx,
                        |this, _, cx| this.update_copy(cx, |copy| copy.recursive = !copy.recursive),
                    ))
                    .child(warning),
            )
        })
}

fn copy_caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(color("window.mutedText"))
        .child(text.into())
}

fn copy_disclosure(
    id: &'static str,
    label: &'static str,
    description: SharedString,
    expanded: bool,
    enabled: bool,
    cx: &Context<Workspace>,
    content: Div,
    update: fn(&mut CopyDialog),
) -> Stateful<Div> {
    copy_action(
        div()
            .id(id)
            .accessibility_id(id)
            .role(Role::Button)
            .aria_label(label)
            .aria_description(description)
            .aria_expanded(expanded)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded(px(5.))
            .border_1()
            .border_color(color("window.border"))
            .bg(color("controls.field"))
            .child(content)
            .child(
                glyph("chevron-down", color("controls.subdued").into())
                    .size(px(12.))
                    .flex_none(),
            ),
        enabled,
        cx,
        move |this, _, cx| this.update_copy(cx, update),
    )
}

fn copy_option(
    id: impl Into<SharedString>,
    label: SharedString,
    checked: bool,
    radio: bool,
    enabled: bool,
    cx: &Context<Workspace>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let mark = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(14.))
        .flex_none()
        .border_1()
        .border_color(color(if checked {
            "window.accent"
        } else {
            "window.border"
        }))
        .map(|mark| {
            if radio {
                mark.rounded_full()
            } else {
                mark.rounded(px(3.))
            }
        })
        .bg(color(if checked && !radio {
            "window.accent"
        } else {
            "window.surface"
        }))
        .when(checked && radio, |mark| {
            mark.child(div().size(px(6.)).rounded_full().bg(color("window.accent")))
        })
        .when(checked && !radio, |mark| {
            mark.child(glyph("check", color("window.surface").into()).size(px(11.)))
        });
    copy_action(
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(if radio {
                Role::RadioButton
            } else {
                Role::CheckBox
            })
            .aria_label(label.clone())
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .min_h(px(23.))
            .px_1()
            .py(px(1.))
            .rounded(px(5.))
            .border_1()
            .border_color(gpui::transparent_black())
            .child(mark)
            .child(div().min_w_0().child(label)),
        enabled,
        cx,
        activate,
    )
}

fn copy_action(
    element: Stateful<Div>,
    enabled: bool,
    cx: &Context<Workspace>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
) -> Stateful<Div> {
    if !enabled {
        return element.opacity(0.52);
    }
    let keyboard = activate.clone();
    workspace_action(
        element
            .cursor_pointer()
            .hover(|row| row.bg(color("window.hover")))
            .focus_visible(|row| row.border_color(color("window.accent")))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "space" | "enter")
                    && !event.keystroke.modifiers.modified()
                {
                    if !event.is_held {
                        keyboard(this, window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })),
        activate,
        cx,
    )
}
