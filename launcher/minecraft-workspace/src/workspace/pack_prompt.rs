use std::{sync::Arc, time::Duration};

use async_channel::{Receiver, Sender};
use gpui::{
    AccessibleAction, AnyWindowHandle, AsyncApp, Bounds, Context, Div, Entity, FocusHandle,
    FontWeight, Global, Render, Role, ScrollHandle, SharedString, Stateful, Toggled, WeakEntity,
    Window, WindowHandle, WindowKind, div, prelude::*, px, size,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{CloseAuxiliaryWindow, backend::Backend};

use super::{
    CloseTab,
    editor::{button, primary},
    input::TextInput,
    preferences::{shell, translate},
    scrollbar::with_scrollbar,
    theme::{self, color},
    view::disabled_control,
};

#[derive(Default)]
struct ActiveOperation(bool);

impl Global for ActiveOperation {}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Modrinth,
    Atlauncher,
    Trust,
    Duplicate,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Modrinth => "Select Optional Mods",
            Self::Atlauncher => "Select Mods To Install",
            Self::Trust => "Easy There!",
            Self::Duplicate => "Similar Modpack Found",
        }
    }
}

#[derive(Deserialize, PartialEq, Eq)]
struct Item {
    name: String,
    description: Option<String>,
    selected: bool,
    #[serde(default, rename = "updateDisabled")]
    update_disabled: bool,
    warning: Option<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Prompt {
    id: String,
    kind: Kind,
    items: Vec<Item>,
    #[serde(default)]
    busy: bool,
    error: Option<String>,
    #[serde(default)]
    ready: bool,
}

pub(super) async fn run<T: 'static>(
    backend: &Arc<Backend>,
    method: &str,
    mut params: Value,
    owner: WeakEntity<T>,
    parent: Option<AnyWindowHandle>,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let occupied =
        cx.update(|app| std::mem::replace(&mut app.default_global::<ActiveOperation>().0, true));
    if occupied {
        return Err("Another pack installation is in progress.".into());
    }

    params["interactive"] = json!(true);
    let result = match backend.queue_request(method, params) {
        Ok(reply) => {
            let mut prompts = Prompts::new();
            let result = prompts.poll(backend, reply, owner, parent, cx).await;
            prompts.close(cx);
            result
        }
        Err(error) => Err(error),
    };
    cx.update(|app| app.global_mut::<ActiveOperation>().0 = false);
    result
}

struct Prompts {
    current: Option<(String, WindowHandle<PromptWindow>)>,
    send: Sender<Value>,
    actions: Receiver<Value>,
    error: Option<String>,
}

impl Prompts {
    fn new() -> Self {
        let (send, actions) = async_channel::unbounded();
        Self {
            current: None,
            send,
            actions,
            error: None,
        }
    }

    fn close(&mut self, cx: &mut AsyncApp) {
        if let Some((_, handle)) = self.current.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    async fn poll<T: 'static>(
        &mut self,
        backend: &Backend,
        reply: Receiver<Result<Value, String>>,
        owner: WeakEntity<T>,
        parent: Option<AnyWindowHandle>,
        cx: &mut AsyncApp,
    ) -> Result<Value, String> {
        let mut response = None;
        loop {
            match reply.try_recv() {
                Ok(result) => return self.error.take().map_or(result, Err),
                Err(async_channel::TryRecvError::Closed) => {
                    return Err("The Sheep backend disconnected.".into());
                }
                Err(async_channel::TryRecvError::Empty) => {}
            }

            if let Ok(action) = self.actions.try_recv() {
                let id = action["id"].as_str().unwrap_or_default().to_owned();
                let result = backend.request("packs.respond", action).await.map(|_| ());
                response = Some((id, result));
            }

            if let Ok(value) = backend.request("packs.prompt", json!({})).await {
                if let Some(id) = value["id"].as_str().map(str::to_owned) {
                    let parent_available =
                        parent.is_none_or(|handle| handle.update(cx, |_, _, _| ()).is_ok());
                    if owner.upgrade().is_none() || !parent_available || self.error.is_some() {
                        self.close(cx);
                        let _ = backend
                            .request("packs.respond", json!({"id": id, "action": "cancel"}))
                            .await;
                    } else {
                        let outcome = response.take().and_then(|(response_id, result)| {
                            (response_id == id).then_some(result)
                        });
                        let result = match serde_json::from_value::<Prompt>(value) {
                            Ok(prompt) => self.show(prompt, outcome, parent, cx).await,
                            Err(error) => Err(format!("Couldn’t read the pack decision: {error}")),
                        };
                        if let Err(error) = result {
                            self.error = Some(error);
                            self.close(cx);
                            let _ = backend
                                .request("packs.respond", json!({"id": id, "action": "cancel"}))
                                .await;
                        }
                    }
                } else {
                    response = None;
                    self.close(cx);
                }
            }
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
        }
    }

