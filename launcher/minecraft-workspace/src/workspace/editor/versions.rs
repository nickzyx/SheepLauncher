mod managed;

use std::{collections::BTreeMap, ops::Range, path::PathBuf, time::Duration};

use gpui::{
    AccessibleAction, Context, Div, Entity, FontWeight, KeyDownEvent, PathPromptOptions,
    PromptLevel, Role, ScrollHandle, SharedString, Toggled, UniformListScrollHandle, Window, div,
    point, prelude::*, px, uniform_list,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Editor, button, color, primary, with_scrollbar};
use crate::workspace::input::TextInput;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Component {
    uid: String,
    name: String,
    version: String,
    enabled: bool,
    custom: bool,
    changeable: bool,
    removable: bool,
    toggleable: bool,
    customizable: bool,
    revertible: bool,
    move_up: bool,
    move_down: bool,
    override_path: Option<PathBuf>,
    #[serde(default)]
    problems: Vec<ComponentProblem>,
}

#[derive(Deserialize)]
struct ComponentProblem {
    severity: ProblemSeverity,
    description: String,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
enum ProblemSeverity {
    Warning,
    Error,
}

impl ProblemSeverity {
    fn label(self) -> &'static str {
        match self {
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }
    fn color_role(self) -> &'static str {
        match self {
            Self::Warning => "window.warning",
            Self::Error => "window.danger",
        }
    }
}

impl Component {
    fn severity(&self) -> Option<ProblemSeverity> {
        self.problems.iter().map(|problem| problem.severity).max()
    }

    fn status(&self) -> &'static str {
        if !self.enabled {
            "Disabled"
        } else if self.custom {
            "Custom"
        } else {
            ""
        }
    }

    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [
                self.name.as_str(),
                self.uid.as_str(),
                self.version.as_str(),
                self.status(),
            ]
            .into_iter()
            .any(|field| field.to_lowercase().contains(query))
    }
}

#[derive(Deserialize)]
struct Loader {
    uid: String,
    name: String,
}

#[derive(Deserialize)]
struct ManagedPack {
    name: String,
    version: String,
    #[serde(rename = "type")]
    platform: String,
    homepage: Option<String>,
}

#[derive(Deserialize)]
struct Profile {
    warning: Option<String>,
    components: Vec<Component>,
    loaders: Vec<Loader>,
    pack: Option<ManagedPack>,
}

#[derive(Clone, Deserialize)]
struct Choice {
    version: String,
    #[serde(rename = "type")]
    kind: String,
    recommended: bool,
}

impl Choice {
    fn matches(&self, query: &str) -> bool {
        self.version.to_ascii_lowercase().contains(query)
            || self.kind.to_ascii_lowercase().contains(query)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    choices: Vec<Choice>,
    recommended_for_minecraft: Option<String>,
}

struct Picker {
    uid: String,
    name: String,
    install: bool,
    choices: Vec<Choice>,
    selected: Option<String>,
    recommended_for_minecraft: Option<String>,
}

enum ReloadState {
    Running,
    Complete,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileRequest {
    Snapshot,
    Open,
    Reload,
}

enum DownloadState {
    Running { message: String, cancelling: bool },
    Complete,
    Cancelled,
    Failed(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoaderConflict {
    uid: String,
    name: String,
    version: String,
    can_disable: bool,
    can_uninstall: bool,
}

#[derive(Deserialize)]
struct LoaderInstallPreview {
    revision: String,
    conflicts: Vec<LoaderConflict>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConflictAction {
    Keep,
    Disable,
    Uninstall,
}

impl ConflictAction {
    const ALL: [Self; 3] = [Self::Keep, Self::Disable, Self::Uninstall];

    fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep",
            Self::Disable => "Disable",
            Self::Uninstall => "Uninstall",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Disable => "disable",
            Self::Uninstall => "uninstall",
        }
    }

    fn allowed(self, conflict: &LoaderConflict) -> bool {
        match self {
            Self::Keep => true,
            Self::Disable => conflict.can_disable,
            Self::Uninstall => conflict.can_uninstall,
        }
    }
}

struct LoaderConflictPrompt {
    revision: String,
    conflicts: Vec<LoaderConflict>,
    actions: BTreeMap<String, ConflictAction>,
}

#[derive(Clone, Copy)]
enum LocalVersionAction {
    Empty,
    Json,
    JarMod,
    Replacement,
    Agent,
}

impl LocalVersionAction {
    const ALL: [Self; 5] = [
        Self::Empty,
        Self::Json,
        Self::JarMod,
        Self::Replacement,
        Self::Agent,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Empty => "Add Empty Component…",
            Self::Json => "Import Component JSON…",
            Self::JarMod => "Add to Minecraft JAR…",
            Self::Replacement => "Replace Minecraft JAR…",
            Self::Agent => "Add Java Agent…",
        }
    }

    fn rpc(self) -> &'static str {
        match self {
            Self::Empty => "add-empty",
            Self::Json => "import-json",
            Self::JarMod => "add-jar-mod",
            Self::Replacement => "replace-jar",
            Self::Agent => "add-agent",
        }
    }

    fn file_prompt(self) -> &'static str {
        match self {
            Self::Empty => unreachable!("empty components are created without a file"),
            Self::Json => "Choose a local Prism component JSON file",
            Self::JarMod => "Choose a local JAR mod",
            Self::Replacement => "Choose a replacement Minecraft JAR",
            Self::Agent => "Choose a local Java agent JAR",
        }
    }

    fn effect(self) -> &'static str {
        match self {
            Self::Empty => unreachable!("empty components are created without a file"),
            Self::Json => {
                "This component can change how Minecraft starts. Import it only if you trust its source."
            }
            Self::JarMod => {
                "This JAR can change the code that runs in Minecraft. Add it only if you trust its source."
            }
            Self::Replacement => {
                "This JAR will run in place of the Minecraft client. Use it only if you trust its source."
            }
            Self::Agent => {
                "This Java agent runs before Minecraft starts and can modify it. Add it only if you trust its source."
            }
        }
    }
}

pub(super) struct Versions {
    profile: Option<Profile>,
    pack_picker: Option<managed::PackPicker>,
    selected: Option<String>,
    picker: Option<Picker>,
    conflict_prompt: Option<LoaderConflictPrompt>,
    component_search: Entity<TextInput>,
    component_query: String,
    search: Entity<TextInput>,
    empty_form: bool,
    empty_name: Entity<TextInput>,
    empty_uid: Entity<TextInput>,
    scroll: ScrollHandle,
    catalog_scroll: UniformListScrollHandle,
    busy: bool,
    notice: Option<String>,
    folder_opening: bool,
    folder_error: Option<String>,
    reload_state: Option<ReloadState>,
    download: Option<DownloadState>,
    download_poll: Option<gpui::Task<()>>,
}

