use std::time::Duration;

use gpui::{Animation, AnimationExt, AnyElement, IntoElement, Role, div, prelude::*, px, relative};

use crate::backend::{LaunchProgress, ProgressStatus};

use super::color;

pub(super) fn panel(launch_id: &str, progress: &LaunchProgress) -> impl IntoElement {
    let id = format!("launch-progress/{launch_id}");
    div()
        .id(id.clone())
        .accessibility_id(id.clone())
        .role(Role::Group)
        .aria_label("Launch progress")
        .w_full()
        .max_w(px(440.))
        .min_h_0()
        .flex()
        .flex_col()
        .gap_2()
        .text_left()
        .child(indicator(format!("{id}/overall"), &progress.status))
        .when(!progress.subtasks.is_empty(), |panel| {
            let id = format!("{id}/downloads");
            panel.child(
                div()
                    .id(id.clone())
                    .accessibility_id(id.clone())
                    .role(Role::Group)
                    .aria_label("Active launch tasks")
                    .max_h(px(184.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pr_2()
                    .children(
                        progress
                            .subtasks
                            .iter()
                            .map(|task| indicator(format!("{id}/{}", task.id), &task.status)),
                    ),
            )
        })
}

fn indicator(id: String, status: &ProgressStatus) -> impl IntoElement {
    let range = status.range();
    let count = range.map(|(current, total)| format!("{current} / {total}"));
    let detail = if status.details.is_empty() {
        count.as_deref()
    } else {
        Some(status.details.as_str())
    };
    let fill = div().h_full().rounded_full().bg(color("window.accent"));
    let bar: AnyElement = match range {
        Some((current, total)) => fill
            .w(relative((current as f64 / total as f64) as f32))
            .into_any_element(),
        None => fill
            .w(relative(0.25))
            .with_animation(
                format!("{id}/busy"),
                Animation::new(Duration::from_millis(1400)).repeat(),
                |fill, position| {
                    let position = 1. - (position * 2. - 1.).abs();
                    fill.relative().left(relative(position * 0.75))
                },
            )
            .into_any_element(),
    };
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::ProgressIndicator)
        .aria_label(status.message.clone())
        .aria_description(
            count
                .as_deref()
                .or(detail)
                .unwrap_or("In progress")
                .to_owned(),
        )
        .when_some(range, |row, (current, total)| {
            row.aria_min_numeric_value(0.)
                .aria_max_numeric_value(total as f64)
                .aria_numeric_value(current as f64)
        })
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .pb_1()
        .child(
            div()
                .text_sm()
                .text_color(color("window.text"))
                .line_clamp(1)
                .child(status.message.clone()),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .overflow_hidden()
                .bg(color("window.border"))
                .child(bar),
        )
        .when_some(detail, |row, detail| {
            row.child(div().text_xs().child(detail.to_owned()))
        })
}
