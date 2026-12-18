use super::*;
use std::time::Instant;

pub(super) struct LogFile {
    pub(super) name: String,
    pub(super) text: String,
    pub(super) truncated: bool,
    pub(super) upload_revision: String,
    search: Entity<TextInput>,
    wrap: bool,
    colorize: bool,
    follow: bool,
    updated: Instant,
    scroll: UniformListScrollHandle,
}

fn visible_lines(text: &str, filter: &str, columns: usize) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let next = start + line.len();
        let body = line.trim_end_matches(['\r', '\n']);
        if filter.is_empty() || body.to_lowercase().contains(filter) {
            let mut from = 0;
            if columns > 0 && body.len() > columns {
                for (offset, _) in body.char_indices().skip(columns).step_by(columns) {
                    rows.push(start + from..start + offset);
                    from = offset;
                }
            }
            rows.push(start + from..start + body.len());
        }
        start = next;
    }
    rows
}

impl Editor {
    pub(in crate::workspace::editor) fn poll_archived_log(&mut self, cx: &mut Context<Self>) {
        if let Some(log) = &self.content.log
            && log.follow
            && log.updated.elapsed() >= Duration::from_secs(2)
            && !self.content.loading
            && !self.content.saving
        {
            self.read_log_file(log.name.clone(), cx);
        }
    }

