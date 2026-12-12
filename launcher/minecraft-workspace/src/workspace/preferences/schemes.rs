// SPDX-License-Identifier: GPL-3.0-only
use std::{collections::BTreeMap, path::Path};

use gpui::{Context, WindowAppearance};
use serde_json::{Value, json};

use super::{
    super::Edits,
    Preferences,
    custom_theme::{self, Definition},
};
use crate::{client::setting, macos, workspace::theme};

pub(super) struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub light: bool,
    // Window, card, control, text and accent.
    colors: [u32; 5],
}

// Built-in IDs contain a slash so they cannot collide with an imported folder.
#[rustfmt::skip]
pub(super) const PRESETS: &[Preset] = &[
    Preset { id: "builtin/alpine", name: "Alpine Milk", light: true, colors: [0xf5f7fb, 0xffffff, 0xe6eef8, 0x303844, 0x216ac0] },
    Preset { id: "builtin/buttercream", name: "Buttercream Diner", light: true, colors: [0xfff3d8, 0xfffbef, 0xf5e4bc, 0x514035, 0xb84220] },
    Preset { id: "builtin/coastal", name: "Coastal Linen", light: true, colors: [0xf9f4e9, 0xfffcf7, 0xe5ebea, 0x39455a, 0x00768e] },
    Preset { id: "builtin/glacier", name: "Glacier Mint", light: true, colors: [0xedf8f3, 0xfbfffc, 0xdbeee6, 0x29443d, 0x008365] },
    Preset { id: "builtin/petal", name: "Petal Paper", light: true, colors: [0xfff3f6, 0xfffafa, 0xf5e1e6, 0x463240, 0xac406c] },
    Preset { id: "builtin/iris", name: "Iris Mist", light: true, colors: [0xf4f0ff, 0xfcfaff, 0xe7e0f8, 0x3f3655, 0x6449b4] },
    Preset { id: "builtin/cobalt", name: "Cobalt Foundry", light: false, colors: [0x10161c, 0x19232c, 0x25323f, 0xbfcddb, 0x49acff] },
    Preset { id: "builtin/ember", name: "Ember Hollow", light: false, colors: [0x1c1613, 0x271e1a, 0x372820, 0xe2cfc1, 0xff9249] },
    Preset { id: "builtin/heliotrope", name: "Heliotrope Haze", light: false, colors: [0x100c1a, 0x1a1524, 0x2a2338, 0xe3d8ef, 0xff55d4] },
    Preset { id: "builtin/ink", name: "Ink Meridian", light: false, colors: [0x121622, 0x1a2031, 0x242e45, 0xcdd9f4, 0x82aaff] },
    Preset { id: "builtin/juniper", name: "Juniper Smoke", light: false, colors: [0x141914, 0x1d241e, 0x27342b, 0xd1ded2, 0x94cfa5] },
    Preset { id: "builtin/plum", name: "Plum Dusk", light: false, colors: [0x1b1320, 0x291c2d, 0x3b2941, 0xe1cfe6, 0xd498ee] },
];

pub(super) fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

impl Preset {
    pub(super) fn document(&self) -> Value {
        let [bg, surface, button, text, accent] = self.colors.map(|v| format!("#{v:06X}"));
        let on_accent = if self.light { "#ffffff" } else { &bg };
        json!({
            "name": self.name,
            "colors": {
                "Window": bg, "WindowText": text, "Base": surface, "AlternateBase": surface,
                "Text": text, "Button": button, "ButtonText": text, "Highlight": accent,
                "HighlightedText": on_accent, "Link": accent,
                "ToolTipBase": button, "ToolTipText": text,
            }
        })
    }

    pub(super) fn definition(&self) -> Definition {
        serde_json::from_value(self.document()).expect("built-in color theme")
    }
}

