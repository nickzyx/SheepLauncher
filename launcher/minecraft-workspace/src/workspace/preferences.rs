mod global;
mod launcher;
mod notifications;
mod runtime;
mod services;
pub(in crate::workspace) mod shell;
mod shortcuts;

use std::{collections::BTreeMap, sync::Arc};

use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, Render, Role, ScrollHandle, SharedString,
    WeakEntity, Window, WindowBackgroundAppearance, div, prelude::*, px,
};

use super::{
    Workspace,
    account_window::hint_below,
    editor,
    input::TextInput,
    notification::{self, Notification},
    theme::{self, color},
};
use crate::{CloseAuxiliaryWindow, client::WorkspaceStore, macos};

use launcher::general;
pub(super) use launcher::translate;

pub(super) fn apply_appearance(launcher: &WorkspaceStore, cx: &mut gpui::App) {
    launcher::apply_appearance(launcher, cx)
}

gpui::actions!(launcher, [OpenLauncherSettings]);

struct PageSpec {
    label: &'static str,
    icon: &'static str,
    sections: &'static [Group],
}
struct Group {
    label: &'static str,
    fields: &'static [Field],
}

#[derive(Clone, Copy)]
enum Field {
    Toggle(&'static str, &'static str, bool),
    Text(&'static str, &'static str, &'static str),
    Secret(&'static str, &'static str, &'static str),
    Folder(&'static str, &'static str, &'static str),
    Number(&'static str, &'static str, &'static str),
    Choice(
        &'static str,
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    ),
    Action(&'static str, &'static str),
    Custom(&'static str),
    SectionNotice(&'static str, &'static str),
    Appearance,
    DockIcon,
    ThemeGallery(bool),
    ThemeTools,
    IconThemes,
    NotificationPosition,
}

impl Field {
    fn initial(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Toggle(key, _, value) => Some((key, if value { "true" } else { "false" })),
            Self::Text(key, _, value)
            | Self::Secret(key, _, value)
            | Self::Folder(key, _, value)
            | Self::Number(key, _, value)
            | Self::Choice(key, _, value, _) => Some((key, value)),
            Self::IconThemes => Some(("IconTheme", "workspace")),
            Self::NotificationPosition => Some((notifications::POSITION_KEY, "bottom-right")),
            Self::DockIcon => Some(("DockIcon", macos::dock_icon::SYSTEM)),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Toggle(_, label, _)
            | Self::Text(_, label, _)
            | Self::Secret(_, label, _)
            | Self::Folder(_, label, _)
            | Self::Number(_, label, _)
            | Self::Choice(_, label, _, _)
            | Self::Action(_, label)
            | Self::SectionNotice(_, label)
            | Self::Custom(label) => label,
            Self::Appearance => "Color scheme, interface style, glass, theme tint",
            Self::DockIcon => "Dock icon",
            Self::IconThemes => "Icons, icon themes",
            Self::NotificationPosition => "Notification position, popup placement",
            Self::ThemeTools => "Import, edit and manage themes",
            Self::ThemeGallery(_) => "Color theme",
        }
    }
}

const PAGE_GROUPS: &[&[&PageSpec]] = &[
    &[
        &launcher::LAUNCHER_PAGE,
        &runtime::MINECRAFT_PAGE,
        &runtime::JAVA_PAGE,
    ],
    &[
        &launcher::APPEARANCE_SETTINGS,
        &launcher::ICON_THEME_SETTINGS,
        &launcher::LANGUAGE_SETTINGS,
    ],
    &[
        &shortcuts::SHORTCUTS_PAGE,
        &notifications::PAGE,
        &services::SERVICES_PAGE,
        &services::TOOLS_PAGE,
        &services::PROXY_PAGE,
    ],
];

fn pages() -> impl Iterator<Item = &'static PageSpec> {
    PAGE_GROUPS.iter().flat_map(|group| group.iter().copied())
}

pub(super) struct Preferences {
    sheep: Option<Arc<crate::backend::Backend>>,
    java_runtimes: Option<crate::backend::JavaRuntimes>,
    java_busy: bool,
    java_downloader: bool,
    system_memory_mib: u64,
    runtime: runtime::RuntimePreferences,
    world_tools: services::WorldTools,
    profiler_checks: BTreeMap<&'static str, services::ProfilerCheck>,
    global: global::GlobalState,
    owner: WeakEntity<Workspace>,
    launcher: WorkspaceStore,
    page: &'static PageSpec,
    back: Vec<&'static PageSpec>,
    forward: Vec<&'static PageSpec>,
    focus: FocusHandle,
    search: Entity<TextInput>,
    scroll: editor::SectionScroll,
    navigation: ScrollHandle,
    initial: Edits,
    values: Edits,
    inputs: BTreeMap<&'static str, Entity<TextInput>>,
    pending_save: Option<gpui::Task<()>>,
    save_error: Option<String>,
    operation_error: Option<String>,
    dismissed_status: Vec<Notification>,
    background: Option<WindowBackgroundAppearance>,
    color_themes: launcher::ColorThemeCache,
    icon_gallery: launcher::IconGallery,
    dock_icon_scroll: ScrollHandle,
    glass_slider_drag: Option<&'static str>,
    appearance_slides: [Option<launcher::appearance::SelectionSlide>; 2],
    open_choice: Option<&'static str>,
    highlighted_choice: Option<usize>,
    font_choice_scroll: ScrollHandle,
    shortcut_recording: Option<shortcuts::ShortcutRecording>,
    instance_folder_add: Option<general::InstanceFolderAdd>,
    closing_shortcut_rows: Vec<shortcuts::ShortcutRecording>,
    _shortcut_interceptor: gpui::Subscription,
}

impl Workspace {
    pub(super) fn open_preferences(&mut self, cx: &mut Context<Self>) {
        self.open_preferences_at(None, cx);
    }

    pub(super) fn open_preferences_at(
        &mut self,
        tab: Option<editor::settings::Tab>,
        cx: &mut Context<Self>,
    ) {
        let target = tab.map(|tab| match tab {
            editor::settings::Tab::Minecraft => &runtime::MINECRAFT_PAGE,
            editor::settings::Tab::Java => &runtime::JAVA_PAGE,
        });
        if let Some(handle) = self.preferences
            && handle
                .update(cx, |prefs, window, cx| {
                    if let Some(page) = target {
                        window.focus(&prefs.focus, cx);
                        prefs
                            .search
                            .update(cx, |input, cx| input.set_value(String::new(), cx));
                        prefs.select(page, None, cx);
                        if let Some(index) = pages().position(|p| p.label == page.label) {
                            prefs.navigation.scroll_to_item(index);
                        }
                    }
                    cx.activate(true);
                    window.activate_window();
                })
                .is_ok()
        {
            return;
        }
        if self.opening_preferences {
            return;
        }
        let Some(launcher) = self.workspace_store().cloned() else {
            self.report_error("Launcher settings could not be loaded.".into(), cx);
            return;
        };
        let sheep = self.sheep_backend().cloned();
        let config = match launcher.read_preferences() {
            Ok(config) => config,
            Err(error) => {
                self.report_error(error.to_string(), cx);
                return;
            }
        };
        let owner = cx.weak_entity();
        self.opening_preferences = true;
        let options = shell::standard_settings_options("Launcher Settings", px(620.), px(420.), cx);
        #[rustfmt::skip]
        let pending = cx.open_window(
            options,
            move |window, app| {
                macos::configure_positioned_settings_window(window);
                app.new(|cx| {
                    if let Some(workspace) = owner.upgrade() {
                        cx.observe(&workspace, |prefs: &mut Preferences, workspace, cx| {
                            if prefs.page.label == shortcuts::SHORTCUTS_PAGE.label {
                                cx.notify();
                            }
                            let next = workspace.read(cx).sheep_backend();
                            match (&prefs.sheep, next) {
                                (None, None) => return,
                                (Some(old), Some(new)) if Arc::ptr_eq(old, new) => return,
                                _ => {}
                            }
                            prefs.sheep = next.cloned();
                            prefs.runtime.reset_backend();
                            prefs.profiler_checks.clear();
                            prefs.java_runtimes = None;
                            prefs.load_global_settings(cx);
                            if prefs.java_busy {
                                prefs.operation_error = None;
                                prefs.java_busy = false;
                            }
                            if prefs.page.label == runtime::JAVA_PAGE.label {
                                prefs.load_sheep_java(cx);
                            }
                            cx.notify();
                        })
                        .detach();
                    }
                    let mut values =
                        launcher::theme_preferences(&config, &launcher.data.join("themes"));
                    for field in pages().flat_map(|p| p.sections).flat_map(|g| g.fields) {
                        let Some((key, default)) = field.initial() else {
                            continue;
                        };
                        let value = crate::client::setting(&config, key)
                            .unwrap_or_else(|| default.to_owned());
                        values.insert(key, value);
                    }
                    values.insert(
                        general::EXTRA_INSTANCE_DIRS,
                        crate::client::setting(&config, general::EXTRA_INSTANCE_DIRS)
                            .unwrap_or_else(|| "[]".into()),
                    );
                    launcher::normalize_preferences(&mut values);
                    let dock_icon_scroll = ScrollHandle::new();
                    if let Some(index) = macos::dock_icon::ARTWORK
                        .iter()
                        .position(|icon| icon.id == values["DockIcon"])
                    {
                        dock_icon_scroll.scroll_to_item(index + shell::PICKER_FIRST_ITEM + 1);
                    }
                    let inputs: BTreeMap<_, _> = pages()
                        .flat_map(|page| page.sections)
                        .flat_map(|group| group.fields)
                        .filter_map(|field| match *field {
                            Field::Secret(key, label, ..) => Some((
                                key,
                                cx.new(|cx| {
                                    let field =
                                        TextInput::new("", services::input_placeholder(key), cx)
                                            .secret()
                                            .inset()
                                            .accessible_label(label);
                                    if key == services::MODRINTH_TOKEN_KEY {
                                        field.accessible_id(key)
                                    } else {
                                        field
                                    }
                                }),
                            )),
                            Field::Text(key @ ("JProfilerPath" | "JVisualVMPath"), label, ..) => {
                                Some((
                                    key,
                                    cx.new(|cx| {
                                        TextInput::new(values[key].as_str(), "", cx)
                                            .inset()
                                            .accessible_label(label)
                                            .accessible_id(if key == "JProfilerPath" {
                                                "jprofiler-path"
                                            } else {
                                                "visualvm-path"
                                            })
                                    }),
                                ))
                            }
                            Field::Text(key, label, ..) | Field::Number(key, label, ..) => {
                                Some((key, input(&values[key], key, label, cx)))
                            }
                            _ => None,
                        })
                        .collect();
                    values.insert(
                        "Language",
                        crate::client::setting(&config, "Language")
                            .filter(|v| !v.is_empty())
                            .unwrap_or_else(|| "en".into()),
                    );
                    let search = cx.new(|cx| {
                        TextInput::new("", "Search Settings", cx)
                            .inline()
                            .accessible_label("Search launcher settings")
                            .accessible_id("launcher-settings-search")
                    });
                    cx.observe(&search, |_, _, cx| cx.notify()).detach();
                    for (&key, field) in &inputs {
                        cx.observe(field, move |prefs: &mut Preferences, field, cx| {
                            let field = field.read(cx);
                            if field.is_composing() || prefs.values[key] == field.value() {
                                return;
                            }
                            prefs.profiler_checks.remove(key);
                            prefs.values.insert(key, field.value().to_owned());
                            prefs.pending_save = Some(cx.spawn(async move |view, cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(350))
                                    .await;
                                let _ = view.update(cx, |prefs, cx| prefs.autosave(cx));
                            }));
                            cx.notify();
                        })
                        .detach();
                    }
                    cx.observe_window_activation(window, |prefs, window, cx| {
                        if window.is_window_active() {
                            macos::dock_icon::invalidate_system_preview();
                            if prefs.page.label == launcher::APPEARANCE_PAGE {
                                prefs.invalidate_theme_gallery();
                            }
                            cx.notify();
                        } else if prefs.pending_save.is_some() {
                            prefs.autosave(cx);
                        }
                    })
                    .detach();
                    cx.on_app_quit(|prefs, cx| {
                        prefs.finish_java_pin_edit(cx);
                        prefs.autosave(cx);
                        std::future::ready(())
                    })
                    .detach();
                    let weak = cx.weak_entity();
                    window.on_window_should_close(cx, move |window, app| {
                        weak.update(app, |prefs, cx| prefs.try_close(window, cx))
                            .unwrap_or(true)
                    });
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    cx.activate(true);
                    window.activate_window();
                    let settings_window = window.window_handle();
                    let preferences = cx.weak_entity();
                    let shortcut_interceptor =
                        cx.intercept_keystrokes(move |event, window, app| {
                            if window.window_handle() != settings_window {
                                return;
                            }
                            if let Some(preferences) = preferences.upgrade()
                                && preferences.read(app).recording_shortcut(window)
                            {
                                preferences.update(app, |prefs, cx| {
                                    prefs.record_shortcut(&event.keystroke, window, cx);
                                });
                            }
                        });
                    let mut prefs = Preferences {
                        global: Default::default(),
                        profiler_checks: BTreeMap::new(),
                        world_tools: services::WorldTools::new(&values["WorldTools"], cx),
                        runtime: runtime::RuntimePreferences::new(cx),
                        java_downloader: false,
                        system_memory_mib: 0,
                        sheep,
                        java_runtimes: None,
                        java_busy: false,
                        launcher,
                        owner,
                        focus,
                        search,
                        scroll: editor::SectionScroll::default(),
                        navigation: ScrollHandle::new(),
                        page: target.unwrap_or(&launcher::LAUNCHER_PAGE),
                        back: Vec::new(),
                        forward: Vec::new(),
                        initial: values.clone(),
                        values,
                        inputs,
                        pending_save: None,
                        save_error: None,
                        operation_error: None,
                        dismissed_status: Vec::new(),
                        background: None,
                        color_themes: Default::default(),
                        icon_gallery: launcher::IconGallery::new(cx),
                        dock_icon_scroll,
                        glass_slider_drag: None,
                        appearance_slides: [None; 2],
                        open_choice: None,
                        highlighted_choice: None,
                        font_choice_scroll: ScrollHandle::new(),
                        shortcut_recording: None,
                        instance_folder_add: None,
                        closing_shortcut_rows: Vec::new(),
                        _shortcut_interceptor: shortcut_interceptor,
                    };
                    prefs.load_global_settings(cx);
                    prefs.prepare_java_page(cx);
                    prefs
                })
            },
        );
        cx.spawn(async move |workspace, cx| {
            let result = pending.await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.opening_preferences = false;
                match result {
                    Ok(handle) => workspace.preferences = Some(handle),
                    Err(error) => workspace.report_error(error.to_string(), cx),
                }
            });
        })
        .detach();
    }
}

