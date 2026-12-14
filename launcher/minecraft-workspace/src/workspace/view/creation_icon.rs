use super::*;
use crate::workspace::creation::{Creation, CreationIconPicker};

impl Workspace {
    pub(super) fn creation_artwork(&self, key: &str, source_default: bool) -> Div {
        if source_default {
            match key {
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
        form()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.creation_artwork(key, creation.icon.is_none())
                            .size(px(if self.has_palette_form() { 25. } else { 30. }))
                            .flex_none(),
                    )
                    .child(
                        control(
                            "creation-icon-open",
                            "Choose Icon…",
                            enabled && creation.icon_picker.is_none(),
                        )
                        .on_workspace_action(cx, |this, _, cx| {
                            if let Some(Dialog::Add { creation, .. }) = &mut this.dialog
                                && creation.icon_picker.is_none()
                                && !this.busy
                            {
                                creation.choosing_group = false;
                                creation.icon_picker = Some(CreationIconPicker {
                                    selected: creation.icon.clone(),
                                    scroll: ScrollHandle::new(),
                                });
                                this.dialog_error = None;
                                cx.notify();
                            }
                        })
                        .aria_expanded(creation.icon_picker.is_some())
                        .aria_label(format!("Instance icon: {label}")),
                    )
                    .when(
                        self.has_palette_form()
                            || self.pane_size[0] < 650.
                            || creation.icon_picker.is_some(),
                        |row| row.child(div().min_w_0().truncate().child(label.to_owned())),
                    ),
            )
            .when_some(creation.icon_picker.as_ref(), |body, picker| {
                let choices = div()
                    .id("creation-icon-choices")
                    .accessibility_id("creation-icon-choices")
                    .role(Role::RadioGroup)
                    .aria_label("Instance icons")
                    .flex()
                    .flex_col()
                    .max_h(px(145.))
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
                body.child(
                    with_scrollbar("creation-icon-scrollbar", &picker.scroll, choices).flex_none(),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            control("creation-icon-cancel", "Cancel Icon", enabled)
                                .on_workspace_action(cx, |this, _, cx| {
                                    this.finish_creation_icon(false, cx);
                                }),
                        )
                        .child(
                            control("creation-icon-use", "Use Icon", enabled).on_workspace_action(
                                cx,
                                |this, _, cx| {
                                    this.finish_creation_icon(true, cx);
                                },
                            ),
                        ),
                )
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
        let artwork = self.creation_artwork(image, choice.is_none()).size(px(23.));
        let choice = choice.map(str::to_owned);
        picker_icon_choice(
            id,
            label,
            artwork,
            checked,
            !self.busy,
            cx,
            move |this, _, cx| {
                if let Some(Dialog::Add { creation, .. }) = &mut this.dialog
                    && let Some(picker) = &mut creation.icon_picker
                    && !this.busy
                {
                    picker.selected.clone_from(&choice);
                    cx.notify();
                }
            },
        )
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
