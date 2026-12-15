use std::{
    collections::{HashSet, VecDeque},
    fs::Permissions,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{Context, PromptLevel};
use serde_json::json;

use super::{Dialog, DownloadFailureDialog, Workspace, tabs::Direction};
use crate::{
    backend::{self, Backend, Event, LaunchEvent, LaunchState, Library},
    client::{Instance, WorkspaceStore, setting},
    launch::{self, RunningGame},
    macos::TabTarget,
};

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
    let mut snapshot = tempfile::Builder::new().suffix(".mrpack").tempfile()?;
    if std::io::copy(&mut source, &mut snapshot)? != metadata.len() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(snapshot)
}

#[derive(Default)]
pub(super) struct Connection {
    pub(super) data_override: Option<PathBuf>,
    pub(super) pending_shortcuts: VecDeque<backend::ShortcutLaunch>,
    pub(super) mods_directory: Option<PathBuf>,
    pub(super) skins_directory: Option<PathBuf>,
    pub(super) refresh_after_launch: bool,
    pub(super) show_mod_issues: bool,
    backend: Option<Arc<Backend>>,
    profiles: Vec<backend::Account>,
    active_id: String,
    pub(super) account_error: Option<String>,
    connecting: bool,
    agent: Option<tempfile::TempDir>,
    next_launch: u64,
    discovery: u64,
    discovery_pending: bool,
    renaming_instance: bool,
    library_loaded: bool,
    pub(super) can_undo_trash: bool,
    pub(super) selection_dirty: bool,
    pub(super) demo_selected: bool,
    select_instance: Option<String>,
    prompts: VecDeque<Prompt>,
    download_failures: VecDeque<DownloadFailureDialog>,
    pub(super) prompt_open: bool,
}

struct Prompt {
    launch_id: String,
    prompt_id: String,
    title: String,
    message: String,
    choices: Vec<String>,
}

impl Connection {
    pub(super) fn next_launch(&mut self) -> String {
        self.next_launch += 1;
        format!("workspace-{}", self.next_launch)
    }

