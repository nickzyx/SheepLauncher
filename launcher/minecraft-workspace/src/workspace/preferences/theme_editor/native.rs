use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use gpui::{Context, Div, Entity, FontWeight, Role, SharedString, div, prelude::*, px};
use serde_json::{Map, Value};

use super::{ThemeEditor, button, invalid, theme, translate};
use crate::workspace::{LAUNCHER_TITLE, input::TextInput, theme::Kind};

pub(super) type Edits = BTreeMap<&'static str, Option<Value>>;

const VERSION: u64 = 1;

pub(super) fn section(document: &Value) -> &Value {
    document.get("launcher").unwrap_or(&Value::Null)
}

fn supported(document: &Value) -> bool {
    document.get("launcher").is_none_or(|launcher| {
        launcher.is_object()
            && launcher
                .get("version")
                .is_none_or(|version| version.as_u64() == Some(VERSION))
    })
}

fn stored<'a>(document: &'a Value, path: &str) -> Option<&'a Value> {
    let (component, key) = path.split_once('.')?;
    section(document).get(component)?.get(key)
}

pub(super) fn apply_edits(document: &mut Value, edits: &Edits) -> io::Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    if !supported(document) {
        return Err(invalid("This launcher theme version cannot be edited."));
    }

    let root = document
        .as_object_mut()
        .expect("theme document is an object");
    let launcher = root
        .entry("launcher")
        .or_insert_with(|| serde_json::json!({ "version": VERSION }))
        .as_object_mut()
        .expect("launcher section was validated");
    launcher.entry("version").or_insert(Value::from(VERSION));
    for (&path, value) in edits {
        let (component, key) = path.split_once('.').expect("theme field has a component");
        match value {
            Some(value) => {
                let group = launcher
                    .entry(component)
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                    .ok_or_else(|| invalid("A launcher theme component is invalid."))?;
                group.insert(key.to_owned(), value.clone());
            }
            None => {
                if let Some(group) = launcher.get_mut(component).and_then(Value::as_object_mut) {
                    group.remove(key);
                }
            }
        }
    }
    Ok(())
}

fn parse(kind: Kind, text: &str) -> Result<Option<Value>, SharedString> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match kind {
        Kind::Color => {
            let color = if text.starts_with('#') {
                text.to_owned()
            } else {
                format!("#{text}")
            };
            theme::parse_color(&color)
                .map(|_| Some(Value::String(color.to_ascii_uppercase())))
                .ok_or_else(|| translate("Enter a color such as #A995EF or #A995EF80."))
        }
        Kind::Number { min, max } => text
            .parse::<f64>()
            .ok()
            .filter(|number| (f64::from(min)..=f64::from(max)).contains(number))
            .map(|number| Some(Value::from(number)))
            .ok_or_else(|| {
                format!("{} {min}–{max}.", translate("Enter a number in the range")).into()
            }),
        Kind::Font => {
            if text.len() > 128 || text.chars().any(char::is_control) {
                Err(translate(
                    "Enter a font family up to 128 bytes without control characters.",
                ))
            } else {
                Ok(Some(Value::String(text.to_owned())))
            }
        }
        Kind::Toggle => unreachable!("toggle fields have dedicated controls"),
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::String(value) => value.to_owned(),
        Value::Number(value) => value.to_string(),
        _ => String::new(),
    }
}

fn title(component: &str) -> &str {
    match component {
        "window" => "Window",
        "tabs" => "Tabs",
        "sidebar" => "Sidebar",
        "panes" => "Panes",
        "commandPalette" => "Command Palette",
        "typography" => "Typography",
        _ => component,
    }
}

