use super::*;
use crate::workspace::{instance_actions::InstanceAction, preferences::translate, theme};
use InstanceAction::*;

fn library_sidebar_panel() -> Div {
    instance_panel()
        .bg(theme::workspace_panel_color(
            theme::preset_color("workspace.sidebar", "sidebar.background").alpha(1.),
        ))
        .border_color(theme::preset_color(
            "workspace.sidebarBorder",
            "sidebar.border",
        ))
}

impl Workspace {
    pub(in crate::workspace) fn sidebar_extent(width: f32) -> f32 {
        (width * 0.25)
            .round()
            .clamp(196., 240.)
            .min((width - 160.).max(0.))
    }

    fn has_game_tab(&self) -> bool {
        self.tabs
            .tab_members(self.tabs.selected())
            .iter()
            .any(|tab| matches!(tab, Tab::Game(_)))
    }

    pub(in crate::workspace) fn sidebar_width(&self) -> f32 {
        let open = if self.has_game_tab() {
            self.game_sidebar_open
        } else {
            !self.settings.instance_sidebar_hidden
        };
        if open {
            Self::sidebar_extent(self.pane_size[0])
        } else {
            0.
        }
    }

    pub(in crate::workspace) fn content_size(&self) -> [f32; 2] {
        let [width, height] = self.pane_size;
        crate::workspace::panes::layout_size([width - self.sidebar_width(), height])
    }

    pub(super) fn library_selection(&self, pane: u64) -> Option<&str> {
        self.selected_instances
            .get(&pane)
            .map(String::as_str)
            .or_else(|| self.instances.first().map(|instance| instance.id.as_str()))
    }

    pub(in crate::workspace) fn sidebar_instance(&self) -> Option<&Instance> {
        let id = match self.tabs.selected() {
            Tab::Library(pane) => self.library_selection(*pane)?,
            game => &self.pane_session(game)?.id,
        };
        self.instances.iter().find(|instance| instance.id == id)
    }

    pub(in crate::workspace) fn select_library_instance(
        &mut self,
        pane: u64,
        id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.busy
            || self.dialog.is_some()
            || self.palette.is_some()
            || !self.instances.iter().any(|instance| instance.id == id)
            || !self.tabs.select(Tab::Library(pane))
        {
            return false;
        }
        if self.library_selection(pane) != Some(id) {
            self.sidebar_scroll.set_offset(Point::default());
        }
        if let Some(navigation) = self.library_keyboard.borrow_mut().get_mut(&pane) {
            navigation.preferred_column = None;
        }
        self.selected_instances.insert(pane, id.to_owned());
        self.remember_instance(Some(id), cx);
        cx.notify();
        true
    }

    pub(in crate::workspace) fn remember_instance(
        &mut self,
        id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.settings.selected_instance.as_deref() != id {
            self.settings.selected_instance = id.map(str::to_owned);
            self.sheep.selection_dirty = true;
        }
        if self.sheep.selection_dirty {
            self.save_selection(cx);
        }
    }

