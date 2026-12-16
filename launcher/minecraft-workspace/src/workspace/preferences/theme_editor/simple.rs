use std::collections::BTreeSet;

use gpui::{
    Context, Div, Entity, FontWeight, Role, SharedString, Stateful, Toggled, div, prelude::*, px,
};
use serde_json::{Map, Value};

use super::{ThemeEditor, button, native, shell, theme, theme_v2, translate, with_scrollbar};
use crate::workspace::input::TextInput;

const PALETTE: &str = "palette";
const SEMANTIC: &str = "semantic";
const ANSI: &str = "ansi";
const LOGS: &str = "logColors";
const OVERRIDES: &str = "overrides";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Basic,
    Advanced,
    Components,
}

const PAGES: [(Page, &str, &str); 3] = [
    (Page::Basic, "theme-basic", "Basic"),
    (Page::Advanced, "theme-advanced", "Advanced"),
    (Page::Components, "theme-components", "Component Overrides"),
];

const ADVANCED: [(&str, &str, &str); 4] = [
    (PALETTE, "theme-advanced-palette", "Base Colors"),
    (SEMANTIC, "theme-advanced-semantic", "Semantic States"),
    (ANSI, "theme-advanced-ansi", "ANSI Colors"),
    (LOGS, "theme-advanced-logs", "Console Colors"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ColorField {
    group: &'static str,
    key: &'static str,
    label: &'static str,
}

impl ColorField {
    fn alpha(self) -> bool {
        matches!(
            self.key,
            "overlay.backdrop" | "window.modalBackdrop" | "commandPalette.backdrop"
        )
    }

    fn basic(self) -> bool {
        self.group == PALETTE && matches!(self.key, "background" | "surface" | "text" | "accent")
    }

    fn component(self) -> &'static str {
        self.key.split_once('.').expect("component color path").0
    }

    fn label(self) -> SharedString {
        if self.label.is_empty() {
            return path_label(self.key.split_once('.').expect("component color path").1).into();
        }
        translate(self.label)
    }

    fn parse(self, text: &str) -> Result<Option<String>, ()> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() == 8 && !self.alpha() {
            return Err(());
        }
        theme::parse_color(&format!("#{digits}"))
            .map(display_color)
            .map(Some)
            .ok_or(())
    }
}

fn display_color(color: gpui::Rgba) -> String {
    let rgba = u32::from(color);
    if rgba as u8 == u8::MAX {
        super::hex(rgba >> 8)
    } else {
        format!("#{rgba:08X}")
    }
}

fn path_label(key: &str) -> String {
    let mut result = String::new();
    for (index, ch) in key.chars().enumerate() {
        if index == 0 {
            result.extend(ch.to_uppercase());
        } else if ch.is_uppercase() {
            result.push(' ');
            result.extend(ch.to_lowercase());
        } else {
            result.push(ch);
        }
    }
    result
}

fn component_label(component: &str) -> SharedString {
    translate(match component {
        "commandPalette" => "Command Palette",
        "console" => "Console",
        "controls" => "Controls",
        "panes" => "Panes",
        "preview" => "Theme Gallery",
        "settings" => "Settings",
        "sidebar" => "Sidebar",
        "tabs" => "Tabs",
        "typography" => "Typography",
        "window" => "Window",
        "workspace" => "Workspace",
        _ => return path_label(component).into(),
    })
}

fn fields() -> impl Iterator<Item = ColorField> {
    [
        (PALETTE, theme_v2::PALETTE),
        (SEMANTIC, theme_v2::SEMANTIC),
        (ANSI, theme_v2::ANSI),
        (LOGS, theme_v2::LOGS),
    ]
    .into_iter()
    .flat_map(|(group, specs)| {
        specs
            .iter()
            .map(move |&(key, label)| ColorField { group, key, label })
    })
    .chain(theme::registered_colors().map(|key| {
        ColorField {
            group: OVERRIDES,
            key,
            label: theme::FIELDS
                .iter()
                .find(|field| field.path == key)
                .map_or("", |field| field.label),
        }
    }))
}

struct Input {
    field: ColorField,
    initial: String,
    entity: Entity<TextInput>,
}

