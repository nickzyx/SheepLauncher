use super::*;
mod upload;
use crate::backend::LogLevel;
use gpui::{
    HighlightStyle, IndentAdjustment, KeyDownEvent, LineFragment, ListHorizontalSizingBehavior,
    StyledText,
};
use std::path::Path;

struct Row {
    line: usize,
    range: Range<usize>,
}

struct Hit {
    range: Range<usize>,
    index: usize,
    total: usize,
}

#[derive(PartialEq, Eq)]
enum Tracking {
    Following,
    Browsing,
    Paused,
}

pub(super) struct LogView {
    upload: upload::Upload,
    text: String,
    levels: Vec<LogLevel>,
    rows: Vec<Row>,
    widest: (usize, Pixels),
    reveal_pending: bool,
    layout: Option<(SharedString, f32, Option<Pixels>)>,
    revision: Option<u64>,
    launch_revision: u64,
    saved_log: bool,
    tracking: Tracking,
    display: console::Display,
    hit: Option<Hit>,
    missed: bool,
    pub(super) search: Entity<TextInput>,
    scroll: UniformListScrollHandle,
}

fn source_range(line: &str, folded: Range<usize>) -> Range<usize> {
    if line.is_ascii() {
        return folded;
    }
    let mut start = 0;
    let mut offset = 0;
    for (index, ch) in line.char_indices() {
        if offset <= folded.start {
            start = index;
        }
        offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if offset >= folded.end {
            return start..index + ch.len_utf8();
        }
    }
    start..line.len()
}

fn find_match(text: &str, query: &str, previous: Option<usize>, reverse: bool) -> Option<Hit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    let folded = text.to_lowercase();
    let total = folded.matches(&query).count();
    if total == 0 {
        return None;
    }
    let index = if reverse {
        previous
            .unwrap_or(0)
            .checked_sub(1)
            .unwrap_or(total - 1)
            .min(total - 1)
    } else {
        previous.map_or(0, |i| (i + 1) % total)
    };
    let (offset, _) = folded.match_indices(&query).nth(index)?;
    Some(Hit {
        range: source_range(text, offset..offset + query.len()),
        index,
        total,
    })
}

fn measure_line(
    system: &gpui::WindowTextSystem,
    text: &str,
    font: &gpui::Font,
    points: f32,
) -> Arc<gpui::LineLayout> {
    system.layout_line(
        text,
        px(points),
        &[gpui::TextRun {
            len: text.len(),
            font: font.clone(),
            ..Default::default()
        }],
        None,
    )
}

fn reveal_offset(left: Pixels, width: Pixels, span: Range<Pixels>) -> Pixels {
    if span.start >= left && span.end <= left + width {
        return left;
    }
    let extra = (width - (span.end - span.start)).max(px(0.));
    (span.start - extra * 0.5).max(px(0.))
}

impl LogView {
    pub(super) fn new(directory: &Path, cx: &mut Context<Editor>) -> Self {
        let search = cx.new(|cx| {
            TextInput::new("", "Find in console", cx)
                .inline()
                .accessible_label("Find in console")
                .accessible_id("console-search")
        });
        let mut last_query = String::new();
        cx.observe(&search, move |editor, search, cx| {
            let query = search.read(cx).value();
            if query == last_query {
                return;
            }
            query.clone_into(&mut last_query);
            editor.log.hit = None;
            editor.log.missed = false;
            cx.notify();
        })
        .detach();
        Self {
            upload: Default::default(),
            text: String::new(),
            levels: Vec::new(),
            rows: Vec::new(),
            widest: (0, px(0.)),
            reveal_pending: false,
            layout: None,
            revision: None,
            launch_revision: 0,
            saved_log: true,
            tracking: Tracking::Following,
            display: console::display(directory),
            search,
            hit: None,
            missed: false,
            scroll: Default::default(),
        }
    }

    pub(super) fn follows_saved_log(&self) -> bool {
        self.saved_log && self.tracking != Tracking::Paused
    }

