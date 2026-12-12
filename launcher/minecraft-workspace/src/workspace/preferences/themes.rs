use super::schemes::{self, default_id, extended_key, mode_key};
use crate::workspace::{preferences::shell, scrollbar};
use std::{collections::BTreeMap, path::PathBuf};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, PathPromptOptions, PromptLevel, Role,
    ScrollHandle, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::{
    DEFAULT_ACCENT_COLOR, DEFAULT_THEME, Preferences, apply_appearance, custom_theme, translate,
};
use crate::{
    macos,
    workspace::{editor, theme},
};
use custom_theme::Kind as ThemeKind;

#[derive(Default)]
pub(in crate::workspace::preferences) struct ColorThemeCache {
    loaded: bool,
    strips: [Strip; 2],
}

#[derive(Default)]
struct Strip {
    scroll: ScrollHandle,
    selected: String,
    items: Vec<ThemeSample>,
}

struct ThemeSample {
    id: String,
    name: SharedString,
    group: &'static str,
    colors: theme::Resolved,
}

impl Strip {
    fn load(&mut self, light: bool, installed: &BTreeMap<String, custom_theme::Definition>) {
        self.items.clear();
        self.selected.clear();
        self.items.push(ThemeSample {
            id: default_id(light).to_owned(),
            name: translate(if light { "Merino Light" } else { "Merino Dark" }),
            group: "Default",
            colors: theme::resolve(&BTreeMap::new(), &serde_json::Value::Null, light),
        });
        for (i, preset) in schemes::PRESETS
            .iter()
            .filter(|p| p.light == light)
            .enumerate()
        {
            self.items.push(ThemeSample {
                id: preset.id.to_owned(),
                name: preset.name.into(),
                group: if i == 0 { "Built-in" } else { "" },
                colors: theme::resolve(
                    &preset.definition().palette(),
                    &serde_json::Value::Null,
                    light,
                ),
            });
        }
        for (i, (id, d)) in installed
            .iter()
            .filter(|(_, d)| schemes::is_light(d) == light)
            .enumerate()
        {
            let name = d
                .name
                .as_deref()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(id);
            self.items.push(ThemeSample {
                id: id.clone(),
                name: name.to_owned().into(),
                group: if i == 0 { "Custom" } else { "" },
                colors: theme::resolve(&d.palette(), &d.launcher, light),
            });
        }
    }
}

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

