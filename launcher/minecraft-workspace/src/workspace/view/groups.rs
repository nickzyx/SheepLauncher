use std::{cell::Cell, collections::BTreeMap, rc::Rc};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Pixels, Point, Render, Role, Stateful,
    Window, div, prelude::*,
};

use super::{
    disabled_control,
    library_keyboard::{CardGeometry, CardRows},
    pane_units, workspace_action,
};
use crate::{
    client::Instance,
    icons::glyph,
    macos,
    workspace::{
        Workspace,
        preferences::translate,
        theme::{color, preset_color},
    },
};

#[derive(Clone)]
struct InstanceDrag {
    id: String,
    name: String,
}

impl Render for InstanceDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .border_1()
            .border_color(color("window.accent"))
            .bg(preset_color("workspace.tile", "window.surface"))
            .text_color(color("window.text"))
            .px_3()
            .py_1()
            .child(self.name.clone())
    }
}

pub(super) fn draggable_tile(tile: Stateful<Div>, instance: &Instance) -> Stateful<Div> {
    tile.on_drag(
        InstanceDrag {
            id: instance.id.clone(),
            name: instance.name.clone(),
        },
        |drag, _, _, cx| cx.new(|_| drag.clone()),
    )
}

struct LibraryGrid {
    columns: u16,
    keyboard_rows: CardRows,
}

impl LibraryGrid {
    fn new(pane_width: f32) -> Self {
        // Allow for the pane border and list padding. Count the gap only between tiles.
        let available = pane_width - 2. - 20.;
        let columns = ((available + 8.) / (116. + 8.)).floor().max(1.) as u16;
        Self {
            columns,
            keyboard_rows: CardRows::default(),
        }
    }
}

impl Workspace {
    pub(super) fn library_groups(
        &self,
        pane: u64,
        width: f32,
        ready: bool,
        cx: Option<&Context<Self>>,
    ) -> Vec<AnyElement> {
        let layout = LibraryGrid::new(width);
        if cx.is_some()
            && let Some(navigation) = self.library_keyboard.borrow_mut().get_mut(&pane)
        {
            navigation.retain_cards(&self.instances);
        }
        let mut sections: BTreeMap<&str, Vec<&Instance>> = self
            .groups
            .keys()
            .map(|name| (name.as_str(), Vec::new()))
            .collect();
        for instance in &self.instances {
            sections
                .entry(instance.group.as_deref().unwrap_or(""))
                .or_default()
                .push(instance);
        }
        if sections.keys().all(|name| name.is_empty()) {
            return sections
                .remove("")
                .map(|instances| {
                    self.instance_grid(&instances, pane, ready, cx, &layout)
                        .into_any_element()
                })
                .into_iter()
                .collect();
        }

        sections.entry("").or_default();
        let mut sections: Vec<_> = sections.into_iter().collect();
        sections.sort_by_cached_key(|(name, _)| name.to_lowercase());
        sections
            .into_iter()
            .enumerate()
            .map(|(index, section)| {
                self.library_group(index, section, pane, ready, cx, &layout)
                    .into_any_element()
            })
            .collect()
    }

    fn instance_grid(
        &self,
        instances: &[&Instance],
        pane: u64,
        ready: bool,
        cx: Option<&Context<Self>>,
        layout: &LibraryGrid,
    ) -> Div {
        div()
            .grid()
            .grid_cols(layout.columns)
            .w_full()
            .flex_none()
            .gap_2()
            .when(cx.is_some() && ready, |grid| {
                let ids: Vec<_> = instances
                    .iter()
                    .map(|instance| instance.id.clone())
                    .collect();
                let rows = layout.keyboard_rows.clone();
                grid.on_children_prepainted(move |bounds, _, _| {
                    let mut rows = rows.borrow_mut();
                    let cards: Vec<_> = ids
                        .iter()
                        .cloned()
                        .zip(bounds)
                        .map(|(id, bounds)| CardGeometry { id, bounds })
                        .collect();
                    rows.extend(
                        cards
                            .chunk_by(|left, right| left.bounds.origin.y == right.bounds.origin.y)
                            .map(<[_]>::to_vec),
                    );
                })
            })
            .children(instances.iter().map(|instance| {
                self.instance_tile(instance, pane, ready, cx, &layout.keyboard_rows)
            }))
    }

