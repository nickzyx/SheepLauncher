mod custom;
mod identity;
mod layout;
use super::*;
use crate::workspace::creation::{
    CURSEFORGE_NOTICE, Creation, FILTERS, Project, SOURCES, Template, pack_sorts,
};

impl Workspace {
    pub(in crate::workspace) fn creation_template_control(
        &self,
        state: &Creation,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = "creation-use-template";
        let label = "Use instance template";
        let checked = matches!(state.template, Template::Ready(true));
        let enabled = matches!(state.template, Template::Ready(_)) && !self.busy;
        let mut checkbox = toggle(id, label, checked, enabled);
        checkbox.element = checkbox
            .element
            .accessibility_id(id)
            .role(Role::CheckBox)
            .aria_label(super::super::preferences::translate(label))
            .aria_toggled(toggled(checked))
            .rounded(px(4.))
            .border_1()
            .border_color(gpui::transparent_black());
        if !enabled {
            let reason = match state.template {
                Template::Loading => "Checking the configured template…",
                Template::Unavailable => "The configured template is unavailable.",
                Template::Ready(_) => "Creating instance…",
            };
            return disabled_control(checkbox.visual().aria_description(reason));
        }
        checkbox.on_workspace_action(cx, |workspace, _, cx| {
            if let Some(Dialog::Add { creation, .. }) = &mut workspace.dialog
                && let Template::Ready(checked) = &mut creation.template
            {
                *checked = !*checked;
                cx.notify();
            }
        })
    }

    pub(in crate::workspace) fn creation_root_control(
        &self,
        state: &Creation,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = "creation-root";
        let title = super::super::preferences::translate("Instance folder");
        let group = div()
            .id(id)
            .accessibility_id(id)
            .role(Role::RadioGroup)
            .aria_label(title.clone())
            .flex()
            .flex_col()
            .gap_1()
            .when(self.has_palette_form(), |d| d.child(title));
        let Some(roots) = state.roots.as_ref().filter(|roots| !roots.is_empty()) else {
            let message = super::super::preferences::translate(if state.roots.is_some() {
                "No configured instance folder is available."
            } else {
                "Loading instance folders…"
            });
            return group.child(
                div()
                    .id("creation-root-status")
                    .accessibility_id("creation-root-status")
                    .role(Role::Status)
                    .aria_label(message.clone())
                    .child(message),
            );
        };
        group.children(roots.iter().enumerate().map(|(index, root)| {
            let selected = index == state.selected_root;
            let id = format!("creation-root/{index}");
            let label = if root.primary {
                format!(
                    "{} ({})",
                    super::super::preferences::translate("Default"),
                    root.path
                )
            } else {
                root.path.clone()
            };
            let row = radio(id, label, selected);
            if self.busy {
                return disabled_control(row);
            }
            workspace_button_action(row, cx, move |workspace, _, cx| {
                if let Some(Dialog::Add { creation, .. }) = &mut workspace.dialog {
                    creation.selected_root = index;
                    cx.notify();
                }
            })
        }))
    }
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(10.))
        .border_1()
        .border_color(color("controls.divider"))
        .bg(color("controls.card"))
}

fn toggled(checked: bool) -> gpui::Toggled {
    if checked {
        gpui::Toggled::True
    } else {
        gpui::Toggled::False
    }
}

fn radio(id: String, label: impl Into<SharedString>, checked: bool) -> Stateful<Div> {
    pick(id.clone(), label, checked)
        .accessibility_id(id)
        .role(Role::RadioButton)
        .aria_toggled(toggled(checked))
}

