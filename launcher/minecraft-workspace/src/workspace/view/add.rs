use super::*;
use crate::workspace::creation::{CURSEFORGE_NOTICE, Creation, FILTERS, SOURCES, Template};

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
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            });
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
            .child(title);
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
            let row = pick(id.clone(), label, selected)
                .accessibility_id(id)
                .role(Role::RadioButton)
                .aria_toggled(if selected {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                });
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

    pub(in crate::workspace) fn creation_body(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Add {
            name,
            creation: state,
            group,
            versions,
            loading,
            ..
        }) = &self.dialog
        else {
            return div();
        };
        let ready = !self.busy;
        let top = div()
            .flex()
            .items_center()
            .gap_2()
            .child(field("Name", name.clone()))
            .child(
                control("reset-instance-name", "Reset", ready).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(Dialog::Add { name, .. }) = &this.dialog {
                            name.update(cx, |n, cx| n.set_value(String::new(), cx));
                        }
                    },
                )),
            )
            .child(field(
                "Group",
                self.add_group_control(
                    if state.editing_group {
                        Some("New Group…")
                    } else {
                        group.as_deref()
                    },
                    ready,
                    cx,
                ),
            ));
        let visible = versions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| state.includes(r).then_some(i))
            .collect();
        let panel = form()
            .child(self.add_version_control(visible, *loading, &state.vanilla_scroll, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(FILTERS.iter().enumerate().map(|(i, (id, label))| {
                        toggle(id, label, state.filters[i], ready).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(Dialog::Add {
                                    creation,
                                    versions,
                                    version,
                                    ..
                                }) = &mut this.dialog
                                {
                                    creation.filters[i] = !creation.filters[i];
                                    creation
                                        .vanilla_scroll
                                        .0
                                        .borrow()
                                        .base_handle
                                        .set_offset(Default::default());
                                    creation.correct_version(versions, version);
                                    this.update_creation_name(cx);
                                    cx.notify();
                                }
                            },
                        ))
                    })),
            );
        form()
            .relative()
            .child(top)
            .child(self.creation_icon_control(state, cx))
            .child(self.creation_template_control(state, cx))
            .child(self.creation_root_control(state, cx))
            .when(state.editing_group, |form| {
                form.child(field("New group", state.new_group.clone()))
            })
            .child(separator())
            .child(self.creation_sources(state, cx))
            .when(state.source == "custom", |v| v.child(panel))
            .child(self.creation_picker(state, false, cx))
            .when(!ready, |body| {
                body.child(div().absolute().inset_0().occlude())
            })
    }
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
            "window.hover"
        } else {
            "window.surface"
        }))
        .hover(|s| s.bg(color("window.hover")))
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
        let input = creation.search.read(cx);
        if creation.project.is_some()
            || matches!(creation.source, "custom" | "curseforge")
            || !input.focus_handle().is_focused(window)
        {
            return false;
        }
        if !input.is_composing() {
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
                let button = pick(id, label, state.source == id)
                    .accessibility_id(format!("creation-source/{id}"))
                    .aria_selected(state.source == id)
                    .when(state.source == id, |button| {
                        button.aria_label(format!("{label}, {}", super::super::preferences::translate("selected")))
                    });
                if self.busy {
                    return disabled_control(button);
                }
                workspace_button_action(button, cx, move |this, _, cx| this.set_source(id, cx))
            }))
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
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        div()
                            .mr_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Mod loader"),
                    )
                    .child(
                        pick("loader-none", "None", state.loader.is_none())
                            .on_click(cx.listener(|this, _, _, cx| this.set_loader(None, cx))),
                    )
                    .children(state.loaders.iter().enumerate().map(|(i, loader)| {
                        let selected = state
                            .loader
                            .as_ref()
                            .is_some_and(|current| current.uid == loader.uid);
                        let loader = loader.clone();
                        pick(("loader", i), loader.name.clone(), selected).on_click(cx.listener(
                            move |this, _, _, cx| this.set_loader(Some(loader.clone()), cx),
                        ))
                    })),
            );
            if state.loader.is_none() {
                return body;
            }
        } else if let Some(project) = &state.project {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        control("back-to-projects", "Results", !self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_project(None, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(project.name.clone()),
                    ),
            );
        } else {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().min_w_0().flex_1().child(state.search.clone()))
                    .child(
                        control("search-packs", "Search", can_search)
                            .on_click(cx.listener(|this, _, _, cx| this.search_packs(0, cx))),
                    )
                    .when(!state.previous.is_empty() || state.next.is_some(), |bar| {
                        bar.child(
                            control(
                                "previous-packs",
                                "Previous",
                                can_search && !state.previous.is_empty(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.search_packs(-1, cx))),
                        )
                        .child(
                            control("next-packs", "Next", can_search && state.next.is_some())
                                .on_click(cx.listener(|this, _, _, cx| this.search_packs(1, cx))),
                        )
                    }),
            );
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
                        div()
                            .id(("pack", index))
                            .role(Role::Button)
                            .aria_label(project.name.clone())
                            .flex()
                            .flex_none()
                            .flex_col()
                            .gap_1()
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .hover(|s| s.bg(color("window.hover")))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(project.name.clone()),
                            )
                            .when(!project.description.is_empty(), |row| {
                                row.child(
                                    div()
                                        .text_color(color("window.mutedText"))
                                        .truncate()
                                        .child(project.description.clone()),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_project(Some(project.clone()), cx)
                            }))
                    }));
                body = body.child(with_scrollbar("pack-scroll", &state.results_scroll, rows));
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
                        control("refresh-choices", "Refresh", can_search)
                            .on_click(cx.listener(|this, _, _, cx| this.fetch_choices(true, cx))),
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
                                Some(
                                    pick(
                                        ("creation-version", i),
                                        label,
                                        creation.selected == Some(i),
                                    )
                                    .w_full()
                                    .h(px(29.))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if !this.busy
                                                && let Some(Dialog::Add { creation, .. }) =
                                                    &mut this.dialog
                                                && i < creation.choices.len()
                                            {
                                                creation.selected = Some(i);
                                                this.dialog_error = None;
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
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
        body.when(state.fetching, |b| {
            b.child(
                div()
                    .text_color(color("window.mutedText"))
                    .child("Loading…"),
            )
        })
        .when_some(state.message.clone(), |b, msg| {
            b.child(div().text_color(color("window.mutedText")).child(msg))
        })
    }
}