    fn window_agent(&mut self) -> Result<PathBuf, String> {
        if let Some(agent) = &self.agent {
            return Ok(agent.path().join("libminecraft_workspace_window.dylib"));
        }
        let directory = tempfile::Builder::new()
            .prefix("sheep-window-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir()
            .map_err(|error| format!("Couldn’t create a game window agent directory: {error}"))?;
        let path = launch::prepare_window_agent(directory.path())?;
        self.agent = Some(directory);
        Ok(path)
    }
}

impl Workspace {
    pub(super) fn open_library(&mut self, cx: &mut Context<Self>) {
        if self.sheep.connecting || self.sheep.backend.is_some() {
            return;
        }
        self.launcher_error = None;
        cx.notify();
        let root = match WorkspaceStore::root_path() {
            Ok(root) => root,
            Err(error) => {
                self.launcher_error = Some(error.to_string());
                return;
            }
        };
        let preferences = match WorkspaceStore::open_at(root.join("Sheep").join("workspace")) {
            Ok(preferences) => preferences,
            Err(error) => {
                self.launcher_error =
                    Some(format!("Couldn’t open Sheep workspace settings: {error}"));
                return;
            }
        };
        self.settings = preferences.settings().unwrap_or_default();
        super::preferences::apply_appearance(&preferences, cx);
        self.ungrouped_collapsed = self.settings.collapsed_groups.contains("");
        self.launcher = Some(preferences);
        let config =
            match backend::Configuration::detect(&root, self.sheep.data_override.as_deref()) {
                Ok(config) => config,
                Err(error) => {
                    self.launcher_error = Some(error);
                    return;
                }
            };
        self.sheep.connecting = true;
        let start = cx.background_executor().spawn(config.start());
        cx.spawn(async move |workspace, cx| {
            let (backend, events, pid) = match start.await {
                Ok(connection) => connection,
                Err(error) => {
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.sheep.connecting = false;
                        workspace.report_error(error, cx);
                    });
                    return;
                }
            };
            let backend = Arc::new(backend);
            let accounts = backend.accounts("accounts.list", json!({})).await;
            if workspace
                .update(cx, |workspace, cx| {
                    crate::macos::set_backend_pid(Some(pid));
                    workspace.sheep.connecting = false;
                    workspace.sheep.backend = Some(backend.clone());
                    match accounts {
                        Ok(accounts) => workspace.set_accounts(accounts, cx),
                        Err(error) => workspace.sheep.account_error = Some(error),
                    }
                    workspace.discover_sheep(cx);
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            while let Ok(event) = events.recv().await {
                if workspace
                    .update(cx, |workspace, cx| workspace.sheep_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn workspace_store(&self) -> Option<&WorkspaceStore> {
        self.launcher.as_ref()
    }

    pub(super) fn sheep_backend(&self) -> Option<&Arc<Backend>> {
        self.sheep.backend.as_ref()
    }

    pub(super) fn set_accounts(&mut self, mut accounts: backend::Accounts, cx: &mut Context<Self>) {
        for profile in &mut accounts.accounts {
            if let Some(old) = self.sheep.profiles.iter().find(|p| p.id == profile.id) {
                profile.reuse_face(old);
            }
        }
        self.sheep.account_error = None;
        self.sheep.active_id = accounts.active_id;
        self.sheep.demo_selected = accounts.demo_selected;
        self.sheep.profiles = accounts.accounts;
        cx.notify();
    }

    pub(super) fn profiles(&self) -> &[backend::Account] {
        &self.sheep.profiles
    }

    pub(super) fn active_account(&self) -> Option<&backend::Account> {
        self.profiles()
            .iter()
            .find(|p| p.id == self.sheep.active_id)
    }

    pub(super) fn account_label(&self) -> String {
        if self.sheep.account_error.is_some() {
            "Accounts unavailable · Open Accounts for details".into()
        } else if let Some(account) = self.active_account() {
            format!("Prism backend · {}", account.name)
        } else if self.sheep.demo_selected {
            "Prism backend · Minecraft demo mode".into()
        } else {
            "Prism backend · Ask for an account at launch".into()
        }
    }

    pub(super) fn discover_sheep(&mut self, cx: &mut Context<Self>) {
        self.request_sheep_discovery(false, cx);
    }

    fn request_sheep_discovery(&mut self, library_event: bool, cx: &mut Context<Self>) {
        let state = &mut self.sheep;
        let Some(backend) = state.backend.clone() else {
            return;
        };
        if library_event && state.renaming_instance {
            state.discovery_pending = true;
            return;
        }
        state.discovery_pending = false;
        state.discovery += 1;
        let revision = state.discovery;
        cx.spawn(async move |workspace, cx| {
            let instances = backend.instances().await;
            let _ = workspace.update(cx, |workspace, cx| {
                let state = &mut workspace.sheep;
                if state.discovery != revision {
                    return;
                }
                if library_event && state.renaming_instance {
                    state.discovery_pending = true;
                    return;
                }
                match instances {
                    Ok(instances) => workspace.set_sheep_instances(instances, cx),
                    Err(error) => workspace.report_error(error, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn choose_import_archive(&mut self, cx: &mut Context<Self>) {
        let Some(super::Dialog::Add { creation, .. }) = self.creation_dialog() else {
            return;
        };
        if self.busy || creation.source != "import" {
            return;
        }
        let name = creation.archive.name.clone();
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(super::preferences::translate("Choose File")),
        });
        self.busy = true;
        self.clear_creation_error();
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = prompt.await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                cx.notify();
                let Some(super::Dialog::Add { creation, .. }) = workspace.creation_dialog_mut()
                else {
                    return;
                };
                let archive = &mut creation.archive;
                if archive.name != name || creation.source != "import" {
                    return;
                }
                let path = match result {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        path
                    }
                    Ok(Ok(None)) => return,
                    Ok(Err(error)) => return workspace.creation_error(error.to_string(), cx),
                    Err(_) => {
                        return workspace
                            .creation_error("Couldn’t open the file picker.".into(), cx);
                    }
                };
                if !path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("mrpack") || ext.eq_ignore_ascii_case("zip")
                }) {
                    return workspace.creation_error(
                        "Choose a Modrinth .mrpack or a Prism, MultiMC or CurseForge ZIP.".into(),
                        cx,
                    );
                }
                let (Some(_), Some(stem)) =
                    (path.to_str(), path.file_stem().and_then(|s| s.to_str()))
                else {
                    return workspace
                        .creation_error("The archive filename must be valid UTF-8.".into(), cx);
                };
                let current = name.read(cx).value();
                let previous = archive.file.as_ref().and_then(|p| p.file_stem()?.to_str());
                if current.trim().is_empty() || Some(current) == previous {
                    name.update(cx, |field, cx| field.set_value(stem.to_owned(), cx));
                }
                archive.file = Some(path);
            });
        })
        .detach();
    }

    pub(super) fn mutate_sheep(
        &mut self,
        method: &'static str,
        params: serde_json::Value,
        created: bool,
        cx: &mut Context<Self>,
    ) {
        let creating_in_window = matches!(method, "instances.create" | "instances.import")
            && self.creation_window.is_some();
        let Some(backend) = self.sheep_backend().cloned() else {
            if creating_in_window {
                self.creation_error("The Sheep backend is unavailable.".into(), cx);
            } else {
                self.report_error("The Sheep backend is unavailable.".into(), cx);
            }
            return;
        };
        if self.busy {
            return;
        }
        let renaming = method == "instances.rename";
        self.sheep.renaming_instance |= renaming;
        self.busy = true;
        if method == "instances.import" {
            self.notice = Some(super::preferences::translate("Importing instance…").to_string());
        }
        if creating_in_window && let Some(draft) = &mut self.creation_window {
            draft.error = None;
            draft.submitting = true;
        } else {
            self.dialog_error = None;
            self.launcher_error = None;
        }
        cx.notify();
        let import_window = self.creation_window.as_ref().and_then(|draft| draft.handle);
        let transfer = if method == "instances.import" && params.get("url").is_some() {
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            if let Some(draft) = &mut self.creation_window {
                draft.download = Some(cancel.clone());
            }
            Some(cancel)
        } else {
            None
        };
        cx.spawn(async move |workspace, cx| {
            let renamed = renaming
                .then(|| params["instanceId"].as_str().map(str::to_owned))
                .flatten();
            let result = if let Some(cancel) = transfer {
                let url = params["url"].as_str().unwrap_or_default().to_owned();
                let flag = cancel.clone();
                let download = cx.background_executor().spawn(async move {
                    super::remote_pack::download(&url, &flag)
                }).await;
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                if workspace.update(cx, |this, cx| {
                    if let Some(draft) = &mut this.creation_window {
                        draft.download = None;
                        cx.notify();
                    }
                }).is_err() {
                    return;
                }
                match download {
                    Ok(folder) => {
                        let path = folder.path().join("archive.zip");
                        let mut request = params;
                        request.as_object_mut().unwrap().remove("url");
                        request["path"] = json!(path);
                        request["remote"] = json!(true);
                        backend.request(method, request).await
                    }
                    Err(error) => Err(error),
                }
            } else if method == "instances.import" {
                let result = backend.request(method, params.clone()).await;
                if matches!(&result, Err(error) if error == "BUNDLED_MODS_CONFIRMATION_REQUIRED") {
                    let path = params["path"].as_str().unwrap_or_default().to_owned();
                    let snapshot = cx.background_executor().spawn(async move {
                        archive_for_confirmation(&path)
                    }).await;
                    let Ok(snapshot) = snapshot else {
                        let _ = workspace.update(cx, |this, cx| {
                            this.busy = false;
                            this.notice = None;
                            this.creation_error("Could not prepare the local archive for confirmation.".into(), cx);
                        });
                        return;
                    };
                    let answer = import_window.and_then(|handle| handle.update(cx, |_, window, cx| {
                        window.prompt(PromptLevel::Warning, "Import bundled mods?",
                            Some("This local archive includes mods that can run code when you launch Minecraft. Import only if you trust the source."),
                            &["Cancel", "Import"], cx)
                    }).ok());
                    let confirmed = match answer {
                        Some(choice) => choice.await.ok() == Some(1),
                        None => false,
                    };
                    if !confirmed {
                        let _ = workspace.update(cx, |this, cx| {
                            this.busy = false;
                            this.notice = None;
                            if let Some(draft) = &mut this.creation_window {
                                draft.submitting = false;
                            }
                            cx.notify();
                        });
                        return;
                    }
                    let mut approved = params;
                    approved["path"] = json!(snapshot.path());
                    approved["allowBundledMods"] = json!(true);
                    backend.request(method, approved).await
                } else {
                    result
                }
            } else {
                backend.request(method, params).await
            };
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                workspace.notice = None;
                match result {
                    Ok(result) => {
                        if method == "instances.remove"
                            && let Some(token) = result["permanentToken"].as_str()
                            && let Some(super::Dialog::Remove { permanent_token, .. }) = &mut workspace.dialog
                        {
                            *permanent_token = Some(token.to_owned());
                            cx.notify();
                            return;
                        }
                        if creating_in_window {
                            workspace.creation_window = None;
                        } else {
                            workspace.close_dialog(cx);
                        }
                        if method == "instances.remove" {
                            workspace.notice = result["warning"].as_str().map(str::to_owned);
                        }
                        if let (Some(original_id), Some(new_id)) = (renamed, result["id"].as_str())
                            && original_id != new_id
                        {
                            if workspace.settings.selected_instance.as_ref() == Some(&original_id) {
                                workspace.remember_instance(Some(new_id), cx);
                            }
                            for selected in workspace.selected_instances.values_mut() {
                                if *selected == original_id {
                                    *selected = new_id.to_owned();
                                }
                            }
                        }
                        if method == "instances.undoTrash" {
                            workspace.sheep.can_undo_trash = false;
                            workspace.notice = Some(if result["restored"] == true {
                                "Instance restored from Trash.".into()
                            } else {
                                "Some items couldn’t be restored. Check the Trash for the instance or its shortcuts.".into()
                            });
                        }
                        if created {
                            workspace.sheep.select_instance =
                                result["id"].as_str().map(str::to_owned);
                            workspace.notice = Some(
                                if let Some(warning) = result["warning"].as_str() {
                                    warning
                                } else if method == "instances.import" {
                                    "Instance imported."
                                } else {
                                    "Instance created."
                                }
                                .into(),
                            );
                        }
                        workspace.discover_sheep(cx);
                    }
                    Err(error) if creating_in_window => workspace.creation_error(error, cx),
                    Err(error) => workspace.report_error(error, cx),
                }
                if renaming {
                    workspace.sheep.renaming_instance = false;
                    if workspace.sheep.discovery_pending {
                        workspace.discover_sheep(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn assign_sheep_group(&mut self, id: &str, group: &str, cx: &mut Context<Self>) {
        self.mutate_sheep(
            "instances.group",
            json!({ "instanceId": id, "group": group }),
            false,
            cx,
        );
    }

    fn set_sheep_instances(
        &mut self,
        Library {
            instances: records,
            global_playtime,
            can_undo_trash,
            groups,
            group_icons,
            mods_directory,
            skins_directory,
            refresh_after_launch,
            custom_icons,
            show_mod_issues,
        }: Library,
        cx: &mut Context<Self>,
    ) {
        if let Some(launcher) = &mut self.launcher {
            launcher.set_custom_icons(&custom_icons);
        }
        let defaults = self
            .workspace_store()
            .and_then(|launcher| launcher.read_preferences().ok())
            .unwrap_or_default();
        self.sheep.can_undo_trash = can_undo_trash;
        self.sheep.mods_directory = mods_directory;
        self.sheep.skins_directory = skins_directory.filter(|path| {
            !self.sheep_backend().is_some_and(|backend| {
                backend.data_directory().join("skins") == *path
                    && self
                        .workspace_store()
                        .is_some_and(|store| store.root.join("skins").is_dir())
            })
        });
        self.sheep.refresh_after_launch = refresh_after_launch;
        self.sheep.show_mod_issues = show_mod_issues;
        self.edit_instance_on_double_click = setting(&defaults, "EditInstanceOnDoubleClick")
            .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"));
        let state = &mut self.sheep;
        let mut ids = HashSet::new();
        self.instances = records
            .into_iter()
            .filter_map(|record| {
                if !record.path.is_absolute() || !ids.insert(record.id.clone()) {
                    return None;
                }
                let group = record.group.filter(|group| !group.is_empty());
                let icon_key = record
                    .icon
                    .filter(|icon| !icon.is_empty())
                    .unwrap_or_else(|| "grass".into());
                Some(Instance {
                    uuid: record.uuid,
                    id: record.id,
                    name: record.name,
                    icon_key,
                    loaders: record.loaders,
                    path: record.path,
                    game_root: record.game_root,
                    instance_account_id: record.instance_account_id,
                    window_size: record.window_size,
                    launch_maximized: record.launch_maximized,
                    locked: record.locked,
                    max_mib: record.max_mib,
                    min_mib: record.min_mib,
                    last_launch: record.last_launch,
                    play_time: record.playtime_seconds,
                    play_time_label: record.playtime_label,
                    show_time: record.show_game_time.unwrap_or(true),
                    console: record.override_console.then_some([
                        record.show_console,
                        record.show_console_on_error,
                        record.auto_close_console,
                    ]),
                    version: record.version,
                    group,
                    can_link: record.can_link,
                    can_hard_link: record.can_hard_link,
                    can_clone: record.can_clone,
                    file_system: record.file_system,
                })
            })
            .collect();
        self.group_icons = group_icons;
        self.groups = groups
            .into_iter()
            .chain(
                self.instances
                    .iter()
                    .filter_map(|instance| instance.group.clone()),
            )
            .filter(|name| !name.is_empty())
            .map(|name| {
                let collapsed = self.settings.collapsed_groups.contains(&name);
                (name, collapsed)
            })
            .collect();
        self.global_play_time = global_playtime;
        self.selected_instances.retain(|_, id| ids.contains(id));
        self.launcher_error = None;
        for session in &mut self.sessions {
            if let Some(instance) = self
                .instances
                .iter()
                .find(|instance| instance.id == session.id)
            {
                session.name.clone_from(&instance.name);
            }
        }
        let selected = state.select_instance.take();
        let first_load = !std::mem::replace(&mut state.library_loaded, true);
        if self
            .settings
            .selected_instance
            .as_ref()
            .is_some_and(|id| !ids.contains(id))
        {
            self.remember_instance(None, cx);
        } else if self.sheep.selection_dirty {
            self.save_selection(cx);
        }
        if first_load
            && selected.is_none()
            && let Some(id) = &self.settings.selected_instance
            && let super::Tab::Library(pane) = self.tabs.selected()
        {
            self.selected_instances.insert(*pane, id.clone());
        }
        if let Some(id) = selected
            && let super::Tab::Library(pane) = self.tabs.selected()
        {
            self.select_library_instance(*pane, &id, cx);
        }
        cx.notify();
        for request in self.sheep.pending_shortcuts.drain(..) {
            let home = self.home;
            cx.defer(move |cx| {
                let _ = home.update(cx, |workspace, window, cx| {
                    cx.activate(true);
                    window.activate_window();
                    let mut matches = workspace
                        .instances
                        .iter()
                        .filter(|i| i.uuid == request.uuid);
                    let Some(instance) = matches.next() else {
                        workspace.report_error(
                            "Shortcut instance not found. It may have been removed.".into(),
                            cx,
                        );
                        return;
                    };
                    if matches.next().is_some() {
                        workspace.report_error(
                            "More than one instance has this shortcut ID.".into(),
                            cx,
                        );
                        return;
                    }
                    if workspace.busy {
                        workspace.report_error(
                            "The launcher is busy. Open the shortcut again when it finishes."
                                .into(),
                            cx,
                        );
                        return;
                    }
                    let id = instance.id.clone();
                    let target = request
                        .world
                        .clone()
                        .map(super::QuickPlay::World)
                        .or_else(|| request.server.clone().map(super::QuickPlay::Server));
                    workspace.launch_with_options(
                        &id,
                        None,
                        window.viewport_size(),
                        super::LaunchOptions {
                            target,
                            shortcut: Some(&request),
                            restart_uuid: None,
                            account_choice: None,
                        },
                        cx,
                    );
                });
            });
        }
        if first_load {
            self.open_smoke_test_panes(cx);
        }
    }

    fn open_smoke_test_panes(&mut self, cx: &mut Context<Self>) {
        let Ok(pair) = std::env::var("SHEEP_SPLIT_DEMO") else {
            return;
        };
        let Some((left, right)) = pair.split_once(',').filter(|(left, right)| {
            left != right
                && [left, right]
                    .iter()
                    .all(|id| self.instances.iter().any(|instance| &instance.id == *id))
        }) else {
            self.report_error("SHEEP_SPLIT_DEMO must name two distinct installed instance IDs separated by a comma.".into(), cx);
            return;
        };
        let home = self.home;
        let left = left.to_owned();
        let right = right.to_owned();
        cx.defer(move |cx| {
            let _ = home.update(cx, |workspace, window, cx| {
                let size = window.viewport_size();
                cx.activate(true);
                window.activate_window();
                let first_pane = workspace.tabs.selected().clone();
                let second_pane = workspace.tabs.split(Direction::Right);
                workspace.tabs.select(first_pane);
                workspace.launch(&left, size, cx);
                workspace.tabs.select(second_pane);
                workspace.launch(&right, size, cx);
            });
        });
    }

    pub(super) fn start_sheep_game(
        &mut self,
        launch_id: &str,
        instance: &str,
        key: &Path,
        tab: &TabTarget,
        options: super::LaunchOptions<'_>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.sheep;
        let Some(backend) = state.backend.clone() else {
            self.finish_start(key, Err("The Sheep backend is unavailable.".into()), cx);
            return;
        };
        if let Some(error) = state.account_error.clone() {
            self.finish_start(key, Err(error), cx);
            return;
        }
        let agent = match state.window_agent() {
            Ok(agent) => agent,
            Err(error) => {
                self.finish_start(key, Err(error), cx);
                return;
            }
        };
        let console_defaults = self
            .workspace_store()
            .and_then(|launcher| launcher.read_preferences().ok())
            .unwrap_or_default();
        launch::console::set_limits(key, &console_defaults);
        let mut parameters = backend::launch_parameters(launch_id, instance, tab, &agent);
        parameters["accountId"] = json!(self.active_account().map_or("", |a| a.id.as_str()));
        if let Some(uuid) = options.restart_uuid {
            parameters["instanceUuid"] = json!(uuid);
        }
        if let Some(request) = options.shortcut {
            parameters["instanceUuid"] = json!(request.uuid);
            if let Some(profile) = &request.profile {
                parameters["profileId"] = json!(profile);
            }
        }
        if let Some(choice) = options.account_choice {
            parameters["instanceUuid"] = json!(choice.instance_uuid);
            parameters["chosenProfileId"] = json!(choice.profile_id);
            parameters["rememberAccount"] = json!(choice.remember);
        }
        if let Some(target) = options.target {
            let (kind, value) = match target {
                super::QuickPlay::World(name) => ("world", name),
                super::QuickPlay::Server(address) => ("server", address),
            };
            parameters["quickPlay"] = json!({"type":kind, "value":value});
        }
        let launch_id = launch_id.to_owned();
        let key = key.to_owned();
        cx.spawn(async move |workspace, cx| {
            match backend.request("launch.start", parameters).await {
                Ok(result) if result["accountDefaultChanged"] == true => {
                    let refreshed = backend.accounts("accounts.list", json!({})).await;
                    let _ = workspace.update(cx, |workspace, cx| {
                        if !workspace
                            .sheep_backend()
                            .is_some_and(|current| Arc::ptr_eq(current, &backend))
                        {
                            return;
                        }
                        match refreshed {
                            Ok(accounts) => {
                                workspace.set_accounts(accounts, cx);
                                if let Some(handle) = workspace.accounts_window {
                                    let _ =
                                        handle.update(cx, |view, _, cx| view.reload_accounts(cx));
                                }
                            }
                            Err(error) => workspace.report_error(error, cx),
                        }
                    });
                }
                Err(error) => {
                    let _ = workspace.update(cx, |workspace, cx| {
                        if workspace
                            .sessions
                            .iter()
                            .any(|session| session.backend_id == launch_id)
                        {
                            workspace.finish_start(&key, Err(error), cx);
                        }
                    });
                }
                Ok(_) => {}
            }
        })
        .detach();
    }

    fn sheep_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::LibraryChanged => self.request_sheep_discovery(true, cx),
            Event::Shortcut(request) => {
                self.sheep.pending_shortcuts.push_back(request);
                self.discover_sheep(cx);
            }
            Event::Launch(event) => self.sheep_launch_event(event, cx),
            Event::Disconnected(error) => {
                crate::macos::set_backend_pid(None);
                let state = &mut self.sheep;
                state.backend = None;
                state.profiles.clear();
                state.active_id.clear();
                state.account_error = None;
                state.discovery += 1;
                state.discovery_pending = false;
                self.instances.clear();
                self.groups.clear();
                self.group_icons.clear();
                self.global_play_time = None;
                self.dialog = None;
                self.palette = None;
                state.prompts.clear();
                let mut failed = Vec::new();
                for session in &mut self.sessions {
                    if let Some(game) = &mut session.game {
                        game.backend_exited(None, Some(error.clone()));
                    } else {
                        failed.push(session.key.clone());
                    }
                }
                for key in failed {
                    self.finish_start(&key, Err(error.clone()), cx);
                }
                self.refresh(cx);
                self.report_error(error, cx);
            }
        }
    }

    fn sheep_launch_event(&mut self, event: LaunchEvent, cx: &mut Context<Self>) {
        let Some(session) = self
            .sessions
            .iter_mut()
            .find(|session| session.backend_id == event.id)
        else {
            return;
        };
        match event.state {
            LaunchState::Log { message, level } => {
                launch::console::backend_line(&session.key, &message, level)
            }
            LaunchState::Progress {
                message,
                current,
                total,
            } => {
                launch::console::report(&session.key, &message);
                session.progress = Some(match (current, total) {
                    (Some(current), Some(total)) if current >= 0 && total > 0 => {
                        format!("{message} ({current}/{total})")
                    }
                    _ => message,
                });
                cx.notify();
            }
            LaunchState::Started {
                pid,
                hide_launcher,
                quit_after_game_stop,
            } if pid > 0 && session.game.is_none() => {
                session.hide_launcher_pending = hide_launcher;
                session.quit_after_game_stop = quit_after_game_stop;
                let key = session.key.clone();
                self.finish_start(&key, Ok(RunningGame { pid, result: None }), cx);
            }
            LaunchState::Prompt {
                prompt_id,
                title,
                message,
                choices,
            } => {
                let prompt = Prompt {
                    launch_id: event.id,
                    prompt_id,
                    title: title.unwrap_or_else(|| session.name.clone()),
                    message,
                    choices,
                };
                self.sheep.prompts.push_back(prompt);
                self.next_sheep_prompt(cx);
            }
            LaunchState::Exited {
                exit_code,
                error,
                mut download_failures,
            } => {
                if let Some(game) = &mut session.game {
                    game.backend_exited(exit_code, error);
                    self.refresh(cx);
                } else {
                    let key = session.key.clone();
                    let error = error.unwrap_or_else(|| match exit_code {
                        Some(code) => format!(
                            "{} stopped before its game window opened (exit code {code}).",
                            session.name
                        ),
                        None => format!("{} stopped before its game window opened.", session.name),
                    });
                    if !download_failures.is_empty() {
                        download_failures.sort_by(|a, b| {
                            (&a.file, &a.url, &a.reason).cmp(&(&b.file, &b.url, &b.reason))
                        });
                        self.sheep
                            .download_failures
                            .push_back(DownloadFailureDialog {
                                name: session.name.clone(),
                                failures: download_failures,
                                copied: None,
                                focus: cx.focus_handle(),
                            });
                    }
                    self.finish_start(&key, Err(error), cx);
                }
            }
            LaunchState::Started { .. } => {}
        }
    }

    pub(super) fn show_next_download_failure(&mut self, cx: &mut Context<Self>) {
        if !self.busy
            && self.dialog.is_none()
            && let Some(failure) = self.sheep.download_failures.pop_front()
        {
            self.show_dialog(Dialog::DownloadFailure(failure), cx);
        }
    }

    fn next_sheep_prompt(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.sheep;
        let Some(backend) = state.backend.clone() else {
            return;
        };
        if state.prompt_open {
            return;
        }
        let prompt = loop {
            let Some(prompt) = state.prompts.pop_front() else {
                return;
            };
            if !self
                .sessions
                .iter()
                .any(|session| session.backend_id == prompt.launch_id)
            {
                continue;
            }
            if prompt.choices.is_empty() {
                backend.cancel(&prompt.launch_id);
                continue;
            }
            break prompt;
        };
        state.prompt_open = true;
        let home = self.home;
        cx.spawn(async move |workspace, cx| {
            let choice = home.update(cx, |workspace, window, cx| {
                workspace.publish_launcher_focus();
                cx.activate(true);
                window.activate_window();
                let labels = prompt.choices.iter().map(|choice| match choice.as_str() {
                    "continue" => "Continue",
                    "cancel" => "Cancel",
                    choice => choice,
                }).collect::<Vec<_>>();
                window.prompt(PromptLevel::Warning, &prompt.title, Some(&prompt.message), &labels, cx)
            }).ok();
            let selected = match choice {
                Some(choice) => choice.await.ok().and_then(|index| prompt.choices.get(index)),
                None => None,
            };
            if let Some(response) = selected {
                let _ = backend.request("launch.respond", json!({ "launchId": prompt.launch_id, "promptId": prompt.prompt_id, "response": response })).await;
            } else {
                backend.cancel(&prompt.launch_id);
            }
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.sheep.prompt_open = false;
                workspace.next_sheep_prompt(cx);
                workspace.publish_selection();
                cx.notify();
            });
        }).detach();
    }
}
