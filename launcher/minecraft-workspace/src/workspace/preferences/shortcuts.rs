use std::time::{Duration, Instant};

use gpui::{
    Context, Div, FocusHandle, FontWeight, Keystroke, Modifiers, Role, Subscription, Window, div,
    prelude::*, px,
};

use super::{PageSpec, Preferences, color, editor, shell, translate};
use crate::{
    icons::glyph,
    keybindings::TabCommand,
    workspace::{account_window::hint_below, view::reveal::Reveal},
};

const BINDING_WIDTH: f32 = 180.;
const BINDING_HEIGHT: f32 = 32.;
const BINDING_GAP: f32 = 4.;
const INSERT_DURATION: Duration = Duration::from_millis(180);

pub(super) static SHORTCUTS_PAGE: PageSpec = PageSpec {
    label: "Shortcuts",
    icon: "command-palette",
    sections: &[],
};

pub(super) struct ShortcutRecording {
    command: TabCommand,
    binding_index: usize,
    insert_row: bool,
    reveal: Reveal,
    expansion: f32,
    _blur: Subscription,
    _activation: Subscription,
    focus: FocusHandle,
    modifiers: Modifiers,
    error: Option<String>,
}

impl Preferences {
    pub(super) fn shortcuts_page(&mut self, window: &Window, cx: &Context<Self>) -> Div {
        if self.shortcut_recording.as_ref().is_some_and(|recording| {
            recording.insert_row
                && (!recording.focus.is_focused(window) || !window.is_window_active())
        }) {
            self.dismiss_shortcut_recording(cx);
        }
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        if let Some(recording) = self
            .shortcut_recording
            .as_mut()
            .filter(|recording| recording.insert_row)
        {
            recording.expansion = recording.reveal.step(true, now, reduce_motion);
            if recording.expansion < 1. {
                window.request_animation_frame();
            }
        }
        self.closing_shortcut_rows.retain_mut(|recording| {
            recording.expansion = recording.reveal.step(false, now, reduce_motion);
            recording.expansion > 0.
        });
        if !self.closing_shortcut_rows.is_empty() {
            window.request_animation_frame();
        }
        let Some(owner) = self.owner.upgrade() else {
            return div().child(
                div()
                    .id("preferences-shortcuts-unavailable")
                    .accessibility_id("preferences-shortcuts-unavailable")
                    .role(Role::Status)
                    .child(translate("Shortcuts are unavailable.")),
            );
        };
        let workspace = owner.read(cx);
        let bindings = &workspace.settings.keybindings;
        let shortcut_row = |(index, command): (usize, TabCommand)| {
            let id = format!("preferences-shortcut/{}", command.settings_key());
            let label = translate(command.label());
            let action = translate(if command == TabCommand::FocusTabBar {
                "Change shortcut"
            } else {
                "Add Shortcut"
            });
            let command_bindings = bindings.bindings(command);
            let recording = self
                .shortcut_recording
                .as_ref()
                .filter(|recording| recording.command == command);
            let mut controls: Vec<_> = (0..command_bindings.len().max(1))
                .map(|binding_index| {
                    let row = div().when(binding_index > 0, |row| row.pt(px(BINDING_GAP)));
                    let id = if binding_index == 0 {
                        id.clone()
                    } else {
                        format!("{id}/binding/{binding_index}")
                    };
                    if let Some(recording) = recording.filter(|recording| {
                        !recording.insert_row && recording.binding_index == binding_index
                    }) {
                        return row
                            .child(self.shortcut_input(&id, recording, true, cx))
                            .into_any_element();
                    }
                    let binding = command_bindings.get(binding_index);
                    let binding_hint = if binding.is_some() {
                        translate("Edit Shortcut")
                    } else {
                        action.clone()
                    };
                    let description = binding
                        .map(|binding| binding.display().into())
                        .unwrap_or_else(|| translate("Unassigned"));
                    let keys = div()
                        .id(id.clone())
                        .role(Role::Button)
                        .aria_label(format!("{binding_hint} for {label}"))
                        .aria_description(description.clone())
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .gap(px(3.))
                        .w(px(BINDING_WIDTH))
                        .h(px(BINDING_HEIGHT))
                        .rounded(px(6.))
                        .bg(color("window.control"))
                        .hover(|control| control.bg(color("controls.controlHover")))
                        .when_some(binding, |keys, binding| {
                            keys.children(binding.display_keys().into_iter().map(keycap))
                        })
                        .when(binding.is_none(), |keys| {
                            keys.child(
                                div()
                                    .text_color(color("window.mutedText"))
                                    .child(description),
                            )
                        });
                    let can_add_row = binding.is_some() && command != TabCommand::FocusTabBar;
                    let start_recording =
                        move |this: &mut Self,
                              window: &mut Window,
                              cx: &mut Context<Self>,
                              insert_row: bool| {
                            this.start_shortcut_recording(
                                command,
                                binding_index + usize::from(insert_row),
                                insert_row,
                                window,
                                cx,
                            );
                        };
                    let add_id = format!("{id}/add");
                    let add = div()
                        .id(add_id.clone())
                        .role(Role::Button)
                        .aria_label(format!("{action} for {label}"))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(BINDING_HEIGHT))
                        .rounded_full()
                        .opacity(0.)
                        .group_hover("shortcut-binding", |button| button.opacity(1.))
                        .hover(|button| button.bg(color("controls.controlHover")))
                        .child(glyph("new-tab", color("window.mutedText").into()).size(px(16.)));
                    row.child(
                        div()
                            .id(format!("{id}/controls"))
                            .group("shortcut-binding")
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                shell::dropdown_action(
                                    hint_below(add, action.clone()),
                                    add_id,
                                    true,
                                    false,
                                    cx,
                                    move |this, window, cx| {
                                        start_recording(this, window, cx, can_add_row)
                                    },
                                )
                                .focus_visible(|button| {
                                    button.opacity(1.).bg(color("controls.controlHover"))
                                }),
                            )
                            .child(shell::dropdown_action(
                                hint_below(keys, binding_hint),
                                id,
                                true,
                                false,
                                cx,
                                move |this, window, cx| start_recording(this, window, cx, false),
                            )),
                    )
                    .into_any_element()
                })
                .collect();
            let mut additional_rows: Vec<_> = self
                .closing_shortcut_rows
                .iter()
                .filter(|recording| recording.command == command)
                .map(|recording| (recording, false))
                .chain(
                    recording
                        .filter(|recording| recording.insert_row)
                        .map(|recording| (recording, true)),
                )
                .collect();
            additional_rows.sort_by_key(|(recording, _)| recording.binding_index);
            for (offset, (recording, active)) in additional_rows.into_iter().enumerate() {
                let expansion = recording.expansion;
                let recorder_id = format!("{id}/new/{}", recording.binding_index);
                let row = div()
                    .pt(px(BINDING_GAP))
                    .when(expansion < 1., |row| {
                        row.h(px((BINDING_HEIGHT + BINDING_GAP) * expansion))
                            .pt(px(BINDING_GAP * expansion))
                            .overflow_hidden()
                    })
                    .child(self.shortcut_input(&recorder_id, recording, active, cx));
                controls.insert(
                    recording.binding_index.min(command_bindings.len()) + offset,
                    row.into_any_element(),
                );
            }
            shell::card_row(index > 0)
                .id(format!("{id}/row"))
                .when(recording.is_some(), |row| {
                    row.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.dismiss_shortcut_recording(cx);
                        cx.notify();
                    }))
                })
                .child(
                    shell::setting_row()
                        .min_h(px(40.))
                        .gap(px(28.))
                        .child(div().min_w_0().child(label.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .items_end()
                                .children(controls),
                        ),
                )
        };
        div().flex_none().flex().flex_col().gap(px(24.)).children(
            ["Tabs", "Application", "Panes", "Groups", "Instances"].map(|section| {
                let commands =
                    TabCommand::all().filter(|command| shortcut_section(*command) == section);
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        editor::section_title(section)
                            .accessibility_id(format!("preferences-shortcuts/{section}")),
                    )
                    .child(
                        shell::preferences_card().children(commands.enumerate().map(&shortcut_row)),
                    )
            }),
        )
    }
    fn start_shortcut_recording(
        &mut self,
        command: TabCommand,
        binding_index: usize,
        insert_row: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let matches = |recording: &ShortcutRecording| {
            recording.command == command
                && recording.binding_index == binding_index
                && recording.insert_row == insert_row
        };
        if let Some(recording) = self
            .shortcut_recording
            .as_ref()
            .filter(|recording| matches(recording))
        {
            window.focus(&recording.focus, cx);
            return;
        }
        self.dismiss_shortcut_recording(cx);
        let recording = if let Some(index) = self.closing_shortcut_rows.iter().position(matches) {
            self.closing_shortcut_rows.remove(index)
        } else {
            let focus = cx.focus_handle();
            let blur = cx.on_blur(&focus, window, |_, _, cx| cx.notify());
            let activation = cx.observe_window_activation(window, |_, _, cx| cx.notify());
            ShortcutRecording {
                command,
                binding_index,
                insert_row,
                reveal: Reveal::with_duration(Instant::now(), INSERT_DURATION),
                expansion: 0.,
                _blur: blur,
                _activation: activation,
                focus,
                modifiers: Modifiers::default(),
                error: None,
            }
        };
        window.focus(&recording.focus, cx);
        self.shortcut_recording = Some(recording);
        cx.notify();
    }

    pub(super) fn recording_shortcut(&self, window: &Window) -> bool {
        self.shortcut_recording
            .as_ref()
            .is_some_and(|recording| recording.focus.is_focused(window))
    }

    pub(super) fn record_shortcut(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.prevent_default();
        cx.stop_propagation();
        if stroke.is_modifier_key() {
            return;
        }
        if stroke.key == "escape" && !stroke.modifiers.modified() {
            self.cancel_shortcut_recording(window, cx);
            return;
        }
        let Some(recording) = &mut self.shortcut_recording else {
            return;
        };
        let command = recording.command;
        let binding_index = recording.binding_index;
        let insert = recording.insert_row;
        let result = self
            .owner
            .update(cx, |workspace, cx| {
                let result =
                    workspace.record_tab_keybinding(command, binding_index, stroke, insert, cx);
                cx.notify();
                result
            })
            .unwrap_or_else(|_| Err("Shortcuts are unavailable.".into()));
        match result {
            Ok(()) => self.finish_shortcut_recording(window, cx),
            Err(error) => {
                recording.error = Some(error);
                cx.notify();
            }
        }
    }

    fn finish_shortcut_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcut_recording = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn dismiss_shortcut_recording(&mut self, cx: &Context<Self>) {
        if let Some(recording) = self.shortcut_recording.take()
            && recording.insert_row
            && !cx.reduce_motion()
        {
            self.closing_shortcut_rows.push(recording);
        }
    }

    fn cancel_shortcut_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_shortcut_recording(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn shortcut_input(
        &self,
        id: &str,
        recording: &ShortcutRecording,
        active: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let command = recording.command;
        let modifiers = recording.modifiers;
        let held: String = [
            (modifiers.control, '⌃'),
            (modifiers.alt, '⌥'),
            (modifiers.shift, '⇧'),
            (modifiers.platform, '⌘'),
        ]
        .into_iter()
        .filter_map(|(pressed, key)| pressed.then_some(key))
        .collect();
        let reset_id = format!("{id}/reset");
        let cancel_id = format!("{id}/cancel");
        let reset_label = translate("Restore default shortcuts");
        let cancel_label = translate("Cancel shortcut recording");
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_end()
            .gap_1()
            .child(
                div()
                    .id(format!("{id}/recording"))
                    .accessibility_id(format!("{id}/recording"))
                    .when(active, |field| field.track_focus(&recording.focus))
                    .role(Role::TextInput)
                    .aria_label(format!(
                        "Press a shortcut for {}",
                        translate(command.label())
                    ))
                    .aria_value(held.clone())
                    .on_modifiers_changed(cx.listener(
                        |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                            if let Some(recording) = &mut this.shortcut_recording {
                                recording.modifiers = event.modifiers;
                                cx.notify();
                            }
                        },
                    ))
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(px(BINDING_WIDTH))
                    .h(px(BINDING_HEIGHT))
                    .px_2()
                    .rounded(px(6.))
                    .bg(color("window.control"))
                    .border_2()
                    .border_color(color("controls.focus"))
                    .child(div().child(if held.is_empty() {
                        translate("Press a shortcut")
                    } else {
                        held.into()
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(shell::action(
                                recorder_button(
                                    &reset_id,
                                    reset_label,
                                    "undo-2",
                                    color("window.warning"),
                                ),
                                reset_id,
                                active,
                                cx,
                                move |this, window, cx| {
                                    let result = this
                                        .owner
                                        .update(cx, |workspace, cx| {
                                            let result =
                                                workspace.reset_tab_keybinding(command, cx);
                                            cx.notify();
                                            result
                                        })
                                        .unwrap_or_else(|_| {
                                            Err("Shortcuts are unavailable.".into())
                                        });
                                    match result {
                                        Ok(()) => this.cancel_shortcut_recording(window, cx),
                                        Err(error) => {
                                            if let Some(recording) = &mut this.shortcut_recording {
                                                recording.error = Some(error);
                                            }
                                            cx.notify();
                                        }
                                    }
                                },
                            ))
                            .child(shell::action(
                                recorder_button(
                                    &cancel_id,
                                    cancel_label,
                                    "close-tab",
                                    color("window.mutedText"),
                                ),
                                cancel_id,
                                active,
                                cx,
                                Self::cancel_shortcut_recording,
                            )),
                    ),
            )
            .when_some(recording.error.as_ref(), |input, error| {
                input.child(
                    div()
                        .id(format!("{id}/error"))
                        .accessibility_id(format!("{id}/error"))
                        .role(Role::Alert)
                        .max_w(px(260.))
                        .text_size(px(11.))
                        .child(error.clone()),
                )
            })
            .into_any_element()
    }
}

fn shortcut_section(command: TabCommand) -> &'static str {
    match command {
        TabCommand::New
        | TabCommand::Rename
        | TabCommand::Close
        | TabCommand::Next
        | TabCommand::Previous
        | TabCommand::FocusTabBar => "Tabs",
        TabCommand::Palette | TabCommand::Settings | TabCommand::Quit => "Application",
        TabCommand::Pane(_) => "Panes",
        TabCommand::Group(_) => "Groups",
        TabCommand::Instance(_) => "Instances",
    }
}

fn recorder_button(
    id: &str,
    label: gpui::SharedString,
    icon: &'static str,
    tint: gpui::Rgba,
) -> gpui::Stateful<Div> {
    let button = div()
        .id(id.to_owned())
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded_full()
        .bg(tint)
        .child(glyph(icon, color("window.surface").into()).size(px(12.)));
    hint_below(button, label)
}

fn keycap(key: String) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(22.))
        .h(px(22.))
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(color("controls.divider"))
        .bg(color("controls.button"))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(if key == "⇥" { "TAB".into() } else { key })
}
