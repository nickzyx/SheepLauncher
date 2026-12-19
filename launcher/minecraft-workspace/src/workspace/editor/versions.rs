mod managed;

use std::{cell::Cell, collections::BTreeMap, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use gpui::{
    AccessibleAction, Context, CursorStyle, Div, Entity, FocusHandle, FontWeight, KeyDownEvent,
    PathPromptOptions, Pixels, Point, PromptLevel, Render, Role, ScrollHandle, SharedString,
    UniformListScrollHandle, Window, canvas, div, point, prelude::*, px, uniform_list,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Editor, Page, button, color, primary, with_scrollbar};
use crate::workspace::notification::{self, Notification, Position};
use crate::workspace::{input::TextInput, preferences::shell, scrollbar, table};

#[derive(Clone)]
struct ComponentDrag {
    instance: String,
    uid: String,
    name: String,
    group: usize,
}

impl ComponentDrag {
    fn can_drop_on(&self, target: &Self) -> bool {
        self.instance == target.instance && self.group == target.group && self.uid != target.uid
    }
}

pub(super) struct RowDragPreview {
    pub(super) name: String,
    pub(super) offset: Point<Pixels>,
}

impl Render for RowDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::anchored()
            .anchor(gpui::Anchor::BottomRight)
            .offset(self.offset)
            .snap_to_window()
            .child(
                div()
                    .rounded_md()
                    .border_1()
                    .border_color(color("controls.divider"))
                    .bg(color("window.surface"))
                    .text_color(color("window.text"))
                    .text_size(px(13.))
                    .when_some(super::theme::font_family(), |preview, family| {
                        preview.font_family(family)
                    })
                    .px_3()
                    .py_1()
                    .child(self.name.clone()),
            )
    }
}

pub(super) fn version_modal(dialog: impl IntoElement) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(gpui::rgba(0x00000066))
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .child(dialog)
}

fn component_table_row(
    name: impl Into<SharedString>,
    version: impl Into<SharedString>,
    status: Div,
    actions: Div,
    header: bool,
) -> Div {
    let columns = [
        div().flex_1().min_w_0().truncate().child(name.into()),
        div()
            .w(px(78.))
            .flex_none()
            .child(div().truncate().child(version.into())),
        status.w(px(88.)).flex_none(),
    ];
    let row = if header {
        table::header(columns)
    } else {
        table::row(columns)
    };
    row.child(actions.w(px(24.)).flex_none())
}

fn catalog_columns(version: Div, released: SharedString, kind: SharedString) -> [Div; 3] {
    [
        version.flex_1().min_w_0(),
        div()
            .w(px(106.))
            .flex_none()
            .child(div().truncate().child(released)),
        div()
            .w(px(92.))
            .flex_none()
            .child(div().truncate().child(kind)),
    ]
}

#[derive(Deserialize, PartialEq, Eq)]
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

#[derive(Deserialize, PartialEq, Eq)]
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
        if self.enabled { "Enabled" } else { "Disabled" }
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
            || (self.enabled && self.custom && "custom".contains(query))
    }
}

#[derive(Deserialize, PartialEq, Eq)]
struct Loader {
    uid: String,
    name: String,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
struct ManagedPack {
    #[serde(rename = "type")]
    platform: String,
    name: String,
    version: String,
    homepage: Option<String>,
}
#[derive(Deserialize, PartialEq, Eq)]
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
    #[serde(default, rename = "releaseTime")]
    release_time: String,
    recommended: bool,
}

impl Choice {
    fn kind_label(&self) -> SharedString {
        if self.kind.trim().is_empty() {
            super::translate("Unspecified")
        } else {
            super::translate(&self.kind)
        }
    }

    fn release_date(&self) -> &str {
        self.release_time
            .split('T')
            .next()
            .filter(|date| !date.is_empty())
            .unwrap_or("—")
    }

    fn matches(&self, query: &str) -> bool {
        self.version.to_ascii_lowercase().contains(query)
            || self.kind_label().to_lowercase().contains(query)
            || self.release_date().contains(query)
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
    catalog_request: Option<u64>,
}

impl Picker {
    fn apply_catalog(&mut self, catalog: Catalog) -> usize {
        let keep_selection = self.install
            || matches!(
                self.uid.as_str(),
                "net.minecraft" | "org.lwjgl" | "org.lwjgl3"
            );
        let previous = self.selected.as_ref().filter(|_| keep_selection);
        let index = [previous, catalog.recommended_for_minecraft.as_ref()]
            .into_iter()
            .flatten()
            .find_map(|version| {
                catalog
                    .choices
                    .iter()
                    .position(|choice| &choice.version == version)
            })
            .or_else(|| catalog.choices.iter().position(|choice| choice.recommended))
            .unwrap_or(0);
        self.selected = catalog
            .choices
            .get(index)
            .map(|choice| choice.version.clone());
        self.recommended_for_minecraft = catalog.recommended_for_minecraft;
        self.choices = catalog.choices;
        if keep_selection { index } else { 0 }
    }
}

struct CatalogPage {
    picker: Picker,
    search: String,
    conflict: Option<LoaderConflictPrompt>,
    notice: Option<String>,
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
    restore_focus: Option<FocusHandle>,
    revision: String,
    conflicts: Vec<LoaderConflict>,
    actions: BTreeMap<String, ConflictAction>,
}

impl LoaderConflictPrompt {
    fn active_conflict(&self) -> Option<&LoaderConflict> {
        self.conflicts
            .iter()
            .find(|conflict| !self.actions.contains_key(&conflict.uid))
            .or_else(|| self.conflicts.last())
    }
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
    overview_pack: Option<ManagedPack>,
    pack_metadata_requested: bool,
    pack_notice: Option<String>,
    selected: Option<String>,
    picker: Option<Picker>,
    previous_catalog: Option<Picker>,
    next_catalog_page: u64,
    next_catalog_request: u64,
    catalog_pages: BTreeMap<u64, CatalogPage>,
    conflict_prompt: Option<LoaderConflictPrompt>,
    conflict_focus: FocusHandle,
    component_list_focus: FocusHandle,
    component_search: Entity<TextInput>,
    component_query: String,
    search: Entity<TextInput>,
    empty_form: bool,
    empty_name: Entity<TextInput>,
    empty_uid: Entity<TextInput>,
    scroll: ScrollHandle,
    catalog_scroll: UniformListScrollHandle,
    loader_scroll: ScrollHandle,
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
                .inline()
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
        let empty_name = cx.new(|cx| {
            TextInput::new("", "Component name", cx)
                .inset()
                .accessible_id("empty-component-name")
                .accessible_label("Component name")
        });
        let empty_uid = cx.new(|cx| {
            TextInput::new("", "Component ID (optional)", cx)
                .inset()
                .accessible_id("empty-component-uid")
                .accessible_label("Component ID")
        });
        cx.observe(&empty_name, |_, _, cx| cx.notify()).detach();
        cx.observe(&empty_uid, |_, _, cx| cx.notify()).detach();
        Self {
            profile: None,
            pack_picker: None,
            overview_pack: None,
            pack_metadata_requested: false,
            pack_notice: None,
            selected: None,
            picker: None,
            previous_catalog: None,
            next_catalog_page: 0,
            next_catalog_request: 0,
            catalog_pages: BTreeMap::new(),
            conflict_prompt: None,
            conflict_focus: cx.focus_handle(),
            component_list_focus: cx.focus_handle(),
            component_search,
            component_query: String::new(),
            search,
            empty_form: false,
            empty_name,
            empty_uid,
            scroll: ScrollHandle::new(),
            catalog_scroll: UniformListScrollHandle::new(),
            loader_scroll: ScrollHandle::new(),
            busy: false,
            notice: None,
            folder_opening: false,
            folder_error: None,
            reload_state: None,
            download: None,
            download_poll: None,
        }
    }