fn input(
    value: &str,
    key: &'static str,
    label: &'static str,
    cx: &mut Context<Preferences>,
) -> Entity<TextInput> {
    cx.new(|cx| {
        let field = TextInput::new(value, services::input_placeholder(key), cx)
            .inset()
            .accessible_label(label);
        if key == services::PASTE_BASE_KEY {
            field.verbatim_placeholder().accessible_id(key)
        } else if services::SERVER_KEYS
            .iter()
            .any(|&(server_key, _)| key == server_key)
            || matches!(
                key,
                services::USER_AGENT_KEY
                    | "MSAClientIDOverride"
                    | "TechnicClientID"
                    | "JProfilerPort"
                    | "NumberOfConcurrentTasks"
                    | "NumberOfConcurrentDownloads"
                    | "NetworkRetryLimit"
                    | "RequestTimeout"
                    | "ConsoleMaxLines"
                    | "ConsoleFontSize"
                    | "MinecraftWinWidth"
                    | "MinecraftWinHeight"
            )
        {
            field.accessible_id(key)
        } else {
            field
        }
    })
}

fn numeric_bounds(key: &str) -> Option<(u32, u32)> {
    match key {
        "NumberOfConcurrentTasks" | "NumberOfConcurrentDownloads" => Some((1, 99)),
        "NetworkRetryLimit" | "RequestTimeout" => Some((0, 99)),
        "ConsoleMaxLines" => Some((10_000, 1_000_000)),
        "ConsoleFontSize" => Some((5, 16)),
        "MinecraftWinWidth" | "MinecraftWinHeight" => Some(shell::WINDOW_DIMENSION_BOUNDS),
        _ => None,
    }
}

