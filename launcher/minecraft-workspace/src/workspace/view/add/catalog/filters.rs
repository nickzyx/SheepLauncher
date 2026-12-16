use super::*;
use crate::workspace::creation::PackFilters;

#[derive(Clone, Copy)]
enum Filter {
    Category,
    Loader,
    Version,
    Release,
    OpenSource,
    NonRelease,
    Exclusion,
}

impl Filter {
    fn id(self, key: &str) -> String {
        match self {
            Self::Category => format!("pack-category/{key}"),
            Self::Loader => format!("pack-loader/{key}"),
            Self::Version => format!("pack-game-version/{key}"),
            Self::Release => format!("pack-release/{key}"),
            Self::OpenSource => "pack-open-source".into(),
            Self::NonRelease => "pack-non-release".into(),
            Self::Exclusion => format!("pack-exclusion/{key}"),
        }
    }

    fn checked(self, state: &Creation, key: &str) -> bool {
        let f = &state.pack_filters;
        match self {
            Self::Category => f.category_ids.contains(key),
            Self::Loader => f.loaders.contains(key),
            Self::Version => f.versions.contains(key),
            Self::Release => f.releases.contains(key),
            Self::OpenSource => f.open_source,
            Self::NonRelease => state.all_pack_versions,
            Self::Exclusion => f
                .exclude_disclosure_types
                .as_ref()
                .is_some_and(|set| set.contains(key)),
        }
    }
}

fn group(title: &'static str) -> Div {
    div().flex().flex_col().flex_none().gap(px(2.)).child(
        div()
            .mb_1()
            .font_weight(FontWeight::SEMIBOLD)
            .child(translate(title)),
    )
}

