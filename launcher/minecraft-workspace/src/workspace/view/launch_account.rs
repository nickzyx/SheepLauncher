use super::*;
use crate::workspace::{launch_account::LaunchAccountDialog, preferences::translate};

impl Workspace {
    pub(super) fn launch_account_body(
        &self,
        dialog: &LaunchAccountDialog,
        cx: &Context<Self>,
    ) -> Div {
        let accounts = self
            .profiles()
            .iter()
            .filter(|account| account.launch_eligible);
        let has_accounts = accounts.clone().next().is_some();
        let enabled = !self.busy;
        form()
            .child(dialog.instance_name.clone())
            .when(has_accounts, |body| {
                body.child(
                    div()
                        .id("launch-account-profiles")
                        .accessibility_id("launch-account-profiles")
                        .role(Role::RadioGroup)
                        .aria_label(translate("Saved Minecraft accounts"))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(accounts.enumerate().map(|(index, account)| {
                            let id = account.id.clone();
                            copy::copy_option(
                                format!("launch-account-profile/{index}"),
                                account.display_name().into(),
                                dialog.selected.as_ref() == Some(&id),
                                true,
                                enabled,
                                cx,
                                move |this, _, cx| {
                                    if let Some(Dialog::LaunchAccount(dialog)) = &mut this.dialog {
                                        dialog.selected = Some(id.clone());
                                        this.dialog_error = None;
                                        cx.notify();
                                    }
                                },
                            )
                        })),
                )
                .child(copy::copy_option(
                    "launch-account-set-default",
                    translate("Set as default"),
                    dialog.remember,
                    false,
                    enabled && dialog.ready(self),
                    cx,
                    |this, _, cx| {
                        if let Some(Dialog::LaunchAccount(dialog)) = &mut this.dialog {
                            dialog.remember = !dialog.remember;
                            cx.notify();
                        }
                    },
                ))
            })
            .when(!has_accounts, |body| {
                let label = translate("No signed-in Minecraft accounts are available.");
                body.child(
                    div()
                        .id("launch-account-no-profiles")
                        .accessibility_id("launch-account-no-profiles")
                        .role(Role::Status)
                        .aria_label(label.clone())
                        .child(label),
                )
                .child(
                    control("launch-account-manage", "Manage Accounts", enabled)
                        .on_workspace_action(cx, |this, _, cx| {
                            this.close_dialog(cx);
                            this.open_accounts(cx);
                        }),
                )
            })
    }
}
