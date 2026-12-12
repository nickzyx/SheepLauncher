mod header;

use gpui::{
    Context, CursorStyle, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, Window, div,
    prelude::*, px, relative,
};

use super::{
    Session, TAB_BAR_HEIGHT, Tab, Workspace,
    tabs::{Axis, Direction, Divider, PaneRect},
    theme::color,
    view::{INSTANCE_PANEL_INSET, INSTANCE_PANEL_TOP_INSET, instance_panel},
};
use crate::{
    keybindings::{PaneAction, PaneDirection},
    launch::RunningGame,
    macos,
};

use header::HEADER_HEIGHT;

const BORDER: f32 = 1.;

#[derive(Clone, Copy)]
pub(super) struct PaneDrag {
    divider: Divider,
    start: gpui::Point<gpui::Pixels>,
}

pub(super) fn layout_size([width, height]: [f32; 2]) -> [f32; 2] {
    [
        (width - 2. * INSTANCE_PANEL_INSET).max(1.),
        (height - INSTANCE_PANEL_TOP_INSET - INSTANCE_PANEL_INSET).max(1.),
    ]
}

impl Divider {
    // Extend the grab target over the two facing borders. The rendered gap and
    // the center used for drag calculations stay unchanged.
    fn resize_zone(self, width: f32, height: f32) -> PaneRect {
        let mut zone = self.rect;
        match self.axis {
            Axis::Horizontal => {
                zone.x -= BORDER / width;
                zone.width += 2. * BORDER / width;
            }
            Axis::Vertical => {
                zone.y -= BORDER / height;
                zone.height += 2. * BORDER / height;
            }
        }
        zone
    }

    fn cursor(self) -> CursorStyle {
        match self.axis {
            Axis::Horizontal => CursorStyle::ResizeColumn,
            Axis::Vertical => CursorStyle::ResizeRow,
        }
    }
}

impl From<PaneDirection> for Direction {
    fn from(direction: PaneDirection) -> Self {
        match direction {
            PaneDirection::Left => Self::Left,
            PaneDirection::Right => Self::Right,
            PaneDirection::Up => Self::Up,
            PaneDirection::Down => Self::Down,
        }
    }
}

impl Workspace {
    pub(super) fn pane_area(viewport: gpui::Size<gpui::Pixels>, fullscreen_inset: f32) -> [f32; 2] {
        [
            (f32::from(viewport.width) - 2.).max(1.),
            (f32::from(viewport.height) - TAB_BAR_HEIGHT - fullscreen_inset - 1.).max(1.),
        ]
    }

    pub(super) fn update_pane_size(&mut self, window: &Window, fullscreen_inset: f32) {
        let size = Self::pane_area(window.viewport_size(), fullscreen_inset);
        if self.pane_size != size {
            self.pane_size = size;
            // The fixed-height header changes normalized bounds even for one game.
            if self.sessions.iter().any(|session| session.game.is_some()) {
                self.publish_launcher_focus();
            }
        }
    }

    pub(super) fn pane_session(&self, pane: &Tab) -> Option<&Session> {
        let Tab::Game(key) = pane else { return None };
        self.sessions.iter().find(|s| &s.key == key)
    }

    pub(super) fn game_overlay_open(&self) -> bool {
        self.palette.is_some()
            || self.tab_tooltip_open()
            || self.tab_overlay_open()
            || self.tab_close_pending
            || self.sheep.prompt_open
            || self.dragging_divider.is_some()
            || self.dialog.is_some()
    }

    pub(super) fn visible_games(&self) -> Vec<(u32, [f32; 4])> {
        let [w, h] = self.content_size();
        let layout = self.tabs.layout(w, h);
        layout
            .panes
            .into_iter()
            .filter_map(|(pane, rect)| {
                let pid = self.pane_session(pane)?.game.as_ref()?.id();
                Some((pid, native_pane_rect(rect, [w, h], self.pane_size)))
            })
            .collect()
    }

