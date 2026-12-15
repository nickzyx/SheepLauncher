use gpui::{
    AccessibleAction, ClickEvent, Context, Div, ElementId, FontWeight, MouseButton, PromptLevel,
    Role, SharedString, Stateful, Toggled, Window, div, img, prelude::*, px,
};

use super::{
    AccountsWindow, Page,
    chrome::{self, Symbol, tool},
    session::Notice,
};
use crate::{
    backend::Account,
    icons::{glyph, icon},
    macos,
    workspace::{
        editor::{button, history_buttons},
        preferences::translate,
        scrollbar::with_scrollbar,
        theme::{self, color},
        view::disabled_control,
    },
};

#[derive(Clone)]
struct AccountDrag {
    id: String,
    index: usize,
    name: SharedString,
}

impl gpui::Render for AccountDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(8.))
            .border_1()
            .border_color(color("window.accent"))
            .bg(color("window.surface"))
            .text_color(color("window.text"))
            .px_3()
            .py_2()
            .child(self.name.clone())
    }
}

impl AccountsWindow {
    fn reorderable_row(
        &self,
        row: Stateful<Div>,
        index: usize,
        profile: &Account,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if !self.session.can_reorder() {
            return row;
        }
        let target = profile.id.clone();
        let source = profile.id.clone();
        row.aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
            .on_drag(
                AccountDrag {
                    id: profile.id.clone(),
                    index,
                    name: profile.name.clone().into(),
                },
                |drag, _, _, cx| cx.new(|_| drag.clone()),
            )
            .drag_over::<AccountDrag>(move |style, drag, _, _| {
                if drag.index == index {
                    return style;
                }
                let style = style
                    .bg(color("window.hover"))
                    .border_color(color("window.accent"));
                if drag.index < index {
                    style.border_b_2()
                } else {
                    style.border_t_2()
                }
            })
            .on_drop(cx.listener(move |this, drag: &AccountDrag, _, cx| {
                this.move_account(&drag.id, &target, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                let mods = event.keystroke.modifiers;
                if !mods.alt || mods.platform || mods.control || mods.shift {
                    return;
                }
                let destination = match event.keystroke.key.as_str() {
                    "up" => index.checked_sub(1),
                    "down" => Some(index + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(profile) = destination.and_then(|i| this.session.profiles().get(i)) {
                    let target = profile.id.clone();
                    this.move_account(&source, &target, cx);
                }
            }))
    }

    pub(super) fn account_sidebar(&self, cx: &Context<Self>) -> Div {
        let hover_fill = color("controls.rowHover").opacity(0.62);
        let list = div()
            .id("account-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(5.))
            .overflow_y_scroll()
            .track_scroll(&self.session.scroll)
            .px(px(6.))
            .children(
                self.session
                    .profiles()
                    .iter()
                    .enumerate()
                    .map(|(index, profile)| {
                        let status = profile_status(profile);
                        let row = self.sidebar_row(
                            Page::Profile(profile.id.clone()),
                            format!("account-profile/{index}").into(),
                            profile.name.clone().into(),
                            status,
                            avatar(profile),
                            cx,
                        );
                        self.reorderable_row(row, index, profile, cx)
                    }),
            )
            .child(self.sidebar_row(
                Page::Demo,
                "demo-account".into(),
                translate("Demo Mode"),
                "No account",
                icon("minecraft").size(px(36.)).flex_none(),
                cx,
            ));
        let add_label = translate("Add Account");
        let add_enabled = self.session.can_sign_in();
        theme::settings_sidebar()
            .child(
                div()
                    .h(px(45.))
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
            )
            .child(with_scrollbar(
                "accounts-scroll",
                &self.session.scroll,
                list,
            ))
            .child(
                div()
                    .mx(px(10.))
                    .pb(px(22.))
                    .pt(px(4.))
                    .flex_none()
                    .border_t_1()
                    .border_color(color("window.border"))
                    .child(self.offline_action(
                        "add-offline-account",
                        "Add Offline Profile",
                        self.session.can_navigate() && self.session.accounts.is_some(),
                        false,
                        cx,
                        |this, window, cx| {
                            this.open_page(Page::Offline, cx);
                            window.focus(&this.offline_name.read(cx).focus_handle(), cx);
                        },
                    ))
                    .child(
                        div()
                            .id("add-account")
                            .accessibility_id("add-account")
                            .role(Role::Button)
                            .aria_label(add_label.clone())
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .h(px(36.))
                            .px(px(11.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .when(add_enabled, |add| {
                                let view = cx.weak_entity();
                                add.focusable()
                                    .tab_stop(true)
                                    .cursor_pointer()
                                    .hover(move |add| add.bg(hover_fill))
                                    .focus_visible(|add| add.border_color(color("window.accent")))
                                    .on_click(cx.listener(|this, _, _, cx| this.start_sign_in(cx)))
                                    .on_a11y_action(
                                        gpui::AccessibleAction::Click,
                                        move |_, _, cx| {
                                            let _ =
                                                view.update(cx, |this, cx| this.start_sign_in(cx));
                                        },
                                    )
                            })
                            .when(!add_enabled, |add| {
                                crate::workspace::view::disabled_control(add.opacity(0.48))
                            })
                            .child(
                                glyph("add-account", color("controls.text").into()).size(px(14.)),
                            )
                            .child(add_label),
                    ),
            )
    }

    fn sidebar_row(
        &self,
        page: Page,
        accessibility_id: SharedString,
        name: SharedString,
        status: &str,
        avatar: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (id, is_default) = match &page {
            Page::Profile(id) => (
                (ElementId::from("account"), id.clone()).into(),
                id == self.session.active_id(),
            ),
            _ => (
                ElementId::from("demo-account"),
                self.session
                    .accounts
                    .as_ref()
                    .is_some_and(|accounts| accounts.demo_selected),
            ),
        };
        let selected = self.page == page;
        let hint = if matches!(page, Page::Profile(_)) && self.session.can_reorder() {
            format!(
                "{} · {}",
                name,
                translate("Drag to reorder or press Option + ↑ or ↓")
            )
            .into()
        } else {
            name.clone()
        };
        let description = if is_default {
            format!("{}, {}", translate(status), translate("Default Account")).into()
        } else {
            translate(status)
        };
        let color_key = match status {
            "Signed In" => "controls.signedIn",
            "Expired" | "Sign In Required" | "Sign In Unavailable" => "window.warning",
            _ => "window.mutedText",
        };
        div()
            .id(id)
            .accessibility_id(accessibility_id)
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_description(description)
            .tooltip(chrome::hint(hint))
            .aria_selected(selected)
            .when(
                !self.session.can_navigate(),
                crate::workspace::view::disabled_control,
            )
            .flex()
            .flex_none()
            .h(px(58.))
            .items_center()
            .gap(px(10.))
            .pl(px(13.))
            .pr(px(9.))
            .rounded(px(9.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(selected, |row| {
                row.bg(
                    theme::override_color("sidebar.selection").unwrap_or_else(|| {
                        color("sidebar.background")
                            .blend(color("controls.selectedRow").opacity(0.79))
                    }),
                )
            })
            .when(self.session.can_navigate(), |row| {
                let view = cx.weak_entity();
                let click_page = page.clone();
                row.focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .when(!selected, |row| {
                        row.hover(|row| row.bg(color("controls.rowHover").opacity(0.62)))
                    })
                    .focus_visible(|row| row.border_color(color("window.accent")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.session.can_navigate() {
                            this.open_page(click_page.clone(), cx);
                        }
                    }))
                    .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if this.session.can_navigate() {
                                this.open_page(page.clone(), cx);
                            }
                        });
                    })
            })
            .child(avatar)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if name.chars().count() > 11 { 13. } else { 16. }))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .size(px(9.))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(color(color_key)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(color("window.mutedText"))
                                    .text_size(px(12.))
                                    .line_height(px(15.))
                                    .child(translate(status)),
                            ),
                    ),
            )
            .when(is_default, |row| {
                row.child(
                    glyph("check", color("window.accent").into())
                        .size(px(17.))
                        .flex_none(),
                )
            })
    }

    pub(super) fn account_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let selected = self.selected_profile().cloned();
        let main = div()
            .flex()
            .flex_col()
            .min_w_0()
            .flex_1()
            .ml(px(16.))
            .mr(px(13.))
            .pb(px(19.))
            .child(self.header(cx))
            .gap_3();
        if self.session.sign_in.is_some() || self.page == Page::SignIn {
            main.child(self.login_page(cx))
        } else if self.page == Page::Offline {
            main.child(self.offline_form(cx))
        } else if let Some(profile) = selected {
            if profile.offline {
                return main.child(self.offline_details(&profile, cx));
            }
            main.when(
                profile.status.as_deref() == Some("Sign In Unavailable"),
                |main| {
                    main.child(
                        div()
                            .text_color(color("window.warning"))
                            .text_size(px(12.))
                            .child(translate(
                                "Microsoft sign-in requires a configured app registration.",
                            )),
                    )
                },
            )
            .when(
                matches!(
                    profile.status.as_deref(),
                    Some("Expired" | "Sign In Required")
                ),
                |main| {
                    let enabled = self.session.can_sign_in();
                    main.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .pb_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(color("window.mutedText"))
                                    .text_size(px(12.))
                                    .child(translate(
                                        "Sign in again to use this Microsoft account.",
                                    )),
                            )
                            .child(button("reauthenticate", "Sign In", enabled).when(
                                enabled,
                                |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| this.start_sign_in(cx)))
                                },
                            )),
                    )
                },
            )
            .child(self.appearance(Some(&profile), window, cx))
        } else if self.page == Page::Demo {
            main.child(self.no_default_choices(cx))
                .child(self.appearance(None, window, cx))
        } else {
            main.child(self.login_page(cx))
        }
    }

    fn no_default_choices(&self, cx: &Context<Self>) -> Stateful<Div> {
        let enabled =
            self.session.accounts.is_some() && !self.session.busy && self.session.sign_in.is_none();
        div()
            .id("account-default-mode")
            .accessibility_id("account-default-mode")
            .role(Role::RadioGroup)
            .aria_label(translate("Launch without a default account"))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .children(
                [
                    ("account-default-mode-ask", "Ask Each Time", false),
                    ("account-default-mode-demo", "Use Demo Mode", true),
                ]
                .into_iter()
                .map(|(id, label, demo)| {
                    let checked = self.session.accounts.as_ref().is_some_and(|accounts| {
                        accounts.active_id.is_empty() && accounts.demo_selected == demo
                    });
                    let choice = button(id, label, enabled)
                        .accessibility_id(id)
                        .role(Role::RadioButton)
                        .aria_toggled(if checked {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                        .when(checked, |row| row.border_color(color("window.accent")));
                    if !enabled {
                        return crate::workspace::view::disabled_control(choice);
                    }
                    let view = cx.weak_entity();
                    choice
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.select_no_default(demo, cx)),
                        )
                        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.select_no_default(demo, cx));
                        })
                }),
            )
    }

    fn selected_profile(&self) -> Option<&Account> {
        let Page::Profile(id) = &self.page else {
            return None;
        };
        self.session
            .profiles()
            .iter()
            .find(|account| account.id == *id)
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let notice: Option<(SharedString, bool)> = self
            .session
            .operation
            .map(|op| (translate(op), false))
            .or_else(|| match self.session.notice.as_ref() {
                Some(Notice::Status(message)) => Some((translate(message), false)),
                Some(Notice::Error(error)) => Some((error.clone().into(), true)),
                None if self.session.backend.is_none() => {
                    Some((translate("Account service unavailable."), true))
                }
                None => None,
            });
        let selected_id = self
            .selected_profile()
            .filter(|p| !p.offline)
            .map(|account| account.id.clone());
        let has_options =
            selected_id.is_some() || (self.page == Page::Demo && self.session.accounts.is_some());
        let can_navigate = self.session.can_navigate();
        let enabled = !self.session.busy && self.session.sign_in.is_none();
        div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(42.))
            .flex_none()
            .child(history_buttons(
                can_navigate && !self.back.is_empty(),
                can_navigate && !self.forward.is_empty(),
                cx,
                Self::navigate_history,
            ))
            .child(
                div()
                    .id("accounts-heading")
                    .flex_none()
                    .role(Role::Heading)
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(15.))
                    .child(translate("Accounts")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move())
                    .when_some(notice, |area, (text, error)| {
                        area.child(
                            div()
                                .id("accounts-status")
                                .accessibility_id("accounts-status")
                                .role(Role::Status)
                                .aria_label(text.clone())
                                .min_w_0()
                                .truncate()
                                .text_color(color(if error {
                                    "window.danger"
                                } else {
                                    "window.accent"
                                }))
                                .text_size(px(12.))
                                .tooltip(chrome::hint(text.clone()))
                                .child(text),
                        )
                    }),
            )
            .when_some(selected_id, |row, id| {
                let can_refresh = enabled && self.session.can_sign_in();
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(control(
                            tool(
                                "refresh-account",
                                "Refresh Account",
                                Symbol::Refresh,
                                true,
                                can_refresh,
                            ),
                            "refresh-account",
                            can_refresh,
                            cx,
                            move |this, _, cx| this.refresh_account(&id, cx),
                        ))
                        .child(div().w(px(1.)).h(px(18.)).bg(color("window.border"))),
                )
            })
            .when(has_options, |row| {
                row.child(
                    tool(
                        "account-options",
                        "Account Options",
                        Symbol::More,
                        false,
                        enabled,
                    )
                    .accessibility_id("account-options")
                    .when(!enabled, crate::workspace::view::disabled_control)
                    .when(enabled, |b| b.on_click(cx.listener(Self::account_options))),
                )
            })
    }

    fn account_options(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (id, profile_name, can_play) = match self.selected_profile() {
            Some(profile) => (
                profile.id.clone(),
                Some(profile.name.clone()),
                profile.owns_minecraft,
            ),
            None if self.page == Page::Demo => (String::new(), None, true),
            None => return,
        };
        let checked = if id.is_empty() {
            self.session
                .accounts
                .as_ref()
                .is_some_and(|accounts| accounts.demo_selected)
        } else {
            id == self.session.active_id()
        };
        let can_set_default = can_play && !checked;
        let default = translate("Set Default");
        let sign_out = translate("Sign Out…");
        let mut items = vec![(default.as_ref(), can_set_default)];
        if profile_name.is_some() {
            items.extend([("", false), (sign_out.as_ref(), true)]);
        }
        let Some(menu) = macos::show_checked_context_menu(
            window,
            event.position(),
            &items,
            checked.then_some(0),
        ) else {
            return;
        };
        let page = self.page.clone();
        cx.spawn_in(window, async move |view, cx| {
            let Ok(choice) = menu.recv().await else {
                return;
            };
            let _ = cx.update(|window, app| {
                view.update(app, |this, cx| {
                    if this.page != page || this.session.busy {
                        return;
                    }
                    match choice {
                        0 if can_set_default => this.select_account(&id, cx),
                        2 if profile_name.is_some() => {
                            if let Some(name) = profile_name {
                                this.confirm_sign_out(id, &name, window, cx);
                            }
                        }
                        _ => {}
                    }
                })
            });
        })
        .detach();
    }

    fn confirm_sign_out(
        &self,
        id: String,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prompt = window.prompt(
            PromptLevel::Warning,
            &translate("Sign out of {name}?").replace("{name}", name),
            Some(&translate(
                "This removes the saved sign-in from this launcher.",
            )),
            &[translate("Cancel").as_ref(), translate("Sign Out").as_ref()],
            cx,
        );
        cx.spawn(async move |view, cx| {
            if prompt.await == Ok(1) {
                let _ = view.update(cx, |this, cx| {
                    if this.page == Page::Profile(id.clone()) {
                        this.remove_account(&id, cx);
                    }
                });
            }
        })
        .detach();
    }
}

