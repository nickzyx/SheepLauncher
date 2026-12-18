mod caret;

use std::ops::Range;

use crate::workspace::theme::color;
use gpui::{
    AccessibleAction, App, Bounds, ClipboardItem, Context, CursorStyle, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, GlobalElementId,
    InspectorElementId, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, Render, Role, ShapedLine, SharedString, Style, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, div, fill, point, prelude::*, px, relative,
};

fn word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

enum Presentation {
    Boxed,
    Inline,
    Palette,
}

pub(super) struct TextInput {
    focus: FocusHandle,
    value: String,
    placeholder: SharedString,
    translate_placeholder: bool,
    accessible_label: Option<SharedString>,
    accessible_id: Option<SharedString>,
    anchor: usize,
    cursor: usize,
    caret: caret::CaretBlink,
    marked: Option<Range<usize>>,
    layout: Option<TextLayout>,
    multiline: bool,
    visible_rows: f32,
    inset: bool,
    presentation: Presentation,
    selecting: bool,
    secret: bool,
    hide_accessible_value: bool,
}

impl TextInput {
    pub(super) fn new(
        value: impl Into<String>,
        placeholder: impl Into<SharedString>,
        cx: &Context<Self>,
    ) -> Self {
        let value = value.into();
        Self {
            focus: cx.focus_handle().tab_stop(true),
            anchor: 0,
            cursor: value.len(),
            caret: caret::CaretBlink::default(),
            value,
            placeholder: placeholder.into(),
            translate_placeholder: true,
            accessible_label: None,
            accessible_id: None,
            marked: None,
            layout: None,
            multiline: false,
            visible_rows: 1.0,
            inset: false,
            presentation: Presentation::Boxed,
            selecting: false,
            secret: false,
            hide_accessible_value: false,
        }
    }

    pub(super) fn visible_rows(mut self, rows: f32) -> Self {
        self.multiline = true;
        self.visible_rows = rows;
        self
    }

    pub(super) fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    pub(super) fn hide_accessible_value(mut self) -> Self {
        self.hide_accessible_value = true;
        self
    }

    pub(super) fn inset(mut self) -> Self {
        self.inset = true;
        self
    }

    pub(super) fn inline(mut self) -> Self {
        self.presentation = Presentation::Inline;
        self
    }

    pub(super) fn verbatim_placeholder(mut self) -> Self {
        self.translate_placeholder = false;
        self
    }

    fn placeholder_text(&self) -> SharedString {
        if self.translate_placeholder {
            super::preferences::translate(&self.placeholder)
        } else {
            self.placeholder.clone()
        }
    }

    pub(super) fn present_in_palette(&mut self, label: &'static str) {
        self.presentation = Presentation::Palette;
        self.accessible_label = Some(label.into());
    }

