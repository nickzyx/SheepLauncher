use super::*;
use crate::workspace::group_icon::GroupIconDialog;

impl Workspace {
    pub(super) fn group_icon_body(&self, picker: &GroupIconDialog, cx: &Context<Self>) -> Div {
        let custom = self.installed_icon_keys();
        let builtins = creation_icon::picker_builtin_icons();
        let choices = custom
            .iter()
            .enumerate()
            .map(|(index, &key)| (format!("group-icon-custom/{index}"), key, key))
            .chain(builtins.iter().map(|(key, label)| {
                (
                    format!("group-icon-built-in/{key}"),
                    key.as_str(),
                    label.as_str(),
                )
            }))
            .enumerate()
            .map(|(index, (id, key, label))| {
                let checked = picker.selected.as_deref() == Some(key);
                if checked && picker.scroll.bounds().size.height == px(0.) {
                    picker.scroll.scroll_to_item(index);
                }
                let key = key.to_owned();
                creation_icon::picker_icon_choice(
                    id,
                    label,
                    library_icon(self.launcher.as_ref(), &key).size(px(23.)),
                    checked,
                    !self.busy,
                    cx,
                    move |this, _, cx| {
                        if let Some(Dialog::GroupIcon(picker)) = &mut this.dialog
                            && !this.busy
                        {
                            picker.selected = Some(key.clone());
                            this.dialog_error = None;
                            cx.notify();
                        }
                    },
                )
            });
        form()
            .child(section_title(picker.name.clone()))
            .child(with_scrollbar(
                "group-icon-scrollbar",
                &picker.scroll,
                div()
                    .id("group-icon-choices")
                    .accessibility_id("group-icon-choices")
                    .role(Role::RadioGroup)
                    .aria_label("Group icons")
                    .flex()
                    .flex_col()
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .track_scroll(&picker.scroll)
                    .children(choices),
            ))
    }
}
