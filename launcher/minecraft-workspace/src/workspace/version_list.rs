use std::ops::Range;

use gpui::{
    AccessibleAction, App, Context, Div, FontWeight, IntoElement, KeyDownEvent, Pixels, Role,
    SharedString, Stateful, Toggled, UniformListScrollHandle, Window, div, prelude::*, px,
    uniform_list,
};

use crate::backend::Release;

use super::{preferences::translate, scrollbar::with_scrollbar, theme::color};

const ROW_HEIGHT: f32 = 28.0;

pub(super) fn table(
    count: usize,
    height: Pixels,
    scroll: Option<&UniformListScrollHandle>,
    cx: &App,
    rows: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<Stateful<Div>> + 'static,
) -> Div {
    table_with_ids(
        "minecraft-version-rows",
        "minecraft-version-scrollbar",
        count,
        height,
        scroll,
        cx,
        rows,
    )
}

pub(super) fn table_with_ids(
    rows_id: &'static str,
    scrollbar_id: &'static str,
    count: usize,
    height: Pixels,
    scroll: Option<&UniformListScrollHandle>,
    cx: &App,
    rows: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<Stateful<Div>> + 'static,
) -> Div {
    let row_height = super::table::row_size(cx, ROW_HEIGHT, 23.);
    let list = uniform_list(rows_id, count, rows)
        .w_full()
        .h(height.min(row_height * count as f32));
    let list = match scroll {
        Some(scroll) => with_scrollbar(
            scrollbar_id,
            &scroll.0.borrow().base_handle,
            list.track_scroll(scroll),
        )
        .flex_none()
        .into_any_element(),
        None => list.into_any_element(),
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(5.0))
        .border_1()
        .border_color(color("window.border"))
        .child(
            columns(
                version_column(translate("Version"), false),
                translate("Released"),
                translate("Type"),
            )
            .border_b_1()
            .border_color(color("window.border"))
            .bg(color("window.hover"))
            .text_size(px(12.0))
            .text_color(color("window.mutedText"))
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(list)
}

pub(super) fn row<T: 'static>(
    release: &Release,
    selected: bool,
    enabled: bool,
    cx: &Context<T>,
    choose: impl Fn(&mut T, &mut Window, &mut Context<T>, &str) + Clone + 'static,
) -> Stateful<Div> {
    let id = format!("minecraft-version/{}", release.version).into();
    let row = table_row(id, release, selected, enabled, cx);
    if !enabled {
        return row;
    }
    let version = release.version.clone();
    let click = choose.clone();
    let click_version = version.clone();
    let owner = cx.entity().downgrade();
    row.focusable()
        .tab_stop(true)
        .cursor_pointer()
        .focus_visible(|row| row.border_color(color("window.accent")))
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx, &click_version)))
        .on_key_down(|event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
            }
        })
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = owner.update(cx, |this, cx| choose(this, window, cx, &version));
        })
}

pub(super) fn table_row(
    id: SharedString,
    release: &Release,
    selected: bool,
    enabled: bool,
    cx: &App,
) -> Stateful<Div> {
    let label = release.version.clone();
    let date = release
        .release_time
        .split('T')
        .next()
        .unwrap_or_default()
        .to_owned();
    let kind = match release.kind.as_str() {
        "release" => translate("Release"),
        "snapshot" => translate("Snapshot"),
        "old_beta" => translate("Old Beta"),
        "old_alpha" => translate("Old Alpha"),
        "experiment" => translate("Experiment"),
        "" => "—".into(),
        kind => kind.to_owned().into(),
    };
    let aria_label = if release.recommended {
        format!("{label}, {}, {date}, {kind}", translate("Recommended"))
    } else {
        format!("{label}, {date}, {kind}")
    };
    columns(version_column(label, release.recommended), date, kind)
        .h(super::table::row_size(cx, ROW_HEIGHT, 23.))
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::RadioButton)
        .aria_label(aria_label)
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(color(if selected {
            "window.selection"
        } else {
            "window.surface"
        }))
        .text_color(color(if selected {
            "window.accentText"
        } else {
            "window.text"
        }))
        .text_size(px(13.0))
        .when(enabled && !selected, |row| {
            row.hover(|row| row.bg(color("window.hover")))
        })
}

fn columns(
    version: impl IntoElement,
    released: impl Into<SharedString>,
    kind: impl Into<SharedString>,
) -> Div {
    div()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .child(div().flex_1().min_w_0().child(version))
        .child(
            div()
                .w(px(100.0))
                .flex_none()
                .truncate()
                .child(released.into()),
        )
        .child(div().w(px(84.0)).flex_none().truncate().child(kind.into()))
}

fn version_column(label: impl Into<SharedString>, recommended: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            div()
                .w(px(14.0))
                .flex_none()
                .text_center()
                .text_color(color("window.warning"))
                .when(recommended, |star| star.child("★")),
        )
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}
