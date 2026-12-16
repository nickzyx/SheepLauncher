use super::*;
use crate::workspace::{
    creation::ftb_app::{FtbApp, FtbAppInstance, SOURCE, Sort},
    preferences::translate,
};

impl Workspace {
    pub(super) fn ftb_app_picker(&self, state: &FtbApp, compact: bool, cx: &Context<Self>) -> Div {
        let enabled = !self.busy && !state.loading && !state.browsing;
        let catalog = state.catalog(cx);
        let visible = state.visible(cx);
        let status = if let Some(error) = &state.error {
            Some((Role::Alert, SharedString::from(error.clone())))
        } else if state.loading || catalog.is_none() {
            Some((Role::Status, translate("Looking for FTB App instances…")))
        } else if catalog.is_some_and(|catalog| catalog.items.is_empty()) {
            Some((Role::Status, translate("No FTB App instances found.")))
        } else if visible.is_empty() {
            Some((
                Role::Status,
                translate("No FTB App instances match your search."),
            ))
        } else {
            None
        };
        let directory = catalog
            .map(|catalog| catalog.directory.as_str())
            .filter(|directory| !directory.is_empty());
        let note = translate(
            "Import only from sources you trust. Mods can run code, and imported Java arguments can affect Minecraft at launch.",
        );
        let controls = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id("ftb-app-directory")
                    .accessibility_id("ftb-app-directory")
                    .role(Role::Label)
                    .aria_label(translate("FTB App instances directory"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(color("window.mutedText"))
                    .child(directory.map_or_else(
                        || translate("FTB App instances directory"),
                        |directory| directory.to_owned().into(),
                    )),
            )
            .child(
                control("ftb-app-browse", "Browse…", enabled)
                    .on_workspace_action(cx, |this, _, cx| this.browse_ftb_app(cx)),
            );
        let section = if compact {
            div().flex().flex_col().gap_2()
        } else {
            card()
        };
        section
            .child(controls)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(!self.busy, |field| field.child(state.search.clone())),
                    )
                    .child(self.ftb_app_sort_control(state, enabled, cx)),
            )
            .when_some(status, |body, (role, message)| {
                body.child(
                    div()
                        .id("ftb-app-status")
                        .accessibility_id("ftb-app-status")
                        .role(role)
                        .aria_label(message.clone())
                        .a11y_synthetic_children(move |tree| {
                            tree.parent_node().set_live(if role == Role::Alert {
                                accesskit::Live::Assertive
                            } else {
                                accesskit::Live::Polite
                            });
                        })
                        .text_color(color(if role == Role::Alert {
                            "window.danger"
                        } else {
                            "window.mutedText"
                        }))
                        .child(message),
                )
            })
            .when_some(
                catalog.filter(|_| !state.loading && !visible.is_empty()),
                |body, catalog| {
                    let max_height = if compact { 160. } else { 252. };
                    let rows = div()
                        .id("ftb-app-instances")
                        .accessibility_id("ftb-app-instances")
                        .role(Role::ListBox)
                        .aria_label(translate("FTB App instances"))
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .max_h(px(max_height))
                        .overflow_y_scroll()
                        .track_scroll(&state.scroll)
                        .children(visible.into_iter().map(|index| {
                            self.ftb_app_row(
                                &catalog.items[index],
                                index,
                                state.selected == Some(index),
                                enabled,
                                cx,
                            )
                        }));
                    body.child(with_scrollbar("ftb-app-scrollbar", &state.scroll, rows))
                },
            )
            .child(
                div()
                    .id("ftb-app-trust")
                    .accessibility_id("ftb-app-trust")
                    .role(Role::Label)
                    .aria_label(note.clone())
                    .text_color(color("window.mutedText"))
                    .text_size(px(12.))
                    .child(note),
            )
    }

    fn ftb_app_sort_control(&self, state: &FtbApp, enabled: bool, cx: &Context<Self>) -> Div {
        let trigger = dropdown_trigger(
            "ftb-app-sort",
            translate("Sort by"),
            translate(state.sort.label()),
            state.choosing_sort,
        );
        let trigger = if enabled {
            workspace_button_action(trigger, cx, |this, _, cx| {
                if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut()
                    && creation.source == SOURCE
                {
                    creation.choosing_group = false;
                    creation.choosing_root = false;
                    creation.ftb_app.choosing_sort = !creation.ftb_app.choosing_sort;
                    cx.notify();
                }
            })
        } else {
            disabled_control(trigger.opacity(0.52))
        };
        let menu = state.choosing_sort.then(|| {
            div()
                .id("ftb-app-sort-options")
                .accessibility_id("ftb-app-sort-options")
                .role(Role::RadioGroup)
                .aria_label(translate("Sort by"))
                .children(
                    [("version", Sort::Version), ("name", Sort::Name)].map(|(key, sort)| {
                        let row = menu_choice(
                            format!("ftb-app-sort/{key}"),
                            translate(sort.label()),
                            state.sort == sort,
                        );
                        workspace_button_action(row, cx, move |this, _, cx| {
                            if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut()
                                && creation.source == SOURCE
                            {
                                creation.ftb_app.choosing_sort = false;
                                creation.ftb_app.sort = sort;
                                creation.ftb_app.scroll.set_offset(Default::default());
                                cx.notify();
                            }
                        })
                    }),
                )
        });
        dropdown_menu(
            trigger,
            menu.map(|menu| div().child(menu)),
            145.,
            cx,
            |this, cx| {
                if let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() {
                    creation.ftb_app.choosing_sort = false;
                    cx.notify();
                }
            },
        )
        .w(px(145.))
        .flex_none()
    }

    fn ftb_app_row(
        &self,
        pack: &FtbAppInstance,
        index: usize,
        selected: bool,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = format!("ftb-app-instance/{index}");
        let details = [
            format!("Minecraft {}", pack.mc_version),
            pack.version.clone(),
            pack.loader.clone(),
        ]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let row = div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::ListBoxOption)
            .aria_label(pack.name.clone())
            .aria_description(details.clone())
            .aria_selected(selected)
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(46.))
            .px_2()
            .rounded(px(6.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(selected, |row| row.bg(color("sidebar.selection")))
            .when(!selected && enabled, |row| {
                row.hover(|row| row.bg(color("window.hover")))
            })
            .child(self.ftb_app_artwork(Some(pack)).size(px(32.)).flex_none())
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(pack.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(color("window.mutedText"))
                            .child(details),
                    ),
            );
        if enabled {
            workspace_button_action(row, cx, move |this, _, cx| this.select_ftb_app(index, cx))
        } else {
            disabled_control(row)
        }
    }

    pub(super) fn ftb_app_artwork(&self, pack: Option<&FtbAppInstance>) -> Div {
        match pack.and_then(|pack| pack.icon.as_ref()) {
            Some(icon) => div().child(
                gpui::img(icon.clone())
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain),
            ),
            None => div().child(library_icon(None, "grass").size_full()),
        }
    }
}
