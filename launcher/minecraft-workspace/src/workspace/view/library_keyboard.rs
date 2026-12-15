use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use gpui::{Bounds, Context, FocusHandle, Pixels, Window};

use crate::{client::Instance, workspace::Workspace};

#[derive(Clone)]
pub(super) struct CardGeometry {
    pub id: String,
    pub bounds: Bounds<Pixels>,
}

pub(super) type CardRows = Rc<RefCell<Vec<Vec<CardGeometry>>>>;

#[derive(Default)]
pub(in crate::workspace) struct LibraryKeyboard {
    focus: HashMap<String, FocusHandle>,
    pub(super) preferred_column: Option<(String, usize)>,
}

impl LibraryKeyboard {
    pub(super) fn retain_cards(&mut self, instances: &[Instance]) {
        let ids: HashSet<_> = instances
            .iter()
            .map(|instance| instance.id.as_str())
            .collect();
        self.focus.retain(|id, _| ids.contains(id.as_str()));
    }
}

impl Workspace {
    pub(super) fn library_card_focus(
        &self,
        pane: u64,
        id: &str,
        cx: &Context<Self>,
    ) -> FocusHandle {
        self.library_keyboard
            .borrow_mut()
            .entry(pane)
            .or_default()
            .focus
            .entry(id.to_owned())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    pub(super) fn move_library_selection(
        &mut self,
        pane: u64,
        current: &str,
        direction: &str,
        layout: &CardRows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = layout.borrow();
        let mut rows: Vec<_> = layout.iter().collect();
        rows.sort_by(|left, right| {
            left[0]
                .bounds
                .origin
                .y
                .partial_cmp(&right[0].bounds.origin.y)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let Some((row, column)) = rows.iter().enumerate().find_map(|(row, cards)| {
            cards
                .iter()
                .position(|card| card.id == current)
                .map(|column| (row, column))
        }) else {
            return;
        };
        let preferred = self
            .library_keyboard
            .borrow()
            .get(&pane)
            .and_then(|state| state.preferred_column.as_ref())
            .filter(|(id, _)| id == current)
            .map_or(column, |(_, column)| *column);
        let last = rows[row].len() - 1;
        let (next_row, next_column, vertical) = match direction {
            "left" if column > 0 => (row, column - 1, false),
            "left" if row > 0 => (row - 1, rows[row - 1].len() - 1, false),
            "right" if column < last => (row, column + 1, false),
            "right" if row + 1 < rows.len() => (row + 1, 0, false),
            "up" if row > 0 => (row - 1, preferred.min(rows[row - 1].len() - 1), true),
            "down" if row + 1 < rows.len() => {
                (row + 1, preferred.min(rows[row + 1].len() - 1), true)
            }
            "home" => (row, 0, false),
            "end" => (row, last, false),
            _ => return,
        };
        let card = &rows[next_row][next_column];
        if !self.select_library_instance(pane, &card.id, cx) {
            return;
        }
        if let Some(scroll) = self.library_scrolls.borrow().get(&pane) {
            let viewport = scroll.bounds();
            let mut offset = scroll.offset();
            if card.bounds.top() < viewport.top() {
                offset.y += viewport.top() - card.bounds.top();
            } else if card.bounds.bottom() > viewport.bottom() {
                offset.y -= card.bounds.bottom() - viewport.bottom();
            }
            scroll.set_offset(offset);
        }
        if let Some(state) = self.library_keyboard.get_mut().get_mut(&pane) {
            state.preferred_column = vertical.then(|| (card.id.clone(), preferred));
            if let Some(focus) = state.focus.get(&card.id) {
                window.focus(focus, cx);
            }
        }
    }
}
