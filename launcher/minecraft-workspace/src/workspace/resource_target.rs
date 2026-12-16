use std::path::PathBuf;

use gpui::{AppContext, Context, Entity, SharedString};
use serde::Deserialize;
use serde_json::json;

use super::{Dialog, TextInput, Workspace};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Target {
    pub name: String,
    pub resource_type: String,
    section: String,
    source_revision: String,
    pub instances: Vec<TargetInstance>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TargetInstance {
    id: String,
    identity: String,
    pub name: String,
    pub game_version: String,
    pub compatible: bool,
    pub available: bool,
}

pub(super) struct ResourceTarget {
    path: PathBuf,
    pub result: Option<Result<Target, String>>,
    pub query: Entity<TextInput>,
    pub selected: Option<usize>,
    pub show_all: bool,
    pub installed: bool,
}

impl ResourceTarget {
    pub fn visible(&self, cx: &Context<Workspace>) -> Vec<(usize, &TargetInstance)> {
        let Some(Ok(target)) = &self.result else {
            return Vec::new();
        };
        let query = self.query.read(cx).value().trim().to_lowercase();
        target
            .instances
            .iter()
            .enumerate()
            .filter(|(_, instance)| {
                (self.show_all || instance.compatible)
                    && instance.name.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn chosen(&self, cx: &Context<Workspace>) -> Option<usize> {
        let candidates = self.visible(cx);
        candidates
            .iter()
            .filter(|(_, instance)| instance.available)
            .map(|(i, _)| *i)
            .find(|index| Some(*index) == self.selected)
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(_, instance)| instance.available)
                    .map(|(index, _)| *index)
            })
    }
}

impl Workspace {
    pub(super) fn handle_resource_open(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.dialog.is_some()
            || self.palette.is_some()
            || self.creation_window.is_some()
        {
            return;
        }
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Ok(raw_url) = self.resource_urls.try_recv() else {
            return;
        };
        if super::is_modrinth_link(&raw_url) {
            if let Err(error) = self.open_modrinth_link(&raw_url, cx) {
                self.report_error(error, cx);
            }
            return;
        }
        let Ok(url) = url::Url::parse(&raw_url) else {
            return;
        };
        if url.scheme() != "file"
            || url.query().is_some()
            || url.fragment().is_some()
            || url.host_str().is_some_and(|host| host != "localhost")
        {
            return;
        }
        let Ok(path) = url.to_file_path() else {
            return;
        };

        let query = cx.new(|cx| {
            TextInput::new("", "Filter instances", cx)
                .inline()
                .accessible_label("Filter instances")
                .accessible_id("resource-target-search")
        });
        cx.observe(&query, |this, _, cx| {
            if let Some(Dialog::ResourceTarget(dialog)) = &mut this.dialog {
                dialog.selected = None;
                cx.notify();
            }
        })
        .detach();
        self.show_dialog(
            Dialog::ResourceTarget(Box::new(ResourceTarget {
                path: path.clone(),
                result: None,
                query: query.clone(),
                selected: None,
                show_all: false,
                installed: false,
            })),
            cx,
        );

        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("instances.resourceTarget", json!({"path": path}))
                .await
                .and_then(|payload| {
                    serde_json::from_value::<Target>(payload).map_err(|error| error.to_string())
                });
            let _ = workspace.update(cx, |workspace, cx| {
                if let Some(Dialog::ResourceTarget(dialog)) = &mut workspace.dialog
                    && dialog.query == query
                {
                    dialog.result = Some(result);
                    workspace.focus_dialog = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn submit_resource_target(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(Dialog::ResourceTarget(dialog)), Some(backend)) =
            (&self.dialog, self.sheep_backend().cloned())
        else {
            return;
        };
        if dialog.installed {
            return;
        }
        let (Some(Ok(target)), Some(index)) = (&dialog.result, dialog.chosen(cx)) else {
            return;
        };
        let instance = &target.instances[index];
        if self
            .sessions
            .iter()
            .any(|session| session.id == instance.id)
        {
            self.report_error(
                "Stop the target instance before importing this resource.".into(),
                cx,
            );
            return;
        }
        let params = json!({
            "section": target.section, "instanceId": instance.id, "targetIdentity": instance.identity,
            "action": "add", "paths": [dialog.path], "sourceRevision": target.source_revision,
        });
        self.busy = true;
        self.dialog_error = None;
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = backend.request("instances.content.update", params).await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                match result {
                    Ok(_) => {
                        if let Some(Dialog::ResourceTarget(dialog)) = &mut workspace.dialog {
                            dialog.installed = true;
                        }
                        workspace.discover_sheep(cx);
                        cx.notify();
                    }
                    Err(error) => workspace.report_error(error, cx),
                };
            });
        })
        .detach();
    }
}

pub(super) fn target_status(text: impl Into<SharedString>) -> impl gpui::IntoElement {
    use gpui::{Role, div, prelude::*};
    let text = text.into();
    div()
        .id("resource-target-status")
        .accessibility_id("resource-target-status")
        .role(Role::Status)
        .aria_label(text.clone())
        .child(text)
}
