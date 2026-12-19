mod header;

use gpui::{
    Context, CursorStyle, DispatchPhase, Div, ElementId, HoverListenerMode, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Rgba, Window, canvas, div, prelude::*, px,
    relative,
};

use super::{
    Session, TAB_BAR_HEIGHT, Tab, Workspace,
    tabs::{Axis, Direction, Divider, PaneLayout, PaneRect, Tabs},
    theme::{color, preset_color},
    view::{INSTANCE_PANEL_INSET, INSTANCE_PANEL_TOP_INSET, instance_panel},
};
use crate::{
    keybindings::{PaneAction, PaneDirection},
    launch::RunningGame,
    macos,
};

use header::HEADER_HEIGHT;

const BORDER: f32 = 1.;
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

    pub(super) fn preferred_viewport_size(&self, [width, height]: [u32; 2]) -> [f32; 2] {
        let pane_width = width as f32 + 2. * (BORDER + INSTANCE_PANEL_INSET);
        let mut content_width = pane_width;
        if self.game_sidebar_open {
            for _ in 0..5 {
                content_width = pane_width + Self::sidebar_extent(content_width);
            }
        }
        [
            content_width + 2.,
            height as f32
                + 2. * BORDER
                + HEADER_HEIGHT
                + INSTANCE_PANEL_TOP_INSET
                + INSTANCE_PANEL_INSET
                + TAB_BAR_HEIGHT
                + 1.,
        ]
    }

    pub(super) fn update_pane_size(&mut self, window: &Window, fullscreen_inset: f32) {
        let size = Self::pane_area(window.viewport_size(), fullscreen_inset);
        if self.pane_size != size {
            self.pane_size = size;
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
        if let Some(pid) = self.game_only {
            return vec![(pid, [0., 0., 1., 1.])];
        }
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
        if self.game_only.is_some() || self.game_overlay_open() || !self.tabs.has_split() {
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
            self.publish_selection();
            cx.notify();
        }
    }

    pub(super) fn workspace_panes(&self, cx: &mut Context<Self>) -> Div {
        self.library_keyboard
            .borrow_mut()
            .retain(|pane, _| self.tabs.tab_id(&Tab::Library(*pane)).is_some());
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
                Tab::Library(id) => body.child(self.library(*id, rect.width * w, cx)),
                Tab::Game(_) if transparent => body,
                Tab::Game(_) => body
                    .when(pid.is_some(), |body| body.rounded_b(px(GAME_RADIUS)))
                    .when(pid.is_none(), |body| {
                        body.rounded_b(px(
                            (super::theme::number("sidebar.borderRadius") - BORDER).max(0.)
                        ))
                    })
                    .when(!super::theme::full_workspace_glass(), |body| {
                        body.bg(game_pane_background())
                    })
                    .child(self.session_body(leaf, Some(cx))),
            };
            let show_controls =
                focused || (!resizing && pid.is_some_and(|pid| self.hovered_game == Some(pid)));
            area = area.child(
                pane_frame(rect, transparent, split, focused, leaf)
                    .when(pid.is_some(), |pane| {
                        pane.rounded_b(px(GAME_RADIUS + BORDER))
                    })
                    .id(id)
                    .group("workspace-pane")
                    .child(self.pane_header(leaf, show_controls, cx).when(
                        super::theme::full_workspace_glass() && !transparent,
                        |header| header.bg(gpui::transparent_black()),
                    ))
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

fn game_bounds(rect: PaneRect, [w, h]: [f32; 2]) -> [f32; 4] {
    let left = (INSTANCE_PANEL_INSET + rect.x * w + BORDER).round();
    let top = (INSTANCE_PANEL_TOP_INSET + rect.y * h + BORDER + HEADER_HEIGHT).round();
    let right = (INSTANCE_PANEL_INSET + (rect.x + rect.width) * w - BORDER).round();
    let bottom = (INSTANCE_PANEL_TOP_INSET + (rect.y + rect.height) * h - BORDER).round();
    [left, top, (right - left).max(1.), (bottom - top).max(1.)]
}

pub(super) fn game_size(rect: PaneRect, area: [f32; 2]) -> [f32; 2] {
    let [_, _, width, height] = game_bounds(rect, area);
    [width, height]
}

fn native_pane_rect(rect: PaneRect, area: [f32; 2], [full_w, full_h]: [f32; 2]) -> [f32; 4] {
    let [x, y, width, height] = game_bounds(rect, area);
    [
        x.min(full_w - width) / full_w,
        y.min(full_h - height) / full_h,
        width / full_w,
        height / full_h,
    ]
}

fn game_pane_background() -> Rgba {
    color("panes.background").alpha(1.)
}

fn pane_background(leaf: &Tab) -> Rgba {
    let fill = match leaf {
        Tab::Library(_) => preset_color("workspace.library", "sidebar.background").alpha(1.),
        Tab::Game(_) => game_pane_background(),
    };
    super::theme::workspace_panel_color(fill)
}

pub(super) fn pane_frame(
    rect: PaneRect,
    transparent: bool,
    split: bool,
    focused: bool,
    leaf: &Tab,
) -> Div {
    position(instance_panel(), rect)
        .bg(pane_background(leaf))
        .when(matches!(leaf, Tab::Library(_)), |pane| {
            pane.border_color(preset_color("workspace.libraryBorder", "sidebar.border"))
        })
        .when(transparent, |pane| pane.bg(gpui::transparent_black()))
        .when(split, |pane| {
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