    async fn show(
        &mut self,
        prompt: Prompt,
        response: Option<Result<(), String>>,
        parent: Option<AnyWindowHandle>,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        if let Some((id, window)) = &self.current
            && *id == prompt.id
        {
            return window
                .update(cx, |view, _, cx| view.refresh(prompt, response, cx))
                .map_err(|error| error.to_string());
        }

        self.close(cx);
        if let Some(parent) = parent {
            let _ = parent.update(cx, |_, window, _| window.activate_window());
        }
        let id = prompt.id.clone();
        let mut options = cx.update(|app| {
            shell::options(
                translate(prompt.kind.title()),
                Bounds::centered(None, size(px(670.), px(430.)), app),
                size(px(630.), px(350.)),
            )
        });
        options.kind = WindowKind::Dialog;
        options.app_owns_titlebar_drag = false;
        if let Some(titlebar) = &mut options.titlebar {
            titlebar.appears_transparent = false;
            titlebar.traffic_light_position = None;
        }
        let send = self.send.clone();
        let window = cx
            .open_window(options, move |window, app| {
                app.new(|cx| PromptWindow::new(prompt, send, window, cx))
            })
            .await
            .map_err(|error| format!("Couldn’t open the pack decision: {error}"))?;
        self.current = Some((id, window));
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Review,
    Warning(usize),
    Share,
}

struct PromptWindow {
    prompt: Prompt,
    send: Sender<Value>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    code: Entity<TextInput>,
    mode: Mode,
    trusted: bool,
    responding: bool,
    error: Option<String>,
    background: Option<gpui::WindowBackgroundAppearance>,
}

impl PromptWindow {
    fn new(
        prompt: Prompt,
        send: Sender<Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let code = cx.new(|cx| {
            TextInput::new("", "Share code", cx)
                .accessible_id("pack-prompt-share-code")
                .accessible_label(translate("Share code"))
        });
        cx.observe(&code, |_, _, cx| cx.notify()).detach();
        window.focus(&focus, cx);
        let owner = cx.weak_entity();
        window.on_window_should_close(cx, move |window, app| {
            let _ = owner.update(app, |view, cx| view.back_or_cancel(window, cx));
            false
        });
        Self {
            prompt,
            send,
            focus,
            scroll: ScrollHandle::new(),
            code,
            mode: Mode::Review,
            trusted: false,
            responding: false,
            error: None,
            background: None,
        }
    }

    fn refresh(
        &mut self,
        prompt: Prompt,
        response: Option<Result<(), String>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(result) = response {
            self.error = result.err();
            self.responding = false;
            self.prompt = prompt;
            cx.notify();
        } else if self.prompt != prompt {
            self.prompt = prompt;
            cx.notify();
        }
    }

    fn can_respond(&self) -> bool {
        !self.responding && !self.prompt.busy
    }

    fn can_accept(&self) -> bool {
        self.can_respond()
            && self.prompt.kind != Kind::Duplicate
            && (self.prompt.kind != Kind::Trust || self.prompt.ready && self.trusted)
    }