    pub(super) fn reflect_game_focus(&mut self, pid: u32, cx: &mut Context<Self>) {
        if self.game_overlay_open() || !self.tabs.has_split() {
            return;
        }
        let [w, h] = self.content_size();
        let target = self
            .tabs
            .layout(w, h)
            .panes
            .into_iter()
            .find_map(|(leaf, _)| {
                (self
                    .pane_session(leaf)
                    .and_then(|s| s.game.as_ref())
                    .map(RunningGame::id)
                    == Some(pid))
                .then(|| leaf.clone())
            });
        if let Some(target) = target
            && &target != self.tabs.selected()
        {
            self.tabs.select(target);
            self.publish_launcher_focus();
            cx.notify();
        }
    }

    fn detach_pane(&mut self, pane: &Tab) {
        self.detach_session(pane);
        self.tabs.remove(pane);
    }

    pub(super) fn pane_action(
        &mut self,
        action: PaneAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [w, h] = self.content_size();
        let selected = self.tabs.selected().clone();
        let changed = match action {
            PaneAction::Split(direction) => {
                self.tabs.split(direction.into());
                true
            }
            PaneAction::SplitAuto => {
                let direction =
                    self.tabs
                        .layout(w, h)
                        .rect(&selected)
                        .map_or(Direction::Right, |r| {
                            if r.width * w >= r.height * h {
                                Direction::Right
                            } else {
                                Direction::Down
                            }
                        });
                self.tabs.split(direction);
                true
            }
            PaneAction::Close => {
                self.detach_pane(&selected);
                true
            }
            PaneAction::CloseOthers => {
                let siblings: Vec<_> = self
                    .tabs
                    .tab_members(&selected)
                    .into_iter()
                    .filter(|leaf| *leaf != &selected)
                    .cloned()
                    .collect();
                for sibling in &siblings {
                    self.detach_pane(sibling);
                }
                !siblings.is_empty()
            }
            PaneAction::Back => self.tabs.navigate_history(false),
            PaneAction::Forward => self.tabs.navigate_history(true),
            PaneAction::MoveToNewTab => self.tabs.move_to_new_tab(),
            PaneAction::Focus(d) => self.tabs.focus_direction(d.into(), w, h),
            PaneAction::FocusNext => self.tabs.cycle_pane(true),
            PaneAction::FocusPrevious => self.tabs.cycle_pane(false),
            PaneAction::Move(d) => self.tabs.swap_focused(d.into(), w, h),
            PaneAction::Resize(d) => self.tabs.resize_focused(d.into(), w, h),
            PaneAction::Zoom => self.tabs.toggle_zoom(),
            PaneAction::Balance => self.tabs.balance(),
        };
        self.dragging_divider = None;
        if changed && self.tabs.selected() != &selected {
            if matches!(self.tabs.selected(), Tab::Library(_)) {
                cx.activate(true);
                window.activate_window();
                window.focus(&self.focus, cx);
            }
            self.tab_selected(cx);
        } else {
            // Also release the palette overlay when an action has no neighbor.
            self.publish_selection();
            cx.notify();
        }
    }