pub(super) struct SimpleEditor {
    pub(super) light: bool,
    standalone: bool,
    page: Page,
    advanced: &'static str,
    component: &'static str,
    picker: Option<ColorField>,
    fields: Vec<Input>,
    components: Vec<&'static str>,
}

impl SimpleEditor {
    pub(super) fn new(document: &Value, cx: &mut Context<ThemeEditor>) -> Self {
        let mut components = Vec::new();
        let mut seen = BTreeSet::new();
        let fields = fields()
            .map(|field| {
                if field.group == OVERRIDES && seen.insert(field.component()) {
                    components.push(field.component());
                }
                let initial = document[field.group][field.key]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let label = field.label();
                let entity = cx.new(|cx| {
                    TextInput::new(initial.clone(), translate("Inherited"), cx)
                        .inset()
                        .verbatim_placeholder()
                        .accessible_label(label)
                        .accessible_id(field.key)
                });
                cx.observe(&entity, |editor, _, cx| editor.changed(cx))
                    .detach();
                Input {
                    field,
                    initial,
                    entity,
                }
            })
            .collect();

        Self {
            light: document["mode"] == "light",
            standalone: document.get("extends").is_none(),
            page: Page::Basic,
            advanced: PALETTE,
            component: "window",
            picker: None,
            fields,
            components,
        }
    }

    pub(super) fn draft(&self, original: &Value, cx: &Context<ThemeEditor>) -> Value {
        let mut result = original.clone();
        if !self.standalone && self.light != (original["mode"] == "light") {
            result["extends"] = super::super::schemes::default_id(self.light).into();
        }
        result["mode"] = Value::String(if self.light { "light" } else { "dark" }.to_owned());
        for input in &self.fields {
            let field = input.field;
            let text = input.entity.read(cx).value();
            if text == input.initial {
                continue;
            }
            match self.parse(field, text) {
                Ok(Some(color)) => {
                    if result.get(field.group).is_none_or(Value::is_null) {
                        result[field.group] = Value::Object(Map::new());
                    }
                    if let Some(group) = result[field.group].as_object_mut() {
                        group.insert(field.key.to_owned(), Value::String(color));
                    }
                }
                Ok(None) => {
                    if let Some(group) = result.get_mut(field.group).and_then(Value::as_object_mut)
                    {
                        group.remove(field.key);
                    }
                }
                Err(()) => {}
            }
        }
        result
    }

    pub(super) fn invalid_field(&self, cx: &Context<ThemeEditor>) -> Option<ColorField> {
        self.fields.iter().find_map(|input| {
            let text = input.entity.read(cx).value();
            (text != input.initial && self.parse(input.field, text).is_err()).then_some(input.field)
        })
    }

    pub(super) fn show(&mut self, field: ColorField) {
        self.picker = None;
        self.page = if field.basic() {
            Page::Basic
        } else if field.group == OVERRIDES {
            self.component = field.component();
            Page::Components
        } else {
            self.advanced = field.group;
            Page::Advanced
        };
    }

    fn reset(
        &mut self,
        field: ColorField,
        window: &mut gpui::Window,
        cx: &mut Context<ThemeEditor>,
    ) {
        self.picker = None;
        if let Some(input) = self.fields.iter().find(|input| input.field == field) {
            let value = self.default(field);
            replace_color(&input.entity, value, window, cx);
        }
    }

    fn pick(
        &mut self,
        field: ColorField,
        color: gpui::Rgba,
        window: &mut gpui::Window,
        cx: &mut Context<ThemeEditor>,
    ) {
        let Some(input) = self.fields.iter().find(|input| input.field == field) else {
            return;
        };
        replace_color(&input.entity, display_color(color), window, cx);
        self.picker = None;
    }

    fn parse(&self, field: ColorField, text: &str) -> Result<Option<String>, ()> {
        let value = field.parse(text)?;
        if self.standalone && field.basic() && value.is_none() {
            return Err(());
        }
        Ok(value)
    }

    fn default(&self, field: ColorField) -> String {
        if self.standalone && field.basic() {
            return theme_v2::new_document("", self.light)[PALETTE][field.key]
                .as_str()
                .expect("new theme has core colors")
                .to_owned();
        }
        String::new()
    }