    pub(super) fn read_log_file(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let mut params = self.content.params(&self.instance.id);
        params["id"] = json!(id);
        self.content.generation += 1;
        let generation = self.content.generation;
        self.content.loading = true;
        self.content.notice = None;
        cx.spawn(async move |view, cx| {
            let result = backend.request("instances.content", params).await;
            let _ = view.update(cx, |e, cx| {
                if generation != e.content.generation {
                    return;
                }
                e.content.loading = false;
                match result {
                    Ok(data) => {
                        let file = e.content.log.get_or_insert_with(|| {
                            let search = cx.new(|cx| {
                                TextInput::new("", "Filter log lines", cx)
                                    .inline()
                                    .accessible_label("Filter log lines")
                                    .accessible_id("archived-log-filter")
                            });
                            cx.observe(&search, |_, _, cx| cx.notify()).detach();
                            LogFile {
                                name: id,
                                text: String::new(),
                                search,
                                wrap: false,
                                colorize: true,
                                follow: false,
                                updated: Instant::now(),
                                truncated: false,
                                upload_revision: String::new(),
                                scroll: Default::default(),
                            }
                        });
                        file.text = data["text"].as_str().unwrap_or_default().into();
                        file.truncated = data["truncated"] == true;
                        file.upload_revision =
                            data["uploadRevision"].as_str().unwrap_or_default().into();
                        file.updated = Instant::now();
                    }
                    Err(error) => {
                        if let Some(log) = &mut e.content.log {
                            log.follow = false;
                        }
                        e.content.notice = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reload_archived_log(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Files(Logs)
            && self.available
            && self.backend.is_some()
            && !self.content.loading
            && !self.content.saving
            && let Some(log) = &self.content.log
        {
            self.read_log_file(log.name.clone(), cx);
        }
    }

    pub(super) fn archived_log(&self, file: &LogFile, width: f32, cx: &Context<Self>) -> Div {
        let ready = self.available
            && self.backend.is_some()
            && !self.content.loading
            && !self.content.saving;
        let editor = cx.weak_entity();
        let (font, points) = theme::console_font();
        let columns = if file.wrap {
            (width / (points * 0.65)).max(20.) as usize
        } else {
            0
        };
        let filter = file.search.read(cx).value().trim().to_lowercase();
        let lines = visible_lines(&file.text, &filter, columns);
        let count = lines.len();
        if file.follow && count > 0 {
            file.scroll
                .scroll_to_item(count - 1, gpui::ScrollStrategy::Bottom);
        }
        let rows = uniform_list(
            "archived-log-lines",
            count,
            cx.processor(move |e, indices: Range<usize>, _, _| {
                let Some(log) = &e.content.log else {
                    return Vec::<Div>::new();
                };
                indices
                    .filter_map(|i| {
                        let line = log.text.get(lines.get(i)?.clone())?;
                        let (fg, bg) = if log.colorize {
                            theme::log_colors(line)
                        } else {
                            (None, None)
                        };
                        Some(
                            div()
                                .px_2()
                                .h(px(points + 8.))
                                .w_full()
                                .truncate()
                                .when_some(fg, |r, c| r.text_color(c))
                                .when_some(bg, |r, c| r.bg(c))
                                .child(line.to_owned()),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&file.scroll)
        .size_full()
        .font_family(font)
        .text_size(px(points));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button("log-back", "All Logs", true).on_click(cx.listener(
                        |e, _, _, cx| {
                            e.content.log = None;
                            e.load_content(Logs, false, cx);
                        },
                    )))
                    .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
                    .when(file.truncated, |r| r.child(muted("Partial log")))
                    .child(
                        button("reload-log", "Reload", ready)
                            .accessibility_id("archived-log-reload")
                            .when(!ready, disabled_control)
                            .when(ready, |b| {
                                b.on_click(cx.listener(|e, _, _, cx| e.reload_archived_log(cx)))
                                    .on_key_down(cx.listener(
                                        |e, event: &gpui::KeyDownEvent, window, cx| {
                                            if matches!(
                                                event.keystroke.key.as_str(),
                                                "space" | "enter"
                                            ) && !event.keystroke.modifiers.modified()
                                            {
                                                if !event.is_held {
                                                    e.reload_archived_log(cx);
                                                }
                                                window.prevent_default();
                                                cx.stop_propagation();
                                            }
                                        },
                                    ))
                                    .on_a11y_action(
                                        gpui::AccessibleAction::Click,
                                        move |_, _, cx| {
                                            let _ = editor.update(cx, Editor::reload_archived_log);
                                        },
                                    )
                            }),
                    )
                    .child(
                        button("bottom-log", "Bottom", count > 0).on_click(cx.listener(
                            move |e, _, _, _| {
                                if let Some(log) = &e.content.log {
                                    log.scroll.scroll_to_item(
                                        count.saturating_sub(1),
                                        gpui::ScrollStrategy::Bottom,
                                    );
                                }
                            },
                        )),
                    )
                    .child(button("copy-log", "Copy Log", true).on_click(cx.listener(
                        |e, _, _, cx| {
                            if let Some(log) = &e.content.log {
                                cx.write_to_clipboard(ClipboardItem::new_string(log.text.clone()));
                            }
                        },
                    )))
                    .child(self.upload_button(Logs, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        crate::workspace::preferences::shell::search_field(file.search.clone())
                            .flex_1()
                            .min_w_0(),
                    )
                    .children(
                        [
                            ("Wrap", file.wrap),
                            ("Color", file.colorize),
                            ("Follow", file.follow),
                        ]
                        .map(|(button_name, on)| {
                            button(button_name, button_name, true)
                                .aria_selected(on)
                                .when(on, |b| {
                                    b.bg(color("window.selection"))
                                        .border_color(color("window.accent"))
                                })
                                .on_click(cx.listener(move |e, _, _, cx| {
                                    if let Some(file) = &mut e.content.log {
                                        match button_name {
                                            "Wrap" => file.wrap = !on,
                                            "Color" => file.colorize = !on,
                                            _ => file.follow = !on,
                                        }
                                        cx.notify();
                                    }
                                }))
                        }),
                    ),
            )
            .when(self.content.loading, |panel| {
                panel.child(
                    muted("Loading log…")
                        .id("archived-log-loading")
                        .accessibility_id("archived-log-loading")
                        .role(Role::Status)
                        .aria_label("Loading log…"),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .bg(color("controls.logBackground"))
                    .rounded_md()
                    .overflow_hidden()
                    .when_else(
                        count > 0,
                        |body| {
                            body.child(with_scrollbar(
                                "archived-log-scrollbar",
                                &file.scroll.0.borrow().base_handle,
                                rows,
                            ))
                        },
                        |body| {
                            body.child(
                                muted(if filter.is_empty() {
                                    "Empty log"
                                } else {
                                    "No matching lines"
                                })
                                .id("archived-log-empty")
                                .accessibility_id("archived-log-empty")
                                .role(Role::Status)
                                .aria_label(if filter.is_empty() {
                                    "Empty log"
                                } else {
                                    "No matching lines"
                                })
                                .p_3(),
                            )
                        },
                    ),
            )
    }
}