    fn set_text(
        &mut self,
        text: String,
        saved_log: bool,
        levels: Vec<LogLevel>,
        cx: &Context<Editor>,
    ) {
        if self.saved_log == saved_log && self.text == text {
            self.levels = levels;
            return;
        }
        if self.saved_log != saved_log
            || !self.text.ends_with('\n')
            || !text.starts_with(&self.text)
        {
            self.rows.clear();
            self.hit = None;
            self.missed = false;
        } else if self.hit.is_some() || self.missed {
            let query = self.search.read(cx).value().trim().to_lowercase();
            if !query.is_empty() {
                let added = text[self.text.len()..]
                    .to_lowercase()
                    .matches(&query)
                    .count();
                if let Some(hit) = &mut self.hit {
                    hit.total += added;
                }
                if added > 0 {
                    self.missed = false;
                }
            }
        }
        self.levels = levels;
        self.text = text;
        self.saved_log = saved_log;
    }

    fn reveal_hit(&self, window: &Window, font: SharedString, points: f32) {
        let Some(hit) = &self.hit else {
            return;
        };
        let index = self
            .rows
            .partition_point(|row| row.range.end <= hit.range.start);
        let Some(row) = self.rows.get(index) else {
            return;
        };
        self.scroll
            .scroll_to_item(index, gpui::ScrollStrategy::Center);
        if self.display.wrap {
            return;
        }

        let text = &self.text[row.range.clone()];
        let layout = measure_line(window.text_system(), text, &gpui::font(font), points);
        let start = layout.x_for_index(hit.range.start - row.range.start);
        let end = layout.x_for_index(hit.range.end.min(row.range.end) - row.range.start);
        let scroll = &self.scroll.0.borrow().base_handle;
        let offset = scroll.offset();
        let width = (scroll.bounds().size.width - px(28.)).max(px(1.));
        let left = reveal_offset(-offset.x, width, start..end);
        scroll.set_offset(gpui::point(-left, offset.y));
    }

    fn scroll_to_latest(&self) {
        if let Some(index) = self.rows.len().checked_sub(1) {
            self.scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Bottom);
        }
    }

    fn layout_rows(
        &mut self,
        font: SharedString,
        points: f32,
        window: &Window,
        cx: &Context<Editor>,
    ) {
        let width = self.display.wrap.then(|| {
            (window.viewport_size().width - px(245.) - window.rem_size() * 2.5).max(px(32.))
        });
        let layout = (font.clone(), points, width);
        let changed = self.layout.as_ref() != Some(&layout);
        if changed {
            self.layout = Some(layout);
            self.rows.clear();
            let scroll = &self.scroll.0.borrow().base_handle;
            scroll.set_offset(gpui::point(px(0.), scroll.offset().y));
        }
        let (first, mut start) = self.rows.last().map_or((0, 0), |row| {
            (
                row.line + 1,
                self.text[row.range.end..]
                    .find('\n')
                    .map_or(self.text.len(), |n| row.range.end + n + 1),
            )
        });
        if start >= self.text.len() {
            return;
        }
        if first == 0 {
            self.widest = (0, px(0.));
        }
        let font = gpui::font(font);
        let mut wrapper = cx.text_system().line_wrapper(font.clone(), px(points));
        let mut measurements = None;
        let mut measured_bytes = 0;

        for (i, raw) in self.text[start..].split_inclusive('\n').enumerate() {
            let line = first + i;
            let text = raw.trim_end_matches(['\n', '\r']);
            let mut from = start;
            if let Some(width) = width {
                for boundary in wrapper.wrap_line(
                    &[LineFragment::text(text)],
                    width,
                    IndentAdjustment::NoIndent,
                ) {
                    let end = start + boundary.ix;
                    self.rows.push(Row {
                        line,
                        range: from..end,
                    });
                    from = end;
                }
            } else if !text.is_empty() {
                if measured_bytes >= 128 * 1024 || i.is_multiple_of(1024) {
                    measurements = None;
                    measured_bytes = 0;
                }
                let system = measurements
                    .get_or_insert_with(|| gpui::WindowTextSystem::new(cx.text_system().clone()));
                let measured = measure_line(system, text, &font, points).width;
                measured_bytes += text.len();
                if measured > self.widest.1 {
                    self.widest = (line, measured);
                }
            }
            self.rows.push(Row {
                line,
                range: from..start + text.len(),
            });
            start += raw.len();
        }
        if self.tracking == Tracking::Following {
            self.scroll_to_latest();
        } else if changed {
            self.reveal_pending = true;
        }
    }
}