    fn set_mode(&mut self, light: bool, cx: &mut Context<ThemeEditor>) {
        if self.light == light {
            return;
        }
        if self.standalone {
            let old_defaults = theme_v2::new_document("", self.light);
            let new_defaults = theme_v2::new_document("", light);
            for input in self.fields.iter().filter(|input| input.field.basic()) {
                let key = input.field.key;
                let text = input.entity.read(cx).value();
                if old_defaults[PALETTE][key]
                    .as_str()
                    .is_some_and(|color| text.eq_ignore_ascii_case(color))
                {
                    let value = new_defaults[PALETTE][key]
                        .as_str()
                        .expect("new theme has core colors");
                    input
                        .entity
                        .update(cx, |input, cx| input.set_value(value.to_owned(), cx));
                }
            }
        }
        self.light = light;
    }
}

fn replace_color(
    input: &Entity<TextInput>,
    value: String,
    window: &mut gpui::Window,
    cx: &mut Context<ThemeEditor>,
) {
    input.update(cx, |input, cx| input.set_value(value, cx));
    window.focus(&input.read(cx).focus_handle(), cx);
}

pub(super) fn field_error(field: ColorField) -> String {
    let message = translate(if field.alpha() {
        "Enter a color such as #A995EF or #A995EF80."
    } else {
        "Enter a hexadecimal color such as #A995EF."
    });
    format!("{} · {message}", field.label())
}

fn selected(control: Stateful<Div>, active: bool) -> Stateful<Div> {
    control.when(active, |control| {
        control
            .bg(theme::color("window.selection"))
            .border_color(theme::color("controls.textSelection"))
    })
}

impl ThemeEditor {
    pub(super) fn simple_tabs(&self, cx: &Context<Self>) -> Stateful<Div> {
        let simple = self.simple.as_ref().expect("editing a v2 theme");
        div()
            .id("theme-editor-sections")
            .accessibility_id("theme-editor-sections")
            .role(Role::TabList)
            .aria_label(translate("Theme editor sections"))
            .flex()
            .items_center()
            .gap_2()
            .children(PAGES.map(|(page, id, label)| {
                let active = simple.page == page;
                shell::action(
                    selected(
                        button(id, label, true)
                            .role(Role::Tab)
                            .aria_selected(active),
                        active,
                    ),
                    id,
                    true,
                    cx,
                    move |editor, _, cx| {
                        let simple = editor.simple.as_mut().expect("editing a v2 theme");
                        if simple.page != page {
                            simple.page = page;
                            simple.picker = None;
                            editor.reset_simple_scroll();
                            cx.notify();
                        }
                    },
                )
            }))
    }

    fn reset_simple_scroll(&mut self) {
        self.error = None;
        self.roles_scroll.set_offset(Default::default());
        self.preview_scroll.set_offset(Default::default());
    }

    pub(super) fn simple_body(&self, window: &gpui::Window, cx: &Context<Self>) -> Div {
        let simple = self.simple.as_ref().expect("editing a v2 theme");
        let draft = simple.draft(&self.doc().original, cx);
        let resolved = theme_v2::resolve(&draft).unwrap_or_else(|_| self.resolved(cx));
        let warnings = theme_v2::contrast_warnings(&draft);
        let heading = match simple.page {
            Page::Advanced => ADVANCED.iter().find_map(|&(group, _, label)| {
                (group == simple.advanced).then(|| translate(label))
            }),
            Page::Components => Some(component_label(simple.component)),
            Page::Basic => None,
        };
        let colors = simple.fields.iter().filter(|input| match simple.page {
            Page::Basic => input.field.basic(),
            Page::Advanced => input.field.group == simple.advanced && !input.field.basic(),
            Page::Components => {
                input.field.group == OVERRIDES && input.field.component() == simple.component
            }
        });
        let field_list =
            div()
                .flex()
                .flex_col()
                .flex_none()
                .rounded(px(8.))
                .border_1()
                .border_color(theme::color("controls.divider"))
                .bg(theme::color("controls.card"))
                .children(colors.enumerate().map(|(index, input)| {
                    self.simple_color(input, &draft, &resolved, index > 0, cx)
                }));

        if simple.page == Page::Basic {
            return with_scrollbar(
                "theme-basic-scrollbar",
                &self.preview_scroll,
                div()
                    .id("theme-basic-panel")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .overflow_y_scroll()
                    .track_scroll(&self.preview_scroll)
                    .pr_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(self.simple_mode(cx))
                            .child(field_list),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(native::preview("window", &resolved))
                            .when(!warnings.is_empty(), |panel| {
                                panel.child(contrast_notice(&warnings))
                            }),
                    ),
            );
        }

