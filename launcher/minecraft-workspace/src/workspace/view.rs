mod account_manager;
mod add;
mod backdrop;
mod copy;
mod creation_icon;
mod group_icon;
mod groups;
mod instance_icons;
mod instance_sidebar;
mod launch_account;
mod library_keyboard;
pub(super) use library_keyboard::LibraryKeyboard;
mod resource_target;
mod shortcut;
mod tab_motion;
mod tab_preview;
mod tab_stack;
use tab_stack::TabLabel;
mod tooltip;
pub(super) use tab_preview::DraggedTabPill;
pub(super) use tooltip::Tooltip;
use tooltip::{control_tooltip, instance_tooltip};

use std::{cell::Cell, rc::Rc};

use crate::workspace::theme::{self, color, number};
use gpui::{
    AccessibleAction, AnimationExt, AnyElement, App, ClickEvent, Context, Div, ElementId,
    FontWeight, ImageSource, IntoElement, KeyDownEvent, MouseButton, PathBuilder, Pixels, Point,
    Render, Role, ScrollHandle, SharedString, SpringAnimation, SpringConfig, Stateful,
    UniformListScrollHandle, Window, WindowBackgroundAppearance, canvas, div, img, point,
    prelude::*, px, rgba,
};

use crate::{
    client::Instance,
    icons::{
        glyph, icon, inherited_glyph, instance_icon_choices, library_icon, library_icon_source,
    },
    keybindings::TabCommand,
    macos::{self, GameShortcut},
};

use super::{
    CloseTab, Dialog, FocusTabBar, GroupChoice, NewTab, OpenCommandPalette, RenameFolder,
    TAB_BAR_HEIGHT, Tab, Workspace, scrollbar::with_scrollbar, version_list,
};

pub(super) struct LibraryBackground {
    asset: &'static str,
    opacity: f32,
    scaling: String,
}

impl LibraryBackground {
    pub(super) fn load(config: &str) -> Self {
        let value = |key| crate::client::setting(config, key);
        Self {
            asset: match value("BackgroundCat").as_deref() {
                Some("teawie") => "backgrounds/teawie",
                Some("rory-flat") => "backgrounds/rory-flat",
                Some("rory") => "backgrounds/rory",
                _ => "backgrounds/kitteh",
            },
            opacity: value("CatOpacity")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(100)
                .min(100) as f32
                / 100.,
            scaling: value("CatFit").unwrap_or_default(),
        }
    }

    fn draw(&self) -> impl IntoElement {
        let fit = match self.scaling.as_str() {
            "fill" => gpui::ObjectFit::Cover,
            "strech" => gpui::ObjectFit::Fill,
            _ => gpui::ObjectFit::Contain,
        };
        img(self.asset)
            .absolute()
            .inset_0()
            .size_full()
            .object_fit(fit)
            .opacity(self.opacity)
    }
}

const TAB_SPRING: SpringConfig = SpringConfig::new(520., 44., 1.);
const TAB_WIDTH: f32 = 184.;
const TAB_PADDING: Pixels = px(8.);
pub(super) const INSTANCE_PANEL_INSET: f32 = 7.;
pub(super) const INSTANCE_PANEL_TOP_INSET: f32 =
    INSTANCE_PANEL_INSET + 1. - (TAB_BAR_HEIGHT - tab_motion::PILL_HEIGHT) / 2.;
const WINDOW_CONTROLS_GROUP: &str = "fullscreen-window-controls";

fn pane_units(pixels: f32) -> gpui::Rems {
    gpui::rems(pixels / 16.)
}

pub(super) fn instance_panel() -> Div {
    theme::sidebar_panel()
        .flex_1()
        .min_w_0()
        .rounded(pane_units(number("sidebar.borderRadius")))
        .border(pane_units(1.))
        .bg(color("sidebar.background").alpha(1.))
        .text_color(theme::override_color("sidebar.text").unwrap_or_else(|| color("window.text")))
}