    fn send(&mut self, action: &'static str, mut body: Value, cx: &mut Context<Self>) {
        if self.responding || (self.prompt.busy && action != "cancel") {
            return;
        }
        body["id"] = json!(self.prompt.id);
        body["action"] = json!(action);
        if self.send.try_send(body).is_ok() {
            self.error = None;
            self.responding = true;
            cx.notify();
        }
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        if self.can_accept() {
            let body = if self.prompt.kind == Kind::Trust {
                json!({"trusted": true})
            } else {
                json!({})
            };
            self.send("accept", body, cx);
        }
    }

    fn back_or_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Review => self.send("cancel", json!({}), cx),
            _ => self.review(window, cx),
        }
    }

    fn review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = Mode::Review;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn toggle(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_respond() {
            return;
        }
        if self.prompt.kind == Kind::Atlauncher
            && self.prompt.items.get(index).is_some_and(|item| {
                !item.selected && item.warning.as_ref().is_some_and(|text| !text.is_empty())
            })
        {
            self.mode = Mode::Warning(index);
            window.focus(&self.focus, cx);
            cx.notify();
        } else {
            self.send("toggle", json!({"index": index}), cx);
        }
    }

    fn open_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_respond() {
            self.code
                .update(cx, |field, cx| field.set_value(String::new(), cx));
            self.mode = Mode::Share;
            window.focus(&self.code.read(cx).focus_handle(), cx);
            cx.notify();
        }
    }

    fn submit_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.code.read(cx).value().trim().to_owned();
        if code.is_empty() {
            return;
        }
        self.review(window, cx);
        self.send("share", json!({"code": code}), cx);
    }

    fn row(&self, index: usize, item: &Item, cx: &Context<Self>) -> Stateful<Div> {
        let id: SharedString = format!("pack-prompt-item-{index}").into();
        if self.prompt.kind == Kind::Trust {
            return div()
                .id(id.clone())
                .accessibility_id(id)
                .role(Role::Label)
                .aria_label(item.name.clone())
                .when_some(item.description.clone(), |row, description| {
                    row.aria_description(description)
                })
                .px_2()
                .py_1()
                .child(item.name.clone());
        }
        let enabled = self.can_respond();
        let row = checkbox(id.clone(), item.name.clone(), item.selected, enabled).when_some(
            item.description.clone(),
            |row, description| {
                row.aria_description(description.clone()).child(
                    div()
                        .text_sm()
                        .text_color(color("window.mutedText"))
                        .child(description),
                )
            },
        );
        action(row, id, enabled, cx, move |view, window, cx| {
            view.toggle(index, window, cx)
        })
    }

    fn duplicate_body(&self, cx: &Context<Self>) -> Div {
        let enabled = self.can_respond();
        let items = div()
            .id("pack-prompt-items")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p_2()
            .children(self.prompt.items.iter().enumerate().map(|(index, item)| {
                let id: SharedString = format!("pack-prompt-update-{index}").into();
                let enabled = enabled && !item.update_disabled;
                let update = action(
                    button(id.clone(), "Update Existing Instance", enabled)
                        .aria_label(format!(
                            "{}: {}",
                            translate("Update Existing Instance"),
                            item.name
                        ))
                        .when_some(item.description.clone(), |button, description| {
                            button.aria_description(description)
                        }),
                    id,
                    enabled,
                    cx,
                    move |view, _, cx| view.send("update", json!({"index": index}), cx),
                );
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(
                        div().flex_1().min_w_0().child(item.name.clone()).when_some(
                            item.description
                                .clone()
                                .filter(|version| !version.is_empty()),
                            |row, version| {
                                row.child(
                                    div()
                                        .text_sm()
                                        .text_color(color("window.mutedText"))
                                        .child(version),
                                )
                            },
                        ),
                    )
                    .child(update)
            }));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(translate(
                "Back up your worlds and settings before updating. Modpack updates can replace configuration files.",
            ))
            .child(
                with_scrollbar("pack-prompt-list-scroll", &self.scroll, items)
                    .rounded_md()
                    .border_1()
                    .border_color(color("controls.divider")),
            )
            .when_some(
                self.error.as_ref().or(self.prompt.error.as_ref()),
                |body, error| {
                    body.child(
                        message("pack-prompt-error", Role::Alert, error.clone())
                            .text_color(color("window.danger")),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(control(
                        "pack-prompt-cancel",
                        "Cancel",
                        enabled,
                        false,
                        cx,
                        Self::back_or_cancel,
                    ))
                    .child(control(
                        "pack-prompt-create-separate",
                        "Create Separate Instance",
                        enabled,
                        true,
                        cx,
                        |view, _, cx| view.send("separate", json!({}), cx),
                    )),
            )
    }

    fn review_body(&self, cx: &Context<Self>) -> Div {
        if self.prompt.kind == Kind::Duplicate {
            return self.duplicate_body(cx);
        }
        let enabled = self.can_respond();
        let items = div()
            .id("pack-prompt-items")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .children(
                self.prompt
                    .items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| self.row(index, item, cx)),
            );
        let trust = self.prompt.kind == Kind::Trust;
        let mut footer = div().flex().gap_2().items_center();
        match self.prompt.kind {
            Kind::Modrinth => {
                footer = footer
                    .child(control(
                        "pack-prompt-all",
                        "Select All",
                        enabled,
                        false,
                        cx,
                        |view, _, cx| view.send("all", json!({}), cx),
                    ))
                    .child(control(
                        "pack-prompt-none",
                        "Deselect All",
                        enabled,
                        false,
                        cx,
                        |view, _, cx| view.send("none", json!({}), cx),
                    ));
            }
            Kind::Atlauncher => {
                footer = footer
                    .child(control(
                        "pack-prompt-share",
                        "Use Share Code",
                        enabled,
                        false,
                        cx,
                        Self::open_share,
                    ))
                    .child(control(
                        "pack-prompt-recommended",
                        "Select Recommended",
                        enabled,
                        false,
                        cx,
                        |view, _, cx| view.send("recommended", json!({}), cx),
                    ))
                    .child(control(
                        "pack-prompt-none",
                        "Clear All",
                        enabled,
                        false,
                        cx,
                        |view, _, cx| view.send("none", json!({}), cx),
                    ));
            }
            Kind::Trust | Kind::Duplicate => {}
        }
        let label = if self.prompt.kind == Kind::Atlauncher {
            "Install"
        } else {
            "OK"
        };
        let status = if self.prompt.busy {
            Some("Loading share code…")
        } else if self.responding {
            Some("Applying selection…")
        } else if trust && !self.prompt.ready {
            Some("Review the listed files before continuing.")
        } else {
            None
        };
        div().flex().flex_col().flex_1().min_h_0().gap_3()
            .when(trust, |body| body.child(translate("Review the files this modpack includes before installing it.")))
            .child(with_scrollbar("pack-prompt-list-scroll", &self.scroll, items)
                .rounded_md().border_1().border_color(color("controls.divider")))
            .when(self.prompt.kind == Kind::Modrinth, |body| {
                body.child(translate("Unchecked mods will be disabled."))
            })
            .when(trust, |body| {
                let id = "pack-prompt-trust";
                let enabled = enabled && self.prompt.ready;
                let label = translate("I trust this modpack and wish to proceed regardless");
                body.child(translate("Only import modpacks from trusted sources. Mods can run code when you launch Minecraft."))
                    .child(action(checkbox(id, label, self.trusted, enabled), id, enabled, cx, |view, _, cx| {
                        if view.can_respond() && view.prompt.ready {
                            view.trusted = !view.trusted;
                            cx.notify();
                        }
                    }))
            })
            .when_some(status, |body, status| body.child(message("pack-prompt-status", Role::Status, translate(status))))
            .when_some(
                self.error.as_ref().or(self.prompt.error.as_ref()),
                |body, error| body.child(message("pack-prompt-error", Role::Alert, error.clone()).text_color(color("window.danger")))
            )
            .child(footer.child(div().flex_1())
                .child(control("pack-prompt-cancel", "Cancel", !self.responding, false, cx, Self::back_or_cancel))
                .child(control("pack-prompt-accept", label, self.can_accept(), true, cx, |view, _, cx| view.accept(cx))))
    }

    fn warning(&self, index: usize, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .child(
                self.prompt
                    .items
                    .get(index)
                    .and_then(|item| item.warning.clone())
                    .unwrap_or_default(),
            )
            .child(translate("Are you sure that you want to enable this mod?"))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(control(
                        "pack-prompt-warning-no",
                        "No",
                        true,
                        false,
                        cx,
                        Self::review,
                    ))
                    .child(control(
                        "pack-prompt-warning-yes",
                        "Yes",
                        self.can_respond(),
                        true,
                        cx,
                        move |view, window, cx| {
                            view.review(window, cx);
                            view.send("toggle", json!({"index": index, "confirmed": true}), cx);
                        },
                    )),
            )
    }

    fn share(&self, cx: &Context<Self>) -> Div {
        let enabled = self.can_respond() && !self.code.read(cx).value().trim().is_empty();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .child(translate("Share code:"))
            .child(self.code.clone())
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(control(
                        "pack-prompt-share-cancel",
                        "Cancel",
                        true,
                        false,
                        cx,
                        Self::review,
                    ))
                    .child(control(
                        "pack-prompt-share-submit",
                        "OK",
                        enabled,
                        true,
                        cx,
                        Self::submit_share,
                    )),
            )
    }
}