        let sample = if simple.page == Page::Components {
            Some(native::preview(simple.component, &resolved))
        } else {
            match simple.advanced {
                ANSI => Some(ansi_sample(&draft, &resolved)),
                LOGS => Some(console_sample(&draft, &resolved)),
                _ => Some(native::preview("window", &resolved)),
            }
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_3()
            .child(theme::dim_inactive_chrome(
                self.simple_navigation(cx),
                window,
                theme::color("window.background"),
                0.,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(heading, |panel, heading| {
                        panel.child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(heading),
                        )
                    })
                    .when_some(sample, |panel, sample| panel.child(sample.flex_none()))
                    .when(!warnings.is_empty(), |panel| {
                        panel.child(contrast_notice(&warnings))
                    })
                    .child(with_scrollbar(
                        "theme-colors-scrollbar",
                        &self.preview_scroll,
                        div()
                            .id("theme-colors-panel")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.preview_scroll)
                            .pr_2()
                            .child(field_list),
                    )),
            )
    }

    fn simple_mode(&self, cx: &Context<Self>) -> Stateful<Div> {
        let light = self.simple.as_ref().expect("editing a v2 theme").light;
        div()
            .id("theme-mode")
            .accessibility_id("theme-mode")
            .role(Role::RadioGroup)
            .aria_label(translate("Theme mode"))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .mr_auto()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translate("Mode")),
            )
            .children(
                [
                    (false, "theme-mode-dark", "Dark"),
                    (true, "theme-mode-light", "Light"),
                ]
                .map(|(mode, id, label)| {
                    let active = mode == light;
                    shell::action(
                        selected(
                            button(id, label, true)
                                .role(Role::RadioButton)
                                .aria_toggled(if active {
                                    Toggled::True
                                } else {
                                    Toggled::False
                                }),
                            active,
                        ),
                        id,
                        true,
                        cx,
                        move |editor, _, cx| {
                            let simple = editor.simple.as_mut().expect("editing a v2 theme");
                            simple.set_mode(mode, cx);
                            editor.changed(cx);
                        },
                    )
                }),
            )
    }

    fn simple_navigation(&self, cx: &Context<Self>) -> Div {
        let simple = self.simple.as_ref().expect("editing a v2 theme");
        let advanced = simple.page == Page::Advanced;
        let mut list = div()
            .id("theme-category-list")
            .accessibility_id("theme-category-list")
            .role(Role::ListBox)
            .aria_label(translate(if advanced {
                "Advanced colors"
            } else {
                "Theme components"
            }))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.roles_scroll)
            .pr_1();
        if advanced {
            list = list.children(ADVANCED.map(|(group, id, label)| {
                navigation_row(
                    translate(label),
                    id.into(),
                    simple.advanced == group,
                    cx,
                    move |editor, _, cx| {
                        let simple = editor.simple.as_mut().expect("editing a v2 theme");
                        simple.advanced = group;
                        simple.picker = None;
                        editor.preview_scroll.set_offset(Default::default());
                        cx.notify();
                    },
                )
            }));
        } else {
            list = list.children(simple.components.iter().map(|&component| {
                navigation_row(
                    component_label(component),
                    format!("theme-component-{component}").into(),
                    simple.component == component,
                    cx,
                    move |editor, _, cx| {
                        let simple = editor.simple.as_mut().expect("editing a v2 theme");
                        simple.component = component;
                        simple.picker = None;
                        editor.preview_scroll.set_offset(Default::default());
                        cx.notify();
                    },
                )
            }));
        }
        theme::sidebar_panel()
            .flex_none()
            .w(px(164.))
            .p_1()
            .child(with_scrollbar(
                "theme-categories-scrollbar",
                &self.roles_scroll,
                list,
            ))
    }

    fn simple_color(
        &self,
        input: &Input,
        draft: &Value,
        resolved: &theme::Resolved,
        separated: bool,
        cx: &Context<Self>,
    ) -> Div {
        let field = input.field;
        let text = input.entity.read(cx).value();
        let explicit = draft[field.group][field.key].as_str();
        let effective = if field.group == OVERRIDES {
            Some(display_color(resolved.color(field.key)))
        } else {
            theme_v2::value(draft, field.group, field.key)
        };
        let inherited = if explicit.is_some() && field.group == OVERRIDES {
            theme_v2::inherited(draft, field.group, field.key)
        } else if explicit.is_none() {
            effective.clone()
        } else {
            None
        };
        let simple = self.simple.as_ref().expect("editing a v2 theme");
        let picker_open = simple.picker == Some(field);
        let has_override = text != simple.default(field);
        let error = text != input.initial && simple.parse(field, text).is_err();
        let label = field.label();
        let reset_id: SharedString = format!("theme-reset-{}-{}", field.group, field.key).into();
        let pick_id: SharedString = format!("theme-pick-{}-{}", field.group, field.key).into();
        let color = effective
            .and_then(|value| theme::parse_color(&value))
            .unwrap_or_else(|| resolved.color("window.text"));
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .min_h(px(39.))
            .when(separated, |row| {
                row.border_t_1()
                    .border_color(theme::color("controls.divider"))
            })
            .child(shell::action(
                div()
                    .id(pick_id.clone())
                    .role(Role::Button)
                    .aria_label(format!("{} · {label}", translate("Choose color")))
                    .aria_expanded(picker_open)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_none()
                    .size(px(22.))
                    .rounded(px(4.))
                    .border_2()
                    .border_color(theme::color("controls.swatchBorder"))
                    .bg(color)
                    .hover(|swatch| swatch.border_color(theme::color("window.text")))
                    .focus_visible(|swatch| swatch.border_color(theme::color("controls.focus"))),
                pick_id,
                true,
                cx,
                move |editor, _, cx| {
                    let simple = editor.simple.as_mut().expect("editing a v2 theme");
                    simple.picker = (simple.picker != Some(field)).then_some(field);
                    cx.notify();
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(label.clone()))
                    .when_some(inherited, |label, color| {
                        label.child(
                            div()
                                .text_size(px(10.))
                                .text_color(theme::color("window.mutedText"))
                                .child(format!("{} · {color}", translate("Inherited"))),
                        )
                    })
                    .when(error, |label| {
                        label.child(
                            div()
                                .id(SharedString::from(format!(
                                    "theme-color-error-{}",
                                    field.key
                                )))
                                .accessibility_id(format!("theme-color-error-{}", field.key))
                                .role(Role::Alert)
                                .aria_label(field_error(field))
                                .text_size(px(10.))
                                .text_color(theme::color("window.danger"))
                                .child(translate("Invalid color")),
                        )
                    }),
            )
            .child(div().w(px(97.)).flex_none().child(input.entity.clone()))
            .child(shell::action(
                button(reset_id.clone(), "Reset", has_override)
                    .aria_label(format!("{} · {label}", translate("Reset"))),
                reset_id,
                has_override,
                cx,
                move |editor, window, cx| {
                    editor
                        .simple
                        .as_mut()
                        .expect("editing a v2 theme")
                        .reset(field, window, cx);
                    editor.error = None;
                    editor.changed(cx);
                },
            ));
        div().flex_none().child(row).when(picker_open, |row| {
            row.child(quick_swatches(field, color, cx))
        })
    }
}

