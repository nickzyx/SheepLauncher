use std::{collections::BTreeMap, path::Path};

use gpui::{Context, WindowAppearance};
use serde_json::{Value, json};

use super::{
    super::Edits,
    Preferences,
    custom_theme::{self, Definition},
};
use crate::{client::setting, macos, workspace::theme};

use theme::BuiltinPalette;

pub(super) struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub light: bool,
    pub(super) palette: BuiltinPalette,
}

include!("schemes/presets.rs");

pub(super) fn preset(id: &str) -> Option<&'static Preset> {
    DEFAULT_PRESETS.iter().chain(PRESETS).find(|p| p.id == id)
}

impl Preset {
    #[cfg(test)]
    pub(super) fn document(&self) -> Value {
        let palette = &self.palette;
        let colors = |palette: BTreeMap<String, u32>| {
            palette
                .into_iter()
                .map(|(key, rgb)| (key, format!("#{rgb:06X}")))
                .collect::<BTreeMap<_, _>>()
        };
        json!({
            "name": self.name,
            "colors": colors(palette.widget_palette()),
            "logColors": colors(palette.log_palette()),
            "launcher": theme::preset_document(palette),
        })
    }

    pub(super) fn sample(&self) -> theme::Resolved {
        self.resolve(self.light, true, None)
    }

