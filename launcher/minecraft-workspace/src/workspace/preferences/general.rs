use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use gpui::{AnyElement, Context, PathPromptOptions, Window, div, prelude::*};

use super::{CONSOLE_SETTINGS, Field, Group, PageSpec, Preferences, translate};
use crate::workspace::preferences::{editor, shell};

const EXTRA_INSTANCE_DIRS: &str = "AdditionalInstanceDirs";
const RELEASE: &str = r#"["release"]"#;
const RELEASE_AND_BETA: &str = r#"["release", "beta"]"#;

pub(in crate::workspace::preferences) static LAUNCHER_PAGE: PageSpec = PageSpec {
    label: "General",
    icon: "manage",
    sections: &[
        Group {
            label: "Workspace",
            fields: &[
                Field::Choice(
                    "InstSortMode",
                    "Sort instances by",
                    "Name",
                    &[
                        ("Name", "Name"),
                        ("LastLaunch", "Last launched"),
                        ("Playtime", "Playtime"),
                    ],
                ),
                Field::Toggle(
                    "EditInstanceOnDoubleClick",
                    "Open the instance editor on double-click",
                    false,
                ),
                Field::Choice(
                    "InstRenamingMode",
                    "When renaming an instance",
                    "AskEverytime",
                    &[
                        ("AskEverytime", "Ask what to do"),
                        ("PhysicalDir", "Always rename folder"),
                        ("MetadataOnly", "Never rename folder"),
                    ],
                ),
                Field::Action("open-workspace", "Open Workspace Folder"),
            ],
        },
        Group {
            label: "Folders",
            fields: &[
                Field::Folder("InstanceDir", "Instances", "instances"),
                Field::Text(EXTRA_INSTANCE_DIRS, "Additional Instance Folders", "[]"),
                Field::Folder("CentralModsDir", "Mods", "mods"),
                Field::Folder("IconsDir", "Icons", "icons"),
                Field::Folder("DownloadsDir", "Downloads", ""),
                Field::Folder("SkinsDir", "Skins", "skins"),
                Field::Folder("JavaDir", "Java", "java"),
                Field::Folder("TemplateDir", "Instance templates", "instance-template"),
            ],
        },
        Group {
            label: "Mods and Modpacks",
            fields: &[
                Field::Toggle(
                    "DownloadsDirWatchRecursive",
                    "Check subfolders for blocked mods",
                    false,
                ),
                Field::Toggle(
                    "MoveModsFromDownloadsDir",
                    "Move blocked mods instead of copying them",
                    false,
                ),
                Field::Toggle("ModMetadataDisabled", "Disable mod metadata", false),
                Field::Toggle(
                    "ModDependenciesDisabled",
                    "Disable automatic mod dependencies",
                    false,
                ),
                Field::Toggle("ShowModIncompat", "Show incompatible mods", false),
                Field::Toggle(
                    "SkipModpackUpdatePrompt",
                    "Skip modpack update prompts",
                    false,
                ),
                Field::Toggle(
                    "DownloadGameFilesDuringInstanceCreation",
                    "Download game files when creating an instance",
                    false,
                ),
                Field::Choice(
                    "ModUpdateReleaseTypes",
                    "Mod update channels",
                    "[]",
                    &[
                        ("[]", "Release, beta, and alpha"),
                        (RELEASE, "Release"),
                        (RELEASE_AND_BETA, "Release and beta"),
                    ],
                ),
            ],
        },
        Group {
            label: "Network",
            fields: &[
                Field::Number("NumberOfConcurrentTasks", "Concurrent task limit", "10"),
                Field::Number(
                    "NumberOfConcurrentDownloads",
                    "Concurrent download limit",
                    "6",
                ),
                Field::Number("NetworkRetryLimit", "Network retry limit", "2"),
                Field::Number("RequestTimeout", "HTTP timeout (seconds)", "15"),
            ],
        },
        CONSOLE_SETTINGS,
    ],
};

pub(in crate::workspace::preferences) fn normalize_preferences(
    values: &mut BTreeMap<&'static str, String>,
) {
    if let Some(value) = values.get_mut("ModUpdateReleaseTypes") {
        let types: Vec<String> = serde_json::from_str(value).unwrap_or_default();
        let release = types
            .iter()
            .any(|kind| kind.eq_ignore_ascii_case("release"));
        let beta = types.iter().any(|kind| kind.eq_ignore_ascii_case("beta"));
        *value = match (types.len(), release, beta) {
            (1, true, false) => RELEASE,
            (2, true, true) => RELEASE_AND_BETA,
            _ => "[]",
        }
        .to_owned();
    }
}

pub(super) fn validate(values: &BTreeMap<&'static str, String>) -> Result<(), String> {
    for (key, minimum, label) in [
        ("NumberOfConcurrentTasks", 1, "Concurrent task limit"),
        (
            "NumberOfConcurrentDownloads",
            1,
            "Concurrent download limit",
        ),
        ("NetworkRetryLimit", 0, "Network retry limit"),
        ("RequestTimeout", 0, "HTTP timeout"),
    ] {
        if let Some(value) = values.get(key)
            && !value
                .trim()
                .parse::<u32>()
                .is_ok_and(|number| (minimum..=99).contains(&number))
        {
            return Err(format!("{label} must be between {minimum} and 99."));
        }
    }
    for field in LAUNCHER_PAGE.sections.iter().flat_map(|group| group.fields) {
        if let Field::Folder(key, label, _) = *field
            && let Some(value) = values.get(key)
            && (value.trim().is_empty() || value.contains('\0'))
        {
            return Err(format!("Enter a folder path for {}.", translate(label)));
        }
    }
    Ok(())
}

