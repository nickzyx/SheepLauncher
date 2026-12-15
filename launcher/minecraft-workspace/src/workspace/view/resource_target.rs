use gpui::{Context, Div, Role, Toggled, div, prelude::*, px};

use super::{Button, Dialog, Workspace, color, control, form};
use crate::workspace::resource_target::{ResourceTarget, target_status};

impl Workspace {
    pub(super) fn resource_target_body(&self, dialog: &ResourceTarget, cx: &Context<Self>) -> Div {
        if dialog.installed {
            return form().child(target_status("Resource imported."));
        }
        let target = match &dialog.result {
            None => return form().child(target_status("Identifying resource…")),
            Some(Err(error)) => return form().child(target_status(error.clone())),
            Some(Ok(target)) => target,
        };
        let list = dialog.visible(cx);
        let selected = dialog.chosen(cx);
        let ready = !self.busy;
        let file = format!("{} · {}", target.resource_type, target.name);
        form()
            .child(
                div()
                    .id("resource-target-file")
                    .accessibility_id("resource-target-file")
                    .role(Role::Label)
                    .aria_label(file.clone())
                    .child(file),
            )
            .child(dialog.query.clone())
            .when(
                target.instances.iter().any(|instance| !instance.compatible),
                |body| {
                    body.child(
                        Button::new(
                            control("resource-target-show-all", "Show All Instances", ready)
                                .visual()
                                .role(Role::CheckBox)
                                .aria_toggled(if dialog.show_all {
                                    Toggled::True
                                } else {
                                    Toggled::False
                                })
                                .when(dialog.show_all, |control| {
                                    control.bg(color("window.selection"))
                                }),
                            ready,
                        )
                        .on_workspace_action(cx, |this, _, cx| {
                            if let Some(Dialog::ResourceTarget(dialog)) = &mut this.dialog {
                                dialog.show_all = !dialog.show_all;
                                dialog.selected = None;
                                cx.notify();
                            }
                        }),
                    )
                },
            )
            .when(!list.is_empty() && selected.is_none(), |body| {
                body.child(target_status("No available instances for this resource."))
            })
            .when(list.is_empty(), |body| {
                body.child(target_status("No matching instances."))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(list.into_iter().map(|(index, instance)| {
                        let id = format!("resource-target-instance-{index}");
                        let chosen = selected == Some(index);
                        let available = ready && instance.available;
                        let label = format!("{} · {}", instance.name, instance.game_version);
                        let element = div()
                            .id(id.clone())
                            .accessibility_id(id)
                            .role(Role::RadioButton)
                            .aria_label(label.clone())
                            .aria_toggled(if chosen {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .when(!available, |row| {
                                row.a11y_synthetic_children(|tree| {
                                    tree.parent_node().set_disabled()
                                })
                            })
                            .rounded_md()
                            .px_3()
                            .py_1()
                            .bg(if chosen {
                                color("window.selection")
                            } else {
                                color("window.control")
                            })
                            .when(!available, |row| {
                                row.opacity(crate::workspace::theme::DISABLED_OPACITY)
                            })
                            .when(available, |row| {
                                row.hover(|row| row.bg(color("window.hover")))
                            })
                            .min_h(px(28.0))
                            .child(label);
                        Button::new(element, available).on_workspace_action(
                            cx,
                            move |this, _, cx| {
                                if let Some(Dialog::ResourceTarget(dialog)) = &mut this.dialog {
                                    dialog.selected = Some(index);
                                    cx.notify();
                                }
                            },
                        )
                    })),
            )
    }
}