    pub(in crate::workspace) fn save_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = self.workspace_store() {
            match store.save_selected_instance(self.settings.selected_instance.as_deref()) {
                Ok(()) => self.sheep.selection_dirty = false,
                Err(error) => {
                    self.report_error(format!("Couldn’t save instance selection: {error}"), cx)
                }
            }
        }
    }

    fn toggle_instance_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        if self.has_game_tab() {
            self.game_sidebar_open = !self.game_sidebar_open;
            self.publish_game_layout(false);
        } else {
            let hidden = !self.settings.instance_sidebar_hidden;
            self.settings.instance_sidebar_hidden = hidden;
            if let Some(launcher) = self.workspace_store()
                && let Err(error) = launcher.save_sidebar_hidden(hidden)
            {
                self.report_error(format!("Couldn’t save sidebar visibility: {error}"), cx);
            }
        }
        cx.notify();
    }

    pub(super) fn sidebar_toggle(&self, cx: &Context<Self>) -> Stateful<Div> {
        let open = self.sidebar_width() > 0.;
        let label = if open {
            "Hide Instance Sidebar"
        } else {
            "Show Instance Sidebar"
        };
        workspace_action(
            icon_button(
                "toggle-instance-sidebar",
                label,
                inherited_glyph("sidebar-toggle").size(px(16.)),
                IconLocation::TabBar,
                cx,
            )
            .aria_expanded(open)
            .when(open, |button| button.text_color(color("window.accent"))),
            |this, _, cx| this.toggle_instance_sidebar(cx),
            cx,
        )
    }

    pub(super) fn instance_sidebar(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let width = self.sidebar_width();
        if width == 0. {
            return None;
        }
        let panel = library_sidebar_panel()
            .mr(pane_units(INSTANCE_PANEL_INSET))
            .mt(pane_units(INSTANCE_PANEL_TOP_INSET))
            .mb(pane_units(INSTANCE_PANEL_INSET + 1.));
        let panel = self.sidebar_panel(panel, Some(cx), 1.);
        let label = self.sidebar_instance().map_or_else(
            || translate("Instance Sidebar"),
            |instance| format!("{} {}", translate("Selected instance:"), instance.name).into(),
        );
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .h_full()
                .w(px(width))
                .child(
                    div()
                        .id("instance-sidebar")
                        .accessibility_id("instance-sidebar")
                        .role(Role::Group)
                        .aria_label(label)
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(theme::dim_inactive_chrome(
                            panel,
                            window,
                            theme::preset_color("workspace.sidebar", "sidebar.background"),
                            theme::number("sidebar.borderRadius"),
                        )),
                ),
        )
    }

    pub(super) fn sidebar_preview(&self, scale: f32) -> Div {
        let panel = library_sidebar_panel().ml(pane_units(INSTANCE_PANEL_INSET + 1.));
        self.sidebar_panel(panel, None, scale)
    }

    fn sidebar_panel(&self, panel: Div, cx: Option<&Context<Self>>, scale: f32) -> Div {
        if let Some(instance) = self.sidebar_instance() {
            let contents = self
                .sidebar_contents(instance, cx)
                .id("instance-sidebar-actions")
                .size_full();
            if cx.is_some() {
                panel.child(with_scrollbar(
                    "instance-sidebar-scrollbar",
                    &self.sidebar_scroll,
                    contents
                        .overflow_y_scroll()
                        .track_scroll(&self.sidebar_scroll),
                ))
            } else {
                let scroll = ScrollHandle::new();
                scroll.set_offset(self.sidebar_scroll.offset() * scale);
                panel.child(crate::workspace::scrollbar::with_preview_scrollbar(
                    &scroll,
                    scale,
                    contents.overflow_hidden().track_scroll(&scroll),
                ))
            }
        } else {
            panel.child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .gap_2()
                    .text_center()
                    .child(
                        library_icon(None, "grass")
                            .size(pane_units(44.))
                            .opacity(0.65),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translate("No instance selected")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(
                                theme::override_color("sidebar.mutedText")
                                    .unwrap_or_else(|| color("window.mutedText")),
                            )
                            .child(translate("Select an instance to manage it here.")),
                    ),
            )
        }
    }

    fn sidebar_contents(&self, instance: &Instance, cx: Option<&Context<Self>>) -> Div {
        let id = instance.id.as_str();
        let info = instance
            .version
            .as_deref()
            .into_iter()
            .chain(instance.group.as_deref())
            .collect::<Vec<_>>()
            .join(" · ");
        let icon = self.sidebar_action(
            instance,
            ChangeIcon,
            "sidebar-change-icon",
            div()
                .size(pane_units(50.))
                .rounded(pane_units(number("sidebar.rowRadius")))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(self.instance_artwork(instance).size(pane_units(42.))),
            cx,
        );
        let mut body = instance_panel_content()
            .flex()
            .flex_col()
            .text_size(pane_units(13.))
            .gap(pane_units(1.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap_2()
                    .items_center()
                    .py_1()
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(pane_units(2.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(pane_units(15.))
                                    .line_clamp(2)
                                    .child(instance.name.clone()),
                            )
                            .when(!info.is_empty(), |column| {
                                column.child(
                                    div()
                                        .text_xs()
                                        .text_color(
                                            theme::override_color("sidebar.mutedText")
                                                .unwrap_or_else(|| color("window.mutedText")),
                                        )
                                        .truncate()
                                        .child(info),
                                )
                            })
                            .when_some(self.session_for(id), |column, session| {
                                let label = translate(
                                    if !matches!(session.restart, crate::workspace::Restart::None) {
                                        "Restarting…"
                                    } else if session.canceling_preparation {
                                        "Canceling…"
                                    } else if session.game.is_some() {
                                        "Running"
                                    } else {
                                        "Starting…"
                                    },
                                );
                                column.child(
                                    div()
                                        .id("sidebar-session-status")
                                        .when(cx.is_some(), |row| {
                                            row.accessibility_id("sidebar-session-status")
                                                .role(Role::Status)
                                                .aria_label(label.clone())
                                        })
                                        .text_xs()
                                        .text_color(color("window.accent"))
                                        .child(label),
                                )
                            })
                            .when_some(self.play_time_label(instance), |column, play_time| {
                                let label = format!("{} {play_time}", translate("Time played"));
                                column.child(
                                    div()
                                        .id("sidebar-playtime")
                                        .when(cx.is_some(), |row| {
                                            row.accessibility_id("sidebar-playtime")
                                                .role(Role::Status)
                                                .aria_label(label.clone())
                                        })
                                        .text_xs()
                                        .text_color(color("window.mutedText"))
                                        .child(label),
                                )
                            }),
                    ),
            );
        for (action, key) in [
            (Launch, "sidebar-launch"),
            (Profiler, "sidebar-profiler"),
            (LaunchOffline, "sidebar-launch-offline"),
            (Stop, "sidebar-stop"),
            (Restart, "sidebar-restart"),
            (Edit, "sidebar-overview"),
            (Content, "sidebar-content"),
            (Notes, "sidebar-notes"),
            (Memory, "sidebar-memory"),
            (Worlds, "sidebar-worlds"),
            (Screenshots, "sidebar-screenshots"),
            (Logs, "sidebar-logs"),
            (MinecraftFolder, "sidebar-minecraft-folder"),
            (InstanceFolder, "sidebar-instance-folder"),
            (ModsFolder, "sidebar-mods-folder"),
            (ConfigFolder, "sidebar-config-folder"),
            (Rename, "sidebar-rename"),
            (ChangeGroup, "sidebar-group"),
            (Copy, "sidebar-copy"),
            (Export, "sidebar-export-instance"),
            (Shortcut, "sidebar-create-shortcut"),
            (Delete, "sidebar-delete"),
        ] {
            if !self.instance_action_enabled(instance, action)
                && !(matches!(action, Stop | Restart)
                    && self.session_for(id).is_some_and(|session| {
                        session.launch_stop_pending()
                            && (action == Stop || !session.temporary_offline)
                    }))
            {
                continue;
            }
            if matches!(action, Edit | MinecraftFolder | Rename) {
                body = body.child(
                    div()
                        .mx_2()
                        .my(pane_units(3.))
                        .flex_none()
                        .h(pane_units(1.))
                        .bg(color("window.border")),
                );
            }
            let label = translate(self.instance_action_label(id, action));
            let row = div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(pane_units(27.))
                .px_2()
                .rounded(pane_units(number("sidebar.rowRadius")));
            let row = match action {
                Launch => row
                    .h(pane_units(33.))
                    .justify_center()
                    .bg(color("window.accent"))
                    .text_color(color("sidebar.launchText"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(glyph("play", color("sidebar.launchText").into()).size(pane_units(14.))),
                Stop | Restart => row.justify_center().bg(color("window.control")),
                _ => row.when_some(sidebar_icon(action), |row, icon| row.child(icon)),
            };
            let row = row.when(action == Delete, |row| {
                row.text_color(color("window.danger"))
            });
            let row = row.child(div().min_w_0().truncate().child(label));
            body = body.child(self.sidebar_action(instance, action, key, row, cx));
        }
        body
    }

    fn sidebar_action(
        &self,
        instance: &Instance,
        action: InstanceAction,
        key: &'static str,
        content: Div,
        cx: Option<&Context<Self>>,
    ) -> Stateful<Div> {
        let Some(cx) = cx else {
            return content.id(key);
        };
        let id = &instance.id;
        let enabled = self.instance_action_enabled(instance, action);
        let button = content
            .id(key)
            .accessibility_id(key)
            .role(Role::Button)
            .aria_label(translate(self.instance_action_label(id, action)));
        if !enabled {
            return disabled_control(button.opacity(theme::DISABLED_OPACITY));
        }
        let id = id.to_owned();
        let button = if action == Launch {
            theme::ButtonStyle::Primary.interactive(button)
        } else {
            button
                .hover(|b| b.bg(color("controls.rowHover")))
                .active(|b| b.bg(color("sidebar.selection")))
        };
        workspace_action(
            button.cursor_pointer().focus_visible(move |button| {
                if action == Launch {
                    return button.underline().bg(color("controls.primaryHover"));
                }
                button
                    .underline()
                    .bg(color("sidebar.selection"))
                    .text_color(if action == Delete {
                        color("window.danger")
                    } else {
                        theme::override_color("sidebar.text")
                            .unwrap_or_else(|| color("window.text"))
                    })
            }),
            move |this, window, cx| this.run_instance_action(&id, action, window, cx),
            cx,
        )
    }
}

fn sidebar_icon(action: InstanceAction) -> Option<AnyElement> {
    let key = match action {
        Edit => "instances",
        Memory => "memory",
        Notes => "notes",
        Content => "mods",
        Worlds => "worlds",
        Screenshots => "screenshots",
        Logs => "logs",
        Export => {
            return Some(
                inherited_glyph("export")
                    .size(pane_units(17.))
                    .into_any_element(),
            );
        }
        Rename => "rename",
        ChangeGroup => "change-group",
        Copy => "copy",
        Shortcut => "shortcut",
        Delete => "delete",
        MinecraftFolder | InstanceFolder | ModsFolder | ConfigFolder => {
            return Some(
                inherited_glyph("viewfolder")
                    .size(pane_units(18.))
                    .into_any_element(),
            );
        }
        _ => return None,
    };
    Some(
        crate::icons::settings_icon(key)
            .size(pane_units(20.))
            .into_any_element(),
    )
}
