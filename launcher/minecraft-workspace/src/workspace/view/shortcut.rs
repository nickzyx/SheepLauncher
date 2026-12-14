use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};

use super::{
    color,
    copy::{copy_action, copy_option},
    field, form, glyph, library_icon, section_title,
};
use crate::workspace::{
    Dialog, Workspace,
    shortcut::{Destination, QuickPlayChoice, ShortcutDialog},
};

impl Workspace {
    pub(in crate::workspace) fn shortcut_body(
        &self,
        shortcut: &ShortcutDialog,
        cx: &Context<Self>,
    ) -> Div {
        if let Some(path) = &shortcut.created {
            return form().child(
                div()
                    .id("shortcut-created")
                    .accessibility_id("shortcut-created")
                    .role(Role::Status)
                    .aria_label("Shortcut created")
                    .a11y_synthetic_children(|tree| {
                        tree.parent_node().set_live(accesskit::Live::Polite)
                    })
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(section_title("Shortcut created"))
                    .child(subtitle(path.clone())),
            );
        }
        let options = match &shortcut.options {
            None => {
                return form().child(shortcut_status(
                    "shortcut-options-loading",
                    "Loading shortcut options…",
                ));
            }
            Some(Err(error)) => {
                return form()
                    .child(
                        div()
                            .id("shortcut-options-error")
                            .accessibility_id("shortcut-options-error")
                            .role(Role::Alert)
                            .aria_label(error.clone())
                            .a11y_synthetic_children(|tree| {
                                tree.parent_node().set_live(accesskit::Live::Assertive)
                            })
                            .text_color(color("window.danger"))
                            .child(error.clone()),
                    )
                    .child(disclosure(
                        "shortcut-options-retry",
                        "Retry".into(),
                        None,
                        None,
                        !self.busy,
                        cx,
                        |this, _, cx| this.load_shortcut_options(cx),
                    ));
            }
            Some(Ok(options)) => options,
        };
        let enabled = !self.busy && !shortcut.choosing_directory;
        let destination_choices = [
            (Destination::Desktop, "shortcut-desktop", "Desktop"),
            (
                Destination::Applications,
                "shortcut-applications",
                "Applications",
            ),
            (Destination::Other, "shortcut-other", "Other Folder…"),
        ];
        let destination = div()
            .id("shortcut-destination")
            .accessibility_id("shortcut-destination")
            .role(Role::RadioGroup)
            .aria_label("Destination")
            .flex()
            .flex_wrap()
            .gap_2()
            .children(destination_choices.into_iter().map(|(value, id, label)| {
                copy_option(
                    id,
                    label.into(),
                    shortcut.destination == value,
                    true,
                    enabled && value.available(options),
                    cx,
                    move |this, _, cx| this.select_shortcut_destination(value, cx),
                )
            }));
        let icon = shortcut.icon.as_ref().unwrap_or(&shortcut.instance_icon);
        let icon_button = disclosure(
            "shortcut-icon",
            "Change Icon".into(),
            Some(
                div().child(
                    library_icon(self.launcher.as_ref(), icon)
                        .size(px(17.))
                        .flex_none(),
                ),
            ),
            Some(shortcut.choosing_icon),
            enabled,
            cx,
            |this, _, cx| {
                this.update_shortcut(cx, |shortcut| {
                    shortcut.choosing_icon = !shortcut.choosing_icon;
                    shortcut.choosing_profile = false;
                })
            },
        );
        form()
            .child(field("Destination", destination))
            .when(shortcut.destination == Destination::Other, |body| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(disclosure(
                            "shortcut-choose-folder",
                            "Choose Folder…".into(),
                            None,
                            None,
                            enabled,
                            cx,
                            |this, _, cx| this.choose_shortcut_directory(cx),
                        ))
                        .when_some(shortcut.directory.as_ref(), |row, path| {
                            row.child(
                                subtitle(path.clone())
                                    .min_w_0()
                                    .id("shortcut-directory")
                                    .accessibility_id("shortcut-directory")
                                    .role(Role::Label)
                                    .aria_label(path.clone())
                                    .truncate(),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(field("Icon", icon_button))
                    .child(field(
                        "Account",
                        self.shortcut_account_button(shortcut, enabled, cx),
                    )),
            )
            .when(shortcut.choosing_icon, |body| {
                body.child(
                    self.icon_strip(
                        icon,
                        enabled,
                        &shortcut.icon_scroll,
                        cx,
                        |this, icon, cx| {
                            this.update_shortcut(cx, |shortcut| {
                                shortcut.icon = Some(icon.to_owned())
                            });
                        },
                    )
                    .on_key_down(|event, _, cx| {
                        if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                        }
                    }),
                )
                .when(shortcut.icon.is_some(), |body| {
                    body.child(disclosure(
                        "shortcut-instance-icon",
                        "Use Instance Icon".into(),
                        None,
                        None,
                        enabled,
                        cx,
                        |this, _, cx| this.update_shortcut(cx, |shortcut| shortcut.icon = None),
                    ))
                })
            })
            .when(shortcut.choosing_profile, |body| {
                body.child(self.shortcut_accounts(shortcut, enabled, cx))
            })
            .child(self.shortcut_quick_play(shortcut, &options.worlds, enabled, cx))
    }

    fn shortcut_account_button(
        &self,
        shortcut: &ShortcutDialog,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let account = match &shortcut.profile_id {
            None => "Default Account".into(),
            Some(id) => self
                .profiles()
                .iter()
                .find(|profile| &profile.id == id)
                .map_or_else(
                    || "Account unavailable".into(),
                    |profile| profile.display_name(),
                ),
        };
        disclosure(
            "shortcut-account",
            account.into(),
            None,
            Some(shortcut.choosing_profile),
            enabled,
            cx,
            |this, _, cx| {
                this.update_shortcut(cx, |shortcut| {
                    shortcut.choosing_profile = !shortcut.choosing_profile;
                    shortcut.choosing_icon = false;
                })
            },
        )
    }

    fn shortcut_accounts(
        &self,
        shortcut: &ShortcutDialog,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let profiles = std::iter::once((None, "Default Account".into())).chain(
            self.profiles()
                .iter()
                .filter(|profile| !profile.id.is_empty())
                .map(|profile| (Some(profile.id.clone()), profile.display_name())),
        );
        choice_list("shortcut-accounts", "Account").children(profiles.enumerate().map(
            |(index, (id, label))| {
                copy_option(
                    format!("shortcut-profile/{index}"),
                    label.into(),
                    shortcut.profile_id == id,
                    true,
                    enabled,
                    cx,
                    move |this, window, cx| {
                        this.update_shortcut(cx, |shortcut| {
                            shortcut.profile_id = id.clone();
                            shortcut.choosing_profile = false;
                        });
                        if let Some(Dialog::Shortcut(shortcut)) = &this.dialog {
                            window.focus(&shortcut.name.read(cx).focus_handle(), cx);
                        }
                    },
                )
            },
        ))
    }

    fn shortcut_quick_play(
        &self,
        shortcut: &ShortcutDialog,
        worlds: &[crate::workspace::shortcut::ShortcutWorld],
        enabled: bool,
        cx: &Context<Self>,
    ) -> Div {
        let modes = [
            (QuickPlayChoice::None, "shortcut-quick-play-none", "None"),
            (QuickPlayChoice::World, "shortcut-quick-play-world", "World"),
            (
                QuickPlayChoice::Server,
                "shortcut-quick-play-server",
                "Server",
            ),
        ];
        let choices = div()
            .id("shortcut-quick-play")
            .accessibility_id("shortcut-quick-play")
            .role(Role::RadioGroup)
            .aria_label("Quick Play")
            .flex()
            .gap_2()
            .children(modes.into_iter().map(|(mode, id, label)| {
                copy_option(
                    id,
                    label.into(),
                    shortcut.quick_play == mode,
                    true,
                    enabled,
                    cx,
                    move |this, _, cx| {
                        this.update_shortcut(cx, |shortcut| shortcut.quick_play = mode)
                    },
                )
            }));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(field("Quick Play", choices))
            .map(|body| match shortcut.quick_play {
                QuickPlayChoice::None => body,
                QuickPlayChoice::World if worlds.is_empty() => body.child(shortcut_status(
                    "shortcut-worlds-empty",
                    "No compatible saved worlds are available.",
                )),
                QuickPlayChoice::World => {
                    body.child(choice_list("shortcut-worlds", "Saved worlds").children(
                        worlds.iter().enumerate().map(|(index, world)| {
                            let folder = world.folder.clone();
                            copy_option(
                                format!("shortcut-world/{index}"),
                                format!("{} [{}]", world.name, folder).into(),
                                shortcut.world.as_ref() == Some(&folder),
                                true,
                                enabled,
                                cx,
                                move |this, _, cx| {
                                    this.update_shortcut(cx, |shortcut| {
                                        shortcut.world = Some(folder.clone());
                                    });
                                },
                            )
                        }),
                    ))
                }
                QuickPlayChoice::Server => {
                    body.child(field("Server address", shortcut.server.clone()))
                }
            })
    }

    fn update_shortcut(
        &mut self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShortcutDialog),
    ) {
        if !self.busy
            && let Some(Dialog::Shortcut(shortcut)) = &mut self.dialog
        {
            update(shortcut);
            self.refresh_shortcut_suggestion(cx);
            self.dialog_error = None;
            cx.notify();
        }
    }
}

fn choice_list(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .accessibility_id(id)
        .role(Role::RadioGroup)
        .aria_label(label)
        .flex()
        .flex_col()
        .gap_1()
        .p_1()
        .max_h(px(110.))
        .overflow_y_scroll()
        .rounded(px(6.))
        .border_1()
        .border_color(color("window.border"))
}

fn subtitle(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(color("window.mutedText"))
        .child(text.into())
}

fn shortcut_status(id: &'static str, label: &'static str) -> Stateful<Div> {
    subtitle(label)
        .id(id)
        .accessibility_id(id)
        .role(Role::Status)
        .aria_label(label)
        .a11y_synthetic_children(|tree| tree.parent_node().set_live(accesskit::Live::Polite))
}

fn disclosure(
    id: &'static str,
    label: SharedString,
    icon: Option<Div>,
    expanded: Option<bool>,
    enabled: bool,
    cx: &Context<Workspace>,
    activate: impl Fn(&mut Workspace, &mut gpui::Window, &mut Context<Workspace>) + Clone + 'static,
) -> Stateful<Div> {
    copy_action(
        div()
            .id(id)
            .accessibility_id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .when_some(expanded, |button, open| button.aria_expanded(open))
            .flex()
            .flex_none()
            .min_w_0()
            .items_center()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded(px(5.))
            .border_1()
            .border_color(color("window.border"))
            .bg(color("controls.field"))
            .children(icon)
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(expanded.is_some(), |button| {
                button.child(
                    glyph("chevron-down", color("controls.subdued").into())
                        .size(px(12.))
                        .flex_none(),
                )
            }),
        enabled,
        cx,
        activate,
    )
}