    fn library_group(
        &self,
        index: usize,
        (name, instances): (&str, Vec<&Instance>),
        pane: u64,
        ready: bool,
        cx: Option<&Context<Self>>,
        layout: &LibraryGrid,
    ) -> Stateful<Div> {
        let title = if name.is_empty() {
            translate("Ungrouped")
        } else {
            name.to_owned().into()
        };
        let collapsed = if name.is_empty() {
            self.ungrouped_collapsed
        } else {
            self.groups.get(name).copied().unwrap_or(false)
        };
        let chevron = glyph(
            if collapsed {
                "chevron-right"
            } else {
                "chevron-down"
            },
            color("window.mutedText").into(),
        )
        .size(pane_units(10.));
        let disclosure = div()
            .id("disclosure")
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(title.clone());
        let menu_anchor = Rc::new(Cell::new(Point::default()));
        let anchor = menu_anchor.clone();
        let edit = div()
            .id("group-menu")
            .flex_none()
            .px_2()
            .text_xs()
            .text_color(color("window.accentText"))
            .opacity(0.)
            .child("Edit");
        let (disclosure, edit) = if let Some(cx) = cx {
            let toggle_name = name.to_owned();
            let disclosure = disclosure
                .role(Role::Button)
                .accessibility_id(format!("pane/{pane}/group/{name}"))
                .aria_label(title.clone())
                .aria_expanded(!collapsed);
            let edit = edit
                .role(Role::Button)
                .aria_label(format!("Edit {title}"))
                .accessibility_id(format!("pane/{pane}/group-options/{index}"));
            if ready {
                let menu_name = name.to_owned();
                (
                    workspace_action(
                        disclosure
                            .cursor_pointer()
                            .focus_visible(|row| row.underline()),
                        move |this, _, cx| this.toggle_group(&toggle_name, cx),
                        cx,
                    ),
                    workspace_action(
                        edit.cursor_pointer()
                            .group_hover("group-name", |style| style.opacity(1.))
                            .focus_visible(|style| style.opacity(1.).underline()),
                        move |this, window, cx| {
                            this.group_menu(&menu_name, menu_anchor.get(), window, cx)
                        },
                        cx,
                    ),
                )
            } else {
                (disabled_control(disclosure), disabled_control(edit))
            }
        } else {
            (disclosure, edit)
        };
        let toggle_name = name.to_owned();
        let header = div()
            .flex()
            .items_center()
            .h(pane_units(32.))
            .min_w_0()
            .child(
                div()
                    .id("group-caret")
                    .flex_none()
                    .px_2()
                    .child(chevron)
                    .when_some(cx, |button, cx| {
                        let button = button
                            .accessibility_id(format!("pane/{pane}/group-caret/{index}"))
                            .role(Role::Button)
                            .aria_label(format!("Toggle {title}"))
                            .aria_expanded(!collapsed);
                        if ready {
                            workspace_action(
                                button.cursor_pointer(),
                                move |this, _, cx| this.toggle_group(&toggle_name, cx),
                                cx,
                            )
                            .tab_stop(false)
                        } else {
                            disabled_control(button)
                        }
                    }),
            )
            .child(
                div()
                    .group("group-name")
                    .flex()
                    .items_center()
                    .min_w_0()
                    .child(disclosure)
                    .child(
                        div()
                            .flex_none()
                            .on_children_prepainted(move |bounds, _, _| {
                                anchor.set(bounds[0].bottom_left());
                            })
                            .child(edit),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(color("window.mutedText"))
                    .child(instances.len().to_string()),
            );
        let drop_name = name.to_owned();
        let menu_name = name.to_owned();
        div()
            .id(format!("group-section/{name}"))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .border_1()
            .rounded_md()
            .border_color(gpui::transparent_black())
            .when_some(cx.filter(|_| ready), |section, cx| {
                section
                    .drag_over::<InstanceDrag>(|style, _, _, _| {
                        style
                            .border_color(color("window.accent"))
                            .bg(color("window.hover"))
                    })
                    .on_drop(cx.listener(move |this, drag: &InstanceDrag, _, cx| {
                        this.move_to_group(&drag.id, &drop_name, cx);
                    }))
            })
            .child(
                div()
                    .id("group-header")
                    .flex()
                    .items_center()
                    .rounded_md()
                    .when_some(cx, |row, cx| {
                        row.on_aux_click(cx.listener(
                            move |this, click: &ClickEvent, window, cx| {
                                if click.is_right_click() {
                                    cx.stop_propagation();
                                    this.group_menu(&menu_name, click.position(), window, cx);
                                }
                            },
                        ))
                    })
                    .child(header),
            )
            .when(!collapsed && !instances.is_empty(), |section| {
                section.child(self.instance_grid(&instances, pane, ready, cx, layout))
            })
    }

    fn toggle_group(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.busy || self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        if name.is_empty() {
            self.ungrouped_collapsed = !self.ungrouped_collapsed;
            cx.notify();
        } else {
            let collapsed = !self.groups.get(name).copied().unwrap_or(false);
            self.groups.insert(name.to_owned(), collapsed);
        }
        let mut collapsed: Vec<_> = self
            .groups
            .iter()
            .filter(|(_, value)| **value)
            .map(|(name, _)| name.clone())
            .collect();
        if self.ungrouped_collapsed {
            collapsed.push(String::new());
        }
        self.settings.collapsed_groups = collapsed.iter().cloned().collect();
        if let Some(preferences) = self.workspace_store()
            && let Err(error) = preferences.save_collapsed_groups(&collapsed)
        {
            self.report_error(error.to_string(), cx);
        }
        cx.notify();
    }

    pub(in crate::workspace) fn move_to_group(
        &mut self,
        id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        let Some(instance) = self.instances.iter().find(|instance| instance.id == id) else {
            return;
        };
        if instance.group.as_deref().unwrap_or("") == name {
            return;
        }
        if self.session_for(id).is_some() || instance.locked {
            self.report_error(
                "Stop and unlock this instance before changing its group.".into(),
                cx,
            );
            return;
        }
        self.assign_sheep_group(id, name, cx);
    }

    fn group_menu(
        &mut self,
        name: &str,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.palette.is_some() || self.dialog.is_some() {
            return;
        }
        let add = translate("Add Instance…");
        let rename = translate("Rename Group…");
        let remove = translate("Remove Group…");
        let mut items = vec![(add.as_ref(), true)];
        if !name.is_empty() {
            items.push((rename.as_ref(), true));
            items.push((remove.as_ref(), true));
        }
        let Some(reply) = macos::show_context_menu(window, at, &items) else {
            return;
        };
        let name = name.to_owned();
        cx.spawn(async move |workspace, cx| {
            if let Ok(index) = reply.recv().await {
                let _ = workspace.update(cx, |this, cx| {
                    if this.busy
                        || this.dialog.is_some()
                        || this.palette.is_some()
                        || (!name.is_empty() && !this.groups.contains_key(&name))
                    {
                        return;
                    }
                    match index {
                        0 => this.open_add_in_group(&name, cx),
                        1 if !name.is_empty() => this.open_rename_group(&name, cx),
                        2 if !name.is_empty() => this.open_remove_group(&name, cx),
                        _ => {}
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::LibraryGrid;

    #[test]
    fn library_columns_fit_the_pane_and_only_count_interior_gaps() {
        assert_eq!(LibraryGrid::new(80.).columns, 1);
        for count in 2..=16 {
            let width = 22. + 116. * count as f32 + 8. * (count - 1) as f32;
            assert_eq!(LibraryGrid::new(width - 0.5).columns, count - 1);
            assert_eq!(LibraryGrid::new(width).columns, count);
        }
    }
}