pub(super) fn light_theme(id: &str, root: &Path) -> bool {
    match id {
        "bright" => true,
        "dark" => false,
        "system" => macos::system_light(),
        _ => preset(id)
            .map(|p| p.light)
            .unwrap_or_else(|| custom_theme::load(root, id).is_ok_and(|d| is_light(&d))),
    }
}

pub(super) fn is_light(d: &Definition) -> bool {
    theme::appearance(&d.palette(), &d.launcher) == WindowAppearance::Light
}

pub(super) fn mode_key(light: bool) -> &'static str {
    if light { "LightTheme" } else { "DarkTheme" }
}
pub(super) fn default_id(light: bool) -> &'static str {
    if light { "bright" } else { "dark" }
}
pub(super) fn extended_key(light: bool) -> &'static str {
    if light {
        "LightExtendedPalette"
    } else {
        "DarkExtendedPalette"
    }
}

pub(in crate::workspace::preferences) fn theme_preferences(config: &str, root: &Path) -> Edits {
    let previous = setting(config, "Theme").unwrap_or_else(|| "dark".into());
    let light = light_theme(&previous, root);
    let scheme = match setting(config, "ColorScheme").as_deref() {
        Some("auto") => "auto",
        Some("light") => "light",
        Some("dark") => "dark",
        _ if previous == "system" => "auto",
        _ if light => "light",
        _ => "dark",
    };
    let mut values = BTreeMap::from([
        ("ColorScheme", scheme.to_owned()),
        (
            "InterfaceStyle",
            setting(config, "InterfaceStyle")
                .filter(|s| s == "glass")
                .unwrap_or_else(|| "classic".into()),
        ),
        (
            "TintWithTheme",
            setting(config, "TintWithTheme").unwrap_or_else(|| "true".into()),
        ),
    ]);
    for mode in [false, true] {
        let key = mode_key(mode);
        let id = setting(config, key).unwrap_or_else(|| {
            if mode == light && previous != "system" {
                previous.clone()
            } else {
                default_id(mode).into()
            }
        });
        values.insert(key, id);
        let extended = extended_key(mode);
        values.insert(
            extended,
            setting(config, extended).unwrap_or_else(|| "true".into()),
        );
    }
    values.insert("Theme", previous);
    values
}

pub(super) fn resolve_mode(
    values: &Edits,
    root: &Path,
    light: bool,
    accent: Option<u32>,
) -> theme::Resolved {
    let id = &values[mode_key(light)];
    let definition = preset(id)
        .map(Preset::definition)
        .or_else(|| custom_theme::load(root, id).ok());
    let (palette, mut logs, mut launcher) = definition
        .map(|d| (d.palette(), d.log_palette(), d.launcher))
        .unwrap_or_default();
    if values[extended_key(light)] == "true" {
        // Carry the scheme through to severity colors unless a theme defines its own.
        let [error, success, warning] = if light {
            [0xb23742, 0x25774b, 0x916000]
        } else {
            [0xff848e, 0x94daac, 0xf4c17b]
        };
        for (key, rgb) in [("Error", error), ("Warning", warning), ("Fatal", error)] {
            logs.entry(key.to_owned()).or_insert(rgb);
        }
        if preset(id).is_some() {
            launcher = json!({"window": {
                "danger":format!("#{error:06x}"), "success":format!("#{success:06x}"), "warning":format!("#{warning:06x}")
            }});
        }
    } else {
        logs.clear();
        // Keep the interface geometry, fonts and base colors. Use standard
        // component colors in place of the theme's extended overrides.
        for group in ["sidebar", "panes", "tabs", "commandPalette"] {
            if let Some(group) = launcher.get_mut(group).and_then(Value::as_object_mut) {
                group.retain(|_, value| !value.is_string());
            }
        }
    }
    theme::resolve_with_accent(&palette, &launcher, light, accent).with_log_palette(logs)
}

impl Preferences {
    pub(super) fn color_scheme(&self, cx: &Context<Self>) -> String {
        self.get("ColorScheme", cx)
    }