fn component(path: &'static str) -> &'static str {
    path.split_once('.').expect("theme field has a component").0
}

pub(super) struct NativeEditor {
    component: &'static str,
    fields: BTreeMap<&'static str, Entity<TextInput>>,
    toggles: Edits,
    picker: Option<&'static str>,
    reset: BTreeSet<&'static str>,
}

pub(super) struct InvalidField {
    pub component: &'static str,
    pub message: String,
}

impl NativeEditor {
    pub(super) fn empty() -> Self {
        Self {
            component: "window",
            fields: BTreeMap::new(),
            toggles: BTreeMap::new(),
            picker: None,
            reset: BTreeSet::new(),
        }
    }

    pub(super) fn new(document: &Value, cx: &mut Context<ThemeEditor>) -> Self {
        let fields = theme::FIELDS
            .iter()
            .filter(|field| !matches!(field.kind, Kind::Toggle))
            .map(|field| {
                let initial = stored(document, field.path)
                    .map(display)
                    .unwrap_or_default();
                let input = cx.new(|cx| {
                    TextInput::new(initial, translate("Inherited"), cx)
                        .inset()
                        .verbatim_placeholder()
                        .accessible_label(translate(field.label))
                });
                cx.observe(&input, |editor, _, cx| editor.changed(cx))
                    .detach();
                (field.path, input)
            })
            .collect();
        Self {
            fields,
            ..Self::empty()
        }
    }

    pub(super) fn edits(
        &self,
        document: &Value,
        strict: bool,
        cx: &Context<ThemeEditor>,
    ) -> Result<Edits, InvalidField> {
        let mut edits = self.toggles.clone();
        for field in theme::FIELDS {
            let path = field.path;
            let Some(input) = self.fields.get(path) else {
                continue;
            };
            let text = input.read(cx).value();
            let initial = stored(document, path);
            if self.reset.contains(path) && text.is_empty() {
                if initial.is_some() {
                    edits.insert(path, None);
                }
                continue;
            }
            if text == initial.map(display).unwrap_or_default() {
                continue;
            }
            match parse(field.kind, text) {
                Ok(value) => {
                    edits.insert(path, value);
                }
                Err(error) if strict => {
                    let component = component(path);
                    return Err(InvalidField {
                        component,
                        message: format!(
                            "{} · {}. {error}",
                            translate(title(component)),
                            translate(field.label),
                        ),
                    });
                }
                Err(_) => {}
            }
        }
        edits.retain(|path, value| stored(document, path) != value.as_ref());
        Ok(edits)
    }

    pub(super) fn select(&mut self, component: &'static str) {
        self.component = component;
        self.picker = None;
    }

    pub(super) fn pick(
        &mut self,
        path: &'static str,
        rgb: u32,
        alpha: u8,
        cx: &mut Context<ThemeEditor>,
    ) {
        let mut value = super::hex(rgb);
        if alpha != 255 {
            value.push_str(&format!("{alpha:02X}"));
        }
        self.fields[path].update(cx, |input, cx| input.set_value(value, cx));
        self.picker = None;
    }

    fn reset(&mut self, path: &'static str, cx: &mut Context<ThemeEditor>) {
        self.picker = None;
        if let Some(input) = self.fields.get(path) {
            self.reset.insert(path);
            input.update(cx, |input, cx| input.set_value(String::new(), cx));
        } else {
            self.toggles.insert(path, None);
        }
    }
}

impl ThemeEditor {
    pub(super) fn components(&self, cx: &Context<Self>) -> Div {
        let mut seen = BTreeSet::new();
        let components = theme::FIELDS
            .iter()
            .map(|field| component(field.path))
            .filter(|component| seen.insert(*component));
        let list = div()
            .id("launcher-component-list")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.roles_scroll)
            .pr_2()
            .children(components.map(|component| {
                let label = translate(title(component));
                super::list_row(component, label.clone(), self.native.component == component)
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        if editor.native.component != component {
                            editor.native.select(component);
                            editor.preview_scroll.set_offset(Default::default());
                            cx.notify();
                        }
                    }))
            }));
        theme::sidebar_panel()
            .flex_1()
            .p_1()
            .child(super::with_scrollbar(
                "launcher-components-scrollbar",
                &self.roles_scroll,
                list,
            ))
    }

    pub(super) fn launcher_panel(&self, resolved: &theme::Resolved, cx: &Context<Self>) -> Div {
        let selected = self.native.component;
        let panel = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translate(title(selected))),
            );
        if !supported(&self.doc().original) {
            return panel.child(
                div()
                    .text_color(theme::color("window.mutedText"))
                    .child(translate("This launcher theme version cannot be edited.")),
            );
        }
        if section(&self.doc().original)
            .get(selected)
            .is_some_and(|component| !component.is_object())
        {
            return panel.child(
                div()
                    .text_color(theme::color("window.mutedText"))
                    .child(translate("This launcher theme component is invalid.")),
            );
        }
        panel
            .child(preview(selected, resolved).flex_none())
            .child(super::with_scrollbar(
                "launcher-fields-scrollbar",
                &self.preview_scroll,
                div()
                    .id("launcher-fields")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.preview_scroll)
                    .pr_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme::color("controls.divider"))
                            .bg(theme::color("controls.card"))
                            .children(
                                theme::FIELDS
                                    .iter()
                                    .filter(|field| component(field.path) == selected)
                                    .enumerate()
                                    .map(|(index, field)| {
                                        self.field(field, resolved, index > 0, cx)
                                    }),
                            ),
                    ),
            ))
    }

    fn field(
        &self,
        field: &theme::Field,
        resolved: &theme::Resolved,
        separated: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let path = field.path;
        let effective = resolved.value(path);
        let stored = stored(&self.doc().original, path);
        let input = self.native.fields.get(path);
        let error = input.and_then(|input| {
            let text = input.read(cx).value();
            (text != stored.map(display).unwrap_or_default())
                .then(|| parse(field.kind, text).err())
                .flatten()
        });
        let edited = input.map_or_else(
            || {
                self.native
                    .toggles
                    .get(path)
                    .map_or(stored.is_some(), Option::is_some)
            },
            |input| {
                let text = input.read(cx).value();
                !text.trim().is_empty()
                    || (stored.is_some()
                        && !self.native.reset.contains(path)
                        && text.is_empty()
                        && stored.map(display).is_some_and(|value| value.is_empty()))
            },
        );
        let detail = error.clone().unwrap_or_else(|| match field.kind {
            Kind::Number { min, max } if !edited => format!(
                "{} · {} ({min}–{max})",
                translate("Inherited"),
                display(&effective)
            )
            .into(),
            Kind::Number { min, max } => format!("{min}–{max}").into(),
            Kind::Font if !edited => translate("Use launcher default"),
            _ if !edited => {
                let value = display(&effective);
                if value.is_empty() {
                    translate("Inherited")
                } else {
                    format!("{} · {value}", translate("Inherited")).into()
                }
            }
            _ => "".into(),
        });
        let mut row = div()
            .id(path)
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(39.))
            .px_2()
            .py_1()
            .when(separated, |row| {
                row.border_t_1()
                    .border_color(theme::color("controls.divider"))
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(div().truncate().child(translate(field.label)))
                    .when(!detail.is_empty(), |label| {
                        label.child(
                            div()
                                .truncate()
                                .text_size(px(10.))
                                .text_color(theme::color(if error.is_some() {
                                    "window.danger"
                                } else {
                                    "window.mutedText"
                                }))
                                .child(detail),
                        )
                    }),
            )
            .when(matches!(field.kind, Kind::Color), |row| {
                row.child(
                    div()
                        .id("choose-color")
                        .role(Role::Button)
                        .aria_label(format!(
                            "{} · {}",
                            translate("Choose color"),
                            translate(field.label)
                        ))
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .flex_none()
                        .size(px(19.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(theme::color("controls.swatchBorder"))
                        .bg(resolved.color(path))
                        .hover(|swatch| swatch.border_color(theme::color("window.text")))
                        .focus_visible(|swatch| swatch.border_color(theme::color("window.accent")))
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.native.picker =
                                (editor.native.picker != Some(path)).then_some(path);
                            cx.notify();
                        })),
                )
            });
        if let Some(input) = input {
            row = row.child(
                div()
                    .w(px(if matches!(field.kind, Kind::Font) {
                        134.
                    } else {
                        104.
                    }))
                    .child(input.clone()),
            );
        } else {
            let enabled = effective.as_bool().unwrap_or_default();
            let state_label = if enabled { "On" } else { "Off" };
            row = row.child(
                button("theme-toggle", state_label, true)
                    .aria_label(format!(
                        "{} · {}",
                        translate(field.label),
                        translate(state_label)
                    ))
                    .when(enabled, |toggle| {
                        toggle.bg(theme::color("window.selection"))
                    })
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor
                            .native
                            .toggles
                            .insert(path, Some(Value::Bool(!enabled)));
                        editor.changed(cx);
                    })),
            );
        }
        let row = row.child(
            button("reset-launcher-field", "Reset", edited)
                .aria_label(format!(
                    "{} · {}",
                    translate("Reset"),
                    translate(field.label)
                ))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.native.reset(path, cx);
                    editor.changed(cx);
                })),
        );
        div()
            .flex_none()
            .child(row)
            .when(self.native.picker == Some(path), |group| {
                let rgba = effective
                    .as_str()
                    .and_then(theme::parse_color)
                    .map(u32::from)
                    .unwrap_or(255);
                group.child(
                    self.swatches(rgba >> 8, Some((path, rgba as u8)), cx)
                        .px_2()
                        .pb_2(),
                )
            })
    }
}

