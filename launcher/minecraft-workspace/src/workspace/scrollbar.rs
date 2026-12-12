use std::{cell::Cell, panic::Location, rc::Rc};

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, Div, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, ScrollHandle, Style, Window, div, fill,
    point, prelude::*, px, relative, size,
};

use super::theme::color;

const TRACK_WIDTH: f32 = 12.0;
const TRACK_INSET: f32 = 3.0;
const MIN_THUMB: f32 = 20.0;

pub(super) fn with_scrollbar(
    id: &'static str,
    handle: &ScrollHandle,
    content: impl IntoElement,
) -> Div {
    with_track(id, handle, content, None)
}

pub(super) fn with_preview_scrollbar(
    handle: &ScrollHandle,
    scale: f32,
    content: impl IntoElement,
) -> Div {
    with_track("preview-library-scrollbar", handle, content, Some(scale))
}

fn with_track(
    id: &'static str,
    handle: &ScrollHandle,
    content: impl IntoElement,
    preview_scale: Option<f32>,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .w_full()
        .child(content)
        .child(
            div()
                .absolute()
                .right_0()
                .top_0()
                .bottom_0()
                .w(px(TRACK_WIDTH * preview_scale.unwrap_or(1.)))
                .child(Track {
                    id,
                    handle: handle.clone(),
                    preview_scale,
                }),
        )
}

#[derive(Clone, Copy)]
struct Thumb {
    top: Pixels,
    length: Pixels,
    travel: Pixels,
    max_offset: Pixels,
}

impl Thumb {
    fn new(track: Pixels, viewport: Pixels, max_offset: Pixels, offset: Pixels) -> Option<Self> {
        if track <= px(0.0) || viewport <= px(0.0) || max_offset <= px(0.0) {
            return None;
        }
        let ratio = viewport / (viewport + max_offset);
        let minimum = px(MIN_THUMB).min(track * 0.5);
        let length = (track * ratio).clamp(minimum, track);
        let travel = track - length;
        let top = travel * (-offset / max_offset).clamp(0.0, 1.0);
        Some(Self {
            top,
            length,
            travel,
            max_offset,
        })
    }

    fn grab_fraction(self, pointer: Pixels) -> f32 {
        let position = pointer - self.top;
        if position >= px(0.0) && position <= self.length {
            position / self.length
        } else {
            0.5
        }
    }

    fn offset_at(self, pointer: Pixels, grab_fraction: f32) -> Pixels {
        if self.travel <= px(0.0) {
            return px(0.0);
        }
        let top = pointer - self.length * grab_fraction;
        -self.max_offset * (top / self.travel).clamp(0.0, 1.0)
    }
}

type Drag = Rc<Cell<Option<f32>>>;

struct Track {
    id: &'static str,
    handle: ScrollHandle,
    preview_scale: Option<f32>,
}

struct TrackFrame {
    bounds: Bounds<Pixels>,
    thumb: Thumb,
    interaction: Option<(Hitbox, Drag)>,
}

impl Element for Track {
    type RequestLayoutState = ();
    type PrepaintState = Option<TrackFrame>;

    fn id(&self) -> Option<ElementId> {
        Some((ElementId::from(self.id), "scrollbar-track").into())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Option<TrackFrame> {
        // The content sibling updates the handle during its prepaint, including on the first frame.
        let scale = self.preview_scale.unwrap_or(1.);
        let inset = px(TRACK_INSET * scale);
        let viewport = self.handle.bounds();
        let top = bounds.top().max(viewport.top()) + inset;
        let bottom = bounds.bottom().min(viewport.bottom()) - inset;
        let height = bottom - top;
        let thumb = Thumb::new(
            height / scale,
            viewport.size.height / scale,
            self.handle.max_offset().y / scale,
            self.handle.offset().y / scale,
        )?;
        let bounds = Bounds::new(point(bounds.left(), top), size(bounds.size.width, height));
        let interaction = if self.preview_scale.is_none() {
            let drag = window.with_element_state(id?, |state: Option<Drag>, _| {
                let state = state.unwrap_or_default();
                (state.clone(), state)
            });
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
            Some((hitbox, drag))
        } else {
            None
        };
        Some(TrackFrame {
            bounds,
            thumb,
            interaction,
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Option<TrackFrame>,
        window: &mut Window,
        _: &mut App,
    ) {
        let Some(TrackFrame {
            bounds,
            thumb,
            interaction,
        }) = frame
        else {
            return;
        };
        let scale = self.preview_scale.unwrap_or(1.);
        let inset = px(TRACK_INSET * scale);
        let track = Bounds::new(
            point(bounds.left() + inset, bounds.top()),
            size(bounds.size.width - inset * 2., bounds.size.height),
        );
        let handle = Bounds::new(
            point(track.left(), track.top() + thumb.top * scale),
            size(track.size.width, thumb.length * scale),
        );
        let dragging = interaction
            .as_ref()
            .is_some_and(|(_, drag)| drag.get().is_some());
        let corner = px(3. * scale);
        window.paint_quad(fill(track, color("window.border")).corner_radii(corner));
        window.paint_quad(
            fill(
                handle,
                color(if dragging {
                    "window.mutedText"
                } else {
                    "controls.subdued"
                }),
            )
            .corner_radii(corner),
        );
        let Some((hitbox, drag)) = interaction else {
            return;
        };
        window.set_cursor_style(
            if dragging {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            },
            hitbox,
        );

        let thumb = *thumb;
        let track_top = bounds.top();
        let hovered = hitbox.clone();
        let dragging = drag.clone();
        let scroll = self.handle.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hovered.is_hovered(window)
            {
                let pointer = event.position.y - track_top;
                let grab_fraction = thumb.grab_fraction(pointer);
                dragging.set(Some(grab_fraction));
                if pointer < thumb.top || pointer > thumb.top + thumb.length {
                    set_offset(&scroll, thumb.offset_at(pointer, grab_fraction));
                }
                window.refresh();
                cx.stop_propagation();
            }
        });

        let dragging = drag.clone();
        let scroll = self.handle.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && let Some(grab_fraction) = dragging.get()
            {
                if event.pressed_button == Some(MouseButton::Left) {
                    set_offset(
                        &scroll,
                        thumb.offset_at(event.position.y - track_top, grab_fraction),
                    );
                    cx.stop_propagation();
                } else {
                    dragging.set(None);
                }
                window.refresh();
            }
        });

        let dragging = drag.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && dragging.take().is_some()
            {
                window.refresh();
                cx.stop_propagation();
            }
        });

        let hovered = hitbox.clone();
        let line_height = window.line_height();
        let scroll = self.handle.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hovered.should_handle_scroll(window) {
                let current = scroll.offset().y;
                let next = (current + event.delta.pixel_delta(line_height).y)
                    .clamp(-scroll.max_offset().y, px(0.0));
                if next != current {
                    set_offset(&scroll, next);
                    window.refresh();
                    cx.stop_propagation();
                }
            }
        });
    }
}

fn set_offset(handle: &ScrollHandle, offset: Pixels) {
    handle.set_offset(point(handle.offset().x, offset));
}
