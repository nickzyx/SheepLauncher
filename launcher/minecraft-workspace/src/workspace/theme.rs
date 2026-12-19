pub(super) mod glass;
mod palette;
mod registry;
pub(super) use palette::{BuiltinPalette, button_state, contrasting_text, readable_text};
use registry::{DefaultValue, Shade};
pub(super) use registry::{FIELDS, Field, Kind};
pub(super) fn contrast(ink: Rgba, fill: Rgba) -> f32 {
    palette::contrast(u32::from(ink) >> 8, u32::from(fill) >> 8)
}

use gpui::{
    App, Div, Rgba, SharedString, Window, WindowAppearance, WindowBackgroundAppearance, canvas,
    div, fill, prelude::*, px,
};
use serde_json::Value;
use std::{cell::RefCell, collections::BTreeMap};

pub(super) const DEFAULT_ACCENT_COLOR: &str = "#d74db4";

fn fill_log_defaults(logs: &mut Palette, light: bool) {
    let [error, warning] = if light {
        [0xb23742, 0x916000]
    } else {
        [0xff848e, 0xf4c17b]
    };
    let launcher_foreground = if light { 0x800080 } else { 0xf77af7 };
    for (key, rgb) in [
        ("Launcher", launcher_foreground),
        ("Error", error),
        ("Warning", warning),
        ("Fatal", error),
    ] {
        logs.entry(key.to_owned()).or_insert(rgb);
    }
}

pub(super) const DISABLED_OPACITY: f32 = 0.52;

pub(super) fn dim_inactive_chrome<E: Styled + ParentElement>(
    section: E,
    window: &Window,
    background: Rgba,
    radius: f32,
) -> E {
    dim_chrome(section, !window.is_window_active(), background, radius)
}

pub(super) fn dim_chrome<E: Styled + ParentElement>(
    section: E,
    dim: bool,
    background: Rgba,
    radius: f32,
) -> E {
    if !dim {
        return section;
    }
    let tint = background.alpha(0.36);
    section.relative().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.paint_quad(fill(bounds, tint).corner_radii(px(radius)));
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}

#[derive(Clone, Copy)]
pub(super) enum ButtonStyle {
    Control,
    Primary,
    Danger,
}

impl ButtonStyle {
    pub(super) fn interactive(self, button: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
        let (hover, pressed) = match self {
            Self::Control => ("controls.buttonHover", "window.selection"),
            Self::Primary => ("controls.primaryHover", "controls.primaryPressed"),
            Self::Danger => ("controls.dangerHover", "controls.dangerPressed"),
        };
        let (hover, pressed) = (color(hover), color(pressed));
        button
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
    }
}

type Palette = BTreeMap<String, u32>;

thread_local! {
    static CURRENT: RefCell<Current> = RefCell::new(Current::default());
    static CONSOLE_FONT: RefCell<Option<(SharedString, f32)>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Current {
    modes: [Option<Resolved>; 2],
    light: bool,
    glass: Option<glass::Glass>,
    neutral: bool,
    preview: Option<Resolved>,
}

#[derive(Default, PartialEq)]
pub(crate) struct Resolved {
    palette: Palette,
    ansi: Option<[u32; 8]>,
    logs: Option<Palette>,
    light: bool,
    accent: Option<u32>,
    colors: BTreeMap<&'static str, Rgba>,
    preset_colors: BTreeMap<&'static str, Rgba>,
    overrides: BTreeMap<&'static str, Rgba>,
    numbers: BTreeMap<&'static str, f32>,
    toggles: BTreeMap<&'static str, bool>,
    font: Option<SharedString>,
}

pub(super) fn parse_color(value: &str) -> Option<Rgba> {
    let hex = value.trim().strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        3 => Some(gpui::rgb(
            ((n & 0xf00) << 8 | (n & 0xf0) << 4 | (n & 0xf)) * 17,
        )),
        6 => Some(gpui::rgb(n)),
        8 => Some(gpui::rgba(n)),
        _ => None,
    }
}

pub(super) fn resolve(palette: &Palette, launcher: &Value, light: bool) -> Resolved {
    resolve_with_accent(palette, launcher, light, None)
}

pub(super) fn resolve_with_accent(
    palette: &Palette,
    launcher: &Value,
    light: bool,
    accent: Option<u32>,
) -> Resolved {
    resolve_palette(palette, launcher, light, accent, None)
}

