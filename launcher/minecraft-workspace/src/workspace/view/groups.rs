use std::{cell::Cell, collections::BTreeMap, rc::Rc};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Pixels, Point, Render, Role, Stateful,
    Window, div, prelude::*,
};

use super::{
    IconLocation,
    creation_icon::picker_builtin_icons,
    disabled_control, icon_button,
    library_keyboard::{CardGeometry, CardRows},
    pane_units, workspace_action,
};
use crate::{
    client::Instance,
    icons::{glyph, library_icon},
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

impl Workspace {
    pub(super) fn library_groups(
        &self,
        pane: u64,
        ready: bool,
        cx: Option<&Context<Self>>,
    ) -> Vec<AnyElement> {
        let keyboard_rows = CardRows::default();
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
                    self.instance_grid(&instances, pane, ready, cx, &keyboard_rows)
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
                self.library_group(index, section, pane, ready, cx, &keyboard_rows)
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
        keyboard_rows: &CardRows,
    ) -> Div {
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .when(cx.is_some() && ready, |grid| {
                let ids: Vec<_> = instances
                    .iter()
                    .map(|instance| instance.id.clone())
                    .collect();
                let rows = keyboard_rows.clone();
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
            .children(
                instances
                    .iter()
                    .map(|instance| self.instance_tile(instance, pane, ready, cx, keyboard_rows)),
            )
    }

    fn library_group(
        &self,
        index: usize,
        (name, instances): (&str, Vec<&Instance>),
        pane: u64,
        ready: bool,
        cx: Option<&Context<Self>>,
        keyboard_rows: &CardRows,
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
        let group_icon = self.group_icons.get(name);
        let icon_label = group_icon.map(|key| {
            let label = picker_builtin_icons()
                .into_iter()
                .find_map(|(id, label)| (id == *key).then_some(label))
                .unwrap_or_else(|| key.clone());
            format!("Group icon: {label}")
        });
        let header = div()
            .id("disclosure")
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(pane_units(32.))
            .rounded_md()
            .child(
                glyph(
                    if collapsed {
                        "chevron-right"
                    } else {
                        "chevron-down"
                    },
                    color("window.mutedText").into(),
                )
                .size(pane_units(10.)),
            )
            .when_some(group_icon.zip(icon_label.as_ref()), |row, (key, label)| {
                let artwork = div()
                    .id("group-icon")
                    .when(cx.is_some(), |image| {
                        image
                            .accessibility_id(format!("pane/{pane}/group-icon/{index}"))
                            .role(Role::Image)
                            .aria_label(label.clone())
                    })
                    .size(pane_units(17.))
                    .flex_none()
                    .child(library_icon(self.launcher.as_ref(), key).size_full());
                row.child(artwork)
            })
            .when(!name.is_empty() && group_icon.is_none(), |row| {
                row.child(
                    glyph("viewfolder", color("window.mutedText").into()).size(pane_units(17.)),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(color("window.mutedText"))
                    .child(instances.len().to_string()),
            );
        let menu_anchor = Rc::new(Cell::new(Point::default()));
        let anchor = menu_anchor.clone();
        let more = glyph("more", color("window.mutedText").into()).size(pane_units(14.));
        let (header, menu) = if let Some(cx) = cx {
            let toggle_name = name.to_owned();
            let header = workspace_action(
                header
                    .role(Role::Button)
                    .accessibility_id(format!("pane/{pane}/group/{name}"))
                    .aria_label(title.clone())
                    .when_some(icon_label, |row, label| row.aria_description(label))
                    .aria_expanded(!collapsed)
                    .focus_visible(|row| row.bg(color("window.selection")))
                    .when(ready, |row| {
                        row.cursor_pointer().hover(|s| s.bg(color("window.hover")))
                    }),
                move |this, _, cx| this.toggle_group(&toggle_name, cx),
                cx,
            );
            let menu_name = name.to_owned();
            let menu = workspace_action(
                icon_button(
                    "group-menu",
                    format!("Options for {title}"),
                    more,
                    IconLocation::Pane,
                    cx,
                )
                .accessibility_id(format!("pane/{pane}/group-options/{index}"))
                .when(!ready, |button| disabled_control(button.cursor_default())),
                move |this, window, cx| this.group_menu(&menu_name, menu_anchor.get(), window, cx),
                cx,
            );
            (header, menu)
        } else {
            (
                header,
                div()
                    .id("group-menu")
                    .size(pane_units(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(more),
            )
        };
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
                    .child(header)
                    .child(
                        div()
                            .mr(pane_units(2.))
                            .on_children_prepainted(move |bounds, _, _| {
                                anchor.set(bounds[0].bottom_left());
                            })
                            .child(menu),
                    ),
            )
            .when(!collapsed && !instances.is_empty(), |section| {
                section.child(self.instance_grid(&instances, pane, ready, cx, keyboard_rows))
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
        let change_icon = translate("Change Group Icon…");
        let remove_icon = translate("Remove Group Icon");
        let mut items = vec![(add.as_ref(), true)];
        if !name.is_empty() {
            items.push((rename.as_ref(), true));
            items.push((remove.as_ref(), true));
            items.push((change_icon.as_ref(), true));
            if self
                .group_icons
                .get(name)
                .is_some_and(|key| !key.is_empty())
            {
                items.push((remove_icon.as_ref(), true));
            }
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
                        3 if !name.is_empty() => this.open_group_icon(&name, cx),
                        4 if !name.is_empty() && this.group_icons.contains_key(&name) => {
                            this.mutate_sheep(
                                "groups.icon",
                                serde_json::json!({"name": name, "icon": ""}),
                                false,
                                cx,
                            );
                        }
                        _ => {}
                    }
                });
            }
        })
        .detach();
    }
}