impl Workspace {
    pub(super) fn pack_filter_panel(
        &self,
        state: &Creation,
        compact: bool,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let filter = |kind, key: &str, label: &str| self.pack_filter(state, kind, key, label, cx);
        let mut content = div()
            .id("pack-filter-panel")
            .accessibility_id("pack-filter-panel")
            .role(Role::ScrollView)
            .aria_label(translate("Filter Options"))
            .text_size(px(12.))
            .flex()
            .flex_col()
            .gap_3()
            .pr_3()
            .h(px(height - 46.))
            .overflow_y_scroll()
            .track_scroll(&state.filter_scroll);
        if let Some(Ok(options)) = &state.pack_options {
            content = content
                .child(
                    group("Categories")
                        .when(options.categories.is_empty(), |body| {
                            body.child(translate("Categories unavailable.")).child(
                                control("pack-retry-categories", "Retry", !self.busy)
                                    .on_workspace_action(cx, |this, _, cx| {
                                        this.load_pack_options(cx)
                                    }),
                            )
                        })
                        .children(
                            options
                                .categories
                                .iter()
                                .map(|item| filter(Filter::Category, &item.id, &item.name)),
                        ),
                )
                .child(
                    group("Loaders")
                        .children(
                            options
                                .loaders
                                .iter()
                                .filter(|item| !item.more || state.more_loaders)
                                .map(|item| filter(Filter::Loader, &item.id, &item.name)),
                        )
                        .when(
                            !state.more_loaders && options.loaders.iter().any(|item| item.more),
                            |body| {
                                body.child(
                                    control("pack-more-loaders", "Show More", !self.busy)
                                        .on_workspace_action(cx, |this, _, cx| {
                                            if let Some(Dialog::Add { creation, .. }) =
                                                this.creation_dialog_mut()
                                            {
                                                creation.more_loaders = true;
                                                cx.notify();
                                            }
                                        }),
                                )
                            },
                        ),
                );
        } else {
            let label = match &state.pack_options {
                Some(Err(error)) => SharedString::from(error.clone()),
                _ => translate("Loading filters…"),
            };
            content = content
                .child(
                    div()
                        .id("pack-filter-status")
                        .accessibility_id("pack-filter-status")
                        .role(Role::Status)
                        .aria_label(label.clone())
                        .child(label),
                )
                .when(state.pack_options.is_some(), |d| {
                    d.child(
                        control("pack-retry-options", "Retry", !self.busy)
                            .on_workspace_action(cx, |this, _, cx| this.load_pack_options(cx)),
                    )
                });
        }
        content = content
            .child(
                group("Versions")
                    .child(self.pack_version_dropdown(state, cx))
                    .child(filter(
                        Filter::NonRelease,
                        "",
                        "Allow selecting non-release versions",
                    )),
            )
            .child(filter(Filter::OpenSource, "", "Open source only"))
            .child(
                group("Release Type").children(
                    [
                        ("release", "Release"),
                        ("beta", "Beta"),
                        ("alpha", "Alpha"),
                        ("unknown", "Unknown"),
                    ]
                    .map(|(key, label)| filter(Filter::Release, key, label)),
                ),
            );
        if let Some(Ok(options)) = &state.pack_options {
            content = content.child(
                group("Advanced Exclusions")
                    .child(
                        div()
                            .text_color(color("window.mutedText"))
                            .child(translate("These filters are saved globally.")),
                    )
                    .when_some(state.exclusion_error.as_ref(), |d, error| {
                        d.child(
                            div()
                                .id("pack-exclusion-error")
                                .accessibility_id("pack-exclusion-error")
                                .role(Role::Alert)
                                .aria_label(error.clone())
                                .text_color(color("window.danger"))
                                .child(error.clone()),
                        )
                    })
                    .when(state.saving_exclusions, |d| {
                        d.child(
                            div()
                                .id("pack-exclusion-status")
                                .accessibility_id("pack-exclusion-status")
                                .role(Role::Status)
                                .aria_label(translate("Saving exclusions…"))
                                .child(translate("Saving exclusions…")),
                        )
                    })
                    .children(
                        options
                            .disclosure_types
                            .iter()
                            .map(|item| filter(Filter::Exclusion, &item.id, &item.name)),
                    ),
            );
        }
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translate("Filter Options")),
            )
            .child(
                control("pack-reset-filters", "Reset", !self.busy)
                    .on_workspace_action(cx, |this, _, cx| {
                        if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() {
                            creation.pack_filters = PackFilters {
                                exclude_disclosure_types: creation
                                    .pack_filters
                                    .exclude_disclosure_types
                                    .take(),
                                ..Default::default()
                            };
                            creation.all_pack_versions = false;
                            creation.filter_versions_scroll = gpui::UniformListScrollHandle::new();
                            creation.filter_scroll.set_offset(Default::default());
                            this.search_packs(cx);
                        }
                    })
                    .aria_description(translate("Reset search filters and keep global exclusions")),
            );
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .when(!compact, |panel| panel.w(px(FILTER_WIDTH)))
            .child(header)
            .child(
                card().pl_2().pr_0().py_1().child(
                    with_scrollbar(
                        "pack-filter-scroll",
                        &state.filter_scroll,
                        scroll_control(content, &state.filter_scroll, height - 46., self.busy),
                    )
                    .flex_none(),
                ),
            )
    }

    fn pack_version_dropdown(&self, state: &Creation, cx: &Context<Self>) -> Div {
        let selected = &state.pack_filters.versions;
        let value = if selected.is_empty() {
            translate("All Versions")
        } else {
            selected
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
                .into()
        };
        let menu = (state.pack_menu == Some(PackMenu::Versions)).then(|| {
            let Some(Dialog::Add {
                versions, loading, ..
            }) = self.creation_dialog()
            else {
                return div();
            };
            let shown = versions
                .iter()
                .filter(|v| {
                    state.all_pack_versions || v.kind == "release" || selected.contains(&v.version)
                })
                .map(|v| v.version.clone())
                .collect::<Vec<_>>();
            if shown.is_empty() {
                return div().p_2().child(translate(if *loading {
                    "Loading versions…"
                } else {
                    "No versions available."
                }));
            }
            let count = shown.len();
            let rows = gpui::uniform_list(
                "pack-filter-versions",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let Some(Dialog::Add { creation, .. }) = this.creation_dialog() else {
                        return Vec::new();
                    };
                    range
                        .map(|index| {
                            this.pack_filter(
                                creation,
                                Filter::Version,
                                &shown[index],
                                &shown[index],
                                cx,
                            )
                            .h(px(27.))
                        })
                        .collect()
                }),
            )
            .track_scroll(&state.filter_versions_scroll)
            .pr_3()
            .h(px(count.min(8) as f32 * 27.))
            .w_full();
            let scroll = &state.filter_versions_scroll.0.borrow().base_handle;
            let body = div()
                .id("pack-game-version-choices")
                .accessibility_id("pack-game-version-choices")
                .role(Role::ScrollView)
                .aria_label(translate("Minecraft versions"))
                .child(rows);
            with_scrollbar(
                "pack-filter-versions-scroll",
                scroll,
                scroll_control(body, scroll, 216., self.busy),
            )
            .flex_none()
        });
        self.pack_dropdown(PackMenu::Versions, value, menu, cx)
    }

    fn pack_filter(
        &self,
        state: &Creation,
        kind: Filter,
        key: &str,
        label: &str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = kind.id(key);
        let checked = kind.checked(state, key);
        let label = translate(label);
        let row = div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::CheckBox)
            .aria_label(label.clone())
            .aria_toggled(toggled(checked))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(23.))
            .rounded(px(5.))
            .border_1()
            .border_color(gpui::transparent_black())
            .px_1()
            .child(
                div()
                    .flex_none()
                    .size(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(color("window.border"))
                    .bg(color(if checked {
                        "window.accent"
                    } else {
                        "window.surface"
                    }))
                    .when(checked, |box_| {
                        box_.child(
                            glyph("check", color("controls.primaryText").into()).size(px(11.)),
                        )
                    }),
            )
            .when(matches!(kind, Filter::Loader), |row| {
                row.children(crate::icons::loader_icon(key))
            })
            .child(div().flex_1().min_w_0().child(label));
        if self.busy || matches!(kind, Filter::Exclusion) && state.saving_exclusions {
            return disabled_control(row.opacity(crate::workspace::theme::DISABLED_OPACITY));
        }
        let key = key.to_owned();
        workspace_button_action(
            row.hover(|s| s.bg(color("window.hover"))),
            cx,
            move |this, _, cx| {
                let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() else {
                    return;
                };
                if creation.source != "modrinth" || creation.project.is_some() {
                    return;
                }
                let f = &mut creation.pack_filters;
                let set = match kind {
                    Filter::Category => &mut f.category_ids,
                    Filter::Loader => &mut f.loaders,
                    Filter::Version => &mut f.versions,
                    Filter::Release => &mut f.releases,
                    Filter::NonRelease => {
                        creation.all_pack_versions = !creation.all_pack_versions;
                        creation.filter_versions_scroll = gpui::UniformListScrollHandle::new();
                        cx.notify();
                        return;
                    }
                    Filter::OpenSource => {
                        f.open_source = !f.open_source;
                        this.search_packs(cx);
                        return;
                    }
                    Filter::Exclusion => return this.toggle_pack_exclusion(&key, cx),
                };
                if !set.remove(&key) {
                    set.insert(key.clone());
                }
                this.search_packs(cx);
            },
        )
    }
}
