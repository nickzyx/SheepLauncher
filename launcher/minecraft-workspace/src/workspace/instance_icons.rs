use gpui::{Context, FocusHandle, ImageSource, PathPromptOptions, ScrollHandle};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Dialog, Workspace, preferences::translate};
use crate::{backend::CustomIcon, client::Instance};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IconCatalog {
    icons: Vec<CustomIcon>,
    first_imported: Option<String>,
}

pub(super) struct IconDialog {
    pub(super) instance: Instance,
    pub(super) scroll: ScrollHandle,
    pub(super) tab_scroll: ScrollHandle,
    pub(super) custom_scroll: ScrollHandle,
    pub(super) focus: FocusHandle,
    pub(super) custom: Vec<CustomIcon>,
    pub(super) highlighted: Option<String>,
    pub(super) loading: bool,
    pub(super) status: Option<&'static str>,
}

impl Workspace {
    pub(super) fn open_instance_icons(&mut self, instance: Instance, cx: &mut Context<Self>) {
        self.show_dialog(
            Dialog::Icon(Box::new(IconDialog {
                instance,
                scroll: ScrollHandle::new(),
                tab_scroll: ScrollHandle::new(),
                custom_scroll: ScrollHandle::new(),
                focus: cx.focus_handle(),
                custom: Vec::new(),
                highlighted: None,
                loading: false,
                status: None,
            })),
            cx,
        );
        self.request_instance_icons("instances.icons.list", json!({}), cx);
    }

    pub(super) fn choose_instance_icon_files(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Icon(picker)) = &self.dialog else {
            return;
        };
        if self.busy || picker.loading || self.sheep_backend().is_none() {
            return;
        }
        self.busy = true;
        let picker_focus = picker.focus.clone();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(translate("Add Icons")),
        });
        cx.spawn(async move |workspace, cx| {
            let result = prompt.await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                if !matches!(&workspace.dialog, Some(Dialog::Icon(picker)) if picker.focus == picker_focus) {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        let paths = paths.iter().map(|path| path.to_str()).collect::<Option<Vec<_>>>();
                        if let Some(paths) = paths {
                            workspace.request_instance_icons("instances.icons.import", json!({"paths": paths}), cx);
                        } else {
                            workspace.report_error("Choose files with UTF-8 paths.".into(), cx);
                        }
                    }
                    Ok(Ok(_)) => cx.notify(),
                    _ => workspace.report_error("Couldn’t open the icon file picker.".into(), cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn remove_highlighted_instance_icon(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Icon(picker)) = &self.dialog
            && let Some(key) = &picker.highlighted
        {
            self.request_instance_icons("instances.icons.remove", json!({"icon": key}), cx);
        }
    }

    pub(super) fn use_highlighted_instance_icon(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Icon(picker)) = &self.dialog
            && let Some(key) = &picker.highlighted
            && !picker.loading
            && !picker.instance.locked
            && self.session_for(&picker.instance.id).is_none()
        {
            self.mutate_sheep(
                "instances.icon",
                json!({"instanceId": picker.instance.id, "icon": key}),
                false,
                cx,
            );
        }
    }

    fn request_instance_icons(
        &mut self,
        method: &'static str,
        params: Value,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep_backend().cloned() else {
            self.report_error("The Sheep backend is unavailable.".into(), cx);
            return;
        };
        let Some(Dialog::Icon(picker)) = &mut self.dialog else {
            return;
        };
        if self.busy || picker.loading {
            return;
        }
        let updating = method != "instances.icons.list";
        self.busy = updating;
        picker.loading = true;
        picker.status = None;
        self.dialog_error = None;
        let focus = picker.focus.clone();
        cx.spawn(async move |workspace, cx| {
            let result = backend.request(method, params).await.and_then(|value| {
                serde_json::from_value::<IconCatalog>(value)
                    .map_err(|_| "The launcher returned an invalid icon list.".to_owned())
            });
            let _ = workspace.update(cx, |workspace, cx| {
                if updating {
                    workspace.busy = false;
                }
                let Some(Dialog::Icon(picker)) = &mut workspace.dialog else {
                    return;
                };
                if picker.focus != focus {
                    return;
                }
                picker.loading = false;
                match result {
                    Ok(catalog) => {
                        if let Some(store) = &mut workspace.launcher {
                            store.set_custom_icons(&catalog.icons);
                        }
                        for icon in &picker.custom {
                            if !catalog
                                .icons
                                .iter()
                                .any(|available| available.path == icon.path)
                            {
                                ImageSource::from(icon.path.as_path()).remove_asset(cx);
                            }
                        }
                        let selected = catalog
                            .first_imported
                            .or_else(|| picker.highlighted.clone())
                            .or_else(|| {
                                (method == "instances.icons.list")
                                    .then(|| picker.instance.icon_key.clone())
                            });
                        picker.highlighted = selected
                            .filter(|key| catalog.icons.iter().any(|icon| icon.key == *key));
                        picker.custom = catalog.icons;
                        if let Some(index) = picker
                            .custom
                            .iter()
                            .position(|icon| Some(&icon.key) == picker.highlighted.as_ref())
                        {
                            picker.custom_scroll.scroll_to_item(index);
                        }
                        picker.status = match method {
                            "instances.icons.import" => Some("Imported icons ready to use."),
                            "instances.icons.remove" => Some("Custom icon moved to the Trash."),
                            _ => None,
                        };
                    }
                    Err(error) => workspace.dialog_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