    pub(super) fn show_pane_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        let split = self.tabs.has_split();
        let entries = [
            ("Split Right", PaneAction::Split(PaneDirection::Right), true),
            ("Split Down", PaneAction::Split(PaneDirection::Down), true),
            ("Split Left", PaneAction::Split(PaneDirection::Left), true),
            ("Split Up", PaneAction::Split(PaneDirection::Up), true),
            ("Balance Splits", PaneAction::Balance, split),
            (
                if self.tabs.is_zoomed() {
                    "Restore Pane Layout"
                } else {
                    "Zoom Pane"
                },
                PaneAction::Zoom,
                split,
            ),
            ("Move Pane to New Tab", PaneAction::MoveToNewTab, split),
            ("Close Pane", PaneAction::Close, true),
        ];
        let items: Vec<_> = entries
            .iter()
            .map(|(text, _, enabled)| (*text, *enabled))
            .collect();
        if let Some(reply) = macos::show_context_menu(window, window.mouse_position(), &items) {
            let tab = self.tabs.selected().clone();
            cx.spawn_in(window, async move |workspace, cx| {
                if let Ok(index) = reply.recv().await
                    && let Some((_, action, true)) = entries.get(index)
                {
                    let _ = workspace.update_in(cx, |this, w, cx| {
                        if this.tabs.selected() == &tab {
                            this.pane_action(*action, w, cx);
                        }
                    });
                }
            })
            .detach();
        }
    }

    pub(super) fn workspace_panes(&self, cx: &mut Context<Self>) -> Div {
        self.library_scrolls
            .borrow_mut()
            .retain(|pane, _| self.tabs.tab_id(&Tab::Library(*pane)).is_some());
        let [w, h] = self.content_size();
        let layout = self.tabs.layout(w, h);
        let split = layout.panes.len() > 1;
        let mut area = div()
            .on_mouse_move(cx.listener(Self::drag_pane_divider))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_pane_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_pane_drag(cx)),
            )
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        for (leaf, rect) in layout.panes {
            let key = leaf.clone();
            let focused = leaf == self.tabs.selected();
            let pid = self
                .pane_session(leaf)
                .and_then(|s| s.game.as_ref())
                .map(RunningGame::id);
            let transparent = pid.is_some_and(|pid| self.presented_backdrops.contains(&pid));
            let id = match leaf {
                Tab::Library(id) => ElementId::from(("library-pane", *id)),
                Tab::Game(path) => ElementId::Path(path.as_path().into()),
            };
            let body = div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                    if !this.game_overlay_open() && &key != this.tabs.selected() {
                        this.select_tab(key.clone(), cx);
                    }
                }));
            let body = match leaf {
                Tab::Library(id) => body.child(self.library(*id, cx)),
                Tab::Game(_) if transparent => body,
                Tab::Game(_) => body
                    .bg(color("panes.background").alpha(1.))
                    .child(self.session_body(leaf, Some(cx))),
            };
            let show_controls = focused || pid.is_some_and(|pid| self.hovered_game == Some(pid));
            area = area.child(
                pane_frame(rect, transparent, split, focused)
                    .id(id)
                    .group("workspace-pane")
                    .child(self.pane_header(leaf, show_controls, cx))
                    .child(body),
            );
        }
        for divider in layout.dividers {
            let id = divider.id;
            area = area.child(
                position(div(), divider.resize_zone(w, h))
                    .id(("pane-gutter", id))
                    .aria_label("Resize panes")
                    .cursor(divider.cursor())
                    .on_mouse_move(move |event, _, cx| {
                        if event.pressed_button.is_none() && !cx.has_active_drag() {
                            macos::pane_resize_cursor(divider.axis == Axis::Horizontal, true);
                        }
                    })
                    .on_hover(move |inside, _, _| {
                        if !inside {
                            macos::pane_resize_cursor(divider.axis == Axis::Horizontal, false);
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.tabs.balance();
                            } else {
                                this.dragging_divider = Some(PaneDrag {
                                    divider,
                                    start: event.position,
                                });
                            }
                            this.publish_launcher_focus();
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    ),
            );
        }
        // Keep the resize cursor and pointer tracking over scrollbars and controls.
        if let Some(drag) = self.dragging_divider {
            area = area.child(div().absolute().inset_0().cursor(drag.divider.cursor()));
        }
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p(px(INSTANCE_PANEL_INSET))
            .pt(px(INSTANCE_PANEL_TOP_INSET))
            .border_l_1()
            .border_r_1()
            .border_b_1()
            .border_color(gpui::transparent_black())
            .child(area)
    }

    fn drag_pane_divider(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(PaneDrag { divider, start }) = self.dragging_divider else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_pane_drag(cx);
            return;
        }
        let [width, height] = self.content_size();
        // Use displacement from the grab point so grabbing an edge never jumps.
        let delta = event.position - start;
        let rect = divider.rect;
        let ratio = divider.ratio_at(
            rect.x + rect.width / 2. + f32::from(delta.x) / width,
            rect.y + rect.height / 2. + f32::from(delta.y) / height,
        );
        if self.tabs.resize(divider.id, ratio) {
            self.publish_launcher_focus();
            cx.notify();
        }
    }

    fn end_pane_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging_divider.take().is_some() {
            self.publish_launcher_focus();
            cx.notify();
        }
    }
}

