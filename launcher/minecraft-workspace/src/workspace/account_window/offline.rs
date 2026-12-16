use gpui::{Context, Div, FontWeight, Role, Stateful, Window, div, prelude::*, px};
use serde_json::json;

use super::{
    AccountsWindow, Page,
    view::{account_button, control},
};
use crate::{
    backend::Account,
    workspace::{preferences::translate, theme::color},
};

pub(crate) fn valid_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn offline_name_error(profiles: &[Account], name: &str) -> Option<&'static str> {
    if !profiles.iter().any(|p| !p.offline && p.launch_eligible) {
        Some("Sign in with a Microsoft account that owns Minecraft: Java Edition first.")
    } else if !valid_name(name) {
        Some("Use 3–16 letters, numbers or underscores.")
    } else if profiles.iter().any(|p| p.offline && p.name == name) {
        Some("An offline profile with this name already exists.")
    } else {
        None
    }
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
        control(
            account_button(id, label, enabled, accent),
            id,
            enabled,
            cx,
            action,
        )
    }

    fn create_offline_profile(&mut self, cx: &mut Context<Self>) {
        let name = self.offline_name.read(cx).value();
        if self.page == Page::Offline
            && !self.session.busy
            && offline_name_error(self.session.profiles(), name).is_none()
        {
            self.request_accounts("accounts.addOffline", json!({"name":name}), None, cx);
        }
    }

    pub(super) fn offline_form(&self, cx: &Context<Self>) -> Div {
        let name = self.offline_name.read(cx).value();
        let error = offline_name_error(self.session.profiles(), name);
        let can_create = error.is_none() && !self.session.busy;
        let hint = translate(error.unwrap_or("Your default account will stay the same."));
        panel("Add Offline Profile", "Use this name for offline play.")
            .child(
                div()
                    .w(px(300.))
                    .child(self.offline_name.clone())
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if event.is_held
                            || this.offline_name.read(cx).is_composing()
                            || event.keystroke.modifiers.modified()
                        {
                            return;
                        }
                        match event.keystroke.key.as_str() {
                            "enter" => this.create_offline_profile(cx),
                            "escape" => this.navigate_history(false, window, cx),
                            _ => return,
                        }
                        cx.stop_propagation();
                    })),
            )
            .child(
                div()
                    .id("offline-name-status")
                    .accessibility_id("offline-name-status")
                    .role(Role::Status)
                    .aria_label(hint.clone())
                    .text_color(color(if error.is_some() && !name.is_empty() {
                        "window.danger"
                    } else {
                        "window.mutedText"
                    }))
                    .child(hint),
            )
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
                        |this, _, cx| this.create_offline_profile(cx),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_name_requires_an_eligible_owner_and_unique_offline_identity() {
        let owner: Account = serde_json::from_value(json!({
            "id":"owner", "name":"Owner", "ownsMinecraft":true, "launchEligible":true
        }))
        .unwrap();
        let saved: Account = serde_json::from_value(json!({
            "id":"saved", "name":"Saved", "ownsMinecraft":false, "launchEligible":true, "offline":true
        })).unwrap();
        assert!(offline_name_error(&[], "New").is_some());
        assert!(offline_name_error(std::slice::from_ref(&saved), "New").is_some());
        let mut profiles = [owner, saved];
        for invalid in [
            "",
            "ab",
            "white space",
            "name-",
            "ëlf",
            "12345678901234567",
            "Saved",
        ] {
            assert!(offline_name_error(&profiles, invalid).is_some());
        }
        for valid in ["a_1", "1234567890123456", "Owner"] {
            assert_eq!(offline_name_error(&profiles, valid), None);
        }
        profiles[0].launch_eligible = false;
        assert!(offline_name_error(&profiles, "New").is_some());
    }
}
