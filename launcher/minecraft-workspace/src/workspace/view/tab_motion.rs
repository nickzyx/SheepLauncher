mod pull;

use super::*;
use crate::workspace::TabStripDrag;

pub(super) const PILL_HEIGHT: f32 = 32.;

pub(super) struct TabPull {
    pub origin: Point<Pixels>,
    pub outside: bool,
    over_pane: bool,
}

pub(super) fn tab_pull(
    strip: &ScrollHandle,
    pointer: Point<Pixels>,
    grab: Point<Pixels>,
    width: Pixels,
    detached: bool,
    window: &Window,
) -> TabPull {
    let bounds = strip.bounds();
    let (origin, outside) = pull::pull(
        bounds,
        strip.offset().x,
        pointer,
        grab,
        width,
        window.viewport_size().width,
        pull::StripState {
            scrollable: strip.max_offset().x > px(0.),
            detached,
        },
    );
    TabPull {
        origin: window.pixel_snap_point(origin),
        outside,
        // The pill can overlap a native game before the full preview opens.
        over_pane: outside || origin.y + px(PILL_HEIGHT) > bounds.bottom(),
    }
}

impl Workspace {
    pub(in crate::workspace) fn tab_overlay_open(&self) -> bool {
        self.tab_drag
            .map_or_else(|| self.tab_preview.is_some(), |drag| drag.over_pane)
    }

    fn games_behind_overlay(&self) -> bool {
        self.selection
            .as_ref()
            .is_ok_and(|selection| selection.behind_overlay())
    }

    pub(super) fn prepare_tab_overlay(&self, window: &mut Window, cx: &Context<Self>) {
        if self.games_behind_overlay() {
            return;
        }
        let Some((_, preview)) = &self.tab_preview else {
            return;
        };
        let id = preview.entity_id();
        // Schedule from render, after building the transparent pane regions.
        // Lowering Minecraft in the pointer event would expose the old opaque frame.
        cx.on_next_frame(window, move |this, _, _| {
            if this.tab_overlay_open()
                && this
                    .tab_preview
                    .as_ref()
                    .is_some_and(|(_, view)| view.entity_id() == id)
                && !this.games_behind_overlay()
                && !this.presented_backdrops.is_empty()
            {
                this.publish_game_layout(false);
            }
        });
    }

    pub(super) fn begin_tab_drag(
        &mut self,
        id: u64,
        grab: Point<Pixels>,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_reduce_motion(macos::reduce_motion());
        self.tab_landing = None;
        let pull = tab_pull(
            &self.tab_scroll_handle,
            window.mouse_position(),
            grab,
            width,
            false,
            window,
        );
        self.tab_drag = Some(TabStripDrag {
            outside: pull.outside,
            // Inherit an existing underlay when grabbing a tab during a tooltip or return.
            over_pane: self.games_behind_overlay(),
            width,
            source: id,
            target: id,
            grab,
        });
        if let Some(tab) = self.tabs.tab_by_id(id)
            && tab != self.tabs.selected()
        {
            self.select_tab(tab.clone(), cx);
        }
        // Select an inactive game above the launcher before preparing its backdrop.
        if let Some(drag) = &mut self.tab_drag {
            drag.over_pane |= pull.over_pane;
        }
        cx.notify();
    }

