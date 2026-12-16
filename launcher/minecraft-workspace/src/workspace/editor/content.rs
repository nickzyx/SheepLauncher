use super::super::QuickPlay;
use super::super::view::disabled_control;
use super::navigation::{card, muted};
use super::*;
use gpui::AccessibleAction;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::workspace) enum Section {
    #[default]
    Mods,
    CoreMods,
    NilMods,
    ResourcePacks,
    TexturePacks,
    ShaderPacks,
    DataPacks,
    Worlds,
    Screenshots,
    Servers,
    Logs,
}
use Section::*;

struct ResourceColumnsChanged(gpui::EntityId, Section);

impl gpui::Global for ResourceColumnsChanged {}

impl Section {
    pub(super) fn info(self) -> (&'static str, &'static str) {
        match self {
            Mods => ("Mods", "mods"),
            CoreMods => ("Core Mods", "core-mods"),
            NilMods => ("Nil Mods", "nil-mods"),
            ResourcePacks => ("Resource Packs", "resource-packs"),
            TexturePacks => ("Texture Packs", "texture-packs"),
            ShaderPacks => ("Shader Packs", "shader-packs"),
            DataPacks => ("Data Packs", "data-packs"),
            Worlds => ("Worlds", "worlds"),
            Screenshots => ("Screenshots", "screenshots"),
            Servers => ("Servers", "servers"),
            Logs => ("Other Logs", "logs"),
        }
    }
    fn key(self) -> &'static str {
        match self {
            Mods => "mods",
            CoreMods => "coremods",
            NilMods => "nilmods",
            ResourcePacks => "resourcepacks",
            TexturePacks => "texturepacks",
            ShaderPacks => "shaderpacks",
            DataPacks => "datapacks",
            Worlds => "worlds",
            Screenshots => "screenshots",
            Servers => "servers",
            Logs => "logs",
        }
    }
    pub(super) fn is_mod(self) -> bool {
        matches!(self, Mods | CoreMods | NilMods)
    }

    fn is_resource(self) -> bool {
        self.is_mod() || matches!(self, ResourcePacks | TexturePacks | ShaderPacks | DataPacks)
    }

    fn resource_accessibility_id(self, control: &str) -> String {
        let prefix = match self {
            Screenshots => "screenshot",
            Mods => "mod",
            CoreMods => "core-mod",
            NilMods => "nil-mod",
            ResourcePacks => "resource-pack",
            TexturePacks => "texture-pack",
            ShaderPacks => "shader-pack",
            DataPacks => "data-pack",
            _ => self.info().1,
        };
        format!("{prefix}-{control}")
    }
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    name: String,
    path: Option<PathBuf>,
    detail: Option<String>,
    address: Option<String>,
    resource_policy: Option<String>,
    icon_path: Option<PathBuf>,
    #[serde(default, deserialize_with = "servers::server_icon")]
    server_icon: Option<std::sync::Arc<gpui::Image>>,
    seed: Option<String>,
    world_identity: Option<String>,
    size: Option<u64>,
    last_played: Option<u64>,
    resource_details: Option<ResourceDetails>,
    #[serde(default)]
    resource_ranks: Vec<i32>,
    #[serde(default)]
    resource_cells: Vec<String>,
    kind: String,
    #[serde(default)]
    can_toggle: bool,
    enabled: bool,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ResourceDetails {
    version: Option<String>,
    description: Option<String>,
    authors: Option<String>,
    license: Option<String>,
    homepage: Option<String>,
    provider: Option<String>,
    pack_format: Option<u32>,
}

#[derive(Deserialize)]
struct ResourceColumn {
    key: String,
    label: String,
    hideable: bool,
    shown: bool,
}

impl ResourceColumn {
    fn control_id(&self, control: &str) -> String {
        format!(
            "{control}-{}",
            self.key.to_ascii_lowercase().replace(' ', "-")
        )
    }

    fn width(&self) -> Pixels {
        px(match self.key.as_str() {
            "Name" => 184.,
            "Last Modified" | "Minecraft Versions" | "File Name" => 148.,
            "Enable" => 88.,
            _ => 108.,
        })
    }
}

#[derive(Deserialize, PartialEq)]
struct ResourceSort {
    column: String,
    descending: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ResourceColumnPreferences {
    #[serde(default)]
    resource_columns: Vec<ResourceColumn>,
    #[serde(default)]
    override_resource_columns: bool,
    #[serde(default)]
    resource_sort: Option<ResourceSort>,
}

#[derive(Deserialize, Default)]
struct Listing {
    directory: PathBuf,
    #[serde(rename = "configDirectory")]
    config_directory: Option<PathBuf>,
    items: Vec<Item>,
    #[serde(flatten)]
    column_preferences: ResourceColumnPreferences,
}

struct Draft {
    section: Section,
    action: &'static str,
    id: Option<String>,
    name: Entity<TextInput>,
    address: Entity<TextInput>,
    policy: String,
    original: [String; 3],
}

mod export_metadata;
mod logs;
mod servers;
mod updates;
mod upload;
mod verify_dependencies;
use export_metadata::ModExport;
use logs::LogFile;
use servers::ServerView;
use upload::Upload;
use verify_dependencies::DependencyVerification;

pub(super) struct Content {
    section: Section,
    listing: Listing,
    query: Entity<TextInput>,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    world: Option<(String, String, String)>,
    draft: Option<Draft>,
    log: Option<LogFile>,
    servers: ServerView,
    upload: Upload,
    notice: Option<String>,
    metadata_removed: Option<u64>,
    updates: updates::Updates,
    applying_updates: bool,
    loading: bool,
    resource_view_saving: bool,
    resource_columns_open: bool,
    mod_export: Option<ModExport>,
    export_generation: u64,
    dependency_verification: Option<DependencyVerification>,
    verification_generation: u64,
    pub(super) saving: bool,
    generation: u64,
    scroll: UniformListScrollHandle,
    resource_scroll: gpui::ScrollHandle,
}

impl Content {
    fn current_world(&self, id: &str, generation: u64) -> bool {
        self.section == Worlds
            && generation == self.generation
            && self.selected.len() == 1
            && self.selection().next().is_some_and(|item| item.id == id)
    }

    pub(super) fn new(cx: &mut Context<Editor>) -> Self {
        let query = cx.new(|cx| {
            TextInput::new("", "Filter items", cx)
                .inline()
                .accessible_label("Filter items")
                .accessible_id("instance-content-filter")
        });
        cx.observe(&query, |e, _, cx| {
            e.cancel_upload_confirmation(cx);
            e.content.selected.clear();
            e.content.anchor = None;
            e.content
                .scroll
                .scroll_to_item(0, gpui::ScrollStrategy::Top);
            cx.notify();
        })
        .detach();
        Self {
            section: Mods,
            listing: Listing::default(),
            query,
            selected: BTreeSet::new(),
            anchor: None,
            world: None,
            draft: None,
            log: None,
            servers: ServerView::default(),
            upload: Upload::Idle,
            notice: None,
            metadata_removed: None,
            updates: updates::Updates::Closed,
            applying_updates: false,
            loading: false,
            resource_view_saving: false,
            resource_columns_open: false,
            mod_export: None,
            export_generation: 0,
            dependency_verification: None,
            verification_generation: 0,
            saving: false,
            generation: 0,
            scroll: Default::default(),
            resource_scroll: gpui::ScrollHandle::new(),
        }
    }

    pub(super) fn draft_section(&self) -> Option<Section> {
        self.draft.as_ref().map(|d| d.section)
    }
    pub(super) fn dirty(&self, cx: &Context<Editor>) -> bool {
        self.draft.as_ref().is_some_and(|d| {
            d.name.read(cx).value() != d.original[0]
                || d.address.read(cx).value() != d.original[1]
                || d.policy != d.original[2]
        })
    }

