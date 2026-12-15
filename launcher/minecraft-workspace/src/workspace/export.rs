use gpui::{Context, FocusHandle};
use serde_json::json;

use super::{Dialog, Workspace};

pub(super) struct ExportCategory {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) paths: &'static str,
    key: &'static str,
    included_by_default: bool,
}

pub(super) const CATEGORIES: [ExportCategory; 7] = [
    ExportCategory {
        id: "export-instance-mods",
        label: "Mods",
        paths: "mods, coremods, nilmods, bin/modpack.jar, bin/version.json",
        key: "mods",
        included_by_default: true,
    },
    ExportCategory {
        id: "export-instance-config",
        label: "Mod configuration and scripts",
        paths: "config, defaultconfigs, scripts, kubejs",
        key: "config",
        included_by_default: true,
    },
    ExportCategory {
        id: "export-instance-resource-packs",
        label: "Resource packs",
        paths: "resourcepacks, texturepacks",
        key: "resourcePacks",
        included_by_default: true,
    },
    ExportCategory {
        id: "export-instance-shader-packs",
        label: "Shader packs",
        paths: "shaderpacks",
        key: "shaderPacks",
        included_by_default: true,
    },
    ExportCategory {
        id: "export-instance-pack-data",
        label: "Modpack data",
        paths: "datapacks, fancymenu_data, resources, asm",
        key: "packData",
        included_by_default: true,
    },
    ExportCategory {
        id: "export-instance-saves",
        label: "World saves",
        paths: "saves",
        key: "saves",
        included_by_default: false,
    },
    ExportCategory {
        id: "export-instance-game-options",
        label: "Game options",
        paths: "options.txt",
        key: "gameOptions",
        included_by_default: false,
    },
];

pub(super) struct ExportDialog {
    id: String,
    pub(super) name: String,
    pub(super) focus: FocusHandle,
    pub(super) contents: [bool; CATEGORIES.len()],
    writing: bool,
}

impl ExportDialog {
    pub(super) fn status(&self) -> &'static str {
        if self.writing {
            "Exporting instance…"
        } else {
            "Choosing a ZIP destination…"
        }
    }
}

impl Workspace {
    pub(super) fn open_instance_export(
        &mut self,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.show_dialog(
            Dialog::Export(ExportDialog {
                id,
                name,
                focus: cx.focus_handle(),
                contents: CATEGORIES.map(|category| category.included_by_default),
                writing: false,
            }),
            cx,
        );
    }

    pub(super) fn submit_export(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Export(export)) = &self.dialog else {
            return;
        };
        let Some(backend) = self.sheep_backend().cloned() else {
            self.report_error("The Sheep backend is unavailable.".into(), cx);
            return;
        };
        #[allow(deprecated)]
        let Some(directory) = std::env::home_dir() else {
            self.report_error("Couldn’t find your home folder.".into(), cx);
            return;
        };
        let name = export
            .name
            .replace(['/', ':'], "-")
            .trim_matches(|character: char| character == '.' || character.is_whitespace())
            .to_owned();
        let filename = if name.is_empty() {
            "Instance.zip".to_owned()
        } else {
            format!("{name}.zip")
        };
        let prompt = cx.prompt_for_new_path(&directory, Some(&filename));
        let id = export.id.clone();
        let options: serde_json::Map<_, _> = CATEGORIES
            .iter()
            .zip(export.contents)
            .map(|(category, included)| (category.key.to_owned(), json!(included)))
            .collect();
        self.busy = true;
        self.dialog_error = None;
        self.launcher_error = None;
        self.notice = None;
        cx.notify();

        cx.spawn(async move |workspace, cx| {
            let path = match prompt.await {
                Ok(Ok(path)) => Ok(path),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err("Couldn’t open the save panel.".into()),
            };
            let result = match path {
                Ok(Some(mut path)) => {
                    if !path
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
                    {
                        path.as_mut_os_string().push(".zip");
                    }
                    if let Some(path) = path.to_str() {
                        if workspace
                            .update(cx, |workspace, cx| {
                                if let Some(Dialog::Export(export)) = &mut workspace.dialog {
                                    export.writing = true;
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            return;
                        }
                        backend
                            .request(
                                "instances.export",
                                json!({
                                    "instanceId": id,
                                    "path": path,
                                    "options": options,
                                }),
                            )
                            .await
                            .map(|_| true)
                    } else {
                        Err("The ZIP filename must be valid UTF-8.".into())
                    }
                }
                Ok(None) => Ok(false),
                Err(error) => Err(error),
            };
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                if let Some(Dialog::Export(export)) = &mut workspace.dialog {
                    export.writing = false;
                }
                match result {
                    Ok(true) => {
                        workspace.close_dialog(cx);
                        workspace.notice =
                            Some(super::preferences::translate("Instance exported.").to_string());
                    }
                    Ok(false) => {}
                    Err(error) => workspace.report_error(error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