    pub(super) fn light_mode(&self, cx: &Context<Self>) -> bool {
        match self.color_scheme(cx).as_str() {
            "light" => true,
            "auto" => macos::system_light(),
            _ => false,
        }
    }

    pub(super) fn active_theme(&self, cx: &Context<Self>) -> String {
        self.get(mode_key(self.light_mode(cx)), cx)
    }

    pub(super) fn choose_scheme(&mut self, scheme: &str, cx: &mut Context<Self>) {
        self.update_value("ColorScheme", scheme, cx);
        let selected = if scheme == "auto" {
            "system".to_owned()
        } else {
            self.active_theme(cx)
        };
        self.update_value("Theme", &selected, cx);
        self.notice = None;
        self.autosave(cx);
    }

    pub(in crate::workspace::preferences) fn choose_theme(
        &mut self,
        light: bool,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        // An edited custom theme can move between light and dark.
        if self.get(mode_key(!light), cx) == id {
            self.update_value(mode_key(!light), default_id(!light), cx);
        }
        self.update_value(mode_key(light), id, cx);
        let mode = if self.color_scheme(cx) == "auto" {
            "auto"
        } else if light {
            "light"
        } else {
            "dark"
        };
        self.choose_scheme(mode, cx);
    }

    pub(in crate::workspace::preferences) fn use_color_theme(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        self.choose_theme(light_theme(id, &self.launcher.data.join("themes")), id, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn legacy_theme_is_kept_in_the_matching_mode() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("snow")).unwrap();
        fs::write(
            root.join("snow/theme.json"),
            r##"{"colors":{"Window":"#fffcfa"}}"##,
        )
        .unwrap();
        let prefs = theme_preferences("Theme=snow\n", root);
        assert_eq!(prefs["ColorScheme"], "light");
        assert_eq!(prefs["LightTheme"], "snow");
        assert_eq!(prefs["DarkTheme"], "dark");
        assert_eq!(prefs["InterfaceStyle"], "classic");
        let bright = resolve_mode(&prefs, root, true, None);
        assert_eq!(bright.color("window.background"), gpui::rgb(0xfffcfa));
    }

    #[test]
    fn automatic_mode_keeps_both_palettes_and_their_log_colors() {
        let temp = tempfile::tempdir().unwrap();
        let config = "Theme=system\nLightTheme=builtin/alpine\nDarkTheme=builtin/cobalt\nLightExtendedPalette=false\nDarkExtendedPalette=true";
        let prefs = theme_preferences(config, temp.path());
        assert_eq!(prefs["ColorScheme"], "auto");
        let mode = |light| resolve_mode(&prefs, temp.path(), light, None);
        theme::install(mode(false), mode(true), false, true);
        for (appearance, expected, logs) in [
            (WindowAppearance::Light, 0xf5f7fb, false),
            (WindowAppearance::Dark, 0x10161c, true),
            (WindowAppearance::Light, 0xf5f7fb, false),
        ] {
            theme::sync_appearance(appearance);
            assert_eq!(theme::color("window.background"), gpui::rgb(expected));
            assert_eq!(theme::log_colors("[ERROR] test").0.is_some(), logs);
        }
    }

    #[test]
    fn duplicating_a_preset_preserves_its_colors_in_an_editable_copy() {
        let root = tempfile::tempdir().unwrap();
        let original = preset("builtin/heliotrope").unwrap();
        let copy = custom_theme::duplicate(root.path(), original.id, false).unwrap();
        assert_ne!(copy, original.id);
        let saved = custom_theme::load(root.path(), &copy).unwrap();
        assert_eq!(saved.palette(), original.definition().palette());
        assert!(!is_light(&saved));
    }

    #[test]
    fn presets_have_distinct_ids_and_correct_preview_modes() {
        let mut ids = std::collections::BTreeSet::new();
        for preset in PRESETS {
            assert!(ids.insert(preset.id));
            assert_eq!(
                is_light(&preset.definition()),
                preset.light,
                "{}",
                preset.id
            );
        }
    }
}