pub(super) fn preview(component: &str, style: &theme::Resolved) -> Div {
    let family = style
        .value("typography.fontFamily")
        .as_str()
        .filter(|family| !family.is_empty())
        .map(SharedString::from);
    let color = |path| style.color(path);
    let sample = match component {
        "tabs" => div().flex().flex_col().gap_1().child(tabs(style)).child(
            sample_label("Tab Preview")
                .max_w(px(165.))
                .rounded(px(style.number("tabs.previewBorderRadius")))
                .border_1()
                .border_color(color("tabs.activeBorder"))
                .bg(color("window.surface"))
                .when(shadows(style), |preview| preview.shadow_md()),
        ),
        "sidebar" => sidebar(style),
        "panes" => panes(style),
        "settings" => settings(style),
        "workspace" => workspace(style),
        "controls" => controls(style),
        "preview" => gallery(style),
        "commandPalette" => command_palette(style),
        "typography" => div().flex().flex_col().gap_2().child(tabs(style)).child(
            div()
                .text_color(color("window.mutedText"))
                .child(translate("Choose an instance to launch.")),
        ),
        _ => window(style),
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme::color("window.mutedText"))
                .child(translate("Preview")),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .rounded(px(8.))
                .border_1()
                .border_color(color("window.border"))
                .bg(color("window.background"))
                .text_color(color("window.text"))
                .p_2()
                .when_some(family, |sample, family| sample.font_family(family))
                .child(sample),
        )
}

