use super::*;
use crate::{backend::Release, workspace::preferences::translate};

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
    pub(in crate::workspace::view) fn creation_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.busy || self.palette.is_some() {
            return false;
        }
        let Some(Dialog::Add {
            creation,
            versions,
            name,
            ..
        }) = &mut self.dialog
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
            && let Some(Dialog::Add { version, .. }) = &mut self.dialog
        {
            *version = Some(selected.to_owned());
            self.update_creation_name(cx);
            self.dialog_error = None;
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
        }) = &self.dialog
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
            .items_center()
            .flex_wrap()
            .gap_2()
            .text_size(px(12.))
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
                })
            }));
        let narrow = self.pane_size[0] < 530.;
        let header = div()
            .flex()
            .gap_2()
            .when(narrow, |d| d.flex_col())
            .when(!narrow, |d| d.items_center())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(section_title(translate("Minecraft version"))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .when(narrow, |d| d.flex_1())
                            .when(!narrow, |d| d.w(px(164.)))
                            .min_w_0()
                            .child(creation.version_search.clone()),
                    )
                    .child(
                        control(
                            "refresh-minecraft-versions",
                            if *loading { "Refreshing…" } else { "Refresh" },
                            !self.busy && !loading,
                        )
                        .on_workspace_action(cx, |this, _, cx| {
                            this.load_instance_versions(true, cx)
                        }),
                    ),
            );
        card()
            .child(header)
            .child(filters)
            .when(count > 0, |panel| {
                let height = if creation.loader.is_some() || self.pane_size[1] < 650. {
                    112.
                } else {
                    168.
                };
                panel.child(version_list::table(
                    count,
                    px(height),
                    Some(&creation.vanilla_scroll),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let Some(Dialog::Add {
                            versions, version, ..
                        }) = &this.dialog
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
            })
            .when_some(status, |panel, text| {
                panel.child(
                    div()
                        .id("creation-versions-status")
                        .accessibility_id("creation-versions-status")
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .text_color(color("window.mutedText"))
                        .child(text),
                )
            })
            .children(self.creation_catalog_feedback("creation-version-catalog-feedback"))
    }

    pub(super) fn loader_choices(&self, state: &Creation, cx: &Context<Self>) -> Stateful<Div> {
        let choices = std::iter::once(None)
            .chain(state.loaders.iter().map(Some))
            .map(|loader| {
                let selected = loader.map(|l| &l.uid) == state.loader.as_ref().map(|l| &l.uid);
                let (key, label) =
                    loader.map_or(("none", "None"), |l| (l.uid.as_str(), l.name.as_str()));
                let row = radio(format!("creation-loader/{key}"), label.to_owned(), selected);
                if self.busy {
                    return disabled_control(row);
                }
                let loader = loader.cloned();
                workspace_button_action(row, cx, move |this, _, cx| {
                    this.set_loader(loader.clone(), cx)
                })
            });
        div()
            .id("creation-loaders")
            .accessibility_id("creation-loaders")
            .role(Role::RadioGroup)
            .aria_label(translate("Mod loader"))
            .flex()
            .flex_col()
            .gap_2()
            .child(section_title(translate("Mod loader")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .children(choices),
            )
    }
}