fn quick_swatches(field: ColorField, current: gpui::Rgba, cx: &Context<ThemeEditor>) -> Div {
    let selected = u32::from(current) >> 8;
    let alpha = if field.alpha() {
        u32::from(current) & 0xff
    } else {
        0xff
    };
    let shades = [0xffffff, 0xd0d0d0, 0xa0a0a0, 0x707070, 0x303030, 0x000000];
    let hues = |lightness, offset: f32| {
        std::array::from_fn(|column| super::hsv((column as f32 + offset) / 6., 0.72, lightness))
    };
    div().flex().flex_col().gap_1().px_2().pb_2().children(
        [shades, hues(0.97, 0.), hues(0.73, 0.5)]
            .into_iter()
            .enumerate()
            .map(|(row, colors)| {
                div()
                    .flex()
                    .gap_1()
                    .children(colors.into_iter().enumerate().map(|(column, rgb)| {
                        let index = row * 6 + column;
                        let id = format!("theme-swatch-{}-{}-{index}", field.group, field.key);
                        let active = rgb == selected;
                        shell::action(
                            div()
                                .id(SharedString::from(id.clone()))
                                .role(Role::Button)
                                .aria_label(super::hex(rgb))
                                .aria_toggled(if active {
                                    Toggled::True
                                } else {
                                    Toggled::False
                                })
                                .focusable()
                                .tab_stop(true)
                                .cursor_pointer()
                                .flex_1()
                                .h(px(20.))
                                .rounded(px(4.))
                                .bg(gpui::rgb(rgb))
                                .border_2()
                                .border_color(if active {
                                    super::contrast(rgb)
                                } else {
                                    theme::color("controls.swatchBorder").into()
                                })
                                .hover(move |swatch| swatch.border_color(super::contrast(rgb)))
                                .focus_visible(move |swatch| {
                                    swatch.border_color(super::contrast(rgb))
                                }),
                            id,
                            true,
                            cx,
                            move |editor, window, cx| {
                                editor.simple.as_mut().expect("editing a v2 theme").pick(
                                    field,
                                    gpui::rgba((rgb << 8) | alpha),
                                    window,
                                    cx,
                                );
                                editor.error = None;
                                editor.changed(cx);
                            },
                        )
                    }))
            }),
    )
}