    fn resolve(&self, light: bool, extended: bool, accent: Option<u32>) -> theme::Resolved {
        if extended {
            theme::resolve_builtin(&self.palette, light, accent)
        } else {
            theme::resolve_with_accent(&self.palette.widget_palette(), &Value::Null, light, accent)
        }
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
    let extended = values[extended_key(light)] == "true";
    if let Some(preset) = preset(id) {
        return preset.resolve(light, extended, accent);
    }
    resolve_definition(custom_theme::load(root, id).ok(), light, extended, accent)
}

fn resolve_definition(
    definition: Option<Definition>,
    light: bool,
    extended: bool,
    accent: Option<u32>,
) -> theme::Resolved {
    let (palette, mut logs, mut launcher) = definition
        .map(|d| (d.palette(), d.log_palette(), d.launcher))
        .unwrap_or_default();
    if extended {
        theme::fill_log_defaults(&mut logs, light);
    } else {
        logs.clear();
        if let Some(launcher) = launcher.as_object_mut() {
            launcher.remove("presetDefaults");
            // Compact mode keeps the core window colors. Component families
            // and console colors are enabled by the extended palette switch.
            if let Some(Value::Object(overrides)) = launcher.remove("mappedOverrides") {
                let window = launcher.entry("window").or_insert_with(|| json!({}));
                if let Some(window) = window.as_object_mut() {
                    for (key, value) in overrides {
                        if let Some(role) = key.strip_prefix("window.") {
                            window.insert(role.to_owned(), value);
                        }
                    }
                }
            }
        }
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
    use std::collections::BTreeSet;

    #[test]
    fn action_labels_stay_readable_across_interaction_states() {
        for preset in DEFAULT_PRESETS.iter().chain(PRESETS) {
            for accent in [None, Some(0xfff000), Some(0x121034)] {
                let sample = preset.resolve(preset.light, true, accent);
                for (label, fills) in [
                    (
                        "controls.primaryText",
                        &[
                            "window.accent",
                            "controls.primaryHover",
                            "controls.primaryPressed",
                        ][..],
                    ),
                    (
                        "commandPalette.danger",
                        &[
                            "controls.dangerButton",
                            "controls.dangerHover",
                            "controls.dangerPressed",
                        ][..],
                    ),
                    (
                        "commandPalette.selectedText",
                        &["commandPalette.selection"][..],
                    ),
                ] {
                    for fill in fills {
                        let ratio = theme::contrast(sample.color(label), sample.color(fill));
                        assert!(ratio >= 4.5, "{} {label} on {fill} at {ratio}", preset.id);
                    }
                }
            }
        }
    }

    #[test]
    fn rex_catalog_preserves_saved_ids_and_classifies_modes() {
        let mut ids = BTreeSet::new();
        for preset in DEFAULT_PRESETS.iter().chain(PRESETS) {
            assert!(ids.insert(preset.id), "duplicate {}", preset.id);
            let definition = serde_json::from_value(preset.document()).unwrap();
            assert_eq!(is_light(&definition), preset.light, "{}", preset.id);
            let sample = preset.sample();
            let copy = resolve_definition(Some(definition), preset.light, true, None);
            for role in theme::registered_colors() {
                let mapped = preset
                    .palette
                    .color(role, None)
                    .unwrap_or_else(|| panic!("{} has no mapping for {role}", preset.id));
                assert_eq!(sample.color(role), mapped, "{} {role}", preset.id);
                assert_eq!(sample.color(role), copy.color(role), "{} {role}", preset.id);
            }
            assert_eq!(
                sample.color("workspace.library"),
                sample.color("panes.background")
            );
            assert_eq!(
                sample.color("workspace.canvas"),
                sample.color("settings.background")
            );
            assert_ne!(
                sample.color("tabs.activeBackground"),
                sample.color("workspace.canvas")
            );
        }
        assert_eq!(ids.len(), 44);
        for id in [
            "bright",
            "dark",
            "builtin/alpine",
            "builtin/buttercream",
            "builtin/coastal",
            "builtin/glacier",
            "builtin/petal",
            "builtin/iris",
            "builtin/cobalt",
            "builtin/ember",
            "builtin/heliotrope",
            "builtin/ink",
            "builtin/juniper",
            "builtin/plum",
        ] {
            assert!(ids.contains(id), "missing saved theme {id}");
        }
    }

    #[test]
    fn merino_settings_and_workspace_use_separate_rex_surfaces() {
        let dark = preset("dark").unwrap();
        let resolved = dark.sample();
        let colors = [
            ("settings.background", "window.settingsBackground", 0x090d13),
            ("settings.card", "controls.card", 0x10141a),
            ("settings.sidebar", "sidebar.background", 0x0d1117),
            ("settings.sidebarBorder", "sidebar.border", 0x242d3b),
            ("settings.selectedNav", "sidebar.selection", 0x171c22),
            ("settings.navText", "sidebar.text", 0xe6edf3),
            ("settings.inactiveNavText", "sidebar.mutedText", 0xe6edf3),
            ("settings.search", "controls.search", 0x1e2329),
            ("settings.switchActive", "controls.switchActive", 0x3085fd),
            (
                "settings.activeSwitchKnob",
                "controls.activeSwitchKnob",
                0xe0edff,
            ),
            ("workspace.canvas", "window.background", 0x090d13),
            ("workspace.library", "sidebar.background", 0x0d1117),
            ("workspace.libraryBorder", "sidebar.border", 0x2a2e33),
            ("workspace.sidebar", "sidebar.background", 0x0d1117),
            ("workspace.sidebarBorder", "sidebar.border", 0x242d3b),
            ("workspace.tile", "window.surface", 0x171c22),
            ("preview.background", "window.background", 0x0d1117),
            ("preview.selection", "window.selection", 0xe6edf3),
            ("preview.selectedText", "window.text", 0x0d1117),
        ];
        let mut document = dark.document();
        let copy = resolve_definition(
            Some(serde_json::from_value(document.clone()).unwrap()),
            false,
            true,
            None,
        );
        let compact = dark.resolve(false, false, None);
        for (path, fallback, color) in colors {
            assert_eq!(
                resolved.preset_color(path, fallback),
                gpui::rgb(color),
                "{path}"
            );
            assert_eq!(
                copy.preset_color(path, fallback),
                gpui::rgb(color),
                "{path}"
            );
            assert_eq!(
                compact.preset_color(path, fallback),
                compact.color(fallback),
                "{path}"
            );
        }
        assert_eq!(resolved.color("tabs.activeBackground"), gpui::rgb(0x2d3034));
        assert_eq!(resolved.color("tabs.activeBorder"), gpui::rgb(0x3a3d41));
        assert_eq!(resolved.ansi().unwrap()[0], gpui::rgb(0x484f58));
        assert_eq!(resolved.ansi().unwrap()[7], gpui::rgb(0xb1bac4));

        let light = preset("bright").unwrap().sample();
        assert_eq!(light.color("preview.background"), gpui::rgb(0xffffff));
        assert_eq!(light.color("preview.selection"), gpui::rgb(0x1f2328));
        assert_eq!(light.color("preview.selectedText"), gpui::rgb(0xffffff));

        document["launcher"]["sidebar"] = json!({"background": "#582D63", "border": "#102030"});
        let custom = resolve_definition(
            Some(serde_json::from_value(document).unwrap()),
            false,
            true,
            None,
        );
        assert_eq!(custom.color("settings.sidebar"), gpui::rgb(0x582d63));
        assert_eq!(custom.color("workspace.library"), gpui::rgb(0x582d63));
        assert_eq!(custom.color("workspace.sidebarBorder"), gpui::rgb(0x102030));
    }

    #[test]
    fn active_tabs_use_rex_surfaces_in_each_mode() {
        for (id, background, active, border, text) in [
            ("builtin/heliotrope", 0x100c1a, 0x363046, 0x433d53, 0xdcd2ee),
            (
                "builtin/abyssal-trench",
                0x030c16,
                0x1e3042,
                0x2b3d4f,
                0xb8cdd9,
            ),
            (
                "builtin/buttercream",
                0xf5edd8,
                0xfdf8e9,
                0xfffff2,
                0x4d3f33,
            ),
        ] {
            let preset = preset(id).unwrap();
            let config = format!("{}={id}\n", mode_key(preset.light));
            let path = Path::new(".");
            let prefs = theme_preferences(&config, path);
            let applied = resolve_mode(&prefs, path, preset.light, None);
            let sample = preset.sample();
            assert_eq!(applied.color("window.background"), gpui::rgb(background));
            assert_eq!(applied.color("tabs.activeBackground"), gpui::rgb(active));
            assert_eq!(applied.color("tabs.activeBorder"), gpui::rgb(border));
            assert_eq!(applied.color("tabs.activeText"), gpui::rgb(text));
            assert_eq!(sample.color("tabs.activeBackground"), gpui::rgb(active));
        }
    }

    #[test]
    fn extended_switch_and_accent_keep_independent_settings() {
        let preset = preset("builtin/abyssal-trench").unwrap();
        let accent = 0xf0f010;
        let extended = preset.resolve(false, true, Some(accent));
        assert_eq!(extended.color("window.accent"), gpui::rgb(accent));
        assert_eq!(extended.color("controls.primaryText"), gpui::rgb(0));
        assert_eq!(extended.color("tabs.activeBackground"), gpui::rgb(0x1e3042));
        let compact = preset.resolve(false, false, Some(accent));
        assert_ne!(compact.color("tabs.activeBackground"), gpui::rgb(0x1e3042));
        assert_ne!(compact.color("tabs.activeBorder"), gpui::rgba(0));
        assert!(compact.ansi().is_none());
    }

    #[test]
    fn compact_mode_retains_v2_window_colors_and_gates_component_overrides() {
        let mut doc = super::super::theme_v2::new_document("Example", false);
        doc["semantic"] = json!({"background.canvas":"#102030"});
        doc["overrides"] = json!({"window.text":"#FFFABC","tabs.activeBackground":"#456789"});
        let data = super::super::theme_v2::expand(&doc).unwrap();
        let def = serde_json::from_value(data).unwrap();
        let t = resolve_definition(Some(def), false, false, None);
        assert_eq!(t.color("window.background"), gpui::rgb(0x102030));
        assert_eq!(t.color("window.text"), gpui::rgb(0xfffabc));
        assert_ne!(t.color("tabs.activeBackground"), gpui::rgb(0x456789));
        assert!(t.ansi().is_none());
    }

    #[test]
    fn compact_and_copied_themes_pair_labels_with_resolved_fills() {
        for preset in &DEFAULT_PRESETS {
            let compact = preset.resolve(preset.light, false, Some(0x808080));
            let mut doc = preset.document();
            doc["launcher"]["window"] = json!({"accent": "#808080"});
            let resolve = |doc: &Value| {
                resolve_definition(
                    Some(serde_json::from_value(doc.clone()).unwrap()),
                    preset.light,
                    true,
                    None,
                )
            };
            for sample in [compact, resolve(&doc)] {
                for (ink, fill) in [
                    ("controls.primaryText", "window.accent"),
                    ("controls.primaryText", "controls.primaryHover"),
                    ("controls.primaryText", "controls.primaryPressed"),
                    ("sidebar.launchText", "window.accent"),
                    ("commandPalette.selectedText", "commandPalette.selection"),
                    ("settings.activeSwitchKnob", "settings.switchActive"),
                ] {
                    assert!(
                        theme::contrast(sample.color(ink), sample.color(fill)) >= 4.5,
                        "{ink} on {fill}"
                    );
                }
            }
            doc["launcher"]["commandPalette"] = json!({"selectedText":"#13579B"});
            assert_eq!(
                resolve(&doc).color("commandPalette.selectedText"),
                gpui::rgb(0x13579b)
            );
        }
    }

    #[test]
    fn copied_preset_preserves_defaults_and_accepts_custom_overrides() {
        let preset = preset("builtin/abyssal-trench").unwrap();
        let mut original = preset.document();
        let theme_from_copy = |document: &Value, extended, accent| {
            resolve_definition(
                Some(serde_json::from_value(document.clone()).unwrap()),
                false,
                extended,
                accent,
            )
        };
        let base = preset.resolve(false, true, None);
        let copy = theme_from_copy(&original, true, None);
        for path in [
            "window.background",
            "sidebar.selection",
            "panes.background",
            "tabs.activeBackground",
            "commandPalette.selection",
            "controls.logBackground",
        ] {
            assert_eq!(copy.color(path), base.color(path), "{path}");
        }
        assert_eq!(copy.ansi(), base.ansi());
        for path in [
            "tabs.activeBackground",
            "sidebar.selection",
            "controls.logSelection",
        ] {
            assert_ne!(
                theme_from_copy(&original, false, None).color(path),
                base.color(path),
                "{path}"
            );
        }
        let accent = 0xf0f010;
        assert_eq!(
            theme_from_copy(&original, true, Some(accent)).color("window.accent"),
            gpui::rgb(accent)
        );

        original["colors"]["Window"] = json!("#D34237");
        original["colors"]["WindowText"] = json!("#F1DBDF");
        original["colors"]["Highlight"] = json!("#4ABC42");
        original["colors"]["Link"] = json!("#296FBC");
        let widget_edits = theme_from_copy(&original, true, None);
        assert_eq!(widget_edits.color("window.background"), gpui::rgb(0xd34237));
        assert_eq!(widget_edits.color("tabs.activeText"), gpui::rgb(0xf1dbdf));
        assert_eq!(
            widget_edits.color("panes.activeBorder"),
            gpui::rgb(0x4abc42)
        );
        assert_eq!(widget_edits.color("controls.link"), gpui::rgb(0x296fbc));

        original["launcher"]["window"] = json!({"text": "#C0FFEE"});
        original["launcher"]["tabs"] = json!({"activeBackground": "#582D63"});
        let customized = theme_from_copy(&original, true, None);
        assert_eq!(customized.color("tabs.activeText"), gpui::rgb(0xc0ffee));
        assert_eq!(
            customized.color("tabs.activeBackground"),
            gpui::rgb(0x582d63)
        );
    }
}