fn avatar(profile: &Account) -> Div {
    profile
        .face()
        .map_or_else(
            || icon("noaccount"),
            |face| div().overflow_hidden().child(img(face).size_full()),
        )
        .size(px(36.))
        .flex_none()
        .rounded(px(4.))
}

fn profile_status(profile: &Account) -> &str {
    match profile.status.as_deref() {
        None | Some("Signed In") if !profile.owns_minecraft => "No Java Edition license",
        Some(status) => status,
        None => "Signed In",
    }
}

pub(super) fn control(
    button: Stateful<Div>,
    id: impl Into<gpui::SharedString>,
    enabled: bool,
    cx: &Context<AccountsWindow>,
    action: impl Fn(&mut AccountsWindow, &mut Window, &mut Context<AccountsWindow>) + Clone + 'static,
) -> Stateful<Div> {
    let button = button.accessibility_id(id);
    if !enabled {
        return disabled_control(button);
    }
    let view = cx.weak_entity();
    let click = action.clone();
    button
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = view.update(cx, |this, cx| action(this, window, cx));
        })
}

pub(super) fn account_button(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    accent: bool,
) -> gpui::Stateful<Div> {
    let label = translate(label);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(32.))
        .px_3()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_color(color("window.border"))
        .bg(color(if accent {
            "window.accent"
        } else {
            "controls.button"
        }))
        .when(accent, |button| {
            button.text_color(color("window.settingsBackground"))
        })
        .font_weight(FontWeight::MEDIUM)
        .when(enabled, |button| {
            button
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |button| {
                    button.bg(color(if accent {
                        "window.accentText"
                    } else {
                        "controls.buttonHover"
                    }))
                })
                .focus_visible(|button| button.border_color(color("controls.text")))
        })
        .when(!enabled, |button| button.opacity(0.45))
        .child(label)
}
