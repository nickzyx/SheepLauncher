use super::*;
use crate::workspace::input::TextInput;
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{Entity, FocusHandle, KeyDownEvent, Stateful};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Url,
    Player,
    Rename,
    Delete,
    Apply,
    Reset,
}

pub(super) struct Prompt {
    action: Action,
    input: Option<Entity<TextInput>>,
    focus: FocusHandle,
}

impl Prompt {
    pub(super) fn focus(&self, cx: &App) -> FocusHandle {
        self.input
            .as_ref()
            .map_or_else(|| self.focus.clone(), |input| input.read(cx).focus_handle())
    }
}

impl Wardrobe {
    pub(in crate::workspace::account_window) fn clear_selection(&mut self) {
        self.selection = None;
        self.model_override = None;
        self.cape_gallery.selection = None;
        self.notice = None;
        self.reset_view();
    }

    pub(super) fn saved(&self) -> bool {
        self.selected_skin().filename.is_some()
    }

    pub(super) fn skin_notice(&self) -> Option<Stateful<Div>> {
        let notice = self.notice.clone().or_else(|| {
            self.loading_imports
                .then(|| translate("Loading skins…").to_string())
        })?;
        Some(
            div()
                .id("skin-notice")
                .accessibility_id("skin-notice")
                .role(Role::Status)
                .aria_label(notice.clone())
                .text_color(color("window.mutedText"))
                .child(notice),
        )
    }
}

impl AccountsWindow {
    fn can_edit_skin(&self, action: Action) -> bool {
        if self.wardrobe.working || self.session.busy || self.session.backend.is_none() {
            return false;
        }
        match action {
            Action::Url | Action::Player => self.wardrobe.picker_directory.is_some(),
            Action::Rename | Action::Delete => self.wardrobe.saved(),
            Action::Apply | Action::Reset => self.session.profiles().iter().any(|account| {
                Some(&account.id) == self.wardrobe.profile_id.as_ref()
                    && !account.offline
                    && account.owns_minecraft
                    && account.status.as_deref() == Some("Signed In")
            }),
        }
    }

    pub(super) fn skin_action(&self, action: Action, cx: &Context<Self>) -> Stateful<Div> {
        let (id, label) = match action {
            Action::Url => ("skin-url", "URL"),
            Action::Player => ("skin-player", "Player"),
            Action::Rename => ("skin-rename", "Rename"),
            Action::Delete => ("skin-delete", "Delete"),
            Action::Apply => ("skin-apply", "Apply"),
            Action::Reset => ("skin-reset", "Reset skin"),
        };
        let enabled = self.can_edit_skin(action);
        let button = account_button(id, label, enabled, action == Action::Apply)
            .h(px(29.))
            .px(px(7.))
            .text_size(px(12.));
        control(button, id, enabled, cx, move |this, window, cx| {
            if !this.can_edit_skin(action) || this.wardrobe.prompt.is_some() {
                return;
            }
            let field = match action {
                Action::Url => Some(("", "HTTPS skin URL")),
                Action::Player => Some(("", "Minecraft player name")),
                Action::Rename => {
                    Some((this.wardrobe.selected_skin().name.as_ref(), "New skin name"))
                }
                _ => None,
            };
            let input = field.map(|(value, label)| {
                cx.new(|cx| {
                    TextInput::new(value, label, cx)
                        .accessible_label(label)
                        .accessible_id("skin-input")
                })
            });
            let prompt = Prompt {
                action,
                input,
                focus: cx.focus_handle(),
            };
            window.focus(&prompt.focus(cx), cx);
            this.wardrobe.notice = None;
            this.wardrobe.prompt = Some(prompt);
            cx.notify();
        })
    }

