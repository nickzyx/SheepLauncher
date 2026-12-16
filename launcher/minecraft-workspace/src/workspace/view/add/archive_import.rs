use super::*;
use crate::workspace::{
    creation::archive_import::{ArchiveImport, INPUT_ID, INPUT_LABEL},
    preferences::translate,
};

impl Workspace {
    pub(in crate::workspace) fn archive_locked_text(
        id: &'static str,
        label: &'static str,
        displayed: SharedString,
    ) -> Stateful<Div> {
        disabled_control(
            div()
                .id(id)
                .accessibility_id(id)
                .role(Role::TextInput)
                .aria_label(translate(label))
                .min_w_0()
                .h(px(30.))
                .flex_1()
                .px_2()
                .flex()
                .items_center()
                .rounded(px(5.))
                .border_1()
                .border_color(color("window.border"))
                .bg(color("window.control"))
                .text_color(color("window.mutedText"))
                .child(div().min_w_0().truncate().child(displayed)),
        )
    }

    pub(super) fn archive_import_picker(
        &self,
        archive: &ArchiveImport,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        let enabled = !self.busy && !archive.browsing;
        let input = if enabled {
            archive.input.clone().into_any_element()
        } else {
            Self::archive_locked_text(INPUT_ID, INPUT_LABEL, translate("Pack archive"))
                .into_any_element()
        };
        let submitting = self
            .creation_window
            .as_ref()
            .map_or(self.busy, |draft| draft.submitting);
        let message = if submitting {
            Some(self.archive_import_status())
        } else if archive.browsing {
            Some(translate("Choosing an archive…"))
        } else if self.sheep.archive_cancelled {
            Some(translate("Import cancelled."))
        } else {
            None
        };
        let error = match archive.picker_error {
            Some(error) => Some(error),
            None => archive
                .selection
                .as_ref()
                .and_then(|source| source.as_ref().err().map(String::as_str)),
        };
        let contents = card()
            .child(translate(
                "Choose a .zip or .mrpack file, or paste a direct HTTPS link.",
            ))
            .child(
                div().flex().items_center().gap_2().child(input).child(
                    control("creation-import-browse", "Browse…", enabled)
                        .on_workspace_action(cx, |workspace, _, cx| {
                            workspace.browse_creation_archive(cx)
                        }),
                ),
            )
            .when_some(message, |body, label| {
                body.child(
                    div()
                        .id("creation-import-status")
                        .accessibility_id("creation-import-status")
                        .role(Role::Status)
                        .aria_label(label.clone())
                        .text_color(color("window.mutedText"))
                        .child(label),
                )
            })
            .children(self.archive_progress("creation-import-progress"))
            .when_some(error, |body, message| {
                let label = translate(message);
                body.child(
                    div()
                        .id("creation-import-error")
                        .accessibility_id("creation-import-error")
                        .role(Role::Alert)
                        .aria_label(label.clone())
                        .text_color(color("window.danger"))
                        .child(label),
                )
            });
        if compact {
            contents
        } else {
            layout::section(translate("Archive"), contents)
        }
    }
}
