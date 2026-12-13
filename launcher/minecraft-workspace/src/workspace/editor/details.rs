use gpui::{ClipboardItem, Context, Div, Entity, PromptLevel, Window, div, prelude::*};
use serde::Deserialize;
use serde_json::json;

use super::{Editor, Page, button, color, primary};
use crate::workspace::input::TextInput;

const NOTES_LIMIT: usize = 64 * 1024;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InstanceDetails {
    notes: String,
    pub(super) latest_log: String,
}

pub(super) struct DetailsView {
    pub(super) data: Option<InstanceDetails>,
    pub(super) notes: Entity<TextInput>,
    pub(super) loading: bool,
    saving: bool,
    notice: Option<String>,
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
            .is_some_and(|data| self.notes.read(cx).value() != data.notes)
    }
}

impl Editor {
    pub(super) fn refresh_details(&mut self, cx: &mut Context<Self>) {
        if self.details.loading || self.details.saving {
            return;
        }
        if !self.available {
            self.details.notice = Some("The instance is unavailable.".into());
            cx.notify();
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.details.notice = Some("The Sheep backend is unavailable.".into());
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
                        if !editor.details.dirty(cx) {
                            editor
                                .details
                                .notes
                                .update(cx, |draft, cx| draft.set_value(data.notes.clone(), cx));
                        }
                        editor.details.data = Some(data);
                        if editor.page == Page::Logs && !editor.log.live {
                            editor.show_latest_log(cx);
                        }
                    }
                    Err(error) => editor.details.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn notes_editable(&self) -> bool {
        self.available && self.details.data.is_some() && !self.running && !self.instance.locked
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
        if input.is_composing() || input.value().len() > NOTES_LIMIT {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.details.notice = Some("The Sheep backend is unavailable.".into());
            cx.notify();
            return;
        };
        let notes = input.value().to_owned();
        let id = self.instance.id.clone();
        self.details.saving = true;
        self.details.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.notes",
                    json!({ "instanceId": id, "notes": notes }),
                )
                .await;
            let _ = editor.update(cx, |editor, cx| {
                editor.details.saving = false;
                match result {
                    Ok(_) => {
                        if let Some(data) = &mut editor.details.data {
                            data.notes = notes;
                        }
                        editor.details.notice = Some("Notes saved.".into());
                    }
                    Err(error) => editor.details.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn try_close(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.downloading_version_files() {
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
        let size = input.value().len();
        let can_edit = self.notes_editable();
        let can_save = can_edit
            && self.details.dirty(cx)
            && !self.details.loading
            && !self.details.saving
            && !input.is_composing()
            && size <= NOTES_LIMIT;
        let status = if self.details.loading {
            Some("Loading notes…")
        } else if self.details.saving {
            Some("Saving notes…")
        } else if !self.available {
            Some("The instance is unavailable. You can copy your notes.")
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
                        .child(
                            primary("save-instance-notes", "Save Notes", can_save)
                                .on_click(cx.listener(|editor, _, _, cx| editor.save_notes(cx))),
                        )
                        .child(
                            button(
                                "refresh-instance-notes",
                                "Refresh",
                                !self.details.loading && !self.details.saving,
                            )
                            .on_click(cx.listener(|editor, _, _, cx| editor.refresh_details(cx))),
                        )
                        .when(!can_edit && size > 0, |row| {
                            row.child(button("copy-instance-notes", "Copy Notes", true).on_click(
                                cx.listener(|editor, _, _, cx| {
                                    let notes = editor.details.notes.read(cx).value().to_owned();
                                    cx.write_to_clipboard(ClipboardItem::new_string(notes));
                                }),
                            ))
                        })
                        .when(size > NOTES_LIMIT, |row| {
                            row.child(div().text_color(color("window.danger")).child(format!(
                                "Notes exceed the 64 KiB limit by {} bytes.",
                                size - NOTES_LIMIT
                            )))
                        }),
                )
                .when_some(status, |panel, status| panel.child(status))
                .when_some(self.details.notice.clone(), |panel, notice| {
                    panel.child(notice)
                }),
        )
    }
}
