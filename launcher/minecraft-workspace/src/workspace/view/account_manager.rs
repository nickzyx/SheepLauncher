use super::*;
use crate::workspace::preferences::translate;

impl Workspace {
    pub(super) fn account_manager_button(
        &self,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let label = translate("Accounts");
        let button = div()
            .id("account-manager")
            .role(Role::Button)
            .accessibility_id("account-manager")
            .aria_label(label.clone())
            .aria_description(translate("Minecraft Accounts"))
            .cursor_pointer()
            .flex()
            .flex_none()
            .h(TAB_BAR_BUTTON_SIZE)
            .max_w(px(142.))
            .items_center()
            .gap(px(6.))
            .px(px(7.))
            .rounded(px(6.))
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.control"))
            .text_size(px(12.))
            .text_color(color("window.text"))
            .font_weight(FontWeight::MEDIUM)
            .hover(|button| button.bg(color("window.hover")))
            .active(|button| button.bg(color("window.selection")))
            .focus_visible(|button| button.border_color(color("window.accent")))
            .child(icon("noaccount").size(px(16.)).rounded(px(2.)).flex_none())
            .when(!compact, |button| {
                button.child(div().min_w_0().truncate().child(label))
            });
        workspace_action(
            button,
            |this, _, cx| {
                if this.dialog.is_none() && this.palette.is_none() {
                    this.open_accounts(cx);
                }
            },
            cx,
        )
    }
}
