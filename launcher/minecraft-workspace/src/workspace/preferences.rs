mod launcher;
mod runtime;

use std::{collections::BTreeMap, sync::Arc};

use gpui::{
    AnyElement, Bounds, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    Render, Role, ScrollHandle, TitlebarOptions, Toggled, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};

use super::{
    Workspace, editor,
    input::TextInput,
    palette,
    theme::{self, color},
};
use crate::{CloseAuxiliaryWindow, client::WorkspaceStore, icons::settings_icon, macos};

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
    Number(&'static str, &'static str, &'static str),
    Choice(
        &'static str,
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    ),
    Action(&'static str, &'static str),
    Custom(&'static str),
    ThemeGallery,
}

impl Field {
    fn initial(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Toggle(key, _, value) => Some((key, if value { "true" } else { "false" })),
            Self::Text(key, _, value)
            | Self::Number(key, _, value)
            | Self::Choice(key, _, value, _) => Some((key, value)),
            Self::ThemeGallery => Some(("Theme", launcher::DEFAULT_THEME)),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Toggle(_, label, _)
            | Self::Text(_, label, _)
            | Self::Number(_, label, _)
            | Self::Choice(_, label, _, _)
            | Self::Action(_, label)
            | Self::Custom(label) => label,
            Self::ThemeGallery => "Color theme",
        }
    }
}

fn pages() -> impl Iterator<Item = &'static PageSpec> {
    std::iter::once(&launcher::LAUNCHER_PAGE)
        .chain(std::iter::once(&runtime::JAVA_PAGE))
        .chain(launcher::APPEARANCE_PAGES)
}

pub(super) struct Preferences {
    sheep: Option<Arc<crate::backend::Backend>>,
    java_runtimes: Option<crate::backend::JavaRuntimes>,
    java_busy: bool,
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
    notice: Option<String>,
    background: Option<WindowBackgroundAppearance>,
    color_themes: launcher::ColorThemeCache,
}

