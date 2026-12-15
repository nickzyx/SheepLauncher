use super::*;
use crate::workspace::creation::{Creation, CreationIconPicker};

impl Workspace {
    pub(super) fn creation_artwork(&self, key: &str, source_default: bool) -> Div {
        if source_default {
            match key {
                "import" => return crate::icons::inherited_glyph("download"),
                "modrinth" => return crate::icons::icon("providers/modrinth"),
                "atlauncher" => return crate::icons::icon("providers/atlauncher"),
                "technic" => return crate::icons::icon("providers/technic"),
                "ftb" => return div().child(library_icon(None, "ftb_logo").size_full()),
                "grass" => return div().child(library_icon(None, "grass").size_full()),
                _ => return crate::icons::icon("mods"),
            }
        }
        div().child(library_icon(self.launcher.as_ref(), key).size_full())
    }

    pub(in crate::workspace) fn creation_icon_control(
        &self,
        creation: &Creation,
        cx: &Context<Self>,
    ) -> Div {
        let builtins = picker_builtin_icons();
        let (default_key, default_label) = match creation.source {
            "custom" => ("grass", "Grass · Default"),
            _ => (creation.source, "Source default"),
        };
        let (key, label) = match creation.icon.as_deref() {
            Some(key) => (
                key,
                builtins
                    .iter()
                    .find(|(id, _)| id == key)
                    .map_or(key, |(_, label)| label.as_str()),
            ),
            None => (default_key, default_label),
        };
        let enabled = !self.busy;
        let palette = self.creation_window.is_none();
        let image = div()
            .id("creation-icon-open")
            .accessibility_id("creation-icon-open")
            .role(Role::Button)
            .aria_label(format!("Instance icon: {label}"))
            .aria_description(super::super::preferences::translate(
                "Choose an instance icon",
            ))
            .aria_expanded(creation.icon_picker.is_some())
            .relative()
            .size(px(if palette { 32. } else { 50. }))
            .flex_none()
            .p_1()
            .rounded(px(9.))
            .border_1()
            .border_color(gpui::transparent_black())
            .text_color(gpui::transparent_black())
            .child(
                self.creation_artwork(key, creation.icon.is_none())
                    .size_full()
                    .group_hover("creation-edit-icon", |style| style.opacity(0.22)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(if palette { 20. } else { 26. }))
                    .child("✎"),
            );
        let image = if enabled && creation.icon_picker.is_none() {
            workspace_button_action(
                image
                    .group("creation-edit-icon")
                    .hover(|style| {
                        style
                            .text_color(color("window.text"))
                            .bg(color("controls.buttonHover"))
                    })
                    .focus(|style| {
                        style
                            .text_color(color("window.text"))
                            .bg(color("controls.buttonHover"))
                    }),
                cx,
                |this, _, cx| {
                    if !this.busy
                        && let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut()
                        && creation.icon_picker.is_none()
                    {
                        creation.choosing_group = false;
                        creation.choosing_root = false;
                        creation.icon_picker = Some(CreationIconPicker {
                            selected: creation.icon.clone(),
                            scroll: ScrollHandle::new(),
                        });
                        this.clear_creation_error();
                        cx.notify();
                    }
                },
            )
        } else {
            disabled_control(image)
        };
        let menu =
            creation.icon_picker.as_ref().map(|picker| {
                let choices = div()
                    .id("creation-icon-choices")
                    .accessibility_id("creation-icon-choices")
                    .role(Role::RadioGroup)
                    .aria_label("Instance icons")
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .pr_3()
                    .max_h(px(if palette { 160. } else { 244. }))
                    .overflow_y_scroll()
                    .track_scroll(&picker.scroll)
                    .child(self.creation_icon_choice(
                        "creation-icon-default".into(),
                        None,
                        default_label,
                        default_key,
                        picker,
                        cx,
                    ))
                    .children(self.installed_icon_keys().into_iter().enumerate().map(
                        |(index, key)| {
                            self.creation_icon_choice(
                                format!("creation-icon-custom/{index}"),
                                Some(key),
                                key,
                                key,
                                picker,
                                cx,
                            )
                        },
                    ))
                    .children(builtins.iter().map(|(key, label)| {
                        self.creation_icon_choice(
                            format!("creation-icon-built-in/{key}"),
                            Some(key),
                            label,
                            key,
                            picker,
                            cx,
                        )
                    }));
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_1()
                    .child(
                        div()
                            .px_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(super::super::preferences::translate("Instance Icon")),
                    )
                    .child(
                        with_scrollbar("creation-icon-scrollbar", &picker.scroll, choices)
                            .flex_none(),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .child(
                                control("creation-icon-cancel", "Cancel", enabled)
                                    .on_workspace_action(cx, |this, _, cx| {
                                        this.finish_creation_icon(false, cx);
                                    }),
                            )
                            .child(
                                button("creation-icon-use", "Use Icon", enabled, Style::Primary)
                                    .on_workspace_action(cx, |this, _, cx| {
                                        this.finish_creation_icon(true, cx);
                                    }),
                            ),
                    )
            });
        let width = if palette { 382. } else { 464. };
        div()
            .flex()
            .items_center()
            .gap_2()
            .flex_none()
            .child(add::dropdown_menu(image, menu, width, cx, |this, cx| {
                this.finish_creation_icon(false, cx);
            }))
            .when(palette, |row| {
                row.child(div().min_w_0().truncate().child(label.to_owned()))
            })
    }