type Edits = BTreeMap<&'static str, String>;

fn validated_edits(
    initial: &Edits,
    values: &Edits,
    validate: impl Fn(&Edits) -> Result<(), String>,
) -> (Edits, Option<String>) {
    let mut groups = BTreeMap::<_, Edits>::new();
    for (&key, value) in values {
        if initial.get(key) == Some(value) {
            continue;
        }
        let group = match key {
            "MinMemAlloc" | "MaxMemAlloc" => "MinMemAlloc",
            "ProxyType" | "ProxyPort" | "ProxyAddr" | "ProxyUser" | "ProxyPass" => "ProxyType",
            "AccentSource" | "AccentColor" => "AccentSource",
            _ => key,
        };
        groups.entry(group).or_default().insert(key, value.clone());
    }
    let mut changes = Edits::new();
    let mut error = None;
    for group in groups.into_values() {
        match validate(&group) {
            Ok(()) => changes.extend(group),
            Err(message) => {
                error.get_or_insert(message);
            }
        }
    }
    (changes, error)
}

impl Preferences {
    fn get(&self, key: &str, cx: &Context<Self>) -> String {
        self.inputs
            .get(key)
            .map(|field| field.read(cx).value().to_owned())
            .or_else(|| self.values.get(key).cloned())
            .unwrap_or_default()
    }

