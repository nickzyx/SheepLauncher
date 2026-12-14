use super::*;
use crate::workspace::preferences::translate;

impl Workspace {
    pub(in crate::workspace::view) fn creation_summary(&self, cx: &Context<Self>) -> Stateful<Div> {
        let Some(Dialog::Add {
            creation: state,
            version,
            loading,
            ..
        }) = &self.dialog
        else {
            return div().id("creation-summary");
        };
        let label = if state.icon_picker.is_some() {
            translate("Choose an icon or cancel")
        } else if state.choosing_group {
            translate("Choose a group")
        } else if state.editing_group && state.new_group.read(cx).value().trim().is_empty() {
            translate("Enter a group name")
        } else if state.roots.as_ref().is_some_and(Vec::is_empty) {
            translate("No instance folder available")
        } else if state.roots.is_none() || matches!(state.template, Template::Loading) {
            translate("Checking instance folders…")
        } else if state.source == "curseforge" {
            translate("Choose another source")
        } else if state.fetching {
            translate("Loading…")
        } else if state.source == "custom" {
            match (version, &state.loader, state.choice()) {
                (Some(v), None, _) => format!("Minecraft {v} · {}", translate("Vanilla")).into(),
                (Some(v), Some(loader), Some(choice)) => {
                    format!("Minecraft {v} · {} {}", loader.name, choice.label()).into()
                }
                (None, _, _) if *loading => translate("Loading Minecraft versions…"),
                (None, _, _) => translate("Choose a Minecraft version"),
                _ => translate("Choose a loader version"),
            }
        } else {
            match (&state.project, state.choice()) {
                (Some(project), Some(choice)) => {
                    format!("{} · {}", project.name, choice.label()).into()
                }
                (Some(_), _) => translate("Choose a pack version"),
                _ => translate("Choose a modpack"),
            }
        };
        div()
            .id("creation-summary")
            .accessibility_id("creation-summary")
            .role(Role::Status)
            .aria_label(label.clone())
            .flex_1()
            .min_w_0()
            .text_size(px(12.))
            .text_color(color("window.mutedText"))
            .truncate()
            .child(label)
    }

    pub(in crate::workspace::view) fn creation_body(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Add {
            creation: state, ..
        }) = &self.dialog
        else {
            return div();
        };
        let compact = self.pane_size[0] < 780.
            || self.pane_size[1] < 480.
            || self.dialog_error.is_some() && self.pane_size[1] < 580.;
        let custom = state.source == "custom";
        let content = div()
            .id("dialog-body")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&state.body_scroll)
            .p_3()
            .pr_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(self.creation_identity(cx))
                    .when(custom, |body| body.child(self.creation_versions_panel(cx)))
                    .child(
                        card()
                            .when(!custom, |panel| {
                                panel.child(section_title(source_title(state.source)))
                            })
                            .child(self.creation_picker(state, false, cx)),
                    )
                    .child(
                        card()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .justify_between()
                                    .gap_2()
                                    .child(section_title(translate("Instance folder")))
                                    .child(self.creation_template_control(state, cx)),
                            )
                            .child(self.creation_root_control(state, cx)),
                    ),
            );
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .text_size(px(13.))
            .bg(color("window.settingsBackground"))
            .when(compact, |d| d.flex_col())
            .child(self.creation_navigation(state, compact, cx))
            .child(with_scrollbar(
                "creation-dialog-scrollbar",
                &state.body_scroll,
                content,
            ))
            .when(self.busy, |d| d.child(div().absolute().inset_0().occlude()))
    }

    fn creation_navigation(&self, state: &Creation, compact: bool, cx: &Context<Self>) -> Div {
        let mut nav = if compact {
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_1()
                .px_3()
                .pt_2()
        } else {
            theme::settings_sidebar()
                .w(px(169.))
                .p_2()
                .gap_1()
                .child(caption("Create from"))
        };
        for (id, label) in SOURCES {
            if id == "modrinth" && !compact {
                nav = nav.child(caption("Modpacks").mt_2());
            }
            let active = state.source == id;
            let artwork = if id == "custom" { "grass" } else { id };
            let row = div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .flex_none()
                .rounded(px(number("sidebar.rowRadius")))
                .px_2()
                .h(px(if compact { 28. } else { 35. }))
                .text_size(px(if compact { 12. } else { 13. }))
                .border_1()
                .border_color(gpui::transparent_black())
                .text_color(color(if compact {
                    "window.text"
                } else {
                    "sidebar.text"
                }))
                .when(active, |row| {
                    row.bg(color("sidebar.selection"))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |row| {
                    row.hover(|style| style.bg(color("window.hover")))
                })
                .when(!compact || self.pane_size[0] >= 680., |row| {
                    row.child(
                        self.creation_artwork(artwork, true)
                            .size(px(18.))
                            .flex_none(),
                    )
                })
                .child(label);
            nav = nav.child(self.creation_source_button(row, id, label, active, cx));
        }
        nav
    }

    pub(super) fn creation_source_button(
        &self,
        button: Stateful<Div>,
        id: &'static str,
        label: &'static str,
        active: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let button = button
            .accessibility_id(format!("creation-source/{id}"))
            .role(Role::Button)
            .aria_selected(active)
            .aria_label(if active {
                format!("{label}, {}", translate("selected"))
            } else {
                label.to_owned()
            });
        if self.busy {
            return disabled_control(button);
        }
        workspace_button_action(button, cx, move |this, _, cx| this.set_source(id, cx))
    }
}

fn source_title(source: &str) -> &'static str {
    SOURCES
        .iter()
        .find(|(id, _)| source == *id)
        .map_or("Modpacks", |(_, label)| label)
}

fn caption(text: &'static str) -> Div {
    div()
        .px_2()
        .py_1()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color("sidebar.mutedText"))
        .child(translate(text))
}