pub(super) fn resolve_builtin(
    palette: &BuiltinPalette,
    light: bool,
    accent: Option<u32>,
) -> Resolved {
    resolve_palette(
        &palette.widget_palette(),
        &Value::Null,
        light,
        accent,
        Some(palette),
    )
    .with_log_palette(palette.log_palette())
}

pub(super) fn registered_colors() -> impl Iterator<Item = &'static str> {
    FIELDS
        .iter()
        .filter_map(|field| matches!(field.default, DefaultValue::Color(..)).then_some(field.path))
        .chain(registry::SHADES.iter().map(|(key, _, _)| *key))
}

pub(super) fn preset_document(palette: &BuiltinPalette) -> Value {
    let mut defaults = serde_json::Map::new();
    for path in FIELDS
        .iter()
        .map(|field| field.path)
        .chain(registry::SHADES.iter().map(|(key, _, _)| *key))
    {
        if let Some(color) = palette.color(path, None) {
            defaults.insert(path.to_owned(), color_value(color));
        }
    }
    serde_json::json!({
        "version": 1,
        "presetDefaults": defaults,
        "presetWidgets": palette.widget_palette(),
        "presetAnsi": palette.ansi.map(|rgb| format!("#{rgb:06X}")),
    })
}

fn resolve_palette(
    palette: &Palette,
    launcher: &Value,
    light: bool,
    accent: Option<u32>,
    builtin: Option<&BuiltinPalette>,
) -> Resolved {
    let supported = launcher
        .get("version")
        .is_none_or(|v| v.as_u64() == Some(1));
    let stored = supported.then(|| launcher.get("presetDefaults")).flatten();
    let stored_color = |path: &str| stored?.get(path)?.as_str().and_then(parse_color);
    let stored_accent = accent.and_then(|rgb| {
        let canvas = u32::from(stored_color("window.background")?) >> 8;
        Some((rgb, canvas))
    });
    let ansi = builtin.map(|palette| palette.ansi).or_else(|| {
        stored?;
        let colors = launcher.get("presetAnsi")?.as_array()?;
        let mut ansi = [0; 8];
        let target = match colors.len() {
            8 => &mut ansi[..],
            6 => {
                ansi[0] = u32::from(stored_color("window.text")?) >> 8;
                ansi[7] = u32::from(stored_color("window.control")?) >> 8;
                &mut ansi[1..7]
            }
            _ => return None,
        };
        for (dst, src) in target.iter_mut().zip(colors) {
            *dst = u32::from(parse_color(src.as_str()?)?) >> 8;
        }
        Some(ansi)
    });
    let widget_defaults = launcher.get("presetWidgets");
    let changed = |role: &str| {
        widget_defaults
            .and_then(|values| values.get(role))
            .and_then(Value::as_u64)
            .map(|value| value as u32)
            != palette.get(role).copied()
    };
    let mut result = Resolved {
        palette: palette.clone(),
        ansi,
        light,
        accent,
        ..Default::default()
    };
    result.preset_colors = FIELDS
        .iter()
        .filter_map(|field| match field.default {
            DefaultValue::Color(shade, _) => Some((field.path, shade)),
            _ => None,
        })
        .chain(registry::SHADES.iter().map(|&(key, _, shade)| (key, shade)))
        .filter_map(|(path, shade)| {
            let color = builtin
                .and_then(|palette| palette.color(path, accent))
                .or_else(|| {
                    let color = stored_color(path)?;
                    if launcher
                        .get("mappedOverrides")
                        .and_then(|map| map.get(path))
                        .is_some()
                    {
                        return Some(color);
                    }
                    if widget_defaults.is_some() && widget_changed(shade, changed) {
                        return Some(result.fallback(shade));
                    }
                    stored_accent
                        .and_then(|(rgb, canvas)| palette::accent_color(path, rgb, canvas))
                        .or(Some(color))
                })?;
            Some((path, color))
        })
        .collect();
    for field in FIELDS {
        let (group, key) = field.path.split_once('.').expect("registered theme key");
        let input = supported.then(|| launcher.get(group)?.get(key)).flatten();
        match field.default {
            DefaultValue::Color(shade, parent) => {
                let explicit = input
                    .and_then(Value::as_str)
                    .and_then(parse_color)
                    .or_else(|| result.overrides.get(parent).copied());
                let color = if let Some(color) = explicit {
                    result.overrides.insert(field.path, color);
                    color
                } else {
                    if let Some(&color) = result.preset_colors.get(field.path) {
                        result.colors.insert(field.path, color);
                        continue;
                    }
                    let base = result.fallback(shade);
                    if field.path == "tabs.inactiveText" {
                        base.blend(gpui::rgba(0x0000001a))
                    } else {
                        base
                    }
                };
                result.colors.insert(field.path, color);
            }
            DefaultValue::Number(default) => {
                let Kind::Number { min, max } = field.kind else {
                    unreachable!()
                };
                let number = input
                    .and_then(Value::as_f64)
                    .map(|n| n as f32)
                    .filter(|n| (min..=max).contains(n))
                    .unwrap_or(default);
                result.numbers.insert(field.path, number);
            }
            DefaultValue::Toggle(default) => {
                result.toggles.insert(
                    field.path,
                    input.and_then(Value::as_bool).unwrap_or(default),
                );
            }
            DefaultValue::Font => {
                result.font = input
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
                    .map(|s| SharedString::from(s.to_owned()));
            }
        }
    }
    for &(key, parent, shade) in registry::SHADES {
        let color = result
            .overrides
            .get(parent)
            .copied()
            .or_else(|| result.preset_colors.get(key).copied())
            .unwrap_or_else(|| result.fallback(shade));
        result.colors.insert(key, color);
    }
    if stored.is_some()
        && let Some(map) = launcher.get("mappedOverrides").and_then(Value::as_object)
    {
        for (&key, &value) in &result.preset_colors {
            if map.contains_key(key) {
                result.overrides.insert(key, value);
            }
        }
        return result;
    }
    let custom_accent =
        result.is_overridden("window.accent") || (widget_defaults.is_some() && changed("Link"));
    if custom_accent || !result.preset_colors.contains_key("window.accent") {
        let fill = u32::from(result.color("window.accent")) >> 8;
        let canvas = u32::from(result.color("window.background")) >> 8;
        for role in [
            "controls.primaryHover",
            "controls.primaryPressed",
            "controls.primaryText",
            "sidebar.launchText",
        ] {
            if result.is_overridden(role) {
                continue;
            }
            if matches!(role, "controls.primaryText" | "sidebar.launchText")
                && !custom_accent
                && accent.is_none()
                && palette.contains_key("HighlightedText")
            {
                continue;
            }
            if let Some(value) = palette::accent_color(role, fill, canvas) {
                result.colors.insert(role, value);
            }
        }
    }
    for (fill, label) in [
        ("commandPalette.selection", "commandPalette.selectedText"),
        ("controls.switchActive", "controls.activeSwitchKnob"),
        ("settings.switchActive", "settings.activeSwitchKnob"),
    ] {
        let overridden = result.is_overridden(fill)
            || (fill != "commandPalette.selection" && result.is_overridden("window.accent"));
        if !result.is_overridden(label)
            && (overridden || (accent.is_some() && !result.preset_colors.contains_key(fill)))
        {
            let background = u32::from(result.color(fill)) >> 8;
            result
                .colors
                .insert(label, gpui::rgb(palette::contrasting_text(background)));
        }
    }
    result
}

