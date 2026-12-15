use super::*;
use crate::workspace::{
    export::{CATEGORIES, ExportCategory, ExportDialog},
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
        form()
            .child(section_title(export.name.clone()))
            .child(
                div()
                    .text_color(color("window.mutedText"))
                    .child(translate(
                        "Save a new ZIP for Sheep, Prism Launcher, or MultiMC. Instance metadata is always included.",
                    )),
            )
            .child(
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
            .child(
                div()
                    .text_xs()
                    .text_color(color("window.mutedText"))
                    .child(translate(
                        "Managed update links and custom icons are excluded. Links inside selected folders can prevent export. Check selected files for private information before sharing.",
                    )),
            )
    }
}
