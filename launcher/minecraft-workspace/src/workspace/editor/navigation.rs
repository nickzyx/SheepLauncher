use super::super::{QuickPlay, instance_actions::InstanceAction};
use super::*;
use settings::Tab;

impl Page {
    fn info(self) -> (&'static str, &'static str) {
        match self {
            Self::Overview => ("Overview", "instances"),
            Self::Version => ("Version", "version"),
            Self::Settings(tab) => (
                tab.title(),
                match tab {
                    Tab::Java => "java",
                    Tab::Minecraft => "minecraft",
                },
            ),
            Self::Downloads => ("Download content", "download"),
            Self::Notes => ("Notes", "notes"),
            Self::Logs => ("Console", "log"),
            Self::Files(section) => section.info(),
        }
    }
}

const PAGES: &[Page] = &[
    Page::MINECRAFT,
    Page::JAVA,
    Page::Overview,
    Page::Version,
    Page::Notes,
    Page::MODS,
    Page::Files(Section::ResourcePacks),
    Page::Files(Section::ShaderPacks),
    Page::Files(Section::TexturePacks),
    Page::Files(Section::DataPacks),
    Page::Files(Section::Worlds),
    Page::Files(Section::Servers),
    Page::Files(Section::Screenshots),
    Page::Logs,
    Page::Files(Section::Logs),
];

fn matching_pages(query: &str) -> impl Iterator<Item = Page> + '_ {
    PAGES.iter().copied().filter(move |page| {
        if query.is_empty() {
            return true;
        }
        let label = page.info().0;
        let keywords = match *page {
            Page::Settings(tab) => return tab.matches(query),
            Page::Version => "components versions loader fabric forge quilt neoforge jar",
            Page::MODS => "core mods nil mods modrinth download",
            Page::Overview => "instance folder group play time",
            Page::Logs => "live log output",
            _ => "",
        };
        let index = format!("{label} {} {keywords}", translate(label)).to_lowercase();
        query.split_whitespace().all(|word| index.contains(word))
    })
}

pub(super) fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(color("window.mutedText"))
        .child(text.into())
}

pub(super) fn card() -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .rounded(px(10.))
        .border_1()
        .border_color(color("controls.divider"))
        .bg(color("controls.card"))
        .overflow_hidden()
}

impl Editor {
    pub(super) fn play(&self, target: Option<QuickPlay>, cx: &mut Context<Self>) {
        if !self.available
            || (!self.running && !self.editable())
            || self.settings.saving
            || self.content.saving
            || self.applying_resource_updates()
        {
            return;
        }
        let home = self.home;
        let id = self.instance.id.clone();
        cx.defer(move |cx| {
            let _ = home.update(cx, |workspace, window, cx| {
                window.activate_window();
                workspace.launch_target(&id, target, None, window.viewport_size(), cx);
            });
        });
    }

    fn instance_artwork(&self, cx: &Context<Self>) -> gpui::Img {
        let store = self
            .home
            .read(cx)
            .ok()
            .and_then(|workspace| workspace.launcher.as_ref());
        library_icon(store, &self.instance.icon_key)
    }

    fn instance_summary(&self, cx: &Context<Self>) -> Div {
        let (status, ink) = if !self.available {
            ("Unavailable", "window.danger")
        } else if self.running {
            ("Running", "window.success")
        } else if self.instance.locked {
            ("Locked", "window.mutedText")
        } else {
            ("Stopped", "window.mutedText")
        };
        div()
            .flex_none()
            .mx_3()
            .h(px(56.))
            .border_t_1()
            .border_color(color("controls.divider"))
            .flex()
            .items_center()
            .gap_2()
            .child(self.instance_artwork(cx).size(px(28.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.instance.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().size(px(6.)).rounded_full().bg(color(ink)))
                            .child(muted(translate(status)).when(
                                self.available && self.running,
                                |label| {
                                    label
                                        .px_1()
                                        .rounded_md()
                                        .bg(color("controls.successBackground"))
                                        .text_color(color(ink))
                                },
                            ))
                            .when_some(self.instance.version.clone(), |r, version| {
                                r.child(muted(format!("· {version}")).min_w_0().truncate())
                            }),
                    ),
            )
    }

    fn active_page(&self) -> Page {
        match self.page {
            Page::Files(s) if s.is_mod() => Page::MODS,
            Page::Downloads => Page::Files(self.downloads.section()),
            page => page,
        }
    }

    pub(super) fn reveal_page(&self, cx: &Context<Self>) {
        let query = self.search.read(cx).value().trim().to_lowercase();
        if let Some(index) = matching_pages(&query).position(|p| p == self.active_page()) {
            self.navigation.scroll_to_item(index);
        }
    }

    pub(super) fn navigate_history(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.applying_resource_updates() {
            return;
        }
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(page) = from.pop() {
            to.push(self.page);
            window.focus(&self.focus, cx);
            self.show_page(page, cx);
        }
    }