pub(super) fn game_size(rect: PaneRect, [w, h]: [f32; 2]) -> [f32; 2] {
    [
        (w * rect.width - 2. * BORDER).max(1.),
        (h * rect.height - 2. * BORDER - HEADER_HEIGHT).max(1.),
    ]
}

// The native agent uses the whole area below the tab bar, including the sidebar.
// Only the inner body of a pane belongs to the game window.
fn native_pane_rect(rect: PaneRect, [w, h]: [f32; 2], [full_w, full_h]: [f32; 2]) -> [f32; 4] {
    let [width, height] = game_size(rect, [w, h]);
    let x = INSTANCE_PANEL_INSET + rect.x * w + BORDER;
    let y = INSTANCE_PANEL_TOP_INSET + rect.y * h + BORDER + HEADER_HEIGHT;
    [
        x.min(full_w - width) / full_w,
        y.min(full_h - height) / full_h,
        width / full_w,
        height / full_h,
    ]
}

pub(super) fn pane_frame(rect: PaneRect, transparent: bool, split: bool, focused: bool) -> Div {
    position(instance_panel(), rect)
        .when(transparent, |pane| pane.bg(gpui::transparent_black()))
        .when(split, |pane| {
            // Keep existing themes' inactive border color without painting the gutter.
            pane.border_color(color(if focused {
                "panes.activeBorder"
            } else {
                "panes.divider"
            }))
        })
}

fn position(pane: Div, rect: PaneRect) -> Div {
    pane.absolute()
        .left(relative(rect.x))
        .top(relative(rect.y))
        .w(relative(rect.width))
        .h(relative(rect.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Tabs;

    #[test]
    fn resize_cursors_cover_the_gap_and_both_borders_only() {
        let mut tabs = Tabs::new();
        tabs.split(Direction::Right);
        tabs.split(Direction::Down);
        let (w, h) = (1024., 512.);
        let layout = tabs.layout(w, h);
        let columns = layout.dividers[0];
        let rows = layout.dividers[1];
        assert_eq!(columns.cursor(), CursorStyle::ResizeColumn);
        assert_eq!(rows.cursor(), CursorStyle::ResizeRow);

        let vertical = columns.resize_zone(w, h);
        assert_eq!(vertical.x * w, columns.rect.x * w - 1.);
        assert_eq!(vertical.width * w, 10.);
        assert_eq!((vertical.y, vertical.height), (0., 1.));

        let horizontal = rows.resize_zone(w, h);
        assert_eq!(horizontal.y * h, rows.rect.y * h - 1.);
        assert_eq!(horizontal.height * h, 10.);
        assert_eq!(horizontal.x, rows.rect.x);
        assert_eq!(horizontal.width, rows.rect.width);
    }

    #[test]
    fn native_game_bodies_exclude_headers_gutters_and_sidebar() {
        let full = [1200., 800.];
        let sidebar = 240.;
        let [w, h] = layout_size([full[0] - sidebar, full[1]]);
        let mut tabs = Tabs::new();
        let top = tabs.selected().clone();
        let lower = tabs.split(Direction::Down);
        let bounds = |pane| {
            let rect = tabs.layout(w, h).rect(pane).unwrap();
            let [x, y, width, height] = native_pane_rect(rect, [w, h], full);
            [x * full[0], y * full[1], width * full[0], height * full[1]]
        };
        let [x, y, width, height] = bounds(&top);
        let [_, next_y, _, next_height] = bounds(&lower);
        assert_eq!(x.round(), 8.);
        assert_eq!(y.round(), INSTANCE_PANEL_TOP_INSET + BORDER + HEADER_HEIGHT);
        assert_eq!((x + width).round(), full[0] - sidebar - 8.);
        assert_eq!(
            (next_y - y - height).round(),
            8. + 2. * BORDER + HEADER_HEIGHT
        );
        assert_eq!((next_y + next_height).round(), full[1] - 8.);

        assert!(tabs.toggle_zoom());
        let rect = tabs.layout(w, h).rect(&lower).unwrap();
        let [_, top, _, height] = native_pane_rect(rect, [w, h], full);
        assert_eq!((top * full[1]).round(), y.round());
        assert_eq!(((top + height) * full[1]).round(), full[1] - 8.);
    }
}