    pub(super) fn end_tab_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.tab_drag.take() {
            let destination = self
                .tabs
                .entry_index(drag.source)
                .and_then(|index| self.tab_scroll_handle.bounds_for_item(index))
                .map(|slot| slot.origin + self.tab_scroll_handle.offset());
            if let Some((_, preview)) = &self.tab_preview
                && let Some(destination) = destination
                && preview.update(cx, |pill, cx| pill.retract(destination, cx))
            {
                // The preview itself will land in the slot.
                self.tab_landing = None;
            } else {
                self.tab_preview = None;
            }
            if self.tab_preview.is_none()
                && self.games_behind_overlay()
                && !self.game_overlay_open()
            {
                self.publish_game_layout(false);
            }
            cx.notify();
        }
    }

    pub(super) fn finish_tab_preview(&mut self, id: gpui::EntityId, cx: &mut Context<Self>) {
        if self.tab_drag.is_none()
            && self
                .tab_preview
                .as_ref()
                .is_some_and(|(_, view)| view.entity_id() == id)
        {
            self.tab_preview = None;
            if self.games_behind_overlay() && !self.game_overlay_open() {
                self.publish_game_layout(false);
            }
            cx.notify();
        }
    }

    pub(super) fn tab_pitch(&self) -> Pixels {
        let strip = &self.tab_scroll_handle;
        strip
            .bounds_for_item(0)
            .zip(strip.bounds_for_item(1))
            .map_or(px(TAB_WIDTH + 4.), |(first, second)| {
                second.left() - first.left()
            })
    }

    pub(super) fn tab_visual_index(&self, index: usize) -> usize {
        let Some(drag) = self.tab_drag else {
            return index;
        };
        let (Some(source), Some(target)) = (
            self.tabs.entry_index(drag.source),
            self.tabs.entry_index(drag.target),
        ) else {
            return index;
        };
        if index == source {
            target
        } else if source < index && index <= target {
            index - 1
        } else if target <= index && index < source {
            index + 1
        } else {
            index
        }
    }

    // Hit-test stationary slots so a moving neighbor cannot reverse the reorder.
    fn tab_target(
        &self,
        drag: TabStripDrag,
        position: Point<Pixels>,
        pull: &TabPull,
    ) -> Option<u64> {
        let strip = &self.tab_scroll_handle;
        if pull.outside {
            return None;
        }
        // Releases over the empty part of the bar (including the hidden +)
        // should spring back to the original slot without reordering.
        if position.x > strip.bounds().right() {
            return Some(drag.source);
        }
        let center = pull.origin.x + drag.width * 0.5 - strip.offset().x;
        let index = ((center - strip.bounds_for_item(0)?.center().x) / self.tab_pitch())
            .round()
            .max(0.) as usize;
        let entry = self
            .tabs
            .iter()
            .nth(index)
            .or_else(|| self.tabs.iter().last())?;
        self.tabs.tab_id(entry)
    }

    pub(super) fn track_tab_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.tab_drag else { return };
        let strip = &self.tab_scroll_handle;
        let bounds = strip.bounds();
        if bounds.contains(&position) {
            let step = if position.x < bounds.left() + px(20.) {
                px(16.)
            } else if position.x > bounds.right() - px(20.) {
                px(-16.)
            } else {
                px(0.)
            };
            let mut offset = strip.offset();
            let x = (offset.x + step).clamp(-strip.max_offset().x, px(0.));
            if x != offset.x {
                offset.x = x;
                strip.set_offset(offset);
                window.refresh();
            }
        }
        let pull = tab_pull(strip, position, drag.grab, drag.width, drag.outside, window);
        let target = self
            .tab_target(drag, position, &pull)
            .unwrap_or(drag.source);
        // Keep native panes behind the card while it folds back into the strip.
        let over_pane = drag.over_pane || pull.over_pane;
        if target != drag.target || pull.outside != drag.outside || over_pane != drag.over_pane {
            self.tab_drag = Some(TabStripDrag {
                target,
                outside: pull.outside,
                over_pane,
                ..drag
            });
            cx.notify();
        }
    }

    pub(super) fn drop_tab(&mut self, id: u64, window: &Window, cx: &mut Context<Self>) {
        let position = window.mouse_position();
        let Some(drag) = self.tab_drag.filter(|drag| drag.source == id) else {
            return;
        };
        let strip = &self.tab_scroll_handle;
        let pull = tab_pull(strip, position, drag.grab, drag.width, drag.outside, window);
        if let Some(target) = self.tab_target(drag, position, &pull) {
            if let Some(slot) = self
                .tabs
                .entry_index(target)
                .and_then(|index| strip.bounds_for_item(index))
            {
                // Start the return spring exactly where the resisted pill was painted.
                self.tab_landing = Some((id, pull.origin - slot.origin - strip.offset()));
            }
            self.tabs.move_tab(id, target);
        }
        self.end_tab_drag(cx);
    }
}
