use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};

use gpui::{
    AnyElement, App, Context, FontWeight, SharedString, Window, WindowAppearance, div, prelude::*,
    px,
};

#[path = "appearance.rs"]
mod appearance;
#[path = "schemes.rs"]
mod schemes;
pub(super) use schemes::theme_preferences;
#[path = "custom_theme.rs"]
mod custom_theme;
#[path = "language.rs"]
mod language;
#[path = "theme_editor.rs"]
mod theme_editor;
#[path = "themes.rs"]
mod themes;
pub(super) use themes::ColorThemeCache;

use super::{Field, Group, PageSpec, Preferences};
use crate::{
    client::{WorkspaceStore, setting},
    macos,
};

const CONSOLE_SETTINGS: Group = Group {
    label: "Console",
    fields: &[
        Field::Toggle(
            "ShowConsole",
            "Show the console while the game is running",
            false,
        ),
        Field::Toggle(
            "AutoCloseConsole",
            "Close the console when the game quits",
            false,
        ),
        Field::Toggle(
            "ShowConsoleOnError",
            "Show the console when the game crashes",
            true,
        ),
        Field::Number("ConsoleMaxLines", "Console line limit", "100000"),
        Field::Toggle(
            "ConsoleOverflowStop",
            "Stop capturing when the console is full",
            true,
        ),
        Field::Text("ConsoleFont", "Font family", "Menlo"),
        Field::Number("ConsoleFontSize", "Font size", "12"),
        Field::Custom("console-preview"),
    ],
};

pub(super) static LAUNCHER_PAGE: PageSpec = PageSpec {
    label: "Launcher",
    icon: "manage",
    sections: &[
        Group {
            label: "Workspace",
            fields: &[
                Field::Choice(
                    "InstSortMode",
                    "Sort instances by",
                    "Name",
                    &[("Name", "Name"), ("LastLaunch", "Last launched")],
                ),
                Field::Action("open-keybindings", "Keyboard Shortcuts…"),
                Field::Action("open-workspace", "Open Workspace Folder"),
            ],
        },
        CONSOLE_SETTINGS,
    ],
};

pub(super) const APPEARANCE_PAGES: &[PageSpec] = &[
    PageSpec {
        label: THEMES_PAGE,
        icon: "appearance",
        sections: &[
            Group {
                label: "Appearance",
                fields: &[Field::Appearance],
            },
            Group {
                label: "Light Mode",
                fields: &[Field::ThemeGallery(true)],
            },
            Group {
                label: "Dark Mode",
                fields: &[Field::ThemeGallery(false)],
            },
            Group {
                label: "Import Theme",
                fields: &[Field::ThemeTools],
            },
            Group {
                label: "Accent",
                fields: &[
                    Field::Choice(
                        "AccentSource",
                        "Accent color",
                        "theme",
                        &[
                            ("theme", "Theme"),
                            ("system", "System"),
                            ("custom", "Custom"),
                        ],
                    ),
                    Field::Text("AccentColor", "Custom accent color", DEFAULT_ACCENT_COLOR),
                ],
            },
            Group {
                label: "Icons",
                fields: &[
                    Field::Choice(
                        "IconTheme",
                        "Icon theme",
                        "workspace",
                        &[
                            ("workspace", "Sheep Launcher"),
                            ("multimc", "MultiMC · Legacy"),
                            ("pe_colored", "MultiMC · Simple (Colored)"),
                            ("pe_blue", "MultiMC · Simple (Blue)"),
                            ("pe_dark", "MultiMC · Simple (Dark)"),
                            ("pe_light", "MultiMC · Simple (Light)"),
                            ("flat", "MultiMC · Flat"),
                            ("OSX", "MultiMC · OS X"),
                            ("iOS", "MultiMC · iOS"),
                        ],
                    ),
                    Field::Custom("icon-theme-preview"),
                    Field::Custom("icon-theme-tools"),
                ],
            },
        ],
    },
    PageSpec {
        label: "Language",
        icon: "language",
        sections: &[Group {
            label: "Interface Language",
            fields: &[Field::Custom("language-selector")],
        }],
    },
];