impl Resolved {
    pub(super) fn ansi(&self) -> Option<[Rgba; 8]> {
        self.ansi.map(|colors| colors.map(gpui::rgb))
    }

    pub(super) fn preset_color(&self, path: &str, fallback: &str) -> Rgba {
        self.color(if self.preset_colors.contains_key(path) {
            path
        } else {
            fallback
        })
    }

    pub(super) fn is_overridden(&self, path: &str) -> bool {
        self.overrides.contains_key(path)
    }

    pub(super) fn color(&self, path: &str) -> Rgba {
        let mut color = self.colors[path];
        if matches!(
            path,
            "window.background"
                | "window.settingsBackground"
                | "settings.background"
                | "workspace.canvas"
                | "panes.background"
        ) {
            color.a *= self.number("window.opacity");
        }
        color
    }

    pub(super) fn number(&self, path: &str) -> f32 {
        self.numbers[path]
    }

    pub(super) fn value(&self, path: &str) -> Value {
        if let Some(&color) = self.colors.get(path) {
            return color_value(color);
        }
        if let Some(&number) = self.numbers.get(path) {
            return Value::from(number);
        }
        if let Some(&enabled) = self.toggles.get(path) {
            return Value::Bool(enabled);
        }
        debug_assert_eq!(path, "typography.fontFamily");
        Value::String(self.font.as_deref().unwrap_or_default().to_owned())
    }

