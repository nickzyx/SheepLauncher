use gpui::{Context, Div, Role, Toggled, div, prelude::*, px};

use super::{Field, Group, PageSpec, Preferences, shell, translate};
use crate::{
    icons::glyph,
    workspace::{notification::Position, theme::color},
};

pub(super) const POSITION_KEY: &str = "NotificationPosition";

pub(super) static PAGE: PageSpec = PageSpec {
    label: "Notifications",
    icon: "notifications",
    sections: &[Group {
        label: "Notifications",
        fields: &[Field::NotificationPosition],
    }],
};

impl Preferences {
    pub(super) fn notification_position(&self, cx: &Context<Self>) -> Position {
        Position::from_key(&self.get(POSITION_KEY, cx))
    }

    pub(super) fn notification_position_row(&self, cx: &Context<Self>) -> Div {
        let selected = self.notification_position(cx);
        let label = translate("Notification position");
        shell::setting_row()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(label.clone())
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(color("controls.secondary"))
                            .child(translate(selected.description())),
                    ),
            )
            .child(
                div()
                    .id("notification-position")
                    .accessibility_id("notification-position")
                    .role(Role::RadioGroup)
                    .aria_label(label)
                    .flex_none()
                    .grid()
                    .grid_cols(3)
                    .gap_x_2()
                    .gap_y(px(23.))
                    .p_1()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(color("controls.insetBorder"))
                    .bg(color("controls.insetInput"))
                    .children(Position::ALL.map(|position| {
                        let id = format!("notification-position/{}", position.key());
                        let active = selected == position;
                        shell::dropdown_action(
                            div()
                                .id(id.clone())
                                .role(Role::RadioButton)
                                .aria_label(translate(position.label()))
                                .aria_toggled(if active {
                                    Toggled::True
                                } else {
                                    Toggled::False
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(28.))
                                .h(px(15.))
                                .rounded_full()
                                .bg(color(if active {
                                    "window.accent"
                                } else {
                                    "controls.button"
                                }))
                                .when(!active, |option| {
                                    option.hover(|option| option.bg(color("controls.buttonHover")))
                                })
                                .when(active, |option| {
                                    option.child(
                                        glyph("check", color("controls.primaryText").into())
                                            .size(px(11.)),
                                    )
                                }),
                            id,
                            true,
                            false,
                            cx,
                            move |this, _, cx| this.set(POSITION_KEY, position.key(), cx),
                        )
                    })),
            )
    }
}
