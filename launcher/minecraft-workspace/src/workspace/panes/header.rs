use gpui::{
    Context, Div, MouseButton, Render, Role, SharedString, Stateful, Window, div, prelude::*, px,
};

use crate::{
    icons::inherited_glyph,
    keybindings::{PaneAction, PaneDirection},
};

use super::super::{
    Tab, Workspace,
    theme::{color, number, shadows},
    view::workspace_action,
};

pub(super) const HEADER_HEIGHT: f32 = 34.;
const CONTROL_SIZE: f32 = 24.;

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
            .rounded_t(unit(number("sidebar.borderRadius")))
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
                    if !this.game_overlay_open() && this.tabs.selected() != &pane {
                        this.select_tab(pane.clone(), cx);
                    }
                }),
            )
            .child(
                div()
                    .w(px(CONTROL_SIZE * controls.len() as f32))
                    .min_w_0()
                    .flex_shrink_1()
                    .overflow_hidden()
                    .flex()
                    .justify_end()
                    .when(!show_controls, |row| {
                        row.invisible().when(
                            self.hovered_game.is_none() && self.dragging_divider.is_none(),
                            |row| row.group_hover("workspace-pane", |style| style.visible()),
                        )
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
    let button = div()
        .id(action.shortcut_name())
        .role(Role::Button)
        .aria_label(label)
        .size(px(CONTROL_SIZE))
        .min_w_0()
        .flex_shrink_1()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .text_color(color("sidebar.mutedText"))
        .child(inherited_glyph(icon).size(px(14.)).max_w_full());
    if !enabled {
        return button.opacity(0.45);
    }

    let pane = leaf.clone();
    workspace_action(
        button
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(color("window.hover"))
                    .text_color(color("sidebar.text"))
            })
            .active(|style| style.bg(color("window.selection")))
            .focus_visible(|style| style.border_1().border_color(color("window.accent")))
            .tooltip(move |_, cx| cx.new(|_| PaneControlHint(label)).into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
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

struct PaneControlHint(&'static str);

impl Render for PaneControlHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .when(shadows(), |hint| hint.shadow_md())
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.surface"))
            .text_size(px(11.))
            .text_color(color("controls.text"))
            .child(self.0)
    }
}