    fn update_value(&mut self, key: &'static str, value: &str, cx: &mut Context<Self>) {
        self.values.insert(key, value.to_owned());
        if let Some(field) = self.inputs.get(key)
            && field.read(cx).value() != value
        {
            field.update(cx, |field, cx| field.set_value(value.to_owned(), cx));
        }
    }

    fn set(&mut self, key: &'static str, value: &str, cx: &mut Context<Self>) {
        if key == "ProxyType" {
            self.prepare_proxy_type(value, cx);
        }
        if key == "Theme" {
            self.use_color_theme(value, cx);
            return;
        }
        if key == "Env" {
            self.dismissed_status
                .retain(|status| status.id != "launcher-env-saving");
        }
        self.update_value(key, value, cx);
        self.operation_error = None;
        self.autosave(cx);
    }

    fn autosave(&mut self, cx: &mut Context<Self>) {
        self.pending_save = None;
        self.save_error = self.save(cx).err();
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let (mut changes, error) = validated_edits(&self.initial, &self.values, |group| {
            launcher::validate(group)?;
            runtime::validate(group, &self.values)?;
            services::validate(group, &self.values)?;
            self.validate_apply(group, cx)
        });
        let error = error.or_else(|| self.world_tools.error().map(str::to_owned));
        services::normalize(&mut changes);
        for (&key, value) in &changes {
            if self.values[key] != *value {
                self.update_value(key, value, cx);
            }
        }
        let remote = changes
            .extract_if(.., |key, _| !global::local_only(key))
            .collect::<Edits>();
        let remote_error = self.save_global_settings(remote, cx).err();
        if ["Theme", "ColorScheme", "LightTheme", "DarkTheme"]
            .iter()
            .any(|k| changes.contains_key(k))
        {
            for key in ["Theme", "ColorScheme", "LightTheme", "DarkTheme"] {
                changes.insert(key, self.values[key].clone());
            }
        }
        if !changes.is_empty() {
            crate::client::save_global_preferences(&self.launcher, &changes)
                .map_err(|e| e.to_string())?;
            for (&key, value) in &changes {
                if self.values[key] != *value {
                    self.update_value(key, value, cx);
                }
                self.initial.insert(key, value.clone());
            }
            if changes.keys().any(|key| {
                matches!(
                    *key,
                    "Theme"
                        | "InterfaceStyle"
                        | "TintWithTheme"
                        | "IconTheme"
                        | "Language"
                        | "ConsoleFont"
                        | "ConsoleFontSize"
                        | "AccentSource"
                        | "AccentColor"
                )
            }) {
                launcher::apply_appearance(&self.launcher, cx);
            }
            if changes.keys().any(|key| theme::glass::is_key(key)) {
                theme::set_glass(
                    (self.initial["InterfaceStyle"] == "glass")
                        .then(|| theme::glass::Glass::from_preferences(&self.initial)),
                );
                cx.refresh_windows();
            }
            if let Some(icon) = changes.get("DockIcon") {
                macos::dock_icon::select(icon, &self.initial["ColorScheme"], theme::light_mode());
            }
            let reload_library = changes
                .keys()
                .any(|key| *key != "DockIcon" && !theme::glass::is_key(key));
            let _ = self.owner.update(cx, |workspace, cx| {
                if reload_library {
                    workspace.load_library(cx);
                }
                cx.notify();
            });
        }
        error.or(remote_error).map_or(Ok(()), Err)
    }

