use gpui::{Context, FocusHandle, ScrollHandle};
use serde_json::json;

use super::{Dialog, Workspace};

pub(super) struct GroupIconDialog {
    pub name: String,
    pub selected: Option<String>,
    pub scroll: ScrollHandle,
    pub focus: FocusHandle,
}

impl Workspace {
    pub(super) fn open_group_icon(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.busy
            || self.dialog.is_some()
            || self.palette.is_some()
            || name.is_empty()
            || !self.groups.contains_key(name)
        {
            return;
        }
        self.show_dialog(
            Dialog::GroupIcon(GroupIconDialog {
                name: name.to_owned(),
                selected: self.group_icons.get(name).cloned(),
                scroll: ScrollHandle::new(),
                focus: cx.focus_handle(),
            }),
            cx,
        );
    }

    pub(super) fn submit_group_icon(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::GroupIcon(picker)) = &self.dialog else {
            return;
        };
        let Some(icon) = &picker.selected else {
            return;
        };
        self.mutate_sheep(
            "groups.icon",
            json!({"name": picker.name, "icon": icon}),
            false,
            cx,
        );
    }
}
