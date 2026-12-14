use super::{Dialog, TextInput, Workspace};
use crate::backend::{Loader, Release};
use gpui::{
    AppContext, Context, Div, Entity, Role, ScrollHandle, Stateful, UniformListScrollHandle,
    Window, div, prelude::*, px,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

pub(super) const FILTERS: [(&str, &str); 6] = [
    ("release", "Releases"),
    ("snapshot", "Snapshots"),
    ("old_snapshot", "Old Snapshots"),
    ("old_beta", "Betas"),
    ("old_alpha", "Alphas"),
    ("experiment", "Experiments"),
];

pub(super) const SOURCES: [(&str, &str); 6] = [
    ("custom", "Custom"),
    ("modrinth", "Modrinth"),
    ("atlauncher", "ATLauncher"),
    ("ftb", "FTB"),
    ("technic", "Technic"),
    ("curseforge", "CurseForge"),
];

pub(super) const CURSEFORGE_NOTICE: &str = "CurseForge is not available in Sheep Launcher yet.";

pub(super) fn pack_sorts(source: &str) -> &'static [(&'static str, &'static str)] {
    match source {
        "modrinth" => &[
            ("relevance", "Relevance"),
            ("downloads", "Downloads"),
            ("follows", "Follows"),
            ("newest", "Newest"),
            ("updated", "Updated"),
        ],
        "atlauncher" => &[
            ("popularity", "Popularity"),
            ("name", "Name"),
            ("game-version", "Game version"),
        ],
        "ftb" => &[
            ("catalog", "Catalog"),
            ("plays", "Plays"),
            ("installs", "Installs"),
            ("name", "Name"),
        ],
        _ => &[],
    }
}

#[derive(Deserialize, Clone)]
pub(super) struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub links: BTreeMap<String, String>,
}

#[derive(Deserialize, Clone)]
pub(super) struct Choice {
    #[serde(alias = "version")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub recommended: bool,
}