    pub(super) fn accessible_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessible_label = Some(label.into());
        self
    }

    pub(super) fn accessible_id(mut self, id: impl Into<SharedString>) -> Self {
        self.accessible_id = Some(id.into());
        self
    }

    pub(super) fn value(&self) -> &str {
        &self.value
    }

    pub(super) fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    pub(super) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub(super) fn set_hint(&mut self, value: String, cx: &mut Context<Self>) {
        if !self.translate_placeholder && self.placeholder.as_ref() == value {
            return;
        }
        self.placeholder = value.into();
        self.translate_placeholder = false;
        cx.notify();
    }

    pub(super) fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        self.value = value;
        self.cursor = self.value.len();
        self.anchor = self.cursor;
        self.marked = None;
        self.caret.reset();
        cx.notify();
    }

    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(Some(0..self.value.encode_utf16().count()), "", window, cx);
    }

    fn selected(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn select(&mut self, offset: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        self.cursor = offset;
        if !extend {
            self.anchor = offset;
        }
        self.caret.reset();
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        let range = self.selected();
        let previous = self.value[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index);
        let next = self.value[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |character| self.cursor + character.len_utf8());

        let word_left = || {
            self.value[..self.cursor]
                .char_indices()
                .rev()
                .skip_while(|(_, ch)| !word_character(*ch))
                .find(|(_, ch)| !word_character(*ch))
                .map_or(0, |(index, ch)| index + ch.len_utf8())
        };
        let word_right = || {
            self.value[self.cursor..]
                .char_indices()
                .skip_while(|(_, ch)| !word_character(*ch))
                .find(|(_, ch)| !word_character(*ch))
                .map_or(self.value.len(), |(index, _)| self.cursor + index)
        };

        match (stroke.key.as_str(), modifiers.platform) {
            ("a", true) => {
                self.anchor = 0;
                self.select(self.value.len(), true, window, cx);
            }
            ("c" | "x", true) => {
                if !self.secret && !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.value[range].to_owned()));
                    if stroke.key == "x" {
                        self.replace_text_in_range(None, "", window, cx);
                    }
                }
            }
            ("v", true) => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_text_in_range(None, &text, window, cx);
                }
            }
            ("left", _) => {
                let offset = if modifiers.platform {
                    0
                } else if modifiers.alt {
                    word_left()
                } else if modifiers.shift || range.is_empty() {
                    previous
                } else {
                    range.start
                };
                self.select(offset, modifiers.shift, window, cx);
            }
            ("right", _) => {
                let offset = if modifiers.platform {
                    self.value.len()
                } else if modifiers.alt {
                    word_right()
                } else if modifiers.shift || range.is_empty() {
                    next
                } else {
                    range.end
                };
                self.select(offset, modifiers.shift, window, cx);
            }
            ("enter", _) if self.multiline && !modifiers.platform => {
                self.replace_text_in_range(None, "\n", window, cx);
            }
            ("up" | "down", _) if self.multiline => {
                let Some(layout) = self.layout.as_ref() else {
                    return;
                };
                let mut position = layout.position(self.cursor);
                position.y += if stroke.key == "up" {
                    -layout.line_height
                } else {
                    layout.line_height
                };
                self.select(self.offset_for_point(position), modifiers.shift, window, cx);
            }
            ("home", _) => self.select(0, modifiers.shift, window, cx),
            ("end", _) => self.select(self.value.len(), modifiers.shift, window, cx),
            ("backspace" | "delete", _) => {
                if range.is_empty() && self.marked.is_none() {
                    self.anchor = match (stroke.key.as_str(), modifiers.platform, modifiers.alt) {
                        ("backspace", true, _) => self.value[..self.cursor]
                            .rfind('\n')
                            .map_or(0, |index| index + 1),
                        ("delete", true, _) => self.value[self.cursor..]
                            .find('\n')
                            .map_or(self.value.len(), |index| self.cursor + index),
                        ("backspace", _, true) => word_left(),
                        ("delete", _, true) => word_right(),
                        ("backspace", _, _) => previous,
                        _ => next,
                    };
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn offset_for_point(&self, position: Point<Pixels>) -> usize {
        self.layout.as_ref().map_or(0, |layout| {
            self.value
                .floor_char_boundary(layout.index(position).min(self.value.len()))
        })
    }

    fn utf8_offset(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, character) in self.value.char_indices() {
            if units >= offset {
                return index;
            }
            units += character.len_utf16();
        }
        self.value.len()
    }

    fn utf16_offset(&self, offset: usize) -> usize {
        self.value[..offset].encode_utf16().count()
    }

    fn utf8_range(&self, range: Range<usize>) -> Range<usize> {
        self.utf8_offset(range.start)..self.utf8_offset(range.end)
    }

    fn utf16_range(&self, range: Range<usize>) -> Range<usize> {
        self.utf16_offset(range.start)..self.utf16_offset(range.end)
    }

    fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = range
            .map(|range| self.utf8_range(range))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.selected());
        let range = if self.secret && self.value == "••••••••" {
            0..self.value.len()
        } else {
            range
        };
        self.value.replace_range(range.clone(), text);
        let inserted = range.start..range.start + text.len();
        self.cursor = inserted.end;
        self.anchor = self.cursor;
        inserted
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.utf8_range(range);
        *actual = Some(self.utf16_range(range.clone()));
        (!self.secret).then(|| self.value[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_range(self.selected()),
            reversed: self.anchor > self.cursor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|range| self.utf16_range(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        self.caret.reset();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.multiline {
            self.replace(range, text);
        } else {
            self.replace(range, &text.replace(['\r', '\n'], " "));
        }
        self.unmark_text(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inserted = self.replace(range, text);
        if let Some(selection) = selection {
            let base = self.utf16_offset(inserted.start);
            let end = self.utf16_offset(inserted.end);
            self.anchor = self.utf8_offset(base.saturating_add(selection.start).min(end));
            self.cursor = self.utf8_offset(base.saturating_add(selection.end).min(end));
        }
        self.marked = (!inserted.is_empty()).then_some(inserted);
        self.caret.reset();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.utf8_range(range);
        let row = layout.row(range.start);
        let line = &layout.lines[row];
        let start = layout.position(range.start);
        let end = layout.position(range.end.min(line.start + line.shaped.text.len()));
        Some(Bounds::from_corners(
            start,
            point(end.x, start.y + layout.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.utf16_offset(self.offset_for_point(position)))
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(self
                .accessible_id
                .clone()
                .unwrap_or_else(|| "text-input".into()))
            .track_focus(&self.focus)
            .key_context("TextInput")
            .when_some(self.accessible_id.clone(), |field, id| {
                let input = cx.weak_entity();
                field.accessibility_id(id).when(!self.secret, |field| {
                    field.on_a11y_action(AccessibleAction::SetValue, move |data, window, cx| {
                        if let Some(accesskit::ActionData::Value(value)) = data {
                            let _ = input.update(cx, |this, cx| {
                                let end = this.value.encode_utf16().count();
                                this.replace_text_in_range(Some(0..end), value, window, cx);
                            });
                        }
                    })
                })
            })
            .when_some(self.accessible_label.clone(), |field, label| {
                field
                    .role(if self.multiline {
                        Role::MultilineTextInput
                    } else {
                        Role::TextInput
                    })
                    .aria_label(label)
                    .aria_placeholder(self.placeholder_text())
                    .when(!self.secret && !self.hide_accessible_value, |field| {
                        field.aria_value(self.value.clone())
                    })
            })
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.selecting = true;
                    if event.click_count > 1 {
                        this.anchor = 0;
                        this.select(this.value.len(), true, window, cx);
                    } else {
                        this.select(
                            this.offset_for_point(event.position),
                            event.modifiers.shift,
                            window,
                            cx,
                        );
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.selecting {
                    this.select(this.offset_for_point(event.position), true, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .cursor(CursorStyle::IBeam)
            .flex_1()
            .min_w_0()
            .w_full()
            .overflow_hidden()
            .when(matches!(self.presentation, Presentation::Boxed), |field| {
                field
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(color(if self.inset {
                        "controls.insetBorder"
                    } else {
                        "controls.inputBorder"
                    }))
                    .focus(|field| field.border_color(color("controls.focus")))
                    .bg(color(if self.inset {
                        "controls.insetInput"
                    } else {
                        "window.background"
                    }))
                    .text_color(color("window.text"))
                    .px_2()
                    .py_1()
            })
            .child(InputText(cx.entity()))
    }
}

struct TextLine {
    start: usize,
    shaped: ShapedLine,
}

struct TextLayout {
    lines: Vec<TextLine>,
    origin: Point<Pixels>,
    line_height: Pixels,
}

impl TextLayout {
    fn row(&self, offset: usize) -> usize {
        self.lines
            .partition_point(|line| line.start <= offset)
            .saturating_sub(1)
    }

    fn position(&self, offset: usize) -> Point<Pixels> {
        let row = self.row(offset);
        let line = &self.lines[row];
        self.line_origin(row) + point(line.shaped.x_for_index(offset - line.start), px(0.0))
    }

    fn caret_bounds(&self, offset: usize, font_size: Pixels) -> Bounds<Pixels> {
        let line = &self.lines[self.row(offset)].shaped;
        let text_height = line.ascent + line.descent;
        let height = if text_height > px(0.) {
            text_height
        } else {
            font_size
        }
        .min(self.line_height);
        let origin = self.position(offset) + point(px(0.), (self.line_height - height) / 2.);
        Bounds::from_corners(origin, origin + point(px(1.), height))
    }

    fn index(&self, position: Point<Pixels>) -> usize {
        let row = ((position.y - self.origin.y) / self.line_height) as usize;
        let line = &self.lines[row.min(self.lines.len().saturating_sub(1))];
        line.start + line.shaped.closest_index_for_x(position.x - self.origin.x)
    }

    fn line_origin(&self, row: usize) -> Point<Pixels> {
        self.origin + point(px(0.0), self.line_height * row as f32)
    }
}

struct InputText(Entity<TextInput>);

impl Element for InputText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let rows = self.0.read(cx).visible_rows;
        style.size.height = (window.line_height() * rows).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.0.read(cx);
        let focus = input.focus.clone();
        let focused = focus.is_focused(window);
        let style = window.text_style();
        let empty = input.value.is_empty();
        let display = if empty {
            input.placeholder_text().to_string()
        } else if input.secret && input.value != "••••••••" {
            "*".repeat(input.value.len())
        } else if input.multiline {
            input.value.replace('\r', " ")
        } else {
            input.value.replace(['\r', '\n'], " ")
        };
        let range = input.selected();
        let cursor_offset = input.cursor;
        let foreground = match input.presentation {
            Presentation::Palette => color("commandPalette.text").into(),
            _ => super::theme::role_color("Text")
                .map(Into::into)
                .unwrap_or(style.color),
        };
        let text_color = if empty {
            color(match input.presentation {
                Presentation::Palette => "commandPalette.mutedText",
                Presentation::Inline => "controls.placeholder",
                Presentation::Boxed => "window.mutedText",
            })
            .into()
        } else {
            foreground
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let mut start = 0;
        let lines = display
            .split('\n')
            .map(|text| {
                let end = start + text.len();
                let run = TextRun {
                    len: text.len(),
                    font: style.font(),
                    color: text_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let runs = match &input.marked {
                    Some(mark) if mark.start < end && mark.end > start => {
                        let before = mark.start.saturating_sub(start);
                        let marked_end = mark.end.min(end) - start;
                        vec![
                            TextRun {
                                len: before,
                                ..run.clone()
                            },
                            TextRun {
                                len: marked_end - before,
                                underline: Some(UnderlineStyle {
                                    color: None,
                                    thickness: px(1.0),
                                    wavy: false,
                                }),
                                ..run.clone()
                            },
                            TextRun {
                                len: run.len - marked_end,
                                ..run
                            },
                        ]
                    }
                    _ => vec![run],
                };
                let shaped =
                    window
                        .text_system()
                        .shape_line(text.to_owned().into(), font_size, &runs, None);
                let line = TextLine { start, shaped };
                start = end + 1;
                line
            })
            .collect();
        let mut layout = TextLayout {
            lines,
            origin: bounds.origin,
            line_height: window.line_height(),
        };
        if focused {
            let cursor = layout.position(cursor_offset);
            layout.origin.x -= (cursor.x - bounds.right() + px(2.0)).max(px(0.0));
            layout.origin.y -= (cursor.y + layout.line_height - bounds.bottom()).max(px(0.0));
        }

        for (row, line) in layout.lines.iter().enumerate() {
            let origin = layout.line_origin(row);
            if origin.y + layout.line_height <= bounds.top() || origin.y >= bounds.bottom() {
                continue;
            }
            let line_end = line.start + line.shaped.text.len();
            if focused && !range.is_empty() && range.start <= line_end && range.end > line.start {
                let selection_start = line
                    .shaped
                    .x_for_index(range.start.saturating_sub(line.start));
                let selection_end = if range.end > line_end {
                    line.shaped.x_for_index(line.shaped.text.len()) + px(3.0)
                } else {
                    line.shaped.x_for_index(range.end - line.start)
                };
                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(origin.x + selection_start, origin.y),
                        point(origin.x + selection_end, origin.y + layout.line_height),
                    ),
                    color("controls.textSelection"),
                ));
            }
            _ = line.shaped.paint(
                origin,
                layout.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }

        let caret = layout.caret_bounds(cursor_offset, font_size);
        let in_view = focused
            && window.is_window_active()
            && range.is_empty()
            && caret.intersects(&window.content_mask().bounds);
        let opacity = self.0.update(cx, |input, cx| {
            input.layout = Some(layout);
            input.caret_opacity(in_view, window, cx)
        });
        if opacity > 0. {
            window.paint_quad(fill(caret, color("window.accentText").opacity(opacity)));
        }
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
    }
}