    fn try_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.runtime.installing_java() {
            return false;
        }
        self.finish_java_pin_edit(cx);
        self.autosave(cx);
        if self.wait_for_settings(window, cx) {
            return false;
        }
        self.confirm_discard(window, cx)
    }

    fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(error) = &self.save_error else {
            return true;
        };
        let prompt = window.prompt(
            gpui::PromptLevel::Warning,
            "Some settings couldn’t be saved.",
            Some(error),
            &["Keep Editing", "Discard Unsaved Changes"],
            cx,
        );
        cx.spawn_in(window, async move |_, cx| {
            if prompt.await == Ok(1) {
                let _ = cx.update(|window, _| window.remove_window());
            }
        })
        .detach();
        false
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.try_close(window, cx) {
            window.remove_window();
        }
    }

    fn select(&mut self, page: &'static PageSpec, section: Option<usize>, cx: &mut Context<Self>) {
        self.shortcut_recording = None;
        self.instance_folder_add = None;
        self.closing_shortcut_rows.clear();
        self.open_choice = None;
        self.highlighted_choice = None;
        if self.page.label != page.label {
            self.finish_java_pin_edit(cx);
            self.back.push(self.page);
            self.forward.clear();
        }
        self.page = page;
        if self.page.label == launcher::APPEARANCE_PAGE {
            self.invalidate_theme_gallery();
        }
        self.prepare_java_page(cx);
        self.scroll = editor::SectionScroll::default();
        if let Some(index) = section {
            self.scroll.jump_to(index);
        }
        cx.notify();
    }

    fn prepare_java_page(&mut self, cx: &mut Context<Self>) {
        if self.page.label == runtime::JAVA_PAGE.label {
            if self.java_runtimes.is_none() {
                self.load_sheep_java(cx);
            }
            self.load_managed_java_if_needed(cx);
        }
    }

    fn navigate_history(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_java_pin_edit(cx);
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(page) = from.pop() {
            self.shortcut_recording = None;
            self.instance_folder_add = None;
            self.closing_shortcut_rows.clear();
            to.push(self.page);
            self.page = page;
            self.prepare_java_page(cx);
            if self.page.label == launcher::APPEARANCE_PAGE {
                self.invalidate_theme_gallery();
            }
            self.scroll = editor::SectionScroll::default();
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let matches = |label: &str| {
            label.to_lowercase().contains(&query)
                || translate(label).to_lowercase().contains(&query)
        };
        let mut navigation = shell::navigation("preferences-navigation", &self.navigation);
        let mut count = 0;
        let mut previous_group = None;
        let grouped_pages = PAGE_GROUPS
            .iter()
            .enumerate()
            .flat_map(|(group, pages)| pages.iter().map(move |&page| (group, page)));
        for (group, page) in grouped_pages {
            let page_match = matches(page.label)
                || (page.label == launcher::APPEARANCE_PAGE && matches("Themes"))
                || (page.label == shortcuts::SHORTCUTS_PAGE.label && matches("Keyboard Shortcuts"));
            let matching_section = if page_match {
                None
            } else {
                let Some(index) = page.sections.iter().position(|group| {
                    matches(group.label)
                        || group.fields.iter().any(|field| {
                            matches(field.label())
                                || matches!(field, Field::Folder("InstanceDir", ..))
                                    && matches("Additional Instance Folders")
                        })
                }) else {
                    continue;
                };
                Some(index)
            };
            let active = self.page.label == page.label
                || (self.page.label == runtime::JAVA_DOWNLOAD_PAGE.label
                    && page.label == runtime::JAVA_PAGE.label);
            let label = translate(page.label);
            let index = count;
            count += 1;
            let starts_group = previous_group.is_some_and(|previous| previous != group);
            previous_group = Some(group);
            let row = shell::action(
                shell::preferences_row(page.label, label, page.icon, active)
                    .when(starts_group, |row| row.mt_4())
                    .when(active && page.label == launcher::ICON_THEMES_PAGE, |row| {
                        row.aria_description(translate("Current page"))
                    }),
                format!("preferences-navigation/{}", page.label),
                true,
                cx,
                move |this, _, cx| {
                    this.select(page, matching_section, cx);
                    this.navigation.scroll_to_item(index);
                },
            );
            navigation = navigation.child(row);
        }
        if count == 0 {
            navigation = navigation.child(div().p_2().child("No matching settings"));
        }
        shell::preferences_sidebar(self.search.clone(), &self.navigation, navigation)
    }

    fn choice_options(
        key: &'static str,
        options: &[(&'static str, &'static str)],
        cx: &Context<Self>,
    ) -> Vec<(SharedString, SharedString)> {
        if key == "ConsoleFont" {
            let mut fonts = cx.text_system().all_font_names();
            fonts.sort_unstable();
            fonts.dedup();
            fonts
                .into_iter()
                .map(SharedString::from)
                .map(|font| (font.clone(), font))
                .collect()
        } else {
            options
                .iter()
                .map(|&(value, label)| (value.into(), translate(label)))
                .collect()
        }
    }

    fn number_stepper(
        &self,
        key: &'static str,
        label: &'static str,
        minimum: u32,
        maximum: u32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let value = self.get(key, cx);
        shell::NumberStepper {
            id: key,
            label,
            value: &value,
            fallback: self.initial.get(key).map_or("", String::as_str),
            bounds: (minimum, maximum),
            step: if key == "ConsoleMaxLines" { 10_000 } else { 1 },
            editable: true,
        }
        .render(self.inputs[key].clone(), cx, move |this, value, cx| {
            this.set(key, &value.to_string(), cx);
        })
        .into_any_element()
    }

    fn control(&mut self, field: Field, window: &mut Window, cx: &Context<Self>) -> AnyElement {
        let label = field.label();
        if let Some(row) = self
            .services_control(label, window, cx)
            .or_else(|| self.runtime_control(label, window, cx))
        {
            return row;
        }
        let control = match field {
            Field::NotificationPosition => {
                return self.notification_position_row(cx).into_any_element();
            }
            Field::Folder("InstanceDir", ..) => return self.instance_folders(window, cx),
            Field::Folder(key, label, _) => return self.launcher_folder(key, label, cx),
            Field::Custom("language-selector") => return self.language_selector(cx),
            Field::ThemeGallery(light) => return self.theme_gallery(light, cx),
            Field::Appearance => return self.appearance_card(window, cx),
            Field::DockIcon => return self.dock_icon_card(window, cx),
            Field::ThemeTools => return self.theme_tools(cx),
            Field::IconThemes => return self.icon_themes(window, cx).into_any_element(),
            Field::Custom("console-preview") => return self.console_preview(cx),
            Field::Custom("sheep-java") => return self.sheep_java_control(cx).into_any_element(),
            Field::Custom(_) | Field::SectionNotice(..) => return div().into_any_element(),
            Field::Action("open-workspace", label) => return self.workspace_folder_row(label, cx),
            Field::Action(id, _) => {
                return editor::button(id, translate(label), true)
                    .on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.launcher_action(id, window, cx)
                        }),
                    )
                    .into_any_element();
            }
            Field::Toggle(key, _, _) => {
                let value = self.get(key, cx);
                let stored_on = value.eq_ignore_ascii_case("true") || value == "1";
                let on = stored_on ^ (key == "DownloadGameFilesDuringInstanceCreation");
                let toggle = move |this: &mut Self, cx: &mut Context<Self>| {
                    this.set(key, if stored_on { "false" } else { "true" }, cx);
                };
                if matches!(
                    key,
                    "DownloadsDirWatchRecursive"
                        | "MoveModsFromDownloadsDir"
                        | "ModMetadataDisabled"
                        | "ModDependenciesDisabled"
                        | "ShowModIncompat"
                        | "SkipModpackUpdatePrompt"
                        | "DownloadGameFilesDuringInstanceCreation"
                        | "ConsoleOverflowStop"
                ) {
                    let enabled = !matches!(
                        key,
                        "DownloadsDirWatchRecursive" | "MoveModsFromDownloadsDir"
                    );
                    let control = shell::launcher_toggle(key, translate(label), on, enabled);
                    return shell::setting_row()
                        .child(div().min_w_0().child(translate(label)))
                        .child(shell::action(
                            control,
                            format!("preferences-toggle/{key}"),
                            enabled,
                            cx,
                            move |this, _, cx| toggle(this, cx),
                        ))
                        .into_any_element();
                }
                let control = shell::toggle(key, translate(label), on)
                    .on_click(cx.listener(move |this, _, _, cx| toggle(this, cx)));
                if key == "CloseAfterLaunch" {
                    let preferences = cx.weak_entity();
                    control
                        .accessibility_id("preferences-hide-launcher")
                        .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                            let _ = preferences.update(cx, toggle);
                        })
                        .into_any_element()
                } else {
                    control.into_any_element()
                }
            }
            Field::Number(key @ "JProfilerPort", _, _) => div()
                .w(gpui::px(60.))
                .flex_none()
                .child(self.inputs[key].clone())
                .into_any_element(),
            Field::Number(key, _, _) if let Some((minimum, maximum)) = numeric_bounds(key) => {
                self.number_stepper(key, label, minimum, maximum, cx)
            }
            Field::Secret(key, _, _) | Field::Text(key, _, _) | Field::Number(key, _, _) => div()
                .w(gpui::relative(0.60))
                .min_w_0()
                .child(self.inputs[key].clone())
                .into_any_element(),
            Field::Choice(key, _, _, options) => {
                let id = if key == "InstSortMode" {
                    "preferences-instance-sort"
                } else {
                    key
                };
                let value = self.get(key, cx);
                let choices = Self::choice_options(key, options, cx);
                let title = choices
                    .iter()
                    .find(|(option, _)| option.as_str() == value)
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| {
                        if key == "ConsoleFont" {
                            value.clone().into()
                        } else {
                            translate(&value)
                        }
                    });
                let open = self.open_choice == Some(key);
                let trigger = super::view::add::dropdown_trigger(
                    id,
                    format!("{} · {title}", translate(label)).into(),
                    title,
                    open,
                )
                .w(px(225.));
                let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    if this.open_choice == Some(key) {
                        this.open_choice = None;
                        this.highlighted_choice = None;
                    } else {
                        let current = this.get(key, cx);
                        this.open_choice = Some(key);
                        this.highlighted_choice = Self::choice_options(key, options, cx)
                            .iter()
                            .position(|(value, _)| value.as_str() == current);
                        if key == "ConsoleFont" {
                            this.font_choice_scroll
                                .scroll_to_item(this.highlighted_choice.unwrap_or(0));
                        }
                    }
                    cx.notify();
                };
                let trigger = if key != "ConsoleFont" {
                    shell::dropdown_action(trigger, id, !choices.is_empty(), open, cx, toggle)
                } else if choices.is_empty() {
                    super::view::disabled_control(trigger)
                } else {
                    let owner = cx.weak_entity();
                    trigger
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .focus_visible(|control| control.bg(color("controls.controlHover")))
                        .on_click(
                            cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                                if matches!(event, gpui::ClickEvent::Keyboard(_))
                                    && this.open_choice == Some(key)
                                    && let Some(index) = this.highlighted_choice
                                    && let Some((value, _)) =
                                        Self::choice_options(key, options, cx).get(index)
                                {
                                    this.open_choice = None;
                                    this.highlighted_choice = None;
                                    this.set(key, value, cx);
                                } else {
                                    toggle(this, window, cx);
                                }
                            }),
                        )
                        .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| toggle(this, window, cx));
                        })
                };
                let menu = open.then(|| {
                    div().child(
                        div()
                            .id(format!("{id}-options"))
                            .accessibility_id(format!("{id}-options"))
                            .role(gpui::Role::RadioGroup)
                            .aria_label(translate(label))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .when(key == "ConsoleFont", |menu| {
                                menu.max_h(px(220.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.font_choice_scroll)
                            })
                            .children(choices.into_iter().enumerate().map(
                                |(idx, (option_value, option_label))| {
                                    let selected = option_value.as_str() == value;
                                    let highlighted = self.highlighted_choice == Some(idx);
                                    let row_id = format!("{id}/{option_value}");
                                    let row = super::view::add::menu_choice(
                                        row_id.clone(),
                                        option_label,
                                        selected,
                                    )
                                    .h(px(30.))
                                    .py_0()
                                    .when(highlighted && !selected, |s| {
                                        s.bg(color("window.hover"))
                                    });
                                    shell::action(row, row_id, true, cx, move |this, _, cx| {
                                        this.open_choice = None;
                                        this.highlighted_choice = None;
                                        this.set(key, &option_value, cx);
                                    })
                                },
                            )),
                    )
                });
                super::view::add::dropdown_menu(trigger, menu, 225., cx, |this, cx| {
                    this.open_choice = None;
                    this.highlighted_choice = None;
                    cx.notify();
                })
                .into_any_element()
            }
        };
        shell::setting_row()
            .child(div().min_w_0().child(translate(label)))
            .child(control)
            .into_any_element()
    }
}

