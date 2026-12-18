use std::time::{Duration, Instant};

use gpui::{
    Div, ElementId, FontWeight, HitboxBehavior, IntoElement, Role, ScrollHandle, Stateful, canvas,
    div, fill, prelude::*, px,
};

use super::{preferences::shell, theme::color, view::reveal::Reveal};

pub(super) fn card() -> Div {
    shell::preferences_card()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
}

pub(super) fn toolbar() -> Div {
    div()
        .py_2()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
}

pub(super) fn header(columns: impl IntoIterator<Item = Div>) -> Div {
    row(columns.into_iter().enumerate().flat_map(|(index, column)| {
        let separator = (index > 0).then(|| {
            div()
                .w_3()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(header_divider())
        });
        separator.into_iter().chain(std::iter::once(column))
    }))
    .gap_0()
    .border_1()
    .border_color(gpui::transparent_black())
    .font_weight(FontWeight::SEMIBOLD)
    .text_color(color("controls.secondary"))
}

pub(super) fn header_divider() -> Div {
    div()
        .w(px(1.))
        .h(px(14.))
        .flex_none()
        .bg(color("controls.divider"))
}

pub(super) fn row(columns: impl IntoIterator<Item = Div>) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .px_2()
        .min_h(px(29.))
        .children(columns)
}

pub(super) fn entry(
    id: impl Into<ElementId>,
    has_previous_row: bool,
    content: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .when(has_previous_row, |row| {
            row.border_t_1().border_color(color("controls.divider"))
        })
        .on_hover(|_, window, _| window.refresh())
        .child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                |bounds, hitbox, window, cx| {
                    let hovered = hitbox.is_hovered(window);
                    let now = Instant::now();
                    let progress = window.with_global_id("row-hover".into(), |id, window| {
                        window.with_element_state(id, |state: Option<Reveal>, _| {
                            let mut reveal = state.unwrap_or_else(|| {
                                Reveal::with_duration(now, Duration::from_millis(120))
                            });
                            let opacity = reveal.step(hovered, now, cx.reduce_motion());
                            (opacity, reveal)
                        })
                    });
                    if (hovered && progress < 1.) || (!hovered && progress > 0.) {
                        window.request_animation_frame();
                    }
                    if progress > 0. {
                        window.paint_quad(
                            fill(bounds, color("controls.button").opacity(progress))
                                .corner_radii(px(5.)),
                        );
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(content)
}

pub(super) fn choice_strip(
    id: &'static str,
    track_id: &'static str,
    label: &'static str,
    scroll: &ScrollHandle,
    items: impl IntoIterator<Item = impl IntoElement>,
) -> Div {
    use super::scrollbar;
    let row = scrollbar::Axis::Horizontal
        .region(id, scroll)
        .accessibility_id(id)
        .role(Role::Group)
        .aria_label(super::preferences::translate(label))
        .flex()
        .items_center()
        .h(px(29.))
        .min_w_0()
        .gap_2()
        .children(items);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .min_w_0()
        .gap_1()
        .child(scrollbar::horizontal_viewport(scroll, row))
        .child(scrollbar::horizontal_track(track_id, scroll))
}