impl Versions {
    pub(super) fn new(cx: &mut Context<Editor>) -> Self {
        let component_search = cx.new(|cx| {
            TextInput::new("", "Search installed components", cx)
                .accessible_label("Search installed components")
                .accessible_id("instance-version-component-search")
        });
        cx.observe(&component_search, |editor, input, cx| {
            let input = input.read(cx);
            if input.is_composing() {
                return;
            }
            let query = input.value().to_lowercase();
            if editor.versions.component_query != query {
                editor.versions.component_query = query;
                editor.versions.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        })
        .detach();
        let search = cx.new(|cx| {
            TextInput::new("", "Search versions", cx)
                .inline()
                .accessible_label("Search versions")
                .accessible_id("instance-version-catalog-search")
        });
        cx.observe(&search, |editor, _, cx| {
            if editor.versions.search.read(cx).is_composing() {
                return;
            }
            editor
                .versions
                .catalog_scroll
                .scroll_to_item(0, gpui::ScrollStrategy::Top);
            cx.notify();
        })
        .detach();
        let empty_name = cx
            .new(|cx| TextInput::new("", "Component name", cx).accessible_label("Component name"));
        let empty_uid = cx.new(|cx| {
            TextInput::new("", "Component ID (optional)", cx).accessible_label("Component ID")
        });
        cx.observe(&empty_name, |_, _, cx| cx.notify()).detach();
        cx.observe(&empty_uid, |_, _, cx| cx.notify()).detach();
        Self {
            profile: None,
            pack_picker: None,
            selected: None,
            picker: None,
            conflict_prompt: None,
            component_search,
            component_query: String::new(),
            search,
            empty_form: false,
            empty_name,
            empty_uid,
            scroll: ScrollHandle::new(),
            catalog_scroll: UniformListScrollHandle::new(),
            busy: false,
            notice: None,
            folder_opening: false,
            folder_error: None,
            reload_state: None,
            download: None,
            download_poll: None,
        }
    }

    fn set_profile(&mut self, profile: Profile) {
        self.pack_picker = None;
        if !self.selected.as_ref().is_some_and(|uid| {
            profile
                .components
                .iter()
                .any(|component| &component.uid == uid)
        }) {
            self.selected = profile
                .components
                .iter()
                .find(|component| component.uid == "net.minecraft")
                .or_else(|| profile.components.first())
                .map(|component| component.uid.clone());
        }
        self.profile = Some(profile);
    }
}

impl Editor {
    pub(super) fn downloading_version_files(&self) -> bool {
        matches!(self.versions.download, Some(DownloadState::Running { .. }))
    }

