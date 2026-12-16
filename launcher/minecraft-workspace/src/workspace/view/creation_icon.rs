use super::*;
use crate::workspace::creation::{Creation, CreationIconPicker, PackLogo};

impl Workspace {
    pub(super) fn creation_source_artwork(&self, source: &str) -> Div {
        match source {
            "modrinth" => crate::icons::icon("providers/modrinth"),
            "atlauncher" => crate::icons::icon("providers/atlauncher"),
            "technic" => crate::icons::icon("providers/technic"),
            "ftb" => crate::icons::icon("providers/ftb"),
            "grass" => div().child(library_icon(None, "grass").size_full()),
            _ => crate::icons::icon("mods"),
        }
    }

    pub(in crate::workspace) fn creation_icon_control(
        &self,
        creation: &Creation,
        cx: &Context<Self>,
    ) -> Div {
        let pack = creation
            .project
            .as_ref()
            .filter(|_| creation.modrinth_logo_key().is_some());
        let (artwork, artwork_label) = match pack.map(|project| creation.pack_logo(project, cx)) {
            Some(PackLogo::Ready(image)) => (Some(ImageSource::from(image)), "Modrinth artwork"),
            Some(PackLogo::Loading) => (None, "Loading Modrinth artwork"),
            _ => (None, "Modrinth artwork unavailable, using grass"),
        };
        let grass = if pack.is_some() {
            "Grass"
        } else {
            "Grass · Default"
        };
        let label = match creation.icon.as_deref() {
            None if pack.is_some() => artwork_label,
            None | Some("grass") => grass,
            Some(key) => key,
        };
        let preview = match (&creation.icon, &artwork) {
            (None, Some(source)) => rounded_icon(source.clone(), px(6.)),
            _ => library_icon(
                self.launcher.as_ref(),
                creation.icon.as_deref().unwrap_or("grass"),
            ),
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
                preview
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
                            selected: creation.icon.clone().filter(|key| {
                                key != "grass" || creation.modrinth_logo_key().is_some()
                            }),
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
        let menu = creation.icon_picker.as_ref().map(|picker| {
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
                    pack.is_some().then_some("grass"),
                    grass,
                    None,
                    picker,
                    cx,
                ))
                .when(pack.is_some(), |choices| {
                    choices.child(self.creation_icon_choice(
                        "creation-icon-modrinth".into(),
                        None,
                        artwork_label,
                        artwork,
                        picker,
                        cx,
                    ))
                })
                .children(self.installed_icon_keys().into_iter().enumerate().map(
                    |(index, key)| {
                        self.creation_icon_choice(
                            format!("creation-icon-custom/{index}"),
                            Some(key),
                            key,
                            None,
                            picker,
                            cx,
                        )
                    },
                ));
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
                    with_scrollbar("creation-icon-scrollbar", &picker.scroll, choices).flex_none(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(
                            control("creation-icon-cancel", "Cancel", enabled).on_workspace_action(
                                cx,
                                |this, _, cx| {
                                    this.finish_creation_icon(false, cx);
                                },
                            ),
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
        artwork: Option<ImageSource>,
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
            .child(
                match artwork {
                    Some(source) => rounded_icon(source, px(6.)),
                    None => library_icon(self.launcher.as_ref(), choice.unwrap_or("grass")),
                }
                .size(px(37.)),
            )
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
