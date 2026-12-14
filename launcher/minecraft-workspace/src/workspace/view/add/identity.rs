use super::*;
use crate::workspace::preferences::translate;

impl Workspace {
    pub(super) fn creation_identity(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Add {
            name,
            group,
            creation,
            from_group,
            ..
        }) = &self.dialog
        else {
            return div();
        };
        let enabled = !self.busy;
        let label = match (creation.editing_group, group.as_deref()) {
            (true, _) => translate("New Group…"),
            (_, None) => translate("Automatic"),
            (_, Some("")) => translate("Ungrouped"),
            (_, Some(name)) => name.to_owned().into(),
        };
        let group_button = div()
            .id("add-instance-group")
            .accessibility_id("add-instance-group")
            .role(Role::Button)
            .aria_label(translate("Group"))
            .aria_description(label.clone())
            .aria_expanded(creation.choosing_group)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded(px(6.))
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.control"))
            .child(div().min_w_0().truncate().child(label))
            .child(
                glyph("chevron-down", color("window.mutedText").into())
                    .size(px(12.))
                    .flex_none(),
            );
        let group_button = if enabled && creation.icon_picker.is_none() {
            workspace_button_action(
                group_button.hover(|s| s.bg(color("controls.controlHover"))),
                cx,
                |this, _, cx| {
                    if let Some(Dialog::Add { creation, .. }) = &mut this.dialog {
                        creation.choosing_group = !creation.choosing_group;
                        cx.notify();
                    }
                },
            )
        } else {
            disabled_control(group_button.opacity(0.52))
        };
        let reset = control("reset-instance-name", "Reset", enabled)
            .on_workspace_action(cx, |this, window, cx| {
                if let Some(Dialog::Add { name, .. }) = &this.dialog {
                    name.update(cx, |input, cx| input.set_value(String::new(), cx));
                    window.focus(&name.read(cx).focus_handle(), cx);
                }
            })
            .aria_description("Use the suggested instance name");
        let stacked = self.pane_size[0] < 530.;
        let inline_icon = self.pane_size[0] >= 650. && creation.icon_picker.is_none();
        let fields = div()
            .flex()
            .gap_3()
            .when(stacked, |d| d.flex_col())
            .when(inline_icon, |d| {
                d.child(
                    div()
                        .flex()
                        .w(px(145.))
                        .flex_none()
                        .child(field("Icon", self.creation_icon_control(creation, cx))),
                )
            })
            .child(field(
                "Name",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(name.clone()))
                    .child(reset),
            ))
            .child(
                div()
                    .flex()
                    .when(!stacked, |d| d.w(px(152.)).flex_none())
                    .child(field("Group", group_button)),
            );
        card()
            .child(fields)
            .when(creation.choosing_group, |panel| {
                panel.child(self.creation_group_choices(creation, group, *from_group, cx))
            })
            .when(
                creation.editing_group && !creation.choosing_group,
                |panel| {
                    panel.child(
                        div()
                            .flex()
                            .child(field("New group", creation.new_group.clone())),
                    )
                },
            )
            .when(!inline_icon, |d| {
                d.child(self.creation_icon_control(creation, cx))
            })
    }

    fn creation_group_choices(
        &self,
        state: &Creation,
        selected: &Option<String>,
        from_group: bool,
        cx: &Context<Self>,
    ) -> Div {
        let rows = (!from_group)
            .then(|| ("automatic".to_owned(), None, translate("Automatic")))
            .into_iter()
            .chain([
                (
                    "ungrouped".to_owned(),
                    Some(String::new()),
                    translate("Ungrouped"),
                ),
                ("new".to_owned(), None, translate("New Group…")),
            ])
            .chain(
                self.groups
                    .keys()
                    .enumerate()
                    .map(|(i, name)| (i.to_string(), Some(name.clone()), name.clone().into())),
            )
            .map(|(key, value, label)| {
                let new = key == "new";
                let checked = if state.editing_group {
                    new
                } else {
                    !new && &value == selected
                };
                let row = radio(format!("creation-group/{key}"), label, checked).flex_none();
                workspace_button_action(row, cx, move |this, window, cx| {
                    if let Some(Dialog::Add {
                        name,
                        creation,
                        group,
                        ..
                    }) = &mut this.dialog
                    {
                        creation.choosing_group = false;
                        creation.editing_group = new;
                        let focus = if new {
                            &creation.new_group
                        } else {
                            *group = value.clone();
                            name
                        };
                        window.focus(&focus.read(cx).focus_handle(), cx);
                        this.dialog_error = None;
                        cx.notify();
                    }
                })
            });
        let choices = div()
            .id("creation-group-choices")
            .accessibility_id("creation-group-choices")
            .role(Role::RadioGroup)
            .aria_label(translate("Group"))
            .flex()
            .flex_col()
            .gap_1()
            .pr_3()
            .max_h(px(140.))
            .overflow_y_scroll()
            .track_scroll(&state.group_scroll)
            .children(rows);
        with_scrollbar("creation-group-scrollbar", &state.group_scroll, choices).flex_none()
    }
}
