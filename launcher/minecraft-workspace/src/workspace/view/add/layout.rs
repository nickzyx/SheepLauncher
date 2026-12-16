use super::*;
use crate::workspace::{
    creation::{archive_import::SOURCE as ARCHIVE_IMPORT, ftb_app::SOURCE as FTB_APP},
    editor,
    preferences::translate,
};

impl Workspace {
    fn creation_summary(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let Some(Dialog::Add {
            creation: state,
            version,
            loading,
            ..
        }) = self.creation_dialog()
        else {
            return None;
        };
        let label = if state.icon_picker.is_some() {
            translate("Choose an icon or cancel")
        } else if state.choosing_group {
            translate("Choose a group")
        } else if state.choosing_root {
            translate("Choose an instance folder")
        } else if state.editing_group && state.new_group.read(cx).value().trim().is_empty() {
            translate("Enter a group name")
        } else if state.roots.as_ref().is_some_and(Vec::is_empty) {
            translate("No instance folder available")
        } else if state.roots.is_none()
            || (!matches!(state.source, ARCHIVE_IMPORT | FTB_APP)
                && matches!(state.template, Template::Loading))
        {
            translate("Checking instance folders…")
        } else if state.source == ARCHIVE_IMPORT {
            return None;
        } else if state.source == FTB_APP {
            if state.ftb_app.selected(cx).is_some() {
                return None;
            }
            translate("Choose an FTB App instance")
        } else if state.fetching {
            translate("Loading…")
        } else if state.source == "custom" {
            match (version, &state.loader, state.choice()) {
                (Some(_), None, _) | (Some(_), Some(_), Some(_)) => return None,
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
        Some(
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
                .child(label),
        )
    }

    pub(in crate::workspace) fn creation_body(&self, cx: &Context<Self>) -> Stateful<Div> {
        let title = translate("Create Instance");
        let root = div()
            .id("creation-dialog")
            .accessibility_id("creation-dialog")
            .role(Role::Group)
            .aria_label(title.clone())
            .size_full()
            .flex();
        let Some(Dialog::Add {
            creation: state,
            version,
            ..
        }) = self.creation_dialog()
        else {
            return root;
        };
        let root = root.child(self.creation_navigation(state, cx));
        let draft = self.creation_window.as_ref().expect("creation window");
        if state.source == "curseforge" {
            return root.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .px_4()
                    .child(
                        div()
                            .h(px(48.))
                            .flex()
                            .items_center()
                            .child(self.creation_history(cx))
                            .child(
                                div()
                                    .h_full()
                                    .flex_1()
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.start_window_move()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .pb(px(48.))
                            .id("creation-curseforge-notice")
                            .accessibility_id("creation-curseforge-notice")
                            .role(Role::Status)
                            .aria_label(CURSEFORGE_NOTICE)
                            .child(CURSEFORGE_NOTICE),
                    ),
            );
        }
        let custom = state.source == "custom";
        let ftb_app = state.source == FTB_APP;
        let archive = state.source == ARCHIVE_IMPORT;
        let title = match state.source {
            ARCHIVE_IMPORT => translate("Import Instance"),
            FTB_APP => translate("Import from FTB App"),
            _ => title,
        };
        let content = div()
            .id("dialog-body")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&state.body_scroll)
            .px(px(20.))
            .pt(px(11.))
            .pb(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .when(archive, |body| {
                        body.child(self.creation_picker(state, false, cx))
                    })
                    .child(section("Instance", self.creation_identity(cx)))
                    .child(section(
                        "Instance Folder",
                        card()
                            .child(self.creation_root_control(state, cx))
                            .when(!ftb_app && !archive, |card| {
                                card.child(self.creation_template_control(state, cx))
                            }),
                    ))
                    .when(custom, |body| {
                        body.child(self.creation_versions_panel(cx))
                            .child(self.creation_loaders_panel(state, cx))
                    })
                    .when(!custom && !archive, |body| {
                        body.child(self.creation_picker(state, false, cx))
                    }),
            );
        let header = div()
            .h(px(48.))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .child(self.creation_history(cx))
            .child(
                div()
                    .flex_none()
                    .ml_1()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(15.))
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .px_2()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move())
                    .children(if draft.submitting && !archive {
                        let label = translate(if ftb_app {
                            "Importing instance…"
                        } else {
                            "Creating instance…"
                        });
                        Some(
                            div()
                                .id("creation-working")
                                .accessibility_id("creation-working")
                                .role(Role::Status)
                                .aria_label(label.clone())
                                .flex_1()
                                .child(label),
                        )
                    } else {
                        self.creation_summary(cx)
                    }),
            )
            .child(
                control(
                    match state.source {
                        ARCHIVE_IMPORT => "creation-import-cancel",
                        FTB_APP => "ftb-app-cancel",
                        _ => "close-dialog",
                    },
                    "Cancel",
                    !draft.submitting
                        || (archive
                            && (self.sheep.archive_download.is_some()
                                || self.archive_can_cancel_extraction())),
                )
                .on_workspace_action(cx, |this, window, cx| this.cancel_creation(window, cx)),
            )
            .child(
                button(
                    match state.source {
                        ARCHIVE_IMPORT => "creation-import-submit",
                        FTB_APP => "ftb-app-import",
                        _ => "confirm-dialog",
                    },
                    if ftb_app || archive {
                        "Import Instance"
                    } else {
                        "Create Instance"
                    },
                    !self.busy && state.ready(version.as_deref(), cx),
                    Style::Primary,
                )
                .on_workspace_action(cx, |this, _, cx| this.submit_creation(cx)),
            );
        root.child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    with_scrollbar("creation-dialog-scrollbar", &state.body_scroll, content)
                        .when(self.busy, |d| d.child(div().absolute().inset_0().occlude())),
                )
                .when_some(draft.error.as_ref(), |body, error| {
                    body.child(
                        error_box(error)
                            .id("creation-error")
                            .accessibility_id("creation-error")
                            .role(Role::Alert)
                            .aria_label(error.clone())
                            .a11y_synthetic_children(|tree| {
                                tree.parent_node().set_live(accesskit::Live::Assertive);
                            }),
                    )
                }),
        )
    }

    fn creation_history(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(29.))
            .rounded_full()
            .border_1()
            .border_color(color("controls.divider"))
            .bg(color("controls.navigation"))
            .children([false, true].map(|forward| {
                let (id, title, icon) = if forward {
                    ("creation-forward", "Forward", "chevron-right")
                } else {
                    ("creation-back", "Back", "chevron-left")
                };
                let enabled = !self.busy
                    && self
                        .creation_window
                        .as_ref()
                        .is_some_and(|draft| draft.can_navigate(forward));
                let button = div()
                    .id(id)
                    .accessibility_id(id)
                    .aria_label(translate(title))
                    .role(Role::Button)
                    .w(px(29.))
                    .h_full()
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .flex()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .child(glyph(icon, color("controls.text").into()).size(px(14.)));
                if !enabled {
                    return disabled_control(
                        button.opacity(crate::workspace::theme::DISABLED_OPACITY),
                    );
                }
                workspace_button_action(
                    button.hover(|s| s.bg(color("controls.navHover"))),
                    cx,
                    move |this, _, cx| {
                        this.navigate_creation(forward, cx);
                    },
                )
            }))
    }

    fn creation_navigation(&self, state: &Creation, cx: &Context<Self>) -> Div {
        let mut nav = theme::settings_sidebar()
            .child(
                div()
                    .h(px(50.))
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
            )
            .child(caption("Create From"));
        for (id, label) in SOURCES {
            if id == "modrinth" {
                nav = nav.child(caption("Modpacks").mt_2());
            }
            let active = state.source == id;
            let artwork = match id {
                "custom" => "grass",
                FTB_APP => "ftb",
                _ => id,
            };
            let row = div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .flex_none()
                .rounded(px(number("sidebar.rowRadius")))
                .mx_2()
                .px_2()
                .h(px(34.))
                .border_1()
                .border_color(gpui::transparent_black())
                .text_color(color(if active {
                    "sidebar.text"
                } else {
                    "sidebar.mutedText"
                }))
                .when(active, |row| {
                    row.bg(color("sidebar.selection"))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |row| {
                    row.hover(|style| style.bg(color("window.hover")))
                })
                .child(if id == ARCHIVE_IMPORT {
                    glyph("download", color("sidebar.mutedText").into())
                        .size(px(18.))
                        .flex_none()
                        .into_any_element()
                } else {
                    self.creation_source_artwork(artwork)
                        .size(px(18.))
                        .flex_none()
                        .into_any_element()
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
        workspace_button_action(button, cx, move |this, window, cx| {
            if !active {
                this.record_creation_navigation(cx);
                this.set_source(id, cx);
                if id == ARCHIVE_IMPORT
                    && this.creation_window.is_none()
                    && let Some(Dialog::Add { creation, .. }) = this.creation_dialog()
                {
                    window.focus(&creation.archive_import.input.read(cx).focus_handle(), cx);
                }
            }
        })
    }
}

pub(super) fn section(title: impl Into<SharedString>, content: impl IntoElement) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap_3()
        .child(editor::section_title(title))
        .child(content)
}

fn caption(text: &'static str) -> Div {
    div()
        .px_4()
        .py_1()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color("sidebar.mutedText"))
        .child(translate(text))
}
