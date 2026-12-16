use gpui::{Context, Div, MouseButton, SharedString, Stateful, div, prelude::*, px};

use crate::{
    icons::inherited_glyph,
    keybindings::{PaneAction, PaneDirection},
};

use super::super::{
    Tab, Workspace,
    theme::{color, number},
    view::{IconLocation, PANE_BUTTON_SIZE, icon_button, workspace_action},
};

pub(super) const HEADER_HEIGHT: f32 = 34.;

struct LibraryTime(String);

impl Render for LibraryTime {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("library-total-playtime")
            .accessibility_id("library-total-playtime")
            .role(gpui::Role::Status)
            .aria_label(self.0.clone())
            .px_2()
            .py_1()
            .rounded_md()
            .text_xs()
            .bg(color("window.surface"))
            .text_color(color("window.text"))
            .child(self.0.clone())
    }
}

impl Workspace {
    pub(in crate::workspace) fn pane_heading(&self, leaf: &Tab, scale: f32) -> Div {
        let unit = |value: f32| px(value * scale);
        let icon_size = if matches!(leaf, Tab::Library(_)) { 18. } else { 14. };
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
            .bg(super::pane_background(leaf))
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
                    .child(self.pane_icon(leaf, unit(icon_size)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(title)
                            .id("pane-title")
                            .when_some(
                                self.global_play_time
                                    .as_ref()
                                    .filter(|_| matches!(leaf, Tab::Library(_)) && scale == 1.),
                                |heading, duration| {
                                    let label = format!("Total play time · {duration}");
                                    heading.tooltip(move |_, cx| {
                                        cx.new(|_| LibraryTime(label.clone())).into()
                                    })
                                },
                            ),
                    ),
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
                    .w(PANE_BUTTON_SIZE * controls.len() as f32)
                    .min_w_0()
                    .flex_shrink_1()
                    .overflow_hidden()
                    .flex()
                    .justify_end()
                    .when(!show_controls, |row| {
                        if self.hovered_game.is_some() || self.dragging_divider.is_some() {
                            row.invisible()
                        } else {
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
        return button
            .cursor_default()
            .opacity(crate::workspace::theme::DISABLED_OPACITY);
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
