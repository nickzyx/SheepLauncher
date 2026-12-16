use gpui::{Context, FocusHandle, Task};
use serde::Deserialize;
use serde_json::json;

use super::{Dialog, Workspace};

pub(super) const CHOICES: [(&str, &str, &str); 3] = [
    ("", "No Profiler", "instance-profiler-none"),
    ("jprofiler", "JProfiler", "instance-profiler-jprofiler"),
    ("jvisualvm", "VisualVM", "instance-profiler-visualvm"),
];

#[derive(Deserialize)]
pub(super) struct ProfilerOptions {
    pub(super) selected: String,
    jprofiler: bool,
    jvisualvm: bool,
}

impl ProfilerOptions {
    pub(super) fn available(&self, key: &str) -> bool {
        match key {
            "" => true,
            "jprofiler" => self.jprofiler,
            "jvisualvm" => self.jvisualvm,
            _ => false,
        }
    }

    pub(super) fn both_unavailable(&self) -> bool {
        !self.jprofiler && !self.jvisualvm
    }
}

pub(super) struct ProfilerDialog {
    pub(super) focus: FocusHandle,
    pub(super) options: Option<ProfilerOptions>,
    pub(super) pending: bool,
    pub(super) selection: Option<&'static str>,
    instance_id: String,
    instance_uuid: String,
    request: Option<Task<()>>,
}

impl ProfilerDialog {
    pub(super) fn ready(&self) -> bool {
        !self.pending
            && self.selection.is_some_and(|key| {
                self.options
                    .as_ref()
                    .is_some_and(|options| options.available(key) && options.selected != key)
            })
    }
}

pub(super) struct ProfilerWait {
    pub(super) prompt_id: String,
    pub(super) name: String,
    pub(super) message: String,
    pub(super) disable: bool,
    pub(super) responding: bool,
    pub(super) error: Option<String>,
}

impl Workspace {
    pub(super) fn open_profiler(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(instance) = self.instances.iter().find(|instance| instance.id == id) else {
            return;
        };
        let params = json!({"instanceId": id, "instanceUuid": instance.uuid});
        let mut dialog = ProfilerDialog {
            focus: cx.focus_handle(),
            options: None,
            pending: true,
            selection: None,
            instance_id: id.to_owned(),
            instance_uuid: instance.uuid.clone(),
            request: None,
        };
        dialog.request = Some(cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("instances.profiler", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<ProfilerOptions>(value).map_err(|e| e.to_string())
                });
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(Dialog::Profiler(dialog)) = &mut workspace.dialog else {
                    return;
                };
                dialog.pending = false;
                match result {
                    Ok(options) => {
                        dialog.selection = CHOICES
                            .iter()
                            .find(|choice| choice.0 == options.selected)
                            .map(|choice| choice.0);
                        dialog.options = Some(options);
                    }
                    Err(error) => workspace.dialog_error = Some(error),
                }
                cx.notify();
            });
        }));
        self.show_dialog(Dialog::Profiler(dialog), cx);
    }

    pub(super) fn submit_profiler(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(Dialog::Profiler(dialog)) = &mut self.dialog else {
            return;
        };
        if !dialog.ready() {
            return;
        }
        let params = json!({
            "instanceId": dialog.instance_id,
            "instanceUuid": dialog.instance_uuid,
            "profiler": dialog.selection,
        });
        self.busy = true;
        self.dialog_error = None;
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = backend.request("instances.profiler", params).await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                match result {
                    Ok(_) => workspace.close_dialog(cx),
                    Err(error) => workspace.dialog_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn respond_to_profiler(
        &mut self,
        launch_id: &str,
        cancel: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(wait) = self
            .sessions
            .iter_mut()
            .find(|session| session.backend_id == launch_id)
            .and_then(|session| session.profiler_wait.as_mut())
        else {
            return;
        };
        if wait.responding {
            return;
        }
        wait.responding = true;
        wait.error = None;
        let response = if cancel {
            "cancel"
        } else if wait.disable {
            "continue_without_profiler"
        } else {
            "continue"
        };
        let params =
            json!({"launchId": launch_id, "promptId": wait.prompt_id, "response": response});
        let launch_id = launch_id.to_owned();
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            if let Err(error) = backend.request("launch.respond", params).await {
                let _ = workspace.update(cx, |workspace, cx| {
                    if let Some(wait) = workspace
                        .sessions
                        .iter_mut()
                        .find(|session| session.backend_id == launch_id)
                        .and_then(|session| session.profiler_wait.as_mut())
                    {
                        wait.responding = false;
                        wait.error = Some(error);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}