    pub(super) fn discard_catalog_pages(&mut self, pages: &[Page]) {
        for page in pages {
            if let Some(id) = page.catalog_id() {
                self.catalog_pages.remove(&id);
            }
        }
    }

    fn set_profile(&mut self, profile: Profile) {
        if self.overview_pack != profile.pack {
            self.pack_picker = None;
        }
        self.overview_pack = profile.pack.clone();
        if self.selected.as_ref().is_some_and(|uid| {
            !profile
                .components
                .iter()
                .any(|component| &component.uid == uid)
        }) {
            self.selected = None;
        }
        self.profile = Some(profile);
    }
}

impl Editor {
    pub(super) fn switch_catalog_page(
        &mut self,
        previous: Page,
        next: Page,
        cx: &mut Context<Self>,
    ) {
        self.versions.previous_catalog = None;
        if let Some(id) = previous.catalog_id()
            && let Some(picker) = self.versions.picker.take()
        {
            self.versions.catalog_pages.insert(
                id,
                CatalogPage {
                    picker,
                    search: self.versions.search.read(cx).value().to_owned(),
                    conflict: self.versions.conflict_prompt.take(),
                    notice: self.versions.notice.take(),
                },
            );
        }
        if let Some(id) = next.catalog_id()
            && let Some(detail) = self.versions.catalog_pages.remove(&id)
        {
            self.versions.picker = Some(detail.picker);
            self.versions.conflict_prompt = detail.conflict;
            self.versions.notice = detail.notice;
            self.versions
                .search
                .update(cx, |input, cx| input.set_value(detail.search, cx));
        }
    }

