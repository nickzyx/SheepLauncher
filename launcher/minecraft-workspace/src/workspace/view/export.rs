use super::*;
use crate::workspace::{
    export::{CATEGORIES, ExportCategory, ExportDialog, Selection},
    preferences::translate,
};

impl Workspace {
    pub(in crate::workspace) fn export_body(
        &self,
        export: &ExportDialog,
        cx: &Context<Self>,
    ) -> Div {
        let rows = CATEGORIES.iter().enumerate().map(
            |(
                index,
                &ExportCategory {
                    id, label, paths, ..
                },
            )| {
                let checked = export.contents[index];
                let checkbox = toggle(id, label, checked, !self.busy);
                let row = checkbox
                    .element
                    .accessibility_id(id)
                    .role(Role::CheckBox)
                    .aria_label(translate(label))
                    .aria_description(paths)
                    .aria_toggled(if checked {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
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
                if self.busy {
                    disabled_control(row.opacity(0.52))
                } else {
                    workspace_button_action(
                        row.hover(|row| row.bg(color("window.hover"))),
                        cx,
                        move |this, _, cx| {
                            if !this.busy
                                && let Some(Dialog::Export(export)) = &mut this.dialog
                            {
                                export.contents[index] = !export.contents[index];
                                this.dialog_error = None;
                                cx.notify();
                            }
                        },
                    )
                }
            },
        );
        let body = self.export_controls(export, cx);
        let body = if let Some(selection) = &export.selection {
            body.child(export_tree(selection, cx))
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
        form()
            .child(section_title(export.name.clone()))
            .child(
                div().flex().gap_2().flex_wrap().children(
                    [
                        ("instance", "Instance ZIP", "format-instance"),
                        ("modrinth", "Modrinth", "format-modrinth"),
                        ("curseforge", "CurseForge", "format-curseforge"),
                    ]
                    .into_iter()
                    .map(|(format, label, id)| {
                        button(
                            id,
                            label,
                            !self.busy,
                            if export.format == format {
                                Style::Primary
                            } else {
                                Style::Control
                            },
                        )
                        .on_workspace_action(cx, move |this, _, cx| {
                            if let Some(Dialog::Export(export)) = &mut this.dialog {
                                export.format = format;
                                this.dialog_error = None;
                                cx.notify();
                            }
                        })
                    }),
                ),
            )
            .when(export.format != "instance", |body| {
                body.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(field("Pack version", export.version.clone()))
                        .when(export.format == "curseforge", |row| {
                            row.child(field("Author", export.author.clone()))
                        }),
                )
                .child(translate(NOTICE))
            })
            .when(export.format == "curseforge", |body| {
                body.child(
                    toggle(
                        "export-references",
                        "Include original IDs from curseforge-files.json",
                        export.references,
                        !self.busy,
                    )
                    .on_workspace_action(cx, |this, _, cx| {
                        if let Some(Dialog::Export(export)) = &mut this.dialog {
                            export.references = !export.references;
                            cx.notify();
                        }
                    }),
                )
                .child(div().text_xs().child(translate(IDS)))
            })
            .child(
                button(
                    "export-preview",
                    if export.selection.is_some() {
                        "Reset file selection"
                    } else {
                        "Choose individual files…"
                    },
                    !self.busy,
                    Style::Control,
                )
                .on_workspace_action(cx, |this, _, cx| this.preview_export(cx)),
            )
    }
}

fn export_tree(selection: &Selection, cx: &Context<Workspace>) -> Div {
    let mut nodes = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for file in &selection.files {
        let mut prefix = String::new();
        for part in file.split_inclusive('/') {
            prefix.push_str(part);
            let counts = nodes.entry(prefix.clone()).or_default();
            counts.0 += 1;
            counts.1 += usize::from(selection.selected.contains(file));
            if !selection.expanded.contains(&prefix) {
                break;
            }
        }
    }
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(format!(
            "{} of {} files selected",
            selection.selected.len(),
            selection.files.len()
        ))
        .children(
            nodes
                .into_iter()
                .enumerate()
                .map(|(index, (path, (total, count)))| {
                    let folder = path.ends_with('/');
                    let depth = path.trim_end_matches('/').matches('/').count();
                    let expanded = selection.expanded.contains(&path);
                    let label = path
                        .trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    let checked = count == total;
                    let mark = if checked {
                        "☑"
                    } else if count == 0 {
                        "☐"
                    } else {
                        "−"
                    };
                    let item = path.clone();
                    div()
                        .flex()
                        .gap_2()
                        .pl(px(12. * depth as f32))
                        .when(folder, |row| {
                            row.child(workspace_button_action(
                                div()
                                    .id(("export-folder", index))
                                    .role(Role::Button)
                                    .aria_label(format!("Expand or collapse {label}"))
                                    .px_1()
                                    .child(if expanded { "▾" } else { "▸" }),
                                cx,
                                move |this, _, cx| {
                                    if !this.busy
                                        && let Some(Dialog::Export(export)) = &mut this.dialog
                                        && let Some(tree) = &mut export.selection
                                    {
                                        if !tree.expanded.remove(&item) {
                                            tree.expanded.insert(item.clone());
                                        }
                                        cx.notify();
                                    }
                                },
                            ))
                        })
                        .child(workspace_button_action(
                            div()
                                .id(("export-file", index))
                                .role(Role::CheckBox)
                                .aria_label(label.clone())
                                .aria_toggled(if checked {
                                    gpui::Toggled::True
                                } else {
                                    gpui::Toggled::False
                                })
                                .child(format!("{mark}  {label}")),
                            cx,
                            move |this, _, cx| {
                                if !this.busy
                                    && let Some(Dialog::Export(export)) = &mut this.dialog
                                    && let Some(tree) = &mut export.selection
                                {
                                    for file in &tree.files {
                                        if *file == path || (folder && file.starts_with(&path)) {
                                            if checked {
                                                tree.selected.remove(file);
                                            } else {
                                                tree.selected.insert(file.clone());
                                            }
                                        }
                                    }
                                    cx.notify();
                                }
                            },
                        ))
                }),
        )
}
