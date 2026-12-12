use std::path::PathBuf;

const GUTTER_WIDTH: f32 = 8.0;
const MIN_PANE_EXTENT: f32 = 96.0;
const KEYBOARD_RESIZE_STEP: f32 = 0.05;
const SNAP_RATIOS: [f32; 5] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75];
const SNAP_ENTER_DISTANCE: f32 = 8.0;
const SNAP_EXIT_DISTANCE: f32 = 14.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Library(u64),
    Game(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Up | Self::Down => Axis::Vertical,
        }
    }

    fn forward(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PaneRect {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl PaneRect {
    const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    fn span(self, axis: Axis) -> (f32, f32) {
        match axis {
            Axis::Horizontal => (self.x, self.width),
            Axis::Vertical => (self.y, self.height),
        }
    }

    fn with_span(self, axis: Axis, start: f32, extent: f32) -> Self {
        match axis {
            Axis::Horizontal => Self {
                x: start,
                width: extent,
                ..self
            },
            Axis::Vertical => Self {
                y: start,
                height: extent,
                ..self
            },
        }
    }

    fn crossing_span(self, axis: Axis) -> (f32, f32) {
        match axis {
            Axis::Horizontal => self.span(Axis::Vertical),
            Axis::Vertical => self.span(Axis::Horizontal),
        }
    }

    fn overlaps_across(self, other: Self, axis: Axis) -> bool {
        let (start, extent) = self.crossing_span(axis);
        let (other_start, other_extent) = other.crossing_span(axis);
        start.max(other_start) < (start + extent).min(other_start + other_extent)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Divider {
    pub(super) id: u64,
    pub(super) axis: Axis,
    pub(super) rect: PaneRect,
    pub(super) parent: PaneRect,
    pub(super) ratio: f32,
    resize_bounds: Option<(f32, f32)>,
}

impl Divider {
    pub(super) fn ratio_at(self, x: f32, y: f32) -> f32 {
        let pointer = match self.axis {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        };
        self.ratio_at_position(pointer)
    }

    fn usable_extent(self) -> f32 {
        let (_, extent) = self.parent.span(self.axis);
        let (_, gutter) = self.rect.span(self.axis);
        extent - gutter
    }

    fn ratio_at_position(self, pointer: f32) -> f32 {
        let (start, _) = self.parent.span(self.axis);
        let (_, gutter) = self.rect.span(self.axis);
        let usable_extent = self.usable_extent();
        if usable_extent > 0.0 {
            (pointer - start - gutter / 2.0) / usable_extent
        } else {
            self.ratio
        }
    }
}

#[derive(Default)]
pub(super) struct PaneLayout<'a> {
    pub(super) panes: Vec<(&'a Tab, PaneRect)>,
    pub(super) dividers: Vec<Divider>,
}

impl<'a> PaneLayout<'a> {
    pub(super) fn rect(&self, selected: &Tab) -> Option<PaneRect> {
        self.panes
            .iter()
            .find_map(|(tab, rect)| (*tab == selected).then_some(*rect))
    }

    pub(super) fn snap_ratio(
        &self,
        divider: Divider,
        raw_ratio: f32,
        [width, height]: [f32; 2],
        previous_snap: Option<f32>,
    ) -> Option<f32> {
        let (min_ratio, max_ratio) = divider.resize_bounds?;
        let viewport_extent = match divider.axis {
            Axis::Horizontal => width,
            Axis::Vertical => height,
        };
        let usable_pixels = divider.usable_extent() * viewport_extent;
        if !usable_pixels.is_finite() || usable_pixels <= 0.0 {
            return None;
        }

        let reachable = |ratio: f32| (min_ratio..=max_ratio).contains(&ratio);
        let distance = |ratio: f32| (raw_ratio - ratio).abs() * usable_pixels;
        if let Some(ratio) =
            previous_snap.filter(|&ratio| reachable(ratio) && distance(ratio) <= SNAP_EXIT_DISTANCE)
        {
            return Some(ratio);
        }

        let aligned_ratios = self
            .dividers
            .iter()
            .filter(|other| {
                // An overlapping parallel divider inside this parent moves with the drag.
                other.id != divider.id
                    && other.axis == divider.axis
                    && !divider.rect.overlaps_across(other.rect, divider.axis)
            })
            .map(|other| {
                let (start, gutter) = other.rect.span(divider.axis);
                divider.ratio_at_position(start + gutter / 2.0)
            });
        SNAP_RATIOS
            .into_iter()
            .chain(aligned_ratios)
            .filter(|&ratio| reachable(ratio))
            .map(|ratio| (ratio, distance(ratio)))
            .filter(|&(_, distance)| distance <= SNAP_ENTER_DISTANCE)
            .min_by(|(_, distance), (_, other_distance)| distance.total_cmp(other_distance))
            .map(|(ratio, _)| ratio)
    }

    fn neighbor(&self, selected: &Tab, direction: Direction, wrap: bool) -> Option<&'a Tab> {
        let current = self.rect(selected)?;
        let axis = direction.axis();
        let (start, extent) = current.span(axis);
        let (crossing_start, crossing_extent) = current.crossing_span(axis);
        let crossing_center = crossing_start + crossing_extent / 2.0;
        self.panes
            .iter()
            .filter_map(|(tab, candidate)| {
                if *tab == selected {
                    return None;
                }
                let (other_start, other_extent) = candidate.span(axis);
                let after = other_start - (start + extent);
                let before = start - (other_start + other_extent);
                let (distance, opposite_distance, edge_distance) = if direction.forward() {
                    (after, before, other_start)
                } else {
                    (before, after, 1.0 - (other_start + other_extent))
                };
                let (wrapped, distance) = if distance >= -f32::EPSILON {
                    (false, distance)
                } else if wrap && opposite_distance >= -f32::EPSILON {
                    (true, edge_distance)
                } else {
                    return None;
                };
                let overlaps = current.overlaps_across(*candidate, axis);
                let (other_crossing_start, other_crossing_extent) = candidate.crossing_span(axis);
                let offset =
                    (other_crossing_start + other_crossing_extent / 2.0 - crossing_center).abs();
                Some((*tab, wrapped, overlaps, distance, offset))
            })
            .min_by(
                |(_, wrapped, overlaps, gap, offset),
                 (_, other_wrapped, other_overlaps, other_gap, other_offset)| {
                    wrapped
                        .cmp(other_wrapped)
                        .then(other_overlaps.cmp(overlaps))
                        .then(gap.total_cmp(other_gap))
                        .then(offset.total_cmp(other_offset))
                },
            )
            .map(|(tab, ..)| tab)
    }
}

enum Pane {
    Leaf(Tab),
    Split {
        id: u64,
        axis: Axis,
        ratio: f32,
        first: Box<Pane>,
        second: Box<Pane>,
    },
}

impl Pane {
    fn leaves<'a>(&'a self, leaves: &mut Vec<&'a Tab>) {
        match self {
            Self::Leaf(tab) => leaves.push(tab),
            Self::Split { first, second, .. } => {
                first.leaves(leaves);
                second.leaves(leaves);
            }
        }
    }

    fn first_library(&self) -> Option<&Tab> {
        match self {
            Self::Leaf(tab @ Tab::Library(_)) => Some(tab),
            Self::Leaf(Tab::Game(_)) => None,
            Self::Split { first, second, .. } => {
                first.first_library().or_else(|| second.first_library())
            }
        }
    }

    fn find(&self, tab: &Tab) -> bool {
        match self {
            Self::Leaf(candidate) => candidate == tab,
            Self::Split { first, second, .. } => first.find(tab) || second.find(tab),
        }
    }

    fn leaf_mut(&mut self, tab: &Tab) -> Option<&mut Self> {
        match self {
            Self::Leaf(candidate) if candidate == tab => Some(self),
            Self::Leaf(_) => None,
            Self::Split { first, second, .. } => {
                first.leaf_mut(tab).or_else(|| second.leaf_mut(tab))
            }
        }
    }

    fn edge_leaf(&self, first_edge: bool) -> &Tab {
        match self {
            Self::Leaf(tab) => tab,
            Self::Split { first, second, .. } => {
                if first_edge { first } else { second }.edge_leaf(first_edge)
            }
        }
    }

    fn remove(&mut self, tab: &Tab) -> Option<Tab> {
        let Self::Split { first, second, .. } = self else {
            return None;
        };
        let (sibling, use_first_edge) = if matches!(&**first, Self::Leaf(leaf) if leaf == tab) {
            (second, true)
        } else if matches!(&**second, Self::Leaf(leaf) if leaf == tab) {
            (first, false)
        } else {
            return first.remove(tab).or_else(|| second.remove(tab));
        };
        let neighbor = sibling.edge_leaf(use_first_edge).clone();
        *self = std::mem::replace(sibling.as_mut(), Self::Leaf(tab.clone()));
        Some(neighbor)
    }

    fn layout<'a>(&'a self, rect: PaneRect, width: f32, height: f32, layout: &mut PaneLayout<'a>) {
        match self {
            Self::Leaf(tab) => layout.panes.push((tab, rect)),
            Self::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => {
                let (start, extent) = rect.span(*axis);
                let viewport_extent = match axis {
                    Axis::Horizontal => width,
                    Axis::Vertical => height,
                };
                let gutter = (GUTTER_WIDTH / viewport_extent).min(extent / 4.0);
                let usable_extent = extent - gutter;
                let first_min = first.min_extent(*axis) / viewport_extent;
                let second_min = second.min_extent(*axis) / viewport_extent;
                let resize_bounds = if usable_extent >= first_min + second_min {
                    let max_ratio = 1.0 - second_min / usable_extent;
                    Some(((first_min / usable_extent).min(max_ratio), max_ratio))
                } else {
                    None
                };
                let ratio = resize_bounds.map_or_else(
                    || first_min / (first_min + second_min),
                    |(min, max)| ratio.clamp(min, max),
                );
                let first_extent = usable_extent * ratio;
                let divider_start = start + first_extent;
                layout.dividers.push(Divider {
                    id: *id,
                    axis: *axis,
                    rect: rect.with_span(*axis, divider_start, gutter),
                    parent: rect,
                    ratio,
                    resize_bounds,
                });
                first.layout(
                    rect.with_span(*axis, start, first_extent),
                    width,
                    height,
                    layout,
                );
                second.layout(
                    rect.with_span(*axis, divider_start + gutter, usable_extent - first_extent),
                    width,
                    height,
                    layout,
                );
            }
        }
    }

    fn min_extent(&self, axis: Axis) -> f32 {
        match self {
            Self::Leaf(_) => MIN_PANE_EXTENT,
            Self::Split {
                axis: split_axis,
                first,
                second,
                ..
            } => {
                let first = first.min_extent(axis);
                let second = second.min_extent(axis);
                if axis == *split_axis {
                    first + GUTTER_WIDTH + second
                } else {
                    first.max(second)
                }
            }
        }
    }

    fn resize(&mut self, divider: u64, new_ratio: f32) -> bool {
        match self {
            Self::Split { id, ratio, .. } if *id == divider => {
                let changed = *ratio != new_ratio;
                *ratio = new_ratio;
                changed
            }
            Self::Split { first, second, .. } => {
                first.resize(divider, new_ratio) || second.resize(divider, new_ratio)
            }
            Self::Leaf(_) => false,
        }
    }

    fn swap(&mut self, one: &Tab, other: &Tab) {
        match self {
            Self::Leaf(tab) if tab == one => *tab = other.clone(),
            Self::Leaf(tab) if tab == other => *tab = one.clone(),
            Self::Split { first, second, .. } => {
                first.swap(one, other);
                second.swap(one, other);
            }
            Self::Leaf(_) => {}
        }
    }

    fn balance(&mut self) -> bool {
        let Self::Split {
            axis,
            ratio,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        let first_weight = first.balance_weight(*axis);
        let second_weight = second.balance_weight(*axis);
        let balanced = first_weight / (first_weight + second_weight);
        let changed = *ratio != balanced;
        *ratio = balanced;
        changed | first.balance() | second.balance()
    }

    fn balance_weight(&self, axis: Axis) -> f32 {
        match self {
            Self::Split {
                axis: split_axis,
                first,
                second,
                ..
            } if *split_axis == axis => first.balance_weight(axis) + second.balance_weight(axis),
            _ => 1.0,
        }
    }
}

struct Entry {
    id: u64,
    title: Option<String>,
    root: Pane,
    focused: Tab,
    zoomed: bool,
}

impl Entry {
    fn focus(&mut self, tab: Tab) {
        if self.focused != tab {
            self.zoomed = false;
        }
        self.focused = tab;
    }

    fn has_split(&self) -> bool {
        matches!(self.root, Pane::Split { .. })
    }

    fn replace(&mut self, tab: &Tab, replacement: Tab) {
        if let Some(leaf) = self.root.leaf_mut(tab) {
            *leaf = Pane::Leaf(replacement.clone());
            if &self.focused == tab {
                self.focused = replacement;
            }
        }
    }

    fn layout(&self, width: f32, height: f32) -> PaneLayout<'_> {
        let mut layout = PaneLayout::default();
        self.root
            .layout(PaneRect::FULL, width.max(1.0), height.max(1.0), &mut layout);
        layout
    }

    fn visible_layout(&self, width: f32, height: f32) -> PaneLayout<'_> {
        if self.zoomed {
            PaneLayout {
                panes: vec![(&self.focused, PaneRect::FULL)],
                dividers: Vec::new(),
            }
        } else {
            self.layout(width, height)
        }
    }
}

