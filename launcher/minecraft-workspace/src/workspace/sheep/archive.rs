use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui::{AnyWindowHandle, AsyncApp, Context, FocusHandle, PromptLevel, WeakEntity};
use serde_json::{Value, json};

use super::{Backend, Workspace};
type Reply = Result<Value, String>;

pub(super) const IMPORT: &str = "instances.import";

pub(in crate::workspace) struct Extraction {
    id: String,
    pub active: bool,
    can_cancel: bool,
    cancelling: bool,
    pub percent: Option<u64>,
}

#[derive(Clone, Copy)]
pub(in crate::workspace) enum Consent {
    Cancel,
    Skip,
    Trust,
}

pub(in crate::workspace) struct PackwizPrompt {
    pub focus: FocusHandle,
    pub creating_in_window: bool,
    pub insecure: bool,
    pub host: String,
    answer: async_channel::Sender<Consent>,
}

struct PackwizConfirmation<'a> {
    digest: &'a str,
    insecure: bool,
    host: &'a str,
}

impl<'a> PackwizConfirmation<'a> {
    fn from_error(error: &'a str) -> Option<Self> {
        let mut details = error
            .strip_prefix("PACKWIZ_CONFIRMATION_REQUIRED:")?
            .splitn(3, ':');
        let digest = details.next()?;
        let insecure = match details.next()? {
            "http" => true,
            "https" => false,
            _ => return None,
        };
        let host = details.next()?;
        if digest.len() != 64
            || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            || host.is_empty()
            || host.chars().any(|character| !character.is_ascii_graphic())
        {
            return None;
        }
        Some(Self {
            digest,
            insecure,
            host,
        })
    }
}

impl Workspace {
    pub(in crate::workspace) fn archive_import_status(&self) -> gpui::SharedString {
        let translate = super::super::preferences::translate;
        if let Some(extraction) = &self.sheep.archive_extraction {
            if extraction.cancelling {
                return translate("Cancelling import…");
            }
            if extraction.active {
                let label = translate("Processing archive…");
                return extraction.percent.map_or(label.clone(), |percent| {
                    format!("{label} {percent}%").into()
                });
            }
        }
        if self.sheep.archive_download.is_some()
            || matches!(
                self.dialog,
                Some(super::super::Dialog::ImportUrl {
                    download: Some(_),
                    ..
                })
            )
        {
            return translate("Downloading archive…");
        }
        translate("Importing instance…")
    }

    pub(in crate::workspace) fn archive_can_cancel_extraction(&self) -> bool {
        self.sheep
            .archive_extraction
            .as_ref()
            .is_some_and(|operation| {
                operation.active && operation.can_cancel && !operation.cancelling
            })
    }

