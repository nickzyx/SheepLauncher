use gpui::{Context, Div, Role, div, prelude::*};

use super::{PageSpec, Preferences, shell, translate};
use crate::keybindings::TabCommand;

pub(super) static SHORTCUTS_PAGE: PageSpec = PageSpec {
    label: "Shortcuts",
    icon: "command-palette",
    sections: &[],
};

impl Preferences {
    pub(super) fn shortcuts_page(&self, cx: &Context<Self>) -> Div {
        let Some(owner) = self.owner.upgrade() else {
            return div().child(
                div()
                    .id("preferences-shortcuts-unavailable")
                    .accessibility_id("preferences-shortcuts-unavailable")
                    .role(Role::Status)
                    .child(translate("Shortcuts are unavailable.")),
            );
        };
        let workspace = owner.read(cx);
        let home = workspace.home;
        let bindings = &workspace.settings.keybindings;
        shell::preferences_card().children(TabCommand::all().enumerate().map(|(index, command)| {
            let id = format!("preferences-shortcut/{}", command.settings_key());
            let label = translate(command.label());
            let binding = bindings
                .display(command)
                .map_or_else(|| translate("Unassigned"), Into::into);
            let row = shell::setting_row()
                .id(id.clone())
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_description(binding.clone())
                .child(div().min_w_0().child(label))
                .child(div().flex_none().child(binding));
            shell::card_row(index > 0).child(shell::dropdown_action(
                row,
                id,
                true,
                false,
                cx,
                move |_, _, cx| {
                    cx.defer(move |cx| {
                        let _ = home.update(cx, |workspace, window, cx| {
                            window.activate_window();
                            workspace.open_keyboard_shortcut(command, window, cx);
                        });
                    });
                },
            ))
        }))
    }
}