impl Render for PromptWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let (id, title, body) = match self.mode {
            Mode::Review => (
                "pack-prompt",
                self.prompt.kind.title(),
                self.review_body(cx),
            ),
            Mode::Warning(index) => ("pack-prompt-warning", "Warning", self.warning(index, cx)),
            Mode::Share => (
                "pack-prompt-share-dialog",
                "Select a share code",
                self.share(cx),
            ),
        };
        let title = translate(title);
        shell::root(&self.focus)
            .on_action(
                cx.listener(|view, _: &CloseTab, window, cx| view.back_or_cancel(window, cx)),
            )
            .on_action(cx.listener(|view, _: &CloseAuxiliaryWindow, window, cx| {
                view.back_or_cancel(window, cx)
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() || event.is_held {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => view.back_or_cancel(window, cx),
                    "enter" if matches!(view.mode, Mode::Share) => view.submit_share(window, cx),
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                div()
                    .id(id)
                    .accessibility_id(id)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(body),
            )
    }
}

fn message(id: &'static str, role: Role, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(id)
        .accessibility_id(id)
        .role(role)
        .aria_label(text.clone())
        .child(text)
}

fn checkbox(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    enabled: bool,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(label.clone())
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .rounded_md()
        .border_1()
        .border_color(gpui::transparent_black())
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .when(enabled, |row| {
            row.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(|row| row.bg(color("window.hover")))
                .focus_visible(|row| row.border_color(color("controls.focus")))
        })
        .when(!enabled, |row| row.opacity(theme::DISABLED_OPACITY))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(17.))
                .rounded_sm()
                .border_1()
                .border_color(color("controls.divider"))
                .when(checked, |mark| {
                    mark.bg(color("window.accent"))
                        .text_color(color("controls.primaryText"))
                        .child("✓")
                }),
        )
        .child(div().flex_none().child(label))
}

fn control(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    emphasized: bool,
    cx: &Context<PromptWindow>,
    activate: impl Fn(&mut PromptWindow, &mut Window, &mut Context<PromptWindow>) + Clone + 'static,
) -> Stateful<Div> {
    let element = if emphasized {
        primary(id, label, enabled)
    } else {
        button(id, label, enabled)
    };
    action(element, id, enabled, cx, activate)
}

fn action(
    control: Stateful<Div>,
    id: impl Into<SharedString>,
    enabled: bool,
    cx: &Context<PromptWindow>,
    activate: impl Fn(&mut PromptWindow, &mut Window, &mut Context<PromptWindow>) + Clone + 'static,
) -> Stateful<Div> {
    let control = control.accessibility_id(id);
    if !enabled {
        return disabled_control(control);
    }
    let click = activate.clone();
    let owner = cx.weak_entity();
    control
        .on_click(cx.listener(move |view, _, window, cx| click(view, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = owner.update(cx, |view, cx| activate(view, window, cx));
        })
}
