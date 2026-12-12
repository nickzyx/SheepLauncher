use gpui::{Context, Div, MouseButton, SharedString, Stateful, div, prelude::*, px};

use crate::{
    icons::inherited_glyph,
    keybindings::{PaneAction, PaneDirection},
};

use super::super::{
    Tab, Workspace,
    theme::{color, number},
    view::{ICON_BUTTON_SIZE, IconLocation, icon_button, workspace_action},
};

pub(super) const HEADER_HEIGHT: f32 = 34.;

impl Workspace {
    pub(in crate::workspace) fn pane_heading(&self, leaf: &Tab, scale: f32) -> Div {
        let unit = |value: f32| px(value * scale);
        let title: SharedString = self.tab_title(leaf).to_owned().into();
        div()
            .h(unit(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .px(unit(8.))
            .overflow_hidden()
            .rounded_t(unit(
                (number("sidebar.borderRadius") - super::BORDER).max(0.),
            ))
            .bg(color("sidebar.background").alpha(1.))
            .child(
                div()
                    .flex_1()
                    .min_w(unit(14.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(unit(6.))
                    .pr(unit(4.))
                    .text_size(unit(13.))
                    .text_color(color("sidebar.text"))
                    .child(self.pane_icon(leaf, unit(14.)))
                    .child(div().min_w_0().truncate().child(title)),
            )
    }

    pub(super) fn pane_header(&self, leaf: &Tab, show_controls: bool, cx: &Context<Self>) -> Div {
        let split = self.tabs.has_split();
        let (zoom_icon, zoom_label) = if self.tabs.is_zoomed() {
            ("pane-restore", "Restore Pane Layout")
        } else {
            ("pane-zoom", "Zoom Pane")
        };
        let controls = [
            (
                "pane-split-right",
                "Split Right",
                PaneAction::Split(PaneDirection::Right),
                true,
            ),
            (
                "pane-split-down",
                "Split Down",
                PaneAction::Split(PaneDirection::Down),
                true,
            ),
            (
                "pane-move-to-new-tab",
                "Move Pane to New Tab",
                PaneAction::MoveToNewTab,
                split,
            ),
            (zoom_icon, zoom_label, PaneAction::Zoom, split),
            ("pane-close", "Close Pane", PaneAction::Close, true),
        ];
        let pane = leaf.clone();
        self.pane_heading(leaf, 1.)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.dismiss_control_tooltip();
                    if !this.game_overlay_open() && this.tabs.selected() != &pane {
                        this.select_tab(pane.clone(), cx);
                    }
                }),
            )
            .child(
                div()
                    .w(ICON_BUTTON_SIZE * controls.len() as f32)
                    .min_w_0()
                    .flex_shrink_1()
                    .overflow_hidden()
                    .flex()
                    .justify_end()
                    .when(!show_controls, |row| {
                        if self.hovered_game.is_some() || self.dragging_divider.is_some() {
                            row.invisible()
                        } else {
                            // Keep hit testing active when the pointer enters directly on a button.
                            row.opacity(0.)
                                .group_hover("workspace-pane", |style| style.opacity(1.))
                        }
                    })
                    .children(controls.into_iter().map(|(icon, label, action, enabled)| {
                        pane_control(leaf, icon, label, action, enabled, cx)
                    })),
            )
    }
}

fn pane_control(
    leaf: &Tab,
    icon: &'static str,
    label: &'static str,
    action: PaneAction,
    enabled: bool,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let button = icon_button(
        action.shortcut_name(),
        label,
        inherited_glyph(icon).size(px(14.)),
        IconLocation::Pane,
        cx,
    );
    if !enabled {
        return button.cursor_default().opacity(0.45);
    }

    let pane = leaf.clone();
    workspace_action(
        button,
        move |this, window, cx| {
            cx.stop_propagation();
            if this.game_overlay_open()
                || this.tabs.tab_id(&pane) != this.tabs.tab_id(this.tabs.selected())
            {
                return;
            }
            if this.tabs.selected() != &pane {
                this.tabs.select(pane.clone());
            }
            this.pane_action(action, window, cx);
        },
        cx,
    )
}
