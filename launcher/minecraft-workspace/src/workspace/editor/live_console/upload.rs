use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) enum Upload {
    #[default]
    Idle,
    Preparing(Rc<()>),
    Confirm {
        host: String,
        params: Value,
    },
    Sending,
    Finished(String),
    Failed(String),
}

impl LogView {
    pub(in crate::workspace::editor) fn cancel_pending_upload(&mut self) {
        if matches!(self.upload, Upload::Preparing(_) | Upload::Confirm { .. }) {
            self.upload = Upload::Idle;
        }
    }
}

impl Editor {
    pub(super) fn can_upload_console(&self) -> bool {
        self.running
            && self.available
            && self.backend.is_some()
            && !self.log.saved_log
            && !self.log.text.is_empty()
            && matches!(
                self.log.upload,
                Upload::Idle | Upload::Finished(_) | Upload::Failed(_)
            )
    }

    pub(super) fn prepare_console_upload(&mut self, cx: &mut Context<Self>) {
        if !self.can_upload_console() {
            return;
        }
        let params = json!({
            "section": "console",
            "instanceId": self.instance.id,
            "snapshot": STANDARD.encode(&self.log.text),
        });
        self.request_console_upload(params, false, cx);
    }

    fn request_console_upload(&mut self, mut params: Value, publish: bool, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let launch = self.log.launch_revision;
        let request = Rc::new(());
        let method = if publish {
            self.log.upload = Upload::Sending;
            "instances.content.upload"
        } else {
            self.log.upload = Upload::Preparing(request.clone());
            "instances.content.uploadOptions"
        };
        cx.spawn(async move |editor, cx| {
            let result = backend.request(method, params.clone()).await;
            let _ = editor.update(cx, |this, cx| {
                if this.log.launch_revision != launch
                    || (!publish && !matches!(&this.log.upload, Upload::Preparing(active) if Rc::ptr_eq(active, &request)))
                {
                    return;
                }
                this.log.upload = match result {
                    Err(error) => Upload::Failed(error),
                    Ok(plan) if !publish => {
                        if let (Some(host), Some(revision)) =
                            (plan["host"].as_str(), plan["revision"].as_str())
                        {
                            params["revision"] = json!(revision);
                            Upload::Confirm {
                                host: host.into(),
                                params,
                            }
                        } else {
                            Upload::Failed("Could not verify the paste destination.".into())
                        }
                    }
                    Ok(data) => match data["links"][0].as_str().filter(|s| !s.is_empty()) {
                        Some(link) => {
                            cx.write_to_clipboard(ClipboardItem::new_string(link.to_owned()));
                            Upload::Finished(format!("Copied log link: {link}"))
                        }
                        None => Upload::Failed("The paste service returned no link.".into()),
                    },
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn console_upload_status(&self, cx: &Context<Self>) -> Option<Div> {
        let message = match &self.log.upload {
            Upload::Idle => return None,
            Upload::Preparing(_) => "Checking paste destination…".to_string(),
            Upload::Sending => "Uploading console snapshot…".to_string(),
            Upload::Finished(message) | Upload::Failed(message) => message.clone(),
            Upload::Confirm { host, .. } => format!(
                "Upload this console snapshot to {host}? Check for personal information first."
            ),
        };
        let confirm = matches!(self.log.upload, Upload::Confirm { .. });
        let enabled = self.running && self.available;
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .id("console-upload-status")
                        .accessibility_id("console-upload-status")
                        .role(if matches!(self.log.upload, Upload::Failed(_)) {
                            Role::Alert
                        } else {
                            Role::Status
                        })
                        .aria_label(message.clone())
                        .child(message),
                )
                .when(confirm, |panel| {
                    panel.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(downloads::download_control(
                                button("console-upload-cancel", "Cancel", true),
                                "console-upload-cancel",
                                true,
                                cx,
                                |editor, _, cx| {
                                    editor.log.cancel_pending_upload();
                                    cx.notify();
                                },
                            ))
                            .child(downloads::download_control(
                                button("console-upload-submit", "Upload", enabled),
                                "console-upload-submit",
                                enabled,
                                cx,
                                |editor, _, cx| {
                                    if editor.running
                                        && editor.available
                                        && let Upload::Confirm { params, .. } = &editor.log.upload
                                    {
                                        editor.request_console_upload(params.clone(), true, cx);
                                    }
                                },
                            )),
                    )
                }),
        )
    }
}
