use gpui::{
    AccessibleAction, ClipboardItem, Context, Div, Entity, PromptLevel, Role, Stateful, Window,
    div, prelude::*,
};
use serde::Deserialize;
use serde_json::json;

use super::{Editor, Page, button, color, primary};
use crate::workspace::input::TextInput;
use crate::workspace::view::disabled_control;

const NOTES_LIMIT: usize = 1024 * 1024 - 4096;

fn notes_fit(value: &str) -> bool {
    value.len() <= NOTES_LIMIT
        && !value.contains('\0')
        && serde_json::to_string(value).is_ok_and(|encoded| encoded.len() <= NOTES_LIMIT)
}

fn notes_button(
    button: Stateful<Div>,
    id: &'static str,
    enabled: bool,
    action: fn(&mut Editor, &mut Context<Editor>),
    cx: &Context<Editor>,
) -> Stateful<Div> {
    let editor = cx.weak_entity();
    button
        .accessibility_id(id)
        .when(!enabled, disabled_control)
        .when(enabled, |button| {
            button
                .on_click(cx.listener(move |editor, _, _, cx| action(editor, cx)))
                .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                    let _ = editor.update(cx, action);
                })
        })
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InstanceDetails {
    notes: String,
    #[serde(default)]
    notes_complete: bool,
    #[serde(default)]
    notes_revision: String,
    pub(super) latest_log: String,
}

pub(super) struct DetailsView {
    pub(super) data: Option<InstanceDetails>,
    pub(super) notes: Entity<TextInput>,
    pub(super) loading: bool,
    saving: bool,
    notice: Option<Result<(), String>>,
}

impl DetailsView {
    pub(super) fn new(notes: Entity<TextInput>) -> Self {
        Self {
            data: None,
            notes,
            loading: false,
            saving: false,
            notice: None,
        }
    }

    pub(super) fn dirty(&self, cx: &Context<Editor>) -> bool {
        self.data
            .as_ref()
            .is_some_and(|data| data.notes_complete && self.notes.read(cx).value() != data.notes)
    }
}

