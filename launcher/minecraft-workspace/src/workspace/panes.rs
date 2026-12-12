mod header;

use gpui::{
    Context, CursorStyle, DispatchPhase, Div, ElementId, HoverListenerMode, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Window, canvas, div, prelude::*, px, relative,
};

use super::{
    Session, TAB_BAR_HEIGHT, Tab, Workspace,
    tabs::{Axis, Direction, Divider, PaneLayout, PaneRect, Tabs},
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
// Match the visible curve of the title-hidden AppKit game window. The pane
// border sits one point outside that curve, including during native handoff.
pub(super) const GAME_RADIUS: f32 = 13.;

#[derive(Clone, Copy)]
struct ResizeTarget {
    rect: PaneRect,
    cursor: CursorStyle,
    primary: Divider,
    secondary: Option<Divider>,
}

#[derive(Clone, Copy)]
pub(super) struct PaneDrag {
    target: ResizeTarget,
    start: gpui::Point<gpui::Pixels>,
    snapped: [bool; 2],
}

impl PaneDrag {
    fn resize(&mut self, tabs: &mut Tabs, [w, h]: [f32; 2], event: &MouseMoveEvent) -> bool {
        // Both axes use their original grab point, even when one snaps or hits a limit.
        let delta = event.position - self.start;
        let mut resized = false;
        for (i, divider) in [Some(self.target.primary), self.target.secondary]
            .into_iter()
            .flatten()
            .enumerate()
        {
            let rect = divider.rect;
            let ratio = divider.ratio_at(
                rect.x + rect.width / 2. + f32::from(delta.x) / w,
                rect.y + rect.height / 2. + f32::from(delta.y) / h,
            );
            self.snapped[i] =
                !event.modifiers.alt && divider.snap_ratio(ratio, [w, h], self.snapped[i]);
            let ratio = if self.snapped[i] {
                Divider::SNAP_RATIO
            } else {
                ratio
            };
            resized |= tabs.resize(divider.id, ratio);
        }
        resized
    }
}

fn resize_targets(layout: &PaneLayout<'_>, [w, h]: [f32; 2]) -> Vec<ResizeTarget> {
    let mut targets: Vec<_> = layout
        .dividers
        .iter()
        .map(|&divider| ResizeTarget {
            rect: divider.resize_zone(w, h),
            cursor: divider.cursor(),
            primary: divider,
            secondary: None,
        })
        .collect();
    if targets.len() < 2 {
        return targets;
    }

    // Paint corners above the straight gutters. Each pane owns its quadrant
    // of the junction, so a four-way split grabs the correct pair of edges.
    for (_, pane) in &layout.panes {
        let columns = pane.adjacent_dividers(Axis::Horizontal, &layout.dividers);
        let rows = pane.adjacent_dividers(Axis::Vertical, &layout.dividers);
        for (x, column) in columns.into_iter().enumerate() {
            let Some(column) = column else { continue };
            for (y, row) in rows.into_iter().enumerate() {
                let Some(row) = row else { continue };
                let (left, width) = corner_span(column.rect.x, column.rect.width, w, x == 0);
                let (top, height) = corner_span(row.rect.y, row.rect.height, h, y == 0);
                targets.push(ResizeTarget {
                    rect: PaneRect {
                        x: left,
                        y: top,
                        width,
                        height,
                    },
                    cursor: if x == y {
                        CursorStyle::ResizeUpLeftDownRight
                    } else {
                        CursorStyle::ResizeUpRightDownLeft
                    },
                    primary: column,
                    secondary: Some(row),
                });
            }
        }
    }
    targets
}

fn corner_span(start: f32, gutter: f32, extent: f32, leading: bool) -> (f32, f32) {
    // Reach five points into the rounded corner and include the gutter center.
    let inset = 5. / extent;
    let center = start + gutter / 2.;
    if leading {
        (center, gutter / 2. + inset)
    } else {
        (start - inset, gutter / 2. + inset + 1. / extent)
    }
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
        self.cancel_pane_resize();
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
        let targets = resize_targets(&layout, [w, h]);
        let resizing = self.dragging_divider.is_some();
        let mut area = div()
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
                    .when(pid.is_some(), |body| body.rounded(px(GAME_RADIUS)))
                    .when(pid.is_none(), |body| {
                        body.rounded_b(px(
                            (super::theme::number("sidebar.borderRadius") - BORDER).max(0.)
                        ))
                    })
                    .bg(color("panes.background").alpha(1.))
                    .child(self.session_body(leaf, Some(cx))),
            };
            let show_controls =
                focused || (!resizing && pid.is_some_and(|pid| self.hovered_game == Some(pid)));
            area = area.child(
                pane_frame(rect, transparent, split, focused)
                    .when(pid.is_some(), |pane| {
                        pane.rounded_b(px(GAME_RADIUS + BORDER))
                    })
                    .id(id)
                    .group("workspace-pane")
                    .child(self.pane_header(leaf, show_controls, cx))
                    .child(body),
            );
        }
        for (id, target) in targets.into_iter().enumerate() {
            let cursor = target.cursor;
            area = area.child(
                position(div(), target.rect)
                    .id(("pane-gutter", id))
                    .aria_label("Resize panes")
                    .occlude()
                    .cursor(cursor)
                    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                    .on_mouse_move(move |event, _, cx| {
                        if event.pressed_button.is_none() && !cx.has_active_drag() {
                            macos::pane_resize_cursor(Some(cursor));
                        }
                    })
                    .on_hover(cx.listener(move |this, inside: &bool, _, _| {
                        if this.dragging_divider.is_none() {
                            macos::pane_resize_cursor(inside.then_some(cursor));
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.tabs.balance();
                            } else {
                                this.dragging_divider = Some(PaneDrag {
                                    target,
                                    start: event.position,
                                    snapped: [false; 2],
                                });
                                this.hovered_game = None;
                                macos::pane_resize_cursor(Some(cursor));
                            }
                            this.publish_launcher_focus();
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    ),
            );
        }
        if split {
            area = area.child(self.resize_events(cx));
        }
        if resizing {
            area = area.child(div().absolute().inset_0().occlude());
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

    // Capture movement and release before a scrollbar or the next pane can consume
    // them. Install before the press so a quick drag also works between paints.
    fn resize_events(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let drag = self.dragging_divider;
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if let Some(drag) = drag {
                    window.set_window_cursor_style(drag.target.cursor);
                }
                let owner = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture
                        || (drag.is_none() && event.pressed_button.is_none())
                    {
                        return;
                    }
                    let _ = owner.update(cx, |this, cx| {
                        if this.dragging_divider.is_some() {
                            this.drag_pane_divider(event, cx);
                            cx.stop_propagation();
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = view.update(cx, |this, cx| {
                            if this.dragging_divider.is_some() {
                                this.end_pane_drag(cx);
                                cx.stop_propagation();
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn drag_pane_divider(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_pane_drag(cx);
            return;
        }
        let size = self.content_size();
        if let Some(drag) = &mut self.dragging_divider {
            macos::pane_resize_cursor(Some(drag.target.cursor));
            if drag.resize(&mut self.tabs, size, event) {
                self.publish_launcher_focus();
                cx.notify();
            }
        }
    }

    pub(super) fn cancel_pane_resize(&mut self) {
        self.dragging_divider = None;
        macos::pane_resize_cursor(None);
    }

    fn end_pane_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging_divider.is_some() {
            self.cancel_pane_resize();
            self.publish_launcher_focus();
            cx.notify();
        }
    }
}

pub(super) fn game_size(rect: PaneRect, [w, h]: [f32; 2]) -> [f32; 2] {
    [
        (w * rect.width - 2. * BORDER).round().max(1.),
        (h * rect.height - 2. * BORDER - HEADER_HEIGHT)
            .round()
            .max(1.),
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

    fn target_at(tabs: &Tabs, x: f32, y: f32) -> ResizeTarget {
        resize_targets(&tabs.layout(1024., 768.), [1024., 768.])
            .into_iter()
            .rev()
            .find(|target| {
                let r = target.rect;
                (r.x..r.x + r.width).contains(&(x / 1024.))
                    && (r.y..r.y + r.height).contains(&(y / 768.))
            })
            .unwrap()
    }

    #[test]
    fn corner_cursors_follow_each_pane_at_a_four_way_junction() {
        let mut tabs = Tabs::new();
        let left = tabs.selected().clone();
        tabs.split(Direction::Right);
        tabs.split(Direction::Down);
        tabs.select(left);
        tabs.split(Direction::Down);
        let nw = target_at(&tabs, 506., 378.);
        let ne = target_at(&tabs, 518., 378.);
        let sw = target_at(&tabs, 506., 390.);
        let se = target_at(&tabs, 518., 390.);
        assert_eq!(nw.cursor, CursorStyle::ResizeUpLeftDownRight);
        assert_eq!(se.cursor, nw.cursor);
        assert_eq!(ne.cursor, CursorStyle::ResizeUpRightDownLeft);
        assert_eq!(sw.cursor, ne.cursor);
        assert_ne!(nw.secondary.unwrap().id, ne.secondary.unwrap().id);
        assert_eq!(nw.secondary.unwrap().id, sw.secondary.unwrap().id);
        assert_eq!(
            target_at(&tabs, 512., 320.).cursor,
            CursorStyle::ResizeColumn
        );
        assert_eq!(target_at(&tabs, 564., 384.).cursor, CursorStyle::ResizeRow);
    }

    #[test]
    fn corner_drag_snaps_each_axis_independently() {
        let mut tabs = Tabs::new();
        tabs.split(Direction::Down);
        tabs.split(Direction::Right);
        let mut drag = PaneDrag {
            target: target_at(&tabs, 512., 384.),
            start: gpui::point(px(512.), px(384.)),
            snapped: [false; 2],
        };
        let mut event = MouseMoveEvent {
            position: gpui::point(px(612.), px(444.)),
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        };
        let centers = |tabs: &Tabs| {
            let layout = tabs.layout(1024., 768.);
            let row = layout.dividers[0].rect;
            let column = layout.dividers[1].rect;
            [(column.x * 1024. + 4.).round(), (row.y * 768. + 4.).round()]
        };
        assert!(drag.resize(&mut tabs, [1024., 768.], &event));
        assert_eq!(centers(&tabs), [612., 444.]);
        event.position = gpui::point(px(518.), px(424.));
        assert!(drag.resize(&mut tabs, [1024., 768.], &event));
        assert_eq!(centers(&tabs), [512., 424.]);
        event.modifiers.alt = true;
        assert!(drag.resize(&mut tabs, [1024., 768.], &event));
        assert_eq!(centers(&tabs), [518., 424.]);
    }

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
    fn game_frames_leave_a_full_border_after_fractional_splits() {
        let mut tabs = Tabs::new();
        tabs.split(Direction::Down);
        tabs.split(Direction::Right);
        let full = [1278., 853.];
        let [w, h] = layout_size(full);
        assert!(tabs.resize(0, 0.731));
        assert!(tabs.resize(1, 0.368));
        for (_, rect) in tabs.layout(w, h).panes {
            let [x, y, width, height] = native_pane_rect(rect, [w, h], full);
            let right = INSTANCE_PANEL_INSET + (rect.x + rect.width) * w;
            let bottom = INSTANCE_PANEL_TOP_INSET + (rect.y + rect.height) * h;
            assert!((right - (x + width) * full[0] - BORDER).abs() < 0.001);
            assert!((bottom - (y + height) * full[1] - BORDER).abs() < 0.001);
            assert_eq!(
                game_size(rect, [w, h]),
                [(width * full[0]).round(), (height * full[1]).round()]
            );
        }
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