fn sample_label(label: &str) -> Div {
    div().px_2().py_1().truncate().child(translate(label))
}

fn shadows(style: &theme::Resolved) -> bool {
    style.value("window.shadows").as_bool().unwrap_or(true)
}

fn tabs(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    let radius = px(style.number("tabs.borderRadius"));
    div()
        .flex()
        .min_w_0()
        .gap_1()
        .p_1()
        .rounded(radius)
        .bg(color("window.background"))
        .text_size(px(style.number("typography.tabSize")))
        .child(
            sample_label(LAUNCHER_TITLE)
                .flex_1()
                .min_w_0()
                .rounded(radius)
                .border_1()
                .border_color(color("tabs.activeBorder"))
                .bg(color("tabs.activeBackground"))
                .text_color(color("tabs.activeText")),
        )
        .child(
            sample_label("Mods")
                .flex_1()
                .min_w_0()
                .rounded(radius)
                .bg(color("tabs.hoverBackground"))
                .text_color(color("tabs.inactiveText")),
        )
        .child(
            sample_label("Console")
                .flex_1()
                .min_w_0()
                .rounded(radius)
                .text_color(color("tabs.inactiveText")),
        )
}

fn sidebar(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    let row_radius = px(style.number("sidebar.rowRadius"));
    div()
        .flex()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(style.number("sidebar.borderRadius")))
                .border_1()
                .border_color(color("sidebar.border"))
                .bg(color("sidebar.background"))
                .text_color(color("sidebar.text"))
                .when(shadows(style), |sidebar| sidebar.shadow_md())
                .p_1()
                .child(sample_label("Settings").text_color(color("sidebar.mutedText")))
                .child(
                    sample_label("Appearance")
                        .rounded(row_radius)
                        .bg(color("sidebar.selection")),
                )
                .child(
                    sample_label("Launch")
                        .rounded(row_radius)
                        .bg(color("window.accent"))
                        .text_color(color("sidebar.launchText")),
                ),
        )
        .child(
            sample_label("Theme Editor")
                .flex_1()
                .min_w_0()
                .text_color(color("window.mutedText")),
        )
}

fn panes(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    let pane = |title, border| {
        sample_label(title)
            .flex_1()
            .min_w_0()
            .min_h(px(66.))
            .rounded(px(style.number("sidebar.borderRadius")))
            .border_1()
            .border_color(color(border))
            .bg(color("panes.background"))
    };
    div()
        .flex()
        .gap(px(8.))
        .bg(color("window.background"))
        .child(pane(LAUNCHER_TITLE, "panes.activeBorder"))
        .child(pane("Console", "panes.divider"))
}

fn settings(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    div()
        .flex()
        .gap_2()
        .p_2()
        .bg(color("settings.background"))
        .child(
            div()
                .flex_1()
                .p_1()
                .rounded(px(6.))
                .border_1()
                .border_color(color("settings.sidebarBorder"))
                .bg(color("settings.sidebar"))
                .text_color(color("settings.navText"))
                .child(sample_label("Appearance").bg(color("settings.selectedNav")))
                .child(sample_label("Minecraft").text_color(color("settings.inactiveNavText"))),
        )
        .child(
            div()
                .flex_1()
                .p_1()
                .rounded(px(6.))
                .bg(color("settings.card"))
                .child(sample_label("Search launcher settings").bg(color("settings.search")))
                .child(
                    div().p_1().child(
                        div()
                            .flex()
                            .justify_end()
                            .w(px(29.))
                            .p_1()
                            .rounded_full()
                            .bg(color("settings.switchActive"))
                            .child(
                                div()
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(color("settings.activeSwitchKnob")),
                            ),
                    ),
                ),
        )
}