    pub(super) fn skin_prompt(
        &self,
        profile: Option<&Account>,
        prompt: &Prompt,
        cx: &Context<Self>,
    ) -> Div {
        let skin = self.wardrobe.selected_skin();
        let model = self.wardrobe.model_override.unwrap_or(skin.model);
        let name = profile.map_or("", |account| account.name.as_str());
        let (title, message, accept) = match prompt.action {
            Action::Url => (
                "Import from URL",
                "Enter a direct HTTPS link to a 64 × 64 or 64 × 32 PNG.".to_owned(),
                "Import",
            ),
            Action::Player => (
                "Import from player",
                "Save a local copy of a Minecraft player’s current skin.".to_owned(),
                "Import",
            ),
            Action::Rename => (
                "Rename skin",
                "Choose a new name for this local skin.".to_owned(),
                "Rename",
            ),
            Action::Delete => (
                "Delete skin",
                format!(
                    "Permanently delete “{}” from the local skin library?",
                    skin.name
                ),
                "Delete",
            ),
            Action::Apply => (
                "Apply skin",
                format!(
                    "Upload “{}” ({}) to {}? This changes the Minecraft profile skin and keeps the current cape.",
                    skin.name,
                    model.label(),
                    name
                ),
                "Apply",
            ),
            Action::Reset => (
                "Reset skin",
                format!(
                    "Restore the default Minecraft skin for {name}? Saved skins and the current cape will be kept."
                ),
                "Reset skin",
            ),
        };
        let enabled = self.can_edit_skin(prompt.action);
        let cancel = control(
            account_button("skin-cancel", "Cancel", true, false),
            "skin-cancel",
            true,
            cx,
            Self::cancel_skin_prompt,
        );
        let confirm = control(
            account_button("skin-confirm", accept, enabled, true),
            "skin-confirm",
            enabled,
            cx,
            |this, window, cx| {
                window.focus(&this.focus, cx);
                this.submit_skin(cx);
            },
        );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("skin-prompt")
                    .accessibility_id("skin-prompt")
                    .role(Role::Group)
                    .aria_label(translate(title))
                    .track_focus(&prompt.focus)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let input = this
                            .wardrobe
                            .prompt
                            .as_ref()
                            .and_then(|p| p.input.as_ref())
                            .map(|input| input.read(cx));
                        if event.keystroke.modifiers.modified()
                            || event.is_held
                            || input.is_some_and(TextInput::is_composing)
                        {
                            return;
                        }
                        match event.keystroke.key.as_str() {
                            "escape" => this.cancel_skin_prompt(window, cx),
                            "enter"
                                if input.is_some_and(|input| {
                                    input.focus_handle().is_focused(window)
                                }) =>
                            {
                                window.focus(&this.focus, cx);
                                this.submit_skin(cx);
                            }
                            _ => return,
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w(px(400.))
                    .max_w_full()
                    .p_5()
                    .rounded(px(12.))
                    .bg(color("controls.card"))
                    .border_1()
                    .border_color(color("window.border"))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(16.))
                            .child(translate(title)),
                    )
                    .child(div().child(message))
                    .when_some(prompt.input.clone(), |row, input| row.child(input))
                    .when_some(self.wardrobe.skin_notice(), |row, notice| row.child(notice))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(cancel)
                            .child(confirm),
                    ),
            )
    }

    fn cancel_skin_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wardrobe.prompt = None;
        self.wardrobe.notice = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn submit_skin(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.wardrobe.prompt.take() else {
            return;
        };
        let action = prompt.action;
        if !self.can_edit_skin(action) {
            self.wardrobe.notice = Some("This action is no longer available.".into());
            cx.notify();
            return;
        }
        let input = prompt
            .input
            .as_ref()
            .map(|field| field.read(cx).value().trim())
            .unwrap_or("")
            .to_owned();
        let skin = self.wardrobe.selected_skin();
        match action {
            Action::Url | Action::Player => self.edit_skin_with_prompt(
                "skins.download",
                json!({"player": action == Action::Player, "source": input}),
                Some(prompt),
                cx,
            ),
            Action::Rename | Action::Delete => {
                let delete = action == Action::Delete;
                let params = json!({"filename": skin.filename, "png": STANDARD.encode(skin.png(skin.model)), "name": input, "confirmed": delete});
                self.edit_skin_with_prompt(
                    if delete {
                        "skins.delete"
                    } else {
                        "skins.rename"
                    },
                    params,
                    (!delete).then_some(prompt),
                    cx,
                );
            }
            Action::Apply | Action::Reset => {
                let mut params = json!({"accountId": self.wardrobe.profile_id, "confirmed": true});
                let (method, result) = if action == Action::Apply {
                    let model = self.wardrobe.model_override.unwrap_or(skin.model);
                    params["png"] = STANDARD.encode(skin.png(model)).into();
                    params["model"] = model.label().to_uppercase().into();
                    ("accounts.skin.apply", "Skin applied.")
                } else {
                    ("accounts.skin.reset", "Profile skin reset.")
                };
                self.request_accounts(method, params, Some(result), cx);
            }
        }
    }

    pub(super) fn edit_skin(
        &mut self,
        method: &'static str,
        params: Value,
        cx: &mut Context<Self>,
    ) {
        self.edit_skin_with_prompt(method, params, None, cx);
    }

    fn edit_skin_with_prompt(
        &mut self,
        method: &'static str,
        params: Value,
        prompt: Option<Prompt>,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        if self.wardrobe.working || self.wardrobe.prompt.is_some() || self.session.busy {
            return;
        }
        let profile = self.wardrobe.profile_id.clone();
        let revision = self.wardrobe.revision;
        let filename = params
            .get("filename")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.wardrobe.working = true;
        self.wardrobe.notice = Some(
            match method {
                "skins.download" => "Downloading skin…",
                "skins.delete" => "Deleting skin…",
                _ => "Saving skin…",
            }
            .to_owned(),
        );
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = skins::edit(&backend, method, params).await;
            let _ = view.update(cx, |this, cx| {
                if this.wardrobe.revision != revision
                    || !this
                        .session
                        .backend
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                let wardrobe = &mut this.wardrobe;
                wardrobe.working = false;
                match result {
                    Err(error) => {
                        if wardrobe.profile_id == profile {
                            wardrobe.prompt = prompt;
                        }
                        wardrobe.notice = Some(error);
                    }
                    Ok(skin) => {
                        wardrobe.update_import(filename.as_deref(), skin.clone(), cx);
                        if wardrobe.profile_id == profile {
                            wardrobe.set_tab(false);
                            if let Some(skin) = skin {
                                wardrobe.choose_skin(skin);
                                wardrobe.notice = Some("Skin saved.".to_owned());
                            } else {
                                wardrobe.clear_selection();
                                wardrobe.notice = Some("Skin deleted.".to_owned());
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
