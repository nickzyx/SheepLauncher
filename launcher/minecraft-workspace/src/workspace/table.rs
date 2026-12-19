use std::time::{Duration, Instant};

use gpui::{
    App, Context, Div, ElementId, Entity, EntityId, FontWeight, Global, HitboxBehavior,
    IntoElement, Pixels, Role, ScrollHandle, Stateful, canvas, div, fill, prelude::*, px,
};

use super::{preferences::shell, theme::color, view::reveal::Reveal};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum RowPadding {
    Compact,
    #[default]
    Comfortable,
}

impl RowPadding {
    fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
        }
    }
}

#[derive(Default)]
struct TableDisplay {
    padding: RowPadding,
    open: Option<(EntityId, &'static str)>,
}

impl Global for TableDisplay {}

pub(super) fn row_size(cx: &App, comfortable: f32, compact: f32) -> Pixels {
    px(
        if cx
            .try_global::<TableDisplay>()
            .is_some_and(|state| state.padding == RowPadding::Compact)
        {
            compact
        } else {
            comfortable
        },
    )
}

pub(super) fn search<T: 'static>(
    id: &'static str,
    input: Entity<super::input::TextInput>,
    cx: &Context<T>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .flex_1()
        .min_w(px(120.))
        .child(shell::search_field(input).flex_1().min_w_0())
        .child(padding_button(id, cx))
}

pub(super) fn padding_button<T: 'static>(id: &'static str, cx: &Context<T>) -> Stateful<Div> {
    use super::{
        preferences::translate,
        view::add::{dropdown_menu, menu_choice},
    };

    let owner = (cx.entity_id(), id);
    let state = cx.try_global::<TableDisplay>();
    let padding = state.map_or_else(RowPadding::default, |state| state.padding);
    let open = state.is_some_and(|state| state.open == Some(owner));
    let trigger_id = format!("{id}-row-padding");
    let trigger = shell::dropdown_action(
        super::editor::button(trigger_id.clone(), "", true)
            .size(px(29.))
            .px_0()
            .aria_label(format!("Row padding: {}", translate(padding.label())))
            .aria_expanded(open)
            .child(crate::icons::inherited_glyph("miscellaneous").size(px(15.))),
        trigger_id,
        true,
        open,
        cx,
        move |_, _, cx| {
            cx.default_global::<TableDisplay>().open = if open { None } else { Some(owner) };
            cx.refresh_windows();
        },
    );
    let trigger = trigger.when(!open, |trigger| {
        super::account_window::hint_below(trigger, translate("Row padding"))
    });

    dropdown_menu(
        trigger,
        open.then(|| {
            div().flex().flex_col().gap(px(3.)).p(px(2.)).children(
                [RowPadding::Compact, RowPadding::Comfortable].map(|choice| {
                    let choice_id =
                        format!("{id}-row-padding/{}", choice.label().to_ascii_lowercase());
                    shell::dropdown_action(
                        menu_choice(
                            choice_id.clone(),
                            translate(choice.label()),
                            choice == padding,
                        )
                        .px(px(10.))
                        .py(px(5.)),
                        choice_id,
                        true,
                        false,
                        cx,
                        move |_, _, cx| {
                            let state = cx.default_global::<TableDisplay>();
                            state.padding = choice;
                            state.open = None;
                            cx.refresh_windows();
                        },
                    )
                }),
            )
        }),
        150.,
        cx,
        |_, cx| {
            cx.default_global::<TableDisplay>().open = None;
            cx.refresh_windows();
        },
    )
    .flex_none()
    .id(format!("{id}-padding-menu"))
    .on_key_down(cx.listener(|_, event: &gpui::KeyDownEvent, window, cx| {
        if event.keystroke.key == "escape"
            && cx
                .try_global::<TableDisplay>()
                .is_some_and(|state| state.open.is_some())
        {
            cx.default_global::<TableDisplay>().open = None;
            window.prevent_default();
            cx.stop_propagation();
            cx.refresh_windows();
        }
    }))
}

pub(super) const CONTENT_INSET: f32 = 8.;

pub(super) fn card() -> Div {
    shell::preferences_card()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
}

pub(super) fn toolbar() -> Div {
    div()
        .py_2()
        .px(px(CONTENT_INSET))
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
}

pub(super) fn header(columns: impl IntoIterator<Item = Div>) -> Div {
    row_with_height(
        px(29.),
        columns.into_iter().enumerate().flat_map(|(index, column)| {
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
        }),
    )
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

pub(super) fn row(cx: &App, columns: impl IntoIterator<Item = Div>) -> Div {
    row_with_height(row_size(cx, 29., 24.), columns)
}

fn row_with_height(height: Pixels, columns: impl IntoIterator<Item = Div>) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .px(px(CONTENT_INSET))
        .min_h(height)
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