pub(super) struct Tabs {
    entries: Vec<Entry>,
    selected: usize,
    next_library: u64,
    next_entry: u64,
    next_divider: u64,
    history: Vec<Tab>,
    history_index: usize,
}

impl Tabs {
    pub(super) fn new() -> Self {
        let mut tabs = Self {
            entries: Vec::new(),
            selected: 0,
            next_library: 0,
            next_entry: 0,
            next_divider: 0,
            history: Vec::new(),
            history_index: 0,
        };
        tabs.add_library();
        tabs.record_focus();
        tabs
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.entries.iter().map(|entry| &entry.focused)
    }

    pub(super) fn selected(&self) -> &Tab {
        &self.entries[self.selected].focused
    }

    pub(super) fn select(&mut self, tab: Tab) -> bool {
        let Some(index) = self.index(&tab) else {
            return false;
        };
        self.entries[index].focus(tab);
        self.selected = index;
        self.record_focus();
        true
    }

    fn record_focus(&mut self) {
        if self.history.get(self.history_index) != Some(self.selected()) {
            self.history.truncate(self.history_index + 1);
            self.history.push(self.selected().clone());
            self.history_index = self.history.len() - 1;
        }
    }

    pub(super) fn navigate_history(&mut self, forward: bool) -> bool {
        let mut position = self.history_index;
        while let Some(next) = if forward {
            Some(position + 1).filter(|index| *index < self.history.len())
        } else {
            position.checked_sub(1)
        } {
            position = next;
            let tab = &self.history[position];
            if tab != self.selected()
                && let Some(index) = self.index(tab)
            {
                self.entries[index].focus(tab.clone());
                self.selected = index;
                self.history_index = position;
                return true;
            }
        }
        false
    }