pub(super) const THEMES_PAGE: &str = "Themes";
pub(super) const DEFAULT_THEME: &str = "dark";
const DEFAULT_ACCENT_COLOR: &str = "#d74db4";

pub(super) fn validate(values: &BTreeMap<&'static str, String>) -> Result<(), String> {
    for (key, minimum, maximum, label) in [
        ("ConsoleMaxLines", 10_000, 1_000_000, "Console line limit"),
        ("ConsoleFontSize", 5, 16, "Console font size"),
    ] {
        if let Some(value) = values.get(key)
            && !value
                .trim()
                .parse::<u32>()
                .is_ok_and(|value| (minimum..=maximum).contains(&value))
        {
            return Err(format!("{label} must be between {minimum} and {maximum}."));
        }
    }
    Ok(())
}

impl Preferences {
    pub(super) fn console_preview(&self, cx: &Context<Self>) -> AnyElement {
        let family = self.get("ConsoleFont", cx);
        let size = self
            .get("ConsoleFontSize", cx)
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|size| (5. ..=16.).contains(size))
            .unwrap_or(12.);
        let installed = cx.text_system().all_font_names();
        let font = installed
            .iter()
            .find(|name| name.as_str() == family.trim())
            .cloned()
            .unwrap_or_else(|| "Menlo".into());
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .font_family(font)
                    .text_size(px(size))
                    .child("[INFO] Minecraft started."),
            )
            .child(
                super::editor::button(
                    "console-font",
                    translate("Choose Font…"),
                    !installed.is_empty(),
                )
                .on_click(cx.listener(
                    move |_, event: &gpui::ClickEvent, window, cx| {
                        let items = installed
                            .iter()
                            .map(|name| (name.as_str(), true))
                            .collect::<Vec<_>>();
                        if let Some(reply) =
                            macos::show_context_menu(window, event.position(), &items)
                        {
                            let names = installed.clone();
                            cx.spawn(async move |weak, cx| {
                                if let Ok(index) = reply.recv().await
                                    && let Some(name) = names.get(index)
                                {
                                    let _ = weak
                                        .update(cx, |this, cx| this.set("ConsoleFont", name, cx));
                                }
                            })
                            .detach();
                        }
                    },
                )),
            )
            .into_any_element()
    }

    pub(super) fn validate_apply(
        &self,
        changes: &BTreeMap<&'static str, String>,
        cx: &Context<Self>,
    ) -> Result<(), String> {
        if (changes.contains_key("AccentSource") || changes.contains_key("AccentColor"))
            && self.get("AccentSource", cx) == "custom"
            && custom_theme::hex_color(&self.get("AccentColor", cx)).is_none()
        {
            return Err("Enter a custom accent as a hex color such as #d74db4.".into());
        }
        if let Some(value) = changes.get("ConsoleFont")
            && !cx
                .text_system()
                .all_font_names()
                .iter()
                .any(|name| name == value.trim())
        {
            return Err("Enter the name of a font installed on this Mac.".into());
        }
        Ok(())
    }

    pub(super) fn language_selector(&self, cx: &Context<Self>) -> AnyElement {
        let locale = self.get("Language", cx);
        let name = macos::language_name(&locale);
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(div().font_weight(FontWeight::MEDIUM).child(name))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        super::editor::button(
                            "choose-language",
                            translate("Choose Language…"),
                            true,
                        )
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.launcher_action("choose-language", w, cx)
                        })),
                    )
                    .child(
                        super::editor::button(
                            "open-translations",
                            translate("Open Translations Folder"),
                            true,
                        )
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.launcher_action("open-translations", w, cx)
                        })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn launcher_action(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == "choose-language" {
            let options = std::iter::once(("en".to_owned(), "English".to_owned()))
                .chain(
                    language::catalogs(&self.launcher.data.join("translations"))
                        .into_keys()
                        .map(|code| {
                            let name = macos::language_name(&code);
                            (code, name)
                        }),
                )
                .collect::<Vec<_>>();
            let items = options
                .iter()
                .map(|(_, name)| (name.as_str(), true))
                .collect::<Vec<_>>();
            if let Some(result) = macos::show_context_menu(window, window.mouse_position(), &items)
            {
                cx.spawn(async move |weak, cx| {
                    if let Ok(index) = result.recv().await
                        && let Some((code, _)) = options.get(index)
                    {
                        let _ = weak.update(cx, |this, cx| this.set("Language", code, cx));
                    }
                })
                .detach();
            }
            return;
        }
        if id == "open-translations" {
            self.notice = open_folder(self.launcher.data.join("translations"))
                .err()
                .map(|error| error.to_string());
            cx.notify();
            return;
        }
        if id == "open-keybindings" {
            let home = self.owner.upgrade().map(|owner| owner.read(cx).home);
            if let Some(home) = home {
                cx.defer(move |cx| {
                    let _ = home.update(cx, |workspace, window, cx| {
                        window.activate_window();
                        workspace.open_keyboard_shortcuts(window, cx);
                    });
                });
            }
            return;
        }
        if id == "open-workspace" {
            self.open_launcher_folder(Ok(self.launcher.root.clone()), "workspace", cx);
        }
    }

    fn open_launcher_folder(
        &mut self,
        folder: std::io::Result<PathBuf>,
        label: &'static str,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { folder.and_then(open_folder) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.notice = result
                    .err()
                    .map(|error| format!("Couldn’t open the {label} folder: {error}"));
                cx.notify();
            });
        })
        .detach();
    }
}