    fn selection(&self) -> impl Iterator<Item = &Item> {
        self.selected
            .iter()
            .filter_map(|&i| self.listing.items.get(i))
    }
    fn params(&self, id: &str) -> Value {
        let mut p = json!({"instanceId":id,"section":self.section.key()});
        if self.section == DataPacks
            && let Some((id, _, _)) = &self.world
        {
            p["world"] = json!(id);
        }
        p
    }
    fn resource_count(&self, visible_count: usize, cx: &Context<Editor>) -> String {
        if self.listing.directory.as_os_str().is_empty() {
            return "Resource counts unavailable".into();
        }
        let selected_count = self.selected.len();
        if selected_count > 1 {
            return format!("{selected_count} items selected");
        }
        if !self.query.read(cx).value().trim().is_empty() {
            return if visible_count == 1 {
                "1 search result".into()
            } else {
                format!("{visible_count} search results")
            };
        }
        let installed_count = self.listing.items.len();
        let enabled_count = self
            .listing
            .items
            .iter()
            .filter(|item| item.enabled)
            .count();
        if installed_count == enabled_count {
            format!("{installed_count} installed and enabled")
        } else {
            format!("{installed_count} installed, {enabled_count} enabled")
        }
    }

    fn visible(&self, cx: &Context<Editor>) -> Vec<usize> {
        let q = self.query.read(cx).value().trim().to_lowercase();
        let mut visible: Vec<_> = self
            .listing
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                (q.is_empty()
                    || [
                        item.name.as_str(),
                        item.id.as_str(),
                        item.detail.as_deref().unwrap_or_default(),
                    ]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&q)))
                .then_some(i)
            })
            .collect();
        if let Some(sort) = &self.listing.column_preferences.resource_sort
            && let Some(column) = self
                .listing
                .column_preferences
                .resource_columns
                .iter()
                .position(|c| c.key == sort.column)
        {
            visible.sort_by_key(|&index| {
                let rank = self.listing.items[index]
                    .resource_ranks
                    .get(column)
                    .copied()
                    .unwrap_or_default();
                if sort.descending { -rank } else { rank }
            });
        }
        visible
    }

    fn shown_columns(&self) -> impl Iterator<Item = (usize, &ResourceColumn)> {
        self.listing
            .column_preferences
            .resource_columns
            .iter()
            .enumerate()
            .filter(|(_, column)| column.shown)
    }
}

fn resource_count_status(text: String) -> Stateful<Div> {
    muted(text.clone())
        .id("resource-count")
        .accessibility_id("resource-count")
        .role(Role::Status)
        .aria_label(text)
}

impl Editor {
    pub(super) fn applying_resource_updates(&self) -> bool {
        self.content.applying_updates
    }

    pub(super) fn holds_resource_update_outcome(&self) -> bool {
        self.applying_resource_updates()
            || matches!(self.content.updates, updates::Updates::Finished { .. })
    }

    fn can_refresh_content(&self, section: Section) -> bool {
        self.page == Page::Files(section)
            && self.available
            && self.backend.is_some()
            && !self.content.loading
            && !self.content.saving
            && !self.applying_resource_updates()
            && (section != Servers || !self.content.servers.pending)
    }

    fn refresh_content(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.can_refresh_content(section) {
            self.load_content(section, false, cx);
        }
    }