    pub(super) fn with_log_palette(mut self, mut colors: Palette) -> Self {
        fill_log_defaults(&mut colors, self.light);
        self.logs = Some(colors);
        self
    }

    fn fallback(&self, shade: Shade) -> Rgba {
        use Shade::*;
        let palette = |role: &str| self.palette.get(role).copied();
        let bg = palette("Window");
        let surface = palette("Base").or(bg);
        let fg = palette("WindowText").or_else(|| palette("Text"));
        let highlight = self.accent.or_else(|| palette("Highlight"));
        let default = |dark, bright| if self.light { bright } else { dark };
        let picked = match shade {
            Background(d, l) => bg.unwrap_or_else(|| default(d, l)),
            Surface(d, l) => palette("Base").unwrap_or_else(|| default(d, l)),
            Alternate(d, l) => palette("AlternateBase")
                .or(bg)
                .unwrap_or_else(|| default(d, l)),
            Button(d, l) => palette("Button")
                .or_else(|| palette("Base"))
                .unwrap_or_else(|| default(d, l)),
            Text(d, l) => fg.unwrap_or_else(|| default(d, l)),
            Border(d, l) => bg
                .zip(fg)
                .map_or_else(|| default(d, l), |(bg, fg)| mix(bg, fg, 1, 5)),
            Muted(d, l) => bg
                .zip(fg)
                .map_or_else(|| default(d, l), |(bg, fg)| mix(bg, fg, 7, 10)),
            Selection(d, l) | Hover(d, l) => match (shade, self.accent) {
                (Selection(..), Some(accent)) => mix(
                    surface.unwrap_or_else(|| default(0x15131d, 0xffffff)),
                    accent,
                    1,
                    3,
                ),
                _ => surface
                    .zip(highlight)
                    .map_or_else(|| default(d, l), |(base, accent)| mix(base, accent, 1, 4)),
            },
            Focus(d, l) | Highlight(d, l) => highlight.unwrap_or_else(|| default(d, l)),
            OnHighlight(d, l) => self
                .accent
                .map(palette::contrasting_text)
                .or_else(|| palette("HighlightedText"))
                .unwrap_or_else(|| default(d, l)),
            Link(d, l) => self
                .accent
                .map(|accent| mix(accent, default(0xffffff, 0), 1, 3))
                .or_else(|| palette("Link"))
                .or(highlight)
                .unwrap_or_else(|| default(d, l)),
            Alert(d, l) => palette("BrightText").unwrap_or_else(|| default(d, l)),
            Fixed(d, l) => default(d, l),
            Backdrop(rgba) => return gpui::rgba(rgba),
        };
        gpui::rgb(picked)
    }
}

fn widget_changed(shade: Shade, changed: impl Fn(&str) -> bool) -> bool {
    use Shade::*;
    match shade {
        Background(..) => changed("Window"),
        Surface(..) => changed("Base"),
        Alternate(..) => changed("AlternateBase"),
        Button(..) => changed("Button"),
        Text(..) | Muted(..) => changed("WindowText"),
        Selection(..) | Hover(..) | Focus(..) | Highlight(..) => changed("Highlight"),
        OnHighlight(..) => changed("HighlightedText"),
        Link(..) => changed("Link"),
        Alert(..) => changed("BrightText"),
        Border(..) | Fixed(..) | Backdrop(..) => false,
    }
}

fn color_value(color: Rgba) -> Value {
    let rgba = u32::from(color);
    Value::String(if rgba & 0xff == 255 {
        format!("#{:06X}", rgba >> 8)
    } else {
        format!("#{rgba:08X}")
    })
}

fn current<T>(f: impl FnOnce(&Resolved) -> T) -> T {
    CURRENT.with_borrow_mut(|state| {
        if let Some(preview) = &state.preview {
            return f(preview);
        }
        let light = state.light;
        let resolved = state.modes[light as usize]
            .get_or_insert_with(|| resolve(&Palette::new(), &Value::Null, light));
        f(resolved)
    })
}

pub(crate) fn light_mode() -> bool {
    current(|theme| theme.light)
}