fn instance_panel_content() -> Div {
    div().p_2().pr(pane_units(12.))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tab_drag.is_some() && !cx.has_active_drag() {
            self.end_tab_drag(cx);
        }
        if self.tab_drag.is_some() || window.last_input_was_keyboard() {
            self.hovered_tab = None;
        }
        theme::sync_appearance(window.appearance());
        macos::sync_development_icon(theme::light_mode());
        self.tab_icons.scale = window.scale_factor();
        if std::mem::take(&mut self.focus_dialog) || window.focused(cx).is_none() {
            let focus = self
                .palette_focus(cx)
                .or_else(|| {
                    self.dialog
                        .as_ref()
                        .and_then(|dialog| dialog.input_focus(cx))
                })
                .unwrap_or_else(|| self.focus.clone());
            window.focus(&focus, cx);
        }
        let hide_native_titlebar = window.is_fullscreen();
        if hide_native_titlebar != self.native_titlebar_hidden {
            window.set_native_titlebar_visibility(!hide_native_titlebar);
            self.native_titlebar_hidden = hide_native_titlebar;
        }
        let fullscreen = self.fullscreen_chrome.filter(|_| hide_native_titlebar);
        let fullscreen_inset = fullscreen.map_or(0., |(_, inset)| inset);
        self.update_pane_size(window, fullscreen_inset);
        self.selected_instances
            .retain(|pane, _| self.tabs.tab_id(&Tab::Library(*pane)).is_some());
        let tooltip = self.render_tooltip(window, cx);
        let backdrops = self.game_backdrops();
        let show_game_backdrop = !backdrops.is_empty();
        let mut background = theme::launcher_background();
        if show_game_backdrop && background == WindowBackgroundAppearance::Opaque {
            background = WindowBackgroundAppearance::Transparent;
        }
        if self
            .window_background
            .replace(background)
            .unwrap_or_default()
            != background
        {
            window.set_background_appearance(background);
        }
        let was_showing_games = !self.presented_backdrops.is_empty();
        self.presented_backdrops = backdrops;
        let openings = self.game_openings();
        let game_only = self.game_only.is_some();
        if background == WindowBackgroundAppearance::Blurred
            && (was_showing_games || show_game_backdrop)
        {
            macos::mask_game_blur(
                &openings,
                TAB_BAR_HEIGHT + fullscreen_inset,
                if game_only {
                    0.
                } else {
                    super::panes::GAME_RADIUS
                },
            );
        }
        if show_game_backdrop {
            if self.tab_overlay_open() {
                self.prepare_tab_overlay(window, cx);
            } else if !self.game_overlay_open() {
                window.request_animation_frame();
            }
        }
        div()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .pt(px(fullscreen_inset))
            .when(fullscreen_inset > 0., |root| {
                root.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top_0()
                        .h(px(fullscreen_inset))
                        .bg(theme::launcher_color()),
                )
            })
            .when_some(theme::font_family(), |root, font| root.font_family(font))
            .text_color(color("window.text"))
            .text_size(px(14.0))
            .when(self.dialog.is_none(), |root| {
                root.key_context("Workspace")
                    .on_action(cx.listener(
                        |this, action: &crate::keybindings::PaneAction, window, cx| {
                            this.handle_pane_action(*action, window, cx);
                        },
                    ))
                    .on_action(cx.listener(
                        |this, action: &crate::keybindings::GroupAction, window, cx| {
                            this.start_group_command(*action, window, cx);
                        },
                    ))
                    .on_action(cx.listener(
                        |this, action: &crate::keybindings::InstanceAction, window, cx| {
                            this.start_instance_command(*action, window, cx);
                        },
                    ))
            })
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.handle_shortcut(GameShortcut::Palette, window, cx);
            }))
            .on_action(cx.listener(|this, _: &super::RenameTab, window, cx| {
                this.handle_shortcut(GameShortcut::RenameTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.handle_shortcut(GameShortcut::NewTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.handle_shortcut(GameShortcut::CloseTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &super::NextTab, window, cx| {
                this.handle_shortcut(GameShortcut::NextTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &super::PreviousTab, window, cx| {
                this.handle_shortcut(GameShortcut::PreviousTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusTabBar, window, cx| {
                if this.dialog.is_none() {
                    this.run_command(TabCommand::FocusTabBar, window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.tab_drag.is_some() {
                    cx.stop_active_drag(window);
                    this.end_tab_drag(cx);
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.key == "escape" && this.finish_creation_icon(false, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if this.palette.is_some() {
                    this.command_palette_key(event, window, cx);
                    return;
                }
                if this.dialog.is_none() || this.busy {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => this.close_dialog(cx),
                    "enter"
                        if matches!(
                            this.dialog,
                            Some(
                                Dialog::StopGame { .. }
                                    | Dialog::Remove {
                                        permanent_token: Some(_),
                                        ..
                                    }
                            )
                        ) => {}
                    "enter" if this.pack_search_enter(window, cx) => {}
                    "enter" => this.submit_dialog(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_drop(cx.listener(|this, drag: &TabDrag, window, cx| {
                this.drop_tab(drag.id, window, cx);
            }))
            .when(game_only, |root| {
                root.child(self.game_only_bar(fullscreen.is_some_and(|(reveal, _)| reveal), cx))
            })
            .when(!game_only, |root| {
                root.child(self.tab_bar(fullscreen.is_some_and(|(reveal, _)| reveal), cx))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .relative()
                    .map(|row| {
                        if game_only {
                            row
                        } else if openings.is_empty() {
                            row.bg(theme::launcher_color())
                        } else {
                            row.child(backdrop::chrome(openings))
                        }
                    })
                    .when(!game_only, |row| {
                        row.child(self.workspace_panes(cx))
                            .children(self.instance_sidebar(cx))
                    }),
            )
            .when(self.tab_drag.is_none(), |root| {
                root.when_some(self.tab_preview.as_ref(), |root, (_, preview)| {
                    root.child(div().absolute().inset_0().child(preview.clone()))
                })
            })
            .children(
                self.dialog
                    .as_ref()
                    .filter(|_| !self.has_palette_form())
                    .map(|dialog| self.dialog(dialog, cx)),
            )
            .children(self.command_palette(window, cx))
            .children(tooltip)
    }
}

#[derive(Clone, Copy)]
enum FullscreenControl {
    Close,
    Minimize,
    ExitFullscreen,
}

impl FullscreenControl {
    fn run(self, window: &mut Window) {
        match self {
            Self::Close => window.remove_window(),
            Self::Minimize => macos::minimize_fullscreen_window(),
            Self::ExitFullscreen => window.toggle_fullscreen(),
        }
    }

    fn button(self) -> Stateful<Div> {
        let (id, label, fill) = match self {
            Self::Close => ("fullscreen-close", "Close Window", 0xff5f57),
            Self::Minimize => ("fullscreen-minimize", "Minimize Window", 0xfebc2e),
            Self::ExitFullscreen => ("fullscreen-exit", "Exit Full Screen", 0x28c840),
        };
        div()
            .id(id)
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(label)
            .focusable()
            .tab_stop(true)
            .flex()
            .items_center()
            .justify_center()
            .size(px(14.0))
            .rounded_full()
            .bg(gpui::rgb(fill))
            .active(|style| style.opacity(0.8))
            .focus_visible(|style| style.border_1().border_color(color("window.text")))
            .child(
                div()
                    .id("glyph")
                    .size(px(8.0))
                    .opacity(0.0)
                    .group_hover(WINDOW_CONTROLS_GROUP, |style| style.opacity(1.0))
                    .child(self.glyph()),
            )
            .on_click(move |_, window, _| self.run(window))
            .on_a11y_action(AccessibleAction::Click, move |_, window, _| {
                self.run(window)
            })
    }

    fn glyph(self) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let at = |x, y| bounds.origin + point(px(x), px(y));
                let mut path = PathBuilder::stroke(px(1.0));
                match self {
                    Self::Close => {
                        path.move_to(at(1.5, 1.5));
                        path.line_to(at(6.5, 6.5));
                        path.move_to(at(6.5, 1.5));
                        path.line_to(at(1.5, 6.5));
                    }
                    Self::Minimize => {
                        path.move_to(at(1.0, 4.0));
                        path.line_to(at(7.0, 4.0));
                    }
                    Self::ExitFullscreen => {
                        path.move_to(at(1.0, 1.0));
                        path.line_to(at(3.0, 3.0));
                        path.move_to(at(1.0, 3.0));
                        path.line_to(at(3.0, 3.0));
                        path.line_to(at(3.0, 1.0));
                        path.move_to(at(7.0, 7.0));
                        path.line_to(at(5.0, 5.0));
                        path.move_to(at(5.0, 7.0));
                        path.line_to(at(5.0, 5.0));
                        path.line_to(at(7.0, 5.0));
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgba(0x00000099));
                }
            },
        )
        .size_full()
    }
}

fn fullscreen_window_controls() -> impl IntoElement {
    div()
        .id(WINDOW_CONTROLS_GROUP)
        .group(WINDOW_CONTROLS_GROUP)
        .absolute()
        .top(px(15.0))
        .left(px(13.0))
        .flex()
        .gap(px(9.0))
        .children(
            [
                FullscreenControl::Close,
                FullscreenControl::Minimize,
                FullscreenControl::ExitFullscreen,
            ]
            .map(FullscreenControl::button),
        )
}

impl Workspace {
    fn game_only_bar(&self, show_window_controls: bool, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("game-only-presentation")
            .accessibility_id("game-only-presentation")
            .role(Role::Group)
            .aria_label(super::preferences::translate("Game-only view"))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .h(px(TAB_BAR_HEIGHT))
            .pl(px(88.))
            .pr_3()
            .bg(theme::launcher_color())
            .when(show_window_controls, |bar| {
                bar.child(fullscreen_window_controls())
            })
            .child(
                control("game-only-show-launcher", "Show Launcher", true)
                    .on_workspace_action(cx, Workspace::focus_tab_bar),
            )
    }

    fn tab_bar(&self, show_window_controls: bool, cx: &Context<Self>) -> impl IntoElement {
        let can_cycle = self.tabs.iter().nth(1).is_some();
        let action = |id, label: &'static str, icon, shortcut| {
            let button = icon_button(
                id,
                label,
                inherited_glyph(icon).size(px(14.)),
                IconLocation::TabBar,
                cx,
            );
            if !can_cycle && matches!(shortcut, GameShortcut::PreviousTab | GameShortcut::NextTab) {
                return button.cursor_default().opacity(0.45);
            }
            workspace_action(
                button,
                move |this, window, cx| this.handle_shortcut(shortcut, window, cx),
                cx,
            )
        };
        let new_tab_slot =
            div()
                .size(TAB_BUTTON_SIZE)
                .flex_none()
                .ml_1()
                .when(self.tab_drag.is_none(), |slot| {
                    slot.child(action(
                        "new-tab",
                        "New Tab",
                        "new-tab",
                        GameShortcut::NewTab,
                    ))
                });
        div()
            .relative()
            .flex()
            .items_center()
            .flex_none()
            .h(px(TAB_BAR_HEIGHT))
            .gap_2()
            .pl(px(88.0))
            .pr_3()
            .bg(theme::launcher_color())
            .when(show_window_controls, |bar| {
                bar.child(fullscreen_window_controls())
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .child(action(
                        "previous-tab",
                        "Previous Tab",
                        "chevron-left",
                        GameShortcut::PreviousTab,
                    ))
                    .child(action(
                        "next-tab",
                        "Next Tab",
                        "chevron-right",
                        GameShortcut::NextTab,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .child(
                        div()
                            .id("workspace-tabs")
                            .role(Role::TabList)
                            .track_focus(&self.tab_bar_focus)
                            .focus_visible(|style| style.border_color(color("window.accent")))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.modifiers.modified() || this.tab_drag.is_some() {
                                    return;
                                }
                                match event.keystroke.key.as_str() {
                                    "left" => this.previous_tab(cx),
                                    "right" => this.next_tab(cx),
                                    "escape" => {
                                        window.focus(&this.focus, cx);
                                        if this.selected_session().is_some() {
                                            this.publish_selection();
                                        }
                                    }
                                    _ => return,
                                }
                                cx.stop_propagation();
                            }))
                            .flex()
                            .min_w_0()
                            .h_full()
                            .items_center()
                            .gap_1()
                            .overflow_x_scroll()
                            .track_scroll(&self.tab_scroll_handle)
                            .on_drag_move(cx.listener(
                                |this, event: &gpui::DragMoveEvent<TabDrag>, window, cx| {
                                    this.track_tab_drag(event.event.position, window, cx);
                                },
                            ))
                            .children(
                                self.tabs
                                    .iter()
                                    .enumerate()
                                    .map(|(index, entry)| self.tab_item(index, entry, cx)),
                            ),
                    )
                    .child(new_tab_slot)
                    .child(div().flex_1().min_w(px(16.0)).h_full().on_mouse_down(
                        MouseButton::Left,
                        |_, window, _| {
                            macos::prepare_window_drag();
                            window.start_window_move()
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .child(action(
                        "open-command-palette",
                        "Open Command Palette",
                        "command-palette",
                        GameShortcut::Palette,
                    ))
                    .child(self.account_manager_button(cx))
                    .child(self.sidebar_toggle(cx)),
            )
    }

    fn tab_item(&self, index: usize, entry: &Tab, cx: &Context<Self>) -> Stateful<Div> {
        let id = self.tabs.tab_id(entry).expect("tab in strip");
        let slot = div()
            .id(("tab-slot", id))
            .w(px(TAB_WIDTH))
            .min_w(px(96.))
            .h(px(tab_motion::PILL_HEIGHT))
            .flex_initial();
        let drag_source = self.tab_drag.filter(|drag| drag.source == id);
        if drag_source.is_some_and(|drag| !drag.outside) {
            return slot;
        }
        let label = self.tab_label(entry);
        let active = self.tabs.selected() == entry;
        let strip = self.tab_scroll_handle.clone();
        let drag_owner = cx.weak_entity();
        let tab = tab_pill(active)
            .id(("workspace-tab", id))
            .group("launcher-tab")
            .role(Role::Tab)
            .aria_label(label.title.clone())
            .aria_selected(active)
            .w_full()
            .cursor_pointer()
            .when(!active && self.tab_drag.is_none(), |tab| {
                tab.when(self.hovered_tab == Some(id), |tab| {
                    tab.text_color(color("tabs.activeText")).when_some(
                        theme::override_color("tabs.hoverBackground"),
                        |tab, hover| tab.bg(hover),
                    )
                })
                .on_mouse_move(
                    cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                        if event.pressed_button.is_none() && this.hovered_tab != Some(id) {
                            this.hovered_tab = Some(id);
                            cx.notify();
                        }
                    }),
                )
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !hovered && this.hovered_tab == Some(id) {
                        this.hovered_tab = None;
                        cx.notify();
                    }
                }))
            })
            .focus_visible(|tab| {
                tab.underline().text_color(if active {
                    color("window.accent")
                } else {
                    color("tabs.inactiveText")
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                    this.tab_press = Some((id, event.position));
                }),
            )
            .on_drag(
                TabDrag {
                    id,
                    label: label.clone(),
                },
                move |drag, cursor_offset, window, cx| {
                    let width = strip
                        .bounds_for_item(index)
                        .map_or(px(TAB_WIDTH), |bounds| bounds.size.width);
                    let grab = drag_owner
                        .update(cx, |this, _| {
                            this.tab_press
                                .take()
                                .filter(|(tab, _)| *tab == id)
                                .map_or(cursor_offset, |(_, press)| {
                                    cursor_offset + (press - window.mouse_position())
                                })
                        })
                        .unwrap_or(cursor_offset);
                    let preview = tab_preview::TabPreview::new(drag_owner.clone(), id);
                    let pill = cx.new(|cx| {
                        DraggedTabPill::new(
                            drag.label.clone(),
                            width,
                            cursor_offset,
                            grab,
                            strip.clone(),
                            preview,
                            cx,
                        )
                    });
                    let _ = drag_owner.update(cx, |this, cx| {
                        this.begin_tab_drag(id, grab, width, window, cx);
                        this.tab_preview = Some((id, pill.clone()));
                    });
                    pill
                },
            )
            .child(label);
        let tab = if self.tab_drag.is_some() {
            tab.child(div().size(PANE_BUTTON_SIZE).flex_none())
        } else {
            tab.child(workspace_action(
                icon_button(
                    "close-tab",
                    "Close Tab",
                    inherited_glyph("close-tab").size(px(14.)),
                    IconLocation::CloseTab,
                    cx,
                )
                .opacity(0.)
                .group_hover("launcher-tab", |button| button.opacity(1.)),
                move |this, window, cx| {
                    cx.stop_propagation();
                    this.request_close_tab(id, window, cx);
                },
                cx,
            ))
        };
        let entry = entry.clone();
        let tab = workspace_action(
            tab,
            move |this, _, cx| this.select_tab(entry.clone(), cx),
            cx,
        );
        let target = self.tab_visual_index(index);
        let pitch = self.tab_pitch();
        let tab = div().size_full().child(tab).with_spring(
            ("tab-slide", id),
            SpringAnimation::new(TAB_SPRING).to(target as f32),
            move |tab, position| tab.relative().left(pitch * (position - index as f32)),
        );
        let landing = self.tab_landing.filter(|(landed, _)| *landed == id);
        let tab = if let Some((_, offset)) = landing {
            div()
                .size_full()
                .with_spring(
                    ("tab-landing", id),
                    SpringAnimation::new(TAB_SPRING).to(0.).from(1.),
                    move |pill, remaining| {
                        if remaining == 0. {
                            pill.child(tab)
                        } else {
                            pill.relative()
                                .left(offset.x * remaining)
                                .top(offset.y * remaining)
                                .child(gpui::deferred(tab))
                        }
                    },
                )
                .into_any_element()
        } else {
            tab.into_any_element()
        };
        slot.when(
            self.tab_preview
                .as_ref()
                .is_some_and(|(source, _)| *source == id),
            |slot| slot.opacity(0.23),
        )
        .child(tab)
    }

    fn instance_artwork(&self, instance: &Instance) -> gpui::Img {
        match self
            .session_for(&instance.id)
            .and_then(|s| s.player_face.clone())
        {
            Some(face) => img(face).rounded(px(3.)),
            None => library_icon(self.launcher.as_ref(), &instance.icon_key),
        }
    }

    pub(super) fn pane_icon(&self, pane: &Tab, size: Pixels) -> Div {
        match pane {
            Tab::Library(_) => inherited_glyph("manage").size(size),
            Tab::Game(path) => {
                let artwork = self
                    .instances
                    .iter()
                    .find(|i| &i.path == path)
                    .map(|instance| self.instance_artwork(instance))
                    .unwrap_or_else(|| library_icon(self.launcher.as_ref(), "grass"));
                div()
                    .size(size)
                    .flex_none()
                    .child(artwork.size_full().rounded(px(3.)))
            }
        }
    }

    fn automatic_tab_artwork(&self, instance: &Instance, scale: f32) -> ImageSource {
        if let Some(face) = self
            .session_for(&instance.id)
            .and_then(|s| s.player_face.clone())
        {
            return ImageSource::Render(face);
        }
        self.tab_icons
            .automatic(instance)
            .map(|card| card.image(theme::light_mode(), scale))
            .unwrap_or_else(|| library_icon_source(self.launcher.as_ref(), &instance.icon_key))
    }

    fn tab_artwork(&self, pane: &Tab) -> ImageSource {
        let icons = &self.tab_icons;
        let card = match pane {
            Tab::Library(_) => {
                &icons.cards[if theme::light_mode() {
                    "noir"
                } else {
                    "launcher"
                }]
            }
            Tab::Game(path) => {
                let Some(instance) = self.instances.iter().find(|i| &i.path == path) else {
                    return icons.cards["grass"].image(theme::light_mode(), icons.scale);
                };
                let Some(card) = self
                    .settings
                    .tab_icons
                    .get(&instance.id)
                    .and_then(|id| icons.cards.get(id))
                else {
                    return self.automatic_tab_artwork(instance, icons.scale);
                };
                card
            }
        };
        card.image(theme::light_mode(), icons.scale)
    }

    fn tab_label(&self, pane: &Tab) -> TabLabel {
        let behind = self
            .tabs
            .tab_members(pane)
            .into_iter()
            .filter(|member| *member != pane)
            .take(2)
            .map(|member| self.tab_artwork(member))
            .collect();
        TabLabel {
            title: self.display_tab_title(pane).into(),
            pane: pane.clone(),
            front: self.tab_artwork(pane),
            behind,
        }
    }

    pub(super) fn session_body(&self, tab: &Tab, cx: Option<&Context<Self>>) -> AnyElement {
        let Some(session) = self.pane_session(tab) else {
            return div().into_any_element();
        };
        div()
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .text_center()
            .text_color(color("window.mutedText"))
            .child(if session.game.is_none() {
                format!("Starting {}…", session.name)
            } else {
                format!("Waiting for {}’s game window…", session.name)
            })
            .when_some(session.progress.as_ref(), |pane, progress| {
                pane.child(progress.clone())
            })
            .when_some(
                session
                    .game
                    .is_none()
                    .then_some(&session.backend_id)
                    .zip(cx),
                |pane, (id, cx)| {
                    let element_id = format!("cancel-launch/{id}");
                    let id = id.clone();
                    let members = self.tabs.tab_members(tab);
                    let pane_index = (members.len() > 1)
                        .then(|| members.iter().position(|member| *member == tab))
                        .flatten();
                    let button = control("cancel-launch", "Cancel Launch", true)
                        .on_click(cx.listener(move |workspace, _, _, _| {
                            workspace.cancel_sheep_launch(&id);
                        }))
                        .id(element_id)
                        .when_some(pane_index, |button, index| {
                            button.accessibility_id(format!("cancel-launch/pane/{index}"))
                        });
                    pane.child(button)
                },
            )
            .children(self.notice.as_ref().map(|notice| {
                div()
                    .text_color(color("window.warning"))
                    .child(notice.clone())
            }))
            .into_any_element()
    }

    fn with_library_background(&self, content: Div) -> Div {
        if let Some(background) = &self.library_background {
            div()
                .relative()
                .size_full()
                .overflow_hidden()
                .child(background.draw())
                .child(content)
        } else {
            content
        }
    }

    pub(super) fn library(&self, pane: u64, cx: &Context<Self>) -> Div {
        let scroll = self
            .library_scrolls
            .borrow_mut()
            .entry(pane)
            .or_default()
            .clone();
        self.with_library_background(
            super::scrollbar::with_scrollbar(
                "library-scrollbar",
                &scroll,
                self.library_contents(pane, Some(cx))
                    .overflow_y_scroll()
                    .track_scroll(&scroll),
            )
            .size_full(),
        )
    }

    pub(super) fn library_preview(&self, pane: u64, scale: f32) -> Div {
        let scroll = ScrollHandle::new();
        if let Some(source) = self.library_scrolls.borrow().get(&pane) {
            scroll.set_offset(source.offset() * scale);
        }
        self.with_library_background(
            super::scrollbar::with_preview_scrollbar(
                &scroll,
                scale,
                self.library_contents(pane, None)
                    .overflow_hidden()
                    .track_scroll(&scroll),
            )
            .size_full(),
        )
    }

    fn library_contents(&self, pane: u64, cx: Option<&Context<Self>>) -> Stateful<Div> {
        let ready = self.sheep_backend().is_some() && !self.busy;
        let [width, height] = self.content_size();
        let compact = self
            .tabs
            .layout(width, height)
            .rect(&Tab::Library(pane))
            .is_some_and(|rect| rect.width * width < 300.);
        let action = |id, label, style| button_with_hover(id, label, ready, style, cx.is_some());
        let new_group = action("new-group", "New Group…", Style::Control);
        let import = action(
            "import-modrinth-pack",
            "Import Modrinth Pack…",
            Style::Control,
        );
        let add = action("add-instance", "Add Instance…", Style::Primary);
        let settings = button_with_hover(
            "settings",
            "Settings…",
            self.workspace_store().is_some(),
            Style::Control,
            cx.is_some(),
        );
        let actions = if let Some(cx) = cx {
            [
                new_group.on_workspace_action(cx, |this, _, cx| {
                    if this.sheep_backend().is_some()
                        && !this.busy
                        && this.dialog.is_none()
                        && this.palette.is_none()
                    {
                        this.open_create_group(cx);
                    }
                }),
                import.on_click(cx.listener(|this, _, _, cx| {
                    this.choose_sheep_pack(cx);
                })),
                add.on_workspace_action(cx, |this, _, cx| {
                    if this.dialog.is_none() && this.palette.is_none() {
                        this.open_add(cx);
                    }
                }),
                settings.on_click(cx.listener(|this, _, _, cx| this.open_preferences(cx))),
            ]
        } else {
            [
                new_group.element,
                import.visual(),
                add.visual(),
                settings.visual(),
            ]
        };
        instance_panel_content()
            .id("instance-picker")
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .flex_none()
                    .gap_2()
                    .py_1()
                    .child(section_title("Installed instances"))
                    .when_some(
                        cx.filter(|_| {
                            self.sheep.can_undo_trash && self.tabs.selected() == &Tab::Library(pane)
                        }),
                        |row, cx| {
                            let undo = control("undo-instance-trash", "Undo Move to Trash", ready);
                            row.child(undo.on_workspace_action(cx, |this, _, cx| {
                                if this.sheep.can_undo_trash
                                    && this.dialog.is_none()
                                    && this.palette.is_none()
                                {
                                    this.mutate_sheep(
                                        "instances.undoTrash",
                                        serde_json::json!({}),
                                        false,
                                        cx,
                                    );
                                }
                            }))
                        },
                    )
                    .child(
                        div()
                            .ml_auto()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .when(compact, |actions| actions.w_full().flex_col())
                            .gap_2()
                            .children(actions),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(color("window.mutedText"))
                    .child(self.account_label()),
            )
            .when_some(self.global_play_time.as_ref(), |library, duration| {
                let label = format!("Total play time · {duration}");
                library.child(
                    div()
                        .id("library-total-playtime")
                        .when(
                            cx.is_some() && self.tabs.selected() == &Tab::Library(pane),
                            |status| {
                                status
                                    .accessibility_id("library-total-playtime")
                                    .role(Role::Status)
                                    .aria_label(label.clone())
                            },
                        )
                        .text_xs()
                        .text_color(color("window.mutedText"))
                        .child(label),
                )
            })
            .when_some(self.launcher_error.as_ref(), |list, error| {
                list.child(
                    error_box(error)
                        .id("launcher-error")
                        .when(cx.is_some(), |region| {
                            region
                                .accessibility_id("launcher-error")
                                .role(Role::Alert)
                                .aria_label(error.clone())
                                .a11y_synthetic_children(|tree| {
                                    tree.parent_node().set_live(accesskit::Live::Assertive);
                                })
                        }),
                )
            })
            .when_some(self.notice.as_ref(), |list, notice| {
                list.child(
                    div()
                        .id("library-status")
                        .text_sm()
                        .text_color(color("window.warning"))
                        .when(
                            cx.is_some() && self.tabs.selected() == &Tab::Library(pane),
                            |status| {
                                status
                                    .accessibility_id("library-status")
                                    .role(Role::Status)
                                    .aria_label(notice.clone())
                            },
                        )
                        .child(notice.clone()),
                )
            })
            .when(
                self.launcher_error.is_some() && self.sheep_backend().is_none(),
                |list| {
                    let retry = button_with_hover(
                        "refresh-library",
                        "Retry",
                        !self.busy,
                        Style::Control,
                        cx.is_some(),
                    );
                    list.child(match cx {
                        Some(cx) => {
                            retry.on_click(cx.listener(|this, _, _, cx| this.open_library(cx)))
                        }
                        None => retry.visual(),
                    })
                },
            )
            .when(
                self.launcher_error.is_none()
                    && self.instances.is_empty()
                    && self.groups.is_empty(),
                |list| {
                    list.child(div().text_sm().text_color(color("window.mutedText")).child(
                        if self.sheep_backend().is_some() {
                            "Use Add Instance to choose Minecraft, a mod loader, or a modpack."
                        } else {
                            "Connecting to the Sheep backend…"
                        },
                    ))
                },
            )
            .children(self.library_groups(pane, ready, cx))
    }

    fn instance_tile(
        &self,
        instance: &Instance,
        pane: u64,
        ready: bool,
        cx: Option<&Context<Self>>,
        keyboard_rows: &library_keyboard::CardRows,
    ) -> Stateful<Div> {
        let id = instance.id.clone();
        let tile_id = if self.tabs.has_split() {
            format!("pane/{pane}/instance/{id}")
        } else {
            format!("instance/{id}")
        };
        let name = SharedString::from(instance.name.clone());
        let status = self.session_for(&id).map(|session| {
            if session.game.is_some() {
                "Running"
            } else {
                "Starting…"
            }
        });
        let anchor = Rc::new(Cell::new(Point::default()));
        let keyboard_anchor = anchor.clone();
        let selected = self.library_selection(pane) == Some(id.as_str());
        let tile = div()
            .when(cx.is_some(), |tile| {
                tile.on_children_prepainted(move |bounds, _, _| {
                    keyboard_anchor.set(bounds[0].bottom_left());
                })
            })
            .id(tile_id.clone())
            .w(pane_units(116.))
            .h(pane_units(124.))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .px_2()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.surface"))
            .when(selected, |tile| {
                tile.bg(color("window.selection"))
                    .border_color(color("window.accent"))
            })
            .text_center()
            .child(
                self.instance_artwork(instance)
                    .size(pane_units(48.))
                    .flex_none(),
            )
            .child(div().w_full().text_sm().line_clamp(2).child(name.clone()))
            .when_some(status, |tile, status| {
                tile.child(
                    div()
                        .text_xs()
                        .text_color(color("window.accentText"))
                        .child(status),
                )
            });
        let Some(cx) = cx else {
            return tile.when(!ready, |tile| tile.opacity(0.52));
        };
        let details = instance
            .version
            .iter()
            .chain(instance.group.iter())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let tile = tile
            .role(Role::Button)
            .accessibility_id(tile_id)
            .aria_selected(selected)
            .aria_label(name.clone())
            .when_some(status, |tile, status| tile.aria_description(status))
            .when(!self.game_overlay_open(), |tile| {
                tile.tooltip(instance_tooltip(name.clone(), details, id.clone(), cx))
            });
        if !ready {
            return disabled_control(tile.opacity(0.52));
        }
        let menu_id = id.clone();
        let keyboard_id = id.clone();
        let keyboard_anchor = anchor.clone();
        let a11y_id = id.clone();
        let workspace = cx.weak_entity();
        let focus = self.library_card_focus(pane, &id, cx);
        let keyboard_rows = keyboard_rows.clone();
        groups::draggable_tile(tile, instance)
            .track_focus(&focus)
            .tab_stop(true)
            .aria_keyshortcuts("ArrowLeft ArrowRight ArrowUp ArrowDown Home End Shift+F10")
            .cursor_pointer()
            .when(!selected, |tile| {
                tile.hover(|tile| tile.bg(color("window.hover")))
            })
            .active(|tile| tile.bg(color("window.selection")))
            .focus_visible(|tile| tile.border_color(color("window.accent")))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if matches!(
                    event,
                    ClickEvent::Mouse(mouse)
                        if mouse.down.modifiers.control || mouse.up.modifiers.control
                ) {
                    this.show_instance_menu(pane, &id, event.position(), window, cx);
                } else if event.click_count() == 2 && this.edit_instance_on_double_click {
                    if this.select_library_instance(pane, &id, cx) {
                        this.run_instance_action(
                            &id,
                            super::instance_actions::InstanceAction::Edit,
                            window,
                            cx,
                        );
                    }
                } else if event.is_keyboard() || event.click_count() == 2 {
                    this.activate_instance(pane, &id, window, cx);
                } else {
                    this.select_library_instance(pane, &id, cx);
                }
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.is_right_click() {
                    this.show_instance_menu(pane, &menu_id, event.position(), window, cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if !key.modifiers.modified()
                    && matches!(
                        key.key.as_str(),
                        "left" | "right" | "up" | "down" | "home" | "end"
                    )
                    && this.dialog.is_none()
                    && this.palette.is_none()
                    && !this.busy
                {
                    this.move_library_selection(
                        pane,
                        &keyboard_id,
                        &key.key,
                        &keyboard_rows,
                        window,
                        cx,
                    );
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if !event.is_held
                    && key.key == "f10"
                    && key.modifiers.shift
                    && !key.modifiers.control
                    && !key.modifiers.alt
                    && !key.modifiers.platform
                {
                    this.show_instance_menu(pane, &keyboard_id, keyboard_anchor.get(), window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_a11y_action(AccessibleAction::Click, {
                let workspace = workspace.clone();
                let id = a11y_id.clone();
                move |_, _, cx| {
                    let _ = workspace
                        .update(cx, |this, cx| this.select_library_instance(pane, &id, cx));
                }
            })
            .on_a11y_action(AccessibleAction::ShowContextMenu, move |_, window, cx| {
                let _ = workspace.update(cx, |this, cx| {
                    this.show_instance_menu(pane, &a11y_id, anchor.get(), window, cx);
                });
            })
    }

    fn activate_instance(&mut self, pane: u64, id: &str, window: &Window, cx: &mut Context<Self>) {
        if self.select_library_instance(pane, id, cx) {
            self.launch_target(id, None, Some(pane), window.viewport_size(), cx);
        }
    }

    fn show_sheep_instance_menu(
        &self,
        id: String,
        window: &Window,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
        actions: &[super::instance_actions::InstanceAction],
    ) {
        let Some(instance) = self.instances.iter().find(|instance| instance.id == id) else {
            return;
        };
        let actions: Vec<_> = actions
            .iter()
            .copied()
            .filter(|action| self.instance_action_enabled(instance, *action))
            .collect();
        let items: Vec<_> = actions
            .iter()
            .map(|action| (self.instance_action_label(&id, *action), true))
            .collect();
        let Some(selection) = macos::show_context_menu(window, at, &items) else {
            return;
        };
        cx.spawn_in(window, async move |workspace, cx| {
            if let Ok(item) = selection.recv().await
                && let Some(action) = actions.get(item)
            {
                let _ = cx.update(|window, app| {
                    workspace.update(app, |workspace, cx| {
                        workspace.run_instance_action(&id, *action, window, cx)
                    })
                });
            }
        })
        .detach();
    }

    fn show_instance_menu(
        &mut self,
        pane: u64,
        id: &str,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        let id = id.to_owned();
        if !self.select_library_instance(pane, &id, cx) {
            return;
        }
        use super::instance_actions::InstanceAction::*;
        self.show_sheep_instance_menu(
            id,
            window,
            at,
            cx,
            &[
                Launch,
                Stop,
                Edit,
                Content,
                Notes,
                Logs,
                Memory,
                ChangeIcon,
                Rename,
                ChangeGroup,
                Copy,
                Shortcut,
                InstanceFolder,
                MinecraftFolder,
                ModsFolder,
                ConfigFolder,
                Worlds,
                Screenshots,
                Delete,
            ],
        );
    }

    fn tab_icon_strip(
        &self,
        instance: &Instance,
        enabled: bool,
        scroll: &ScrollHandle,
        cx: &Context<Self>,
    ) -> Div {
        let icons = &self.tab_icons;
        let selected = self
            .settings
            .tab_icons
            .get(&instance.id)
            .filter(|id| icons.cards.contains_key(*id));
        let choices = std::iter::once((None, "Automatic", None)).chain(
            icons
                .cards
                .iter()
                .map(|(id, card)| (Some(id), card.name(), Some(card))),
        );
        let count = icons.cards.len() + 1;
        let tiles = choices.enumerate().map(|(index, (key, label, card))| {
            let current = selected == key;
            if current && scroll.bounds().size.width == px(0.) {
                scroll.scroll_to_item(index);
            }
            let scale = icons.scale * 2.;
            let source = card
                .map(|card| card.image(theme::light_mode(), scale))
                .unwrap_or_else(|| self.automatic_tab_artwork(instance, scale));
            let button = div()
                .id(("tab-icon", index))
                .role(Role::Button)
                .aria_label(if current {
                    format!("Tab icon {label}, selected")
                } else {
                    format!("Tab icon {label}")
                })
                .aria_selected(current)
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .w(px(88.))
                .py_2()
                .rounded(px(10.))
                .border_2()
                .border_color(if current {
                    color("controls.link")
                } else {
                    gpui::transparent_black().into()
                })
                .child(tab_stack::card(source, 2.))
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_center()
                        .text_size(px(11.))
                        .child(label.to_owned()),
                );
            let instance_id = instance.id.clone();
            let key = key.cloned();
            let button = general_click(button, enabled, cx, move |this, _, cx| {
                let mut choices = this.settings.tab_icons.clone();
                if let Some(key) = &key {
                    choices.insert(instance_id.clone(), key.clone());
                } else {
                    choices.remove(&instance_id);
                }
                let Some(store) = &this.launcher else { return };
                if let Err(err) = store.save_tab_icons(&choices) {
                    this.report_error(err.to_string(), cx);
                    return;
                }
                this.settings.tab_icons = choices;
                this.dialog_error = None;
                cx.notify();
            });
            icon_navigation(button, scroll, index, count, enabled)
        });
        general_group()
            .child(
                div()
                    .id("tab-icon-strip")
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .flex()
                    .gap_1()
                    .p_2()
                    .children(tiles),
            )
            .child(general_icon_scroll("tab", scroll, cx))
    }

    fn instance_icon_strip(
        &self,
        instance: &Instance,
        enabled: bool,
        scroll: &ScrollHandle,
        cx: &Context<Self>,
    ) -> Div {
        let id = instance.id.clone();
        self.icon_strip(
            &instance.icon_key,
            enabled,
            scroll,
            cx,
            move |this, icon, cx| {
                if !this.busy && this.session_for(&id).is_none() {
                    this.mutate_sheep(
                        "instances.icon",
                        serde_json::json!({"instanceId": id, "icon": icon}),
                        false,
                        cx,
                    );
                }
            },
        )
    }

    fn icon_strip(
        &self,
        current_icon: &str,
        enabled: bool,
        scroll: &ScrollHandle,
        cx: &Context<Self>,
        activate: impl Fn(&mut Self, &str, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        let choices = instance_icon_choices();
        let count = choices.len();
        if scroll.bounds().size.width == px(0.0)
            && let Some(index) = choices.iter().position(|(key, _)| key == current_icon)
        {
            scroll.scroll_to_item(index);
        }
        let tiles = choices
            .into_iter()
            .enumerate()
            .map(|(index, (icon_key, label))| {
                let selected = current_icon == icon_key;
                let active = enabled && !selected;
                let activate = activate.clone();
                let gradient_start = [0x23364a, 0x263348, 0x24453f, 0x34334e, 0x4a3149][index % 5];
                let tile = div()
                    .id(format!("general-icon/{icon_key}"))
                    .when(matches!(self.dialog, Some(Dialog::Icon(_))), |tile| {
                        tile.accessibility_id(format!("instance-icon-built-in/{icon_key}"))
                    })
                    .role(Role::Button)
                    .aria_label(if selected {
                        format!("{label}, selected")
                    } else {
                        label.clone()
                    })
                    .aria_selected(selected)
                    .w(px(100.0))
                    .rounded(px(14.0))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .items_center()
                    .child(
                        div()
                            .h(px(60.0))
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(14.0))
                            .border_2()
                            .border_color(color(if selected {
                                "controls.link"
                            } else {
                                "controls.divider"
                            }))
                            .bg(gpui::linear_gradient(
                                130.0,
                                gpui::linear_color_stop(gpui::rgb(gradient_start), 0.0),
                                gpui::linear_color_stop(color("controls.iconTile"), 1.0),
                            ))
                            .child(library_icon(self.launcher.as_ref(), &icon_key).size(px(35.0))),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(if selected {
                                color("window.text")
                            } else {
                                color("controls.subdued")
                            })
                            .child(label),
                    );
                let tile = general_click(tile, enabled, cx, move |this, _, cx| {
                    if active {
                        activate(this, &icon_key, cx);
                    }
                });
                icon_navigation(tile, scroll, index, count, enabled)
            });
        general_group()
            .child(
                div()
                    .id("general-instance-icon-strip")
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .flex()
                    .items_start()
                    .gap(px(8.0))
                    .px_3()
                    .pt_3()
                    .pb_2()
                    .children(tiles),
            )
            .child(general_icon_scroll("instance", scroll, cx))
    }

    pub(in crate::workspace) fn deletion_failure_notice(name: &str) -> Stateful<Div> {
        let message = format!(
            "The system Trash could not accept “{name}”. Permanently deleting the instance and its worlds, mods, and settings cannot be undone."
        );
        div()
            .id("delete-fallback-status")
            .accessibility_id("delete-fallback-status")
            .role(Role::Alert)
            .aria_label(message.clone())
            .a11y_synthetic_children(|tree| tree.parent_node().set_live(accesskit::Live::Assertive))
            .child(message)
    }

    pub(super) fn dialog(&self, dialog: &Dialog, cx: &Context<Self>) -> AnyElement {
        let ready = !self.busy;
        let creation_dialog = matches!(dialog, Dialog::Add { .. });
        let shortcut_dialog = matches!(dialog, Dialog::Shortcut(_));
        let resource_target_dialog = matches!(dialog, Dialog::ResourceTarget(_));
        let destructive_dialog = matches!(dialog, Dialog::Remove { .. } | Dialog::StopGame { .. });
        let fallback_dialog = matches!(
            dialog,
            Dialog::Remove {
                permanent_token: Some(_),
                ..
            }
        );
        let account_dialog = matches!(dialog, Dialog::LaunchAccount(_));
        let icon_dialog = matches!(dialog, Dialog::Icon(_));
        let group_icon_dialog = matches!(dialog, Dialog::GroupIcon(_));
        let use_accessible_actions = creation_dialog
            || shortcut_dialog
            || destructive_dialog
            || account_dialog
            || icon_dialog
            || group_icon_dialog
            || resource_target_dialog;
        let (title, body, confirm): (&str, AnyElement, Option<(&str, bool, bool)>) = match dialog {
            Dialog::RenameTab { .. } => unreachable!("tab names are edited inside the palette"),
            Dialog::Add { creation, version, .. } => (
                "New Instance", self.creation_body(cx).into_any_element(),
                Some(("Create Instance", ready && creation.ready(version.as_deref(),cx), false)),
            ),
            Dialog::GroupIcon(picker) => (
                "Change Group Icon",
                self.group_icon_body(picker, cx).into_any_element(),
                Some(("Use Icon", ready && picker.selected.is_some(), false)),
            ),
            Dialog::Icon(picker) => (
                "Change Icon",
                form()
                    .child(section_title("Instance icon"))
                    .child(self.instance_icon_strip(&picker.instance, ready && !picker.instance.locked && self.session_for(&picker.instance.id).is_none(), &picker.scroll, cx))
                    .child(self.custom_instance_icons(picker, cx))
                    .child(section_title("Tab icon"))
                    .child(self.tab_icon_strip(&picker.instance, ready, &picker.tab_scroll, cx))
                    .into_any_element(),
                None,
            ),
            Dialog::Edit { instance, minimum, maximum, override_memory } => {
                (
                    "Java Memory",
                    form()
                        .child(section_title(instance.name.clone()))
                        .child(
                            toggle("override-memory", "Override Java memory", *override_memory, ready)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(Dialog::Edit { override_memory, .. }) = &mut this.dialog {
                                        *override_memory = !*override_memory;
                                        cx.notify();
                                    }
                                })),
                        )
                        .when(*override_memory, |form| form.child(
                            div().flex().gap_3()
                                .child(field("Minimum (MiB)", minimum.clone()))
                                .child(field("Maximum (MiB)", maximum.clone())),
                        ))
                        .into_any_element(),
                    Some(("Save Memory", ready, false)),
                )
            }
            Dialog::Copy(copy) => (
                "Copy Instance",
                form()
                    .child(field("Name", copy.name.clone()))
                    .child(self.copy_body(copy, cx))
                    .into_any_element(),
                Some(("Copy Instance", ready && copy.ready(cx), false)),
            ),
            Dialog::Shortcut(shortcut) => (
                "Create Shortcut",
                form()
                    .when(shortcut.created.is_none(), |body| {
                        body.child(field("Shortcut name", shortcut.name.clone()))
                    })
                    .child(self.shortcut_body(shortcut, cx))
                    .into_any_element(),
                shortcut.created.is_none().then(|| ("Create Shortcut", ready && shortcut.ready(cx), false)),
            ),
            Dialog::LaunchAccount(account) => (
                "Choose Minecraft Account",
                self.launch_account_body(account, cx).into_any_element(),
                Some(("Launch", ready && account.ready(self), false)),
            ),
            Dialog::ResourceTarget(target) => (
                "Import Resource",
                self.resource_target_body(target, cx).into_any_element(),
                (!target.installed && !matches!(target.result, Some(Err(_))))
                    .then(|| ("Import", ready && target.chosen(cx).is_some(), false)),
            ),
            Dialog::Rename { value, rename_folder, .. } => (
                "Rename Instance",
                form()
                    .child(field("Name", value.clone()))
                    .when_some(match rename_folder {
                        RenameFolder::Ask(checked) => Some(*checked),
                        _ => None,
                    }, |form, checked| form.child(
                        toggle("rename-instance-folder", "Rename the instance folder too", checked, ready)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(Dialog::Rename { rename_folder: RenameFolder::Ask(checked), .. }) = &mut this.dialog {
                                    *checked = !*checked;
                                    this.dialog_error = None;
                                    cx.notify();
                                }
                            })),
                    ))
                    .into_any_element(),
                Some(("Rename", ready, false)),
            ),
            Dialog::StopGame { name, .. } => (
                "Force Stop Minecraft?",
                form()
                    .child(format!("Force stopping “{name}” can corrupt world data and lose unsaved progress. Only do this if Minecraft is unresponsive."))
                    .into_any_element(),
                Some(("Force Stop", ready, true)),
            ),
            Dialog::Remove { name, permanent_token: Some(_), .. } => (
                "Permanently Delete Instance",
                Self::deletion_failure_notice(name).into_any_element(),
                Some(("Permanently Delete", ready, true)),
            ),
            Dialog::Remove { name, .. } => (
                "Remove Instance",
                form()
                    .child(format!("Move “{name}” and its worlds, mods, and settings to the system Trash?"))
                    .into_any_element(),
                Some(("Move to Trash", ready, true)),
            ),
            Dialog::CreateGroup { name } => (
                "Create Group",
                form().child(field("Group name", name.clone())).into_any_element(),
                Some(("Create Group", ready, false)),
            ),
            Dialog::RenameGroup { name, .. } => (
                "Rename Group",
                form().child(field("Group name", name.clone())).into_any_element(),
                Some(("Rename Group", ready, false)),
            ),
            Dialog::ChangeGroup { choice, name, .. } => (
                "Change Group",
                form()
                    .child(
                        div()
                            .id("group-choices")
                            .max_h(px(168.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .border_1()
                            .border_color(color("window.border"))
                            .rounded(px(5.0))
                            .child(group_choice(
                                "ungrouped-choice", super::preferences::translate("Ungrouped"),
                                GroupChoice::Ungrouped, choice, ready, cx,
                            ))
                            .children(self.groups.keys().map(|group| {
                                group_choice(
                                    format!("group-choice/{group}"), group.clone().into(),
                                    GroupChoice::Existing(group.clone()), choice, ready, cx,
                                )
                            })),
                    )
                    .child(group_choice(
                        "new-group-choice", super::preferences::translate("New Group…"),
                        GroupChoice::New, choice, ready, cx,
                    ))
                    .when(*choice == GroupChoice::New, |form| {
                        form.child(field("Group name", name.clone()))
                    })
                    .into_any_element(),
                Some((match choice {
                    GroupChoice::Ungrouped => "Ungroup Instance",
                    GroupChoice::Existing(_) => "Move Instance",
                    GroupChoice::New => "Create Group and Move",
                }, ready, false)),
            ),
            Dialog::RemoveGroup { name } => (
                "Remove Group",
                form()
                    .child(format!("Remove the group “{name}”?"))
                    .child(super::preferences::translate("Instances in this group will move to Ungrouped and keep their worlds, mods, and settings."))
                    .into_any_element(),
                Some(("Remove Group", ready, true)),
            ),
        };

        let (body_error, footer_error) = if creation_dialog
            || shortcut_dialog
            || account_dialog
            || icon_dialog
            || group_icon_dialog
            || fallback_dialog
            || resource_target_dialog
        {
            (
                None,
                self.dialog_error.as_deref().or_else(|| match dialog {
                    Dialog::LaunchAccount(account) => account.issue(self),
                    _ => None,
                }),
            )
        } else {
            (self.dialog_error.as_deref(), None)
        };
        let (close_id, submit_id) = match dialog {
            Dialog::Shortcut(_) => ("shortcut-close", "shortcut-submit"),
            Dialog::ResourceTarget(_) => ("resource-target-cancel", "resource-target-submit"),
            Dialog::Icon(_) => ("instance-icon-done", "confirm-dialog"),
            Dialog::GroupIcon(_) => ("group-icon-cancel", "group-icon-use"),
            Dialog::LaunchAccount(_) => ("launch-account-cancel", "launch-account-submit"),
            Dialog::StopGame { .. } => ("stop-game-cancel", "stop-game-confirm"),
            Dialog::Remove {
                permanent_token: Some(_),
                ..
            } => ("delete-fallback-cancel", "delete-fallback-confirm"),
            Dialog::Remove { .. } => ("delete-instance-cancel", "delete-instance-confirm"),
            _ => ("close-dialog", "confirm-dialog"),
        };
        let accessible_dialog = match dialog {
            Dialog::Add { .. } => Some(("creation-dialog", title.to_owned())),
            Dialog::Shortcut(_) => Some(("shortcut-dialog", title.to_owned())),
            Dialog::ResourceTarget(_) => Some(("resource-target-dialog", title.to_owned())),
            Dialog::Icon(_) => Some(("instance-icon-dialog", title.to_owned())),
            Dialog::GroupIcon(picker) => {
                Some(("group-icon-dialog", format!("{title}: {}", picker.name)))
            }
            Dialog::LaunchAccount(account) => Some((
                "launch-account-dialog",
                format!("{title}: {}", account.instance_name),
            )),
            Dialog::StopGame { name, .. } => Some((
                "stop-game-dialog",
                format!(
                    "Force Stop Minecraft? {name}. Unsaved progress and world data may be lost."
                ),
            )),
            Dialog::Remove {
                name,
                permanent_token,
                ..
            } => Some((
                if permanent_token.is_some() {
                    "delete-fallback-dialog"
                } else {
                    "delete-instance-dialog"
                },
                format!("{title}: {name}"),
            )),
            _ => None,
        };
        let body = div()
            .id("dialog-body")
            .flex_1()
            .min_h_0()
            .px_4()
            .py_3()
            .overflow_y_scroll()
            .child(body)
            .when_some(body_error, |body, error| body.child(error_box(error)));
        let body = if let Dialog::Add { creation, .. } = dialog {
            with_scrollbar(
                "creation-dialog-scrollbar",
                &creation.body_scroll,
                body.track_scroll(&creation.body_scroll),
            )
            .into_any_element()
        } else {
            body.into_any_element()
        };

        div()
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(color("window.modalBackdrop"))
            .occlude()
            .child(
                div()
                    .id("workspace-dialog-card")
                    .when_some(accessible_dialog, |card, (id, label)| {
                        card.accessibility_id(id)
                            .role(Role::Dialog)
                            .aria_label(label)
                            .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
                    })
                    .when_some(
                        match dialog {
                            Dialog::LaunchAccount(account) => Some(&account.focus),
                            Dialog::Icon(picker) => Some(&picker.focus),
                            Dialog::GroupIcon(picker) => Some(&picker.focus),
                            _ => None,
                        },
                        |card, focus| card.track_focus(focus),
                    )
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .max_h_full()
                    .w_full()
                    .map(|card| match dialog {
                        Dialog::Add { creation, .. } => {
                            let height = match creation.source {
                                "custom" if creation.loader.is_some() => 774.,
                                "curseforge" => 350.,
                                _ => 610.,
                            };
                            card.h(px(height + if creation.editing_group { 64. } else { 0. }))
                        }
                        _ => card,
                    })
                    .max_w(px(if matches!(dialog, Dialog::Add { .. }) {
                        780.
                    } else {
                        480.
                    }))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(color("window.border"))
                    .bg(color("window.surface"))
                    .when(theme::shadows(), |dialog| dialog.shadow_lg())
                    .child(
                        div()
                            .flex_none()
                            .px_4()
                            .py_3()
                            .border_b_1()
                            .border_color(color("window.border"))
                            .child(section_title(title)),
                    )
                    .child(body)
                    .when_some(footer_error, |card, error| {
                        let id = if fallback_dialog {
                            "delete-fallback-error"
                        } else if creation_dialog {
                            "creation-error"
                        } else if group_icon_dialog {
                            "group-icon-error"
                        } else if icon_dialog {
                            "instance-icon-error"
                        } else if account_dialog {
                            "launch-account-error"
                        } else if resource_target_dialog {
                            "resource-target-error"
                        } else {
                            "shortcut-error"
                        };
                        card.child(
                            error_box(error)
                                .id(id)
                                .accessibility_id(id)
                                .role(Role::Alert)
                                .aria_label(error.to_owned())
                                .a11y_synthetic_children(|tree| {
                                    tree.parent_node().set_live(accesskit::Live::Assertive);
                                }),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .px_4()
                            .py_3()
                            .border_t_1()
                            .border_color(color("window.border"))
                            .when(!ready, |footer| {
                                footer.child(
                                    div()
                                        .mr_auto()
                                        .text_color(color("window.mutedText"))
                                        .id("dialog-working-status")
                                        .when(group_icon_dialog, |status| {
                                            status
                                                .accessibility_id("group-icon-status")
                                                .role(Role::Status)
                                                .aria_label(super::preferences::translate(
                                                    "Working…",
                                                ))
                                        })
                                        .when(fallback_dialog, |status| {
                                            status
                                                .accessibility_id("delete-fallback-working")
                                                .role(Role::Status)
                                                .aria_label(super::preferences::translate(
                                                    "Working…",
                                                ))
                                        })
                                        .when(resource_target_dialog, |status| {
                                            status
                                                .accessibility_id("resource-target-progress")
                                                .role(Role::Status)
                                                .aria_label("Importing resource…")
                                        })
                                        .child(super::preferences::translate("Working…")),
                                )
                            })
                            .child({
                                let label = if confirm.is_some() { "Cancel" } else { "Done" };
                                let close = control(close_id, label, ready);
                                if use_accessible_actions {
                                    close.on_workspace_action(cx, |this, _, cx| {
                                        this.close_dialog(cx)
                                    })
                                } else {
                                    close.on_click(
                                        cx.listener(|this, _, _, cx| this.close_dialog(cx)),
                                    )
                                }
                            })
                            .when_some(confirm, |footer, (label, enabled, danger)| {
                                let submit = button(
                                    submit_id,
                                    label,
                                    enabled,
                                    if danger {
                                        Style::Danger
                                    } else {
                                        Style::Primary
                                    },
                                );
                                footer.child(if fallback_dialog && enabled {
                                    permanent_delete_action(submit.element, cx)
                                } else if use_accessible_actions {
                                    submit.on_workspace_action(cx, |this, _, cx| {
                                        this.submit_dialog(cx)
                                    })
                                } else {
                                    submit.on_click(
                                        cx.listener(|this, _, _, cx| this.submit_dialog(cx)),
                                    )
                                })
                            }),
                    ),
            )
            .into_any_element()
    }

    fn add_version_control(
        &self,
        filtered: Vec<usize>,
        loading: bool,
        scroll: &UniformListScrollHandle,
        cx: &Context<Self>,
    ) -> Div {
        let count = filtered.len();
        let can_refresh = !self.busy && !loading;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(section_title(super::preferences::translate(
                        "Minecraft version",
                    )))
                    .child(
                        control(
                            "refresh-minecraft-versions",
                            if loading { "Refreshing…" } else { "Refresh" },
                            can_refresh,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_instance_versions(true, cx);
                        })),
                    ),
            )
            .when(count == 0, |section| {
                section.child(
                    div()
                        .p_3()
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(color("window.border"))
                        .text_color(color("window.mutedText"))
                        .child(super::preferences::translate(if loading {
                            "Loading Minecraft versions…"
                        } else {
                            "No versions match the selected filters."
                        })),
                )
            })
            .when(count > 0, |section| {
                section.child(version_list::table(
                    count,
                    px(164.0),
                    Some(scroll),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let Some(Dialog::Add {
                            versions, version, ..
                        }) = this.dialog.as_ref()
                        else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|index| versions.get(*filtered.get(index)?))
                            .map(|release| {
                                version_list::row(
                                    release,
                                    version.as_ref() == Some(&release.version),
                                    !this.busy,
                                    cx,
                                    |this, _, cx, selected| {
                                        if let Some(Dialog::Add { version, .. }) = &mut this.dialog
                                        {
                                            *version = Some(selected.to_owned());
                                            this.update_creation_name(cx);
                                            this.dialog_error = None;
                                            cx.notify();
                                        }
                                    },
                                )
                            })
                            .collect()
                    }),
                ))
            })
            .children(self.creation_catalog_feedback("creation-version-catalog-feedback"))
    }

    fn add_group_control(
        &self,
        group: Option<&str>,
        ready: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let label: SharedString = match group {
            None => super::preferences::translate("Automatic"),
            Some("") => super::preferences::translate("Ungrouped"),
            Some(name) => name.to_owned().into(),
        };
        let button = div()
            .id("add-instance-group")
            .role(Role::Button)
            .aria_label(super::preferences::translate("Group"))
            .aria_description(label.clone())
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .min_h(px(30.0))
            .px_2()
            .border_1()
            .border_color(color("window.border"))
            .rounded(px(5.0))
            .bg(color("window.control"))
            .child(div().min_w_0().truncate().child(label))
            .child(glyph("chevron-down", color("window.mutedText").into()).size(px(12.)));
        if !ready {
            return button.opacity(0.52);
        }
        let workspace = cx.weak_entity();
        button
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .hover(|row| row.bg(color("window.hover")))
            .focus_visible(|row| row.border_color(color("window.accent")))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.show_add_group_menu(event.position(), window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    this.show_add_group_menu(window.mouse_position(), window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                let _ = workspace.update(app, |this, cx| {
                    this.show_add_group_menu(window.mouse_position(), window, cx);
                });
            })
    }

    fn show_add_group_menu(&self, at: Point<Pixels>, window: &Window, cx: &Context<Self>) {
        let Some(Dialog::Add {
            name, from_group, ..
        }) = &self.dialog
        else {
            return;
        };
        if self.busy {
            return;
        }
        let mut choices = Vec::new();
        if !from_group {
            choices.push((None, super::preferences::translate("Automatic")));
        }
        choices.push((
            Some(String::new()),
            super::preferences::translate("Ungrouped"),
        ));
        choices.extend(
            self.groups
                .keys()
                .map(|name| (Some(name.clone()), name.clone().into())),
        );
        let new_group_index = choices.len();
        choices.push((None, "New Group…".into()));
        let items: Vec<_> = choices
            .iter()
            .map(|(_, label)| (label.as_ref(), true))
            .collect();
        let Some(selection) = macos::show_context_menu(window, at, &items) else {
            return;
        };
        let name = name.clone();
        cx.spawn(async move |workspace, cx| {
            if let Ok(index) = selection.recv().await
                && let Some((selected, _)) = choices.get(index)
            {
                let _ = workspace.update(cx, |this, cx| {
                    if !this.busy
                        && let Some(Dialog::Add {
                            name: current_name,
                            creation,
                            group,
                            ..
                        }) = &mut this.dialog
                        && *current_name == name
                    {
                        creation.editing_group = index == new_group_index;
                        if !creation.editing_group {
                            *group = selected.clone();
                        }
                        this.dialog_error = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

struct TabDrag {
    id: u64,
    label: TabLabel,
}

fn tab_pill(active: bool) -> Div {
    div()
        .h(px(tab_motion::PILL_HEIGHT))
        .flex()
        .items_center()
        .gap_1()
        .pl(TAB_PADDING)
        .pr((TAB_BUTTON_SIZE - PANE_BUTTON_SIZE) / 2.)
        .rounded(px(number("tabs.borderRadius")))
        .border_1()
        .border_color(gpui::transparent_black())
        .when(active, |pill| {
            pill.bg(color("tabs.activeBackground"))
                .border_color(color("tabs.activeBorder"))
        })
        .text_color(color(if active {
            "tabs.activeText"
        } else {
            "tabs.inactiveText"
        }))
        .text_size(px(number("typography.tabSize")))
}

const TAB_BUTTON_SIZE: Pixels = px(tab_motion::PILL_HEIGHT);
pub(super) const PANE_BUTTON_SIZE: Pixels = px(24.);

#[derive(Clone, Copy)]
pub(super) enum IconLocation {
    TabBar,
    CloseTab,
    Pane,
}

pub(super) fn icon_button(
    id: &'static str,
    label: impl Into<SharedString>,
    glyph: impl IntoElement,
    location: IconLocation,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let label = label.into();
    let bounds = Rc::new(Cell::new(gpui::Bounds::default()));
    let anchor = bounds.clone();
    div()
        .on_children_prepainted(move |children, _, _| anchor.set(children[0]))
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex_none()
        .size(match location {
            IconLocation::TabBar => TAB_BUTTON_SIZE,
            IconLocation::CloseTab | IconLocation::Pane => PANE_BUTTON_SIZE,
        })
        .rounded_full()
        .text_color(color("window.mutedText"))
        .hover(|style| {
            style
                .bg(color("tabs.hoverBackground"))
                .text_color(color("tabs.activeText"))
        })
        .active(|style| style.bg(color("window.selection")))
        .focus_visible(|style| style.border_1().border_color(color("window.accent")))
        .tooltip(control_tooltip(label, bounds, location, cx))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.dismiss_control_tooltip();
                cx.stop_propagation();
            }),
        )
        .child(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(glyph),
        )
}

pub(super) fn workspace_action(
    element: Stateful<Div>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let click = activate.clone();
    let workspace = cx.entity().downgrade();
    element
        .focusable()
        .tab_stop(true)
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = workspace.update(cx, |this, cx| activate(this, window, cx));
        })
}

pub(in crate::workspace) fn permanent_delete_action(
    element: Stateful<Div>,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let workspace = cx.weak_entity();
    element
        .focusable()
        .tab_stop(true)
        .focus_visible(|button| button.border_color(color("window.accent")))
        .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
            if !event.is_keyboard() && event.click_count() == 1 {
                this.submit_dialog(cx);
            }
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                if !event.is_held {
                    this.submit_dialog(cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
        }))
        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
            let _ = workspace.update(cx, |this, cx| this.submit_dialog(cx));
        })
}

fn workspace_button_action(
    element: Stateful<Div>,
    cx: &Context<Workspace>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
) -> Stateful<Div> {
    let keyboard = activate.clone();
    workspace_action(
        element
            .cursor_pointer()
            .focus_visible(|button| button.border_color(color("window.accent")))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "space" | "enter")
                    && !event.keystroke.modifiers.modified()
                {
                    if !event.is_held {
                        keyboard(this, window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })),
        activate,
        cx,
    )
}

pub(super) fn disabled_control(element: Stateful<Div>) -> Stateful<Div> {
    element.a11y_synthetic_children(|tree| tree.parent_node().set_disabled())
}

fn group_choice(
    id: impl Into<ElementId>,
    label: SharedString,
    choice: GroupChoice,
    current: &GroupChoice,
    enabled: bool,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let selected = &choice == current;
    let row = div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(label.clone())
        .aria_toggled(if selected {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .border_1()
        .border_color(gpui::transparent_black())
        .rounded(px(5.0))
        .bg(color(if selected {
            "window.selection"
        } else {
            "window.surface"
        }))
        .child(div().size(px(14.0)).flex_none().when(selected, |mark| {
            mark.child(glyph("check", color("window.accent").into()).size_full())
        }))
        .child(div().min_w_0().truncate().child(label));
    if !enabled {
        return row.opacity(0.52);
    }
    let keyboard_choice = choice.clone();
    workspace_action(
        row.cursor_pointer()
            .hover(|row| row.bg(color("window.hover")))
            .focus_visible(|row| row.border_color(color("window.accent")))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                    this.select_group_choice(keyboard_choice.clone(), cx);
                    cx.stop_propagation();
                }
            })),
        move |this, _, cx| this.select_group_choice(choice.clone(), cx),
        cx,
    )
}

fn icon_navigation(
    tile: Stateful<Div>,
    scroll: &ScrollHandle,
    index: usize,
    count: usize,
    enabled: bool,
) -> Stateful<Div> {
    let scroll = scroll.clone();
    tile.on_key_down(move |event: &KeyDownEvent, window, cx| {
        if !enabled || event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "left" if index > 0 => {
                scroll.scroll_to_item(index - 1);
                window.focus_prev(cx);
            }
            "right" if index + 1 < count => {
                scroll.scroll_to_item(index + 1);
                window.focus_next(cx);
            }
            _ => return,
        }
        window.refresh();
        cx.stop_propagation();
    })
}

fn general_icon_scroll(kind: &'static str, scroll: &ScrollHandle, cx: &Context<Workspace>) -> Div {
    let paint_scroll = scroll.clone();
    let indicator = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let max = f32::from(paint_scroll.max_offset().x);
            let viewport = f32::from(paint_scroll.bounds().size.width);
            let width = f32::from(bounds.size.width);
            if max <= 0.0 || viewport <= 0.0 || width <= 0.0 {
                return;
            }
            let thumb = (width * viewport / (viewport + max)).clamp(width.min(22.0), width);
            let fraction = (-f32::from(paint_scroll.offset().x) / max).clamp(0.0, 1.0);
            window.paint_quad(gpui::fill(bounds, color("controls.field")).corner_radii(px(2.5)));
            let bounds = gpui::Bounds::new(
                point(
                    bounds.origin.x + px((width - thumb) * fraction),
                    bounds.origin.y,
                ),
                gpui::size(px(thumb), bounds.size.height),
            );
            window.paint_quad(
                gpui::fill(bounds, color("controls.scrollbarThumb")).corner_radii(px(2.5)),
            );
        },
    )
    .flex_1()
    .h(px(5.0));
    let arrow = |id, icon_key: &'static str, label, direction| {
        let scroll = scroll.clone();
        workspace_action(
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .flex_none()
                .w(px(24.0))
                .h(px(18.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|button| button.bg(color("controls.field")))
                .child(glyph(icon_key, color("controls.subdued").into()).size(px(12.))),
            move |_, window, _| {
                let start = scroll.offset();
                let step = (scroll.bounds().size.width - px(72.0)).max(px(108.0));
                let next = (start.x + step * direction).clamp(-scroll.max_offset().x, px(0.0));
                scroll.set_offset(point(next, start.y));
                window.refresh();
            },
            cx,
        )
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .pb_2()
        .child(arrow(
            format!("{kind}-icons-left"),
            "chevron-left",
            format!("Scroll {kind} icons left"),
            1.0_f32,
        ))
        .child(indicator)
        .child(arrow(
            format!("{kind}-icons-right"),
            "chevron-right",
            format!("Scroll {kind} icons right"),
            -1.0_f32,
        ))
}

fn general_group() -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .rounded(px(12.0))
        .bg(color("controls.card"))
}

fn general_click(
    element: Stateful<Div>,
    enabled: bool,
    cx: &Context<Workspace>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
) -> Stateful<Div> {
    if enabled {
        workspace_action(
            element
                .cursor_pointer()
                .hover(|element| element.bg(color("controls.fieldHover")))
                .focus_visible(|element| element.border_color(color("controls.link"))),
            activate,
            cx,
        )
    } else {
        element
    }
}

fn section_title(label: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(pane_units(14.))
        .child(label.into())
}

fn form() -> Div {
    div().flex().flex_col().gap_3()
}

fn field(label: &'static str, element: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(super::preferences::translate(label)),
        )
        .child(element)
}