fn workspace(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    div()
        .flex()
        .gap_2()
        .p_2()
        .bg(color("workspace.canvas"))
        .child(
            sample_label("Instances")
                .flex_1()
                .min_w_0()
                .rounded(px(6.))
                .border_1()
                .border_color(color("workspace.sidebarBorder"))
                .bg(color("workspace.sidebar")),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .p_2()
                .rounded(px(6.))
                .border_1()
                .border_color(color("workspace.libraryBorder"))
                .bg(color("workspace.library"))
                .child(sample_label("Example instance").bg(color("workspace.tile"))),
        )
}

fn controls(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_2()
        .rounded(px(6.))
        .bg(color("controls.card"))
        .text_color(color("controls.text"))
        .child(
            sample_label("Search instances")
                .rounded(px(4.))
                .border_1()
                .border_color(color("controls.inputBorder"))
                .bg(color("controls.field"))
                .text_color(color("controls.placeholder")),
        )
        .child(
            div()
                .flex()
                .gap_1()
                .child(
                    sample_label("Edit")
                        .rounded(px(4.))
                        .bg(color("controls.button")),
                )
                .child(
                    sample_label("Browse")
                        .rounded(px(4.))
                        .bg(color("controls.buttonHover")),
                )
                .child(
                    sample_label("Selected")
                        .rounded(px(4.))
                        .bg(color("controls.selectedItem")),
                )
                .child(
                    sample_label("Delete")
                        .rounded(px(4.))
                        .border_1()
                        .border_color(color("controls.dangerBorder"))
                        .bg(color("controls.dangerButton"))
                        .text_color(color("window.danger")),
                ),
        )
}

fn gallery(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    div()
        .max_w(px(155.))
        .p_2()
        .rounded(px(8.))
        .bg(color("preview.background"))
        .child(sample_label("Aa").text_size(px(18.)))
        .child(
            sample_label("~/")
                .max_w(px(34.))
                .rounded(px(4.))
                .bg(color("preview.selection"))
                .text_color(color("preview.selectedText")),
        )
}

fn command_palette(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    div()
        .rounded(px(6.))
        .p_2()
        .bg(color("commandPalette.backdrop"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_1()
                .rounded(px(style.number("commandPalette.borderRadius")))
                .border_1()
                .border_color(color("commandPalette.border"))
                .bg(color("commandPalette.background"))
                .text_color(color("commandPalette.text"))
                .when(shadows(style), |palette| palette.shadow_md())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .bg(color("commandPalette.input"))
                        .child(
                            div()
                                .pl_2()
                                .text_color(color("commandPalette.searchIcon"))
                                .child("⌕"),
                        )
                        .child(
                            sample_label("Search commands")
                                .text_color(color("commandPalette.mutedText")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(5.))
                        .bg(color("commandPalette.selection"))
                        .text_color(color("commandPalette.selectedText"))
                        .child(sample_label("Open instance"))
                        .child(
                            div()
                                .mr_2()
                                .px_1()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(color("commandPalette.keyBorder"))
                                .bg(color("commandPalette.badge"))
                                .text_color(color("commandPalette.text"))
                                .child("↵"),
                        ),
                )
                .child(div().h(px(1.)).bg(color("commandPalette.divider")))
                .child(sample_label("Delete instance").text_color(color("commandPalette.danger"))),
        )
}

fn window(style: &theme::Resolved) -> Div {
    let color = |path| style.color(path);
    let pill =
        |label: &str, fill: &'static str| sample_label(label).rounded(px(5.)).bg(color(fill));
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_1()
        .rounded(px(6.))
        .bg(color("window.surface"))
        .when(shadows(style), |window| window.shadow_md())
        .child(
            sample_label("Example instance")
                .rounded(px(5.))
                .bg(color("window.settingsBackground"))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(sample_label("Ready to play").text_color(color("window.mutedText")))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(pill("Launch", "window.accent").text_color(color("sidebar.launchText")))
                .child(pill("Edit", "window.control"))
                .child(pill("Browse", "window.hover"))
                .child(pill("Selected", "window.selection").text_color(color("window.accentText"))),
        )
        .child(div().flex().flex_wrap().children([
            sample_label("Success").text_color(color("window.success")),
            sample_label("Warning").text_color(color("window.warning")),
            sample_label("Error").text_color(color("window.danger")),
        ]))
        .child(
            div()
                .rounded(px(5.))
                .bg(color("window.modalBackdrop"))
                .p_1()
                .child(
                    sample_label("Dialog")
                        .rounded(px(4.))
                        .bg(color("window.surface")),
                ),
        )
}