impl Editor {
    pub(super) fn refresh_log(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = console::snapshot_changed(&self.directory, self.log.revision) else {
            return;
        };
        if snapshot.paused {
            self.log.tracking = Tracking::Paused;
        } else if self.log.launch_revision != snapshot.launch_revision
            || self.log.tracking == Tracking::Paused
        {
            self.log.tracking = Tracking::Following;
        }
        if self.log.launch_revision != snapshot.launch_revision {
            self.log.upload = Default::default();
        }
        self.log.launch_revision = snapshot.launch_revision;
        self.log.revision = Some(snapshot.revision);
        self.log.display = snapshot.display;
        if snapshot.show_saved_log {
            self.log.saved_log = true;
            self.show_latest_log(cx);
            if self.details.data.is_none() && !self.details.loading {
                self.refresh_details(cx);
            }
        } else {
            self.log.set_text(snapshot.text, false, snapshot.levels, cx);
            cx.notify();
        }
    }

    pub(super) fn show_latest_log(&mut self, cx: &mut Context<Self>) {
        if !self.log.follows_saved_log() {
            return;
        }
        let text = self
            .details
            .data
            .as_ref()
            .map(|data| data.latest_log.clone())
            .unwrap_or_default();
        self.log.set_text(text, true, Vec::new(), cx);
        cx.notify();
    }

    pub(super) fn find_log(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let query = self.log.search.read(cx).value();
        if query.trim().is_empty() || self.log.text.is_empty() {
            return;
        }
        self.log.hit = find_match(
            &self.log.text,
            query,
            self.log.hit.as_ref().map(|hit| hit.index),
            reverse,
        );
        self.log.missed = self.log.hit.is_none();
        if !self.log.missed {
            if self.log.tracking == Tracking::Following {
                self.log.tracking = Tracking::Browsing;
            }
            self.log.reveal_pending = true;
        }
        cx.notify();
    }

    fn clear_log(&mut self, cx: &mut Context<Self>) {
        if console::clear(&self.directory, self.log.launch_revision) {
            if self.log.tracking == Tracking::Browsing {
                self.log.tracking = Tracking::Following;
            }
            self.log.cancel_pending_upload();
            self.log.set_text(String::new(), false, Vec::new(), cx);
            self.log.reveal_pending = false;
            self.log
                .scroll
                .0
                .borrow()
                .base_handle
                .set_offset(gpui::point(px(0.), px(0.)));
        }
        self.refresh_log(cx);
        cx.notify();
    }

    fn toggle_log_follow(&mut self, cx: &mut Context<Self>) {
        match self.log.tracking {
            Tracking::Following => console::set_paused(&self.directory, true),
            Tracking::Paused => console::set_paused(&self.directory, false),
            Tracking::Browsing => self.log.tracking = Tracking::Following,
        }
        self.refresh_log(cx);
        if self.log.tracking == Tracking::Following {
            self.log.reveal_pending = false;
            self.log.scroll_to_latest();
        }
        cx.notify();
    }

    fn console_toggle(
        &self,
        id: &'static str,
        label: &'static str,
        property: fn(&mut console::Display) -> &mut bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut display = self.log.display;
        let checked = *property(&mut display);
        let mark = if checked { "✓" } else { "□" };
        downloads::download_control(
            button(id, format!("{mark} {label}"), true)
                .role(Role::CheckBox)
                .aria_label(label)
                .aria_toggled(if checked {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                }),
            id,
            true,
            cx,
            move |editor, _, cx| {
                let value = property(&mut editor.log.display);
                *value = !*value;
                console::set_display(&editor.directory, editor.log.display);
                cx.notify();
            },
        )
    }