impl Preferences {
    fn settings_status(&mut self, cx: &Context<Self>) -> Vec<Notification> {
        let preferences_status = self
            .save_error
            .as_ref()
            .or(self.operation_error.as_ref())
            .map(|error| Notification::new("preferences-status", error.clone()));
        let pin_status = self.java_pin_feedback(cx);
        let runtime_statuses = self.runtime_notifications(cx);
        self.dismissed_status.retain(|status| {
            preferences_status.as_ref() == Some(status)
                || pin_status.as_ref() == Some(status)
                || runtime_statuses
                    .iter()
                    .flatten()
                    .any(|current| current == status)
        });
        preferences_status
            .into_iter()
            .chain(pin_status.filter(|_| self.page.label == runtime::JAVA_PAGE.label))
            .chain(runtime_statuses.into_iter().flatten())
            .filter(|status| !self.dismissed_status.contains(status))
            .collect()
    }

    fn status_popup(&self, statuses: Vec<Notification>, cx: &Context<Self>) -> Div {
        let dismissed = statuses.clone();
        let label = if statuses.iter().any(|status| status.error) {
            translate("Settings error")
        } else {
            translate("Settings notification")
        };
        notification::popup(
            "preferences-status-dialog",
            label,
            self.notification_position(cx),
            statuses,
            shell::dropdown_action(
                editor::button("preferences-status-close", "Close", true)
                    .aria_label(translate("Dismiss status")),
                "preferences-status-close",
                true,
                false,
                cx,
                move |this, _, cx| {
                    if dismissed.iter().any(|status| {
                        status.id == "preferences-status"
                            && this.operation_error.as_deref() == Some(status.text.as_ref())
                    }) {
                        this.operation_error = None;
                    }
                    this.dismissed_status.extend(dismissed.iter().cloned());
                    cx.notify();
                },
            ),
        )
    }
}