    fn creation_icon_choice(
        &self,
        id: String,
        choice: Option<&str>,
        label: &str,
        image: &str,
        picker: &CreationIconPicker,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let checked = picker.selected.as_deref() == choice;
        let tile = div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::RadioButton)
            .aria_label(label.to_owned())
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .w(px(82.))
            .h(px(73.))
            .flex_none()
            .px_1()
            .rounded(px(7.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(checked, |tile| {
                tile.bg(color("sidebar.selection"))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!checked, |tile| tile.hover(|s| s.bg(color("window.hover"))))
            .child(self.creation_artwork(image, choice.is_none()).size(px(37.)))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(11.))
                    .truncate()
                    .child(label.to_owned()),
            );
        if self.busy {
            return disabled_control(tile);
        }
        let choice = choice.map(str::to_owned);
        workspace_button_action(tile, cx, move |this, _, cx| {
            if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut()
                && let Some(picker) = &mut creation.icon_picker
            {
                picker.selected.clone_from(&choice);
                cx.notify();
            }
        })
    }

    pub(super) fn installed_icon_keys(&self) -> Vec<&str> {
        let mut keys: Vec<_> = self
            .launcher
            .iter()
            .flat_map(|store| store.custom_icons.keys().map(String::as_str))
            .collect();
        keys.sort_by_cached_key(|key| (key.to_lowercase(), *key));
        keys
    }
}

pub(super) fn picker_builtin_icons() -> Vec<(String, String)> {
    let mut choices = instance_icon_choices();
    if let Some((_, label)) = choices.iter_mut().find(|(key, _)| key == "grass") {
        *label = "Grass".into();
    }
    choices
}

pub(super) fn picker_icon_choice(
    id: String,
    label: &str,
    artwork: impl IntoElement,
    checked: bool,
    enabled: bool,
    cx: &Context<Workspace>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
) -> Stateful<Div> {
    copy::copy_action(
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::RadioButton)
            .aria_label(label.to_owned())
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded(px(5.))
            .border_1()
            .border_color(if checked {
                color("window.accent")
            } else {
                gpui::transparent_black().into()
            })
            .when(checked, |tile| tile.bg(color("window.selection")))
            .child(artwork)
            .child(div().min_w_0().truncate().child(label.to_owned())),
        enabled,
        cx,
        activate,
    )
}