fn open_folder(path: PathBuf) -> std::io::Result<()> {
    fs::create_dir_all(&path)?;
    let status = Command::new("/usr/bin/open").arg(path).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("Finder couldn’t open this folder."))
    }
}

pub(in crate::workspace) fn translate(source: &str) -> SharedString {
    language::translate(source)
}

pub(super) fn apply_appearance(launcher: &WorkspaceStore, cx: &mut App) {
    let defaults = launcher.read_preferences().unwrap_or_default();
    let root = launcher.data.join("themes");
    let preferences = theme_preferences(&defaults, &root);
    let appearance = match preferences["ColorScheme"].as_str() {
        "auto" => None,
        "light" => Some(WindowAppearance::Light),
        _ => Some(WindowAppearance::Dark),
    };
    let locale = setting(&defaults, "Language").unwrap_or_default();
    language::select(&launcher.data.join("translations"), &locale);
    crate::workspace::theme::set_console_font(
        setting(&defaults, "ConsoleFont"),
        setting(&defaults, "ConsoleFontSize").and_then(|size| size.parse().ok()),
    );
    cx.set_window_appearance(appearance);
    let accent = match setting(&defaults, "AccentSource").as_deref() {
        Some("system") => macos::system_accent(),
        Some("custom") => setting(&defaults, "AccentColor")
            .as_deref()
            .and_then(custom_theme::hex_color),
        _ => None,
    };
    crate::workspace::theme::install(
        schemes::resolve_mode(&preferences, &root, false, accent),
        schemes::resolve_mode(&preferences, &root, true, accent),
        preferences["InterfaceStyle"] == "glass",
        preferences["TintWithTheme"] != "false",
    );
    crate::workspace::theme::sync_appearance(appearance.unwrap_or_else(|| cx.window_appearance()));
    let icon_id = setting(&defaults, "IconTheme");
    let icon_sources = icon_id
        .as_deref()
        .and_then(|id| {
            custom_theme::icon_sources_with_fallbacks(&launcher.data.join("iconthemes"), id).ok()
        })
        .unwrap_or_default();
    crate::icons::set_icon_theme(icon_id.as_deref(), icon_sources);
    cx.refresh_windows();
}