pub(super) fn preview(theme: Option<Resolved>, cx: &mut App) {
    let changed = CURRENT.with_borrow_mut(|state| {
        if state.preview == theme {
            return false;
        }
        state.preview = theme;
        true
    });
    if changed {
        cx.refresh_windows();
    }
}

pub(super) fn override_color(path: &str) -> Option<Rgba> {
    current(|t| {
        t.overrides
            .get(path)
            .or_else(|| t.preset_colors.get(path))
            .copied()
    })
}

pub(super) fn preset_color(path: &str, fallback: &str) -> Rgba {
    current(|theme| theme.preset_color(path, fallback))
}

pub(super) fn mode_color(light: bool, path: &str) -> Rgba {
    CURRENT.with_borrow_mut(|state| {
        state.modes[light as usize]
            .get_or_insert_with(|| resolve(&Palette::new(), &Value::Null, light))
            .color(path)
    })
}

pub(super) fn color(path: &str) -> Rgba {
    current(|t| t.color(path))
}
pub(super) fn number(path: &str) -> f32 {
    current(|t| t.number(path))
}
pub(super) fn shadows() -> bool {
    current(|t| t.toggles["window.shadows"])
}
pub(super) fn font_family() -> Option<SharedString> {
    current(|t| t.font.clone())
}

pub(super) fn window_background() -> WindowBackgroundAppearance {
    current(|t| {
        if t.toggles["window.blur"] {
            WindowBackgroundAppearance::Blurred
        } else if [
            "window.background",
            "window.settingsBackground",
            "panes.background",
        ]
        .iter()
        .any(|path| t.color(path).a < 1.)
        {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        }
    })
}

pub(super) fn sync_background(window: &Window, previous: &mut Option<WindowBackgroundAppearance>) {
    sync_appearance(window.appearance());
    let next = window_background();
    if previous.replace(next).unwrap_or_default() != next {
        window.set_background_appearance(next);
    }
}

pub(super) fn sidebar_panel() -> Div {
    div()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(number("sidebar.borderRadius")))
        .border_1()
        .border_color(color("sidebar.border"))
        .bg(color("sidebar.background"))
        .text_color(color("sidebar.text"))
}

pub(super) fn sync_appearance(appearance: WindowAppearance) {
    let light = matches!(
        appearance,
        WindowAppearance::Light | WindowAppearance::VibrantLight
    );
    CURRENT.with_borrow_mut(|state| state.light = light);
}

pub(super) fn install(dark: Resolved, light: Resolved, glass: Option<glass::Glass>, tint: bool) {
    CURRENT.with_borrow_mut(|state| {
        state.modes = [Some(dark), Some(light)];
        state.glass = glass;
        state.neutral = !tint;
    });
}

pub(super) fn launcher_background() -> WindowBackgroundAppearance {
    if CURRENT.with_borrow(|state| state.glass.is_some()) {
        WindowBackgroundAppearance::Blurred
    } else {
        window_background()
    }
}

pub(super) fn set_glass(glass: Option<glass::Glass>) {
    CURRENT.with_borrow_mut(|state| state.glass = glass);
}

pub(super) fn glass_effect() -> Option<glass::Glass> {
    CURRENT.with_borrow(|state| state.glass)
}

pub(super) fn full_workspace_glass() -> bool {
    glass_effect().is_some_and(|glass| glass.full_workspace)
}

pub(super) fn workspace_panel_color(mut fill: Rgba) -> Rgba {
    if let Some(glass) = glass_effect().filter(|glass| glass.full_workspace) {
        fill.a *= 1. - glass.transparency;
    }
    fill
}

pub(super) fn launcher_color() -> Rgba {
    let (glass, neutral) = CURRENT.with_borrow(|state| (state.glass, state.neutral));
    current(|theme| {
        let mut fill = theme.preset_color("workspace.canvas", "window.background");
        if neutral {
            let gray = if theme.light { 0.94 } else { 0.095 };
            fill.r = gray;
            fill.g = gray;
            fill.b = gray;
        }
        if let Some(glass) = glass {
            fill.a *= 1. - glass.transparency;
        }
        fill
    })
}

pub(super) fn accent() -> Option<u32> {
    CURRENT.with_borrow(|state| {
        state.modes[state.light as usize]
            .as_ref()
            .and_then(|t| t.accent)
    })
}