    fn index(&self, tab: &Tab) -> Option<usize> {
        self.entries.iter().position(|entry| entry.root.find(tab))
    }

    pub(super) fn tab_id(&self, tab: &Tab) -> Option<u64> {
        self.index(tab).map(|index| self.entries[index].id)
    }

    pub(super) fn entry_index(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    pub(super) fn tab_by_id(&self, id: u64) -> Option<&Tab> {
        self.entry_index(id)
            .map(|index| &self.entries[index].focused)
    }

    pub(super) fn move_tab(&mut self, source: u64, target: u64) -> bool {
        if source == target {
            return false;
        }
        let (Some(source), Some(target)) = (self.entry_index(source), self.entry_index(target))
        else {
            return false;
        };
        let selected_id = self.entries[self.selected].id;
        let entry = self.entries.remove(source);
        self.entries.insert(target, entry);
        self.selected = self
            .entry_index(selected_id)
            .expect("the selected tab is still in the strip");
        true
    }

    pub(super) fn custom_title(&self, tab: &Tab) -> Option<&str> {
        self.entries[self.index(tab)?].title.as_deref()
    }

    pub(super) fn set_title(&mut self, id: u64, title: Option<String>) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.title = title;
        }
    }

    pub(super) fn tab_members(&self, tab: &Tab) -> Vec<&Tab> {
        let mut members = Vec::new();
        if let Some(index) = self.index(tab) {
            self.entries[index].root.leaves(&mut members);
        }
        members
    }

    fn oldest_entry_library(&self) -> Option<&Tab> {
        self.entries
            .iter()
            .filter_map(|entry| entry.root.first_library().map(|tab| (entry.id, tab)))
            .min_by_key(|(id, _)| *id)
            .map(|(_, tab)| tab)
    }

    pub(super) fn cycle(&mut self, forward: bool) {
        self.selected = cyclic_index(self.selected, self.entries.len(), forward);
        self.record_focus();
    }

    fn library(&mut self) -> Tab {
        let tab = Tab::Library(self.next_library);
        self.next_library += 1;
        tab
    }

    fn add_entry(&mut self, tab: Tab) {
        self.entries.push(Entry {
            id: self.next_entry,
            title: None,
            root: Pane::Leaf(tab.clone()),
            focused: tab,
            zoomed: false,
        });
        self.next_entry += 1;
    }

    pub(super) fn add_library(&mut self) -> Tab {
        let tab = self.library();
        self.add_entry(tab.clone());
        tab
    }

    pub(super) fn split(&mut self, direction: Direction) -> Tab {
        let tab = self.library();
        let entry = &mut self.entries[self.selected];
        let focused = Pane::Leaf(entry.focused.clone());
        let new = Pane::Leaf(tab.clone());
        let (first, second) = if direction.forward() {
            (focused, new)
        } else {
            (new, focused)
        };
        *entry
            .root
            .leaf_mut(&entry.focused)
            .expect("the focused pane is in its tab") = Pane::Split {
            id: self.next_divider,
            axis: direction.axis(),
            ratio: 0.5,
            first: Box::new(first),
            second: Box::new(second),
        };
        self.next_divider += 1;
        entry.focus(tab.clone());
        self.record_focus();
        tab
    }

    pub(super) fn has_split(&self) -> bool {
        self.entries[self.selected].has_split()
    }

    pub(super) fn layout(&self, width: f32, height: f32) -> PaneLayout<'_> {
        self.entries[self.selected].visible_layout(width, height)
    }

    pub(super) fn layout_for_tab(
        &self,
        id: u64,
        width: f32,
        height: f32,
    ) -> Option<(&Tab, PaneLayout<'_>)> {
        let entry = &self.entries[self.entry_index(id)?];
        Some((&entry.focused, entry.visible_layout(width, height)))
    }

    pub(super) fn focus_direction(
        &mut self,
        direction: Direction,
        width: f32,
        height: f32,
    ) -> bool {
        let entry = &mut self.entries[self.selected];
        let neighbor = entry
            .layout(width, height)
            .neighbor(&entry.focused, direction, true)
            .cloned();
        neighbor.is_some_and(|tab| self.select(tab))
    }

    pub(super) fn cycle_pane(&mut self, forward: bool) -> bool {
        let entry = &mut self.entries[self.selected];
        if !entry.has_split() {
            return false;
        }
        let mut leaves = Vec::new();
        entry.root.leaves(&mut leaves);
        let current = leaves
            .iter()
            .position(|tab| **tab == entry.focused)
            .expect("the focused pane is in its tab");
        entry.focus(leaves[cyclic_index(current, leaves.len(), forward)].clone());
        self.record_focus();
        true
    }

    pub(super) fn toggle_zoom(&mut self) -> bool {
        let entry = &mut self.entries[self.selected];
        if !entry.has_split() {
            return false;
        }
        entry.zoomed = !entry.zoomed;
        true
    }

    pub(super) fn is_zoomed(&self) -> bool {
        self.entries[self.selected].zoomed
    }

    pub(super) fn resize(&mut self, id: u64, ratio: f32) -> bool {
        let entry = &mut self.entries[self.selected];
        ratio.is_finite() && !entry.zoomed && entry.root.resize(id, ratio.clamp(0.0, 1.0))
    }

    pub(super) fn resize_focused(&mut self, direction: Direction, width: f32, height: f32) -> bool {
        let layout = self.layout(width, height);
        let Some(rect) = layout.rect(self.selected()) else {
            return false;
        };
        let axis = direction.axis();
        let (start, extent) = rect.span(axis);
        let mut edges = layout
            .dividers
            .into_iter()
            .filter(|divider| divider.axis == axis && rect.overlaps_across(divider.rect, axis));
        let mut backward = None;
        let mut forward = None;
        for divider in &mut edges {
            let (divider_start, gutter) = divider.rect.span(axis);
            if (divider_start + gutter - start).abs() <= f32::EPSILON {
                backward = Some(divider);
            }
            if (start + extent - divider_start).abs() <= f32::EPSILON {
                forward = Some(divider);
            }
        }
        let divider = if direction.forward() {
            forward.or(backward)
        } else {
            backward.or(forward)
        };
        let Some(divider) = divider else {
            return false;
        };
        let step = if direction.forward() {
            KEYBOARD_RESIZE_STEP
        } else {
            -KEYBOARD_RESIZE_STEP
        };
        self.resize(divider.id, divider.ratio + step)
    }

    pub(super) fn swap_focused(&mut self, direction: Direction, width: f32, height: f32) -> bool {
        let entry = &mut self.entries[self.selected];
        let neighbor = entry
            .layout(width, height)
            .neighbor(&entry.focused, direction, false)
            .cloned();
        if let Some(neighbor) = neighbor {
            entry.root.swap(&entry.focused, &neighbor);
            entry.zoomed = false;
            true
        } else {
            false
        }
    }

    pub(super) fn balance(&mut self) -> bool {
        self.entries[self.selected].root.balance()
    }

    pub(super) fn open_game(&mut self, game: Tab) -> Option<Tab> {
        let current = self.selected().clone();
        let replace_split_library = self.has_split() && matches!(current, Tab::Library(_));
        if let Some(index) = self.index(&game) {
            if !replace_split_library || index == self.selected {
                self.select(game);
                return None;
            }
            self.remove(&game);
        } else if !replace_split_library {
            let first = self.oldest_entry_library();
            if !matches!(current, Tab::Library(_)) || first == Some(&current) {
                self.add_entry(game);
                self.selected = self.entries.len() - 1;
                self.record_focus();
                return None;
            }
        }
        self.entries[self.selected].replace(&current, game);
        self.record_focus();
        Some(current)
    }

    pub(super) fn launch_failed(&mut self, game: &Tab, replaced: Option<Tab>) {
        if let Some(library) = replaced {
            if let Some(index) = self.index(game) {
                self.entries[index].replace(game, library);
                self.record_focus();
            }
        } else {
            self.remove(game);
        }
    }

    pub(super) fn remove(&mut self, tab: &Tab) -> bool {
        let changed = self.detach(tab);
        if changed {
            self.record_focus();
        }
        changed
    }

    fn detach(&mut self, tab: &Tab) -> bool {
        let Some(index) = self.index(tab) else {
            return false;
        };
        if !self.entries[index].has_split() {
            return self.remove_entry(index);
        }
        let entry = &mut self.entries[index];
        let neighbor = entry.root.remove(tab);
        if !entry.has_split() {
            entry.zoomed = false;
        }
        if &entry.focused == tab {
            entry.focus(neighbor.expect("a split pane has a sibling"));
            return index == self.selected;
        }
        false
    }

    pub(super) fn remove_tab(&mut self, representative: &Tab) -> bool {
        let changed = self
            .index(representative)
            .is_some_and(|index| self.remove_entry(index));
        if changed {
            self.record_focus();
        }
        changed
    }

    pub(super) fn move_to_new_tab(&mut self) -> bool {
        if !self.has_split() {
            return false;
        }
        let pane = self.selected().clone();
        self.detach(&pane);
        self.add_entry(pane);
        self.selected = self.entries.len() - 1;
        true
    }

    fn remove_entry(&mut self, index: usize) -> bool {
        self.entries.remove(index);
        if self.entries.is_empty() {
            self.add_library();
        }
        if index == self.selected {
            self.selected = index.min(self.entries.len() - 1);
            return true;
        }
        if index < self.selected {
            self.selected -= 1;
        }
        false
    }
}

