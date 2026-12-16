use super::*;
use crate::workspace::{instance_icons::IconDialog, preferences::translate};

impl Workspace {
    pub(super) fn custom_instance_icons(&self, picker: &IconDialog, cx: &Context<Self>) -> Div {
        let enabled = !self.busy && !picker.loading && self.sheep_backend().is_some();
        let has_selection = picker.highlighted.is_some();
        let can_use = enabled
            && has_selection
            && !picker.instance.locked
            && self.session_for(&picker.instance.id).is_none();
        let status = if picker.loading {
            Some("Loading custom icons…")
        } else {
            picker.status
        };
        form()
            .child(section_title("Custom icons"))
            .when_some(status, |body, status| {
                let label = translate(status);
                body.child(
                    div()
                        .id("instance-icon-status")
                        .accessibility_id("instance-icon-status")
                        .role(Role::Status)
                        .aria_label(label.clone())
                        .a11y_synthetic_children(|tree| {
                            tree.parent_node().set_live(accesskit::Live::Polite)
                        })
                        .text_sm()
                        .child(label),
                )
            })
            .when(!picker.custom.is_empty(), |body| {
                body.child(
                    div()
                        .id("instance-icon-custom-list")
                        .accessibility_id("instance-icon-custom-list")
                        .role(Role::RadioGroup)
                        .aria_label(translate("Installed custom icons"))
                        .max_h(px(110.))
                        .overflow_y_scroll()
                        .track_scroll(&picker.custom_scroll)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(picker.custom.iter().enumerate().map(|(index, icon)| {
                            let id = format!("instance-icon-custom/{index}");
                            let key = icon.key.clone();
                            let checked = picker.highlighted.as_ref() == Some(&key);
                            copy::copy_action(
                                div()
                                    .id(id.clone())
                                    .accessibility_id(id)
                                    .role(Role::RadioButton)
                                    .aria_label(key.clone())
                                    .aria_toggled(if checked {
                                        gpui::Toggled::True
                                    } else {
                                        gpui::Toggled::False
                                    })
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .gap_2()
                                    .h(px(34.))
                                    .px_2()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(if checked {
                                        color("window.accent")
                                    } else {
                                        gpui::transparent_black().into()
                                    })
                                    .when(checked, |tile| tile.bg(color("window.selection")))
                                    .child(
                                        crate::icons::rounded_icon(
                                            icon.path.clone().into(),
                                            px(4.),
                                        )
                                        .size(px(25.))
                                        .flex_none(),
                                    )
                                    .child(div().min_w_0().truncate().child(key.clone())),
                                enabled,
                                cx,
                                move |this, _, cx| {
                                    if let Some(Dialog::Icon(picker)) = &mut this.dialog {
                                        picker.highlighted = Some(key.clone());
                                        this.dialog_error = None;
                                        cx.notify();
                                    }
                                },
                            )
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        control("instance-icon-add", "Add Icon…", enabled).on_workspace_action(
                            cx,
                            |this, _, cx| {
                                this.choose_instance_icon_files(cx);
                            },
                        ),
                    )
                    .child(
                        control("instance-icon-use", "Use Icon", can_use).on_workspace_action(
                            cx,
                            |this, _, cx| {
                                this.use_highlighted_instance_icon(cx);
                            },
                        ),
                    )
                    .child(
                        control(
                            "instance-icon-remove",
                            "Remove Icon",
                            enabled && has_selection,
                        )
                        .on_workspace_action(cx, |this, _, cx| {
                            this.remove_highlighted_instance_icon(cx);
                        }),
                    ),
            )
    }
}