pub(super) fn role_color(role: &str) -> Option<Rgba> {
    current(|t| {
        if matches!(role, "Text" | "ButtonText") && t.is_overridden("window.text") {
            return Some(t.color("window.text"));
        }
        let value = t.palette.get(role).copied()?;
        if role == "ToolTipText" && t.palette.get("ToolTipBase") == Some(&value) {
            let fg = if is_light(value) { 0x211b28 } else { 0xeeeaf6 };
            return Some(gpui::rgb(fg));
        }
        Some(gpui::rgb(value))
    })
}

pub(super) fn settings_sidebar() -> Div {
    sidebar_panel()
        .flex_none()
        .w(px(208.))
        .ml(px(7.))
        .my(px(7.))
}

pub(super) fn set_console_font(family: Option<String>, points: Option<f32>) {
    let family = family
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Menlo".to_owned());
    let points = points
        .filter(|points| (5. ..=16.).contains(points))
        .unwrap_or(12.);
    CONSOLE_FONT.set(Some((family.trim().to_owned().into(), points)));
}

pub(super) fn console_font() -> (SharedString, f32) {
    CONSOLE_FONT.with_borrow(|font| font.clone().unwrap_or_else(|| ("Menlo".into(), 12.)))
}

fn infer_log_level(line: &str) -> &'static str {
    let mut text = line.trim_start();
    while let Some((tag, rest)) = text.strip_prefix('[').and_then(|s| s.split_once(']')) {
        text = rest.trim_start();
        return match tag.rsplit('/').next().unwrap_or(tag) {
            "FATAL" => "Fatal",
            "ERROR" | "SEVERE" => "Error",
            "WARN" | "WARNING" => "Warning",
            "TRACE" | "DEBUG" => "Debug",
            "Launcher" => "Launcher",
            "INFO" => "Message",
            _ => continue,
        };
    }
    "Message"
}

pub(super) fn log_colors(line: &str) -> (Option<Rgba>, Option<Rgba>) {
    live_log_colors(line, crate::backend::LogLevel::Unknown)
}

pub(super) fn live_log_colors(
    line: &str,
    severity: crate::backend::LogLevel,
) -> (Option<Rgba>, Option<Rgba>) {
    use crate::backend::LogLevel;
    current(|theme| {
        let Some(colors) = &theme.logs else {
            return (None, None);
        };
        if colors.is_empty() {
            return (None, None);
        }
        let level = match severity {
            LogLevel::Launcher => "Launcher",
            LogLevel::Trace | LogLevel::Debug => "Debug",
            LogLevel::Message | LogLevel::Info => "Message",
            LogLevel::Warning => "Warning",
            LogLevel::Error => "Error",
            LogLevel::Fatal => "Fatal",
            LogLevel::Unknown => infer_log_level(line),
        };
        let foreground = colors.get(level).copied().map(gpui::rgb);
        let highlight = match level {
            "Launcher" => colors.get("LauncherHighlight"),
            "Fatal" => colors.get("FatalHighlight"),
            _ => None,
        };
        (foreground, highlight.copied().map(gpui::rgb))
    })
}

pub(super) fn appearance(palette: &Palette, launcher: &Value) -> WindowAppearance {
    match launcher.get("paletteMode").and_then(Value::as_str) {
        Some("light") => return WindowAppearance::Light,
        Some("dark") => return WindowAppearance::Dark,
        _ => {}
    }
    let native = launcher
        .get("version")
        .is_none_or(|v| v.as_u64() == Some(1))
        .then(|| {
            launcher
                .get("window")?
                .get("background")?
                .as_str()
                .and_then(parse_color)
        })
        .flatten();
    let color = native
        .map(|color| u32::from(color) >> 8)
        .or_else(|| palette.get("Window").copied())
        .unwrap_or(0x15131d);
    if is_light(color) {
        WindowAppearance::Light
    } else {
        WindowAppearance::Dark
    }
}

fn is_light(color: u32) -> bool {
    let lightness =
        299 * ((color >> 16) & 0xff) + 587 * ((color >> 8) & 0xff) + 114 * (color & 0xff);
    lightness >= 140_000
}

pub(super) fn mix(base: u32, accent: u32, weight: u32, parts: u32) -> u32 {
    let component = |shift| {
        let base = (base >> shift) & 0xff_u32;
        let accent = (accent >> shift) & 0xff_u32;
        ((base * (parts - weight) + accent * weight) / parts) << shift
    };
    component(16) | component(8) | component(0)
}