    pub(super) fn catalog_page(&self, cx: &Context<Self>) -> Div {
        let Some(picker) = &self.versions.picker else {
            return div();
        };
        let body = self.version_picker(picker, cx);
        let loaders = self
            .versions
            .profile
            .as_ref()
            .into_iter()
            .flat_map(|profile| &profile.loaders);
        let can_switch =
            self.editable() && !self.versions.busy && self.versions.conflict_prompt.is_none();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .pt(px(11.))
            .when(picker.install, |page| {
                page.child(
                    div()
                        .mx_5()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(super::translate("Loader"))
                        .child(table::choice_strip(
                            "instance-loader-choices",
                            "instance-loader-choices-scrollbar",
                            "Available loaders",
                            &self.versions.loader_scroll,
                            loaders.map(|loader| {
                                let selected = loader.uid == picker.uid;
                                let enabled = can_switch || selected;
                                let id: SharedString =
                                    format!("instance-loader-choice/{}", loader.uid).into();
                                let uid = loader.uid.clone();
                                let name = loader.name.clone();
                                self.version_action(
                                    button(id.clone(), super::translate(&loader.name), enabled)
                                        .accessibility_id(id)
                                        .role(Role::ListBoxOption)
                                        .aria_selected(selected)
                                        .flex_row_reverse()
                                        .gap_2()
                                        .children(crate::icons::loader_icon(&loader.uid).map(
                                            |icon| {
                                                let size = if loader.uid == "com.mumfrey.liteloader"
                                                {
                                                    14.
                                                } else {
                                                    18.
                                                };
                                                icon.size(px(size)).flex_none()
                                            },
                                        ))
                                        .when(selected, |choice| {
                                            choice.border_color(color("controls.focus")).opacity(1.)
                                        }),
                                    enabled,
                                    cx,
                                    move |editor, cx| {
                                        editor.select_loader(uid.clone(), name.clone(), cx);
                                    },
                                )
                            }),
                        )),
                )
            })
            .when_some(
                self.versions
                    .notice
                    .as_ref()
                    .filter(|_| self.versions.conflict_prompt.is_none()),
                |page, notice| {
                    page.child(
                        div()
                            .id("instance-version-notice")
                            .accessibility_id("instance-version-notice")
                            .role(Role::Status)
                            .aria_label(notice.clone())
                            .px_5()
                            .text_color(color("window.warning"))
                            .child(notice.clone()),
                    )
                },
            )
            .child(body)
    }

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
            return super::super::view::disabled_control(
                control.when(self.version_controls_pending(), |button| button.opacity(1.)),
            );
        }
        let click = action.clone();
        let keyboard = action.clone();
        let editor = cx.weak_entity();
        control
            .on_click(cx.listener(move |editor, _, _, cx| {
                cx.stop_propagation();
                click(editor, cx);
            }))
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
            self.versions.notice = Some("The Sheep backend is unavailable.".into());
            cx.notify();
            return;
        };
        let resolve = request != ProfileRequest::Snapshot;
        if self.versions.busy || (resolve && !self.editable()) {
            return;
        }
        let mut params = json!({ "instanceId": self.instance.id });
        self.versions.download = None;
        if request != ProfileRequest::Reload {
            self.versions.notice = None;
        }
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
                        if editor.versions.profile.as_ref() != Some(&profile) {
                            editor.versions.set_profile(profile);
                            if resolve {
                                editor.rediscover(cx);
                            }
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

    fn open_version_picker(&mut self, uid: String, name: String, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let full_page = matches!(uid.as_str(), "net.minecraft" | "org.lwjgl3");
        let selected = if full_page || uid == "org.lwjgl" {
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
        let picker = Picker {
            uid,
            name,
            install: false,
            choices: Vec::new(),
            selected,
            recommended_for_minecraft: None,
            catalog_request: None,
        };
        if full_page {
            self.open_catalog_page(picker, cx);
        } else {
            self.versions
                .search
                .update(cx, |input, cx| input.set_value(String::new(), cx));
            self.versions.picker = Some(picker);
            self.fetch_version_catalog(false, cx);
        }
    }

    fn open_loader_page(&mut self, cx: &mut Context<Self>) {
        let Some(loader) = self
            .versions
            .profile
            .as_ref()
            .and_then(|profile| profile.loaders.first())
        else {
            return;
        };
        self.show_loader_catalog(loader.uid.clone(), loader.name.clone(), cx);
    }

    fn show_loader_catalog(&mut self, uid: String, name: String, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        self.open_catalog_page(self.loader_picker(uid, name), cx);
    }

    fn open_catalog_page(&mut self, picker: Picker, cx: &mut Context<Self>) {
        let id = self.versions.next_catalog_page;
        let page = if picker.install {
            Page::InstallLoader(id)
        } else {
            Page::ChangeVersion(id)
        };
        self.versions.next_catalog_page += 1;
        self.versions.loader_scroll = ScrollHandle::new();
        self.versions.catalog_pages.insert(
            id,
            CatalogPage {
                picker,
                search: String::new(),
                conflict: None,
                notice: None,
            },
        );
        self.select(page, cx);
        self.fetch_version_catalog(false, cx);
    }

    fn select_loader(&mut self, uid: String, name: String, cx: &mut Context<Self>) {
        if !self.editable()
            || self.versions.busy
            || self.versions.conflict_prompt.is_some()
            || self
                .versions
                .picker
                .as_ref()
                .is_some_and(|picker| picker.uid == uid)
        {
            return;
        }
        let previous = self.versions.picker.replace(self.loader_picker(uid, name));
        if let Some(previous) = previous.filter(|picker| !picker.choices.is_empty()) {
            self.versions.previous_catalog = Some(previous);
        }
        self.fetch_version_catalog(false, cx);
    }

    fn installed_component(&self, uid: &str) -> Option<&Component> {
        self.versions
            .profile
            .as_ref()?
            .components
            .iter()
            .find(|component| component.uid == uid)
    }

    fn loader_picker(&self, uid: String, name: String) -> Picker {
        let selected = self
            .installed_component(&uid)
            .map(|component| component.version.clone());
        Picker {
            uid,
            name,
            install: true,
            choices: Vec::new(),
            selected,
            recommended_for_minecraft: None,
            catalog_request: None,
        }
    }

    fn fetch_version_catalog(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let (Some(backend), Some(picker)) = (self.backend.clone(), self.versions.picker.as_mut())
        else {
            return;
        };
        if self.versions.busy
            || self.versions.conflict_prompt.is_some()
            || picker.catalog_request.is_some()
        {
            return;
        }
        let page = self.page;
        let id = self.instance.id.clone();
        let uid = picker.uid.clone();
        let request = self.versions.next_catalog_request;
        self.versions.next_catalog_request += 1;
        picker.catalog_request = Some(request);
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
                if editor.page == page {
                    if let Some(picker) = &mut editor.versions.picker
                        && picker.catalog_request == Some(request)
                    {
                        picker.catalog_request = None;
                        editor.versions.previous_catalog = None;
                        match result {
                            Ok(catalog) => {
                                let index = picker.apply_catalog(catalog);
                                if !refresh {
                                    let query = editor
                                        .versions
                                        .search
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_ascii_lowercase();
                                    let visible_index = if query.is_empty() {
                                        index
                                    } else {
                                        picker
                                            .choices
                                            .iter()
                                            .filter(|choice| choice.matches(&query))
                                            .position(|choice| {
                                                Some(&choice.version) == picker.selected.as_ref()
                                            })
                                            .unwrap_or(0)
                                    };
                                    editor.versions.catalog_scroll.scroll_to_item(
                                        visible_index,
                                        gpui::ScrollStrategy::Nearest,
                                    );
                                }
                            }
                            Err(error) => editor.versions.notice = Some(error),
                        }
                    }
                } else if let Some(id) = page.catalog_id()
                    && let Some(detail) = editor.versions.catalog_pages.get_mut(&id)
                    && detail.picker.catalog_request == Some(request)
                {
                    detail.picker.catalog_request = None;
                    match result {
                        Ok(catalog) => {
                            detail.picker.apply_catalog(catalog);
                        }
                        Err(error) => detail.notice = Some(error),
                    }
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
            || self.versions.conflict_prompt.is_some()
            || picker.catalog_request.is_some()
            || !self.editable()
            || !picker
                .choices
                .iter()
                .any(|choice| &choice.version == version && choice.matches(&query))
        {
            return;
        }
        let installed = self.installed_component(&picker.uid);
        if matches!(self.page, Page::ChangeVersion(_))
            && !installed.is_some_and(|component| {
                component.changeable && !component.custom && component.version != *version
            })
        {
            return;
        }
        if picker.install {
            match installed {
                Some(component) if component.enabled && component.version == *version => return,
                None => {
                    self.preview_loader_install(picker.uid.clone(), version.clone(), cx);
                    return;
                }
                Some(_) => {}
            }
        }
        let params = json!({ "action": "set", "uid": picker.uid, "version": version });
        self.change_component(params, cx);
    }

    fn preview_loader_install(&mut self, uid: String, version: String, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let page = self.page;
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
                if editor.page != page {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(preview) if preview.conflicts.is_empty() => {
                        editor.change_component(
                            json!({ "action": "set", "uid": uid, "version": version, "revision": preview.revision, "resolutions": {} }),
                            cx,
                        );
                    }
                    Ok(preview) => {
                        editor.versions.conflict_prompt = Some(LoaderConflictPrompt {
                            restore_focus: None,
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
        let toggle = matches!(params["action"].as_str(), Some("enable" | "disable"));
        let reorder = matches!(params["action"].as_str(), Some("up" | "down" | "move"));
        let preserve_view = toggle || reorder;
        let origin = self.page;
        if !preserve_view {
            self.versions.reload_state = None;
            self.versions.download = None;
            self.versions.notice = None;
        }
        self.versions.busy = true;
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
                        if !preserve_view {
                            editor.versions.selected = uid;
                            editor.versions.picker = None;
                            editor.versions.conflict_prompt = None;
                            editor.versions.empty_form = false;
                        }
                        if !reorder {
                            editor.versions.notice = profile.warning.clone();
                        } else if let Some(warning) = &profile.warning {
                            editor.versions.notice = Some(warning.clone());
                        }
                        editor.versions.set_profile(profile);
                        if !preserve_view {
                            editor.rediscover(cx);
                        }
                        if let Some(id) = origin.catalog_id() {
                            editor.versions.catalog_pages.remove(&id);
                            editor.back.retain(|page| *page != origin);
                            editor.forward.retain(|page| *page != origin);
                            if editor.page == origin {
                                let parent = editor.back.pop().unwrap_or(Page::Version);
                                editor.show_page(parent, cx);
                            }
                        }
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
                "Sheep will discard this component’s local override.",
                "Revert",
            )
        } else {
            (
                format!("Remove “{name}”?"),
                "Sheep will remove this component from the instance.",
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
            prompt: None,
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
        if !self.versions.empty_form || name.is_empty() {
            return;
        }
        self.change_component(
            json!({ "action": LocalVersionAction::Empty.rpc(), "name": name, "uid": uid }),
            cx,
        );
    }

    fn cancel_empty_component(&mut self, cx: &mut Context<Self>) {
        if !self.versions.busy {
            self.versions.empty_form = false;
            self.versions.notice = None;
            cx.notify();
        }
    }

    pub(super) fn empty_component_popup(&self, cx: &Context<Self>) -> Option<Div> {
        if self.page != Page::Version || !self.versions.empty_form {
            return None;
        }
        let ready = self.editable() && !self.versions.busy;
        let filled = !self.versions.empty_name.read(cx).value().trim().is_empty();
        let can_submit = ready && filled;
        let can_cancel = !self.versions.busy;
        let dialog = div()
            .id("empty-component-dialog")
            .accessibility_id("empty-component-dialog")
            .role(Role::Dialog)
            .aria_label("Add Empty Component")
            .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
            .tab_group()
            .on_key_down(cx.listener(|editor, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                match event.keystroke.key.as_str() {
                    "tab"
                        if !(modifiers.platform
                            || modifiers.control
                            || modifiers.alt
                            || modifiers.function) =>
                    {
                        if modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                    }
                    "f" | "[" | "]" if modifiers.platform => {}
                    "escape" if !modifiers.modified() => {
                        editor.cancel_empty_component(cx);
                        if !editor.versions.empty_form {
                            window.focus(&editor.focus, cx);
                        }
                    }
                    "enter" if !event.is_held && !modifiers.modified() => {
                        editor.submit_empty_component(cx)
                    }
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .w_full()
            .max_w(px(420.))
            .rounded_md()
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.surface"))
            .text_color(color("window.text"))
            .text_size(px(13.))
            .line_height(px(18.))
            .when_some(super::theme::font_family(), |dialog, family| {
                dialog.font_family(family)
            })
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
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
            .when_some(self.versions.notice.clone(), |dialog, error| {
                dialog.child(
                    div()
                        .id("instance-version-notice")
                        .accessibility_id("instance-version-notice")
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .text_color(color("window.warning"))
                        .child(error),
                )
            })
            .when(self.versions.busy, |dialog| {
                dialog.child(
                    div()
                        .id("empty-component-saving")
                        .accessibility_id("empty-component-saving")
                        .role(Role::Status)
                        .aria_label("Adding component…")
                        .child("Adding component…"),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(self.version_action_button(
                        "cancel-empty-component",
                        "Cancel",
                        can_cancel,
                        cx,
                        Self::cancel_empty_component,
                    ))
                    .child(
                        self.version_action(
                            primary("add-empty-component", "Add Component", can_submit)
                                .accessibility_id("add-empty-component"),
                            can_submit,
                            cx,
                            Self::submit_empty_component,
                        ),
                    ),
            );
        Some(version_modal(dialog))
    }

    pub(super) fn version_notification_popup(&self, cx: &Context<Self>) -> Option<Div> {
        if self.page != Page::Version || self.versions.empty_form {
            return None;
        }
        let mut messages = Vec::new();
        let reload_message = match self.versions.reload_state.as_ref() {
            Some(ReloadState::Complete) => Some(Notification::status(
                "instance-version-reload-status",
                super::translate("Components reloaded."),
            )),
            Some(ReloadState::Failed(message)) => Some(Notification::new(
                "instance-version-reload-status",
                message.clone(),
            )),
            _ => None,
        };
        let has_reload = reload_message.is_some();
        messages.extend(reload_message);

        if self.versions.folder_opening {
            messages.push(Notification::status(
                "instance-version-folder-opening",
                super::translate("Opening folder…"),
            ));
        }
        if let Some(error) = &self.versions.folder_error {
            messages.push(Notification::new(
                "instance-version-folder-error",
                error.clone(),
            ));
        }

        let download_id = "instance-version-download-status";
        let download = self.versions.download.as_ref();
        let downloading = matches!(download, Some(DownloadState::Running { .. }));
        if let Some(state) = download {
            messages.push(match state {
                DownloadState::Running { message, .. } => {
                    Notification::status(download_id, message.clone())
                }
                DownloadState::Complete => Notification::status(
                    download_id,
                    super::translate("Minecraft files downloaded."),
                ),
                DownloadState::Cancelled => {
                    Notification::status(download_id, super::translate("Download canceled."))
                }
                DownloadState::Failed(message) => Notification::new(download_id, message.clone()),
            });
        }
        if let Some(notice) = &self.versions.notice {
            messages.push(Notification::new("instance-version-notice", notice.clone()));
        }
        if messages.is_empty() {
            return None;
        }

        let dismissible = has_reload
            || self.versions.folder_error.is_some()
            || (download.is_some() && !downloading)
            || self.versions.notice.is_some();
        let (dialog_id, dismiss_id) = if has_reload {
            (
                "instance-version-reload-dialog",
                "instance-version-reload-close",
            )
        } else {
            (
                "instance-version-notification-dialog",
                "instance-version-notification-close",
            )
        };
        let actions = div()
            .flex()
            .gap_2()
            .when(downloading, |actions| {
                actions.child(self.version_action_button(
                    "instance-version-download-cancel",
                    "Cancel Download",
                    matches!(
                        download,
                        Some(DownloadState::Running {
                            cancelling: false,
                            ..
                        })
                    ),
                    cx,
                    Self::cancel_version_download,
                ))
            })
            .when(dismissible, |actions| {
                actions.child(
                    self.version_action_button(dismiss_id, "Close", true, cx, |editor, cx| {
                        let versions = &mut editor.versions;
                        if matches!(
                            versions.reload_state,
                            Some(ReloadState::Complete | ReloadState::Failed(_))
                        ) {
                            versions.reload_state = None;
                        }
                        if !matches!(versions.download, Some(DownloadState::Running { .. })) {
                            versions.download = None;
                        }
                        versions.folder_error = None;
                        versions.notice = None;
                        cx.notify();
                    })
                    .aria_label(super::translate("Dismiss status")),
                )
            });
        let position = self
            .home
            .read(cx)
            .ok()
            .and_then(|workspace| workspace.launcher.as_ref())
            .and_then(|launcher| launcher.read_preferences().ok())
            .and_then(|config| crate::client::setting(&config, notification::POSITION_KEY))
            .map_or_else(Position::default, |value| Position::from_key(&value));
        let label = if messages.iter().any(|message| message.error) {
            "Settings error"
        } else {
            "Settings notification"
        };
        Some(notification::popup(
            dialog_id,
            super::translate(label),
            position,
            messages,
            actions,
        ))
    }

    pub(super) fn version_panel(&self, cx: &Context<Self>) -> Div {
        let body = if let Some(picker) = &self.versions.picker {
            self.version_picker(picker, cx)
        } else if let Some(profile) = &self.versions.profile {
            self.version_components(profile, cx)
        } else {
            div()
                .mx_5()
                .child(
                    table::card().child(
                        table::toolbar()
                            .child(
                                shell::search_field(self.versions.component_search.clone())
                                    .flex_1()
                                    .min_w(px(120.)),
                            )
                            .child(self.reload_components_button(cx)),
                    ),
                )
                .child(div().p_3().child(if self.versions.busy {
                    "Loading components…"
                } else {
                    "No component data available."
                }))
        };
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .pt(px(11.))
            .when(self.versions.picker.is_none(), |panel| {
                panel
                    .child(div().mx_5().child(super::section_title("Files")))
                    .child(self.version_file_actions(cx))
            })
            .child(body)
    }

    fn version_controls_pending(&self) -> bool {
        self.page == Page::Version
            && self.editable()
            && self.versions.profile.is_some()
            && self.versions.busy
    }

    fn reload_components_button(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let id = "instance-version-reload";
        let enabled = self.editable() && !self.versions.busy;
        self.version_action(
            button(id, "Refresh", enabled)
                .accessibility_id(id)
                .flex_row_reverse()
                .gap_1()
                .child(crate::icons::inherited_glyph("refresh").size(px(14.))),
            enabled,
            cx,
            |editor, cx| editor.fetch_version_profile(ProfileRequest::Reload, cx),
        )
        .when(
            matches!(self.versions.reload_state, Some(ReloadState::Running)),
            |button| button.opacity(super::theme::DISABLED_OPACITY),
        )
    }

    fn version_file_actions(&self, cx: &Context<Self>) -> Div {
        let folders_enabled =
            self.available && self.backend.is_some() && !self.versions.folder_opening;
        let folders = [
            (
                "minecraft",
                "Minecraft folder",
                self.instance.game_root.clone(),
            ),
            (
                "libraries",
                "Local libraries",
                self.instance.path.join("libraries"),
            ),
        ];
        shell::preferences_card()
            .mx_5()
            .flex_none()
            .child(
                shell::card_row(false).child(
                    shell::setting_row()
                        .child(super::translate("Download all components"))
                        .child(
                            self.version_action_button(
                                "instance-version-download",
                                "Download",
                                self.editable() && !self.versions.busy,
                                cx,
                                |editor, cx| editor.download_version_files(cx),
                            )
                            .w(px(88.)),
                        ),
                ),
            )
            .children(folders.into_iter().map(|(key, label, path)| {
                let display = std::env::home_dir()
                    .and_then(|home| path.strip_prefix(home).ok())
                    .map_or_else(
                        || path.to_string_lossy().into_owned(),
                        |relative| format!("~/{}", relative.display()),
                    );
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&display);
                shell::card_row(true).child(
                    shell::setting_row()
                        .child(div().min_w_0().child(super::translate(label)))
                        .child(
                            div()
                                .w(gpui::relative(0.70))
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(shell::folder_path(
                                    format!("instance-version-{key}-path"),
                                    &display,
                                    name,
                                ))
                                .child(
                                    self.version_action_button(
                                        format!("instance-version-{key}-folder"),
                                        "Open Folder",
                                        folders_enabled,
                                        cx,
                                        move |editor, cx| editor.open_version_folder(key, cx),
                                    )
                                    .aria_description(super::translate(label))
                                    .w(px(88.)),
                                ),
                        ),
                )
            }))
    }

    pub(super) fn resolving_loader_conflicts(&self) -> bool {
        matches!(self.page, Page::InstallLoader(_)) && self.versions.conflict_prompt.is_some()
    }

    pub(super) fn loader_conflict_popup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.resolving_loader_conflicts() {
            return None;
        }
        let picker = self.versions.picker.as_ref()?;
        let prompt = self.versions.conflict_prompt.as_mut()?;
        if prompt.restore_focus.is_none() {
            prompt.restore_focus = Some(window.focused(cx).unwrap_or_else(|| self.focus.clone()));
            window.focus(&self.versions.conflict_focus, cx);
        }
        let ready = !self.versions.busy && self.editable();
        let prompt = self.versions.conflict_prompt.as_ref()?;
        let conflict = prompt.active_conflict()?;
        let conflict_label = format!("{} {}", conflict.name, conflict.version);
        let title = "Resolve loader conflicts";
        let cancel_id = "instance-loader-conflict-cancel";
        let cancel_enabled = !self.versions.busy;
        let dialog = div()
            .id("instance-loader-conflicts")
            .accessibility_id("instance-loader-conflicts")
            .role(Role::Dialog)
            .aria_label(title)
            .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
            .track_focus(&self.versions.conflict_focus)
            .tab_group()
            .on_key_down(cx.listener(|editor, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                match event.keystroke.key.as_str() {
                    "tab" if !(modifiers.platform || modifiers.control || modifiers.alt || modifiers.function) => {
                        if modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                        if !editor.versions.conflict_focus.contains_focused(window, cx) {
                            window.focus(&editor.versions.conflict_focus, cx);
                        }
                    }
                    "f" | "[" | "]" if modifiers.platform => {}
                    "escape" if !modifiers.modified() => editor.cancel_loader_conflict(window, cx),
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .w_full()
            .max_w(px(480.))
            .max_h((window.viewport_size().height - px(32.)).max(px(100.)))
            .rounded_md()
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.surface"))
            .text_color(color("window.text"))
            .text_size(px(13.))
            .line_height(px(18.))
            .when_some(super::theme::font_family(), |dialog, family| dialog.font_family(family))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().child(format!(
                "{} {} conflicts with installed components. Keeping them enabled may prevent Minecraft from launching.",
                picker.name,
                picker.selected.as_deref().unwrap_or_default(),
            )))
            .child(
                div()
                    .id("instance-loader-conflict-component")
                    .accessibility_id("instance-loader-conflict-component")
                    .role(Role::Label)
                    .aria_label(conflict_label.clone())
                    .child(conflict_label),
            )
            .when_some(self.versions.notice.as_ref(), |dialog, notice| {
                dialog.child(
                    div()
                        .id("instance-version-notice")
                        .accessibility_id("instance-version-notice")
                        .role(Role::Alert)
                        .aria_label(notice.clone())
                        .text_color(color("window.warning"))
                        .child(notice.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(shell::dropdown_action(
                        button(cancel_id, "Cancel", cancel_enabled),
                        cancel_id,
                        cancel_enabled,
                        false,
                        cx,
                        Self::cancel_loader_conflict,
                    ))
                    .children(
                        ConflictAction::ALL.into_iter().rev().filter(|action| action.allowed(conflict))
                            .map(|action| {
                                let uid = conflict.uid.clone();
                                let id: SharedString = format!("instance-loader-conflict/{uid}/{}", action.key()).into();
                                let label = action.label();
                                let control = if action == ConflictAction::Keep {
                                    primary(id.clone(), label, ready)
                                } else {
                                    button(id.clone(), label, ready)
                                };
                                shell::dropdown_action(
                                    control.aria_label(format!("{label} {}", conflict.name)),
                                    id, ready, false, cx,
                                    move |editor, window, cx| editor.choose_loader_conflict(&uid, action, window, cx),
                                )
                            }),
                    ),

            );
        Some(version_modal(dialog))
    }

    fn choose_loader_conflict(
        &mut self,
        uid: &str,
        action: ConflictAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(prompt) = &mut self.versions.conflict_prompt else {
            return;
        };
        if !prompt
            .active_conflict()
            .is_some_and(|conflict| conflict.uid == uid && action.allowed(conflict))
        {
            return;
        }
        prompt.actions.insert(uid.to_owned(), action);
        window.focus(&self.versions.conflict_focus, cx);
        if prompt.actions.len() == prompt.conflicts.len() {
            self.confirm_loader_install(cx);
        } else {
            cx.notify();
        }
    }

    fn cancel_loader_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.versions.busy {
            return;
        }
        if let Some(prompt) = self.versions.conflict_prompt.take() {
            self.versions.notice = None;
            let focus = prompt
                .restore_focus
                .as_ref()
                .filter(|handle| handle.is_rendered(window))
                .unwrap_or(&self.focus);
            window.focus(focus, cx);
            cx.notify();
        }
    }

    pub(super) fn load_overview_pack(&mut self, cx: &mut Context<Self>) {
        if self.managed_pack().is_some() {
            self.open_pack_updates(cx);
            return;
        }
        if self.versions.profile.is_some() || self.versions.pack_metadata_requested {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = self.instance.id.clone();
        self.versions.pack_metadata_requested = true;
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.versions", json!({ "instanceId": id }))
                .await
                .and_then(|mut data| {
                    serde_json::from_value::<Option<ManagedPack>>(data["pack"].take())
                        .map_err(|error| error.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.pack_metadata_requested = result.is_ok();
                editor.versions.overview_pack = result.ok().flatten();
                if editor.page == Page::Overview {
                    editor.open_pack_updates(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn managed_pack(&self) -> Option<&ManagedPack> {
        match &self.versions.profile {
            Some(profile) => profile.pack.as_ref(),
            None => self.versions.overview_pack.as_ref(),
        }
    }

    pub(super) fn overview_pack_notice(&self) -> Option<gpui::Stateful<Div>> {
        let notice = self.versions.pack_notice.as_ref()?;
        Some(
            div()
                .id("instance-overview-pack-notice")
                .accessibility_id("instance-overview-pack-notice")
                .role(Role::Status)
                .aria_label(notice.clone())
                .text_color(color("window.mutedText"))
                .child(notice.clone()),
        )
    }

    fn choose_managed_pack(
        &mut self,
        url: Option<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let instance_id = self.instance.id.clone();
        let group = self.instance.group.clone();
        let selection = url.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        self.versions.busy = true;
        self.versions.pack_notice = None;
        cx.notify();
        cx.spawn_in(window, async move |editor, cx| {
            let parent = Some(cx.window_handle());
            let operation = async {
                let downloaded;
                let path = if let Some(url) = url {
                    let _ = cx.update(|_, app| editor.update(app, |editor, cx| {
                        editor.versions.pack_notice = Some("Downloading the modpack…".into());
                        cx.notify();
                    }));
                    downloaded = cx.background_executor().spawn(async move {
                        let directory = crate::workspace::remote_pack::download(
                            &url,
                            &std::sync::atomic::AtomicBool::new(false),
                        )?;
                        let archive = directory.path().join("update.mrpack");
                        std::fs::rename(directory.path().join("archive.zip"), &archive)
                            .map_err(|error| error.to_string())?;
                        Ok::<_, String>((directory, archive))
                    }).await?;
                    Some(downloaded.1.clone())
                } else if let Some(selection) = selection {
                    match selection.await {
                        Ok(Ok(Some(paths))) => paths.into_iter().next(),
                        Ok(Err(error)) => return Err(error.to_string()),
                        _ => None,
                    }
                } else {
                    None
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
                            editor.versions.pack_notice = Some("Importing a separate copy of the pack…".into());
                            cx.notify();
                        })).map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
                        (false, crate::workspace::pack_prompt::run(
                            &backend, "instances.import", params, editor.clone(), parent, cx,
                        ).await?)
                    }
                    Ok(2) if matches => {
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
                        cx.update(|_, app| editor.update(app, |editor, cx| {
                            editor.versions.pack_notice = Some("Updating the modpack…".into());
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
                    if editor.page == Page::Overview {
                        editor.open_pack_updates(cx);
                    }
                }
                editor.versions.pack_notice = match operation {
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
            .enumerate()
            .scan(0, |group, (index, component)| {
                if !component.move_up {
                    *group = index;
                }
                Some((*group, component))
            })
            .filter(|(_, component)| component.matches(&self.versions.component_query))
            .collect::<Vec<_>>();
        let selected = components
            .iter()
            .map(|(_, component)| *component)
            .find(|component| Some(&component.uid) == self.versions.selected.as_ref());
        let editable = self.editable() && !self.versions.busy;
        let rows = components
            .iter()
            .enumerate()
            .map(|(index, &(group, component))| {
                let id: SharedString =
                    format!("instance-version-component/{}", component.uid).into();
                let selected = self.versions.selected.as_ref() == Some(&component.uid);
                let status = super::translate(component.status());
                let label = format!(
                    "{}, {}, {}, {status}",
                    component.name, component.uid, component.version
                );
                let uid = component.uid.clone();
                let select =
                    move |editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>| {
                        editor.versions.selected = Some(uid.clone());
                        window.focus(&editor.versions.component_list_focus, cx);
                        cx.notify();
                    };
                let select_with_click = select.clone();
                let editor = cx.weak_entity();
                let row = div()
                    .id(id.clone())
                    .accessibility_id(id.clone())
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
                    .rounded(px(5.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(selected, |row| row.bg(color("controls.button")))
                    .focus_visible(|row| row.border_color(color("controls.focus")))
                    .child(component_table_row(
                        component.name.clone(),
                        component.version.clone(),
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_color(color("controls.secondary"))
                            .when_some(component.severity(), |status, severity| {
                                status.child(
                                    div()
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(color(severity.color_role())),
                                )
                            })
                            .child(status),
                        div()
                            .flex()
                            .justify_end()
                            .child(self.component_more(component, editable, cx)),
                        false,
                    ))
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        select_with_click(editor, window, cx)
                    }))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        let _ = editor.update(cx, |editor, cx| select(editor, window, cx));
                    });
                let row = row.when(
                    editable && (component.move_up || component.move_down),
                    |row| self.draggable_component(row, component, group, cx),
                );
                table::entry(id, index > 0, row)
            });
        let list = div()
            .id("instance-version-components")
            .track_focus(&self.versions.component_list_focus)
            .on_key_down(cx.listener(|editor, event: &KeyDownEvent, window, cx| {
                if editor.versions.component_list_focus.is_focused(window)
                    && let Some(uid) = editor.versions.selected.clone()
                {
                    editor.reorder_component(&uid, event, window, cx);
                }
            }))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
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
        let toolbar = table::toolbar()
            .child(
                shell::search_field(self.versions.component_search.clone())
                    .flex_1()
                    .min_w(px(120.)),
            )
            .child(self.reload_components_button(cx))
            .child(self.import_component_button(editable, cx))
            .when(!profile.loaders.is_empty(), |bar| {
                let id = "install-component-loader";
                bar.child(self.version_action(
                    primary(id, "Install Loader…", editable).accessibility_id(id),
                    editable,
                    cx,
                    Self::open_loader_page,
                ))
            });
        div()
            .min_h_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_3()
            .px_5()
            .py_3()
            .child(super::section_title("Installed Components"))
            .child(
                table::card()
                    .child(toolbar)
                    .child(component_table_row(
                        "Component",
                        "Version",
                        div().child("Status"),
                        div(),
                        true,
                    ))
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
    }

    fn draggable_component(
        &self,
        row: gpui::Stateful<Div>,
        component: &Component,
        group: usize,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let item = ComponentDrag {
            instance: self.instance.id.clone(),
            uid: component.uid.clone(),
            name: component.name.clone(),
            group,
        };
        let hover_target = item.clone();
        let drop_target = item.clone();
        let keyboard_uid = component.uid.clone();
        row.cursor(CursorStyle::OpenHand)
            .aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
            .on_drag(item, |drag, cursor_offset, _, cx| {
                cx.new(|_| RowDragPreview {
                    name: drag.name.clone(),
                    offset: cursor_offset + point(px(-4.), px(10.)),
                })
            })
            .drag_over::<ComponentDrag>(move |style, drag, _, _| {
                if drag.can_drop_on(&hover_target) {
                    style
                        .border_color(color("controls.focus"))
                        .bg(color("window.hover"))
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, drag: &ComponentDrag, _, cx| {
                if drag.can_drop_on(&drop_target) {
                    cx.stop_propagation();
                    this.change_component(
                        json!({ "action": "move", "uid": drag.uid, "targetUid": drop_target.uid }),
                        cx,
                    );
                }
            }))
            .on_key_down(
                cx.listener(move |editor, event: &KeyDownEvent, window, cx| {
                    editor.reorder_component(&keyboard_uid, event, window, cx);
                }),
            )
    }

    fn reorder_component(
        &mut self,
        uid: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if !modifiers.alt || modifiers.platform || modifiers.control || modifiers.shift {
            return;
        }
        let Some(component) = self.installed_component(uid) else {
            return;
        };
        let action = match event.keystroke.key.as_str() {
            "up" if component.move_up => "up",
            "down" if component.move_down => "down",
            _ => return,
        };
        window.prevent_default();
        cx.stop_propagation();
        self.versions.selected = Some(uid.to_owned());
        self.change_component(json!({ "action": action, "uid": uid }), cx);
    }

    fn component_more(
        &self,
        component: &Component,
        editable: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let uid = component.uid.clone();
        let name = component.name.clone();
        let loader_name = self.versions.profile.as_ref().and_then(|profile| {
            profile
                .loaders
                .iter()
                .find(|loader| loader.uid == uid)
                .map(|loader| loader.name.clone())
        });
        let entries = [
            (component.changeable && !component.custom).then_some(("version", "Change Version…")),
            component.customizable.then_some(("customize", "Customize")),
            component.toggleable.then_some(if component.enabled {
                ("disable", "Disable")
            } else {
                ("enable", "Enable")
            }),
            component
                .override_path
                .is_some()
                .then_some(("open-override", "Open Override")),
            component.revertible.then_some(("revert", "Revert…")),
            component.removable.then_some(("remove", "Remove…")),
        ]
        .into_iter()
        .flatten()
        .map(|(action, label)| (action, label, editable))
        .collect();
        self.version_more(
            format!("instance-version-component-actions/{uid}").into(),
            format!("{}: {name}", super::translate("Component actions")).into(),
            entries,
            cx,
            move |editor, action, window, cx| {
                if !editor.editable() || editor.versions.busy {
                    return;
                }
                if matches!(action, "enable" | "disable") {
                    editor.change_component(json!({ "action": action, "uid": uid }), cx);
                    return;
                }
                editor.versions.selected = Some(uid.clone());
                match action {
                    "version" => {
                        if let Some(loader_name) = &loader_name {
                            editor.show_loader_catalog(uid.clone(), loader_name.clone(), cx);
                        } else {
                            editor.open_version_picker(uid.clone(), name.clone(), cx);
                        }
                    }
                    "remove" | "revert" => editor.confirm_component_change(
                        action,
                        uid.clone(),
                        name.clone(),
                        window,
                        cx,
                    ),
                    _ => editor.change_component(json!({ "action": action, "uid": uid }), cx),
                }
                cx.notify();
            },
        )
    }

    fn version_more(
        &self,
        id: SharedString,
        label: SharedString,
        entries: Vec<(&'static str, &'static str, bool)>,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &'static str, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<Div> {
        let enabled = entries.iter().any(|(_, _, enabled)| *enabled);
        let anchor = Rc::new(Cell::new(point(px(0.), px(0.))));
        let target = anchor.clone();
        let control = div()
            .id(id.clone())
            .relative()
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .size(px(24.))
            .rounded(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |button| {
                button.hover(|button| button.bg(color("controls.buttonHover")))
            })
            .child(crate::icons::inherited_glyph("more").size(px(14.)))
            .child(
                canvas(
                    move |bounds, _, _| target.set(bounds.bottom_left()),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        shell::dropdown_action(control, id, enabled, false, cx, move |_, window, cx| {
            cx.stop_propagation();
            let labels = entries
                .iter()
                .map(|(_, label, _)| super::translate(label))
                .collect::<Vec<_>>();
            let items = entries
                .iter()
                .zip(&labels)
                .map(|((_, _, enabled), label)| (label.as_ref(), *enabled))
                .collect::<Vec<_>>();
            let Some(menu) = crate::macos::show_context_menu(window, anchor.get(), &items) else {
                return;
            };
            let entries = entries.clone();
            let action = action.clone();
            cx.spawn_in(window, async move |editor, cx| {
                if let Ok(index) = menu.recv().await
                    && let Some(&(key, _, true)) = entries.get(index)
                {
                    let _ = cx.update(|window, app| {
                        editor.update(app, |editor, cx| action(editor, key, window, cx))
                    });
                }
            })
            .detach();
        })
    }

    fn import_component_button(&self, enabled: bool, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let id = "local-version-component";
        let editor = cx.weak_entity();
        button(id, "Import Components", enabled)
            .accessibility_id(id)
            .when(self.version_controls_pending(), |button| button.opacity(1.))
            .when(!enabled, super::super::view::disabled_control)
            .on_click(cx.listener(|editor, event: &gpui::ClickEvent, window, cx| {
                editor.choose_local_component(event.position(), window, cx);
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                let center = window.viewport_size();
                let _ = editor.update(cx, |editor, cx| {
                    editor.choose_local_component(
                        point(center.width * 0.5, center.height * 0.5),
                        window,
                        cx,
                    );
                });
            })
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
            .rounded(px(10.))
            .bg(color("controls.card"))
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

    fn version_picker(&self, picker: &Picker, cx: &Context<Self>) -> Div {
        let query = self
            .versions
            .search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let displayed = self.versions.previous_catalog.as_ref().unwrap_or(picker);
        let choices = displayed
            .choices
            .iter()
            .enumerate()
            .filter_map(|(index, choice)| choice.matches(&query).then_some(index))
            .collect::<Vec<_>>();
        let count = choices.len();
        let visible_selection = picker.selected.as_ref().is_some_and(|selected| {
            choices
                .iter()
                .any(|&index| &displayed.choices[index].version == selected)
        });
        let installed = self.installed_component(&picker.uid);
        let install_page = picker.install;
        let inline_actions = self.page.catalog_id().is_some();
        let loading = picker.catalog_request.is_some();
        let modal_open = self.resolving_loader_conflicts();
        let apply_available = self.editable()
            && !self.versions.busy
            && visible_selection
            && installed.is_none_or(|component| component.changeable && !component.custom);
        let rows = uniform_list(
            "component-catalog-rows",
            count,
            cx.processor(move |editor, range: Range<usize>, _, cx| {
                let Some(picker) = editor
                    .versions
                    .previous_catalog
                    .as_ref()
                    .or(editor.versions.picker.as_ref())
                else {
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
                        let installed_version = editor
                            .installed_component(&picker.uid)
                            .filter(|component| component.version == version);
                        let name = if installed_version.is_some() {
                            format!("{version} ({})", super::translate("installed"))
                        } else {
                            version.clone()
                        };
                        let label = recommendation.as_ref().map_or_else(
                            || name.clone(),
                            |recommendation| format!("{name}, {recommendation}"),
                        );
                        let select_version = version.clone();
                        let select = move |editor: &mut Editor, cx: &mut Context<Editor>| {
                            if editor.versions.busy || editor.versions.conflict_prompt.is_some() {
                                return;
                            }
                            if let Some(picker) = &mut editor.versions.picker
                                && picker.catalog_request.is_none()
                            {
                                picker.selected = Some(select_version.clone());
                                cx.notify();
                            }
                        };
                        let click = select.clone();
                        let already_applied = installed_version
                            .is_some_and(|component| !install_page || component.enabled);
                        let apply = (inline_actions && selected && !already_applied).then(|| {
                            editor.catalog_apply_button(
                                install_page,
                                installed_version.is_some(),
                                apply_available,
                                loading || modal_open,
                                cx,
                            )
                        });
                        let editor = cx.weak_entity();
                        Some(
                            table::entry(
                                id.clone(),
                                index > 0,
                                div()
                                    .id(id.clone())
                                    .accessibility_id(id.clone())
                                    .role(Role::ListBoxOption)
                                    .aria_label(label)
                                    .aria_description(format!(
                                        "{} · {}",
                                        choice.kind_label(),
                                        choice.release_date()
                                    ))
                                    .aria_selected(selected)
                                    .focusable()
                                    .tab_stop(true)
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .h(px(31.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .focus_visible(|row| row.border_color(color("controls.focus")))
                                    .when(selected, |row| row.bg(color("controls.button")))
                                    .child(
                                        table::row(catalog_columns(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(div().flex_none().size(px(13.)).when(
                                                    recommendation.is_some(),
                                                    |icon| {
                                                        icon.child(
                                                            crate::icons::glyph(
                                                                "star",
                                                                color("window.warning").into(),
                                                            )
                                                            .size_full(),
                                                        )
                                                    },
                                                ))
                                                .child(div().min_w_0().truncate().child(name)),
                                            choice.release_date().to_owned().into(),
                                            choice.kind_label(),
                                        ))
                                        .flex_1(),
                                    )
                                    .when(inline_actions, |row| {
                                        row.child(
                                            div()
                                                .w(px(126.))
                                                .flex_none()
                                                .px_2()
                                                .flex()
                                                .justify_end()
                                                .children(apply),
                                        )
                                    })
                                    .on_click(
                                        cx.listener(move |editor, _, _, cx| click(editor, cx)),
                                    )
                                    .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                                        let _ = editor.update(cx, |editor, cx| select(editor, cx));
                                    }),
                            )
                            .h(px(32.)),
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
            .px(if inline_actions { px(20.) } else { px(12.) })
            .pb_3()
            .when(!picker.install, |page| {
                page.child(super::section_title(picker.name.clone()))
            })
            .child(
                table::card()
                    .child(
                        table::toolbar()
                            .child(
                                shell::search_field(self.versions.search.clone())
                                    .flex_1()
                                    .min_w(px(120.)),
                            )
                            .when(inline_actions, |bar| {
                                let id = "refresh-component-catalog";
                                let available = !self.versions.busy && self.editable();
                                bar.child(
                                    self.version_action(
                                        button(id, "Refresh", available)
                                            .accessibility_id(id)
                                            .flex_row_reverse()
                                            .gap_1()
                                            .child(
                                                crate::icons::inherited_glyph("refresh")
                                                    .size(px(14.)),
                                            ),
                                        available && !loading && !modal_open,
                                        cx,
                                        |editor, cx| editor.fetch_version_catalog(true, cx),
                                    ),
                                )
                            }),
                    )
                    .child(
                        div().pr(px(scrollbar::TRACK_WIDTH)).child(
                            table::header(catalog_columns(
                                div()
                                    .pl(px(17.))
                                    .truncate()
                                    .child(super::translate("Version")),
                                super::translate("Released"),
                                super::translate("Type"),
                            ))
                            .when(inline_actions, |header| {
                                header.child(div().w(px(126.)).flex_none())
                            }),
                        ),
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
                            .overflow_hidden()
                            .relative()
                            .child(
                                with_scrollbar(
                                    "component-catalog-scrollbar",
                                    &self.versions.catalog_scroll.0.borrow().base_handle,
                                    rows,
                                )
                                .pr(px(scrollbar::TRACK_WIDTH)),
                            )
                            .when(count == 0 && !loading, |panel| {
                                let status = super::translate("No Results");
                                panel.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .right(px(scrollbar::TRACK_WIDTH))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .id("instance-version-catalog-status")
                                        .accessibility_id("instance-version-catalog-status")
                                        .role(Role::Status)
                                        .aria_label(status.clone())
                                        .p_3()
                                        .child(status),
                                )
                            }),
                    ),
            )
            .when(!inline_actions, |page| {
                page.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(self.version_action_button(
                            "cancel-component-version",
                            "Back",
                            !loading && !self.versions.busy,
                            cx,
                            |editor, cx| {
                                editor.versions.picker = None;
                                editor.versions.notice = None;
                                cx.notify();
                            },
                        ))
                        .child(
                            self.version_action(
                                primary(
                                    "apply-component-version",
                                    "Change Version",
                                    apply_available,
                                )
                                .accessibility_id("apply-component-version"),
                                apply_available && !loading,
                                cx,
                                |editor, cx| editor.submit_version_choice(cx),
                            ),
                        ),
                )
            })
    }

    fn catalog_apply_button(
        &self,
        install: bool,
        already_installed: bool,
        available: bool,
        loading: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = "apply-component-version";
        let (label, icon) = match (install, already_installed) {
            (true, true) => ("Enable", Some("check")),
            (true, false) => ("Install", Some("download")),
            (false, _) => ("Change Version", None),
        };
        self.version_action(
            primary(id, label, available)
                .accessibility_id(id)
                .h(px(25.))
                .px_2()
                .flex_row_reverse()
                .gap_1()
                .when_some(icon, |button, icon| {
                    button.child(crate::icons::inherited_glyph(icon).size(px(14.)))
                }),
            available && !loading,
            cx,
            |editor, cx| editor.submit_version_choice(cx),
        )
    }
}
