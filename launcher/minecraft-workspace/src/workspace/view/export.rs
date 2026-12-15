use super::*;
use crate::workspace::{
    TextInput,
    export::{CATEGORIES, ExportCategory, ExportDialog, Selection},
    preferences::translate,
};

impl Workspace {
    pub(in crate::workspace) fn export_body(
        &self,
        export: &ExportDialog,
        cx: &Context<Self>,
    ) -> Div {
        let enabled = !self.busy;
        let rows = CATEGORIES.iter().enumerate().map(
            |(
                index,
                &ExportCategory {
                    id, label, paths, ..
                },
            )| {
                let checked = export.contents[index];
                let checkbox = toggle(id, label, checked, enabled);
                let row = checkbox
                    .element
                    .accessibility_id(id)
                    .role(Role::CheckBox)
                    .aria_label(translate(label))
                    .aria_description(paths)
                    .aria_toggled(checked_state(checked))
                    .flex_wrap()
                    .min_h(px(26.))
                    .px_2()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .child(
                        div()
                            .ml_auto()
                            .min_w_0()
                            .text_xs()
                            .text_color(color("window.mutedText"))
                            .child(paths),
                    );
                export_action(row, enabled, cx, move |export| {
                    export.contents[index] = !export.contents[index];
                })
            },
        );
        let body = self.export_controls(export, cx);
        let body = if let Some(selection) = &export.selection {
            body.child(export_tree(selection, enabled, cx))
        } else {
            body.child(
                div()
                    .id("export-instance-contents")
                    .accessibility_id("export-instance-contents")
                    .role(Role::Group)
                    .aria_label(translate("ZIP contents"))
                    .flex()
                    .flex_col()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(color("window.border"))
                    .bg(color("controls.card"))
                    .p_1()
                    .children(rows),
            )
        };
        body
            .child(
                div()
                    .text_xs()
                    .text_color(color("window.mutedText"))
                    .child(translate(
                        "Managed update links and custom icons are excluded. Links inside selected folders can prevent export. Check selected files for private information before sharing.",
                    )),
            )
    }

