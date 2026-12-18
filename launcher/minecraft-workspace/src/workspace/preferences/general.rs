use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{AnyElement, Context, Div, PathPromptOptions, Role, Window, div, prelude::*, px};

use super::{CONSOLE_SETTINGS, Field, Group, PageSpec, Preferences, translate};
use crate::{
    icons::glyph,
    workspace::{
        account_window::hint_below,
        preferences::{color, editor, shell},
        view::reveal::Reveal,
    },
};

pub(in crate::workspace::preferences) const EXTRA_INSTANCE_DIRS: &str = "AdditionalInstanceDirs";
pub(in crate::workspace::preferences) const FOLDER_BUTTON_WIDTH: f32 = 88.;
const FOLDER_ROW_HEIGHT: f32 = 30.;
const FOLDER_ROW_GAP: f32 = 4.;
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
            ],
        },
        Group {
            label: "Folders",
            fields: &[
                Field::Folder("InstanceDir", "Instances", "instances"),
                Field::Folder("CentralModsDir", "Mods", "mods"),
                Field::Folder("IconsDir", "Icons", "icons"),
                Field::Folder("DownloadsDir", "Downloads", ""),
                Field::Folder("SkinsDir", "Skins", "skins"),
                Field::Folder("JavaDir", "Java", "java"),
                Field::Folder("TemplateDir", "Instance templates", "instance-template"),
                Field::Action("open-workspace", "Open Workspace Folder"),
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
                    "Disable game file downloads when creating an instance",
                    true,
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
    for (key, label) in [
        ("NumberOfConcurrentTasks", "Concurrent task limit"),
        ("NumberOfConcurrentDownloads", "Concurrent download limit"),
        ("NetworkRetryLimit", "Network retry limit"),
        ("RequestTimeout", "HTTP timeout"),
    ] {
        let (minimum, maximum) = super::super::numeric_bounds(key).expect("Network numeric bounds");
        if let Some(value) = values.get(key)
            && !value
                .trim()
                .parse::<u32>()
                .is_ok_and(|number| (minimum..=maximum).contains(&number))
        {
            return Err(format!("{label} must be between {minimum} and {maximum}."));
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

fn display_folder_path(value: &str, base: Option<&Path>) -> String {
    if value.is_empty() {
        return String::new();
    }
    let configured = expand_home(value);
    let path = match base {
        Some(base) if !configured.is_absolute() => base.join(configured),
        _ => configured,
    };
    match std::env::home_dir().and_then(|home| path.strip_prefix(home).ok()) {
        Some(relative) => format!("~/{}", relative.display()),
        None => path.to_string_lossy().into_owned(),
    }
}

pub(in crate::workspace::preferences) fn expand_home(value: &str) -> PathBuf {
    let path = Path::new(value);
    if let Ok(relative) = path.strip_prefix("~")
        && let Some(home) = std::env::home_dir()
    {
        home.join(relative)
    } else {
        path.to_owned()
    }
}

pub(in crate::workspace::preferences) struct InstanceFolderAdd {
    open: bool,
    reveal: Reveal,
}

impl Preferences {
    fn folder_base(&self) -> Option<&Path> {
        self.sheep.as_ref().map(|backend| backend.data_directory())
    }

    pub(in crate::workspace::preferences) fn launcher_folder(
        &self,
        key: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        shell::setting_row()
            .child(div().min_w_0().child(translate(label)))
            .child(
                div()
                    .w(gpui::relative(0.70))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.folder_name(format!("preferences-folder/{key}"), &self.get(key, cx)),
                    )
                    .child(Self::browse_folder_button(key, label, cx)),
            )
            .into_any_element()
    }

    pub(in crate::workspace::preferences) fn workspace_folder_row(
        &self,
        label: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = "open-workspace";
        shell::setting_row()
            .child(div().min_w_0().child(translate("Workspace")))
            .child(
                div()
                    .w(gpui::relative(0.70))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.folder_name(
                        "preferences-workspace-folder",
                        &self.launcher.root.to_string_lossy(),
                    ))
                    .child(shell::dropdown_action(
                        editor::button(id, label, true),
                        id,
                        true,
                        false,
                        cx,
                        move |this, window, cx| this.launcher_action(id, window, cx),
                    )),
            )
            .into_any_element()
    }

    fn browse_folder_button(
        key: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        shell::dropdown_action(
            editor::button(key, "Browse…", true)
                .w(px(FOLDER_BUTTON_WIDTH))
                .px_1()
                .aria_label(format!("Browse for {}", translate(label))),
            format!("preferences-folder/{key}/browse"),
            true,
            false,
            cx,
            move |this, window, cx| this.browse_launcher_folder(key, window, cx),
        )
    }

    pub(in crate::workspace::preferences) fn instance_folders(
        &mut self,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut expansion = None;
        if let Some(add) = &mut self.instance_folder_add {
            let progress = add
                .reveal
                .step(add.open, Instant::now(), cx.reduce_motion());
            if !add.open && progress == 0. {
                self.instance_folder_add = None;
            } else {
                expansion = Some((progress, add.open));
                if !add.open || progress < 1. {
                    window.request_animation_frame();
                }
            }
        }

        let add_label = translate("Add instance folder");
        let add = div()
            .id("add-instance-folder")
            .role(Role::Button)
            .aria_label(add_label.clone())
            .aria_expanded(expansion.is_some_and(|(_, open)| open))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded_full()
            .hover(|button| button.bg(color("controls.controlHover")))
            .child(glyph("new-tab", color("window.mutedText").into()).size(px(16.)));
        let add = shell::dropdown_action(
            hint_below(add, add_label),
            "add-instance-folder",
            true,
            false,
            cx,
            |this, _, cx| {
                this.instance_folder_add
                    .get_or_insert_with(|| InstanceFolderAdd {
                        open: true,
                        reveal: Reveal::with_duration(Instant::now(), Duration::from_millis(180)),
                    })
                    .open = true;
                cx.notify();
            },
        )
        .focus_visible(|button| button.rounded_full().bg(color("controls.controlHover")));
        let primary = self.get("InstanceDir", cx);
        let folders = self.extra_instance_folders(cx);
        div()
            .id("preferences-instance-folders")
            .flex()
            .flex_col()
            .when(expansion.is_some_and(|(_, open)| open), |group| {
                group.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.dismiss_instance_folder_add(cx);
                }))
            })
            .child(
                shell::setting_row()
                    .child(div().min_w_0().child(translate("Instances")))
                    .child(
                        div()
                            .w(gpui::relative(0.70))
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .relative()
                            .child(add.absolute().left(px(-38.)))
                            .child(self.folder_name("preferences-instance-folder", &primary))
                            .child(Self::browse_folder_button("InstanceDir", "Instances", cx)),
                    ),
            )
            .children(folders.into_iter().enumerate().map(|(index, folder)| {
                let id = format!("remove-instance-folder/{index}");
                let displayed = display_folder_path(&folder, self.folder_base());
                div().pt(px(FOLDER_ROW_GAP)).flex().justify_end().child(
                    div()
                        .w(gpui::relative(0.70))
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            self.folder_name(
                                format!("preferences-instance-folder/{index}"),
                                &folder,
                            ),
                        )
                        .child(shell::dropdown_action(
                            editor::button(("remove-instance-folder", index), "Remove", true)
                                .w(px(FOLDER_BUTTON_WIDTH))
                                .px_1()
                                .aria_label(format!("Remove {displayed}")),
                            id,
                            true,
                            false,
                            cx,
                            move |this, _, cx| {
                                let mut folders = this.extra_instance_folders(cx);
                                folders.retain(|path| path != &folder);
                                this.set(
                                    EXTRA_INSTANCE_DIRS,
                                    &serde_json::json!(folders).to_string(),
                                    cx,
                                );
                            },
                        )),
                )
            }))
            .when_some(expansion, |group, (progress, open)| {
                group.child(
                    div()
                        .flex_none()
                        .h(px((FOLDER_ROW_HEIGHT + FOLDER_ROW_GAP) * progress))
                        .pt(px(FOLDER_ROW_GAP * progress))
                        .overflow_hidden()
                        .child(
                            div()
                                .ml_auto()
                                .w(gpui::relative(0.70))
                                .h(px(FOLDER_ROW_HEIGHT))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .child(shell::dropdown_action(
                                    editor::button(
                                        "choose-instance-folder",
                                        "Choose Folder…",
                                        open,
                                    ),
                                    "choose-instance-folder",
                                    open,
                                    false,
                                    cx,
                                    |this, _, cx| {
                                        this.choose_launcher_folder(EXTRA_INSTANCE_DIRS, cx)
                                    },
                                ))
                                .child(shell::dropdown_action(
                                    editor::button("cancel-instance-folder", "Cancel", open),
                                    "cancel-instance-folder",
                                    open,
                                    false,
                                    cx,
                                    |this, _, cx| {
                                        this.dismiss_instance_folder_add(cx);
                                    },
                                )),
                        ),
                )
            })
            .into_any_element()
    }

    pub(in crate::workspace::preferences) fn folder_name(
        &self,
        id: impl Into<gpui::SharedString>,
        folder: &str,
    ) -> gpui::Stateful<Div> {
        let displayed = display_folder_path(folder, self.folder_base());
        let name = Path::new(&displayed)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&displayed);
        Self::path_name(id, &displayed, name)
    }

    pub(in crate::workspace::preferences) fn path_name(
        id: impl Into<gpui::SharedString>,
        displayed: &str,
        name: &str,
    ) -> gpui::Stateful<Div> {
        let id = id.into();
        hint_below(
            div()
                .id(id.clone())
                .accessibility_id(id)
                .role(Role::Group)
                .aria_label(name.to_owned())
                .aria_description(displayed.to_owned())
                .flex()
                .flex_1()
                .min_w_0()
                .h(px(FOLDER_ROW_HEIGHT))
                .px_2()
                .items_center()
                .gap_2()
                .rounded(px(6.))
                .border_1()
                .border_color(color("controls.insetBorder"))
                .bg(color("controls.insetInput"))
                .child(
                    glyph("folder", color("window.mutedText").into())
                        .size(px(16.))
                        .flex_none(),
                )
                .child(div().min_w_0().truncate().child(name.to_owned())),
            displayed.to_owned().into(),
        )
    }

    pub(in crate::workspace::preferences) fn dismiss_instance_folder_add(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(add) = &mut self.instance_folder_add
            && add.open
        {
            add.open = false;
            cx.notify();
            return true;
        }
        false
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
        let configured = expand_home(&value);
        let directory = if configured.is_absolute() {
            configured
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
                self.operation_error = Some(error.to_string());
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
            let path = match reply.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let _ = view.update(cx, |view, cx| {
                if let Some(path) = path {
                    view.set_launcher_folder(key, path, cx);
                } else if key == EXTRA_INSTANCE_DIRS {
                    view.dismiss_instance_folder_add(cx);
                }
            });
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
            self.operation_error =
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
            self.operation_error = Some("This instance folder is already in the list.".into());
            cx.notify();
            return;
        }
        self.instance_folder_add = None;
        folders.push(selection.to_owned());
        self.set(
            EXTRA_INSTANCE_DIRS,
            &serde_json::json!(folders).to_string(),
            cx,
        );
    }
}
