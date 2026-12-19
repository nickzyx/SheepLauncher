use std::collections::BTreeSet;

use gpui::{
    AccessibleAction, Context, Div, Entity, KeyDownEvent, PromptLevel, Role, ScrollHandle,
    SharedString, Stateful, Toggled, Window, div, prelude::*, px,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::view::disabled_control;
use super::{Editor, Page, Section, button, color, primary, with_scrollbar};
use crate::workspace::input::TextInput;

#[derive(Clone, Deserialize)]
struct Project {
    id: String,
    name: String,
    description: String,
    author: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Projects {
    projects: Vec<Project>,
    next_offset: Option<i32>,
    #[serde(default)]
    missing_loader: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    id: String,
    name: String,
    filename: String,
    release_type: String,
    required_dependencies: usize,
    optional_dependencies: usize,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Dependency {
    pub(super) project_id: String,
    pub(super) version_id: String,
}

#[derive(Deserialize)]
struct Versions {
    versions: Vec<Version>,
    project: ProjectDetails,
}

#[derive(Deserialize)]
struct ProjectDetails {
    body: String,
    archived: bool,
    homepage: String,
    issues: String,
    source: String,
    wiki: String,
    discord: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Installed {
    filename: String,
    backup_path: Option<String>,
    installed_dependencies: usize,
    installed_projects: usize,
    #[serde(default)]
    metadata_warning: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InstallPlan {
    #[serde(default)]
    queued: Vec<PlannedFile>,
    #[serde(default)]
    optional_choices: Vec<OptionalChoice>,
    pub(super) dependencies: Vec<PlannedFile>,
    pub(super) satisfied_dependencies: Vec<PlannedFile>,
    pub(super) manual_dependencies: Vec<Dependency>,
    pub(super) manual_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionalChoice {
    project_id: String,
    name: String,
    filename: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlannedFile {
    project_id: String,
    name: String,
    filename: String,
    #[serde(default)]
    required_by: Vec<String>,
}

impl PlannedFile {
    pub(super) fn display(&self) -> String {
        let mut text = format!("{} · {}", self.name, self.filename);
        if !self.required_by.is_empty() {
            text.push_str(&format!(" · Required by {}", self.required_by.join(", ")));
        }
        text
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identified {
    filename: String,
    sha512: String,
    project_id: String,
    current_version_id: String,
    current_version: String,
    homepage: String,
    dependencies: Vec<Dependency>,
}

const SEARCH_SORTS: [(&str, &str); 5] = [
    ("relevance", "Relevance"),
    ("downloads", "Downloads"),
    ("follows", "Follows"),
    ("newest", "Newest"),
    ("updated", "Last Updated"),
];

struct SearchFilters {
    visible: bool,
    game: Entity<TextInput>,
    loader: Entity<TextInput>,
    category: Entity<TextInput>,
    applied: Value,
}

impl SearchFilters {
    fn new(cx: &mut Context<Editor>) -> Self {
        let field = |cx: &mut Context<Editor>, name: &'static str, id| {
            cx.new(|cx| {
                TextInput::new("", name, cx)
                    .inline()
                    .accessible_label(name)
                    .accessible_id(id)
            })
        };
        Self {
            visible: false,
            game: field(cx, "Minecraft version", "download-filter-game"),
            loader: field(cx, "Mod loader", "download-filter-loader"),
            category: field(cx, "Modrinth category", "download-filter-category"),
            applied: json!({}),
        }
    }

    fn reset(&mut self, cx: &mut Context<Editor>) {
        for field in [&self.game, &self.loader, &self.category] {
            field.update(cx, |input, cx| input.set_value(String::new(), cx));
        }
        self.applied = json!({});
    }
}

struct QueuedProject {
    project: Project,
    version: Version,
}

struct QueueReview {
    params: Value,
    reply: Value,
    plan: InstallPlan,
    selected_optional: BTreeSet<String>,
    reviewed_optional: BTreeSet<String>,
}

pub(super) struct Downloads {
    curseforge: bool,
    section: &'static str,
    world: Option<(String, String, String)>,
    search: Entity<TextInput>,
    scroll: ScrollHandle,
    projects: Vec<Project>,
    queue: Vec<QueuedProject>,
    queue_review: Option<QueueReview>,
    query: String,
    sort: &'static str,
    missing_loader: bool,
    pub(super) resume_after_loader: bool,
    filters: SearchFilters,
    offset: i32,
    next_offset: Option<i32>,
    selected: Option<Project>,
    details: Option<ProjectDetails>,
    show_description: bool,
    identified: Option<Identified>,
    versions_requested: bool,
    pub(super) version_popup: bool,
    versions: Vec<Version>,
    busy: bool,
    installing: bool,
    generation: u64,
    notice: Option<String>,
}

impl Downloads {
    pub(super) fn new(cx: &mut Context<Editor>) -> Self {
        let search = cx.new(|cx| {
            TextInput::new("", "Search Modrinth", cx)
                .inline()
                .accessible_label("Search Modrinth")
                .accessible_id("download-search-query")
        });
        Self {
            section: "mods",
            curseforge: false,
            world: None,
            search,
            scroll: ScrollHandle::new(),
            projects: Vec::new(),
            queue: Vec::new(),
            queue_review: None,
            query: String::new(),
            sort: "relevance",
            missing_loader: false,
            resume_after_loader: false,
            filters: SearchFilters::new(cx),
            offset: 0,
            next_offset: None,
            selected: None,
            details: None,
            show_description: false,
            identified: None,
            versions_requested: false,
            version_popup: false,
            versions: Vec::new(),
            busy: false,
            installing: false,
            generation: 0,
            notice: None,
        }
    }

    pub(super) fn section(&self) -> Section {
        match self.section {
            "texturepacks" => Section::TexturePacks,
            "resourcepacks" => Section::ResourcePacks,
            "shaderpacks" => Section::ShaderPacks,
            "datapacks" => Section::DataPacks,
            _ => Section::Mods,
        }
    }

    pub(super) fn title(&self) -> &'static str {
        match self.section {
            "texturepacks" => "Download Texture Packs",
            "resourcepacks" => "Download Resource Packs",
            "shaderpacks" => "Download Shader Packs",
            "datapacks" => "Download Data Packs",
            _ => "Download Mods",
        }
    }
}

impl Editor {
    pub(super) fn browse_downloads(
        &mut self,
        section: &'static str,
        world: Option<(String, String, String)>,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.downloads.installing {
            return;
        }
        if self.downloads.section != section || self.downloads.world != world {
            self.downloads.queue.clear();
        }
        self.downloads.version_popup = false;
        self.downloads.curseforge = false;
        self.downloads.section = section;
        self.downloads.world = world;
        self.downloads.sort = "relevance";
        self.downloads.missing_loader = false;
        self.downloads.resume_after_loader = false;
        self.downloads.filters.visible = false;
        self.downloads.filters.reset(cx);
        self.downloads.queue_review = None;
        self.downloads
            .search
            .update(cx, |input, cx| input.set_value(String::new(), cx));
        self.downloads.projects.clear();
        self.downloads.busy = false;
        self.select(Page::Downloads, cx);
        self.search_downloads(String::new(), 0, cx);
    }

    pub(super) fn check_download(
        &mut self,
        section: &'static str,
        filename: String,
        cx: &mut Context<Self>,
    ) {
        if !self.available || self.downloads.installing {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = self.instance.id.clone();
        self.downloads.curseforge = false;
        if self.downloads.section != section || self.downloads.world.is_some() {
            self.downloads.queue.clear();
        }
        self.downloads.queue_review = None;
        self.downloads.section = section;
        self.downloads.world = None;
        self.downloads.missing_loader = false;
        self.downloads.generation = self.downloads.generation.wrapping_add(1);
        let generation = self.downloads.generation;
        self.downloads.selected = None;
        self.downloads.details = None;
        self.downloads.show_description = false;
        self.downloads.identified = None;
        self.downloads.versions_requested = false;
        self.downloads.versions.clear();
        self.downloads.projects.clear();
        self.downloads.offset = 0;
        self.downloads.next_offset = None;
        self.downloads.scroll = ScrollHandle::new();
        self.downloads.busy = true;
        self.downloads.notice = None;
        self.downloads.version_popup = section == "mods" && self.page == Page::MODS;
        if self.downloads.version_popup {
            cx.notify();
        } else {
            self.select(Page::Downloads, cx);
        }
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.downloads",
                    json!({"instanceId": id, "section": section, "fileId": filename}),
                )
                .await
                .and_then(|value| {
                    serde_json::from_value::<Identified>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                let downloads = &mut editor.downloads;
                if downloads.generation != generation {
                    return;
                }
                downloads.busy = false;
                match result {
                    Ok(identified) => {
                        let project = Project {
                            id: identified.project_id.clone(),
                            name: identified.filename.clone(),
                            description: format!(
                                "Installed version: {}",
                                identified.current_version
                            ),
                            author: String::new(),
                        };
                        downloads.identified = Some(identified);
                        if downloads.version_popup {
                            editor.select_download_project(project, cx);
                            return;
                        }
                        downloads.selected = Some(project);
                    }
                    Err(error) => downloads.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn resume_mod_downloads_after_loader(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.downloads.resume_after_loader) && self.page == Page::Version {
            self.browse_downloads("mods", None, cx);
        }
    }

    fn apply_search_filters(&mut self, reset: bool, cx: &mut Context<Self>) {
        let input = self.downloads.search.read(cx);
        if self.downloads.busy || input.is_composing() {
            return;
        }
        let query = input.value().trim().to_owned();
        let filters = &mut self.downloads.filters;
        if [&filters.game, &filters.loader, &filters.category]
            .iter()
            .any(|field| field.read(cx).is_composing())
        {
            return;
        }
        if reset {
            filters.reset(cx);
        } else {
            let proposed = json!({
                "gameVersion": filters.game.read(cx).value().trim(),
                "loader": if self.downloads.section == "mods" { filters.loader.read(cx).value().trim() } else { "" },
                "category": filters.category.read(cx).value().trim(),
            });
            if ["gameVersion", "loader", "category"].iter().any(|key| {
                proposed[*key]
                    .as_str()
                    .is_some_and(|value| value.len() > 64)
            }) {
                self.reject_search("Use at most 64 bytes per search filter.", cx);
                return;
            }
            filters.applied = proposed;
        }
        self.search_downloads(query, 0, cx);
    }

    fn reject_search(&mut self, message: &str, cx: &mut Context<Self>) {
        self.downloads.projects.clear();
        self.downloads.offset = 0;
        self.downloads.next_offset = None;
        self.downloads.notice = Some(message.into());
        cx.notify();
    }

    fn search_downloads(&mut self, query: String, offset: i32, cx: &mut Context<Self>) {
        if self.downloads.busy || !self.available {
            return;
        }
        if query.len() > 256 {
            self.reject_search("Invalid Modrinth search query or page.", cx);
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.downloads.notice = Some("The Sheep backend is unavailable.".into());
            cx.notify();
            return;
        };
        let id = self.instance.id.clone();
        let section = self.downloads.section;
        let world = self.downloads.world.clone();
        let sort = self.downloads.sort;
        let filters = self.downloads.filters.applied.clone();
        self.downloads.generation = self.downloads.generation.wrapping_add(1);
        let generation = self.downloads.generation;
        self.downloads.busy = true;
        self.downloads.selected = None;
        self.downloads.details = None;
        self.downloads.show_description = false;
        self.downloads.identified = None;
        self.downloads.versions_requested = false;
        self.downloads.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.downloads",
                    download_params(json!({"instanceId": id, "section": section, "query": query, "offset": offset, "sort": sort, "filters": filters}), &world),
                )
                .await
                .and_then(|value| {
                    serde_json::from_value::<Projects>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                let downloads = &mut editor.downloads;
                if generation != downloads.generation {
                    return;
                }
                downloads.busy = false;
                match result {
                    Ok(data) => {
                        downloads.projects = data.projects;
                        downloads.missing_loader = data.missing_loader;
                        downloads.offset = offset;
                        downloads.next_offset = data.next_offset;
                        downloads.query = query;
                        downloads.scroll = ScrollHandle::new();
                    }
                    Err(error) => {
                        downloads.projects.clear();
                        downloads.offset = 0;
                        downloads.next_offset = None;
                        downloads.notice = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_download_project(&mut self, project: Project, cx: &mut Context<Self>) {
        if self.downloads.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = self.instance.id.clone();
        let section = self.downloads.section;
        let world = self.downloads.world.clone();
        let project_id = project.id.clone();
        let generation = self.downloads.generation;
        self.downloads.selected = Some(project);
        self.downloads.details = None;
        self.downloads.show_description = false;
        self.downloads.versions_requested = true;
        self.downloads.versions.clear();
        self.downloads.scroll = ScrollHandle::new();
        self.downloads.busy = true;
        self.downloads.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.downloads",
                    download_params(
                        json!({"instanceId": id, "section": section, "projectId": project_id}),
                        &world,
                    ),
                )
                .await
                .and_then(|value| {
                    serde_json::from_value::<Versions>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                let downloads = &mut editor.downloads;
                if generation != downloads.generation {
                    return;
                }
                downloads.busy = false;
                match result {
                    Ok(data) => {
                        downloads.details = Some(data.project);
                        downloads.versions = data.versions;
                    }
                    Err(error) => downloads.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_download_queue(
        &mut self,
        project: Project,
        version: Version,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.downloads.busy {
            return;
        }
        let queue = &mut self.downloads.queue;
        if let Some(index) = queue
            .iter()
            .position(|entry| entry.project.id == project.id)
        {
            if queue[index].version.id == version.id {
                queue.remove(index);
            } else {
                queue[index] = QueuedProject { project, version };
            }
        } else if queue.len() < 12 {
            queue.push(QueuedProject { project, version });
        }
        cx.notify();
    }

    fn review_download_queue(&mut self, cx: &mut Context<Self>) {
        let queue: Vec<_> = self
            .downloads
            .queue
            .iter()
            .map(|entry| json!({"projectId": entry.project.id, "versionId": entry.version.id}))
            .collect();
        if !queue.is_empty() {
            self.request_download_review(self.download_queue_params(queue), cx);
        }
    }

    fn download_queue_params(&self, queue: Vec<Value>) -> Value {
        download_params(
            json!({"instanceId": self.instance.id, "section": self.downloads.section, "queue": queue}),
            &self.downloads.world,
        )
    }

    fn request_download_review(&mut self, params: Value, cx: &mut Context<Self>) {
        if !self.editable() || self.downloads.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let generation = self.downloads.generation;
        self.downloads.busy = true;
        self.downloads.queue_review = None;
        self.downloads.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend.request("instances.downloads", params.clone()).await;
            let _ = editor.update(cx, |editor, cx| {
                if editor.downloads.generation != generation {
                    return;
                }
                editor.downloads.busy = false;
                match result.and_then(|reply| {
                    let reviewed_optional: BTreeSet<String> = params
                        .get("optionalProjects")
                        .and_then(|value| serde_json::from_value(value.clone()).ok())
                        .unwrap_or_default();
                    serde_json::from_value::<InstallPlan>(reply.clone())
                        .map(|plan| QueueReview {
                            params,
                            reply,
                            plan,
                            selected_optional: reviewed_optional.clone(),
                            reviewed_optional,
                        })
                        .map_err(|error| error.to_string())
                }) {
                    Ok(review) => editor.downloads.queue_review = Some(review),
                    Err(error) => editor.downloads.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_optional_choices(&mut self, cx: &mut Context<Self>) {
        if let Some(review) = &self.downloads.queue_review {
            let mut params = review.params.clone();
            params["optionalProjects"] = json!(review.selected_optional);
            self.request_download_review(params, cx);
        }
    }

    fn submit_download_queue(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.downloads.busy {
            return;
        }
        let Some(review) = self.downloads.queue_review.take() else {
            return;
        };
        if review.selected_optional != review.reviewed_optional {
            self.downloads.queue_review = Some(review);
            return;
        }
        self.install_download(review.params, Some(review.reply), cx);
    }

    fn confirm_download(
        &mut self,
        project: String,
        version: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.downloads.busy {
            return;
        }
        if self.downloads.identified.is_none() && version.optional_dependencies > 0 {
            let queue = vec![json!({"projectId": project, "versionId": version.id})];
            self.request_download_review(self.download_queue_params(queue), cx);
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let mut params = download_params(
            json!({
                "instanceId": self.instance.id,
                "section": self.downloads.section,
                "projectId": project,
                "versionId": version.id,
            }),
            &self.downloads.world,
        );
        let replacement = self.downloads.identified.is_some();
        if let Some(source) = &self.downloads.identified {
            params["source"] = json!({"filename": source.filename, "sha512": source.sha512});
        }
        if version.required_dependencies == 0 && !replacement {
            self.install_download(params, None, cx);
            return;
        }

        self.downloads.busy = true;
        self.downloads.notice = None;
        let generation = self.downloads.generation;
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let result = backend.request("instances.downloads", params.clone()).await;
            let prompt = cx.update(|window, app| {
                editor.update(app, |editor, cx| {
                    if editor.downloads.generation != generation {
                        return None;
                    }
                    editor.downloads.busy = false;
                    cx.notify();
                    if !editor.current_download_project(&project, generation) {
                        return None;
                    }
                    let (value, plan) = match result.and_then(|value| {
                        let plan = serde_json::from_value::<InstallPlan>(value.clone())
                            .map_err(|error| error.to_string())?;
                        Ok((value, plan))
                    }) {
                        Ok(plan) => plan,
                        Err(error) => {
                            editor.downloads.notice = Some(error);
                            return None;
                        }
                    };
                    if !replacement
                        && plan.dependencies.is_empty()
                        && plan.satisfied_dependencies.is_empty()
                        && plan.manual_count == 0
                    {
                        editor.install_download(params.clone(), Some(value), cx);
                        return None;
                    }
                    let (title, details, confirm) = installation_prompt(&plan, replacement);
                    Some((
                        window.prompt(
                            PromptLevel::Warning,
                            title,
                            Some(&details),
                            &[confirm, "Cancel"],
                            cx,
                        ),
                        value,
                    ))
                })
            });
            if let Ok(Ok(Some((prompt, plan)))) = prompt
                && prompt.await == Ok(0)
            {
                let _ = cx.update(|_, app| {
                    editor.update(app, |editor, cx| {
                        if editor.current_download_project(&project, generation) {
                            editor.install_download(params, Some(plan), cx);
                        }
                    })
                });
            }
        })
        .detach();
    }

    pub(super) fn close_mod_version_popup(&mut self) -> bool {
        if self.downloads.version_popup && self.downloads.installing {
            return false;
        }
        if std::mem::take(&mut self.downloads.version_popup) {
            self.downloads.generation = self.downloads.generation.wrapping_add(1);
            self.downloads.busy = false;
        }
        true
    }

    pub(super) fn mod_version_popup_busy(&self) -> bool {
        self.downloads.version_popup && self.downloads.installing
    }

    pub(super) fn mod_version_popup_body(&self, cx: &Context<Self>) -> Div {
        let state = &self.downloads;
        if state.selected.is_some() {
            return self.download_panel(cx);
        }
        let (label, role) = if let Some(error) = &state.notice {
            (error.as_str(), Role::Alert)
        } else {
            ("Identifying the installed mod on Modrinth…", Role::Status)
        };
        div().flex_1().child(
            download_hint(label.to_owned())
                .id("download-progress")
                .accessibility_id("download-progress")
                .role(role)
                .aria_label(label.to_owned()),
        )
    }

    fn current_download_project(&self, project: &str, generation: u64) -> bool {
        (self.page == Page::Downloads || self.downloads.version_popup)
            && self.downloads.generation == generation
            && self
                .downloads
                .selected
                .as_ref()
                .is_some_and(|item| item.id == project)
    }

    fn install_download(&mut self, mut params: Value, plan: Option<Value>, cx: &mut Context<Self>) {
        if !self.editable() || self.downloads.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let queued = params.get("queue").and_then(Value::as_array).cloned();
        params["action"] = json!(if queued.is_some() {
            "installQueue"
        } else if params.get("source").is_some() {
            "replace"
        } else {
            "install"
        });
        if let Some(plan) = plan {
            params["confirmedPlan"] = plan;
        }
        self.downloads.busy = true;
        self.downloads.installing = true;
        self.downloads.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.downloads.update", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<Installed>(value).map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.downloads.busy = false;
                editor.downloads.installing = false;
                match result {
                    Ok(installed) => {
                        let section = editor.downloads.section();
                        let mut notice = if let Some(backup) = installed.backup_path {
                            editor.downloads.identified = None;
                            editor.downloads.selected = None;
                            editor.downloads.versions.clear();
                            format!("Replaced {}. Backup: {backup}", installed.filename)
                        } else if let Some(queued) = queued {
                            editor.downloads.queue.retain(|entry| {
                                !queued.iter().any(|item| {
                                    item["projectId"].as_str() == Some(entry.project.id.as_str())
                                        && item["versionId"].as_str()
                                            == Some(entry.version.id.as_str())
                                })
                            });
                            if installed.installed_projects == 1 {
                                "Installed 1 queued project.".into()
                            } else {
                                format!(
                                    "Installed {} queued projects.",
                                    installed.installed_projects
                                )
                            }
                        } else {
                            format!("Installed {}.", installed.filename)
                        };
                        if installed.installed_dependencies > 0 {
                            let count = installed.installed_dependencies;
                            let noun = if count == 1 {
                                "dependency"
                            } else {
                                "dependencies"
                            };
                            notice.push_str(&format!(" Installed {count} required {noun}."));
                        }
                        if installed.metadata_warning {
                            notice.push_str(" Some compatibility metadata could not be saved.");
                        }
                        editor.downloads.notice = Some(notice);
                        editor.rediscover(cx);
                        if editor.page == Page::Files(section) {
                            editor.select(Page::Files(section), cx);
                        }
                    }
                    Err(error) => editor.downloads.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn download_panel(&self, cx: &Context<Self>) -> Div {
        let state = &self.downloads;
        let body = div().flex().flex_col().flex_1().min_h_0().gap_3().when(
            state.queue_review.is_none()
                && !state.busy
                && (state.curseforge || state.selected.is_none()),
            |body| {
                body.child(div().flex().items_center().gap_2().children(
                    [(false, "Modrinth"), (true, "CurseForge")].into_iter().map(
                        |(curseforge, label)| {
                            let selected = state.curseforge == curseforge;
                            let id = ("download-source", curseforge as usize);
                            let item = if selected {
                                primary(id, label, true)
                            } else {
                                button(id, label, true)
                            };
                            item.on_click(cx.listener(move |editor, _, _, cx| {
                                if !editor.downloads.installing {
                                    editor.downloads.curseforge = curseforge;
                                    cx.notify();
                                }
                            }))
                        },
                    ),
                ))
            },
        );
        if let Some(review) = &state.queue_review {
            let heading = "Review Downloads";
            let references = dependency_references(&review.plan.manual_dependencies);
            let changed = review.selected_optional != review.reviewed_optional;
            let can_install = self.editable() && !changed;
            return body.child(
                div()
                    .id("download-queue-review-panel")
                    .accessibility_id("download-queue-review-panel")
                    .role(Role::Group)
                    .aria_label(heading)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(heading))
                    .child(
                        div()
                            .id("download-queue-review-files")
                            .overflow_y_scroll()
                            .max_h(px(320.))
                            .children(
                                review
                                    .plan
                                    .queued
                                    .iter()
                                    .map(|file| planned_row("selected", None, file)),
                            )
                            .children(
                                review
                                    .plan
                                    .dependencies
                                    .iter()
                                    .map(|file| planned_row("required", Some("Required"), file)),
                            )
                            .children(review.plan.satisfied_dependencies.iter().map(|file| {
                                planned_row("installed", Some("Already installed"), file)
                            }))
                            .when(review.plan.manual_count > 0, |list| {
                                let warning = format!(
                                    "Required dependencies to install manually: {}. Review these references before installing the queue: {references}",
                                    review.plan.manual_count
                                );
                                list.child(queue_label("download-plan-manual", warning))
                            }),
                    )
                    .when(!review.plan.optional_choices.is_empty(), |panel| {
                        panel.child(
                            div()
                                .id("download-optional-projects")
                                .accessibility_id("download-optional-projects")
                                .role(Role::Group)
                                .aria_label("Optional dependencies")
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(download_hint("Optional Dependencies"))
                                .child(
                                    div()
                                        .id("download-optional-dependency-list")
                                        .overflow_y_scroll()
                                        .max_h(px(136.))
                                        .children(review.plan.optional_choices.iter().map(
                                            |choice| {
                                                let project = choice.project_id.clone();
                                                let checked =
                                                    review.selected_optional.contains(&project);
                                                let label = format!(
                                                    "{} · {}",
                                                    choice.name, choice.filename
                                                );
                                                let id = format!("download-optional/{project}");
                                                download_control(
                                                    button(id.clone(), label, self.editable())
                                                        .role(Role::CheckBox)
                                                        .aria_toggled(if checked {
                                                            Toggled::True
                                                        } else {
                                                            Toggled::False
                                                        })
                                                        .when(checked, |item| {
                                                            item.border_color(color(
                                                                "window.accent",
                                                            ))
                                                            .bg(color("window.selection"))
                                                        }),
                                                    id,
                                                    self.editable(),
                                                    cx,
                                                    move |editor, _, cx| {
                                                        if let Some(review) =
                                                            &mut editor.downloads.queue_review
                                                        {
                                                            if !review
                                                                .selected_optional
                                                                .remove(&project)
                                                            {
                                                                review
                                                                    .selected_optional
                                                                    .insert(project.clone());
                                                            }
                                                            cx.notify();
                                                        }
                                                    },
                                                )
                                            },
                                        )),
                                )
                                .child(download_control(
                                    button(
                                        "download-optional-apply",
                                        "Update Review",
                                        changed && self.editable(),
                                    ),
                                    "download-optional-apply",
                                    changed && self.editable(),
                                    cx,
                                    |editor, _, cx| editor.apply_optional_choices(cx),
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(download_control(
                                button("download-queue-cancel", "Cancel", true),
                                "download-queue-cancel",
                                true,
                                cx,
                                |editor, _, cx| {
                                    editor.downloads.queue_review = None;
                                    cx.notify();
                                },
                            ))
                            .child(download_control(
                                primary("download-queue-install", "Install Queue", can_install),
                                "download-queue-install",
                                can_install,
                                cx,
                                |editor, _, cx| editor.submit_download_queue(cx),
                            )),
                    ),
            );
        }
        if state.curseforge {
            return body.child(download_hint(crate::workspace::creation::CURSEFORGE_NOTICE));
        }
        if state.missing_loader {
            return body
                .child(
                    download_hint("Install a compatible mod loader to browse Modrinth mods.")
                        .id("download-missing-loader")
                        .accessibility_id("download-missing-loader")
                        .role(Role::Status)
                        .aria_label("A compatible mod loader is required"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(download_control(
                            primary("download-install-loader", "Go to Version", self.editable()),
                            "download-install-loader",
                            self.editable(),
                            cx,
                            |editor, _, cx| {
                                editor.downloads.resume_after_loader = true;
                                editor.select(Page::Version, cx);
                            },
                        ))
                        .child(download_control(
                            button("download-cancel-loader", "Cancel", true),
                            "download-cancel-loader",
                            true,
                            cx,
                            |editor, _, cx| editor.select(Page::Files(Section::Mods), cx),
                        )),
                );
        }
        let can_search = !state.busy && self.available && self.backend.is_some();
        let toolbar = if let (Some(project), Some(identified)) =
            (&state.selected, &state.identified)
        {
            let project = project.clone();
            let url = identified.homepage.clone();
            let enabled = !state.busy;
            div()
                .flex()
                .items_center()
                .gap_3()
                .when(!state.version_popup, |bar| {
                    bar.child(download_control(
                        primary("check-modrinth-versions", "Check Versions", enabled),
                        "check-modrinth-versions",
                        enabled,
                        cx,
                        move |editor, _, cx| editor.select_download_project(project.clone(), cx),
                    ))
                })
                .when(state.details.is_none(), |bar| {
                    let enabled = url.starts_with("https://modrinth.com/");
                    bar.child(download_control(
                        button("open-modrinth-project", "Modrinth Homepage", enabled)
                            .role(Role::Link),
                        "download-project-link/homepage",
                        enabled,
                        cx,
                        move |_, _, cx| cx.open_url(&url),
                    ))
                })
        } else if state.selected.is_some() {
            div().flex().items_center().gap_3().child(download_control(
                button("download-projects", "Search Results", !state.busy),
                "download-projects",
                !state.busy,
                cx,
                |editor, _, cx| {
                    editor.downloads.selected = None;
                    editor.downloads.notice = None;
                    editor.downloads.scroll = ScrollHandle::new();
                    cx.notify();
                },
            ))
        } else {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    crate::workspace::preferences::shell::search_field(state.search.clone())
                        .flex_1()
                        .min_w_0(),
                )
                .child(download_control(
                    primary("download-search", "Search", can_search),
                    "download-search",
                    can_search,
                    cx,
                    |editor, _, cx| {
                        let input = editor.downloads.search.read(cx);
                        if !input.is_composing() {
                            let query = input.value().trim().to_owned();
                            editor.search_downloads(query, 0, cx);
                        }
                    },
                ))
                .child(download_control(
                    button("download-filters", "Filters", can_search)
                        .when(state.filters.visible, |button| {
                            button.aria_label("Filters, expanded")
                        })
                        .aria_expanded(state.filters.visible),
                    "download-filters",
                    can_search,
                    cx,
                    |editor, _, cx| {
                        editor.downloads.filters.visible = !editor.downloads.filters.visible;
                        cx.notify();
                    },
                ))
        };

        let mut entries = div()
            .id("download-entries")
            .track_scroll(&state.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .pr(px(super::super::scrollbar::TRACK_WIDTH));

        if let Some(project) = &state.selected {
            entries = entries.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pb_2()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(project.name.clone()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(color("controls.subdued"))
                            .child(project.description.clone()),
                    ),
            );
            if let Some(details) = &state.details {
                let links = [
                    ("homepage", "Modrinth Homepage", &details.homepage),
                    ("issues", "Issues", &details.issues),
                    ("source", "Source", &details.source),
                    ("wiki", "Wiki", &details.wiki),
                    ("discord", "Discord", &details.discord),
                ];
                entries = entries
                    .when(details.archived, |entries| {
                        let label = "This project is archived.";
                        entries.child(
                            download_hint(label)
                                .id("download-project-archived")
                                .accessibility_id("download-project-archived")
                                .role(Role::Status)
                                .aria_label(label),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(download_control(
                                button(
                                    "download-description-toggle",
                                    if state.show_description {
                                        "Hide Description"
                                    } else {
                                        "Read Description"
                                    },
                                    true,
                                )
                                .aria_expanded(state.show_description),
                                "download-description-toggle",
                                true,
                                cx,
                                |editor, _, cx| {
                                    editor.downloads.show_description =
                                        !editor.downloads.show_description;
                                    cx.notify();
                                },
                            ))
                            .children(
                                links
                                    .into_iter()
                                    .filter(|(_, _, url)| url.starts_with("https://"))
                                    .map(|(id, label, url)| {
                                        let id = format!("download-project-link/{id}");
                                        let url = url.clone();
                                        download_control(
                                            button(id.clone(), label, true).role(Role::Link),
                                            id,
                                            true,
                                            cx,
                                            move |_, _, cx| cx.open_url(&url),
                                        )
                                    }),
                            ),
                    )
                    .when(state.show_description, |entries| {
                        entries.child(
                            download_hint(details.body.clone())
                                .id("download-project-description")
                                .accessibility_id("download-project-description")
                                .role(Role::Label)
                                .aria_label(details.body.clone()),
                        )
                    });
            }
            if let Some(identified) = &state.identified {
                let references = dependency_references(&identified.dependencies);
                if !references.is_empty() {
                    entries = entries.child(download_hint(format!(
                        "Required Modrinth references: {references}"
                    )));
                }
            }
            let can_install = self.editable() && !state.busy;
            for version in &state.versions {
                let project_id = project.id.clone();
                let selected = version.clone();
                let current = state
                    .identified
                    .as_ref()
                    .is_some_and(|resource| resource.current_version_id == version.id);
                let label = if current {
                    "Installed"
                } else if state.identified.is_some() {
                    "Replace"
                } else {
                    "Install"
                };
                let install_enabled = can_install && !current;
                let description = if version.required_dependencies == 0 {
                    format!("{} · {}", version.filename, version.release_type)
                } else {
                    format!(
                        "{} · {} · {} required dependencies",
                        version.filename, version.release_type, version.required_dependencies
                    )
                };
                let queued = state
                    .queue
                    .iter()
                    .find(|entry| entry.project.id == project.id);
                let this_version_queued =
                    queued.is_some_and(|entry| entry.version.id == version.id);
                let can_queue = can_install && (queued.is_some() || state.queue.len() < 12);
                let queue_project = project.clone();
                let queue_version = version.clone();
                let queue_id = format!("modrinth-queue/{}", version.id);
                entries = entries.child(
                    download_row(version.name.clone(), description)
                        .child(download_control(
                            primary(
                                format!("modrinth-install/{}", version.id),
                                label,
                                install_enabled,
                            ),
                            format!("modrinth-install/{}", version.id),
                            install_enabled,
                            cx,
                            move |editor, window, cx| {
                                editor.confirm_download(
                                    project_id.clone(),
                                    selected.clone(),
                                    window,
                                    cx,
                                );
                            },
                        ))
                        .when(state.identified.is_none(), |row| {
                            let label = if this_version_queued {
                                "Remove from Queue"
                            } else {
                                "Queue"
                            };
                            row.child(download_control(
                                button(queue_id.clone(), label, can_queue),
                                queue_id,
                                can_queue,
                                cx,
                                move |editor, _, cx| {
                                    editor.toggle_download_queue(
                                        queue_project.clone(),
                                        queue_version.clone(),
                                        cx,
                                    )
                                },
                            ))
                        }),
                );
            }
            if !state.busy
                && state.versions_requested
                && state.versions.is_empty()
                && state.notice.is_none()
            {
                entries = entries.child(download_hint(
                    "No compatible downloadable versions match your update channels.",
                ));
            }
        } else {
            for project in &state.projects {
                let selected = project.clone();
                let name = if project.author.is_empty() {
                    project.name.clone()
                } else {
                    format!("{} · {}", project.name, project.author)
                };
                entries = entries.child(download_row(name, project.description.clone()).child(
                    download_control(
                        button(
                            format!("modrinth-versions/{}", project.id),
                            "Versions",
                            !state.busy,
                        ),
                        format!("modrinth-versions/{}", project.id),
                        !state.busy,
                        cx,
                        move |editor, _, cx| editor.select_download_project(selected.clone(), cx),
                    ),
                ));
            }
            if !state.busy && state.projects.is_empty() && state.notice.is_none() {
                entries =
                    entries.child(download_hint("No compatible projects matched this search."));
            }
        }

        let pagination =
            state.selected.is_none() && (state.offset > 0 || state.next_offset.is_some());
        let footer = || {
            let previous = can_search && state.offset > 0;
            let next = can_search && state.next_offset.is_some();
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(download_control(
                    button("download-previous", "Previous", previous),
                    "download-previous",
                    previous,
                    cx,
                    |editor, _, cx| {
                        let offset = (editor.downloads.offset - 25).max(0);
                        editor.search_downloads(editor.downloads.query.clone(), offset, cx);
                    },
                ))
                .child(download_control(
                    button("download-next", "Next", next),
                    "download-next",
                    next,
                    cx,
                    |editor, _, cx| {
                        if let Some(offset) = editor.downloads.next_offset {
                            editor.search_downloads(editor.downloads.query.clone(), offset, cx);
                        }
                    },
                ))
        };

        body.when_some(state.world.as_ref(), |body, (_, name, _)| {
            let label = format!("World · {name}");
            body.child(download_hint(label.clone()).id("download-world-target")
                .accessibility_id("download-world-target").role(Role::Status).aria_label(label))
        })
        .child(toolbar)
        .when(state.selected.is_none() && state.filters.visible, |body| {
            body.child(
                div()
                    .id("download-filter-panel")
                    .accessibility_id("download-filter-panel")
                    .role(Role::Group)
                    .aria_label("Search filters")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(download_hint("Blank fields use instance compatibility. Downloads still match the instance’s game version and loader."))
                    .child(div().flex().gap_2()
                        .child(div().flex_1().child(state.filters.game.clone()))
                        .when(state.section == "mods", |row| row.child(div().flex_1().child(state.filters.loader.clone())))
                        .child(div().flex_1().child(state.filters.category.clone())))
                    .child(div().flex().gap_2()
                        .child(download_control(button("download-filter-apply", "Apply Filters", can_search), "download-filter-apply", can_search, cx,
                            |editor, _, cx| editor.apply_search_filters(false, cx)))
                        .child(download_control(button("download-filter-reset", "Reset Filters", can_search), "download-filter-reset", can_search, cx,
                            |editor, _, cx| editor.apply_search_filters(true, cx)))),
            )
        })
        .when(state.selected.is_none(), |body| {
            body.child(
                div()
                    .id("download-sort")
                    .accessibility_id("download-sort")
                    .role(Role::Group)
                    .aria_label("Sort by")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(download_hint("Sort by"))
                    .children(SEARCH_SORTS.map(|(sort, label)| {
                        let active = sort == state.sort;
                        let id = format!("download-sort/{sort}");
                        let action = if active {
                            primary(id.clone(), label, can_search)
                        } else {
                            button(id.clone(), label, can_search)
                        }
                        .aria_selected(active)
                        .when(active, |b| b.aria_label(format!("{label}, selected")));
                        download_control(action, id, can_search, cx, move |editor, _, cx| {
                            let input = editor.downloads.search.read(cx);
                            if !input.is_composing() && !editor.downloads.busy {
                                let query = input.value().trim().to_owned();
                                editor.downloads.sort = sort;
                                editor.search_downloads(query, 0, cx);
                            }
                        })
                    })),
            )
        })
        .when(state.busy, |view| {
            let label = if state.installing {
                "Downloading…"
            } else {
                "Loading Modrinth…"
            };
            view.child(
                download_hint(label)
                    .id("download-progress")
                    .accessibility_id("download-progress")
                    .aria_label(label)
                    .role(Role::Status),
            )
        })
        .when_some(state.notice.clone(), |view, notice| {
            view.child(
                download_hint(notice.clone())
                    .id("download-status")
                    .accessibility_id("download-status")
                    .aria_label(notice)
                    .role(Role::Status),
            )
        })
        .child(with_scrollbar(
            "downloads-scrollbar",
            &state.scroll,
            entries,
        ))
        .when(!state.queue.is_empty() && state.identified.is_none(), |body| {
            body.child(div()
                .id("download-queue")
                .accessibility_id("download-queue")
                .role(Role::Group)
                .aria_label("Download queue")
                .flex()
                .flex_col()
                .gap_2()
                .child(div().flex().items_center().gap_2()
                    .child(queue_label("download-queue-count", format!("Queued · {}", state.queue.len())))
                    .child(download_control(
                        primary("download-queue-review", "Review Queue", can_search && self.editable()),
                        "download-queue-review", can_search && self.editable(), cx,
                        |editor, _, cx| editor.review_download_queue(cx),
                    ))
                    .child(download_control(
                        button("download-queue-clear", "Clear Queue", can_search),
                        "download-queue-clear", can_search, cx,
                        |editor, _, cx| {
                            editor.downloads.queue.clear();
                            cx.notify();
                        },
                    )))
                .child(div().id("download-queue-rows").overflow_y_scroll().max_h(px(104.))
                    .children(state.queue.iter().map(|entry| {
                        let project = entry.project.id.clone();
                        let id = format!("download-queue-remove/{project}");
                        let label = format!("Remove {} from queue", entry.project.name);
                        div().flex().items_center().justify_between().gap_2()
                            .child(download_hint(format!("{} · {}", entry.project.name, entry.version.name)))
                            .child(download_control(
                                button(id.clone(), "Remove", can_search).aria_label(label),
                                id, can_search, cx,
                                move |editor, _, cx| {
                                    editor.downloads.queue.retain(|entry| entry.project.id != project);
                                    cx.notify();
                                },
                            ))
                    })),
                ))
        })
        .when(pagination, |body| body.child(footer()))
    }
}

fn queue_label(id: &str, label: String) -> Stateful<Div> {
    download_hint(label.clone())
        .id(id.to_owned())
        .accessibility_id(id.to_owned())
        .role(Role::Label)
        .aria_label(label)
}

fn planned_row(kind: &str, prefix: Option<&str>, file: &PlannedFile) -> Stateful<Div> {
    let id = format!("download-plan-{kind}/{}", file.project_id);
    let label = if let Some(prefix) = prefix {
        format!("{prefix} · {}", file.display())
    } else {
        file.display()
    };
    download_hint(label.clone())
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::ListItem)
        .aria_label(label)
}

fn download_params(mut params: Value, world: &Option<(String, String, String)>) -> Value {
    if let Some((id, _, identity)) = world {
        params["world"] = json!(id);
        params["worldIdentity"] = json!(identity);
    }
    params
}

pub(super) fn download_control(
    element: Stateful<Div>,
    id: impl Into<SharedString>,
    enabled: bool,
    cx: &Context<Editor>,
    activate: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + Clone + 'static,
) -> Stateful<Div> {
    let element = element.accessibility_id(id);
    if !enabled {
        return disabled_control(element);
    }
    let click = activate.clone();
    let keyboard = activate.clone();
    let editor = cx.weak_entity();
    element
        .on_click(cx.listener(move |view, _, window, cx| click(view, window, cx)))
        .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "space" | "enter")
                && !event.keystroke.modifiers.modified()
            {
                if !event.is_held {
                    keyboard(view, window, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
        }))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = editor.update(cx, |view, cx| activate(view, window, cx));
        })
}

fn installation_prompt(
    plan: &InstallPlan,
    replacement: bool,
) -> (&'static str, String, &'static str) {
    let mut details = Vec::new();
    if replacement {
        details.push("The installed file will keep its name and enabled state. Its current contents will be backed up inside the instance.".to_owned());
    }
    if plan.manual_count > 0 {
        let noun = if plan.manual_count == 1 {
            "dependency"
        } else {
            "dependencies"
        };
        details.push(format!(
            "This version has {} required {noun}. Install or check them separately before launching.",
            plan.manual_count,
        ));
        let references = dependency_references(&plan.manual_dependencies);
        if !references.is_empty() {
            details.push(format!("Modrinth references: {references}"));
        }
    }
    if !plan.dependencies.is_empty() {
        let files = plan
            .dependencies
            .iter()
            .map(PlannedFile::display)
            .collect::<Vec<_>>();
        details.push(format!("Required files to install:\n{}", files.join("\n")));
    }
    if !plan.satisfied_dependencies.is_empty() {
        let files = plan
            .satisfied_dependencies
            .iter()
            .map(PlannedFile::display)
            .collect::<Vec<_>>();
        details.push(format!(
            "Required files already installed:\n{}",
            files.join("\n")
        ));
    }
    let (title, confirm) = if replacement {
        ("Replace the installed version?", "Replace Version")
    } else if plan.manual_count > 0 {
        ("Install only the selected file?", "Install Selected File")
    } else {
        (
            "Install this version and its dependencies?",
            "Install Files",
        )
    };
    (title, details.join("\n\n"), confirm)
}

fn dependency_references(dependencies: &[Dependency]) -> String {
    dependencies
        .iter()
        .filter_map(|dependency| {
            if !dependency.project_id.is_empty() {
                Some(dependency.project_id.as_str())
            } else if !dependency.version_id.is_empty() {
                Some(dependency.version_id.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn download_row(title: String, description: String) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .p_3()
        .rounded(px(8.))
        .border_1()
        .border_color(color("controls.divider"))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .child(download_hint(description)),
        )
}

fn download_hint(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(color("controls.subdued"))
        .child(text.into())
}