fn separator() -> Div {
    div()
        .w_full()
        .flex_none()
        .h(px(1.0))
        .my_1()
        .bg(color("window.border"))
}

fn error_box(error: &str) -> Div {
    div()
        .mx_2()
        .my_2()
        .p_2()
        .rounded(px(5.0))
        .border_1()
        .border_color(color("controls.dangerBorder"))
        .bg(color("controls.deletionBackground"))
        .text_color(color("window.danger"))
        .child(error.to_owned())
}

struct Button {
    element: Stateful<Div>,
    enabled: bool,
}

impl Button {
    fn new(element: Stateful<Div>, enabled: bool) -> Self {
        Self { element, enabled }
    }

    fn on_click(
        self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        if self.enabled {
            self.element.cursor_pointer().on_click(listener)
        } else {
            self.element.opacity(0.52)
        }
    }

    fn on_workspace_action(
        self,
        cx: &Context<Workspace>,
        activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
    ) -> Stateful<Div> {
        if self.enabled {
            workspace_button_action(self.element, cx, activate)
        } else {
            self.visual()
        }
    }

    fn visual(self) -> Stateful<Div> {
        self.element
            .when(!self.enabled, |button| button.opacity(0.52))
    }
}

fn toggle(id: &'static str, label: &'static str, checked: bool, enabled: bool) -> Button {
    let element = div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(px(15.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(color(if checked {
                    "window.accent"
                } else {
                    "window.border"
                }))
                .bg(color(if checked {
                    "window.accent"
                } else {
                    "window.surface"
                }))
                .when(checked, |toggle| {
                    toggle.child(glyph("check", color("window.surface").into()).size(px(12.)))
                }),
        )
        .child(super::preferences::translate(label));
    Button::new(element, enabled)
}

#[derive(Clone, Copy)]
enum Style {
    Control,
    Primary,
    Danger,
}

fn control(id: &'static str, label: &'static str, enabled: bool) -> Button {
    button(id, label, enabled, Style::Control)
}

fn button(id: &'static str, label: &'static str, enabled: bool, style: Style) -> Button {
    button_with_hover(id, label, enabled, style, true)
}

fn button_with_hover(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    style: Style,
    interactive: bool,
) -> Button {
    let (fill, text, border, hover) = match style {
        Style::Control => (
            color("window.control"),
            color("window.text"),
            color("window.border"),
            color("controls.controlHover"),
        ),
        Style::Primary => (
            color("window.accent"),
            color("controls.primaryText"),
            color("window.accent"),
            color("controls.primaryHover"),
        ),
        Style::Danger => (
            color("controls.dangerButton"),
            color("window.danger"),
            color("controls.dangerBorder"),
            color("controls.dangerHover"),
        ),
    };
    let label = super::preferences::translate(label);
    let element = div()
        .id(id)
        .when(interactive, |button| {
            button
                .accessibility_id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .when(!enabled, disabled_control)
        })
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(pane_units(30.))
        .px_2()
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(fill)
        .text_color(text)
        .when(matches!(style, Style::Control), |b| {
            b.when_some(super::theme::role_color("ButtonText"), |b, color| {
                b.text_color(color)
            })
        })
        .when(!matches!(style, Style::Control), |button| {
            button.font_weight(FontWeight::SEMIBOLD)
        })
        .when(enabled && interactive, |button| {
            button.hover(move |button| button.bg(hover))
        })
        .child(label);
    Button::new(element, enabled)
}