impl Workspace {
    pub(super) fn open_preferences(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.preferences
            && handle
                .update(cx, |_, window, cx| {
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
        let bounds = Bounds::centered(None, size(px(900.), px(620.)), cx);
        let pending = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Launcher Settings".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(20.), px(19.))),
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(640.), px(420.))),
                is_minimizable: false,
                app_owns_titlebar_drag: true,
                ..Default::default()
            },
            move |window, app| {
                macos::configure_settings_window(window);
                app.new(|cx| {
                    if let Some(workspace) = owner.upgrade() {
                        cx.observe(&workspace, |prefs: &mut Preferences, workspace, cx| {
                            let next = workspace.read(cx).sheep_backend();
                            match (&prefs.sheep, next) {
                                (None, None) => return,
                                (Some(old), Some(new)) if Arc::ptr_eq(old, new) => return,
                                _ => {}
                            }
                            prefs.sheep = next.cloned();
                            prefs.java_runtimes = None;
                            if prefs.java_busy {
                                prefs.notice = None;
                                prefs.java_busy = false;
                            }
                            if prefs.page.label == runtime::JAVA_PAGE.label {
                                prefs.load_sheep_java(cx);
                            }
                            cx.notify();
                        })
                        .detach();
                    }
                    let mut values = BTreeMap::new();
                    for field in pages().flat_map(|p| p.sections).flat_map(|g| g.fields) {
                        let Some((key, default)) = field.initial() else {
                            continue;
                        };
                        let value = crate::client::setting(&config, key)
                            .unwrap_or_else(|| default.to_owned());
                        values.insert(key, value);
                    }
                    let inputs: BTreeMap<_, _> = pages()
                        .flat_map(|page| page.sections)
                        .flat_map(|group| group.fields)
                        .filter_map(|field| match *field {
                            Field::Text(key, label, ..) | Field::Number(key, label, ..) => {
                                Some((key, input(&values[key], label, cx)))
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
                    });
                    cx.observe(&search, |_, _, cx| cx.notify()).detach();
                    for (&key, field) in &inputs {
                        cx.observe(field, move |prefs: &mut Preferences, field, cx| {
                            let field = field.read(cx);
                            if field.is_composing() || prefs.values[key] == field.value() {
                                return;
                            }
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
                        if window.is_window_active() && prefs.page.label == launcher::THEMES_PAGE {
                            prefs.invalidate_theme_gallery();
                            cx.notify();
                        } else if !window.is_window_active() && prefs.pending_save.is_some() {
                            prefs.autosave(cx);
                        }
                    })
                    .detach();
                    cx.on_app_quit(|prefs, cx| {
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
                    Preferences {
                        sheep,
                        java_runtimes: None,
                        java_busy: false,
                        launcher,
                        owner,
                        focus,
                        search,
                        scroll: editor::SectionScroll::default(),
                        navigation: ScrollHandle::new(),
                        page: &launcher::LAUNCHER_PAGE,
                        back: Vec::new(),
                        forward: Vec::new(),
                        initial: values.clone(),
                        values,
                        inputs,
                        pending_save: None,
                        save_error: None,
                        notice: None,
                        background: None,
                        color_themes: Default::default(),
                    }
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

fn input(value: &str, label: &'static str, cx: &mut Context<Preferences>) -> Entity<TextInput> {
    cx.new(|cx| {
        TextInput::new(value, "", cx)
            .inset()
            .accessible_label(label)
    })
}

type Edits = BTreeMap<&'static str, String>;

// Validate interdependent controls together so a partial entry can't block other edits.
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
        self.update_value(key, value, cx);
        self.notice = None;
        self.autosave(cx);
    }

    fn autosave(&mut self, cx: &mut Context<Self>) {
        self.pending_save = None;
        self.save_error = self.save(cx).err();
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let (changes, error) = validated_edits(&self.initial, &self.values, |group| {
            launcher::validate(group)?;
            self.validate_apply(group, cx)
        });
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
            let _ = self.owner.update(cx, |workspace, cx| {
                workspace.load_library(cx);
                cx.notify();
            });
        }
        error.map_or(Ok(()), Err)
    }

    fn try_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.autosave(cx);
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
        if self.page.label != page.label {
            self.back.push(self.page);
            self.forward.clear();
        }
        self.page = page;
        if self.page.label == launcher::THEMES_PAGE {
            self.invalidate_theme_gallery();
        }
        if self.page.label == runtime::JAVA_PAGE.label && self.java_runtimes.is_none() {
            self.load_sheep_java(cx);
        }
        self.scroll = editor::SectionScroll::default();
        if let Some(index) = section {
            self.scroll.jump_to(index);
        }
        cx.notify();
    }

    fn navigate_history(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(page) = from.pop() {
            to.push(self.page);
            self.page = page;
            if self.page.label == launcher::THEMES_PAGE {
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
        let mut navigation = div()
            .id("preferences-navigation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.navigation)
            .p_2();
        let mut count = 0;
        for page in pages() {
            let page_match = matches(page.label)
                || (page.label == launcher::THEMES_PAGE && matches("Appearance"));
            let matching_section = if page_match {
                None
            } else {
                let Some(index) = page.sections.iter().position(|group| {
                    matches(group.label) || group.fields.iter().any(|field| matches(field.label()))
                }) else {
                    continue;
                };
                Some(index)
            };
            let active = self.page.label == page.label;
            let label = translate(page.label);
            let index = count;
            count += 1;
            let row = div()
                .id(page.label)
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_selected(active)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .text_color(theme::color(if active {
                    "sidebar.text"
                } else {
                    "sidebar.mutedText"
                }))
                .border_1()
                .border_color(gpui::transparent_black())
                .focus_visible(|d| d.border_color(color("controls.focus")))
                .h(px(32.))
                .px_2()
                .rounded(px(theme::number("sidebar.rowRadius")))
                .flex()
                .items_center()
                .gap_2()
                .when(active, |d| {
                    d.bg(theme::color("sidebar.selection"))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(settings_icon(page.icon))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select(page, matching_section, cx);
                    this.navigation.scroll_to_item(index);
                }));
            navigation = navigation.child(row);
        }
        if count == 0 {
            navigation = navigation.child(div().p_2().child("No matching settings"));
        }
        theme::settings_sidebar()
            .child(
                div()
                    .h(px(50.))
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
            )
            .child(
                div()
                    .mx(px(10.))
                    .h(px(28.))
                    .flex_none()
                    .px(px(10.))
                    .rounded_full()
                    .bg(color("controls.search"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(palette::search_icon())
                    .child(self.search.clone()),
            )
            .child(super::scrollbar::with_scrollbar(
                "preferences-navigation-scrollbar",
                &self.navigation,
                navigation,
            ))
    }

    fn control(&self, field: Field, cx: &Context<Self>) -> AnyElement {
        let label = field.label();
        let control = match field {
            Field::Custom("language-selector") => return self.language_selector(cx),
            Field::ThemeGallery => return self.theme_gallery(cx),
            Field::Custom("icon-theme-tools") => return self.icon_theme_tools(cx),
            Field::Custom("console-preview") => return self.console_preview(cx),
            Field::Custom("sheep-java") => return self.sheep_java_control(cx).into_any_element(),
            Field::Custom(_) => return div().into_any_element(),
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
                let on = value.eq_ignore_ascii_case("true") || value == "1";
                div()
                    .id(key)
                    .role(Role::Switch)
                    .aria_label(label)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .w(px(35.))
                    .h(px(18.))
                    .px(px(2.))
                    .rounded_full()
                    .bg(color(if on {
                        "controls.switchActive"
                    } else {
                        "controls.switchTrack"
                    }))
                    .when(on, |d| d.justify_end())
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .bg(color("controls.switchKnob")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(key, if on { "false" } else { "true" }, cx)
                    }))
                    .into_any_element()
            }
            Field::Text(key, _, _) | Field::Number(key, _, _) => div()
                .w(gpui::relative(0.60))
                .min_w_0()
                .child(self.inputs[key].clone())
                .into_any_element(),
            Field::Choice(key, _, _, options) => {
                let value = self.get(key, cx);
                let title = options
                    .iter()
                    .find(|(v, _)| *v == value)
                    .map(|(_, label)| *label)
                    .unwrap_or(&value)
                    .to_owned();
                editor::button(key, translate(&title), true)
                    .on_click(cx.listener(move |_, event: &gpui::ClickEvent, w, cx| {
                        let labels: Vec<_> =
                            options.iter().map(|(_, title)| translate(title)).collect();
                        let items: Vec<_> =
                            labels.iter().map(|label| (label.as_ref(), true)).collect();
                        if let Some(reply) = macos::show_context_menu(w, event.position(), &items) {
                            cx.spawn(async move |this, cx| {
                                if let Ok(i) = reply.recv().await
                                    && let Some((value, _)) = options.get(i)
                                {
                                    let _ = this.update(cx, |this, cx| this.set(key, value, cx));
                                }
                            })
                            .detach();
                        }
                    }))
                    .into_any_element()
            }
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .min_h(px(35.))
            .gap_3()
            .child(div().min_w_0().child(translate(label)))
            .child(control)
            .into_any_element()
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        if self.page.label == launcher::THEMES_PAGE {
            self.load_theme_gallery();
        }
        let sections = self.page.sections;
        let body = editor::section_scroll("launcher-preference-sections", &self.scroll).children(
            sections.iter().enumerate().map(|(i, group)| {
                let section = div()
                    .id(("preference-group", i))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when(!group.label.is_empty(), |section| {
                        section.child(editor::section_title(translate(group.label)))
                    });
                if let [Field::ThemeGallery] = group.fields {
                    return section.child(self.control(Field::ThemeGallery, cx));
                }
                section.child(
                    div()
                        .rounded(px(10.))
                        .bg(color("controls.card"))
                        .px_3()
                        .children(group.fields.iter().enumerate().map(|(idx, &field)| {
                            div()
                                .id(("preference-control", idx))
                                .pb(px(5.))
                                .pt(px(5.))
                                .when(idx > 0, |d| {
                                    d.border_t_1().border_color(color("controls.divider"))
                                })
                                .child(self.control(field, cx))
                        })),
                )
            }),
        );
        let body = super::scrollbar::with_scrollbar(
            "launcher-preferences-scrollbar",
            &self.scroll.handle,
            body,
        );
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context("AuxiliaryWindow")
            .flex()
            .bg(theme::color("window.settingsBackground"))
            .text_color(theme::color("window.text"))
            .text_size(px(13.))
            .when_some(theme::font_family(), |view, family| {
                view.font_family(family)
            })
            .on_action(cx.listener(|this, _: &super::CloseTab, w, cx| this.close(w, cx)))
            .on_action(cx.listener(|this, _: &CloseAuxiliaryWindow, w, cx| this.close(w, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.modifiers.platform {
                    match e.keystroke.key.as_str() {
                        "f" => w.focus(&this.search.read(cx).focus_handle(), cx),
                        "[" => this.navigate_history(false, w, cx),
                        "]" => this.navigate_history(true, w, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            }))
            .when(self.page.label == launcher::THEMES_PAGE, |view| {
                view.on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                    this.drop_theme(paths.paths(), cx)
                }))
            })
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(42.))
                            .flex_none()
                            .px_4()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(editor::history_buttons(
                                !self.back.is_empty(),
                                !self.forward.is_empty(),
                                cx,
                                Self::navigate_history,
                            ))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(15.))
                                    .child(translate(self.page.label)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .on_mouse_down(MouseButton::Left, |_, w, _| {
                                        w.start_window_move()
                                    }),
                            ),
                    )
                    .child(body)
                    .when_some(
                        self.save_error.clone().or_else(|| self.notice.clone()),
                        |view, text| {
                            view.child(
                                div()
                                    .flex_none()
                                    .px_4()
                                    .py_2()
                                    .text_size(px(12.))
                                    .child(text),
                            )
                        },
                    ),
            )
    }
}
