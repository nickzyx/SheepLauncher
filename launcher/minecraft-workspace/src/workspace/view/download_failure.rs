use std::fmt::Write;

use gpui::{ClipboardItem, Context, Div, FontWeight, Role, SharedString, div, prelude::*, px};

use super::{Workspace, color, control, form};
use crate::workspace::{Dialog, DownloadFailureDialog, preferences::translate, scrollbar};

impl Workspace {
    pub(super) fn download_failure_body(
        &self,
        failure: &DownloadFailureDialog,
        cx: &Context<Self>,
    ) -> Div {
        form()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(failure.name.clone()),
            )
            .when_some(failure.copied.clone(), |body, status| {
                body.child(
                    div()
                        .id("launch-download-copied")
                        .accessibility_id("launch-download-copied")
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .a11y_synthetic_children(|tree| {
                            tree.parent_node().set_live(accesskit::Live::Polite);
                        })
                        .text_color(color("window.mutedText"))
                        .child(status),
                )
            })
            .children(failure.failures.iter().enumerate().map(|(index, item)| {
                let file_id = SharedString::from(format!("launch-download-file-{index}"));
                let url_id = SharedString::from(format!("launch-download-url-{index}"));
                let reason_id = SharedString::from(format!("launch-download-reason-{index}"));
                let copy_id = SharedString::from(format!("launch-download-copy-url-{index}"));
                let copy = control(copy_id, "Copy URL", !self.busy && !item.url.is_empty());
                let copy = copy.on_workspace_action(cx, move |this, _, cx| {
                    this.copy_download_failure(Some(index), cx);
                });
                div()
                    .id(("launch-download-failure", index))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .border_t_1()
                    .border_color(color("window.border"))
                    .pt_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id(file_id.clone())
                                    .accessibility_id(file_id)
                                    .role(Role::Label)
                                    .aria_label(item.file.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.file.clone()),
                            )
                            .child(copy),
                    )
                    .when(!item.url.is_empty(), |row| {
                        let scroll = &failure.url_scroll[index];
                        row.child(scrollbar::horizontal_viewport(
                            scroll,
                            color("window.surface"),
                            scrollbar::Axis::Horizontal
                                .region(url_id.clone(), scroll)
                                .accessibility_id(url_id)
                                .role(Role::Label)
                                .aria_label(item.url.clone())
                                .w_full()
                                .whitespace_nowrap()
                                .text_sm()
                                .text_color(color("window.mutedText"))
                                .child(item.url.clone()),
                        ))
                        .child(
                            scrollbar::horizontal_track("launch-download-url-scrollbar", scroll)
                                .h(px(7.)),
                        )
                    })
                    .child(
                        div()
                            .id(reason_id.clone())
                            .accessibility_id(reason_id)
                            .role(Role::Label)
                            .aria_label(item.reason.clone())
                            .text_sm()
                            .child(item.reason.clone()),
                    )
            }))
    }

    pub(super) fn copy_download_failure(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let Some(Dialog::DownloadFailure(failure)) = &mut self.dialog else {
            return;
        };
        let (text, status) = if let Some(index) = index {
            let Some(item) = failure
                .failures
                .get(index)
                .filter(|item| !item.url.is_empty())
            else {
                return;
            };
            (item.url.clone(), "URL copied")
        } else {
            let mut report = format!("{}\n", failure.name);
            for item in &failure.failures {
                let _ = writeln!(report, "\n{}", item.file);
                if !item.url.is_empty() {
                    let _ = writeln!(report, "{}", item.url);
                }
                let _ = writeln!(report, "{}", item.reason);
            }
            (report, "Report copied")
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        failure.copied = Some(translate(status).to_string());
        cx.notify();
    }
}