    pub(super) fn sidebar(&self, cx: &Context<Self>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut rows = shell::navigation("edit-instance-navigation", &self.navigation);
        let mut pages = matching_pages(&query).peekable();
        if pages.peek().is_none() {
            rows = rows.child(div().p_2().child(translate("No matching settings")));
        }
        let applying = self.applying_resource_updates();
        for page in pages {
            let (label, icon) = page.info();
            let selected = page == self.active_page();
            let dirty = match page {
                Page::Settings(tab) => self.settings.tab_dirty(tab, cx),
                Page::Notes => self.details.dirty(cx),
                Page::Files(section) => {
                    self.content.draft_section() == Some(section) && self.content.dirty(cx)
                }
                _ => false,
            };
            let select = move |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                if editor.applying_resource_updates() {
                    return;
                }
                window.focus(&editor.focus, cx);
                editor.select(page, cx);
                if let Page::Settings(tab) = page {
                    let query = editor.search.read(cx).value().trim().to_lowercase();
                    editor.reveal_setting(tab, &query);
                }
            };
            rows = rows.child(
                shell::row(
                    SharedString::from(format!("editor-nav-{label}")),
                    translate(label),
                    icon,
                    selected,
                )
                .when(page == Page::MINECRAFT, |row| {
                    row.accessibility_id("editor-nav-Minecraft")
                })
                .when(
                    matches!(
                        page,
                        Page::Version | Page::JAVA | Page::Notes | Page::Logs | Page::Files(_)
                    ),
                    |row| {
                        let editor = cx.weak_entity();
                        row.accessibility_id(format!("editor-nav-{label}"))
                            .when(selected, |row| {
                                row.aria_label(format!(
                                    "{}, {}",
                                    translate(label),
                                    translate("selected")
                                ))
                            })
                            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                                let _ = editor.update(cx, |editor, cx| select(editor, window, cx));
                            })
                    },
                )
                .when(applying, super::super::view::disabled_control)
                .when(dirty, |r| {
                    r.child(
                        div()
                            .ml_auto()
                            .size(px(6.))
                            .rounded_full()
                            .bg(color("window.accent")),
                    )
                })
                .on_click(cx.listener(move |editor, _, window, cx| {
                    select(editor, window, cx);
                })),
            );
        }
        shell::sidebar(self.search.clone(), &self.navigation, rows).child(self.instance_summary(cx))
    }

    fn session_button(&self, action: InstanceAction, cx: &Context<Self>) -> Stateful<Div> {
        let workspace = self.home.read(cx).ok();
        let preparing = workspace
            .and_then(|workspace| workspace.session_for(&self.instance.id))
            .is_some_and(|session| session.game.is_none());
        let (key, label) = match action {
            InstanceAction::Restart if preparing => ("editor-restart", "Restart Launch"),
            InstanceAction::Restart => ("editor-restart", "Restart"),
            InstanceAction::Stop if preparing => ("editor-stop", "Cancel Launch"),
            InstanceAction::Stop => ("editor-stop", "Stop"),
            _ => unreachable!(),
        };
        let launch_id = workspace.and_then(|workspace| {
            workspace
                .session_for(&self.instance.id)
                .filter(|_| {
                    self.available && workspace.instance_action_enabled(&self.instance, action)
                })
                .map(|s| s.backend_id.clone())
        });
        let control = button(key, label, launch_id.is_some()).accessibility_id(key);
        let Some(launch_id) = launch_id else {
            return crate::workspace::view::disabled_control(control);
        };
        let home = self.home;
        let id = self.instance.id.clone();
        let activate = move |cx: &mut gpui::App| {
            let id = id.clone();
            let launch_id = launch_id.clone();
            cx.defer(move |cx| {
                let _ = home.update(cx, |workspace, window, cx| {
                    if workspace
                        .session_for(&id)
                        .is_some_and(|s| s.backend_id == launch_id)
                    {
                        workspace.request_game_stop(&id, action, window, cx);
                    }
                });
            });
        };
        let click = activate.clone();
        control
            .on_click(move |_, _, cx| click(cx))
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| activate(cx))
    }

    pub(super) fn page_bar(&self, cx: &Context<Self>) -> Div {
        let page = self.page;
        let title = if page == Page::Downloads {
            self.downloads.title()
        } else {
            page.info().0
        };
        let applying = self.applying_resource_updates();
        let launch = (self.editable() || (self.running && self.available))
            && !self.settings.saving
            && !self.content.saving
            && !applying;
        shell::header(
            translate(title),
            history_buttons(
                !applying && !self.back.is_empty(),
                !applying && !self.forward.is_empty(),
                cx,
                Self::navigate_history,
            ),
        )
        .when(
            !self.editable() && !matches!(page, Page::Logs | Page::Overview),
            |row| {
                row.child(
                    muted(translate(if !self.available {
                        "Backend disconnected"
                    } else if self.running {
                        "Stop the game to edit"
                    } else {
                        "Instance is locked"
                    }))
                    .truncate()
                    .min_w_0(),
                )
            },
        )
        .when(page == Page::MINECRAFT, |bar| {
            bar.child(self.section_menu(Tab::Minecraft, cx))
        })
        .when(
            matches!(page, Page::Version | Page::Files(_) | Page::Overview),
            |row| {
                row.child(
                    button("editor-refresh", "Refresh", self.available && !applying).on_click(
                        cx.listener(move |e, _, _, cx| {
                            if page == Page::Overview {
                                e.rediscover(cx);
                            } else {
                                e.select(page, cx);
                            }
                        }),
                    ),
                )
            },
        )
        .when(self.running, |bar| {
            bar.child(self.session_button(InstanceAction::Restart, cx))
                .child(self.session_button(InstanceAction::Stop, cx))
        })
        .child(
            button("editor-folder", "Folder", true)
                .on_click(cx.listener(|this, _, _, cx| cx.open_with_system(&this.directory))),
        )
        .child(
            primary(
                "editor-launch",
                if self.running { "Show Game" } else { "Launch" },
                launch,
            )
            .on_click(cx.listener(|this, _, _, cx| this.play(None, cx))),
        )
    }

    pub(super) fn overview(&self, cx: &Context<Self>) -> Div {
        let instance = &self.instance;
        let memory = instance
            .max_mib
            .map(|max| match instance.min_mib {
                Some(min) if min != max => format!("{min}–{max} MiB"),
                _ => format!("{max} MiB"),
            })
            .unwrap_or_else(|| "Launcher default".into());
        let rows = [
            (
                "Minecraft",
                instance
                    .version
                    .clone()
                    .unwrap_or_else(|| "Choose version".into()),
                Some(Page::Version),
            ),
            ("Java memory", memory, Some(Page::JAVA)),
            (
                "Group",
                instance.group.clone().unwrap_or_else(|| "Ungrouped".into()),
                None,
            ),
            (
                "Time played",
                if instance.show_time {
                    instance.play_time_label.clone()
                } else {
                    "Hidden".into()
                },
                None,
            ),
            (
                "Last played",
                last_launch_label(instance.last_launch).unwrap_or_else(|| "Never".into()),
                None,
            ),
        ];
        let mut summary = card();
        for (index, (label, v, page)) in rows.into_iter().enumerate() {
            let row = div()
                .id(("overview-row", index))
                .when(label == "Time played", |row| {
                    row.accessibility_id("overview-playtime")
                        .role(Role::Status)
                        .aria_label(format!("{} {v}", translate(label)))
                })
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .h(px(43.))
                .when(index > 0, |r| {
                    r.border_t_1().border_color(color("controls.divider"))
                })
                .child(translate(label))
                .child(
                    div()
                        .ml_auto()
                        .min_w_0()
                        .truncate()
                        .text_color(color("window.mutedText"))
                        .child(v),
                )
                .when_some(page, |r, p| {
                    r.cursor_pointer()
                        .hover(|s| s.bg(color("controls.rowHover")))
                        .child(
                            glyph("chevron-right", color("window.mutedText").into()).size(px(14.)),
                        )
                        .on_click(cx.listener(move |e, _, _, cx| e.select(p, cx)))
                });
            summary = summary.child(row);
        }
        div().flex_1().min_h_0().child(
            div()
                .id("overview-scroll")
                .size_full()
                .overflow_y_scroll()
                .px_5()
                .py_3()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_4()
                        .child(self.instance_artwork(cx).size(px(60.)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(instance.name.clone()),
                                )
                                .child(muted(instance.game_root.display().to_string()).truncate()),
                        )
                        .child(button("game-folder", "Game Folder", true).on_click(
                            cx.listener(|e, _, _, cx| cx.open_with_system(&e.instance.game_root)),
                        )),
                )
                .child(summary)
                .child(div().flex_none().flex().gap_2().children(
                    [Page::MODS, Page::Files(Section::Worlds), Page::Logs].map(|page| {
                        let (name, icon) = page.info();
                        card()
                            .id(SharedString::from(format!("shortcut-{name}")))
                            .flex_1()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .p_4()
                            .cursor_pointer()
                            .hover(|s| s.bg(color("controls.rowHover")))
                            .child(glyph(icon, color("window.accent").into()).size(px(17.)))
                            .child(translate(name))
                            .child(
                                glyph("chevron-right", color("window.mutedText").into())
                                    .ml_auto()
                                    .size(px(13.)),
                            )
                            .on_click(cx.listener(move |e, _, _, cx| e.select(page, cx)))
                    }),
                )),
        )
    }
}
