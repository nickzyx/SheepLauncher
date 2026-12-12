use std::{collections::BTreeMap, path::PathBuf};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, PathPromptOptions, PromptLevel, Rgba, Role,
    SharedString, Stateful, Window, div, prelude::*, px,
};

use super::{
    DEFAULT_ACCENT_COLOR, DEFAULT_THEME, Preferences, apply_appearance, custom_theme, translate,
};
use crate::{
    macos,
    workspace::{editor, theme},
};
use custom_theme::Kind as ThemeKind;

const BUILT_INS: &[(&str, &str)] = &[("system", "System"), ("bright", "Bright"), ("dark", "Dark")];

#[derive(Default)]
pub(in crate::workspace::preferences) struct ColorThemeCache(
    Option<BTreeMap<String, custom_theme::Definition>>,
);

#[derive(Clone, Copy)]
enum ThemeAction {
    Import,
    OpenFolder,
    OpenSelected,
    Edit,
    Duplicate,
    Export,
    ExportPortable,
    Remove,
    Reload,
    ResetColors,
    ResetIcons,
}

impl ThemeAction {
    fn label(self) -> &'static str {
        match self {
            Self::Import => "Import Theme…",
            Self::OpenFolder => "Open Themes Folder",
            Self::OpenSelected => "Open Selected Theme Folder",
            Self::Edit => "Edit Theme…",
            Self::Duplicate => "Duplicate Theme",
            Self::Export => "Export Theme…",
            Self::ExportPortable => "Export for Prism and MultiMC…",
            Self::Remove => "Remove Theme…",
            Self::Reload => "Reload Theme",
            Self::ResetColors => "Reset Color Theme and Accent",
            Self::ResetIcons => "Reset Icon Theme",
        }
    }
}

