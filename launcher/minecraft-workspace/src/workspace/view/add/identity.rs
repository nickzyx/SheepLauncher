use super::*;
use crate::workspace::{creation::ftb_app::SOURCE as FTB_APP, preferences::translate};

const GROUP_WIDTH: f32 = 225.;
const GROUP_ROW_HEIGHT: f32 = 30.;
const GROUP_ROW_GAP: f32 = 4.;
const GROUP_MENU_HEIGHT: f32 = 240.;

impl Workspace {
    pub(super) fn creation_identity(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Add {
            name,
            group,
            creation,
            ..
        }) = self.creation_dialog()
        else {
            return div();
        };
        let label = match (creation.editing_group, group.as_deref()) {
            (true, _) => translate("New Group…"),
            (_, None | Some("")) => translate("Ungrouped"),
            (_, Some(name)) => name.to_owned().into(),
        };
        let trigger = dropdown_trigger(
            "add-instance-group",
            translate("Group"),
            label,
            creation.choosing_group,
        )
        .when(creation.editing_group, |button| button.w(px(32.)).gap_0());
        let trigger = if self.busy {
            disabled_control(trigger.opacity(0.52))
        } else {
            workspace_button_action(trigger, cx, |this, _, cx| {
                if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() {
                    creation.choosing_root = false;
                    creation.ftb_app.choosing_sort = false;
                    creation.choosing_group = !creation.choosing_group;
                    cx.notify();
                }
            })
        };
        let menu = creation
            .choosing_group
            .then(|| self.creation_group_choices(creation, group, cx));
        let trigger = if creation.editing_group {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w_0().child(creation.new_group.clone()))
                .child(trigger.flex_none())
        } else {
            div().child(trigger)
        };
        let group_control = dropdown_menu(trigger, menu, GROUP_WIDTH, cx, |this, cx| {
            if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() {
                creation.choosing_group = false;
                cx.notify();
            }
        });
        let fields = div()
            .flex()
            .items_end()
            .gap_3()
            .child(if creation.source == FTB_APP {
                self.ftb_app_artwork(creation.ftb_app.selected(cx))
                    .size(px(45.))
                    .flex_none()
            } else {
                self.creation_icon_control(creation, cx)
            })
            .child(field("Name", name.clone()))
            .child(div().flex().w(px(GROUP_WIDTH)).flex_none().child(field(
                if creation.editing_group {
                    "New Group"
                } else {
                    "Group"
                },
                group_control,
            )));
        card().child(fields)
    }

    fn creation_group_choices(
        &self,
        state: &Creation,
        selected: &Option<String>,
        cx: &Context<Self>,
    ) -> Div {
        let rows = [
            ("ungrouped".to_owned(), None, translate("Ungrouped")),
            ("new".to_owned(), None, translate("New Group…")),
        ]
        .into_iter()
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
            let row = menu_choice(format!("creation-group/{key}"), label, checked)
                .h(px(GROUP_ROW_HEIGHT))
                .py_0();
            workspace_button_action(row, cx, move |this, window, cx| {
                if let Some(Dialog::Add {
                    name,
                    creation,
                    group,
                    ..
                }) = this.creation_dialog_mut()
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
                    this.clear_creation_error();
                    cx.notify();
                }
            })
        });
        let row_count = self.groups.len() as f32 + 2.;
        let scrolls =
            row_count * GROUP_ROW_HEIGHT + (row_count - 1.) * GROUP_ROW_GAP > GROUP_MENU_HEIGHT;
        let choices = div()
            .id("creation-group-choices")
            .accessibility_id("creation-group-choices")
            .role(Role::RadioGroup)
            .aria_label(translate("Group"))
            .flex()
            .flex_col()
            .gap(px(GROUP_ROW_GAP))
            .when(scrolls, |choices| choices.pr_3())
            .max_h(px(GROUP_MENU_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&state.group_scroll)
            .children(rows);
        with_scrollbar("creation-group-scrollbar", &state.group_scroll, choices).flex_none()
    }
}
