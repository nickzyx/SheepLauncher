use super::*;

impl Workspace {
    pub(super) fn profiler_wait_body(
        &self,
        tab: &Tab,
        launch_id: &str,
        wait: &crate::workspace::profiler::ProfilerWait,
        cx: Option<&Context<Self>>,
    ) -> Stateful<Div> {
        let members = self.tabs.tab_members(tab);
        let pane_index = (members.len() > 1)
            .then(|| members.iter().position(|member| *member == tab))
            .flatten();
        let ax_id = |id: &str| {
            pane_index.map_or_else(|| id.to_owned(), |index| format!("{id}/pane/{index}"))
        };
        let title = format!("Waiting for {}", wait.name);
        let label = format!("{}. {}", title, wait.message);
        let mut pane = div()
            .id(format!("profiler-wait/{launch_id}"))
            .when(cx.is_some(), |pane| {
                pane.accessibility_id(ax_id("profiler-wait"))
                    .role(Role::Group)
                    .aria_label(label)
            })
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .text_center()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(wait.message.clone())
            .child("Attach the profiler, then launch Minecraft.");
        if let Some(cx) = cx {
            let enabled = !wait.responding;
            let id = launch_id.to_owned();
            let disable_id = id.clone();
            let disable = toggle(
                "profiler-wait-disable",
                "Disable profiler on next launch",
                wait.disable,
                enabled,
            );
            let disable = Button::new(
                disable
                    .element
                    .accessibility_id(ax_id("profiler-wait-disable"))
                    .role(Role::CheckBox)
                    .aria_label("Disable profiler on next launch")
                    .aria_toggled(if wait.disable {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .when(!enabled, disabled_control),
                enabled,
            )
            .on_workspace_action(cx, move |workspace, _, cx| {
                if let Some(wait) = workspace
                    .sessions
                    .iter_mut()
                    .find(|session| session.backend_id == disable_id)
                    .and_then(|session| session.profiler_wait.as_mut())
                    && !wait.responding
                {
                    wait.disable = !wait.disable;
                    cx.notify();
                }
            });
            let launch = button(
                "profiler-wait-launch",
                "Launch Minecraft",
                enabled,
                Style::Primary,
            )
            .on_workspace_action(cx, move |workspace, _, cx| {
                workspace.respond_to_profiler(&id, false, cx)
            })
            .accessibility_id(ax_id("profiler-wait-launch"));
            let id = launch_id.to_owned();
            let cancel = control("profiler-wait-cancel", "Cancel Launch", enabled)
                .on_workspace_action(cx, move |workspace, _, cx| {
                    workspace.respond_to_profiler(&id, true, cx)
                })
                .accessibility_id(ax_id("profiler-wait-cancel"));
            pane = pane
                .child(disable)
                .child(div().flex().gap_2().child(cancel).child(launch))
                .when(wait.responding, |pane| {
                    pane.child(
                        div()
                            .id("profiler-wait-progress")
                            .accessibility_id(ax_id("profiler-wait-progress"))
                            .role(Role::Status)
                            .aria_label("Responding…")
                            .child("Responding…"),
                    )
                })
                .when_some(wait.error.as_ref(), |pane, error| {
                    pane.child(
                        div()
                            .id("profiler-wait-error")
                            .accessibility_id(ax_id("profiler-wait-error"))
                            .role(Role::Alert)
                            .aria_label(error.clone())
                            .child(error_box(error)),
                    )
                });
        }
        pane
    }

    pub(super) fn profiler_choice_body(
        &self,
        dialog: &crate::workspace::profiler::ProfilerDialog,
        cx: &Context<Self>,
    ) -> Div {
        let mut body = form();
        if let Some(options) = &dialog.options {
            body = body.children(
                crate::workspace::profiler::CHOICES.map(|(key, label, ax_id)| {
                    let selected = dialog.selection == Some(key);
                    let enabled = !self.busy && options.available(key);
                    let row = div()
                        .id(ax_id)
                        .accessibility_id(ax_id)
                        .role(Role::RadioButton)
                        .aria_label(label)
                        .aria_toggled(if selected {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded(px(5.))
                        .bg(color(if selected {
                            "window.selection"
                        } else {
                            "window.surface"
                        }))
                        .child(div().size(px(14.)).when(selected, |mark| {
                            mark.child(glyph("check", color("window.accent").into()).size_full())
                        }))
                        .child(label);
                    if enabled {
                        workspace_button_action(
                            row.cursor_pointer()
                                .hover(|row| row.bg(color("window.hover")))
                                .focus_visible(|row| row.underline()),
                            cx,
                            move |workspace, _, cx| {
                                if let Some(Dialog::Profiler(dialog)) = &mut workspace.dialog {
                                    dialog.selection = Some(key);
                                    workspace.dialog_error = None;
                                    cx.notify();
                                }
                            },
                        )
                    } else {
                        disabled_control(row.opacity(theme::DISABLED_OPACITY))
                    }
                }),
            );
            if options.both_unavailable() {
                body = body.child("Configure an available profiler in Settings → Tools.");
            }
        }
        if dialog.pending || self.busy {
            let status = if self.busy {
                "Saving profiler…"
            } else {
                "Checking installed profilers…"
            };
            body = body.child(
                div()
                    .id("instance-profiler-progress")
                    .accessibility_id("instance-profiler-progress")
                    .role(Role::Status)
                    .aria_label(status)
                    .child(status),
            );
        }
        body
    }
}