    pub(super) fn log_panel(&mut self, window: &Window, cx: &Context<Self>) -> Div {
        let ready = !self.log.text.is_empty();
        let searchable = ready && !self.log.search.read(cx).value().trim().is_empty();
        let (font, points) = theme::console_font();
        self.log.layout_rows(font.clone(), points, window, cx);
        if std::mem::take(&mut self.log.reveal_pending) {
            self.log.reveal_hit(window, font.clone(), points);
        }
        let rows = uniform_list(
            "console-lines",
            self.log.rows.len(),
            cx.processor(move |editor, indices: Range<usize>, _, _| {
                let log = &editor.log;
                indices
                    .filter_map(|index| {
                        let row = log.rows.get(index)?;
                        let text = &log.text[row.range.clone()];
                        let (foreground, background) = if log.display.colors {
                            let level = log.levels.get(row.line).copied().unwrap_or_default();
                            let start =
                                log.text[..row.range.start].rfind('\n').map_or(0, |i| i + 1);
                            theme::live_log_colors(&log.text[start..row.range.end], level)
                        } else {
                            (None, None)
                        };
                        let highlight = log.hit.as_ref().and_then(|hit| {
                            let start = hit.range.start.max(row.range.start);
                            let end = hit.range.end.min(row.range.end);
                            (start < end).then(|| {
                                (
                                    start - row.range.start..end - row.range.start,
                                    HighlightStyle {
                                        color: theme::override_color("controls.selectedLogText")
                                            .map(Into::into),
                                        background_color: Some(
                                            theme::override_color("controls.logSelection")
                                                .unwrap_or_else(|| color("window.selection"))
                                                .into(),
                                        ),
                                        ..Default::default()
                                    },
                                )
                            })
                        });
                        Some(
                            div()
                                .h(px(points + 8.))
                                .whitespace_nowrap()
                                .pl(px(8.))
                                .pr(px(20.))
                                .when_some(foreground, |row, color| row.text_color(color))
                                .when_some(background, |row, color| row.bg(color))
                                .child(StyledText::new(text.to_owned()).with_highlights(highlight)),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .when(!self.log.display.wrap, |rows| {
            rows.with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(Some(self.log.widest.0))
        })
        .size_full()
        .track_scroll(&self.log.scroll)
        .text_size(px(points))
        .font_family(font);
        let find = |id, label, reverse| {
            downloads::download_control(
                button(id, label, searchable),
                id,
                searchable,
                cx,
                move |editor, window, cx| editor.find_log(reverse || window.modifiers().shift, cx),
            )
        };
        let status = self
            .log
            .hit
            .as_ref()
            .map(|hit| format!("Match {} of {}", hit.index + 1, hit.total))
            .or_else(|| self.log.missed.then(|| "No matching log lines.".into()));
        let (follow, follow_status) = match self.log.tracking {
            Tracking::Following if self.log.saved_log => ("Pause", "No live console output"),
            Tracking::Following => ("Pause", "Following console output"),
            Tracking::Browsing => ("Follow", "Viewing a search result"),
            Tracking::Paused => ("Follow", "Console output is paused"),
        };
        let can_follow = (ready && !self.log.saved_log) || self.log.tracking != Tracking::Following;
        div()
            .px_5()
            .py_3()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(125.))
                            .child(self.log.search.clone())
                            .on_key_down(cx.listener(
                                |editor, event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key == "enter"
                                        && !editor.log.search.read(cx).is_composing()
                                    {
                                        editor.find_log(event.keystroke.modifiers.shift, cx);
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                    )
                    .child(find("console-previous", "Find Previous", true))
                    .child(find("console-next", "Find Next", false)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(self.console_toggle(
                        "console-wrap",
                        "Wrap lines",
                        |display| &mut display.wrap,
                        cx,
                    ))
                    .child(self.console_toggle(
                        "console-colors",
                        "Colors",
                        |display| &mut display.colors,
                        cx,
                    ))
                    .child(downloads::download_control(
                        button("console-follow", follow, can_follow)
                            .aria_description(follow_status),
                        "console-follow",
                        can_follow,
                        cx,
                        |editor, _, cx| editor.toggle_log_follow(cx),
                    ))
                    .child(downloads::download_control(
                        button("console-copy", "Copy Log", ready),
                        "console-copy",
                        ready,
                        cx,
                        |editor, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                editor.log.text.clone(),
                            ))
                        },
                    ))
                    .child(downloads::download_control(
                        button("console-upload", "Upload Log", self.can_upload_console()),
                        "console-upload",
                        self.can_upload_console(),
                        cx,
                        |editor, _, cx| editor.prepare_console_upload(cx),
                    ))
                    .child(downloads::download_control(
                        button("console-clear", "Clear", ready),
                        "console-clear",
                        ready,
                        cx,
                        |editor, window, cx| {
                            editor.clear_log(cx);
                            window.focus(&editor.focus, cx);
                        },
                    )),
            )
            .children(self.console_upload_status(cx))
            .when(ready && self.log.saved_log, |panel| {
                panel.child(
                    div()
                        .id("console-saved-log")
                        .accessibility_id("console-saved-log")
                        .role(Role::Status)
                        .aria_label("Latest saved game log")
                        .text_color(color("window.mutedText"))
                        .child("Latest saved game log"),
                )
            })
            .when_some(status, |panel, status| {
                panel.child(
                    div()
                        .id("console-search-status")
                        .accessibility_id("console-search-status")
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .child(status),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(6.))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .bg(color("controls.logBackground"))
                    .when_else(
                        ready,
                        |body| {
                            let scroll = &self.log.scroll.0.borrow().base_handle;
                            let rows = with_scrollbar("instance-log-scrollbar", scroll, rows);
                            if self.log.display.wrap {
                                body.child(rows)
                            } else {
                                body.child(
                                    super::super::scrollbar::horizontal_viewport(
                                        scroll,
                                        color("controls.logBackground"),
                                        rows,
                                    )
                                    .flex_1()
                                    .min_h_0(),
                                )
                                .child(
                                    super::super::scrollbar::horizontal_track(
                                        "console-horizontal-scrollbar",
                                        scroll,
                                    ),
                                )
                            }
                        },
                        |body| {
                            let message = if self.log.follows_saved_log() && self.details.loading {
                                "Loading the latest game log…"
                            } else {
                                "No console output available."
                            };
                            body.child(
                                div()
                                    .id("console-empty")
                                    .accessibility_id("console-empty")
                                    .role(Role::Status)
                                    .aria_label(message)
                                    .p_3()
                                    .text_color(color("window.mutedText"))
                                    .child(message),
                            )
                        },
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{find_match, reveal_offset};
    use gpui::px;

    #[test]
    fn unwrapped_search_tracks_both_directions_and_oversized_hits() {
        assert_eq!(
            reveal_offset(px(0.), px(200.), px(600.)..px(640.)),
            px(520.)
        );
        assert_eq!(reveal_offset(px(520.), px(200.), px(40.)..px(80.)), px(0.));
        assert_eq!(reveal_offset(px(20.), px(200.), px(40.)..px(80.)), px(20.));
        assert_eq!(
            reveal_offset(px(0.), px(200.), px(600.)..px(900.)),
            px(600.)
        );
    }

    #[test]
    fn both_directions_wrap_and_select_individual_occurrences() {
        let text = "cat CAT\ncAt";
        let last = find_match(text, "CaT", None, true).unwrap();
        assert_eq!((last.range, last.index, last.total), (8..11, 2, 3));
        assert_eq!(find_match(text, "CAT", Some(2), false).unwrap().range, 0..3);
        assert_eq!(find_match(text, "cat", Some(0), true).unwrap().range, 8..11);
        assert_eq!(find_match(text, "cat", Some(2), true).unwrap().range, 4..7);
        assert!(find_match(text, "missing", None, true).is_none());
        assert!(find_match(text, "", None, false).is_none());
    }

    #[test]
    fn highlights_use_original_utf8_offsets_after_case_expansion() {
        let text = "İstanbul 🐑 ÉCOLE";
        let hit = find_match(text, "école", None, false).unwrap();
        assert_eq!(&text[hit.range], "ÉCOLE");
    }
}
