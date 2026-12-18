use gpui::{Div, Role, SharedString, Stateful, div, prelude::*, px};

use super::{preferences::translate, theme::color};

pub(super) const POSITION_KEY: &str = "NotificationPosition";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    #[default]
    BottomRight,
}

impl Position {
    pub(super) const ALL: [Self; 6] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopCenter => "top-center",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomCenter => "bottom-center",
            Self::BottomRight => "bottom-right",
        }
    }

    pub(super) fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|position| position.key() == key)
            .unwrap_or_default()
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top left",
            Self::TopCenter => "Top center",
            Self::TopRight => "Top right",
            Self::BottomLeft => "Bottom left",
            Self::BottomCenter => "Bottom center",
            Self::BottomRight => "Bottom right",
        }
    }

    pub(super) fn description(self) -> &'static str {
        match self {
            Self::TopLeft => "Displayed top left",
            Self::TopCenter => "Displayed top center",
            Self::TopRight => "Displayed top right",
            Self::BottomLeft => "Displayed bottom left",
            Self::BottomCenter => "Displayed bottom center",
            Self::BottomRight => "Displayed bottom right",
        }
    }

    fn anchor(self) -> Div {
        let row = div().absolute().left_0().right_0().px_4().flex();
        let row = match self {
            Self::TopLeft | Self::TopCenter | Self::TopRight => row.top_4(),
            Self::BottomLeft | Self::BottomCenter | Self::BottomRight => row.bottom_4(),
        };
        match self {
            Self::TopLeft | Self::BottomLeft => row.justify_start(),
            Self::TopCenter | Self::BottomCenter => row.justify_center(),
            Self::TopRight | Self::BottomRight => row.justify_end(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Notification {
    pub(super) id: SharedString,
    pub(super) text: SharedString,
    pub(super) error: bool,
}

impl Notification {
    pub(super) fn new(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            error: true,
        }
    }
    pub(super) fn status(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            error: false,
        }
    }
}

pub(super) fn popup(
    id: &'static str,
    label: SharedString,
    position: Position,
    messages: Vec<Notification>,
    dismiss: Stateful<Div>,
) -> Div {
    position.anchor().child(
        div()
            .id(id)
            .accessibility_id(id)
            .role(Role::Dialog)
            .aria_label(label)
            .aria_description(translate(position.description()))
            .occlude()
            .w(gpui::relative(0.64))
            .max_w(px(320.))
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(color("controls.divider"))
            .bg(color("window.surface"))
            .shadow_md()
            .child(
                div()
                    .id(format!("{id}/messages"))
                    .max_h(px(108.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(messages.into_iter().map(|message| {
                        div()
                            .id(message.id.clone())
                            .accessibility_id(message.id)
                            .role(if message.error {
                                Role::Alert
                            } else {
                                Role::Status
                            })
                            .aria_label(message.text.clone())
                            .a11y_synthetic_children(move |tree| {
                                tree.parent_node().set_live(if message.error {
                                    accesskit::Live::Assertive
                                } else {
                                    accesskit::Live::Polite
                                })
                            })
                            .child(message.text)
                    })),
            )
            .child(div().flex().justify_end().child(dismiss)),
    )
}