fn section_notice(id: &'static str, text: &'static str) -> gpui::Stateful<Div> {
    let id: SharedString = format!("settings-section-info/{id}").into();
    let text = translate(text);
    hint_below(
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::Image)
            .aria_label(translate("Information"))
            .aria_description(text.clone())
            .flex()
            .items_center()
            .justify_center()
            .size(px(22.))
            .text_color(color("controls.secondary"))
            .hover(|icon| icon.text_color(color("controls.text")))
            .child(crate::icons::inherited_glyph("info").size(px(14.))),
        text,
    )
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        if self.page.label == launcher::APPEARANCE_PAGE {
            self.load_theme_gallery();
        }
        let status = self.settings_status(cx);
        let download = self.java_download_view(cx);
        let background =
            super::theme::preset_color("settings.background", "window.settingsBackground");
        let body = if let Some(download) = download {
            download.into_any_element()
        } else {
            let sections = self.page.sections;
            let body = editor::section_scroll("launcher-preference-sections", &self.scroll)
                .when(self.page.label == launcher::APPEARANCE_PAGE, |page| {
                    page.restrict_scroll_to_axis()
                })
                .when(self.page.label == shortcuts::SHORTCUTS_PAGE.label, |body| {
                    body.child(self.shortcuts_page(window, cx))
                })
                .children(sections.iter().enumerate().map(|(i, group)| {
                    let section = div()
                        .id(("preference-group", i))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .when(
                            !group.label.is_empty()
                                && !matches!(group.fields, [Field::ThemeGallery(_)]),
                            |section| {
                                let title = editor::section_title(translate(group.label));
                                let notice = group.fields.iter().find_map(|field| match field {
                                    Field::SectionNotice(id, text) => {
                                        Some(section_notice(id, text))
                                    }
                                    _ => None,
                                });
                                match notice {
                                    Some(notice) => section.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(title)
                                            .child(notice),
                                    ),
                                    None => section.child(title),
                                }
                            },
                        );
                    if let [
                        field @ (Field::ThemeGallery(_)
                        | Field::Appearance
                        | Field::DockIcon
                        | Field::ThemeTools
                        | Field::IconThemes),
                    ] = group.fields
                    {
                        return section.child(self.control(*field, window, cx));
                    }
                    let visible: Vec<_> = group
                        .fields
                        .iter()
                        .copied()
                        .filter(|field| {
                            !matches!(field, Field::SectionNotice(..))
                                && self.runtime_field_visible(*field, cx)
                        })
                        .collect();
                    if visible.is_empty() {
                        return div().id(("preference-group", i)).invisible().h(px(0.));
                    }
                    section.child(shell::preferences_card().children(
                        visible.iter().enumerate().map(|(idx, &field)| {
                            shell::card_row(idx > 0)
                                .id(("preference-control", idx))
                                .child(self.control(field, window, cx))
                        }),
                    ))
                }));
            super::scrollbar::with_scrollbar(
                "launcher-preferences-scrollbar",
                &self.scroll.handle,
                shell::with_header_fade(body, background),
            )
            .into_any_element()
        };
        shell::shortcuts(
            shell::root(&self.focus).relative().bg(background),
            cx,
            self.search.clone(),
            Self::navigate_history,
        )
        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && this.dismiss_instance_folder_add(cx) {
                cx.stop_propagation();
                return;
            }
            let Some(key) = this.open_choice else {
                return;
            };
            let Some(options) = this.page.sections.iter().find_map(|group| {
                group.fields.iter().find_map(|field| match field {
                    Field::Choice(field_key, _, _, options) if *field_key == key => Some(*options),
                    _ => None,
                })
            }) else {
                return;
            };
            let options = Self::choice_options(key, options, cx);
            if options.is_empty() {
                return;
            }
            match event.keystroke.key.as_str() {
                "escape" => {
                    this.open_choice = None;
                    this.highlighted_choice = None;
                    cx.notify();
                    cx.stop_propagation();
                }
                "up" => {
                    let next = match this.highlighted_choice {
                        Some(0) | None => options.len() - 1,
                        Some(i) => i - 1,
                    };
                    this.highlighted_choice = Some(next);
                    cx.notify();
                    cx.stop_propagation();
                }
                "down" => {
                    let next = match this.highlighted_choice {
                        Some(i) if i + 1 < options.len() => i + 1,
                        _ => 0,
                    };
                    this.highlighted_choice = Some(next);
                    cx.notify();
                    cx.stop_propagation();
                }
                "enter" | "return" | "space" if key != "ConsoleFont" => {
                    if let Some((value, _)) = this.highlighted_choice.and_then(|i| options.get(i)) {
                        this.open_choice = None;
                        this.highlighted_choice = None;
                        this.set(key, value, cx);
                    } else {
                        this.open_choice = None;
                        this.highlighted_choice = None;
                        cx.notify();
                    }
                    cx.stop_propagation();
                }
                typed
                    if !event.keystroke.modifiers.platform
                        && !event.keystroke.modifiers.control =>
                {
                    if let Some(ch) = typed.chars().next()
                        && typed.chars().count() == 1
                        && let Some(idx) = options.iter().position(|(_, label)| {
                            label
                                .chars()
                                .next()
                                .is_some_and(|c| c.eq_ignore_ascii_case(&ch))
                        })
                    {
                        this.highlighted_choice = Some(idx);
                        cx.notify();
                        cx.stop_propagation();
                    }
                }
                _ => {}
            }
            if key == "ConsoleFont"
                && let Some(index) = this.highlighted_choice
            {
                this.font_choice_scroll.scroll_to_item(index);
            }
        }))
        .on_action(cx.listener(|this, _: &super::CloseTab, w, cx| this.close(w, cx)))
        .on_action(cx.listener(|this, _: &CloseAuxiliaryWindow, w, cx| this.close(w, cx)))
        .when(self.page.label == launcher::APPEARANCE_PAGE, |view| {
            view.on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                this.drop_theme(paths.paths(), cx)
            }))
        })
        .child(theme::dim_inactive_chrome(
            self.sidebar(cx),
            window,
            theme::preset_color("settings.sidebar", "sidebar.background"),
            theme::number("sidebar.borderRadius"),
        ))
        .child(shell::page(
            theme::dim_inactive_chrome(
                shell::header(
                    translate(self.page.label),
                    editor::history_buttons(
                        !self.back.is_empty(),
                        !self.forward.is_empty(),
                        cx,
                        Self::navigate_history,
                    ),
                )
                .when(self.page.label == launcher::ICON_THEMES_PAGE, |header| {
                    header.child(self.icon_theme_menu(cx))
                })
                .id("launcher-settings-page")
                .accessibility_id("launcher-settings-page")
                .role(gpui::Role::Group)
                .aria_label(translate(self.page.label)),
                window,
                background,
                0.,
            ),
            body,
        ))
        .when(!status.is_empty(), |root| {
            root.child(self.status_popup(status, cx))
        })
        .into_any_element()
    }
}