fn contrast_notice(warnings: &[String]) -> Stateful<Div> {
    let label = format!("{} · {}", translate("Low contrast"), warnings.join(", "));
    div()
        .id("theme-contrast-warnings")
        .accessibility_id("theme-contrast-warnings")
        .role(Role::Status)
        .aria_label(label.clone())
        .text_color(theme::color("window.warning"))
        .text_size(px(11.))
        .child(label)
}

fn navigation_row(
    label: SharedString,
    id: SharedString,
    active: bool,
    cx: &Context<ThemeEditor>,
    activate: impl Fn(&mut ThemeEditor, &mut gpui::Window, &mut Context<ThemeEditor>) + Clone + 'static,
) -> Stateful<Div> {
    shell::action(
        super::list_row(id.clone(), label.clone(), active)
            .role(Role::ListBoxOption)
            .aria_selected(active)
            .child(div().min_w_0().truncate().child(label)),
        id,
        true,
        cx,
        activate,
    )
}

fn ansi_sample(draft: &Value, resolved: &theme::Resolved) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(11.)).child(translate("Preview")))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .rounded(px(8.))
                .p_2()
                .bg(resolved.color("window.background"))
                .children(theme_v2::ANSI.iter().filter_map(|&(key, label)| {
                    let color = theme_v2::value(draft, ANSI, key)?;
                    let color = theme::parse_color(&color)?;
                    Some(div().text_color(color).px_1().child(translate(label)))
                })),
        )
}

fn console_sample(draft: &Value, resolved: &theme::Resolved) -> Div {
    let color = |key| {
        theme_v2::value(draft, LOGS, key)
            .and_then(|value| theme::parse_color(&value))
            .unwrap_or_else(|| resolved.color("window.text"))
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(11.)).child(translate("Preview")))
        .child(
            div()
                .rounded(px(8.))
                .p_2()
                .bg(resolved.color("controls.logBackground"))
                .font_family("Menlo")
                .children(
                    ["Launcher", "Message", "Debug", "Warning", "Error", "Fatal"]
                        .into_iter()
                        .zip(super::LOG_SAMPLE.iter().copied())
                        .map(|(key, line)| {
                            div()
                                .px_2()
                                .text_color(color(key))
                                .when(key == "Fatal", |line| line.bg(color("FatalHighlight")))
                                .child(line)
                        }),
                ),
        )
}