    pub(super) fn load_content(&mut self, section: Section, changed: bool, cx: &mut Context<Self>) {
        if self.applying_resource_updates() {
            return;
        }
        self.cancel_upload_confirmation(cx);
        if section == Logs
            && !changed
            && let Some(log) = self.content.log.as_ref()
        {
            self.read_log_file(log.name.clone(), cx);
            return;
        }
        let c = &mut self.content;
        c.generation += 1;
        let generation = c.generation;
        if changed || section != c.section {
            c.resource_columns_open = false;
            c.query.update(cx, |q, cx| q.set_value(String::new(), cx));
            c.listing = Listing::default();
            c.scroll = Default::default();
            if section != DataPacks {
                c.world = None;
            }
        }
        c.section = section;
        c.mod_export = None;
        c.dependency_verification = None;
        c.notice = None;
        c.metadata_removed = None;
        c.updates = updates::Updates::Closed;
        c.selected.clear();
        c.anchor = None;
        c.log = None;
        c.servers = ServerView::default();
        c.loading = false;
        c.resource_view_saving = false;
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return;
        };
        let params = c.params(&self.instance.id);
        c.loading = true;
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("instances.content", params)
                .await
                .and_then(|v| serde_json::from_value::<Listing>(v).map_err(|e| e.to_string()));
            let _ = view.update(cx, |e, cx| {
                let c = &mut e.content;
                if generation != c.generation {
                    return;
                }
                c.loading = false;
                match result {
                    Ok(listing) => {
                        let check_status = section == Servers && !listing.items.is_empty();
                        c.listing = listing;
                        if check_status {
                            e.load_server_status(generation, cx);
                        }
                    }
                    Err(error) => {
                        c.listing = Listing::default();
                        c.notice = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change_files(&mut self, patch: Value, cx: &mut Context<Self>) {
        if !self.editable() || self.content.saving || self.content.loading {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let mut params = self.content.params(&self.instance.id);
        params
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let section = self.content.section;
        self.content.saving = true;
        self.content.notice = None;
        cx.spawn(async move |view, cx| {
            let result = backend.request("instances.content.update", params).await;
            let _ = view.update(cx, |e, cx| {
                e.content.saving = false;
                match result {
                    Ok(result) => {
                        if let Some(path) = result.get("path").and_then(Value::as_str) {
                            cx.reveal_path(std::path::Path::new(path));
                        }
                        if e.content.draft_section() == Some(section) && patch.get("name").is_some()
                        {
                            e.content.draft = None;
                        }
                        if e.content.section == section {
                            e.load_content(section, false, cx);
                        }
                    }
                    Err(error) => e.content.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change_resources(&mut self, patch: Value, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || self.content.saving || self.content.loading {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let mut params = self.content.params(&self.instance.id);
        params
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let section = self.content.section;
        let generation = self.content.generation;
        let initial_prompt = if patch["action"] == "trash" {
            let title = if self.content.selected.len() == 1 {
                format!("“{}”", self.content.selection().next().unwrap().name)
            } else {
                format!("{} items", self.content.selected.len())
            };
            Some(window.prompt(
                PromptLevel::Warning,
                &format!("Move {title} to the Trash?"),
                None,
                &["Cancel", "Move to Trash"],
                cx,
            ))
        } else {
            None
        };
        self.content.saving = true;
        self.content.notice = None;
        cx.spawn_in(window, async move |view, cx| {
            let result = async {
                if let Some(prompt) = initial_prompt
                    && prompt.await != Ok(1)
                {
                    return Ok(false);
                }
                loop {
                    let result = backend
                        .request("instances.content.update", params.clone())
                        .await?;
                    let Some(confirmation) = result.get("confirmation") else {
                        return Ok(true);
                    };
                    let token = confirmation["token"].as_str().ok_or_else(|| {
                        "The launcher returned an invalid confirmation.".to_string()
                    })?;
                    let enable = confirmation["enableRelated"].as_bool() == Some(true);
                    let related = confirmation["related"].as_array().ok_or_else(|| {
                        "The launcher returned an invalid list of related mods.".to_string()
                    })?;
                    let names = related
                        .iter()
                        .filter_map(Value::as_str)
                        .take(12)
                        .collect::<Vec<_>>()
                        .join("\n");
                    let remaining = related.len().saturating_sub(12);
                    let details = if remaining > 0 {
                        format!("{names}\n…and {remaining} more")
                    } else {
                        names
                    };
                    let prompt = cx
                        .update(|window, app| {
                            view.update(app, |editor, cx| {
                                if editor.content.generation != generation || !editor.editable() {
                                    return None;
                                }
                                Some(window.prompt(
                                    PromptLevel::Warning,
                                    if enable {
                                        "Enable the required mods too?"
                                    } else {
                                        "Disable the mods that depend on your selection?"
                                    },
                                    Some(&details),
                                    &[
                                        "Cancel",
                                        "Only Selected",
                                        if enable {
                                            "Enable Required Mods"
                                        } else {
                                            "Disable Dependent Mods"
                                        },
                                    ],
                                    cx,
                                ))
                            })
                            .ok()
                            .flatten()
                        })
                        .ok()
                        .flatten();
                    let Some(prompt) = prompt else {
                        return Ok(false);
                    };
                    match prompt.await {
                        Ok(choice @ (1 | 2)) => {
                            params["confirmationToken"] = json!(token);
                            params["applyRelated"] = json!(choice == 2);
                        }
                        _ => return Ok(false),
                    }
                }
            }
            .await;
            let _ = view.update(cx, |editor, cx| {
                editor.content.saving = false;
                if editor.content.generation == generation {
                    match result {
                        Ok(true) => editor.load_content(section, false, cx),
                        Ok(false) => {}
                        Err(error) => {
                            editor.load_content(section, false, cx);
                            editor.content.notice = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reset_update_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let section = self.content.section;
        if !section.is_resource() || !self.editable() || self.content.loading || self.content.saving
        {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let ids = self
            .content
            .selection()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        let generation = self.content.generation;
        let selection_count = ids.len();
        let mut params = self.content.params(&self.instance.id);
        params["action"] = json!("resetMetadata");
        params["ids"] = json!(ids);
        self.content.saving = true;
        self.content.notice = None;
        self.content.metadata_removed = None;
        cx.spawn_in(window, async move |view, cx| {
            let result = async {
                let mut response = backend.request("instances.content.update", params.clone()).await?;
                if let Some(token) = response.get("metadataConfirmation").and_then(Value::as_str) {
                    let prompt = cx
                        .update(|window, app| {
                            view.update(app, |editor, cx| {
                                if editor.content.generation != generation || !editor.editable() {
                                    return None;
                                }
                                Some(window.prompt(
                                    PromptLevel::Warning,
                                    &format!("Reset update metadata for {selection_count} selected items?"),
                                    Some("The installed items will stay in place."),
                                    &["Cancel", "Reset Update Metadata"],
                                    cx,
                                ))
                            })
                            .ok()
                            .flatten()
                        })
                        .ok()
                        .flatten();
                    let Some(prompt) = prompt else {
                        return Ok(None);
                    };
                    if prompt.await != Ok(1)
                        || !view
                            .update(cx, |editor, _| {
                                editor.content.generation == generation && editor.editable()
                            })
                            .unwrap_or(false)
                    {
                        return Ok(None);
                    }
                    params["confirmationToken"] = json!(token);
                    response = backend.request("instances.content.update", params).await?;
                }
                response["metadataRemoved"]
                    .as_u64()
                    .map(Some)
                    .ok_or_else(|| "The launcher returned an invalid metadata reset result.".to_string())
            }
            .await;
            let _ = view.update(cx, |editor, cx| {
                editor.content.saving = false;
                if editor.content.generation == generation {
                    match result {
                        Ok(Some(count)) => {
                            editor.load_content(section, false, cx);
                            editor.content.metadata_removed = Some(count);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            editor.load_content(section, false, cx);
                            editor.content.notice = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_world_tool(
        &mut self,
        id: String,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.content.saving || self.content.loading {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let generation = self.content.generation;
        cx.spawn_in(window, async move |view, cx| {
            let result = backend.request("settings.get", json!({})).await;
            let menu = cx
                .update(|window, app| {
                    view.update(app, |editor, cx| {
                        if !editor.content.current_world(&id, generation) || !editor.editable() {
                            return None;
                        }
                        let command_map = match result {
                            Ok(result) => result["values"]["WorldTools"]
                                .as_str()
                                .and_then(|value| {
                                    serde_json::from_str::<BTreeMap<String, String>>(value).ok()
                                })
                                .unwrap_or_default(),
                            Err(error) => {
                                editor.content.notice = Some(error);
                                cx.notify();
                                return None;
                            }
                        };
                        let names: Vec<_> = command_map
                            .into_iter()
                            .filter(|(name, command)| {
                                !name.trim().is_empty() && !command.trim().is_empty()
                            })
                            .map(|(name, _)| name)
                            .collect();
                        let entries: Vec<_> = if names.is_empty() {
                            vec![("No world tools configured", false)]
                        } else {
                            names.iter().map(|name| (name.as_str(), true)).collect()
                        };
                        let choice = crate::macos::show_context_menu(window, position, &entries)?;
                        Some((choice, names))
                    })
                    .ok()
                    .flatten()
                })
                .ok()
                .flatten();
            if let Some((choice, names)) = menu
                && let Ok(index) = choice.recv().await
                && let Some(name) = names.get(index)
            {
                let _ = view.update(cx, |editor, cx| {
                    if editor.content.current_world(&id, generation) {
                        editor
                            .change_files(json!({"action":"launchTool", "id":id, "tool":name}), cx);
                    }
                });
            }
        })
        .detach();
    }

    fn add_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.editable() || self.content.saving || self.content.loading {
            return;
        }
        let section = self.content.section;
        let generation = self.content.generation;
        if section.is_mod()
            && let Ok(owner) = self.home.read(cx)
            && let Some(folder) = &owner.sheep.mods_directory
        {
            let pick = match crate::macos::pick_files_in(window, folder, "Add to instance", true) {
                Ok(pick) => pick,
                Err(error) => {
                    self.content.notice = Some(error.to_string());
                    cx.notify();
                    return;
                }
            };
            cx.spawn(async move |view, cx| {
                if let Ok(paths) = pick.recv().await
                    && !paths.is_empty()
                {
                    let _ = view.update(cx, |editor, cx| {
                        if editor.content.generation == generation {
                            editor.change_files(json!({"action":"add","paths":paths}), cx);
                        }
                    });
                }
            })
            .detach();
            return;
        }
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: section != Screenshots,
            multiple: true,
            prompt: Some(
                if section == Worlds {
                    "Import worlds or ZIP files"
                } else {
                    "Add to instance"
                }
                .into(),
            ),
        });
        cx.spawn(async move |view, cx| {
            let result = pick.await;
            let _ = view.update(cx, |e, cx| {
                if e.content.generation != generation {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        e.change_files(json!({"action":"add","paths":paths}), cx)
                    }
                    Ok(Err(error)) => e.content.notice = Some(error.to_string()),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn trash_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &self.content;
        let generation = c.generation;
        let ids = c.selection().map(|i| i.id.clone()).collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        if !matches!(c.section, Worlds | Screenshots | Servers | Logs) {
            self.change_resources(json!({"action":"trash","ids":ids}), window, cx);
            return;
        }
        let title = if ids.len() == 1 {
            format!("“{}”", c.selection().next().unwrap().name)
        } else {
            format!("{} items", ids.len())
        };
        let (question, confirm) = if c.section == Servers {
            (format!("Remove {title} from the server list?"), "Remove")
        } else {
            (format!("Move {title} to the Trash?"), "Move to Trash")
        };
        let prompt = window.prompt(
            PromptLevel::Warning,
            &question,
            (c.section == Worlds)
                .then_some("This includes all saves and player data in the selected worlds."),
            &["Cancel", confirm],
            cx,
        );
        cx.spawn(async move |view, cx| {
            if prompt.await == Ok(1) {
                let _ = view.update(cx, |e, cx| {
                    if generation == e.content.generation {
                        e.change_files(json!({"action":"trash","ids":ids}), cx);
                    }
                });
            }
        })
        .detach();
    }

    fn edit_file(&mut self, action: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.dirty(cx) {
            if let Some(section) = self.content.draft_section() {
                self.select(Page::Files(section), cx);
            }
            return;
        }
        let section = self.content.section;
        let item = self.content.selection().next().cloned();
        let policy = if action == "edit" {
            item.as_ref()
                .and_then(|i| i.resource_policy.clone())
                .unwrap_or_else(|| "ask".into())
        } else {
            "ask".into()
        };
        let (id, old, addr) = if action == "add" {
            (None, String::new(), String::new())
        } else if let Some(item) = item {
            (
                Some(item.id),
                if action == "copy" {
                    format!("{} Copy", item.name)
                } else {
                    item.name
                },
                item.address.unwrap_or_default(),
            )
        } else {
            return;
        };
        let name = cx.new(|cx| TextInput::new(&old, "Name", cx).accessible_label("Name"));
        let address = cx.new(|cx| {
            TextInput::new(&addr, "Server address", cx).accessible_label("Server address")
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&address, |_, _, cx| cx.notify()).detach();
        window.focus(&name.read(cx).focus_handle(), cx);
        self.content.draft = Some(Draft {
            section,
            id,
            name,
            address,
            action,
            policy: policy.clone(),
            original: [old, addr, policy],
        });
        cx.notify();
    }

    fn file_form(&self, d: &Draft, cx: &Context<Self>) -> Div {
        let title = match d.action {
            "add" => "Add Server",
            "edit" => "Edit Server",
            "rename" if d.section == Screenshots => "Rename Screenshot",
            "rename" => "Rename World",
            _ => "Copy World",
        };
        let can_save = self.editable()
            && !self.content.saving
            && !self.content.loading
            && !d.name.read(cx).value().trim().is_empty()
            && (d.section != Servers || !d.address.read(cx).value().trim().is_empty());
        card().p_4().gap_3().child(section_title(title)).child("Name").child(d.name.clone())
            .when(d.section==Servers,|col|col.child("Server address").child(d.address.clone())
                .child(div().flex().items_center().gap_2().child("Resource packs")
                    .children([("ask","Ask"),("always","Always download"),("never","Never download")].map(|(key,label)|{
                        button(key,label,true).aria_selected(d.policy==key)
                            .when(d.policy==key,|b|b.bg(color("window.selection")).border_color(color("window.accent")))
                            .on_click(cx.listener(move|e,_,_,cx|{
                                if let Some(draft)=&mut e.content.draft {draft.policy=key.into();cx.notify();}
                            }))
                    }))))
            .when(d.section==Worlds,|col|col.child(muted("This name is also used for the world folder.")))
            .child(div().flex().gap_2().justify_end()
                .child(button("cancel-file-edit","Cancel",!self.content.saving)
                    .on_click(cx.listener(|e,_,_,cx|{e.content.draft=None;e.content.notice=None;cx.notify();})))
                .child(primary("save-file-edit",title,can_save)
                    .on_click(cx.listener(|e,_,_,cx|{
                        if let Some(d)=&e.content.draft {
                            let patch=json!({"action":d.action,"id":d.id,"name":d.name.read(cx).value(),"address":d.address.read(cx).value(),"resourcePolicy":d.policy});
                            e.change_files(patch,cx);
                        }
                    }))))
    }

    fn select_file(
        &mut self,
        index: usize,
        shift: bool,
        extend_selection: bool,
        cx: &mut Context<Self>,
    ) {
        self.cancel_upload_confirmation(cx);
        let c = &mut self.content;
        if shift && let Some(start) = c.anchor {
            let displayed = c.visible(cx);
            let start = displayed.iter().position(|&row| row == start);
            let end = displayed.iter().position(|&row| row == index);
            if let (Some(start), Some(end)) = (start, end) {
                c.selected = displayed[start.min(end)..=start.max(end)]
                    .iter()
                    .copied()
                    .collect();
            }
        } else {
            if !extend_selection {
                c.selected.clear();
            }
            if !c.selected.insert(index) {
                c.selected.remove(&index);
            }
            c.anchor = Some(index);
        }
        cx.notify();
    }

    fn resource_button<F>(
        &self,
        id: String,
        label: String,
        enabled: bool,
        cx: &Context<Self>,
        action: F,
    ) -> Stateful<Div>
    where
        F: Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    {
        let editor = cx.weak_entity();
        button(id.clone(), label, enabled)
            .accessibility_id(id)
            .when(!enabled, disabled_control)
            .when(enabled, |button| {
                let press = action.clone();
                let key = action.clone();
                button
                    .on_click(cx.listener(move |e, _, window, cx| action(e, window, cx)))
                    .on_key_down(
                        cx.listener(move |e, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "space" | "enter")
                                && !event.keystroke.modifiers.modified()
                            {
                                if !event.is_held {
                                    key(e, window, cx);
                                }
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        let _ = editor.update(cx, |e, cx| press(e, window, cx));
                    })
            })
    }

    fn sort_resources(&mut self, column: String, cx: &mut Context<Self>) {
        let c = &mut self.content;
        if c.loading || c.saving || c.resource_view_saving || !c.section.is_resource() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let descending = c
            .listing
            .column_preferences
            .resource_sort
            .as_ref()
            .is_some_and(|previous| previous.column == column && !previous.descending);
        let generation = c.generation;
        let mut params = c.params(&self.instance.id);
        params["action"] = json!("sortResources");
        params["column"] = json!(column);
        params["descending"] = json!(descending);
        c.resource_view_saving = true;
        c.notice = None;
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("instances.content.update", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<ResourceSort>(value).map_err(|error| error.to_string())
                });
            let _ = view.update(cx, |editor, cx| {
                let c = &mut editor.content;
                if c.generation != generation {
                    return;
                }
                c.resource_view_saving = false;
                match result {
                    Ok(sort) => {
                        c.listing.column_preferences.resource_sort = Some(sort);
                        c.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                    }
                    Err(error) => c.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn observe_resource_columns(cx: &mut Context<Self>) {
        cx.observe_global::<ResourceColumnsChanged>(|editor, cx| {
            let change = cx.global::<ResourceColumnsChanged>();
            let c = &editor.content;
            if cx.entity_id() == change.0
                || c.section != change.1
                || c.listing.column_preferences.override_resource_columns
            {
                return;
            }
            let Some(backend) = editor.backend.clone() else {
                return;
            };
            let generation = c.generation;
            let mut params = c.params(&editor.instance.id);
            params["columnsOnly"] = json!(true);
            cx.spawn(async move |view, cx| {
                let result = backend
                    .request("instances.content", params)
                    .await
                    .and_then(|value| {
                        serde_json::from_value::<ResourceColumnPreferences>(value)
                            .map_err(|error| error.to_string())
                    });
                let _ = view.update(cx, |editor, cx| {
                    let c = &mut editor.content;
                    if c.generation != generation
                        || c.listing.column_preferences.override_resource_columns
                    {
                        return;
                    }
                    match result {
                        Ok(preferences) => c.listing.column_preferences = preferences,
                        Err(error) => c.notice = Some(error),
                    }
                    cx.notify();
                });
            })
            .detach();
        })
        .detach();
    }

    fn save_resource_columns(&mut self, change: Value, cx: &mut Context<Self>) {
        let c = &mut self.content;
        if !c.section.is_resource()
            || !c.resource_columns_open
            || c.loading
            || c.saving
            || c.resource_view_saving
        {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let generation = c.generation;
        let mut params = c.params(&self.instance.id);
        params["action"] = json!("showResourceColumns");
        let section = c.section;
        params
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        c.resource_view_saving = true;
        c.notice = None;
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("instances.content.update", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<ResourceColumnPreferences>(value)
                        .map_err(|error| error.to_string())
                });
            let _ = view.update(cx, |editor, cx| {
                if change.get("column").is_some()
                    && result
                        .as_ref()
                        .is_ok_and(|prefs| !prefs.override_resource_columns)
                {
                    let source = cx.entity_id();
                    cx.set_global(ResourceColumnsChanged(source, section));
                }
                let c = &mut editor.content;
                if c.generation != generation {
                    return;
                }
                c.resource_view_saving = false;
                match result {
                    Ok(preferences) => {
                        if c.listing.column_preferences.resource_sort != preferences.resource_sort {
                            c.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        }
                        c.listing.column_preferences = preferences;
                    }
                    Err(error) => c.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn column_toggle<F>(
        &self,
        id: String,
        label: String,
        checked: bool,
        cx: &Context<Self>,
        action: F,
    ) -> Stateful<Div>
    where
        F: Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    {
        let enabled = self.editable()
            && !self.content.saving
            && !self.content.loading
            && !self.content.resource_view_saving;
        let mark = if checked { "✓" } else { "□" };
        self.resource_button(id, format!("{mark} {label}"), enabled, cx, action)
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
    }

    fn resource_column_picker(&self, cx: &Context<Self>) -> Stateful<Div> {
        let preferences = &self.content.listing.column_preferences;
        let instance_only = preferences.override_resource_columns;
        div()
            .id("installed-resource-column-picker")
            .accessibility_id("installed-resource-column-picker")
            .role(Role::Group)
            .aria_label("Installed resource columns")
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .bg(color("controls.card"))
            .rounded_md()
            .child(self.column_toggle(
                "installed-resource-columns-override".into(),
                "Only in this instance".into(),
                instance_only,
                cx,
                move |editor, _, cx| {
                    editor.save_resource_columns(json!({"override": !instance_only}), cx)
                },
            ))
            .children(
                preferences
                    .resource_columns
                    .iter()
                    .filter(|column| column.hideable)
                    .map(|column| {
                        let key = column.key.clone();
                        let visible = !column.shown;
                        self.column_toggle(
                            column.control_id("installed-resource-column"),
                            column.label.clone(),
                            column.shown,
                            cx,
                            move |editor, _, cx| {
                                editor.save_resource_columns(
                                    json!({"column": key, "visible": visible}),
                                    cx,
                                )
                            },
                        )
                    }),
            )
    }

    fn resource_header(&self, cx: &Context<Self>) -> Div {
        let c = &self.content;
        let enabled = self.editable() && !c.saving && !c.loading && !c.resource_view_saving;
        div()
            .flex()
            .flex_none()
            .h(px(32.))
            .items_center()
            .px_3()
            .border_b_1()
            .border_color(color("controls.divider"))
            .children(c.shown_columns().map(|(_, column)| {
                let sort = c
                    .listing
                    .column_preferences
                    .resource_sort
                    .as_ref()
                    .filter(|sort| sort.column == column.key);
                let label = match sort {
                    Some(sort) if sort.descending => format!("{} ↓", column.label),
                    Some(_) => format!("{} ↑", column.label),
                    None => column.label.clone(),
                };
                let accessible_label = match sort {
                    Some(sort) if sort.descending => format!("{}, descending", column.label),
                    Some(_) => format!("{}, ascending", column.label),
                    None => column.label.clone(),
                };
                let key = column.key.clone();
                div().w(column.width()).flex_none().pr_2().child(
                    self.resource_button(
                        column.control_id("installed-resource-sort"),
                        label,
                        enabled,
                        cx,
                        move |e, _, cx| e.sort_resources(key.clone(), cx),
                    )
                    .aria_label(accessible_label)
                    .w_full()
                    .justify_start(),
                )
            }))
    }

    fn file_row(&self, index: usize, cx: &Context<Self>) -> Stateful<Div> {
        let c = &self.content;
        let item = &c.listing.items[index];
        let selected = c.selected.contains(&index);
        let subtitle = match c.section {
            Worlds => Some(
                [
                    Some(item.id.clone()),
                    item.detail.clone(),
                    item.last_played.and_then(last_launch_label),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
            ),
            Servers | Logs => item.detail.clone(),
            _ if c.section.is_mod() && item.detail.is_some() => item.detail.clone(),
            _ if item.kind == "directory" => Some("Folder".into()),
            _ => item.size.map(|bytes| {
                if bytes >= 1024 * 1024 {
                    format!("{:.1} MiB", bytes as f64 / (1024. * 1024.))
                } else {
                    format!("{} KiB", bytes.div_ceil(1024))
                }
            }),
        };
        let row = div()
            .id(("file-row", index))
            .w_full()
            .role(Role::Button)
            .aria_label(item.name.clone())
            .aria_selected(selected)
            .flex()
            .items_center()
            .h(px(if c.section == Screenshots { 78. } else { 54. }))
            .px_3()
            .gap_3()
            .cursor_pointer()
            .border_b_1()
            .border_color(color("controls.divider"))
            .when(selected, |row| row.bg(color("window.selection")))
            .when(!selected && !c.section.is_resource(), |row| {
                row.hover(|s| s.bg(color("controls.rowHover")))
            })
            .on_click(cx.listener(move |e, event: &gpui::ClickEvent, _, cx| {
                let mods = event.modifiers();
                e.select_file(index, mods.shift, mods.platform, cx);
            }))
            .when(c.section.is_resource() || c.section == Screenshots, |row| {
                let editor = cx.weak_entity();
                let generation = c.generation;
                row.accessibility_id(c.section.resource_accessibility_id(&format!("row/{index}")))
                    .role(Role::ListBoxOption)
                    .focusable()
                    .tab_stop(true)
                    .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                        let _ = editor.update(cx, |editor, cx| {
                            if editor.content.generation == generation && !editor.content.saving {
                                editor.select_file(index, false, false, cx);
                            }
                        });
                    })
            });
        if c.section.is_resource() && !c.listing.column_preferences.resource_columns.is_empty() {
            return row
                .gap_0()
                .children(c.shown_columns().map(|(column_index, column)| {
                    let value = item
                        .resource_cells
                        .get(column_index)
                        .filter(|value| !value.is_empty())
                        .map(String::as_str)
                        .unwrap_or("—");
                    let cell = div()
                        .w(column.width())
                        .flex_none()
                        .pr_2()
                        .child(div().truncate().child(value.to_owned()));
                    if column.key == "Name" {
                        cell.when_some(item.detail.clone(), |cell, detail| {
                            cell.child(muted(detail).text_color(color("window.warning")).truncate())
                        })
                    } else {
                        cell.text_color(color("window.mutedText"))
                    }
                }));
        }
        let row = if c.section == Screenshots
            && let Some(path) = &item.path
        {
            row.child(
                gpui::img(path.clone())
                    .w(px(104.))
                    .h(px(59.))
                    .rounded_md()
                    .object_fit(gpui::ObjectFit::Contain),
            )
        } else if let Some(icon) = &item.icon_path {
            row.child(gpui::img(icon.clone()).size(px(34.)).rounded_md())
        } else if c.section == Servers
            && let Some(icon) = c.servers.icon(item)
        {
            row.child(
                div()
                    .id(("server-icon", index))
                    .accessibility_id(format!("instance-server-icon/{index}"))
                    .role(Role::Image)
                    .aria_label("Server icon")
                    .child(
                        gpui::img(gpui::ImageSource::Image(icon))
                            .size(px(34.))
                            .rounded_md(),
                    ),
            )
        } else {
            row.child(
                glyph(
                    if item.kind == "directory" && c.section != Worlds {
                        "folder"
                    } else {
                        c.section.info().1
                    },
                    color(if selected {
                        "window.accent"
                    } else {
                        "window.mutedText"
                    })
                    .into(),
                )
                .size(px(17.)),
            )
        };
        row.child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .when(!item.enabled, |r| r.text_color(color("window.mutedText")))
                        .child(item.name.clone()),
                )
                .when_some(subtitle, |d, v| {
                    d.child(
                        muted(v)
                            .truncate()
                            .when(c.section.is_mod() && item.detail.is_some(), |row| {
                                row.text_color(color("window.warning"))
                            }),
                    )
                }),
        )
        .when(c.section == Servers, |row| {
            row.children(c.servers.status(item, index))
        })
        .when(item.can_toggle, |d| {
            d.child(
                muted(if item.enabled { "Enabled" } else { "Disabled" })
                    .when(item.enabled, |r| r.text_color(color("window.success"))),
            )
        })
    }

    fn resource_homepages(&self) -> BTreeSet<url::Url> {
        self.content
            .selection()
            .filter_map(|item| item.resource_details.as_ref()?.homepage.as_deref())
            .filter_map(|raw| url::Url::parse(raw).ok())
            .filter(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
            .collect()
    }

    fn installed_resource_details(&self) -> Option<Stateful<Div>> {
        let c = &self.content;
        if !c.section.is_resource() || c.loading || c.saving || c.selected.len() != 1 {
            return None;
        }
        let item = c.selection().next()?;
        let details = item.resource_details.as_ref()?;
        let version = details
            .version
            .as_ref()
            .map(|value| format!("Version {value}"));
        let authors = details.authors.as_ref().map(|value| format!("By {value}"));
        let license = details
            .license
            .as_ref()
            .map(|value| format!("License {value}"));
        let pack_format = details
            .pack_format
            .map(|value| format!("Pack format {value}"));
        let fields = [
            ("version", version),
            ("authors", authors),
            ("license", license),
            ("provider", details.provider.clone()),
            ("pack-format", pack_format),
            ("filename", Some(item.id.clone())),
        ];
        let heading = div()
            .id("installed-resource-details-name")
            .accessibility_id("installed-resource-details-name")
            .role(Role::Heading)
            .aria_label(item.name.clone())
            .font_weight(FontWeight::SEMIBOLD)
            .child(item.name.clone());
        Some(
            div()
                .id("installed-resource-details")
                .accessibility_id("installed-resource-details")
                .role(Role::Group)
                .aria_label("Resource details")
                .flex()
                .flex_col()
                .max_h(px(160.))
                .overflow_y_scroll()
                .gap_1()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(color("controls.card"))
                .child(heading)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x_3()
                        .children(fields.into_iter().filter_map(|(key, value)| {
                            value.map(|value| {
                                let id = format!("installed-resource-details-{key}");
                                muted(value.clone())
                                    .id(id.clone())
                                    .accessibility_id(id)
                                    .role(Role::Label)
                                    .aria_label(value)
                            })
                        })),
                )
                .when_some(details.description.clone(), |panel, description| {
                    panel.child(
                        div()
                            .id("installed-resource-details-description")
                            .accessibility_id("installed-resource-details-description")
                            .role(Role::Label)
                            .aria_label(description.clone())
                            .child(description),
                    )
                }),
        )
    }

    fn copy_pictures(&mut self, image: bool, cx: &mut Context<Self>) {
        let paths = self
            .content
            .selection()
            .filter_map(|item| item.path.clone())
            .collect::<Vec<_>>();
        self.content.notice = (!macos::copy_screenshots(&paths, image))
            .then(|| "Couldn’t copy the selected screenshots.".to_string());
        cx.notify();
    }

    fn content_actions(&self, section: Section, visible_count: usize, cx: &Context<Self>) -> Div {
        let c = &self.content;
        let can_change = self.editable() && !c.loading && !c.saving;
        let ids = c
            .selection()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let mut row = div().flex().flex_none().flex_wrap().gap_2().items_center();
        let resource = section.is_resource();
        if resource && !c.loading && !c.saving {
            row = row.child(resource_count_status(c.resource_count(visible_count, cx)));
        }
        if resource {
            let enabled = !c.loading && !c.saving && !self.resource_homepages().is_empty();
            row = row.child(self.resource_button(
                "installed-resource-open-homepages".into(),
                "Open Homepages".into(),
                enabled,
                cx,
                |editor, _, cx| {
                    if !editor.content.loading && !editor.content.saving {
                        for url in editor.resource_homepages() {
                            cx.open_url(url.as_str());
                        }
                    }
                },
            ));
        }
        if section.is_mod() {
            let enabled = self.available && !c.loading && !c.saving && !c.listing.items.is_empty();
            row = row.child(self.resource_button(
                "mod-metadata-export-open".into(),
                "Export Metadata…".into(),
                enabled,
                cx,
                |editor, _, cx| editor.begin_mod_export(cx),
            ));
        }
        if section == Mods {
            let enabled = self.available && !c.loading && !c.saving && !c.listing.items.is_empty();
            row = row.child(self.resource_button(
                "mod-verify-dependencies-open".into(),
                "Verify Dependencies…".into(),
                enabled,
                cx,
                |editor, _, cx| editor.begin_dependency_verification(cx),
            ));
        }
        if ids.is_empty() {
            if resource {
                return row.when(visible_count > 1 && !c.loading && !c.saving, |row| {
                    row.child(muted("Use ⌘ or ⇧ to select multiple items"))
                });
            }
            return row.child(muted(if c.listing.items.is_empty() {
                String::new()
            } else if c.listing.items.len() == 1 {
                "1 item".into()
            } else {
                format!(
                    "{} items  ·  Use ⌘ or ⇧ to select multiple items",
                    c.listing.items.len()
                )
            }));
        }
        if ids.len() == 1
            && let Some(item) = c.selection().next()
        {
            if section == Worlds {
                let world = item.id.clone();
                row = row.child(
                    primary("play-world", "Play", can_change).on_click(cx.listener(
                        move |e, _, _, cx| e.play(Some(QuickPlay::World(world.clone())), cx),
                    )),
                );
                let world = item.id.clone();
                row = row.child(button("world-tools", "World Tools…", can_change).on_click(
                    cx.listener(move |editor, event: &gpui::ClickEvent, window, cx| {
                        editor.choose_world_tool(world.clone(), event.position(), window, cx);
                    }),
                ));
                for (action, label) in [("rename", "Rename"), ("copy", "Copy")] {
                    row = row.child(
                        button(action, label, can_change)
                            .on_click(cx.listener(move |e, _, w, cx| e.edit_file(action, w, cx))),
                    );
                }
                let id = item.id.clone();
                row = row.child(button("world-export", "Export ZIP", can_change).on_click(
                    cx.listener(move |e, _, _, cx| {
                        e.change_files(json!({"action":"export","id":id}), cx);
                    }),
                ));
                let target = (
                    item.id.clone(),
                    item.name.clone(),
                    item.world_identity.clone().unwrap_or_default(),
                );
                let generation = c.generation;
                let open_world_packs = move |e: &mut Self, cx: &mut Context<Self>| {
                    if e.content.current_world(&target.0, generation) {
                        e.content.world = Some(target.clone());
                        e.select(Page::Files(DataPacks), cx);
                    }
                };
                let press_world_packs = open_world_packs.clone();
                let editor = cx.weak_entity();
                row = row.child(
                    button("world-packs", "Data Packs", true)
                        .accessibility_id("world-data-packs")
                        .on_click(cx.listener(move |e, _, _, cx| open_world_packs(e, cx)))
                        .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                            let _ = editor.update(cx, |e, cx| press_world_packs(e, cx));
                        }),
                );
                if item.icon_path.is_some() {
                    let id = item.id.clone();
                    let revision = c.generation;
                    row = row.child(button("reset-icon", "Reset Icon", can_change).on_click(
                        cx.listener(move |_, _, w, cx| {
                            let reply = w.prompt(
                                PromptLevel::Warning,
                                "Move the world icon to the Trash?",
                                Some("Minecraft will create a new icon when you play."),
                                &["Cancel", "Reset Icon"],
                                cx,
                            );
                            let id = id.clone();
                            cx.spawn(async move |view, cx| {
                                if reply.await == Ok(1) {
                                    let _ = view.update(cx, |e, cx| {
                                        if e.content.generation == revision {
                                            e.change_files(
                                                json!({"action":"resetIcon","id":id}),
                                                cx,
                                            )
                                        }
                                    });
                                }
                            })
                            .detach();
                        }),
                    ));
                }
                if let Some(seed) = item.seed.clone() {
                    row = row.child(
                        button("world-seed", "Copy Seed", true).on_click(cx.listener(
                            move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(seed.clone()));
                            },
                        )),
                    );
                }
            } else if section == Servers {
                let address = item.address.clone().unwrap_or_default();
                row = row
                    .child(
                        primary("join-server", "Join", can_change && !address.is_empty()).on_click(
                            cx.listener(move |e, _, _, cx| {
                                e.play(Some(QuickPlay::Server(address.clone())), cx)
                            }),
                        ),
                    )
                    .child(
                        button("edit-server", "Edit", can_change)
                            .on_click(cx.listener(|e, _, w, cx| e.edit_file("edit", w, cx))),
                    );
                let pos = c.selected.first().copied().unwrap_or_default();
                for (dir, label, ok) in [
                    ("up", "Move Up", pos > 0),
                    ("down", "Move Down", pos + 1 < c.listing.items.len()),
                ] {
                    let id = item.id.clone();
                    row = row.child(button(dir, label, can_change && ok).on_click(cx.listener(
                        move |e, _, _, cx| {
                            e.change_files(json!({"action":"move","id":id,"direction":dir}), cx)
                        },
                    )));
                }
            } else if section == Logs {
                let id = item.id.clone();
                row = row.child(
                    primary("view-log", "View Log", self.available && !c.loading).on_click(
                        cx.listener(move |e, _, _, cx| {
                            e.read_log_file(id.clone(), cx);
                        }),
                    ),
                );
            } else if section == Screenshots
                && let Some(path) = item.path.clone()
            {
                row = row.child(
                    primary("open-image", "Open Image", true)
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&path))),
                );
            }
            if section == Screenshots {
                row = row
                    .child(
                        button("rename-image", "Rename", can_change)
                            .on_click(cx.listener(|e, _, w, cx| e.edit_file("rename", w, cx))),
                    )
                    .child(
                        button("copy-image", "Copy Image", true)
                            .on_click(cx.listener(|e, _, _, cx| e.copy_pictures(true, cx))),
                    );
            }
            if item.can_toggle
                && c.world.is_none()
                && matches!(
                    section,
                    Mods | ResourcePacks | TexturePacks | ShaderPacks | DataPacks
                )
            {
                let id = item.id.clone();
                row = row.child(super::downloads::download_control(
                    button("check-resource", "Check Version…", can_change),
                    "check-resource",
                    can_change,
                    cx,
                    move |_, w, cx| {
                        let request = w.prompt(
                            PromptLevel::Info,
                            "Look up this file on Modrinth?",
                            Some("Only the file’s SHA-512 hash is sent to identify the project."),
                            &["Cancel", "Check Version"],
                            cx,
                        );
                        let id = id.clone();
                        cx.spawn(async move |view, cx| {
                            if request.await == Ok(1) {
                                let _ = view
                                    .update(cx, |e, cx| e.check_download(section.key(), id, cx));
                            }
                        })
                        .detach();
                    },
                ));
            }
            if let Some(path) = item.path.clone() {
                row = row.child(
                    button("reveal-item", "Reveal", true)
                        .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path))),
                );
            }
        } else if !resource {
            row = row.child(muted(format!("{} selected", ids.len())));
        }
        if resource && can_change {
            let editor = cx.weak_entity();
            row = row.child(
                button("reset-update-metadata", "Reset Update Metadata", true)
                    .accessibility_id(section.resource_accessibility_id("reset-metadata"))
                    .on_click(cx.listener(|editor, _, window, cx| {
                        editor.reset_update_metadata(window, cx);
                    }))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        let _ = editor.update(cx, |editor, cx| {
                            editor.reset_update_metadata(window, cx);
                        });
                    }),
            );
        }
        if section == Screenshots {
            row = row.child(
                button("copy-images", "Copy Files", true)
                    .on_click(cx.listener(|e, _, _, cx| e.copy_pictures(false, cx))),
            );
        }
        if c.selection().all(|item| item.can_toggle) {
            for (enabled, label) in [(true, "Enable"), (false, "Disable")] {
                let changed = c
                    .selection()
                    .filter(|item| item.enabled != enabled)
                    .map(|item| item.id.clone())
                    .collect::<Vec<_>>();
                row = row.child(
                    button(label, label, can_change && !changed.is_empty()).on_click(cx.listener(
                        move |e, _, window, cx| {
                            e.change_resources(
                                json!({"action":"enable","ids":changed,"enabled":enabled}),
                                window,
                                cx,
                            );
                        },
                    )),
                );
            }
        }
        row.child(
            button(
                "remove-files",
                if section == Servers {
                    "Remove"
                } else {
                    "Move to Trash"
                },
                can_change,
            )
            .text_color(color("window.danger"))
            .on_click(cx.listener(|e, _, w, cx| e.trash_selected(w, cx))),
        )
    }

    pub(super) fn content_panel(&self, section: Section, width: f32, cx: &Context<Self>) -> Div {
        let c = &self.content;
        let change = self.editable() && !c.loading && !c.saving;
        let mut panel = div()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .gap_3()
            .px_5()
            .pt_2()
            .pb_4();
        if let Some(message) = &c.notice {
            panel = panel.child(
                div()
                    .id("instance-content-error")
                    .text_color(color("window.danger"))
                    .child(message.clone())
                    .when(section == Worlds, |notice| {
                        notice
                            .accessibility_id("instance-worlds-error")
                            .role(Role::Alert)
                            .aria_label(message.clone())
                    })
                    .when(section == Logs && c.log.is_some(), |notice| {
                        notice
                            .accessibility_id("archived-log-error")
                            .role(Role::Alert)
                            .aria_label(message.clone())
                    })
                    .when(section == Servers, |notice| {
                        notice
                            .accessibility_id("instance-servers-error")
                            .role(Role::Alert)
                            .aria_label(message.clone())
                    })
                    .when(section.is_resource(), |status| {
                        status
                            .accessibility_id(section.resource_accessibility_id("error"))
                            .role(Role::Status)
                            .aria_label(message.clone())
                    }),
            );
        } else if section.is_resource()
            && !c.loading
            && let Some(count) = c.metadata_removed
        {
            let message = if count == 0 {
                "No saved update metadata to reset."
            } else {
                "Update metadata reset."
            };
            panel = panel.child(
                div()
                    .id("resource-metadata-reset-status")
                    .accessibility_id(section.resource_accessibility_id("reset-status"))
                    .role(Role::Status)
                    .aria_label(message)
                    .text_color(color("window.mutedText"))
                    .child(message),
            );
        }
        panel = panel.children(self.upload_panel(section, cx));
        if let Some(updates) = self.updates_panel(cx) {
            return panel.child(updates);
        }
        if section.is_mod()
            && let Some(export) = &c.mod_export
        {
            return panel.child(self.mod_export_panel(export, cx));
        }
        if section == Mods
            && let Some(verification) = &c.dependency_verification
        {
            return panel.child(self.dependency_verification_panel(verification, cx));
        }
        if let Some(d) = &c.draft
            && d.section == section
        {
            return panel.child(self.file_form(d, cx));
        }
        if let Some(log) = &c.log
            && section == Logs
        {
            return panel.child(self.archived_log(log, width, cx));
        }
        if section.is_mod() {
            panel = panel.child(div().flex().items_center().gap_1().children(
                [Mods, CoreMods, NilMods].map(|tab| {
                    let title = tab.info().0;
                    let editor = cx.weak_entity();
                    button(title, title, true)
                        .accessibility_id(tab.resource_accessibility_id("tab"))
                        .aria_selected(section == tab)
                        .when(section == tab, |b| {
                            b.aria_label(format!("{}, {}", translate(title), translate("selected")))
                        })
                        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                            let _ = editor.update(cx, |e, cx| e.select(Page::Files(tab), cx));
                        })
                        .when(section == tab, |b| {
                            b.bg(color("window.selection"))
                                .border_color(color("window.accent"))
                        })
                        .on_click(cx.listener(move |e, _, _, cx| e.select(Page::Files(tab), cx)))
                }),
            ));
        }
        if section == DataPacks {
            panel=panel.child(if let Some((_,name,_))=&c.world {
                div().flex().gap_2().items_center().child(muted(format!("World · {name}")))
                    .child(button("all-data-packs","Global Packs",true).on_click(cx.listener(|e,_,_,cx|{
                        e.content.world=None;e.load_content(DataPacks,true,cx);
                    })))
            }else{muted("Global packs · To edit one world’s packs, select it in Worlds and choose Data Packs.")});
        }
        let can_download = matches!(
            section,
            Mods | ResourcePacks | TexturePacks | ShaderPacks | DataPacks
        );
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .px_3()
                    .h(px(30.))
                    .rounded_md()
                    .bg(color("controls.search"))
                    .gap_2()
                    .child(glyph("search", color("controls.searchIcon").into()).size(px(14.)))
                    .child(c.query.clone()),
            )
            .when(matches!(section, Worlds | Servers), |r| {
                let enabled = self.can_refresh_content(section);
                let editor = cx.weak_entity();
                let (id, accessibility_id) = if section == Worlds {
                    ("worlds-refresh", "instance-worlds-refresh")
                } else {
                    ("servers-refresh", "instance-servers-refresh")
                };
                r.child(
                    button(id, "Refresh", enabled)
                        .accessibility_id(accessibility_id)
                        .when(!enabled, disabled_control)
                        .when(enabled, |b| {
                            b.on_click(
                                cx.listener(move |e, _, _, cx| e.refresh_content(section, cx)),
                            )
                            .on_key_down(cx.listener(
                                move |e, event: &gpui::KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_str(), "space" | "enter")
                                        && !event.keystroke.modifiers.modified()
                                    {
                                        if !event.is_held {
                                            e.refresh_content(section, cx);
                                        }
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .on_a11y_action(
                                gpui::AccessibleAction::Click,
                                move |_, _, cx| {
                                    let _ = editor.update(cx, |editor, cx| {
                                        editor.refresh_content(section, cx);
                                    });
                                },
                            )
                        }),
                )
            })
            .when(section != Servers, |r| {
                r.child(
                    button(
                        "open-dir",
                        "Folder",
                        !c.listing.directory.as_os_str().is_empty(),
                    )
                    .on_click(cx.listener(|e, _, _, cx| {
                        let path = &e.content.listing.directory;
                        if path.is_dir() {
                            cx.open_with_system(path);
                        } else if !path.as_os_str().is_empty() {
                            e.content.notice = Some("Add an item to create this folder.".into());
                            cx.notify();
                        }
                    })),
                )
            })
            .when_some(c.listing.config_directory.clone(), |r, dir| {
                r.child(
                    button("config-folder", "Configs", true)
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&dir))),
                )
            })
            .when(section != Logs, |r| {
                let editor = cx.weak_entity();
                let add = button(
                    "add-file",
                    match section {
                        Worlds => "Import…",
                        Servers => "Add Server",
                        _ => "Add Local…",
                    },
                    change,
                )
                .when(section.is_resource(), |add| {
                    add.accessibility_id("installed-resource-add")
                        .when(!change, disabled_control)
                        .when(change, |add| {
                            add.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                                let _ =
                                    editor.update(cx, |editor, cx| editor.add_files(window, cx));
                            })
                        })
                });
                r.child(add.on_click(cx.listener(move |e, _, window, cx| {
                    if section == Servers {
                        e.edit_file("add", window, cx);
                    } else {
                        e.add_files(window, cx);
                    }
                })))
            })
            .when(section == Screenshots, |r| {
                r.child(self.upload_button(Screenshots, cx))
            })
            .when(section.is_resource(), |r| {
                let enabled = !c.listing.column_preferences.resource_columns.is_empty()
                    && !c.loading
                    && !c.saving;
                r.child(
                    self.resource_button(
                        "installed-resource-columns".into(),
                        "Columns".into(),
                        enabled,
                        cx,
                        |editor, _, cx| {
                            editor.content.resource_columns_open =
                                !editor.content.resource_columns_open;
                            cx.notify();
                        },
                    )
                    .aria_expanded(c.resource_columns_open),
                )
            })
            .when(!c.listing.items.is_empty() && section.is_resource(), |r| {
                r.child(
                    button("copy-items", "Copy List", true).on_click(cx.listener(|e, _, _, cx| {
                        let names = e
                            .content
                            .listing
                            .items
                            .iter()
                            .map(|i| {
                                format!("{}{}", i.name, if i.enabled { "" } else { " (disabled)" })
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        cx.write_to_clipboard(ClipboardItem::new_string(names));
                    })),
                )
            })
            .when(section == Logs && !c.listing.items.is_empty(), |r| {
                r.child(
                    button("all-log-files", "Select All", true).on_click(cx.listener(
                        |e, _, _, cx| {
                            e.content.selected = e.content.visible(cx).into_iter().collect();
                            cx.notify();
                        },
                    )),
                )
            })
            .when(can_download, |r| {
                let enabled = change
                    && !c.applying_updates
                    && if c.selected.is_empty() {
                        c.listing.items.iter().any(|item| item.can_toggle)
                    } else {
                        c.selection().any(|item| item.can_toggle)
                    };
                let label = if c.selected.is_empty() {
                    "Check All Updates…"
                } else {
                    "Check Selected Updates…"
                };
                r.child(super::downloads::download_control(
                    button("resource-update-open", label, enabled),
                    "resource-update-open",
                    enabled,
                    cx,
                    |editor, _, cx| editor.open_update_options(cx),
                ))
            })
            .when(can_download, |r| {
                let world = c.world.clone();
                r.child(super::downloads::download_control(
                    primary("browse-downloads", "Download…", change),
                    "instance-content-browse-downloads",
                    change,
                    cx,
                    move |editor, _, cx| editor.browse_downloads(section.key(), world.clone(), cx),
                ))
            });
        let visible = c.visible(cx);
        let visible_count = visible.len();
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .border_1()
            .border_color(color("controls.divider"))
            .rounded(px(9.))
            .bg(color("controls.card"))
            .overflow_hidden()
            .when(section.is_resource() && change, |body| {
                body.drag_over(|style, _: &gpui::ExternalPaths, _, _| {
                    style.border_color(color("window.accent"))
                })
                .on_drop(cx.listener(
                    move |e, paths: &gpui::ExternalPaths, _, cx| {
                        if e.content.section == section && !paths.paths().is_empty() {
                            e.change_files(json!({"action":"add","paths":paths.paths()}), cx);
                        }
                    },
                ))
            });
        let body = if visible.is_empty() || c.loading || c.saving {
            let text = if c.saving {
                "Saving changes…".into()
            } else if c.loading {
                "Loading…".into()
            } else if !c.listing.items.is_empty() {
                "No matching items".into()
            } else if section.is_resource() && change {
                "Drop local files here or choose Add Local…".into()
            } else {
                format!("No {}", section.info().0.to_lowercase())
            };
            let body = body
                .items_center()
                .justify_center()
                .gap_3()
                .child(glyph(section.info().1, color("window.mutedText").into()).size(px(29.)));
            if section.is_resource() && (c.loading || c.saving) {
                body.child(resource_count_status(text))
            } else if section == Worlds {
                body.child(
                    muted(text.clone())
                        .id("instance-content-status")
                        .accessibility_id("instance-worlds-status")
                        .role(Role::Status)
                        .aria_label(text),
                )
            } else {
                body.child(muted(text))
            }
        } else {
            let rows = uniform_list(
                "instance-files",
                visible_count,
                cx.processor(move |e, range: Range<usize>, _, cx| {
                    range
                        .filter_map(|i| visible.get(i))
                        .filter(|&&i| i < e.content.listing.items.len())
                        .map(|&i| e.file_row(i, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&c.scroll)
            .size_full();
            body.child(rows)
        };
        let panel = panel
            .child(bar)
            .when(section == Servers, |panel| {
                panel.children(c.servers.summary())
            })
            .when(section.is_resource() && c.resource_columns_open, |panel| {
                panel.child(self.resource_column_picker(cx))
            })
            .when(c.resource_view_saving, |panel| {
                panel.child(
                    muted("Saving table preferences…")
                        .id("installed-resource-view-status")
                        .accessibility_id("installed-resource-view-status")
                        .role(Role::Status)
                        .aria_label("Saving table preferences…"),
                )
            });
        let panel = if section.is_resource() {
            let width = c
                .shown_columns()
                .fold(px(24.), |total, (_, column)| total + column.width());
            let scroll = &c.resource_scroll;
            panel.child(
                super::super::scrollbar::horizontal_viewport(
                    scroll,
                    color("controls.card"),
                    super::super::scrollbar::Axis::Horizontal
                        .region("installed-resource-list", scroll)
                        .accessibility_id("installed-resource-list")
                        .role(Role::Group)
                        .aria_label("Installed resources")
                        .min_h_0()
                        .flex_1()
                        .child(
                            div()
                                .size_full()
                                .min_w(width)
                                .flex()
                                .flex_col()
                                .when(
                                    !c.listing.column_preferences.resource_columns.is_empty(),
                                    |table| table.child(self.resource_header(cx)),
                                )
                                .child(body),
                        ),
                )
                .min_h_0()
                .flex_1()
                .child(super::super::scrollbar::horizontal_track(
                    "installed-resource-horizontal",
                    scroll,
                )),
            )
        } else {
            panel.child(body)
        };
        panel
            .when_some(self.installed_resource_details(), |panel, details| {
                panel.child(details)
            })
            .child(self.content_actions(section, visible_count, cx))
    }
}
