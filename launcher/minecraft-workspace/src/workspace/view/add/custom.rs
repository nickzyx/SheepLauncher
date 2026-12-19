use super::*;
use crate::{backend::Release, workspace::preferences::translate};

const OPTIONS_WIDTH: f32 = 144.;

fn filtered_versions(
    state: &Creation,
    versions: &[Release],
    cx: &Context<Workspace>,
) -> Vec<usize> {
    let query = state.version_search.read(cx).value().trim().to_lowercase();
    versions
        .iter()
        .enumerate()
        .filter(|(_, release)| state.includes(release) && release.matches_filter(&query))
        .map(|(index, _)| index)
        .collect()
}

impl Workspace {
    fn creation_version_list_height(&self) -> Pixels {
        if self.creation_size()[1] < 660. {
            px(112.)
        } else {
            px(140.)
        }
    }

    pub(in crate::workspace) fn creation_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.busy || self.creation_window.is_none() {
            return false;
        }
        let Some(Dialog::Add {
            creation,
            versions,
            name,
            ..
        }) = self.creation_dialog_mut()
        else {
            return false;
        };
        if creation.choosing_group && event.keystroke.key == "escape" {
            creation.choosing_group = false;
            window.focus(&name.read(cx).focus_handle(), cx);
            cx.notify();
            return true;
        }
        if creation.source == "custom"
            && event.keystroke.key == "enter"
            && creation
                .version_search
                .read(cx)
                .focus_handle()
                .is_focused(window)
        {
            if !creation.version_search.read(cx).is_composing()
                && let Some(index) = filtered_versions(creation, versions, cx).first()
            {
                let version = versions[*index].version.clone();
                self.choose_creation_version(&version, cx);
            }
            return true;
        }
        false
    }

    fn choose_creation_version(&mut self, selected: &str, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(Dialog::Add { version, .. }) = self.creation_dialog_mut()
        {
            *version = Some(selected.to_owned());
            self.update_creation_name(cx);
            self.clear_creation_error();
            cx.notify();
        }
    }

    pub(super) fn creation_versions_panel(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Add {
            versions,
            version,
            loading,
            creation,
            ..
        }) = self.creation_dialog()
        else {
            return div();
        };
        let filtered = filtered_versions(creation, versions, cx);
        let count = filtered.len();
        let searching = !creation.version_search.read(cx).value().trim().is_empty();
        let hidden = version
            .as_ref()
            .is_some_and(|v| !filtered.iter().any(|&i| &versions[i].version == v));
        let status = if count == 0 {
            Some(translate(if *loading {
                "Loading Minecraft versions…"
            } else if searching {
                "No versions match your search."
            } else {
                "No versions match the selected filters."
            }))
        } else if hidden {
            Some(translate("The selected version is outside these results."))
        } else {
            None
        };
        let filters = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .w(px(OPTIONS_WIDTH))
            .pt_1()
            .text_size(px(13.))
            .children(FILTERS.iter().enumerate().map(|(i, &(kind, label))| {
                let checked = creation.filters[i];
                let mut checkbox = toggle(kind, label, checked, !self.busy);
                checkbox.element = checkbox
                    .element
                    .accessibility_id(format!("creation-filter/{kind}"))
                    .role(Role::CheckBox)
                    .aria_label(translate(label))
                    .aria_toggled(toggled(checked))
                    .flex_none()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .rounded(px(4.));
                if self.busy {
                    return disabled_control(checkbox.visual());
                }
                checkbox.on_workspace_action(cx, move |this, _, cx| {
                    if let Some(Dialog::Add {
                        creation,
                        versions,
                        version,
                        ..
                    }) = this.creation_dialog_mut()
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
                })
            }));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(creation.version_search.clone()),
            )
            .child(crate::workspace::table::padding_button(
                "create-minecraft-versions",
                cx,
            ))
            .child(
                refresh_button("refresh-minecraft-versions", *loading, !self.busy)
                    .on_workspace_action(cx, |this, _, cx| this.load_instance_versions(true, cx)),
            );
        let height = self.creation_version_list_height();
        let results = div()
            .flex()
            .flex_col()
            .flex_none()
            .min_h(height + px(30.))
            .when(count == 0, |d| d.items_center().justify_center())
            .when(count > 0, |panel| {
                panel.child(version_list::table(
                    count,
                    height,
                    Some(&creation.vanilla_scroll),
                    cx,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let Some(Dialog::Add {
                            versions, version, ..
                        }) = this.creation_dialog()
                        else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|index| versions.get(*filtered.get(index)?))
                            .map(|release| {
                                version_list::row(
                                    release,
                                    version.as_ref() == Some(&release.version),
                                    !this.busy,
                                    cx,
                                    |this, _, cx, selected| {
                                        this.choose_creation_version(selected, cx)
                                    },
                                )
                                .when(this.busy, disabled_control)
                            })
                            .collect()
                    }),
                ))
            });
        let mut notice = status.map(|text| {
            div()
                .id("creation-versions-status")
                .accessibility_id("creation-versions-status")
                .role(Role::Status)
                .aria_label(text.clone())
                .text_color(color("window.mutedText"))
                .child(text)
        });
        let feedback = self.creation_catalog_feedback("creation-version-catalog-feedback");
        let list = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .flex_1()
            .child(header)
            .child(results.when(count == 0, |d| d.children(notice.take())))
            .child(
                div()
                    .min_h(px(18.))
                    .text_size(px(12.))
                    .children(notice)
                    .children(feedback),
            );
        layout::section(
            "Minecraft Version",
            card().child(div().flex().gap_4().child(list).child(filters)),
        )
    }

    pub(super) fn creation_loaders_panel(&self, state: &Creation, cx: &Context<Self>) -> Div {
        let has_game = matches!(
            self.creation_dialog(),
            Some(Dialog::Add {
                version: Some(_),
                ..
            })
        );
        let header = div().flex().h(px(30.)).items_center().justify_end().when(
            state.loader.is_some(),
            |bar| {
                bar.gap_2()
                    .child(crate::workspace::table::padding_button(
                        "creation-loader-versions",
                        cx,
                    ))
                    .child(
                        refresh_button("refresh-choices", state.fetching, !self.busy && has_game)
                            .on_workspace_action(cx, |this, _, cx| this.fetch_choices(true, cx)),
                    )
            },
        );
        let status = if state.fetching {
            Some(translate("Loading…"))
        } else if state.loader.is_none() {
            Some(translate("No mod loader is selected."))
        } else if !has_game {
            Some(translate("Choose a Minecraft version."))
        } else {
            state.message.clone().map(SharedString::from)
        };
        let mut notice = status.map(|label| {
            div()
                .id("creation-loader-status")
                .accessibility_id("creation-loader-status")
                .role(Role::Status)
                .aria_label(label.clone())
                .text_color(color("window.mutedText"))
                .child(label)
        });
        let count = state.choices.len();
        let height = self.creation_version_list_height();
        let results = div()
            .flex()
            .flex_col()
            .flex_none()
            .min_h(height + px(30.))
            .when(count == 0, |panel| {
                panel
                    .items_center()
                    .justify_center()
                    .children(notice.take())
            })
            .when(count > 0, |panel| {
                panel.child(version_list::table_with_ids(
                    "creation-loader-version-rows",
                    "creation-loader-version-scrollbar",
                    count,
                    height,
                    Some(&state.choice_scroll),
                    cx,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        let Some(Dialog::Add { creation, .. }) = this.creation_dialog() else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|i| {
                                let choice = creation.choices.get(i)?;
                                let release = Release {
                                    version: choice.label().to_owned(),
                                    release_time: if choice.release_time.is_empty() {
                                        "—".to_owned()
                                    } else {
                                        choice.release_time.clone()
                                    },
                                    kind: choice.kind.clone(),
                                    recommended: choice.recommended,
                                };
                                let row = version_list::table_row(
                                    format!("creation-loader-version/{i}").into(),
                                    &release,
                                    creation.selected == Some(i),
                                    !this.busy,
                                    cx,
                                );
                                Some(if this.busy {
                                    disabled_control(row)
                                } else {
                                    workspace_button_action(row, cx, move |this, _, cx| {
                                        this.select_creation_choice(i, cx)
                                    })
                                })
                            })
                            .collect()
                    }),
                ))
            });
        let list = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .flex_1()
            .child(header)
            .child(results)
            .child(div().min_h(px(18.)).text_size(px(12.)).children(notice));
        layout::section(
            "Mod Loader",
            card().child(
                div()
                    .flex()
                    .gap_4()
                    .child(list)
                    .child(self.loader_choices(state, cx)),
            ),
        )
    }

    pub(super) fn loader_choices(&self, state: &Creation, cx: &Context<Self>) -> Stateful<Div> {
        let choices = std::iter::once(None)
            .chain(state.loaders.iter().map(Some))
            .map(|loader| {
                let selected = loader.map(|l| &l.uid) == state.loader.as_ref().map(|l| &l.uid);
                let (key, label) =
                    loader.map_or(("none", "None"), |l| (l.uid.as_str(), l.name.as_str()));
                let row = radio(
                    format!("creation-loader/{key}"),
                    label.to_owned(),
                    selected,
                    crate::icons::loader_icon(key),
                );
                if self.busy {
                    return disabled_control(row);
                }
                let loader = loader.cloned();
                workspace_button_action(row, cx, move |this, _, cx| {
                    this.set_loader(loader.clone(), cx)
                })
            });
        let compact = self.creation_window.is_none();
        div()
            .id("creation-loaders")
            .accessibility_id("creation-loaders")
            .role(Role::RadioGroup)
            .aria_label(translate("Mod Loader"))
            .flex()
            .flex_col()
            .gap_2()
            .when(compact, |panel| {
                panel.child(section_title(translate("Mod Loader")))
            })
            .when(!compact, |panel| panel.flex_none().w(px(OPTIONS_WIDTH)))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .when(compact, |rows| rows.items_center().flex_wrap())
                    .when(!compact, |rows| rows.flex_col())
                    .children(choices),
            )
    }
}
