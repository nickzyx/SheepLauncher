use super::*;
use crate::workspace::{preferences::translate, sheep::archive::Consent};

impl Workspace {
    pub(in crate::workspace) fn packwiz_warning(
        &self,
        creating_in_window: bool,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let prompt = self.sheep.packwiz_prompt.as_ref()?;
        if prompt.creating_in_window != creating_in_window {
            return None;
        }
        let title = translate("Trust Packwiz setup?");
        let message = translate(
            "This archive includes a third-party Packwiz bootstrap JAR and a pre-launch command. If trusted, the JAR can run and download pack files when you launch this instance. Import without setup to leave out the command and its bootstrap.",
        );
        let host = translate("Pack downloads are configured for");
        let host = format!("{host} {}.", prompt.host);
        let insecure = translate(
            "The pack uses an unencrypted HTTP connection. Someone on the network could replace the files that this instance downloads.",
        );
        Some(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .bg(theme::launcher_color())
                .child(
                    div()
                        .id("archive-packwiz-trust-dialog")
                        .accessibility_id("archive-packwiz-trust-dialog")
                        .role(Role::Dialog)
                        .aria_label(title.clone())
                        .aria_description(format!("{message} {host}"))
                        .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
                        .tab_group()
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            let modifiers = event.keystroke.modifiers;
                            match event.keystroke.key.as_str() {
                                "escape" => this.answer_packwiz_prompt(Consent::Cancel),
                                "tab"
                                    if !(modifiers.platform
                                        || modifiers.control
                                        || modifiers.alt
                                        || modifiers.function) =>
                                {
                                    if modifiers.shift {
                                        window.focus_prev(cx);
                                    } else {
                                        window.focus_next(cx);
                                    }
                                }
                                _ => return,
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                        }))
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(510.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(color("window.border"))
                        .bg(color("window.surface"))
                        .p_4()
                        .gap_3()
                        .child(section_title(title))
                        .child(div().child(message))
                        .child(
                            div()
                                .id("archive-packwiz-host")
                                .accessibility_id("archive-packwiz-host")
                                .role(Role::Group)
                                .aria_label(host.clone())
                                .child(host),
                        )
                        .when(prompt.insecure, |card| {
                            card.child(
                                error_box(&insecure)
                                    .id("archive-packwiz-insecure-warning")
                                    .accessibility_id("archive-packwiz-insecure-warning")
                                    .role(Role::Alert)
                                    .aria_label(insecure),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_end()
                                .gap_2()
                                .child(
                                    control(
                                        "archive-packwiz-trust-skip",
                                        "Import without setup",
                                        true,
                                    )
                                    .on_workspace_action(cx, |this, _, _| {
                                        this.answer_packwiz_prompt(Consent::Skip)
                                    }),
                                )
                                .child(
                                    control(
                                        "archive-packwiz-trust-confirm",
                                        "Trust and Import",
                                        true,
                                    )
                                    .on_workspace_action(cx, |this, _, _| {
                                        this.answer_packwiz_prompt(Consent::Trust)
                                    }),
                                )
                                .child(
                                    button(
                                        "archive-packwiz-trust-cancel",
                                        "Cancel",
                                        true,
                                        Style::Primary,
                                    )
                                    .on_workspace_action(cx, |this, _, _| {
                                        this.answer_packwiz_prompt(Consent::Cancel)
                                    })
                                    .track_focus(&prompt.focus),
                                ),
                        ),
                ),
        )
    }

    pub(in crate::workspace) fn archive_progress(&self, id: &'static str) -> Option<Stateful<Div>> {
        let operation = self.sheep.archive_extraction.as_ref()?;
        if !operation.active {
            return None;
        }
        let percent = operation.percent;
        Some(
            div()
                .id(id)
                .accessibility_id(id)
                .role(Role::ProgressIndicator)
                .aria_label(translate("Archive extraction"))
                .a11y_synthetic_children(move |tree| {
                    if let Some(percent) = percent {
                        let node = tree.parent_node();
                        node.set_min_numeric_value(0.);
                        node.set_max_numeric_value(100.);
                        node.set_numeric_value(percent as f64);
                    }
                })
                .h(px(5.))
                .w_full()
                .rounded_full()
                .bg(color("window.control"))
                .when_some(percent, |track, percent| {
                    track.child(
                        div()
                            .h_full()
                            .w(gpui::relative(percent as f32 / 100.))
                            .rounded_full()
                            .bg(color("window.accent")),
                    )
                }),
        )
    }

    pub(super) fn standalone_local_import(&self, cx: &Context<Self>) -> Option<Div> {
        if self.dialog.is_some()
            || self
                .creation_window
                .as_ref()
                .is_some_and(|draft| draft.submitting)
            || self.sheep.archive_extraction.is_none()
        {
            return None;
        }
        let status = self.archive_import_status();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(color("window.modalBackdrop"))
                .occlude()
                .child(
                    div()
                        .id("archive-import-dialog")
                        .accessibility_id("archive-import-dialog")
                        .role(Role::Dialog)
                        .aria_label(translate("Import Instance"))
                        .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
                        .w(px(355.))
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .rounded(px(9.))
                        .border_1()
                        .border_color(color("window.border"))
                        .bg(color("window.surface"))
                        .child(
                            div()
                                .id("archive-import-status")
                                .accessibility_id("archive-import-status")
                                .role(Role::Status)
                                .aria_label(status.clone())
                                .child(status),
                        )
                        .children(self.archive_progress("archive-import-progress"))
                        .child(
                            div().flex().justify_end().child(
                                control(
                                    "archive-import-cancel",
                                    "Cancel",
                                    self.archive_can_cancel_extraction(),
                                )
                                .on_workspace_action(cx, |this, _, cx| {
                                    this.cancel_archive_extraction(cx)
                                }),
                            ),
                        ),
                ),
        )
    }
}