    fn export_controls(&self, export: &ExportDialog, cx: &Context<Self>) -> Div {
        const IDS: &str =
            "Original IDs are unchanged. Exclude duplicate local files before sharing.";
        const NOTICE: &str = "Selected files are bundled as overrides. Only share files you have permission to redistribute.";
        const REFERENCES: &str = "Include original IDs from curseforge-files.json";
        let enabled = !self.busy;
        let curseforge = export.format == "curseforge";
        form()
            .gap_2()
            .child(section_title(export.name.clone()).min_w_0().truncate())
            .child(
                div()
                    .id("export-format")
                    .accessibility_id("export-format")
                    .role(Role::RadioGroup)
                    .aria_label(translate("Export format"))
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .children(
                        [
                            ("instance", "Instance ZIP", "format-instance"),
                            ("modrinth", "Modrinth", "format-modrinth"),
                            ("curseforge", "CurseForge", "format-curseforge"),
                        ]
                        .into_iter()
                        .map(|(format, label, id)| {
                            let selected = export.format == format;
                            let choice = button(
                                id,
                                label,
                                enabled,
                                if selected {
                                    Style::Primary
                                } else {
                                    Style::Control
                                },
                            )
                            .element
                            .role(Role::RadioButton)
                            .aria_selected(selected)
                            .aria_toggled(checked_state(selected));
                            Button::new(choice, enabled).on_workspace_action(
                                cx,
                                move |this, _, cx| {
                                    this.change_export(cx, |export| export.format = format);
                                },
                            )
                        }),
                    ),
            )
            .when(export.format != "instance", |body| {
                body.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(field(
                            "Pack version",
                            export_input(
                                "export-version",
                                "Pack version",
                                &export.version,
                                enabled,
                                cx,
                            ),
                        ))
                        .when(curseforge, |row| {
                            row.child(field(
                                "Author",
                                export_input(
                                    "export-author",
                                    "Pack author",
                                    &export.author,
                                    enabled,
                                    cx,
                                ),
                            ))
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(color("window.mutedText"))
                        .child(translate(NOTICE)),
                )
            })
            .when(curseforge, |body| {
                let references =
                    toggle("export-references", REFERENCES, export.references, enabled)
                        .element
                        .accessibility_id("export-references")
                        .role(Role::CheckBox)
                        .aria_label(translate(REFERENCES))
                        .aria_description(translate(IDS))
                        .aria_toggled(checked_state(export.references))
                        .min_h(px(24.))
                        .px_1()
                        .rounded(px(5.))
                        .border_1()
                        .border_color(gpui::transparent_black());
                body.child(export_action(references, enabled, cx, |export| {
                    export.references = !export.references;
                }))
                .child(
                    div()
                        .text_xs()
                        .text_color(color("window.mutedText"))
                        .child(translate(IDS)),
                )
            })
            .child(
                button(
                    "export-preview",
                    if export.selection.is_some() {
                        "Reset file selection"
                    } else {
                        "Choose individual files…"
                    },
                    enabled,
                    Style::Control,
                )
                .on_workspace_action(cx, |this, _, cx| this.preview_export(cx)),
            )
    }
}

fn checked_state(checked: bool) -> gpui::Toggled {
    if checked {
        gpui::Toggled::True
    } else {
        gpui::Toggled::False
    }
}

fn export_action(
    element: Stateful<Div>,
    enabled: bool,
    cx: &Context<Workspace>,
    update: impl Fn(&mut ExportDialog) + Clone + 'static,
) -> Stateful<Div> {
    if enabled {
        workspace_button_action(
            element.hover(|row| row.bg(color("window.hover"))),
            cx,
            move |this, _, cx| this.change_export(cx, &update),
        )
    } else {
        disabled_control(element.opacity(crate::workspace::theme::DISABLED_OPACITY))
    }
}

fn export_input(
    id: &'static str,
    label: &'static str,
    input: &gpui::Entity<TextInput>,
    enabled: bool,
    cx: &Context<Workspace>,
) -> AnyElement {
    if enabled {
        return input.clone().into_any_element();
    }
    let value = input.read(cx).value().to_owned();
    disabled_control(
        div()
            .id(id)
            .accessibility_id(id)
            .role(Role::TextInput)
            .aria_label(translate(label))
            .aria_value(value.clone())
            .min_w_0()
            .truncate()
            .rounded(px(5.))
            .border_1()
            .border_color(color("controls.inputBorder"))
            .bg(color("window.background"))
            .px_2()
            .py_1()
            .opacity(crate::workspace::theme::DISABLED_OPACITY)
            .child(value),
    )
    .into_any_element()
}

fn export_tree(selection: &Selection, enabled: bool, cx: &Context<Workspace>) -> Stateful<Div> {
    let count = format!(
        "{} of {} files selected",
        selection.selected.len(),
        selection.files.len()
    );
    div()
        .id("export-file-tree")
        .accessibility_id("export-file-tree")
        .role(Role::Group)
        .aria_label(translate("Individual files"))
        .flex()
        .flex_col()
        .rounded(px(7.))
        .border_1()
        .border_color(color("window.border"))
        .bg(color("controls.card"))
        .p_1()
        .child(
            div()
                .id("export-file-selection-count")
                .accessibility_id("export-file-selection-count")
                .role(Role::Status)
                .aria_label(count.clone())
                .text_xs()
                .text_color(color("window.mutedText"))
                .px_2()
                .py_1()
                .child(count),
        )
        .children(
            selection
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, (path, _))| selection.visible(path))
                .map(|(index, (path, files))| {
                    let folder = path.ends_with('/');
                    let path = path.trim_end_matches('/');
                    let depth = path.matches('/').count();
                    let label = path.rsplit('/').next().unwrap_or(path).to_owned();
                    let total = files.len();
                    let count = selection.files[files.clone()]
                        .iter()
                        .filter(|file| selection.selected.contains(*file))
                        .count();
                    let (mark, toggled) = match count {
                        0 => ("☐", gpui::Toggled::False),
                        count if count == total => ("☑", gpui::Toggled::True),
                        _ => ("−", gpui::Toggled::Mixed),
                    };
                    let checkbox = div()
                        .id(("export-file", index))
                        .accessibility_id(format!("export-file-{index}"))
                        .role(Role::CheckBox)
                        .aria_label(label.clone())
                        .aria_toggled(toggled)
                        .when(folder, |row| {
                            row.aria_description(format!("{count} of {total} files selected"))
                        })
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .rounded(px(5.))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .child(div().w(px(14.)).flex_none().child(mark))
                        .child(div().min_w_0().truncate().child(label.clone()));
                    div()
                        .flex()
                        .gap_1()
                        .min_h(px(24.))
                        .pl(px(12. * depth.min(12) as f32))
                        .when(folder, |row| {
                            let (path, _) = &selection.nodes[index];
                            row.child(export_disclosure(
                                index,
                                &label,
                                selection.expanded(path),
                                enabled,
                                cx,
                            ))
                        })
                        .when(!folder, |row| row.child(div().w(px(22.)).flex_none()))
                        .child(export_action(checkbox, enabled, cx, move |export| {
                            if let Some(tree) = &mut export.selection {
                                tree.toggle_selected(index);
                            }
                        }))
                }),
        )
}

fn export_disclosure(
    index: usize,
    name: &str,
    expanded: bool,
    enabled: bool,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let workspace = cx.weak_entity();
    let disclosure = div()
        .id(("export-folder", index))
        .accessibility_id(format!("export-folder-{index}"))
        .role(Role::Button)
        .aria_label(if expanded {
            format!("Collapse {name}")
        } else {
            format!("Expand {name}")
        })
        .aria_expanded(expanded)
        .flex()
        .flex_none()
        .w(px(22.))
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(gpui::transparent_black())
        .child(if expanded { "▾" } else { "▸" })
        .when(enabled, |button| {
            button.on_a11y_action(
                if expanded {
                    AccessibleAction::Collapse
                } else {
                    AccessibleAction::Expand
                },
                move |_, _, cx| {
                    let _ = workspace.update(cx, |this, cx| {
                        this.change_export(cx, |export| {
                            if let Some(tree) = &mut export.selection {
                                tree.set_expanded(index, !expanded);
                            }
                        });
                    });
                },
            )
        });
    export_action(disclosure, enabled, cx, move |export| {
        if let Some(tree) = &mut export.selection {
            tree.set_expanded(index, !expanded);
        }
    })
}