fn theme_preview(colors: &theme::Resolved) -> Div {
    let line = |width, color: Rgba| div().w(px(width)).h(px(3.)).rounded_full().bg(color);
    div()
        .h(px(82.))
        .w_full()
        .overflow_hidden()
        .rounded(px(colors.number("tabs.previewBorderRadius")))
        .bg(colors.color("window.background"))
        .border_1()
        .border_color(colors.color("panes.divider"))
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(20.))
                .flex_none()
                .flex()
                .items_end()
                .px_2()
                .gap_1()
                .bg(colors.color("tabs.background"))
                .child(
                    div()
                        .h(px(15.))
                        .w(px(45.))
                        .rounded_t(px(colors.number("tabs.borderRadius") / 4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.color("tabs.activeBackground"))
                        .child(line(23., colors.color("tabs.activeText"))),
                )
                .child(
                    div()
                        .h(px(15.))
                        .w(px(31.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(line(19., colors.color("tabs.inactiveText"))),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .w(px(43.))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_1()
                        .p_2()
                        .border_r_1()
                        .border_color(colors.color("panes.divider"))
                        .bg(colors.color("sidebar.background"))
                        .child(line(20., colors.color("window.mutedText")))
                        .child(
                            div()
                                .w_full()
                                .h(px(12.))
                                .rounded(px(colors.number("sidebar.rowRadius") / 2.))
                                .px_1()
                                .flex()
                                .items_center()
                                .bg(colors.color("sidebar.selection"))
                                .child(line(12., colors.color("sidebar.text"))),
                        )
                        .child(line(16., colors.color("window.mutedText"))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .m_2()
                        .px_2()
                        .rounded(px(4.))
                        .bg(colors.color("window.surface"))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap_1()
                        .child(line(41., colors.color("window.text")))
                        .child(line(27., colors.color("window.mutedText")))
                        .child(
                            div()
                                .mt_1()
                                .w(px(20.))
                                .h(px(6.))
                                .rounded(px(2.))
                                .bg(colors.color("window.accent")),
                        ),
                ),
        )
}

impl Preferences {
    pub(in crate::workspace::preferences) fn load_theme_gallery(&mut self) {
        self.color_themes.0.get_or_insert_with(|| {
            custom_theme::installed_colors(&self.launcher.data.join(ThemeKind::Colors.directory()))
        });
    }

    pub(in crate::workspace::preferences) fn invalidate_theme_gallery(&mut self) {
        self.color_themes.0 = None;
    }

    pub(in crate::workspace::preferences) fn theme_gallery(
        &self,
        cx: &Context<Self>,
    ) -> AnyElement {
        let selected = self.get("Theme", cx);
        let system_light = macos::system_light();
        let accent = match self.get("AccentSource", cx).as_str() {
            "system" => macos::system_accent(),
            "custom" => custom_theme::hex_color(&self.get("AccentColor", cx)),
            _ => None,
        };
        let installed = self.color_themes.0.as_ref();
        let has_custom = installed.is_some_and(|themes| themes.contains_key(&selected));
        let has_built_in = BUILT_INS.iter().any(|(id, _)| *id == selected);
        let active = if has_custom || has_built_in {
            selected.as_str()
        } else {
            DEFAULT_THEME
        };
        let built_ins = BUILT_INS.iter().map(|&(id, name)| {
            let light = id == "bright" || (id == "system" && system_light);
            let colors = theme::resolve_with_accent(
                &BTreeMap::new(),
                &serde_json::Value::Null,
                light,
                accent,
            );
            self.theme_card(id.to_owned(), translate(name), &colors, id == active, cx)
        });
        let custom_cards = installed.into_iter().flatten().map(|(id, definition)| {
            let palette = definition.palette();
            let light = matches!(
                theme::appearance(&palette, &definition.launcher),
                gpui::WindowAppearance::Light
            );
            let colors = theme::resolve_with_accent(&palette, &definition.launcher, light, accent);
            let name = definition
                .name
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(id);
            self.theme_card(
                id.clone(),
                name.to_owned().into(),
                &colors,
                id == active,
                cx,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().grid().grid_cols(3).gap_2().children(built_ins))
            .when(
                installed.is_some_and(|themes| !themes.is_empty()),
                |gallery| {
                    gallery
                        .child(editor::section_title(translate("Custom Themes")))
                        .child(div().grid().grid_cols(3).gap_2().children(custom_cards))
                },
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(self.theme_button(
                        ThemeKind::Colors,
                        ThemeAction::Edit,
                        has_custom || has_built_in,
                        cx,
                    ))
                    .child(self.theme_button(ThemeKind::Colors, ThemeAction::Import, true, cx))
                    .child(self.theme_menu(
                        ThemeKind::Colors,
                        vec![
                            (ThemeAction::Duplicate, has_custom || has_built_in),
                            (ThemeAction::Export, has_custom),
                            (ThemeAction::ExportPortable, has_custom),
                            (ThemeAction::Remove, has_custom),
                            (ThemeAction::OpenFolder, true),
                            (ThemeAction::OpenSelected, has_custom),
                            (ThemeAction::Reload, has_custom),
                            (ThemeAction::ResetColors, true),
                        ],
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn theme_card(
        &self,
        id: String,
        name: SharedString,
        colors: &theme::Resolved,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let border = theme::color("panes.divider");
        let active = theme::color("window.accent");
        div()
            .id(SharedString::from(format!("theme-card/{id}")))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(selected)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded(px(10.))
            .border_1()
            .border_color(if selected { active } else { border })
            .focus_visible(move |card| card.border_color(active))
            .hover(move |card| card.border_color(active))
            .bg(theme::color("window.surface"))
            .child(theme_preview(colors))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .px_1()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .size(px(12.))
                            .rounded_full()
                            .border_1()
                            .border_color(if selected { active } else { border })
                            .when(selected, |indicator| indicator.bg(active)),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set("Theme", &id, cx)))
    }

    pub(in crate::workspace::preferences) fn icon_theme_tools(
        &self,
        cx: &Context<Self>,
    ) -> AnyElement {
        let kind = ThemeKind::Icons;
        let themes = custom_theme::installed(&self.launcher.data.join(kind.directory()), kind);
        let selected = self.get(kind.key(), cx);
        let has_custom = themes.contains_key(&selected);
        let can_choose = !themes.is_empty();
        let selected_index = themes.keys().position(|id| *id == selected);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                themes
                    .get(&selected)
                    .cloned()
                    .unwrap_or_else(|| translate("Custom Icon Themes").to_string()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        editor::button(
                            "choose-custom-icon-theme",
                            "Choose Icon Theme…",
                            can_choose,
                        )
                        .when(can_choose, |button| {
                            button.on_click(cx.listener(
                                move |_, event: &ClickEvent, window, cx| {
                                    let items = themes
                                        .values()
                                        .map(|name| (name.as_str(), true))
                                        .collect::<Vec<_>>();
                                    if let Some(reply) = macos::show_checked_context_menu(
                                        window,
                                        event.position(),
                                        &items,
                                        selected_index,
                                    ) {
                                        let ids = themes.keys().cloned().collect::<Vec<_>>();
                                        cx.spawn(async move |weak, cx| {
                                            if let Ok(index) = reply.recv().await
                                                && let Some(id) = ids.get(index)
                                            {
                                                let _ = weak.update(cx, |this, cx| {
                                                    this.set(kind.key(), id, cx)
                                                });
                                            }
                                        })
                                        .detach();
                                    }
                                },
                            ))
                        }),
                    )
                    .child(self.theme_menu(
                        kind,
                        vec![
                            (ThemeAction::Import, true),
                            (ThemeAction::OpenFolder, true),
                            (ThemeAction::OpenSelected, has_custom),
                            (ThemeAction::Export, has_custom),
                            (ThemeAction::Remove, has_custom),
                            (ThemeAction::Reload, has_custom),
                            (ThemeAction::ResetIcons, true),
                        ],
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn theme_button(
        &self,
        kind: ThemeKind,
        action: ThemeAction,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        editor::button(
            format!("{}/{}", kind.key(), action.label()),
            action.label(),
            enabled,
        )
        .when(enabled, |button| {
            button.on_click(
                cx.listener(move |this, _, window, cx| this.theme_action(kind, action, window, cx)),
            )
        })
    }

    fn theme_menu(
        &self,
        kind: ThemeKind,
        actions: Vec<(ThemeAction, bool)>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        editor::button(format!("{}/more", kind.key()), "More", true).on_click(cx.listener(
            move |_, event: &ClickEvent, window, cx| {
                let labels = actions
                    .iter()
                    .map(|(action, enabled)| (translate(action.label()), *enabled))
                    .collect::<Vec<_>>();
                let menu = labels
                    .iter()
                    .map(|(label, enabled)| (label.as_ref(), *enabled))
                    .collect::<Vec<_>>();
                if let Some(reply) = macos::show_context_menu(window, event.position(), &menu) {
                    let actions = actions.clone();
                    cx.spawn_in(window, async move |weak, cx| {
                        if let Ok(index) = reply.recv().await
                            && let Some(&(action, true)) = actions.get(index)
                        {
                            let _ = weak.update_in(cx, |this, window, cx| {
                                this.theme_action(kind, action, window, cx)
                            });
                        }
                    })
                    .detach();
                }
            },
        ))
    }

    pub(in crate::workspace::preferences) fn drop_theme(
        &mut self,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        let [source] = paths else {
            self.notice = Some(translate("Drop one theme ZIP at a time.").to_string());
            cx.notify();
            return;
        };
        let source = source.clone();
        let root = self.launcher.data.clone();
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let kind = custom_theme::classify(&source)?;
                    let id = custom_theme::import(&root.join(kind.directory()), &source, kind)?;
                    Ok::<_, std::io::Error>((kind, id))
                })
                .await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok((kind, id)) => {
                    this.invalidate_theme_gallery();
                    this.set(kind.key(), &id, cx);
                }
                Err(error) => {
                    this.notice = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn theme_action(
        &mut self,
        kind: ThemeKind,
        action: ThemeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.launcher.data.join(kind.directory());
        let key = kind.key();
        let id = self.get(key, cx);
        match action {
            ThemeAction::Import => {
                let reply = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(translate("Select a Theme ZIP")),
                });
                cx.spawn(async move |weak, cx| {
                    let Ok(Ok(Some(paths))) = reply.await else {
                        return;
                    };
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    let result = cx
                        .background_executor()
                        .spawn(async move { custom_theme::import(&root, &path, kind) })
                        .await;
                    let _ = weak.update(cx, |this, cx| match result {
                        Ok(id) => {
                            this.invalidate_theme_gallery();
                            this.set(key, &id, cx);
                        }
                        Err(error) => {
                            this.notice = Some(error.to_string());
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            ThemeAction::OpenFolder => self.open_launcher_folder(Ok(root), "themes", cx),
            ThemeAction::OpenSelected => self.open_launcher_folder(
                custom_theme::folder(&root, &id, kind),
                "selected theme",
                cx,
            ),
            ThemeAction::Edit => self.open_theme_editor(cx),
            ThemeAction::Duplicate => {
                let system_light = macos::system_light();
                cx.spawn(async move |weak, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { custom_theme::duplicate(&root, &id, system_light) })
                        .await;
                    let _ = weak.update(cx, |this, cx| match result {
                        Ok(id) => {
                            this.invalidate_theme_gallery();
                            this.set(key, &id, cx);
                        }
                        Err(error) => {
                            this.notice = Some(error.to_string());
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            ThemeAction::Export | ThemeAction::ExportPortable => {
                let portable = matches!(action, ThemeAction::ExportPortable);
                let name = if portable {
                    format!("{id}-portable.zip")
                } else {
                    format!("{id}.zip")
                };
                let reply = cx.prompt_for_new_path(&root, Some(&name));
                cx.spawn(async move |weak, cx| {
                    let Ok(Ok(Some(path))) = reply.await else {
                        return;
                    };
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            if portable {
                                custom_theme::export_portable(&root, &id, &path)
                            } else {
                                custom_theme::export(&root, &id, &path, kind)
                            }
                        })
                        .await;
                    let _ = weak.update(cx, |this, cx| {
                        this.notice = Some(match result {
                            Ok(()) => translate("Theme exported.").to_string(),
                            Err(error) => error.to_string(),
                        });
                        cx.notify();
                    });
                })
                .detach();
            }
            ThemeAction::Remove => {
                let title = translate("Remove this custom theme?");
                let message = translate("The theme will be moved to the workspace’s theme trash.");
                let cancel = translate("Cancel");
                let remove = translate("Remove");
                let reply = window.prompt(
                    PromptLevel::Warning,
                    &title,
                    Some(&message),
                    &[cancel.as_ref(), remove.as_ref()],
                    cx,
                );
                cx.spawn(async move |weak, cx| {
                    if reply.await != Ok(1) {
                        return;
                    }
                    let removed_id = id.clone();
                    let result = cx
                        .background_executor()
                        .spawn(async move { custom_theme::remove(&root, &id, kind) })
                        .await;
                    let _ = weak.update(cx, |this, cx| match result {
                        Ok(()) => {
                            this.invalidate_theme_gallery();
                            if this.get(key, cx) == removed_id {
                                this.set(key, kind.default(), cx);
                            } else {
                                cx.notify();
                            }
                        }
                        Err(error) => {
                            this.notice = Some(error.to_string());
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            ThemeAction::Reload => {
                self.invalidate_theme_gallery();
                if kind == ThemeKind::Icons {
                    crate::icons::invalidate_theme_images(cx);
                }
                apply_appearance(&self.launcher, cx);
                self.notice = Some(translate("Applied theme files reloaded.").to_string());
                cx.notify();
            }
            ThemeAction::ResetColors => {
                self.update_value("AccentSource", "theme", cx);
                self.update_value("AccentColor", DEFAULT_ACCENT_COLOR, cx);
                self.set("Theme", DEFAULT_THEME, cx);
            }
            ThemeAction::ResetIcons => self.set(key, kind.default(), cx),
        }
    }
}
