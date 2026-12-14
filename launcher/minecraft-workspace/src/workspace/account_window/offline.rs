use gpui::{AccessibleAction, Context, Div, FontWeight, Stateful, Window, div, prelude::*, px};
use serde_json::json;

use super::{AccountsWindow, Page, view::account_button};
use crate::{
    backend::Account,
    workspace::{preferences::translate, theme::color, view::disabled_control},
};

fn valid_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl AccountsWindow {
    pub(super) fn offline_action(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        accent: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Copy + 'static,
    ) -> Stateful<Div> {
        let button = account_button(id, label, enabled, accent).accessibility_id(id);
        if !enabled {
            return disabled_control(button);
        }
        let view = cx.weak_entity();
        button
            .on_click(cx.listener(move |this, _, window, cx| action(this, window, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                let _ = view.update(cx, |this, cx| action(this, window, cx));
            })
    }

    fn has_owner(&self) -> bool {
        self.session
            .profiles()
            .iter()
            .any(|p| !p.offline && p.launch_eligible)
    }

    pub(super) fn offline_form(&self, cx: &Context<Self>) -> Div {
        let name = self.offline_name.read(cx).value();
        let can_create = self.has_owner() && valid_name(name) && !self.session.busy;
        let hint = if self.has_owner() {
            "Use 3–16 letters, numbers or underscores. Your default account will stay the same."
        } else {
            "Sign in with a Microsoft account that owns Minecraft: Java Edition first."
        };
        panel("Add Offline Profile", hint)
            .child(div().w(px(300.)).child(self.offline_name.clone()))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.offline_action(
                        "offline-create",
                        "Create Profile",
                        can_create,
                        true,
                        cx,
                        |this, _, cx| {
                            let name = this.offline_name.read(cx).value().to_owned();
                            if this.page == Page::Offline && valid_name(&name) && this.has_owner() {
                                this.request_accounts(
                                    "accounts.addOffline",
                                    json!({"name":name}),
                                    None,
                                    cx,
                                );
                            }
                        },
                    ))
                    .child(self.offline_action(
                        "offline-cancel",
                        "Cancel",
                        !self.session.busy,
                        false,
                        cx,
                        |this, window, cx| this.navigate_history(false, window, cx),
                    )),
            )
    }

    pub(super) fn offline_details(&self, profile: &Account, cx: &Context<Self>) -> Div {
        let available = !self.session.busy;
        let active = profile.id == self.session.active_id();
        let hint = if self.confirm_removal {
            "Remove this offline profile from Sheep? This will leave your worlds and Microsoft accounts unchanged."
        } else if !profile.launch_eligible {
            "Sign in with a Microsoft account that owns Minecraft: Java Edition to use this profile."
        } else {
            "Use this name for offline play. Online services and profile skins require a Microsoft account."
        };
        let buttons = div().flex().gap_2();
        let buttons = if self.confirm_removal {
            buttons
                .child(self.offline_action(
                    "offline-confirm-remove",
                    "Confirm Removal",
                    available,
                    false,
                    cx,
                    |this, _, cx| {
                        if this.confirm_removal
                            && let Page::Profile(id) = this.page.clone()
                        {
                            this.remove_account(&id, cx);
                        }
                    },
                ))
                .child(self.offline_action(
                    "offline-keep",
                    "Cancel",
                    available,
                    false,
                    cx,
                    |this, _, cx| {
                        this.confirm_removal = false;
                        cx.notify();
                    },
                ))
        } else {
            buttons
                .child(self.offline_action(
                    "offline-default",
                    if active {
                        "Default Account"
                    } else {
                        "Set Default"
                    },
                    available && !active && profile.launch_eligible,
                    true,
                    cx,
                    |this, _, cx| {
                        if let Page::Profile(id) = this.page.clone() {
                            this.select_account(&id, cx);
                        }
                    },
                ))
                .child(self.offline_action(
                    "offline-remove",
                    "Remove Profile…",
                    available,
                    false,
                    cx,
                    |this, _, cx| {
                        this.confirm_removal = true;
                        cx.notify();
                    },
                ))
        };
        panel("Offline Profile", hint)
            .child(div().text_size(px(18.)).child(profile.name.clone()))
            .child(buttons)
    }
}

fn panel(title: &'static str, hint: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap_3()
        .p_4()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(20.))
                .child(translate(title)),
        )
        .child(
            div()
                .text_color(color("window.mutedText"))
                .child(translate(hint)),
        )
}
