use std::{cell::Cell, panic::Location, rc::Rc};

use gpui::{
    AccessibleAction, App, Bounds, CursorStyle, DispatchPhase, Div, Element, ElementId,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Rgba, ScrollEvent,
    ScrollHandle, Stateful, Style, Window, canvas, div, fill, linear_color_stop, linear_gradient,
    point, prelude::*, px, relative, size,
};

use super::theme::color;

const TRACK_WIDTH: f32 = 12.0;
const TRACK_INSET: f32 = 3.0;
const HORIZONTAL_TRACK_HEIGHT: f32 = 10.0;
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

pub(super) fn horizontal_track(id: &'static str, handle: &ScrollHandle) -> Div {
    div()
        .flex_none()
        .w_full()
        .h(px(HORIZONTAL_TRACK_HEIGHT))
        .child(Track {
            id,
            handle: handle.clone(),
            axis: Axis::Horizontal,
            preview_scale: None,
        })
}

pub(super) fn horizontal_viewport(
    handle: &ScrollHandle,
    surface: Rgba,
    content: impl IntoElement,
) -> Div {
    let wheel_scroll = handle.clone();
    let edge_scroll = handle.clone();
    div()
        .relative()
        .min_w_0()
        .flex()
        .flex_col()
        // The scrollable child handles wheel events first in the bubble phase.
        // Restore its horizontal offset while leaving vertical scrolling intact.
        .child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |_, hitbox, window, _| {
                    let handle = wheel_scroll.clone();
                    let before = Cell::new(None);
                    window.on_mouse_event(move |_: &ScrollEvent, phase, window, _| match phase {
                        DispatchPhase::Capture => before.set(
                            hitbox
                                .should_handle_scroll(window)
                                .then(|| handle.offset().x),
                        ),
                        DispatchPhase::Bubble => {
                            if let Some(x) = before.take() {
                                let offset = handle.offset();
                                if x != offset.x {
                                    handle.set_offset(point(x, offset.y));
                                }
                            }
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(content)
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let bounds = edge_scroll.bounds();
                    let width = px(16.).min(bounds.size.width / 2.);
                    let offset = -edge_scroll.offset().x;
                    let visible = [
                        (bounds.left(), 90., offset),
                        (
                            bounds.right() - width,
                            270.,
                            edge_scroll.max_offset().x - offset,
                        ),
                    ];
                    for (left, direction, remaining) in visible {
                        if remaining > px(0.5) && width > px(0.) {
                            let edge = Bounds::new(
                                point(left, bounds.top()),
                                size(width, bounds.size.height),
                            );
                            window.paint_quad(fill(
                                edge,
                                linear_gradient(
                                    direction,
                                    linear_color_stop(surface, 0.),
                                    linear_color_stop(surface.opacity(0.), 1.),
                                ),
                            ));
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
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
                    axis: Axis::Vertical,
                    preview_scale,
                }),
        )
}

#[derive(Clone, Copy)]
struct Thumb {
    start: Pixels,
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
        let start = travel * (-offset / max_offset).clamp(0.0, 1.0);
        Some(Self {
            start,
            length,
            travel,
            max_offset,
        })
    }

    fn grab_fraction(self, pointer: Pixels) -> f32 {
        let position = pointer - self.start;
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
        let start = pointer - self.length * grab_fraction;
        -self.max_offset * (start / self.travel).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    pub(super) fn region(self, id: impl Into<ElementId>, handle: &ScrollHandle) -> Stateful<Div> {
        let region = div().id(id).track_scroll(handle);
        let (mut region, back, forward) = match self {
            Self::Horizontal => (
                region.overflow_x_scroll().restrict_scroll_to_axis(),
                AccessibleAction::ScrollLeft,
                AccessibleAction::ScrollRight,
            ),
            Self::Vertical => (
                region.overflow_y_scroll(),
                AccessibleAction::ScrollUp,
                AccessibleAction::ScrollDown,
            ),
        };
        for (action, direction) in [(back, 1.), (forward, -1.)] {
            let handle = handle.clone();
            region = region.on_a11y_action(action, move |_, window, _| {
                let size = handle.bounds().size;
                let page = self.coordinate(point(size.width, size.height)) * 0.85;
                let offset = self.coordinate(handle.offset()) + page * direction;
                self.set_offset(
                    &handle,
                    offset.clamp(-self.coordinate(handle.max_offset()), px(0.)),
                );
                window.refresh();
            });
        }
        region
    }

    pub(super) fn contain_scroll(
        self,
        handle: &ScrollHandle,
    ) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + use<> {
        let handle = handle.clone();
        move |_, _, cx| {
            if self.coordinate(handle.max_offset()) > px(0.) {
                cx.stop_propagation();
            }
        }
    }

    fn coordinate(self, position: Point<Pixels>) -> Pixels {
        match self {
            Self::Horizontal => position.x,
            Self::Vertical => position.y,
        }
    }

    fn set_offset(self, handle: &ScrollHandle, offset: Pixels) {
        let mut position = handle.offset();
        match self {
            Self::Horizontal => position.x = offset,
            Self::Vertical => position.y = offset,
        }
        handle.set_offset(position);
    }
}

type Drag = Rc<Cell<Option<f32>>>;

struct Track {
    id: &'static str,
    handle: ScrollHandle,
    axis: Axis,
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
        let scale = self.preview_scale.unwrap_or(1.);
        let viewport = self.handle.bounds();
        let (bounds, track_length, viewport_length) = match self.axis {
            Axis::Horizontal => {
                let left = bounds.left().max(viewport.left());
                let right = bounds.right().min(viewport.right());
                let width = right - left;
                (
                    Bounds::new(point(left, bounds.top()), size(width, bounds.size.height)),
                    width,
                    viewport.size.width,
                )
            }
            Axis::Vertical => {
                let inset = px(TRACK_INSET * scale);
                let top = bounds.top().max(viewport.top()) + inset;
                let bottom = bounds.bottom().min(viewport.bottom()) - inset;
                let height = bottom - top;
                (
                    Bounds::new(point(bounds.left(), top), size(bounds.size.width, height)),
                    height,
                    viewport.size.height,
                )
            }
        };
        let thumb = Thumb::new(
            track_length / scale,
            viewport_length / scale,
            self.axis.coordinate(self.handle.max_offset()) / scale,
            self.axis.coordinate(self.handle.offset()) / scale,
        )?;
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
        let dragging = interaction
            .as_ref()
            .is_some_and(|(_, drag)| drag.get().is_some());
        let (track, handle, corner) = match self.axis {
            Axis::Horizontal => (
                *bounds,
                Bounds::new(
                    point(bounds.left() + thumb.start, bounds.top()),
                    size(thumb.length, bounds.size.height),
                ),
                px(HORIZONTAL_TRACK_HEIGHT / 2.),
            ),
            Axis::Vertical => {
                let inset = px(TRACK_INSET * scale);
                let track = Bounds::new(
                    point(bounds.left() + inset, bounds.top()),
                    size(bounds.size.width - inset * 2., bounds.size.height),
                );
                let handle = Bounds::new(
                    point(track.left(), track.top() + thumb.start * scale),
                    size(track.size.width, thumb.length * scale),
                );
                (track, handle, px(3. * scale))
            }
        };
        let thumb_color = if dragging {
            "controls.scrollbarDrag"
        } else {
            "controls.scrollbarThumb"
        };
        window.paint_quad(fill(track, color("controls.scrollbarTrack")).corner_radii(corner));
        window.paint_quad(fill(handle, color(thumb_color)).corner_radii(corner));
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
        let axis = self.axis;
        let track_start = axis.coordinate(bounds.origin);
        let hovered = hitbox.clone();
        let dragging = drag.clone();
        let scroll = self.handle.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hovered.is_hovered(window)
            {
                let pointer = axis.coordinate(event.position) - track_start;
                let grab_fraction = thumb.grab_fraction(pointer);
                dragging.set(Some(grab_fraction));
                if pointer < thumb.start || pointer > thumb.start + thumb.length {
                    axis.set_offset(&scroll, thumb.offset_at(pointer, grab_fraction));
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
                    axis.set_offset(
                        &scroll,
                        thumb.offset_at(
                            axis.coordinate(event.position) - track_start,
                            grab_fraction,
                        ),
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
            if matches!(axis, Axis::Vertical)
                && phase == DispatchPhase::Bubble
                && hovered.should_handle_scroll(window)
            {
                let current = axis.coordinate(scroll.offset());
                let delta = event.delta.pixel_delta(line_height).y;
                let next = (current + delta).clamp(-axis.coordinate(scroll.max_offset()), px(0.));
                if next != current {
                    axis.set_offset(&scroll, next);
                    window.refresh();
                    cx.stop_propagation();
                }
            }
        });
    }
}