impl Choice {
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Results {
    #[serde(default)]
    projects: Vec<Project>,
    next_offset: Option<usize>,
    #[serde(default, alias = "choices")]
    versions: Vec<Choice>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    links: BTreeMap<String, String>,
}

pub(super) struct CreationIconPicker {
    pub selected: Option<String>,
    pub scroll: ScrollHandle,
}

#[derive(Clone, Copy, Default)]
pub(super) enum Template {
    #[default]
    Loading,
    Unavailable,
    Ready(bool),
}

#[derive(Deserialize)]
pub(super) struct CreationRoot {
    pub path: String,
    pub primary: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreationRoots {
    roots: Vec<CreationRoot>,
    last_used: String,
}

pub(super) struct Creation {
    pub template: Template,
    template_id: String,
    pub roots: Option<Vec<CreationRoot>>,
    pub selected_root: usize,
    pub source: &'static str,
    pub icon: Option<String>,
    pub icon_picker: Option<CreationIconPicker>,
    pub loaders: Vec<Loader>,
    pub loader: Option<Loader>,
    pub choices: Vec<Choice>,
    pub selected: Option<usize>,
    pub fetching: bool,
    pub message: Option<String>,
    pub search: Entity<TextInput>,
    pub pack_filters: [Entity<TextInput>; 3],
    pub pack_sort: &'static str,
    pub description_scroll: ScrollHandle,
    applied_filters: serde_json::Value,
    pub projects: Vec<Project>,
    pub project: Option<Project>,
    pub next: Option<usize>,
    pub previous: Vec<usize>,
    pub results_scroll: ScrollHandle,
    pub choice_scroll: UniformListScrollHandle,
    query: String,
    offset: usize,
    generation: u64,
    base: Option<String>,
    pub new_group: Entity<TextInput>,
    pub editing_group: bool,
    pub choosing_group: bool,
    pub group_scroll: ScrollHandle,
    pub version_search: Entity<TextInput>,
    pub filters: [bool; 6],
    pub catalog_refresh: Option<Result<(), String>>,
    pub body_scroll: ScrollHandle,
    pub vanilla_scroll: UniformListScrollHandle,
}

impl Creation {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let new_group = cx.new(|cx| {
            TextInput::new("", "New group name", cx)
                .accessible_id("creation-new-group-name")
                .accessible_label("New group name")
        });
        cx.observe(&new_group, |_, _, cx| cx.notify()).detach();
        let version_search = cx.new(|cx| {
            TextInput::new("", "Search versions", cx)
                .accessible_id("creation-version-search")
                .accessible_label("Search Minecraft versions")
        });
        let mut previous = String::new();
        cx.observe(&version_search, move |workspace, input, cx| {
            let value = input.read(cx).value();
            if previous != value
                && let Some(Dialog::Add { creation, .. }) = &mut workspace.dialog
            {
                previous = value.to_owned();
                creation
                    .vanilla_scroll
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();
        Self {
            source: "custom",
            template: Template::Loading,
            template_id: String::new(),
            roots: None,
            selected_root: 0,
            icon: None,
            icon_picker: None,
            loaders: Vec::new(),
            loader: None,
            choices: Vec::new(),
            selected: None,
            fetching: false,
            message: None,
            search: cx.new(|cx| {
                TextInput::new("", "Search modpacks or #project", cx)
                    .accessible_label("Search modpacks")
                    .accessible_id("pack-query")
            }),
            pack_filters: [
                ("pack-game-version", "Minecraft version"),
                ("pack-loader", "Mod loader"),
                ("pack-category", "Modrinth category"),
            ]
            .map(|(id, label)| {
                cx.new(|cx| {
                    TextInput::new("", label, cx)
                        .accessible_label(label)
                        .accessible_id(id)
                })
            }),
            pack_sort: "",
            description_scroll: ScrollHandle::new(),
            applied_filters: json!({}),
            projects: Vec::new(),
            project: None,
            next: None,
            previous: Vec::new(),
            results_scroll: ScrollHandle::new(),
            choice_scroll: UniformListScrollHandle::new(),
            query: String::new(),
            offset: 0,
            generation: 0,
            base: None,
            new_group,
            choosing_group: false,
            group_scroll: ScrollHandle::new(),
            version_search,
            editing_group: false,
            filters: [true, false, false, false, false, false],
            catalog_refresh: None,
            body_scroll: ScrollHandle::new(),
            vanilla_scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn focused_pack_input(
        &self,
        window: &Window,
        cx: &Context<Workspace>,
    ) -> Option<&Entity<TextInput>> {
        std::iter::once(&self.search)
            .chain(&self.pack_filters)
            .find(|input| input.read(cx).focus_handle().is_focused(window))
    }

    pub fn clear_pack_filters(&mut self, cx: &mut Context<Workspace>) {
        for field in &self.pack_filters {
            field.update(cx, |input, cx| input.set_value(String::new(), cx));
        }
        self.applied_filters = json!({});
    }

    pub fn group(
        &self,
        selected: &Option<String>,
        cx: &Context<Workspace>,
    ) -> std::io::Result<Option<String>> {
        if self.editing_group {
            let name = self.new_group.read(cx).value().trim();
            if name.is_empty() {
                return Err(std::io::Error::other("Enter a group name."));
            }
            Ok(Some(name.to_owned()))
        } else {
            Ok(selected.clone())
        }
    }

    pub fn ready(&self, version: Option<&str>, cx: &Context<Workspace>) -> bool {
        if matches!(self.template, Template::Loading)
            || self.roots.as_ref().is_none_or(Vec::is_empty)
            || self.fetching
            || self.source == "curseforge"
            || self.icon_picker.is_some()
            || self.choosing_group
        {
            return false;
        }
        let selected = self.choice().is_some();
        let valid = if self.source == "custom" {
            version.is_some()
                && (self.loader.is_none() || (self.base.as_deref() == version && selected))
        } else {
            self.project.is_some() && selected
        };
        valid && (!self.editing_group || !self.new_group.read(cx).value().trim().is_empty())
    }

    pub fn choice(&self) -> Option<&Choice> {
        self.choices.get(self.selected?)
    }

    fn suggestion(&self, version: Option<&str>) -> String {
        if self.source != "custom" {
            return self
                .project
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default();
        }
        let Some(version) = version else {
            return String::new();
        };
        self.loader.as_ref().map_or_else(
            || version.to_owned(),
            |loader| format!("{version} {}", loader.name),
        )
    }

    fn clear_choices(&mut self) {
        self.generation += 1;
        self.fetching = false;
        self.choices.clear();
        self.selected = None;
        self.message = None;
        self.choice_scroll = UniformListScrollHandle::new();
    }

    pub fn includes(&self, release: &Release) -> bool {
        FILTERS
            .iter()
            .position(|(kind, _)| *kind == release.kind)
            .map_or(self.filters[0], |i| self.filters[i])
    }

    pub fn correct_version(&self, available: &[Release], current: &mut Option<String>) {
        if available
            .iter()
            .any(|r| self.includes(r) && Some(&r.version) == current.as_ref())
        {
            return;
        }
        let mut shown = available.iter().filter(|r| self.includes(r));
        *current = shown
            .clone()
            .find(|r| r.recommended)
            .or_else(|| shown.next())
            .map(|r| r.version.clone());
    }
}

impl Workspace {
    pub(super) fn creation_catalog_feedback(&self, id: &'static str) -> Option<Stateful<Div>> {
        let Some(Dialog::Add { creation, .. }) = self.dialog.as_ref() else {
            return None;
        };
        let (role, message, color) = match creation.catalog_refresh.as_ref()? {
            Ok(()) => (
                Role::Status,
                super::preferences::translate("Minecraft versions refreshed."),
                "window.mutedText",
            ),
            Err(error) => (Role::Alert, error.clone().into(), "window.danger"),
        };
        Some(
            div()
                .id(id)
                .accessibility_id(id)
                .role(role)
                .aria_label(message.clone())
                .px(px(2.))
                .text_color(super::theme::color(color))
                .child(message),
        )
    }

    pub(super) fn update_creation_name(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Add {
            name,
            version,
            creation,
            ..
        }) = &mut self.dialog
        {
            let hint = creation.suggestion(version.as_deref());
            name.update(cx, |input, cx| {
                input.set_hint(
                    if hint.is_empty() {
                        "Instance name".into()
                    } else {
                        hint
                    },
                    cx,
                )
            });
            if creation.source == "custom" && creation.base != *version {
                creation.base = version.clone();
                creation.clear_choices();
                if creation.loader.is_some() && version.is_some() {
                    self.fetch_choices(false, cx);
                }
            }
        }
    }

    pub(super) fn finish_creation_icon(&mut self, accept: bool, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        let Some(Dialog::Add { creation, .. }) = &mut self.dialog else {
            return false;
        };
        let Some(picker) = creation.icon_picker.take() else {
            return false;
        };
        if accept {
            creation.icon = picker.selected;
        }
        cx.notify();
        true
    }

    pub(super) fn load_creation_template(&self, cx: &mut Context<Self>) {
        let (Some(backend), Some(Dialog::Add { name, .. })) =
            (self.sheep_backend().cloned(), &self.dialog)
        else {
            return;
        };
        let name = name.clone();
        cx.spawn(async move |workspace, cx| {
            let result = backend.request("instances.template", json!({})).await;
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(Dialog::Add {
                    name: active_name,
                    creation,
                    ..
                }) = &mut workspace.dialog
                else {
                    return;
                };
                if *active_name != name {
                    return;
                }
                creation.template_id = result
                    .ok()
                    .and_then(|value| value["revision"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                creation.template = if !creation.template_id.is_empty() {
                    Template::Ready(true)
                } else {
                    Template::Unavailable
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_creation_roots(&self, cx: &mut Context<Self>) {
        let (Some(backend), Some(Dialog::Add { name, .. })) =
            (self.sheep_backend().cloned(), &self.dialog)
        else {
            return;
        };
        let name = name.clone();
        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("instances.creationRoots", json!({}))
                .await
                .ok()
                .and_then(|data| serde_json::from_value::<CreationRoots>(data).ok());
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(Dialog::Add {
                    name: active_name,
                    creation,
                    ..
                }) = &mut workspace.dialog
                else {
                    return;
                };
                if *active_name != name {
                    return;
                }
                let (roots, selected) = result.map_or_else(
                    || (Vec::new(), 0),
                    |options| {
                        let selected = options
                            .roots
                            .iter()
                            .position(|root| root.path == options.last_used)
                            .or_else(|| options.roots.iter().position(|root| root.primary))
                            .unwrap_or(0);
                        (options.roots, selected)
                    },
                );
                creation.roots = Some(roots);
                creation.selected_root = selected;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn submit_creation(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Add {
            name,
            group,
            creation,
            version,
            ..
        }) = &self.dialog
        else {
            return;
        };
        if !creation.ready(version.as_deref(), cx) {
            return;
        }
        let typed = name.read(cx).value().trim();
        let name = if typed.is_empty() {
            creation.suggestion(version.as_deref())
        } else {
            typed.into()
        };
        let group = match creation.group(group, cx) {
            Ok(group) => group,
            Err(error) => {
                self.report_error(error.to_string(), cx);
                return;
            }
        };
        let use_template = matches!(creation.template, Template::Ready(true));
        let Some(root) = creation
            .roots
            .as_ref()
            .and_then(|roots| roots.get(creation.selected_root))
        else {
            return;
        };
        let mut params = json!({
            "name": name,
            "group": group.unwrap_or_default(),
            "useTemplate": use_template,
            "templateId": creation.template_id,
            "creationRoot": root.path,
        });
        if let Some(icon) = &creation.icon {
            params["icon"] = json!(icon);
        }
        if creation.source == "custom" {
            params["version"] = json!(version);
            if let (Some(loader), Some(choice)) = (&creation.loader, creation.choice()) {
                params["loader"] = json!(loader.uid);
                params["loaderVersion"] = json!(choice.id);
            }
        } else if let (Some(project), Some(choice)) = (&creation.project, creation.choice()) {
            params["provider"] = json!(creation.source);
            params["projectId"] = json!(project.id);
            params["versionId"] = json!(choice.id);
        } else {
            return;
        }
        self.mutate_sheep("instances.create", params, true, cx);
    }
}

impl Workspace {
    pub(super) fn set_source(&mut self, source: &'static str, cx: &mut Context<Self>) {
        let Some(Dialog::Add {
            creation, version, ..
        }) = &mut self.dialog
        else {
            return;
        };
        if self.busy || creation.source == source {
            return;
        }
        creation.clear_choices();
        creation.source = source;
        creation.choosing_group = false;
        creation.body_scroll.set_offset(Default::default());
        creation.loader = None;
        creation.base = version.clone();
        creation.project = None;
        creation.projects.clear();
        creation.query.clear();
        creation.clear_pack_filters(cx);
        creation.pack_sort = pack_sorts(source).first().map_or("", |(id, _)| *id);
        creation.results_scroll = ScrollHandle::new();
        creation.next = None;
        creation.offset = 0;
        creation.previous.clear();
        creation
            .search
            .update(cx, |input, cx| input.set_value(String::new(), cx));
        self.dialog_error = None;
        self.update_creation_name(cx);
        if !matches!(source, "custom" | "curseforge") {
            self.fetch_choices(false, cx);
        }
        cx.notify();
    }

    pub(super) fn set_loader(&mut self, loader: Option<Loader>, cx: &mut Context<Self>) {
        let Some(Dialog::Add {
            creation, version, ..
        }) = &mut self.dialog
        else {
            return;
        };
        if self.busy || creation.source != "custom" {
            return;
        }
        creation.clear_choices();
        creation.loader = loader;
        creation.base = version.clone();
        let load = creation.loader.is_some() && version.is_some();
        self.dialog_error = None;
        self.update_creation_name(cx);
        if load {
            self.fetch_choices(false, cx);
        }
        cx.notify();
    }

    pub(super) fn search_packs(&mut self, page: i32, cx: &mut Context<Self>) {
        let Some(Dialog::Add { creation, .. }) = &mut self.dialog else {
            return;
        };
        if self.busy
            || creation.fetching
            || creation.project.is_some()
            || matches!(creation.source, "custom" | "curseforge")
        {
            return;
        }
        if page == 0 {
            creation.query = creation.search.read(cx).value().trim().to_owned();
            let [game, loader, category] = &creation.pack_filters;
            creation.applied_filters = json!({
                "gameVersion": game.read(cx).value().trim(),
                "loader": loader.read(cx).value().trim(),
                "category": category.read(cx).value().trim()
            });
            creation.previous.clear();
            creation.offset = 0;
        } else if page > 0 {
            let Some(next) = creation.next else {
                return;
            };
            creation.previous.push(creation.offset);
            creation.offset = next;
        } else {
            let Some(previous) = creation.previous.pop() else {
                return;
            };
            creation.offset = previous;
        }
        creation.projects.clear();
        creation.next = None;
        creation.results_scroll = ScrollHandle::new();
        self.fetch_choices(false, cx);
    }

    pub(super) fn choose_project(&mut self, project: Option<Project>, cx: &mut Context<Self>) {
        let Some(Dialog::Add { creation, .. }) = &mut self.dialog else {
            return;
        };
        if self.busy {
            return;
        }
        creation.clear_choices();
        let load = project.is_some();
        creation.project = project;
        creation.body_scroll.set_offset(Default::default());
        creation.description_scroll = ScrollHandle::new();
        self.dialog_error = None;
        self.update_creation_name(cx);
        if load {
            self.fetch_choices(false, cx);
        }
        cx.notify();
    }

    pub(super) fn fetch_choices(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(Dialog::Add {
            creation,
            name,
            version,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        if self.busy || creation.fetching || creation.source == "curseforge" {
            return;
        }
        let searching = creation.source != "custom" && creation.project.is_none();
        let (method, params) = if creation.source == "custom" {
            let (Some(loader), Some(base)) = (&creation.loader, version.as_ref()) else {
                return;
            };
            (
                "versions.loader",
                json!({"uid":loader.uid,"version":base,"refresh":refresh}),
            )
        } else if let Some(project) = &creation.project {
            (
                "packs.catalog",
                json!({"provider":creation.source,"projectId":project.id,"filters":creation.applied_filters}),
            )
        } else {
            (
                "packs.catalog",
                json!({"provider":creation.source,"query":creation.query,"offset":creation.offset,
                       "sort":creation.pack_sort,"filters":creation.applied_filters}),
            )
        };
        let name = name.clone();
        let old_choice = creation.choice().map(|choice| choice.id.clone());
        creation.clear_choices();
        creation.fetching = true;
        let generation = creation.generation;
        self.dialog_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend.request(method, params).await.and_then(|value| {
                serde_json::from_value::<Results>(value)
                    .map_err(|e| format!("Could not read Prism’s catalog. {e}"))
            });
            _ = view.update(cx, |this, cx| {
                let Some(Dialog::Add {
                    name: current,
                    creation,
                    ..
                }) = &mut this.dialog
                else {
                    return;
                };
                if *current != name || creation.generation != generation {
                    return;
                }
                creation.fetching = false;
                match result {
                    Err(error) => creation.message = Some(error),
                    Ok(results) if searching => {
                        creation.projects = results.projects;
                        creation.next = results.next_offset.filter(|&next| next > creation.offset);
                        if creation.projects.is_empty() {
                            creation.message = Some("No matching modpacks.".into());
                        }
                    }
                    Ok(results) => {
                        if let Some(project) = &mut creation.project {
                            if !results.description.is_empty() {
                                project.description = results.description;
                            }
                            project.links = results.links;
                        }
                        creation.choices = results.versions;
                        creation.selected = creation
                            .choices
                            .iter()
                            .position(|v| Some(&v.id) == old_choice.as_ref())
                            .or_else(|| creation.choices.iter().position(|v| v.recommended))
                            .or_else(|| (!creation.choices.is_empty()).then_some(0));
                        if let Some(index) = creation.selected {
                            creation
                                .choice_scroll
                                .scroll_to_item(index, gpui::ScrollStrategy::Top);
                        } else {
                            creation.message = Some(
                                if creation.source == "custom" {
                                    "No compatible versions for this Minecraft release."
                                } else {
                                    "No installable versions found."
                                }
                                .into(),
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
