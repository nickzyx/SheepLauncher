use std::sync::Arc;

use gpui::{
    Bounds, Context, Div, FocusHandle, FontWeight, KeyDownEvent, Render, Role, ScrollHandle,
    SharedString, Stateful, Task, WeakEntity, Window, WindowBackgroundAppearance, WindowKind, div,
    point, prelude::*, px, size,
};
use serde_json::json;

use crate::{
    CloseAuxiliaryWindow,
    backend::{Backend, JavaInstallation, JavaInstallations},
    workspace::{CloseTab, scrollbar::with_scrollbar, theme},
};

use super::{
    PathTarget, Preferences, color, decode, editor, java_installation_label, memory,
    runtime_status, shell, translate,
};

impl Preferences {
    pub(super) fn open_java_detection(
        &mut self,
        target: PathTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.runtime.detection_opening
            || !self.runtime_ready()
            || self.java_busy
            || !self.java_detection_target_available(target)
        {
            return;
        }
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if let Some(existing) = self.runtime.detection_window.take()
            && existing
                .update(cx, |picker, window, cx| {
                    if picker.target == target && Arc::ptr_eq(&picker.backend, &backend) {
                        window.activate_window();
                        true
                    } else {
                        picker.close(window, cx);
                        false
                    }
                })
                .unwrap_or(false)
        {
            self.runtime.detection_window = Some(existing);
            return;
        }

        let focus_display = window.display(cx).map(|display| display.id());
        let bounds = Bounds::centered(focus_display, size(px(650.), px(430.)), cx);
        let mut options = shell::settings_options(title(target), bounds, size(px(440.), px(280.)));
        options.kind = WindowKind::Dialog;
        options.app_owns_titlebar_drag = false;
        if let Some(titlebar) = &mut options.titlebar {
            titlebar.appears_transparent = false;
        }

        window.activate_window();
        self.runtime.detection_opening = true;
        let owner = cx.weak_entity();
        let pending = cx.open_window(options, move |window, app| {
            app.new(|cx| JavaDetectionWindow::new(owner, backend, target, window, cx))
        });
        cx.spawn(async move |owner, cx| {
            let result = pending.await;
            let handle = result.as_ref().ok().copied();
            if owner
                .update(cx, |owner, cx| {
                    owner.runtime.detection_opening = false;
                    match result {
                        Ok(handle) => owner.runtime.detection_window = Some(handle),
                        Err(error) => {
                            owner.operation_error = Some(error.to_string());
                            cx.notify();
                        }
                    }
                })
                .is_err()
                && let Some(handle) = handle
            {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    pub(super) fn java_detection_target_available(&self, target: PathTarget) -> bool {
        match target {
            PathTarget::Executable => true,
            PathTarget::Pinned(major) => {
                self.can_edit_java_pin(major)
                    && self
                        .values
                        .get("AutomaticJavaSwitch")
                        .is_some_and(|value| value.eq_ignore_ascii_case("true") || value == "1")
                    && (self.runtime.pinnable.contains(&major)
                        || self.edited_java_major() == Some(major))
            }
        }
    }
}

pub(super) struct JavaDetectionWindow {
    owner: WeakEntity<Preferences>,
    backend: Arc<Backend>,
    target: PathTarget,
    focus: FocusHandle,
    scroll: ScrollHandle,
    request: Option<Task<()>>,
    results: Result<Vec<JavaInstallation>, String>,
    selected: Option<usize>,
    background: Option<WindowBackgroundAppearance>,
}

impl JavaDetectionWindow {
    fn new(
        owner: WeakEntity<Preferences>,
        backend: Arc<Backend>,
        target: PathTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        if let Some(preferences) = owner.upgrade() {
            cx.observe_in(&preferences, window, |picker, prefs, window, cx| {
                if picker.is_current(prefs.read(cx)) {
                    cx.notify();
                } else {
                    picker.close(window, cx);
                }
            })
            .detach();
            cx.observe_release_in(&preferences, window, |picker, _, window, cx| {
                picker.close(window, cx);
            })
            .detach();
        }

        let mut picker = Self {
            owner,
            backend,
            target,
            focus,
            scroll: ScrollHandle::new(),
            request: None,
            results: Ok(Vec::new()),
            selected: None,
            background: None,
        };
        if picker
            .owner
            .upgrade()
            .is_some_and(|owner| picker.is_current(owner.read(cx)))
        {
            picker.refresh(window, cx);
        } else {
            picker.close(window, cx);
        }
        picker
    }

    fn is_current(&self, owner: &Preferences) -> bool {
        owner
            .sheep
            .as_ref()
            .is_some_and(|backend| Arc::ptr_eq(backend, &self.backend))
            && owner.java_detection_target_available(self.target)
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.request.is_some() {
            return;
        }
        self.selected = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        let backend = self.backend.clone();
        let target = self.target;
        self.request = Some(cx.spawn(async move |picker, cx| {
            let result = backend
                .request("settings.java.detect", json!({}))
                .await
                .and_then(decode::<JavaInstallations>)
                .map(|mut result| {
                    if let PathTarget::Pinned(major) = target {
                        result.installations.retain(|java| java.major == major);
                    }
                    result.installations
                });
            let _ = picker.update(cx, |picker, cx| {
                picker.request = None;
                if picker
                    .owner
                    .upgrade()
                    .is_some_and(|owner| picker.is_current(owner.read(cx)))
                {
                    picker.results = result;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, _: &mut Context<Self>) {
        self.request = None;
        window.remove_window();
    }

    fn warning_for(&self, java: &JavaInstallation, owner: &Preferences, cx: &gpui::App) -> bool {
        !java.is_64_bit
            && owner
                .inputs
                .get("MaxMemAlloc")
                .and_then(|field| memory(field.read(cx).value()))
                .is_some_and(|max| max > 2048)
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.request.is_none() && self.installation(index).is_some() {
            self.selected = Some(index);
            cx.notify();
        }
    }

    fn installation(&self, index: usize) -> Option<&JavaInstallation> {
        self.results.as_ref().ok()?.get(index)
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(java) = self.selected.and_then(|index| self.installation(index)) else {
            return;
        };
        if self.request.is_some() {
            return;
        }
        let applied = self.owner.update(cx, |owner, cx| {
            if !self.is_current(owner) || !owner.runtime_ready() || owner.java_busy {
                return false;
            }
            owner.apply_java_path(self.target, &java.path, cx);
            true
        });
        if applied.unwrap_or(false) {
            self.close(window, cx);
        }
    }

    fn row(
        &self,
        id: SharedString,
        index: usize,
        label: SharedString,
        content: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.selected == Some(index);
        shell::dropdown_action(
            div()
                .id(id.clone())
                .role(Role::ListBoxOption)
                .aria_label(label)
                .aria_selected(selected)
                .w_full()
                .flex_none()
                .px_3()
                .py_2()
                .rounded_md()
                .when(selected, |row| row.bg(color("sidebar.selection")))
                .when(!selected, |row| {
                    row.hover(|row| row.bg(color("controls.rowHover")))
                })
                .child(content),
            id,
            true,
            false,
            cx,
            move |picker, _, cx| picker.choose(index, cx),
        )
    }
}

const WARNING: &str = "The selected 32-bit Java installation supports at most 2048 MiB of memory.";

fn title(target: PathTarget) -> SharedString {
    match target {
        PathTarget::Executable => translate("Select a Java installation"),
        PathTarget::Pinned(major) => format!("Select a Java {major} installation").into(),
    }
}

impl Render for JavaDetectionWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let owner = self.owner.upgrade();
        let ready = owner.as_ref().is_some_and(|owner| {
            let owner = owner.read(cx);
            self.is_current(owner) && owner.runtime_ready() && !owner.java_busy
        });
        let warning = self
            .selected
            .and_then(|index| self.installation(index))
            .zip(owner.as_ref())
            .is_some_and(|(java, owner)| self.warning_for(java, owner.read(cx), cx));
        let loading = self.request.is_some();
        let status = if loading {
            Some(runtime_status(
                "java-detect-loading",
                translate("Detecting Java installations…"),
                false,
            ))
        } else {
            match &self.results {
                Err(error) => Some(runtime_status("java-detect-error", error.clone(), true)),
                Ok(rows) if rows.is_empty() => Some(runtime_status(
                    "java-detect-empty",
                    translate("No matching Java installations were detected."),
                    false,
                )),
                Ok(_) => None,
            }
        };
        let list = div()
            .id("java-detection-list")
            .accessibility_id("java-detection-list")
            .role(Role::ListBox)
            .aria_label(translate("Detected Java installations"))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p_1()
            .pr_3()
            .when_some(
                self.results.as_ref().ok().filter(|_| !loading),
                |list, rows| {
                    list.children(rows.iter().enumerate().map(|(index, java)| {
                        self.row(
                            format!("java-detected/{index}").into(),
                            index,
                            format!(
                                "Java {} · {} · {}",
                                java.version, java.architecture, java.path
                            )
                            .into(),
                            java_installation_label(java),
                            cx,
                        )
                    }))
                },
            );
        let title = title(self.target);
        let select_enabled = ready && self.selected.is_some();
        shell::root(&self.focus)
            .on_action(cx.listener(|picker, _: &CloseTab, window, cx| picker.close(window, cx)))
            .on_action(
                cx.listener(|picker, _: &CloseAuxiliaryWindow, window, cx| {
                    picker.close(window, cx)
                }),
            )
            .on_key_down(cx.listener(|picker, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    picker.close(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("java-detection")
                    .accessibility_id("java-detection")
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
                    .children(status)
                    .child(
                        with_scrollbar("java-detection-scroll", &self.scroll, list)
                            .rounded_md()
                            .border_1()
                            .border_color(color("controls.divider")),
                    )
                    .when(warning, |dialog| {
                        dialog.child(runtime_status(
                            "java-detect-32-bit-warning",
                            translate(WARNING),
                            true,
                        ))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(shell::dropdown_action(
                                editor::button("java-detect-refresh", "Refresh", !loading),
                                "java-detect-refresh",
                                !loading,
                                false,
                                cx,
                                Self::refresh,
                            ))
                            .child(div().flex_1())
                            .child(shell::dropdown_action(
                                editor::button("java-detect-cancel", "Cancel", true),
                                "java-detect-cancel",
                                true,
                                false,
                                cx,
                                Self::close,
                            ))
                            .child(shell::dropdown_action(
                                editor::primary("java-detect-select", "Select", select_enabled),
                                "java-detect-select",
                                select_enabled,
                                false,
                                cx,
                                Self::apply,
                            )),
                    ),
            )
    }
}