    pub(in crate::workspace) fn cancel_archive_extraction(&mut self, cx: &mut Context<Self>) {
        if !self.archive_can_cancel_extraction() {
            return;
        }
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(operation) = self.sheep.archive_extraction.as_mut() else {
            return;
        };
        operation.cancelling = true;
        let id = operation.id.clone();
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("instances.cancelImport", json!({ "operationId": id }))
                .await;
            if !matches!(result, Ok(reply) if reply["cancelled"] == true) {
                let _ = workspace.update(cx, |workspace, cx| {
                    if let Some(operation) = &mut workspace.sheep.archive_extraction
                        && operation.id == id
                    {
                        operation.cancelling = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(in crate::workspace) fn answer_packwiz_prompt(&mut self, consent: Consent) {
        if let Some(prompt) = &self.sheep.packwiz_prompt {
            let _ = prompt.answer.try_send(consent);
        }
    }
}

pub(super) struct ArchiveRequest {
    pub backend: Arc<Backend>,
    pub workspace: WeakEntity<Workspace>,
    pub creating_in_window: bool,
    pub prompt_window: AnyWindowHandle,
}

impl ArchiveRequest {
    pub async fn run(
        self,
        mut params: Value,
        transfer: Option<Arc<AtomicBool>>,
        cx: &mut AsyncApp,
    ) -> Reply {
        let _download_folder = if let Some(cancel) = transfer {
            let url = params["url"].as_str().unwrap_or_default().to_owned();
            let flag = cancel.clone();
            let downloaded = cx
                .background_executor()
                .spawn(async move { super::super::remote_pack::download(&url, &flag) })
                .await;
            if cancel.load(Ordering::Relaxed) {
                return Ok(json!({"cancelled": true, "downloadClosed": true}));
            }
            self.workspace
                .update(cx, |workspace, cx| {
                    if !self.creating_in_window
                        && let Some(super::super::Dialog::ImportUrl { download, .. }) =
                            &mut workspace.dialog
                    {
                        *download = None;
                    } else {
                        workspace.sheep.archive_download = None;
                    }
                    cx.notify();
                })
                .map_err(|error| error.to_string())?;
            let folder = downloaded?;
            let request = params.as_object_mut().expect("archive import parameters");
            request.remove("url");
            params["path"] = json!(folder.path().join("archive.zip"));
            params["remote"] = json!(true);
            Some(folder)
        } else {
            None
        };
        let first = self.extract(params.clone(), cx).await;
        let Err(error) = &first else {
            return first;
        };
        let packwiz = PackwizConfirmation::from_error(error);
        let bundled = error == "BUNDLED_MODS_CONFIRMATION_REQUIRED";
        if params["remote"] == true || (!bundled && packwiz.is_none()) {
            return first;
        }
        let snapshot;
        if let Some(confirmation) = packwiz {
            let consent = self.confirm_packwiz(&confirmation, cx).await?;
            let choice = match consent {
                Consent::Cancel => return Ok(json!({"cancelled": true})),
                Consent::Skip => "skip",
                Consent::Trust => "trust",
            };
            params["packwizConsent"] = json!(choice);
            params["archiveSha256"] = json!(confirmation.digest);
        } else {
            let path = params["path"].as_str().unwrap_or_default().to_owned();
            snapshot = cx
                .background_executor()
                .spawn(async move { archive_for_confirmation(&path) })
                .await
                .map_err(|_| "Could not prepare the local archive for confirmation.")?;
            params["path"] = json!(snapshot.path());
            let answer = self.prompt_window.update(cx, |_, window, cx| {
                window.prompt(PromptLevel::Warning, "Import bundled mods?",
                    Some("This local archive includes mods that can run code when you launch Minecraft. Import only if you trust the source."),
                    &["Cancel", "Import"], cx)
            });
            let approved = match answer {
                Ok(choice) => choice.await.ok() == Some(1),
                Err(_) => false,
            };
            if !approved {
                return Ok(json!({"cancelled": true}));
            }
            params["allowBundledMods"] = json!(true);
        }
        let result = self.extract(params, cx).await;
        if matches!(&result, Err(error) if error.starts_with("PACKWIZ_CONFIRMATION_REQUIRED:")) {
            return Err(
                "The archive changed. Select the archive again to review its setup.".into(),
            );
        }
        result
    }

    async fn extract(&self, mut params: Value, cx: &mut AsyncApp) -> Reply {
        if !params["path"].is_string() {
            return self.backend.request(IMPORT, params).await;
        }
        let id = self
            .workspace
            .update(cx, |workspace, cx| {
                let id = workspace.sheep.next_launch();
                workspace.sheep.archive_extraction = Some(Extraction {
                    id: id.clone(),
                    active: false,
                    can_cancel: false,
                    cancelling: false,
                    percent: None,
                });
                cx.notify();
                id
            })
            .map_err(|error| error.to_string())?;
        params["operationId"] = json!(id);
        let reply = self.backend.queue_request(IMPORT, params);
        let backend = self.backend.clone();
        let workspace = self.workspace.clone();
        let poll_id = id.clone();
        let _poll = cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let Ok(status) = backend
                    .request("instances.importStatus", json!({"operationId": poll_id}))
                    .await
                else {
                    return;
                };
                if workspace
                    .update(cx, |workspace, cx| {
                        let Some(operation) = &mut workspace.sheep.archive_extraction else {
                            return false;
                        };
                        if operation.id != poll_id {
                            return false;
                        }
                        let active = status["active"] == true;
                        let can_cancel = status["canCancel"] == true;
                        let percent = status["current"]
                            .as_u64()
                            .zip(status["total"].as_u64())
                            .and_then(|(current, total)| {
                                (total > 0).then(|| current.min(total).saturating_mul(100) / total)
                            });
                        if (operation.active, operation.can_cancel, operation.percent)
                            != (active, can_cancel, percent)
                        {
                            operation.active = active;
                            operation.can_cancel = can_cancel;
                            operation.percent = percent;
                            cx.notify();
                        }
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    return;
                }
            }
        });
        let result = match reply {
            Ok(reply) => reply
                .recv()
                .await
                .unwrap_or_else(|_| Err("The Sheep backend disconnected.".into())),
            Err(error) => Err(error),
        };
        let _ = self.workspace.update(cx, |workspace, cx| {
            workspace.sheep.archive_extraction = None;
            cx.notify();
        });
        result
    }

    async fn confirm_packwiz(
        &self,
        confirmation: &PackwizConfirmation<'_>,
        cx: &mut AsyncApp,
    ) -> Result<Consent, String> {
        let (answer, choice) = async_channel::bounded(1);
        let focus = self
            .workspace
            .update(cx, |workspace, cx| {
                let focus = cx.focus_handle();
                workspace.sheep.packwiz_prompt = Some(PackwizPrompt {
                    focus: focus.clone(),
                    creating_in_window: self.creating_in_window,
                    insecure: confirmation.insecure,
                    host: confirmation.host.to_owned(),
                    answer,
                });
                cx.notify();
                focus
            })
            .map_err(|error| error.to_string())?;
        let previous = self.prompt_window.update(cx, |_, window, cx| {
            let previous = window.focused(cx);
            window.focus(&focus, cx);
            previous
        });
        let consent = match &previous {
            Ok(_) => choice.recv().await.unwrap_or(Consent::Cancel),
            Err(_) => Consent::Cancel,
        };
        let _ = self.workspace.update(cx, |workspace, cx| {
            workspace.sheep.packwiz_prompt = None;
            cx.notify();
        });
        if let Ok(Some(previous)) = previous {
            let _ = self
                .prompt_window
                .update(cx, |_, window, cx| window.focus(&previous, cx));
        }
        Ok(consent)
    }
}

fn archive_for_confirmation(path: &str) -> std::io::Result<tempfile::NamedTempFile> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut source = std::fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = source.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let suffix = if Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mrpack"))
    {
        ".mrpack"
    } else {
        ".zip"
    };
    let mut snapshot = tempfile::Builder::new().suffix(suffix).tempfile()?;
    if std::io::copy(&mut source, &mut snapshot)? != metadata.len() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(snapshot)
}
