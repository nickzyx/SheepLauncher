use gpui::{AppContext, Context, FocusHandle};
use serde_json::json;

use super::{Dialog, TextInput, Workspace};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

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

pub(super) struct Selection {
    pub(super) files: Vec<String>,
    pub(super) nodes: Vec<(String, Range<usize>)>,
    pub(super) selected: BTreeSet<String>,
    expanded: BTreeSet<String>,
}

impl Selection {
    fn new(mut files: Vec<String>) -> Self {
        files.sort_unstable();
        files.dedup();
        let mut nodes = BTreeMap::<String, Range<usize>>::new();
        for (index, path) in files.iter().enumerate() {
            for end in path
                .match_indices('/')
                .map(|(slash, _)| slash + 1)
                .chain(std::iter::once(path.len()))
            {
                nodes
                    .entry(path[..end].to_owned())
                    .and_modify(|range| range.end = index + 1)
                    .or_insert(index..index + 1);
            }
        }
        Self {
            selected: files.iter().cloned().collect(),
            files,
            nodes: nodes.into_iter().collect(),
            expanded: BTreeSet::new(),
        }
    }

    pub(super) fn visible(&self, path: &str) -> bool {
        path.trim_end_matches('/')
            .match_indices('/')
            .all(|(slash, _)| self.expanded.contains(&path[..=slash]))
    }

    pub(super) fn expanded(&self, path: &str) -> bool {
        self.expanded.contains(path)
    }

    pub(super) fn set_expanded(&mut self, index: usize, expanded: bool) {
        let (path, _) = &self.nodes[index];
        if expanded {
            self.expanded.insert(path.clone());
        } else {
            self.expanded.remove(path);
        }
    }

    pub(super) fn toggle_selected(&mut self, index: usize) {
        let files = &self.files[self.nodes[index].1.clone()];
        if files.iter().all(|file| self.selected.contains(file)) {
            for file in files {
                self.selected.remove(file);
            }
        } else {
            self.selected.extend(files.iter().cloned());
        }
    }
}

pub(super) struct ExportDialog {
    pub(super) format: &'static str,
    pub(super) version: gpui::Entity<TextInput>,
    pub(super) author: gpui::Entity<TextInput>,
    pub(super) references: bool,
    pub(super) selection: Option<Selection>,
    loading: bool,
    id: String,
    pub(super) name: String,
    pub(super) focus: FocusHandle,
    pub(super) contents: [bool; CATEGORIES.len()],
    writing: bool,
}

impl ExportDialog {
    fn categories(&self) -> serde_json::Map<String, serde_json::Value> {
        CATEGORIES
            .iter()
            .zip(self.contents)
            .map(|(category, included)| (category.key.to_owned(), json!(included)))
            .collect()
    }

    pub(super) fn status(&self) -> &'static str {
        if self.loading {
            "Reading selected folders…"
        } else if self.writing {
            "Exporting instance…"
        } else {
            "Choosing an archive destination…"
        }
    }
}

impl Workspace {
    pub(super) fn change_export(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ExportDialog),
    ) {
        if !self.busy
            && let Some(Dialog::Export(export)) = &mut self.dialog
        {
            change(export);
            self.dialog_error = None;
            cx.notify();
        }
    }

    pub(super) fn open_instance_export(
        &mut self,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let version = cx.new(|cx| {
            TextInput::new("1.0.0", "Pack version", cx)
                .accessible_id("export-version")
                .accessible_label(super::preferences::translate("Pack version"))
        });
        let author = cx.new(|cx| {
            TextInput::new("", "Author", cx)
                .accessible_id("export-author")
                .accessible_label(super::preferences::translate("Pack author"))
        });
        self.show_dialog(
            Dialog::Export(ExportDialog {
                id,
                name,
                version,
                author,
                format: "instance",
                references: false,
                selection: None,
                loading: false,
                focus: cx.focus_handle(),
                contents: CATEGORIES.map(|category| category.included_by_default),
                writing: false,
            }),
            cx,
        );
    }

    pub(super) fn preview_export(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(backend) = self.sheep_backend().cloned() else {
            self.report_error("The Sheep backend is unavailable.".into(), cx);
            return;
        };
        let Some(Dialog::Export(export)) = &mut self.dialog else {
            return;
        };
        if export.selection.take().is_some() {
            self.dialog_error = None;
            cx.notify();
            return;
        }
        let params = json!({"instanceId":export.id,"options":export.categories(),"preview":true});
        self.busy = true;
        self.dialog_error = None;
        export.loading = true;
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("instances.export", params)
                .await
                .and_then(|response| {
                    serde_json::from_value::<Vec<String>>(response["files"].clone())
                        .map_err(|_| "Could not read the export file list.".to_string())
                });
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                if let Some(Dialog::Export(export)) = &mut workspace.dialog {
                    export.loading = false;
                    match result {
                        Ok(files) => export.selection = Some(Selection::new(files)),
                        Err(error) => workspace.dialog_error = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
        let extension = if export.format == "modrinth" {
            "mrpack"
        } else {
            "zip"
        };
        let filename = format!(
            "{}.{extension}",
            if name.is_empty() { "Instance" } else { &name }
        );
        let prompt = cx.prompt_for_new_path(&directory, Some(&filename));
        let id = export.id.clone();
        let mut options = export.categories();
        options.insert("format".into(), json!(export.format));
        if export.format != "instance" {
            options.insert("version".into(), json!(export.version.read(cx).value()));
        }
        if export.format == "curseforge" {
            options.insert("author".into(), json!(export.author.read(cx).value()));
            options.insert("references".into(), json!(export.references));
        }
        if let Some(selection) = &export.selection {
            options.insert("selected".into(), json!(selection.selected));
        }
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
                        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
                    {
                        path.as_mut_os_string().push(format!(".{extension}"));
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
                        Err("The archive filename must be valid UTF-8.".into())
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