fn cyclic_index(index: usize, count: usize, forward: bool) -> usize {
    if forward {
        (index + 1) % count
    } else {
        (index + count - 1) % count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn nested_panes_leave_eight_pixel_gutters_on_each_axis() {
        let mut tabs = Tabs::new();
        let left = tabs.selected().clone();
        let upper_right = tabs.split(Direction::Right);
        let lower_right = tabs.split(Direction::Down);
        let (width, height) = (960.0, 600.0);
        let layout = tabs.layout(width, height);
        let left = layout.rect(&left).unwrap();
        let upper_right = layout.rect(&upper_right).unwrap();
        let lower_right = layout.rect(&lower_right).unwrap();
        let gutter = layout.dividers[0].rect;
        let nested_gutter = layout.dividers[1].rect;

        assert_close(gutter.width * width, 8.0);
        assert_close(nested_gutter.height * height, 8.0);
        assert_close(gutter.x, left.x + left.width);
        assert_close(upper_right.x, gutter.x + gutter.width);
        assert_close(nested_gutter.x, upper_right.x);
        assert_close(nested_gutter.width, upper_right.width);
        assert_close(nested_gutter.y, upper_right.y + upper_right.height);
        assert_close(lower_right.y, nested_gutter.y + nested_gutter.height);
    }

    #[test]
    fn dragging_nested_divider_uses_its_parent_and_respects_minimum_sizes() {
        let mut tabs = Tabs::new();
        let left = tabs.selected().clone();
        tabs.split(Direction::Right);
        let right = tabs.split(Direction::Right);
        let (width, height) = (960.0, 600.0);
        let layout = tabs.layout(width, height);
        let left_bounds = layout.rect(&left).unwrap();
        let divider = layout.dividers[1];
        let center = divider.rect.x + divider.rect.width / 2.0;
        let target = center + 48.0 / width;
        assert_close(divider.ratio_at(center, 0.0), divider.ratio);

        assert!(tabs.resize(divider.id, divider.ratio_at(target, 0.0)));
        let layout = tabs.layout(width, height);
        let divider = layout.dividers[1];
        assert_eq!(layout.rect(&left), Some(left_bounds));
        assert_close(divider.rect.x + divider.rect.width / 2.0, target);

        assert!(tabs.resize(divider.id, divider.ratio_at(2.0, 0.0)));
        assert_close(
            tabs.layout(width, height).rect(&right).unwrap().width * width,
            MIN_PANE_EXTENT,
        );
    }

    #[test]
    fn nested_divider_snaps_to_local_fractions_with_pixel_based_hysteresis() {
        let mut tabs = Tabs::new();
        tabs.split(Direction::Down);
        tabs.split(Direction::Down);
        let viewport = [720.0, 1200.0];
        let layout = tabs.layout(viewport[0], viewport[1]);
        let divider = layout.dividers[1];
        let pixel = 1.0 / (divider.usable_extent() * viewport[1]);

        for target in SNAP_RATIOS {
            assert_eq!(
                layout.snap_ratio(divider, target + 7.0 * pixel, viewport, None),
                Some(target),
            );
        }
        let raw_ratio = 0.5 + 10.0 * pixel;
        assert_eq!(layout.snap_ratio(divider, raw_ratio, viewport, None), None);
        assert_eq!(
            layout.snap_ratio(divider, raw_ratio, viewport, Some(0.5)),
            Some(0.5),
        );
        assert_eq!(
            layout.snap_ratio(divider, 0.5 + 15.0 * pixel, viewport, Some(0.5)),
            None,
        );
    }

    #[test]
    fn nested_divider_aligns_with_a_parallel_gutter_in_another_row() {
        let mut tabs = Tabs::new();
        let top = tabs.selected().clone();
        tabs.split(Direction::Down);
        tabs.split(Direction::Right);
        tabs.split(Direction::Right);
        tabs.select(top);
        tabs.split(Direction::Right);
        tabs.resize(3, 0.72);
        let viewport = [1200.0, 900.0];
        let layout = tabs.layout(viewport[0], viewport[1]);
        let [_, top, bottom, nested] = layout.dividers[..] else {
            panic!("expected four dividers");
        };
        let top_center = top.rect.x + top.rect.width / 2.0;
        let raw_ratio = nested.ratio_at(top_center + 6.0 / viewport[0], 0.0);
        let snapped = layout
            .snap_ratio(nested, raw_ratio, viewport, None)
            .unwrap();

        assert!(tabs.resize(nested.id, snapped));
        let layout = tabs.layout(viewport[0], viewport[1]);
        let nested = layout.dividers[3];
        let nested_center = nested.rect.x + nested.rect.width / 2.0;
        assert_close(nested_center, top_center);
        let outside_parent = nested.ratio_at(bottom.rect.x + bottom.rect.width / 2.0, 0.0);
        assert_eq!(
            layout.snap_ratio(nested, outside_parent, viewport, None),
            None
        );

        assert!(tabs.resize(nested.id, 0.38));
        let layout = tabs.layout(viewport[0], viewport[1]);
        let nested = layout.dividers[3];
        let moving_center = nested.rect.x + nested.rect.width / 2.0;
        let raw_ratio = bottom.ratio_at(moving_center, 0.0);
        assert_eq!(layout.snap_ratio(bottom, raw_ratio, viewport, None), None);
    }

    #[test]
    fn snap_targets_respect_minimum_pane_sizes() {
        let mut tabs = Tabs::new();
        tabs.split(Direction::Right);
        let viewport = [360.0, 600.0];
        let layout = tabs.layout(viewport[0], viewport[1]);
        let divider = layout.dividers[0];

        assert_eq!(layout.snap_ratio(divider, 0.25, viewport, Some(0.25)), None);
        assert_eq!(layout.snap_ratio(divider, 0.5, viewport, None), Some(0.5));
    }

    #[test]
    fn balance_restores_nested_ratios_while_zoom_hides_other_panes() {
        let mut tabs = Tabs::new();
        tabs.split(Direction::Right);
        let focused = tabs.split(Direction::Right);
        let (width, height) = (960.0, 600.0);
        let nested = tabs.layout(width, height).dividers[1].id;
        assert!(tabs.resize(nested, 0.6));

        assert!(tabs.toggle_zoom());
        let layout = tabs.layout(width, height);
        assert_eq!(layout.panes, vec![(&focused, PaneRect::FULL)]);
        assert!(layout.dividers.is_empty());
        assert!(!tabs.resize(nested, 0.7));
        assert!(tabs.balance());

        assert!(tabs.toggle_zoom());
        let layout = tabs.layout(width, height);
        assert_eq!(layout.panes.len(), 3);
        assert_close(layout.dividers[0].ratio, 1.0 / 3.0);
        assert_close(layout.dividers[1].ratio, 0.5);
        assert!(!tabs.balance());
    }

    #[test]
    fn moving_an_active_tab_preserves_its_focused_pane_and_split() {
        let mut tabs = Tabs::new();
        let first = tabs.selected().clone();
        let focused = tabs.split(Direction::Down);
        let second = tabs.add_library();
        let third = tabs.add_library();
        let active_id = tabs.tab_id(&focused).unwrap();
        let third_id = tabs.tab_id(&third).unwrap();
        assert!(tabs.toggle_zoom());

        assert!(tabs.move_tab(active_id, third_id));
        assert_eq!(
            tabs.iter().collect::<Vec<_>>(),
            vec![&second, &third, &focused],
        );
        assert_eq!(tabs.selected(), &focused);
        assert_eq!(tabs.tab_members(&focused), vec![&first, &focused]);
        assert!(tabs.is_zoomed());
    }
}