fn pick(id: impl Into<ElementId>, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .min_w_0()
        .rounded(px(6.))
        .px_2()
        .py_1()
        .cursor_pointer()
        .border_1()
        .border_color(color(if active {
            "window.accent"
        } else {
            "window.border"
        }))
        .bg(color(if active {
            "window.selection"
        } else {
            "window.control"
        }))
        .when(active, |s| {
            s.text_color(color("window.accentText"))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!active, |s| s.hover(|s| s.bg(color("window.hover"))))
        .child(div().min_w_0().truncate().child(label))
}

impl Workspace {
    pub(in crate::workspace) fn pack_search_enter(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Dialog::Add { creation, .. }) = &self.dialog else {
            return false;
        };
        let Some(input) = creation.focused_pack_input(window, cx) else {
            return false;
        };
        if creation.project.is_some() || matches!(creation.source, "custom" | "curseforge") {
            return false;
        }
        if !input.read(cx).is_composing() {
            self.search_packs(0, cx);
        }
        true
    }

    pub(in crate::workspace) fn creation_sources(
        &self,
        state: &Creation,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .text_size(px(12.))
            .children(SOURCES.into_iter().map(|(id, label)| {
                let active = state.source == id;
                self.creation_source_button(pick(id, label, active), id, label, active, cx)
            }))
    }

    fn pack_search_options(&self, state: &Creation, cx: &Context<Self>) -> Div {
        let enabled = !self.busy && !state.fetching;
        let choices = pack_sorts(state.source);
        let mut options = div().flex().flex_col().gap_1().text_size(px(12.));
        if !choices.is_empty() {
            let sort = div()
                .id("pack-sort")
                .accessibility_id("pack-sort")
                .role(Role::RadioGroup)
                .aria_label("Sort modpacks by")
                .flex()
                .items_center()
                .flex_wrap()
                .gap_1()
                .child(div().mr_1().child("Sort by"))
                .children(choices.iter().map(|&(key, label)| {
                    let id = format!("pack-sort/{key}");
                    let checked = key == state.pack_sort;
                    let chip = radio(id, label, checked);
                    if !enabled {
                        return disabled_control(chip.opacity(0.52));
                    }
                    workspace_button_action(chip, cx, move |this, _, cx| {
                        if let Some(Dialog::Add { creation, .. }) = &mut this.dialog
                            && !this.busy
                            && !creation.fetching
                            && creation.project.is_none()
                            && pack_sorts(creation.source).iter().any(|&(id, _)| id == key)
                        {
                            creation.pack_sort = key;
                            this.search_packs(0, cx);
                        }
                    })
                }));
            options = options.child(sort);
        }
        if state.source == "modrinth" {
            options = options.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_wrap()
                    .children(
                        state
                            .pack_filters
                            .iter()
                            .map(|field| div().min_w(px(126.)).flex_1().child(field.clone())),
                    )
                    .child(
                        control("pack-reset-filters", "Reset filters", enabled)
                            .on_workspace_action(cx, |this, _, cx| {
                                if let Some(Dialog::Add { creation, .. }) = &mut this.dialog
                                    && !this.busy
                                    && !creation.fetching
                                    && creation.source == "modrinth"
                                {
                                    creation.clear_pack_filters(cx);
                                    this.search_packs(0, cx);
                                }
                            }),
                    ),
            );
        }
        options
    }

    fn pack_details(
        &self,
        state: &Creation,
        project: &Project,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        let mut details = div().flex().flex_col().gap_1();
        let links = [
            ("project", "Project"),
            ("wiki", "Wiki"),
            ("source", "Source"),
            ("issues", "Issues"),
            ("discord", "Discord"),
        ];
        let actions = links
            .into_iter()
            .filter_map(|(key, label)| {
                let url = url::Url::parse(project.links.get(key)?).ok()?;
                if url.scheme() != "https"
                    || url.host().is_none()
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return None;
                }
                let id = format!("pack-link/{key}");
                let link = pick(id.clone(), label, false)
                    .accessibility_id(id)
                    .role(Role::Link)
                    .aria_description(url.to_string())
                    .text_color(color("window.accent"));
                Some(if self.busy {
                    disabled_control(link)
                } else {
                    workspace_button_action(link, cx, move |_, _, cx| cx.open_url(url.as_str()))
                })
            })
            .collect::<Vec<_>>();
        if !actions.is_empty() {
            details = details.child(div().flex().flex_wrap().gap_1().children(actions));
        }
        if !project.description.is_empty() {
            let text = div()
                .id("pack-description")
                .accessibility_id("pack-description")
                .role(Role::Label)
                .aria_label(project.description.clone())
                .text_color(color("window.mutedText"))
                .max_h(px(if compact { 68. } else { 110. }))
                .pr_3()
                .overflow_y_scroll()
                .track_scroll(&state.description_scroll)
                .child(project.description.clone());
            details = details.child(
                with_scrollbar("pack-details-scroll", &state.description_scroll, text).flex_none(),
            );
        }
        details
    }

    pub(in crate::workspace) fn creation_picker(
        &self,
        state: &Creation,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        let mut body = div().flex().flex_col().gap_2().text_size(px(13.));
        if state.source == "curseforge" {
            return body.child(
                div()
                    .id("creation-curseforge-notice")
                    .accessibility_id("creation-curseforge-notice")
                    .role(Role::Status)
                    .aria_label(CURSEFORGE_NOTICE)
                    .py_3()
                    .text_color(color("window.mutedText"))
                    .child(CURSEFORGE_NOTICE),
            );
        }
        let custom = state.source == "custom";
        let can_search = !self.busy && !state.fetching;
        if custom {
            body = body.child(self.loader_choices(state, cx));
            if state.loader.is_none() {
                return body;
            }
        } else if let Some(project) = &state.project {
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            control("back-to-projects", "Results", !self.busy)
                                .on_workspace_action(cx, |this, _, cx| {
                                    this.choose_project(None, cx)
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(project.name.clone()),
                        ),
                )
                .child(self.pack_details(state, project, compact, cx));
        } else {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().min_w_0().flex_1().child(state.search.clone()))
                    .child(
                        control("search-packs", "Search", can_search)
                            .on_workspace_action(cx, |this, _, cx| this.search_packs(0, cx)),
                    )
                    .when(!state.previous.is_empty() || state.next.is_some(), |bar| {
                        bar.child(
                            control(
                                "previous-packs",
                                "Previous",
                                can_search && !state.previous.is_empty(),
                            )
                            .on_workspace_action(cx, |this, _, cx| this.search_packs(-1, cx)),
                        )
                        .child(
                            control("next-packs", "Next", can_search && state.next.is_some())
                                .on_workspace_action(cx, |this, _, cx| this.search_packs(1, cx)),
                        )
                    }),
            );
            if !pack_sorts(state.source).is_empty() {
                body = body.child(self.pack_search_options(state, cx));
            }
            if !state.projects.is_empty() {
                let rows = div()
                    .id("pack-results")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pr_3()
                    .overflow_y_scroll()
                    .track_scroll(&state.results_scroll)
                    .max_h(px(if compact { 172. } else { 300. }))
                    .children(state.projects.iter().enumerate().map(|(index, project)| {
                        let project = project.clone();
                        let row = div()
                            .id(("pack", index))
                            .accessibility_id(format!("pack-result/{index}"))
                            .role(Role::Button)
                            .aria_label(project.name.clone())
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_2()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(color("controls.divider"))
                            .bg(color("window.surface"))
                            .hover(|s| s.bg(color("window.hover")))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(project.name.clone()),
                                    )
                                    .when(!project.description.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(color("window.mutedText"))
                                                .truncate()
                                                .child(project.description.clone()),
                                        )
                                    }),
                            )
                            .child(
                                glyph("chevron-right", color("window.mutedText").into())
                                    .size(px(14.))
                                    .flex_none(),
                            );
                        if self.busy {
                            return disabled_control(row);
                        }
                        workspace_button_action(row, cx, move |this, _, cx| {
                            this.choose_project(Some(project.clone()), cx)
                        })
                    }));
                body = body
                    .child(with_scrollbar("pack-scroll", &state.results_scroll, rows).flex_none());
            }
        }
        if custom || state.project.is_some() {
            let label = if custom {
                "Loader version"
            } else {
                "Pack version"
            };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().min_w_0().truncate().child(match state.choice() {
                        Some(v) => format!("{label} · {}", v.label()),
                        None => label.to_owned(),
                    }))
                    .child(
                        control(
                            "refresh-choices",
                            "Refresh",
                            can_search
                                && (!custom
                                    || matches!(
                                        &self.dialog,
                                        Some(Dialog::Add {
                                            version: Some(_),
                                            ..
                                        })
                                    )),
                        )
                        .on_workspace_action(cx, |this, _, cx| this.fetch_choices(true, cx)),
                    ),
            );
            if !state.choices.is_empty() {
                let count = state.choices.len();
                let rows = gpui::uniform_list(
                    "creation-choices",
                    count,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        let Some(Dialog::Add { creation, .. }) = &this.dialog else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|i| {
                                let choice = creation.choices.get(i)?;
                                let label = if choice.recommended {
                                    format!("{}  ·  Recommended", choice.label())
                                } else {
                                    choice.label().to_owned()
                                };
                                let selected = creation.selected == Some(i);
                                let prefix = if creation.source == "custom" {
                                    "creation-loader-version"
                                } else {
                                    "pack-version"
                                };
                                let row = radio(format!("{prefix}/{i}"), label, selected)
                                    .w_full()
                                    .h(px(29.));
                                let choose =
                                    move |this: &mut Workspace, cx: &mut Context<Workspace>| {
                                        if !this.busy
                                            && let Some(Dialog::Add { creation, .. }) =
                                                &mut this.dialog
                                            && i < creation.choices.len()
                                        {
                                            creation.selected = Some(i);
                                            this.dialog_error = None;
                                            cx.notify();
                                        }
                                    };
                                if this.busy {
                                    return Some(disabled_control(row));
                                }
                                Some(workspace_button_action(row, cx, move |this, _, cx| {
                                    choose(this, cx)
                                }))
                            })
                            .collect()
                    }),
                )
                .track_scroll(&state.choice_scroll)
                .w_full()
                .h(px(
                    29. * count.min(if compact || custom { 4 } else { 9 }) as f32
                ));
                body = body.child(
                    with_scrollbar(
                        "choices-scroll",
                        &state.choice_scroll.0.borrow().base_handle,
                        rows,
                    )
                    .flex_none(),
                );
            }
        }
        let status = if state.fetching {
            Some("Loading…")
        } else {
            state.message.as_deref()
        };
        body.when_some(status, |b, msg| {
            let id = if custom {
                "creation-loader-status"
            } else {
                "pack-status"
            };
            b.child(
                div()
                    .id(id)
                    .accessibility_id(id)
                    .role(Role::Status)
                    .aria_label(msg.to_owned())
                    .text_color(color("window.mutedText"))
                    .child(msg.to_owned()),
            )
        })
    }
}
