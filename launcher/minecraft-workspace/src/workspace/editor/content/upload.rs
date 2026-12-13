use gpui::AccessibleAction;

use super::*;

#[derive(Default)]
pub(super) enum Upload {
    #[default]
    Idle,
    Preparing(Section),
    Confirm {
        section: Section,
        params: Value,
        host: String,
        count: u64,
    },
    Publishing(Section),
    Done(Section, bool),
    Failed(Section, String),
}

#[derive(Deserialize)]
struct UploadPlan {
    host: String,
    count: u64,
    revision: String,
}

impl Editor {
    fn upload_params(&self, section: Section) -> Option<Value> {
        if !self.available
            || self.backend.is_none()
            || self.content.loading
            || self.content.saving
            || self.page != Page::Files(section)
        {
            return None;
        }
        let mut params = self.content.params(&self.instance.id);
        match section {
            Logs => {
                let log = self.content.log.as_ref()?;
                if log.truncated || log.text.is_empty() || log.upload_revision.is_empty() {
                    return None;
                }
                params["id"] = json!(log.name);
                params["uploadRevision"] = json!(log.upload_revision);
            }
            Screenshots => {
                let ids: Vec<_> = self.content.selection().map(|item| &item.id).collect();
                if ids.is_empty() || ids.len() > 16 {
                    return None;
                }
                params["ids"] = json!(ids);
            }
            _ => return None,
        }
        Some(params)
    }

    fn prepare_upload(&mut self, cx: &mut Context<Self>) {
        let section = self.content.section;
        let Some(mut params) = self.upload_params(section) else {
            return;
        };
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let generation = self.content.generation;
        self.content.saving = true;
        self.content.upload = Upload::Preparing(section);
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.content.uploadOptions", params.clone())
                .await
                .and_then(|value| {
                    serde_json::from_value::<UploadPlan>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                if editor.page != Page::Files(section) || editor.content.generation != generation {
                    editor.content.upload = Upload::Idle;
                    editor.content.saving = false;
                } else {
                    match result {
                        Ok(plan) => {
                            params["revision"] = json!(plan.revision);
                            editor.content.upload = Upload::Confirm {
                                section,
                                params,
                                host: plan.host,
                                count: plan.count,
                            };
                        }
                        Err(message) => {
                            editor.content.upload = Upload::Failed(section, message);
                            editor.content.saving = false;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn publish_upload(&mut self, cx: &mut Context<Self>) {
        let Upload::Confirm {
            section, params, ..
        } = &self.content.upload
        else {
            return;
        };
        if *section == Screenshots {
            let ids: Vec<_> = self.content.selection().map(|item| &item.id).collect();
            if params["ids"] != json!(ids) {
                self.cancel_upload_confirmation(cx);
                return;
            }
        }
        if self.page != Page::Files(*section) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.cancel_upload_confirmation(cx);
            return;
        };
        let section = *section;
        let params = params.clone();
        self.content.upload = Upload::Publishing(section);
        cx.spawn(async move |editor, cx| {
            let result = backend.request("instances.content.upload", params).await;
            let _ = editor.update(cx, |editor, cx| {
                editor.content.saving = false;
                editor.content.upload = match result {
                    Ok(data) => {
                        let links = data["links"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n");
                        if links.is_empty() {
                            Upload::Failed(
                                section,
                                "The upload service did not return a hosted link.".into(),
                            )
                        } else {
                            cx.write_to_clipboard(ClipboardItem::new_string(links));
                            Upload::Done(section, data["partial"] == true)
                        }
                    }
                    Err(error) => Upload::Failed(section, error),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::workspace::editor) fn cancel_upload_confirmation(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.content.upload, Upload::Confirm { .. }) {
            self.content.upload = Upload::Idle;
            self.content.saving = false;
            cx.notify();
        }
    }

    pub(super) fn upload_button(&self, section: Section, cx: &Context<Self>) -> Stateful<Div> {
        let (id, label) = if section == Screenshots {
            ("instance-screenshots-upload", "Upload Screenshots")
        } else {
            ("archived-log-upload", "Upload Log")
        };
        let enabled = self.upload_params(section).is_some();
        upload_button(
            button(id, label, enabled),
            id,
            enabled,
            Self::prepare_upload,
            cx,
        )
    }

    pub(super) fn upload_panel(
        &self,
        section: Section,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (message, role) = match &self.content.upload {
            Upload::Preparing(source) if *source == section => ("Preparing upload…", Role::Status),
            Upload::Publishing(source) if *source == section => ("Uploading…", Role::Status),
            Upload::Done(source, false) if *source == section => {
                ("Upload finished. Copied hosted links.", Role::Status)
            }
            Upload::Done(source, true) if *source == section => (
                "Some uploads failed. Copied the available hosted links.",
                Role::Alert,
            ),
            Upload::Failed(source, error) if *source == section => (error.as_str(), Role::Alert),
            Upload::Confirm {
                section: source,
                host,
                count,
                ..
            } if *source == section => {
                let item = if section == Logs {
                    "the archived log".into()
                } else if *count == 1 {
                    "the selected screenshot".into()
                } else {
                    format!("{count} screenshots")
                };
                let title = format!("Upload {item} to {host}?");
                return Some(
                    card()
                        .id("instance-upload-confirm")
                        .accessibility_id("instance-upload-confirm")
                        .role(Role::AlertDialog)
                        .aria_label(title.clone())
                        .p_3()
                        .gap_2()
                        .child(title)
                        .child(muted(if section == Logs {
                            "The entire log is shared, including filtered-out lines. Check for personal information."
                        } else {
                            "Check for personal information. The service may host images even if the upload fails."
                        }))
                        .child(div().flex().gap_2().child(upload_button(
                            button("cancel-upload", "Cancel", true), "instance-upload-cancel", true,
                            Self::cancel_upload_confirmation, cx,
                        )).child(upload_button(
                            primary("confirm-upload", "Upload", true), "instance-upload-submit", true,
                            Self::publish_upload, cx,
                        ))),
                );
            }
            _ => return None,
        };
        Some(
            muted(message.to_owned())
                .id("instance-upload-result")
                .accessibility_id("instance-upload-result")
                .role(role)
                .aria_label(message.to_owned()),
        )
    }
}

fn upload_button(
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
                .on_key_down(
                    cx.listener(move |editor, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "space" | "enter")
                            && !event.keystroke.modifiers.modified()
                        {
                            if !event.is_held {
                                action(editor, cx);
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }),
                )
        })
}