    fn download_version_files(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.versions.busy = true;
        self.versions.reload_state = None;
        self.versions.notice = None;
        self.versions.download = Some(DownloadState::Running {
            message: "Preparing Minecraft files…".into(),
            cancelling: false,
        });
        let params = json!({ "instanceId": self.instance.id });
        let poll_backend = backend.clone();
        let poll_params = params.clone();
        self.versions.download_poll = Some(cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(status) = poll_backend
                    .request("instances.versions.downloadStatus", poll_params.clone())
                    .await
                else {
                    return;
                };
                let still_running = editor
                    .update(cx, |editor, cx| {
                        let Some(DownloadState::Running {
                            message,
                            cancelling,
                        }) = &mut editor.versions.download
                        else {
                            return false;
                        };
                        if !*cancelling
                            && let Some(current) = status["message"].as_str()
                            && message != current
                        {
                            *message = current.to_owned();
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_running {
                    return;
                }
            }
        }));
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.versions.downloadAll", params)
                .await;
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                editor.versions.download_poll = None;
                let complete =
                    matches!(&result, Ok(reply) if reply["cancelled"].as_bool() == Some(false));
                editor.fetch_version_profile(ProfileRequest::Snapshot, cx);
                editor.versions.download = Some(match result {
                    Ok(reply) if reply["cancelled"].as_bool() == Some(true) => {
                        DownloadState::Cancelled
                    }
                    Ok(_) if complete => DownloadState::Complete,
                    Ok(_) => DownloadState::Failed("The download status could not be read.".into()),
                    Err(error) => DownloadState::Failed(error),
                });
                if complete {
                    editor.rediscover(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_version_download(&mut self, cx: &mut Context<Self>) {
        let Some(DownloadState::Running {
            message,
            cancelling,
        }) = &mut self.versions.download
        else {
            return;
        };
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if *cancelling {
            return;
        }
        *cancelling = true;
        *message = "Canceling download…".into();
        let params = json!({ "instanceId": self.instance.id });
        cx.notify();
        cx.spawn(async move |editor, cx| {
            if let Err(error) = backend
                .request("instances.versions.cancelDownload", params)
                .await
            {
                let _ = editor.update(cx, |editor, cx| {
                    if let Some(DownloadState::Running {
                        message,
                        cancelling,
                    }) = &mut editor.versions.download
                    {
                        *message = error;
                        *cancelling = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn open_version_folder(&mut self, folder: &'static str, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if !self.available || self.versions.folder_opening {
            return;
        }
        let id = self.instance.id.clone();
        self.versions.folder_opening = true;
        self.versions.folder_error = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.versions.openFolder",
                    json!({ "instanceId": id, "folder": folder }),
                )
                .await
                .and_then(|reply| {
                    reply["path"]
                        .as_str()
                        .map(PathBuf::from)
                        .filter(|path| path.is_absolute())
                        .ok_or_else(|| "The selected instance folder is unavailable.".to_owned())
                });
            let result = match result {
                Ok(path) => {
                    cx.background_executor()
                        .spawn(async move {
                            if !path.symlink_metadata().is_ok_and(|info| info.is_dir()) {
                                return Err(
                                    "The selected instance folder is unavailable.".to_owned()
                                );
                            }
                            super::super::open_folder_in_finder(&path)
                        })
                        .await
                }
                Err(error) => Err(error),
            };
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.folder_opening = false;
                editor.versions.folder_error = result.err();
                cx.notify();
            });
        })
        .detach();
    }

    fn version_action_button(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        enabled: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<Div> {
        let id = id.into();
        self.version_action(
            button(id.clone(), label, enabled).accessibility_id(id),
            enabled,
            cx,
            action,
        )
    }

    fn version_action(
        &self,
        control: gpui::Stateful<Div>,
        enabled: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<Div> {
        if !enabled {
            return super::super::view::disabled_control(control);
        }
        let click = action.clone();
        let keyboard = action.clone();
        let editor = cx.weak_entity();
        control
            .on_click(cx.listener(move |editor, _, _, cx| click(editor, cx)))
            .on_key_down(
                cx.listener(move |editor, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "space" | "enter")
                        && !event.keystroke.modifiers.modified()
                    {
                        if !event.is_held {
                            keyboard(editor, cx);
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            )
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                let _ = editor.update(cx, |editor, cx| action(editor, cx));
            })
    }

    pub(super) fn open_version_profile(&mut self, cx: &mut Context<Self>) {
        let request = if self.editable() {
            ProfileRequest::Open
        } else {
            ProfileRequest::Snapshot
        };
        self.fetch_version_profile(request, cx);
    }

    fn fetch_version_profile(&mut self, request: ProfileRequest, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            self.versions.notice = Some("The Prism backend is unavailable.".into());
            cx.notify();
            return;
        };
        let resolve = request != ProfileRequest::Snapshot;
        if self.versions.busy || (resolve && !self.editable()) {
            return;
        }
        let mut params = json!({ "instanceId": self.instance.id });
        self.versions.download = None;
        let method = if resolve {
            self.versions.reload_state = Some(ReloadState::Running);
            params["action"] = json!(if request == ProfileRequest::Open {
                "open"
            } else {
                "reload"
            });
            "instances.versions.update"
        } else {
            self.versions.reload_state = None;
            "instances.versions"
        };
        self.versions.busy = true;
        self.versions.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend.request(method, params).await.and_then(|value| {
                serde_json::from_value::<Profile>(value).map_err(|error| error.to_string())
            });
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                match result {
                    Ok(profile) => {
                        if resolve {
                            editor.versions.reload_state = profile
                                .warning
                                .clone()
                                .map(ReloadState::Failed)
                                .or_else(|| {
                                    (request == ProfileRequest::Reload)
                                        .then_some(ReloadState::Complete)
                                });
                        }
                        editor.versions.set_profile(profile);
                        if resolve {
                            editor.rediscover(cx);
                        }
                    }
                    Err(error) if resolve => {
                        if request == ProfileRequest::Open {
                            editor.versions.profile = None;
                            editor.versions.pack_picker = None;
                            editor.versions.picker = None;
                            editor.versions.conflict_prompt = None;
                            editor.versions.empty_form = false;
                        }
                        editor.versions.reload_state = Some(ReloadState::Failed(error));
                    }
                    Err(error) => editor.versions.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_version_picker(
        &mut self,
        uid: String,
        name: String,
        install: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let selected = if matches!(uid.as_str(), "org.lwjgl" | "org.lwjgl3") {
            self.versions
                .profile
                .as_ref()
                .and_then(|profile| {
                    profile
                        .components
                        .iter()
                        .find(|component| component.uid == uid)
                })
                .map(|component| component.version.clone())
        } else {
            None
        };
        self.versions
            .search
            .update(cx, |input, cx| input.set_value(String::new(), cx));
        self.versions.picker = Some(Picker {
            uid,
            name,
            install,
            choices: Vec::new(),
            selected,
            recommended_for_minecraft: None,
        });
        self.fetch_version_catalog(false, cx);
    }

    fn fetch_version_catalog(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let (Some(backend), Some(picker)) = (self.backend.clone(), self.versions.picker.as_ref())
        else {
            return;
        };
        if self.versions.busy {
            return;
        }
        let id = self.instance.id.clone();
        let uid = picker.uid.clone();
        self.versions.busy = true;
        self.versions.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.versions.catalog",
                    json!({ "instanceId": id, "uid": uid, "refresh": refresh }),
                )
                .await
                .and_then(|value| {
                    serde_json::from_value::<Catalog>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                match result {
                    Ok(catalog) => {
                        if let Some(picker) = &mut editor.versions.picker {
                            let lwjgl = matches!(picker.uid.as_str(), "org.lwjgl" | "org.lwjgl3");
                            let previous = if lwjgl { picker.selected.take() } else { None };
                            let selected = [
                                previous.as_ref(),
                                catalog.recommended_for_minecraft.as_ref(),
                            ]
                            .into_iter()
                            .flatten()
                            .find_map(|version| {
                                catalog
                                    .choices
                                    .iter()
                                    .position(|choice| &choice.version == version)
                            })
                            .or_else(|| {
                                catalog.choices.iter().position(|choice| choice.recommended)
                            });
                            let index = selected.unwrap_or(0);
                            picker.selected = catalog
                                .choices
                                .get(index)
                                .map(|choice| choice.version.clone());
                            picker.recommended_for_minecraft = catalog.recommended_for_minecraft;
                            picker.choices = catalog.choices;
                            editor.versions.catalog_scroll.scroll_to_item(
                                if lwjgl { index } else { 0 },
                                gpui::ScrollStrategy::Top,
                            );
                        }
                    }
                    Err(error) => editor.versions.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit_version_choice(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.versions.picker else {
            return;
        };
        let Some(version) = picker.selected.as_ref() else {
            return;
        };
        let query = self
            .versions
            .search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if self.versions.busy
            || !self.editable()
            || !picker
                .choices
                .iter()
                .any(|choice| &choice.version == version && choice.matches(&query))
        {
            return;
        }
        if picker.install {
            self.preview_loader_install(picker.uid.clone(), version.clone(), cx);
        } else {
            let params = json!({ "action": "set", "uid": picker.uid, "version": version });
            self.change_component(params, cx);
        }
    }

    fn preview_loader_install(&mut self, uid: String, version: String, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let params = json!({
            "instanceId": self.instance.id, "action": "install-preview", "uid": uid, "version": version,
        });
        self.versions.busy = true;
        self.versions.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.versions.update", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<LoaderInstallPreview>(value)
                        .map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                match result {
                    Ok(preview) if preview.conflicts.is_empty() => {
                        editor.change_component(
                            json!({ "action": "set", "uid": uid, "version": version, "revision": preview.revision, "resolutions": {} }),
                            cx,
                        );
                    }
                    Ok(preview) => {
                        editor.versions.conflict_prompt = Some(LoaderConflictPrompt {
                            revision: preview.revision,
                            conflicts: preview.conflicts,
                            actions: BTreeMap::new(),
                        });
                    }
                    Err(error) => editor.versions.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_loader_install(&mut self, cx: &mut Context<Self>) {
        let (Some(prompt), Some(picker)) = (&self.versions.conflict_prompt, &self.versions.picker)
        else {
            return;
        };
        let Some(version) = picker.selected.as_ref() else {
            return;
        };
        if prompt.actions.len() != prompt.conflicts.len() {
            return;
        }
        let resolutions: serde_json::Map<String, Value> = prompt
            .conflicts
            .iter()
            .filter_map(|conflict| {
                let action = prompt.actions.get(&conflict.uid)?;
                Some((
                    conflict.uid.clone(),
                    json!({ "action": action.key(), "version": conflict.version }),
                ))
            })
            .collect();
        self.change_component(
            json!({
                "action": "set", "uid": picker.uid, "version": version,
                "revision": prompt.revision, "resolutions": resolutions,
            }),
            cx,
        );
    }

    fn change_component(&mut self, mut params: Value, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        params["instanceId"] = json!(self.instance.id);
        let uid = params["uid"].as_str().map(str::to_owned);
        let installed_loader = params["action"] == "set" && params["resolutions"].is_object();
        self.versions.reload_state = None;
        self.versions.download = None;
        self.versions.busy = true;
        self.versions.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.versions.update", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<Profile>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                match result {
                    Ok(profile) => {
                        editor.versions.selected = uid;
                        editor.versions.picker = None;
                        editor.versions.conflict_prompt = None;
                        editor.versions.empty_form = false;
                        editor.versions.notice = profile.warning.clone();
                        editor.versions.set_profile(profile);
                        editor.rediscover(cx);
                        if installed_loader {
                            editor.resume_mod_downloads_after_loader(cx);
                        }
                    }
                    Err(error) => editor.versions.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_component_change(
        &mut self,
        action: &'static str,
        uid: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, detail, confirm) = if action == "revert" {
            (
                format!("Revert “{name}”?"),
                "Prism will discard this component’s local override.",
                "Revert",
            )
        } else {
            (
                format!("Remove “{name}”?"),
                "Prism will remove this component from the instance.",
                "Remove",
            )
        };
        let reply = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(detail),
            &["Cancel", confirm],
            cx,
        );
        cx.spawn(async move |editor, cx| {
            if reply.await == Ok(1) {
                let _ = editor.update(cx, |editor, cx| {
                    editor.change_component(json!({ "action": action, "uid": uid }), cx)
                });
            }
        })
        .detach();
    }

    fn choose_local_component(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let entries = LocalVersionAction::ALL.map(|action| (action.label(), true));
        let Some(reply) = crate::macos::show_context_menu(window, at, &entries) else {
            return;
        };
        cx.spawn_in(window, async move |editor, cx| {
            if let Ok(index) = reply.recv().await
                && let Some(&action) = LocalVersionAction::ALL.get(index)
            {
                let _ = cx.update(|window, app| {
                    editor.update(app, |editor, cx| {
                        editor.start_local_component(action, window, cx)
                    })
                });
            }
        })
        .detach();
    }

    fn start_local_component(
        &mut self,
        action: LocalVersionAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.versions.busy {
            return;
        }
        if matches!(action, LocalVersionAction::Empty) {
            self.versions
                .empty_name
                .update(cx, |input, cx| input.set_value(String::new(), cx));
            self.versions
                .empty_uid
                .update(cx, |input, cx| input.set_value(String::new(), cx));
            self.versions.empty_form = true;
            self.versions.notice = None;
            window.focus(&self.versions.empty_name.read(cx).focus_handle(), cx);
            cx.notify();
            return;
        }
        let path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(action.file_prompt().into()),
        });
        cx.spawn_in(window, async move |editor, cx| {
            let Ok(Ok(Some(paths))) = path.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let Some(path) = path.to_str().map(str::to_owned) else {
                let _ = cx.update(|_, app| {
                    editor.update(app, |editor, cx| {
                        editor.versions.notice =
                            Some("The selected path must be valid UTF-8.".into());
                        cx.notify();
                    })
                });
                return;
            };
            let confirmation = cx.update(|window, app| {
                window.prompt(
                    PromptLevel::Warning,
                    action.label().trim_end_matches('…'),
                    Some(action.effect()),
                    &["Cancel", "Add Component"],
                    app,
                )
            });
            if let Ok(confirmation) = confirmation
                && confirmation.await == Ok(1)
            {
                let _ = cx.update(|_, app| {
                    editor.update(app, |editor, cx| {
                        editor
                            .change_component(json!({ "action": action.rpc(), "path": path }), cx);
                    })
                });
            }
        })
        .detach();
    }

    fn submit_empty_component(&mut self, cx: &mut Context<Self>) {
        let name = self.versions.empty_name.read(cx).value().trim().to_owned();
        let typed_uid = self.versions.empty_uid.read(cx).value().trim();
        let uid = if typed_uid.is_empty() {
            let mut stem = name
                .chars()
                .filter(|character| {
                    character.is_ascii_alphanumeric() || character.is_ascii_whitespace()
                })
                .map(|character| character.to_ascii_lowercase())
                .collect::<String>()
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join("-");
            stem.truncate(128);
            format!(
                "custom.{}",
                if stem.is_empty() {
                    "component"
                } else {
                    stem.as_str()
                }
            )
        } else {
            typed_uid.to_owned()
        };
        if name.is_empty() {
            return;
        }
        self.change_component(
            json!({ "action": LocalVersionAction::Empty.rpc(), "name": name, "uid": uid }),
            cx,
        );
    }

    fn empty_component_panel(&self, cx: &Context<Self>) -> Div {
        let ready = self.editable() && !self.versions.busy;
        let filled = !self.versions.empty_name.read(cx).value().trim().is_empty();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Add Empty Component"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().child("Name"))
                    .child(self.versions.empty_name.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().child("Component ID"))
                    .child(self.versions.empty_uid.clone()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(color("window.mutedText"))
                    .child("Leave the component ID empty to generate one from the name."),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("cancel-empty-component", "Back", !self.versions.busy).on_click(
                            cx.listener(|editor, _, _, cx| {
                                if !editor.versions.busy {
                                    editor.versions.empty_form = false;
                                    editor.versions.notice = None;
                                    cx.notify();
                                }
                            }),
                        ),
                    )
                    .child(
                        primary("add-empty-component", "Add Component", ready && filled).on_click(
                            cx.listener(|editor, _, _, cx| editor.submit_empty_component(cx)),
                        ),
                    ),
            )
    }

    pub(super) fn version_panel(&self, cx: &Context<Self>) -> Div {
        let body = if let Some(picker) = &self.versions.pack_picker {
            self.pack_update_panel(picker, cx)
        } else if self.versions.empty_form {
            self.empty_component_panel(cx)
        } else if let (Some(prompt), Some(picker)) =
            (&self.versions.conflict_prompt, &self.versions.picker)
        {
            self.loader_conflict_panel(prompt, picker, cx)
        } else if let Some(picker) = &self.versions.picker {
            self.version_picker(picker, cx)
        } else if let Some(profile) = &self.versions.profile {
            self.version_components(profile, cx)
        } else {
            div().p_3().child(if self.versions.busy {
                "Loading components…"
            } else {
                "No component data available."
            })
        };
        let folders_enabled =
            self.available && self.backend.is_some() && !self.versions.folder_opening;
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .when(
                self.versions.picker.is_none()
                    && self.versions.pack_picker.is_none()
                    && !self.versions.empty_form,
                |panel| {
                    panel.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .items_center()
                            .gap_2()
                            .px_5()
                            .when(self.versions.folder_opening, |bar| {
                                bar.child(
                                    div()
                                        .id("instance-version-folder-opening")
                                        .accessibility_id("instance-version-folder-opening")
                                        .role(Role::Status)
                                        .aria_label("Opening folder…")
                                        .text_color(color("window.mutedText"))
                                        .child("Opening folder…"),
                                )
                            })
                            .child(self.version_action_button(
                                "instance-version-reload",
                                "Reload Components",
                                self.editable() && !self.versions.busy,
                                cx,
                                |editor, cx| {
                                    editor.fetch_version_profile(ProfileRequest::Reload, cx)
                                },
                            ))
                            .child(self.version_action_button(
                                "instance-version-download",
                                "Download All",
                                self.editable() && !self.versions.busy,
                                cx,
                                |editor, cx| editor.download_version_files(cx),
                            ))
                            .child(self.version_action_button(
                                "instance-version-minecraft-folder",
                                "Open Minecraft Folder",
                                folders_enabled,
                                cx,
                                |editor, cx| editor.open_version_folder("minecraft", cx),
                            ))
                            .child(self.version_action_button(
                                "instance-version-libraries-folder",
                                "Open Local Libraries",
                                folders_enabled,
                                cx,
                                |editor, cx| editor.open_version_folder("libraries", cx),
                            )),
                    )
                },
            )
            .when_some(self.versions.folder_error.as_ref(), |panel, error| {
                panel.child(
                    div()
                        .id("instance-version-folder-error")
                        .accessibility_id("instance-version-folder-error")
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .px_5()
                        .text_color(color("window.warning"))
                        .child(error.clone()),
                )
            })
            .when_some(self.versions.download.as_ref(), |panel, state| {
                let (role, message) = match state {
                    DownloadState::Running { message, .. } => (Role::Status, message.as_str()),
                    DownloadState::Complete => (Role::Status, "Minecraft files downloaded."),
                    DownloadState::Cancelled => (Role::Status, "Download canceled."),
                    DownloadState::Failed(message) => (Role::Alert, message.as_str()),
                };
                panel.child(
                    div()
                        .px_5()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .id("instance-version-download-status")
                                .accessibility_id("instance-version-download-status")
                                .role(role)
                                .aria_label(message.to_owned())
                                .text_color(color(if role == Role::Alert {
                                    "window.danger"
                                } else {
                                    "window.mutedText"
                                }))
                                .child(message.to_owned()),
                        )
                        .when(matches!(state, DownloadState::Running { .. }), |status| {
                            status.child(self.version_action_button(
                                "instance-version-download-cancel",
                                "Cancel Download",
                                matches!(
                                    state,
                                    DownloadState::Running {
                                        cancelling: false,
                                        ..
                                    }
                                ),
                                cx,
                                |editor, cx| editor.cancel_version_download(cx),
                            ))
                        }),
                )
            })
            .when_some(self.versions.reload_state.as_ref(), |panel, state| {
                let (role, message) = match state {
                    ReloadState::Running => (Role::Status, "Reloading components…"),
                    ReloadState::Complete => (Role::Status, "Components reloaded."),
                    ReloadState::Failed(message) => (Role::Alert, message.as_str()),
                };
                panel.child(
                    div()
                        .id("instance-version-reload-status")
                        .accessibility_id("instance-version-reload-status")
                        .role(role)
                        .aria_label(message.to_owned())
                        .px_5()
                        .text_color(color(if matches!(state, ReloadState::Failed(_)) {
                            "window.danger"
                        } else {
                            "window.mutedText"
                        }))
                        .child(message.to_owned()),
                )
            })
            .when_some(self.versions.notice.clone(), |panel, error| {
                panel.child(
                    div()
                        .id("instance-version-notice")
                        .accessibility_id("instance-version-notice")
                        .role(Role::Status)
                        .aria_label(error.clone())
                        .px_3()
                        .text_color(color("window.warning"))
                        .child(error),
                )
            })
            .child(body)
    }

    fn loader_conflict_panel(
        &self,
        prompt: &LoaderConflictPrompt,
        picker: &Picker,
        cx: &Context<Self>,
    ) -> Div {
        let ready = !self.versions.busy && self.editable();
        let complete = ready && prompt.actions.len() == prompt.conflicts.len();
        let title = "Resolve loader conflicts";
        div()
            .flex_1()
            .min_h_0()
            .p_3()
            .child(
                div()
                    .id("instance-loader-conflicts")
                    .accessibility_id("instance-loader-conflicts")
                    .role(Role::Group)
                    .aria_label(title)
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().child(format!(
                        "{} {} conflicts with installed components. Keeping them enabled may prevent Minecraft from launching.",
                        picker.name,
                        picker.selected.as_deref().unwrap_or_default(),
                    )))
                    .child(
                        div()
                            .id("instance-loader-conflict-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .children(prompt.conflicts.iter().map(|conflict| {
                                let label = format!("{} {}", conflict.name, conflict.version);
                                let id: SharedString =
                                    format!("instance-loader-conflict/{}", conflict.uid).into();
                                div()
                                    .id(id.clone())
                                    .accessibility_id(id)
                                    .role(Role::RadioGroup)
                                    .aria_label(label.clone())
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(div().child(label))
                                    .child(
                                        div().flex().flex_wrap().gap_2().children(
                                            ConflictAction::ALL.into_iter().filter_map(|action| {
                                                if !action.allowed(conflict) {
                                                    return None;
                                                }
                                                let uid = conflict.uid.clone();
                                                let id = format!(
                                                    "instance-loader-conflict/{uid}/{}",
                                                    action.key()
                                                );
                                                let checked =
                                                    prompt.actions.get(&uid) == Some(&action);
                                                Some(
                                                    self.version_action_button(
                                                        id,
                                                        action.label(),
                                                        ready,
                                                        cx,
                                                        move |editor, cx| {
                                                            if let Some(prompt) =
                                                                &mut editor.versions.conflict_prompt
                                                            {
                                                                prompt.actions.insert(uid.clone(), action);
                                                                cx.notify();
                                                            }
                                                        },
                                                    )
                                                    .role(Role::RadioButton)
                                                    .aria_label(format!("{} {}", action.label(), conflict.name))
                                                    .aria_toggled(if checked { Toggled::True } else { Toggled::False })
                                                    .when(checked, |button| button.bg(color("window.selection"))),
                                                )
                                            }),
                                        ),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(self.version_action_button(
                                "instance-loader-conflict-cancel",
                                "Cancel",
                                !self.versions.busy,
                                cx,
                                |editor, cx| {
                                    editor.versions.conflict_prompt = None;
                                    editor.versions.notice = None;
                                    cx.notify();
                                },
                            ))
                            .child(self.version_action(
                                primary("instance-loader-conflict-submit", "Install Loader", complete)
                                    .accessibility_id("instance-loader-conflict-submit"),
                                complete,
                                cx,
                                |editor, cx| editor.confirm_loader_install(cx),
                            )),
                    ),
            )
    }

    fn managed_pack_panel(&self, pack: &ManagedPack, cx: &Context<Self>) -> Div {
        let provider = match pack.platform.as_str() {
            "modrinth" => "Modrinth",
            "flame" => "CurseForge",
            value => value,
        };
        let metadata = [provider, pack.version.as_str()]
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let enabled = self.editable() && !self.versions.busy;
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .rounded_md()
            .border_1()
            .border_color(color("controls.divider"))
            .bg(color("controls.card"))
            .px_3()
            .py_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(color("window.mutedText"))
                            .child("Managed Pack"),
                    )
                    .child(
                        div()
                            .id("managed-pack-name")
                            .accessibility_id("managed-pack-name")
                            .role(Role::Label)
                            .aria_label(format!("{} · {metadata}", pack.name))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(if pack.name.is_empty() {
                                "Modpack".into()
                            } else {
                                pack.name.clone()
                            }),
                    )
                    .when(!metadata.is_empty(), |column| {
                        column.child(
                            div()
                                .text_xs()
                                .text_color(color("window.mutedText"))
                                .truncate()
                                .child(metadata),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .when_some(pack.homepage.clone(), |row, homepage| {
                        row.child(self.version_action_button(
                            "managed-pack-homepage",
                            "Project Page",
                            true,
                            cx,
                            move |_, cx| cx.open_url(&homepage),
                        ))
                    })
                    .when(pack.platform == "modrinth", |row| {
                        row.child(self.version_action_button(
                            "managed-pack-updates",
                            "Check for Updates",
                            enabled,
                            cx,
                            |editor, cx| editor.open_pack_updates(cx),
                        ))
                        .child(super::downloads::download_control(
                            button("managed-pack-import", "Use Local File…", enabled),
                            "managed-pack-import",
                            enabled,
                            cx,
                            |editor, window, cx| editor.choose_managed_pack(window, cx),
                        ))
                    }),
            )
    }

    fn choose_managed_pack(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let instance_id = self.instance.id.clone();
        let group = self.instance.group.clone();
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a local Modrinth .mrpack file".into()),
        });
        self.versions.busy = true;
        self.versions.notice = None;
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let parent = Some(cx.window_handle());
            let operation = async {
                let path = match selection.await {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    Ok(Err(error)) => return Err(error.to_string()),
                    _ => None,
                };
                let Some(path) = path else { return Ok(None) };
                let Some(path_string) = path.to_str() else {
                    return Err("The selected filename must be valid UTF-8.".into());
                };
                let params = json!({ "instanceId": instance_id, "path": path_string });
                let preview = backend.request("instances.modpack.preview", params.clone()).await?;
                let matches = preview["matches"].as_bool().unwrap_or(false);
                let actions = if matches {
                    &["Cancel", "Import Separate Copy", "Update This Instance"][..]
                } else {
                    &["Cancel", "Import Separate Copy"][..]
                };
                let choice = cx.update(|window, app| window.prompt(
                    PromptLevel::Info,
                    if matches { "Import or update this modpack?" } else { "Import as a separate instance?" },
                    if matches {
                        Some("The pack names match. Updating replaces managed files and keeps your worlds.")
                    } else {
                        Some("The selected archive is for a different pack.")
                    },
                    actions,
                    app,
                )).map_err(|error| error.to_string())?.await;

                let result = match choice {
                    Ok(1) => {
                        let stem = path
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or_default();
                        let name = stem
                            .chars()
                            .filter(|character| !character.is_control())
                            .take(96)
                            .collect::<String>();
                        let name = match name.trim() {
                            "" | "." | ".." => "Imported Modrinth Pack",
                            name => name,
                        };
                        let mut params = json!({ "path": path_string, "name": name });
                        if let Some(group) = &group {
                            params["group"] = json!(group);
                        }
                        cx.update(|_, app| editor.update(app, |editor, cx| {
                            editor.versions.notice = Some("Importing a separate copy of the pack…".into());
                            cx.notify();
                        })).map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
                        (false, crate::workspace::pack_prompt::run(
                            &backend, "instances.import", params, editor.clone(), parent, cx,
                        ).await?)
                    }
                    Ok(2) if matches => {
                        if preview["skipConfirmation"].as_bool() != Some(true) {
                            let version = preview["version"].as_str().unwrap_or_default();
                            let message = format!(
                                "Install version {version}? This can replace pack files and settings. Existing worlds will be preserved."
                            );
                            let confirmation = cx.update(|window, app| window.prompt(
                                PromptLevel::Warning,
                                "Confirm Modpack Update",
                                Some(&message),
                                &["Cancel", "Update Modpack"],
                                app,
                            )).map_err(|error| error.to_string())?.await;
                            if confirmation != Ok(1) {
                                return Ok(None);
                            }
                        }
                        cx.update(|_, app| editor.update(app, |editor, cx| {
                            editor.versions.notice = Some("Updating the modpack…".into());
                            cx.notify();
                        })).map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
                        let mut params = params;
                        params["manifestHash"] = preview["manifestHash"].clone();
                        (true, crate::workspace::pack_prompt::run(
                            &backend, "instances.modpack.update", params, editor.clone(), parent, cx,
                        ).await?)
                    }
                    _ => return Ok(None),
                };
                Ok::<_, String>(Some(result))
            }.await;

            let profile = if matches!(&operation, Ok(Some((true, _)))) {
                backend.request("instances.versions", json!({ "instanceId": instance_id })).await
                    .and_then(|value| serde_json::from_value::<Profile>(value).map_err(|err| err.to_string()))
                    .ok()
            } else {
                None
            };
            let _ = cx.update(|_, app| editor.update(app, |editor, cx| {
                editor.versions.busy = false;
                if let Some(profile) = profile {
                    editor.versions.set_profile(profile);
                }
                editor.versions.notice = match operation {
                    Ok(Some((updated, result))) => {
                        editor.rediscover(cx);
                        Some(result["warning"].as_str().unwrap_or(if updated {
                            "Updated the modpack."
                        } else {
                            "Imported the pack as a separate instance."
                        }).into())
                    }
                    Ok(None) => None,
                    Err(error) if error == "Aborted" => None,
                    Err(error) => Some(error),
                };
                cx.notify();
            }));
        }).detach();
    }

    fn version_components(&self, profile: &Profile, cx: &Context<Self>) -> Div {
        let components = profile
            .components
            .iter()
            .filter(|component| component.matches(&self.versions.component_query))
            .collect::<Vec<_>>();
        let selected = components
            .iter()
            .copied()
            .find(|component| Some(&component.uid) == self.versions.selected.as_ref());
        let editable = self.editable() && !self.versions.busy;
        let rows = components.iter().map(|component| {
            let id: SharedString = format!("instance-version-component/{}", component.uid).into();
            let selected = self.versions.selected.as_ref() == Some(&component.uid);
            let mut label = format!(
                "{}, {}, {}",
                component.name, component.uid, component.version
            );
            let status = component.status();
            if !status.is_empty() {
                label.push_str(", ");
                label.push_str(status);
            }
            let uid = component.uid.clone();
            let select = move |editor: &mut Editor, cx: &mut Context<Editor>| {
                editor.versions.selected = Some(uid.clone());
                cx.notify();
            };
            let select_with_click = select.clone();
            let editor = cx.weak_entity();
            div()
                .id(id.clone())
                .accessibility_id(id)
                .role(Role::ListBoxOption)
                .aria_label(label)
                .when_some(component.severity(), |row, severity| {
                    row.aria_description(severity.label())
                })
                .aria_selected(selected)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .flex_none()
                .flex()
                .items_center()
                .min_h(px(42.))
                .px_3()
                .border_b_1()
                .border_color(color("controls.divider"))
                .when(selected, |row| row.bg(color("window.selection")))
                .when(!selected, |row| {
                    row.hover(|row| row.bg(color("window.hover")))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(component.name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(color("window.mutedText"))
                                .child(component.uid.clone()),
                        ),
                )
                .child(
                    div()
                        .w(px(128.))
                        .truncate()
                        .child(component.version.clone()),
                )
                .child(
                    div()
                        .w(px(69.))
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(11.))
                        .text_color(color("window.mutedText"))
                        .when_some(component.severity(), |status, severity| {
                            status.child(
                                div()
                                    .size(px(7.))
                                    .rounded_full()
                                    .bg(color(severity.color_role())),
                            )
                        })
                        .child(status),
                )
                .on_click(cx.listener(move |editor, _, _, cx| select_with_click(editor, cx)))
                .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                    let _ = editor.update(cx, |editor, cx| select(editor, cx));
                })
        });
        let list = div()
            .id("instance-version-components")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.versions.scroll)
            .when(!components.is_empty(), |list| {
                list.accessibility_id("instance-version-components")
                    .role(Role::ListBox)
                    .aria_label("Installed Components")
            })
            .when(components.is_empty(), |list| {
                let message = if self.versions.component_query.is_empty() {
                    "No installed components."
                } else {
                    "No installed components match your search."
                };
                list.child(
                    div()
                        .id("instance-version-components-empty")
                        .accessibility_id("instance-version-components-empty")
                        .role(Role::Status)
                        .aria_label(message)
                        .px_3()
                        .py_2()
                        .text_color(color("window.mutedText"))
                        .child(message),
                )
            })
            .children(rows);
        let loaders: Vec<_> = profile
            .loaders
            .iter()
            .map(|loader| (loader.uid.clone(), loader.name.clone()))
            .collect();
        div()
            .min_h_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_3()
            .px_5()
            .py_3()
            .when_some(profile.pack.as_ref(), |panel, pack| {
                panel.child(self.managed_pack_panel(pack, cx))
            })
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Installed Components"),
            )
            .child(self.versions.component_search.clone())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded_md()
                    .border_1()
                    .border_color(color("controls.divider"))
                    .bg(color("controls.card"))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .px_3()
                            .py_2()
                            .text_xs()
                            .text_color(color("window.mutedText"))
                            .border_b_1()
                            .border_color(color("controls.divider"))
                            .child(div().flex_1().child("Component"))
                            .child(div().w(px(128.)).child("Version"))
                            .child(div().w(px(69.)).child("Status")),
                    )
                    .child(
                        with_scrollbar("version-components-scrollbar", &self.versions.scroll, list)
                            .flex_1()
                            .min_h_0(),
                    ),
            )
            .when_some(
                selected.filter(|component| !component.problems.is_empty()),
                |panel, component| panel.child(self.component_problem_details(component)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        button("local-version-component", "Add Local Component…", editable)
                            .on_click(cx.listener(
                                |editor, event: &gpui::ClickEvent, window, cx| {
                                    editor.choose_local_component(event.position(), window, cx);
                                },
                            )),
                    )
                    .when(!loaders.is_empty(), |bar| {
                        let install =
                            primary("install-component-loader", "Install Loader…", editable)
                                .accessibility_id("install-component-loader");
                        if !editable {
                            return bar.child(super::super::view::disabled_control(install));
                        }
                        let open =
                            move |editor: &mut Editor,
                                  at,
                                  window: &Window,
                                  cx: &mut Context<Editor>| {
                                if !editor.editable() || editor.versions.busy {
                                    return;
                                }
                                let entries = loaders
                                    .iter()
                                    .map(|(_, name)| (name.as_str(), true))
                                    .collect::<Vec<_>>();
                                let Some(menu) =
                                    crate::macos::show_context_menu(window, at, &entries)
                                else {
                                    return;
                                };
                                let loaders = loaders.clone();
                                cx.spawn(async move |editor, cx| {
                                    if let Ok(index) = menu.recv().await
                                        && let Some((uid, name)) = loaders.get(index)
                                    {
                                        let _ = editor.update(cx, |editor, cx| {
                                            editor.open_version_picker(
                                                uid.clone(),
                                                name.clone(),
                                                true,
                                                cx,
                                            )
                                        });
                                    }
                                })
                                .detach();
                            };
                        let click = open.clone();
                        let editor = cx.weak_entity();
                        bar.child(
                            install
                                .on_click(cx.listener(
                                    move |editor, event: &gpui::ClickEvent, window, cx| {
                                        click(editor, event.position(), window, cx);
                                    },
                                ))
                                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                                    let _ = editor.update(cx, |editor, cx| {
                                        let size = window.viewport_size();
                                        open(
                                            editor,
                                            point(size.width * 0.5, size.height * 0.5),
                                            window,
                                            cx,
                                        );
                                    });
                                }),
                        )
                    })
                    .when_some(selected, |bar, component| {
                        let uid = component.uid.clone();
                        let name = component.name.clone();
                        bar.when(component.changeable && !component.custom, |bar| {
                            let uid = uid.clone();
                            let name = name.clone();
                            bar.child(self.version_action_button(
                                "change-component-version",
                                "Change Version…",
                                editable,
                                cx,
                                move |editor, cx| {
                                    editor.open_version_picker(uid.clone(), name.clone(), false, cx)
                                },
                            ))
                        })
                        .when(component.toggleable, |bar| {
                            bar.child(self.component_button(
                                if component.enabled {
                                    "Disable"
                                } else {
                                    "Enable"
                                },
                                if component.enabled {
                                    "disable"
                                } else {
                                    "enable"
                                },
                                &uid,
                                editable,
                                cx,
                            ))
                        })
                        .when(component.move_up || component.move_down, |bar| {
                            bar.child(self.component_button(
                                "Move Up",
                                "up",
                                &uid,
                                editable && component.move_up,
                                cx,
                            ))
                            .child(self.component_button(
                                "Move Down",
                                "down",
                                &uid,
                                editable && component.move_down,
                                cx,
                            ))
                        })
                        .when(component.customizable, |bar| {
                            bar.child(self.component_button(
                                "Customize",
                                "customize",
                                &uid,
                                editable,
                                cx,
                            ))
                        })
                        .when(component.override_path.is_some(), |bar| {
                            bar.child(self.component_button(
                                "Open Override",
                                "open-override",
                                &uid,
                                editable,
                                cx,
                            ))
                        })
                        .when(component.revertible, |bar| {
                            bar.child(self.destructive_component_button(
                                "Revert…",
                                "revert",
                                &uid,
                                &name,
                                editable,
                                cx,
                            ))
                        })
                        .when(component.removable, |bar| {
                            bar.child(self.destructive_component_button(
                                "Remove…",
                                "remove",
                                &uid,
                                &name,
                                editable,
                                cx,
                            ))
                        })
                    }),
            )
    }

    fn component_problem_details(&self, component: &Component) -> gpui::Stateful<Div> {
        let heading = format!("Issues with {}", component.name);
        div()
            .id("instance-version-component-problems")
            .accessibility_id("instance-version-component-problems")
            .role(Role::Group)
            .aria_label(heading.clone())
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(112.))
            .overflow_y_scroll()
            .rounded_md()
            .border_1()
            .border_color(color("controls.divider"))
            .px_3()
            .py_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
            .children(
                component
                    .problems
                    .iter()
                    .enumerate()
                    .map(|(index, problem)| {
                        let id: SharedString =
                            format!("instance-version-component-problem/{index}").into();
                        let detail =
                            format!("{}: {}", problem.severity.label(), problem.description);
                        div()
                            .id(id.clone())
                            .accessibility_id(id)
                            .role(Role::Label)
                            .aria_label(detail.clone())
                            .text_color(color(problem.severity.color_role()))
                            .child(detail)
                    }),
            )
    }

    fn component_button(
        &self,
        label: &'static str,
        action: &'static str,
        uid: &str,
        enabled: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let uid = uid.to_owned();
        button(action, label, enabled).on_click(cx.listener(move |editor, _, _, cx| {
            editor.change_component(json!({ "action": action, "uid": uid }), cx);
        }))
    }

    fn destructive_component_button(
        &self,
        label: &'static str,
        action: &'static str,
        uid: &str,
        name: &str,
        enabled: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let uid = uid.to_owned();
        let name = name.to_owned();
        button(action, label, enabled).on_click(cx.listener(move |editor, _, window, cx| {
            editor.confirm_component_change(action, uid.clone(), name.clone(), window, cx)
        }))
    }

    fn version_picker(&self, picker: &Picker, cx: &Context<Self>) -> Div {
        let query = self
            .versions
            .search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let choices = picker
            .choices
            .iter()
            .enumerate()
            .filter_map(|(index, choice)| choice.matches(&query).then_some(index))
            .collect::<Vec<_>>();
        let count = choices.len();
        let visible_selection = picker.selected.as_ref().is_some_and(|selected| {
            choices
                .iter()
                .any(|&index| &picker.choices[index].version == selected)
        });
        let can_apply = self.editable() && !self.versions.busy && visible_selection;
        let rows = uniform_list(
            "component-catalog-rows",
            count,
            cx.processor(move |editor, range: Range<usize>, _, cx| {
                let Some(picker) = &editor.versions.picker else {
                    return Vec::new();
                };
                range
                    .filter_map(|index| {
                        let choice = picker.choices.get(*choices.get(index)?)?;
                        let selected = picker.selected.as_ref() == Some(&choice.version);
                        let version = choice.version.clone();
                        let id: SharedString =
                            format!("instance-version-catalog-choice/{version}").into();
                        let recommendation =
                            if picker.recommended_for_minecraft.as_ref() == Some(&version) {
                                Some("Recommended for this Minecraft version")
                            } else {
                                choice.recommended.then_some("Recommended")
                            };
                        let label = recommendation.map_or_else(
                            || version.clone(),
                            |recommendation| format!("{version}, {recommendation}"),
                        );
                        let select_version = version.clone();
                        let select = move |editor: &mut Editor, cx: &mut Context<Editor>| {
                            if editor.versions.busy || editor.versions.conflict_prompt.is_some() {
                                return;
                            }
                            if let Some(picker) = &mut editor.versions.picker {
                                picker.selected = Some(select_version.clone());
                                cx.notify();
                            }
                        };
                        let click = select.clone();
                        let editor = cx.weak_entity();
                        Some(
                            div()
                                .id(id.clone())
                                .accessibility_id(id)
                                .role(Role::ListBoxOption)
                                .aria_label(label)
                                .aria_description(choice.kind.clone())
                                .aria_selected(selected)
                                .focusable()
                                .tab_stop(true)
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .h(px(32.))
                                .px_3()
                                .gap_3()
                                .when(selected, |row| row.bg(color("window.selection")))
                                .when(!selected, |row| {
                                    row.hover(|row| row.bg(color("window.hover")))
                                })
                                .child(div().flex_1().child(version.clone()))
                                .when_some(recommendation, |row, recommendation| {
                                    row.child(div().text_xs().child(recommendation))
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(color("window.mutedText"))
                                        .child(choice.kind.clone()),
                                )
                                .on_click(cx.listener(move |editor, _, _, cx| click(editor, cx)))
                                .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                                    let _ = editor.update(cx, |editor, cx| select(editor, cx));
                                }),
                        )
                    })
                    .collect()
            }),
        )
        .size_full()
        .track_scroll(&self.versions.catalog_scroll);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .pb_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(picker.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.versions.search.clone()))
                    .child(self.version_action_button(
                        "refresh-component-catalog",
                        "Refresh",
                        !self.versions.busy,
                        cx,
                        |editor, cx| editor.fetch_version_catalog(true, cx),
                    )),
            )
            .child(
                div()
                    .id("instance-version-catalog")
                    .accessibility_id("instance-version-catalog")
                    .role(Role::ListBox)
                    .aria_label("Component versions")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .bg(color("controls.card"))
                    .overflow_hidden()
                    .when(count > 0, |panel| {
                        panel.child(with_scrollbar(
                            "component-catalog-scrollbar",
                            &self.versions.catalog_scroll.0.borrow().base_handle,
                            rows,
                        ))
                    })
                    .when(count == 0, |panel| {
                        let status = if self.versions.busy {
                            "Loading versions…"
                        } else {
                            "No matching versions."
                        };
                        panel.child(
                            div()
                                .id("instance-version-catalog-status")
                                .accessibility_id("instance-version-catalog-status")
                                .role(Role::Status)
                                .aria_label(status)
                                .p_3()
                                .child(status),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(self.version_action_button(
                        "cancel-component-version",
                        "Back",
                        !self.versions.busy,
                        cx,
                        |editor, cx| {
                            if !editor.versions.busy {
                                editor.versions.picker = None;
                                editor.versions.notice = None;
                                cx.notify();
                            }
                        },
                    ))
                    .child(
                        self.version_action(
                            primary(
                                "apply-component-version",
                                if picker.install {
                                    "Install"
                                } else {
                                    "Change Version"
                                },
                                can_apply,
                            )
                            .accessibility_id("apply-component-version"),
                            can_apply,
                            cx,
                            |editor, cx| editor.submit_version_choice(cx),
                        ),
                    ),
            )
    }
}