impl Preferences {
    pub(in crate::workspace::preferences) fn launcher_folder(
        &self,
        key: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let field = shell::setting_row()
            .child(div().min_w_0().child(translate(label)))
            .child(
                div()
                    .w(gpui::relative(0.70))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.inputs[key].clone()))
                    .child(shell::dropdown_action(
                        editor::button(key, "Browse…", true)
                            .aria_label(format!("Browse for {}", translate(label))),
                        format!("preferences-folder/{key}/browse"),
                        true,
                        false,
                        cx,
                        move |this, window, cx| this.browse_launcher_folder(key, window, cx),
                    )),
            );
        div()
            .child(field)
            .when(key == "InstanceDir", |row| {
                let guidance = self.sheep.as_ref().map_or_else(
                    || "Keep instance folders inside the Sheep Launcher data folder.".to_owned(),
                    |backend| {
                        format!(
                            "Keep instance folders inside {}.",
                            backend.data_directory().display()
                        )
                    },
                );
                row.child(
                    div()
                        .pb_1()
                        .text_xs()
                        .text_color(crate::workspace::theme::color("controls.secondary"))
                        .child(guidance),
                )
            })
            .into_any_element()
    }

    pub(in crate::workspace::preferences) fn additional_instance_folders(
        &self,
        cx: &Context<Self>,
    ) -> AnyElement {
        let folders = self.extra_instance_folders(cx);
        div()
            .flex()
            .flex_col()
            .child(
                shell::setting_row()
                    .child(translate("Additional Instance Folders"))
                    .child(
                        editor::button("add-instance-folder", "Add Folder…", true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.choose_launcher_folder(EXTRA_INSTANCE_DIRS, cx);
                            }),
                        ),
                    ),
            )
            .children(folders.into_iter().enumerate().map(|(index, folder)| {
                shell::setting_row()
                    .child(div().min_w_0().truncate().child(folder.clone()))
                    .child(
                        editor::button(("remove-instance-folder", index), "Remove", true)
                            .aria_label(format!("Remove {folder}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let mut folders = this.extra_instance_folders(cx);
                                folders.retain(|path| path != &folder);
                                this.set(
                                    EXTRA_INSTANCE_DIRS,
                                    &serde_json::json!(folders).to_string(),
                                    cx,
                                );
                            })),
                    )
            }))
            .into_any_element()
    }

    fn extra_instance_folders(&self, cx: &Context<Self>) -> Vec<String> {
        serde_json::from_str(&self.get(EXTRA_INSTANCE_DIRS, cx)).unwrap_or_default()
    }

    fn browse_launcher_folder(
        &mut self,
        key: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.get(key, cx);
        let configured = Path::new(&value);
        let directory = if configured.is_absolute() {
            configured.to_owned()
        } else if let Some(backend) = &self.sheep {
            backend.data_directory().join(configured)
        } else {
            self.choose_launcher_folder(key, cx);
            return;
        };
        let Some(start) = directory.ancestors().find(|path| path.is_dir()) else {
            self.choose_launcher_folder(key, cx);
            return;
        };
        match crate::macos::pick_directory_in(window, start) {
            Ok(reply) => {
                cx.spawn(async move |view, cx| {
                    if let Ok(paths) = reply.recv().await
                        && let Some(path) = paths.into_iter().next()
                    {
                        let _ = view.update(cx, |view, cx| view.set_launcher_folder(key, path, cx));
                    }
                })
                .detach();
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                cx.notify();
            }
        }
    }

    fn choose_launcher_folder(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let reply = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(paths))) = reply.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let _ = view.update(cx, |view, cx| view.set_launcher_folder(key, path, cx));
            }
        })
        .detach();
    }

    fn set_launcher_folder(&mut self, key: &'static str, path: PathBuf, cx: &mut Context<Self>) {
        let base = self.sheep.as_ref().map(|backend| backend.data_directory());
        let selection = base
            .and_then(|base| path.strip_prefix(base).ok())
            .unwrap_or(&path);
        let selection = if selection.as_os_str().is_empty() {
            Path::new(".")
        } else {
            selection
        };
        let Some(selection) = selection.to_str() else {
            self.notice =
                Some("Choose a folder with a name that can be represented in UTF-8.".into());
            cx.notify();
            return;
        };
        if key != EXTRA_INSTANCE_DIRS {
            self.set(key, selection, cx);
            return;
        }
        let mut folders = self.extra_instance_folders(cx);
        let matches_selection = |folder: &str| {
            let folder = Path::new(folder);
            base.map_or_else(|| folder == path, |base| base.join(folder) == path)
        };
        if folders.iter().any(|folder| matches_selection(folder))
            || matches_selection(&self.get("InstanceDir", cx))
        {
            self.notice = Some("This instance folder is already in the list.".into());
            cx.notify();
            return;
        }
        folders.push(selection.to_owned());
        self.set(
            EXTRA_INSTANCE_DIRS,
            &serde_json::json!(folders).to_string(),
            cx,
        );
    }
}