impl Editor {
    pub(super) fn refresh_details(&mut self, cx: &mut Context<Self>) {
        if self.details.loading || self.details.saving {
            return;
        }
        if !self.available {
            self.details.notice = Some(Err("The instance is unavailable.".into()));
            cx.notify();
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.details.notice = Some(Err("The Sheep backend is unavailable.".into()));
            cx.notify();
            return;
        };
        let id = self.instance.id.clone();
        self.details.loading = true;
        self.details.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.details", json!({ "instanceId": id }))
                .await
                .and_then(|value| {
                    serde_json::from_value::<InstanceDetails>(value)
                        .map_err(|error| format!("Couldn’t read the instance details: {error}"))
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.details.loading = false;
                match result {
                    Ok(data) => {
                        if editor.details.dirty(cx) {
                            if let Some(current) = &mut editor.details.data {
                                current.latest_log = data.latest_log;
                            }
                        } else {
                            editor
                                .details
                                .notes
                                .update(cx, |draft, cx| draft.set_value(data.notes.clone(), cx));
                            editor.details.data = Some(data);
                        }
                        if editor.page == Page::Logs {
                            editor.refresh_log(cx);
                            editor.show_latest_log(cx);
                        }
                    }
                    Err(error) => editor.details.notice = Some(Err(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn notes_editable(&self) -> bool {
        self.editable()
            && self
                .details
                .data
                .as_ref()
                .is_some_and(|data| data.notes_complete)
    }

    fn save_notes(&mut self, cx: &mut Context<Self>) {
        if !self.notes_editable()
            || self.details.loading
            || self.details.saving
            || !self.details.dirty(cx)
        {
            return;
        }
        let input = self.details.notes.read(cx);
        if input.is_composing() || !notes_fit(input.value()) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(data) = self.details.data.as_ref() else {
            return;
        };
        let revision = data.notes_revision.clone();
        let notes = input.value().to_owned();
        let id = self.instance.id.clone();
        self.details.saving = true;
        self.details.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.notes",
                    json!({ "instanceId": id, "notes": notes, "revision": revision }),
                )
                .await
                .and_then(|value| {
                    value["revision"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| "Couldn’t confirm the saved notes revision.".to_owned())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.details.saving = false;
                match result {
                    Ok(revision) => {
                        if let Some(data) = &mut editor.details.data {
                            data.notes = notes;
                            data.notes_revision = revision;
                        }
                        editor.details.notice = Some(Ok(()));
                    }
                    Err(error) => editor.details.notice = Some(Err(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_notes(&mut self, cx: &mut Context<Self>) {
        let value = self.details.notes.read(cx).value();
        if !value.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
        }
    }

    pub(super) fn try_close(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.applying_resource_updates()
            || self.mod_version_popup_busy()
            || self.downloading_version_files()
            || self.installing_instance_java()
        {
            return false;
        }
        if !self.has_drafts(cx)
            && !self.details.saving
            && !self.settings.saving
            && !self.content.saving
        {
            return true;
        }
        if self.details.saving || self.settings.saving || self.content.saving {
            return false;
        }
        let reply = window.prompt(
            PromptLevel::Warning,
            "Discard unsaved changes?",
            Some("Changes in this instance editor will be lost."),
            &["Keep Editing", "Discard Changes"],
            cx,
        );
        cx.spawn_in(window, async move |_, cx| {
            if reply.await == Ok(1) {
                let _ = cx.update(|window, _| window.remove_window());
            }
        })
        .detach();
        false
    }

    pub(super) fn notes_panel(&self, cx: &Context<Self>) -> Div {
        let input = self.details.notes.read(cx);
        let populated = !input.value().is_empty();
        let fits = notes_fit(input.value());
        let can_edit = self.notes_editable();
        let can_refresh = !self.details.loading && !self.details.saving;
        let can_save = can_edit
            && self.details.dirty(cx)
            && !self.details.loading
            && !self.details.saving
            && !input.is_composing()
            && fits;
        let status = if self.details.loading {
            Some("Loading notes…")
        } else if self.details.saving {
            Some("Saving notes…")
        } else if !self.available {
            Some("The instance is unavailable. You can copy your notes.")
        } else if self
            .details
            .data
            .as_ref()
            .is_some_and(|data| !data.notes_complete)
        {
            Some("The saved notes exceed the size this editor can open.")
        } else if !can_edit && self.details.data.is_some() {
            Some("Stop the instance and unlock it to edit notes.")
        } else {
            None
        };
        div().flex_1().min_h_0().child(
            div()
                .id("instance-notes")
                .size_full()
                .overflow_y_scroll()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .when(can_edit, |panel| panel.child(self.details.notes.clone()))
                .when(!can_edit && !input.value().is_empty(), |panel| {
                    panel.child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(color("controls.card"))
                            .child(input.value().to_owned()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(notes_button(
                            primary("save-instance-notes", "Save Notes", can_save),
                            "instance-notes-save",
                            can_save,
                            Self::save_notes,
                            cx,
                        ))
                        .child(notes_button(
                            button("refresh-instance-notes", "Refresh", can_refresh),
                            "instance-notes-refresh",
                            can_refresh,
                            Self::refresh_details,
                            cx,
                        ))
                        .when(populated, |row| {
                            row.child(notes_button(
                                button("copy-instance-notes", "Copy Notes", true),
                                "instance-notes-copy",
                                true,
                                Self::copy_notes,
                                cx,
                            ))
                        })
                        .when(!fits, |row| {
                            let message =
                                "Shorten the notes or remove unsupported characters to save.";
                            row.child(
                                div()
                                    .id("notes-size-error")
                                    .accessibility_id("instance-notes-limit")
                                    .role(Role::Alert)
                                    .aria_label(message)
                                    .text_color(color("window.danger"))
                                    .child(message),
                            )
                        }),
                )
                .when_some(status, |panel, status| {
                    panel.child(
                        div()
                            .id("notes-status")
                            .accessibility_id("instance-notes-status")
                            .role(Role::Status)
                            .aria_label(status)
                            .child(status),
                    )
                })
                .when_some(self.details.notice.clone(), |panel, notice| {
                    let (message, role) = match notice {
                        Ok(()) => ("Notes saved.".into(), Role::Status),
                        Err(error) => (error, Role::Alert),
                    };
                    panel.child(
                        div()
                            .id("notes-notice")
                            .accessibility_id("instance-notes-result")
                            .role(role)
                            .aria_label(message.clone())
                            .child(message),
                    )
                }),
        )
    }
}
