use gpui::{
    Context, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, Window, div, prelude::*,
    relative,
};

use super::{
    Session, TAB_BAR_HEIGHT, Tab, Workspace,
    tabs::{Axis, Direction, PaneRect},
    theme::color,
};
use crate::{
    keybindings::{PaneAction, PaneDirection},
    launch::RunningGame,
    macos,
};

const BORDER: f32 = 2.0;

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
            if (self.tabs.has_split() || self.game_sidebar_open)
                && self.sessions.iter().any(|session| session.game.is_some())
            {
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
        let split = layout.panes.len() > 1;
        layout
            .panes
            .into_iter()
            .filter_map(|(pane, rect)| {
                let pid = self.pane_session(pane)?.game.as_ref()?.id();
                Some((
                    pid,
                    native_pane_rect(rect, split, [w, h], self.pane_size[0]),
                ))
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
            let pane = pane_frame(rect, transparent, split, focused)
                .id(id)
                .capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                    if !this.game_overlay_open() && &key != this.tabs.selected() {
                        this.select_tab(key.clone(), cx);
                    }
                }))
                .when(!transparent, |pane| {
                    pane.child(match leaf {
                        Tab::Library(id) => div()
                            .size_full()
                            .p_4()
                            .child(self.library(*id, cx))
                            .into_any_element(),
                        Tab::Game(_) => self.session_body(leaf, Some(cx)),
                    })
                });
            area = area.child(pane);
        }
        for divider in layout.dividers {
            let id = divider.id;
            area = area.child(
                position(divider.rect)
                    .id(("pane-divider", id))
                    .aria_label("Resize panes")
                    .bg(color("panes.divider"))
                    .hover(|d| d.bg(color("panes.activeBorder")))
                    .when(divider.axis == Axis::Horizontal, |d| d.cursor_col_resize())
                    .when(divider.axis == Axis::Vertical, |d| d.cursor_row_resize())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.tabs.balance();
                            } else {
                                this.dragging_divider = Some(id);
                            }
                            this.publish_launcher_focus();
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    ),
            );
        }
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .border_l_1()
            .border_r_1()
            .border_b_1()
            .border_color(if self.presented_backdrops.is_empty() {
                color("window.background")
            } else {
                gpui::transparent_black().into()
            })
            .child(area)
    }

    fn drag_pane_divider(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.dragging_divider else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_pane_drag(cx);
            return;
        }
        let [width, height] = self.content_size();
        let top = f32::from(window.viewport_size().height) - height - 1.;
        let x = (f32::from(event.position.x) - 1.) / width;
        let y = (f32::from(event.position.y) - top) / height;
        let ratio = self
            .tabs
            .layout(width, height)
            .dividers
            .into_iter()
            .find(|divider| divider.id == id)
            .map(|divider| divider.ratio_at(x, y));
        if let Some(ratio) = ratio
            && self.tabs.resize(id, ratio)
        {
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

// GPUI lays panes out beside the sidebar. Native positions are relative to the
// entire launcher content area, including the space reserved for the sidebar.
fn native_pane_rect(rect: PaneRect, split: bool, [w, h]: [f32; 2], full_width: f32) -> [f32; 4] {
    let inset = if split { BORDER } else { 0. };
    let dx = (inset / w).min(rect.width / 4.);
    let dy = (inset / h).min(rect.height / 4.);
    let width_fraction = w / full_width;
    [
        (rect.x + dx) * width_fraction,
        rect.y + dy,
        (rect.width - dx * 2.) * width_fraction,
        rect.height - dy * 2.,
    ]
}

pub(super) fn pane_frame(rect: PaneRect, transparent: bool, split: bool, focused: bool) -> Div {
    position(rect)
        .overflow_hidden()
        .when(!transparent, |pane| pane.bg(color("panes.background")))
        .when(split, |pane| {
            pane.border_2().border_color(color(if focused {
                "panes.activeBorder"
            } else {
                "panes.divider"
            }))
        })
}

pub(super) fn position(rect: PaneRect) -> Div {
    div()
        .absolute()
        .left(relative(rect.x))
        .top(relative(rect.y))
        .w(relative(rect.width))
        .h(relative(rect.height))
}