fn palette_preview(colors: &theme::Resolved, light: bool) -> Div {
    let ink = colors.color("window.text");
    let paper = colors.color("window.background");
    let accent = colors.color("window.accent");
    let tones = if light {
        [0xcf493c, 0x368c49, 0xb47810, 0x326dca, 0x9a58ac, 0x118994]
    } else {
        [0xff7686, 0x8bd196, 0xffc16d, 0x78aaff, 0xca8ae9, 0x67ccdd]
    };
    let [red, green, gold, blue, violet, cyan] =
        tones.map(|tone| gpui::rgb(tone).blend(accent.opacity(0.14)));
    let swatches = [
        ink,
        red,
        green,
        gold,
        blue,
        violet,
        cyan,
        colors.color("window.control"),
    ];
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_between()
        .rounded(px(14.))
        .border_1()
        .border_color(ink.opacity(0.13))
        .bg(paper.alpha(1.))
        .text_color(ink)
        .pt_2()
        .pb(px(6.))
        .child(
            div()
                .px(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Aa"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .rounded(px(4.))
                                .px_1()
                                .bg(colors.color("window.selection"))
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(14.))
                                .child("~/"),
                        )
                        .child(
                            div()
                                .w(px(12.))
                                .h(px(22.))
                                .rounded(px(4.))
                                .bg(accent)
                                .flex()
                                .justify_center()
                                .items_end()
                                .pb(px(2.))
                                .child(div().h(px(1.5)).w(px(7.)).rounded_full().bg(paper)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .children(swatches.into_iter().rev().enumerate().map(|(i, color)| {
                    div()
                        .flex_none()
                        .size(px(18.))
                        .rounded_full()
                        .border_2()
                        .border_color(paper)
                        .bg(color)
                        .when(i > 0, |dot| dot.mr(px(-6.)))
                }))
                .flex_row_reverse(),
        )
}

impl Preferences {
    pub(in crate::workspace::preferences) fn load_theme_gallery(&mut self) {
        // Resolve the previews once per reload, not on every scroll frame.
        let gallery = &mut self.color_themes;
        if !gallery.loaded {
            let installed = custom_theme::installed_colors(
                &self.launcher.data.join(ThemeKind::Colors.directory()),
            );
            for light in [false, true] {
                gallery.strips[light as usize].load(light, &installed);
            }
            gallery.loaded = true;
        }
        for light in [false, true] {
            let strip = &mut gallery.strips[light as usize];
            let id = &self.values[mode_key(light)];
            let index = strip
                .items
                .iter()
                .position(|item| item.id == *id)
                .unwrap_or(0);
            if strip.selected != strip.items[index].id {
                strip.selected.clone_from(&strip.items[index].id);
                strip.scroll.scroll_to_item(index);
            }
        }
    }

    pub(in crate::workspace::preferences) fn invalidate_theme_gallery(&mut self) {
        self.color_themes.loaded = false;
    }

    pub(in crate::workspace::preferences) fn theme_gallery(
        &self,
        light: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mode = if light { "Light Mode" } else { "Dark Mode" };
        let active = light == self.light_mode(cx);
        let default = default_id(light);
        let extended = self.get(extended_key(light), cx) == "true";
        let state = &self.color_themes.strips[light as usize];
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .child(editor::section_title(mode))
            .when(active, |h| {
                h.child(
                    div()
                        .text_color(theme::color("controls.secondary"))
                        .child(translate("— Active")),
                )
            })
            .child(
                div()
                    .id(("new-theme", light as usize))
                    .role(Role::Button)
                    .aria_label(translate(if light {
                        "New light theme"
                    } else {
                        "New dark theme"
                    }))
                    .ml_auto()
                    .flex()
                    .gap_1()
                    .items_center()
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .text_color(theme::color("window.accent"))
                    .rounded_md()
                    .focus_visible(|d| d.bg(theme::color("window.selection")))
                    .hover(|d| d.opacity(0.78))
                    .child(
                        div()
                            .size(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(theme::color("window.accent"))
                            .text_size(px(11.))
                            .child("+"),
                    )
                    .child(translate("New"))
                    .on_click(
                        cx.listener(move |p, _, _, cx| p.open_theme_editor(default.to_owned(), cx)),
                    ),
            );
        let cards = div()
            .id(("theme-strip", light as usize))
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&state.scroll)
            .flex()
            .items_start()
            .pt_2()
            .pb(px(6.))
            .children(
                state
                    .items
                    .iter()
                    .map(|item| self.theme_card(item, light, item.id == state.selected, cx)),
            );
        let track = scrollbar::horizontal_track(
            if light { "light-themes" } else { "dark-themes" },
            &state.scroll,
        );
        let label = translate("Use extended theme palette");
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(header)
            .child(
                div()
                    .rounded(px(10.))
                    .bg(theme::color("controls.card"))
                    .overflow_hidden()
                    .child(cards)
                    .child(div().px_1().child(track))
                    .child(
                        div()
                            .mx_3()
                            .mt_2()
                            .border_t_1()
                            .border_color(theme::color("controls.divider"))
                            .flex()
                            .items_center()
                            .justify_between()
                            .min_h(px(38.))
                            .child(label.clone())
                            .child(
                                shell::toggle(extended_key(light), label, extended).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        p.set(
                                            extended_key(light),
                                            if extended { "false" } else { "true" },
                                            cx,
                                        )
                                    }),
                                ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn theme_card(
        &self,
        sample: &ThemeSample,
        light: bool,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = sample.id.clone();
        let name = sample.name.clone();
        let group = sample.group;
        let colors = &sample.colors;
        let ring = colors.color("window.accent");
        let divider = !group.is_empty() && group != "Default";
        div()
            .id(SharedString::from(format!("theme-card/{id}")))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(selected)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_none()
            .flex()
            .flex_col()
            .min_w_0()
            .rounded_md()
            .when(group == "Default", |d| d.pl(px(10.)).pr_2())
            .when(divider, |d| d.pl_2())
            .focus_visible(|card| card.bg(theme::color("window.selection")))
            .hover(|card| card.bg(theme::color("controls.rowHover")))
            .child(
                div()
                    .h(px(23.))
                    .pl_1()
                    .text_size(px(12.))
                    .text_color(theme::color("controls.secondary"))
                    .child(translate(group)),
            )
            .child(
                div()
                    .relative()
                    .w(px(120.))
                    .h(px(76.))
                    .p(px(2.))
                    .rounded(px(18.))
                    .border_2()
                    .border_color(if selected {
                        ring
                    } else {
                        gpui::transparent_black().into()
                    })
                    .when(divider, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(-11.))
                                .top(px(14.))
                                .h(px(48.))
                                .w(px(1.))
                                .bg(theme::color("controls.divider")),
                        )
                    })
                    .child(palette_preview(colors, light)),
            )
            .child(
                div()
                    .w(px(120.))
                    .truncate()
                    .px_1()
                    .text_center()
                    .text_size(px(11.))
                    .text_color(theme::color(if selected {
                        "window.text"
                    } else {
                        "controls.secondary"
                    }))
                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(name),
            )
            .on_click(cx.listener(move |p, _, _, cx| p.choose_theme(light, &id, cx)))
    }

    pub(in crate::workspace::preferences) fn theme_tools(&self, cx: &Context<Self>) -> AnyElement {
        let selected = self.active_theme(cx);
        let has_built_in =
            matches!(selected.as_str(), "bright" | "dark") || schemes::preset(&selected).is_some();
        let has_custom = !has_built_in
            && self.color_themes.strips[self.light_mode(cx) as usize]
                .items
                .iter()
                .any(|item| item.id == selected);
        shell::card()
            .child(
                div()
                    .py_3()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(140.))
                            .text_color(theme::color("controls.secondary"))
                            .child(translate("Drop a theme ZIP here or choose a file.")),
                    )
                    .child(self.theme_button(ThemeKind::Colors, ThemeAction::Import, true, cx)),
            )
            .child(
                shell::card_row(true).child(
                    shell::setting_row().child(translate("Active theme")).child(
                        div()
                            .flex()
                            .gap_2()
                            .child(self.theme_button(
                                ThemeKind::Colors,
                                ThemeAction::Edit,
                                has_custom || has_built_in,
                                cx,
                            ))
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
                    ),
                ),
            )
            .into_any_element()
    }

    pub(in crate::workspace::preferences) fn icon_theme_preview() -> AnyElement {
        // Use the sidebar resolver so custom themes and inherited icons preview as installed.
        let samples = [
            "manage",
            "java",
            "language",
            "settings",
            "mods",
            "worlds",
            "screenshots",
            "folder",
        ];
        shell::setting_row()
            .flex_wrap()
            .py_1()
            .child(translate("Preview"))
            .child(
                div().flex().flex_wrap().gap_2().children(
                    samples
                        .into_iter()
                        .map(|key| crate::icons::settings_icon(key).size(px(30.))),
                ),
            )
            .into_any_element()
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
        let id = if kind == ThemeKind::Colors {
            self.active_theme(cx)
        } else {
            self.get(key, cx)
        };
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
            ThemeAction::Edit => self.open_theme_editor(id, cx),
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
                            if kind == ThemeKind::Colors {
                                for light in [false, true] {
                                    if this.get(mode_key(light), cx) == removed_id {
                                        this.update_value(mode_key(light), default_id(light), cx);
                                    }
                                }
                                this.choose_scheme(&this.color_scheme(cx), cx);
                            } else if this.get(key, cx) == removed_id {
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
                self.update_value("LightTheme", "bright", cx);
                self.update_value("DarkTheme", DEFAULT_THEME, cx);
                self.choose_scheme("dark", cx);
            }
            ThemeAction::ResetIcons => self.set(key, kind.default(), cx),
        }
    }
}
